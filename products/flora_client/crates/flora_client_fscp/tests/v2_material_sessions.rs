#![cfg(feature = "fcs2")]

//! Directed-session establishment on v2 device material (`FCS2-5b`, slice 5c).
//!
//! The material owns the private halves and assembles the PQXDH kernel input
//! itself, so these tests drive the path an FFI/native host will use:
//! `establish_outbound_session` → `send_dm_v2` → wire → parser →
//! `establish_inbound_session` → `receive_dm_v2`.
//!
//! Every bundle, PQXDH derivation, ratchet step and AEAD operation is real; the
//! store double is test-only because production has no in-memory default.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::future::{Future, ready};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    ActiveDeviceBundleV2, EnvelopeRecipientPolicyV2, FscpV2EstablishedInboundSessionV2,
    FscpV2EstablishedOutboundSessionV2, FscpV2OutboxStore, FscpV2ReceiveDmInputV2,
    FscpV2ReceiveOutcomeV2, FscpV2ReplayStore, FscpV2SendDmInputV2, FscpV2SendRecipientV2,
    FscpV2SessionError, FscpV2SessionRecordV2, FscpV2SessionStore, HandshakeInputV2,
    MessageReplayKeyV2, OwnEnvelopeRecipientV2, PersistedOutboundSendV2, PqxdhError,
    RatchetPositionV2, SecureRandom, SenderInboundStateV2, StoredInboundResultV2, X25519PublicKey,
    receive_dm_v2, recipient_entry_for_device_v2, send_dm_v2, verify_dm_envelope_v2,
};
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialV2, FscpV2MaterialSessionError,
    FscpV2OneTimePreKeyPartsV2,
};
use fscp_client::v2::SenderDeviceStatusV2;
use fscp_core::v2::{
    DeviceKeyRefV2, HandshakeV2, conversation_uuid_dm_v2, decode_base64url_strict_v2,
    encode_base64url_v2,
};
use fscp_crypto::CryptoError;
use serde_json::{Value, json};
use uuid::Uuid;

const OWNER_A: &str = "material-a@example.test";
const OWNER_B: &str = "material-b@example.test";
const CREATED_AT: &str = "2026-12-04T09:10:11.012Z";
const RECEIVED_AT: i64 = 1_765_000_000;

const A_USER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const A_DEVICE: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaab";
const A_EPOCH: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaac";
const A_SIGNED_PRE_KEY: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaad";

const B_USER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const B_DEVICE: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbc";
const B_EPOCH: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbd";
const B_SIGNED_PRE_KEY: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbe";
const B_ONE_TIME_PRE_KEY_A: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbf";
const B_ONE_TIME_PRE_KEY_B: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbc000";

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
const B_ONE_TIME_DH_SECRET_A: &[u8] = &[0x38; 32];
const B_ONE_TIME_ML_KEM_SEED_A: &[u8] = &[0x39; 64];
const B_ONE_TIME_DH_SECRET_B: &[u8] = &[0x3a; 32];
const B_ONE_TIME_ML_KEM_SEED_B: &[u8] = &[0x3b; 64];

// ---------------------------------------------------------------------------
// Deterministic executor (same shape as the other v2 session tests)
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

/// Failure of the store double; the in-memory store itself never fails, so the
/// tests only prove the success path of the ports.
#[derive(Debug)]
struct StoreError;

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("v2 store failed")
    }
}

impl std::error::Error for StoreError {}

/// Owner-scoped in-memory store implementing the replay, session and outbox
/// ports with one error type, as a single host vault does. Reads and writes are
/// counted so the refusal tests can prove a store was (not) touched.
#[derive(Default)]
struct MemoryStore {
    stored: HashMap<MessageReplayKeyV2, StoredInboundResultV2>,
    positions: HashSet<RatchetPositionV2>,
    sessions: HashMap<(String, String), FscpV2SessionRecordV2>,
    sends: HashMap<Uuid, PersistedOutboundSendV2>,
    session_reads: Cell<usize>,
    session_writes: Cell<usize>,
}

impl MemoryStore {
    fn record(&self, owner_norm: &str, session_id: &str) -> FscpV2SessionRecordV2 {
        self.sessions
            .get(&(owner_norm.to_owned(), session_id.to_owned()))
            .cloned()
            .expect("stored session record")
    }
}

impl FscpV2ReplayStore for MemoryStore {
    type Error = StoreError;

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

impl FscpV2SessionStore for MemoryStore {
    type Error = StoreError;

