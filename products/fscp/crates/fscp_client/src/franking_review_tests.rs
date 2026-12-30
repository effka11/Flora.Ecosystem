//! Reviewer path of `franking.md` §4.4/§4.7 over a real disclosure: own-item match, wrap
//! selection, unwrap and verdict.
//!
//! The fixture is the same one `franking_disclosure_tests.rs` uses for the full reviewer path: a
//! real signed wire, its recipient decrypt, a server receipt and `assemble_franking_report_v1`
//! over the reviewer's own agreement key, so no expectation here is a hand-edited vector.

use fscp_crypto::CryptoError;
use fscp_crypto::base64url;
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::franking::{
    FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS, FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS,
    FrankingWrapTarget,
};
use fscp_crypto::x25519::X25519SecretKey;
use uuid::Uuid;

use crate::{
    BuildFscpWireEnvelopeParams, DecryptFscpWireEnvelopeParams, FSCP_FRANKING_MAX_OWN_ITEM_ROWS,
    FSCP_FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS, FSCP_FRANKING_MAX_UUID_CHARS,
    FSCP_FRANKING_MAX_WRAP_ROWS, FrankReceiptContextV1, FrankingComplaintDisclosureInputV1,
    FrankingComplaintMissingFieldV1, FrankingReportV1, FrankingReviewError, FrankingReviewOwnItem,
    FrankingReviewParams, FrankingReviewVerdict, FrankingReviewWrapRef, FscpLocalMaterial,
    FscpMessageBlock, FscpWireClock, ServerFrankReceiptV1, agreement_public_key_base64_url,
    assemble_franking_report_v1, build_fscp_wire_envelope, decrypt_fscp_wire_envelope_detailed,
    frank_receipt_payload_v1, franking_public_key, review_franking_disclosure, sign_frank_receipt,
};

const SENDER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const REVIEWER: &str = "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee";
const DEVICE: &str = "ffffffff-ffff-4fff-8fff-ffffffffffff";
const PERSISTED_MESSAGE: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const SERVER_RECEIVED_AT: &str = "2026-08-22T12:00:00.123Z";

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

fn test_clock() -> FscpWireClock {
    FscpWireClock {
        message_uuid: Uuid::parse_str("33333333-3333-4333-8333-333333333333").expect("uuid"),
        message_key_id: Uuid::parse_str("44444444-4444-4444-8444-444444444444").expect("uuid"),
        created_at: "2026-08-22T11:00:00.000Z".to_string(),
    }
}

/// libsodium signing secret of one deterministic party: `seed ‖ public`.
fn signing_private(seed: u8) -> Vec<u8> {
    let seed = [seed; 32];
    let keypair = Ed25519Keypair::from_seed(&seed);
    let mut bytes = Vec::with_capacity(64);
    bytes.extend_from_slice(&seed);
    bytes.extend_from_slice(keypair.public_key().as_bytes());
    bytes
}

/// Profile material of the reviewer: the agreement key the report is wrapped to.
fn reviewer_material() -> FscpLocalMaterial {
    let signing: [u8; 64] = signing_private(0x77)
        .try_into()
        .expect("64-byte signing secret");
    FscpLocalMaterial::new([0x44_u8; 32], signing, Some(DEVICE.to_string()))
}

fn server_public_key_base64_url(seed: &[u8; 32]) -> String {
    base64url::encode(&franking_public_key(seed))
}

