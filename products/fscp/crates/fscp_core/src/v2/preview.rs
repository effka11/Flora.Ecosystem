//! FCS-2 notification preview v2 (`fscp_v2.md` §14, §8).
//!
//! The pad algorithm: `withOverhead = utf8Length + 9`, the smallest bucket of
//! `{128, 256, 512, 768}` at least `withOverhead`, `padLen = bucket - withOverhead`
//! and a compact JSON text of exactly `bucket` bytes ending with `}`. The pad
//! field is appended before the closing brace, the same rule as §6.2
//! [`super::plaintext::pad_plaintext_json_v2`]; §14 does not constrain the JSON
//! key order of the encrypted plaintext beyond length.
//!
//! AAD/preimage builders are byte-only; the installation-key wrap lives in
//! `fscp_crypto::v2::preview`.

use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::aad::AAD_SEPARATOR_V2;
use super::canonical::{canonical_json_v2, canonical_json_v2_bytes};
use super::envelope::parse_created_at_v2;
use super::ids::{decode_base64url_strict_v2, encode_base64url_v2};

/// Preview AAD domain (`fscp_v2.md` §8).
pub const PREVIEW_AAD_DOMAIN_V2: &str = "flora.notifications.message-preview.v2";
/// Preview signature domain (`fscp_v2.md` §8).
pub const PREVIEW_SIGNATURE_DOMAIN_V2: &str = "flora.notifications.message-preview-signature.v2";
/// Allowed padded plaintext buckets (§14).
pub const PREVIEW_PAD_BUCKETS_V2: [usize; 4] = [128, 256, 512, 768];
/// Bytes added by the `,"pad":"…"` field itself (§14).
pub const PREVIEW_PAD_FIELD_OVERHEAD_V2: usize = 9;
/// Maximum `preview` Unicode code points (§14).
pub const PREVIEW_MAX_CODE_POINTS_V2: usize = 120;
/// Accepted preview `kind` values (§14).
pub const PREVIEW_KINDS_V2: [&str; 5] = ["text", "image", "voice", "video", "mixed"];
/// Installation-key wrap key length: the XChaCha20-Poly1305 key (§2, §14).
pub const PREVIEW_WRAP_KEY_BYTES_V2: usize = 32;

const PAD_MARKER: &str = ",\"pad\":\"";

/// Failure of the §14 preview rules (`malformed_plaintext`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct PreviewErrorV2 {
    detail: &'static str,
}

impl PreviewErrorV2 {
    /// Stable spec-facing code (§14: `malformed_plaintext`).
    #[must_use]
    pub fn code(&self) -> &'static str {
        "malformed_plaintext"
    }

    /// Offending field or rule.
    #[must_use]
    pub fn detail(&self) -> &'static str {
        self.detail
    }
}

impl core::fmt::Display for PreviewErrorV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "malformed_plaintext: preview {}", self.detail)
    }
}

impl std::error::Error for PreviewErrorV2 {}

/// Bucket description of one preview plaintext.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewPaddingV2 {
    /// UTF-8 bytes of the compact JSON without `pad`.
    pub utf8_bytes: usize,
    /// `utf8_bytes + 9`.
    pub with_overhead: usize,
    /// 128, 256, 512 or 768.
    pub bucket: usize,
    /// Number of `0` characters in the pad field.
    pub pad_length: usize,
    /// Padded compact JSON text.
    pub padded: String,
}

/// Compute the §14 bucket and padded text.
///
/// # Errors
///
/// [`PreviewErrorV2`] for more than 120 code points, an unknown `kind` or
/// `withOverhead` above 768.
pub fn preview_padding_v2(preview: &str, kind: &str) -> Result<PreviewPaddingV2, PreviewErrorV2> {
    if !PREVIEW_KINDS_V2.contains(&kind) {
        return Err(PreviewErrorV2 {
            detail: "kind must be text/image/voice/video/mixed",
        });
    }
    if preview.chars().count() > PREVIEW_MAX_CODE_POINTS_V2 {
        return Err(PreviewErrorV2 {
            detail: "preview exceeds 120 code points",
        });
    }
    let unpadded = canonical_json_v2(&serde_json::json!({
        "kind": kind,
        "preview": preview,
    }))
    .map_err(|_| PreviewErrorV2 {
        detail: "preview canonical JSON",
    })?;
    let utf8_bytes = unpadded.len();
    let with_overhead = utf8_bytes + PREVIEW_PAD_FIELD_OVERHEAD_V2;
    let bucket = PREVIEW_PAD_BUCKETS_V2
        .into_iter()
        .find(|bucket| *bucket >= with_overhead)
        .ok_or(PreviewErrorV2 {
            detail: "withOverhead exceeds the 768-byte bucket",
        })?;
    let pad_length = bucket - with_overhead;
    let mut padded = String::with_capacity(bucket);
    padded.push_str(&unpadded[..unpadded.len() - 1]);
    padded.push_str(PAD_MARKER);
    padded.extend(std::iter::repeat_n('0', pad_length));
    padded.push_str("\"}");
    debug_assert_eq!(padded.len(), bucket);
    debug_assert_eq!(
        utf8_bytes + PREVIEW_PAD_FIELD_OVERHEAD_V2 + pad_length,
        bucket
    );
    Ok(PreviewPaddingV2 {
        utf8_bytes,
        with_overhead,
        bucket,
        pad_length,
        padded,
    })
}

