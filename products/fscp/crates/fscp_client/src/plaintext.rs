//! FSCP message plaintext model, normalisation and preview helpers.
//!
//! Byte parity with the block/plaintext types of `products/fscp/ts/src/envelope.ts`
//! and the preview helpers of `products/fscp/ts/src/preview.ts`. The model is the
//! typed *decryption* surface; [`normalize_fscp_message_plaintext`] is the lenient
//! forward-compatible parser that turns arbitrary JSON into the model (unknown
//! block kinds become `Unknown` placeholders instead of being silently dropped).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::PlaintextError;

/// `FscpAssetEncryption`: asset payload descriptor.
///
/// Two wire shapes share the struct: the legacy `aes-gcm` header (`nonceBase64Url`)
/// and the §11 v2 secretstream descriptor (`version`, `headerBase64Url`,
/// `chunkSize`, `size`; no nonce). Fields of the other shape stay `None` and are
/// omitted from the serialised form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FscpAssetEncryption {
    /// `aes-gcm` or `xchacha20-poly1305-stream`.
    pub algorithm: String,
    pub key_base64_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce_base64_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_base64_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunk_size: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

/// One message block. The wire tag is `kind`; field names are camelCase.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FscpMessageBlock {
    /// `{ "kind": "text", "body": "..." }`.
    Text { body: String },
    /// `{ "kind": "voice", ... }`.
    Voice {
        asset_uuid: String,
        duration_ms: i64,
        /// Normalised bar levels (`0.0..=1.0`), as the TS SoT stores them.
        waveform: Vec<f64>,
        content_type: String,
        encryption: FscpAssetEncryption,
    },
    /// `{ "kind": "image", ... }`.
    Image {
        asset_uuid: String,
        content_type: String,
        encryption: FscpAssetEncryption,
    },
    /// `{ "kind": "video", ... }`.
    Video {
        asset_uuid: String,
        content_type: String,
        duration_ms: i64,
        width: i64,
        height: i64,
        encryption: FscpAssetEncryption,
    },
    /// Forward-compat placeholder `{ "kind": "unknown", "originalKind": "..." }`.
    Unknown { original_kind: String },
}

/// Reply reference (denormalised preview, as in the TS SoT).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FscpMessageReplyRef {
    pub message_uuid: String,
    pub author_display_name: String,
    pub preview: String,
}

/// Decrypted message plaintext.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FscpMessagePlaintext {
    /// `blocks`.
    #[serde(rename = "type")]
    pub kind: String,
    /// `1`.
    pub version: u8,
    pub blocks: Vec<FscpMessageBlock>,
    pub client_created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<FscpMessageReplyRef>,
}

fn normalize_reply_ref(raw: Option<&Value>) -> Option<FscpMessageReplyRef> {
    let obj = raw?.as_object()?;
    Some(FscpMessageReplyRef {
        message_uuid: obj.get("messageUuid")?.as_str()?.to_string(),
        author_display_name: obj.get("authorDisplayName")?.as_str()?.to_string(),
        preview: obj.get("preview")?.as_str()?.to_string(),
    })
}

/// The §11 stream chunk size (`FSCP_MEDIA_STREAM_CHUNK_SIZE`).
const FSCP_MEDIA_STREAM_CHUNK_SIZE: u32 = 65_536;

/// Reads an `encryption` descriptor in either wire shape. A missing or mistyped
/// field returns `None`, so the media block falls through to the forward-compat
/// `Unknown` placeholder like any other malformed block.
fn asset_encryption(enc: Option<&Map<String, Value>>) -> Option<FscpAssetEncryption> {
    let e = enc?;
    match e.get("algorithm").and_then(Value::as_str)? {
        "aes-gcm" => Some(FscpAssetEncryption {
            algorithm: "aes-gcm".to_string(),
            key_base64_url: e.get("keyBase64Url").and_then(Value::as_str)?.to_string(),
            nonce_base64_url: Some(e.get("nonceBase64Url").and_then(Value::as_str)?.to_string()),
            version: None,
            header_base64_url: None,
            chunk_size: None,
            size: None,
        }),
        "xchacha20-poly1305-stream" => {
            if e.get("version").and_then(Value::as_u64) != Some(2) {
                return None;
            }
            if e.get("chunkSize").and_then(Value::as_u64)
                != Some(u64::from(FSCP_MEDIA_STREAM_CHUNK_SIZE))
            {
                return None;
            }
            Some(FscpAssetEncryption {
                algorithm: "xchacha20-poly1305-stream".to_string(),
                key_base64_url: e.get("keyBase64Url").and_then(Value::as_str)?.to_string(),
                nonce_base64_url: None,
                version: Some(2),
                header_base64_url: Some(
                    e.get("headerBase64Url")
                        .and_then(Value::as_str)?
                        .to_string(),
                ),
                chunk_size: Some(FSCP_MEDIA_STREAM_CHUNK_SIZE),
                size: Some(e.get("size").and_then(Value::as_u64)?),
            })
        }
        _ => None,
    }
}

