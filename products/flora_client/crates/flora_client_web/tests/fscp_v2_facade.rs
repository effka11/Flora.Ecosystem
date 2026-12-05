#![cfg(feature = "fcs2")]
//! Web FCS-2 directed-session facade (`src/web/fscp_v2_facade.rs`) on the host.
//!
//! Two owner-bound [`WebFscpV2Store`]s with imported deterministic material establish a real
//! PQXDH session, send one real DM, open it, replay it and refuse a foreign epoch — every
//! ciphertext and signature is produced and checked by the kernel. The requests travel through
//! the same closed camelCase JSON the wasm boundary parses.

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    ActiveDeviceBundleV2, FscpV2SendError, OwnEnvelopeRecipientV2, SecureRandom,
    encode_base64url_v2, recipient_entry_for_device_v2, verify_dm_envelope_v2,
};
use flora_client_fscp::v2_material::{FscpV2DeviceMaterialPartsV2, FscpV2OneTimePreKeyPartsV2};
use flora_client_web::web::{
    WebFscpV2FacadeError, WebFscpV2Store, WebV2Handshake, WebV2InboundRequest, WebV2ReceiveOutcome,
    WebV2ReceiveOutcomeKind, WebV2ReceiveRequest, WebV2SendRequest, WebV2SenderDeviceStatus,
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

/// A host-side [`SecureRandom`] for the `_with_rng` entries; deterministic per test process.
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
// Fixtures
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
const PLAINTEXT_BODY: &str = "FCS-2 directed session on the web facade";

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

    fn responder_bundle(&self) -> Value {
        bundles(&self.store_b)
    }

    fn own_responder(&self) -> OwnEnvelopeRecipientV2 {
        OwnEnvelopeRecipientV2 {
            user_uuid: uuid(B_USER),
            device_uuid: uuid(B_DEVICE),
            device_key_id: device_key_id(&self.store_b),
        }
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
fn send_request_json(
    endpoints: &Endpoints,
    session_id: &str,
    handshake: Value,
    key_epoch_id: &str,
    plaintext: &Value,
) -> Value {
    json!({
        "conversationUuid": dm_conversation_uuid(&uuid(A_USER), &uuid(B_USER)).to_string(),
        "keyEpochId": key_epoch_id,
        "messageUuid": MESSAGE_UUID,
        "messageKeyId": MESSAGE_UUID,
        "senderUserUuid": A_USER,
        "senderDeviceUuid": A_DEVICE,
        "createdAt": CREATED_AT,
        "plaintext": plaintext,
        "recipients": [{
            "userUuid": B_USER,
            "deviceUuid": B_DEVICE,
            "recipientDeviceKeyId": device_key_id(&endpoints.store_b).to_string(),
            "sessionId": session_id,
            "handshake": handshake,
        }],
        "senderDeviceKeyBundle": bundles(&endpoints.store_a),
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

/// The handshake and ratchet key as they actually appear on the wire.
struct WireFacts {
    handshake: Value,
    received_session_id: String,
    ratchet_dh_public_key_base64_url: String,
}

fn parse_wire(wire: &str, own: &OwnEnvelopeRecipientV2) -> WireFacts {
    let verified = verify_dm_envelope_v2(wire).expect("verified envelope");
    let recipient =
        recipient_entry_for_device_v2(verified.envelope(), own).expect("recipient entry");
    let handshake = recipient.handshake.as_ref().expect("handshake block");
    WireFacts {
        handshake: json!({
            "recipientDeviceKeyId": handshake.recipient_device_key_id.to_string(),
            "recipientSignedPreKeyId": handshake.recipient_signed_pre_key_id.to_string(),
            "recipientOneTimePreKeyId": handshake
                .recipient_one_time_pre_key_id
                .map(|id| id.to_string()),
            "ephemeralPublicKeyBase64Url": handshake.ephemeral_public_key_base64_url,
            "mlKemCiphertextBase64Url": handshake.kem_ciphertext_base64_url,
        }),
        received_session_id: handshake.session_id_base64_url.clone(),
        ratchet_dh_public_key_base64_url: recipient.ratchet_header.dh_public_base64_url.clone(),
    }
}

fn inbound_request_json(endpoints: &Endpoints, facts: &WireFacts) -> Value {
    let sender_identity = {
        let material = endpoints
            .store_a
            .device_material()
            .expect("material read")
            .expect("material stored");
        encode_base64url_v2(material.identity_dh_public_key().as_bytes())
    };
    json!({
        "senderUserUuid": A_USER,
        "senderDeviceUuid": A_DEVICE,
        "senderKeyEpochId": A_EPOCH,
        "senderIdentityDhPublicKeyBase64Url": sender_identity,
        "handshake": facts.handshake,
        "receivedSessionId": facts.received_session_id,
        "initiatorRatchetDhPublicKeyBase64Url": facts.ratchet_dh_public_key_base64_url,
    })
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

struct Conversation {
    session_id: String,
    wire: String,
    first: WebV2ReceiveOutcome,
    replay: WebV2ReceiveOutcome,
    plaintext: Value,
}

fn run_conversation(one_time_pre_key: Option<&str>) -> Conversation {
    let endpoints = Endpoints::new();
    let bundle = endpoints.responder_bundle();
    let mut rng_a = CountingRandom::new(0x5eed_a001);
    let established = block_on(endpoints.store_a.establish_outbound_session_with_rng(
        &mut rng_a,
        &bundle,
        one_time_pre_key,
    ))
    .expect("outbound establishment");
    let session_id = established["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_owned();
    let handshake = established["handshake"].clone();

    let plaintext = sent_plaintext();
    let request_json = send_request_json(&endpoints, &session_id, handshake, A_EPOCH, &plaintext);
    let request = WebV2SendRequest::from_json(&request_json).expect("send request");
    let mut rng = CountingRandom::new(0x5eed_b002);
    let wire = block_on(endpoints.store_a.send_dm_with_rng(&mut rng, request)).expect("send");
    assert!(wire.starts_with("fscp2:"), "{wire}");

    let own = endpoints.own_responder();
    let facts = parse_wire(&wire, &own);
    let inbound = WebV2InboundRequest::from_json(&inbound_request_json(&endpoints, &facts))
        .expect("inbound request");
    let answered = block_on(endpoints.store_b.establish_inbound_session(inbound))
        .expect("inbound establishment");
    assert_eq!(answered, session_id);

    let mut rng_recv = CountingRandom::new(0x5eed_c003);
    let first = block_on(
        endpoints
            .store_b
            .receive_dm_with_rng(&mut rng_recv, receive_request(&wire)),
    )
    .expect("first receive");
    let mut rng_replay = CountingRandom::new(0x5eed_d004);
    let replay = block_on(
        endpoints
            .store_b
            .receive_dm_with_rng(&mut rng_replay, receive_request(&wire)),
    )
    .expect("replay receive");

    Conversation {
        session_id,
        wire,
        first,
        replay,
        plaintext,
    }
}

fn opened_plaintext(outcome: &WebV2ReceiveOutcome) -> Value {
    let json = outcome
        .plaintext_json
        .as_deref()
        .expect("plaintext for opened/stored");
    serde_json::from_str(json).expect("plaintext JSON")
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn one_time_pre_key_conversation_opens_then_replays() {
    let conversation = run_conversation(Some(B_ONE_TIME_PRE_KEY));

    assert_eq!(conversation.first.outcome, WebV2ReceiveOutcomeKind::Opened);
    assert_eq!(
        opened_plaintext(&conversation.first),
        conversation.plaintext
    );
    assert_eq!(conversation.replay.outcome, WebV2ReceiveOutcomeKind::Stored);
    assert_eq!(
        opened_plaintext(&conversation.replay),
        conversation.plaintext
    );
    assert!(!conversation.wire.is_empty());
    assert!(!conversation.session_id.is_empty());
}

#[test]
fn signed_pre_key_fallback_conversation_opens() {
    let conversation = run_conversation(None);

    assert_eq!(conversation.first.outcome, WebV2ReceiveOutcomeKind::Opened);
    assert_eq!(
        opened_plaintext(&conversation.first),
        conversation.plaintext
    );
    assert_eq!(conversation.replay.outcome, WebV2ReceiveOutcomeKind::Stored);
}

#[test]
fn outbound_result_carries_the_closed_handshake_object() {
    let endpoints = Endpoints::new();
    let bundle = endpoints.responder_bundle();
    let mut rng = CountingRandom::new(0x5eed_e005);

    let with_one_time = block_on(endpoints.store_a.establish_outbound_session_with_rng(
        &mut rng,
        &bundle,
        Some(B_ONE_TIME_PRE_KEY),
    ))
    .expect("outbound with one-time pre-key");
    let mut keys: Vec<&str> = with_one_time
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["handshake", "sessionId"]);
    let handshake = with_one_time["handshake"].as_object().expect("handshake");
    let mut handshake_keys: Vec<&str> = handshake.keys().map(String::as_str).collect();
    handshake_keys.sort_unstable();
    assert_eq!(
        handshake_keys,
        [
            "ephemeralPublicKeyBase64Url",
            "mlKemCiphertextBase64Url",
            "recipientDeviceKeyId",
            "recipientOneTimePreKeyId",
            "recipientSignedPreKeyId",
        ]
    );
    assert_eq!(
        handshake["recipientOneTimePreKeyId"].as_str(),
        Some(B_ONE_TIME_PRE_KEY)
    );

    let mut fallback_rng = CountingRandom::new(0x5eed_f006);
    let fallback = block_on(endpoints.store_a.establish_outbound_session_with_rng(
        &mut fallback_rng,
        &bundle,
        None,
    ))
    .expect("outbound fallback");
    assert!(fallback["handshake"]["recipientOneTimePreKeyId"].is_null());
}

#[test]
fn a_foreign_epoch_is_refused_before_any_wire_is_built() {
    let endpoints = Endpoints::new();
    let bundle = endpoints.responder_bundle();
    let mut rng = CountingRandom::new(0x5eed_1007);
    let established = block_on(
        endpoints
            .store_a
            .establish_outbound_session_with_rng(&mut rng, &bundle, None),
    )
    .expect("outbound");
    let request_json = send_request_json(
        &endpoints,
        established["sessionId"].as_str().expect("sessionId"),
        established["handshake"].clone(),
        B_EPOCH,
        &sent_plaintext(),
    );
    let request = WebV2SendRequest::from_json(&request_json).expect("send request");
    let mut send_rng = CountingRandom::new(0x5eed_2008);

    match block_on(endpoints.store_a.send_dm_with_rng(&mut send_rng, request)) {
        Err(WebFscpV2FacadeError::Send(FscpV2SendError::EpochMismatch { .. })) => {}
        other => panic!("expected Send(EpochMismatch), got {other:?}"),
    }
}

#[test]
fn a_store_without_material_refuses_every_operation() {
    let store = WebFscpV2Store::new("cccccccc-cccc-4ccc-8ccc-cccccccccccc").expect("store");

    let mut rng = CountingRandom::new(0x5eed_3009);
    assert!(matches!(
        block_on(store.establish_outbound_session_with_rng(&mut rng, &json!({}), None)),
        Err(WebFscpV2FacadeError::MissingDeviceMaterial)
    ));
    assert!(matches!(
        block_on(store.establish_inbound_session(WebV2InboundRequest {
            sender_user_uuid: uuid(A_USER),
            sender_device_uuid: uuid(A_DEVICE),
            sender_key_epoch_id: uuid(A_EPOCH),
            sender_identity_dh_public_key_base64_url: encode_base64url_v2(&[9_u8; 32]),
            handshake: WebV2Handshake {
                recipient_device_key_id: uuid(B_DEVICE),
                recipient_signed_pre_key_id: uuid(B_SIGNED_PRE_KEY),
                recipient_one_time_pre_key_id: None,
                ephemeral_public_key_base64_url: encode_base64url_v2(&[8_u8; 32]),
                ml_kem_ciphertext_base64_url: encode_base64url_v2(&[7_u8; 1088]),
            },
            received_session_id: "session".to_owned(),
            initiator_ratchet_dh_public_key_base64_url: encode_base64url_v2(&[6_u8; 32]),
        })),
        Err(WebFscpV2FacadeError::MissingDeviceMaterial)
    ));
    assert!(matches!(
        block_on(store.send_dm_with_rng(&mut rng, minimal_send_request())),
        Err(WebFscpV2FacadeError::MissingDeviceMaterial)
    ));
    assert!(matches!(
        block_on(store.receive_dm_with_rng(&mut rng, receive_request("fscp2:wire"))),
        Err(WebFscpV2FacadeError::MissingDeviceMaterial)
    ));
}

#[test]
fn device_bundle_is_the_verified_envelope_copy() {
    let endpoints = Endpoints::new();
    // The responder store holds a one-time pre-key, so the published pool is non-empty while the
    // envelope copy §3.3 must drop it.
    assert!(
        !bundles(&endpoints.store_b)["oneTimePreKeys"]
            .as_array()
            .expect("published pool")
            .is_empty()
    );

    let bundle = endpoints.store_b.device_bundle().expect("device bundle");
    assert_eq!(
        bundle["oneTimePreKeys"]
            .as_array()
            .expect("envelope pool")
            .len(),
        0
    );
    assert_ne!(bundle, bundles(&endpoints.store_b));

    let verified = ActiveDeviceBundleV2::verify(&bundle).expect("envelope copy verifies");
    assert_eq!(verified.device_uuid(), uuid(B_DEVICE));
    assert_eq!(verified.key_epoch_id(), uuid(B_EPOCH));
    assert_eq!(verified.device_key_id(), device_key_id(&endpoints.store_b));
}

#[test]
fn device_bundle_requires_stored_material() {
    let store = WebFscpV2Store::new("cccccccc-cccc-4ccc-8ccc-cccccccccccc").expect("store");

    assert!(matches!(
        store.device_bundle(),
        Err(WebFscpV2FacadeError::MissingDeviceMaterial)
    ));
}

fn minimal_send_request() -> WebV2SendRequest {
    WebV2SendRequest::from_json(&json!({
        "conversationUuid": dm_conversation_uuid(&uuid(A_USER), &uuid(B_USER)).to_string(),
        "keyEpochId": A_EPOCH,
        "messageUuid": MESSAGE_UUID,
        "messageKeyId": MESSAGE_UUID,
        "senderUserUuid": A_USER,
        "senderDeviceUuid": A_DEVICE,
        "createdAt": CREATED_AT,
        "plaintext": {"body": "x"},
        "recipients": [],
        "senderDeviceKeyBundle": null,
        "frankTagBase64Url": null,
        "senderDevices": [],
        "receiverDevices": [],
        "senderOtherEpochDevices": [],
    }))
    .expect("minimal request")
}

#[test]
fn malformed_fields_are_refused_at_the_json_boundary() {
    // Unknown key.
    let mut unknown = send_request_json(
        &Endpoints::new(),
        "session",
        Value::Null,
        A_EPOCH,
        &sent_plaintext(),
    );
    unknown["unexpected"] = json!(true);
    assert!(matches!(
        WebV2SendRequest::from_json(&unknown),
        Err(WebFscpV2FacadeError::Malformed("send_request"))
    ));

    // `plaintext` must be an object.
    let mut bad_plaintext = send_request_json(
        &Endpoints::new(),
        "session",
        Value::Null,
        A_EPOCH,
        &json!("text"),
    );
    bad_plaintext["plaintext"] = json!("text");
    assert!(matches!(
        WebV2SendRequest::from_json(&bad_plaintext),
        Err(WebFscpV2FacadeError::Malformed("plaintext"))
    ));

    // A non-UUID id.
    let mut bad_uuid = send_request_json(
        &Endpoints::new(),
        "session",
        Value::Null,
        A_EPOCH,
        &sent_plaintext(),
    );
    bad_uuid["messageUuid"] = json!("not-a-uuid");
    assert!(matches!(
        WebV2SendRequest::from_json(&bad_uuid),
        Err(WebFscpV2FacadeError::Malformed("messageUuid"))
    ));
}

#[test]
fn malformed_base64url_and_ciphertext_are_refused_by_the_kernel() {
    let endpoints = Endpoints::new();
    let mut request = WebV2InboundRequest {
        sender_user_uuid: uuid(A_USER),
        sender_device_uuid: uuid(A_DEVICE),
        sender_key_epoch_id: uuid(A_EPOCH),
        sender_identity_dh_public_key_base64_url: encode_base64url_v2(&[9_u8; 32]),
        handshake: WebV2Handshake {
            recipient_device_key_id: device_key_id(&endpoints.store_b),
            recipient_signed_pre_key_id: uuid(B_SIGNED_PRE_KEY),
            recipient_one_time_pre_key_id: None,
            ephemeral_public_key_base64_url: encode_base64url_v2(&[8_u8; 32]),
            ml_kem_ciphertext_base64_url: encode_base64url_v2(&[7_u8; 1088]),
        },
        received_session_id: "session".to_owned(),
        initiator_ratchet_dh_public_key_base64_url: encode_base64url_v2(&[6_u8; 32]),
    };

    request.sender_identity_dh_public_key_base64_url = "%%%".to_owned();
    assert!(matches!(
        block_on(endpoints.store_b.establish_inbound_session(request.clone())),
        Err(WebFscpV2FacadeError::Malformed(
            "senderIdentityDhPublicKeyBase64Url"
        ))
    ));

    request.sender_identity_dh_public_key_base64_url = encode_base64url_v2(&[9_u8; 32]);
    request.handshake.ephemeral_public_key_base64_url = "%%%".to_owned();
    assert!(matches!(
        block_on(endpoints.store_b.establish_inbound_session(request.clone())),
        Err(WebFscpV2FacadeError::Malformed(
            "ephemeralPublicKeyBase64Url"
        ))
    ));

    request.handshake.ephemeral_public_key_base64_url = encode_base64url_v2(&[8_u8; 32]);
    request.handshake.ml_kem_ciphertext_base64_url = encode_base64url_v2(&[7_u8; 32]);
    assert!(matches!(
        block_on(endpoints.store_b.establish_inbound_session(request)),
        Err(WebFscpV2FacadeError::Crypto(_))
    ));
}

#[test]
fn debug_of_requests_and_outcomes_keeps_plaintext_and_wire_out_of_logs() {
    let request = WebV2SendRequest::from_json(&{
        let mut value = send_request_json(
            &Endpoints::new(),
            "session",
            Value::Null,
            A_EPOCH,
            &json!({"body": "SECRET-PLAINTEXT"}),
        );
        value["plaintext"] = json!({"body": "SECRET-PLAINTEXT"});
        value
    })
    .expect("send request");
    let debug = format!("{request:?}");
    assert!(!debug.contains("SECRET-PLAINTEXT"));
    assert!(debug.contains("<redacted>"));

    let receive = receive_request("fscp2:SECRET-WIRE");
    let debug = format!("{receive:?}");
    assert!(!debug.contains("SECRET-WIRE"));
    assert!(debug.contains("<redacted>"));

    let outcome = WebV2ReceiveOutcome {
        outcome: WebV2ReceiveOutcomeKind::Opened,
        plaintext_json: Some("SECRET-PLAINTEXT".to_owned()),
    };
    let debug = format!("{outcome:?}");
    assert!(!debug.contains("SECRET-PLAINTEXT"));
    assert!(debug.contains("<redacted>"));
}
