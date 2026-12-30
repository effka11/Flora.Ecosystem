//! Parity tests ported from the seven in-scope `products/fscp/ts/src/*.test.ts`
//! files: canonicalJson, fscp (base64url/bootstrap), envelope-roundtrip,
//! envelopeHardening (in-scope parts), goldenVectors (RKE / fingerprint / uuid),
//! transcriptVector and webParity.
//!
//! Every known-answer value comes from a checked-in `documents/test-vectors/`
//! file read with `include_str!`, matching the consumer-test pattern of the TS SoT.

use fscp_core::{
    BOOTSTRAP_DEVICE_UUID, BOOTSTRAP_KEY_EPOCH_ID, WIRE_PREFIX, agreement_public_key_id,
    canonical_json, dm_conversation_uuid,
};
use fscp_crypto::aad::{
    MessageBodyAadParams, RecipientKeyEnvelopeAadParams, message_body_aad_line,
    recipient_key_envelope_aad_line,
};
use fscp_crypto::aead::{AeadKey, AeadNonce, encrypt};
use fscp_crypto::base64url;
use fscp_crypto::ed25519::{Ed25519Keypair, Ed25519PublicKey, Ed25519Signature, verify_detached};
use fscp_crypto::random::{SecureRandom, random_bytes};
use fscp_crypto::rke::{derive_wrap_key, unwrap_message_key};
use fscp_crypto::x25519::{X25519PublicKey, X25519SecretKey, scalarmult, scalarmult_base};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    BuildFscpWireEnvelopeParams, DecryptFscpWireEnvelopeParams, ENVELOPE_SIGNATURE_CONTEXT_V1,
    FscpDecryptError, FscpDecryptFailureCategory, FscpEnvelopeWire, FscpMessageBlock,
    FscpMessagePlaintext, FscpWireClock, SafetyNumberInputV1, build_fscp_wire_envelope,
    compute_safety_number_v1, decrypt_fscp_wire_envelope, decrypt_fscp_wire_envelope_detailed,
    envelope_wire_for_signing, extract_text_from_plaintext, fscp_decrypt_failure_category,
    fscp_plaintext_bucket_bytes, is_fscp_wire_payload, message_blocks_to_preview,
    pad_plaintext_json_v1, peek_fscp_wire_frank_tag_base64_url, safety_number_preimage_v1,
};

const TRANSCRIPT_VECTOR: &str =
    include_str!("../../../../../documents/test-vectors/fscp-message-transcript-v1.json");
const RKE_VECTOR: &str =
    include_str!("../../../../../documents/test-vectors/fscp-rke-wrap-key-v1.json");
const FINGERPRINT_VECTOR: &str =
    include_str!("../../../../../documents/test-vectors/fingerprint-v1.json");
const UUID_VECTOR: &str =
    include_str!("../../../../../documents/test-vectors/backend-parity/uuid-v1.json");

const SENDER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const RECEIVER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const FLORA_UUID_NAMESPACE: &str = "6ba7b810-9dad-11d1-80b4-00c04fd430c8";

fn vector(source: &str) -> Value {
    serde_json::from_str(source).expect("checked-in vector is valid JSON")
}

fn b64u(value: &str) -> Vec<u8> {
    base64url::decode(value).expect("vector value is canonical base64url")
}

fn sequence_random() -> impl FnMut(&mut [u8]) -> Result<(), fscp_crypto::CryptoError> {
    let mut next = 0_u8;
    move |dst: &mut [u8]| {
        for slot in dst {
            *slot = next;
            next = next.wrapping_add(1);
        }
        Ok(())
    }
}

fn rand_bytes<const N: usize>(rng: &mut impl SecureRandom) -> [u8; N] {
    random_bytes::<N, _>(rng).expect("test rng never fails")
}

struct Party {
    agreement_secret: [u8; 32],
    agreement_public: [u8; 32],
    signing_private: Vec<u8>,
}

fn new_party(rng: &mut impl SecureRandom) -> Party {
    let agreement_secret = rand_bytes::<32>(rng);
    let agreement_public = *X25519SecretKey::from_bytes(agreement_secret)
        .public_key()
        .as_bytes();
    let sign_seed = rand_bytes::<32>(rng);
    let sign_keypair = Ed25519Keypair::from_seed(&sign_seed);
    let mut signing_private = Vec::with_capacity(64);
    signing_private.extend_from_slice(&sign_seed);
    signing_private.extend_from_slice(sign_keypair.public_key().as_bytes());
    Party {
        agreement_secret,
        agreement_public,
        signing_private,
    }
}

fn test_clock() -> FscpWireClock {
    FscpWireClock {
        message_uuid: Uuid::parse_str("33333333-3333-4333-8333-333333333333").expect("uuid"),
        message_key_id: Uuid::parse_str("44444444-4444-4444-8444-444444444444").expect("uuid"),
        created_at: "2026-01-01T00:00:00.000Z".to_string(),
    }
}

fn build_text(rng: &mut impl SecureRandom, sender: &Party, receiver: &Party, body: &str) -> String {
    build_fscp_wire_envelope(
        rng,
        &test_clock(),
        &BuildFscpWireEnvelopeParams {
            sender_user_uuid: Uuid::parse_str(SENDER).expect("uuid"),
            receiver_user_uuid: Uuid::parse_str(RECEIVER).expect("uuid"),
            sender_agreement_private_key: sender.agreement_secret,
            sender_signing_private_key: sender.signing_private.clone(),
            receiver_agreement_public_key: receiver.agreement_public,
            message_body: Some(body.to_string()),
            message_payload: None,
            emit_frank_tag: false,
        },
    )
    .expect("build succeeds")
}

