//! Port of `products/fscp/ts/src/franking_vector.test.ts`: the reference
//! implementation of `franking.ts` reproduces `franking-v1.json`
//! byte-for-byte (commit input, tag, receipt payload) and passes the full jury
//! verification path; each declared negative fails with its declared reason.
//! The vector franks the message of `fscp-message-transcript-v1.json`, so the
//! complaint is provable for a real transcript.
//!
//! Every case is exercised through this crate's franking façade
//! ([`crate::franking`]) rather than through `fscp-crypto` directly.

use fscp_core::WIRE_PREFIX;
use fscp_crypto::aead::AeadKey;
use fscp_crypto::base64url;
use fscp_crypto::ed25519::{Ed25519PublicKey, Ed25519Signature};
use fscp_crypto::random::{SecureRandom, random_bytes};
use fscp_crypto::x25519::X25519SecretKey;
use serde_json::Value;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::{
    FSCP_FRANK_TAG_BYTES, FSCP_FRANKING_DISCLOSURE_NONCE_BYTES,
    FSCP_FRANKING_REPORT_CONTENT_KEY_BYTES, FrankCommitContextV1, FrankComplaintTupleV1,
    FrankReceiptContextV1, FrankTag, FrankVerificationV1, FrankingComplaintDisclosureInputV1,
    FrankingKey, FrankingWrapTarget, ServerFrankReceiptV1, assemble_franking_report_v1,
    encode_franking_complaint_disclosure_v1, frank_commit_input_v1, frank_receipt_payload_v1,
    open_franking_disclosure_v1, peek_fscp_wire_frank_tag_base64_url,
    seal_franking_complaint_disclosure_v1, seal_franking_disclosure_v1,
    unwrap_report_content_key_v1, verify_franked_complaint_v1, wrap_report_content_key_v1,
};

const FRANKING_VECTOR: &str =
    include_str!("../../../../../documents/test-vectors/franking-v1.json");
const TRANSCRIPT_VECTOR: &str =
    include_str!("../../../../../documents/test-vectors/fscp-message-transcript-v1.json");

const SAMPLE_USER: &str = "11111111-1111-1111-1111-111111111111";
const SAMPLE_DEVICE: &str = "22222222-2222-2222-2222-222222222222";
const SAMPLE_PERSISTED: &str = "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb";

fn vector(source: &str) -> Value {
    serde_json::from_str(source).expect("checked-in vector is valid JSON")
}

fn b64u(value: &str) -> Vec<u8> {
    base64url::decode(value).expect("vector value is canonical base64url")
}

fn str_field<'a>(object: &'a Value, key: &str) -> &'a str {
    object
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("vector field `{key}` is a string"))
}

fn json_uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("vector uuid parses")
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

fn golden_tuple(haystack: &Value) -> FrankComplaintTupleV1 {
    let uuids = &haystack["uuids"];
    FrankComplaintTupleV1 {
        plaintext_utf8: str_field(haystack, "plaintextUtf8").as_bytes().to_vec(),
        franking_key: FrankingKey::from_slice(&b64u(str_field(haystack, "frankingKeyBase64Url")))
            .expect("32-byte franking key"),
        frank_tag: FrankTag::from_slice(&b64u(str_field(haystack, "frankTagBase64Url")))
            .expect("32-byte frank tag"),
        receipt: sample_receipt_from(haystack),
        commit: FrankCommitContextV1 {
            conversation_uuid: json_uuid(str_field(uuids, "conversationUuid")),
            message_uuid: json_uuid(str_field(uuids, "messageUuid")),
            sender_user_uuid: json_uuid(str_field(uuids, "senderUserUuid")),
            sender_device_uuid: json_uuid(str_field(uuids, "senderDeviceUuid")),
            receiver_user_uuid: json_uuid(str_field(uuids, "receiverUserUuid")),
            created_at: str_field(haystack, "createdAt").to_string(),
        },
    }
}

fn sample_receipt_from(haystack: &Value) -> ServerFrankReceiptV1 {
    let receipt = &haystack["receipt"];
    ServerFrankReceiptV1 {
        signature_base64_url: str_field(receipt, "signatureBase64Url").to_string(),
        server_franking_key_id: str_field(receipt, "serverFrankingKeyId").to_string(),
        server_received_at: str_field(receipt, "serverReceivedAt").to_string(),
    }
}

fn server_public_key(haystack: &Value) -> Ed25519PublicKey {
    Ed25519PublicKey::from_slice(&b64u(str_field(
        &haystack["server"],
        "frankingPublicKeyBase64Url",
    )))
    .expect("ed25519 public key")
}

