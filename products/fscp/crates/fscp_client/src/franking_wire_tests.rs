//! Port of `products/fscp/ts/src/franking_wire.test.ts`: the FSCP-FRANK v1.1 wire
//! delta (`documents/security/franking.md` §4.1, §4.2, §4.6).
//!
//! Tag emission is an explicit call parameter and is off by default: the product
//! configuration lives in the app, not in the I/O-free core. With the parameter
//! off the bytes must be a no-op relative to the frozen v1 (FSCP.md §Versioning) —
//! both the plaintext bytes and the envelope key order are asserted here.
//!
//! AAD lines are built as literals instead of calling
//! `message_body_aad_line`, so the test cannot repeat a builder bug.
//!
//! The TypeScript suite also drives `buildBlocksMessageWire`; this crate has no
//! messaging layer (it belongs to the app/product shell), so those three cases
//! are exercised at the envelope-builder level — the same function the messaging
//! layer forwards `emitFrankTag` to.

use fscp_core::{WIRE_PREFIX, canonical_json};
use fscp_crypto::aad::{RecipientKeyEnvelopeAadParams, recipient_key_envelope_aad_line};
use fscp_crypto::aead::{AeadNonce, decrypt};
use fscp_crypto::base64url;
use fscp_crypto::ed25519::{Ed25519Keypair, Ed25519PublicKey};
use fscp_crypto::random::{SecureRandom, random_bytes};
use fscp_crypto::rke::RKE_SALT_BYTES;
use fscp_crypto::rke::unwrap_message_key;
use fscp_crypto::x25519::{X25519PublicKey, X25519SecretKey};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    BuildFscpWireEnvelopeParams, DecryptFscpWireEnvelopeParams, ENVELOPE_SIGNATURE_CONTEXT_V1,
    FrankCommitContextV1, FrankComplaintTupleV1, FrankReceiptContextV1, FrankTag,
    FrankVerificationV1, FrankingKey, FscpDecryptError, FscpDecryptFailureCategory,
    FscpDecryptedWire, FscpEnvelopeWire, FscpMessageBlock, FscpWireClock, ServerFrankReceiptV1,
    build_fscp_wire_envelope, decrypt_fscp_wire_envelope_detailed, envelope_wire_for_signing,
    frank_commit_input_v1, frank_receipt_payload_v1, pad_plaintext_json_v1,
    peek_fscp_wire_frank_tag_base64_url, verify_franked_complaint_v1,
};

const SENDER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const RECEIVER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";

/// Key order is wire-JSON bytes; franking adds exactly one field before the
/// signature.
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

struct Party {
    agreement_secret: [u8; 32],
    signing_seed: [u8; 32],
}

impl Party {
    fn new(rng: &mut impl SecureRandom) -> Self {
        Self {
            agreement_secret: rand_bytes::<32>(rng),
            signing_seed: rand_bytes::<32>(rng),
        }
    }

    fn agreement_public(&self) -> [u8; 32] {
        *X25519SecretKey::from_bytes(self.agreement_secret)
            .public_key()
            .as_bytes()
    }

