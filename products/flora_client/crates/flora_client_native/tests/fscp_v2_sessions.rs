#![cfg(feature = "fcs2")]

//! Native FCS-2 directed-session store (`src/fscp_v2.rs`) against the frozen
//! `flora-client-fscp::v2::FscpV2SessionStore` contract.
//!
//! Sessions are built from the deterministic §10.1 `state` object (same shape as
//! `flora_client_fscp/tests/v2_backup.rs::state_json`) through the real
//! `restore_session_from_ratchet_state_v2`, so the roundtrip exercises the actual
//! ratchet-state codec instead of a mock.
//!
//! The last section drives the native directed-session facade (`FCS2-5b`): two
//! owner-bound stores with imported material establish a PQXDH session, send one
//! real DM, open it, replay it and refuse a foreign epoch — every ciphertext and
//! signature is produced and checked by the kernel.

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    ActiveDeviceBundleV2, FscpV2EstablishedInboundSessionV2, FscpV2EstablishedOutboundSessionV2,
    FscpV2OutboundError, FscpV2OutboxStore, FscpV2ReceiveOutcomeV2, FscpV2ReplayStore,
    FscpV2SendError, FscpV2SessionError, FscpV2SessionRecordV2, FscpV2SessionRole,
    FscpV2SessionState, FscpV2SessionStatus, FscpV2SessionStore, FscpV2StoredDeviceRecord,
    FscpV2StoredDeviceStatus, HandshakeInputV2, OwnEnvelopeRecipientV2,
    recipient_entry_for_device_v2, restore_session_from_ratchet_state_v2, verify_dm_envelope_v2,
};
use flora_client_fscp::v2_backup::{BackupRevisionPinV2, BackupWatermarkV2};
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialV2, FscpV2MaterialSessionError,
    FscpV2OneTimePreKeyPartsV2,
};
use flora_client_fscp::v2_rotation::{
    BackupAccountIdentityKeysV2, FscpV2AppliedRotationV2, FscpV2PendingRotationV2,
    FscpV2RotationEpochMaterialV2, FscpV2RotationVault,
};
use flora_client_native::{
    NativeV2DeviceRef, NativeV2Handshake, NativeV2InboundSessionRequest, NativeV2ReceiveDmRequest,
    NativeV2SafetyIdentity, NativeV2SafetyNumberError, NativeV2SendAttemptOutcome,
    NativeV2SendDmRequest, NativeV2SendRecipient, NativeV2SendRetryAction,
    NativeV2SenderDeviceStatus, NativeV2SessionError, NativeV2StoreError, NativeV2Stores,
    safety_number_v2_hex,
};
use fscp_client::v2::{
    EpochRotationResetV2, PendingDeviceBundleV2, SafetyNumberError, encode_base64url_v2,
    inbound_replay_keys_v2,
};
use fscp_core::v2::conversation_uuid_dm_v2;
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::v2::{RootKey, X25519SecretKey};
use ml_dsa::Keypair as _;
use serde_json::{Value, json};
use uuid::Uuid;

const OWNER: &str = "11111111-1111-4111-8111-111111111111";
const OTHER_OWNER: &str = "33333333-3333-4333-8333-333333333333";
const PREVIOUS_EPOCH: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const NEW_EPOCH: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const SIBLING_EPOCH: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const NEW_DEVICE: &str = "d2222222-2222-4222-8222-222222222222";
const IDEMPOTENCY_KEY: &str = "12345678-1234-4234-8234-123456789abc";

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

// ---------------------------------------------------------------------------
// §10.1 state fixture
// ---------------------------------------------------------------------------

fn uuid(index: u32) -> Uuid {
    Uuid::parse_str(&format!("00000000-0000-4000-8000-{index:012x}")).expect("uuid")
}

fn named_uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("uuid")
}

fn bytes32(tag: u32) -> [u8; 32] {
    let mut bytes = [0_u8; 32];
    for (position, byte) in bytes.iter_mut().enumerate() {
        *byte = (tag as u8).wrapping_add(position as u8);
    }
    bytes
}

fn key32(tag: u32) -> String {
    encode_base64url_v2(&bytes32(tag))
}

fn state_json(skipped: usize, send_n: u64, recv_n: u64, tag: u32) -> Value {
    state_json_with_epochs(skipped, send_n, recv_n, tag, uuid(10), uuid(11))
}

fn state_json_with_epochs(
    skipped: usize,
    send_n: u64,
    recv_n: u64,
    tag: u32,
    initiator_epoch: Uuid,
    responder_epoch: Uuid,
) -> Value {
    let skipped_entries: Vec<Value> = (0..skipped)
        .map(|index| {
            json!({
                "dhPublic": key32(tag.wrapping_add(index as u32)),
                "n": index as u64,
                "messageKey": key32(tag.wrapping_mul(7).wrapping_add(index as u32)),
            })
        })
        .collect();
    // Restore re-derives the public half, so the fixture must carry the real
    // X25519 u-coordinate of `dhSelfPrivate` rather than a copy of its bytes.
    let dh_self_private = X25519SecretKey::from_bytes(bytes32(tag.wrapping_add(2)));
    json!({
        "version": 2,
        "sessionIdBase64Url": key32(tag),
        "initiatorDeviceUuid": uuid(1).to_string(),
        "initiatorKeyEpochId": initiator_epoch.to_string(),
        "responderKeyEpochId": responder_epoch.to_string(),
        "rootKey": key32(tag.wrapping_add(1)),
        "dhSelfPrivate": encode_base64url_v2(dh_self_private.as_bytes()),
        "dhSelfPublic": encode_base64url_v2(dh_self_private.public_key().as_bytes()),
        "dhPeerPublic": key32(tag.wrapping_add(3)),
        "sendChainKey": key32(tag.wrapping_add(4)),
        "recvChainKey": key32(tag.wrapping_add(5)),
        "sendN": send_n,
        "recvN": recv_n,
        "pn": 0,
        "skipped": skipped_entries,
    })
}

/// A live responder session restored from the deterministic §10.1 state.
fn restored_session(tag: u32) -> FscpV2SessionState {
    // The responder is any device other than the state's initiator device.
    restore_session_from_ratchet_state_v2(&state_json(1, 7, 3, tag), uuid(4)).expect("restored")
}

fn record_for(tag: u32) -> FscpV2SessionRecordV2 {
    FscpV2SessionRecordV2::from_session(uuid(4), &restored_session(tag)).expect("record")
}

/// A responder session (`own_device_uuid` = `uuid(4)`) whose own-side epoch is `epoch`.
fn responder_session(tag: u32, epoch: Uuid) -> FscpV2SessionRecordV2 {
    let state = state_json_with_epochs(1, 7, 3, tag, uuid(10), epoch);
    let session = restore_session_from_ratchet_state_v2(&state, uuid(4)).expect("restored");
    FscpV2SessionRecordV2::from_session(uuid(4), &session).expect("record")
}

/// An initiator session (`own_device_uuid` = `uuid(1)`) whose own-side epoch is `epoch`.
fn initiator_session(tag: u32, epoch: Uuid) -> FscpV2SessionRecordV2 {
    let state = state_json_with_epochs(1, 7, 3, tag, epoch, uuid(11));
    let session = restore_session_from_ratchet_state_v2(&state, uuid(1)).expect("restored");
    FscpV2SessionRecordV2::from_session(uuid(1), &session).expect("record")
}

// ---------------------------------------------------------------------------
// Rotation fixtures (same shape as `fscp_v2_vaults.rs`)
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