/// A franked wire from `SENDER` to the reviewer, plus the complaint tuple the reviewer reads.
fn complaint(body: &str, emit_frank_tag: bool) -> (FrankingComplaintDisclosureInputV1, [u8; 32]) {
    let mut rng = sequence_random();
    let receiver_agreement = [0x22_u8; 32];
    let wire = build_fscp_wire_envelope(
        &mut rng,
        &test_clock(),
        &BuildFscpWireEnvelopeParams {
            sender_user_uuid: Uuid::parse_str(SENDER).expect("uuid"),
            receiver_user_uuid: Uuid::parse_str(REVIEWER).expect("uuid"),
            sender_agreement_private_key: [0x11_u8; 32],
            sender_signing_private_key: signing_private(0x11),
            receiver_agreement_public_key: *X25519SecretKey::from_bytes(receiver_agreement)
                .public_key()
                .as_bytes(),
            message_body: Some(body.to_string()),
            message_payload: None,
            emit_frank_tag,
        },
    )
    .expect("wire builds");
    let detailed = decrypt_fscp_wire_envelope_detailed(&DecryptFscpWireEnvelopeParams {
        wire: &wire,
        viewer_user_uuid: REVIEWER,
        agreement_private_key: &receiver_agreement,
        allow_unsigned_legacy: false,
    })
    .expect("wire decrypts");
    let envelope = detailed.envelope.clone();
    let server_franking_seed = [0x99_u8; 32];
    let server_frank_receipt = envelope.frank_tag_base64_url.as_ref().map(|tag| {
        let payload = frank_receipt_payload_v1(&FrankReceiptContextV1 {
            frank_tag_base64_url: tag.clone(),
            message_uuid: Uuid::parse_str(&envelope.message_uuid).expect("uuid"),
            conversation_uuid: Uuid::parse_str(&envelope.conversation_uuid).expect("uuid"),
            sender_user_uuid: Uuid::parse_str(&envelope.sender_user_uuid).expect("uuid"),
            receiver_user_uuid: Uuid::parse_str(REVIEWER).expect("uuid"),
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
        plaintext_utf8: detailed.plaintext_utf8,
        franking_key_base64_url: detailed.franking_key_base64_url,
        frank_tag_base64_url: envelope.frank_tag_base64_url.clone(),
        server_frank_receipt,
        message_uuid: envelope.message_uuid.clone(),
        persisted_message_uuid: PERSISTED_MESSAGE.to_string(),
        conversation_uuid: envelope.conversation_uuid.clone(),
        sender_user_uuid: envelope.sender_user_uuid.clone(),
        sender_device_uuid: envelope.sender_device_uuid.clone(),
        receiver_user_uuid: REVIEWER.to_string(),
        created_at: envelope.created_at.clone(),
    };
    (complaint, server_franking_seed)
}

/// Seal the complaint and wrap the report key for the reviewer's own agreement key.
fn report_for(
    reviewer: &FscpLocalMaterial,
    complaint: &FrankingComplaintDisclosureInputV1,
) -> FrankingReportV1 {
    let mut rng = sequence_random();
    let target = FrankingWrapTarget {
        user_uuid: REVIEWER,
        device_uuid: DEVICE,
        agreement_public_key: X25519SecretKey::from_bytes(*reviewer.agreement_private_key())
            .public_key(),
    };
    assemble_franking_report_v1(&mut rng, complaint, &[target]).expect("report assembles")
}

fn wrap_refs(report: &FrankingReportV1) -> Vec<FrankingReviewWrapRef<'_>> {
    report
        .wraps
        .iter()
        .map(|wrap| FrankingReviewWrapRef {
            device_uuid: &wrap.device_uuid,
            wrapped_key: &wrap.wrapped_key,
        })
        .collect()
}

#[test]
fn the_own_wrap_opens_the_disclosure_verified() {
    let material = reviewer_material();
    let (complaint, server_seed) = complaint("жалоба глазами ревьюера", true);
    let report = report_for(&material, &complaint);
    let wraps = wrap_refs(&report);
    let own_key = agreement_public_key_base64_url(&material);
    let own_items = [FrankingReviewOwnItem {
        device_uuid: DEVICE,
        agreement_public_key_base64_url: &own_key,
    }];
    let server_key = server_public_key_base64_url(&server_seed);

    let reviewed = review_franking_disclosure(
        &material,
        &FrankingReviewParams {
            persisted_message_uuid: PERSISTED_MESSAGE,
            viewer_user_uuid: REVIEWER,
            disclosure_ciphertext: &report.disclosure_ciphertext,
            wraps: &wraps,
            own_items: &own_items,
            server_franking_public_key_base64_url: &server_key,
        },
    )
    .expect("reviews");

    assert_eq!(reviewed.verdict, FrankingReviewVerdict::Verified);
    assert_eq!(
        reviewed.blocks,
        Some(vec![FscpMessageBlock::Text {
            body: "жалоба глазами ревьюера".to_string()
        }])
    );
}

#[test]
fn an_own_item_with_another_key_is_no_device_wrap() {
    let material = reviewer_material();
    let (complaint, server_seed) = complaint("чужая запись ростера", true);
    let report = report_for(&material, &complaint);
    let wraps = wrap_refs(&report);
    let foreign_key = base64url::encode(&[0x01_u8; 32]);
    let own_items = [FrankingReviewOwnItem {
        device_uuid: DEVICE,
        agreement_public_key_base64_url: &foreign_key,
    }];
    let server_key = server_public_key_base64_url(&server_seed);

    let error = review_franking_disclosure(
        &material,
        &FrankingReviewParams {
            persisted_message_uuid: PERSISTED_MESSAGE,
            viewer_user_uuid: REVIEWER,
            disclosure_ciphertext: &report.disclosure_ciphertext,
            wraps: &wraps,
            own_items: &own_items,
            server_franking_public_key_base64_url: &server_key,
        },
    )
    .expect_err("an unmatched roster must fail closed");

    assert_eq!(error, FrankingReviewError::NoDeviceWrap);
}

#[test]
fn a_matching_own_item_without_a_wrap_is_no_device_wrap() {
    let material = reviewer_material();
    let (complaint, server_seed) = complaint("нет обёртки для моего устройства", true);
    let report = report_for(&material, &complaint);
    let own_key = agreement_public_key_base64_url(&material);
    let own_items = [FrankingReviewOwnItem {
        device_uuid: DEVICE,
        agreement_public_key_base64_url: &own_key,
    }];
    let server_key = server_public_key_base64_url(&server_seed);

    let error = review_franking_disclosure(
        &material,
        &FrankingReviewParams {
            persisted_message_uuid: PERSISTED_MESSAGE,
            viewer_user_uuid: REVIEWER,
            disclosure_ciphertext: &report.disclosure_ciphertext,
            wraps: &[],
            own_items: &own_items,
            server_franking_public_key_base64_url: &server_key,
        },
    )
    .expect_err("a missing wrap must fail closed");

    assert_eq!(error, FrankingReviewError::NoDeviceWrap);
}

#[test]
fn a_wrap_for_another_key_is_wrap_rejected() {
    let material = reviewer_material();
    let (complaint, server_seed) = complaint("обёртка чужой пары", true);
    let report = report_for(&material, &complaint);
    let own_key = agreement_public_key_base64_url(&material);
    let own_items = [FrankingReviewOwnItem {
        device_uuid: DEVICE,
        agreement_public_key_base64_url: &own_key,
    }];
    let foreign_wrap = base64url::encode(&[0x05_u8; 120]);
    let wraps = [FrankingReviewWrapRef {
        device_uuid: DEVICE,
        wrapped_key: &foreign_wrap,
    }];
    let server_key = server_public_key_base64_url(&server_seed);

    let error = review_franking_disclosure(
        &material,
        &FrankingReviewParams {
            persisted_message_uuid: PERSISTED_MESSAGE,
            viewer_user_uuid: REVIEWER,
            disclosure_ciphertext: &report.disclosure_ciphertext,
            wraps: &wraps,
            own_items: &own_items,
            server_franking_public_key_base64_url: &server_key,
        },
    )
    .expect_err("a foreign wrap must not open");

    assert_eq!(error, FrankingReviewError::WrapRejected);
}

#[test]
fn an_invalid_server_key_is_typed() {
    let material = reviewer_material();
    let (complaint, _) = complaint("ключ сервера не тот", true);
    let report = report_for(&material, &complaint);
    let wraps = wrap_refs(&report);
    let own_key = agreement_public_key_base64_url(&material);
    let own_items = [FrankingReviewOwnItem {
        device_uuid: DEVICE,
        agreement_public_key_base64_url: &own_key,
    }];

    for server_key in [
        base64url::encode(&[0x01_u8; 31]),
        "not base64url!".to_string(),
    ] {
        let error = review_franking_disclosure(
            &material,
            &FrankingReviewParams {
                persisted_message_uuid: PERSISTED_MESSAGE,
                viewer_user_uuid: REVIEWER,
                disclosure_ciphertext: &report.disclosure_ciphertext,
                wraps: &wraps,
                own_items: &own_items,
                server_franking_public_key_base64_url: &server_key,
            },
        )
        .expect_err("a malformed server key must fail closed");

        assert_eq!(error, FrankingReviewError::InvalidServerKey, "{server_key}");
    }
}

#[test]
fn a_substituted_plaintext_is_a_commit_mismatch_and_still_shows_blocks() {
    let material = reviewer_material();
    let (complaint, server_seed) = complaint("исходное сообщение", true);
    let original = String::from_utf8(complaint.plaintext_utf8.clone()).expect("utf8");
    let tampered = original.replace("исходное сообщение", "подмененное сообщ");
    assert_ne!(tampered, original);
    let report = report_for(
        &material,
        &FrankingComplaintDisclosureInputV1 {
            plaintext_utf8: tampered.into_bytes(),
            ..complaint
        },
    );
    let wraps = wrap_refs(&report);
    let own_key = agreement_public_key_base64_url(&material);
    let own_items = [FrankingReviewOwnItem {
        device_uuid: DEVICE,
        agreement_public_key_base64_url: &own_key,
    }];
    let server_key = server_public_key_base64_url(&server_seed);

    let reviewed = review_franking_disclosure(
        &material,
        &FrankingReviewParams {
            persisted_message_uuid: PERSISTED_MESSAGE,
            viewer_user_uuid: REVIEWER,
            disclosure_ciphertext: &report.disclosure_ciphertext,
            wraps: &wraps,
            own_items: &own_items,
            server_franking_public_key_base64_url: &server_key,
        },
    )
    .expect("reviews");

    assert_eq!(reviewed.verdict, FrankingReviewVerdict::CommitMismatch);
    assert_eq!(
        reviewed.blocks,
        Some(vec![FscpMessageBlock::Text {
            body: "подмененное сообщ".to_string()
        }])
    );
}

#[test]
fn an_untagged_complaint_is_unverifiable_and_keeps_the_blocks() {
    let material = reviewer_material();
    let (complaint, server_seed) = complaint("сообщение без франкования", false);
    let report = report_for(&material, &complaint);
    let wraps = wrap_refs(&report);
    let own_key = agreement_public_key_base64_url(&material);
    let own_items = [FrankingReviewOwnItem {
        device_uuid: DEVICE,
        agreement_public_key_base64_url: &own_key,
    }];
    let server_key = server_public_key_base64_url(&server_seed);

    let reviewed = review_franking_disclosure(
        &material,
        &FrankingReviewParams {
            persisted_message_uuid: PERSISTED_MESSAGE,
            viewer_user_uuid: REVIEWER,
            disclosure_ciphertext: &report.disclosure_ciphertext,
            wraps: &wraps,
            own_items: &own_items,
            server_franking_public_key_base64_url: &server_key,
        },
    )
    .expect("reviews");

    assert_eq!(
        reviewed.verdict,
        FrankingReviewVerdict::Unverifiable {
            missing: vec![
                FrankingComplaintMissingFieldV1::FrankingKeyBase64Url,
                FrankingComplaintMissingFieldV1::FrankTagBase64Url,
                FrankingComplaintMissingFieldV1::ServerFrankReceipt,
            ],
        }
    );
    assert_eq!(
        reviewed.blocks,
        Some(vec![FscpMessageBlock::Text {
            body: "сообщение без франкования".to_string()
        }])
    );
}

#[test]
fn the_device_match_ignores_case_and_surrounding_whitespace() {
    let material = reviewer_material();
    let (complaint, server_seed) = complaint("ключ устройства в другом регистре", true);
    let report = report_for(&material, &complaint);
    let wraps = wrap_refs(&report);
    let own_key = agreement_public_key_base64_url(&material);
    let upper_device = format!(" {} ", DEVICE.to_uppercase());
    let own_items = [FrankingReviewOwnItem {
        device_uuid: &upper_device,
        agreement_public_key_base64_url: &own_key,
    }];
    let server_key = server_public_key_base64_url(&server_seed);

    let reviewed = review_franking_disclosure(
        &material,
        &FrankingReviewParams {
            persisted_message_uuid: PERSISTED_MESSAGE,
            viewer_user_uuid: REVIEWER,
            disclosure_ciphertext: &report.disclosure_ciphertext,
            wraps: &wraps,
            own_items: &own_items,
            server_franking_public_key_base64_url: &server_key,
        },
    )
    .expect("the UUID compare is case-insensitive");

    assert_eq!(reviewed.verdict, FrankingReviewVerdict::Verified);
}

#[test]
fn an_unreadable_disclosure_is_invalid_disclosure() {
    let material = reviewer_material();
    let (complaint, server_seed) = complaint("закрытый конверт", true);
    let report = report_for(&material, &complaint);
    let wraps = wrap_refs(&report);
    let own_key = agreement_public_key_base64_url(&material);
    let own_items = [FrankingReviewOwnItem {
        device_uuid: DEVICE,
        agreement_public_key_base64_url: &own_key,
    }];
    let server_key = server_public_key_base64_url(&server_seed);
    let wrong_ciphertext = base64url::encode(&[0x07_u8; 64]);

    let error = review_franking_disclosure(
        &material,
        &FrankingReviewParams {
            persisted_message_uuid: PERSISTED_MESSAGE,
            viewer_user_uuid: REVIEWER,
            disclosure_ciphertext: &wrong_ciphertext,
            wraps: &wraps,
            own_items: &own_items,
            server_franking_public_key_base64_url: &server_key,
        },
    )
    .expect_err("a foreign ciphertext must not open");

    assert_eq!(error, FrankingReviewError::InvalidDisclosure);
}

fn params_for<'a>(
    persisted_message_uuid: &'a str,
    viewer_user_uuid: &'a str,
    disclosure_ciphertext: &'a str,
    wraps: &'a [FrankingReviewWrapRef<'a>],
    own_items: &'a [FrankingReviewOwnItem<'a>],
    server_key: &'a str,
) -> FrankingReviewParams<'a> {
    FrankingReviewParams {
        persisted_message_uuid,
        viewer_user_uuid,
        disclosure_ciphertext,
        wraps,
        own_items,
        server_franking_public_key_base64_url: server_key,
    }
}

