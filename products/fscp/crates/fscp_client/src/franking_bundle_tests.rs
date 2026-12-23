//! Port of `products/fscp/ts/src/franking_bundle.test.ts`: the v2 complaint
//! container (`documents/security/franking.md` §4.4–§4.5).
//!
//! Three things are pinned here:
//!
//! - the bundle is a plain container of independent v1 tuples: encode/decode
//!   round-trips every element untouched and the `1..=20` cap holds on both sides;
//! - the v2 report-key wrap is scoped to `bundleUuid` + reviewer device (user,
//!   device and private key), not to a single message;
//! - the reviewer gets one verdict per element — an `unverifiable` untagged
//!   message stays visible between two verified ones, and there is no aggregate
//!   result to mask it.

use fscp_crypto::CryptoError;
use fscp_crypto::base64url;
use fscp_crypto::ed25519::Ed25519PublicKey;
use fscp_crypto::x25519::{X25519PublicKey, X25519SecretKey};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    FSCP_FRANKING_BUNDLE_MAX_MESSAGES, FrankCommitContextV1, FrankReceiptContextV1,
    FrankingComplaintBundleInputV2, FrankingComplaintBundleReviewV2,
    FrankingComplaintDisclosureInputV1, FrankingComplaintMissingFieldV1,
    FrankingComplaintVerdictV1, FrankingError, FrankingWrapAadParamsV2, FrankingWrapTarget,
    FscpMessageBlock, ServerFrankReceiptV1, assemble_franking_report_v2,
    decode_franking_complaint_bundle_v2, decode_franking_complaint_disclosure_v1,
    encode_franking_complaint_bundle_v2, encode_franking_complaint_disclosure_v1,
    frank_commit_input_v1, frank_receipt_payload_v1, frank_tag_v1, franking_public_key,
    franking_wrap_aad_v2, review_franking_complaint_bundle_v2, sign_frank_receipt,
    unwrap_report_content_key_v2,
};

const BUNDLE_UUID: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const REVIEWER_USER_UUID: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const REVIEWER_DEVICE_UUID: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const FOREIGN_BUNDLE_UUID: &str = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
const FOREIGN_DEVICE_UUID: &str = "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee";
const SERVER_RECEIVED_AT: &str = "2026-08-22T18:00:00.123Z";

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

fn uuid(value: usize) -> String {
    format!("00000000-0000-4000-8000-{value:012x}")
}

fn plaintext(index: usize) -> Vec<u8> {
    format!(
        "{{\"type\":\"blocks\",\"version\":1,\"blocks\":[{{\"kind\":\"text\",\"body\":\"сообщение {index}\"}}]}}"
    )
    .into_bytes()
}

fn untagged_complaint(index: usize) -> FrankingComplaintDisclosureInputV1 {
    let base = index * 10;
    FrankingComplaintDisclosureInputV1 {
        plaintext_utf8: plaintext(index),
        franking_key_base64_url: None,
        frank_tag_base64_url: None,
        server_frank_receipt: None,
        message_uuid: uuid(base + 1),
        persisted_message_uuid: uuid(base + 2),
        conversation_uuid: uuid(1_000),
        sender_user_uuid: uuid(1_001),
        sender_device_uuid: uuid(1_002),
        receiver_user_uuid: uuid(1_003),
        created_at: format!("2026-08-22T18:00:{index:02}.000Z"),
    }
}

fn tagged_complaint(
    index: usize,
    server_franking_seed: &[u8; 32],
) -> FrankingComplaintDisclosureInputV1 {
    let mut complaint = untagged_complaint(index);
    let franking_key = [u8::try_from(index).expect("test index fits a byte"); 32];
    let commit = FrankCommitContextV1 {
        conversation_uuid: Uuid::parse_str(&complaint.conversation_uuid).expect("uuid"),
        message_uuid: Uuid::parse_str(&complaint.message_uuid).expect("uuid"),
        sender_user_uuid: Uuid::parse_str(&complaint.sender_user_uuid).expect("uuid"),
        sender_device_uuid: Uuid::parse_str(&complaint.sender_device_uuid).expect("uuid"),
        receiver_user_uuid: Uuid::parse_str(&complaint.receiver_user_uuid).expect("uuid"),
        created_at: complaint.created_at.clone(),
    };
    let commit_input = frank_commit_input_v1(&commit, &complaint.plaintext_utf8);
    let frank_tag_base64_url = base64url::encode(&frank_tag_v1(&franking_key, &commit_input));
    let receipt_payload = frank_receipt_payload_v1(&FrankReceiptContextV1 {
        frank_tag_base64_url: frank_tag_base64_url.clone(),
        message_uuid: commit.message_uuid,
        conversation_uuid: commit.conversation_uuid,
        sender_user_uuid: commit.sender_user_uuid,
        receiver_user_uuid: commit.receiver_user_uuid,
        server_received_at: SERVER_RECEIVED_AT.to_string(),
    });
    complaint.franking_key_base64_url = Some(base64url::encode(&franking_key));
    complaint.frank_tag_base64_url = Some(frank_tag_base64_url);
    complaint.server_frank_receipt = Some(ServerFrankReceiptV1 {
        signature_base64_url: base64url::encode(&sign_frank_receipt(
            server_franking_seed,
            &receipt_payload,
        )),
        server_franking_key_id: "franking-key-1".to_string(),
        server_received_at: SERVER_RECEIVED_AT.to_string(),
    });
    complaint
}