    fn signing_private(&self) -> Vec<u8> {
        let keypair = Ed25519Keypair::from_seed(&self.signing_seed);
        let mut bytes = Vec::with_capacity(64);
        bytes.extend_from_slice(&self.signing_seed);
        bytes.extend_from_slice(keypair.public_key().as_bytes());
        bytes
    }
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

fn test_clock() -> FscpWireClock {
    FscpWireClock {
        message_uuid: Uuid::parse_str("33333333-3333-4333-8333-333333333333").expect("uuid"),
        message_key_id: Uuid::parse_str("44444444-4444-4444-8444-444444444444").expect("uuid"),
        created_at: "2026-01-01T00:00:00.000Z".to_string(),
    }
}

fn build_wire(
    rng: &mut impl SecureRandom,
    sender: &Party,
    receiver: &Party,
    body: &str,
    emit_frank_tag: bool,
) -> String {
    build_fscp_wire_envelope(
        rng,
        &test_clock(),
        &BuildFscpWireEnvelopeParams {
            sender_user_uuid: Uuid::parse_str(SENDER).expect("uuid"),
            receiver_user_uuid: Uuid::parse_str(RECEIVER).expect("uuid"),
            sender_agreement_private_key: sender.agreement_secret,
            sender_signing_private_key: sender.signing_private(),
            receiver_agreement_public_key: receiver.agreement_public(),
            message_body: Some(body.to_string()),
            message_payload: None,
            emit_frank_tag,
        },
    )
    .expect("build succeeds")
}

fn b64u(value: &str) -> Vec<u8> {
    base64url::decode(value).expect("wire value is canonical base64url")
}

fn decode_envelope(wire: &str) -> FscpEnvelopeWire {
    let inner = wire.strip_prefix(WIRE_PREFIX).expect("fscp1 wire");
    serde_json::from_slice(&b64u(inner)).expect("envelope json")
}

fn encode_envelope(env: &FscpEnvelopeWire) -> String {
    format!(
        "{WIRE_PREFIX}{}",
        base64url::encode(
            serde_json::to_string(env)
                .expect("envelope serialises")
                .as_bytes()
        )
    )
}

fn envelope_keys(env: &FscpEnvelopeWire) -> Vec<String> {
    serde_json::to_value(env)
        .expect("envelope serialises")
        .as_object()
        .expect("envelope object")
        .keys()
        .cloned()
        .collect()
}

fn plaintext_keys(plaintext: &[u8]) -> Vec<String> {
    let parsed: Value = serde_json::from_slice(plaintext).expect("plaintext json");
    parsed
        .as_object()
        .expect("plaintext object")
        .keys()
        .cloned()
        .collect()
}

fn assert_keys(actual: &[String], expected: &[&str]) {
    let actual: Vec<&str> = actual.iter().map(String::as_str).collect();
    assert_eq!(actual, expected);
}

fn decrypt_as(
    wire: &str,
    viewer: &str,
    agreement_private_key: &[u8],
) -> Result<FscpDecryptedWire, FscpDecryptError> {
    decrypt_fscp_wire_envelope_detailed(&DecryptFscpWireEnvelopeParams {
        wire,
        viewer_user_uuid: viewer,
        agreement_private_key,
        allow_unsigned_legacy: false,
    })
}

fn resign(env: &FscpEnvelopeWire, signing_seed: &[u8; 32]) -> FscpEnvelopeWire {
    let mut unsigned = env.clone();
    unsigned.sender_signature_base64_url = None;
    let payload_value = envelope_wire_for_signing(&unsigned).expect("envelope serialises");
    let payload = format!(
        "{ENVELOPE_SIGNATURE_CONTEXT_V1} | {}",
        canonical_json(&payload_value)
    );
    let signature = Ed25519Keypair::from_seed(signing_seed).sign_detached(payload.as_bytes());
    let mut signed = env.clone();
    signed.sender_signature_base64_url = Some(base64url::encode(signature.as_bytes()));
    signed
}

fn body_aad_literal(env: &FscpEnvelopeWire, frank_tag_base64_url: Option<&str>) -> String {
    let mut fields = vec![
        if frank_tag_base64_url.is_some() {
            "flora.messaging.message.v1_1"
        } else {
            "flora.messaging.message.v1"
        }
        .to_string(),
        env.conversation_uuid.to_lowercase(),
        env.key_epoch_id.to_lowercase(),
        env.message_uuid.to_lowercase(),
        env.message_key_id.to_lowercase(),
        env.sender_user_uuid.to_lowercase(),
        env.sender_device_uuid.to_lowercase(),
        env.created_at.clone(),
    ];
    if let Some(tag) = frank_tag_base64_url {
        fields.push(tag.to_string());
    }
    fields.join(" | ")
}

/// Opens the body under an explicitly supplied AAD line: shows which line the
/// ciphertext requires.
fn open_body_with_aad(
    env: &FscpEnvelopeWire,
    viewer_uuid: &str,
    agreement_private_key: &[u8],
    aad_line: &str,
) -> Option<String> {
    let row = env
        .recipients
        .iter()
        .find(|row| row.user_uuid == viewer_uuid)?;
    let rke = &row.recipient_key_envelope;
    let agreement_private = X25519SecretKey::from_slice(agreement_private_key).ok()?;
    let ephemeral_public_key =
        X25519PublicKey::from_slice(&b64u(&rke.ephemeral_public_key_base64_url)).ok()?;
    let salt: [u8; RKE_SALT_BYTES] = b64u(&rke.salt_base64_url).try_into().ok()?;
    let rke_aad = recipient_key_envelope_aad_line(&RecipientKeyEnvelopeAadParams {
        conversation_uuid: &env.conversation_uuid,
        key_epoch_id: &env.key_epoch_id,
        message_uuid: &env.message_uuid,
        message_key_id: &env.message_key_id,
        sender_user_uuid: &env.sender_user_uuid,
        sender_device_uuid: &env.sender_device_uuid,
        recipient_user_uuid: &row.user_uuid,
        recipient_device_uuid: &row.device_uuid,
        recipient_agreement_public_key_id: &rke.recipient_agreement_public_key_id,
    });
    let nonce = AeadNonce::from_slice(&b64u(&rke.aead.nonce_base64_url)).ok()?;
    let message_key = unwrap_message_key(
        &agreement_private,
        &ephemeral_public_key,
        &salt,
        &rke_aad,
        &nonce,
        &b64u(&rke.ciphertext_base64_url),
    )
    .ok()?;
    let body_nonce = AeadNonce::from_slice(&b64u(&env.aead.nonce_base64_url)).ok()?;
    let plain = decrypt(
        &message_key,
        &body_nonce,
        Some(aad_line.as_bytes()),
        &b64u(&env.ciphertext_base64_url),
    )
    .ok()?;
    String::from_utf8(plain.as_slice().to_vec()).ok()
}

fn expected_v1_plaintext(env: &FscpEnvelopeWire, body: &str) -> String {
    pad_plaintext_json_v1(
        &serde_json::to_string(&serde_json::json!({
            "type": "blocks",
            "version": 1,
            "blocks": [{ "kind": "text", "body": body }],
            "clientCreatedAt": env.created_at,
        }))
        .expect("plaintext json"),
    )
}

fn commit_context(env: &FscpEnvelopeWire) -> FrankCommitContextV1 {
    FrankCommitContextV1 {
        conversation_uuid: Uuid::parse_str(&env.conversation_uuid).expect("uuid"),
        message_uuid: Uuid::parse_str(&env.message_uuid).expect("uuid"),
        sender_user_uuid: Uuid::parse_str(&env.sender_user_uuid).expect("uuid"),
        sender_device_uuid: Uuid::parse_str(&env.sender_device_uuid).expect("uuid"),
        receiver_user_uuid: Uuid::parse_str(RECEIVER).expect("uuid"),
        created_at: env.created_at.clone(),
    }
}

// ── emitFrankTag off — the bytes stay v1 ─────────────────────────────────────

fn assert_untagged(wire: &str, receiver: &Party) {
    let env = decode_envelope(wire);
    assert_keys(&envelope_keys(&env), &V1_ENVELOPE_KEYS);
    assert_eq!(env.frank_tag_base64_url, None);
    assert_eq!(peek_fscp_wire_frank_tag_base64_url(Some(wire)), None);

    let detailed = decrypt_as(wire, RECEIVER, &receiver.agreement_secret).expect("decrypt");
    assert_eq!(detailed.franking_key_base64_url, None);
    assert_keys(
        &plaintext_keys(&detailed.plaintext_utf8),
        &["type", "version", "blocks", "clientCreatedAt", "pad"],
    );
}

/// `emitFrankTag` has three states in the TypeScript call (`absent`, `false`,
/// `true`); a Rust `bool` has two, so the absent/explicit-false pair collapses
/// into this single untagged case.
#[test]
fn the_untagged_parameter_leaves_no_tag_in_the_envelope_or_the_plaintext() {
    let mut rng = sequence_random();
    let sender = Party::new(&mut rng);
    let receiver = Party::new(&mut rng);
    let wire = build_wire(
        &mut rng,
        &sender,
        &receiver,
        "сообщение без франкования",
        false,
    );
    assert_untagged(&wire, &receiver);
}

#[test]
fn the_untagged_plaintext_bytes_and_aad_stay_v1() {
    let mut rng = sequence_random();
    let sender = Party::new(&mut rng);
    let receiver = Party::new(&mut rng);
    let body = "проверка no-op по байтам";
    let wire = build_wire(&mut rng, &sender, &receiver, body, false);
    let env = decode_envelope(&wire);

    let opened = open_body_with_aad(
        &env,
        RECEIVER,
        &receiver.agreement_secret,
        &body_aad_literal(&env, None),
    )
    .expect("v1 AAD opens the body");
    assert_eq!(opened, expected_v1_plaintext(&env, body));
    assert!(!opened.contains("frankingKeyBase64Url"));
}

// ── emitFrankTag on — the v1.1 delta ─────────────────────────────────────────

#[test]
fn the_plaintext_carries_a_32_byte_key_and_the_envelope_a_32_byte_tag() {
    let mut rng = sequence_random();
    let sender = Party::new(&mut rng);
    let receiver = Party::new(&mut rng);
    let wire = build_wire(&mut rng, &sender, &receiver, "жалоба будет доказуема", true);
    let env = decode_envelope(&wire);

    assert_keys(&envelope_keys(&env), &V1_1_ENVELOPE_KEYS);
    let tag = env.frank_tag_base64_url.clone().expect("frank tag");
    assert_eq!(b64u(&tag).len(), 32);
    assert_eq!(
        peek_fscp_wire_frank_tag_base64_url(Some(&wire)).as_deref(),
        Some(tag.as_str())
    );

    let detailed = decrypt_as(&wire, RECEIVER, &receiver.agreement_secret).expect("decrypt");
    let franking_key = detailed
        .franking_key_base64_url
        .clone()
        .expect("franking key in plaintext");
    assert_eq!(b64u(&franking_key).len(), 32);
    // The key is a sibling of `blocks` in the plaintext JSON, not a block field.
    assert_keys(
        &plaintext_keys(&detailed.plaintext_utf8),
        &[
            "type",
            "version",
            "blocks",
            "clientCreatedAt",
            "frankingKeyBase64Url",
            "pad",
        ],
    );
    let blocks = serde_json::to_string(&detailed.plaintext.blocks).expect("blocks json");
    assert!(!blocks.contains("frankingKeyBase64Url"));
}

#[test]
fn the_key_is_per_message_so_two_sends_differ_in_key_and_tag() {
    let mut rng = sequence_random();
    let sender = Party::new(&mut rng);
    let receiver = Party::new(&mut rng);
    let first = build_wire(&mut rng, &sender, &receiver, "одно и то же", true);
    let second = build_wire(&mut rng, &sender, &receiver, "одно и то же", true);

    let a = decrypt_as(&first, RECEIVER, &receiver.agreement_secret).expect("decrypt first");
    let b = decrypt_as(&second, RECEIVER, &receiver.agreement_secret).expect("decrypt second");
    assert_ne!(a.franking_key_base64_url, b.franking_key_base64_url);
    assert_ne!(
        decode_envelope(&first).frank_tag_base64_url,
        decode_envelope(&second).frank_tag_base64_url
    );
}

/// `,"pad":"0…"}` is stripped from the tail of the padded plaintext.
fn without_padding(padded: &str) -> String {
    let start = padded
        .rfind(",\"pad\":\"")
        .expect("padded plaintext has a pad");
    format!("{}}}", &padded[..start])
}

#[test]
fn the_tag_is_the_hmac_over_the_padded_bytes_pad_included() {
    let mut rng = sequence_random();
    let sender = Party::new(&mut rng);
    let receiver = Party::new(&mut rng);
    let wire = build_wire(&mut rng, &sender, &receiver, "commit по AEAD-байтам", true);
    let env = decode_envelope(&wire);
    let detailed = decrypt_as(&wire, RECEIVER, &receiver.agreement_secret).expect("decrypt");
    let franking_key = decrypted_franking_key(&detailed);

    let commit_input = frank_commit_input_v1(&commit_context(&env), &detailed.plaintext_utf8);
    let expected_tag = env.frank_tag_base64_url.clone().expect("frank tag");
    assert_eq!(
        base64url::encode(franking_key.commit_tag(&commit_input).as_bytes()),
        expected_tag
    );

    // The same plaintext without `pad` yields a different commit: the tag covers
    // the padding.
    let padded = String::from_utf8(detailed.plaintext_utf8.clone()).expect("utf-8 plaintext");
    let unpadded = without_padding(&padded);
    assert!(unpadded.len() < padded.len());
    let unpadded_commit = frank_commit_input_v1(&commit_context(&env), unpadded.as_bytes());
    assert_ne!(
        base64url::encode(franking_key.commit_tag(&unpadded_commit).as_bytes()),
        expected_tag
    );
}

fn decrypted_franking_key(detailed: &FscpDecryptedWire) -> FrankingKey {
    FrankingKey::from_slice(&b64u(
        detailed
            .franking_key_base64_url
            .as_deref()
            .expect("franking key in plaintext"),
    ))
    .expect("32-byte franking key")
}

#[test]
fn the_body_aad_is_v1_1_with_the_tag_suffix_and_no_longer_v1() {
    let mut rng = sequence_random();
    let sender = Party::new(&mut rng);
    let receiver = Party::new(&mut rng);
    let body = "AAD связывает тег";
    let env = decode_envelope(&build_wire(&mut rng, &sender, &receiver, body, true));
    let tag = env.frank_tag_base64_url.clone().expect("frank tag");

    let aad_v1_1 = body_aad_literal(&env, Some(&tag));
    assert!(aad_v1_1.starts_with("flora.messaging.message.v1_1 | "));
    assert!(aad_v1_1.ends_with(&format!(" | {tag}")));

    let opened = open_body_with_aad(&env, RECEIVER, &receiver.agreement_secret, &aad_v1_1)
        .expect("v1_1 AAD opens the body");
    let parsed: Value = serde_json::from_str(&opened).expect("plaintext json");
    assert_eq!(parsed["blocks"][0]["kind"], "text");
    assert_eq!(parsed["blocks"][0]["body"], body);
    assert!(
        open_body_with_aad(
            &env,
            RECEIVER,
            &receiver.agreement_secret,
            &body_aad_literal(&env, None)
        )
        .is_none()
    );
}

#[test]
fn the_sender_signature_covers_the_tag_so_an_unresigned_substitution_fails_it() {
    let mut rng = sequence_random();
    let sender = Party::new(&mut rng);
    let receiver = Party::new(&mut rng);
    let env = decode_envelope(&build_wire(
        &mut rng,
        &sender,
        &receiver,
        "подпись покрывает тег",
        true,
    ));
    let mut forged = env.clone();
    forged.frank_tag_base64_url = Some(base64url::encode(&[0_u8; 32]));

    let error = decrypt_as(
        &encode_envelope(&forged),
        RECEIVER,
        &receiver.agreement_secret,
    )
    .expect_err("forged tag rejects");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::SignatureInvalid
    );
}

