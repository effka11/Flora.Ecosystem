#![cfg(feature = "fcs2")]

//! Outbound DM send over persisted directed sessions (`src/v2.rs::send_dm_v2`)
//! against an in-memory double: ratchet advance per recipient, exact-wire
//! outbox persistence (D37/D42), and the compromised/missing-session refusals.
//!
//! The session fixture is a deterministic §10.1 `state` object restored through
//! `restore_session_from_ratchet_state_v2`, not a PQXDH handshake: the receive
//! side is a later slice. The signer is a real Ed25519 + ML-DSA-65 hybrid, so
//! nothing in the build/verify path is mocked. The store double is test-only;
//! production has no in-memory default.

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt;
use std::future::{Future, ready};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    FscpV2OutboxStore, FscpV2SendDmInputV2, FscpV2SendError, FscpV2SendRecipientV2,
    FscpV2SessionRecordV2, FscpV2SessionStatus, FscpV2SessionStore, PersistedOutboundSendV2,
    SecureRandom, restore_session_from_ratchet_state_v2, send_dm_v2,
};
use fscp_client::v2::{
    EnvelopeRecipientPolicyV2, EnvelopeSignerV2, device_key_id_v2, encode_base64url_v2,
};
use fscp_core::v2::{
    DeviceKeyRefV2, SenderSignatureV2, SenderSigningPublicKeyV2, conversation_uuid_dm_v2,
};
use fscp_crypto::CryptoError;
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::v2::X25519SecretKey;
use ml_dsa::Keypair as _;
use serde_json::{Value, json};
use uuid::Uuid;

const OWNER: &str = "11111111-1111-4111-8111-111111111111";
const SENDER_DEVICE: &str = "22222222-2222-4222-8222-222222222222";
const RECIPIENT_USER: &str = "33333333-3333-4333-8333-333333333333";
const RECIPIENT_DEVICE: &str = "44444444-4444-4444-8444-444444444444";
const RECIPIENT_EPOCH: &str = "55555555-5555-4555-8555-555555555555";
const SENDER_EPOCH: &str = "66666666-6666-4666-8666-666666666666";
const CREATED_AT: &str = "2026-11-27T12:34:56.789Z";

// ---------------------------------------------------------------------------
// Deterministic executor (same shape as `tests/v2.rs`)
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

/// Failure of the store double: one injected outbox write.
#[derive(Debug, PartialEq, Eq)]
enum StoreError {
    OutboxWrite,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("outbox write failed")
    }
}

impl std::error::Error for StoreError {}

/// Single-owner in-memory store; the owner argument carries no state here.
/// Reads and writes are counted so the empty-owner test can prove the store was
/// never touched.
#[derive(Default)]
struct MemoryStore {
    sessions: HashMap<String, FscpV2SessionRecordV2>,
    sends: HashMap<Uuid, PersistedOutboundSendV2>,
    outbox_failures_left: Cell<usize>,
    reads: Cell<usize>,
    session_writes: Cell<usize>,
}

impl FscpV2SessionStore for MemoryStore {
    type Error = StoreError;