fn reviewer_device(seed: u8) -> (X25519SecretKey, X25519PublicKey) {
    let secret = X25519SecretKey::from_bytes([seed; 32]);
    let public = secret.public_key();
    (secret, public)
}

fn server_public_key(seed: &[u8; 32]) -> Ed25519PublicKey {
    Ed25519PublicKey::from_bytes(franking_public_key(seed))
}

fn encode_bundle(messages: &[FrankingComplaintDisclosureInputV1]) -> Vec<u8> {
    encode_franking_complaint_bundle_v2(&FrankingComplaintBundleInputV2 {
        bundle_uuid: BUNDLE_UUID.to_string(),
        messages: messages.to_vec(),
    })
    .expect("bundle encodes")
}

#[test]
fn bundle_roundtrip_preserves_one_three_and_twenty_messages() {
    for message_count in [1_usize, 3, FSCP_FRANKING_BUNDLE_MAX_MESSAGES] {
        let messages = (1..=message_count)
            .map(untagged_complaint)
            .collect::<Vec<_>>();
        let decoded =
            decode_franking_complaint_bundle_v2(&encode_bundle(&messages)).expect("bundle decodes");

        assert_eq!(decoded.v, 2);
        assert_eq!(decoded.bundle_uuid, BUNDLE_UUID);
        assert_eq!(decoded.messages.len(), message_count);
        let expected = messages
            .iter()
            .map(|message| {
                decode_franking_complaint_disclosure_v1(&encode_franking_complaint_disclosure_v1(
                    message,
                ))
                .expect("record decodes")
            })
            .collect::<Vec<_>>();
        assert_eq!(decoded.messages, expected);
    }
}

#[test]
fn twenty_one_messages_are_rejected_on_encode_and_decode() {
    let messages = (1..=FSCP_FRANKING_BUNDLE_MAX_MESSAGES + 1)
        .map(untagged_complaint)
        .collect::<Vec<_>>();
    let error = encode_franking_complaint_bundle_v2(&FrankingComplaintBundleInputV2 {
        bundle_uuid: BUNDLE_UUID.to_string(),
        messages,
    })
    .expect_err("21 messages are over the cap");
    assert!(
        matches!(error, FrankingError::Bundle(_)),
        "cap violation is a bundle schema error, got {error:?}"
    );
    assert!(format!("{error}").contains("1 to 20 records; got 21"));

    let at_cap = (1..=FSCP_FRANKING_BUNDLE_MAX_MESSAGES)
        .map(untagged_complaint)
        .collect::<Vec<_>>();
    let encoded = encode_bundle(&at_cap);
    let mut oversized: Value = serde_json::from_slice(&encoded).expect("bundle json");
    let first = oversized["messages"][0].clone();
    oversized["messages"]
        .as_array_mut()
        .expect("messages array")
        .push(first);
    let bytes = serde_json::to_vec(&oversized).expect("json");
    let error = decode_franking_complaint_bundle_v2(&bytes).expect_err("decode enforces the cap");
    assert!(format!("{error}").contains("1 to 20 records; got 21"));
}