fn decrypt_as(
    wire: &str,
    viewer: &str,
    agreement_private_key: &[u8],
) -> Result<FscpMessagePlaintext, FscpDecryptError> {
    decrypt_fscp_wire_envelope(&DecryptFscpWireEnvelopeParams {
        wire,
        viewer_user_uuid: viewer,
        agreement_private_key,
        allow_unsigned_legacy: false,
    })
}

fn decode_wire(wire: &str) -> String {
    let inner = wire.strip_prefix(WIRE_PREFIX).expect("fscp wire");
    String::from_utf8(b64u(inner)).expect("utf-8 envelope json")
}

fn wire_keys(wire: &str) -> Vec<String> {
    let value: Value = serde_json::from_str(&decode_wire(wire)).expect("json");
    value.as_object().expect("object").keys().cloned().collect()
}

// ── fscp.test.ts ──────────────────────────────────────────────────────────────

#[test]
fn base64url_roundtrips_helpers() {
    let bytes = [1_u8, 2, 3, 250, 255];
    let encoded = base64url::encode(&bytes);
    assert!(!encoded.contains('+'));
    assert_eq!(b64u(&encoded), bytes);
}

#[test]
fn bootstrap_epoch_id_is_stable() {
    assert_eq!(
        BOOTSTRAP_KEY_EPOCH_ID.to_string(),
        "00000000-0000-4000-8000-000000000001"
    );
}

// ── envelope_roundtrip.test.ts ────────────────────────────────────────────────

#[test]
fn encrypts_and_decrypts_a_text_message() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let wire = build_text(
        &mut rng,
        &sender,
        &receiver,
        "Hello from cross-fixture test",
    );
    let plain = decrypt_as(&wire, RECEIVER, &receiver.agreement_secret).expect("decrypt");
    assert_eq!(
        extract_text_from_plaintext(&plain),
        "Hello from cross-fixture test"
    );
}

#[test]
fn keeps_aead_plaintext_bytes_for_franking_disclosure() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let wire = build_text(&mut rng, &sender, &receiver, "franking bytes");
    let opened = decrypt_fscp_wire_envelope_detailed(&DecryptFscpWireEnvelopeParams {
        wire: &wire,
        viewer_user_uuid: RECEIVER,
        agreement_private_key: &receiver.agreement_secret,
        allow_unsigned_legacy: false,
    })
    .expect("decrypt");
    assert_eq!(
        extract_text_from_plaintext(&opened.plaintext),
        "franking bytes"
    );
    assert!(!opened.plaintext_utf8.is_empty());
    let parsed: Value = serde_json::from_slice(&opened.plaintext_utf8).expect("json");
    assert!(parsed.get("pad").is_some());
    assert_eq!(opened.franking_key_base64_url, None);
}

// ── envelope_hardening.test.ts (in-scope parts) ────────────────────────────────

#[test]
fn padding_buckets_step_256_then_1024() {
    assert_eq!(fscp_plaintext_bucket_bytes(0), 256);
    assert_eq!(fscp_plaintext_bucket_bytes(100), 256);
    assert_eq!(fscp_plaintext_bucket_bytes(247), 256);
    assert_eq!(fscp_plaintext_bucket_bytes(248), 512);
    assert_eq!(fscp_plaintext_bucket_bytes(1000), 1024);
    assert_eq!(fscp_plaintext_bucket_bytes(4000), 4096);
    assert_eq!(fscp_plaintext_bucket_bytes(4090), 5120);
    assert_eq!(fscp_plaintext_bucket_bytes(10_000), 10_240);
}

#[test]
fn pad_plaintext_json_v1_gives_valid_json_at_the_bucket_size() {
    for body in ["", "x", "Привет 🌸", &"a".repeat(500), &"б".repeat(3000)] {
        let json = serde_json::to_string(&serde_json::json!({
            "type": "blocks",
            "version": 1,
            "blocks": [{ "kind": "text", "body": body }],
            "clientCreatedAt": "2026-01-01T00:00:00.000Z",
        }))
        .expect("json");
        let padded = pad_plaintext_json_v1(&json);
        assert_eq!(
            padded.len(),
            fscp_plaintext_bucket_bytes(json.len()),
            "padded length must be the bucket size"
        );
        let parsed: Value = serde_json::from_str(&padded).expect("valid padded json");
        assert_eq!(parsed["type"], "blocks");
        assert_eq!(parsed["blocks"].as_array().expect("array").len(), 1);
        assert!(parsed["pad"].is_string());
    }
}

#[test]
fn same_bucket_messages_have_equal_ciphertext_length() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let a = build_text(&mut rng, &sender, &receiver, "ok");
    let b = build_text(
        &mut rng,
        &sender,
        &receiver,
        "немного длиннее, но тот же бакет",
    );
    let ct_len = |wire: &str| {
        let value: Value = serde_json::from_str(&decode_wire(wire)).expect("json");
        value["ciphertextBase64Url"].as_str().expect("str").len()
    };
    assert_eq!(ct_len(&a), ct_len(&b));
}

#[test]
fn padding_is_transparent_to_the_recipient() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let wire = build_text(&mut rng, &sender, &receiver, "проверка паддинга");
    let plain = decrypt_as(&wire, RECEIVER, &receiver.agreement_secret).expect("decrypt");
    assert_eq!(
        plain.blocks,
        vec![FscpMessageBlock::Text {
            body: "проверка паддинга".to_string()
        }]
    );
    assert!(
        serde_json::to_value(&plain)
            .expect("json")
            .get("pad")
            .is_none()
    );
}