fn signature(bytes: &[u8]) -> Ed25519Signature {
    Ed25519Signature::from_slice(bytes).expect("ed25519 signature")
}

fn sample_disclosure_input(
    plaintext: &[u8],
    franking_key: Option<&str>,
    frank_tag: Option<&str>,
    receipt: Option<ServerFrankReceiptV1>,
) -> FrankingComplaintDisclosureInputV1 {
    FrankingComplaintDisclosureInputV1 {
        plaintext_utf8: plaintext.to_vec(),
        franking_key_base64_url: franking_key.map(str::to_string),
        frank_tag_base64_url: frank_tag.map(str::to_string),
        server_frank_receipt: receipt,
        message_uuid: "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa".to_string(),
        persisted_message_uuid: SAMPLE_PERSISTED.to_string(),
        conversation_uuid: "cccccccc-cccc-cccc-cccc-cccccccccccc".to_string(),
        sender_user_uuid: "dddddddd-dddd-dddd-dddd-dddddddddddd".to_string(),
        sender_device_uuid: "eeeeeeee-eeee-eeee-eeee-eeeeeeeeeeee".to_string(),
        receiver_user_uuid: "ffffffff-ffff-ffff-ffff-ffffffffffff".to_string(),
        created_at: "2026-01-01T00:00:00.000Z".to_string(),
    }
}

// ── Golden vector ─────────────────────────────────────────────────────────────

#[test]
fn franks_exactly_the_message_of_the_transcript_vector() {
    let franking = vector(FRANKING_VECTOR);
    let transcript = vector(TRANSCRIPT_VECTOR);
    assert_eq!(
        str_field(&franking, "plaintextUtf8"),
        str_field(&transcript, "plaintextUtf8")
    );
    assert_eq!(
        str_field(&franking["uuids"], "messageUuid"),
        str_field(&transcript["uuids"], "messageUuid")
    );
    assert_eq!(
        str_field(&franking, "createdAt"),
        str_field(&transcript, "createdAt")
    );
}

#[test]
fn commit_input_matches_the_golden_including_the_plaintext_hash() {
    let franking = vector(FRANKING_VECTOR);
    let tuple = golden_tuple(&franking);
    let commit_input = frank_commit_input_v1(&tuple.commit, &tuple.plaintext_utf8);
    assert_eq!(commit_input, str_field(&franking, "commitInputUtf8"));
    assert!(commit_input.contains(str_field(&franking, "plaintextSha256Base64Url")));
}

#[test]
fn frank_tag_is_hmac_sha256_of_the_commit_input() {
    let franking = vector(FRANKING_VECTOR);
    let key = FrankingKey::from_slice(&b64u(str_field(&franking, "frankingKeyBase64Url")))
        .expect("32-byte franking key");
    let tag = key.commit_tag(str_field(&franking, "commitInputUtf8"));
    assert_eq!(tag.as_bytes().len(), FSCP_FRANK_TAG_BYTES);
    assert_eq!(
        base64url::encode(tag.as_bytes()),
        str_field(&franking, "frankTagBase64Url")
    );
}

#[test]
fn receipt_payload_matches_the_golden() {
    let franking = vector(FRANKING_VECTOR);
    let uuids = &franking["uuids"];
    let payload = frank_receipt_payload_v1(&FrankReceiptContextV1 {
        frank_tag_base64_url: str_field(&franking, "frankTagBase64Url").to_string(),
        message_uuid: json_uuid(str_field(uuids, "messageUuid")),
        conversation_uuid: json_uuid(str_field(uuids, "conversationUuid")),
        sender_user_uuid: json_uuid(str_field(uuids, "senderUserUuid")),
        receiver_user_uuid: json_uuid(str_field(uuids, "receiverUserUuid")),
        server_received_at: str_field(&franking["receipt"], "serverReceivedAt").to_string(),
    });
    assert_eq!(payload, str_field(&franking, "receiptPayloadUtf8"));
}

#[test]
fn the_full_jury_path_passes_on_the_golden_tuple() {
    let franking = vector(FRANKING_VECTOR);
    let tuple = golden_tuple(&franking);
    let verdict = verify_franked_complaint_v1(
        &tuple,
        &signature(&b64u(&tuple.receipt.signature_base64_url)),
        &server_public_key(&franking),
    );
    assert_eq!(
        verdict,
        FrankVerificationV1::Verified {
            commit_input_utf8: str_field(&franking, "commitInputUtf8").to_string(),
            receipt_payload_utf8: str_field(&franking, "receiptPayloadUtf8").to_string(),
        }
    );
}

// ── Declared negatives ────────────────────────────────────────────────────────

