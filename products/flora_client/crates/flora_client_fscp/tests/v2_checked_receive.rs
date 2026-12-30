#![cfg(feature = "fcs2")]

//! Checked inbound DM receive (`src/v2.rs::receive_dm_checked_v2`): the D54
//! account-identity check of a fresh envelope's `senderDeviceKeyBundle`
//! against cached/registry anchors, run before any session access, unwrap or
//! store write. The checked result also exposes the account identity extracted
//! from the verified bundle, so a host can cache it as the next anchor.
//!
//! The wire is a real first-contact message: A establishes a directed session
//! through the production PQXDH path, signs with real Ed25519 + ML-DSA-65 and
//! announces the handshake plus its active device bundle; B answers the
//! handshake and opens the same wire through the real ratchet/AEAD path. The
//! store doubles are test-only and count replay, session and stored-result
//! accesses, so the "rejected before any session access" contract is asserted
//! directly.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::future::{Future, ready};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    AccountIdentityPublicV2, ActiveDeviceBundleV2, DeviceKeyRefV2, EnvelopeRecipientPolicyV2,
    ExpectedInboundSenderV2, FscpV2CheckedReceiveError, FscpV2IdentityAnchorSourceV2,
    FscpV2IdentityAnchorsV2, FscpV2OutboxStore, FscpV2ReceiveDmInputV2, FscpV2ReceiveError,
    FscpV2ReceiveOutcomeV2, FscpV2ReplayStore, FscpV2SendDmInputV2, FscpV2SendRecipientV2,
    FscpV2SessionRecordV2, FscpV2SessionStore, IdentityBindingVerdictV2, MessageReplayKeyV2,
    OwnEnvelopeRecipientV2, PersistedOutboundSendV2, RatchetPositionV2, SecureRandom,
    SenderBundleError, SenderDeviceStatusV2, SenderInboundStateV2, StoredInboundResultV2,
    answer_inbound_handshake_v2, receive_dm_checked_v2, send_dm_v2,
};
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialV2, FscpV2OneTimePreKeyPartsV2,
};
use fscp_core::v2::conversation_uuid_dm_v2;
use fscp_crypto::CryptoError;
use serde_json::{Value, json};
use uuid::Uuid;

const OWNER: &str = "11111111-1111-4111-8111-111111111111";
const SENDER_DEVICE: &str = "22222222-2222-4222-8222-222222222222";
const RECIPIENT_USER: &str = "33333333-3333-4333-8333-333333333333";
const RECIPIENT_DEVICE: &str = "44444444-4444-4444-8444-444444444444";
const SENDER_EPOCH: &str = "55555555-5555-4555-8555-555555555555";
const RECIPIENT_EPOCH: &str = "66666666-6666-4666-8666-666666666666";
const SENDER_SIGNED_PRE_KEY: &str = "77777777-7777-4777-8777-777777777777";
const RECIPIENT_SIGNED_PRE_KEY: &str = "88888888-8888-4888-8888-888888888888";
const RECIPIENT_ONE_TIME_PRE_KEY: &str = "99999999-9999-4999-8999-999999999999";
const CREATED_AT: &str = "2026-11-27T12:34:56.789Z";
const RECEIVED_AT: i64 = 1_764_000_000;

// ---------------------------------------------------------------------------
// Deterministic executor (same shape as `tests/v2_session_receive.rs`)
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
// Test double (no production default implementation exists)
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq, Eq)]
struct StoreError;

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("v2 checked receive store failed")
    }
}

impl std::error::Error for StoreError {}

/// Single-owner in-memory store implementing all three v2 ports with one error
/// type, as a single host vault does. Reads and writes are counted so the D54
/// tests can prove the session store and the replay record were not touched.
#[derive(Default)]
struct MemoryStore {
    stored: HashMap<MessageReplayKeyV2, StoredInboundResultV2>,
    positions: HashSet<RatchetPositionV2>,
    sessions: HashMap<String, FscpV2SessionRecordV2>,
    sends: HashMap<Uuid, PersistedOutboundSendV2>,
    replay_reads: Cell<usize>,
    stored_writes: Cell<usize>,
    session_reads: Cell<usize>,
    session_writes: Cell<usize>,
}

impl FscpV2ReplayStore for MemoryStore {
    type Error = StoreError;

