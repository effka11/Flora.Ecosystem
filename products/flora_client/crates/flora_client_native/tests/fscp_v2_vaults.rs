#![cfg(feature = "fcs2")]

//! Native FCS-2 vault ports (`src/fscp_v2.rs`) against the real `flora-client-fscp` payload
//! types: the backup revision pin/watermark (D22/D26), the pending D2D envelope (the approve token
//! beside it is a bearer credential), the epoch-rotation vault, including the single-step apply
//! that purges the previous epoch's local material, and the first-epoch bootstrap vault, whose
//! apply wipes every local v2 memory and installs a fresh history.
//!
//! The rotation and bootstrap fixtures carry genuine deterministic identity halves: the Ed25519
//! public key is derived from a fixed seed and the ML-DSA-65 public key from a fixed seed as well
//! (1952 bytes), so the pending record crosses the same constructor a host adapter uses. No crypto
//! is mocked.

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    FscpV2DeviceStore, FscpV2OutboxStore, FscpV2ReplayStore, FscpV2SessionRecordV2,
    FscpV2SessionRole, FscpV2SessionStatus, FscpV2SessionStore, FscpV2StoredDeviceRecord,
    FscpV2StoredDeviceStatus, SealedAccountIdentityV2, StoredInboundResultV2,
};
use flora_client_fscp::v2_backup::{BackupRevisionPinV2, BackupWatermarkV2, FscpV2BackupVault};
use flora_client_fscp::v2_bootstrap::{
    FscpV2AppliedBootstrapV2, FscpV2BootstrapVault, FscpV2PendingBootstrapV2,
};
use flora_client_fscp::v2_d2d::{FscpV2D2dEnvelopeStore, FscpV2D2dStoredEnvelopeV2};
use flora_client_fscp::v2_rotation::{
    BackupAccountIdentityKeysV2, FscpV2AppliedRotationV2, FscpV2PendingRotationV2,
    FscpV2RotationEpochMaterialV2, FscpV2RotationVault,
};
use flora_client_native::{NativeV2StoreError, NativeV2Stores};
use fscp_client::v2::{
    EpochRotationResetV2, InboundReplayKeysV2, MessageReplayKeyV2, PersistedOutboundSendV2,
    RatchetPositionV2,
};
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::v2::RootKey;
use ml_dsa::Keypair as _;
use serde_json::json;
use uuid::Uuid;

const OWNER: &str = "11111111-1111-4111-8111-111111111111";
const OTHER_OWNER: &str = "33333333-3333-4333-8333-333333333333";
const PREVIOUS_EPOCH: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const NEW_EPOCH: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const SIBLING_EPOCH: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const PREVIOUS_DEVICE: &str = "d1111111-1111-4111-8111-111111111111";
const NEW_DEVICE: &str = "d2222222-2222-4222-8222-222222222222";
const SIBLING_DEVICE: &str = "d3333333-3333-4333-8333-333333333333";
const SOURCE_DEVICE: &str = "d4444444-4444-4444-8444-444444444444";
const BOOTSTRAP_DEVICE: &str = "d5555555-5555-4555-8555-555555555555";
const MESSAGE_UUID: &str = "0192f3a4-5b6c-7d8e-9f01-23456789abcd";
const RECOVERY_REQUEST_ID: &str = "0192f3a4-5b6c-7d8e-9f02-23456789abcd";
const IDEMPOTENCY_KEY: &str = "12345678-1234-4234-8234-123456789abc";
const OTHER_IDEMPOTENCY_KEY: &str = "12345678-1234-4234-8234-123456789abd";
const APPROVAL_TOKEN: &str = "d2d-approval-token-sentinel";

// ---------------------------------------------------------------------------
// Deterministic executor
// ---------------------------------------------------------------------------

struct ThreadWaker(Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("uuid")
}

fn assert_foreign<T>(result: Result<T, NativeV2StoreError>) {
    match result {
        Err(NativeV2StoreError::ForeignOwner) => {}
        Err(other) => panic!("expected ForeignOwner, got {other:?}"),
        Ok(_) => panic!("expected ForeignOwner, got Ok"),
    }
}

fn assert_pending_mismatch(result: Result<(), NativeV2StoreError>) {
    match result {
        Err(NativeV2StoreError::PendingRotationMismatch) => {}
        Err(other) => panic!("expected PendingRotationMismatch, got {other:?}"),
        Ok(()) => panic!("expected PendingRotationMismatch, got Ok"),
    }
}

fn assert_missing_pending(result: Result<(), NativeV2StoreError>) {
    match result {
        Err(NativeV2StoreError::MissingPendingRotation) => {}
        Err(other) => panic!("expected MissingPendingRotation, got {other:?}"),
        Ok(()) => panic!("expected MissingPendingRotation, got Ok"),
    }
}

fn assert_bootstrap_mismatch(result: Result<(), NativeV2StoreError>) {
    match result {
        Err(NativeV2StoreError::PendingBootstrapMismatch) => {}
        Err(other) => panic!("expected PendingBootstrapMismatch, got {other:?}"),
        Ok(()) => panic!("expected PendingBootstrapMismatch, got Ok"),
    }
}

