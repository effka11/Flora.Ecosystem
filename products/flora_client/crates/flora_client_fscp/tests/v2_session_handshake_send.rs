#![cfg(feature = "fcs2")]

//! First DM of a PQXDH session (`FCS2-5b`, slice 4b): the handshake returned by
//! `establish_outbound_session_v2` travels through `send_dm_v2`, the responder
//! answers it with `establish_inbound_session_v2` and `receive_dm_v2` opens the
//! very same wire.
//!
//! Everything is real: hybrid-signed active bundles (Ed25519 + ML-DSA-65),
//! X25519/ML-KEM-768 PQXDH, the ratchet KDF and the XChaCha20-Poly1305 AEAD.
//! The store double is test-only; production has no in-memory default.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::future::{Future, ready};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    ActiveDeviceBundleV2, EnvelopeRecipientPolicyV2, EnvelopeSignerV2,
    FscpV2EstablishedInboundSessionV2, FscpV2EstablishedOutboundSessionV2,
    FscpV2InboundSessionInputV2, FscpV2OutboundSessionInputV2, FscpV2OutboxStore,
    FscpV2ReceiveDmInputV2, FscpV2ReceiveError, FscpV2ReceiveOutcomeV2, FscpV2ReplayStore,
    FscpV2SendDmInputV2, FscpV2SendError, FscpV2SendRecipientV2, FscpV2SentDmV2,
    FscpV2SessionError, FscpV2SessionRecordV2, FscpV2SessionStore, HandshakeInputV2,
    MessageReplayKeyV2, MlKem768Ciphertext, MlKem768DecapsulationKey, OwnEnvelopeRecipientV2,
    PersistedOutboundSendV2, RatchetPositionV2, ResponderOneTimePreKey, SecureRandom,
    SenderInboundStateV2, StoredInboundResultV2, X25519PublicKey, X25519SecretKey,
    establish_inbound_session_v2, establish_outbound_session_v2, receive_dm_v2,
    recipient_entry_for_device_v2, retry_outbound_send_v2, send_dm_v2, verify_dm_envelope_v2,
};
use fscp_client::v2::{
    EnvelopeError, SendAttemptOutcomeV2, SendRetryActionV2, SenderDeviceStatusV2,
};
use fscp_core::v2::bundle::{ACCOUNT_DEVICE_BINDING_DOMAIN, DEVICE_KEY_BUNDLE_DOMAIN};
use fscp_core::v2::{
    DeviceKeyRefV2, HandshakeV2, SenderSignatureV2, SenderSigningPublicKeyV2,
    canonical_json_v2_bytes, conversation_uuid_dm_v2, decode_base64url_strict_v2, device_key_id_v2,
    encode_base64url_v2,
};
use fscp_crypto::CryptoError;
use fscp_crypto::ed25519::Ed25519Keypair;
use ml_dsa::Keypair as _;
use serde_json::{Value, json};
use uuid::Uuid;

const OWNER_INITIATOR: &str = "initiator@example.test";
const OWNER_RESPONDER: &str = "responder@example.test";
const CREATED_AT: &str = "2026-11-27T12:34:56.789Z";
const RECEIVED_AT: i64 = 1_764_000_000;

const INITIATOR_IDENTITY_DH_SEED: u8 = 0x11;
const RESPONDER_IDENTITY_DH_SEED: u8 = 0x13;
const RESPONDER_SIGNED_PRE_KEY_DH_SEED: u8 = 0x15;
const RESPONDER_SIGNED_PRE_KEY_KEM_SEED: u8 = 0x17;
const RESPONDER_ONE_TIME_DH_SEED: u8 = 0x19;
const RESPONDER_ONE_TIME_KEM_SEED: u8 = 0x1b;
const INITIATOR_SIGNED_PRE_KEY_DH_SEED: u8 = 0x71;
const INITIATOR_SIGNED_PRE_KEY_KEM_SEED: u8 = 0x73;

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
    replay_reads: Cell<usize>,
    stored_writes: Cell<usize>,
    session_reads: Cell<usize>,
    session_writes: Cell<usize>,
}

impl MemoryStore {
    fn find(&self, owner_norm: &str, session_id: &str) -> Option<FscpV2SessionRecordV2> {
        self.sessions
            .get(&(owner_norm.to_owned(), session_id.to_owned()))
            .cloned()
    }

