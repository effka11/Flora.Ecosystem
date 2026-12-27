//! Port of `products/fscp/ts/src/franking_disclosure.test.ts`: the reviewer path
//! of franking.md §4.4, §4.6, §4.7 — strict tuple parsing, plaintext for display,
//! and the façade that pairs the blocks with a verdict.
//!
//! The tuple comes from the complainant, so the negatives here are "the
//! complainant handed us this": a foreign version, an extra field, a non-UUID, a
//! broken base64url, truncated JSON. Every one must fail closed instead of
//! yielding half a tuple. The source of truth for the blocks is not an expectation
//! in this file but another path of the same crate: `decrypt_fscp_wire_envelope*`
//! on the same message.

use fscp_crypto::CryptoError;
use fscp_crypto::aead::AeadKey;
use fscp_crypto::base64url;
use fscp_crypto::ed25519::Ed25519PublicKey;
use fscp_crypto::franking::{
    FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS, FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES,
};
use fscp_crypto::x25519::X25519SecretKey;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    BuildFscpWireEnvelopeParams, DecryptFscpWireEnvelopeParams, FrankReceiptContextV1,
    FrankedPlaintextError, FrankingComplaintDisclosureInputV1, FrankingComplaintDisclosureV1,
    FrankingComplaintMissingFieldV1, FrankingComplaintReviewV1, FrankingComplaintVerdictV1,
    FrankingError, FrankingWrapTarget, FscpDecryptedWire, FscpEnvelopeWire, FscpMessageBlock,
    FscpMessagePlaintext, FscpWireClock, PlaintextError, ServerFrankReceiptV1,
    assemble_franking_report_v1, build_fscp_wire_envelope, decode_franking_complaint_disclosure_v1,
    decrypt_fscp_wire_envelope, decrypt_fscp_wire_envelope_detailed,
    encode_franking_complaint_disclosure_v1, frank_receipt_payload_v1, franking_public_key,
    pad_plaintext_json_v1, parse_franked_plaintext_v1,
    review_franking_complaint_bundle_v2_from_base64_url, review_franking_complaint_disclosure_v1,
    review_franking_complaint_disclosure_v1_from_base64_url, review_franking_complaint_record_v1,
    seal_franking_complaint_disclosure_v1, seal_franking_disclosure_v1, sign_frank_receipt,
    unwrap_report_content_key_v1,
};

const TRANSCRIPT: &str =
    include_str!("../../../../../documents/test-vectors/fscp-message-transcript-v1.json");

const SENDER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const RECEIVER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const PERSISTED_MESSAGE: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const SERVER_RECEIVED_AT: &str = "2026-08-22T12:00:00.123Z";
const BOOTSTRAP_DEVICE_UUID: &str = "00000000-0000-4000-8000-000000000002";

fn sequence_random() -> impl FnMut(&mut [u8]) -> Result<(), CryptoError> {
    let mut next = 0_u8;
    move |dst: &mut [u8]| {
        for slot in dst {
            *slot = next;
            next = next.wrapping_add(1);
        }
        Ok(())
    }
}

// ── 1. Strict tuple parsing ───────────────────────────────────────────────────

