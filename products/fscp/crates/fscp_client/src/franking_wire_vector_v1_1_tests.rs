//! Port of `products/fscp/ts/src/franking_wire_vector_v1_1.test.ts`: the
//! regenerate-only golden `fscp-franking-wire-v1_1.json`.
//!
//! The vector pins the deterministic Algorithm A values (commit input, 32-byte
//! tag, v1_1 body AAD) and one recorded tagged `fscp1:` wire, plus a re-signed
//! tag substitution that the body AEAD must still reject.

use fscp_core::WIRE_PREFIX;
use fscp_crypto::aad::{MessageBodyAadParams, message_body_aad_line};
use fscp_crypto::base64url;
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    DecryptFscpWireEnvelopeParams, FrankCommitContextV1, FrankingKey, FscpDecryptFailureCategory,
    FscpEnvelopeWire, FscpMessageBlock, decrypt_fscp_wire_envelope_detailed, frank_commit_input_v1,
    peek_fscp_wire_frank_tag_base64_url,
};

const WIRE_VECTOR: &str =
    include_str!("../../../../../documents/test-vectors/fscp-franking-wire-v1_1.json");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireVector {
    vector_id: String,
    fscp_protocol_version: f64,
    deterministic_algorithm_a: AlgorithmA,
    recorded_wire: RecordedWire,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AlgorithmA {
    inputs: AlgorithmAInputs,
    expected: AlgorithmAExpected,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AlgorithmAInputs {
    franking_key_base64_url: String,
    plaintext_utf8: String,
    commit: CommitJson,
    key_epoch_id: String,
    message_key_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommitJson {
    conversation_uuid: String,
    message_uuid: String,
    sender_user_uuid: String,
    sender_device_uuid: String,
    receiver_user_uuid: String,
    created_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AlgorithmAExpected {
    commit_input_utf8: String,
    frank_tag_base64_url: String,
    body_aad_utf8: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordedWire {
    wire: String,
    tampered_frank_tag_resigned_wire: String,
    tampered_frank_tag_base64_url: String,
    receiver: ReceiverJson,
    expected: RecordedExpected,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReceiverJson {
    user_uuid: String,
    agreement_private_key_base64_url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordedExpected {
    body: String,
    client_created_at: String,
    message_uuid: String,
    message_key_id: String,
    created_at: String,
    plaintext_utf8: String,
    franking_key_base64_url: String,
    frank_tag_base64_url: String,
    commit_input_utf8: String,
    body_aad_utf8: String,
}

fn vector() -> WireVector {
    serde_json::from_str(WIRE_VECTOR).expect("checked-in wire vector is valid JSON")
}

fn b64u(value: &str) -> Vec<u8> {
    base64url::decode(value).expect("vector value is canonical base64url")
}

fn commit_context(commit: &CommitJson) -> FrankCommitContextV1 {
    FrankCommitContextV1 {
        conversation_uuid: Uuid::parse_str(&commit.conversation_uuid).expect("uuid"),
        message_uuid: Uuid::parse_str(&commit.message_uuid).expect("uuid"),
        sender_user_uuid: Uuid::parse_str(&commit.sender_user_uuid).expect("uuid"),
        sender_device_uuid: Uuid::parse_str(&commit.sender_device_uuid).expect("uuid"),
        receiver_user_uuid: Uuid::parse_str(&commit.receiver_user_uuid).expect("uuid"),
        created_at: commit.created_at.clone(),
    }
}

fn envelope_commit_context(
    envelope: &FscpEnvelopeWire,
    receiver_user_uuid: &str,
) -> FrankCommitContextV1 {
    FrankCommitContextV1 {
        conversation_uuid: Uuid::parse_str(&envelope.conversation_uuid).expect("uuid"),
        message_uuid: Uuid::parse_str(&envelope.message_uuid).expect("uuid"),
        sender_user_uuid: Uuid::parse_str(&envelope.sender_user_uuid).expect("uuid"),
        sender_device_uuid: Uuid::parse_str(&envelope.sender_device_uuid).expect("uuid"),
        receiver_user_uuid: Uuid::parse_str(receiver_user_uuid).expect("uuid"),
        created_at: envelope.created_at.clone(),
    }
}

fn body_aad(envelope: &FscpEnvelopeWire, frank_tag_base64_url: Option<&str>) -> String {
    message_body_aad_line(&MessageBodyAadParams {
        conversation_uuid: &envelope.conversation_uuid,
        key_epoch_id: &envelope.key_epoch_id,
        message_uuid: &envelope.message_uuid,
        message_key_id: &envelope.message_key_id,
        sender_user_uuid: &envelope.sender_user_uuid,
        sender_device_uuid: &envelope.sender_device_uuid,
        created_at: &envelope.created_at,
        frank_tag_base64_url,
    })
}

fn decode_envelope(wire: &str) -> FscpEnvelopeWire {
    let inner = wire.strip_prefix(WIRE_PREFIX).expect("fscp1 wire");
    serde_json::from_slice(&b64u(inner)).expect("envelope json")
}

fn decrypt(
    wire: &str,
    viewer_user_uuid: &str,
    agreement_private_key: &[u8],
) -> Result<crate::FscpDecryptedWire, crate::FscpDecryptError> {
    decrypt_fscp_wire_envelope_detailed(&DecryptFscpWireEnvelopeParams {
        wire,
        viewer_user_uuid,
        agreement_private_key,
        allow_unsigned_legacy: false,
    })
}

#[test]
fn declares_fscp_protocol_version_1_1() {
    let vector = vector();
    assert_eq!(vector.vector_id, "fscp_franking_wire_v1_1");
    assert!((vector.fscp_protocol_version - 1.1).abs() < 1e-9);
}

#[test]
fn reproduces_the_deterministic_algorithm_a_commit_input_and_32_byte_tag() {
    let vector = vector();
    let algorithm_a = vector.deterministic_algorithm_a;
    let inputs = algorithm_a.inputs;
    let expected = algorithm_a.expected;

    let commit_input = frank_commit_input_v1(
        &commit_context(&inputs.commit),
        inputs.plaintext_utf8.as_bytes(),
    );
    let frank_tag = FrankingKey::from_slice(&b64u(&inputs.franking_key_base64_url))
        .expect("32-byte franking key")
        .commit_tag(&commit_input);

    assert_eq!(commit_input, expected.commit_input_utf8);
    assert_eq!(frank_tag.as_bytes().len(), 32);
    assert_eq!(
        base64url::encode(frank_tag.as_bytes()),
        expected.frank_tag_base64_url
    );

    let plaintext: Value = serde_json::from_str(&inputs.plaintext_utf8).expect("plaintext json");
    assert_eq!(
        plaintext["frankingKeyBase64Url"].as_str(),
        Some(inputs.franking_key_base64_url.as_str())
    );
}

#[test]
fn reproduces_the_v1_1_body_aad_with_the_tag_as_its_final_field() {
    let vector = vector();
    let algorithm_a = vector.deterministic_algorithm_a;
    let inputs = algorithm_a.inputs;
    let expected = algorithm_a.expected;

    let aad = message_body_aad_line(&MessageBodyAadParams {
        conversation_uuid: &inputs.commit.conversation_uuid,
        key_epoch_id: &inputs.key_epoch_id,
        message_uuid: &inputs.commit.message_uuid,
        message_key_id: &inputs.message_key_id,
        sender_user_uuid: &inputs.commit.sender_user_uuid,
        sender_device_uuid: &inputs.commit.sender_device_uuid,
        created_at: &inputs.commit.created_at,
        frank_tag_base64_url: Some(&expected.frank_tag_base64_url),
    });

    assert_eq!(aad, expected.body_aad_utf8);
    assert!(aad.starts_with("flora.messaging.message.v1_1 | "));
    assert!(aad.ends_with(&format!(" | {}", expected.frank_tag_base64_url)));
}

#[test]
fn opens_the_recorded_tagged_wire_and_rechecks_the_algorithm_a_values() {
    let recorded = vector().recorded_wire;
    let opened = decrypt(
        &recorded.wire,
        &recorded.receiver.user_uuid,
        &b64u(&recorded.receiver.agreement_private_key_base64_url),
    )
    .expect("recorded wire decrypts");
    let envelope = opened.envelope;
    let commit_input = frank_commit_input_v1(
        &envelope_commit_context(&envelope, &recorded.receiver.user_uuid),
        &opened.plaintext_utf8,
    );
    let aad = body_aad(&envelope, envelope.frank_tag_base64_url.as_deref());

    assert!(recorded.wire.starts_with(WIRE_PREFIX));
    assert_eq!(
        peek_fscp_wire_frank_tag_base64_url(Some(&recorded.wire)).as_deref(),
        Some(recorded.expected.frank_tag_base64_url.as_str())
    );
    assert_eq!(b64u(&recorded.expected.frank_tag_base64_url).len(), 32);
    assert_eq!(envelope.message_uuid, recorded.expected.message_uuid);
    assert_eq!(envelope.message_key_id, recorded.expected.message_key_id);
    assert_eq!(envelope.created_at, recorded.expected.created_at);
    assert_eq!(
        opened.plaintext.blocks,
        vec![FscpMessageBlock::Text {
            body: recorded.expected.body.clone()
        }]
    );
    assert_eq!(
        opened.plaintext.client_created_at,
        recorded.expected.client_created_at
    );
    assert_eq!(
        String::from_utf8(opened.plaintext_utf8.clone()).expect("utf-8 plaintext"),
        recorded.expected.plaintext_utf8
    );
    assert_eq!(
        opened.franking_key_base64_url.as_deref(),
        Some(recorded.expected.franking_key_base64_url.as_str())
    );
    assert_eq!(commit_input, recorded.expected.commit_input_utf8);
    assert_eq!(
        base64url::encode(
            FrankingKey::from_slice(&b64u(&recorded.expected.franking_key_base64_url))
                .expect("32-byte franking key")
                .commit_tag(&commit_input)
                .as_bytes()
        ),
        recorded.expected.frank_tag_base64_url
    );
    assert_eq!(aad, recorded.expected.body_aad_utf8);
}

#[test]
fn rejects_a_re_signed_frank_tag_substitution_at_the_body_aead() {
    let recorded = vector().recorded_wire;
    let original = decode_envelope(&recorded.wire);
    let tampered = decode_envelope(&recorded.tampered_frank_tag_resigned_wire);

    assert_eq!(
        tampered.frank_tag_base64_url.as_deref(),
        Some(recorded.tampered_frank_tag_base64_url.as_str())
    );
    assert_ne!(tampered.frank_tag_base64_url, original.frank_tag_base64_url);
    assert_eq!(
        tampered.ciphertext_base64_url,
        original.ciphertext_base64_url
    );
    assert_ne!(
        tampered.sender_signature_base64_url,
        original.sender_signature_base64_url
    );

    let error = decrypt(
        &recorded.tampered_frank_tag_resigned_wire,
        &recorded.receiver.user_uuid,
        &b64u(&recorded.receiver.agreement_private_key_base64_url),
    )
    .expect_err("the tag is bound to the ciphertext");
    assert_eq!(
        error.category(),
        FscpDecryptFailureCategory::BodyDecryptFailed
    );
}