fn new_device_record(new_epoch: Uuid) -> FscpV2StoredDeviceRecord {
    FscpV2StoredDeviceRecord {
        device_uuid: named_uuid(NEW_DEVICE),
        key_epoch_id: new_epoch,
        status: FscpV2StoredDeviceStatus::Active,
        bundle: json!({
            "version": 2,
            "bundleRevision": 1,
            "deviceUuid": named_uuid(NEW_DEVICE).to_string(),
            "keyEpochId": new_epoch.to_string(),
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
) -> FscpV2PendingRotationV2 {
    FscpV2PendingRotationV2 {
        new_key_epoch_id: new_epoch,
        idempotency_key: named_uuid(IDEMPOTENCY_KEY),
        body: json!({
            "userUuid": OWNER,
            "previousPrimaryKeyEpochId": previous_epoch.to_string(),
            "newKeyEpochId": new_epoch.to_string(),
            "idempotencyKey": named_uuid(IDEMPOTENCY_KEY).to_string(),
            "keyBackup": {"backupRevision": 1, "epochSetRevision": 1},
        }),
        reset: EpochRotationResetV2 {
            previous_primary_key_epoch_id: previous_epoch,
            new_key_epoch_id: new_epoch,
            backup_watermark: watermark(new_epoch, 0),
            revision_pin: pin(new_epoch, 1),
        },
        new_device: new_device_record(new_epoch),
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

fn assert_missing_pending(result: Result<(), NativeV2StoreError>) {
    assert!(
        matches!(result, Err(NativeV2StoreError::MissingPendingRotation)),
        "expected MissingPendingRotation, got {result:?}"
    );
}

fn assert_pending_mismatch(result: Result<(), NativeV2StoreError>) {
    assert!(
        matches!(result, Err(NativeV2StoreError::PendingRotationMismatch)),
        "expected PendingRotationMismatch, got {result:?}"
    );
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn session_roundtrips_through_the_store() {
    let session = restored_session(0x20);
    let session_id = session.session_id().to_owned();
    let record = FscpV2SessionRecordV2::from_session(uuid(4), &session).expect("record");
    assert_eq!(record.session_id, session_id);

    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    block_on(stores.put_session(OWNER, &record)).expect("put");
    let loaded = block_on(stores.get_session(OWNER, &session_id))
        .expect("get")
        .expect("stored");
    assert_eq!(loaded, record);

    let restored = loaded.into_session().expect("into_session");
    assert_eq!(restored.session_id(), session_id);
    assert_eq!(restored.status(), FscpV2SessionStatus::Ready);
}

#[test]
fn mismatch_counter_survives_the_roundtrip() {
    let mut session = restored_session(0x22);
    assert_eq!(
        session.note_key_mismatch_suspect(),
        FscpV2SessionStatus::Ready
    );
    assert_eq!(session.consecutive_key_mismatches(), 1);
    let session_id = session.session_id().to_owned();
    let record = FscpV2SessionRecordV2::from_session(uuid(4), &session).expect("record");
    assert_eq!(record.consecutive_key_mismatches, 1);

    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    block_on(stores.put_session(OWNER, &record)).expect("put");
    let loaded = block_on(stores.get_session(OWNER, &session_id))
        .expect("get")
        .expect("stored");
    assert_eq!(loaded.consecutive_key_mismatches, 1);

    let restored = loaded.into_session().expect("into_session");
    assert_eq!(restored.consecutive_key_mismatches(), 1);
    assert_eq!(restored.status(), FscpV2SessionStatus::Ready);
}

#[test]
fn compromised_record_is_stored_verbatim_and_refused_on_restore() {
    let session = restored_session(0x24);
    let session_id = session.session_id().to_owned();
    let mut record = FscpV2SessionRecordV2::from_session(uuid(4), &session).expect("record");
    record.status = FscpV2SessionStatus::CompromisedLocal;

    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    block_on(stores.put_session(OWNER, &record)).expect("put");
    let loaded = block_on(stores.get_session(OWNER, &session_id))
        .expect("get")
        .expect("stored");
    assert_eq!(loaded.status, FscpV2SessionStatus::CompromisedLocal);
    assert!(loaded.into_session().is_err());
}

#[test]
fn owners_cannot_see_or_write_each_others_sessions() {
    let record_a = record_for(0x30);
    let record_b = record_for(0x40);
    let id_a = record_a.session_id.clone();
    let id_b = record_b.session_id.clone();

    let mut a = NativeV2Stores::new(OWNER).expect("store a");
    let mut b = NativeV2Stores::new(OTHER_OWNER).expect("store b");
    block_on(a.put_session(OWNER, &record_a)).expect("put a");
    block_on(b.put_session(OTHER_OWNER, &record_b)).expect("put b");

    assert!(
        block_on(a.get_session(OWNER, &id_a))
            .expect("get a")
            .is_some()
    );
    assert!(
        block_on(b.get_session(OTHER_OWNER, &id_b))
            .expect("get b")
            .is_some()
    );
    assert!(
        block_on(a.get_session(OWNER, &id_b))
            .expect("get a/b")
            .is_none()
    );
    assert!(
        block_on(b.get_session(OTHER_OWNER, &id_a))
            .expect("get b/a")
            .is_none()
    );

    let foreign_get = block_on(a.get_session(OTHER_OWNER, &id_b)).expect_err("foreign owner");
    assert!(matches!(foreign_get, NativeV2StoreError::ForeignOwner));
    let foreign_put = block_on(a.put_session(OTHER_OWNER, &record_b)).expect_err("foreign owner");
    assert!(matches!(foreign_put, NativeV2StoreError::ForeignOwner));
    let foreign_delete = block_on(b.delete_session(OWNER, &id_a)).expect_err("foreign owner");
    assert!(matches!(foreign_delete, NativeV2StoreError::ForeignOwner));
}

#[test]
fn delete_session_removes_the_record_and_missing_ids_are_a_no_op() {
    let record = record_for(0x50);
    let session_id = record.session_id.clone();

    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    block_on(stores.put_session(OWNER, &record)).expect("put");
    assert!(
        block_on(stores.get_session(OWNER, &session_id))
            .expect("get")
            .is_some()
    );

    block_on(stores.delete_session(OWNER, &session_id)).expect("delete");
    assert!(
        block_on(stores.get_session(OWNER, &session_id))
            .expect("get")
            .is_none()
    );

    block_on(stores.delete_session(OWNER, &session_id)).expect("delete missing");
}

#[test]
fn store_and_record_debug_are_redacted() {
    let state = state_json(0, 1, 0, 0x60);
    let dh_self_private = state["dhSelfPrivate"]
        .as_str()
        .expect("dhSelfPrivate")
        .to_owned();
    let root_key = state["rootKey"].as_str().expect("rootKey").to_owned();
    let session = restore_session_from_ratchet_state_v2(&state, uuid(4)).expect("restored");
    let record = FscpV2SessionRecordV2::from_session(uuid(4), &session).expect("record");

    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    block_on(stores.put_session(OWNER, &record)).expect("put");
    let stored = block_on(stores.get_session(OWNER, &record.session_id))
        .expect("get")
        .expect("stored");

    for rendered in [format!("{stores:?}"), format!("{stored:?}")] {
        assert!(!rendered.contains(&dh_self_private), "dhSelfPrivate leaked");
        assert!(!rendered.contains(&root_key), "rootKey leaked");
    }
}

// ---------------------------------------------------------------------------
// Rotation purge (FCS2-5b, finding 34-F1)
// ---------------------------------------------------------------------------

#[test]
fn rotation_drops_previous_epoch_sessions_and_keeps_other_epochs() {
    let previous = named_uuid(PREVIOUS_EPOCH);
    let sibling = named_uuid(SIBLING_EPOCH);
    let new_epoch = named_uuid(NEW_EPOCH);

    let previous_responder = responder_session(0x70, previous);
    let previous_initiator = initiator_session(0x72, previous);
    let sibling_responder = responder_session(0x74, sibling);
    let new_initiator = initiator_session(0x76, new_epoch);

    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    for record in [
        &previous_responder,
        &previous_initiator,
        &sibling_responder,
        &new_initiator,
    ] {
        block_on(stores.put_session(OWNER, record)).expect("seed session");
    }

    let identity = IdentityMaterial::new(0x11);
    let pending = pending_rotation(&identity, previous, new_epoch);
    block_on(stores.put_pending_rotation(OWNER, &pending)).expect("seed pending");
    block_on(stores.apply_rotation(OWNER, &applied_rotation(&pending))).expect("apply");

    for dropped in [&previous_responder, &previous_initiator] {
        assert!(
            block_on(stores.get_session(OWNER, &dropped.session_id))
                .expect("get dropped")
                .is_none(),
            "previous-epoch session {} survived the rotation",
            dropped.session_id
        );
    }
    for kept in [&sibling_responder, &new_initiator] {
        let loaded = block_on(stores.get_session(OWNER, &kept.session_id))
            .expect("get kept")
            .expect("session of another epoch must survive the rotation");
        assert_eq!(&loaded, kept);
    }
}

#[test]
fn rotation_drops_unclassifiable_session_records() {
    let previous = named_uuid(PREVIOUS_EPOCH);
    let new_epoch = named_uuid(NEW_EPOCH);

    let record_with_state = |session_id: &str, state: Value| FscpV2SessionRecordV2 {
        session_id: session_id.to_owned(),
        own_device_uuid: uuid(4),
        role: FscpV2SessionRole::Responder,
        state,
        status: FscpV2SessionStatus::Ready,
        consecutive_key_mismatches: 0,
    };
    // The store does not validate `state`, so these records can be seeded as-is.
    let missing_epochs = record_with_state(
        "malformed-missing-epochs",
        json!({"version": 2, "initiatorDeviceUuid": uuid(1).to_string()}),
    );
    let non_uuid_epoch = record_with_state(
        "malformed-non-uuid-epoch",
        json!({
            "version": 2,
            "initiatorDeviceUuid": uuid(1).to_string(),
            "initiatorKeyEpochId": uuid(10).to_string(),
            "responderKeyEpochId": "not-a-uuid",
        }),
    );
    let missing_direction = record_with_state(
        "malformed-missing-initiator-device",
        json!({"version": 2, "responderKeyEpochId": previous.to_string()}),
    );
    let kept = responder_session(0x78, named_uuid(SIBLING_EPOCH));

    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    for record in [&missing_epochs, &non_uuid_epoch, &missing_direction, &kept] {
        block_on(stores.put_session(OWNER, record)).expect("seed session");
    }

    let identity = IdentityMaterial::new(0x11);
    let pending = pending_rotation(&identity, previous, new_epoch);
    block_on(stores.put_pending_rotation(OWNER, &pending)).expect("seed pending");
    block_on(stores.apply_rotation(OWNER, &applied_rotation(&pending))).expect("apply");

    for dropped in [&missing_epochs, &non_uuid_epoch, &missing_direction] {
        assert!(
            block_on(stores.get_session(OWNER, &dropped.session_id))
                .expect("get dropped")
                .is_none(),
            "un-classifiable session {} survived the rotation",
            dropped.session_id
        );
    }
    let loaded = block_on(stores.get_session(OWNER, &kept.session_id))
        .expect("get kept")
        .expect("a classified session of another epoch must survive the rotation");
    assert_eq!(loaded, kept);
}

#[test]
fn failed_apply_rotation_leaves_sessions_untouched() {
    let previous = named_uuid(PREVIOUS_EPOCH);
    let new_epoch = named_uuid(NEW_EPOCH);
    let previous_record = responder_session(0x80, previous);
    let sibling_record = responder_session(0x82, named_uuid(SIBLING_EPOCH));

    let mut stores = NativeV2Stores::new(OWNER).expect("store");
    for record in [&previous_record, &sibling_record] {
        block_on(stores.put_session(OWNER, record)).expect("seed session");
    }

    let identity = IdentityMaterial::new(0x11);
    let pending = pending_rotation(&identity, previous, new_epoch);
    let applied = applied_rotation(&pending);

    // No rotation was persisted yet.
    assert_missing_pending(block_on(stores.apply_rotation(OWNER, &applied)));

    block_on(stores.put_pending_rotation(OWNER, &pending)).expect("seed pending");
    let mut wrong_epoch = applied_rotation(&pending);
    wrong_epoch.reset = EpochRotationResetV2 {
        new_key_epoch_id: named_uuid(SIBLING_EPOCH),
        ..pending.reset
    };
    assert_pending_mismatch(block_on(stores.apply_rotation(OWNER, &wrong_epoch)));

    for record in [&previous_record, &sibling_record] {
        let loaded = block_on(stores.get_session(OWNER, &record.session_id))
            .expect("get survived")
            .expect("a failed apply must not touch sessions");
        assert_eq!(&loaded, record);
    }
}

// ---------------------------------------------------------------------------
// Native directed-session facade (FCS2-5b)
// ---------------------------------------------------------------------------

const SESSION_A_USER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const SESSION_A_DEVICE: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaab";
const SESSION_A_EPOCH: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaac";
const SESSION_A_SIGNED_PRE_KEY: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaad";

const SESSION_B_USER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const SESSION_B_DEVICE: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbc";
const SESSION_B_EPOCH: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbd";
const SESSION_B_SIGNED_PRE_KEY: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbe";
const SESSION_B_ONE_TIME_PRE_KEY: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbf";

const SESSION_CREATED_AT: &str = "2026-12-04T09:10:11.012Z";
const SESSION_RECEIVED_AT: i64 = 1_765_000_000;
const SESSION_MESSAGE_UUID: &str = "0192f3a4-5b6c-7d8e-9f01-0000000006a0";
const SESSION_SECOND_MESSAGE_UUID: &str = "0192f3a4-5b6c-7d8e-9f01-0000000006a1";

const A_IDENTITY_DH_SECRET: &[u8] = &[0x21; 32];
const A_SIGNING_ED25519_SEED: &[u8] = &[0x22; 32];
const A_SIGNING_ML_DSA_SEED: &[u8] = &[0x23; 32];
const A_SIGNED_PRE_KEY_DH_SECRET: &[u8] = &[0x24; 32];
const A_SIGNED_PRE_KEY_ML_KEM_SEED: &[u8] = &[0x25; 64];
const A_ACCOUNT_ED25519_SEED: &[u8] = &[0x26; 32];
const A_ACCOUNT_ML_DSA_SEED: &[u8] = &[0x27; 32];

const B_IDENTITY_DH_SECRET: &[u8] = &[0x31; 32];
const B_SIGNING_ED25519_SEED: &[u8] = &[0x32; 32];
const B_SIGNING_ML_DSA_SEED: &[u8] = &[0x33; 32];
const B_SIGNED_PRE_KEY_DH_SECRET: &[u8] = &[0x34; 32];
const B_SIGNED_PRE_KEY_ML_KEM_SEED: &[u8] = &[0x35; 64];
const B_ACCOUNT_ED25519_SEED: &[u8] = &[0x36; 32];
const B_ACCOUNT_ML_DSA_SEED: &[u8] = &[0x37; 32];
const B_ONE_TIME_DH_SECRET: &[u8] = &[0x38; 32];
const B_ONE_TIME_ML_KEM_SEED: &[u8] = &[0x39; 64];

fn session_a_user() -> Uuid {
    named_uuid(SESSION_A_USER)
}

fn session_a_device() -> Uuid {
    named_uuid(SESSION_A_DEVICE)
}

fn session_a_epoch() -> Uuid {
    named_uuid(SESSION_A_EPOCH)
}

fn session_b_user() -> Uuid {
    named_uuid(SESSION_B_USER)
}

fn session_b_device() -> Uuid {
    named_uuid(SESSION_B_DEVICE)
}

fn import_a(store: &NativeV2Stores) -> Arc<FscpV2DeviceMaterialV2> {
    store
        .import_device_material(FscpV2DeviceMaterialPartsV2 {
            user_uuid: session_a_user(),
            device_uuid: session_a_device(),
            key_epoch_id: session_a_epoch(),
            signed_pre_key_id: named_uuid(SESSION_A_SIGNED_PRE_KEY),
            identity_dh_secret_key: A_IDENTITY_DH_SECRET,
            signing_ed25519_secret_key: A_SIGNING_ED25519_SEED,
            signing_ml_dsa_65_seed: A_SIGNING_ML_DSA_SEED,
            signed_pre_key_dh_secret_key: A_SIGNED_PRE_KEY_DH_SECRET,
            signed_pre_key_ml_kem_seed: A_SIGNED_PRE_KEY_ML_KEM_SEED,
            one_time_pre_keys: &[],
            account_identity_ed25519_secret_key: A_ACCOUNT_ED25519_SEED,
            account_identity_ml_dsa_65_seed: A_ACCOUNT_ML_DSA_SEED,
            preview_key: None,
        })
        .expect("initiator material")
}

fn import_b(store: &NativeV2Stores) -> Arc<FscpV2DeviceMaterialV2> {
    let one_time_pre_keys = [FscpV2OneTimePreKeyPartsV2 {
        pre_key_id: named_uuid(SESSION_B_ONE_TIME_PRE_KEY),
        dh_secret_key: B_ONE_TIME_DH_SECRET,
        ml_kem_seed: B_ONE_TIME_ML_KEM_SEED,
    }];
    store
        .import_device_material(FscpV2DeviceMaterialPartsV2 {
            user_uuid: session_b_user(),
            device_uuid: session_b_device(),
            key_epoch_id: named_uuid(SESSION_B_EPOCH),
            signed_pre_key_id: named_uuid(SESSION_B_SIGNED_PRE_KEY),
            identity_dh_secret_key: B_IDENTITY_DH_SECRET,
            signing_ed25519_secret_key: B_SIGNING_ED25519_SEED,
            signing_ml_dsa_65_seed: B_SIGNING_ML_DSA_SEED,
            signed_pre_key_dh_secret_key: B_SIGNED_PRE_KEY_DH_SECRET,
            signed_pre_key_ml_kem_seed: B_SIGNED_PRE_KEY_ML_KEM_SEED,
            one_time_pre_keys: &one_time_pre_keys,
            account_identity_ed25519_secret_key: B_ACCOUNT_ED25519_SEED,
            account_identity_ml_dsa_65_seed: B_ACCOUNT_ML_DSA_SEED,
            preview_key: None,
        })
        .expect("responder material")
}

/// Two owner-bound stores, each holding the material of one end of the DM.
struct Endpoints {
    store_a: NativeV2Stores,
    store_b: NativeV2Stores,
    material_a: Arc<FscpV2DeviceMaterialV2>,
    material_b: Arc<FscpV2DeviceMaterialV2>,
}

impl Endpoints {
    fn new() -> Self {
        let store_a = NativeV2Stores::new(SESSION_A_USER).expect("initiator store");
        let store_b = NativeV2Stores::new(SESSION_B_USER).expect("responder store");
        let material_a = import_a(&store_a);
        let material_b = import_b(&store_b);
        Self {
            store_a,
            store_b,
            material_a,
            material_b,
        }
    }

    fn initiator_ref(&self) -> NativeV2DeviceRef {
        NativeV2DeviceRef {
            user_uuid: self.material_a.user_uuid(),
            device_uuid: self.material_a.device_uuid(),
            device_key_id: self.material_a.device_key_id(),
        }
    }

    fn responder_ref(&self) -> NativeV2DeviceRef {
        NativeV2DeviceRef {
            user_uuid: self.material_b.user_uuid(),
            device_uuid: self.material_b.device_uuid(),
            device_key_id: self.material_b.device_key_id(),
        }
    }

    fn own_responder(&self) -> OwnEnvelopeRecipientV2 {
        OwnEnvelopeRecipientV2 {
            user_uuid: self.material_b.user_uuid(),
            device_uuid: self.material_b.device_uuid(),
            device_key_id: self.material_b.device_key_id(),
        }
    }

    fn responder_bundle(&self) -> Value {
        self.material_b
            .active_device_bundle()
            .expect("responder active bundle")
    }

    /// Active-bundle copy the sender attaches to a handshake-bearing envelope.
    /// A publishes no one-time pre-keys, so its bundle already carries
    /// `oneTimePreKeys: []`.
    fn initiator_bundle(&self) -> Value {
        self.material_a
            .active_device_bundle()
            .expect("initiator active bundle")
    }
}

/// Encode the kernel handshake back into the wire DTO, so the tests exercise the
/// native decode path instead of copying the struct through.
fn handshake_dto(handshake: &HandshakeInputV2) -> NativeV2Handshake {
    NativeV2Handshake {
        recipient_device_key_id: handshake.recipient_device_key_id,
        recipient_signed_pre_key_id: handshake.recipient_signed_pre_key_id,
        recipient_one_time_pre_key_id: handshake.recipient_one_time_pre_key_id,
        ephemeral_public_key_base64_url: encode_base64url_v2(
            handshake.ephemeral_public_key.as_bytes(),
        ),
        ml_kem_ciphertext_base64_url: encode_base64url_v2(&handshake.ml_kem_ciphertext),
    }
}

fn sent_plaintext() -> Value {
    json!({
        "type": "blocks",
        "version": 2,
        "blocks": [{"kind": "text", "body": "FCS-2 directed session on the native facade"}],
        "clientCreatedAt": SESSION_CREATED_AT,
        "frankingKeyBase64Url": null,
    })
}

fn send_request(
    endpoints: &Endpoints,
    established: &FscpV2EstablishedOutboundSessionV2,
    key_epoch_id: Uuid,
    plaintext: &Value,
) -> NativeV2SendDmRequest {
    NativeV2SendDmRequest {
        conversation_uuid: conversation_uuid_dm_v2(&session_a_user(), &session_b_user()),
        key_epoch_id,
        message_uuid: named_uuid(SESSION_MESSAGE_UUID),
        message_key_id: named_uuid(SESSION_MESSAGE_UUID),
        sender_user_uuid: session_a_user(),
        sender_device_uuid: session_a_device(),
        created_at: SESSION_CREATED_AT.to_owned(),
        plaintext: plaintext.clone(),
        recipients: vec![NativeV2SendRecipient {
            user_uuid: session_b_user(),
            device_uuid: session_b_device(),
            recipient_device_key_id: endpoints.material_b.device_key_id(),
            session_id: established.session_id.clone(),
            handshake: Some(handshake_dto(&established.handshake)),
        }],
        sender_device_key_bundle: Some(endpoints.initiator_bundle()),
        frank_tag_base64_url: None,
        sender_devices: vec![endpoints.initiator_ref()],
        receiver_devices: vec![endpoints.responder_ref()],
        sender_other_epoch_devices: Vec::new(),
    }
}

fn receive_request(wire: &str) -> NativeV2ReceiveDmRequest {
    NativeV2ReceiveDmRequest {
        wire: wire.to_owned(),
        sender_user_uuid: session_a_user(),
        sender_device_uuid: session_a_device(),
        sender_device_status: NativeV2SenderDeviceStatus::Active,
        sender_epoch_current: true,
        sender_bundle_revision_retained: true,
        received_at_unix_seconds: SESSION_RECEIVED_AT,
    }
}

/// The handshake and ratchet key as they actually appear on the wire.
struct WireFacts {
    handshake: NativeV2Handshake,
    received_session_id: String,
    ratchet_dh_public_key_base64_url: String,
}

fn parse_wire(wire: &str, own: &OwnEnvelopeRecipientV2) -> WireFacts {
    let verified = verify_dm_envelope_v2(wire).expect("verified envelope");
    let recipient =
        recipient_entry_for_device_v2(verified.envelope(), own).expect("recipient entry");
    let handshake = recipient.handshake.as_ref().expect("handshake block");
    WireFacts {
        handshake: NativeV2Handshake {
            recipient_device_key_id: handshake.recipient_device_key_id,
            recipient_signed_pre_key_id: handshake.recipient_signed_pre_key_id,
            recipient_one_time_pre_key_id: handshake.recipient_one_time_pre_key_id,
            ephemeral_public_key_base64_url: handshake.ephemeral_public_key_base64_url.clone(),
            ml_kem_ciphertext_base64_url: handshake.kem_ciphertext_base64_url.clone(),
        },
        received_session_id: handshake.session_id_base64_url.clone(),
        ratchet_dh_public_key_base64_url: recipient.ratchet_header.dh_public_base64_url.clone(),
    }
}

struct Conversation {
    endpoints: Endpoints,
    established: FscpV2EstablishedOutboundSessionV2,
    answered: FscpV2EstablishedInboundSessionV2,
    facts: WireFacts,
    wire: String,
    outcome: FscpV2ReceiveOutcomeV2,
    plaintext: Value,
}

fn run_conversation(one_time_pre_key: Option<&str>) -> Conversation {
    let mut endpoints = Endpoints::new();
    let bundle = endpoints.responder_bundle();
    let established = block_on(
        endpoints
            .store_a
            .establish_outbound_session(&bundle, one_time_pre_key),
    )
    .expect("outbound establishment");

    let plaintext = sent_plaintext();
    let request = send_request(&endpoints, &established, session_a_epoch(), &plaintext);
    let sent = block_on(endpoints.store_a.send_dm(request)).expect("send");
    let wire = sent.built.wire;

    let own = endpoints.own_responder();
    let facts = parse_wire(&wire, &own);
    let sender_identity =
        encode_base64url_v2(endpoints.material_a.identity_dh_public_key().as_bytes());
    let answered = block_on(endpoints.store_b.establish_inbound_session(
        NativeV2InboundSessionRequest {
            sender_user_uuid: session_a_user(),
            sender_device_uuid: session_a_device(),
            sender_key_epoch_id: session_a_epoch(),
            sender_identity_dh_public_key_base64_url: &sender_identity,
            handshake: &facts.handshake,
            received_session_id: &facts.received_session_id,
            initiator_ratchet_dh_public_key_base64_url: &facts.ratchet_dh_public_key_base64_url,
        },
    ))
    .expect("inbound establishment");

    let outcome = block_on(endpoints.store_b.receive_dm(receive_request(&wire))).expect("receive");

    Conversation {
        endpoints,
        established,
        answered,
        facts,
        wire,
        outcome,
        plaintext,
    }
}

#[test]
fn outbound_establishment_persists_and_a_second_call_derives_a_new_session() {
    let mut endpoints = Endpoints::new();
    let bundle = endpoints.responder_bundle();
    let one_time_pre_key = named_uuid(SESSION_B_ONE_TIME_PRE_KEY).to_string();

    let first = block_on(
        endpoints
            .store_a
            .establish_outbound_session(&bundle, Some(&one_time_pre_key)),
    )
    .expect("first establishment");
    assert_eq!(
        first.handshake.recipient_one_time_pre_key_id,
        Some(named_uuid(SESSION_B_ONE_TIME_PRE_KEY))
    );

    // A fresh ephemeral means a new transcript, so a repeated call derives and
    // stores a new session instead of resetting the stored one.
    let second = block_on(
        endpoints
            .store_a
            .establish_outbound_session(&bundle, Some(&one_time_pre_key)),
    )
    .expect("second establishment");
    assert_ne!(first.session_id, second.session_id);

    let stored = block_on(
        endpoints
            .store_a
            .get_session(endpoints.store_a.owner_norm(), &first.session_id),
    )
    .expect("session read")
    .expect("the first session stays stored");
    assert_eq!(stored.session_id, first.session_id);
}

#[test]
fn the_first_dm_carries_the_handshake_and_the_responder_opens_it() {
    let one_time_pre_key = named_uuid(SESSION_B_ONE_TIME_PRE_KEY).to_string();
    let conversation = run_conversation(Some(&one_time_pre_key));

    assert_eq!(
        conversation.facts.handshake.recipient_one_time_pre_key_id,
        Some(named_uuid(SESSION_B_ONE_TIME_PRE_KEY)),
        "the one-time pre-key path is the announced one"
    );
    assert_eq!(
        conversation.established.session_id,
        conversation.answered.session_id
    );
    assert_eq!(
        conversation.facts.received_session_id,
        conversation.established.session_id
    );

    match &conversation.outcome {
        FscpV2ReceiveOutcomeV2::Opened(opened) => {
            let decoded: Value =
                serde_json::from_str(&opened.opened.plaintext_json).expect("plaintext json");
            assert_eq!(decoded, conversation.plaintext);
            assert_eq!(
                opened.opened.recipient.ratchet_header.session_id_base64_url,
                conversation.established.session_id
            );
        }
        other => panic!("expected Opened, got {other:?}"),
    }
}

#[test]
fn the_first_inbound_dm_answers_the_handshake_without_a_prior_session() {
    let mut endpoints = Endpoints::new();
    let bundle = endpoints.responder_bundle();
    let established = block_on(
        endpoints
            .store_a
            .establish_outbound_session(&bundle, Some(SESSION_B_ONE_TIME_PRE_KEY)),
    )
    .expect("outbound establishment");

    let plaintext = sent_plaintext();
    let request = send_request(&endpoints, &established, session_a_epoch(), &plaintext);
    let sent = block_on(endpoints.store_a.send_dm(request)).expect("send");
    let wire = sent.built.wire;

    // B never calls `establish_inbound_session`: the facade answers the wire's handshake itself.
    let opened = match block_on(endpoints.store_b.receive_dm(receive_request(&wire)))
        .expect("first-contact receive")
    {
        FscpV2ReceiveOutcomeV2::Opened(opened) => opened,
        other => panic!("expected Opened on first contact, got {other:?}"),
    };
    let decoded: Value =
        serde_json::from_str(&opened.opened.plaintext_json).expect("plaintext json");
    assert_eq!(decoded, plaintext);
    assert_eq!(
        opened.opened.recipient.ratchet_header.session_id_base64_url,
        established.session_id
    );

    // The responder session now exists under the announced id.
    let stored_session = block_on(
        endpoints
            .store_b
            .get_session(endpoints.store_b.owner_norm(), &established.session_id),
    )
    .expect("session read")
    .expect("the answered session is stored");
    assert_eq!(stored_session.session_id, established.session_id);

    // The first call recorded the accepted wire exactly once: the stored result is the one the
    // open reported and the ratchet position is marked consumed.
    let own = endpoints.own_responder();
    let keys = inbound_replay_keys_v2(&wire, &own).expect("replay keys");
    let stored_result = block_on(endpoints.store_b.get_stored_inbound(&keys.message))
        .expect("stored read")
        .expect("the opened wire is recorded");
    assert_eq!(stored_result, opened.stored);
    assert!(
        block_on(endpoints.store_b.has_ratchet_position(&keys.position)).expect("position read"),
        "the consumed ratchet position is recorded"
    );

    // An exact replay returns the stored result instead of opening twice.
    let replay = block_on(endpoints.store_b.receive_dm(receive_request(&wire))).expect("replay");
    assert!(
        matches!(replay, FscpV2ReceiveOutcomeV2::Stored(_)),
        "an exact replay must return the stored result, got {replay:?}"
    );

    // The stored session opens a follow-up send that carries neither a handshake nor its bundle.
    let mut second_request = send_request(&endpoints, &established, session_a_epoch(), &plaintext);
    second_request.message_uuid = named_uuid(SESSION_SECOND_MESSAGE_UUID);
    second_request.message_key_id = named_uuid(SESSION_SECOND_MESSAGE_UUID);
    second_request.recipients[0].handshake = None;
    second_request.sender_device_key_bundle = None;
    let second_wire = block_on(endpoints.store_a.send_dm(second_request))
        .expect("follow-up send")
        .built
        .wire;
    let follow_up = block_on(endpoints.store_b.receive_dm(receive_request(&second_wire)))
        .expect("follow-up receive");
    assert!(
        matches!(follow_up, FscpV2ReceiveOutcomeV2::Opened(_)),
        "the answered session opens a send without a handshake, got {follow_up:?}"
    );
}

#[test]
fn a_handshake_send_without_a_host_bundle_uses_the_stored_envelope_copy() {
    let one_time_pre_key = named_uuid(SESSION_B_ONE_TIME_PRE_KEY).to_string();
    let mut endpoints = Endpoints::new();
    let bundle = endpoints.responder_bundle();
    let established = block_on(
        endpoints
            .store_a
            .establish_outbound_session(&bundle, Some(&one_time_pre_key)),
    )
    .expect("outbound establishment");

    // The host passes no bundle: the store's own material supplies the envelope copy.
    let plaintext = sent_plaintext();
    let mut request = send_request(&endpoints, &established, session_a_epoch(), &plaintext);
    request.sender_device_key_bundle = None;
    let wire = block_on(endpoints.store_a.send_dm(request))
        .expect("send")
        .built
        .wire;

    // The wire carries the §3.3 copy: the sender's own bundle with an empty pool.
    let verified = verify_dm_envelope_v2(&wire).expect("verified envelope");
    let envelope_bundle = verified
        .envelope()
        .sender_device_key_bundle
        .as_ref()
        .expect("a handshake-bearing wire carries the sender bundle");
    assert_eq!(
        envelope_bundle["oneTimePreKeys"],
        json!([]),
        "the envelope copy carries no one-time pre-keys"
    );
    assert_eq!(
        envelope_bundle["deviceUuid"],
        json!(endpoints.material_a.device_uuid().to_string())
    );
    assert_eq!(
        envelope_bundle["deviceKeyId"],
        json!(endpoints.material_a.device_key_id().to_string())
    );

    // B answers the handshake and opens the first-contact wire.
    let own = endpoints.own_responder();
    let facts = parse_wire(&wire, &own);
    let sender_identity =
        encode_base64url_v2(endpoints.material_a.identity_dh_public_key().as_bytes());
    block_on(
        endpoints
            .store_b
            .establish_inbound_session(NativeV2InboundSessionRequest {
                sender_user_uuid: session_a_user(),
                sender_device_uuid: session_a_device(),
                sender_key_epoch_id: session_a_epoch(),
                sender_identity_dh_public_key_base64_url: &sender_identity,
                handshake: &facts.handshake,
                received_session_id: &facts.received_session_id,
                initiator_ratchet_dh_public_key_base64_url: &facts.ratchet_dh_public_key_base64_url,
            }),
    )
    .expect("inbound establishment");
    match block_on(endpoints.store_b.receive_dm(receive_request(&wire))).expect("receive") {
        FscpV2ReceiveOutcomeV2::Opened(opened) => {
            let decoded: Value =
                serde_json::from_str(&opened.opened.plaintext_json).expect("plaintext json");
            assert_eq!(decoded, plaintext);
        }
        other => panic!("expected Opened, got {other:?}"),
    }

    // A send without a handshake keeps the host's absent bundle and the wire carries null.
    let mut follow_up = send_request(&endpoints, &established, session_a_epoch(), &plaintext);
    follow_up.message_uuid = named_uuid(SESSION_SECOND_MESSAGE_UUID);
    follow_up.message_key_id = named_uuid(SESSION_SECOND_MESSAGE_UUID);
    follow_up.recipients[0].handshake = None;
    follow_up.sender_device_key_bundle = None;
    let follow_up_wire = block_on(endpoints.store_a.send_dm(follow_up))
        .expect("follow-up send")
        .built
        .wire;
    let follow_up_envelope = verify_dm_envelope_v2(&follow_up_wire).expect("verified follow-up");
    assert!(
        follow_up_envelope
            .envelope()
            .sender_device_key_bundle
            .is_none(),
        "a send without a handshake carries no sender bundle"
    );
}

#[test]
fn a_handshake_send_without_a_bundle_fails_closed_on_a_foreign_device_or_epoch() {
    let mut endpoints = Endpoints::new();
    let bundle = endpoints.responder_bundle();
    let established = block_on(endpoints.store_a.establish_outbound_session(&bundle, None))
        .expect("outbound establishment");
    let plaintext = sent_plaintext();
    let message_uuid = named_uuid(SESSION_MESSAGE_UUID);

    // The request names another device than the stored material.
    let mut foreign_device = send_request(&endpoints, &established, session_a_epoch(), &plaintext);
    foreign_device.sender_device_key_bundle = None;
    foreign_device.sender_device_uuid = named_uuid(NEW_DEVICE);
    let error = block_on(endpoints.store_a.send_dm(foreign_device)).expect_err("device guard");
    assert!(
        matches!(error, NativeV2SessionError::Malformed("senderDeviceUuid")),
        "expected Malformed(senderDeviceUuid), got {error:?}"
    );
    assert!(
        block_on(endpoints.store_a.get_pending_send(&message_uuid))
            .expect("outbox read")
            .is_none(),
        "a refused send persists no wire"
    );

    // The request names another epoch than the stored material.
    let mut foreign_epoch = send_request(&endpoints, &established, session_a_epoch(), &plaintext);
    foreign_epoch.sender_device_key_bundle = None;
    foreign_epoch.key_epoch_id = named_uuid(SESSION_B_EPOCH);
    let error = block_on(endpoints.store_a.send_dm(foreign_epoch)).expect_err("epoch guard");
    assert!(
        matches!(error, NativeV2SessionError::Malformed("keyEpochId")),
        "expected Malformed(keyEpochId), got {error:?}"
    );
    assert!(
        block_on(endpoints.store_a.get_pending_send(&message_uuid))
            .expect("outbox read")
            .is_none(),
        "a refused send persists no wire"
    );
}

#[test]
fn an_exact_replay_returns_the_stored_result() {
    let one_time_pre_key = named_uuid(SESSION_B_ONE_TIME_PRE_KEY).to_string();
    let mut conversation = run_conversation(Some(&one_time_pre_key));

    let replay = block_on(
        conversation
            .endpoints
            .store_b
            .receive_dm(receive_request(&conversation.wire)),
    )
    .expect("replay");
    assert!(
        matches!(replay, FscpV2ReceiveOutcomeV2::Stored(_)),
        "an exact replay must return the stored result, got {replay:?}"
    );
}

#[test]
fn the_signed_pre_key_fallback_opens_without_a_one_time_pre_key() {
    let conversation = run_conversation(None);

    assert!(
        conversation
            .facts
            .handshake
            .recipient_one_time_pre_key_id
            .is_none(),
        "the fallback handshake names no one-time pre-key"
    );
    match &conversation.outcome {
        FscpV2ReceiveOutcomeV2::Opened(opened) => {
            let decoded: Value =
                serde_json::from_str(&opened.opened.plaintext_json).expect("plaintext json");
            assert_eq!(decoded, conversation.plaintext);
        }
        other => panic!("expected Opened, got {other:?}"),
    }
}

#[test]
fn a_send_with_a_foreign_epoch_is_refused() {
    let mut endpoints = Endpoints::new();
    let bundle = endpoints.responder_bundle();
    let established = block_on(endpoints.store_a.establish_outbound_session(&bundle, None))
        .expect("outbound establishment");

    // The stored session belongs to A's epoch; the envelope claims B's epoch.
    let request = send_request(
        &endpoints,
        &established,
        named_uuid(SESSION_B_EPOCH),
        &sent_plaintext(),
    );
    let error = block_on(endpoints.store_a.send_dm(request)).expect_err("epoch guard");
    assert!(
        matches!(
            error,
            NativeV2SessionError::Send(FscpV2SendError::EpochMismatch { .. })
        ),
        "expected EpochMismatch through Send, got {error:?}"
    );
}

#[test]
fn a_redelivered_handshake_is_refused_with_session_already_exists() {
    let one_time_pre_key = named_uuid(SESSION_B_ONE_TIME_PRE_KEY).to_string();
    let mut conversation = run_conversation(Some(&one_time_pre_key));
    let sender_identity = encode_base64url_v2(
        conversation
            .endpoints
            .material_a
            .identity_dh_public_key()
            .as_bytes(),
    );

    let error = block_on(conversation.endpoints.store_b.establish_inbound_session(
        NativeV2InboundSessionRequest {
            sender_user_uuid: session_a_user(),
            sender_device_uuid: session_a_device(),
            sender_key_epoch_id: session_a_epoch(),
            sender_identity_dh_public_key_base64_url: &sender_identity,
            handshake: &conversation.facts.handshake,
            received_session_id: &conversation.facts.received_session_id,
            initiator_ratchet_dh_public_key_base64_url:
                &conversation.facts.ratchet_dh_public_key_base64_url,
        },
    ))
    .expect_err("a redelivered handshake must not reset the ratchet");
    assert!(
        matches!(
            error,
            NativeV2SessionError::Session(FscpV2MaterialSessionError::Session(
                FscpV2SessionError::SessionAlreadyExists { .. }
            ))
        ),
        "expected SessionAlreadyExists through Session, got {error:?}"
    );
}

#[test]
fn a_store_without_material_refuses_every_session_operation() {
    let mut empty = NativeV2Stores::new(SESSION_A_USER).expect("store");
    let endpoints = Endpoints::new();
    let bundle = endpoints.responder_bundle();

    let error = block_on(empty.establish_outbound_session(&bundle, None)).expect_err("no material");
    assert!(
        matches!(error, NativeV2SessionError::MissingDeviceMaterial),
        "expected MissingDeviceMaterial, got {error:?}"
    );

    let error = block_on(empty.send_dm(empty_send_request())).expect_err("no material");
    assert!(
        matches!(error, NativeV2SessionError::MissingDeviceMaterial),
        "expected MissingDeviceMaterial, got {error:?}"
    );

    let error =
        block_on(empty.receive_dm(receive_request("fscp2:not-a-wire"))).expect_err("no material");
    assert!(
        matches!(error, NativeV2SessionError::MissingDeviceMaterial),
        "expected MissingDeviceMaterial, got {error:?}"
    );

    let handshake = NativeV2Handshake {
        recipient_device_key_id: Uuid::nil(),
        recipient_signed_pre_key_id: Uuid::nil(),
        recipient_one_time_pre_key_id: None,
        ephemeral_public_key_base64_url: String::new(),
        ml_kem_ciphertext_base64_url: String::new(),
    };
    let error = block_on(
        empty.establish_inbound_session(NativeV2InboundSessionRequest {
            sender_user_uuid: session_a_user(),
            sender_device_uuid: session_a_device(),
            sender_key_epoch_id: session_a_epoch(),
            sender_identity_dh_public_key_base64_url: "",
            handshake: &handshake,
            received_session_id: "",
            initiator_ratchet_dh_public_key_base64_url: "",
        }),
    )
    .expect_err("no material");
    assert!(
        matches!(error, NativeV2SessionError::MissingDeviceMaterial),
        "expected MissingDeviceMaterial, got {error:?}"
    );
}

#[test]
fn device_bundles_returns_the_two_public_bundles_of_the_stored_material() {
    let endpoints = Endpoints::new();
    let bundles = match endpoints.store_a.device_bundles() {
        Ok(bundles) => bundles,
        Err(error) => panic!("device bundles: {error:?}"),
    };

    assert!(
        bundles.pending.get("deviceSignature").is_some(),
        "the pending bundle is device-signed"
    );
    assert!(
        bundles.pending.get("accountIdentity").is_none(),
        "the pending bundle carries no account identity"
    );
    assert!(
        bundles.active.get("accountIdentity").is_some(),
        "the active bundle carries the account identity"
    );

    let material = &endpoints.material_a;
    let device_uuid = material.device_uuid().to_string();
    let device_key_id = material.device_key_id().to_string();
    let key_epoch_id = material.key_epoch_id().to_string();
    for bundle in [&bundles.pending, &bundles.active] {
        assert_eq!(bundle["deviceUuid"].as_str(), Some(device_uuid.as_str()));
        assert_eq!(bundle["deviceKeyId"].as_str(), Some(device_key_id.as_str()));
        assert_eq!(bundle["keyEpochId"].as_str(), Some(key_epoch_id.as_str()));
    }

    PendingDeviceBundleV2::verify(&bundles.pending).expect("the pending bundle verifies");
    ActiveDeviceBundleV2::verify(&bundles.active).expect("the active bundle verifies");
}

#[test]
fn a_store_without_material_refuses_device_bundles() {
    let empty = NativeV2Stores::new(SESSION_A_USER).expect("store");
    let error = match empty.device_bundles() {
        Ok(_) => panic!("a store without material must not produce bundles"),
        Err(error) => error,
    };
    assert!(
        matches!(error, NativeV2SessionError::MissingDeviceMaterial),
        "expected MissingDeviceMaterial, got {error:?}"
    );
}

fn empty_send_request() -> NativeV2SendDmRequest {
    NativeV2SendDmRequest {
        conversation_uuid: Uuid::nil(),
        key_epoch_id: Uuid::nil(),
        message_uuid: Uuid::nil(),
        message_key_id: Uuid::nil(),
        sender_user_uuid: session_a_user(),
        sender_device_uuid: session_a_device(),
        created_at: SESSION_CREATED_AT.to_owned(),
        plaintext: json!({}),
        recipients: Vec::new(),
        sender_device_key_bundle: None,
        frank_tag_base64_url: None,
        sender_devices: Vec::new(),
        receiver_devices: Vec::new(),
        sender_other_epoch_devices: Vec::new(),
    }
}

#[test]
fn request_debug_redacts_the_plaintext_and_the_wire() {
    let plaintext = json!({
        "type": "blocks",
        "version": 2,
        "blocks": [{"kind": "text", "body": "SENTINEL-PLAINTEXT"}],
        "clientCreatedAt": SESSION_CREATED_AT,
        "frankingKeyBase64Url": null,
    });
    let send = NativeV2SendDmRequest {
        conversation_uuid: conversation_uuid_dm_v2(&session_a_user(), &session_b_user()),
        key_epoch_id: session_a_epoch(),
        message_uuid: named_uuid(SESSION_MESSAGE_UUID),
        message_key_id: named_uuid(SESSION_MESSAGE_UUID),
        sender_user_uuid: session_a_user(),
        sender_device_uuid: session_a_device(),
        created_at: SESSION_CREATED_AT.to_owned(),
        plaintext,
        recipients: vec![NativeV2SendRecipient {
            user_uuid: session_b_user(),
            device_uuid: session_b_device(),
            recipient_device_key_id: Uuid::nil(),
            session_id: "session-sentinel".to_owned(),
            handshake: Some(NativeV2Handshake {
                recipient_device_key_id: Uuid::nil(),
                recipient_signed_pre_key_id: Uuid::nil(),
                recipient_one_time_pre_key_id: None,
                ephemeral_public_key_base64_url: "SENTINEL-EPHEMERAL".to_owned(),
                ml_kem_ciphertext_base64_url: "SENTINEL-CIPHERTEXT".to_owned(),
            }),
        }],
        sender_device_key_bundle: Some(json!({ "marker": "SENTINEL-BUNDLE" })),
        frank_tag_base64_url: Some("SENTINEL-FRANK".to_owned()),
        sender_devices: vec![NativeV2DeviceRef {
            user_uuid: session_a_user(),
            device_uuid: session_a_device(),
            device_key_id: Uuid::nil(),
        }],
        receiver_devices: Vec::new(),
        sender_other_epoch_devices: Vec::new(),
    };

    let debug = format!("{send:?}");
    assert!(debug.contains(SESSION_A_USER), "ids stay visible: {debug}");
    for secret in [
        "SENTINEL-PLAINTEXT",
        "SENTINEL-FRANK",
        "SENTINEL-BUNDLE",
        "SENTINEL-EPHEMERAL",
        "SENTINEL-CIPHERTEXT",
    ] {
        assert!(!debug.contains(secret), "`{secret}` leaked into {debug}");
    }

    let receive = receive_request("fscp2:SENTINEL-WIRE");
    let debug = format!("{receive:?}");
    assert!(!debug.contains("SENTINEL-WIRE"), "the wire leaked: {debug}");
    assert!(
        debug.contains("<redacted>"),
        "the wire is redacted: {debug}"
    );
}

#[test]
fn safety_number_is_128_lowercase_hex_and_order_insensitive() {
    let endpoints = Endpoints::new();
    let (ed_a, ml_a) = endpoints.material_a.account_identity_public();
    let (ed_b, ml_b) = endpoints.material_b.account_identity_public();
    let ed_a = encode_base64url_v2(&ed_a);
    let ml_a = encode_base64url_v2(&ml_a);
    let ed_b = encode_base64url_v2(&ed_b);
    let ml_b = encode_base64url_v2(&ml_b);
    let conversation = conversation_uuid_dm_v2(&session_a_user(), &session_b_user()).to_string();
    let first = NativeV2SafetyIdentity {
        user_uuid: SESSION_A_USER,
        key_epoch_id: SESSION_A_EPOCH,
        ed25519_public_key_base64_url: &ed_a,
        ml_dsa65_public_key_base64_url: &ml_a,
    };
    let second = NativeV2SafetyIdentity {
        user_uuid: SESSION_B_USER,
        key_epoch_id: SESSION_B_EPOCH,
        ed25519_public_key_base64_url: &ed_b,
        ml_dsa65_public_key_base64_url: &ml_b,
    };

    let number = safety_number_v2_hex(&conversation, first, second).expect("safety number");
    assert_eq!(number.len(), 128);
    assert!(
        number
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        "{number}"
    );
    let swapped = safety_number_v2_hex(&conversation, second, first).expect("swapped order");
    assert_eq!(swapped, number, "the kernel orders by key, not by argument");

    // Identical signing keys make the ordering ambiguous, so the kernel refuses the pair.
    let identical = safety_number_v2_hex(&conversation, first, first);
    assert!(matches!(
        identical,
        Err(NativeV2SafetyNumberError::Kernel(
            SafetyNumberError::IdenticalSigningKeys
        ))
    ));

    // A 31-byte Ed25519 key, non-base64url text and a non-UUID id are field rejections.
    let short_ed25519 = encode_base64url_v2(&[0_u8; 31]);
    let short_key = NativeV2SafetyIdentity {
        ed25519_public_key_base64_url: &short_ed25519,
        ..first
    };
    assert!(matches!(
        safety_number_v2_hex(&conversation, short_key, second),
        Err(NativeV2SafetyNumberError::Malformed(
            "first.ed25519PublicKeyBase64Url"
        ))
    ));
    let bad_base64 = NativeV2SafetyIdentity {
        ml_dsa65_public_key_base64_url: "%%%",
        ..second
    };
    assert!(matches!(
        safety_number_v2_hex(&conversation, first, bad_base64),
        Err(NativeV2SafetyNumberError::Malformed(
            "second.mlDsa65PublicKeyBase64Url"
        ))
    ));
    let bad_user = NativeV2SafetyIdentity {
        user_uuid: "not-a-uuid",
        ..first
    };
    assert!(matches!(
        safety_number_v2_hex(&conversation, bad_user, second),
        Err(NativeV2SafetyNumberError::Malformed("first.userUuid"))
    ));
    assert!(matches!(
        safety_number_v2_hex("not-a-uuid", first, second),
        Err(NativeV2SafetyNumberError::Malformed("conversationUuid"))
    ));
}

#[test]
fn retry_pending_send_replays_the_exact_wire_then_clears_and_rebuilds() {
    let one_time_pre_key = named_uuid(SESSION_B_ONE_TIME_PRE_KEY).to_string();
    let mut conversation = run_conversation(Some(&one_time_pre_key));
    let message_uuid = named_uuid(SESSION_MESSAGE_UUID);
    let fresh = Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-0000000006a2").expect("uuid");

    let retry = block_on(conversation.endpoints.store_a.retry_pending_send(
        message_uuid,
        NativeV2SendAttemptOutcome::TransportFailure,
        fresh,
    ))
    .expect("transport-failure retry");
    assert_eq!(retry.action, NativeV2SendRetryAction::RetryPersistedWire);
    assert_eq!(retry.message_uuid, message_uuid);
    assert_eq!(retry.wire.as_deref(), Some(conversation.wire.as_str()));
    assert!(
        retry
            .wire
            .as_deref()
            .is_some_and(|wire| wire.starts_with("fscp2:")),
        "the exact persisted wire"
    );
    assert!(retry.new_message_uuid.is_none());
    assert!(retry.code.is_none());

    let acked = block_on(conversation.endpoints.store_a.retry_pending_send(
        message_uuid,
        NativeV2SendAttemptOutcome::Acked,
        fresh,
    ))
    .expect("ack");
    assert_eq!(acked.action, NativeV2SendRetryAction::ClearStored);
    assert!(acked.wire.is_none());

    let missing = block_on(conversation.endpoints.store_a.retry_pending_send(
        message_uuid,
        NativeV2SendAttemptOutcome::Acked,
        fresh,
    ));
    assert!(matches!(
        missing,
        Err(NativeV2SessionError::Outbound(
            FscpV2OutboundError::MissingPersistedSend {
                message_uuid: missing_uuid
            }
        )) if missing_uuid == message_uuid
    ));

    // A second message resolves an incomplete recipient set to a rebuild under a fresh id.
    let plaintext = conversation.plaintext.clone();
    let mut second = send_request(
        &conversation.endpoints,
        &conversation.established,
        session_a_epoch(),
        &plaintext,
    );
    second.message_uuid = named_uuid(SESSION_SECOND_MESSAGE_UUID);
    second.message_key_id = named_uuid(SESSION_SECOND_MESSAGE_UUID);
    second.recipients[0].handshake = None;
    second.sender_device_key_bundle = None;
    block_on(conversation.endpoints.store_a.send_dm(second)).expect("second send");
    let rebuilt_uuid = Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-0000000006a3").expect("uuid");
    let rebuilt = block_on(conversation.endpoints.store_a.retry_pending_send(
        named_uuid(SESSION_SECOND_MESSAGE_UUID),
        NativeV2SendAttemptOutcome::RecipientsIncomplete,
        rebuilt_uuid,
    ))
    .expect("rebuild");
    assert_eq!(rebuilt.action, NativeV2SendRetryAction::Rebuild);
    assert_eq!(rebuilt.new_message_uuid, Some(rebuilt_uuid));
    assert!(rebuilt.wire.is_none());
    assert!(rebuilt.code.is_none());

    // A third message stops with the kernel's stable rejection code.
    let mut third = send_request(
        &conversation.endpoints,
        &conversation.established,
        session_a_epoch(),
        &plaintext,
    );
    third.message_uuid = Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-0000000006a4").expect("uuid");
    third.message_key_id = third.message_uuid;
    third.recipients[0].handshake = None;
    third.sender_device_key_bundle = None;
    block_on(conversation.endpoints.store_a.send_dm(third)).expect("third send");
    let failed = block_on(conversation.endpoints.store_a.retry_pending_send(
        Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-0000000006a4").expect("uuid"),
        NativeV2SendAttemptOutcome::Rejected,
        fresh,
    ))
    .expect("rejection decision");
    assert_eq!(failed.action, NativeV2SendRetryAction::Fail);
    assert_eq!(failed.code, Some("envelope_rejected"));
    assert!(failed.wire.is_none());
    assert!(failed.new_message_uuid.is_none());
}
