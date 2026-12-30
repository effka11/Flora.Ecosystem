#![cfg(feature = "fcs2")]

//! FCS-2 storage ports and orchestration (`src/v2.rs`) against in-memory
//! doubles: exact replay before unwrap, persisted outbox wire until ack,
//! device-material import and the D38 sealed-blob contract.
//!
//! The doubles are test-only. Production has no in-memory default: the host
//! adapter implements the ports (sealed vault / native secure store). The final
//! test scans the production sources for forbidden web storage access.

use std::collections::{HashMap, HashSet};
use std::future::{Future, ready};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    FscpV2DeviceStore, FscpV2InboundError, FscpV2OutboundError, FscpV2OutboxStore,
    FscpV2ReplayStore, FscpV2SendRetryV2, FscpV2StoredDeviceRecord, FscpV2StoredDeviceStatus,
    SealedAccountIdentityV2, SecureRandom, gate_inbound_dm_v2, import_active_device_v2,
    import_pending_device_v2, load_active_device_v2, put_outbound_send_v2, put_stored_result,
    retry_outbound_send_v2, store_sealed_account_identity_v2,
};
use flora_client_fscp::v2_material::{FscpV2DeviceMaterialSpecV2, FscpV2DeviceMaterialV2};
use fscp_client::v2::{
    DeviceIdentityError, InboundReplayVerdictV2, MessageReplayKeyV2, OutboundError,
    OwnEnvelopeRecipientV2, PersistedOutboundSendV2, RatchetPositionV2, SendAttemptOutcomeV2,
    SendRetryActionV2, SenderDeviceStatusV2, SenderInboundStateV2, StoredInboundResultV2,
    inbound_replay_keys_v2, stored_inbound_result_from_wire_v2,
};
use fscp_crypto::CryptoError;
use serde_json::Value;
use uuid::Uuid;

const ENVELOPE_GOLDEN: &str =
    include_str!("../../../../../tools/fscp_harness/goldens/envelope_v2.json");
const BUNDLE_GOLDEN: &str =
    include_str!("../../../../../tools/fscp_harness/goldens/device_bundle_v2.json");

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
// Test doubles (no production default implementation exists)
// ---------------------------------------------------------------------------

#[derive(Default)]
struct MemoryReplayStore {
    stored: HashMap<MessageReplayKeyV2, StoredInboundResultV2>,
    positions: HashSet<RatchetPositionV2>,
    stored_writes: usize,
}

impl FscpV2ReplayStore for MemoryReplayStore {
    type Error = std::convert::Infallible;

    fn get_stored_inbound(
        &self,
        key: &MessageReplayKeyV2,
    ) -> impl Future<Output = Result<Option<StoredInboundResultV2>, Self::Error>> {
        ready(Ok(self.stored.get(key).cloned()))
    }

    fn put_stored_inbound(
        &mut self,
        result: &StoredInboundResultV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.stored.insert(result.keys.message, result.clone());
        self.positions.insert(result.keys.position.clone());
        self.stored_writes += 1;
        ready(Ok(()))
    }

    fn has_ratchet_position(
        &self,
        position: &RatchetPositionV2,
    ) -> impl Future<Output = Result<bool, Self::Error>> {
        ready(Ok(self.positions.contains(position)))
    }

    fn put_ratchet_position(
        &mut self,
        position: &RatchetPositionV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.positions.insert(position.clone());
        ready(Ok(()))
    }
}

#[derive(Default)]
struct MemoryOutbox {
    sends: HashMap<Uuid, PersistedOutboundSendV2>,
}

impl FscpV2OutboxStore for MemoryOutbox {
    type Error = std::convert::Infallible;

    fn get_pending_send(
        &self,
        message_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<PersistedOutboundSendV2>, Self::Error>> {
        ready(Ok(self.sends.get(message_uuid).cloned()))
    }

    fn put_pending_send(
        &mut self,
        send: &PersistedOutboundSendV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.sends.insert(send.message_uuid, send.clone());
        ready(Ok(()))
    }

    fn clear_pending_send(
        &mut self,
        message_uuid: &Uuid,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.sends.remove(message_uuid);
        ready(Ok(()))
    }
}

#[derive(Default)]
struct MemoryDeviceStore {
    devices: HashMap<(String, Uuid), FscpV2StoredDeviceRecord>,
    sealed: HashMap<(String, Uuid), SealedAccountIdentityV2>,
}

impl FscpV2DeviceStore for MemoryDeviceStore {
    type Error = std::convert::Infallible;