    fn get_stored_inbound(
        &self,
        key: &MessageReplayKeyV2,
    ) -> impl Future<Output = Result<Option<StoredInboundResultV2>, Self::Error>> {
        self.replay_reads.set(self.replay_reads.get() + 1);
        ready(Ok(self.stored.get(key).cloned()))
    }

    fn put_stored_inbound(
        &mut self,
        result: &StoredInboundResultV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.stored.insert(result.keys.message, result.clone());
        self.positions.insert(result.keys.position.clone());
        self.stored_writes.set(self.stored_writes.get() + 1);
        ready(Ok(()))
    }

    fn has_ratchet_position(
        &self,
        position: &RatchetPositionV2,
    ) -> impl Future<Output = Result<bool, Self::Error>> {
        self.replay_reads.set(self.replay_reads.get() + 1);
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

impl FscpV2SessionStore for MemoryStore {
    type Error = StoreError;

    fn get_session(
        &self,
        _owner_norm: &str,
        session_id: &str,
    ) -> impl Future<Output = Result<Option<FscpV2SessionRecordV2>, Self::Error>> {
        self.session_reads.set(self.session_reads.get() + 1);
        ready(Ok(self.sessions.get(session_id).cloned()))
    }

    fn put_session(
        &mut self,
        _owner_norm: &str,
        record: &FscpV2SessionRecordV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.session_writes.set(self.session_writes.get() + 1);
        self.sessions
            .insert(record.session_id.clone(), record.clone());
        ready(Ok(()))
    }

    fn delete_session(
        &mut self,
        _owner_norm: &str,
        session_id: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.sessions.remove(session_id);
        ready(Ok(()))
    }
}

impl FscpV2OutboxStore for MemoryStore {
    type Error = StoreError;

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

// ---------------------------------------------------------------------------
// Deterministic entropy and real device material (test key material only)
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

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("fixture uuid")
}

/// Initiator device A: every private half is deterministic, and neither the
/// device signing keys nor the account identity keys overlap B's.
fn material_a() -> FscpV2DeviceMaterialV2 {
    FscpV2DeviceMaterialV2::from_parts(FscpV2DeviceMaterialPartsV2 {
        user_uuid: uuid(OWNER),
        device_uuid: uuid(SENDER_DEVICE),
        key_epoch_id: uuid(SENDER_EPOCH),
        signed_pre_key_id: uuid(SENDER_SIGNED_PRE_KEY),
        identity_dh_secret_key: &[0x11; 32],
        signing_ed25519_secret_key: &[0x12; 32],
        signing_ml_dsa_65_seed: &[0x13; 32],
        signed_pre_key_dh_secret_key: &[0x14; 32],
        signed_pre_key_ml_kem_seed: &[0x15; 64],
        one_time_pre_keys: &[],
        account_identity_ed25519_secret_key: &[0x16; 32],
        account_identity_ml_dsa_65_seed: &[0x17; 32],
        preview_key: None,
    })
    .expect("initiator material")
}

/// Responder device B with one published one-time pre-key for the handshake.
fn material_b() -> FscpV2DeviceMaterialV2 {
    let one_time_pre_keys = [FscpV2OneTimePreKeyPartsV2 {
        pre_key_id: uuid(RECIPIENT_ONE_TIME_PRE_KEY),
        dh_secret_key: &[0x18; 32],
        ml_kem_seed: &[0x19; 64],
    }];
    FscpV2DeviceMaterialV2::from_parts(FscpV2DeviceMaterialPartsV2 {
        user_uuid: uuid(RECIPIENT_USER),
        device_uuid: uuid(RECIPIENT_DEVICE),
        key_epoch_id: uuid(RECIPIENT_EPOCH),
        signed_pre_key_id: uuid(RECIPIENT_SIGNED_PRE_KEY),
        identity_dh_secret_key: &[0x21; 32],
        signing_ed25519_secret_key: &[0x22; 32],
        signing_ml_dsa_65_seed: &[0x23; 32],
        signed_pre_key_dh_secret_key: &[0x24; 32],
        signed_pre_key_ml_kem_seed: &[0x25; 64],
        one_time_pre_keys: &one_time_pre_keys,
        account_identity_ed25519_secret_key: &[0x26; 32],
        account_identity_ml_dsa_65_seed: &[0x27; 32],
        preview_key: None,
    })
    .expect("responder material")
}

fn identity_of(material: &FscpV2DeviceMaterialV2) -> AccountIdentityPublicV2 {
    let (ed25519, ml_dsa) = material.account_identity_public();
    AccountIdentityPublicV2::from_public_keys(ed25519, ml_dsa).expect("account identity")
}

fn sender_state() -> SenderInboundStateV2 {
    SenderInboundStateV2 {
        status: SenderDeviceStatusV2::Active,
        epoch_current: true,
        bundle_revision_retained: true,
    }
}

fn plaintext() -> Value {
    json!({
        "type": "blocks",
        "version": 2,
        "blocks": [{"kind": "text", "body": "FCS-2 checked D54 receive"}],
        "clientCreatedAt": CREATED_AT,
        "frankingKeyBase64Url": null,
    })
}

// ---------------------------------------------------------------------------
// Fixture: A's first-contact wire and B's answered session
// ---------------------------------------------------------------------------

struct Contact {
    a: FscpV2DeviceMaterialV2,
    b: FscpV2DeviceMaterialV2,
    own_b: OwnEnvelopeRecipientV2,
    recipient_device_key_id: Uuid,
    session_id: String,
    wire: String,
    plaintext: Value,
    sender: SenderInboundStateV2,
    store_a: MemoryStore,
}

impl Contact {
    /// Establish A's outbound session through the production PQXDH path and
    /// send the first DM with the handshake and A's active device bundle.
    fn new() -> Self {
        let a = material_a();
        let b = material_b();
        let bundle_b = b.active_device_bundle().expect("responder active bundle");
        let recipient = ActiveDeviceBundleV2::verify(&bundle_b).expect("verified bundle");
        let recipient_device_key_id = recipient.device_key_id();
        let a_bundle = a.active_device_bundle().expect("initiator active bundle");

        let mut store_a = MemoryStore::default();
        let established = block_on(a.establish_outbound_session(
            &mut store_a,
            &mut SequentialRng::new(0x40),
            OWNER,
            &recipient,
            Some(RECIPIENT_ONE_TIME_PRE_KEY),
        ))
        .expect("outbound establishment");

        let send_recipient = FscpV2SendRecipientV2 {
            user_uuid: b.user_uuid(),
            device_uuid: b.device_uuid(),
            recipient_device_key_id,
            session_id: established.session_id.clone(),
            handshake: Some(established.handshake.clone()),
        };
        let sender_devices = [DeviceKeyRefV2 {
            user_uuid: a.user_uuid(),
            device_uuid: a.device_uuid(),
            device_key_id: a.device_key_id(),
        }];
        let receiver_devices = [DeviceKeyRefV2 {
            user_uuid: b.user_uuid(),
            device_uuid: b.device_uuid(),
            device_key_id: recipient_device_key_id,
        }];
        let policy = EnvelopeRecipientPolicyV2 {
            sender_user_uuid: a.user_uuid(),
            sender_device_uuid: a.device_uuid(),
            receiver_user_uuid: b.user_uuid(),
            sender_devices: &sender_devices,
            receiver_devices: &receiver_devices,
            sender_other_epoch_devices: &[],
        };
        let plaintext = plaintext();
        let message_uuid = uuid("0192f3a4-5b6c-7d8e-9f01-000000006400");
        let send_input = FscpV2SendDmInputV2 {
            conversation_uuid: conversation_uuid_dm_v2(&a.user_uuid(), &b.user_uuid()),
            key_epoch_id: a.key_epoch_id(),
            message_uuid,
            message_key_id: message_uuid,
            sender_user_uuid: a.user_uuid(),
            sender_device_uuid: a.device_uuid(),
            created_at: CREATED_AT,
            plaintext: &plaintext,
            recipients: std::slice::from_ref(&send_recipient),
            sender_device_key_bundle: Some(&a_bundle),
            frank_tag_base64_url: None,
        };
        let sent = block_on(send_dm_v2(
            &mut store_a,
            &a,
            &mut SequentialRng::new(0x50),
            OWNER,
            &send_input,
            &policy,
        ))
        .expect("first send");

        let own_b = OwnEnvelopeRecipientV2 {
            user_uuid: b.user_uuid(),
            device_uuid: b.device_uuid(),
            device_key_id: recipient_device_key_id,
        };
        Self {
            a,
            b,
            own_b,
            recipient_device_key_id,
            session_id: established.session_id,
            wire: sent.built.wire,
            plaintext,
            sender: sender_state(),
            store_a,
        }
    }

    fn receive_input<'a>(&'a self, wire: &'a str) -> FscpV2ReceiveDmInputV2<'a> {
        FscpV2ReceiveDmInputV2 {
            wire,
            owner_user_uuid: RECIPIENT_USER,
            own: &self.own_b,
            sender: &self.sender,
            expected_sender: None,
            received_at_unix_seconds: RECEIVED_AT,
        }
    }

    /// B answers the announced PQXDH handshake into `store`.
    fn answer(&self, store: &mut MemoryStore) {
        block_on(answer_inbound_handshake_v2(
            &self.b,
            store,
            RECIPIENT_USER,
            &self.wire,
            &self.own_b,
            &self.session_id,
        ))
        .expect("answer the first-contact handshake");
    }

    /// A's second DM on the same session: no handshake, no sender bundle.
    fn second_wire(&mut self) -> String {
        let send_recipient = FscpV2SendRecipientV2 {
            user_uuid: self.b.user_uuid(),
            device_uuid: self.b.device_uuid(),
            recipient_device_key_id: self.recipient_device_key_id,
            session_id: self.session_id.clone(),
            handshake: None,
        };
        let sender_devices = [DeviceKeyRefV2 {
            user_uuid: self.a.user_uuid(),
            device_uuid: self.a.device_uuid(),
            device_key_id: self.a.device_key_id(),
        }];
        let receiver_devices = [DeviceKeyRefV2 {
            user_uuid: self.b.user_uuid(),
            device_uuid: self.b.device_uuid(),
            device_key_id: self.recipient_device_key_id,
        }];
        let policy = EnvelopeRecipientPolicyV2 {
            sender_user_uuid: self.a.user_uuid(),
            sender_device_uuid: self.a.device_uuid(),
            receiver_user_uuid: self.b.user_uuid(),
            sender_devices: &sender_devices,
            receiver_devices: &receiver_devices,
            sender_other_epoch_devices: &[],
        };
        let message_uuid = uuid("0192f3a4-5b6c-7d8e-9f01-000000006401");
        let input = FscpV2SendDmInputV2 {
            conversation_uuid: conversation_uuid_dm_v2(&self.a.user_uuid(), &self.b.user_uuid()),
            key_epoch_id: self.a.key_epoch_id(),
            message_uuid,
            message_key_id: message_uuid,
            sender_user_uuid: self.a.user_uuid(),
            sender_device_uuid: self.a.device_uuid(),
            created_at: CREATED_AT,
            plaintext: &self.plaintext,
            recipients: std::slice::from_ref(&send_recipient),
            sender_device_key_bundle: None,
            frank_tag_base64_url: None,
        };
        block_on(send_dm_v2(
            &mut self.store_a,
            &self.a,
            &mut SequentialRng::new(0x70),
            OWNER,
            &input,
            &policy,
        ))
        .expect("second send")
        .built
        .wire
    }
}

fn opened_plaintext(outcome: &FscpV2ReceiveOutcomeV2) -> Value {
    match outcome {
        FscpV2ReceiveOutcomeV2::Opened(opened) => {
            serde_json::from_str(&opened.opened.plaintext_json).expect("plaintext JSON")
        }
        other => panic!("expected Opened, got {other:?}"),
    }
}

/// Host-style anchor source: records the `(senderUserUuid, keyEpochId)` pair
/// the checked receive resolved from the verified envelope and returns a
/// matching cached identity.
struct RecordingAnchorSource {
    identity: AccountIdentityPublicV2,
    cached_calls: Cell<Option<(Uuid, Uuid)>>,
    registry_calls: Cell<Option<(Uuid, Uuid)>>,
}

impl FscpV2IdentityAnchorSourceV2 for RecordingAnchorSource {
    fn cached_account_identity(
        &self,
        sender_user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> Option<AccountIdentityPublicV2> {
        self.cached_calls
            .set(Some((sender_user_uuid, key_epoch_id)));
        Some(self.identity.clone())
    }

    fn registry_account_identity(
        &self,
        sender_user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> Option<AccountIdentityPublicV2> {
        self.registry_calls
            .set(Some((sender_user_uuid, key_epoch_id)));
        None
    }
}

// ---------------------------------------------------------------------------
// D54 checked receive
// ---------------------------------------------------------------------------

#[test]
fn a_first_contact_wire_with_a_bundle_reports_first_contact_and_opens() {
    let contact = Contact::new();
    let mut store = MemoryStore::default();
    contact.answer(&mut store);

    let anchors = FscpV2IdentityAnchorsV2 {
        cached: None,
        registry: None,
    };
    let checked = block_on(receive_dm_checked_v2(
        &mut store,
        &contact.receive_input(&contact.wire),
        &anchors,
        &mut SequentialRng::new(0x60),
    ))
    .expect("checked receive");

    assert_eq!(
        checked.identity,
        Some(IdentityBindingVerdictV2::FirstContact),
        "no anchor is TOFU first contact, not a silent accept"
    );
    assert_eq!(
        checked.account_identity,
        Some(identity_of(&contact.a)),
        "first contact exposes the verified bundle identity for caching"
    );
    assert_eq!(opened_plaintext(&checked.outcome), contact.plaintext);
}

#[test]
fn a_pinned_expected_sender_is_enforced_before_the_replay_gate_or_the_anchors() {
    let contact = Contact::new();
    let mut store = MemoryStore::default();
    contact.answer(&mut store);
    let replay_reads = store.replay_reads.get();
    let session_reads = store.session_reads.get();
    let stored_writes = store.stored_writes.get();

    let source = RecordingAnchorSource {
        identity: identity_of(&contact.a),
        cached_calls: Cell::new(None),
        registry_calls: Cell::new(None),
    };
    let mut wrong = contact.receive_input(&contact.wire);
    wrong.expected_sender = Some(ExpectedInboundSenderV2 {
        user_uuid: uuid(RECIPIENT_USER),
        device_uuid: contact.a.device_uuid(),
    });
    let error = block_on(receive_dm_checked_v2(
        &mut store,
        &wrong,
        &source,
        &mut SequentialRng::new(0x60),
    ))
    .expect_err("a wire naming another sender is refused");
    assert!(
        matches!(
            error,
            FscpV2CheckedReceiveError::Receive(FscpV2ReceiveError::SenderMismatch)
        ),
        "got {error:?}"
    );
    assert_eq!(source.cached_calls.get(), None, "no anchor lookup");
    assert_eq!(source.registry_calls.get(), None, "no anchor lookup");
    assert_eq!(
        store.replay_reads.get(),
        replay_reads,
        "no replay-store read"
    );
    assert_eq!(store.session_reads.get(), session_reads, "no session read");
    assert_eq!(store.stored_writes.get(), stored_writes, "no replay record");

    let mut matching = contact.receive_input(&contact.wire);
    matching.expected_sender = Some(ExpectedInboundSenderV2 {
        user_uuid: contact.a.user_uuid(),
        device_uuid: contact.a.device_uuid(),
    });
    let checked = block_on(receive_dm_checked_v2(
        &mut store,
        &matching,
        &FscpV2IdentityAnchorsV2 {
            cached: None,
            registry: None,
        },
        &mut SequentialRng::new(0x60),
    ))
    .expect("matching pins reach the checked receive");
    assert_eq!(
        checked.identity,
        Some(IdentityBindingVerdictV2::FirstContact)
    );
    assert_eq!(opened_plaintext(&checked.outcome), contact.plaintext);
}

#[test]
fn the_anchor_source_is_consulted_with_the_envelope_sender_and_epoch() {
    let contact = Contact::new();
    let mut store = MemoryStore::default();
    contact.answer(&mut store);

    let source = RecordingAnchorSource {
        identity: identity_of(&contact.a),
        cached_calls: Cell::new(None),
        registry_calls: Cell::new(None),
    };
    let checked = block_on(receive_dm_checked_v2(
        &mut store,
        &contact.receive_input(&contact.wire),
        &source,
        &mut SequentialRng::new(0x60),
    ))
    .expect("checked receive");

    assert_eq!(checked.identity, Some(IdentityBindingVerdictV2::Bound));
    assert_eq!(
        source.cached_calls.get(),
        Some((contact.a.user_uuid(), contact.a.key_epoch_id())),
        "the source is asked with the sender and epoch from the verified envelope"
    );
    assert_eq!(
        source.registry_calls.get(),
        Some((contact.a.user_uuid(), contact.a.key_epoch_id())),
        "the registry anchor uses the same verified envelope ids"
    );
    assert_eq!(checked.account_identity, Some(identity_of(&contact.a)));
    assert_eq!(opened_plaintext(&checked.outcome), contact.plaintext);
}

#[test]
fn a_matching_cached_anchor_binds_the_sender_bundle() {
    let contact = Contact::new();
    let mut store = MemoryStore::default();
    contact.answer(&mut store);

    let cached = identity_of(&contact.a);
    let anchors = FscpV2IdentityAnchorsV2 {
        cached: Some(&cached),
        registry: None,
    };
    let checked = block_on(receive_dm_checked_v2(
        &mut store,
        &contact.receive_input(&contact.wire),
        &anchors,
        &mut SequentialRng::new(0x60),
    ))
    .expect("checked receive");

    assert_eq!(checked.identity, Some(IdentityBindingVerdictV2::Bound));
    assert_eq!(
        checked.account_identity,
        Some(identity_of(&contact.a)),
        "the bound verdict carries the same identity the anchor holds"
    );
    assert_eq!(opened_plaintext(&checked.outcome), contact.plaintext);
}

#[test]
fn a_foreign_cached_anchor_rebinds_before_any_session_access() {
    let contact = Contact::new();
    let mut store = MemoryStore::default();
    contact.answer(&mut store);

    let foreign = identity_of(&contact.b);
    let anchors = FscpV2IdentityAnchorsV2 {
        cached: Some(&foreign),
        registry: None,
    };
    let session_before = store.sessions.get(&contact.session_id).cloned();
    let reads = store.session_reads.get();
    let writes = store.session_writes.get();
    let stored_writes = store.stored_writes.get();

    let error = block_on(receive_dm_checked_v2(
        &mut store,
        &contact.receive_input(&contact.wire),
        &anchors,
        &mut SequentialRng::new(0x60),
    ))
    .expect_err("a foreign anchor is an identity rebind");

    match error {
        FscpV2CheckedReceiveError::SenderBundle(SenderBundleError::IdentityRebind) => {}
        other => panic!("expected SenderBundle(IdentityRebind), got {other:?}"),
    }
    assert_eq!(
        store.session_reads.get(),
        reads,
        "the rebind is refused before the session is read"
    );
    assert_eq!(
        store.session_writes.get(),
        writes,
        "the rebind is refused before the session is written"
    );
    assert_eq!(
        store.stored_writes.get(),
        stored_writes,
        "no replay record is written for a rejected wire"
    );
    assert!(store.stored.is_empty(), "no plaintext is stored");
    assert_eq!(
        store.sessions.get(&contact.session_id).cloned(),
        session_before,
        "the ratchet state is untouched"
    );
}

#[test]
fn an_exact_replay_is_stored_before_the_anchors() {
    let contact = Contact::new();
    let mut store = MemoryStore::default();
    contact.answer(&mut store);

    let cached = identity_of(&contact.a);
    let matching = FscpV2IdentityAnchorsV2 {
        cached: Some(&cached),
        registry: None,
    };
    let first = block_on(receive_dm_checked_v2(
        &mut store,
        &contact.receive_input(&contact.wire),
        &matching,
        &mut SequentialRng::new(0x60),
    ))
    .expect("first receive");
    assert_eq!(first.identity, Some(IdentityBindingVerdictV2::Bound));
    let first_stored = match &first.outcome {
        FscpV2ReceiveOutcomeV2::Opened(opened) => opened.stored.clone(),
        other => panic!("expected Opened, got {other:?}"),
    };

    let session_before = store.sessions.get(&contact.session_id).cloned();
    let reads = store.session_reads.get();
    let writes = store.session_writes.get();
    let stored_writes = store.stored_writes.get();

    let foreign = identity_of(&contact.b);
    let mismatched = FscpV2IdentityAnchorsV2 {
        cached: Some(&foreign),
        registry: None,
    };
    let replay = block_on(receive_dm_checked_v2(
        &mut store,
        &contact.receive_input(&contact.wire),
        &mismatched,
        &mut SequentialRng::new(0x60),
    ))
    .expect("exact replay");

    assert_eq!(
        replay.identity, None,
        "a replay is terminal before the anchors are consulted (D37/D42)"
    );
    assert_eq!(
        replay.account_identity, None,
        "a replay carries no account identity to cache"
    );
    match replay.outcome {
        FscpV2ReceiveOutcomeV2::Stored(stored) => assert_eq!(stored, first_stored),
        other => panic!("expected Stored, got {other:?}"),
    }
    assert_eq!(store.session_reads.get(), reads);
    assert_eq!(store.session_writes.get(), writes);
    assert_eq!(store.stored_writes.get(), stored_writes);
    assert_eq!(
        store.sessions.get(&contact.session_id).cloned(),
        session_before
    );
}

#[test]
fn a_bundle_less_second_message_has_no_identity() {
    let mut contact = Contact::new();
    let mut store = MemoryStore::default();
    contact.answer(&mut store);

    let no_anchors = FscpV2IdentityAnchorsV2 {
        cached: None,
        registry: None,
    };
    block_on(receive_dm_checked_v2(
        &mut store,
        &contact.receive_input(&contact.wire),
        &no_anchors,
        &mut SequentialRng::new(0x60),
    ))
    .expect("first receive");

    let second = contact.second_wire();
    // Anchors are ignored for a bundle-less wire: a foreign anchor cannot
    // reject a message that carries no account identity at all.
    let foreign = identity_of(&contact.b);
    let mismatched = FscpV2IdentityAnchorsV2 {
        cached: Some(&foreign),
        registry: None,
    };
    let checked = block_on(receive_dm_checked_v2(
        &mut store,
        &contact.receive_input(&second),
        &mismatched,
        &mut SequentialRng::new(0x61),
    ))
    .expect("second receive");

    assert_eq!(
        checked.identity, None,
        "a wire without senderDeviceKeyBundle has no D54 verdict"
    );
    assert_eq!(
        checked.account_identity, None,
        "a wire without senderDeviceKeyBundle carries no account identity"
    );
    assert_eq!(opened_plaintext(&checked.outcome), contact.plaintext);
}

#[test]
fn a_mismatched_registry_anchor_rebinds_and_a_matching_one_binds() {
    // Negative: the registry knows another account identity for the sender.
    let contact = Contact::new();
    let mut store = MemoryStore::default();
    contact.answer(&mut store);
    let foreign = identity_of(&contact.b);
    let anchors = FscpV2IdentityAnchorsV2 {
        cached: None,
        registry: Some(&foreign),
    };
    let reads = store.session_reads.get();
    let writes = store.session_writes.get();
    let stored_writes = store.stored_writes.get();

    let error = block_on(receive_dm_checked_v2(
        &mut store,
        &contact.receive_input(&contact.wire),
        &anchors,
        &mut SequentialRng::new(0x60),
    ))
    .expect_err("a foreign registry anchor is an identity rebind");
    match error {
        FscpV2CheckedReceiveError::SenderBundle(SenderBundleError::IdentityRebind) => {}
        other => panic!("expected SenderBundle(IdentityRebind), got {other:?}"),
    }
    assert_eq!(store.session_reads.get(), reads);
    assert_eq!(store.session_writes.get(), writes);
    assert_eq!(store.stored_writes.get(), stored_writes);

    // Positive control: the same wire and registry path with the matching
    // identity binds and opens.
    let control = Contact::new();
    let mut control_store = MemoryStore::default();
    control.answer(&mut control_store);
    let matching_identity = identity_of(&control.a);
    let matching = FscpV2IdentityAnchorsV2 {
        cached: None,
        registry: Some(&matching_identity),
    };
    let checked = block_on(receive_dm_checked_v2(
        &mut control_store,
        &control.receive_input(&control.wire),
        &matching,
        &mut SequentialRng::new(0x62),
    ))
    .expect("matching registry anchor");
    assert_eq!(checked.identity, Some(IdentityBindingVerdictV2::Bound));
    assert_eq!(
        checked.account_identity,
        Some(identity_of(&control.a)),
        "the registry-bound control exposes the verified identity"
    );
    assert_eq!(opened_plaintext(&checked.outcome), control.plaintext);
}