    fn record(&self, owner_norm: &str, session_id: &str) -> FscpV2SessionRecordV2 {
        self.find(owner_norm, session_id)
            .expect("stored session record")
    }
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
        owner_norm: &str,
        session_id: &str,
    ) -> impl Future<Output = Result<Option<FscpV2SessionRecordV2>, Self::Error>> {
        self.session_reads.set(self.session_reads.get() + 1);
        ready(Ok(self.find(owner_norm, session_id)))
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

/// One Ed25519 + ML-DSA-65 keypair used both for bundle signatures and as the
/// envelope signer, so `senderDeviceKeyBundle` and `senderSigningPublicKey`
/// always agree.
struct HybridKey {
    ed_seed: [u8; 32],
    ml_seed: [u8; 32],
}

impl HybridKey {
    fn new(seed: u8) -> Self {
        Self {
            ed_seed: [seed; 32],
            ml_seed: [seed ^ 0x5a; 32],
        }
    }

    fn ed_public_bytes(&self) -> [u8; 32] {
        *Ed25519Keypair::from_seed(&self.ed_seed)
            .public_key()
            .as_bytes()
    }

    fn ml_public_bytes(&self) -> Vec<u8> {
        ml_key(self).verifying_key().encode().as_slice().to_vec()
    }

    fn ed_public_b64(&self) -> String {
        encode_base64url_v2(&self.ed_public_bytes())
    }

    fn ml_public_b64(&self) -> String {
        encode_base64url_v2(&self.ml_public_bytes())
    }

    fn sign_b64(&self, message: &[u8]) -> (String, String) {
        let ed = Ed25519Keypair::from_seed(&self.ed_seed).sign_detached(message);
        let ml = ml_dsa::Signer::try_sign(&ml_key(self), message).expect("ml-dsa sign");
        (
            encode_base64url_v2(ed.as_bytes()),
            encode_base64url_v2(ml.encode().as_slice()),
        )
    }
}

fn ml_key(key: &HybridKey) -> ml_dsa::SigningKey<ml_dsa::MlDsa65> {
    ml_dsa::SigningKey::from_seed(&ml_dsa::Seed::from(key.ml_seed))
}

impl EnvelopeSignerV2 for HybridKey {
    fn signing_public_key(&self) -> SenderSigningPublicKeyV2 {
        SenderSigningPublicKeyV2 {
            ed25519_public_key: self.ed_public_bytes(),
            ml_dsa_65_public_key: self.ml_public_bytes(),
        }
    }

    fn sign(&self, preimage: &[u8]) -> Result<SenderSignatureV2, String> {
        let ed = Ed25519Keypair::from_seed(&self.ed_seed).sign_detached(preimage);
        let ml = ml_dsa::Signer::try_sign(&ml_key(self), preimage)
            .map_err(|error| format!("ML-DSA-65 signing failed: {error}"))?;
        Ok(SenderSignatureV2 {
            ed25519_signature: *ed.as_bytes(),
            ml_dsa_65_signature: ml.encode().as_slice().to_vec(),
        })
    }
}

// ---------------------------------------------------------------------------
// Fixtures: the PQXDH pair plus both signed active bundles
// ---------------------------------------------------------------------------

fn uuid(seed: u8) -> Uuid {
    Uuid::from_u128(0x0102_0304_0506_4708_890a_0b0c_0d0e_0000 + u128::from(seed))
}

fn initiator_user() -> Uuid {
    uuid(1)
}

fn initiator_epoch() -> Uuid {
    uuid(2)
}

fn initiator_device() -> Uuid {
    uuid(20)
}

fn responder_user() -> Uuid {
    uuid(3)
}

fn responder_epoch() -> Uuid {
    uuid(4)
}

fn responder_device() -> Uuid {
    uuid(21)
}

fn message_uuid(tag: u32) -> Uuid {
    Uuid::parse_str(&format!("0192f3a4-5b6c-7d8e-9f01-{tag:012x}")).expect("message uuid")
}

/// Private halves matching the public material of the responder bundle.
struct ResponderSecrets {
    identity_dh: X25519SecretKey,
    signed_pre_key_dh: X25519SecretKey,
    signed_pre_key_kem: MlKem768DecapsulationKey,
    one_time_dh: X25519SecretKey,
    one_time_kem: MlKem768DecapsulationKey,
}

impl ResponderSecrets {
    fn new() -> Self {
        Self {
            identity_dh: X25519SecretKey::from_bytes([RESPONDER_IDENTITY_DH_SEED; 32]),
            signed_pre_key_dh: X25519SecretKey::from_bytes([RESPONDER_SIGNED_PRE_KEY_DH_SEED; 32]),
            signed_pre_key_kem: MlKem768DecapsulationKey::from_seed(
                &[RESPONDER_SIGNED_PRE_KEY_KEM_SEED; 64],
            ),
            one_time_dh: X25519SecretKey::from_bytes([RESPONDER_ONE_TIME_DH_SEED; 32]),
            one_time_kem: MlKem768DecapsulationKey::from_seed(&[RESPONDER_ONE_TIME_KEM_SEED; 64]),
        }
    }
}

/// Add both bundle signatures over the canonical bundle without signatures.
fn sign_bundle(mut bundle: Value, device_key: &HybridKey, identity_key: &HybridKey) -> Value {
    let mut preimage = bundle.clone();
    let object = preimage.as_object_mut().expect("bundle object");
    object.remove("deviceSignature");
    object
        .get_mut("accountIdentity")
        .expect("account identity")
        .as_object_mut()
        .expect("account identity object")
        .remove("signature");
    let canonical = canonical_json_v2_bytes(&preimage).expect("bundle canonical");
    let device_preimage = [
        DEVICE_KEY_BUNDLE_DOMAIN.as_bytes(),
        b" | ",
        canonical.as_slice(),
    ]
    .concat();
    let (ed25519, ml_dsa) = device_key.sign_b64(&device_preimage);
    bundle["deviceSignature"] = json!({
        "ed25519Base64Url": ed25519,
        "mlDsa65Base64Url": ml_dsa,
    });
    let account_preimage = [
        ACCOUNT_DEVICE_BINDING_DOMAIN.as_bytes(),
        b" | ",
        canonical.as_slice(),
    ]
    .concat();
    let (ed25519, ml_dsa) = identity_key.sign_b64(&account_preimage);
    bundle["accountIdentity"]["signature"] = json!({
        "ed25519Base64Url": ed25519,
        "mlDsa65Base64Url": ml_dsa,
    });
    bundle
}

struct Fixture {
    responder_secrets: ResponderSecrets,
    responder_device_key: HybridKey,
    responder_identity_key: HybridKey,
    signed_pre_key_id: Uuid,
    one_time_pre_key_id: Uuid,
    one_time_pre_key_id_text: String,
    initiator_device_key: HybridKey,
    initiator_identity_key: HybridKey,
    initiator_identity_dh: X25519SecretKey,
    initiator_signed_pre_key_id: Uuid,
    initiator_signed_pre_key_dh: X25519SecretKey,
    initiator_signed_pre_key_kem: MlKem768DecapsulationKey,
    sender_devices: Vec<DeviceKeyRefV2>,
    receiver_devices: Vec<DeviceKeyRefV2>,
    sender_inbound_state: SenderInboundStateV2,
    conversation_uuid: Uuid,
    plaintext: Value,
}

impl Fixture {
    fn new() -> Self {
        Self {
            responder_secrets: ResponderSecrets::new(),
            responder_device_key: HybridKey::new(0x50),
            responder_identity_key: HybridKey::new(0x60),
            signed_pre_key_id: uuid(40),
            one_time_pre_key_id: uuid(41),
            one_time_pre_key_id_text: uuid(41).to_string(),
            initiator_device_key: HybridKey::new(0x30),
            initiator_identity_key: HybridKey::new(0x70),
            initiator_identity_dh: X25519SecretKey::from_bytes([INITIATOR_IDENTITY_DH_SEED; 32]),
            initiator_signed_pre_key_id: uuid(42),
            initiator_signed_pre_key_dh: X25519SecretKey::from_bytes(
                [INITIATOR_SIGNED_PRE_KEY_DH_SEED; 32],
            ),
            initiator_signed_pre_key_kem: MlKem768DecapsulationKey::from_seed(
                &[INITIATOR_SIGNED_PRE_KEY_KEM_SEED; 64],
            ),
            sender_devices: vec![DeviceKeyRefV2 {
                user_uuid: initiator_user(),
                device_uuid: initiator_device(),
                device_key_id: device_key_id_v2(
                    &initiator_user(),
                    &initiator_device(),
                    &initiator_epoch(),
                ),
            }],
            receiver_devices: vec![DeviceKeyRefV2 {
                user_uuid: responder_user(),
                device_uuid: responder_device(),
                device_key_id: device_key_id_v2(
                    &responder_user(),
                    &responder_device(),
                    &responder_epoch(),
                ),
            }],
            sender_inbound_state: SenderInboundStateV2 {
                status: SenderDeviceStatusV2::Active,
                epoch_current: true,
                bundle_revision_retained: true,
            },
            conversation_uuid: conversation_uuid_dm_v2(&initiator_user(), &responder_user()),
            plaintext: json!({
                "type": "blocks",
                "version": 2,
                "blocks": [{"kind": "text", "body": "FCS-2 first DM over a PQXDH handshake"}],
                "clientCreatedAt": CREATED_AT,
                "frankingKeyBase64Url": null,
            }),
        }
    }

    /// Published active bundle of the responder, with the one-time pre-key the
    /// handshake selects.
    fn responder_bundle(&self) -> Value {
        let bundle = json!({
            "version": 2,
            "bundleRevision": 1,
            "deviceKeyId": device_key_id_v2(
                &responder_user(),
                &responder_device(),
                &responder_epoch(),
            )
            .to_string(),
            "userUuid": responder_user().to_string(),
            "deviceUuid": responder_device().to_string(),
            "keyEpochId": responder_epoch().to_string(),
            "identityDhPublicKeyBase64Url": encode_base64url_v2(
                self.responder_secrets.identity_dh.public_key().as_bytes(),
            ),
            "signingEd25519PublicKeyBase64Url": self.responder_device_key.ed_public_b64(),
            "signingMlDsa65PublicKeyBase64Url": self.responder_device_key.ml_public_b64(),
            "signedPreKeyId": self.signed_pre_key_id.to_string(),
            "signedPreKeyDhPublicKeyBase64Url": encode_base64url_v2(
                self.responder_secrets.signed_pre_key_dh.public_key().as_bytes(),
            ),
            "signedPreKeyMlKemPublicKeyBase64Url": encode_base64url_v2(
                self.responder_secrets
                    .signed_pre_key_kem
                    .encapsulation_key()
                    .to_bytes()
                    .as_slice(),
            ),
            "oneTimePreKeys": [{
                "preKeyId": self.one_time_pre_key_id.to_string(),
                "dhPublicKeyBase64Url": encode_base64url_v2(
                    self.responder_secrets.one_time_dh.public_key().as_bytes(),
                ),
                "mlKemPublicKeyBase64Url": encode_base64url_v2(
                    self.responder_secrets
                        .one_time_kem
                        .encapsulation_key()
                        .to_bytes()
                        .as_slice(),
                ),
            }],
            "accountIdentity": {
                "ed25519PublicKeyBase64Url": self.responder_identity_key.ed_public_b64(),
                "mlDsa65PublicKeyBase64Url": self.responder_identity_key.ml_public_b64(),
            },
            "previewKey": Value::Null,
        });
        sign_bundle(
            bundle,
            &self.responder_device_key,
            &self.responder_identity_key,
        )
    }

    fn responder_active(&self) -> ActiveDeviceBundleV2 {
        ActiveDeviceBundleV2::verify(&self.responder_bundle()).expect("responder active bundle")
    }

    /// Active-bundle copy the sender attaches to a handshake-bearing envelope
    /// (§3.3: `oneTimePreKeys` is empty in the envelope copy).
    fn sender_bundle(&self) -> Value {
        let bundle = json!({
            "version": 2,
            "bundleRevision": 1,
            "deviceKeyId": device_key_id_v2(
                &initiator_user(),
                &initiator_device(),
                &initiator_epoch(),
            )
            .to_string(),
            "userUuid": initiator_user().to_string(),
            "deviceUuid": initiator_device().to_string(),
            "keyEpochId": initiator_epoch().to_string(),
            "identityDhPublicKeyBase64Url": encode_base64url_v2(
                self.initiator_identity_dh.public_key().as_bytes(),
            ),
            "signingEd25519PublicKeyBase64Url": self.initiator_device_key.ed_public_b64(),
            "signingMlDsa65PublicKeyBase64Url": self.initiator_device_key.ml_public_b64(),
            "signedPreKeyId": self.initiator_signed_pre_key_id.to_string(),
            "signedPreKeyDhPublicKeyBase64Url": encode_base64url_v2(
                self.initiator_signed_pre_key_dh.public_key().as_bytes(),
            ),
            "signedPreKeyMlKemPublicKeyBase64Url": encode_base64url_v2(
                self.initiator_signed_pre_key_kem
                    .encapsulation_key()
                    .to_bytes()
                    .as_slice(),
            ),
            "oneTimePreKeys": [],
            "accountIdentity": {
                "ed25519PublicKeyBase64Url": self.initiator_identity_key.ed_public_b64(),
                "mlDsa65PublicKeyBase64Url": self.initiator_identity_key.ml_public_b64(),
            },
            "previewKey": Value::Null,
        });
        sign_bundle(
            bundle,
            &self.initiator_device_key,
            &self.initiator_identity_key,
        )
    }

    fn outbound_input<'a>(
        &'a self,
        recipient: &'a ActiveDeviceBundleV2,
        recipient_one_time_pre_key_id: Option<&'a str>,
    ) -> FscpV2OutboundSessionInputV2<'a> {
        FscpV2OutboundSessionInputV2 {
            owner_user_uuid: OWNER_INITIATOR,
            sender_user_uuid: initiator_user(),
            sender_device_uuid: initiator_device(),
            sender_key_epoch_id: initiator_epoch(),
            recipient,
            recipient_one_time_pre_key_id,
            initiator_identity_dh_secret_key: &self.initiator_identity_dh,
        }
    }

    fn inbound_input<'a>(
        &'a self,
        recipient: &'a ActiveDeviceBundleV2,
        facts: &'a WireFacts,
    ) -> FscpV2InboundSessionInputV2<'a> {
        FscpV2InboundSessionInputV2 {
            owner_user_uuid: OWNER_RESPONDER,
            recipient_user_uuid: responder_user(),
            recipient_device_uuid: responder_device(),
            recipient_key_epoch_id: responder_epoch(),
            recipient_device_key_id: recipient.device_key_id(),
            signed_pre_key_id: recipient.signed_pre_key_id(),
            one_time_pre_key: Some(ResponderOneTimePreKey {
                pre_key_id: &self.one_time_pre_key_id_text,
                dh_secret_key: &self.responder_secrets.one_time_dh,
                ml_kem_secret_key: &self.responder_secrets.one_time_kem,
            }),
            identity_dh_secret_key: &self.responder_secrets.identity_dh,
            signed_pre_key_dh_secret_key: &self.responder_secrets.signed_pre_key_dh,
            signed_pre_key_ml_kem_secret_key: &self.responder_secrets.signed_pre_key_kem,
            sender_user_uuid: initiator_user(),
            sender_device_uuid: initiator_device(),
            sender_key_epoch_id: initiator_epoch(),
            sender_identity_dh_public_key: self.initiator_identity_dh.public_key(),
            initiator_ephemeral_public_key: facts.ephemeral_public_key,
            handshake_recipient_device_key_id: &facts.device_key_id_text,
            handshake_signed_pre_key_id: &facts.signed_pre_key_id_text,
            handshake_one_time_pre_key_id: facts.one_time_pre_key_id_text.as_deref(),
            initiator_ratchet_dh_public_key: facts.ratchet_dh_public_key,
            received_session_id: &facts.handshake.session_id_base64_url,
            ml_kem_ciphertext: &facts.ml_kem_ciphertext,
        }
    }

    fn send_input<'a>(
        &'a self,
        message_uuid: Uuid,
        recipient: &'a FscpV2SendRecipientV2,
        sender_device_key_bundle: Option<&'a Value>,
    ) -> FscpV2SendDmInputV2<'a> {
        FscpV2SendDmInputV2 {
            conversation_uuid: self.conversation_uuid,
            key_epoch_id: initiator_epoch(),
            message_uuid,
            message_key_id: message_uuid,
            sender_user_uuid: initiator_user(),
            sender_device_uuid: initiator_device(),
            created_at: CREATED_AT,
            plaintext: &self.plaintext,
            recipients: std::slice::from_ref(recipient),
            sender_device_key_bundle,
            frank_tag_base64_url: None,
        }
    }

    fn policy(&self) -> EnvelopeRecipientPolicyV2<'_> {
        EnvelopeRecipientPolicyV2 {
            sender_user_uuid: initiator_user(),
            sender_device_uuid: initiator_device(),
            receiver_user_uuid: responder_user(),
            sender_devices: &self.sender_devices,
            receiver_devices: &self.receiver_devices,
            sender_other_epoch_devices: &[],
        }
    }

    fn receive_input<'a>(
        &'a self,
        wire: &'a str,
        own: &'a OwnEnvelopeRecipientV2,
    ) -> FscpV2ReceiveDmInputV2<'a> {
        FscpV2ReceiveDmInputV2 {
            wire,
            owner_user_uuid: OWNER_RESPONDER,
            own,
            sender: &self.sender_inbound_state,
            expected_sender: None,
            received_at_unix_seconds: RECEIVED_AT,
        }
    }
}