fn assert_missing_bootstrap(result: Result<(), NativeV2StoreError>) {
    match result {
        Err(NativeV2StoreError::MissingPendingBootstrap) => {}
        Err(other) => panic!("expected MissingPendingBootstrap, got {other:?}"),
        Ok(()) => panic!("expected MissingPendingBootstrap, got Ok"),
    }
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn pin(primary_key_epoch_id: Uuid, revisions: u64) -> BackupRevisionPinV2 {
    BackupRevisionPinV2 {
        primary_key_epoch_id,
        backup_revision: revisions,
        recovery_revision: revisions,
        epoch_set_revision: revisions,
    }
}

fn watermark(primary_key_epoch_id: Uuid, revisions: u64) -> BackupWatermarkV2 {
    BackupWatermarkV2 {
        primary_key_epoch_id,
        last_backup_revision: revisions,
        last_recovery_revision: revisions,
    }
}

fn stored_envelope() -> FscpV2D2dStoredEnvelopeV2 {
    FscpV2D2dStoredEnvelopeV2 {
        envelope: json!({
            "version": 2,
            "recoveryRequestId": uuid(RECOVERY_REQUEST_ID).to_string(),
            "transferredKeyEpochIds": [uuid(PREVIOUS_EPOCH).to_string()],
            "subsets": [{"subsetIndex": 0, "subsetCount": 1, "digest": "AAAA"}],
        }),
        source_device_uuid: uuid(SOURCE_DEVICE),
        recovery_request_id: uuid(RECOVERY_REQUEST_ID),
        expires_at: "2026-12-04T12:15:00.000Z".to_owned(),
        trusted_device_approval_token: Some(APPROVAL_TOKEN.to_owned()),
    }
}

fn device_record(
    device_uuid: Uuid,
    key_epoch_id: Uuid,
    status: FscpV2StoredDeviceStatus,
) -> FscpV2StoredDeviceRecord {
    FscpV2StoredDeviceRecord {
        device_uuid,
        key_epoch_id,
        status,
        bundle: json!({
            "version": 2,
            "bundleRevision": 1,
            "deviceUuid": device_uuid.to_string(),
            "keyEpochId": key_epoch_id.to_string(),
        }),
    }
}

fn ml_key(seed: &[u8; 32]) -> ml_dsa::SigningKey<ml_dsa::MlDsa65> {
    ml_dsa::SigningKey::from_seed(&ml_dsa::Seed::from(*seed))
}

/// Deterministic account identity halves of one epoch rotation.
struct IdentityMaterial {
    ed25519_private_key: [u8; 32],
    ml_dsa_65_private_key: [u8; 32],
    ed25519_public_key: [u8; 32],
    ml_dsa_65_public_key: Vec<u8>,
}

impl IdentityMaterial {
    fn new(seed: u8) -> Self {
        let ed25519_private_key = [seed; 32];
        let ml_dsa_65_private_key = [seed ^ 0x5a; 32];
        let ed25519_public_key = *Ed25519Keypair::from_seed(&ed25519_private_key)
            .public_key()
            .as_bytes();
        let ml_dsa_65_public_key = ml_key(&ml_dsa_65_private_key)
            .verifying_key()
            .encode()
            .as_slice()
            .to_vec();
        assert_eq!(ml_dsa_65_public_key.len(), 1952, "ML-DSA-65 public key");
        Self {
            ed25519_private_key,
            ml_dsa_65_private_key,
            ed25519_public_key,
            ml_dsa_65_public_key,
        }
    }

    fn keys(&self) -> BackupAccountIdentityKeysV2<'_> {
        BackupAccountIdentityKeysV2 {
            ed25519_private_key: &self.ed25519_private_key,
            ml_dsa65_private_key: &self.ml_dsa_65_private_key,
            ed25519_public_key: &self.ed25519_public_key,
            ml_dsa65_public_key: &self.ml_dsa_65_public_key,
        }
    }
}

fn pending_rotation(
    identity: &IdentityMaterial,
    previous_epoch: Uuid,
    new_epoch: Uuid,
    idempotency_key: Uuid,
) -> FscpV2PendingRotationV2 {
    FscpV2PendingRotationV2 {
        new_key_epoch_id: new_epoch,
        idempotency_key,
        body: json!({
            "userUuid": OWNER,
            "previousPrimaryKeyEpochId": previous_epoch.to_string(),
            "newKeyEpochId": new_epoch.to_string(),
            "idempotencyKey": idempotency_key.to_string(),
            "keyBackup": {"backupRevision": 1, "epochSetRevision": 1},
        }),
        reset: EpochRotationResetV2 {
            previous_primary_key_epoch_id: previous_epoch,
            new_key_epoch_id: new_epoch,
            backup_watermark: watermark(new_epoch, 0),
            revision_pin: pin(new_epoch, 1),
        },
        new_device: device_record(
            uuid(NEW_DEVICE),
            new_epoch,
            FscpV2StoredDeviceStatus::Active,
        ),
        epoch_material: FscpV2RotationEpochMaterialV2::new(
            new_epoch,
            RootKey::from_bytes([0x21; 32]),
            &identity.keys(),
        )
        .expect("epoch material"),
    }
}

fn applied_rotation(pending: &FscpV2PendingRotationV2) -> FscpV2AppliedRotationV2 {
    FscpV2AppliedRotationV2 {
        reset: pending.reset,
        new_device: pending.new_device.clone(),
    }
}