#[test]
fn a_resigned_tag_substitution_breaks_the_body_aead() {
    let mut rng = sequence_random();
    let sender = Party::new(&mut rng);
    let receiver = Party::new(&mut rng);
    let env = decode_envelope(&build_wire(
        &mut rng,
        &sender,
        &receiver,
        "AEAD ловит подмену",
        true,
    ));
    let mut forged = env.clone();
    forged.frank_tag_base64_url = Some(base64url::encode(&[0_u8; 32]));
    let resigned = resign(&forged, &sender.signing_seed);

    let error = decrypt_as(
        &encode_envelope(&resigned),
        RECEIVER,
        &receiver.agreement_secret,
    )
    .expect_err("tag is bound to the ciphertext");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::BodyDecryptFailed
    );
}

#[test]
fn dropping_the_tag_with_a_valid_signature_also_breaks_the_body_aead() {
    let mut rng = sequence_random();
    let sender = Party::new(&mut rng);
    let receiver = Party::new(&mut rng);
    let env = decode_envelope(&build_wire(&mut rng, &sender, &receiver, "downgrade", true));
    let mut untagged = env.clone();
    untagged.frank_tag_base64_url = None;
    let resigned = resign(&untagged, &sender.signing_seed);

    let error = decrypt_as(
        &encode_envelope(&resigned),
        RECEIVER,
        &receiver.agreement_secret,
    )
    .expect_err("v1.1 to v1 downgrade is impossible");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::BodyDecryptFailed
    );
}