    fn get_session(
        &self,
        owner_norm: &str,
        session_id: &str,
    ) -> impl Future<Output = Result<Option<FscpV2SessionRecordV2>, Self::Error>> {
        self.session_reads.set(self.session_reads.get() + 1);
        ready(Ok(self
            .sessions
            .get(&(owner_norm.to_owned(), session_id.to_owned()))
            .cloned()))
    }

    fn put_session(
        &mut self,
        owner_norm: &str,
        record: &FscpV2SessionRecordV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.session_writes.set(self.session_writes.get() + 1);
        self.sessions.insert(
            (owner_norm.to_owned(), record.session_id.clone()),
            record.clone(),
        );
        ready(Ok(()))
    }

    fn delete_session(
        &mut self,
        owner_norm: &str,
        session_id: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.sessions
            .remove(&(owner_norm.to_owned(), session_id.to_owned()));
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
// Deterministic entropy (test key material only)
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
// Deterministic material for the two ends of one conversation
// ---------------------------------------------------------------------------

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("fixture uuid")
}

fn material_a() -> FscpV2DeviceMaterialV2 {
    FscpV2DeviceMaterialV2::from_parts(FscpV2DeviceMaterialPartsV2 {
        user_uuid: uuid(A_USER),
        device_uuid: uuid(A_DEVICE),
        key_epoch_id: uuid(A_EPOCH),
        signed_pre_key_id: uuid(A_SIGNED_PRE_KEY),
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

fn material_b() -> FscpV2DeviceMaterialV2 {
    let one_time_pre_keys = [
        FscpV2OneTimePreKeyPartsV2 {
            pre_key_id: uuid(B_ONE_TIME_PRE_KEY_A),
            dh_secret_key: B_ONE_TIME_DH_SECRET_A,
            ml_kem_seed: B_ONE_TIME_ML_KEM_SEED_A,
        },
        FscpV2OneTimePreKeyPartsV2 {
            pre_key_id: uuid(B_ONE_TIME_PRE_KEY_B),
            dh_secret_key: B_ONE_TIME_DH_SECRET_B,
            ml_kem_seed: B_ONE_TIME_ML_KEM_SEED_B,
        },
    ];
    FscpV2DeviceMaterialV2::from_parts(FscpV2DeviceMaterialPartsV2 {
        user_uuid: uuid(B_USER),
        device_uuid: uuid(B_DEVICE),
        key_epoch_id: uuid(B_EPOCH),
        signed_pre_key_id: uuid(B_SIGNED_PRE_KEY),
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

/// One established initiator session plus the material that owns both ends.
struct Outbound {
    a: FscpV2DeviceMaterialV2,
    b: FscpV2DeviceMaterialV2,
    recipient: ActiveDeviceBundleV2,
    a_bundle: Value,
    established: FscpV2EstablishedOutboundSessionV2,
    store: MemoryStore,
}

fn outbound_with(recipient_one_time_pre_key_id: Option<&str>) -> Outbound {
    let a = material_a();
    let b = material_b();
    let bundle = b.active_device_bundle().expect("responder active bundle");
    let recipient = ActiveDeviceBundleV2::verify(&bundle).expect("verified responder bundle");
    // A publishes no one-time pre-keys, so its active bundle is already the
    // §3.3 envelope copy with `oneTimePreKeys: []`.
    let a_bundle = a.active_device_bundle().expect("initiator active bundle");
    let mut store = MemoryStore::default();
    let established = block_on(a.establish_outbound_session(
        &mut store,
        &mut SequentialRng::new(0x40),
        OWNER_A,
        &recipient,
        recipient_one_time_pre_key_id,
    ))
    .expect("outbound establishment");
    Outbound {
        a,
        b,
        recipient,
        a_bundle,
        established,
        store,
    }
}

// ---------------------------------------------------------------------------
// One full conversation
// ---------------------------------------------------------------------------

struct WireFacts {
    wire_handshake: HandshakeV2,
    handshake_input: HandshakeInputV2,
    ratchet_dh_public_key: X25519PublicKey,
}

fn parse_wire(wire: &str, own: &OwnEnvelopeRecipientV2) -> WireFacts {
    let verified = verify_dm_envelope_v2(wire).expect("verified envelope");
    let recipient =
        recipient_entry_for_device_v2(verified.envelope(), own).expect("recipient entry");
    let wire_handshake = recipient
        .handshake
        .as_ref()
        .expect("handshake block")
        .clone();
    let ephemeral = decode_base64url_strict_v2(&wire_handshake.ephemeral_public_key_base64_url)
        .expect("ephemeral");
    let ratchet = decode_base64url_strict_v2(&recipient.ratchet_header.dh_public_base64_url)
        .expect("dhPublic");
    let kem = decode_base64url_strict_v2(&wire_handshake.kem_ciphertext_base64_url)
        .expect("ml-kem ciphertext");
    let handshake_input = HandshakeInputV2 {
        recipient_device_key_id: wire_handshake.recipient_device_key_id,
        recipient_signed_pre_key_id: wire_handshake.recipient_signed_pre_key_id,
        recipient_one_time_pre_key_id: wire_handshake.recipient_one_time_pre_key_id,
        ephemeral_public_key: X25519PublicKey::from_slice(&ephemeral).expect("ephemeral key"),
        ml_kem_ciphertext: kem,
    };
    WireFacts {
        wire_handshake,
        handshake_input,
        ratchet_dh_public_key: X25519PublicKey::from_slice(&ratchet).expect("ratchet key"),
    }
}

struct Conversation {
    established: FscpV2EstablishedOutboundSessionV2,
    answered: FscpV2EstablishedInboundSessionV2,
    facts: WireFacts,
    outcome: FscpV2ReceiveOutcomeV2,
    plaintext: Value,
    wire: String,
    store_a: MemoryStore,
    store_b: MemoryStore,
    responder_device_key_id: Uuid,
}

fn run_conversation(recipient_one_time_pre_key_id: Option<&str>) -> Conversation {
    let Outbound {
        a,
        b,
        recipient,
        a_bundle,
        established,
        store,
    } = outbound_with(recipient_one_time_pre_key_id);
    let responder_device_key_id = recipient.device_key_id();
    let send_recipient = FscpV2SendRecipientV2 {
        user_uuid: b.user_uuid(),
        device_uuid: b.device_uuid(),
        recipient_device_key_id: responder_device_key_id,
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
        device_key_id: responder_device_key_id,
    }];
    let policy = EnvelopeRecipientPolicyV2 {
        sender_user_uuid: a.user_uuid(),
        sender_device_uuid: a.device_uuid(),
        receiver_user_uuid: b.user_uuid(),
        sender_devices: &sender_devices,
        receiver_devices: &receiver_devices,
        sender_other_epoch_devices: &[],
    };
    let plaintext = json!({
        "type": "blocks",
        "version": 2,
        "blocks": [{"kind": "text", "body": "FCS-2 directed session on v2 device material"}],
        "clientCreatedAt": CREATED_AT,
        "frankingKeyBase64Url": null,
    });
    let message_uuid = uuid("0192f3a4-5b6c-7d8e-9f01-0000000005c0");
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
    let mut store_a = store;
    let sent = block_on(send_dm_v2(
        &mut store_a,
        &a,
        &mut SequentialRng::new(0x50),
        OWNER_A,
        &send_input,
        &policy,
    ))
    .expect("first send");
    let wire = sent.built.wire;

    let own = OwnEnvelopeRecipientV2 {
        user_uuid: b.user_uuid(),
        device_uuid: b.device_uuid(),
        device_key_id: responder_device_key_id,
    };
    let facts = parse_wire(&wire, &own);
    let mut store_b = MemoryStore::default();
    let answered = block_on(b.establish_inbound_session(
        &mut store_b,
        OWNER_B,
        a.user_uuid(),
        a.device_uuid(),
        a.key_epoch_id(),
        a.identity_dh_public_key(),
        &facts.handshake_input,
        &facts.wire_handshake.session_id_base64_url,
        facts.ratchet_dh_public_key,
    ))
    .expect("inbound establishment");

    let sender = SenderInboundStateV2 {
        status: SenderDeviceStatusV2::Active,
        epoch_current: true,
        bundle_revision_retained: true,
    };
    let receive_input = FscpV2ReceiveDmInputV2 {
        wire: &wire,
        owner_user_uuid: OWNER_B,
        own: &own,
        sender: &sender,
        expected_sender: None,
        received_at_unix_seconds: RECEIVED_AT,
    };
    let outcome = block_on(receive_dm_v2(
        &mut store_b,
        &receive_input,
        &mut SequentialRng::new(0x60),
    ))
    .expect("receive");

    Conversation {
        established,
        answered,
        facts,
        outcome,
        plaintext,
        wire,
        store_a,
        store_b,
        responder_device_key_id,
    }
}

// ---------------------------------------------------------------------------
// Establishment persistence
// ---------------------------------------------------------------------------

#[test]
fn an_outbound_material_session_is_persisted_and_never_overwritten() {
    let a = material_a();
    let b = material_b();
    let bundle = b.active_device_bundle().expect("responder active bundle");
    let recipient = ActiveDeviceBundleV2::verify(&bundle).expect("verified responder bundle");
    let mut store = MemoryStore::default();

    let first = block_on(a.establish_outbound_session(
        &mut store,
        &mut SequentialRng::new(0x40),
        OWNER_A,
        &recipient,
        Some(B_ONE_TIME_PRE_KEY_A),
    ))
    .expect("first establishment");
    assert_eq!(store.session_writes.get(), 1);
    let stored = store.record(OWNER_A, &first.session_id);
    assert_eq!(stored.own_device_uuid, a.device_uuid());

    // The same RNG stream reproduces the same PQXDH transcript and sessionId,
    // so the second establishment hits the no-overwrite guard.
    let error = block_on(a.establish_outbound_session(
        &mut store,
        &mut SequentialRng::new(0x40),
        OWNER_A,
        &recipient,
        Some(B_ONE_TIME_PRE_KEY_A),
    ))
    .expect_err("repeated establishment");
    match error {
        FscpV2MaterialSessionError::Session(FscpV2SessionError::SessionAlreadyExists {
            session_id,
        }) => assert_eq!(session_id, first.session_id),
        other => panic!("expected SessionAlreadyExists, got {other:?}"),
    }
    assert_eq!(
        store.session_writes.get(),
        1,
        "an existing session is never rewritten"
    );
    assert_eq!(store.record(OWNER_A, &first.session_id), stored);
}

// ---------------------------------------------------------------------------
// Full roundtrip through material establishment
// ---------------------------------------------------------------------------

#[test]
fn material_sessions_carry_the_first_dm_and_open_it() {
    let conversation = run_conversation(Some(B_ONE_TIME_PRE_KEY_A));

    assert!(conversation.wire.starts_with("fscp2:"));
    assert_eq!(
        conversation
            .facts
            .wire_handshake
            .recipient_one_time_pre_key_id,
        Some(uuid(B_ONE_TIME_PRE_KEY_A)),
        "the handshake names the selected one-time pre-key"
    );
    assert_eq!(
        conversation.facts.wire_handshake.recipient_device_key_id,
        conversation.responder_device_key_id
    );
    assert_eq!(
        conversation.answered.session_id,
        conversation.established.session_id
    );

    match &conversation.outcome {
        FscpV2ReceiveOutcomeV2::Opened(opened) => {
            let plaintext: Value =
                serde_json::from_str(&opened.opened.plaintext_json).expect("plaintext JSON");
            assert_eq!(plaintext, conversation.plaintext);
        }
        other => panic!("expected Opened, got {other:?}"),
    }

    let initiator_record = conversation
        .store_a
        .record(OWNER_A, &conversation.established.session_id);
    assert_eq!(initiator_record.state["sendN"].as_u64(), Some(1));
    let responder_record = conversation
        .store_b
        .record(OWNER_B, &conversation.answered.session_id);
    assert_eq!(responder_record.state["recvN"].as_u64(), Some(1));
    assert_eq!(conversation.store_b.stored.len(), 1);
}

#[test]
fn the_signed_pre_key_fallback_establishes_and_opens_without_an_opk() {
    let conversation = run_conversation(None);

    assert!(
        conversation
            .facts
            .handshake_input
            .recipient_one_time_pre_key_id
            .is_none(),
        "the fallback handshake names no one-time pre-key"
    );
    assert_eq!(
        conversation.answered.session_id,
        conversation.established.session_id
    );
    match &conversation.outcome {
        FscpV2ReceiveOutcomeV2::Opened(opened) => {
            let plaintext: Value =
                serde_json::from_str(&opened.opened.plaintext_json).expect("plaintext JSON");
            assert_eq!(plaintext, conversation.plaintext);
        }
        other => panic!("expected Opened, got {other:?}"),
    }
    let responder_record = conversation
        .store_b
        .record(OWNER_B, &conversation.answered.session_id);
    assert_eq!(responder_record.state["recvN"].as_u64(), Some(1));
}

// ---------------------------------------------------------------------------
// Handshake refusals: no session and no store access
// ---------------------------------------------------------------------------

#[test]
fn a_handshake_naming_an_absent_one_time_pre_key_is_refused_before_any_store_access() {
    let Outbound {
        a, b, established, ..
    } = outbound_with(Some(B_ONE_TIME_PRE_KEY_A));
    let unknown = uuid("99999999-9999-4999-8999-999999999999");
    let mut handshake = established.handshake.clone();
    handshake.recipient_one_time_pre_key_id = Some(unknown);
    let mut store = MemoryStore::default();

    let error = block_on(b.establish_inbound_session(
        &mut store,
        OWNER_B,
        a.user_uuid(),
        a.device_uuid(),
        a.key_epoch_id(),
        a.identity_dh_public_key(),
        &handshake,
        "not-reached-session-id",
        a.identity_dh_public_key(),
    ))
    .expect_err("absent one-time pre-key");

    match &error {
        FscpV2MaterialSessionError::MissingOneTimePreKey { pre_key_id } => {
            assert_eq!(pre_key_id, &unknown.to_string());
        }
        other => panic!("expected MissingOneTimePreKey, got {other:?}"),
    }
    assert!(store.sessions.is_empty());
    assert_eq!(store.session_reads.get(), 0, "the store is never read");
    assert_eq!(store.session_writes.get(), 0);
}

#[test]
fn a_handshake_naming_another_device_key_is_refused_without_a_session() {
    let Outbound {
        a, b, established, ..
    } = outbound_with(Some(B_ONE_TIME_PRE_KEY_A));
    let mut handshake = established.handshake.clone();
    handshake.recipient_device_key_id = uuid("99999999-9999-4999-8999-999999999998");
    let mut store = MemoryStore::default();

    let error = block_on(b.establish_inbound_session(
        &mut store,
        OWNER_B,
        a.user_uuid(),
        a.device_uuid(),
        a.key_epoch_id(),
        a.identity_dh_public_key(),
        &handshake,
        &established.session_id,
        a.identity_dh_public_key(),
    ))
    .expect_err("device key mismatch");

    assert!(
        matches!(
            error,
            FscpV2MaterialSessionError::Session(FscpV2SessionError::Pqxdh(
                PqxdhError::RecipientDeviceKeyMismatch
            ))
        ),
        "expected RecipientDeviceKeyMismatch, got {error:?}"
    );
    assert!(store.sessions.is_empty());
    assert_eq!(store.session_writes.get(), 0);
}

// ---------------------------------------------------------------------------
// Redaction
// ---------------------------------------------------------------------------

fn hex(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push_str(&format!("{byte:02x}"));
    }
    encoded
}

fn assert_no_private_half(label: &str, rendered: &str) {
    for secret in [
        B_IDENTITY_DH_SECRET,
        B_SIGNED_PRE_KEY_DH_SECRET,
        B_SIGNED_PRE_KEY_ML_KEM_SEED,
        B_ONE_TIME_DH_SECRET_A,
        B_ONE_TIME_ML_KEM_SEED_A,
    ] {
        assert!(
            !rendered.contains(&encode_base64url_v2(secret)),
            "{label} must not contain a base64url private half"
        );
        assert!(
            !rendered.contains(&hex(secret)),
            "{label} must not contain a hex private half"
        );
    }
    assert!(
        !rendered.contains("49, 49, 49, 49"),
        "{label} must not contain a decimal private half"
    );
}

#[test]
fn material_session_errors_redact_key_material() {
    let Outbound {
        a, b, established, ..
    } = outbound_with(Some(B_ONE_TIME_PRE_KEY_A));

    let unknown = uuid("99999999-9999-4999-8999-999999999999");
    let mut missing_handshake = established.handshake.clone();
    missing_handshake.recipient_one_time_pre_key_id = Some(unknown);
    let missing = block_on(b.establish_inbound_session(
        &mut MemoryStore::default(),
        OWNER_B,
        a.user_uuid(),
        a.device_uuid(),
        a.key_epoch_id(),
        a.identity_dh_public_key(),
        &missing_handshake,
        &established.session_id,
        a.identity_dh_public_key(),
    ))
    .expect_err("absent one-time pre-key");
    assert!(missing.to_string().contains(&unknown.to_string()));

    let mut mismatched_handshake = established.handshake.clone();
    mismatched_handshake.recipient_device_key_id = uuid("99999999-9999-4999-8999-999999999998");
    let mismatched = block_on(b.establish_inbound_session(
        &mut MemoryStore::default(),
        OWNER_B,
        a.user_uuid(),
        a.device_uuid(),
        a.key_epoch_id(),
        a.identity_dh_public_key(),
        &mismatched_handshake,
        &established.session_id,
        a.identity_dh_public_key(),
    ))
    .expect_err("device key mismatch");

    for (label, error) in [("missing", &missing), ("mismatched", &mismatched)] {
        assert_no_private_half(&format!("{label} Debug"), &format!("{error:?}"));
        assert_no_private_half(&format!("{label} Display"), &error.to_string());
    }
}