fn pending_bootstrap(
    identity: &IdentityMaterial,
    new_epoch: Uuid,
    idempotency_key: Uuid,
) -> FscpV2PendingBootstrapV2 {
    FscpV2PendingBootstrapV2 {
        new_key_epoch_id: new_epoch,
        idempotency_key,
        body: json!({
            "userUuid": OWNER,
            "newKeyEpochId": new_epoch.to_string(),
            "idempotencyKey": idempotency_key.to_string(),
            "keyBackup": {"backupRevision": 1, "epochSetRevision": 1},
        }),
        new_device: device_record(
            uuid(BOOTSTRAP_DEVICE),
            new_epoch,
            FscpV2StoredDeviceStatus::Active,
        ),
        epoch_material: FscpV2RotationEpochMaterialV2::new(
            new_epoch,
            RootKey::from_bytes([0x41; 32]),
            &identity.keys(),
        )
        .expect("epoch material"),
        revision_pin: pin(new_epoch, 1),
        backup_watermark: watermark(new_epoch, 0),
    }
}

fn applied_bootstrap(pending: &FscpV2PendingBootstrapV2) -> FscpV2AppliedBootstrapV2 {
    FscpV2AppliedBootstrapV2 {
        new_device: pending.new_device.clone(),
        revision_pin: pending.revision_pin,
        backup_watermark: pending.backup_watermark,
    }
}

// ---------------------------------------------------------------------------
// Backup revision pin and watermark
// ---------------------------------------------------------------------------

#[test]
fn backup_pin_and_watermark_round_trip_and_overwrite() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let first_pin = pin(uuid(PREVIOUS_EPOCH), 7);
    let newer_pin = pin(uuid(NEW_EPOCH), 9);
    let first_watermark = watermark(uuid(PREVIOUS_EPOCH), 6);
    let newer_watermark = watermark(uuid(NEW_EPOCH), 8);

    assert_eq!(
        block_on(stores.get_revision_pin(OWNER)).expect("empty pin"),
        None
    );
    assert_eq!(
        block_on(stores.get_watermark(OWNER)).expect("empty watermark"),
        None
    );

    block_on(stores.put_revision_pin(OWNER, &first_pin)).expect("put pin");
    block_on(stores.put_watermark(OWNER, &first_watermark)).expect("put watermark");
    assert_eq!(
        block_on(stores.get_revision_pin(OWNER)).expect("pin"),
        Some(first_pin)
    );
    assert_eq!(
        block_on(stores.get_watermark(OWNER)).expect("watermark"),
        Some(first_watermark)
    );

    block_on(stores.put_revision_pin(OWNER, &newer_pin)).expect("overwrite pin");
    block_on(stores.put_watermark(OWNER, &newer_watermark)).expect("overwrite watermark");
    assert_eq!(
        block_on(stores.get_revision_pin(OWNER)).expect("pin"),
        Some(newer_pin)
    );
    assert_eq!(
        block_on(stores.get_watermark(OWNER)).expect("watermark"),
        Some(newer_watermark)
    );
}

#[test]
fn backup_vault_is_owner_bound() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let own_pin = pin(uuid(PREVIOUS_EPOCH), 3);
    block_on(stores.put_revision_pin(OWNER, &own_pin)).expect("own pin");

    assert_foreign(block_on(stores.get_revision_pin(OTHER_OWNER)));
    assert_foreign(block_on(
        stores.put_revision_pin(OTHER_OWNER, &pin(uuid(NEW_EPOCH), 4)),
    ));
    assert_foreign(block_on(stores.get_watermark(OTHER_OWNER)));
    assert_foreign(block_on(
        stores.put_watermark(OTHER_OWNER, &watermark(uuid(NEW_EPOCH), 4)),
    ));

    // The refused foreign writes left the owner's memory as it was.
    assert_eq!(
        block_on(stores.get_revision_pin(OWNER)).expect("pin"),
        Some(own_pin)
    );
    assert_eq!(
        block_on(stores.get_watermark(OWNER)).expect("watermark"),
        None
    );
}

// ---------------------------------------------------------------------------
// Pending D2D envelope
// ---------------------------------------------------------------------------

#[test]
fn pending_envelope_round_trips_and_clears() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let envelope = stored_envelope();

    assert_eq!(
        block_on(stores.get_pending_envelope(OWNER)).expect("empty"),
        None
    );
    block_on(stores.put_pending_envelope(OWNER, &envelope)).expect("put envelope");
    assert_eq!(
        block_on(stores.get_pending_envelope(OWNER)).expect("get envelope"),
        Some(envelope.clone())
    );

    block_on(stores.clear_pending_envelope(OWNER)).expect("clear envelope");
    assert_eq!(
        block_on(stores.get_pending_envelope(OWNER)).expect("cleared"),
        None
    );
    block_on(stores.clear_pending_envelope(OWNER)).expect("clear is idempotent");
}

#[test]
fn pending_envelope_is_owner_bound() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let envelope = stored_envelope();
    block_on(stores.put_pending_envelope(OWNER, &envelope)).expect("own envelope");

    assert_foreign(block_on(stores.get_pending_envelope(OTHER_OWNER)));
    assert_foreign(block_on(
        stores.put_pending_envelope(OTHER_OWNER, &envelope),
    ));
    assert_foreign(block_on(stores.clear_pending_envelope(OTHER_OWNER)));

    // The owner's envelope survived the refused foreign calls.
    assert_eq!(
        block_on(stores.get_pending_envelope(OWNER)).expect("get envelope"),
        Some(envelope)
    );
}

#[test]
fn pending_envelope_and_store_debug_hide_the_bearer_token() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let envelope = stored_envelope();
    block_on(stores.put_pending_envelope(OWNER, &envelope)).expect("put envelope");

    let envelope_debug = format!("{envelope:?}");
    assert!(
        !envelope_debug.contains(APPROVAL_TOKEN),
        "envelope Debug leaked the approve token: {envelope_debug}"
    );
    assert!(
        envelope_debug.contains("<redacted>"),
        "envelope Debug marks the approve token redacted: {envelope_debug}"
    );

    let store_debug = format!("{stores:?}");
    assert_eq!(
        store_debug,
        format!("NativeV2Stores {{ owner_norm: \"{OWNER}\", .. }}"),
        "store Debug prints only the owner"
    );
    assert!(!store_debug.contains(APPROVAL_TOKEN));
}