#[test]
fn a_complaint_about_a_real_wire_passes_the_whole_jury_path() {
    let mut rng = sequence_random();
    let sender = Party::new(&mut rng);
    let receiver = Party::new(&mut rng);
    let server_seed = rand_bytes::<32>(&mut rng);
    let server = Ed25519Keypair::from_seed(&server_seed);
    let wire = build_wire(&mut rng, &sender, &receiver, "недопустимое сообщение", true);
    let env = decode_envelope(&wire);
    let detailed = decrypt_as(&wire, RECEIVER, &receiver.agreement_secret).expect("decrypt");

    let server_received_at = "2026-08-22T12:00:00.123Z";
    let receipt_payload = frank_receipt_payload_v1(&FrankReceiptContextV1 {
        frank_tag_base64_url: env.frank_tag_base64_url.clone().expect("frank tag"),
        message_uuid: Uuid::parse_str(&env.message_uuid).expect("uuid"),
        conversation_uuid: Uuid::parse_str(&env.conversation_uuid).expect("uuid"),
        sender_user_uuid: Uuid::parse_str(&env.sender_user_uuid).expect("uuid"),
        receiver_user_uuid: Uuid::parse_str(RECEIVER).expect("uuid"),
        server_received_at: server_received_at.to_string(),
    });
    let receipt_signature = server.sign_detached(receipt_payload.as_bytes());

    let tuple = FrankComplaintTupleV1 {
        plaintext_utf8: detailed.plaintext_utf8.clone(),
        franking_key: decrypted_franking_key(&detailed),
        frank_tag: FrankTag::from_slice(&b64u(
            env.frank_tag_base64_url
                .as_deref()
                .expect("frank tag on the envelope"),
        ))
        .expect("32-byte frank tag"),
        receipt: ServerFrankReceiptV1 {
            signature_base64_url: base64url::encode(receipt_signature.as_bytes()),
            server_franking_key_id: "test-franking-key-1".to_string(),
            server_received_at: server_received_at.to_string(),
        },
        commit: commit_context(&env),
    };
    let server_public_key = Ed25519PublicKey::from_bytes(*server.public_key().as_bytes());
    let verdict = verify_franked_complaint_v1(&tuple, &receipt_signature, &server_public_key);
    assert!(matches!(verdict, FrankVerificationV1::Verified { .. }));
}

