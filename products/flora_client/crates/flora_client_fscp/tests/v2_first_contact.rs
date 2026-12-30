#![cfg(feature = "fcs2")]

//! First-contact inbound handshake answer
//! (`src/v2.rs::answer_inbound_handshake_v2`) against an in-memory double.
//!
//! The responder has never seen the initiator: `receive_dm_v2` refuses the
//! first wire with `MissingSession`, the wire's own verified handshake is
//! answered, and the very same wire then opens. Every bundle, PQXDH
//! derivation, ratchet step and AEAD operation is real; the store double is
//! test-only because production has no in-memory default.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::future::{Future, ready};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    ActiveDeviceBundleV2, EnvelopeRecipientPolicyV2, FscpV2FirstContactError, FscpV2OutboxStore,
    FscpV2ReceiveDmInputV2, FscpV2ReceiveError, FscpV2ReceiveOutcomeV2, FscpV2ReplayStore,
    FscpV2SendDmInputV2, FscpV2SendRecipientV2, FscpV2SessionError, FscpV2SessionRecordV2,
    FscpV2SessionRole, FscpV2SessionStore, MessageReplayKeyV2, OwnEnvelopeRecipientV2,
    PersistedOutboundSendV2, RatchetPositionV2, SecureRandom, SenderInboundStateV2,
    StoredInboundResultV2, answer_inbound_handshake_v2, decode_base64url_strict_v2,
    encode_base64url_v2, receive_dm_v2, send_dm_v2,
};
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialV2, FscpV2MaterialSessionError,
    FscpV2OneTimePreKeyPartsV2,
};
use fscp_client::v2::{EnvelopeError, SenderDeviceStatusV2};
use fscp_core::v2::{
    DeviceKeyRefV2, EnvelopeErrorV2, FSCP_V2_WIRE_PREFIX, conversation_uuid_dm_v2,
    encode_fscp2_wire_v2,
};
use fscp_crypto::CryptoError;
use serde_json::{Value, json};
use uuid::Uuid;

const OWNER_A: &str = "material-a@example.test";
const OWNER_B: &str = "material-b@example.test";
const CREATED_AT: &str = "2026-12-04T09:10:11.012Z";
const RECEIVED_AT: i64 = 1_766_000_000;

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
/// counted so the refusal tests can prove the store was (not) touched.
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
    material_b_with_device(uuid(B_DEVICE))
}