// ---------------------------------------------------------------------------
// Pending epoch rotation
// ---------------------------------------------------------------------------

#[test]
fn pending_rotation_round_trip_preserves_ids_body_and_device() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let identity = IdentityMaterial::new(0x11);
    let pending = pending_rotation(
        &identity,
        uuid(PREVIOUS_EPOCH),
        uuid(NEW_EPOCH),
        uuid(IDEMPOTENCY_KEY),
    );

    assert!(
        block_on(stores.get_pending_rotation(OWNER))
            .expect("empty")
            .is_none()
    );
    block_on(stores.put_pending_rotation(OWNER, &pending)).expect("put pending");

    let got = block_on(stores.get_pending_rotation(OWNER))
        .expect("read pending")
        .expect("pending rotation");
    assert_eq!(got.new_key_epoch_id, pending.new_key_epoch_id);
    assert_eq!(got.idempotency_key, pending.idempotency_key);
    assert_eq!(got.body, pending.body);
    assert_eq!(got.reset, pending.reset);
    assert_eq!(got.new_device, pending.new_device);
    assert_eq!(
        got.epoch_material.key_epoch_id,
        pending.epoch_material.key_epoch_id
    );
    assert_eq!(
        got.epoch_material.root_key.as_bytes(),
        pending.epoch_material.root_key.as_bytes()
    );
    assert_eq!(
        got.epoch_material.ed25519_public_key,
        identity.ed25519_public_key
    );
    assert_eq!(
        got.epoch_material.ml_dsa_65_public_key,
        identity.ml_dsa_65_public_key
    );
    assert_eq!(
        got.epoch_material.ed25519_private_key(),
        identity.ed25519_private_key.as_slice()
    );
    assert_eq!(
        got.epoch_material.ml_dsa_65_private_key(),
        identity.ml_dsa_65_private_key.as_slice()
    );

    // A second read builds an independent copy rather than handing out the stored record.
    let again = block_on(stores.get_pending_rotation(OWNER))
        .expect("second read")
        .expect("pending rotation");
    assert_eq!(again.idempotency_key, pending.idempotency_key);
    assert_eq!(again.body, pending.body);
}

#[test]
fn a_different_pending_rotation_is_refused_until_it_is_cleared() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let identity = IdentityMaterial::new(0x11);
    let first = pending_rotation(
        &identity,
        uuid(PREVIOUS_EPOCH),
        uuid(NEW_EPOCH),
        uuid(IDEMPOTENCY_KEY),
    );
    block_on(stores.put_pending_rotation(OWNER, &first)).expect("first pending");

    let other_epoch = pending_rotation(
        &identity,
        uuid(PREVIOUS_EPOCH),
        uuid(SIBLING_EPOCH),
        uuid(IDEMPOTENCY_KEY),
    );
    assert_pending_mismatch(block_on(stores.put_pending_rotation(OWNER, &other_epoch)));

    let other_key = pending_rotation(
        &identity,
        uuid(PREVIOUS_EPOCH),
        uuid(NEW_EPOCH),
        uuid(OTHER_IDEMPOTENCY_KEY),
    );
    assert_pending_mismatch(block_on(stores.put_pending_rotation(OWNER, &other_key)));

    // Both refusals left the first record exactly as it was.
    let kept = block_on(stores.get_pending_rotation(OWNER))
        .expect("read pending")
        .expect("pending rotation");
    assert_eq!(kept.new_key_epoch_id, first.new_key_epoch_id);
    assert_eq!(kept.idempotency_key, first.idempotency_key);
    assert_eq!(kept.body, first.body);

    // The same `(newKeyEpochId, idempotencyKey)` pair may be re-persisted.
    block_on(stores.put_pending_rotation(OWNER, &first)).expect("same pair re-persisted");

    // A clear releases the slot for a different rotation.
    block_on(stores.clear_pending_rotation(OWNER)).expect("clear");
    assert!(
        block_on(stores.get_pending_rotation(OWNER))
            .expect("cleared")
            .is_none()
    );
    block_on(stores.put_pending_rotation(OWNER, &other_epoch)).expect("new pending after clear");
    let replaced = block_on(stores.get_pending_rotation(OWNER))
        .expect("read pending")
        .expect("pending rotation");
    assert_eq!(replaced.new_key_epoch_id, other_epoch.new_key_epoch_id);
}

#[test]
fn apply_without_a_pending_rotation_fails_closed() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let identity = IdentityMaterial::new(0x11);
    let pending = pending_rotation(
        &identity,
        uuid(PREVIOUS_EPOCH),
        uuid(NEW_EPOCH),
        uuid(IDEMPOTENCY_KEY),
    );

    assert_missing_pending(block_on(
        stores.apply_rotation(OWNER, &applied_rotation(&pending)),
    ));
    assert!(
        block_on(stores.get_pending_rotation(OWNER))
            .expect("read pending")
            .is_none()
    );
}

