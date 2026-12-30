//! FCS-2 plaintext padding (`fscp_v2.md` §6.2).
//!
//! ```text
//! PAD_FIELD_OVERHEAD_BYTES = 9
//! withOverhead = utf8Length + 9
//! step = 256 if withOverhead <= 4096 else 1024
//! bucket = ceil(withOverhead / step) * step
//! padLen = bucket - utf8Length - 9
//! ```
//!
//! The `,"pad":"<zeros>"` field is inserted before the final `}`. Byte output
//! equals the frozen v1 `padPlaintextJsonV1` for the same JSON object.

use serde_json::{Map, Value};
use uuid::Uuid;

use super::envelope::parse_created_at_v2;

/// Bytes added by the `,"pad":"…"` field itself.
pub const PAD_FIELD_OVERHEAD_BYTES_V2: usize = 9;
/// Bucket step below [`PAD_SMALL_LIMIT_BYTES_V2`].
pub const PAD_SMALL_STEP_V2: usize = 256;
/// Bucket step at or above [`PAD_SMALL_LIMIT_BYTES_V2`].
pub const PAD_LARGE_STEP_V2: usize = 1024;
/// `withOverhead` boundary between the small and large step.
pub const PAD_SMALL_LIMIT_BYTES_V2: usize = 4096;
/// Maximum padded plaintext bytes before encryption (`fscp_v2.md` §18).
pub const FSCP_V2_MAX_TEXT_BYTES: usize = 20 * 1024;

const PAD_MARKER: &str = ",\"pad\":\"";

/// Failure of the §6.2 padding rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PlaintextPadErrorV2 {
    /// The input is not a JSON object text ending with `}`.
    NotAnObject,
    /// The pad field is absent, non-zero, or its length does not match the bucket.
    NonCanonicalPadding,
}

impl core::fmt::Display for PlaintextPadErrorV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NotAnObject => {
                f.write_str("plaintext padding: input must be a JSON object ending with '}'")
            }
            Self::NonCanonicalPadding => f.write_str("plaintext padding: non-canonical pad field"),
        }
    }
}

impl std::error::Error for PlaintextPadErrorV2 {}

/// Plaintext `kind` values accepted by FCS-2 (`fscp_v2.md` §6.2).
pub const FSCP_V2_PLAINTEXT_KINDS: [&str; 4] = ["text", "voice", "image", "video"];

/// Failure of the §6.2 plaintext rules (`malformed_plaintext`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MessagePlaintextErrorV2 {
    /// The plaintext object violates a §6.2 rule.
    Malformed(&'static str),
}

impl MessagePlaintextErrorV2 {
    /// Stable spec-facing code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Malformed(_) => "malformed_plaintext",
        }
    }
}

impl core::fmt::Display for MessagePlaintextErrorV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Malformed(detail) => write!(f, "malformed_plaintext: {detail}"),
        }
    }
}

impl std::error::Error for MessagePlaintextErrorV2 {}

const PLAINTEXT_KEYS: &[&str] = &[
    "blocks",
    "clientCreatedAt",
    "frankingKeyBase64Url",
    "replyTo",
    "type",
    "version",
];
const REPLY_TO_KEYS: &[&str] = &["authorDisplayName", "messageUuid", "preview"];

