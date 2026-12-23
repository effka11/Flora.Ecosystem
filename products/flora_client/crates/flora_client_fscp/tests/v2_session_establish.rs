#![cfg(feature = "fcs2")]

//! PQXDH session establishment orchestration (`establish_outbound_session_v2` /
//! `establish_inbound_session_v2` in `src/v2.rs`): a real hybrid-signed active
//! bundle, real X25519/ML-KEM-768 derivation and the owner-scoped in-memory
//! session store double.
//!
//! # The `MalformedSignedPreKeyId` path is not reachable here
//!
//! Both functions take the recipient as an `ActiveDeviceBundleV2`, whose only
//! constructor is `ActiveDeviceBundleV2::verify`, and that verifier (through
//! `field_uuid`) rejects every `signedPreKeyId` / `preKeyId` that is not a
//! canonical lowercase UUID. A bundle that would make the UUID parse fail
//! therefore cannot exist, and the variant stays a defensive branch of
//! `establish_outbound_session_v2`. The case is documented instead of being
//! tested through an input the type system cannot produce.

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt;
use std::future::{Future, ready};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    ActiveDeviceBundleV2, FscpV2EstablishedOutboundSessionV2, FscpV2InboundSessionInputV2,
    FscpV2OutboundSessionInputV2, FscpV2SessionError, FscpV2SessionRecordV2, FscpV2SessionRole,
    FscpV2SessionStatus, FscpV2SessionStore, MlKem768Ciphertext, MlKem768DecapsulationKey,
    PqxdhError, RatchetHeader, ResponderOneTimePreKey, SecureRandom, X25519SecretKey,
    establish_inbound_session_v2, establish_outbound_session_v2,
};
use fscp_core::v2::bundle::{ACCOUNT_DEVICE_BINDING_DOMAIN, DEVICE_KEY_BUNDLE_DOMAIN};
use fscp_core::v2::{canonical_json_v2_bytes, device_key_id_v2, encode_base64url_v2};
use fscp_crypto::CryptoError;
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::v2::{ML_KEM_768_CIPHERTEXT_BYTES, MessageKey};
use ml_dsa::Keypair as _;
use serde_json::{Value, json};
use uuid::Uuid;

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
// Test double (no production default implementation exists)
// ---------------------------------------------------------------------------

/// Failure of the store double; the in-memory store itself never fails, so the
/// tests only prove the success path of the port.
#[derive(Debug)]
struct StoreError;

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("session store failed")
    }
}

impl std::error::Error for StoreError {}

/// Owner-scoped in-memory session store: sessions are keyed by
/// `(owner_norm, sessionId)`, as a real host vault keeps one owner's records.
/// Reads and writes are counted so the refusal tests can prove the store was
/// (not) touched.
#[derive(Default)]
struct MemoryStore {
    sessions: HashMap<(String, String), FscpV2SessionRecordV2>,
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

    fn ed_public_b64(&self) -> String {
        encode_base64url_v2(
            Ed25519Keypair::from_seed(&self.ed_seed)
                .public_key()
                .as_bytes(),
        )
    }

    fn ml_public_b64(&self) -> String {
        encode_base64url_v2(ml_key(self).verifying_key().encode().as_slice())
    }

    fn sign(&self, message: &[u8]) -> (String, String) {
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

// ---------------------------------------------------------------------------
// Fixtures: one responder device with known pre-key secrets
// ---------------------------------------------------------------------------

const OWNER_INITIATOR: &str = "initiator@example.test";
const OWNER_RESPONDER: &str = "responder@example.test";

const IDENTITY_DH_SEED: u8 = 0x11;
const SIGNED_PRE_KEY_DH_SEED: u8 = 0x13;
const SIGNED_PRE_KEY_KEM_SEED: u8 = 0x15;
const ONE_TIME_DH_SEED: u8 = 0x17;
const ONE_TIME_KEM_SEED: u8 = 0x19;
const INITIATOR_IDENTITY_SEED: u8 = 0x21;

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
            identity_dh: X25519SecretKey::from_bytes([IDENTITY_DH_SEED; 32]),
            signed_pre_key_dh: X25519SecretKey::from_bytes([SIGNED_PRE_KEY_DH_SEED; 32]),
            signed_pre_key_kem: MlKem768DecapsulationKey::from_seed(&[SIGNED_PRE_KEY_KEM_SEED; 64]),
            one_time_dh: X25519SecretKey::from_bytes([ONE_TIME_DH_SEED; 32]),
            one_time_kem: MlKem768DecapsulationKey::from_seed(&[ONE_TIME_KEM_SEED; 64]),
        }
    }
}

