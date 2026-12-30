#![cfg(feature = "fcs2")]

//! Web FCS-2 storage seam (`src/web/fscp_v2_store.rs`) against the real `flora-client-fscp` v2
//! ports.
//!
//! Every payload is the kernel's own type; the device material is generated from the real hybrid
//! keygen with a deterministic host source, and the pending/active bundles are checked by the
//! kernel verifiers (`PendingDeviceBundleV2::verify`, `ActiveDeviceBundleV2::verify`). No crypto
//! is mocked and no private half is inspected.

use std::fmt::Write as _;
use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    FscpV2DeviceStore, FscpV2OutboxStore, FscpV2ReplayStore, FscpV2SessionRecordV2,
    FscpV2SessionRole, FscpV2SessionStatus, FscpV2SessionStore, FscpV2StoredDeviceRecord,
    FscpV2StoredDeviceStatus, MessageReplayKeyV2, PersistedOutboundSendV2, RatchetPositionV2,
    SealedAccountIdentityV2, StoredInboundResultV2,
};
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialSpecV2, FscpV2DeviceMaterialV2,
    FscpV2OneTimePreKeyPartsV2,
};
use flora_client_web::web::{WebFscpV2Store, WebFscpV2StoreError};
use fscp_client::v2::{ActiveDeviceBundleV2, InboundReplayKeysV2, PendingDeviceBundleV2};
use fscp_crypto::CryptoError;
use fscp_crypto::random::SecureRandom;
use serde_json::json;
use uuid::Uuid;

const USER: &str = "11111111-1111-4111-8111-111111111111";
const OTHER_USER: &str = "99999999-9999-4999-8999-999999999999";
const DEVICE: &str = "22222222-2222-4222-8222-222222222222";
const EPOCH: &str = "33333333-3333-4333-8333-333333333333";
const EPOCH_NEXT: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const SIGNED_PRE_KEY: &str = "44444444-4444-4444-8444-444444444444";
const ONE_TIME_PRE_KEY: &str = "55555555-5555-4555-8555-555555555555";
const MESSAGE: &str = "0192f3a4-5b6c-7d8e-9f01-23456789abcd";
const SESSION_ID: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
const WIRE: &str = "fscp2:exact-wire-bytes";

const IDENTITY_DH_SECRET: &[u8] = &[0x11; 32];
const SIGNING_ED25519_SEED: &[u8] = &[0x12; 32];
const SIGNING_ML_DSA_SEED: &[u8] = &[0x13; 32];
const SIGNED_PRE_KEY_DH_SECRET: &[u8] = &[0x14; 32];
const SIGNED_PRE_KEY_ML_KEM_SEED: &[u8] = &[0x15; 64];
const ACCOUNT_ED25519_SEED: &[u8] = &[0x16; 32];
const ACCOUNT_ML_DSA_SEED: &[u8] = &[0x17; 32];
const ONE_TIME_DH_SECRET: &[u8] = &[0x18; 32];
const ONE_TIME_ML_KEM_SEED: &[u8] = &[0x19; 64];

// ---------------------------------------------------------------------------
// Deterministic executor (the ports return `ready`, but the API is async)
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
// Deterministic host entropy (test fixture, never production)
// ---------------------------------------------------------------------------

struct SequentialRng {
    next: u8,
}

impl SequentialRng {
    fn new(seed: u8) -> Self {
        Self { next: seed }
    }
}

