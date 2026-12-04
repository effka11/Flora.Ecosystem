#![cfg(feature = "fcs2")]

//! Native FCS-2 directed-session store (`src/fscp_v2.rs`) against the frozen
//! `flora-client-fscp::v2::FscpV2SessionStore` contract.
//!
//! Sessions are built from the deterministic §10.1 `state` object (same shape as
//! `flora_client_fscp/tests/v2_backup.rs::state_json`) through the real
//! `restore_session_from_ratchet_state_v2`, so the roundtrip exercises the actual
//! ratchet-state codec instead of a mock.

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    FscpV2SessionRecordV2, FscpV2SessionState, FscpV2SessionStatus, FscpV2SessionStore,
    FscpV2StoredDeviceRecord, FscpV2StoredDeviceStatus, restore_session_from_ratchet_state_v2,
};
use flora_client_fscp::v2_backup::{BackupRevisionPinV2, BackupWatermarkV2};
use flora_client_fscp::v2_rotation::{
    BackupAccountIdentityKeysV2, FscpV2AppliedRotationV2, FscpV2PendingRotationV2,
    FscpV2RotationEpochMaterialV2, FscpV2RotationVault,
};
use flora_client_native::{NativeV2StoreError, NativeV2Stores};
use fscp_client::v2::{EpochRotationResetV2, encode_base64url_v2};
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