#[test]
fn not_fscp_wire_category() {
    let err = decrypt_as("plain text", RECEIVER, &[0_u8; 32]).expect_err("reject");
    assert_eq!(err.category(), FscpDecryptFailureCategory::NotFscpWire);
}

#[test]
fn malformed_envelope_category() {
    let err = decrypt_as("fscp1:%%%", RECEIVER, &[0_u8; 32]).expect_err("reject");
    assert_eq!(
        err.category(),
        FscpDecryptFailureCategory::MalformedEnvelope
    );
}

#[test]
fn no_recipient_entry_for_a_third_party() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let wire = build_text(&mut rng, &sender, &receiver, "hi");
    let err =
        decrypt_as(&wire, "cccccccc-cccc-4ccc-8ccc-cccccccccccc", &[0_u8; 32]).expect_err("reject");
    assert_eq!(err.category(), FscpDecryptFailureCategory::NoRecipientEntry);
}

#[test]
fn rke_unwrap_failed_for_a_stranger_key() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let stranger = new_party(&mut rng);
    let wire = build_text(&mut rng, &sender, &receiver, "hi");
    let err = decrypt_as(&wire, RECEIVER, &stranger.agreement_secret).expect_err("reject");
    assert_eq!(err.category(), FscpDecryptFailureCategory::RkeUnwrapFailed);
}

#[test]
fn failure_category_maps_foreign_errors_to_malformed() {
    let foreign = std::io::Error::other("x");
    assert_eq!(
        fscp_decrypt_failure_category(&foreign),
        FscpDecryptFailureCategory::MalformedEnvelope
    );
    let dec = FscpDecryptError::new(FscpDecryptFailureCategory::BodyDecryptFailed, "x");
    assert_eq!(
        fscp_decrypt_failure_category(&dec),
        FscpDecryptFailureCategory::BodyDecryptFailed
    );
}

#[test]
fn build_rejects_an_invalid_signing_key_instead_of_signing_randomly() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let result = build_fscp_wire_envelope(
        &mut rng,
        &test_clock(),
        &BuildFscpWireEnvelopeParams {
            sender_user_uuid: Uuid::parse_str(SENDER).expect("uuid"),
            receiver_user_uuid: Uuid::parse_str(RECEIVER).expect("uuid"),
            sender_agreement_private_key: sender.agreement_secret,
            sender_signing_private_key: vec![0_u8; 16],
            receiver_agreement_public_key: receiver.agreement_public,
            message_body: Some("x".to_string()),
            message_payload: None,
            emit_frank_tag: false,
        },
    );
    assert!(result.is_err());
}

#[test]
fn forward_compat_unknown_block_roundtrip() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let payload = serde_json::json!({
        "type": "blocks",
        "version": 1,
        "blocks": [
            { "kind": "text", "body": "до" },
            { "kind": "sticker", "stickerId": "flower-42" },
            { "kind": "text", "body": "после" },
        ],
        "clientCreatedAt": "2026-01-01T00:00:00.000Z",
    });
    let wire = build_fscp_wire_envelope(
        &mut rng,
        &test_clock(),
        &BuildFscpWireEnvelopeParams {
            sender_user_uuid: Uuid::parse_str(SENDER).expect("uuid"),
            receiver_user_uuid: Uuid::parse_str(RECEIVER).expect("uuid"),
            sender_agreement_private_key: sender.agreement_secret,
            sender_signing_private_key: sender.signing_private.clone(),
            receiver_agreement_public_key: receiver.agreement_public,
            message_body: None,
            message_payload: Some(payload),
            emit_frank_tag: false,
        },
    )
    .expect("build");
    let plain = decrypt_as(&wire, RECEIVER, &receiver.agreement_secret).expect("decrypt");
    assert_eq!(
        plain.blocks,
        vec![
            FscpMessageBlock::Text {
                body: "до".to_string()
            },
            FscpMessageBlock::Unknown {
                original_kind: "sticker".to_string()
            },
            FscpMessageBlock::Text {
                body: "после".to_string()
            },
        ]
    );
    assert_eq!(
        message_blocks_to_preview(&plain.blocks),
        "до · Сообщение · после"
    );
}

// ── golden_vectors.test.ts ─────────────────────────────────────────────────────

#[test]
fn rke_vector_reproduces_the_aad_line_byte_for_byte() {
    let v = vector(RKE_VECTOR);
    let u = &v["uuids"];
    let line = recipient_key_envelope_aad_line(&RecipientKeyEnvelopeAadParams {
        conversation_uuid: u["conversationUuid"].as_str().expect("str"),
        key_epoch_id: u["keyEpochId"].as_str().expect("str"),
        message_uuid: u["messageUuid"].as_str().expect("str"),
        message_key_id: u["messageKeyId"].as_str().expect("str"),
        sender_user_uuid: u["senderUserUuid"].as_str().expect("str"),
        sender_device_uuid: u["senderDeviceUuid"].as_str().expect("str"),
        recipient_user_uuid: u["recipientUserUuid"].as_str().expect("str"),
        recipient_device_uuid: u["recipientDeviceUuid"].as_str().expect("str"),
        recipient_agreement_public_key_id: u["recipientAgreementPublicKeyId"]
            .as_str()
            .expect("str"),
    });
    assert_eq!(line, v["aadUtf8"].as_str().expect("str"));
}