/// Enforce the §6.2 plaintext rules on a parsed JSON object.
///
/// `replyTo` must be absent when there is no reply (a `null` value is
/// rejected); media blocks carry `assetUuid` + `encryption` and no `body`; the
/// `encryption` object itself belongs to §11 (media domain). `clientCreatedAt`
/// and every UUID use the §8 canonical forms.
///
/// # Errors
///
/// [`MessagePlaintextErrorV2::Malformed`] for any deviation.
pub fn validate_message_plaintext_v2(plaintext: &Value) -> Result<(), MessagePlaintextErrorV2> {
    let object = plaintext
        .as_object()
        .ok_or(MessagePlaintextErrorV2::Malformed(
            "plaintext must be an object",
        ))?;
    require_keys(object, PLAINTEXT_KEYS, "unknown plaintext field")?;
    for required in [
        "type",
        "version",
        "blocks",
        "clientCreatedAt",
        "frankingKeyBase64Url",
    ] {
        if !object.contains_key(required) {
            return Err(MessagePlaintextErrorV2::Malformed(
                "missing required plaintext field",
            ));
        }
    }
    if object.get("type").and_then(Value::as_str) != Some("blocks") {
        return Err(MessagePlaintextErrorV2::Malformed(
            "plaintext type must be blocks",
        ));
    }
    if object.get("version").and_then(Value::as_u64) != Some(2) {
        return Err(MessagePlaintextErrorV2::Malformed(
            "plaintext version must be 2",
        ));
    }
    let created_at = object
        .get("clientCreatedAt")
        .and_then(Value::as_str)
        .ok_or(MessagePlaintextErrorV2::Malformed(
            "clientCreatedAt must be a string",
        ))?;
    parse_created_at_v2(created_at).map_err(|_| {
        MessagePlaintextErrorV2::Malformed("clientCreatedAt must be YYYY-MM-DDTHH:MM:SS.sssZ")
    })?;

    let blocks = object.get("blocks").and_then(Value::as_array).ok_or(
        MessagePlaintextErrorV2::Malformed("blocks must be an array"),
    )?;
    if blocks.is_empty() {
        return Err(MessagePlaintextErrorV2::Malformed(
            "blocks must not be empty",
        ));
    }
    for block in blocks {
        validate_block(block)?;
    }

    match object.get("replyTo") {
        None => {}
        Some(Value::Object(_)) => validate_reply_to(object.get("replyTo"))?,
        Some(_) => {
            return Err(MessagePlaintextErrorV2::Malformed(
                "replyTo must be absent or an object",
            ));
        }
    }

    match object.get("frankingKeyBase64Url") {
        Some(Value::Null) => {}
        Some(Value::String(raw)) => {
            let decoded = super::ids::decode_base64url_strict_v2(raw)
                .map_err(|_| MessagePlaintextErrorV2::Malformed("frankingKeyBase64Url"))?;
            if decoded.len() != 32 {
                return Err(MessagePlaintextErrorV2::Malformed(
                    "frankingKeyBase64Url must be 32 bytes",
                ));
            }
        }
        _ => {
            return Err(MessagePlaintextErrorV2::Malformed(
                "frankingKeyBase64Url must be null or base64url",
            ));
        }
    }
    Ok(())
}

fn validate_block(block: &Value) -> Result<(), MessagePlaintextErrorV2> {
    let object = block.as_object().ok_or(MessagePlaintextErrorV2::Malformed(
        "block must be an object",
    ))?;
    let kind =
        object
            .get("kind")
            .and_then(Value::as_str)
            .ok_or(MessagePlaintextErrorV2::Malformed(
                "block kind must be a string",
            ))?;
    if !FSCP_V2_PLAINTEXT_KINDS.contains(&kind) {
        return Err(MessagePlaintextErrorV2::Malformed(
            "block kind is not one of text/voice/image/video",
        ));
    }
    if kind == "text" {
        require_keys(object, &["body", "kind"], "unknown text block field")?;
        if !object.get("body").is_some_and(Value::is_string) {
            return Err(MessagePlaintextErrorV2::Malformed(
                "text block requires a string body",
            ));
        }
        return Ok(());
    }
    require_keys(
        object,
        &["assetUuid", "encryption", "kind"],
        "unknown media block field",
    )?;
    let asset_uuid = object.get("assetUuid").and_then(Value::as_str).ok_or(
        MessagePlaintextErrorV2::Malformed("media block requires assetUuid"),
    )?;
    let parsed = Uuid::parse_str(asset_uuid)
        .map_err(|_| MessagePlaintextErrorV2::Malformed("assetUuid must be a UUID"))?;
    if parsed.to_string() != asset_uuid || parsed.get_version_num() != 4 {
        return Err(MessagePlaintextErrorV2::Malformed(
            "assetUuid must be a lowercase canonical UUIDv4",
        ));
    }
    if !object.get("encryption").is_some_and(Value::is_object) {
        return Err(MessagePlaintextErrorV2::Malformed(
            "media block requires an encryption object",
        ));
    }
    Ok(())
}

fn validate_reply_to(reply_to: Option<&Value>) -> Result<(), MessagePlaintextErrorV2> {
    let object = reply_to
        .and_then(Value::as_object)
        .ok_or(MessagePlaintextErrorV2::Malformed(
            "replyTo must be an object",
        ))?;
    require_keys(object, REPLY_TO_KEYS, "unknown replyTo field")?;
    let message_uuid = object.get("messageUuid").and_then(Value::as_str).ok_or(
        MessagePlaintextErrorV2::Malformed("replyTo.messageUuid must be a string"),
    )?;
    let parsed = Uuid::parse_str(message_uuid)
        .map_err(|_| MessagePlaintextErrorV2::Malformed("replyTo.messageUuid must be a UUID"))?;
    if parsed.to_string() != message_uuid || parsed.get_version_num() != 7 {
        return Err(MessagePlaintextErrorV2::Malformed(
            "replyTo.messageUuid must be a lowercase canonical UUIDv7",
        ));
    }
    for field in ["authorDisplayName", "preview"] {
        if !object.get(field).is_some_and(Value::is_string) {
            return Err(MessagePlaintextErrorV2::Malformed(
                "replyTo field must be a string",
            ));
        }
    }
    Ok(())
}