fn normalize_block(block: &Map<String, Value>) -> Option<FscpMessageBlock> {
    let kind = block.get("kind").and_then(Value::as_str);

    if kind == Some("text")
        && let Some(body) = block.get("body").and_then(Value::as_str)
    {
        return Some(FscpMessageBlock::Text {
            body: body.to_string(),
        });
    }

    if let Some(encryption) = asset_encryption(block.get("encryption").and_then(Value::as_object)) {
        if kind == Some("voice")
            && let (Some(asset_uuid), Some(duration_ms), Some(content_type)) = (
                block.get("assetUuid").and_then(Value::as_str),
                block.get("durationMs").and_then(Value::as_i64),
                block.get("contentType").and_then(Value::as_str),
            )
        {
            let waveform = block
                .get("waveform")
                .and_then(Value::as_array)
                .map(|w| w.iter().filter_map(Value::as_f64).collect())
                .unwrap_or_default();
            return Some(FscpMessageBlock::Voice {
                asset_uuid: asset_uuid.to_string(),
                duration_ms,
                waveform,
                content_type: content_type.to_string(),
                encryption,
            });
        }
        if kind == Some("image")
            && let (Some(asset_uuid), Some(content_type)) = (
                block.get("assetUuid").and_then(Value::as_str),
                block.get("contentType").and_then(Value::as_str),
            )
        {
            return Some(FscpMessageBlock::Image {
                asset_uuid: asset_uuid.to_string(),
                content_type: content_type.to_string(),
                encryption,
            });
        }
        if kind == Some("video")
            && let (Some(asset_uuid), Some(content_type)) = (
                block.get("assetUuid").and_then(Value::as_str),
                block.get("contentType").and_then(Value::as_str),
            )
        {
            return Some(FscpMessageBlock::Video {
                asset_uuid: asset_uuid.to_string(),
                content_type: content_type.to_string(),
                duration_ms: block.get("durationMs").and_then(Value::as_i64).unwrap_or(0),
                width: block.get("width").and_then(Value::as_i64).unwrap_or(0),
                height: block.get("height").and_then(Value::as_i64).unwrap_or(0),
                encryption,
            });
        }
    }

    kind.filter(|k| !k.is_empty())
        .map(|k| FscpMessageBlock::Unknown {
            original_kind: k.to_string(),
        })
}

/// `normalizeFscpMessagePlaintext`: lenient, forward-compatible plaintext parser.
///
/// # Errors
///
/// [`PlaintextError`] when the object is not a `blocks` plaintext (or a legacy
/// `text` plaintext with a string body).
pub fn normalize_fscp_message_plaintext(
    raw: &Value,
) -> Result<FscpMessagePlaintext, PlaintextError> {
    let obj = raw.as_object().ok_or(PlaintextError)?;

    let client_created_at = obj
        .get("clientCreatedAt")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_default();

    if obj.get("type").and_then(Value::as_str) == Some("text")
        && let Some(body) = obj.get("body").and_then(Value::as_str)
    {
        return Ok(FscpMessagePlaintext {
            kind: "blocks".to_string(),
            version: 1,
            blocks: vec![FscpMessageBlock::Text {
                body: body.to_string(),
            }],
            client_created_at,
            reply_to: normalize_reply_ref(obj.get("replyTo")),
        });
    }

    if obj.get("type").and_then(Value::as_str) != Some("blocks") {
        return Err(PlaintextError);
    }
    let Some(blocks) = obj.get("blocks").and_then(Value::as_array) else {
        return Err(PlaintextError);
    };

    let mut normalized = Vec::new();
    for block in blocks {
        if let Some(b) = block.as_object()
            && let Some(block) = normalize_block(b)
        {
            normalized.push(block);
        }
    }

    Ok(FscpMessagePlaintext {
        kind: "blocks".to_string(),
        version: 1,
        blocks: normalized,
        client_created_at,
        reply_to: normalize_reply_ref(obj.get("replyTo")),
    })
}