/// Validate a padded preview against the canonical bucket form.
///
/// # Errors
///
/// [`PreviewErrorV2`] when the text differs from [`preview_padding_v2`].
pub fn validate_padded_preview_v2(
    padded: &str,
    preview: &str,
    kind: &str,
) -> Result<(), PreviewErrorV2> {
    let expected = preview_padding_v2(preview, kind)?;
    if padded != expected.padded {
        return Err(PreviewErrorV2 {
            detail: "non-canonical pad field",
        });
    }
    Ok(())
}

/// Parse a padded preview and return `(preview, kind)`.
///
/// # Errors
///
/// [`PreviewErrorV2`] for a missing/non-zero pad, non-canonical JSON, extra
/// fields or a length that is not the canonical bucket.
pub fn parse_padded_preview_v2(padded: &str) -> Result<(String, String), PreviewErrorV2> {
    let stripped = padded.strip_suffix("\"}").ok_or(PreviewErrorV2 {
        detail: "padded preview must end with '}'",
    })?;
    let index = stripped.rfind(PAD_MARKER).ok_or(PreviewErrorV2 {
        detail: "padded preview has no pad field",
    })?;
    let pad = &stripped[index + PAD_MARKER.len()..];
    if !pad.bytes().all(|byte| byte == b'0') {
        return Err(PreviewErrorV2 {
            detail: "non-zero pad value",
        });
    }
    let unpadded = format!("{}}}", &stripped[..index]);
    let parsed: Value = serde_json::from_str(&unpadded).map_err(|_| PreviewErrorV2 {
        detail: "padded preview is not JSON",
    })?;
    let canonical = canonical_json_v2(&parsed).map_err(|_| PreviewErrorV2 {
        detail: "padded preview is not canonical JSON",
    })?;
    if canonical != unpadded {
        return Err(PreviewErrorV2 {
            detail: "padded preview without pad is not canonical JSON",
        });
    }
    let object = parsed.as_object().ok_or(PreviewErrorV2 {
        detail: "padded preview must be an object",
    })?;
    if object.len() != 2 || !object.contains_key("kind") || !object.contains_key("preview") {
        return Err(PreviewErrorV2 {
            detail: "padded preview must contain only preview/kind/pad",
        });
    }
    let preview = object["preview"]
        .as_str()
        .ok_or(PreviewErrorV2 {
            detail: "preview must be a string",
        })?
        .to_string();
    let kind = object["kind"]
        .as_str()
        .ok_or(PreviewErrorV2 {
            detail: "kind must be a string",
        })?
        .to_string();
    validate_padded_preview_v2(padded, &preview, &kind)?;
    Ok((preview, kind))
}

/// Fields of the §14 preview AAD line.
#[derive(Debug, Clone, Copy)]
pub struct PreviewAadInputV2<'a> {
    /// `previewId`.
    pub preview_id: &'a str,
    /// `wireMessageUuid`.
    pub wire_message_uuid: &'a str,
    /// `wireSha256Base64Url`.
    pub wire_sha256_base64_url: &'a str,
    /// `conversationUuid`.
    pub conversation_uuid: &'a str,
    /// `senderUserUuid`.
    pub sender_user_uuid: &'a str,
    /// `recipientUserUuid`.
    pub recipient_user_uuid: &'a str,
    /// `recipientInstallationUuid`.
    pub recipient_installation_uuid: &'a str,
    /// `recipientPreviewKeyId`.
    pub recipient_preview_key_id: &'a str,
    /// `issuedAt`.
    pub issued_at: &'a str,
    /// `expiresAt`.
    pub expires_at: &'a str,
}