#[test]
fn rke_vector_derives_public_keys_and_shared_secret() {
    let v = vector(RKE_VECTOR);
    let alice_priv = X25519SecretKey::from_slice(&b64u(
        v["aliceEphemeralPrivateKeyBase64Url"].as_str().unwrap(),
    ))
    .expect("32 bytes");
    let bob_priv = X25519SecretKey::from_slice(&b64u(
        v["bobAgreementPrivateKeyBase64Url"].as_str().unwrap(),
    ))
    .expect("32 bytes");
    let bob_pub =
        X25519PublicKey::from_slice(&b64u(v["bobAgreementPublicKeyBase64Url"].as_str().unwrap()))
            .expect("32 bytes");
    let alice_pub = X25519PublicKey::from_slice(&b64u(
        v["aliceEphemeralPublicKeyBase64Url"].as_str().unwrap(),
    ))
    .expect("32 bytes");

    assert_eq!(
        base64url::encode(scalarmult_base(&alice_priv).as_bytes()),
        v["aliceEphemeralPublicKeyBase64Url"].as_str().unwrap()
    );
    assert_eq!(
        base64url::encode(scalarmult_base(&bob_priv).as_bytes()),
        v["bobAgreementPublicKeyBase64Url"].as_str().unwrap()
    );

    let ss_alice = scalarmult(&alice_priv, &bob_pub).expect("shared secret");
    let ss_bob = scalarmult(&bob_priv, &alice_pub).expect("shared secret");
    assert_eq!(
        base64url::encode(ss_alice.as_bytes()),
        v["x25519SharedSecretBase64Url"].as_str().unwrap()
    );
    assert_eq!(
        base64url::encode(ss_bob.as_bytes()),
        v["x25519SharedSecretBase64Url"].as_str().unwrap()
    );
}

#[test]
fn rke_vector_derives_the_hkdf_wrap_key() {
    let v = vector(RKE_VECTOR);
    let alice_priv = X25519SecretKey::from_slice(&b64u(
        v["aliceEphemeralPrivateKeyBase64Url"].as_str().unwrap(),
    ))
    .expect("32 bytes");
    let bob_pub =
        X25519PublicKey::from_slice(&b64u(v["bobAgreementPublicKeyBase64Url"].as_str().unwrap()))
            .expect("32 bytes");
    let shared = scalarmult(&alice_priv, &bob_pub).expect("shared secret");
    let salt: [u8; 32] = b64u(v["hkdfSaltBase64Url"].as_str().unwrap())
        .try_into()
        .expect("32 bytes");
    let wrap_key =
        derive_wrap_key(&shared, &salt, v["aadUtf8"].as_str().unwrap()).expect("wrap key");
    assert_eq!(
        base64url::encode(&wrap_key[..]),
        v["wrapKeyBase64Url"].as_str().unwrap()
    );
}

#[test]
fn rke_vector_encrypt_with_fixed_nonce_reproduces_golden_ciphertext() {
    let v = vector(RKE_VECTOR);
    let message_key =
        AeadKey::from_slice(&b64u(v["messageKeyBase64Url"].as_str().unwrap())).expect("32 bytes");
    let wrap_key =
        AeadKey::from_slice(&b64u(v["wrapKeyBase64Url"].as_str().unwrap())).expect("32 bytes");
    let nonce = AeadNonce::from_slice(&b64u(v["aead"]["nonceBase64Url"].as_str().unwrap()))
        .expect("24 bytes");
    let ciphertext = encrypt(
        &wrap_key,
        &nonce,
        Some(v["aadUtf8"].as_str().unwrap().as_bytes()),
        message_key.as_bytes(),
    )
    .expect("encrypt");
    assert_eq!(
        base64url::encode(&ciphertext),
        v["aead"]["ciphertextBase64Url"].as_str().unwrap()
    );
}

#[test]
fn rke_vector_public_unwrap_api_recovers_the_message_key() {
    let v = vector(RKE_VECTOR);
    let bob_priv = X25519SecretKey::from_slice(&b64u(
        v["bobAgreementPrivateKeyBase64Url"].as_str().unwrap(),
    ))
    .expect("32 bytes");
    let alice_pub = X25519PublicKey::from_slice(&b64u(
        v["aliceEphemeralPublicKeyBase64Url"].as_str().unwrap(),
    ))
    .expect("32 bytes");
    let salt: [u8; 32] = b64u(v["hkdfSaltBase64Url"].as_str().unwrap())
        .try_into()
        .expect("32 bytes");
    let nonce = AeadNonce::from_slice(&b64u(v["aead"]["nonceBase64Url"].as_str().unwrap()))
        .expect("24 bytes");
    let ciphertext = b64u(v["aead"]["ciphertextBase64Url"].as_str().unwrap());
    let message_key = unwrap_message_key(
        &bob_priv,
        &alice_pub,
        &salt,
        v["aadUtf8"].as_str().unwrap(),
        &nonce,
        &ciphertext,
    )
    .expect("unwrap");
    assert_eq!(message_key.as_bytes().len(), 32);
    assert_eq!(
        base64url::encode(message_key.as_bytes()),
        v["messageKeyBase64Url"].as_str().unwrap()
    );
}