/// The published responder device: hybrid signing keys, pre-key secrets and the
/// pre-key ids the handshake carries.
struct Fixture {
    secrets: ResponderSecrets,
    device_key: HybridKey,
    identity_key: HybridKey,
    signed_pre_key_id: Uuid,
    one_time_pre_key_id: Uuid,
}

impl Fixture {
    fn new() -> Self {
        Self {
            secrets: ResponderSecrets::new(),
            device_key: HybridKey::new(0x30),
            identity_key: HybridKey::new(0x40),
            signed_pre_key_id: uuid(40),
            one_time_pre_key_id: uuid(41),
        }
    }

    /// Signed active bundle; `with_one_time_pre_key` publishes the one-time
    /// pre-key the handshake then selects.
    fn bundle(&self, with_one_time_pre_key: bool) -> Value {
        let mut one_time_pre_keys = Vec::new();
        if with_one_time_pre_key {
            one_time_pre_keys.push(json!({
                "preKeyId": self.one_time_pre_key_id.to_string(),
                "dhPublicKeyBase64Url": encode_base64url_v2(
                    self.secrets.one_time_dh.public_key().as_bytes(),
                ),
                "mlKemPublicKeyBase64Url": encode_base64url_v2(
                    self.secrets.one_time_kem.encapsulation_key().to_bytes().as_slice(),
                ),
            }));
        }
        let mut bundle = json!({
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
                self.secrets.identity_dh.public_key().as_bytes(),
            ),
            "signingEd25519PublicKeyBase64Url": self.device_key.ed_public_b64(),
            "signingMlDsa65PublicKeyBase64Url": self.device_key.ml_public_b64(),
            "signedPreKeyId": self.signed_pre_key_id.to_string(),
            "signedPreKeyDhPublicKeyBase64Url": encode_base64url_v2(
                self.secrets.signed_pre_key_dh.public_key().as_bytes(),
            ),
            "signedPreKeyMlKemPublicKeyBase64Url": encode_base64url_v2(
                self.secrets.signed_pre_key_kem.encapsulation_key().to_bytes().as_slice(),
            ),
            "oneTimePreKeys": one_time_pre_keys,
            "accountIdentity": {
                "ed25519PublicKeyBase64Url": self.identity_key.ed_public_b64(),
                "mlDsa65PublicKeyBase64Url": self.identity_key.ml_public_b64(),
            },
            "previewKey": Value::Null,
        });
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
        let (ed25519, ml_dsa) = self.device_key.sign(&device_preimage);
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
        let (ed25519, ml_dsa) = self.identity_key.sign(&account_preimage);
        bundle["accountIdentity"]["signature"] = json!({
            "ed25519Base64Url": ed25519,
            "mlDsa65Base64Url": ml_dsa,
        });
        bundle
    }

    fn active(&self, with_one_time_pre_key: bool) -> ActiveDeviceBundleV2 {
        ActiveDeviceBundleV2::verify(&self.bundle(with_one_time_pre_key))
            .expect("active device bundle")
    }
}

fn outbound_input<'a>(
    owner_user_uuid: &'a str,
    recipient: &'a ActiveDeviceBundleV2,
    recipient_one_time_pre_key_id: Option<&'a str>,
    initiator_identity_dh_secret_key: &'a X25519SecretKey,
) -> FscpV2OutboundSessionInputV2<'a> {
    FscpV2OutboundSessionInputV2 {
        owner_user_uuid,
        sender_user_uuid: initiator_user(),
        sender_device_uuid: initiator_device(),
        sender_key_epoch_id: initiator_epoch(),
        recipient,
        recipient_one_time_pre_key_id,
        initiator_identity_dh_secret_key,
    }
}

/// One established initiator handshake plus everything the responder needs to
/// answer it, so the test bodies stay short.
struct Greeting {
    fixture: Fixture,
    active: ActiveDeviceBundleV2,
    initiator_identity: X25519SecretKey,
    established: FscpV2EstablishedOutboundSessionV2,
    header: RatchetHeader,
    message_key: MessageKey,
    ciphertext: MlKem768Ciphertext,
    device_key_id: String,
    signed_pre_key_id: String,
    one_time_pre_key_id: String,
    initiator_store: MemoryStore,
    with_one_time_pre_key: bool,
}

