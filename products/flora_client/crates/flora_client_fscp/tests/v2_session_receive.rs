#![cfg(feature = "fcs2")]

//! Inbound DM receive over persisted directed sessions
//! (`src/v2.rs::receive_dm_v2`) against an in-memory double: the replay gate
//! before unwrap (D37/D42), mismatch accounting on a failed open, and the
//! store-failure paths.
//!
//! The session pair is a matching §10.1 state restored through the production
//! `restore_session_from_ratchet_state_v2` path: initiator `sendChainKey` is
//! the responder `recvChainKey`, so the real ratchet KDF yields the same
//! message key on both sides. The sender signs with a real Ed25519 + ML-DSA-65
//! hybrid and the receiver decrypts through the real AEAD path; nothing in the
//! crypto is mocked. The store double is test-only; production has no
//! in-memory default.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::future::{Future, ready};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    EnvelopeRecipientPolicyV2, ExpectedInboundSenderV2, FscpV2OutboxStore, FscpV2ReceiveDmInputV2,
    FscpV2ReceiveError, FscpV2ReceiveOutcomeV2, FscpV2ReplayStore, FscpV2SendDmInputV2,
    FscpV2SendRecipientV2, FscpV2SessionRecordV2, FscpV2SessionStatus, FscpV2SessionStore,
    MessageReplayKeyV2, OwnEnvelopeRecipientV2, PersistedOutboundSendV2, RatchetPositionV2,
    SecureRandom, SenderInboundStateV2, StoredInboundResultV2, receive_dm_v2,
    restore_session_from_ratchet_state_v2, send_dm_v2,
};
use fscp_client::v2::{
    DmEnvelopeInputV2, EnvelopeError, EnvelopeSignerV2, RecipientEnvelopeInputV2,
    SenderDeviceStatusV2, build_dm_envelope_v2, canonical_json_v2_bytes,
    decode_base64url_strict_v2, device_key_id_v2, encode_base64url_v2,
};
use fscp_core::v2::{
    DeviceKeyRefV2, EnvelopeErrorV2, FSCP_V2_WIRE_PREFIX, SenderSignatureV2,
    SenderSigningPublicKeyV2, conversation_uuid_dm_v2,
};
use fscp_crypto::CryptoError;
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::v2::{MessageKey, X25519SecretKey};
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
const RECEIVED_AT: i64 = 1_764_000_000;

const INITIATOR_RATCHET_SEED: u8 = 0x21;
const RESPONDER_RATCHET_SEED: u8 = 0x22;
const CHAIN_KEY: [u8; 32] = [0x60; 32];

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
// Test double (no production default implementation exists)
// ---------------------------------------------------------------------------

/// Failure of the store double: one injected session write.
#[derive(Debug, PartialEq, Eq)]
enum StoreError {
    SessionWrite,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("session write failed")
    }
}

impl std::error::Error for StoreError {}