#[test]
fn apply_rotation_refuses_a_reset_for_another_epoch() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let identity = IdentityMaterial::new(0x11);
    let pending = pending_rotation(
        &identity,
        uuid(PREVIOUS_EPOCH),
        uuid(NEW_EPOCH),
        uuid(IDEMPOTENCY_KEY),
    );
    block_on(stores.put_pending_rotation(OWNER, &pending)).expect("pending");

    let mut wrong_reset = applied_rotation(&pending);
    wrong_reset.reset = EpochRotationResetV2 {
        new_key_epoch_id: uuid(SIBLING_EPOCH),
        ..pending.reset
    };
    assert_pending_mismatch(block_on(stores.apply_rotation(OWNER, &wrong_reset)));

    let mut wrong_device = applied_rotation(&pending);
    wrong_device.new_device.key_epoch_id = uuid(SIBLING_EPOCH);
    assert_pending_mismatch(block_on(stores.apply_rotation(OWNER, &wrong_device)));

    // Both refusals left the pending record applicable.
    assert!(
        block_on(stores.get_pending_rotation(OWNER))
            .expect("read pending")
            .is_some()
    );
    block_on(stores.apply_rotation(OWNER, &applied_rotation(&pending)))
        .expect("apply after refusals");
    assert!(
        block_on(stores.get_pending_rotation(OWNER))
            .expect("read pending")
            .is_none()
    );
}

#[test]
fn apply_rotation_installs_the_new_epoch_and_purges_the_previous_one() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let previous = uuid(PREVIOUS_EPOCH);
    let new_epoch = uuid(NEW_EPOCH);
    let sibling = uuid(SIBLING_EPOCH);
    let previous_device = device_record(
        uuid(PREVIOUS_DEVICE),
        previous,
        FscpV2StoredDeviceStatus::Active,
    );
    let sibling_device = device_record(
        uuid(SIBLING_DEVICE),
        sibling,
        FscpV2StoredDeviceStatus::Active,
    );
    let identity = IdentityMaterial::new(0x11);
    let pending = pending_rotation(&identity, previous, new_epoch, uuid(IDEMPOTENCY_KEY));
    let applied = applied_rotation(&pending);
    let replay_keys = InboundReplayKeysV2 {
        message: MessageReplayKeyV2::new(uuid(SOURCE_DEVICE), uuid(MESSAGE_UUID)),
        position: RatchetPositionV2 {
            session_id: "session-previous".to_owned(),
            dh_public: [0x31; 32],
            n: 1,
        },
    };
    let outbound = PersistedOutboundSendV2 {
        message_uuid: uuid(MESSAGE_UUID),
        wire: "fscp2:seeded-previous-epoch".to_owned(),
        created_at: "2026-12-04T10:00:00.000Z".to_owned(),
        acknowledged: false,
    };

    // Previous-epoch memory: a stored replay result (which also consumes a ratchet position), an
    // unacknowledged outbox entry, the sealed identity and the device record. A device of another
    // epoch must survive the purge.
    block_on(stores.put_stored_inbound(&StoredInboundResultV2 {
        keys: replay_keys.clone(),
        padded_plaintext: "{}".to_owned(),
        plaintext_json: "{}".to_owned(),
        stored_at_unix_seconds: 1_700_000_000,
    }))
    .expect("seed replay");
    block_on(stores.put_pending_send(&outbound)).expect("seed outbox");
    block_on(stores.put_device_record(OWNER, &previous_device)).expect("seed previous device");
    block_on(stores.put_device_record(OWNER, &sibling_device)).expect("seed sibling device");
    block_on(stores.put_sealed_account_identity(
        OWNER,
        &previous,
        &SealedAccountIdentityV2::from_host_sealed(vec![7, 7, 7]),
    ))
    .expect("seed sealed identity");
    block_on(stores.put_revision_pin(OWNER, &pin(previous, 4))).expect("seed pin");
    block_on(stores.put_watermark(OWNER, &watermark(previous, 3))).expect("seed watermark");
    block_on(stores.put_pending_rotation(OWNER, &pending)).expect("seed pending");

    block_on(stores.apply_rotation(OWNER, &applied)).expect("apply");

    // The reset plan replaced the backup memory.
    assert_eq!(
        block_on(stores.get_revision_pin(OWNER)).expect("pin"),
        Some(applied.reset.revision_pin)
    );
    assert_eq!(
        block_on(stores.get_watermark(OWNER)).expect("watermark"),
        Some(applied.reset.backup_watermark)
    );
    // The pending record is consumed and the new device is installed as active.
    assert!(
        block_on(stores.get_pending_rotation(OWNER))
            .expect("read pending")
            .is_none()
    );
    let installed = block_on(stores.get_device_record(OWNER, &uuid(NEW_DEVICE)))
        .expect("new device read")
        .expect("new device");
    assert_eq!(installed, applied.new_device);
    assert_eq!(installed.status, FscpV2StoredDeviceStatus::Active);
    // The previous epoch's device and sealed identity are gone; other epochs stay.
    assert!(
        block_on(stores.get_device_record(OWNER, &uuid(PREVIOUS_DEVICE)))
            .expect("previous device read")
            .is_none()
    );
    assert!(
        block_on(stores.get_sealed_account_identity(OWNER, &previous))
            .expect("sealed read")
            .is_none()
    );
    assert!(
        block_on(stores.get_device_record(OWNER, &uuid(SIBLING_DEVICE)))
            .expect("sibling device read")
            .is_some()
    );
    // Replay, ratchet and outbox memory is purged.
    assert!(
        block_on(stores.get_stored_inbound(&replay_keys.message))
            .expect("replay read")
            .is_none()
    );
    assert!(!block_on(stores.has_ratchet_position(&replay_keys.position)).expect("position read"));
    assert!(
        block_on(stores.get_pending_send(&outbound.message_uuid))
            .expect("outbox read")
            .is_none()
    );

    // A second apply has no pending record to consume and leaves the applied state untouched.
    assert_missing_pending(block_on(stores.apply_rotation(OWNER, &applied)));
    assert_eq!(
        block_on(stores.get_revision_pin(OWNER)).expect("pin"),
        Some(applied.reset.revision_pin)
    );
}