impl SecureRandom for SequentialRng {
    fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), CryptoError> {
        for byte in dst {
            *byte = self.next;
            self.next = self.next.wrapping_add(1);
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("fixture uuid")
}

fn spec(epoch: Uuid) -> FscpV2DeviceMaterialSpecV2 {
    FscpV2DeviceMaterialSpecV2 {
        user_uuid: uuid(USER),
        device_uuid: uuid(DEVICE),
        key_epoch_id: epoch,
        signed_pre_key_id: uuid(SIGNED_PRE_KEY),
        one_time_pre_key_ids: vec![uuid(ONE_TIME_PRE_KEY)],
    }
}

fn import_into(
    store: &WebFscpV2Store,
    user: Uuid,
    epoch: Uuid,
) -> Result<Rc<FscpV2DeviceMaterialV2>, WebFscpV2StoreError> {
    let one_time = [FscpV2OneTimePreKeyPartsV2 {
        pre_key_id: uuid(ONE_TIME_PRE_KEY),
        dh_secret_key: ONE_TIME_DH_SECRET,
        ml_kem_seed: ONE_TIME_ML_KEM_SEED,
    }];
    store.import_device_material(FscpV2DeviceMaterialPartsV2 {
        user_uuid: user,
        device_uuid: uuid(DEVICE),
        key_epoch_id: epoch,
        signed_pre_key_id: uuid(SIGNED_PRE_KEY),
        identity_dh_secret_key: IDENTITY_DH_SECRET,
        signing_ed25519_secret_key: SIGNING_ED25519_SEED,
        signing_ml_dsa_65_seed: SIGNING_ML_DSA_SEED,
        signed_pre_key_dh_secret_key: SIGNED_PRE_KEY_DH_SECRET,
        signed_pre_key_ml_kem_seed: SIGNED_PRE_KEY_ML_KEM_SEED,
        one_time_pre_keys: &one_time,
        account_identity_ed25519_secret_key: ACCOUNT_ED25519_SEED,
        account_identity_ml_dsa_65_seed: ACCOUNT_ML_DSA_SEED,
        preview_key: None,
    })
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(out, "{byte:02x}").expect("write to string");
    }
    out
}

fn position(n: u32) -> RatchetPositionV2 {
    RatchetPositionV2 {
        session_id: SESSION_ID.to_owned(),
        dh_public: [0x42; 32],
        n,
    }
}

fn stored_result() -> StoredInboundResultV2 {
    StoredInboundResultV2 {
        keys: InboundReplayKeysV2 {
            message: MessageReplayKeyV2::new(uuid(DEVICE), uuid(MESSAGE)),
            position: position(1),
        },
        padded_plaintext: "{\"type\":\"blocks\"}".to_owned(),
        plaintext_json: "{\"type\":\"blocks\"}".to_owned(),
        stored_at_unix_seconds: 1_700_000_000,
    }
}

fn pending_device_record() -> FscpV2StoredDeviceRecord {
    FscpV2StoredDeviceRecord {
        device_uuid: uuid(DEVICE),
        key_epoch_id: uuid(EPOCH),
        status: FscpV2StoredDeviceStatus::Pending,
        bundle: json!({"version": 2}),
    }
}

fn session_record(status: FscpV2SessionStatus) -> FscpV2SessionRecordV2 {
    FscpV2SessionRecordV2 {
        session_id: SESSION_ID.to_owned(),
        own_device_uuid: uuid(DEVICE),
        role: FscpV2SessionRole::Responder,
        state: json!({"sessionId": SESSION_ID}),
        status,
        consecutive_key_mismatches: 0,
    }
}

fn sealed_identity() -> SealedAccountIdentityV2 {
    SealedAccountIdentityV2::from_host_sealed(vec![1, 2, 3])
}

// ---------------------------------------------------------------------------
// Replay store
// ---------------------------------------------------------------------------

#[test]
fn stored_inbound_result_round_trips_and_consumes_the_ratchet_position() {
    let mut store = WebFscpV2Store::new(USER).expect("store");
    let result = stored_result();
    let key = result.keys.message;

    assert!(
        block_on(store.get_stored_inbound(&key))
            .expect("empty read")
            .is_none()
    );
    assert!(
        !block_on(store.has_ratchet_position(&result.keys.position)).expect("position read"),
        "a fresh position is not consumed"
    );

    block_on(store.put_stored_inbound(&result)).expect("store result");

    let read = block_on(store.get_stored_inbound(&key))
        .expect("stored read")
        .expect("stored result");
    assert_eq!(read, result);
    assert!(
        block_on(store.has_ratchet_position(&result.keys.position)).expect("position read"),
        "storing a result consumes its position"
    );

    let other = position(2);
    assert!(
        !block_on(store.has_ratchet_position(&other)).expect("position read"),
        "positions are compared, not counted"
    );
    block_on(store.put_ratchet_position(&other)).expect("store position");
    assert!(block_on(store.has_ratchet_position(&other)).expect("position read"));
}

// ---------------------------------------------------------------------------
// Outbox store
// ---------------------------------------------------------------------------