/// The handshake as actually parsed from the wire, plus the values the
/// responder establishment needs from the first ratchet header.
struct WireFacts {
    handshake: HandshakeV2,
    device_key_id_text: String,
    signed_pre_key_id_text: String,
    one_time_pre_key_id_text: Option<String>,
    ephemeral_public_key: X25519PublicKey,
    ratchet_dh_public_key: X25519PublicKey,
    ml_kem_ciphertext: MlKem768Ciphertext,
}

fn parse_wire(wire: &str, own: &OwnEnvelopeRecipientV2) -> WireFacts {
    let verified = verify_dm_envelope_v2(wire).expect("verified envelope");
    let recipient =
        recipient_entry_for_device_v2(verified.envelope(), own).expect("recipient entry");
    let handshake = recipient
        .handshake
        .as_ref()
        .expect("handshake block")
        .clone();
    let ephemeral =
        decode_base64url_strict_v2(&handshake.ephemeral_public_key_base64_url).expect("ephemeral");
    let ratchet = decode_base64url_strict_v2(&recipient.ratchet_header.dh_public_base64_url)
        .expect("dhPublic");
    let kem = decode_base64url_strict_v2(&handshake.kem_ciphertext_base64_url).expect("kem ct");
    WireFacts {
        device_key_id_text: handshake.recipient_device_key_id.to_string(),
        signed_pre_key_id_text: handshake.recipient_signed_pre_key_id.to_string(),
        one_time_pre_key_id_text: handshake
            .recipient_one_time_pre_key_id
            .map(|id| id.to_string()),
        ephemeral_public_key: X25519PublicKey::from_slice(&ephemeral).expect("ephemeral key"),
        ratchet_dh_public_key: X25519PublicKey::from_slice(&ratchet).expect("ratchet key"),
        ml_kem_ciphertext: MlKem768Ciphertext::from_bytes(&kem).expect("ml-kem ciphertext"),
        handshake,
    }
}