fn require_keys(
    object: &Map<String, Value>,
    allowed: &[&str],
    message: &'static str,
) -> Result<(), MessagePlaintextErrorV2> {
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(MessagePlaintextErrorV2::Malformed(message));
    }
    Ok(())
}

impl PlaintextPadErrorV2 {
    /// Stable spec-facing code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotAnObject => "malformed_plaintext",
            Self::NonCanonicalPadding => "non_canonical_padding",
        }
    }
}

/// Bucket description of one plaintext JSON object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaddingV2 {
    /// UTF-8 bytes of the unpadded JSON.
    pub utf8_bytes: usize,
    /// `utf8_bytes + PAD_FIELD_OVERHEAD_BYTES`.
    pub with_overhead: usize,
    /// 256 or 1024.
    pub step: usize,
    /// Padded UTF-8 length.
    pub bucket: usize,
    /// Number of `0` characters in the pad field.
    pub pad_length: usize,
}

/// Compute the §6.2 bucket for compact JSON text.
///
/// # Errors
///
/// [`PlaintextPadErrorV2::NotAnObject`] when the text does not end with `}`.
pub fn padding_v2(json_text: &str) -> Result<PaddingV2, PlaintextPadErrorV2> {
    if !json_text.ends_with('}') {
        return Err(PlaintextPadErrorV2::NotAnObject);
    }
    let utf8_bytes = json_text.len();
    let with_overhead = utf8_bytes + PAD_FIELD_OVERHEAD_BYTES_V2;
    let step = if with_overhead <= PAD_SMALL_LIMIT_BYTES_V2 {
        PAD_SMALL_STEP_V2
    } else {
        PAD_LARGE_STEP_V2
    };
    let bucket = with_overhead.div_ceil(step) * step;
    Ok(PaddingV2 {
        utf8_bytes,
        with_overhead,
        step,
        bucket,
        pad_length: bucket - with_overhead,
    })
}

/// `padPlaintextJsonV2`: insert the pad field and return the padded text.
///
/// # Errors
///
/// [`PlaintextPadErrorV2::NotAnObject`] when the input does not end with `}`.
pub fn pad_plaintext_json_v2(json_text: &str) -> Result<String, PlaintextPadErrorV2> {
    let padding = padding_v2(json_text)?;
    let mut padded = String::with_capacity(padding.bucket);
    padded.push_str(&json_text[..json_text.len() - 1]);
    padded.push_str(PAD_MARKER);
    padded.extend(std::iter::repeat_n('0', padding.pad_length));
    padded.push_str("\"}");
    debug_assert_eq!(padded.len(), padding.bucket);
    Ok(padded)
}

/// Validate a padded plaintext and return the unpadded JSON.
///
/// Rejects a missing pad field, a non-zero pad value and a pad length that is
/// not the canonical bucket length for the remaining object.
///
/// # Errors
///
/// [`PlaintextPadErrorV2::NonCanonicalPadding`] for every deviation; the
/// unpadded text must still parse as a JSON object.
pub fn validate_padded_plaintext_json_v2(padded: &str) -> Result<String, PlaintextPadErrorV2> {
    let stripped = padded
        .strip_suffix("\"}")
        .ok_or(PlaintextPadErrorV2::NonCanonicalPadding)?;
    let index = stripped
        .rfind(PAD_MARKER)
        .ok_or(PlaintextPadErrorV2::NonCanonicalPadding)?;
    let pad_chars = &stripped[index + PAD_MARKER.len()..];
    if !pad_chars.bytes().all(|byte| byte == b'0') {
        return Err(PlaintextPadErrorV2::NonCanonicalPadding);
    }
    let unpadded = format!("{}}}", &stripped[..index]);
    let parsed: Value =
        serde_json::from_str(&unpadded).map_err(|_| PlaintextPadErrorV2::NonCanonicalPadding)?;
    if !parsed.is_object() {
        return Err(PlaintextPadErrorV2::NotAnObject);
    }
    if pad_plaintext_json_v2(&unpadded)? != padded {
        return Err(PlaintextPadErrorV2::NonCanonicalPadding);
    }
    Ok(unpadded)
}
