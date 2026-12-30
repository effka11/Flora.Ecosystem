//! AAD line builders — byte parity with `products/fscp/ts/src/aad.ts`.
//!
//! Both lines are AEAD associated data, not display text: the separator is
//! `" | "`, UUIDs are lowercased, `createdAt` is copied verbatim, and field order
//! is frozen by the wire. Any deviation silently breaks decryption for every
//! other implementation, so the builders mirror the TypeScript SoT expression by
//! expression instead of normalising anything on their own.
//!
//! The body line has two versions (`documents/security/franking.md` §4.2): a
//! non-empty trimmed frank tag switches it to `v1_1` and appends the tag; without
//! a tag the line is byte-identical to the frozen v1 line.

/// `flora.messaging.recipient-key-envelope.v1` AAD domain.
pub const RECIPIENT_KEY_ENVELOPE_AAD_DOMAIN_V1: &str = "flora.messaging.recipient-key-envelope.v1";
/// Message body AAD context without franking (frozen v1 wire).
pub const MESSAGE_BODY_CONTEXT_V1: &str = "flora.messaging.message.v1";
/// Message body AAD context with a frank tag.
pub const MESSAGE_BODY_CONTEXT_V1_1: &str = "flora.messaging.message.v1_1";
/// Field separator of every FSCP AAD line.
pub const AAD_SEPARATOR: &str = " | ";

/// Fields of the per-recipient RKE AAD line (`recipientKeyEnvelopeAadLine`).
#[derive(Clone, Copy, Debug)]
pub struct RecipientKeyEnvelopeAadParams<'a> {
    /// Envelope `conversationUuid`.
    pub conversation_uuid: &'a str,
    /// Envelope `keyEpochId`.
    pub key_epoch_id: &'a str,
    /// Envelope `messageUuid`.
    pub message_uuid: &'a str,
    /// Envelope `messageKeyId`.
    pub message_key_id: &'a str,
    /// Envelope `senderUserUuid`.
    pub sender_user_uuid: &'a str,
    /// Envelope `senderDeviceUuid`.
    pub sender_device_uuid: &'a str,
    /// Recipient row `userUuid`.
    pub recipient_user_uuid: &'a str,
    /// Recipient row `deviceUuid`.
    pub recipient_device_uuid: &'a str,
    /// Recipient row `recipientAgreementPublicKeyId`.
    pub recipient_agreement_public_key_id: &'a str,
}

/// Fields of the message body AAD line (`messageBodyAadLine`).
#[derive(Clone, Copy, Debug)]
pub struct MessageBodyAadParams<'a> {
    /// Envelope `conversationUuid`.
    pub conversation_uuid: &'a str,
    /// Envelope `keyEpochId`.
    pub key_epoch_id: &'a str,
    /// Envelope `messageUuid`.
    pub message_uuid: &'a str,
    /// Envelope `messageKeyId`.
    pub message_key_id: &'a str,
    /// Envelope `senderUserUuid`.
    pub sender_user_uuid: &'a str,
    /// Envelope `senderDeviceUuid`.
    pub sender_device_uuid: &'a str,
    /// Envelope `createdAt`, copied exactly as it appears on the wire.
    pub created_at: &'a str,
    /// Envelope `frankTagBase64Url`; `None` or a whitespace-only value keeps v1.
    pub frank_tag_base64_url: Option<&'a str>,
}