// ── Frozen v1 invariants hold in both modes ──────────────────────────────────

#[test]
fn version_prefix_and_rke_shape_stay_v1_with_and_without_franking() {
    for emit_frank_tag in [false, true] {
        let mut rng = sequence_random();
        let sender = Party::new(&mut rng);
        let receiver = Party::new(&mut rng);
        let wire = build_wire(&mut rng, &sender, &receiver, "инварианты", emit_frank_tag);
        let env = decode_envelope(&wire);

        assert!(wire.starts_with(WIRE_PREFIX));
        assert_eq!(env.version, 1);
        assert_eq!(env.recipients.len(), 2);
        for recipient in &env.recipients {
            assert_eq!(recipient.recipient_key_envelope.version, 1);
            assert_eq!(recipient.recipient_key_envelope.pre_key_id, None);
        }
    }
}

#[test]
fn receiver_and_sender_self_copy_open_in_both_modes() {
    for emit_frank_tag in [false, true] {
        let mut rng = sequence_random();
        let sender = Party::new(&mut rng);
        let receiver = Party::new(&mut rng);
        let body = "обе стороны читают";
        let wire = build_wire(&mut rng, &sender, &receiver, body, emit_frank_tag);

        for (viewer, agreement_secret) in [
            (RECEIVER, receiver.agreement_secret),
            (SENDER, sender.agreement_secret),
        ] {
            let detailed = decrypt_as(&wire, viewer, &agreement_secret).expect("decrypt");
            assert_eq!(
                detailed.plaintext.blocks,
                vec![FscpMessageBlock::Text {
                    body: body.to_string()
                }]
            );
            assert_eq!(detailed.franking_key_base64_url.is_none(), !emit_frank_tag);
        }
    }
}

