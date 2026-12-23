//! Tests for the two franking helpers this crate adds on top of the re-exported
//! crypto/core surface: `frankingReportBlockedByMissingReceipt` and
//! `parseFrankedPlaintextV1` (`products/fscp/ts/src/franking.ts`,
//! `products/fscp/ts/src/franking_disclosure.ts`).

use serde_json::json;

use crate::{
    FrankedPlaintextError, FrankingReportReceiptInput, FscpMessageBlock, PlaintextError,
    franking_report_blocked_by_missing_receipt, parse_franked_plaintext_v1,
};

// ── frankingReportBlockedByMissingReceipt ─────────────────────────────────────

fn blocked(frank_tag_base64_url: Option<&str>, has_server_frank_receipt: bool) -> bool {
    franking_report_blocked_by_missing_receipt(FrankingReportReceiptInput {
        frank_tag_base64_url,
        has_server_frank_receipt,
    })
}

#[test]
fn a_tagged_message_without_a_receipt_blocks_the_complaint() {
    assert!(blocked(Some("tag"), false));
    assert!(blocked(
        Some("  rsJg-IwBcAD4ppXrJ7fRJraBGQCP2V2SxTQjcU78KTE  "),
        false
    ));
}

#[test]
fn a_tagged_message_with_a_receipt_stays_reportable() {
    assert!(!blocked(Some("tag"), true));
}

#[test]
fn an_untagged_v1_message_never_blocks() {
    assert!(!blocked(None, false));
    assert!(!blocked(None, true));
}

#[test]
fn a_blank_tag_is_treated_as_untagged() {
    assert!(!blocked(Some(""), false));
    assert!(!blocked(Some("   "), false));
    assert!(!blocked(Some("\t\n"), true));
}

// ── parseFrankedPlaintextV1 ───────────────────────────────────────────────────

#[test]
fn parses_a_padded_tuple_plaintext_into_blocks() {
    let plaintext = r#"{"type":"blocks","version":1,"blocks":[{"kind":"text","body":"недопустимое сообщение"}],"clientCreatedAt":"2026-08-22T13:00:00.000Z","frankingKeyBase64Url":"qaqrrK2ur7CxsrO0tba3uLm6u7y9vr_AwcLDxMXGx8g","pad":"0000000000000000000000000000000000"}"#;
    let parsed = parse_franked_plaintext_v1(plaintext.as_bytes()).expect("tuple plaintext parses");
    assert_eq!(parsed.kind, "blocks");
    assert_eq!(parsed.version, 1);
    assert_eq!(
        parsed.blocks,
        vec![FscpMessageBlock::Text {
            body: "недопустимое сообщение".to_string()
        }]
    );
    assert_eq!(parsed.client_created_at, "2026-08-22T13:00:00.000Z");
    assert_eq!(parsed.reply_to, None);
}

#[test]
fn unknown_top_level_fields_and_block_kinds_survive_the_same_way_as_on_decrypt() {
    let plaintext = json!({
        "type": "blocks",
        "version": 1,
        "blocks": [
            { "kind": "text", "body": "до" },
            { "kind": "sticker", "stickerId": "flower-42" },
            { "kind": "text", "body": "после" },
        ],
        "clientCreatedAt": "2026-01-01T00:00:00.000Z",
        "frankingKeyBase64Url": "kf",
        "pad": "000",
    });
    let bytes = serde_json::to_vec(&plaintext).expect("json");
    let parsed = parse_franked_plaintext_v1(&bytes).expect("valid plaintext");
    assert_eq!(
        parsed.blocks,
        vec![
            FscpMessageBlock::Text {
                body: "до".into()
            },
            FscpMessageBlock::Unknown {
                original_kind: "sticker".into()
            },
            FscpMessageBlock::Text {
                body: "после".into()
            },
        ]
    );
}

#[test]
fn parses_a_legacy_text_tuple_plaintext() {
    let parsed = parse_franked_plaintext_v1(br#"{"type":"text","body":"hello"}"#)
        .expect("legacy plaintext parses");
    assert_eq!(
        parsed.blocks,
        vec![FscpMessageBlock::Text {
            body: "hello".to_string()
        }]
    );
}

#[test]
fn non_json_tuple_bytes_are_a_typed_error() {
    assert_eq!(
        parse_franked_plaintext_v1(b"not json at all"),
        Err(FrankedPlaintextError::InvalidJson)
    );
    assert_eq!(
        parse_franked_plaintext_v1(b"{\"type\":\"blocks\","),
        Err(FrankedPlaintextError::InvalidJson)
    );
    // Invalid UTF-8 cannot be JSON: the reviewer fails closed instead of
    // parsing a replacement-character variant of the bytes.
    assert_eq!(
        parse_franked_plaintext_v1(b"{\"type\":\"blocks\",\"blocks\":[]\xFF}"),
        Err(FrankedPlaintextError::InvalidJson)
    );
}

#[test]
fn json_that_is_not_a_message_plaintext_is_a_normaliser_error() {
    assert_eq!(
        parse_franked_plaintext_v1(b"null"),
        Err(FrankedPlaintextError::Plaintext(PlaintextError))
    );
    assert_eq!(
        parse_franked_plaintext_v1(br#"{"type":"blocks"}"#),
        Err(FrankedPlaintextError::Plaintext(PlaintextError))
    );
    assert_eq!(
        parse_franked_plaintext_v1(br#"{"type":"other"}"#),
        Err(FrankedPlaintextError::Plaintext(PlaintextError))
    );
}