    fn get_session(
        &self,
        _owner_norm: &str,
        session_id: &str,
    ) -> impl Future<Output = Result<Option<FscpV2SessionRecordV2>, Self::Error>> {
        self.reads.set(self.reads.get() + 1);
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
        if self.outbox_failures_left.get() > 0 {
            self.outbox_failures_left
                .set(self.outbox_failures_left.get() - 1);
            return ready(Err(StoreError::OutboxWrite));
        }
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
// Deterministic entropy and real hybrid signing (test key material only)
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

struct HybridSigner {
    ed25519_seed: [u8; 32],
    ml_dsa_seed: [u8; 32],
}

impl HybridSigner {
    fn new(seed: u8) -> Self {
        Self {
            ed25519_seed: [seed; 32],
            ml_dsa_seed: [seed ^ 0x5a; 32],
        }
    }

    fn ml_dsa_key(&self) -> ml_dsa::SigningKey<ml_dsa::MlDsa65> {
        ml_dsa::SigningKey::from_seed(&ml_dsa::Seed::from(self.ml_dsa_seed))
    }
}

impl EnvelopeSignerV2 for HybridSigner {
    fn signing_public_key(&self) -> SenderSigningPublicKeyV2 {
        SenderSigningPublicKeyV2 {
            ed25519_public_key: *Ed25519Keypair::from_seed(&self.ed25519_seed)
                .public_key()
                .as_bytes(),
            ml_dsa_65_public_key: self
                .ml_dsa_key()
                .verifying_key()
                .encode()
                .as_slice()
                .to_vec(),
        }
    }

    fn sign(&self, preimage: &[u8]) -> Result<SenderSignatureV2, String> {
        let ed25519 = Ed25519Keypair::from_seed(&self.ed25519_seed).sign_detached(preimage);
        let ml_dsa = ml_dsa::Signer::try_sign(&self.ml_dsa_key(), preimage)
            .map_err(|error| format!("ML-DSA-65 signing failed: {error}"))?;
        Ok(SenderSignatureV2 {
            ed25519_signature: *ed25519.as_bytes(),
            ml_dsa_65_signature: ml_dsa.encode().as_slice().to_vec(),
        })
    }
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("uuid")
}

fn message_uuid(tag: u32) -> Uuid {
    Uuid::parse_str(&format!("0192f3a4-5b6c-7d8e-9f01-{tag:012x}")).expect("message uuid")
}

fn key32(tag: u8) -> String {
    let mut bytes = [0_u8; 32];
    for (position, byte) in bytes.iter_mut().enumerate() {
        *byte = tag.wrapping_add(position as u8);
    }
    encode_base64url_v2(&bytes)
}

fn session_id() -> String {
    encode_base64url_v2(&[0x11; 32])
}

/// §10.1 `state` object of a ready initiator session owned by `own_device`.
///
/// `dhSelfPublic` is derived from `dhSelfPrivate` because the restore path
/// rejects a state whose public half does not match its secret half.
fn state_json(own_device: Uuid, send_n: u64) -> Value {
    let local_secret = X25519SecretKey::from_bytes([0x21; 32]);
    json!({
        "version": 2,
        "sessionIdBase64Url": session_id(),
        "initiatorDeviceUuid": own_device.to_string(),
        "initiatorKeyEpochId": SENDER_EPOCH,
        "responderKeyEpochId": RECIPIENT_EPOCH,
        "rootKey": key32(0x30),
        "dhSelfPrivate": encode_base64url_v2(local_secret.as_bytes()),
        "dhSelfPublic": encode_base64url_v2(local_secret.public_key().as_bytes()),
        "dhPeerPublic": key32(0x50),
        "sendChainKey": key32(0x60),
        "recvChainKey": key32(0x70),
        "sendN": send_n,
        "recvN": 0,
        "pn": 0,
        "skipped": [],
    })
}

struct Fixture {
    send_recipient: FscpV2SendRecipientV2,
    conversation_uuid: Uuid,
    sender_devices: Vec<DeviceKeyRefV2>,
    receiver_devices: Vec<DeviceKeyRefV2>,
    plaintext: Value,
}

impl Fixture {
    fn new() -> Self {
        let sender_user = uuid(OWNER);
        let sender_device = uuid(SENDER_DEVICE);
        let recipient_user = uuid(RECIPIENT_USER);
        let recipient_device = uuid(RECIPIENT_DEVICE);
        let sender_epoch = uuid(SENDER_EPOCH);
        let recipient_epoch = uuid(RECIPIENT_EPOCH);
        Self {
            send_recipient: FscpV2SendRecipientV2 {
                user_uuid: recipient_user,
                device_uuid: recipient_device,
                recipient_device_key_id: device_key_id_v2(
                    &recipient_user,
                    &recipient_device,
                    &recipient_epoch,
                ),
                session_id: session_id(),
                handshake: None,
            },
            conversation_uuid: conversation_uuid_dm_v2(&sender_user, &recipient_user),
            sender_devices: vec![DeviceKeyRefV2 {
                user_uuid: sender_user,
                device_uuid: sender_device,
                device_key_id: device_key_id_v2(&sender_user, &sender_device, &sender_epoch),
            }],
            receiver_devices: vec![DeviceKeyRefV2 {
                user_uuid: recipient_user,
                device_uuid: recipient_device,
                device_key_id: device_key_id_v2(
                    &recipient_user,
                    &recipient_device,
                    &recipient_epoch,
                ),
            }],
            plaintext: json!({
                "type": "blocks",
                "version": 2,
                "blocks": [{"kind": "text", "body": "FCS-2 send over persisted sessions"}],
                "clientCreatedAt": CREATED_AT,
                "frankingKeyBase64Url": null,
            }),
        }
    }

    fn ready_record(&self, send_n: u64) -> FscpV2SessionRecordV2 {
        let own_device = uuid(SENDER_DEVICE);
        let state = state_json(own_device, send_n);
        let session =
            restore_session_from_ratchet_state_v2(&state, own_device).expect("restore session");
        FscpV2SessionRecordV2::from_session(own_device, &session).expect("snapshot session")
    }

    fn compromised_record(&self) -> FscpV2SessionRecordV2 {
        let own_device = uuid(SENDER_DEVICE);
        let state = state_json(own_device, 0);
        let mut session =
            restore_session_from_ratchet_state_v2(&state, own_device).expect("restore session");
        for _ in 0..3 {
            session.note_key_mismatch_suspect();
        }
        assert_eq!(session.status(), FscpV2SessionStatus::CompromisedLocal);
        FscpV2SessionRecordV2::from_session(own_device, &session)
            .expect("snapshot compromised session")
    }

    fn input(&self, message_uuid: Uuid) -> FscpV2SendDmInputV2<'_> {
        FscpV2SendDmInputV2 {
            conversation_uuid: self.conversation_uuid,
            key_epoch_id: uuid(SENDER_EPOCH),
            message_uuid,
            message_key_id: message_uuid,
            sender_user_uuid: uuid(OWNER),
            sender_device_uuid: uuid(SENDER_DEVICE),
            created_at: CREATED_AT,
            plaintext: &self.plaintext,
            recipients: std::slice::from_ref(&self.send_recipient),
            sender_device_key_bundle: None,
            frank_tag_base64_url: None,
        }
    }

    fn policy(&self) -> EnvelopeRecipientPolicyV2<'_> {
        EnvelopeRecipientPolicyV2 {
            sender_user_uuid: uuid(OWNER),
            sender_device_uuid: uuid(SENDER_DEVICE),
            receiver_user_uuid: uuid(RECIPIENT_USER),
            sender_devices: &self.sender_devices,
            receiver_devices: &self.receiver_devices,
            sender_other_epoch_devices: &[],
        }
    }
}