#[test]
fn a_wrap_v2_opens_only_with_its_own_bundle_device_and_private_key() {
    let mut rng = sequence_random();
    let (reviewer_secret, reviewer_public) = reviewer_device(0x11);
    let (foreign_secret, _) = reviewer_device(0x22);
    let target = FrankingWrapTarget {
        user_uuid: REVIEWER_USER_UUID,
        device_uuid: REVIEWER_DEVICE_UUID,
        agreement_public_key: reviewer_public,
    };
    let assembled =
        assemble_franking_report_v2(&mut rng, BUNDLE_UUID, &[untagged_complaint(1)], &[target])
            .expect("report assembles");
    let wrap = assembled.wraps.first().expect("reviewer wrap");

    assert_eq!(
        franking_wrap_aad_v2(&FrankingWrapAadParamsV2 {
            bundle_uuid: &BUNDLE_UUID.to_uppercase(),
            user_uuid: &REVIEWER_USER_UUID.to_uppercase(),
            device_uuid: &REVIEWER_DEVICE_UUID.to_uppercase(),
        }),
        format!(
            "flora.fscp.franking-wrap.v2 | {BUNDLE_UUID} | {REVIEWER_USER_UUID} | {REVIEWER_DEVICE_UUID}"
        )
    );

    let report_content_key = unwrap_report_content_key_v2(
        &wrap.wrapped_key,
        &assembled.bundle_uuid,
        target.user_uuid,
        target.device_uuid,
        &reviewer_secret,
    )
    .expect("own scope opens");
    let review = review_franking_complaint_bundle_v2(
        &base64url::decode(&assembled.disclosure_ciphertext).expect("ciphertext is base64url"),
        &report_content_key,
        &server_public_key(&[0x5a; 32]),
    )
    .expect("bundle reviews");

    assert!(Uuid::parse_str(&assembled.bundle_uuid).is_ok());
    assert_eq!(review.bundle.bundle_uuid, assembled.bundle_uuid);

    assert!(
        unwrap_report_content_key_v2(
            &wrap.wrapped_key,
            FOREIGN_BUNDLE_UUID,
            target.user_uuid,
            target.device_uuid,
            &reviewer_secret,
        )
        .is_err(),
        "a foreign bundle uuid must not open the wrap"
    );
    assert!(
        unwrap_report_content_key_v2(
            &wrap.wrapped_key,
            &assembled.bundle_uuid,
            target.user_uuid,
            FOREIGN_DEVICE_UUID,
            &reviewer_secret,
        )
        .is_err(),
        "a foreign device uuid must not open the wrap"
    );
    assert!(
        unwrap_report_content_key_v2(
            &wrap.wrapped_key,
            &assembled.bundle_uuid,
            target.user_uuid,
            target.device_uuid,
            &foreign_secret,
        )
        .is_err(),
        "a foreign private key must not open the wrap"
    );
}

#[test]
fn an_untagged_element_is_not_masked_by_its_tagged_siblings() {
    let mut rng = sequence_random();
    let server_franking_seed = [0x5a_u8; 32];
    let (reviewer_secret, reviewer_public) = reviewer_device(0x33);
    let messages = vec![
        tagged_complaint(1, &server_franking_seed),
        untagged_complaint(2),
        tagged_complaint(3, &server_franking_seed),
    ];
    let target = FrankingWrapTarget {
        user_uuid: REVIEWER_USER_UUID,
        device_uuid: REVIEWER_DEVICE_UUID,
        agreement_public_key: reviewer_public,
    };
    let assembled = assemble_franking_report_v2(&mut rng, BUNDLE_UUID, &messages, &[target])
        .expect("assembles");
    let wrap = assembled.wraps.first().expect("reviewer wrap");
    let report_content_key = unwrap_report_content_key_v2(
        &wrap.wrapped_key,
        BUNDLE_UUID,
        target.user_uuid,
        target.device_uuid,
        &reviewer_secret,
    )
    .expect("own scope opens");

    let result = review_franking_complaint_bundle_v2(
        &base64url::decode(&assembled.disclosure_ciphertext).expect("ciphertext is base64url"),
        &report_content_key,
        &server_public_key(&server_franking_seed),
    )
    .expect("bundle reviews");

    assert_eq!(result.messages.len(), 3);
    assert!(matches!(
        result.messages[0].verification,
        FrankingComplaintVerdictV1::Verified { .. }
    ));
    assert_eq!(
        result.messages[1].verification,
        FrankingComplaintVerdictV1::Unverifiable {
            missing: vec![
                FrankingComplaintMissingFieldV1::FrankingKeyBase64Url,
                FrankingComplaintMissingFieldV1::FrankTagBase64Url,
                FrankingComplaintMissingFieldV1::ServerFrankReceipt,
            ],
        }
    );
    assert!(matches!(
        result.messages[2].verification,
        FrankingComplaintVerdictV1::Verified { .. }
    ));

    let blocks = result
        .messages
        .iter()
        .map(|message| {
            message
                .plaintext
                .as_ref()
                .expect("blocks are visible for every element")
                .blocks
                .clone()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        blocks,
        vec![
            vec![FscpMessageBlock::Text {
                body: "сообщение 1".to_string()
            }],
            vec![FscpMessageBlock::Text {
                body: "сообщение 2".to_string()
            }],
            vec![FscpMessageBlock::Text {
                body: "сообщение 3".to_string()
            }],
        ]
    );

    // Exhaustive destructuring: the review carries the bundle and per-element
    // verdicts only, so there is no aggregate field the TypeScript test checks
    // for by name.
    let FrankingComplaintBundleReviewV2 { bundle, messages } = result;
    assert_eq!(bundle.messages.len(), messages.len());
}