/// `formatPhotoPreviewCount`.
#[must_use]
pub fn format_photo_preview_count(count: i64) -> String {
    if count <= 0 {
        String::new()
    } else if count == 1 {
        "Фото".to_string()
    } else {
        format!("{count} фото")
    }
}

/// `messageBlocksToPreview`: the bounded textual preview of a block list.
#[must_use]
pub fn message_blocks_to_preview(blocks: &[FscpMessageBlock]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < blocks.len() {
        match &blocks[i] {
            FscpMessageBlock::Text { body } => {
                let body = body.trim();
                if !body.is_empty() {
                    parts.push(body.to_string());
                }
                i += 1;
            }
            FscpMessageBlock::Image { .. } => {
                let mut count = 0;
                while i < blocks.len() && matches!(blocks[i], FscpMessageBlock::Image { .. }) {
                    count += 1;
                    i += 1;
                }
                parts.push(format_photo_preview_count(count));
            }
            FscpMessageBlock::Video { .. } => {
                parts.push("Видео".to_string());
                i += 1;
            }
            FscpMessageBlock::Voice { .. } => {
                parts.push("Голосовое сообщение".to_string());
                i += 1;
            }
            FscpMessageBlock::Unknown { .. } => {
                parts.push("Сообщение".to_string());
                i += 1;
            }
        }
    }
    parts.join(" · ")
}

/// `plaintextToPreview`.
#[must_use]
pub fn plaintext_to_preview(plain: &FscpMessagePlaintext) -> String {
    message_blocks_to_preview(&plain.blocks)
}

/// `extractTextFromPlaintext`: all text bodies joined by `\n`.
#[must_use]
pub fn extract_text_from_plaintext(plain: &FscpMessagePlaintext) -> String {
    plain
        .blocks
        .iter()
        .filter_map(|b| match b {
            FscpMessageBlock::Text { body } => Some(body.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalizes_unknown_kinds_to_placeholders() {
        let raw = json!({
            "type": "blocks",
            "version": 1,
            "blocks": [
                { "kind": "text", "body": "до" },
                { "kind": "sticker", "stickerId": "flower-42" },
                { "kind": "text", "body": "после" },
            ],
            "clientCreatedAt": "2026-01-01T00:00:00.000Z",
        });
        let plain = normalize_fscp_message_plaintext(&raw).expect("valid plaintext");
        assert_eq!(
            plain.blocks,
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
        assert_eq!(
            message_blocks_to_preview(&plain.blocks),
            "до · Сообщение · после"
        );
    }

    #[test]
    fn keeps_fractional_voice_waveform_levels() {
        let raw = json!({
            "type": "blocks",
            "version": 1,
            "blocks": [{
                "kind": "voice",
                "assetUuid": "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
                "durationMs": 1500,
                "waveform": [0.25, 1, 0.05],
                "contentType": "audio/webm",
                "encryption": {
                    "algorithm": "aes-gcm",
                    "keyBase64Url": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                    "nonceBase64Url": "AAAAAAAAAAAAAAAA",
                },
            }],
            "clientCreatedAt": "2026-01-01T00:00:00.000Z",
        });
        let plain = normalize_fscp_message_plaintext(&raw).expect("valid plaintext");
        match &plain.blocks[0] {
            FscpMessageBlock::Voice { waveform, .. } => {
                assert_eq!(waveform.as_slice(), [0.25, 1.0, 0.05]);
            }
            other => panic!("expected a voice block, got {other:?}"),
        }
    }

    #[test]
    fn normalizes_legacy_text_plaintext() {
        let raw = json!({ "type": "text", "body": "hello", "clientCreatedAt": "2026-01-01T00:00:00.000Z" });
        let plain = normalize_fscp_message_plaintext(&raw).expect("valid");
        assert_eq!(extract_text_from_plaintext(&plain), "hello");
    }

    #[test]
    fn rejects_malformed_plaintext() {
        assert!(normalize_fscp_message_plaintext(&json!(null)).is_err());
        assert!(normalize_fscp_message_plaintext(&json!({ "type": "blocks" })).is_err());
        assert!(normalize_fscp_message_plaintext(&json!({ "type": "other" })).is_err());
    }
}