/// AAD of one `recipients[]` entry (UTC-domain `recipientKeyEnvelopeAadLine`).
///
/// # Examples
///
/// ```
/// use fscp_crypto::aad::{RecipientKeyEnvelopeAadParams, recipient_key_envelope_aad_line};
///
/// let line = recipient_key_envelope_aad_line(&RecipientKeyEnvelopeAadParams {
///     conversation_uuid: "17CAED55-CCF4-5FD2-8DC6-286A38DDEA14",
///     key_epoch_id: "00000000-0000-4000-8000-000000000001",
///     message_uuid: "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
///     message_key_id: "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
///     sender_user_uuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
///     sender_device_uuid: "00000000-0000-4000-8000-000000000002",
///     recipient_user_uuid: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
///     recipient_device_uuid: "00000000-0000-4000-8000-000000000002",
///     recipient_agreement_public_key_id: "0940e271-1c3d-50e4-9e99-eb4e147b8c1e",
/// });
///
/// assert_eq!(
///     line,
///     "flora.messaging.recipient-key-envelope.v1 | 17caed55-ccf4-5fd2-8dc6-286a38ddea14 \
///      | 00000000-0000-4000-8000-000000000001 | cccccccc-cccc-4ccc-8ccc-cccccccccccc \
///      | dddddddd-dddd-4ddd-8ddd-dddddddddddd | aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa \
///      | 00000000-0000-4000-8000-000000000002 | bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb \
///      | 00000000-0000-4000-8000-000000000002 | 0940e271-1c3d-50e4-9e99-eb4e147b8c1e",
/// );
/// ```
#[must_use]
pub fn recipient_key_envelope_aad_line(params: &RecipientKeyEnvelopeAadParams<'_>) -> String {
    let fields = [
        params.conversation_uuid,
        params.key_epoch_id,
        params.message_uuid,
        params.message_key_id,
        params.sender_user_uuid,
        params.sender_device_uuid,
        params.recipient_user_uuid,
        params.recipient_device_uuid,
        params.recipient_agreement_public_key_id,
    ];
    let mut line = String::from(RECIPIENT_KEY_ENVELOPE_AAD_DOMAIN_V1);
    for field in fields {
        line.push_str(AAD_SEPARATOR);
        line.push_str(&field.to_lowercase());
    }
    line
}

/// AAD of the message body (`messageBodyAadLine`).
///
/// # Examples
///
/// ```
/// use fscp_crypto::aad::{MessageBodyAadParams, message_body_aad_line};
///
/// let params = MessageBodyAadParams {
///     conversation_uuid: "b338d82e-ee40-53a4-a6c4-bd587cd2f7c1",
///     key_epoch_id: "00000000-0000-4000-8000-000000000001",
///     message_uuid: "33333333-3333-4333-8333-333333333333",
///     message_key_id: "44444444-4444-4444-8444-444444444444",
///     sender_user_uuid: "55555555-5555-4555-8555-555555555555",
///     sender_device_uuid: "00000000-0000-4000-8000-000000000002",
///     created_at: "2026-01-01T00:00:00.000Z",
///     frank_tag_base64_url: None,
/// };
///
/// assert!(message_body_aad_line(&params).starts_with("flora.messaging.message.v1 | "));
/// assert!(message_body_aad_line(&MessageBodyAadParams {
///     frank_tag_base64_url: Some("tyrkU7moxeLACZJpc1jnhXJ3DgHzTDM-48994GLwG94"),
///     ..params
/// })
/// .starts_with("flora.messaging.message.v1_1 | "));
/// ```
#[must_use]
pub fn message_body_aad_line(params: &MessageBodyAadParams<'_>) -> String {
    let frank_tag = params
        .frank_tag_base64_url
        .map(javascript_trim)
        .filter(|tag| !tag.is_empty());
    let mut line = String::from(if frank_tag.is_some() {
        MESSAGE_BODY_CONTEXT_V1_1
    } else {
        MESSAGE_BODY_CONTEXT_V1
    });
    for field in [
        params.conversation_uuid,
        params.key_epoch_id,
        params.message_uuid,
        params.message_key_id,
        params.sender_user_uuid,
        params.sender_device_uuid,
    ] {
        line.push_str(AAD_SEPARATOR);
        line.push_str(&field.to_lowercase());
    }
    line.push_str(AAD_SEPARATOR);
    line.push_str(params.created_at);
    if let Some(tag) = frank_tag {
        line.push_str(AAD_SEPARATOR);
        line.push_str(tag);
    }
    line
}

/// `String.prototype.trim` (ECMA-262 `WhiteSpace` + `LineTerminator`).
///
/// The set differs from Rust's `char::is_whitespace` in both directions: U+FEFF is
/// whitespace in JavaScript, U+0085 is not. The frank tag decides the AAD version,
/// so trimming must match the TypeScript SoT exactly or one stack emits `v1_1`
/// while the other emits `v1` for a tag made only of such characters.
pub(crate) fn javascript_trim(value: &str) -> &str {
    value.trim_matches(|c: char| {
        matches!(
            c,
            '\u{0009}'..='\u{000D}'
                | '\u{0020}'
                | '\u{00A0}'
                | '\u{1680}'
                | '\u{2000}'..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
        )
    })
}