// ---------------------------------------------------------------------------
// One conversation: initiator store, responder store, both signed bundles
// ---------------------------------------------------------------------------

struct Conversation {
    fixture: Fixture,
    responder: ActiveDeviceBundleV2,
    established: FscpV2EstablishedOutboundSessionV2,
    sender_bundle: Value,
    initiator_store: MemoryStore,
    responder_store: MemoryStore,
}

impl Conversation {
    fn start() -> Self {
        let fixture = Fixture::new();
        let responder = fixture.responder_active();
        let mut initiator_store = MemoryStore::default();
        let established = block_on(establish_outbound_session_v2(
            &mut initiator_store,
            &mut SequentialRng::new(0x40),
            &fixture.outbound_input(&responder, Some(&fixture.one_time_pre_key_id_text)),
        ))
        .expect("outbound session");
        let sender_bundle = fixture.sender_bundle();
        Self {
            fixture,
            responder,
            established,
            sender_bundle,
            initiator_store,
            responder_store: MemoryStore::default(),
        }
    }

    fn own_responder(&self) -> OwnEnvelopeRecipientV2 {
        OwnEnvelopeRecipientV2 {
            user_uuid: responder_user(),
            device_uuid: responder_device(),
            device_key_id: self.responder.device_key_id(),
        }
    }