// ---------------------------------------------------------------------------
// Send orchestration
// ---------------------------------------------------------------------------

#[test]
fn send_advances_the_session_and_persists_the_exact_wire() {
    let fixture = Fixture::new();
    let mut store = MemoryStore::default();
    store.sessions.insert(session_id(), fixture.ready_record(0));
    let sent_uuid = message_uuid(1);

    let mut rng = SequentialRng::new(0x40);
    let sent = block_on(send_dm_v2(
        &mut store,
        &HybridSigner::new(0x33),
        &mut rng,
        OWNER,
        &fixture.input(sent_uuid),
        &fixture.policy(),
    ))
    .expect("send");

    assert!(sent.built.wire.starts_with("fscp2:"));
    assert_eq!(sent.persisted.message_uuid, sent_uuid);
    let outbox = store.sends.get(&sent_uuid).expect("outbox record");
    assert_eq!(outbox.wire, sent.built.wire);

    let saved = store.sessions.get(&session_id()).expect("session");
    assert_eq!(saved.status, FscpV2SessionStatus::Ready);
    assert_eq!(saved.own_device_uuid, uuid(SENDER_DEVICE));
    assert_eq!(saved.state["sendN"].as_u64(), Some(1));
    assert_eq!(saved.state["recvN"].as_u64(), Some(0));
}

#[test]
fn a_saved_session_carries_the_next_send() {
    let fixture = Fixture::new();
    let mut store = MemoryStore::default();
    store.sessions.insert(session_id(), fixture.ready_record(0));

    let mut rng = SequentialRng::new(0x40);
    let first = block_on(send_dm_v2(
        &mut store,
        &HybridSigner::new(0x33),
        &mut rng,
        OWNER,
        &fixture.input(message_uuid(1)),
        &fixture.policy(),
    ))
    .expect("first send");
    let second = block_on(send_dm_v2(
        &mut store,
        &HybridSigner::new(0x33),
        &mut rng,
        OWNER,
        &fixture.input(message_uuid(2)),
        &fixture.policy(),
    ))
    .expect("second send");

    let saved = store.sessions.get(&session_id()).expect("session");
    assert_eq!(saved.state["sendN"].as_u64(), Some(2));
    assert_eq!(store.sends.len(), 2);
    assert_ne!(first.persisted.wire, second.persisted.wire);
}

#[test]
fn a_missing_session_is_refused_before_any_write() {
    let fixture = Fixture::new();
    let mut store = MemoryStore::default();

    let mut rng = SequentialRng::new(0x40);
    let error = block_on(send_dm_v2(
        &mut store,
        &HybridSigner::new(0x33),
        &mut rng,
        OWNER,
        &fixture.input(message_uuid(1)),
        &fixture.policy(),
    ))
    .expect_err("missing session");

    match error {
        FscpV2SendError::MissingSession {
            session_id: missing,
        } => {
            assert_eq!(missing, session_id());
        }
        other => panic!("expected MissingSession, got {other:?}"),
    }
    assert!(store.sends.is_empty(), "nothing reaches the outbox");
    assert_eq!(store.session_writes.get(), 0);
}

#[test]
fn a_compromised_session_refuses_the_send() {
    let fixture = Fixture::new();
    let mut store = MemoryStore::default();
    store
        .sessions
        .insert(session_id(), fixture.compromised_record());

    let mut rng = SequentialRng::new(0x40);
    let error = block_on(send_dm_v2(
        &mut store,
        &HybridSigner::new(0x33),
        &mut rng,
        OWNER,
        &fixture.input(message_uuid(1)),
        &fixture.policy(),
    ))
    .expect_err("compromised session");

    assert!(
        matches!(error, FscpV2SendError::Session(_)),
        "expected a session restore refusal, got {error:?}"
    );
    assert!(store.sends.is_empty(), "no wire for a paused session");
    assert_eq!(store.session_writes.get(), 0);
}