#[test]
fn rke_vector_rejects_a_tampered_aad() {
    let v = vector(RKE_VECTOR);
    let bob_priv = X25519SecretKey::from_slice(&b64u(
        v["bobAgreementPrivateKeyBase64Url"].as_str().unwrap(),
    ))
    .expect("32 bytes");
    let alice_pub = X25519PublicKey::from_slice(&b64u(
        v["aliceEphemeralPublicKeyBase64Url"].as_str().unwrap(),
    ))
    .expect("32 bytes");
    let salt: [u8; 32] = b64u(v["hkdfSaltBase64Url"].as_str().unwrap())
        .try_into()
        .expect("32 bytes");
    let nonce = AeadNonce::from_slice(&b64u(v["aead"]["nonceBase64Url"].as_str().unwrap()))
        .expect("24 bytes");
    let ciphertext = b64u(v["aead"]["ciphertextBase64Url"].as_str().unwrap());
    let tampered = v["aadUtf8"]
        .as_str()
        .unwrap()
        .replace("recipient-key-envelope.v1", "recipient-key-envelope.v2");
    assert!(
        unwrap_message_key(&bob_priv, &alice_pub, &salt, &tampered, &nonce, &ciphertext).is_err()
    );
}

#[test]
fn fingerprint_reproduces_the_preimage_regardless_of_participant_order() {
    let v = vector(FINGERPRINT_VECTOR);
    let pks = v["epochAccountIdentityPublicKeysBase64UrlSorted"]
        .as_array()
        .expect("array");
    let pk1: [u8; 32] = b64u(pks[0].as_str().unwrap()).try_into().expect("32");
    let pk2: [u8; 32] = b64u(pks[1].as_str().unwrap()).try_into().expect("32");
    let base = SafetyNumberInputV1 {
        key_epoch_id: v["keyEpochId"].as_str().unwrap().to_string(),
        conversation_uuid: v["conversationUuid"].as_str().unwrap().to_string(),
        identity_public_key_a: pk1,
        identity_public_key_b: pk2,
    };
    let direct = safety_number_preimage_v1(&base);
    let swapped = SafetyNumberInputV1 {
        identity_public_key_a: pk2,
        identity_public_key_b: pk1,
        ..base.clone()
    };
    assert_eq!(direct, v["preimageUtf8"].as_str().unwrap());
    assert_eq!(
        safety_number_preimage_v1(&swapped),
        v["preimageUtf8"].as_str().unwrap()
    );
}

#[test]
fn fingerprint_computes_the_golden_sha256() {
    let v = vector(FINGERPRINT_VECTOR);
    let pks = v["epochAccountIdentityPublicKeysBase64UrlSorted"]
        .as_array()
        .expect("array");
    let pk1: [u8; 32] = b64u(pks[0].as_str().unwrap()).try_into().expect("32");
    let pk2: [u8; 32] = b64u(pks[1].as_str().unwrap()).try_into().expect("32");
    let hex = compute_safety_number_v1(&SafetyNumberInputV1 {
        key_epoch_id: v["keyEpochId"].as_str().unwrap().to_string(),
        conversation_uuid: v["conversationUuid"].as_str().unwrap().to_string(),
        identity_public_key_a: pk2,
        identity_public_key_b: pk1,
    });
    assert_eq!(hex, v["fingerprintSha256Hex"].as_str().unwrap());
    assert_eq!(hex.len(), 64);
}

#[test]
fn uuid_derivations_match_the_csharp_reference() {
    let v = vector(UUID_VECTOR);
    for c in v["dmConversationUuid"].as_array().expect("array") {
        let a = Uuid::parse_str(c["userA"].as_str().unwrap()).expect("uuid");
        let b = Uuid::parse_str(c["userB"].as_str().unwrap()).expect("uuid");
        assert_eq!(
            dm_conversation_uuid(&a, &b).to_string(),
            c["expected"].as_str().unwrap()
        );
    }
    for c in v["agreementPublicKeyId"].as_array().expect("array") {
        let user = Uuid::parse_str(c["userUuid"].as_str().unwrap()).expect("uuid");
        let epoch = Uuid::parse_str(c["keyEpochId"].as_str().unwrap()).expect("uuid");
        assert_eq!(
            agreement_public_key_id(&user, &epoch).to_string(),
            c["expected"].as_str().unwrap()
        );
    }
}

// ── transcript_vector.test.ts ──────────────────────────────────────────────────

#[test]
fn transcript_wire_is_prefix_plus_base64url_of_the_envelope_json() {
    let v = vector(TRANSCRIPT_VECTOR);
    let wire = v["wire"].as_str().unwrap();
    assert!(is_fscp_wire_payload(Some(wire)));
    assert_eq!(decode_wire(wire), v["envelopeJsonUtf8"].as_str().unwrap());
}

#[test]
fn transcript_conversation_uuid_is_deterministic() {
    let v = vector(TRANSCRIPT_VECTOR);
    let sender = Uuid::parse_str(v["uuids"]["senderUserUuid"].as_str().unwrap()).unwrap();
    let receiver = Uuid::parse_str(v["uuids"]["receiverUserUuid"].as_str().unwrap()).unwrap();
    assert_eq!(
        dm_conversation_uuid(&sender, &receiver).to_string(),
        v["uuids"]["conversationUuid"].as_str().unwrap()
    );
}

#[test]
fn transcript_plaintext_json_matches_json_stringify() {
    let v = vector(TRANSCRIPT_VECTOR);
    let plaintext = FscpMessagePlaintext {
        kind: "blocks".to_string(),
        version: 1,
        blocks: vec![FscpMessageBlock::Text {
            body: v["text"].as_str().unwrap().to_string(),
        }],
        client_created_at: v["createdAt"].as_str().unwrap().to_string(),
        reply_to: None,
    };
    assert_eq!(
        serde_json::to_string(&plaintext).expect("json"),
        v["plaintextUtf8"].as_str().unwrap()
    );
}