#[test]
fn outbox_keeps_the_exact_wire_until_it_is_cleared() {
    let mut store = WebFscpV2Store::new(USER).expect("store");
    let send = PersistedOutboundSendV2 {
        message_uuid: uuid(MESSAGE),
        wire: WIRE.to_owned(),
        created_at: "2026-11-27T12:34:56.789Z".to_owned(),
        acknowledged: false,
    };

    assert!(
        block_on(store.get_pending_send(&send.message_uuid))
            .expect("empty read")
            .is_none()
    );
    block_on(store.put_pending_send(&send)).expect("persist");

    let read = block_on(store.get_pending_send(&send.message_uuid))
        .expect("stored read")
        .expect("pending send");
    assert_eq!(read, send);
    assert_eq!(read.wire, WIRE);

    block_on(store.clear_pending_send(&send.message_uuid)).expect("clear");
    assert!(
        block_on(store.get_pending_send(&send.message_uuid))
            .expect("stored read")
            .is_none(),
        "ack clears the exact wire"
    );
}

// ---------------------------------------------------------------------------
// Device and session stores
// ---------------------------------------------------------------------------

#[test]
fn device_records_deletes_and_sealed_identities_round_trip() {
    let mut store = WebFscpV2Store::new(USER).expect("store");
    let record = pending_device_record();

    block_on(store.put_device_record(USER, &record)).expect("put record");
    let read = block_on(store.get_device_record(USER, &record.device_uuid))
        .expect("stored read")
        .expect("device record");
    assert_eq!(read, record);

    block_on(store.delete_device_record(USER, &record.device_uuid)).expect("delete record");
    assert!(
        block_on(store.get_device_record(USER, &record.device_uuid))
            .expect("stored read")
            .is_none()
    );

    let sealed = sealed_identity();
    let epoch = uuid(EPOCH);
    block_on(store.put_sealed_account_identity(USER, &epoch, &sealed)).expect("put sealed");
    let loaded = block_on(store.get_sealed_account_identity(USER, &epoch))
        .expect("stored read")
        .expect("sealed identity");
    assert_eq!(loaded, sealed);
    assert_eq!(loaded.as_bytes(), &[1, 2, 3]);
}

#[test]
fn session_records_round_trip_and_delete() {
    let mut store = WebFscpV2Store::new(USER).expect("store");
    let record = session_record(FscpV2SessionStatus::Ready);

    block_on(store.put_session(USER, &record)).expect("put session");
    let read = block_on(store.get_session(USER, SESSION_ID))
        .expect("stored read")
        .expect("session record");
    assert_eq!(read, record);

    block_on(store.delete_session(USER, SESSION_ID)).expect("delete session");
    assert!(
        block_on(store.get_session(USER, SESSION_ID))
            .expect("stored read")
            .is_none()
    );
}

// ---------------------------------------------------------------------------
// Owner isolation
// ---------------------------------------------------------------------------

#[test]
fn owners_do_not_see_each_others_replay_outbox_device_or_session_state() {
    let mut alice = WebFscpV2Store::new(USER).expect("alice store");
    let mut bob = WebFscpV2Store::new(OTHER_USER).expect("bob store");
    let result = stored_result();
    let record = pending_device_record();
    let send = PersistedOutboundSendV2 {
        message_uuid: uuid(MESSAGE),
        wire: WIRE.to_owned(),
        created_at: "2026-11-27T12:34:56.789Z".to_owned(),
        acknowledged: false,
    };
    block_on(alice.put_stored_inbound(&result)).expect("alice result");
    block_on(alice.put_pending_send(&send)).expect("alice send");
    block_on(alice.put_device_record(USER, &record)).expect("alice record");
    block_on(alice.put_session(USER, &session_record(FscpV2SessionStatus::Ready)))
        .expect("alice session");

    // The owner-less replay/outbox ports are scoped to the store's binding.
    assert!(
        block_on(bob.get_stored_inbound(&result.keys.message))
            .expect("bob read")
            .is_none()
    );
    assert!(!block_on(bob.has_ratchet_position(&result.keys.position)).expect("bob position read"));
    assert!(
        block_on(bob.get_pending_send(&send.message_uuid))
            .expect("bob outbox read")
            .is_none()
    );

    // Bob's own owner sees nothing of Alice's; naming Alice's owner fails closed.
    assert!(
        block_on(bob.get_device_record(OTHER_USER, &record.device_uuid))
            .expect("bob own-owner read")
            .is_none()
    );
    assert!(
        block_on(bob.get_session(OTHER_USER, SESSION_ID))
            .expect("bob own-owner session read")
            .is_none()
    );

    let foreign_epoch = uuid(EPOCH);
    let sealed = sealed_identity();
    let rejected = [
        block_on(bob.get_device_record(USER, &record.device_uuid)).map(|_| ()),
        block_on(bob.put_device_record(USER, &record)),
        block_on(bob.delete_device_record(USER, &record.device_uuid)),
        block_on(bob.get_sealed_account_identity(USER, &foreign_epoch)).map(|_| ()),
        block_on(bob.put_sealed_account_identity(USER, &foreign_epoch, &sealed)),
        block_on(bob.get_session(USER, SESSION_ID)).map(|_| ()),
        block_on(bob.put_session(USER, &session_record(FscpV2SessionStatus::Ready))),
        block_on(bob.delete_session(USER, SESSION_ID)),
    ];
    for call in rejected {
        assert!(
            matches!(call, Err(WebFscpV2StoreError::ForeignOwner)),
            "every owner-named method fails closed for a foreign owner"
        );
    }

    // Alice's state survives Bob's rejected writes.
    assert_eq!(
        block_on(alice.get_device_record(USER, &record.device_uuid))
            .expect("alice read")
            .expect("alice record"),
        record
    );
    assert_eq!(
        block_on(alice.get_session(USER, SESSION_ID))
            .expect("alice read")
            .expect("alice session"),
        session_record(FscpV2SessionStatus::Ready)
    );
}