impl Greeting {
    fn new(with_one_time_pre_key: bool) -> Self {
        let fixture = Fixture::new();
        let active = fixture.active(with_one_time_pre_key);
        let one_time_pre_key_id = fixture.one_time_pre_key_id.to_string();
        let initiator_identity = X25519SecretKey::from_bytes([INITIATOR_IDENTITY_SEED; 32]);
        let mut initiator_store = MemoryStore::default();
        let selected = with_one_time_pre_key.then_some(one_time_pre_key_id.as_str());
        let established = block_on(establish_outbound_session_v2(
            &mut initiator_store,
            &mut SequentialRng::new(0x40),
            &outbound_input(OWNER_INITIATOR, &active, selected, &initiator_identity),
        ))
        .expect("outbound session");

        let record = initiator_store.record(OWNER_INITIATOR, &established.session_id);
        let mut session = record.into_session().expect("initiator session restores");
        let (header, message_key) = session
            .next_sending_message_key(&mut SequentialRng::new(0x50))
            .expect("first ratchet header");
        let ciphertext = MlKem768Ciphertext::from_bytes(&established.handshake.ml_kem_ciphertext)
            .expect("ml-kem ciphertext");
        let device_key_id = active.device_key_id().to_string();
        let signed_pre_key_id = active.signed_pre_key_id().to_owned();
        Self {
            fixture,
            active,
            initiator_identity,
            established,
            header,
            message_key,
            ciphertext,
            device_key_id,
            signed_pre_key_id,
            one_time_pre_key_id,
            initiator_store,
            with_one_time_pre_key,
        }
    }

    fn inbound<'a>(&'a self, owner_user_uuid: &'a str) -> FscpV2InboundSessionInputV2<'a> {
        self.inbound_with(
            owner_user_uuid,
            &self.device_key_id,
            &self.signed_pre_key_id,
        )
    }

    fn inbound_with<'a>(
        &'a self,
        owner_user_uuid: &'a str,
        handshake_recipient_device_key_id: &'a str,
        handshake_signed_pre_key_id: &'a str,
    ) -> FscpV2InboundSessionInputV2<'a> {
        FscpV2InboundSessionInputV2 {
            owner_user_uuid,
            recipient_user_uuid: responder_user(),
            recipient_device_uuid: responder_device(),
            recipient_key_epoch_id: responder_epoch(),
            recipient_device_key_id: self.active.device_key_id(),
            signed_pre_key_id: &self.signed_pre_key_id,
            one_time_pre_key: self.with_one_time_pre_key.then(|| ResponderOneTimePreKey {
                pre_key_id: &self.one_time_pre_key_id,
                dh_secret_key: &self.fixture.secrets.one_time_dh,
                ml_kem_secret_key: &self.fixture.secrets.one_time_kem,
            }),
            identity_dh_secret_key: &self.fixture.secrets.identity_dh,
            signed_pre_key_dh_secret_key: &self.fixture.secrets.signed_pre_key_dh,
            signed_pre_key_ml_kem_secret_key: &self.fixture.secrets.signed_pre_key_kem,
            sender_user_uuid: initiator_user(),
            sender_device_uuid: initiator_device(),
            sender_key_epoch_id: initiator_epoch(),
            sender_identity_dh_public_key: self.initiator_identity.public_key(),
            initiator_ephemeral_public_key: self.established.handshake.ephemeral_public_key,
            handshake_recipient_device_key_id,
            handshake_signed_pre_key_id,
            handshake_one_time_pre_key_id: self
                .with_one_time_pre_key
                .then_some(self.one_time_pre_key_id.as_str()),
            initiator_ratchet_dh_public_key: self.header.dh_public,
            received_session_id: &self.established.session_id,
            ml_kem_ciphertext: &self.ciphertext,
        }
    }
}

// ---------------------------------------------------------------------------
// Outbound establishment
// ---------------------------------------------------------------------------