// ── The builder forwards the parameter to the core ───────────────────────────

#[test]
fn emit_frank_tag_true_reaches_the_envelope() {
    let mut rng = sequence_random();
    let sender = Party::new(&mut rng);
    let receiver = Party::new(&mut rng);
    let wire = build_wire(&mut rng, &sender, &receiver, "через messaging", true);

    assert!(peek_fscp_wire_frank_tag_base64_url(Some(&wire)).is_some());
    let detailed = decrypt_as(&wire, RECEIVER, &receiver.agreement_secret).expect("decrypt");
    assert!(detailed.franking_key_base64_url.is_some());
    assert_eq!(
        detailed.plaintext.blocks,
        vec![FscpMessageBlock::Text {
            body: "через messaging".to_string()
        }]
    );
}

#[test]
fn the_injected_clock_pins_ids_without_a_send_api_override_field() {
    let mut rng = sequence_random();
    let sender = Party::new(&mut rng);
    let receiver = Party::new(&mut rng);
    let env = decode_envelope(&build_wire(&mut rng, &sender, &receiver, "clock", true));

    assert_eq!(env.message_uuid, "33333333-3333-4333-8333-333333333333");
    assert_eq!(env.message_key_id, "44444444-4444-4444-8444-444444444444");
    assert_eq!(env.created_at, "2026-01-01T00:00:00.000Z");
}

#[test]
fn without_the_parameter_the_wire_stays_the_untagged_one() {
    let mut rng = sequence_random();
    let sender = Party::new(&mut rng);
    let receiver = Party::new(&mut rng);
    let wire = build_wire(&mut rng, &sender, &receiver, "как в v1", false);

    assert_eq!(peek_fscp_wire_frank_tag_base64_url(Some(&wire)), None);
    assert_keys(&envelope_keys(&decode_envelope(&wire)), &V1_ENVELOPE_KEYS);
}