    fn recipient(&self, handshake: Option<HandshakeInputV2>) -> FscpV2SendRecipientV2 {
        FscpV2SendRecipientV2 {
            user_uuid: responder_user(),
            device_uuid: responder_device(),
            recipient_device_key_id: self.responder.device_key_id(),
            session_id: self.established.session_id.clone(),
            handshake,
        }
    }

    fn send(
        &mut self,
        message_uuid: Uuid,
        recipient: &FscpV2SendRecipientV2,
        with_sender_bundle: bool,
    ) -> Result<FscpV2SentDmV2, FscpV2SendError<StoreError>> {
        let sender_bundle = with_sender_bundle.then_some(&self.sender_bundle);
        let input = self
            .fixture
            .send_input(message_uuid, recipient, sender_bundle);
        block_on(send_dm_v2(
            &mut self.initiator_store,
            &self.fixture.initiator_device_key,
            &mut SequentialRng::new(0x50),
            OWNER_INITIATOR,
            &input,
            &self.fixture.policy(),
        ))
    }

    fn answer_handshake(
        &mut self,
        facts: &WireFacts,
    ) -> Result<FscpV2EstablishedInboundSessionV2, FscpV2SessionError<StoreError>> {
        let input = self.fixture.inbound_input(&self.responder, facts);
        block_on(establish_inbound_session_v2(
            &mut self.responder_store,
            &input,
        ))
    }