#[test]
fn oversized_roster_counts_are_input_too_large() {
    let material = reviewer_material();
    let own_key = agreement_public_key_base64_url(&material);
    let server_key = base64url::encode(&[0x99_u8; 32]);

    let wraps: Vec<FrankingReviewWrapRef<'_>> = (0..=FSCP_FRANKING_MAX_WRAP_ROWS)
        .map(|_| FrankingReviewWrapRef {
            device_uuid: DEVICE,
            wrapped_key: "AAAA",
        })
        .collect();
    let own_items = [FrankingReviewOwnItem {
        device_uuid: DEVICE,
        agreement_public_key_base64_url: &own_key,
    }];
    let params = params_for(
        PERSISTED_MESSAGE,
        REVIEWER,
        "AAAA",
        &wraps,
        &own_items,
        &server_key,
    );
    assert_eq!(
        review_franking_disclosure(&material, &params).err(),
        Some(FrankingReviewError::InputTooLarge)
    );

    let too_many_own_items: Vec<FrankingReviewOwnItem<'_>> = (0..=FSCP_FRANKING_MAX_OWN_ITEM_ROWS)
        .map(|_| FrankingReviewOwnItem {
            device_uuid: DEVICE,
            agreement_public_key_base64_url: &own_key,
        })
        .collect();
    let params = params_for(
        PERSISTED_MESSAGE,
        REVIEWER,
        "AAAA",
        &[],
        &too_many_own_items,
        &server_key,
    );
    assert_eq!(
        review_franking_disclosure(&material, &params).err(),
        Some(FrankingReviewError::InputTooLarge)
    );
}