#[test]
fn rotation_vault_is_owner_bound() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let identity = IdentityMaterial::new(0x11);
    let pending = pending_rotation(
        &identity,
        uuid(PREVIOUS_EPOCH),
        uuid(NEW_EPOCH),
        uuid(IDEMPOTENCY_KEY),
    );
    block_on(stores.put_pending_rotation(OWNER, &pending)).expect("own pending");

    assert_foreign(block_on(stores.get_pending_rotation(OTHER_OWNER)));
    assert_foreign(block_on(stores.put_pending_rotation(OTHER_OWNER, &pending)));
    assert_foreign(block_on(stores.clear_pending_rotation(OTHER_OWNER)));
    assert_foreign(block_on(
        stores.apply_rotation(OTHER_OWNER, &applied_rotation(&pending)),
    ));

    // The owner's record survived every foreign call.
    let kept = block_on(stores.get_pending_rotation(OWNER))
        .expect("read pending")
        .expect("pending rotation");
    assert_eq!(kept.new_key_epoch_id, pending.new_key_epoch_id);
    assert_eq!(kept.body, pending.body);
}

// ---------------------------------------------------------------------------
// Pending epoch bootstrap
// ---------------------------------------------------------------------------

#[test]
fn pending_bootstrap_round_trip_preserves_body_device_pin_and_material() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let identity = IdentityMaterial::new(0x51);
    let pending = pending_bootstrap(&identity, uuid(NEW_EPOCH), uuid(IDEMPOTENCY_KEY));

    assert!(
        block_on(stores.get_pending_bootstrap(OWNER))
            .expect("empty")
            .is_none()
    );
    block_on(stores.put_pending_bootstrap(OWNER, &pending)).expect("put pending");

    let got = block_on(stores.get_pending_bootstrap(OWNER))
        .expect("read pending")
        .expect("pending bootstrap");
    assert_eq!(got.new_key_epoch_id, pending.new_key_epoch_id);
    assert_eq!(got.idempotency_key, pending.idempotency_key);
    assert_eq!(got.body, pending.body);
    assert_eq!(got.new_device, pending.new_device);
    assert_eq!(got.revision_pin, pending.revision_pin);
    assert_eq!(got.backup_watermark, pending.backup_watermark);
    assert_eq!(
        got.epoch_material.key_epoch_id,
        pending.epoch_material.key_epoch_id
    );
    assert_eq!(
        got.epoch_material.root_key.as_bytes(),
        pending.epoch_material.root_key.as_bytes()
    );
    assert_eq!(
        got.epoch_material.ed25519_public_key,
        identity.ed25519_public_key
    );
    assert_eq!(
        got.epoch_material.ml_dsa_65_public_key,
        identity.ml_dsa_65_public_key
    );
    assert_eq!(
        got.epoch_material.ed25519_private_key(),
        identity.ed25519_private_key.as_slice()
    );
    assert_eq!(
        got.epoch_material.ml_dsa_65_private_key(),
        identity.ml_dsa_65_private_key.as_slice()
    );

    // The getter returned an independent copy: re-persisting the same pair with another body
    // rewrites the store but never the value already handed out.
    let mut replaced = pending_bootstrap(&identity, uuid(NEW_EPOCH), uuid(IDEMPOTENCY_KEY));
    replaced.body = json!({"userUuid": OWNER, "replaced": true});
    block_on(stores.put_pending_bootstrap(OWNER, &replaced)).expect("same pair re-persisted");
    assert_eq!(got.body, pending.body);
    assert_eq!(
        block_on(stores.get_pending_bootstrap(OWNER))
            .expect("re-read")
            .expect("pending bootstrap")
            .body,
        replaced.body
    );
}

#[test]
fn a_different_pending_bootstrap_is_refused_until_it_is_cleared() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let identity = IdentityMaterial::new(0x51);
    let first = pending_bootstrap(&identity, uuid(NEW_EPOCH), uuid(IDEMPOTENCY_KEY));
    block_on(stores.put_pending_bootstrap(OWNER, &first)).expect("first pending");

    let other_epoch = pending_bootstrap(&identity, uuid(SIBLING_EPOCH), uuid(IDEMPOTENCY_KEY));
    assert_bootstrap_mismatch(block_on(stores.put_pending_bootstrap(OWNER, &other_epoch)));

    let other_key = pending_bootstrap(&identity, uuid(NEW_EPOCH), uuid(OTHER_IDEMPOTENCY_KEY));
    assert_bootstrap_mismatch(block_on(stores.put_pending_bootstrap(OWNER, &other_key)));

    // Both refusals left the first record exactly as it was.
    let kept = block_on(stores.get_pending_bootstrap(OWNER))
        .expect("read pending")
        .expect("pending bootstrap");
    assert_eq!(kept.new_key_epoch_id, first.new_key_epoch_id);
    assert_eq!(kept.idempotency_key, first.idempotency_key);
    assert_eq!(kept.body, first.body);

    // The same `(newKeyEpochId, idempotencyKey)` pair may be re-persisted.
    block_on(stores.put_pending_bootstrap(OWNER, &first)).expect("same pair re-persisted");

    // A clear releases the slot for a different bootstrap.
    block_on(stores.clear_pending_bootstrap(OWNER)).expect("clear");
    assert!(
        block_on(stores.get_pending_bootstrap(OWNER))
            .expect("cleared")
            .is_none()
    );
    block_on(stores.put_pending_bootstrap(OWNER, &other_epoch)).expect("new pending after clear");
    let replaced = block_on(stores.get_pending_bootstrap(OWNER))
        .expect("read pending")
        .expect("pending bootstrap");
    assert_eq!(replaced.new_key_epoch_id, other_epoch.new_key_epoch_id);
}