#[test]
fn an_outbox_failure_still_persists_the_advanced_session() {
    let fixture = Fixture::new();
    let mut store = MemoryStore::default();
    store.sessions.insert(session_id(), fixture.ready_record(0));
    store.outbox_failures_left.set(1);

    let mut rng = SequentialRng::new(0x40);
    let error = block_on(send_dm_v2(
        &mut store,
        &HybridSigner::new(0x33),
        &mut rng,
        OWNER,
        &fixture.input(message_uuid(1)),
        &fixture.policy(),
    ))
    .expect_err("outbox write");

    assert!(
        matches!(error, FscpV2SendError::Outbox(StoreError::OutboxWrite)),
        "expected the outbox failure, got {error:?}"
    );
    assert!(
        store.sends.is_empty(),
        "the lost wire must not be retried under the same messageUuid"
    );
    let saved = store.sessions.get(&session_id()).expect("session");
    assert_eq!(
        saved.state["sendN"].as_u64(),
        Some(1),
        "the ratchet advance is kept even when the wire is lost"
    );
}

#[test]
fn a_session_bound_to_another_epoch_refuses_the_send_before_any_write() {
    let fixture = Fixture::new();
    let mut store = MemoryStore::default();
    store.sessions.insert(session_id(), fixture.ready_record(0));

    let mut input = fixture.input(message_uuid(1));
    input.key_epoch_id = uuid(RECIPIENT_EPOCH);

    let mut rng = SequentialRng::new(0x40);
    let error = block_on(send_dm_v2(
        &mut store,
        &HybridSigner::new(0x33),
        &mut rng,
        OWNER,
        &input,
        &fixture.policy(),
    ))
    .expect_err("epoch mismatch");

    match error {
        FscpV2SendError::EpochMismatch {
            session_id: mismatched,
        } => assert_eq!(mismatched, session_id()),
        other => panic!("expected EpochMismatch, got {other:?}"),
    }
    assert!(store.sends.is_empty(), "nothing reaches the outbox");
    assert_eq!(store.session_writes.get(), 0, "no session advance is saved");
}

#[test]
fn an_empty_owner_is_refused_without_store_access() {
    let fixture = Fixture::new();
    let mut store = MemoryStore::default();
    store.sessions.insert(session_id(), fixture.ready_record(0));

    let mut rng = SequentialRng::new(0x40);
    let error = block_on(send_dm_v2(
        &mut store,
        &HybridSigner::new(0x33),
        &mut rng,
        "   ",
        &fixture.input(message_uuid(1)),
        &fixture.policy(),
    ))
    .expect_err("empty owner");

    assert!(
        matches!(error, FscpV2SendError::EmptyOwner),
        "got {error:?}"
    );
    assert_eq!(store.reads.get(), 0, "no session read");
    assert_eq!(store.session_writes.get(), 0, "no session write");
    assert!(store.sends.is_empty(), "no outbox write");
}

#[test]
fn the_saved_record_debug_does_not_print_key_material() {
    let fixture = Fixture::new();
    let mut store = MemoryStore::default();
    store.sessions.insert(session_id(), fixture.ready_record(0));

    let mut rng = SequentialRng::new(0x40);
    block_on(send_dm_v2(
        &mut store,
        &HybridSigner::new(0x33),
        &mut rng,
        OWNER,
        &fixture.input(message_uuid(1)),
        &fixture.policy(),
    ))
    .expect("send");

    let saved = store.sessions.get(&session_id()).expect("session");
    let debug = format!("{saved:?}");
    for field in ["rootKey", "dhSelfPrivate", "sendChainKey", "recvChainKey"] {
        let secret = saved.state[field].as_str().expect(field);
        assert!(
            !debug.contains(secret),
            "{field} leaked into the record Debug output: {debug}"
        );
    }
}

#[test]
fn the_persisted_wire_is_the_built_wire_byte_for_byte() {
    let fixture = Fixture::new();
    let mut store = MemoryStore::default();
    store.sessions.insert(session_id(), fixture.ready_record(0));

    let mut rng = SequentialRng::new(0x40);
    let sent = block_on(send_dm_v2(
        &mut store,
        &HybridSigner::new(0x33),
        &mut rng,
        OWNER,
        &fixture.input(message_uuid(1)),
        &fixture.policy(),
    ))
    .expect("send");

    assert_eq!(
        sent.persisted.wire.as_bytes(),
        sent.built.wire.as_bytes(),
        "the outbox holds exactly the signed bytes"
    );
}