#[test]
fn outbound_establishment_returns_the_handshake_and_persists_the_initiator_session() {
    let greeting = Greeting::new(true);

    let handshake = &greeting.established.handshake;
    assert!(!greeting.established.session_id.is_empty());
    assert_eq!(
        handshake.recipient_device_key_id,
        greeting.active.device_key_id()
    );
    assert_eq!(
        handshake.recipient_signed_pre_key_id,
        Uuid::parse_str(greeting.active.signed_pre_key_id()).expect("signed pre-key uuid")
    );
    assert_eq!(
        handshake.recipient_one_time_pre_key_id,
        Some(greeting.fixture.one_time_pre_key_id)
    );
    assert_eq!(
        handshake.ml_kem_ciphertext.len(),
        ML_KEM_768_CIPHERTEXT_BYTES
    );

    let record = greeting
        .initiator_store
        .record(OWNER_INITIATOR, &greeting.established.session_id);
    assert_eq!(record.own_device_uuid, initiator_device());
    assert_eq!(record.session_id, greeting.established.session_id);

    let session = record.into_session().expect("initiator session restores");
    assert_eq!(session.role(), FscpV2SessionRole::Initiator);
    assert_eq!(session.session_id(), greeting.established.session_id);
    assert_eq!(session.status(), FscpV2SessionStatus::Ready);
    assert_eq!(
        session.key_epoch_id_for(FscpV2SessionRole::Initiator),
        initiator_epoch()
    );
    assert_eq!(
        session.key_epoch_id_for(FscpV2SessionRole::Responder),
        responder_epoch()
    );
}

#[test]
fn the_signed_pre_key_fallback_hands_out_no_one_time_pre_key_id() {
    let greeting = Greeting::new(false);

    assert_eq!(
        greeting.established.handshake.recipient_one_time_pre_key_id,
        None
    );
    assert!(!greeting.established.session_id.is_empty());
    assert_eq!(greeting.initiator_store.session_writes.get(), 1);
}

// ---------------------------------------------------------------------------
// Inbound establishment
// ---------------------------------------------------------------------------

fn assert_inbound_matches_the_initiator(greeting: &Greeting) {
    let mut responder_store = MemoryStore::default();
    let answered = block_on(establish_inbound_session_v2(
        &mut responder_store,
        &greeting.inbound(OWNER_RESPONDER),
    ))
    .expect("inbound session");

    assert_eq!(answered.session_id, greeting.established.session_id);
    let record = responder_store.record(OWNER_RESPONDER, &answered.session_id);
    assert_eq!(record.own_device_uuid, responder_device());

    let mut session = record.into_session().expect("responder session restores");
    assert_eq!(session.role(), FscpV2SessionRole::Responder);
    assert_eq!(session.session_id(), answered.session_id);
    assert_eq!(
        session.key_epoch_id_for(FscpV2SessionRole::Responder),
        responder_epoch()
    );

    // The responder must land on the initiator's sending chain: the first
    // header of the initiator resolves to the very message key it produced.
    let received = session
        .receive_message_key(&greeting.header, &mut SequentialRng::new(0x60))
        .expect("first message key");
    assert_eq!(received.as_bytes(), greeting.message_key.as_bytes());
    assert_eq!(responder_store.session_writes.get(), 1);
}

#[test]
fn inbound_establishment_derives_the_same_session_with_a_one_time_pre_key() {
    let greeting = Greeting::new(true);

    assert!(
        greeting
            .established
            .handshake
            .recipient_one_time_pre_key_id
            .is_some()
    );
    assert_inbound_matches_the_initiator(&greeting);
}

#[test]
fn inbound_establishment_derives_the_same_session_with_the_signed_pre_key_fallback() {
    let greeting = Greeting::new(false);

    assert_eq!(
        greeting.established.handshake.recipient_one_time_pre_key_id,
        None
    );
    assert_inbound_matches_the_initiator(&greeting);
}

// ---------------------------------------------------------------------------
// Refusals
// ---------------------------------------------------------------------------

#[test]
fn a_repeated_outbound_establishment_is_refused_and_leaves_the_record_untouched() {
    let fixture = Fixture::new();
    let active = fixture.active(true);
    let initiator_identity = X25519SecretKey::from_bytes([INITIATOR_IDENTITY_SEED; 32]);
    let one_time_pre_key_id = fixture.one_time_pre_key_id.to_string();
    let input = outbound_input(
        OWNER_INITIATOR,
        &active,
        Some(&one_time_pre_key_id),
        &initiator_identity,
    );
    let mut store = MemoryStore::default();

    let first = block_on(establish_outbound_session_v2(
        &mut store,
        &mut SequentialRng::new(0x40),
        &input,
    ))
    .expect("first establishment");
    let before = store.record(OWNER_INITIATOR, &first.session_id);

    // The same inputs and the same RNG stream repeat the transcript, hence the
    // sessionId; the live ratchet must not be reset.
    let error = block_on(establish_outbound_session_v2(
        &mut store,
        &mut SequentialRng::new(0x40),
        &input,
    ))
    .expect_err("second establishment");
    match error {
        FscpV2SessionError::SessionAlreadyExists { session_id } => {
            assert_eq!(session_id, first.session_id);
        }
        other => panic!("unexpected establishment error: {other:?}"),
    }

    assert_eq!(before, store.record(OWNER_INITIATOR, &first.session_id));
    assert_eq!(store.session_writes.get(), 1);
}