fn require_uuid(value: &str, detail: &'static str) -> Result<(), PreviewErrorV2> {
    match Uuid::parse_str(value) {
        Ok(parsed) if parsed.to_string() == value => Ok(()),
        _ => Err(PreviewErrorV2 { detail }),
    }
}

fn require_hash32(value: &str, detail: &'static str) -> Result<(), PreviewErrorV2> {
    let decoded = decode_base64url_strict_v2(value).map_err(|_| PreviewErrorV2 { detail })?;
    if decoded.len() != 32 {
        return Err(PreviewErrorV2 { detail });
    }
    Ok(())
}

/// §14 AAD line:
///
/// ```text
/// flora.notifications.message-preview.v2 | previewId | wireMessageUuid |
/// wireSha256Base64Url | conversationUuid | senderUserUuid | recipientUserUuid |
/// recipientInstallationUuid | recipientPreviewKeyId | issuedAt | expiresAt
/// ```
///
/// # Errors
///
/// [`PreviewErrorV2`] for a malformed UUID, digest or §8 timestamp.
pub fn preview_aad_v2(input: &PreviewAadInputV2<'_>) -> Result<String, PreviewErrorV2> {
    for (value, detail) in [
        (input.preview_id, "previewId"),
        (input.wire_message_uuid, "wireMessageUuid"),
        (input.conversation_uuid, "conversationUuid"),
        (input.sender_user_uuid, "senderUserUuid"),
        (input.recipient_user_uuid, "recipientUserUuid"),
        (
            input.recipient_installation_uuid,
            "recipientInstallationUuid",
        ),
        (input.recipient_preview_key_id, "recipientPreviewKeyId"),
    ] {
        require_uuid(value, detail)?;
    }
    require_hash32(input.wire_sha256_base64_url, "wireSha256Base64Url")?;
    for (value, detail) in [
        (input.issued_at, "issuedAt"),
        (input.expires_at, "expiresAt"),
    ] {
        parse_created_at_v2(value).map_err(|_| PreviewErrorV2 { detail })?;
    }
    Ok([
        PREVIEW_AAD_DOMAIN_V2,
        input.preview_id,
        input.wire_message_uuid,
        input.wire_sha256_base64_url,
        input.conversation_uuid,
        input.sender_user_uuid,
        input.recipient_user_uuid,
        input.recipient_installation_uuid,
        input.recipient_preview_key_id,
        input.issued_at,
        input.expires_at,
    ]
    .join(AAD_SEPARATOR_V2))
}

/// `UTF8(domain + " | " + canonicalJson(envelope without senderSignature))` (§8).
#[must_use]
pub fn preview_signature_preimage_v2(canonical_envelope_without_signature: &[u8]) -> Vec<u8> {
    let mut preimage = Vec::with_capacity(
        PREVIEW_SIGNATURE_DOMAIN_V2.len()
            + AAD_SEPARATOR_V2.len()
            + canonical_envelope_without_signature.len(),
    );
    preimage.extend_from_slice(PREVIEW_SIGNATURE_DOMAIN_V2.as_bytes());
    preimage.extend_from_slice(AAD_SEPARATOR_V2.as_bytes());
    preimage.extend_from_slice(canonical_envelope_without_signature);
    preimage
}

/// `b64u(SHA-256(exact UTF-8 fscp2 wire))` (§14).
///
/// # Errors
///
/// [`PreviewErrorV2`] when the referenced wire is not an `fscp2:` container.
pub fn preview_wire_sha256_v2(wire: &str) -> Result<String, PreviewErrorV2> {
    if !wire.starts_with("fscp2:") {
        return Err(PreviewErrorV2 {
            detail: "referenced wire must be fscp2:",
        });
    }
    Ok(encode_base64url_v2(&Sha256::digest(wire.as_bytes())))
}

/// Canonical bytes of a preview envelope without `senderSignature` (§8).
///
/// # Errors
///
/// [`PreviewErrorV2`] when canonical JSON cannot represent the object.
pub fn preview_canonical_without_signature_v2(
    envelope: &serde_json::Map<String, Value>,
) -> Result<Vec<u8>, PreviewErrorV2> {
    let mut object = envelope.clone();
    object.remove("senderSignature");
    canonical_json_v2_bytes(&Value::Object(object)).map_err(|_| PreviewErrorV2 {
        detail: "preview canonical JSON",
    })
}