/// Single-owner in-memory store implementing all three v2 ports with one error
/// type, as a single host vault does. Reads and writes are counted so the
/// replay/empty-owner tests can prove the store was (not) touched.
#[derive(Default)]
struct MemoryStore {
    stored: HashMap<MessageReplayKeyV2, StoredInboundResultV2>,
    positions: HashSet<RatchetPositionV2>,
    sessions: HashMap<String, FscpV2SessionRecordV2>,
    sends: HashMap<Uuid, PersistedOutboundSendV2>,
    session_failures_left: Cell<usize>,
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
        if self.session_failures_left.get() > 0 {
            self.session_failures_left
                .set(self.session_failures_left.get() - 1);
            return ready(Err(StoreError::SessionWrite));
        }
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

/// §10.1 `state` of the initiator side: it owns the sending chain that the
/// responder record exposes as its receiving chain.
fn initiator_state() -> Value {
    let local = X25519SecretKey::from_bytes([INITIATOR_RATCHET_SEED; 32]);
    let peer = X25519SecretKey::from_bytes([RESPONDER_RATCHET_SEED; 32]).public_key();
    json!({
        "version": 2,
        "sessionIdBase64Url": session_id(),
        "initiatorDeviceUuid": SENDER_DEVICE,
        "initiatorKeyEpochId": SENDER_EPOCH,
        "responderKeyEpochId": RECIPIENT_EPOCH,
        "rootKey": key32(0x30),
        "dhSelfPrivate": encode_base64url_v2(local.as_bytes()),
        "dhSelfPublic": encode_base64url_v2(local.public_key().as_bytes()),
        "dhPeerPublic": encode_base64url_v2(peer.as_bytes()),
        "sendChainKey": encode_base64url_v2(&CHAIN_KEY),
        "recvChainKey": Value::Null,
        "sendN": 0,
        "recvN": 0,
        "pn": 0,
        "skipped": [],
    })
}

/// §10.1 `state` of the responder side with the same session context and the
/// same chain key on the receive side.
fn responder_state() -> Value {
    let local = X25519SecretKey::from_bytes([RESPONDER_RATCHET_SEED; 32]);
    let peer = X25519SecretKey::from_bytes([INITIATOR_RATCHET_SEED; 32]).public_key();
    json!({
        "version": 2,
        "sessionIdBase64Url": session_id(),
        "initiatorDeviceUuid": SENDER_DEVICE,
        "initiatorKeyEpochId": SENDER_EPOCH,
        "responderKeyEpochId": RECIPIENT_EPOCH,
        "rootKey": key32(0x30),
        "dhSelfPrivate": encode_base64url_v2(local.as_bytes()),
        "dhSelfPublic": encode_base64url_v2(local.public_key().as_bytes()),
        "dhPeerPublic": encode_base64url_v2(peer.as_bytes()),
        "sendChainKey": Value::Null,
        "recvChainKey": encode_base64url_v2(&CHAIN_KEY),
        "sendN": 0,
        "recvN": 0,
        "pn": 0,
        "skipped": [],
    })
}

struct Fixture {
    conversation_uuid: Uuid,
    plaintext: Value,
    own: OwnEnvelopeRecipientV2,
    sender_state: SenderInboundStateV2,
    send_recipient: FscpV2SendRecipientV2,
    sender_devices: Vec<DeviceKeyRefV2>,
    receiver_devices: Vec<DeviceKeyRefV2>,
    owner_sender: String,
    owner_receiver: String,
}

struct Established {
    wire: String,
    sender_store: MemoryStore,
    receiver_record: FscpV2SessionRecordV2,
}

impl Fixture {
    fn new() -> Self {
        let receiver_device_key_id = device_key_id_v2(
            &uuid(RECIPIENT_USER),
            &uuid(RECIPIENT_DEVICE),
            &uuid(RECIPIENT_EPOCH),
        );
        Self {
            own: OwnEnvelopeRecipientV2 {
                user_uuid: uuid(RECIPIENT_USER),
                device_uuid: uuid(RECIPIENT_DEVICE),
                device_key_id: receiver_device_key_id,
            },
            sender_state: SenderInboundStateV2 {
                status: SenderDeviceStatusV2::Active,
                epoch_current: true,
                bundle_revision_retained: true,
            },
            send_recipient: FscpV2SendRecipientV2 {
                user_uuid: uuid(RECIPIENT_USER),
                device_uuid: uuid(RECIPIENT_DEVICE),
                recipient_device_key_id: receiver_device_key_id,
                session_id: session_id(),
                handshake: None,
            },
            sender_devices: vec![DeviceKeyRefV2 {
                user_uuid: uuid(OWNER),
                device_uuid: uuid(SENDER_DEVICE),
                device_key_id: device_key_id_v2(
                    &uuid(OWNER),
                    &uuid(SENDER_DEVICE),
                    &uuid(SENDER_EPOCH),
                ),
            }],
            receiver_devices: vec![DeviceKeyRefV2 {
                user_uuid: uuid(RECIPIENT_USER),
                device_uuid: uuid(RECIPIENT_DEVICE),
                device_key_id: receiver_device_key_id,
            }],
            plaintext: json!({
                "type": "blocks",
                "version": 2,
                "blocks": [{"kind": "text", "body": "FCS-2 receive over persisted sessions"}],
                "clientCreatedAt": CREATED_AT,
                "frankingKeyBase64Url": null,
            }),
            conversation_uuid: conversation_uuid_dm_v2(&uuid(OWNER), &uuid(RECIPIENT_USER)),
            owner_sender: OWNER.to_string(),
            owner_receiver: RECIPIENT_USER.to_string(),
        }
    }

