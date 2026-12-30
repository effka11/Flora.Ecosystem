#![cfg(feature = "fcs2")]
//! Checked receive on the web FCS-2 facade (`src/web/fscp_v2_facade.rs`).
//!
//! Two owner-bound [`WebFscpV2Store`]s with imported deterministic material run real PQXDH
//! sessions and DMs through [`WebFscpV2Store::receive_dm_checked`]: the D54 identity verdict, the
//! anchor recorded on a first contact, the rebind refusal (code 11) and the closed checked-outcome
//! JSON are produced and checked by the kernel. The requests travel through the same closed
//! camelCase JSON the wasm boundary parses.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    AccountIdentityPublicV2, FscpV2ReplayStore, FscpV2SessionStore, IdentityBindingVerdictV2,
    MessageReplayKeyV2, SecureRandom, decode_base64url_strict_v2, encode_base64url_v2,
};
use flora_client_fscp::v2_material::{FscpV2DeviceMaterialPartsV2, FscpV2OneTimePreKeyPartsV2};
use flora_client_state::{
    Aead, AeadAdapter, ClientStateEnvelope, EnvelopeHeader, StateError, accept_write,
};
use flora_client_web::web::{
    FSCP_V2_DEK_ID, FSCP_V2_KIND, SealedV2Platform, V2StateSealer, V2StateVault,
    WebFscpV2FacadeError, WebFscpV2FacadeErrorCode, WebFscpV2Store, WebFscpV2StoreError,
    WebV2CheckedReceiveOutcome, WebV2ReceiveOutcomeKind, WebV2ReceiveRequest, WebV2SendRequest,
    WebV2SenderDeviceStatus,
};
use fscp_crypto::CryptoError;
use serde_json::{Value, json};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Deterministic executor and entropy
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

/// A host-side [`SecureRandom`] for the `_with_rng` entries; deterministic per call site.
struct CountingRandom {
    state: u64,
}

impl CountingRandom {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }
}

impl SecureRandom for CountingRandom {
    fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), CryptoError> {
        for byte in dst {
            self.state = self
                .state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            *byte = (self.state >> 33) as u8;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Durable platform (mirrors `tests/fscp_v2_persist.rs`)
// ---------------------------------------------------------------------------

const PROFILE: &str = "fscp.v2.web.checked_receive.v1";
const SEAL_KEY: [u8; 32] = [0x5c; 32];

#[derive(Debug)]
struct TestAeadError;

impl std::fmt::Display for TestAeadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("test aead authentication failed")
    }
}

impl std::error::Error for TestAeadError {}

/// XOR with a 32-byte key plus an 8-byte FNV-style tag over `aad || nonce || plaintext`.
struct XorAead;