#[test]
fn transcript_canonical_signing_payload_is_reproduced() {
    let v = vector(TRANSCRIPT_VECTOR);
    let env: FscpEnvelopeWire =
        serde_json::from_str(v["envelopeJsonUtf8"].as_str().unwrap()).expect("envelope");
    let no_sig = envelope_wire_for_signing(&env).expect("value");
    let payload = format!(
        "{ENVELOPE_SIGNATURE_CONTEXT_V1} | {}",
        canonical_json(&no_sig)
    );
    assert_eq!(payload, v["canonicalSigningPayloadUtf8"].as_str().unwrap());
}

#[test]
fn transcript_signature_verifies() {
    let v = vector(TRANSCRIPT_VECTOR);
    let signature =
        Ed25519Signature::from_slice(&b64u(v["signatureBase64Url"].as_str().unwrap())).unwrap();
    let public_key = Ed25519PublicKey::from_slice(&b64u(
        v["keys"]["senderSigningPublicKeyBase64Url"]
            .as_str()
            .unwrap(),
    ))
    .unwrap();
    verify_detached(
        &public_key,
        v["canonicalSigningPayloadUtf8"]
            .as_str()
            .unwrap()
            .as_bytes(),
        &signature,
    )
    .expect("valid signature");
}

#[test]
fn transcript_body_aead_reproduces_the_golden_ciphertext() {
    let v = vector(TRANSCRIPT_VECTOR);
    let u = &v["uuids"];
    let aad = message_body_aad_line(&MessageBodyAadParams {
        conversation_uuid: u["conversationUuid"].as_str().unwrap(),
        key_epoch_id: u["keyEpochId"].as_str().unwrap(),
        message_uuid: u["messageUuid"].as_str().unwrap(),
        message_key_id: u["messageKeyId"].as_str().unwrap(),
        sender_user_uuid: u["senderUserUuid"].as_str().unwrap(),
        sender_device_uuid: u["senderDeviceUuid"].as_str().unwrap(),
        created_at: v["createdAt"].as_str().unwrap(),
        frank_tag_base64_url: None,
    });
    assert_eq!(aad, v["body"]["aadUtf8"].as_str().unwrap());
    let message_key =
        AeadKey::from_slice(&b64u(v["keys"]["messageKeyBase64Url"].as_str().unwrap())).unwrap();
    let nonce =
        AeadNonce::from_slice(&b64u(v["body"]["nonceBase64Url"].as_str().unwrap())).unwrap();
    let ciphertext = encrypt(
        &message_key,
        &nonce,
        Some(aad.as_bytes()),
        v["plaintextUtf8"].as_str().unwrap().as_bytes(),
    )
    .expect("encrypt");
    assert_eq!(
        base64url::encode(&ciphertext),
        v["body"]["ciphertextBase64Url"].as_str().unwrap()
    );
}

#[test]
fn transcript_receiver_decrypts_via_public_api() {
    let v = vector(TRANSCRIPT_VECTOR);
    let wire = v["wire"].as_str().unwrap();
    let agreement = b64u(
        v["keys"]["receiverAgreementPrivateKeyBase64Url"]
            .as_str()
            .unwrap(),
    );
    let plain = decrypt_as(
        wire,
        v["uuids"]["receiverUserUuid"].as_str().unwrap(),
        &agreement,
    )
    .expect("decrypt");
    assert_eq!(plain.kind, "blocks");
    assert_eq!(
        plain.blocks,
        vec![FscpMessageBlock::Text {
            body: v["text"].as_str().unwrap().to_string()
        }]
    );
    assert_eq!(plain.client_created_at, v["createdAt"].as_str().unwrap());
}

#[test]
fn transcript_sender_decrypts_their_self_copy() {
    let v = vector(TRANSCRIPT_VECTOR);
    let wire = v["wire"].as_str().unwrap();
    let agreement = b64u(
        v["keys"]["senderAgreementPrivateKeyBase64Url"]
            .as_str()
            .unwrap(),
    );
    let plain = decrypt_as(
        wire,
        v["uuids"]["senderUserUuid"].as_str().unwrap(),
        &agreement,
    )
    .expect("decrypt");
    assert_eq!(
        plain.blocks,
        vec![FscpMessageBlock::Text {
            body: v["text"].as_str().unwrap().to_string()
        }]
    );
}

fn transcript_variant<'a>(v: &'a Value, id: &str) -> &'a Value {
    v["variants"]
        .as_array()
        .expect("array")
        .iter()
        .find(|x| x["variantId"].as_str() == Some(id))
        .expect("variant")
}

#[test]
fn transcript_signature_tampered_variant_is_rejected() {
    let v = vector(TRANSCRIPT_VECTOR);
    let variant = transcript_variant(&v, "signature_tampered");
    let agreement = b64u(
        v["keys"]["receiverAgreementPrivateKeyBase64Url"]
            .as_str()
            .unwrap(),
    );
    let err = decrypt_as(
        variant["wire"].as_str().unwrap(),
        v["uuids"]["receiverUserUuid"].as_str().unwrap(),
        &agreement,
    )
    .expect_err("reject");
    assert_eq!(err.category(), FscpDecryptFailureCategory::SignatureInvalid);
}