fn negative<'a>(franking: &'a Value, case_id: &str) -> &'a Value {
    franking["negatives"]
        .as_array()
        .expect("negatives array")
        .iter()
        .find(|negative| str_field(negative, "caseId") == case_id)
        .unwrap_or_else(|| panic!("declared negative `{case_id}` exists"))
}

fn negative_verdict(franking: &Value, negative: &Value) -> FrankVerificationV1 {
    let mut tuple = golden_tuple(franking);
    if let Some(plaintext) = negative.get("plaintextUtf8").and_then(Value::as_str) {
        tuple.plaintext_utf8 = plaintext.as_bytes().to_vec();
    }
    if let Some(key) = negative.get("frankingKeyBase64Url").and_then(Value::as_str) {
        tuple.franking_key = FrankingKey::from_slice(&b64u(key)).expect("32-byte substitute key");
    }
    if let Some(message_uuid) = negative.get("messageUuid").and_then(Value::as_str) {
        tuple.commit.message_uuid = json_uuid(message_uuid);
    }
    if let Some(server_received_at) = negative.get("serverReceivedAt").and_then(Value::as_str) {
        tuple.receipt.server_received_at = server_received_at.to_string();
    }
    let signature_base64_url = negative
        .get("receiptSignatureBase64Url")
        .and_then(Value::as_str)
        .unwrap_or_else(|| str_field(&franking["receipt"], "signatureBase64Url"));
    verify_franked_complaint_v1(
        &tuple,
        &signature(&b64u(signature_base64_url)),
        &server_public_key(franking),
    )
}

#[test]
fn plaintext_tampered_fails_with_commit_mismatch() {
    let franking = vector(FRANKING_VECTOR);
    let case = negative(&franking, "plaintext_tampered");
    assert_eq!(str_field(case, "expectedFailure"), "commit-mismatch");
    assert_eq!(
        negative_verdict(&franking, case),
        FrankVerificationV1::CommitMismatch
    );
}

#[test]
fn franking_key_wrong_fails_with_commit_mismatch() {
    let franking = vector(FRANKING_VECTOR);
    let case = negative(&franking, "franking_key_wrong");
    assert_eq!(str_field(case, "expectedFailure"), "commit-mismatch");
    assert_eq!(
        negative_verdict(&franking, case),
        FrankVerificationV1::CommitMismatch
    );
}

#[test]
fn receipt_signature_tampered_fails_with_receipt_signature_invalid() {
    let franking = vector(FRANKING_VECTOR);
    let case = negative(&franking, "receipt_signature_tampered");
    assert_eq!(
        str_field(case, "expectedFailure"),
        "receipt-signature-invalid"
    );
    assert_eq!(
        negative_verdict(&franking, case),
        FrankVerificationV1::ReceiptSignatureInvalid
    );
}

#[test]
fn message_uuid_mismatch_fails_with_commit_mismatch() {
    let franking = vector(FRANKING_VECTOR);
    let case = negative(&franking, "message_uuid_mismatch");
    assert_eq!(str_field(case, "expectedFailure"), "commit-mismatch");
    assert_eq!(
        negative_verdict(&franking, case),
        FrankVerificationV1::CommitMismatch
    );
}

#[test]
fn receipt_time_mismatch_fails_with_receipt_signature_invalid() {
    let franking = vector(FRANKING_VECTOR);
    let case = negative(&franking, "receipt_time_mismatch");
    assert_eq!(
        str_field(case, "expectedFailure"),
        "receipt-signature-invalid"
    );
    assert_eq!(
        negative_verdict(&franking, case),
        FrankVerificationV1::ReceiptSignatureInvalid
    );
}

// ── Key/tag shape, disclosure and report-key wrap ─────────────────────────────

#[test]
fn franking_key_is_strictly_32_bytes_and_tags_compare_in_constant_time() {
    assert!(FrankingKey::from_slice(&[0_u8; 16]).is_err());
    assert!(FrankingKey::from_slice(&[0_u8; 33]).is_err());
    assert!(FrankingKey::from_slice(&[0_u8; 32]).is_ok());

    let same: (&[u8], &[u8]) = (&[1, 2], &[1, 2]);
    let differs: (&[u8], &[u8]) = (&[1, 2], &[1, 3]);
    let shorter: (&[u8], &[u8]) = (&[1], &[1, 0]);
    assert!(bool::from(same.0.ct_eq(same.1)));
    assert!(!bool::from(differs.0.ct_eq(differs.1)));
    assert!(!bool::from(shorter.0.ct_eq(shorter.1)));
}