#[test]
fn oversized_review_fields_are_input_too_large() {
    let material = reviewer_material();
    let own_key = agreement_public_key_base64_url(&material);
    let server_key = base64url::encode(&[0x99_u8; 32]);
    let long_uuid = "a".repeat(FSCP_FRANKING_MAX_UUID_CHARS + 1);
    let long_public_key = "A".repeat(FSCP_FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS + 1);
    let long_wrap = "A".repeat(FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS + 1);
    let long_disclosure = "A".repeat(FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS + 1);
    let own_items = [FrankingReviewOwnItem {
        device_uuid: DEVICE,
        agreement_public_key_base64_url: &own_key,
    }];
    let wrap_row = [FrankingReviewWrapRef {
        device_uuid: DEVICE,
        wrapped_key: "AAAA",
    }];
    let wrap_long_device = [FrankingReviewWrapRef {
        device_uuid: &long_uuid,
        wrapped_key: "AAAA",
    }];
    let wrap_long_key = [FrankingReviewWrapRef {
        device_uuid: DEVICE,
        wrapped_key: &long_wrap,
    }];
    let own_long_device = [FrankingReviewOwnItem {
        device_uuid: &long_uuid,
        agreement_public_key_base64_url: &own_key,
    }];
    let own_long_key = [FrankingReviewOwnItem {
        device_uuid: DEVICE,
        agreement_public_key_base64_url: &long_public_key,
    }];

    let cases = [
        params_for(
            &long_uuid,
            REVIEWER,
            "AAAA",
            &wrap_row,
            &own_items,
            &server_key,
        ),
        params_for(
            PERSISTED_MESSAGE,
            &long_uuid,
            "AAAA",
            &wrap_row,
            &own_items,
            &server_key,
        ),
        params_for(
            PERSISTED_MESSAGE,
            REVIEWER,
            &long_disclosure,
            &wrap_row,
            &own_items,
            &server_key,
        ),
        params_for(
            PERSISTED_MESSAGE,
            REVIEWER,
            "AAAA",
            &wrap_long_device,
            &own_items,
            &server_key,
        ),
        params_for(
            PERSISTED_MESSAGE,
            REVIEWER,
            "AAAA",
            &wrap_long_key,
            &own_items,
            &server_key,
        ),
        params_for(
            PERSISTED_MESSAGE,
            REVIEWER,
            "AAAA",
            &wrap_row,
            &own_long_device,
            &server_key,
        ),
        params_for(
            PERSISTED_MESSAGE,
            REVIEWER,
            "AAAA",
            &wrap_row,
            &own_long_key,
            &server_key,
        ),
        params_for(
            PERSISTED_MESSAGE,
            REVIEWER,
            "AAAA",
            &wrap_row,
            &own_items,
            &long_public_key,
        ),
    ];
    for params in &cases {
        assert_eq!(
            review_franking_disclosure(&material, params).err(),
            Some(FrankingReviewError::InputTooLarge)
        );
    }
}