#[test]
fn a_redelivered_first_message_is_refused_and_leaves_the_responder_record_untouched() {
    let greeting = Greeting::new(true);
    let mut store = MemoryStore::default();

    let first = block_on(establish_inbound_session_v2(
        &mut store,
        &greeting.inbound(OWNER_RESPONDER),
    ))
    .expect("first inbound establishment");
    let before = store.record(OWNER_RESPONDER, &first.session_id);

    let error = block_on(establish_inbound_session_v2(
        &mut store,
        &greeting.inbound(OWNER_RESPONDER),
    ))
    .expect_err("second inbound establishment");
    match error {
        FscpV2SessionError::SessionAlreadyExists { session_id } => {
            assert_eq!(session_id, first.session_id);
        }
        other => panic!("unexpected establishment error: {other:?}"),
    }

    assert_eq!(before, store.record(OWNER_RESPONDER, &first.session_id));
    assert_eq!(store.session_writes.get(), 1);
}

#[test]
fn an_empty_owner_is_refused_before_any_store_access() {
    let greeting = Greeting::new(true);

    let mut initiator_store = MemoryStore::default();
    let error = block_on(establish_outbound_session_v2(
        &mut initiator_store,
        &mut SequentialRng::new(0x40),
        &outbound_input("   ", &greeting.active, None, &greeting.initiator_identity),
    ))
    .expect_err("empty owner");
    assert!(matches!(error, FscpV2SessionError::EmptyOwner));
    assert_eq!(initiator_store.session_reads.get(), 0);
    assert_eq!(initiator_store.session_writes.get(), 0);

    let mut responder_store = MemoryStore::default();
    let error = block_on(establish_inbound_session_v2(
        &mut responder_store,
        &greeting.inbound(""),
    ))
    .expect_err("empty owner");
    assert!(matches!(error, FscpV2SessionError::EmptyOwner));
    assert_eq!(responder_store.session_reads.get(), 0);
    assert_eq!(responder_store.session_writes.get(), 0);
}

fn inbound_refusal(
    greeting: &Greeting,
    handshake_recipient_device_key_id: &str,
    handshake_signed_pre_key_id: &str,
) -> (FscpV2SessionError<StoreError>, MemoryStore) {
    let mut store = MemoryStore::default();
    let error = block_on(establish_inbound_session_v2(
        &mut store,
        &greeting.inbound_with(
            OWNER_RESPONDER,
            handshake_recipient_device_key_id,
            handshake_signed_pre_key_id,
        ),
    ))
    .expect_err("handshake mismatch");
    (error, store)
}

#[test]
fn a_handshake_for_another_device_key_is_refused_without_writing() {
    let greeting = Greeting::new(true);
    let wrong_device_key_id = uuid(0x55).to_string();

    let (error, store) =
        inbound_refusal(&greeting, &wrong_device_key_id, &greeting.signed_pre_key_id);

    assert!(matches!(
        error,
        FscpV2SessionError::Pqxdh(PqxdhError::RecipientDeviceKeyMismatch)
    ));
    assert_eq!(store.session_reads.get(), 0);
    assert!(store.sessions.is_empty());
}

#[test]
fn a_handshake_for_another_signed_pre_key_is_refused_without_writing() {
    let greeting = Greeting::new(true);
    let wrong_signed_pre_key_id = uuid(0x56).to_string();

    let (error, store) =
        inbound_refusal(&greeting, &greeting.device_key_id, &wrong_signed_pre_key_id);

    assert!(matches!(
        error,
        FscpV2SessionError::Pqxdh(PqxdhError::SignedPreKeyMismatch)
    ));
    assert_eq!(store.session_reads.get(), 0);
    assert!(store.sessions.is_empty());
}

#[test]
fn a_foreign_owner_cannot_see_the_established_session() {
    let greeting = Greeting::new(true);
    let mut store = MemoryStore::default();

    // The caller's owner id reaches the store only after `normalize_owner`
    // (trim + lowercase).
    let raw_owner = format!(" {} ", OWNER_RESPONDER.to_uppercase());
    let answered = block_on(establish_inbound_session_v2(
        &mut store,
        &greeting.inbound(&raw_owner),
    ))
    .expect("inbound session");

    assert!(store.find(OWNER_RESPONDER, &answered.session_id).is_some());
    assert!(store.find(OWNER_INITIATOR, &answered.session_id).is_none());
}