fn tag(aad: &[u8], nonce: &[u8], body: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in aad.iter().chain(nonce).chain(body) {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

impl AeadAdapter for XorAead {
    type Key = [u8; 32];
    type Error = TestAeadError;

    async fn seal(
        &self,
        key: &Self::Key,
        nonce: &[u8],
        aad: &[u8],
        plaintext: &[u8],
    ) -> Result<Vec<u8>, Self::Error> {
        let mut out: Vec<u8> = plaintext
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ key[index % key.len()])
            .collect();
        out.extend_from_slice(&tag(aad, nonce, plaintext).to_be_bytes());
        Ok(out)
    }

    async fn open(
        &self,
        key: &Self::Key,
        nonce: &[u8],
        aad: &[u8],
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, Self::Error> {
        let (body, tag_bytes) =
            ciphertext.split_at(ciphertext.len().checked_sub(8).ok_or(TestAeadError)?);
        let plaintext: Vec<u8> = body
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ key[index % key.len()])
            .collect();
        if tag(aad, nonce, &plaintext).to_be_bytes() != tag_bytes {
            return Err(TestAeadError);
        }
        Ok(plaintext)
    }
}

struct TestSealer {
    profile_id: String,
    key: [u8; 32],
    nonce: Cell<u64>,
}

impl TestSealer {
    fn new(profile_id: &str, key: [u8; 32]) -> Self {
        Self {
            profile_id: profile_id.to_owned(),
            key,
            nonce: Cell::new(0),
        }
    }
}

impl V2StateSealer for TestSealer {
    async fn seal(
        &self,
        revision: u64,
        account_id: &str,
        plaintext: &[u8],
    ) -> Result<ClientStateEnvelope, WebFscpV2StoreError> {
        let counter = self.nonce.get();
        self.nonce.set(counter.wrapping_add(1));
        let mut nonce = [0_u8; 12];
        nonce[..8].copy_from_slice(&counter.to_be_bytes());
        let header = EnvelopeHeader {
            kind: FSCP_V2_KIND,
            revision,
            key_id: FSCP_V2_DEK_ID,
            aead: Aead::Aes256Gcm,
            nonce: &nonce,
            account_id,
            profile_id: &self.profile_id,
        };
        flora_client_state::seal(&XorAead, &self.key, &header, plaintext)
            .await
            .map_err(|error| WebFscpV2StoreError::Persistence(Box::new(error)))
    }

    async fn open(
        &self,
        envelope: &ClientStateEnvelope,
        account_id: &str,
    ) -> Result<Vec<u8>, WebFscpV2StoreError> {
        flora_client_state::open(
            &XorAead,
            &self.key,
            FSCP_V2_KIND,
            envelope,
            account_id,
            &self.profile_id,
        )
        .await
        .map_err(|error| match error {
            StateError::Envelope(inner) => WebFscpV2StoreError::Envelope(inner),
            StateError::Adapter(_) => WebFscpV2StoreError::Unreadable,
        })
    }
}

#[derive(Clone, Default)]
struct MemoryVault {
    slot: Rc<RefCell<Option<ClientStateEnvelope>>>,
}

impl MemoryVault {
    fn stored(&self) -> Option<ClientStateEnvelope> {
        self.slot.borrow().clone()
    }
}

impl V2StateVault for MemoryVault {
    async fn read(&self) -> Result<Option<ClientStateEnvelope>, WebFscpV2StoreError> {
        Ok(self.slot.borrow().clone())
    }

    async fn write(&self, envelope: ClientStateEnvelope) -> Result<(), WebFscpV2StoreError> {
        let stored = self.slot.borrow().clone();
        accept_write(stored.as_ref(), &envelope).map_err(WebFscpV2StoreError::Envelope)?;
        *self.slot.borrow_mut() = Some(envelope);
        Ok(())
    }
}

fn platform(vault: &MemoryVault, key: [u8; 32]) -> SealedV2Platform<TestSealer, MemoryVault> {
    SealedV2Platform::new(TestSealer::new(PROFILE, key), vault.clone())
}

// ---------------------------------------------------------------------------
// Fixtures (mirrors `tests/fscp_v2_facade.rs`)
// ---------------------------------------------------------------------------

const A_USER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const A_DEVICE: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaab";
const A_EPOCH: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaac";
const A_SIGNED_PRE_KEY: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaad";

const B_USER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const B_DEVICE: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbc";
const B_EPOCH: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbd";
const B_SIGNED_PRE_KEY: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbe";
const B_ONE_TIME_PRE_KEY: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbf";

const CREATED_AT: &str = "2026-12-04T09:10:11.012Z";
const RECEIVED_AT: i64 = 1_765_000_000;
const MESSAGE_UUID: &str = "0192f3a4-5b6c-7d8e-9f01-0000000006a0";
const SECOND_MESSAGE_UUID: &str = "0192f3a4-5b6c-7d8e-9f01-0000000006a1";
const DUPLICATE_MESSAGE_UUID: &str = "0192f3a4-5b6c-7d8e-9f01-0000000006a2";
const PLAINTEXT_BODY: &str = "FCS-2 checked receive on the web facade";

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
const B_ONE_TIME_DH_SECRET: &[u8] = &[0x38; 32];
const B_ONE_TIME_ML_KEM_SEED: &[u8] = &[0x39; 64];

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("uuid")
}