#[test]
fn disclosure_seal_roundtrips_as_nonce_then_ciphertext_with_the_domain_aad() {
    let mut rng = sequence_random();
    let plaintext = br#"{"v":1,"persistedMessageUuid":"x"}"#;
    let seal = seal_franking_disclosure_v1(&mut rng, plaintext).expect("seal");
    assert_eq!(
        seal.report_content_key.as_bytes().len(),
        FSCP_FRANKING_REPORT_CONTENT_KEY_BYTES
    );
    assert!(seal.sealed.len() > FSCP_FRANKING_DISCLOSURE_NONCE_BYTES);
    let opened = open_franking_disclosure_v1(&seal.sealed, &seal.report_content_key).expect("open");
    assert_eq!(opened.as_slice(), plaintext);
}

#[test]
fn base64url_encoding_is_url_safe_and_unpadded() {
    assert_eq!(base64url::encode(&[1_u8, 2, 3]), "AQID");
    let all_bytes: Vec<u8> = (0..=255_u8).collect();
    let encoded = base64url::encode(&all_bytes);
    assert!(!encoded.contains('+'));
    assert!(!encoded.contains('/'));
    assert!(!encoded.contains('='));
    assert_eq!(b64u(&encoded), all_bytes);
}

#[test]
fn complaint_disclosure_encodes_the_aead_plaintext_bytes_not_preview_text() {
    let mut rng = sequence_random();
    let plaintext_utf8 = br#"{"type":"blocks","pad":"000"}"#.to_vec();
    let receipt = ServerFrankReceiptV1 {
        signature_base64_url: "sig".to_string(),
        server_franking_key_id: "kid".to_string(),
        server_received_at: "2026-01-01T00:00:00.000Z".to_string(),
    };
    let encoded = encode_franking_complaint_disclosure_v1(&sample_disclosure_input(
        &plaintext_utf8,
        Some("kf"),
        Some("tag"),
        Some(receipt),
    ));
    let json: Value = serde_json::from_slice(&encoded).expect("disclosure json");
    assert_eq!(
        b64u(str_field(&json, "plaintextUtf8Base64Url")),
        plaintext_utf8
    );
    assert_eq!(str_field(&json, "frankingKeyBase64Url"), "kf");

    let sealed = seal_franking_complaint_disclosure_v1(
        &mut rng,
        &sample_disclosure_input(&plaintext_utf8, None, None, None),
    )
    .expect("seal");
    assert!(sealed.disclosure_ciphertext.len() > 8);
    assert!(!sealed.disclosure_ciphertext.contains('+'));
    assert!(!sealed.disclosure_ciphertext.contains('/'));
}

#[test]
fn wraps_the_report_content_key_to_a_device_agreement_key() {
    let mut rng = sequence_random();
    let recipient = X25519SecretKey::from_bytes(rand_bytes::<32>(&mut rng));
    let report_content_key = AeadKey::from_bytes(rand_bytes::<32>(&mut rng));
    let target = FrankingWrapTarget {
        user_uuid: SAMPLE_USER,
        device_uuid: SAMPLE_DEVICE,
        agreement_public_key: recipient.public_key(),
    };
    let wrapped =
        wrap_report_content_key_v1(&mut rng, &report_content_key, SAMPLE_PERSISTED, &target)
            .expect("wrap");
    let unwrapped = unwrap_report_content_key_v1(
        &wrapped.wrapped_key,
        SAMPLE_PERSISTED,
        target.user_uuid,
        target.device_uuid,
        &recipient,
    )
    .expect("unwrap");
    assert_eq!(unwrapped.as_bytes(), report_content_key.as_bytes());

    let assembled = assemble_franking_report_v1(
        &mut rng,
        &sample_disclosure_input(b"pt", None, None, None),
        &[target],
    )
    .expect("assemble");
    assert_eq!(assembled.wraps.len(), 1);
    assert!(assembled.disclosure_ciphertext.len() > 8);
}

// ── peekFscpWireFrankTagBase64Url ─────────────────────────────────────────────

#[test]
fn peek_reads_the_frank_tag_from_the_envelope_json_without_decrypting() {
    let tagged = format!(
        "{WIRE_PREFIX}{}",
        base64url::encode(br#"{"frankTagBase64Url":"tag"}"#)
    );
    assert_eq!(
        peek_fscp_wire_frank_tag_base64_url(Some(&tagged)).as_deref(),
        Some("tag")
    );

    let untagged = format!("{WIRE_PREFIX}{}", base64url::encode(b"{}"));
    assert_eq!(peek_fscp_wire_frank_tag_base64_url(Some(&untagged)), None);
    assert_eq!(peek_fscp_wire_frank_tag_base64_url(Some("not-fscp")), None);
    assert_eq!(peek_fscp_wire_frank_tag_base64_url(None), None);
}