#[test]
fn apply_bootstrap_without_a_pending_record_fails_closed() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let identity = IdentityMaterial::new(0x51);
    let pending = pending_bootstrap(&identity, uuid(NEW_EPOCH), uuid(IDEMPOTENCY_KEY));

    assert_missing_bootstrap(block_on(
        stores.apply_bootstrap(OWNER, &applied_bootstrap(&pending)),
    ));
    assert!(
        block_on(stores.get_pending_bootstrap(OWNER))
            .expect("read pending")
            .is_none()
    );
}

#[test]
fn apply_bootstrap_refuses_an_applied_record_that_differs_from_pending() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let identity = IdentityMaterial::new(0x51);
    let pending = pending_bootstrap(&identity, uuid(NEW_EPOCH), uuid(IDEMPOTENCY_KEY));
    block_on(stores.put_pending_bootstrap(OWNER, &pending)).expect("pending");

    let mut wrong_device = applied_bootstrap(&pending);
    wrong_device.new_device.device_uuid = uuid(PREVIOUS_DEVICE);
    assert_bootstrap_mismatch(block_on(stores.apply_bootstrap(OWNER, &wrong_device)));

    let mut wrong_pin = applied_bootstrap(&pending);
    wrong_pin.revision_pin = pin(uuid(NEW_EPOCH), 2);
    assert_bootstrap_mismatch(block_on(stores.apply_bootstrap(OWNER, &wrong_pin)));

    let mut wrong_watermark = applied_bootstrap(&pending);
    wrong_watermark.backup_watermark = watermark(uuid(NEW_EPOCH), 1);
    assert_bootstrap_mismatch(block_on(stores.apply_bootstrap(OWNER, &wrong_watermark)));

    // Every refusal left the pending record applicable.
    assert!(
        block_on(stores.get_pending_bootstrap(OWNER))
            .expect("read pending")
            .is_some()
    );
    block_on(stores.apply_bootstrap(OWNER, &applied_bootstrap(&pending)))
        .expect("apply after refusals");
    assert!(
        block_on(stores.get_pending_bootstrap(OWNER))
            .expect("read pending")
            .is_none()
    );
}