#[test]
fn transcript_legacy_unsigned_is_rejected_by_default() {
    let v = vector(TRANSCRIPT_VECTOR);
    let variant = transcript_variant(&v, "legacy_unsigned");
    let agreement = b64u(
        v["keys"]["receiverAgreementPrivateKeyBase64Url"]
            .as_str()
            .unwrap(),
    );
    let err = decrypt_as(
        variant["wire"].as_str().unwrap(),
        v["uuids"]["receiverUserUuid"].as_str().unwrap(),
        &agreement,
    )
    .expect_err("reject");
    assert_eq!(err.category(), FscpDecryptFailureCategory::SignatureMissing);
}

#[test]
fn transcript_legacy_unsigned_reads_with_allow_unsigned_legacy() {
    let v = vector(TRANSCRIPT_VECTOR);
    let variant = transcript_variant(&v, "legacy_unsigned");
    let agreement = b64u(
        v["keys"]["receiverAgreementPrivateKeyBase64Url"]
            .as_str()
            .unwrap(),
    );
    let plain = decrypt_fscp_wire_envelope(&DecryptFscpWireEnvelopeParams {
        wire: variant["wire"].as_str().unwrap(),
        viewer_user_uuid: v["uuids"]["receiverUserUuid"].as_str().unwrap(),
        agreement_private_key: &agreement,
        allow_unsigned_legacy: true,
    })
    .expect("decrypt");
    assert_eq!(
        plain.blocks,
        vec![FscpMessageBlock::Text {
            body: v["text"].as_str().unwrap().to_string()
        }]
    );
}

#[test]
fn transcript_foreign_key_does_not_decrypt() {
    let v = vector(TRANSCRIPT_VECTOR);
    let wire = v["wire"].as_str().unwrap();
    let wrong_key = b64u(
        v["keys"]["senderAgreementPrivateKeyBase64Url"]
            .as_str()
            .unwrap(),
    );
    assert!(
        decrypt_as(
            wire,
            v["uuids"]["receiverUserUuid"].as_str().unwrap(),
            &wrong_key
        )
        .is_err()
    );
}

// ── web_parity.test.ts ─────────────────────────────────────────────────────────

#[test]
fn web_parity_constants_are_identical() {
    assert_eq!(WIRE_PREFIX, "fscp1:");
    assert_eq!(
        BOOTSTRAP_KEY_EPOCH_ID.to_string(),
        "00000000-0000-4000-8000-000000000001"
    );
    assert_eq!(
        BOOTSTRAP_DEVICE_UUID.to_string(),
        "00000000-0000-4000-8000-000000000002"
    );
    assert_eq!(FLORA_UUID_NAMESPACE, "6ba7b810-9dad-11d1-80b4-00c04fd430c8");
}

#[test]
fn web_parity_recipient_aad_is_identical_including_mixed_case() {
    let expected_lower = "flora.messaging.recipient-key-envelope.v1 | 11111111-1111-4111-8111-111111111111 | 22222222-2222-4222-8222-222222222222 | 33333333-3333-4333-8333-333333333333 | 44444444-4444-4444-8444-444444444444 | 55555555-5555-4555-8555-555555555555 | 66666666-6666-4666-8666-666666666666 | 77777777-7777-4777-8777-777777777777 | 88888888-8888-4888-8888-888888888888 | 99999999-9999-4999-8999-999999999999";
    let lower = recipient_key_envelope_aad_line(&RecipientKeyEnvelopeAadParams {
        conversation_uuid: "11111111-1111-4111-8111-111111111111",
        key_epoch_id: "22222222-2222-4222-8222-222222222222",
        message_uuid: "33333333-3333-4333-8333-333333333333",
        message_key_id: "44444444-4444-4444-8444-444444444444",
        sender_user_uuid: "55555555-5555-4555-8555-555555555555",
        sender_device_uuid: "66666666-6666-4666-8666-666666666666",
        recipient_user_uuid: "77777777-7777-4777-8777-777777777777",
        recipient_device_uuid: "88888888-8888-4888-8888-888888888888",
        recipient_agreement_public_key_id: "99999999-9999-4999-8999-999999999999",
    });
    assert_eq!(lower, expected_lower);

    let mixed = recipient_key_envelope_aad_line(&RecipientKeyEnvelopeAadParams {
        conversation_uuid: "11111111-1111-4111-8111-111111111111",
        key_epoch_id: "22222222-2222-4222-8222-222222222222",
        message_uuid: "33333333-3333-4333-8333-333333333333",
        message_key_id: "44444444-4444-4444-8444-444444444444",
        sender_user_uuid: "0198C5B6-7E2D-7ABC-9DEF-0123456789AB",
        sender_device_uuid: "66666666-6666-4666-8666-666666666666",
        recipient_user_uuid: "77777777-7777-4777-8777-777777777777",
        recipient_device_uuid: "88888888-8888-4888-8888-888888888888",
        recipient_agreement_public_key_id: "99999999-9999-4999-8999-999999999999",
    });
    assert_eq!(
        mixed,
        expected_lower.replace(
            "55555555-5555-4555-8555-555555555555",
            "0198c5b6-7e2d-7abc-9def-0123456789ab"
        )
    );
}

fn body_aad_params<'a>(frank_tag: Option<&'a str>) -> MessageBodyAadParams<'a> {
    MessageBodyAadParams {
        conversation_uuid: "11111111-1111-4111-8111-111111111111",
        key_epoch_id: "22222222-2222-4222-8222-222222222222",
        message_uuid: "33333333-3333-4333-8333-333333333333",
        message_key_id: "44444444-4444-4444-8444-444444444444",
        sender_user_uuid: "55555555-5555-4555-8555-555555555555",
        sender_device_uuid: "66666666-6666-4666-8666-666666666666",
        created_at: "2026-07-13T00:00:00.000Z",
        frank_tag_base64_url: frank_tag,
    }
}