// ---------------------------------------------------------------------------
// Device material
// ---------------------------------------------------------------------------

#[test]
fn ensure_is_idempotent_and_the_first_spec_wins() {
    let store = WebFscpV2Store::new(USER).expect("store");
    assert!(!store.has_device_material().expect("read"));
    assert!(store.device_material().expect("read").is_none());

    let first = store
        .ensure_device_material_with_rng(&mut SequentialRng::new(0x40), &spec(uuid(EPOCH)))
        .expect("ensure");
    assert!(store.has_device_material().expect("read"));
    assert_eq!(first.user_uuid(), uuid(USER));
    assert_eq!(first.device_uuid(), uuid(DEVICE));
    assert_eq!(first.key_epoch_id(), uuid(EPOCH));

    let second = store
        .ensure_device_material_with_rng(&mut SequentialRng::new(0x40), &spec(uuid(EPOCH)))
        .expect("ensure again");
    assert!(
        Rc::ptr_eq(&first, &second),
        "ensure returns the stored instance"
    );
    assert_eq!(
        first.pending_device_bundle().expect("pending"),
        second.pending_device_bundle().expect("pending"),
        "no-overwrite: the stored material is never regenerated"
    );
    let stored = store.device_material().expect("read").expect("material");
    assert!(Rc::ptr_eq(&first, &stored));

    // A later spec never replaces the first material (rotation clears before ensuring again).
    let later = store
        .ensure_device_material_with_rng(&mut SequentialRng::new(0x80), &spec(uuid(EPOCH_NEXT)))
        .expect("ensure with a later spec");
    assert!(Rc::ptr_eq(&first, &later));
    assert_eq!(later.key_epoch_id(), uuid(EPOCH));
}

#[test]
fn stored_material_bundles_pass_the_kernel_verifiers() {
    let store = WebFscpV2Store::new(USER).expect("store");
    let material = store
        .ensure_device_material_with_rng(&mut SequentialRng::new(0x40), &spec(uuid(EPOCH)))
        .expect("ensure");

    let pending =
        PendingDeviceBundleV2::verify(&material.pending_device_bundle().expect("pending bundle"))
            .expect("the kernel accepts the pending bundle");
    assert_eq!(pending.facts().device_key_id, material.device_key_id());
    assert_eq!(pending.facts().user_uuid, material.user_uuid());
    assert_eq!(pending.facts().device_uuid, material.device_uuid());
    assert_eq!(pending.facts().key_epoch_id, material.key_epoch_id());
    assert_eq!(pending.facts().one_time_pre_key_count, 1);

    let active = material.active_device_bundle().expect("active bundle");
    let verified =
        ActiveDeviceBundleV2::verify(&active).expect("the kernel accepts the active bundle");
    assert_eq!(verified.device_key_id(), material.device_key_id());
    assert_eq!(verified.user_uuid(), material.user_uuid());
    assert_eq!(verified.key_epoch_id(), material.key_epoch_id());
}