#[test]
fn the_max_roster_and_field_lengths_are_accepted_by_the_caps() {
    let material = reviewer_material();
    let own_key = agreement_public_key_base64_url(&material);
    let server_key = base64url::encode(&[0x99_u8; 32]);
    let own_items = [FrankingReviewOwnItem {
        device_uuid: DEVICE,
        agreement_public_key_base64_url: &own_key,
    }];
    let max_wraps: Vec<FrankingReviewWrapRef<'_>> = (0..FSCP_FRANKING_MAX_WRAP_ROWS)
        .map(|_| FrankingReviewWrapRef {
            device_uuid: DEVICE,
            wrapped_key: "AAAA",
        })
        .collect();
    let params = params_for(
        PERSISTED_MESSAGE,
        REVIEWER,
        "AAAA",
        &max_wraps,
        &own_items,
        &server_key,
    );
    assert_eq!(
        review_franking_disclosure(&material, &params).err(),
        Some(FrankingReviewError::WrapRejected)
    );

    let max_uuid = "a".repeat(FSCP_FRANKING_MAX_UUID_CHARS);
    let max_public_key = "A".repeat(FSCP_FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS);
    let max_wrap_key = "A".repeat(FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS);
    let max_disclosure = "A".repeat(FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS);
    let max_wrap = [FrankingReviewWrapRef {
        device_uuid: &max_uuid,
        wrapped_key: &max_wrap_key,
    }];
    let max_own = [FrankingReviewOwnItem {
        device_uuid: &max_uuid,
        agreement_public_key_base64_url: &max_public_key,
    }];
    let params = params_for(
        &max_uuid,
        &max_uuid,
        &max_disclosure,
        &max_wrap,
        &max_own,
        &max_public_key,
    );
    assert_eq!(
        review_franking_disclosure(&material, &params).err(),
        Some(FrankingReviewError::NoDeviceWrap)
    );
}