#[test]
fn web_parity_message_body_aad_is_identical() {
    let v1 = message_body_aad_line(&body_aad_params(None));
    assert!(v1.starts_with("flora.messaging.message.v1 | "));
    let tagged = message_body_aad_line(&body_aad_params(Some("dGVzdFRhZ0Jhc2U2NFVybA")));
    assert!(tagged.starts_with("flora.messaging.message.v1_1 | "));
    assert!(tagged.ends_with(" | dGVzdFRhZ0Jhc2U2NFVybA"));
    for (_, tag) in [("empty", Some("")), ("spaces", Some("   ")), ("none", None)] {
        let line = message_body_aad_line(&body_aad_params(tag));
        assert!(line.starts_with("flora.messaging.message.v1 | "));
    }
}

#[test]
fn web_parity_canonical_json_is_identical_on_nested_mixed_case() {
    let samples = [
        serde_json::json!({ "b": 1, "a": 2, "B": 3, "nested": { "z": [3, 1, { "y": null, "x": "т" }], "A": true } }),
        serde_json::json!({ "version": 1, "recipients": [{ "userUuid": "AA" }, { "userUuid": "aa" }], "preKeyId": null }),
        serde_json::json!(["mixed", 1, null, { "k": "v" }]),
    ];
    let expected = [
        r#"{"B":3,"a":2,"b":1,"nested":{"A":true,"z":[3,1,{"x":"т","y":null}]}}"#,
        r#"{"preKeyId":null,"recipients":[{"userUuid":"AA"},{"userUuid":"aa"}],"version":1}"#,
        r#"["mixed",1,null,{"k":"v"}]"#,
    ];
    for (sample, expected) in samples.iter().zip(expected) {
        assert_eq!(canonical_json(sample), expected);
    }
}

#[test]
fn web_parity_derive_ids_are_order_and_case_stable() {
    let a = Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").unwrap();
    let b = Uuid::parse_str("0198C5B6-7E2D-7ABC-9DEF-0123456789AB").unwrap();
    assert_eq!(dm_conversation_uuid(&a, &b), dm_conversation_uuid(&b, &a));
    assert_eq!(
        agreement_public_key_id(&b, &BOOTSTRAP_KEY_EPOCH_ID).to_string(),
        "ea7148eb-728f-5807-ac89-c7b33befd921"
    );
}

const V1_ENVELOPE_KEYS: [&str; 13] = [
    "version",
    "messageUuid",
    "conversationUuid",
    "keyEpochId",
    "senderUserUuid",
    "senderDeviceUuid",
    "messageKeyId",
    "createdAt",
    "ciphertextBase64Url",
    "aead",
    "recipients",
    "senderSigningPublicKeyBase64Url",
    "senderSignatureBase64Url",
];
const V1_1_ENVELOPE_KEYS: [&str; 14] = [
    "version",
    "messageUuid",
    "conversationUuid",
    "keyEpochId",
    "senderUserUuid",
    "senderDeviceUuid",
    "messageKeyId",
    "createdAt",
    "ciphertextBase64Url",
    "aead",
    "recipients",
    "senderSigningPublicKeyBase64Url",
    "frankTagBase64Url",
    "senderSignatureBase64Url",
];

fn build_franked(
    rng: &mut impl SecureRandom,
    sender: &Party,
    receiver: &Party,
    body: &str,
    frank: bool,
) -> String {
    build_fscp_wire_envelope(
        rng,
        &test_clock(),
        &BuildFscpWireEnvelopeParams {
            sender_user_uuid: Uuid::parse_str(SENDER).unwrap(),
            receiver_user_uuid: Uuid::parse_str(RECEIVER).unwrap(),
            sender_agreement_private_key: sender.agreement_secret,
            sender_signing_private_key: sender.signing_private.clone(),
            receiver_agreement_public_key: receiver.agreement_public,
            message_body: Some(body.to_string()),
            message_payload: None,
            emit_frank_tag: frank,
        },
    )
    .expect("build")
}

#[test]
fn web_parity_envelope_field_order_v1_and_v1_1() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);

    let v1 = build_franked(&mut rng, &sender, &receiver, "без франкования", false);
    assert_eq!(wire_keys(&v1), V1_ENVELOPE_KEYS.to_vec());
    assert_eq!(peek_fscp_wire_frank_tag_base64_url(Some(&v1)), None);

    let v1_1 = build_franked(&mut rng, &sender, &receiver, "с франкованием", true);
    assert_eq!(wire_keys(&v1_1), V1_1_ENVELOPE_KEYS.to_vec());
    assert!(peek_fscp_wire_frank_tag_base64_url(Some(&v1_1)).is_some());
}

#[test]
fn web_parity_franking_wire_decrypts() {
    let mut rng = sequence_random();
    let sender = new_party(&mut rng);
    let receiver = new_party(&mut rng);
    let wire = build_franked(&mut rng, &sender, &receiver, "с франкованием", true);
    let plain = decrypt_as(&wire, RECEIVER, &receiver.agreement_secret).expect("decrypt");
    assert_eq!(
        plain.blocks,
        vec![FscpMessageBlock::Text {
            body: "с франкованием".to_string()
        }]
    );
}