fn sample_complaint() -> FrankingComplaintDisclosureInputV1 {
    FrankingComplaintDisclosureInputV1 {
        plaintext_utf8: pad_plaintext_json_v1(r#"{"type":"blocks","version":1,"blocks":[]}"#)
            .into_bytes(),
        franking_key_base64_url: Some(base64url::encode(&[7_u8; 32])),
        frank_tag_base64_url: Some(base64url::encode(&[9_u8; 32])),
        server_frank_receipt: Some(ServerFrankReceiptV1 {
            signature_base64_url: base64url::encode(&[3_u8; 64]),
            server_franking_key_id: "franking-key-1".to_string(),
            server_received_at: SERVER_RECEIVED_AT.to_string(),
        }),
        message_uuid: "11111111-1111-4111-8111-111111111111".to_string(),
        persisted_message_uuid: PERSISTED_MESSAGE.to_string(),
        conversation_uuid: "22222222-2222-4222-8222-222222222222".to_string(),
        sender_user_uuid: SENDER.to_string(),
        sender_device_uuid: BOOTSTRAP_DEVICE_UUID.to_string(),
        receiver_user_uuid: RECEIVER.to_string(),
        created_at: "2026-08-22T11:59:59.001Z".to_string(),
    }
}

fn expected_record(input: &FrankingComplaintDisclosureInputV1) -> FrankingComplaintDisclosureV1 {
    FrankingComplaintDisclosureV1 {
        v: 1,
        plaintext_utf8_base64_url: base64url::encode(&input.plaintext_utf8),
        franking_key_base64_url: input.franking_key_base64_url.clone(),
        frank_tag_base64_url: input.frank_tag_base64_url.clone(),
        server_frank_receipt: input.server_frank_receipt.clone(),
        message_uuid: input.message_uuid.clone(),
        persisted_message_uuid: input.persisted_message_uuid.clone(),
        conversation_uuid: input.conversation_uuid.clone(),
        sender_user_uuid: input.sender_user_uuid.clone(),
        sender_device_uuid: input.sender_device_uuid.clone(),
        receiver_user_uuid: input.receiver_user_uuid.clone(),
        created_at: input.created_at.clone(),
    }
}

fn encode(input: &FrankingComplaintDisclosureInputV1) -> Vec<u8> {
    encode_franking_complaint_disclosure_v1(input)
}

fn mutated_bytes(mutate: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut value: Value =
        serde_json::from_slice(&encode(&sample_complaint())).expect("tuple json");
    mutate(&mut value);
    serde_json::to_vec(&value).expect("json")
}

fn assert_decode_error(bytes: &[u8], expected: &str) {
    let error = decode_franking_complaint_disclosure_v1(bytes)
        .expect_err("the decoder must refuse this record");
    assert!(
        format!("{error}").contains(expected),
        "expected an error containing {expected:?}, got {error}"
    );
}

#[test]
fn decode_of_encode_matches_every_field() {
    let input = sample_complaint();
    let decoded = decode_franking_complaint_disclosure_v1(&encode(&input)).expect("record decodes");

    assert_eq!(decoded, expected_record(&input));
    assert_eq!(
        base64url::decode(&decoded.plaintext_utf8_base64_url).expect("base64url"),
        input.plaintext_utf8
    );
}

#[test]
fn untagged_v1_null_fields_survive_the_roundtrip_as_null() {
    let input = FrankingComplaintDisclosureInputV1 {
        franking_key_base64_url: None,
        frank_tag_base64_url: None,
        server_frank_receipt: None,
        ..sample_complaint()
    };
    let decoded = decode_franking_complaint_disclosure_v1(&encode(&input)).expect("record decodes");

    assert_eq!(decoded, expected_record(&input));
    assert_eq!(decoded.franking_key_base64_url, None);
    assert_eq!(decoded.frank_tag_base64_url, None);
    assert_eq!(decoded.server_frank_receipt, None);
}

#[test]
fn re_encoding_a_decoded_record_is_byte_identical() {
    let original = encode(&sample_complaint());
    let decoded = decode_franking_complaint_disclosure_v1(&original).expect("record decodes");
    let re_encoded = encode(&FrankingComplaintDisclosureInputV1 {
        plaintext_utf8: base64url::decode(&decoded.plaintext_utf8_base64_url).expect("base64url"),
        franking_key_base64_url: decoded.franking_key_base64_url,
        frank_tag_base64_url: decoded.frank_tag_base64_url,
        server_frank_receipt: decoded.server_frank_receipt,
        message_uuid: decoded.message_uuid,
        persisted_message_uuid: decoded.persisted_message_uuid,
        conversation_uuid: decoded.conversation_uuid,
        sender_user_uuid: decoded.sender_user_uuid,
        sender_device_uuid: decoded.sender_device_uuid,
        receiver_user_uuid: decoded.receiver_user_uuid,
        created_at: decoded.created_at,
    });

    assert_eq!(re_encoded, original);
}

#[test]
fn a_foreign_version_is_rejected_before_the_field_set() {
    assert_decode_error(
        &mutated_bytes(|value| {
            value["v"] = json!(2);
        }),
        "version v=2 is not supported; expected v=1",
    );
}

#[test]
fn broken_base64url_is_rejected() {
    assert_decode_error(
        &mutated_bytes(|value| {
            value["frankTagBase64Url"] = json!("AA+/BB==");
        }),
        "frankTagBase64Url: not unpadded base64url",
    );
}

#[test]
fn a_non_uuid_is_rejected() {
    assert_decode_error(
        &mutated_bytes(|value| {
            value["messageUuid"] = json!("12345");
        }),
        "messageUuid: expected a UUID in 8-4-4-4-12 form",
    );
}

#[test]
fn truncated_json_is_rejected() {
    let encoded = encode(&sample_complaint());
    assert_decode_error(
        &encoded[..encoded.len().min(64)],
        "bytes do not parse as JSON",
    );
}

#[test]
fn an_extra_field_is_rejected() {
    assert_decode_error(
        &mutated_bytes(|value| {
            value["reporterNote"] = json!("hi");
        }),
        "unexpected field `reporterNote`",
    );
}

#[test]
fn strictness_covers_missing_fields_shape_and_the_nested_receipt() {
    assert_decode_error(
        &mutated_bytes(|value| {
            value.as_object_mut().expect("object").remove("createdAt");
        }),
        "missing field `createdAt`",
    );
    assert_decode_error(
        &mutated_bytes(|value| {
            value.as_object_mut().expect("object").remove("v");
        }),
        "missing version field `v`; only v=1 is supported",
    );
    assert_decode_error(
        &mutated_bytes(|value| {
            value["serverFrankReceipt"] = json!("sig");
        }),
        "serverFrankReceipt: expected an object or null",
    );
    assert_decode_error(
        &mutated_bytes(|value| {
            value["serverFrankReceipt"]["keyEpoch"] = json!(2);
        }),
        "serverFrankReceipt: unexpected field `keyEpoch`",
    );
    assert_decode_error(
        &mutated_bytes(|value| {
            value["serverFrankReceipt"]["signatureBase64Url"] = Value::Null;
        }),
        "serverFrankReceipt.signatureBase64Url: expected a string",
    );
    // A base64url length of 1 (mod 4) cannot encode whole bytes; libsodium
    // rejects it as well.
    assert_decode_error(
        &mutated_bytes(|value| {
            value["frankingKeyBase64Url"] = json!("AAAAA");
        }),
        "frankingKeyBase64Url: not unpadded base64url",
    );
    assert_decode_error(b"[]", "expected a JSON object");
}

// ── 2. Plaintext for display ──────────────────────────────────────────────────

fn test_clock() -> FscpWireClock {
    FscpWireClock {
        message_uuid: Uuid::parse_str("33333333-3333-4333-8333-333333333333").expect("uuid"),
        message_key_id: Uuid::parse_str("44444444-4444-4444-8444-444444444444").expect("uuid"),
        created_at: "2026-08-22T11:00:00.000Z".to_string(),
    }
}

struct Party {
    agreement: [u8; 32],
    signing_seed: [u8; 32],
}

impl Party {
    fn new(seed: u8) -> Self {
        Self {
            agreement: [seed; 32],
            signing_seed: [seed ^ 0x5a; 32],
        }
    }

    fn agreement_public(&self) -> [u8; 32] {
        *X25519SecretKey::from_bytes(self.agreement)
            .public_key()
            .as_bytes()
    }

    fn signing_private(&self) -> Vec<u8> {
        let keypair = fscp_crypto::ed25519::Ed25519Keypair::from_seed(&self.signing_seed);
        let mut bytes = Vec::with_capacity(64);
        bytes.extend_from_slice(&self.signing_seed);
        bytes.extend_from_slice(keypair.public_key().as_bytes());
        bytes
    }
}

fn wire_with_payload(payload: Value) -> FscpDecryptedWire {
    let mut rng = sequence_random();
    let sender = Party::new(0x01);
    let receiver = Party::new(0x02);
    let wire = build_fscp_wire_envelope(
        &mut rng,
        &test_clock(),
        &BuildFscpWireEnvelopeParams {
            sender_user_uuid: Uuid::parse_str(SENDER).expect("uuid"),
            receiver_user_uuid: Uuid::parse_str(RECEIVER).expect("uuid"),
            sender_agreement_private_key: sender.agreement,
            sender_signing_private_key: sender.signing_private(),
            receiver_agreement_public_key: receiver.agreement_public(),
            message_body: None,
            message_payload: Some(payload),
            emit_frank_tag: true,
        },
    )
    .expect("wire builds");
    decrypt_fscp_wire_envelope_detailed(&DecryptFscpWireEnvelopeParams {
        wire: &wire,
        viewer_user_uuid: RECEIVER,
        agreement_private_key: &receiver.agreement,
        allow_unsigned_legacy: false,
    })
    .expect("wire decrypts")
}

#[test]
fn on_the_transcript_vector_bytes_the_blocks_match_the_recipient_decrypt() {
    let transcript: Value = serde_json::from_str(TRANSCRIPT).expect("transcript vector is JSON");
    let via_decrypt = decrypt_fscp_wire_envelope(&DecryptFscpWireEnvelopeParams {
        wire: transcript["wire"].as_str().expect("wire"),
        viewer_user_uuid: transcript["uuids"]["receiverUserUuid"]
            .as_str()
            .expect("receiver uuid"),
        agreement_private_key: &base64url::decode(
            transcript["keys"]["receiverAgreementPrivateKeyBase64Url"]
                .as_str()
                .expect("receiver key"),
        )
        .expect("base64url"),
        allow_unsigned_legacy: false,
    })
    .expect("transcript wire decrypts");
    let via_disclosure = parse_franked_plaintext_v1(
        transcript["plaintextUtf8"]
            .as_str()
            .expect("plaintext")
            .as_bytes(),
    )
    .expect("tuple plaintext parses");

    assert_eq!(via_disclosure, via_decrypt);
    assert_eq!(
        via_disclosure.blocks,
        vec![FscpMessageBlock::Text {
            body: transcript["text"].as_str().expect("text").to_string()
        }]
    );
}

#[test]
fn padding_is_removed_and_never_reaches_the_reviewer_blocks() {
    let detailed = wire_with_payload(json!({
        "type": "blocks",
        "version": 1,
        "blocks": [{ "kind": "text", "body": "паддинг не должен доехать до ревьюера" }],
        "clientCreatedAt": "2026-08-22T11:00:00.000Z",
    }));
    let padded_json = String::from_utf8(detailed.plaintext_utf8.clone()).expect("utf8");
    assert!(padded_json.contains("\"pad\":\""));
    assert!(padded_json.contains("\"frankingKeyBase64Url\":"));

    let parsed = parse_franked_plaintext_v1(&detailed.plaintext_utf8).expect("plaintext parses");
    assert_eq!(parsed, detailed.plaintext);

    let value = serde_json::to_value(&parsed).expect("json");
    let object = value.as_object().expect("object");
    assert_eq!(object.len(), 4);
    assert!(object.contains_key("type"));
    assert!(object.contains_key("version"));
    assert!(object.contains_key("blocks"));
    assert!(object.contains_key("clientCreatedAt"));
    assert!(!object.contains_key("pad"));
    assert!(!object.contains_key("frankingKeyBase64Url"));
}

#[test]
fn an_unknown_block_kind_arrives_as_the_same_placeholder_as_on_decrypt() {
    let detailed = wire_with_payload(json!({
        "type": "blocks",
        "version": 1,
        "blocks": [
            { "kind": "text", "body": "старый клиент" },
            { "kind": "hologram", "payload": "из более новой схемы" },
        ],
        "clientCreatedAt": "2026-08-22T11:05:00.000Z",
    }));

    let parsed = parse_franked_plaintext_v1(&detailed.plaintext_utf8).expect("plaintext parses");
    assert_eq!(
        parsed.blocks,
        vec![
            FscpMessageBlock::Text {
                body: "старый клиент".to_string()
            },
            FscpMessageBlock::Unknown {
                original_kind: "hologram".to_string()
            },
        ]
    );
    assert_eq!(parsed, detailed.plaintext);
}

#[test]
fn a_media_block_keeps_its_metadata_and_aes_key_as_is() {
    let detailed = wire_with_payload(json!({
        "type": "blocks",
        "version": 1,
        "blocks": [{
            "kind": "image",
            "assetUuid": "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
            "contentType": "image/webp",
            "encryption": {
                "algorithm": "aes-gcm",
                "keyBase64Url": base64url::encode(&[5_u8; 32]),
                "nonceBase64Url": base64url::encode(&[6_u8; 12]),
            },
        }],
        "clientCreatedAt": "2026-08-22T11:10:00.000Z",
    }));

    assert_eq!(
        parse_franked_plaintext_v1(&detailed.plaintext_utf8)
            .expect("plaintext parses")
            .blocks,
        vec![FscpMessageBlock::Image {
            asset_uuid: "dddddddd-dddd-4ddd-8ddd-dddddddddddd".to_string(),
            content_type: "image/webp".to_string(),
            encryption: crate::FscpAssetEncryption {
                algorithm: "aes-gcm".to_string(),
                key_base64_url: base64url::encode(&[5_u8; 32]),
                nonce_base64_url: Some(base64url::encode(&[6_u8; 12])),
                version: None,
                header_base64_url: None,
                chunk_size: None,
                size: None,
            },
        }]
    );
}

#[test]
fn a_v2_media_block_keeps_every_stream_field_and_a_broken_one_drops_it() {
    let key = base64url::encode(&[5_u8; 32]);
    let header = base64url::encode(&[7_u8; 24]);
    let block = |encryption: Value| {
        json!({
            "type": "blocks",
            "version": 1,
            "blocks": [{
                "kind": "image",
                "assetUuid": "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
                "contentType": "image/webp",
                "encryption": encryption,
            }],
            "clientCreatedAt": "2026-08-22T11:12:00.000Z",
        })
    };
    let valid = json!({
        "version": 2,
        "algorithm": "xchacha20-poly1305-stream",
        "keyBase64Url": key,
        "headerBase64Url": header,
        "chunkSize": 65536,
        "size": 123_456,
    });

    let detailed = wire_with_payload(block(valid.clone()));
    assert_eq!(
        parse_franked_plaintext_v1(&detailed.plaintext_utf8)
            .expect("plaintext parses")
            .blocks,
        vec![FscpMessageBlock::Image {
            asset_uuid: "dddddddd-dddd-4ddd-8ddd-dddddddddddd".to_string(),
            content_type: "image/webp".to_string(),
            encryption: crate::FscpAssetEncryption {
                algorithm: "xchacha20-poly1305-stream".to_string(),
                key_base64_url: key,
                nonce_base64_url: None,
                version: Some(2),
                header_base64_url: Some(header),
                chunk_size: Some(65_536),
                size: Some(123_456),
            },
        }]
    );

    let mut broken = valid;
    broken["chunkSize"] = json!(32_768);
    let detailed = wire_with_payload(block(broken));
    assert_eq!(
        parse_franked_plaintext_v1(&detailed.plaintext_utf8)
            .expect("plaintext parses")
            .blocks,
        vec![FscpMessageBlock::Unknown {
            original_kind: "image".to_string(),
        }]
    );
}

#[test]
fn non_json_and_non_plaintext_bytes_are_typed_errors() {
    assert_eq!(
        parse_franked_plaintext_v1(b"not json"),
        Err(FrankedPlaintextError::InvalidJson)
    );
    assert_eq!(
        parse_franked_plaintext_v1(br#"{"type":"blocks"}"#),
        Err(FrankedPlaintextError::Plaintext(PlaintextError))
    );
}

// ── 3. Reviewer façade ────────────────────────────────────────────────────────

struct FrankedComplaint {
    envelope: FscpEnvelopeWire,
    detailed: FscpDecryptedWire,
    server_franking_seed: [u8; 32],
    complaint: FrankingComplaintDisclosureInputV1,
}

fn server_public_key(seed: &[u8; 32]) -> Ed25519PublicKey {
    Ed25519PublicKey::from_bytes(franking_public_key(seed))
}

fn franked_complaint(body: &str, emit_frank_tag: bool) -> FrankedComplaint {
    let mut rng = sequence_random();
    let sender = Party::new(0x11);
    let receiver = Party::new(0x22);
    let server_franking_seed = [0x99_u8; 32];
    let wire = build_fscp_wire_envelope(
        &mut rng,
        &test_clock(),
        &BuildFscpWireEnvelopeParams {
            sender_user_uuid: Uuid::parse_str(SENDER).expect("uuid"),
            receiver_user_uuid: Uuid::parse_str(RECEIVER).expect("uuid"),
            sender_agreement_private_key: sender.agreement,
            sender_signing_private_key: sender.signing_private(),
            receiver_agreement_public_key: receiver.agreement_public(),
            message_body: Some(body.to_string()),
            message_payload: None,
            emit_frank_tag,
        },
    )
    .expect("wire builds");
    let detailed = decrypt_fscp_wire_envelope_detailed(&DecryptFscpWireEnvelopeParams {
        wire: &wire,
        viewer_user_uuid: RECEIVER,
        agreement_private_key: &receiver.agreement,
        allow_unsigned_legacy: false,
    })
    .expect("wire decrypts");
    let envelope = detailed.envelope.clone();
    let frank_tag_base64_url = envelope.frank_tag_base64_url.clone();

    let server_frank_receipt = frank_tag_base64_url.as_ref().map(|tag| {
        let payload = frank_receipt_payload_v1(&FrankReceiptContextV1 {
            frank_tag_base64_url: tag.clone(),
            message_uuid: Uuid::parse_str(&envelope.message_uuid).expect("uuid"),
            conversation_uuid: Uuid::parse_str(&envelope.conversation_uuid).expect("uuid"),
            sender_user_uuid: Uuid::parse_str(&envelope.sender_user_uuid).expect("uuid"),
            receiver_user_uuid: Uuid::parse_str(RECEIVER).expect("uuid"),
            server_received_at: SERVER_RECEIVED_AT.to_string(),
        });
        ServerFrankReceiptV1 {
            signature_base64_url: base64url::encode(&sign_frank_receipt(
                &server_franking_seed,
                &payload,
            )),
            server_franking_key_id: "franking-key-1".to_string(),
            server_received_at: SERVER_RECEIVED_AT.to_string(),
        }
    });

    let complaint = FrankingComplaintDisclosureInputV1 {
        plaintext_utf8: detailed.plaintext_utf8.clone(),
        franking_key_base64_url: detailed.franking_key_base64_url.clone(),
        frank_tag_base64_url,
        server_frank_receipt,
        message_uuid: envelope.message_uuid.clone(),
        persisted_message_uuid: PERSISTED_MESSAGE.to_string(),
        conversation_uuid: envelope.conversation_uuid.clone(),
        sender_user_uuid: envelope.sender_user_uuid.clone(),
        sender_device_uuid: envelope.sender_device_uuid.clone(),
        receiver_user_uuid: RECEIVER.to_string(),
        created_at: envelope.created_at.clone(),
    };

    FrankedComplaint {
        envelope,
        detailed,
        server_franking_seed,
        complaint,
    }
}

fn review(
    fixture: &FrankedComplaint,
    complaint: &FrankingComplaintDisclosureInputV1,
) -> FrankingComplaintReviewV1 {
    let mut rng = sequence_random();
    let sealed = seal_franking_disclosure_v1(&mut rng, &encode(complaint)).expect("seals");
    review_franking_complaint_disclosure_v1(
        &sealed.sealed,
        &sealed.report_content_key,
        &server_public_key(&fixture.server_franking_seed),
    )
    .expect("reviews")
}

fn text_blocks(plaintext: &Option<FscpMessagePlaintext>) -> Vec<String> {
    plaintext
        .as_ref()
        .expect("blocks are present")
        .blocks
        .iter()
        .map(|block| match block {
            FscpMessageBlock::Text { body } => body.clone(),
            other => panic!("expected a text block, got {other:?}"),
        })
        .collect()
}

#[test]
fn a_real_wire_verifies_and_the_tuple_matches_what_the_recipient_opened() {
    let fixture = franked_complaint("недопустимое сообщение", true);
    let result = review(&fixture, &fixture.complaint);

    match &result.verification {
        FrankingComplaintVerdictV1::Verified {
            commit_input_utf8,
            receipt_payload_utf8,
        } => {
            assert!(commit_input_utf8.starts_with("flora.fscp.franking.v1 | "));
            assert!(receipt_payload_utf8.starts_with("flora.fscp.franking-receipt.v1 | "));
        }
        other => panic!("a real wire must verify, got {other:?}"),
    }
    assert_eq!(result.plaintext, Some(fixture.detailed.plaintext.clone()));
    assert_eq!(
        text_blocks(&result.plaintext),
        vec!["недопустимое сообщение".to_string()]
    );

    let tuple = result.tuple.as_ref().expect("tuple is materialised");
    assert_eq!(tuple.plaintext_utf8, fixture.detailed.plaintext_utf8);
    assert_eq!(
        tuple.frank_tag.as_bytes().as_slice(),
        base64url::decode(
            fixture
                .envelope
                .frank_tag_base64_url
                .as_deref()
                .expect("tag")
        )
        .expect("base64url")
    );
    assert_eq!(
        tuple.commit.conversation_uuid.to_string(),
        fixture.envelope.conversation_uuid
    );
    assert_eq!(
        tuple.commit.message_uuid.to_string(),
        fixture.envelope.message_uuid
    );
    assert_eq!(
        tuple.commit.sender_user_uuid.to_string(),
        fixture.envelope.sender_user_uuid
    );
    assert_eq!(
        tuple.commit.sender_device_uuid.to_string(),
        fixture.envelope.sender_device_uuid
    );
    assert_eq!(tuple.commit.receiver_user_uuid.to_string(), RECEIVER);
    assert_eq!(tuple.commit.created_at, fixture.envelope.created_at);
    assert_eq!(result.disclosure.persisted_message_uuid, PERSISTED_MESSAGE);
}

#[test]
fn a_substituted_plaintext_is_a_commit_mismatch_but_still_visible() {
    let fixture = franked_complaint("исходное сообщение", true);
    let original = String::from_utf8(fixture.detailed.plaintext_utf8.clone()).expect("utf8");
    let tampered = original.replace("исходное сообщение", "подмененное сообщ");
    assert_ne!(tampered, original);

    let result = review(
        &fixture,
        &FrankingComplaintDisclosureInputV1 {
            plaintext_utf8: tampered.into_bytes(),
            ..fixture.complaint.clone()
        },
    );

    assert_eq!(
        result.verification,
        FrankingComplaintVerdictV1::CommitMismatch
    );
    // The reviewer still sees what is being shown, or no refusal can be written.
    assert_eq!(
        text_blocks(&result.plaintext),
        vec!["подмененное сообщ".to_string()]
    );
}

#[test]
fn a_foreign_franking_key_is_a_commit_mismatch_with_a_materialised_tuple() {
    let fixture = franked_complaint("сообщение с чужим ключом", true);
    let result = review(
        &fixture,
        &FrankingComplaintDisclosureInputV1 {
            franking_key_base64_url: Some(base64url::encode(&[0x42_u8; 32])),
            ..fixture.complaint.clone()
        },
    );

    assert_eq!(
        result.verification,
        FrankingComplaintVerdictV1::CommitMismatch
    );
    assert!(result.tuple.is_some());
}

#[test]
fn a_corrupted_receipt_signature_is_receipt_signature_invalid() {
    let fixture = franked_complaint("сообщение с битой квитанцией", true);
    let receipt = fixture
        .complaint
        .server_frank_receipt
        .clone()
        .expect("fixture carries a receipt");
    let mut signature = base64url::decode(&receipt.signature_base64_url).expect("base64url");
    signature[0] ^= 0xff;

    let result = review(
        &fixture,
        &FrankingComplaintDisclosureInputV1 {
            server_frank_receipt: Some(ServerFrankReceiptV1 {
                signature_base64_url: base64url::encode(&signature),
                ..receipt
            }),
            ..fixture.complaint.clone()
        },
    );

    assert_eq!(
        result.verification,
        FrankingComplaintVerdictV1::ReceiptSignatureInvalid
    );
}

#[test]
fn a_receipt_signature_of_the_wrong_length_is_a_verdict_not_a_panic() {
    let fixture = franked_complaint("обрезанная подпись", true);
    let receipt = fixture
        .complaint
        .server_frank_receipt
        .clone()
        .expect("fixture carries a receipt");
    let signature = base64url::decode(&receipt.signature_base64_url).expect("base64url");

    let result = review(
        &fixture,
        &FrankingComplaintDisclosureInputV1 {
            server_frank_receipt: Some(ServerFrankReceiptV1 {
                signature_base64_url: base64url::encode(&signature[..32]),
                ..receipt
            }),
            ..fixture.complaint.clone()
        },
    );

    assert_eq!(
        result.verification,
        FrankingComplaintVerdictV1::ReceiptSignatureInvalid
    );
}

#[test]
fn a_franking_key_that_is_not_thirty_two_bytes_is_a_commit_mismatch() {
    let fixture = franked_complaint("короткий ключ", true);
    let result = review(
        &fixture,
        &FrankingComplaintDisclosureInputV1 {
            franking_key_base64_url: Some(base64url::encode(&[0_u8; 16])),
            ..fixture.complaint.clone()
        },
    );

    // `FrankingKey` is a fixed 32-byte type, so an unusable key cannot be
    // materialised into a tuple; the verdict is the same one the TypeScript
    // façade reports.
    assert_eq!(
        result.verification,
        FrankingComplaintVerdictV1::CommitMismatch
    );
}

#[test]
fn a_foreign_server_key_is_receipt_signature_invalid() {
    let fixture = franked_complaint("подписано не тем сервером", true);
    let mut rng = sequence_random();
    let sealed =
        seal_franking_complaint_disclosure_v1(&mut rng, &fixture.complaint).expect("seals");
    let result = review_franking_complaint_disclosure_v1_from_base64_url(
        &sealed.disclosure_ciphertext,
        &sealed.report_content_key,
        &server_public_key(&[0x11_u8; 32]),
    )
    .expect("reviews");

    assert_eq!(
        result.verification,
        FrankingComplaintVerdictV1::ReceiptSignatureInvalid
    );
}

#[test]
fn an_untagged_v1_complaint_is_unverifiable_and_still_shows_blocks() {
    let fixture = franked_complaint("сообщение без франкования", false);
    assert_eq!(fixture.envelope.frank_tag_base64_url, None);

    let result = review(&fixture, &fixture.complaint);

    assert_eq!(
        result.verification,
        FrankingComplaintVerdictV1::Unverifiable {
            missing: vec![
                FrankingComplaintMissingFieldV1::FrankingKeyBase64Url,
                FrankingComplaintMissingFieldV1::FrankTagBase64Url,
                FrankingComplaintMissingFieldV1::ServerFrankReceipt,
            ],
        }
    );
    assert!(result.tuple.is_none());
    assert_eq!(
        text_blocks(&result.plaintext),
        vec!["сообщение без франкования".to_string()]
    );
}

#[test]
fn unreadable_plaintext_does_not_hide_the_verdict() {
    let fixture = franked_complaint("мусор вместо plaintext", true);
    let result = review(
        &fixture,
        &FrankingComplaintDisclosureInputV1 {
            plaintext_utf8: "не json вовсе".as_bytes().to_vec(),
            ..fixture.complaint.clone()
        },
    );

    assert!(result.plaintext.is_none());
    assert_eq!(
        result.verification,
        FrankingComplaintVerdictV1::CommitMismatch
    );
}

#[test]
fn the_whole_client_path_assembles_unwraps_and_reviews() {
    let fixture = franked_complaint("жалоба через полный путь", true);
    let mut rng = sequence_random();
    let reviewer_secret = X25519SecretKey::from_bytes([0x44_u8; 32]);
    let reviewer_public = reviewer_secret.public_key();
    let target = FrankingWrapTarget {
        user_uuid: "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
        device_uuid: "ffffffff-ffff-4fff-8fff-ffffffffffff",
        agreement_public_key: reviewer_public,
    };

    let assembled = assemble_franking_report_v1(&mut rng, &fixture.complaint, &[target])
        .expect("report assembles");
    let wrap = assembled.wraps.first().expect("reviewer wrap");
    let report_content_key = unwrap_report_content_key_v1(
        &wrap.wrapped_key,
        PERSISTED_MESSAGE,
        target.user_uuid,
        target.device_uuid,
        &reviewer_secret,
    )
    .expect("own wrap opens");

    let result = review_franking_complaint_disclosure_v1_from_base64_url(
        &assembled.disclosure_ciphertext,
        &report_content_key,
        &server_public_key(&fixture.server_franking_seed),
    )
    .expect("reviews");

    assert!(matches!(
        result.verification,
        FrankingComplaintVerdictV1::Verified { .. }
    ));
    assert_eq!(
        text_blocks(&result.plaintext),
        vec!["жалоба через полный путь".to_string()]
    );
}

#[test]
fn the_record_facade_agrees_with_the_sealed_facade() {
    let fixture = franked_complaint("одна и та же запись", true);
    let mut rng = sequence_random();
    let sealed = seal_franking_disclosure_v1(&mut rng, &encode(&fixture.complaint)).expect("seals");
    let sealed_review = review_franking_complaint_disclosure_v1(
        &sealed.sealed,
        &sealed.report_content_key,
        &server_public_key(&fixture.server_franking_seed),
    )
    .expect("reviews");

    let disclosure =
        decode_franking_complaint_disclosure_v1(&encode(&fixture.complaint)).expect("record");
    let record_review = review_franking_complaint_record_v1(
        disclosure,
        &server_public_key(&fixture.server_franking_seed),
    )
    .expect("reviews");

    assert_eq!(record_review.verification, sealed_review.verification);
    assert_eq!(record_review.plaintext, sealed_review.plaintext);
}

#[test]
fn a_foreign_report_content_key_does_not_open_the_complaint() {
    let fixture = franked_complaint("не для этого ревьюера", true);
    let mut rng = sequence_random();
    let sealed =
        seal_franking_complaint_disclosure_v1(&mut rng, &fixture.complaint).expect("seals");

    assert!(
        review_franking_complaint_disclosure_v1(
            &base64url::decode(&sealed.disclosure_ciphertext).expect("base64url"),
            &AeadKey::from_bytes([0x77_u8; 32]),
            &server_public_key(&fixture.server_franking_seed),
        )
        .is_err(),
        "a foreign report content key must fail the AEAD"
    );
}

#[test]
fn the_base64url_facade_caps_the_ciphertext_before_decode() {
    let key = AeadKey::from_bytes([0x11_u8; 32]);
    let server_key = Ed25519PublicKey::from_bytes([0x22_u8; 32]);
    let oversized = "A".repeat(FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS + 1);
    let expected = FrankingError::TooLong {
        field: "franking disclosure base64url",
        maximum: FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS,
        actual: oversized.len(),
    };

    let error =
        review_franking_complaint_disclosure_v1_from_base64_url(&oversized, &key, &server_key)
            .expect_err("an oversized ciphertext must be rejected");
    assert_eq!(error, expected);

    let error = review_franking_complaint_bundle_v2_from_base64_url(&oversized, &key, &server_key)
        .expect_err("an oversized bundle ciphertext must be rejected");
    assert_eq!(error, expected);

    let boundary = "A".repeat(FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS);
    let error =
        review_franking_complaint_disclosure_v1_from_base64_url(&boundary, &key, &server_key)
            .expect_err("a max-size ciphertext reaches the AEAD check");
    assert_eq!(
        error,
        FrankingError::Crypto(CryptoError::AeadAuthentication)
    );
}

#[test]
fn the_plaintext_parser_rejects_oversized_bytes() {
    let oversized = vec![b' '; FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES + 1];
    assert_eq!(
        parse_franked_plaintext_v1(&oversized),
        Err(FrankedPlaintextError::InvalidJson)
    );
    let mut boundary =
        br#"{"type":"blocks","version":1,"blocks":[{"kind":"text","body":"x"}]}"#.to_vec();
    boundary.resize(FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES, b' ');
    let parsed = parse_franked_plaintext_v1(&boundary).expect("the max-size plaintext parses");
    assert_eq!(
        parsed.blocks,
        vec![FscpMessageBlock::Text {
            body: "x".to_string()
        }]
    );
}