/// Frozen `conversationUuid` derivation (`fscp_core::v2::conversation_uuid_dm_v2`); duplicated here
/// because `fscp-core` is not a dependency of this crate.
fn dm_conversation_uuid(user_a: &Uuid, user_b: &Uuid) -> Uuid {
    let first = user_a.to_string();
    let second = user_b.to_string();
    let (low, high) = if first <= second {
        (first, second)
    } else {
        (second, first)
    };
    let namespace = uuid("6ba7b810-9dad-11d1-80b4-00c04fd430c8");
    Uuid::new_v5(&namespace, format!("{low}|{high}|fscp-dm-v1").as_bytes())
}

fn import_a(store: &WebFscpV2Store) {
    store
        .import_device_material(FscpV2DeviceMaterialPartsV2 {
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
        .expect("initiator material");
}

fn import_b(store: &WebFscpV2Store) {
    let one_time_pre_keys = [FscpV2OneTimePreKeyPartsV2 {
        pre_key_id: uuid(B_ONE_TIME_PRE_KEY),
        dh_secret_key: B_ONE_TIME_DH_SECRET,
        ml_kem_seed: B_ONE_TIME_ML_KEM_SEED,
    }];
    store
        .import_device_material(FscpV2DeviceMaterialPartsV2 {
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
        .expect("responder material");
}

fn bundles(store: &WebFscpV2Store) -> Value {
    store
        .device_material()
        .expect("material read")
        .expect("material stored")
        .active_device_bundle()
        .expect("active bundle")
}

fn device_key_id(store: &WebFscpV2Store) -> Uuid {
    store
        .device_material()
        .expect("material read")
        .expect("material stored")
        .device_key_id()
}

struct Endpoints {
    store_a: WebFscpV2Store,
    store_b: WebFscpV2Store,
}

impl Endpoints {
    fn new() -> Self {
        let store_a = WebFscpV2Store::new(A_USER).expect("initiator store");
        let store_b = WebFscpV2Store::new(B_USER).expect("responder store");
        import_a(&store_a);
        import_b(&store_b);
        Self { store_a, store_b }
    }

    /// The responder store is durable over a fresh in-memory vault.
    fn new_durable_b() -> (Self, MemoryVault) {
        let store_a = WebFscpV2Store::new(A_USER).expect("initiator store");
        import_a(&store_a);
        let vault = MemoryVault::default();
        let store_b = block_on(WebFscpV2Store::open_with_platform(
            B_USER,
            platform(&vault, SEAL_KEY),
        ))
        .expect("responder store");
        import_b(&store_b);
        (Self { store_a, store_b }, vault)
    }

    fn a_account_identity(&self) -> AccountIdentityPublicV2 {
        AccountIdentityPublicV2::from_active_bundle(&bundles(&self.store_a))
            .expect("A account identity")
    }

    fn session_is_stored(&self, session_id: &str) -> bool {
        block_on(
            self.store_b
                .get_session(self.store_b.owner_norm(), session_id),
        )
        .expect("session read")
        .is_some()
    }

    fn replay_is_stored(&self, message_uuid: &str) -> bool {
        block_on(self.store_b.get_stored_inbound(&MessageReplayKeyV2 {
            sender_device_uuid: uuid(A_DEVICE),
            message_uuid: uuid(message_uuid),
        }))
        .expect("replay read")
        .is_some()
    }
}

fn sent_plaintext() -> Value {
    json!({
        "type": "blocks",
        "version": 2,
        "blocks": [{"kind": "text", "body": PLAINTEXT_BODY}],
        "clientCreatedAt": CREATED_AT,
        "frankingKeyBase64Url": null,
    })
}

/// Build the closed camelCase send request JSON the wasm boundary receives.
///
/// `handshake` and `sender_device_key_bundle` are `null` for a message on an established session;
/// the kernel requires both together only on the first wire of a session.
fn send_request_json(
    endpoints: &Endpoints,
    session_id: &str,
    handshake: Value,
    sender_device_key_bundle: Value,
    message_uuid: &str,
) -> Value {
    json!({
        "conversationUuid": dm_conversation_uuid(&uuid(A_USER), &uuid(B_USER)).to_string(),
        "keyEpochId": A_EPOCH,
        "messageUuid": message_uuid,
        "messageKeyId": message_uuid,
        "senderUserUuid": A_USER,
        "senderDeviceUuid": A_DEVICE,
        "createdAt": CREATED_AT,
        "plaintext": sent_plaintext(),
        "recipients": [{
            "userUuid": B_USER,
            "deviceUuid": B_DEVICE,
            "recipientDeviceKeyId": device_key_id(&endpoints.store_b).to_string(),
            "sessionId": session_id,
            "handshake": handshake,
        }],
        "senderDeviceKeyBundle": sender_device_key_bundle,
        "frankTagBase64Url": null,
        "senderDevices": [{
            "userUuid": A_USER,
            "deviceUuid": A_DEVICE,
            "deviceKeyId": device_key_id(&endpoints.store_a).to_string(),
        }],
        "receiverDevices": [{
            "userUuid": B_USER,
            "deviceUuid": B_DEVICE,
            "deviceKeyId": device_key_id(&endpoints.store_b).to_string(),
        }],
        "senderOtherEpochDevices": [],
    })
}

/// Establish an outbound session A→B and send its first wire; returns `(sessionId, wire)`.
fn new_session_wire(
    endpoints: &Endpoints,
    message_uuid: &str,
    one_time_pre_key: Option<&str>,
    seed: u64,
) -> (String, String) {
    let bundle = bundles(&endpoints.store_b);
    let mut session_rng = CountingRandom::new(seed);
    let established = block_on(endpoints.store_a.establish_outbound_session_with_rng(
        &mut session_rng,
        &bundle,
        one_time_pre_key,
    ))
    .expect("outbound establishment");
    let session_id = established["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_owned();
    let request_json = send_request_json(
        endpoints,
        &session_id,
        established["handshake"].clone(),
        bundles(&endpoints.store_a),
        message_uuid,
    );
    let request = WebV2SendRequest::from_json(&request_json).expect("send request");
    let mut send_rng = CountingRandom::new(seed ^ 0x5eed);
    let wire = block_on(endpoints.store_a.send_dm_with_rng(&mut send_rng, request)).expect("send");
    assert!(wire.starts_with("fscp2:"), "{wire}");
    (session_id, wire)
}

fn receive_request(wire: &str) -> WebV2ReceiveRequest {
    WebV2ReceiveRequest {
        wire: wire.to_owned(),
        sender_user_uuid: uuid(A_USER),
        sender_device_uuid: uuid(A_DEVICE),
        sender_device_status: WebV2SenderDeviceStatus::Active,
        sender_epoch_current: true,
        sender_bundle_revision_retained: true,
        received_at_unix_seconds: RECEIVED_AT,
    }
}

fn checked_receive(
    endpoints: &Endpoints,
    wire: &str,
    seed: u64,
) -> Result<WebV2CheckedReceiveOutcome, WebFscpV2FacadeError> {
    let mut rng = CountingRandom::new(seed);
    block_on(
        endpoints
            .store_b
            .receive_dm_checked_with_rng(&mut rng, receive_request(wire)),
    )
}

fn opened_plaintext(outcome: &WebV2CheckedReceiveOutcome) -> Value {
    let json = outcome
        .outcome
        .plaintext_json
        .as_deref()
        .expect("plaintext for opened/stored");
    serde_json::from_str(json).expect("plaintext JSON")
}

/// Rewrite the signed `messageUuid` of an accepted wire without re-signing it.
///
/// The replay gate runs before signature verification (D37), so the rewritten wire reaches the
/// position-only duplicate verdict and is dropped before any unwrap.
fn rewrite_message_uuid(wire: &str, message_uuid: &str) -> String {
    let payload = wire.strip_prefix("fscp2:").expect("fscp2 prefix");
    let inner = decode_base64url_strict_v2(payload).expect("inner payload");
    let mut value: Value = serde_json::from_slice(&inner).expect("inner JSON");
    value["messageUuid"] = json!(message_uuid);
    let inner = serde_json::to_vec(&value).expect("inner JSON text");
    format!("fscp2:{}", encode_base64url_v2(&inner))
}

fn assert_closed_checked_json(value: &Value) {
    let object = value.as_object().expect("checked outcome object");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "identity",
            "keyChangeWarning",
            "outcome",
            "plaintextJson",
            "resetSafetyNumber",
            "resetVerifiedState",
        ]
    );
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn a_first_contact_checked_receive_reports_first_contact_and_records_the_anchor() {
    let endpoints = Endpoints::new();
    let (_session_id, wire) = new_session_wire(
        &endpoints,
        MESSAGE_UUID,
        Some(B_ONE_TIME_PRE_KEY),
        0x5eed_a001,
    );

    let outcome = checked_receive(&endpoints, &wire, 0x5eed_b002).expect("first contact");
    assert_eq!(outcome.outcome.outcome, WebV2ReceiveOutcomeKind::Opened);
    assert_eq!(
        outcome.identity,
        Some(IdentityBindingVerdictV2::FirstContact)
    );
    assert!(outcome.action.key_change_warning);
    assert!(!outcome.action.reject);
    assert!(!outcome.action.reset_verified_state);
    assert!(!outcome.action.reset_safety_number);
    assert_eq!(opened_plaintext(&outcome), sent_plaintext());

    let expected = endpoints.a_account_identity();
    assert_eq!(
        endpoints
            .store_b
            .cached_sender_identity(uuid(A_USER), uuid(A_EPOCH)),
        Some(expected)
    );
}

#[test]
fn a_second_handshake_from_the_same_epoch_is_bound_without_a_warning() {
    let endpoints = Endpoints::new();
    let (_first_session, first_wire) = new_session_wire(
        &endpoints,
        MESSAGE_UUID,
        Some(B_ONE_TIME_PRE_KEY),
        0x5eed_c001,
    );
    let first = checked_receive(&endpoints, &first_wire, 0x5eed_c002).expect("first contact");
    assert_eq!(first.identity, Some(IdentityBindingVerdictV2::FirstContact));
    let anchor = endpoints.a_account_identity();
    assert_eq!(
        endpoints
            .store_b
            .cached_sender_identity(uuid(A_USER), uuid(A_EPOCH)),
        Some(anchor.clone())
    );

    // A new session to the same epoch; the signed-pre-key fallback avoids the consumed OPK.
    let (_second_session, second_wire) =
        new_session_wire(&endpoints, SECOND_MESSAGE_UUID, None, 0x5eed_c003);
    let second = checked_receive(&endpoints, &second_wire, 0x5eed_c004).expect("second session");
    assert_eq!(second.outcome.outcome, WebV2ReceiveOutcomeKind::Opened);
    assert_eq!(second.identity, Some(IdentityBindingVerdictV2::Bound));
    assert!(!second.action.key_change_warning);
    assert!(!second.action.reset_verified_state);
    assert!(!second.action.reset_safety_number);
    assert_eq!(opened_plaintext(&second), sent_plaintext());
    let value = second.to_json();
    assert_eq!(value["identity"], "bound");
    assert_eq!(value["keyChangeWarning"], false);
    assert_eq!(
        endpoints
            .store_b
            .cached_sender_identity(uuid(A_USER), uuid(A_EPOCH)),
        Some(anchor)
    );
}

#[test]
fn a_pinned_sender_mismatch_is_refused_before_any_replay_lookup_or_write() {
    let endpoints = Endpoints::new();
    let (_session_id, wire) = new_session_wire(
        &endpoints,
        MESSAGE_UUID,
        Some(B_ONE_TIME_PRE_KEY),
        0x5eed_d001,
    );

    for (sender_user, sender_device) in [(B_USER, A_DEVICE), (A_USER, B_DEVICE)] {
        let mut request = receive_request(&wire);
        request.sender_user_uuid = uuid(sender_user);
        request.sender_device_uuid = uuid(sender_device);
        let mut rng = CountingRandom::new(0x5eed_d002);
        let error = block_on(
            endpoints
                .store_b
                .receive_dm_checked_with_rng(&mut rng, request),
        )
        .expect_err("a wire naming another sender is refused");
        assert!(
            matches!(error, WebFscpV2FacadeError::SenderMismatch),
            "got {error:?}"
        );
        assert_eq!(error.code(), WebFscpV2FacadeErrorCode::SenderMismatch);
        assert_eq!(error.code() as u32, 16);
    }
    assert_eq!(
        endpoints
            .store_b
            .cached_sender_identity(uuid(A_USER), uuid(A_EPOCH)),
        None,
        "a refused pin mismatch records no identity anchor"
    );

    let outcome = checked_receive(&endpoints, &wire, 0x5eed_d003).expect("matching pins");
    assert_eq!(outcome.outcome.outcome, WebV2ReceiveOutcomeKind::Opened);
    assert_eq!(
        outcome.identity,
        Some(IdentityBindingVerdictV2::FirstContact)
    );

    // The accepted wire is an exact replay for the matching pins and a mismatch for any other.
    let mut wrong_replay = receive_request(&wire);
    wrong_replay.sender_user_uuid = uuid(B_USER);
    let mut rng = CountingRandom::new(0x5eed_d004);
    let error = block_on(
        endpoints
            .store_b
            .receive_dm_checked_with_rng(&mut rng, wrong_replay),
    )
    .expect_err("a replay with mismatching pins is refused");
    assert!(
        matches!(error, WebFscpV2FacadeError::SenderMismatch),
        "got {error:?}"
    );
    let replay = checked_receive(&endpoints, &wire, 0x5eed_d005).expect("matching replay");
    assert_eq!(replay.outcome.outcome, WebV2ReceiveOutcomeKind::Stored);
    assert_eq!(opened_plaintext(&replay), sent_plaintext());
}

#[test]
fn a_foreign_anchor_refuses_the_fresh_wire_as_an_identity_rebind() {
    let endpoints = Endpoints::new();
    let (session_id, wire) = new_session_wire(
        &endpoints,
        MESSAGE_UUID,
        Some(B_ONE_TIME_PRE_KEY),
        0x5eed_d001,
    );
    let foreign = AccountIdentityPublicV2::from_public_keys([0x6b; 32], vec![0x6c; 1952])
        .expect("foreign account identity");
    endpoints
        .store_b
        .record_sender_identity(uuid(A_USER), uuid(A_EPOCH), foreign);

    let error =
        checked_receive(&endpoints, &wire, 0x5eed_d002).expect_err("rebind must be refused");
    assert!(matches!(
        error,
        WebFscpV2FacadeError::SenderIdentityRebind(_)
    ));
    assert_eq!(error.code(), WebFscpV2FacadeErrorCode::SenderIdentityRebind);
    assert_eq!(error.code() as u32, 11);

    // The refusal ran before the session load and before any replay write.
    assert!(!endpoints.session_is_stored(&session_id));
    assert!(!endpoints.replay_is_stored(MESSAGE_UUID));

    // Positive control: without the foreign anchor the very same wire opens.
    endpoints.store_b.clear_sender_identities();
    let opened = checked_receive(&endpoints, &wire, 0x5eed_d003).expect("positive control");
    assert_eq!(opened.outcome.outcome, WebV2ReceiveOutcomeKind::Opened);
    assert_eq!(
        opened.identity,
        Some(IdentityBindingVerdictV2::FirstContact)
    );
    assert_eq!(opened_plaintext(&opened), sent_plaintext());
}

#[test]
fn an_exact_replay_reports_stored_without_a_verdict() {
    let endpoints = Endpoints::new();
    let (_session_id, wire) = new_session_wire(
        &endpoints,
        MESSAGE_UUID,
        Some(B_ONE_TIME_PRE_KEY),
        0x5eed_e001,
    );
    let first = checked_receive(&endpoints, &wire, 0x5eed_e002).expect("first receive");
    assert_eq!(first.outcome.outcome, WebV2ReceiveOutcomeKind::Opened);

    let replay = checked_receive(&endpoints, &wire, 0x5eed_e003).expect("replay");
    assert_eq!(replay.outcome.outcome, WebV2ReceiveOutcomeKind::Stored);
    assert_eq!(replay.identity, None);
    assert!(!replay.action.reject);
    assert!(!replay.action.key_change_warning);
    assert!(!replay.action.reset_verified_state);
    assert!(!replay.action.reset_safety_number);
    assert_eq!(opened_plaintext(&replay), sent_plaintext());
    assert_eq!(replay.to_json()["identity"], Value::Null);
}

#[test]
fn a_second_message_without_a_handshake_opens_without_a_verdict() {
    let endpoints = Endpoints::new();
    let (session_id, first_wire) = new_session_wire(
        &endpoints,
        MESSAGE_UUID,
        Some(B_ONE_TIME_PRE_KEY),
        0x5eed_f001,
    );
    let first = checked_receive(&endpoints, &first_wire, 0x5eed_f002).expect("first contact");
    assert_eq!(first.outcome.outcome, WebV2ReceiveOutcomeKind::Opened);

    // The session exists on both sides; the next wire carries neither a handshake nor a bundle.
    let request_json = send_request_json(
        &endpoints,
        &session_id,
        Value::Null,
        Value::Null,
        SECOND_MESSAGE_UUID,
    );
    let request = WebV2SendRequest::from_json(&request_json).expect("second send request");
    let mut send_rng = CountingRandom::new(0x5eed_f003);
    let second_wire =
        block_on(endpoints.store_a.send_dm_with_rng(&mut send_rng, request)).expect("second send");

    let second = checked_receive(&endpoints, &second_wire, 0x5eed_f004).expect("second receive");
    assert_eq!(second.outcome.outcome, WebV2ReceiveOutcomeKind::Opened);
    assert_eq!(second.identity, None);
    assert!(!second.action.key_change_warning);
    assert!(!second.action.reset_verified_state);
    assert!(!second.action.reset_safety_number);
    assert_eq!(opened_plaintext(&second), sent_plaintext());
}

#[test]
fn a_persisted_anchor_binds_a_fresh_wire_after_reopen() {
    let (mut endpoints, vault) = Endpoints::new_durable_b();
    let (_first_session, first_wire) = new_session_wire(
        &endpoints,
        MESSAGE_UUID,
        Some(B_ONE_TIME_PRE_KEY),
        0x5eed_8101,
    );
    let first = checked_receive(&endpoints, &first_wire, 0x5eed_8102).expect("first contact");
    assert_eq!(first.outcome.outcome, WebV2ReceiveOutcomeKind::Opened);
    assert_eq!(first.identity, Some(IdentityBindingVerdictV2::FirstContact));
    let anchor = endpoints.a_account_identity();
    assert_eq!(
        endpoints
            .store_b
            .cached_sender_identity(uuid(A_USER), uuid(A_EPOCH)),
        Some(anchor.clone())
    );

    block_on(endpoints.store_b.persist()).expect("persist the anchor");
    assert!(
        vault.stored().is_some(),
        "persist writes the sealed envelope with the anchor"
    );
    let reopened = block_on(WebFscpV2Store::open_with_platform(
        B_USER,
        platform(&vault, SEAL_KEY),
    ))
    .expect("reopen the same owner");
    drop(std::mem::replace(&mut endpoints.store_b, reopened));
    assert_eq!(
        endpoints
            .store_b
            .cached_sender_identity(uuid(A_USER), uuid(A_EPOCH)),
        Some(anchor),
        "the sealed store restores the anchor on reopen"
    );

    // A fresh session to the same epoch: the restored anchor turns the verdict into `Bound`.
    let (_second_session, second_wire) =
        new_session_wire(&endpoints, SECOND_MESSAGE_UUID, None, 0x5eed_8103);
    let second = checked_receive(&endpoints, &second_wire, 0x5eed_8104).expect("bound receive");
    assert_eq!(second.outcome.outcome, WebV2ReceiveOutcomeKind::Opened);
    assert_eq!(second.identity, Some(IdentityBindingVerdictV2::Bound));
    assert!(!second.action.key_change_warning);
    assert!(!second.action.reset_verified_state);
    assert!(!second.action.reset_safety_number);
    assert_eq!(opened_plaintext(&second), sent_plaintext());
}

#[test]
fn the_checked_outcome_json_is_the_closed_camel_case_object() {
    let endpoints = Endpoints::new();
    let (_session_id, wire) = new_session_wire(
        &endpoints,
        MESSAGE_UUID,
        Some(B_ONE_TIME_PRE_KEY),
        0x5eed_7001,
    );
    let opened = checked_receive(&endpoints, &wire, 0x5eed_7002).expect("first receive");

    let value = opened.to_json();
    assert_closed_checked_json(&value);
    assert_eq!(value["outcome"], "opened");
    assert!(value["plaintextJson"].is_string());
    assert_eq!(value["identity"], "firstContact");
    assert_eq!(value["keyChangeWarning"], true);
    assert_eq!(value["resetVerifiedState"], false);
    assert_eq!(value["resetSafetyNumber"], false);

    let debug = format!("{opened:?}");
    assert!(debug.contains("<redacted>"), "{debug}");
    assert!(!debug.contains(PLAINTEXT_BODY), "{debug}");

    let replay = checked_receive(&endpoints, &wire, 0x5eed_7003).expect("replay");
    let value = replay.to_json();
    assert_closed_checked_json(&value);
    assert_eq!(value["outcome"], "stored");
    assert!(value["plaintextJson"].is_string());
    assert_eq!(value["identity"], Value::Null);
    assert_eq!(value["keyChangeWarning"], false);
    assert_eq!(value["resetVerifiedState"], false);
    assert_eq!(value["resetSafetyNumber"], false);

    // Same ratchet position under another messageUuid: the gate drops it before verification.
    let duplicate = rewrite_message_uuid(&wire, DUPLICATE_MESSAGE_UUID);
    let dropped = checked_receive(&endpoints, &duplicate, 0x5eed_7004).expect("dropped");
    assert_eq!(dropped.outcome.outcome, WebV2ReceiveOutcomeKind::Dropped);
    let value = dropped.to_json();
    assert_closed_checked_json(&value);
    assert_eq!(value["outcome"], "dropped");
    assert_eq!(value["plaintextJson"], Value::Null);
    assert_eq!(value["identity"], Value::Null);
    assert_eq!(value["keyChangeWarning"], false);
    assert_eq!(value["resetVerifiedState"], false);
    assert_eq!(value["resetSafetyNumber"], false);
}