#[test]
fn import_fills_an_empty_store_and_a_second_import_fails_closed() {
    let store = WebFscpV2Store::new(USER).expect("store");
    let imported = import_into(&store, uuid(USER), uuid(EPOCH)).expect("import");
    let stored = store.device_material().expect("read").expect("material");
    assert!(
        Rc::ptr_eq(&imported, &stored),
        "the returned Rc is the stored instance"
    );
    PendingDeviceBundleV2::verify(&imported.pending_device_bundle().expect("pending bundle"))
        .expect("the imported pending bundle verifies");
    ActiveDeviceBundleV2::verify(&imported.active_device_bundle().expect("active bundle"))
        .expect("the imported active bundle verifies");

    let error =
        import_into(&store, uuid(USER), uuid(EPOCH_NEXT)).expect_err("a second import must fail");
    assert!(matches!(error, WebFscpV2StoreError::MaterialExists));
    let kept = store.device_material().expect("read").expect("material");
    assert!(
        Rc::ptr_eq(&imported, &kept),
        "a refused import leaves the stored material untouched"
    );
    assert_eq!(kept.key_epoch_id(), uuid(EPOCH));
}

#[test]
fn clear_drops_the_material_and_the_next_ensure_regenerates() {
    let store = WebFscpV2Store::new(USER).expect("store");
    let first = store
        .ensure_device_material_with_rng(&mut SequentialRng::new(0x40), &spec(uuid(EPOCH)))
        .expect("ensure");
    let first_public = first.signing_ed25519_public_key();

    store.clear_device_material().expect("clear");
    assert!(!store.has_device_material().expect("read"));
    assert!(store.device_material().expect("read").is_none());

    let second = store
        .ensure_device_material_with_rng(&mut SequentialRng::new(0x60), &spec(uuid(EPOCH)))
        .expect("ensure after clear");
    assert_eq!(
        second.device_key_id(),
        first.device_key_id(),
        "the id derives from user + device + epoch"
    );
    assert_ne!(
        second.signing_ed25519_public_key(),
        first_public,
        "the keys are regenerated, not retained"
    );

    store.clear_device_material().expect("clear");
    let next = store
        .ensure_device_material_with_rng(&mut SequentialRng::new(0x80), &spec(uuid(EPOCH_NEXT)))
        .expect("ensure the next epoch");
    assert_ne!(
        next.device_key_id(),
        first.device_key_id(),
        "a new epoch yields a new deviceKeyId"
    );
}

#[test]
fn stores_of_different_owners_do_not_share_material() {
    let alice = WebFscpV2Store::new(USER).expect("alice store");
    let bob = WebFscpV2Store::new(OTHER_USER).expect("bob store");
    alice
        .ensure_device_material_with_rng(&mut SequentialRng::new(0x40), &spec(uuid(EPOCH)))
        .expect("alice ensure");

    assert!(!bob.has_device_material().expect("read"));
    assert!(bob.device_material().expect("read").is_none());

    let error = bob
        .ensure_device_material_with_rng(&mut SequentialRng::new(0x40), &spec(uuid(EPOCH)))
        .expect_err("a foreign owner must not generate into this store");
    assert!(matches!(error, WebFscpV2StoreError::ForeignOwner));
    let error = import_into(&bob, uuid(USER), uuid(EPOCH))
        .expect_err("a foreign import must not land in this store");
    assert!(matches!(error, WebFscpV2StoreError::ForeignOwner));
    assert!(!bob.has_device_material().expect("read"));
}

#[test]
fn store_debug_never_prints_key_material() {
    let store = WebFscpV2Store::new(USER).expect("store");
    let material = store
        .ensure_device_material_with_rng(&mut SequentialRng::new(0x40), &spec(uuid(EPOCH)))
        .expect("ensure");

    let debug = format!("{store:?}");
    assert!(debug.contains(USER));
    assert!(debug.contains(&material.device_key_id().to_string()));

    let signing_public_key = material.signing_ed25519_public_key();
    assert!(
        !debug.contains(&hex(&signing_public_key)),
        "the signing public key never reaches `Debug`: {debug}"
    );
    assert!(
        !debug.contains(&fscp_crypto::base64url::encode(&signing_public_key)),
        "the signing public key never reaches `Debug` as base64url: {debug}"
    );
}