fn material_b_with_device(device_uuid: Uuid) -> FscpV2DeviceMaterialV2 {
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
        device_uuid,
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

fn sender_state() -> SenderInboundStateV2 {
    SenderInboundStateV2 {
        status: SenderDeviceStatusV2::Active,
        epoch_current: true,
        bundle_revision_retained: true,
    }
}

// ---------------------------------------------------------------------------
// One unprepared first contact: the wire B has not answered yet
// ---------------------------------------------------------------------------

struct FirstContact {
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

impl FirstContact {
    fn receive_input<'a>(&'a self, wire: &'a str) -> FscpV2ReceiveDmInputV2<'a> {
        FscpV2ReceiveDmInputV2 {
            wire,
            owner_user_uuid: OWNER_B,
            own: &self.own_b,
            sender: &self.sender,
            expected_sender: None,
            received_at_unix_seconds: RECEIVED_AT,
        }
    }

    /// The id `receive_dm_v2` reports for the unanswered wire — exactly what a
    /// production first-contact caller passes back to the answer entry.
    fn announced_session_id(&self) -> String {
        let mut probe = MemoryStore::default();
        match block_on(receive_dm_v2(
            &mut probe,
            &self.receive_input(&self.wire),
            &mut SequentialRng::new(0x60),
        )) {
            Err(FscpV2ReceiveError::MissingSession { session_id }) => session_id,
            other => panic!("expected MissingSession, got {other:?}"),
        }
    }
}

/// A established outbound against B's verified bundle and sent the first DM
/// with the handshake; B's store is still empty.
fn first_contact() -> FirstContact {
    first_contact_with_responder(material_b())
}

fn first_contact_with_responder(b: FscpV2DeviceMaterialV2) -> FirstContact {
    let a = material_a();
    let bundle = b.active_device_bundle().expect("responder active bundle");
    let recipient = ActiveDeviceBundleV2::verify(&bundle).expect("verified responder bundle");
    let recipient_device_key_id = recipient.device_key_id();
    let a_bundle = a.active_device_bundle().expect("initiator active bundle");
    let mut store_a = MemoryStore::default();
    let established = block_on(a.establish_outbound_session(
        &mut store_a,
        &mut SequentialRng::new(0x40),
        OWNER_A,
        &recipient,
        Some(B_ONE_TIME_PRE_KEY_A),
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
    let plaintext = json!({
        "type": "blocks",
        "version": 2,
        "blocks": [{"kind": "text", "body": "FCS-2 first contact on v2 device material"}],
        "clientCreatedAt": CREATED_AT,
        "frankingKeyBase64Url": null,
    });
    let message_uuid = uuid("0192f3a4-5b6c-7d8e-9f01-000000005d00");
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
        OWNER_A,
        &send_input,
        &policy,
    ))
    .expect("first send");

    let own_b = OwnEnvelopeRecipientV2 {
        user_uuid: b.user_uuid(),
        device_uuid: b.device_uuid(),
        device_key_id: recipient_device_key_id,
    };
    FirstContact {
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

/// A's second DM over the same session: no handshake, no sender bundle.
fn second_wire(contact: &mut FirstContact) -> String {
    let send_recipient = FscpV2SendRecipientV2 {
        user_uuid: contact.b.user_uuid(),
        device_uuid: contact.b.device_uuid(),
        recipient_device_key_id: contact.recipient_device_key_id,
        session_id: contact.session_id.clone(),
        handshake: None,
    };
    let sender_devices = [DeviceKeyRefV2 {
        user_uuid: contact.a.user_uuid(),
        device_uuid: contact.a.device_uuid(),
        device_key_id: contact.a.device_key_id(),
    }];
    let receiver_devices = [DeviceKeyRefV2 {
        user_uuid: contact.b.user_uuid(),
        device_uuid: contact.b.device_uuid(),
        device_key_id: contact.recipient_device_key_id,
    }];
    let policy = EnvelopeRecipientPolicyV2 {
        sender_user_uuid: contact.a.user_uuid(),
        sender_device_uuid: contact.a.device_uuid(),
        receiver_user_uuid: contact.b.user_uuid(),
        sender_devices: &sender_devices,
        receiver_devices: &receiver_devices,
        sender_other_epoch_devices: &[],
    };
    let message_uuid = uuid("0192f3a4-5b6c-7d8e-9f01-000000005d01");
    let input = FscpV2SendDmInputV2 {
        conversation_uuid: conversation_uuid_dm_v2(&contact.a.user_uuid(), &contact.b.user_uuid()),
        key_epoch_id: contact.a.key_epoch_id(),
        message_uuid,
        message_key_id: message_uuid,
        sender_user_uuid: contact.a.user_uuid(),
        sender_device_uuid: contact.a.device_uuid(),
        created_at: CREATED_AT,
        plaintext: &contact.plaintext,
        recipients: std::slice::from_ref(&send_recipient),
        sender_device_key_bundle: None,
        frank_tag_base64_url: None,
    };
    block_on(send_dm_v2(
        &mut contact.store_a,
        &contact.a,
        &mut SequentialRng::new(0x70),
        OWNER_A,
        &input,
        &policy,
    ))
    .expect("second send")
    .built
    .wire
}

// ---------------------------------------------------------------------------
// First-contact answer
// ---------------------------------------------------------------------------

#[test]
fn a_first_contact_wire_answers_its_handshake_and_then_opens() {
    let contact = first_contact();
    let mut store_b = MemoryStore::default();

    // The first receive cannot find the session the wire announces.
    let error = block_on(receive_dm_v2(
        &mut store_b,
        &contact.receive_input(&contact.wire),
        &mut SequentialRng::new(0x60),
    ))
    .expect_err("first contact without a session");
    let announced = match error {
        FscpV2ReceiveError::MissingSession { session_id } => session_id,
        other => panic!("expected MissingSession, got {other:?}"),
    };
    assert!(store_b.sessions.is_empty(), "nothing was stored yet");

    block_on(answer_inbound_handshake_v2(
        &contact.b,
        &mut store_b,
        OWNER_B,
        &contact.wire,
        &contact.own_b,
        &announced,
    ))
    .expect("answer the first-contact handshake");
    assert_eq!(store_b.session_writes.get(), 1, "one responder session");

    // The very same wire now opens with the answered session.
    let outcome = block_on(receive_dm_v2(
        &mut store_b,
        &contact.receive_input(&contact.wire),
        &mut SequentialRng::new(0x60),
    ))
    .expect("second receive");
    match outcome {
        FscpV2ReceiveOutcomeV2::Opened(opened) => {
            let plaintext: Value =
                serde_json::from_str(&opened.opened.plaintext_json).expect("plaintext JSON");
            assert_eq!(plaintext, contact.plaintext);
        }
        other => panic!("expected Opened, got {other:?}"),
    }
    let record = store_b.record(OWNER_B, &announced);
    assert_eq!(record.state["recvN"].as_u64(), Some(1));
}

#[test]
fn a_responder_sharing_the_initiator_device_id_answers_and_restores_its_session() {
    // One browser or installation enrolls two accounts under the same device id:
    // B answers A's handshake with its own device id equal to the initiator's.
    let contact = first_contact_with_responder(material_b_with_device(uuid(A_DEVICE)));
    let announced = contact.announced_session_id();
    let mut store_b = MemoryStore::default();

    block_on(answer_inbound_handshake_v2(
        &contact.b,
        &mut store_b,
        OWNER_B,
        &contact.wire,
        &contact.own_b,
        &announced,
    ))
    .expect("answer a handshake from the shared device id");
    let record = store_b.record(OWNER_B, &announced);
    assert_eq!(record.role, FscpV2SessionRole::Responder);
    assert_eq!(record.own_device_uuid, contact.a.device_uuid());
    assert_eq!(
        record
            .into_session()
            .expect("restored responder session")
            .role(),
        FscpV2SessionRole::Responder
    );

    // The persisted role lets the very same wire open after the restore.
    let outcome = block_on(receive_dm_v2(
        &mut store_b,
        &contact.receive_input(&contact.wire),
        &mut SequentialRng::new(0x60),
    ))
    .expect("receive over the shared-device session");
    match outcome {
        FscpV2ReceiveOutcomeV2::Opened(opened) => {
            let plaintext: Value =
                serde_json::from_str(&opened.opened.plaintext_json).expect("plaintext JSON");
            assert_eq!(plaintext, contact.plaintext);
        }
        other => panic!("expected Opened, got {other:?}"),
    }
    assert_eq!(
        store_b.record(OWNER_B, &announced).role,
        FscpV2SessionRole::Responder
    );
}

#[test]
fn answering_an_existing_session_is_a_no_op() {
    let contact = first_contact();
    let announced = contact.announced_session_id();
    let mut store_b = MemoryStore::default();
    block_on(answer_inbound_handshake_v2(
        &contact.b,
        &mut store_b,
        OWNER_B,
        &contact.wire,
        &contact.own_b,
        &announced,
    ))
    .expect("first answer");
    let record = store_b.record(OWNER_B, &announced);
    let writes = store_b.session_writes.get();

    // A redelivered first message must never reset the advanced ratchet.
    block_on(answer_inbound_handshake_v2(
        &contact.b,
        &mut store_b,
        OWNER_B,
        &contact.wire,
        &contact.own_b,
        &announced,
    ))
    .expect("repeated answer");
    assert_eq!(
        store_b.record(OWNER_B, &announced),
        record,
        "an existing session is never rewritten"
    );
    assert_eq!(store_b.session_writes.get(), writes);

    // The untouched session still carries the message and its exact replay.
    let opened = block_on(receive_dm_v2(
        &mut store_b,
        &contact.receive_input(&contact.wire),
        &mut SequentialRng::new(0x80),
    ))
    .expect("receive after the repeated answer");
    assert!(matches!(opened, FscpV2ReceiveOutcomeV2::Opened(_)));
    let replay = block_on(receive_dm_v2(
        &mut store_b,
        &contact.receive_input(&contact.wire),
        &mut SequentialRng::new(0x81),
    ))
    .expect("exact replay");
    assert!(matches!(replay, FscpV2ReceiveOutcomeV2::Stored(_)));
}

#[test]
fn a_session_id_that_disagrees_with_the_wire_is_refused() {
    let contact = first_contact();
    let announced = contact.announced_session_id();
    let wrong = encode_base64url_v2(&[0x77; 32]);
    assert_ne!(wrong, announced);
    let mut store_b = MemoryStore::default();

    let error = block_on(answer_inbound_handshake_v2(
        &contact.b,
        &mut store_b,
        OWNER_B,
        &contact.wire,
        &contact.own_b,
        &wrong,
    ))
    .expect_err("mismatched announced session id");
    match error {
        FscpV2FirstContactError::Malformed(field) => {
            assert_eq!(field, "receive session id");
        }
        other => panic!("expected Malformed(\"receive session id\"), got {other:?}"),
    }
    assert!(store_b.sessions.is_empty());
    assert_eq!(store_b.session_reads.get(), 0, "the wire is refused first");
    assert_eq!(store_b.session_writes.get(), 0);
}

#[test]
fn a_wire_without_a_handshake_is_refused() {
    let mut contact = first_contact();
    let announced = contact.announced_session_id();
    let wire = second_wire(&mut contact);
    let mut store_b = MemoryStore::default();

    let error = block_on(answer_inbound_handshake_v2(
        &contact.b,
        &mut store_b,
        OWNER_B,
        &wire,
        &contact.own_b,
        &announced,
    ))
    .expect_err("wire without a handshake");
    match error {
        FscpV2FirstContactError::Malformed(field) => {
            assert_eq!(field, "missing handshake");
        }
        other => panic!("expected Malformed(\"missing handshake\"), got {other:?}"),
    }
    assert!(store_b.sessions.is_empty());
    assert_eq!(store_b.session_reads.get(), 0);
    assert_eq!(store_b.session_writes.get(), 0);
}

#[test]
fn another_devices_recipient_view_is_refused_without_touching_the_store() {
    let contact = first_contact();
    let announced = contact.announced_session_id();
    let stranger = OwnEnvelopeRecipientV2 {
        user_uuid: contact.b.user_uuid(),
        device_uuid: uuid("dddddddd-dddd-4ddd-8ddd-dddddddddddd"),
        device_key_id: uuid("dddddddd-dddd-4ddd-8ddd-dddddddddddc"),
    };
    let mut store_b = MemoryStore::default();

    let error = block_on(answer_inbound_handshake_v2(
        &contact.b,
        &mut store_b,
        OWNER_B,
        &contact.wire,
        &stranger,
        &announced,
    ))
    .expect_err("foreign recipient view");
    match error {
        FscpV2FirstContactError::Envelope(EnvelopeError::RecipientNotFound) => {}
        other => panic!("expected Envelope(RecipientNotFound), got {other:?}"),
    }
    assert!(store_b.sessions.is_empty());
    assert_eq!(store_b.session_reads.get(), 0);
    assert_eq!(store_b.session_writes.get(), 0);
}

#[test]
fn an_empty_owner_is_not_masked() {
    // `establish_inbound_session_v2` normalizes the owner id before its first
    // store access and returns `FscpV2SessionError::EmptyOwner`; the material
    // layer wraps that in `FscpV2MaterialSessionError::Session`, so first
    // contact reports `Material` and writes nothing.
    let contact = first_contact();
    let announced = contact.announced_session_id();
    let mut store_b = MemoryStore::default();

    let error = block_on(answer_inbound_handshake_v2(
        &contact.b,
        &mut store_b,
        "",
        &contact.wire,
        &contact.own_b,
        &announced,
    ))
    .expect_err("empty owner");
    match error {
        FscpV2FirstContactError::Material(FscpV2MaterialSessionError::Session(
            FscpV2SessionError::EmptyOwner,
        )) => {}
        other => panic!("expected Material(Session(EmptyOwner)), got {other:?}"),
    }
    assert!(store_b.sessions.is_empty());
    assert_eq!(
        store_b.session_reads.get(),
        0,
        "refused before any store read"
    );
    assert_eq!(store_b.session_writes.get(), 0);
}

// ---------------------------------------------------------------------------
// Sender signature verification runs before the responder session is written
// ---------------------------------------------------------------------------

/// Re-encode `wire` with one base64url character of one hybrid signature half
/// flipped. The round trip first proves every other field stays byte-identical.
fn wire_with_a_tampered_sender_signature(wire: &str, half: &str) -> String {
    let payload = wire
        .strip_prefix(FSCP_V2_WIRE_PREFIX)
        .expect("fscp2 wire prefix");
    let inner = decode_base64url_strict_v2(payload).expect("canonical wire payload");
    let mut envelope: Value = serde_json::from_slice(&inner).expect("inner envelope JSON");
    assert_eq!(
        encode_fscp2_wire_v2(&envelope).expect("round-tripped wire"),
        wire,
        "re-encoding must reproduce every untouched field byte-for-byte"
    );
    let signature = envelope["senderSignature"][half]
        .as_str()
        .expect("sender signature half")
        .to_string();
    let flipped = if signature.starts_with('A') { "B" } else { "A" };
    envelope["senderSignature"][half] = json!(format!("{flipped}{}", &signature[1..]));
    encode_fscp2_wire_v2(&envelope).expect("tampered wire")
}

#[test]
fn host_first_contact_verifies_the_sender_signature_before_any_session_write() {
    let contact = first_contact();
    let announced = contact.announced_session_id();

    // One case per hybrid half. A skipped signature check would still answer
    // the untouched handshake fields and establish a responder session.
    for half in ["ed25519Base64Url", "mlDsa65Base64Url"] {
        let wire = wire_with_a_tampered_sender_signature(&contact.wire, half);
        let mut store_b = MemoryStore::default();

        let error = block_on(answer_inbound_handshake_v2(
            &contact.b,
            &mut store_b,
            OWNER_B,
            &wire,
            &contact.own_b,
            &announced,
        ))
        .expect_err("a tampered hybrid signature must be rejected");
        assert!(
            matches!(
                &error,
                FscpV2FirstContactError::Envelope(EnvelopeError::Core(
                    EnvelopeErrorV2::SignatureRejected(_)
                ))
            ),
            "{half}: expected Envelope(SignatureRejected), got {error:?}"
        );
        if let FscpV2FirstContactError::Envelope(envelope_error) = &error {
            assert_eq!(
                envelope_error.code(),
                "envelope_rejected",
                "{half}: the signature reject keeps its spec code"
            );
        }
        assert!(store_b.sessions.is_empty(), "{half}: no session is stored");
        assert_eq!(
            store_b.session_reads.get(),
            0,
            "{half}: the signature is checked before the store is read"
        );
        assert_eq!(
            store_b.session_writes.get(),
            0,
            "{half}: the signature is checked before the store is written"
        );
    }

    // Control: the unmodified wire and fixture answer the same handshake and
    // write exactly one responder session, so the zeros above are not vacuous.
    let mut store_b = MemoryStore::default();
    block_on(answer_inbound_handshake_v2(
        &contact.b,
        &mut store_b,
        OWNER_B,
        &contact.wire,
        &contact.own_b,
        &announced,
    ))
    .expect("the untampered wire answers its handshake");
    assert_eq!(store_b.sessions.len(), 1, "one responder session");
    assert_eq!(store_b.session_writes.get(), 1, "exactly one session write");
}