#[test]
fn apply_bootstrap_installs_a_fresh_history_and_purges_every_v2_memory() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let previous = uuid(PREVIOUS_EPOCH);
    let new_epoch = uuid(NEW_EPOCH);
    let sibling = uuid(SIBLING_EPOCH);
    let previous_device = device_record(
        uuid(PREVIOUS_DEVICE),
        previous,
        FscpV2StoredDeviceStatus::Active,
    );
    let sibling_device = device_record(
        uuid(SIBLING_DEVICE),
        sibling,
        FscpV2StoredDeviceStatus::Active,
    );
    let identity = IdentityMaterial::new(0x51);
    let bootstrap = pending_bootstrap(&identity, new_epoch, uuid(IDEMPOTENCY_KEY));
    let applied = applied_bootstrap(&bootstrap);
    let rotation = pending_rotation(
        &IdentityMaterial::new(0x11),
        previous,
        sibling,
        uuid(OTHER_IDEMPOTENCY_KEY),
    );
    let session = FscpV2SessionRecordV2 {
        session_id: "session-bootstrap".to_owned(),
        own_device_uuid: uuid(PREVIOUS_DEVICE),
        role: FscpV2SessionRole::Responder,
        state: json!({}),
        status: FscpV2SessionStatus::Ready,
        consecutive_key_mismatches: 0,
    };
    let replay_keys = InboundReplayKeysV2 {
        message: MessageReplayKeyV2::new(uuid(SOURCE_DEVICE), uuid(MESSAGE_UUID)),
        position: RatchetPositionV2 {
            session_id: "session-bootstrap".to_owned(),
            dh_public: [0x51; 32],
            n: 1,
        },
    };
    let outbound = PersistedOutboundSendV2 {
        message_uuid: uuid(MESSAGE_UUID),
        wire: "fscp2:pre-bootstrap".to_owned(),
        created_at: "2026-12-05T10:00:00.000Z".to_owned(),
        acknowledged: false,
    };

    // Pre-bootstrap memory: device records of two epochs, the sealed identity, a session, a
    // replay result (which also consumes a ratchet position), an outbox entry, the backup
    // pin/watermark and a pending rotation. All of it is stale after the bootstrap.
    block_on(stores.put_stored_inbound(&StoredInboundResultV2 {
        keys: replay_keys.clone(),
        padded_plaintext: "{}".to_owned(),
        plaintext_json: "{}".to_owned(),
        stored_at_unix_seconds: 1_700_000_000,
    }))
    .expect("seed replay");
    block_on(stores.put_pending_send(&outbound)).expect("seed outbox");
    block_on(stores.put_device_record(OWNER, &previous_device)).expect("seed previous device");
    block_on(stores.put_device_record(OWNER, &sibling_device)).expect("seed sibling device");
    block_on(stores.put_sealed_account_identity(
        OWNER,
        &previous,
        &SealedAccountIdentityV2::from_host_sealed(vec![7, 7, 7]),
    ))
    .expect("seed sealed identity");
    block_on(stores.put_session(OWNER, &session)).expect("seed session");
    block_on(stores.put_revision_pin(OWNER, &pin(previous, 4))).expect("seed pin");
    block_on(stores.put_watermark(OWNER, &watermark(previous, 3))).expect("seed watermark");
    block_on(stores.put_pending_rotation(OWNER, &rotation)).expect("seed pending rotation");
    block_on(stores.put_pending_bootstrap(OWNER, &bootstrap)).expect("seed pending bootstrap");

    block_on(stores.apply_bootstrap(OWNER, &applied)).expect("apply");

    // The persisted plan is consumed and the pending rotation goes with the wiped state.
    assert!(
        block_on(stores.get_pending_bootstrap(OWNER))
            .expect("read pending bootstrap")
            .is_none()
    );
    assert!(
        block_on(stores.get_pending_rotation(OWNER))
            .expect("read pending rotation")
            .is_none()
    );
    // Every earlier device record is gone; only the genesis device of the new history remains.
    assert!(
        block_on(stores.get_device_record(OWNER, &uuid(PREVIOUS_DEVICE)))
            .expect("previous device read")
            .is_none()
    );
    assert!(
        block_on(stores.get_device_record(OWNER, &uuid(SIBLING_DEVICE)))
            .expect("sibling device read")
            .is_none()
    );
    let installed = block_on(stores.get_device_record(OWNER, &uuid(BOOTSTRAP_DEVICE)))
        .expect("new device read")
        .expect("new device");
    assert_eq!(installed, applied.new_device);
    assert_eq!(installed.status, FscpV2StoredDeviceStatus::Active);
    // Sealed identity, sessions, replay, ratchet and outbox memory are purged.
    assert!(
        block_on(stores.get_sealed_account_identity(OWNER, &previous))
            .expect("sealed read")
            .is_none()
    );
    assert!(
        block_on(stores.get_session(OWNER, &session.session_id))
            .expect("session read")
            .is_none()
    );
    assert!(
        block_on(stores.get_stored_inbound(&replay_keys.message))
            .expect("replay read")
            .is_none()
    );
    assert!(!block_on(stores.has_ratchet_position(&replay_keys.position)).expect("position read"));
    assert!(
        block_on(stores.get_pending_send(&outbound.message_uuid))
            .expect("outbox read")
            .is_none()
    );
    // The initial pin and empty watermark of the new history replace the old backup state.
    assert_eq!(
        block_on(stores.get_revision_pin(OWNER)).expect("pin"),
        Some(applied.revision_pin)
    );
    assert_eq!(
        block_on(stores.get_watermark(OWNER)).expect("watermark"),
        Some(applied.backup_watermark)
    );

    // A second apply has no pending record to consume and leaves the applied state untouched.
    assert_missing_bootstrap(block_on(stores.apply_bootstrap(OWNER, &applied)));
    assert_eq!(
        block_on(stores.get_revision_pin(OWNER)).expect("pin"),
        Some(applied.revision_pin)
    );
}

#[test]
fn apply_rotation_clears_a_pending_bootstrap() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let previous = uuid(PREVIOUS_EPOCH);
    let new_epoch = uuid(NEW_EPOCH);
    let rotation = pending_rotation(
        &IdentityMaterial::new(0x11),
        previous,
        new_epoch,
        uuid(IDEMPOTENCY_KEY),
    );
    let bootstrap = pending_bootstrap(
        &IdentityMaterial::new(0x51),
        uuid(SIBLING_EPOCH),
        uuid(OTHER_IDEMPOTENCY_KEY),
    );
    block_on(stores.put_pending_rotation(OWNER, &rotation)).expect("pending rotation");
    block_on(stores.put_pending_bootstrap(OWNER, &bootstrap)).expect("pending bootstrap");

    block_on(stores.apply_rotation(OWNER, &applied_rotation(&rotation))).expect("apply rotation");

    assert!(
        block_on(stores.get_pending_bootstrap(OWNER))
            .expect("read pending bootstrap")
            .is_none()
    );
    assert_eq!(
        block_on(stores.get_revision_pin(OWNER)).expect("pin"),
        Some(rotation.reset.revision_pin)
    );
    assert_eq!(
        block_on(stores.get_watermark(OWNER)).expect("watermark"),
        Some(rotation.reset.backup_watermark)
    );
}

#[test]
fn bootstrap_vault_is_owner_bound() {
    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    let identity = IdentityMaterial::new(0x51);
    let pending = pending_bootstrap(&identity, uuid(NEW_EPOCH), uuid(IDEMPOTENCY_KEY));
    block_on(stores.put_pending_bootstrap(OWNER, &pending)).expect("own pending");

    assert_foreign(block_on(stores.get_pending_bootstrap(OTHER_OWNER)));
    assert_foreign(block_on(
        stores.put_pending_bootstrap(OTHER_OWNER, &pending),
    ));
    assert_foreign(block_on(stores.clear_pending_bootstrap(OTHER_OWNER)));
    assert_foreign(block_on(
        stores.apply_bootstrap(OTHER_OWNER, &applied_bootstrap(&pending)),
    ));

    // The owner's record survived every foreign call.
    let kept = block_on(stores.get_pending_bootstrap(OWNER))
        .expect("read pending")
        .expect("pending bootstrap");
    assert_eq!(kept.new_key_epoch_id, pending.new_key_epoch_id);
    assert_eq!(kept.body, pending.body);
}