    fn initiator_record(&self) -> FscpV2SessionRecordV2 {
        let own_device = uuid(SENDER_DEVICE);
        let session = restore_session_from_ratchet_state_v2(&initiator_state(), own_device)
            .expect("initiator session");
        FscpV2SessionRecordV2::from_session(own_device, &session).expect("initiator record")
    }

    fn responder_record(&self) -> FscpV2SessionRecordV2 {
        let own_device = uuid(RECIPIENT_DEVICE);
        let session = restore_session_from_ratchet_state_v2(&responder_state(), own_device)
            .expect("responder session");
        FscpV2SessionRecordV2::from_session(own_device, &session).expect("responder record")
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

    fn receive_input<'a>(&'a self, wire: &'a str) -> FscpV2ReceiveDmInputV2<'a> {
        FscpV2ReceiveDmInputV2 {
            wire,
            owner_user_uuid: &self.owner_receiver,
            own: &self.own,
            sender: &self.sender_state,
            expected_sender: None,
            received_at_unix_seconds: RECEIVED_AT,
        }
    }

    /// Send one real message from the initiator session and keep the sender
    /// store plus the matching responder record.
    fn established(&self, message_uuid: Uuid) -> Established {
        let mut sender_store = MemoryStore::default();
        sender_store
            .sessions
            .insert(session_id(), self.initiator_record());

        let mut rng = SequentialRng::new(0x40);
        let sent = block_on(send_dm_v2(
            &mut sender_store,
            &HybridSigner::new(0x33),
            &mut rng,
            &self.owner_sender,
            &self.input(message_uuid),
            &self.policy(),
        ))
        .expect("send");

        Established {
            wire: sent.built.wire,
            sender_store,
            receiver_record: self.responder_record(),
        }
    }

    /// A well-formed, correctly signed wire whose body wrap uses the wrong
    /// message key: signature verification passes, the ratchet advances, and
    /// the AEAD unwrap fails.
    fn tampered_wire(&self) -> (String, FscpV2SessionRecordV2) {
        let mut initiator =
            restore_session_from_ratchet_state_v2(&initiator_state(), uuid(SENDER_DEVICE))
                .expect("initiator session");
        let (header, _real_key) = initiator
            .next_sending_message_key(&mut SequentialRng::new(0x50))
            .expect("next header");
        let built = build_dm_envelope_v2(
            &mut SequentialRng::new(0x60),
            &HybridSigner::new(0x33),
            &DmEnvelopeInputV2 {
                conversation_uuid: self.conversation_uuid,
                key_epoch_id: uuid(SENDER_EPOCH),
                message_uuid: message_uuid(99),
                message_key_id: message_uuid(99),
                sender_user_uuid: uuid(OWNER),
                sender_device_uuid: uuid(SENDER_DEVICE),
                created_at: CREATED_AT,
                plaintext: &self.plaintext,
                recipients: &[RecipientEnvelopeInputV2 {
                    user_uuid: uuid(RECIPIENT_USER),
                    device_uuid: uuid(RECIPIENT_DEVICE),
                    recipient_device_key_id: self.own.device_key_id,
                    ratchet_header: header,
                    handshake: None,
                    message_key: MessageKey::from_bytes([0x77; 32]),
                }],
                sender_device_key_bundle: None,
                frank_tag_base64_url: None,
            },
            &self.policy(),
        )
        .expect("build tampered envelope");
        (built.wire, self.responder_record())
    }
}

// ---------------------------------------------------------------------------
// Receive orchestration
// ---------------------------------------------------------------------------

#[test]
fn a_roundtrip_opens_the_dm_and_records_both_keys() {
    let fixture = Fixture::new();
    let established = fixture.established(message_uuid(1));
    let mut store = MemoryStore::default();
    store.sessions.insert(
        established.receiver_record.session_id.clone(),
        established.receiver_record.clone(),
    );

    let mut rng = SequentialRng::new(0x80);
    let outcome = block_on(receive_dm_v2(
        &mut store,
        &fixture.receive_input(&established.wire),
        &mut rng,
    ))
    .expect("receive");

    let opened = match outcome {
        FscpV2ReceiveOutcomeV2::Opened(opened) => opened,
        other => panic!("expected Opened, got {other:?}"),
    };
    let plaintext: Value =
        serde_json::from_str(&opened.opened.plaintext_json).expect("plaintext JSON");
    assert_eq!(plaintext, fixture.plaintext);

    let sid = session_id();
    let sender = established
        .sender_store
        .sessions
        .get(&sid)
        .expect("sender session");
    assert_eq!(sender.status, FscpV2SessionStatus::Ready);
    assert_eq!(sender.state["sendN"].as_u64(), Some(1));
    let receiver = store.sessions.get(&sid).expect("receiver session");
    assert_eq!(receiver.status, FscpV2SessionStatus::Ready);
    assert_eq!(receiver.state["recvN"].as_u64(), Some(1));
    assert_eq!(receiver.consecutive_key_mismatches, 0);

    let key = MessageReplayKeyV2::new(uuid(SENDER_DEVICE), message_uuid(1));
    assert_eq!(store.stored.len(), 1);
    assert!(store.stored.contains_key(&key));
    assert_eq!(store.positions.len(), 1);
    assert_eq!(opened.stored.keys.message, key);
    assert_eq!(store.stored_writes.get(), 1, "one stored replay result");
}

#[test]
fn a_pinned_expected_sender_is_enforced_before_any_store_access() {
    let fixture = Fixture::new();
    let established = fixture.established(message_uuid(1));
    let sid = established.receiver_record.session_id.clone();
    let mut store = MemoryStore::default();
    store
        .sessions
        .insert(sid.clone(), established.receiver_record.clone());

    let pins = |user_uuid: Uuid, device_uuid: Uuid| {
        let mut input = fixture.receive_input(&established.wire);
        input.expected_sender = Some(ExpectedInboundSenderV2 {
            user_uuid,
            device_uuid,
        });
        input
    };

    for (other_user, other_device) in [
        (uuid(RECIPIENT_USER), uuid(SENDER_DEVICE)),
        (uuid(OWNER), uuid(RECIPIENT_DEVICE)),
    ] {
        let input = pins(other_user, other_device);
        let error = block_on(receive_dm_v2(
            &mut store,
            &input,
            &mut SequentialRng::new(0x80),
        ))
        .expect_err("a wire naming another sender is refused");
        assert!(
            matches!(error, FscpV2ReceiveError::SenderMismatch),
            "got {error:?}"
        );
    }
    assert_eq!(store.replay_reads.get(), 0, "no replay-store read");
    assert_eq!(store.session_reads.get(), 0, "no session read");
    assert_eq!(store.stored_writes.get(), 0, "no replay record");

    let matching = pins(uuid(OWNER), uuid(SENDER_DEVICE));
    block_on(receive_dm_v2(
        &mut store,
        &matching,
        &mut SequentialRng::new(0x80),
    ))
    .expect("matching pins open the wire");

    // A mismatching pin is refused before the exact-replay lookup too: another row cannot read
    // the stored plaintext by naming a different expected sender.
    let wrong = pins(uuid(RECIPIENT_USER), uuid(SENDER_DEVICE));
    let error = block_on(receive_dm_v2(
        &mut store,
        &wrong,
        &mut SequentialRng::new(0x80),
    ))
    .expect_err("a replay with mismatching pins is refused");
    assert!(
        matches!(error, FscpV2ReceiveError::SenderMismatch),
        "got {error:?}"
    );
    let replay = block_on(receive_dm_v2(
        &mut store,
        &matching,
        &mut SequentialRng::new(0x80),
    ))
    .expect("matching pins reach the stored replay");
    assert!(
        matches!(replay, FscpV2ReceiveOutcomeV2::Stored(_)),
        "got {replay:?}"
    );
}

#[test]
fn an_exact_replay_returns_the_stored_result_without_touching_the_session() {
    let fixture = Fixture::new();
    let established = fixture.established(message_uuid(1));
    let sid = established.receiver_record.session_id.clone();
    let mut store = MemoryStore::default();
    store
        .sessions
        .insert(sid.clone(), established.receiver_record.clone());

    let mut rng = SequentialRng::new(0x80);
    let first = block_on(receive_dm_v2(
        &mut store,
        &fixture.receive_input(&established.wire),
        &mut rng,
    ))
    .expect("first receive");
    let first = match first {
        FscpV2ReceiveOutcomeV2::Opened(opened) => opened,
        other => panic!("expected Opened, got {other:?}"),
    };

    let session_after = store.sessions.get(&sid).cloned();
    let stored_writes = store.stored_writes.get();
    let session_writes = store.session_writes.get();
    let session_reads = store.session_reads.get();

    let replay = block_on(receive_dm_v2(
        &mut store,
        &fixture.receive_input(&established.wire),
        &mut rng,
    ))
    .expect("replay");
    match replay {
        FscpV2ReceiveOutcomeV2::Stored(stored) => assert_eq!(stored, first.stored),
        other => panic!("expected Stored, got {other:?}"),
    }

    assert_eq!(
        store.sessions.get(&sid).cloned(),
        session_after,
        "an exact replay never restores or rewrites the session"
    );
    assert_eq!(
        store.session_reads.get(),
        session_reads,
        "an exact replay does not read the session store"
    );
    assert_eq!(store.stored_writes.get(), stored_writes);
    assert_eq!(store.session_writes.get(), session_writes);
}

#[test]
fn fscp_v2_replay_duplicate_no_compromise_host_store_three_exact_replays_change_nothing() {
    let fixture = Fixture::new();
    let established = fixture.established(message_uuid(1));
    let sid = established.receiver_record.session_id.clone();

    // Positive control: the unmodified wire still opens on a fresh host store,
    // so the stored replays below are real replay-gate hits.
    let mut control = MemoryStore::default();
    control
        .sessions
        .insert(sid.clone(), established.receiver_record.clone());
    let mut rng = SequentialRng::new(0x80);
    let outcome = block_on(receive_dm_v2(
        &mut control,
        &fixture.receive_input(&established.wire),
        &mut rng,
    ))
    .expect("positive control receive");
    assert!(
        matches!(outcome, FscpV2ReceiveOutcomeV2::Opened(_)),
        "the positive control must open, got {outcome:?}"
    );

    // One host store holds the persisted session, the replay records and the
    // outbox, as a single vault does. Seed the outbox with the real record the
    // fixture send persisted so the no-mutation check below is not vacuous.
    let mut store = MemoryStore::default();
    store
        .sessions
        .insert(sid.clone(), established.receiver_record.clone());
    store.sends = established.sender_store.sends.clone();

    let mut rng = SequentialRng::new(0x80);
    let first = block_on(receive_dm_v2(
        &mut store,
        &fixture.receive_input(&established.wire),
        &mut rng,
    ))
    .expect("first receive");
    let first = match first {
        FscpV2ReceiveOutcomeV2::Opened(opened) => opened,
        other => panic!("expected Opened, got {other:?}"),
    };

    // Snapshot everything an exact replay must leave untouched. The stored
    // record and the session `state` are also captured as canonical JSON bytes
    // so the assertions below are byte-level, not just field-level.
    let stored_key = first.stored.keys.message;
    let expected_result = first.stored.clone();
    let session_snapshot = store.sessions.get(&sid).cloned().expect("session");
    let stored_snapshot = store.stored.clone();
    let positions_snapshot = store.positions.clone();
    let outbox_snapshot = store.sends.clone();
    let session_state_bytes =
        serde_json::to_vec(&session_snapshot.state).expect("session state serializes");
    let stored_record_bytes = serde_json::to_vec(
        stored_snapshot
            .get(&stored_key)
            .expect("stored replay record"),
    )
    .expect("stored replay record serializes");
    let stored_writes = store.stored_writes.get();
    let session_writes = store.session_writes.get();
    let session_reads = store.session_reads.get();
    assert_eq!(stored_snapshot.len(), 1, "one replay record after the open");
    assert_eq!(
        positions_snapshot.len(),
        1,
        "one ratchet position after the open"
    );
    assert_eq!(outbox_snapshot.len(), 1, "the seeded outbox record is kept");

    for replay in 1..=3 {
        let outcome = block_on(receive_dm_v2(
            &mut store,
            &fixture.receive_input(&established.wire),
            &mut rng,
        ))
        .expect("exact replay");
        let stored = match outcome {
            FscpV2ReceiveOutcomeV2::Stored(stored) => stored,
            other => panic!("replay {replay}: expected Stored, got {other:?}"),
        };
        assert_eq!(
            stored, expected_result,
            "replay {replay}: the stored result is returned unchanged"
        );
        assert_eq!(
            store.stored, stored_snapshot,
            "replay {replay}: no replay key or record appears"
        );
        assert_eq!(
            store.positions, positions_snapshot,
            "replay {replay}: no ratchet position appears"
        );
        assert_eq!(
            store.sends, outbox_snapshot,
            "replay {replay}: the outbox is unchanged"
        );

        let session = store.sessions.get(&sid).expect("session after replay");
        assert_eq!(
            session, &session_snapshot,
            "replay {replay}: the session record is unchanged"
        );
        assert_eq!(
            serde_json::to_vec(&session.state).expect("session state serializes"),
            session_state_bytes,
            "replay {replay}: the persisted session state is not byte-identical"
        );
        assert_eq!(
            session.status,
            FscpV2SessionStatus::Ready,
            "replay {replay}: the session never becomes compromised_local"
        );
        assert_eq!(
            session.consecutive_key_mismatches, 0,
            "replay {replay}: a replay never counts key_mismatch_suspect"
        );

        let stored_record = store
            .stored
            .get(&stored_key)
            .expect("stored replay record after replay");
        assert_eq!(
            stored_record,
            stored_snapshot
                .get(&stored_key)
                .expect("stored replay record"),
            "replay {replay}: the stored replay record is unchanged"
        );
        assert_eq!(
            serde_json::to_vec(stored_record).expect("stored replay record serializes"),
            stored_record_bytes,
            "replay {replay}: the stored replay record is not byte-identical"
        );

        assert_eq!(
            store.stored_writes.get(),
            stored_writes,
            "replay {replay}: no stored result is rewritten"
        );
        assert_eq!(
            store.session_writes.get(),
            session_writes,
            "replay {replay}: no session is rewritten"
        );
        assert_eq!(
            store.session_reads.get(),
            session_reads,
            "replay {replay}: the session store is not read"
        );
    }
}

#[test]
fn an_unknown_session_is_refused_without_recording() {
    let fixture = Fixture::new();
    let established = fixture.established(message_uuid(1));
    let mut store = MemoryStore::default();

    let mut rng = SequentialRng::new(0x80);
    let error = block_on(receive_dm_v2(
        &mut store,
        &fixture.receive_input(&established.wire),
        &mut rng,
    ))
    .expect_err("unknown session");

    match error {
        FscpV2ReceiveError::MissingSession {
            session_id: missing,
        } => assert_eq!(missing, established.receiver_record.session_id),
        other => panic!("expected MissingSession, got {other:?}"),
    }
    assert!(store.stored.is_empty(), "no replay record");
    assert!(store.positions.is_empty(), "no ratchet position");
    assert_eq!(store.session_writes.get(), 0, "no session write");
}

#[test]
fn a_tampered_wire_counts_one_mismatch_and_records_nothing() {
    let fixture = Fixture::new();
    let (wire, record) = fixture.tampered_wire();
    let sid = record.session_id.clone();
    let mut store = MemoryStore::default();
    store.sessions.insert(sid.clone(), record);

    let mut rng = SequentialRng::new(0x80);
    let error = block_on(receive_dm_v2(
        &mut store,
        &fixture.receive_input(&wire),
        &mut rng,
    ))
    .expect_err("tampered wire");

    assert!(
        matches!(error, FscpV2ReceiveError::Envelope(_)),
        "expected an envelope failure, got {error:?}"
    );
    assert!(
        store.stored.is_empty(),
        "no replay record for a failed open"
    );
    assert!(store.positions.is_empty(), "no ratchet position either");
    let saved = store.sessions.get(&sid).expect("session");
    assert_eq!(saved.consecutive_key_mismatches, 1);
    assert_eq!(saved.status, FscpV2SessionStatus::Ready);
    assert_eq!(
        saved.state["recvN"].as_u64(),
        Some(1),
        "the ratchet advance is persisted even when the AEAD fails"
    );
    assert_eq!(store.session_writes.get(), 1);
}

#[test]
fn a_position_duplicate_without_a_stored_result_is_dropped_silently() {
    let fixture = Fixture::new();
    let established = fixture.established(message_uuid(1));
    let sid = established.receiver_record.session_id.clone();
    let mut store = MemoryStore::default();
    store
        .sessions
        .insert(sid.clone(), established.receiver_record.clone());

    let mut rng = SequentialRng::new(0x80);
    block_on(receive_dm_v2(
        &mut store,
        &fixture.receive_input(&established.wire),
        &mut rng,
    ))
    .expect("first receive");

    // Simulate a replay store that lost the record but kept the session.
    store.stored.clear();
    store.positions.clear();
    let stored_writes = store.stored_writes.get();

    let error = block_on(receive_dm_v2(
        &mut store,
        &fixture.receive_input(&established.wire),
        &mut rng,
    ))
    .expect_err("ratchet duplicate");

    assert!(
        matches!(
            error,
            FscpV2ReceiveError::Envelope(EnvelopeError::Duplicate)
        ),
        "expected Envelope(Duplicate), got {error:?}"
    );
    assert_eq!(
        store.stored_writes.get(),
        stored_writes,
        "a duplicate writes no replay record"
    );
    let saved = store.sessions.get(&sid).expect("session");
    assert_eq!(
        saved.consecutive_key_mismatches, 0,
        "a duplicate never counts a mismatch (D37)"
    );
    assert_eq!(saved.state["recvN"].as_u64(), Some(1));
}

#[test]
fn a_compromised_session_is_refused_before_open() {
    let fixture = Fixture::new();
    let established = fixture.established(message_uuid(1));
    let mut responder =
        restore_session_from_ratchet_state_v2(&responder_state(), uuid(RECIPIENT_DEVICE))
            .expect("responder session");
    for _ in 0..3 {
        responder.note_key_mismatch_suspect();
    }
    let compromised = FscpV2SessionRecordV2::from_session(uuid(RECIPIENT_DEVICE), &responder)
        .expect("compromised record");
    assert_eq!(compromised.status, FscpV2SessionStatus::CompromisedLocal);

    let sid = compromised.session_id.clone();
    let mut store = MemoryStore::default();
    store.sessions.insert(sid, compromised);

    let mut rng = SequentialRng::new(0x80);
    let error = block_on(receive_dm_v2(
        &mut store,
        &fixture.receive_input(&established.wire),
        &mut rng,
    ))
    .expect_err("compromised session");

    assert!(
        matches!(error, FscpV2ReceiveError::Session(_)),
        "expected a session restore refusal, got {error:?}"
    );
    assert!(store.stored.is_empty(), "no replay record");
    assert_eq!(store.session_writes.get(), 0, "no session write");
}

#[test]
fn an_empty_owner_is_refused_without_store_access() {
    let fixture = Fixture::new();
    let mut store = MemoryStore::default();

    let mut rng = SequentialRng::new(0x40);
    let input = FscpV2ReceiveDmInputV2 {
        wire: "fscp2:not-even-parsed",
        owner_user_uuid: "   ",
        own: &fixture.own,
        sender: &fixture.sender_state,
        expected_sender: None,
        received_at_unix_seconds: RECEIVED_AT,
    };
    let error = block_on(receive_dm_v2(&mut store, &input, &mut rng)).expect_err("empty owner");

    assert!(
        matches!(error, FscpV2ReceiveError::EmptyOwner),
        "got {error:?}"
    );
    assert_eq!(store.replay_reads.get(), 0, "no replay-store read");
    assert_eq!(store.session_reads.get(), 0, "no session read");
    assert_eq!(store.stored_writes.get(), 0, "no replay record");
}

#[test]
fn a_session_store_failure_after_a_fresh_open_writes_no_replay_record() {
    let fixture = Fixture::new();
    let established = fixture.established(message_uuid(1));
    let mut store = MemoryStore::default();
    store.sessions.insert(
        established.receiver_record.session_id.clone(),
        established.receiver_record.clone(),
    );
    store.session_failures_left.set(1);

    let mut rng = SequentialRng::new(0x80);
    let error = block_on(receive_dm_v2(
        &mut store,
        &fixture.receive_input(&established.wire),
        &mut rng,
    ))
    .expect_err("session write failure");

    assert!(
        matches!(
            error,
            FscpV2ReceiveError::SessionStore(StoreError::SessionWrite)
        ),
        "expected the session write failure, got {error:?}"
    );
    assert!(
        store.stored.is_empty(),
        "no replay record after a lost write"
    );
    assert!(store.positions.is_empty(), "no ratchet position either");
    assert_eq!(store.stored_writes.get(), 0);
}

// ---------------------------------------------------------------------------
// Host-level signature verification order
// ---------------------------------------------------------------------------

/// Flip one interior base64url character of `value`. The replacement preserves
/// the string length and the decoded byte count, so the signature half stays
/// structurally valid and only the signature bits change.
fn flip_one_base64url_char(value: &str) -> String {
    let mut chars: Vec<char> = value.chars().collect();
    let index = chars.len() / 2;
    chars[index] = if chars[index] == 'A' { 'B' } else { 'A' };
    chars.into_iter().collect()
}

/// Rewrite one `senderSignature` half of a canonical `fscp2:` wire.
///
/// The unmodified canonical round-trip is asserted to reproduce the fixture
/// payload exactly, so the rebuilt wire differs from the original only in the
/// flipped signature character; every other field is byte-identical.
fn tamper_signature_half(wire: &str, field: &'static str) -> String {
    let payload = wire
        .strip_prefix(FSCP_V2_WIRE_PREFIX)
        .expect("fscp2 wire prefix");
    let inner = decode_base64url_strict_v2(payload).expect("wire payload");
    let envelope: Value = serde_json::from_slice(&inner).expect("envelope JSON");
    assert_eq!(
        canonical_json_v2_bytes(&envelope).expect("canonical envelope"),
        inner,
        "the fixture wire is already canonical"
    );

    let mut tampered = envelope;
    let signature = tampered
        .get_mut("senderSignature")
        .and_then(Value::as_object_mut)
        .expect("senderSignature object");
    let original = signature
        .get(field)
        .and_then(Value::as_str)
        .expect("signature half")
        .to_owned();
    signature.insert(field.to_owned(), json!(flip_one_base64url_char(&original)));

    let body = canonical_json_v2_bytes(&tampered).expect("canonical envelope");
    format!("{FSCP_V2_WIRE_PREFIX}{}", encode_base64url_v2(&body))
}

#[test]
fn host_receive_verifies_the_sender_signature_before_any_session_access() {
    let fixture = Fixture::new();
    let established = fixture.established(message_uuid(7));
    let sid = established.receiver_record.session_id.clone();

    // Positive control: the untampered wire opens with the same fixture and the
    // same persisted session, so a rejection below is caused by the flipped
    // signature alone.
    let mut control = MemoryStore::default();
    control
        .sessions
        .insert(sid.clone(), established.receiver_record.clone());
    let mut rng = SequentialRng::new(0x80);
    let outcome = block_on(receive_dm_v2(
        &mut control,
        &fixture.receive_input(&established.wire),
        &mut rng,
    ))
    .expect("positive control receive");
    assert!(
        matches!(outcome, FscpV2ReceiveOutcomeV2::Opened(_)),
        "positive control must open, got {outcome:?}"
    );

    for field in ["ed25519Base64Url", "mlDsa65Base64Url"] {
        let tampered = tamper_signature_half(&established.wire, field);
        assert_ne!(tampered, established.wire, "{field}: the wire must change");
        assert_eq!(
            tampered.len(),
            established.wire.len(),
            "{field}: exactly one base64url character flips"
        );

        let mut store = MemoryStore::default();
        store
            .sessions
            .insert(sid.clone(), established.receiver_record.clone());
        let persisted = store.sessions.get(&sid).cloned();

        let mut rng = SequentialRng::new(0x80);
        let error = block_on(receive_dm_v2(
            &mut store,
            &fixture.receive_input(&tampered),
            &mut rng,
        ))
        .expect_err("a flipped signature half must be refused");

        match &error {
            FscpV2ReceiveError::Envelope(EnvelopeError::Core(
                EnvelopeErrorV2::SignatureRejected(_),
            )) => {}
            other => panic!("{field}: expected Envelope(Core(SignatureRejected)), got {other:?}"),
        }

        assert_eq!(store.session_reads.get(), 0, "{field}: no session read");
        assert_eq!(store.session_writes.get(), 0, "{field}: no session write");
        assert_eq!(store.stored_writes.get(), 0, "{field}: no replay write");
        assert!(store.stored.is_empty(), "{field}: no replay record");
        assert!(store.positions.is_empty(), "{field}: no ratchet position");
        assert_eq!(
            store.sessions.get(&sid).cloned(),
            persisted,
            "{field}: the persisted session is unchanged"
        );
    }
}