    fn get_device_record(
        &self,
        owner_norm: &str,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<FscpV2StoredDeviceRecord>, Self::Error>> {
        ready(Ok(self
            .devices
            .get(&(owner_norm.to_string(), *device_uuid))
            .cloned()))
    }

    fn put_device_record(
        &mut self,
        owner_norm: &str,
        record: &FscpV2StoredDeviceRecord,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.devices
            .insert((owner_norm.to_string(), record.device_uuid), record.clone());
        ready(Ok(()))
    }

    fn delete_device_record(
        &mut self,
        owner_norm: &str,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.devices.remove(&(owner_norm.to_string(), *device_uuid));
        ready(Ok(()))
    }

    fn get_sealed_account_identity(
        &self,
        owner_norm: &str,
        key_epoch_id: &Uuid,
    ) -> impl Future<Output = Result<Option<SealedAccountIdentityV2>, Self::Error>> {
        ready(Ok(self
            .sealed
            .get(&(owner_norm.to_string(), *key_epoch_id))
            .cloned()))
    }

    fn put_sealed_account_identity(
        &mut self,
        owner_norm: &str,
        key_epoch_id: &Uuid,
        sealed: &SealedAccountIdentityV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.sealed
            .insert((owner_norm.to_string(), *key_epoch_id), sealed.clone());
        ready(Ok(()))
    }
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

const OWNER: &str = "11111111-1111-4111-8111-111111111111";

fn uuid(value: &Value) -> Uuid {
    Uuid::parse_str(value.as_str().expect("uuid string")).expect("uuid")
}

fn golden_inbound() -> (String, OwnEnvelopeRecipientV2, StoredInboundResultV2) {
    let golden: Value = serde_json::from_str(ENVELOPE_GOLDEN).expect("envelope golden");
    let wire = golden["message"]["wire"]
        .as_str()
        .expect("wire")
        .to_string();
    let entry = &golden["message"]["envelope"]["recipients"][0];
    let own = OwnEnvelopeRecipientV2 {
        user_uuid: uuid(&entry["userUuid"]),
        device_uuid: uuid(&entry["deviceUuid"]),
        device_key_id: uuid(&entry["recipientDeviceKeyId"]),
    };
    let stored = stored_inbound_result_from_wire_v2(
        &wire,
        &own,
        "cGFkZGVk",
        r#"{"type":"blocks","version":2}"#,
        1_700_000_000,
    )
    .expect("stored result");
    (wire, own, stored)
}

fn active_sender() -> SenderInboundStateV2 {
    SenderInboundStateV2 {
        status: SenderDeviceStatusV2::Active,
        epoch_current: true,
        bundle_revision_retained: true,
    }
}

fn revoked_sender() -> SenderInboundStateV2 {
    SenderInboundStateV2 {
        status: SenderDeviceStatusV2::Revoked,
        epoch_current: false,
        bundle_revision_retained: false,
    }
}

fn persisted_send() -> PersistedOutboundSendV2 {
    PersistedOutboundSendV2 {
        message_uuid: Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-23456789abcd").expect("uuid"),
        wire: "fscp2:exact-persisted-wire".to_string(),
        created_at: "2026-11-27T12:34:56.789Z".to_string(),
        acknowledged: false,
    }
}

// ---------------------------------------------------------------------------
// Inbound
// ---------------------------------------------------------------------------

#[test]
fn stored_exact_replay_is_returned_before_any_sender_credential_check() {
    let mut store = MemoryReplayStore::default();
    let (wire, own, stored) = golden_inbound();
    block_on(put_stored_result(&mut store, &stored)).expect("persist first acceptance");
    assert_eq!(store.stored_writes, 1);

    let verdict = block_on(gate_inbound_dm_v2(&store, &wire, &own, &revoked_sender()))
        .expect("stored replay survives a revoked sender");
    match verdict {
        InboundReplayVerdictV2::ExactStoredReplay { stored: got, .. } => {
            assert_eq!(got, stored);
            assert_eq!(got.plaintext_json, stored.plaintext_json);
        }
        other => panic!("expected stored replay, got {other:?}"),
    }

    // The same wire with no stored result but a consumed position is a silent
    // duplicate; with neither, a pending sender is rejected.
    let keys = inbound_replay_keys_v2(&wire, &own).expect("keys");
    let mut no_result = MemoryReplayStore::default();
    block_on(no_result.put_ratchet_position(&keys.position)).expect("position");
    let duplicate = block_on(gate_inbound_dm_v2(
        &no_result,
        &wire,
        &own,
        &revoked_sender(),
    ))
    .expect("position duplicate");
    assert!(duplicate.is_duplicate());

    let empty = MemoryReplayStore::default();
    let error = block_on(gate_inbound_dm_v2(&empty, &wire, &own, &revoked_sender()))
        .expect_err("fresh wire from a revoked sender is rejected");
    assert!(matches!(error, FscpV2InboundError::Rejected(_)));
    assert_eq!(empty.stored_writes, 0, "rejection stores nothing");
}

#[test]
fn fresh_wire_with_an_active_sender_is_forwarded_to_decrypt() {
    let store = MemoryReplayStore::default();
    let (wire, own, _) = golden_inbound();
    let verdict =
        block_on(gate_inbound_dm_v2(&store, &wire, &own, &active_sender())).expect("fresh");
    assert!(matches!(verdict, InboundReplayVerdictV2::Fresh { .. }));
    assert_eq!(store.stored_writes, 0, "nothing persisted before decrypt");

    // A messageUuid stored with another wire is a conflict, never a replay.
    let mut store = MemoryReplayStore::default();
    let (_, _, stored) = golden_inbound();
    block_on(put_stored_result(&mut store, &stored)).expect("persist");
    let keys = inbound_replay_keys_v2(&wire, &own).expect("keys");
    let mut conflicting = stored;
    conflicting.keys.position.n += 1;
    store.stored.insert(keys.message, conflicting);
    assert!(matches!(
        block_on(gate_inbound_dm_v2(&store, &wire, &own, &active_sender())),
        Err(FscpV2InboundError::Replay(_))
    ));
}

// ---------------------------------------------------------------------------
// Outbound
// ---------------------------------------------------------------------------

#[test]
fn outbound_retry_resends_the_exact_wire_until_ack() {
    let mut store = MemoryOutbox::default();
    let send = persisted_send();
    block_on(put_outbound_send_v2(&mut store, &send)).expect("persist before send");

    let fresh = Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-000000000001").expect("uuid");
    let FscpV2SendRetryV2 { action, wire } = block_on(retry_outbound_send_v2(
        &mut store,
        &send.message_uuid,
        SendAttemptOutcomeV2::TransportFailure,
        fresh,
    ))
    .expect("retry");
    assert_eq!(
        action,
        SendRetryActionV2::RetryPersistedWire {
            message_uuid: send.message_uuid
        }
    );
    assert_eq!(wire.as_deref(), Some(send.wire.as_str()));
    assert!(
        store.sends.contains_key(&send.message_uuid),
        "wire stays persisted until ack"
    );

    let acked = block_on(retry_outbound_send_v2(
        &mut store,
        &send.message_uuid,
        SendAttemptOutcomeV2::Acked,
        fresh,
    ))
    .expect("ack");
    assert!(matches!(
        acked.action,
        SendRetryActionV2::ClearStored { .. }
    ));
    assert!(acked.wire.is_none());
    assert!(!store.sends.contains_key(&send.message_uuid));
}

#[test]
fn recipients_incomplete_discards_the_old_wire_and_demands_a_new_message_uuid() {
    let mut store = MemoryOutbox::default();
    let send = persisted_send();
    block_on(put_outbound_send_v2(&mut store, &send)).expect("persist");
    let fresh = Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-000000000002").expect("uuid");

    let rebuild = block_on(retry_outbound_send_v2(
        &mut store,
        &send.message_uuid,
        SendAttemptOutcomeV2::RecipientsIncomplete,
        fresh,
    ))
    .expect("rebuild");
    assert_eq!(
        rebuild.action,
        SendRetryActionV2::Rebuild {
            new_message_uuid: fresh
        }
    );
    assert!(rebuild.wire.is_none(), "the old wire is never reused");
    assert!(!store.sends.contains_key(&send.message_uuid));

    block_on(put_outbound_send_v2(&mut store, &send)).expect("persist again");
    let error = block_on(retry_outbound_send_v2(
        &mut store,
        &send.message_uuid,
        SendAttemptOutcomeV2::RecipientsIncomplete,
        send.message_uuid,
    ))
    .expect_err("rebuild cannot reuse the messageUuid");
    assert!(matches!(
        error,
        FscpV2OutboundError::Policy(OutboundError::MessageUuidNotRegenerated)
    ));
    assert!(
        store.sends.contains_key(&send.message_uuid),
        "a rejected rebuild keeps the record for inspection"
    );
}

#[test]
fn missing_persisted_send_is_reported() {
    let mut store = MemoryOutbox::default();
    let error = block_on(retry_outbound_send_v2(
        &mut store,
        &Uuid::nil(),
        SendAttemptOutcomeV2::TransportFailure,
        Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-000000000003").expect("uuid"),
    ))
    .expect_err("no stored wire");
    assert!(matches!(
        error,
        FscpV2OutboundError::MissingPersistedSend { .. }
    ));
}

// ---------------------------------------------------------------------------
// Device material (D30/D38)
// ---------------------------------------------------------------------------

fn published_bundle() -> Value {
    let golden: Value = serde_json::from_str(BUNDLE_GOLDEN).expect("bundle golden");
    golden["publishedActiveBundle"].clone()
}

struct CountingRng(u8);

impl SecureRandom for CountingRng {
    fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), CryptoError> {
        for byte in dst {
            *byte = self.0;
            self.0 = self.0.wrapping_add(1);
        }
        Ok(())
    }
}

fn pending_bundle() -> Value {
    let spec = FscpV2DeviceMaterialSpecV2 {
        user_uuid: Uuid::parse_str(OWNER).expect("owner uuid"),
        device_uuid: Uuid::parse_str("22222222-2222-4222-8222-222222222222").expect("device uuid"),
        key_epoch_id: Uuid::parse_str("33333333-3333-4333-8333-333333333333").expect("epoch uuid"),
        signed_pre_key_id: Uuid::parse_str("44444444-4444-4444-8444-444444444444")
            .expect("signed pre-key uuid"),
        one_time_pre_key_ids: vec![
            Uuid::parse_str("55555555-5555-4555-8555-555555555555").expect("one-time pre-key uuid"),
        ],
    };
    let mut rng = CountingRng(0x41);
    FscpV2DeviceMaterialV2::generate(&mut rng, &spec)
        .expect("pending material")
        .pending_device_bundle()
        .expect("pending bundle")
}

#[test]
fn active_device_import_reverifies_and_enforces_status() {
    let mut store = MemoryDeviceStore::default();
    let bundle = published_bundle();
    let record = block_on(import_active_device_v2(&mut store, OWNER, &bundle)).expect("import");
    assert_eq!(record.status, FscpV2StoredDeviceStatus::Active);
    assert_eq!(record.device_uuid, uuid(&bundle["deviceUuid"]));

    let loaded = block_on(load_active_device_v2(&store, OWNER, &record.device_uuid))
        .expect("load")
        .expect("active record");
    assert_eq!(loaded.device_uuid(), record.device_uuid);

    // A stored record whose server status is pending is never usable.
    let mut pending = record.clone();
    pending.status = FscpV2StoredDeviceStatus::Pending;
    block_on(store.put_device_record(OWNER, &pending)).expect("overwrite status");
    assert!(
        block_on(load_active_device_v2(&store, OWNER, &record.device_uuid))
            .expect("load")
            .is_none()
    );

    // The import verifies the bundle: a pending-shaped bundle without a valid
    // signature is rejected.
    let mut shaped = bundle.clone();
    shaped
        .as_object_mut()
        .expect("object")
        .remove("accountIdentity");
    assert!(matches!(
        block_on(import_pending_device_v2(&mut store, OWNER, &shaped)),
        Err(flora_client_fscp::v2::FscpV2DeviceError::Identity(_))
    ));

    // Empty owner normalizes away and fails closed.
    assert!(matches!(
        block_on(import_active_device_v2(&mut store, "   ", &bundle)),
        Err(flora_client_fscp::v2::FscpV2DeviceError::Identity(_))
    ));

    // A bundle of another account is not stored under this owner's namespace.
    assert!(matches!(
        block_on(import_active_device_v2(
            &mut store,
            "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
            &bundle
        )),
        Err(flora_client_fscp::v2::FscpV2DeviceError::Identity(_))
    ));
}

#[test]
fn pending_device_import_enforces_owner() {
    let bundle = pending_bundle();
    let mut store = MemoryDeviceStore::default();
    let other_owner = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";

    assert!(matches!(
        block_on(import_pending_device_v2(&mut store, other_owner, &bundle)),
        Err(flora_client_fscp::v2::FscpV2DeviceError::Identity(
            DeviceIdentityError::Malformed("userUuid")
        ))
    ));
    assert!(store.devices.is_empty(), "a foreign owner stores no record");

    let record =
        block_on(import_pending_device_v2(&mut store, OWNER, &bundle)).expect("own owner import");
    assert_eq!(record.status, FscpV2StoredDeviceStatus::Pending);
    assert_eq!(record.device_uuid, uuid(&bundle["deviceUuid"]));
}

#[test]
fn sealed_account_identity_round_trips_and_is_redacted() {
    let mut store = MemoryDeviceStore::default();
    let epoch = uuid(&published_bundle()["keyEpochId"]);
    let sealed = SealedAccountIdentityV2::from_host_sealed(vec![1, 2, 3, 4]);
    block_on(store_sealed_account_identity_v2(
        &mut store, OWNER, &epoch, &sealed,
    ))
    .expect("store sealed identity");

    let loaded = block_on(store.get_sealed_account_identity(OWNER, &epoch))
        .expect("read")
        .expect("sealed identity");
    assert_eq!(loaded, sealed);
    assert_eq!(loaded.as_bytes(), &[1, 2, 3, 4]);
    let debug = format!("{loaded:?}");
    assert!(debug.contains("<sealed>"));
    assert!(!debug.contains("1, 2"));
}

// ---------------------------------------------------------------------------
// Storage/import scan (D38 + M27)
// ---------------------------------------------------------------------------

#[test]
fn production_sources_never_use_web_storage_or_filesystem() {
    for source in [
        include_str!("../src/v2.rs"),
        include_str!("../src/port.rs"),
        include_str!("../src/keys.rs"),
        include_str!("../src/devices.rs"),
        include_str!("../src/bootstrap.rs"),
        include_str!("../src/resolve.rs"),
        include_str!("../src/sync.rs"),
        include_str!("../src/recovery.rs"),
    ] {
        for token in ["localStorage.", "sessionStorage.", "std::fs::"] {
            assert!(
                !source.contains(token),
                "production FSCP sources must not use `{token}`"
            );
        }
    }

    // D38: the storage surface accepts no secret-key type — account identity
    // and device private halves cross a port only as host-sealed bytes. Exactly
    // two declarations may name them: the re-exports an adapter needs in order
    // to pass the halves in, and the PQXDH establishment inputs, which borrow a
    // private half for the duration of one call and persist nothing. Everything
    // else in the module stays scanned.
    let v2_source = include_str!("../src/v2.rs");
    let without_establishment = source_outside(
        v2_source,
        "// Directed session establishment orchestration (FCS2-5b)",
        "// Device material orchestration",
    );
    let scannable = source_outside(
        &without_establishment,
        "// The RNG trait and the key/ciphertext types",
        "use serde_json::Value;",
    );
    for token in [
        "X25519SecretKey",
        "Ed25519Keypair",
        "MlKem768DecapsulationKey",
    ] {
        assert!(
            !scannable.contains(token),
            "the v2 storage port must not carry `{token}`"
        );
    }
}

/// `src/v2.rs` without one section: the text before `start_marker` followed by
/// the text from `end_marker` on.
fn source_outside(source: &str, start_marker: &str, end_marker: &str) -> String {
    let start = source
        .find(start_marker)
        .unwrap_or_else(|| panic!("missing section marker `{start_marker}`"));
    let end = source
        .find(end_marker)
        .unwrap_or_else(|| panic!("missing section marker `{end_marker}`"));
    assert!(start < end, "section markers are out of order");
    format!("{}{}", &source[..start], &source[end..])
}