    fn receive(
        &mut self,
        wire: &str,
    ) -> Result<FscpV2ReceiveOutcomeV2, FscpV2ReceiveError<StoreError>> {
        let own = self.own_responder();
        let input = self.fixture.receive_input(wire, &own);
        block_on(receive_dm_v2(
            &mut self.responder_store,
            &input,
            &mut SequentialRng::new(0x60),
        ))
    }
}

fn expect_opened(outcome: FscpV2ReceiveOutcomeV2) -> flora_client_fscp::v2::FscpV2OpenedDmV2 {
    match outcome {
        FscpV2ReceiveOutcomeV2::Opened(opened) => opened,
        other => panic!("expected Opened, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Full initiator -> responder roundtrip
// ---------------------------------------------------------------------------

#[test]
fn the_first_dm_carries_the_handshake_and_the_responder_opens_it() {
    let mut conversation = Conversation::start();
    assert_eq!(conversation.initiator_store.session_writes.get(), 1);

    let recipient = conversation.recipient(Some(conversation.established.handshake.clone()));
    let sent = conversation
        .send(message_uuid(1), &recipient, true)
        .expect("first send");

    assert!(sent.built.wire.starts_with("fscp2:"));
    assert_eq!(
        sent.persisted.wire.as_bytes(),
        sent.built.wire.as_bytes(),
        "the outbox holds exactly the signed bytes"
    );

    let initiator_record = conversation
        .initiator_store
        .record(OWNER_INITIATOR, &conversation.established.session_id);
    assert_eq!(initiator_record.state["sendN"].as_u64(), Some(1));

    let facts = parse_wire(&sent.built.wire, &conversation.own_responder());
    let handshake = &facts.handshake;
    assert_eq!(handshake.version, 2);
    assert_eq!(
        handshake.session_id_base64_url,
        conversation.established.session_id
    );
    assert_eq!(
        handshake.recipient_device_key_id,
        conversation.responder.device_key_id()
    );
    assert_eq!(
        handshake.recipient_signed_pre_key_id,
        Uuid::parse_str(conversation.responder.signed_pre_key_id()).expect("signed pre-key uuid")
    );
    assert_eq!(
        handshake.recipient_one_time_pre_key_id,
        Some(conversation.fixture.one_time_pre_key_id)
    );
    assert_eq!(
        facts.ephemeral_public_key.as_bytes(),
        conversation
            .established
            .handshake
            .ephemeral_public_key
            .as_bytes()
    );
    assert_eq!(
        facts.ml_kem_ciphertext.as_bytes(),
        conversation
            .established
            .handshake
            .ml_kem_ciphertext
            .as_slice()
    );

    let answered = conversation
        .answer_handshake(&facts)
        .expect("inbound session");
    assert_eq!(answered.session_id, conversation.established.session_id);

    let opened = expect_opened(conversation.receive(&sent.built.wire).expect("receive"));
    let plaintext: Value =
        serde_json::from_str(&opened.opened.plaintext_json).expect("plaintext JSON");
    assert_eq!(plaintext, conversation.fixture.plaintext);

    let initiator_record = conversation
        .initiator_store
        .record(OWNER_INITIATOR, &conversation.established.session_id);
    assert_eq!(initiator_record.state["sendN"].as_u64(), Some(1));
    let responder_record = conversation
        .responder_store
        .record(OWNER_RESPONDER, &answered.session_id);
    assert_eq!(responder_record.state["recvN"].as_u64(), Some(1));
    assert_eq!(responder_record.consecutive_key_mismatches, 0);

    assert_eq!(conversation.responder_store.stored.len(), 1);
    assert_eq!(conversation.responder_store.positions.len(), 1);
    assert_eq!(conversation.responder_store.stored_writes.get(), 1);
}

// ---------------------------------------------------------------------------
// Exact replay and the ratchet continuation
// ---------------------------------------------------------------------------

#[test]
fn an_exact_replay_of_the_first_dm_returns_the_stored_result_without_writes() {
    let mut conversation = Conversation::start();
    let recipient = conversation.recipient(Some(conversation.established.handshake.clone()));
    let sent = conversation
        .send(message_uuid(1), &recipient, true)
        .expect("first send");
    let facts = parse_wire(&sent.built.wire, &conversation.own_responder());
    conversation
        .answer_handshake(&facts)
        .expect("inbound session");

    let first = expect_opened(conversation.receive(&sent.built.wire).expect("receive"));
    let session_before = conversation
        .responder_store
        .record(OWNER_RESPONDER, &conversation.established.session_id);
    let session_reads = conversation.responder_store.session_reads.get();
    let session_writes = conversation.responder_store.session_writes.get();
    let stored_writes = conversation.responder_store.stored_writes.get();
    let positions = conversation.responder_store.positions.len();

    let replay = conversation
        .receive(&sent.built.wire)
        .expect("exact replay");
    match replay {
        FscpV2ReceiveOutcomeV2::Stored(stored) => assert_eq!(stored, first.stored),
        other => panic!("expected Stored, got {other:?}"),
    }

    assert_eq!(
        conversation
            .responder_store
            .record(OWNER_RESPONDER, &conversation.established.session_id),
        session_before,
        "an exact replay never restores or rewrites the session"
    );
    assert_eq!(
        conversation.responder_store.session_reads.get(),
        session_reads,
        "an exact replay does not read the session store"
    );
    assert_eq!(
        conversation.responder_store.session_writes.get(),
        session_writes
    );
    assert_eq!(
        conversation.responder_store.stored_writes.get(),
        stored_writes
    );
    assert_eq!(conversation.responder_store.positions.len(), positions);
}

#[test]
fn the_second_send_without_a_handshake_continues_the_ratchet() {
    let mut conversation = Conversation::start();
    let recipient = conversation.recipient(Some(conversation.established.handshake.clone()));
    let first = conversation
        .send(message_uuid(1), &recipient, true)
        .expect("first send");
    let facts = parse_wire(&first.built.wire, &conversation.own_responder());
    conversation
        .answer_handshake(&facts)
        .expect("inbound session");
    expect_opened(
        conversation
            .receive(&first.built.wire)
            .expect("first receive"),
    );

    let recipient = conversation.recipient(None);
    let second = conversation
        .send(message_uuid(2), &recipient, false)
        .expect("second send");

    let verified = verify_dm_envelope_v2(&second.built.wire).expect("verified second envelope");
    let entry = recipient_entry_for_device_v2(verified.envelope(), &conversation.own_responder())
        .expect("recipient entry");
    assert!(
        entry.handshake.is_none(),
        "an acknowledged session must not repeat the handshake"
    );

    let opened = expect_opened(
        conversation
            .receive(&second.built.wire)
            .expect("second receive"),
    );
    let plaintext: Value =
        serde_json::from_str(&opened.opened.plaintext_json).expect("plaintext JSON");
    assert_eq!(plaintext, conversation.fixture.plaintext);

    let initiator_record = conversation
        .initiator_store
        .record(OWNER_INITIATOR, &conversation.established.session_id);
    assert_eq!(initiator_record.state["sendN"].as_u64(), Some(2));
    let responder_record = conversation
        .responder_store
        .record(OWNER_RESPONDER, &conversation.established.session_id);
    assert_eq!(responder_record.state["recvN"].as_u64(), Some(2));
}

// ---------------------------------------------------------------------------
// Exact-wire outbox retry (D37/D42, §7.16a)
// ---------------------------------------------------------------------------

#[test]
fn a_transport_failure_retries_the_stored_first_wire_byte_for_byte() {
    let mut conversation = Conversation::start();
    let sent_uuid = message_uuid(1);
    let recipient = conversation.recipient(Some(conversation.established.handshake.clone()));
    let sent = conversation
        .send(sent_uuid, &recipient, true)
        .expect("first send");

    let retry = block_on(retry_outbound_send_v2(
        &mut conversation.initiator_store,
        &sent_uuid,
        SendAttemptOutcomeV2::TransportFailure,
        message_uuid(2),
    ))
    .expect("retry decision");

    assert_eq!(
        retry.action,
        SendRetryActionV2::RetryPersistedWire {
            message_uuid: sent_uuid
        }
    );
    let stored_wire = retry.wire.expect("exact stored wire");
    assert_eq!(
        stored_wire.as_bytes(),
        sent.built.wire.as_bytes(),
        "a retry never re-signs or re-encodes the wire"
    );
    let outbox = conversation
        .initiator_store
        .sends
        .get(&sent_uuid)
        .expect("outbox record");
    assert_eq!(outbox.wire.as_bytes(), sent.built.wire.as_bytes());
}

// ---------------------------------------------------------------------------
// Handshake refusals: nothing reaches the outbox, no session is written
// ---------------------------------------------------------------------------

#[test]
fn a_handshake_naming_another_device_key_is_refused_before_any_write() {
    let mut conversation = Conversation::start();
    let mut handshake = conversation.established.handshake.clone();
    handshake.recipient_device_key_id = uuid(0x55);
    let recipient = conversation.recipient(Some(handshake));
    let writes_before = conversation.initiator_store.session_writes.get();

    let error = conversation
        .send(message_uuid(1), &recipient, true)
        .expect_err("handshake mismatch");

    assert!(
        matches!(
            error,
            FscpV2SendError::Envelope(EnvelopeError::HandshakeDeviceKeyMismatch)
        ),
        "expected HandshakeDeviceKeyMismatch, got {error:?}"
    );
    assert!(
        conversation.initiator_store.sends.is_empty(),
        "nothing reaches the outbox"
    );
    assert_eq!(
        conversation.initiator_store.session_writes.get(),
        writes_before,
        "an advanced session is not persisted after a failed build"
    );
    assert_eq!(writes_before, 1, "only the establishment wrote");
}

#[test]
fn a_handshake_without_the_sender_bundle_is_refused_before_any_write() {
    let mut conversation = Conversation::start();
    let recipient = conversation.recipient(Some(conversation.established.handshake.clone()));
    let writes_before = conversation.initiator_store.session_writes.get();

    let error = conversation
        .send(message_uuid(1), &recipient, false)
        .expect_err("missing sender bundle");

    assert!(
        matches!(
            error,
            FscpV2SendError::Envelope(EnvelopeError::HandshakeBundleMismatch)
        ),
        "expected HandshakeBundleMismatch, got {error:?}"
    );
    assert!(conversation.initiator_store.sends.is_empty());
    assert_eq!(
        conversation.initiator_store.session_writes.get(),
        writes_before
    );
    assert_eq!(writes_before, 1);
}

// ---------------------------------------------------------------------------
// Redelivered first message: the responder record is never reset
// ---------------------------------------------------------------------------

#[test]
fn a_redelivered_handshake_is_refused_and_leaves_the_responder_record_untouched() {
    let mut conversation = Conversation::start();
    let recipient = conversation.recipient(Some(conversation.established.handshake.clone()));
    let sent = conversation
        .send(message_uuid(1), &recipient, true)
        .expect("first send");
    let facts = parse_wire(&sent.built.wire, &conversation.own_responder());

    let first = conversation
        .answer_handshake(&facts)
        .expect("first inbound establishment");
    let before = conversation
        .responder_store
        .record(OWNER_RESPONDER, &first.session_id);
    let writes = conversation.responder_store.session_writes.get();

    let error = conversation
        .answer_handshake(&facts)
        .expect_err("redelivered handshake");
    match error {
        FscpV2SessionError::SessionAlreadyExists { session_id } => {
            assert_eq!(session_id, first.session_id);
        }
        other => panic!("expected SessionAlreadyExists, got {other:?}"),
    }

    let after = conversation
        .responder_store
        .record(OWNER_RESPONDER, &first.session_id);
    assert_eq!(before, after, "the stored record is untouched");
    assert_eq!(
        serde_json::to_vec(&before.state).expect("state bytes"),
        serde_json::to_vec(&after.state).expect("state bytes"),
        "the ratchet state is byte-identical"
    );
    assert_eq!(conversation.responder_store.session_writes.get(), writes);
    assert_eq!(writes, 1);
}
