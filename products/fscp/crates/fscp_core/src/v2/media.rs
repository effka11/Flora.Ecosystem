//! FCS-2 media v2 framing (`fscp_v2.md` §11).
//!
//! Pure arithmetic and structural validation of the media `encryption` block:
//! `chunkSize == 65536`, the wire length
//! `24 + size + 17 * max(1, ceil(size / 65536))`, the per-kind caps applied to
//! the **encrypted stream length** and `size` consistency. The chunk AEAD
//! itself lives in `fscp_crypto::v2::media`.

use serde_json::{Map, Value};

use super::ids::decode_base64url_strict_v2;

/// Media chunk size; any other value is `malformed_plaintext` (§11).
pub const FSCP_V2_MEDIA_CHUNK_SIZE: usize = 65_536;
/// Secretstream header length (§11).
pub const FSCP_V2_MEDIA_HEADER_BYTES: usize = 24;
/// Per-chunk overhead: Poly1305 tag + secretstream service byte (§11).
pub const FSCP_V2_MEDIA_CHUNK_OVERHEAD: usize = 17;
/// Media file key length (§2).
pub const FSCP_V2_MEDIA_KEY_BYTES: usize = 32;
/// The only v2 media algorithm id (§11).
pub const FSCP_V2_MEDIA_ALGORITHM: &str = "xchacha20-poly1305-stream";
/// The only v2 media encryption block version (§11).
pub const FSCP_V2_MEDIA_ENCRYPTION_VERSION: u64 = 2;
/// Image encrypted-stream cap: `MAX_MESSAGE_IMAGE_BYTES` (§11, revision 20).
pub const FSCP_V2_MEDIA_MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
/// Voice encrypted-stream cap: `MAX_VOICE_ASSET_BYTES` (§11, revision 20).
pub const FSCP_V2_MEDIA_MAX_VOICE_BYTES: usize = 14 * 1024 * 1024;
/// Video encrypted-stream cap: `MAX_MESSAGE_VIDEO_BYTES` (§11, revision 20).
pub const FSCP_V2_MEDIA_MAX_VIDEO_BYTES: usize = 36 * 1024 * 1024;

const MEDIA_BLOCK_KEYS: &[&str] = &[
    "algorithm",
    "chunkSize",
    "headerBase64Url",
    "keyBase64Url",
    "size",
    "version",
];

/// Media kinds that carry an `encryption` block (§11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKindV2 {
    /// `image`.
    Image,
    /// `voice`.
    Voice,
    /// `video`.
    Video,
}

impl MediaKindV2 {
    /// Parse the §11 media `kind`.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "image" => Some(Self::Image),
            "voice" => Some(Self::Voice),
            "video" => Some(Self::Video),
            _ => None,
        }
    }

    /// Encrypted-stream cap for this kind (§11).
    #[must_use]
    pub fn cap(self) -> usize {
        match self {
            Self::Image => FSCP_V2_MEDIA_MAX_IMAGE_BYTES,
            Self::Voice => FSCP_V2_MEDIA_MAX_VOICE_BYTES,
            Self::Video => FSCP_V2_MEDIA_MAX_VIDEO_BYTES,
        }
    }

    /// Wire `kind` string.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Voice => "voice",
            Self::Video => "video",
        }
    }
}

/// Failure of the §11 media rules (`malformed_plaintext`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct MediaErrorV2 {
    detail: &'static str,
}

impl MediaErrorV2 {
    /// Stable spec-facing code (§11: `malformed_plaintext`).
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

impl core::fmt::Display for MediaErrorV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "malformed_plaintext: media {}", self.detail)
    }
}

impl std::error::Error for MediaErrorV2 {}

/// `max(1, ceil(size / 65536))`: empty media is one final chunk (§11).
#[must_use]
pub fn media_chunk_count_v2(size: usize) -> usize {
    size.div_ceil(FSCP_V2_MEDIA_CHUNK_SIZE).max(1)
}

/// Plaintext length of every chunk: 64 KiB chunks, short final chunk (§11).
#[must_use]
pub fn media_chunk_lengths_v2(size: usize) -> Vec<usize> {
    let mut lengths = Vec::with_capacity(media_chunk_count_v2(size));
    let mut remaining = size;
    if remaining == 0 {
        return vec![0];
    }
    while remaining > 0 {
        let take = remaining.min(FSCP_V2_MEDIA_CHUNK_SIZE);
        lengths.push(take);
        remaining -= take;
    }
    lengths
}

/// `24 + size + 17 * max(1, ceil(size / 65536))` (§11).
///
/// # Errors
///
/// [`MediaErrorV2`] when the length overflows `usize`.
pub fn media_stream_length_v2(size: usize) -> Result<usize, MediaErrorV2> {
    media_chunk_count_v2(size)
        .checked_mul(FSCP_V2_MEDIA_CHUNK_OVERHEAD)
        .and_then(|overhead| size.checked_add(overhead))
        .and_then(|total| total.checked_add(FSCP_V2_MEDIA_HEADER_BYTES))
        .ok_or(MediaErrorV2 {
            detail: "stream length overflow",
        })
}

/// Largest plaintext whose encrypted stream length fits `cap` (§11).
///
/// # Errors
///
/// [`MediaErrorV2`] when `cap` cannot hold even the empty stream.
pub fn media_max_plaintext_size_v2(cap: usize) -> Result<usize, MediaErrorV2> {
    if media_stream_length_v2(0)? > cap {
        return Err(MediaErrorV2 {
            detail: "cap below the empty stream length",
        });
    }
    let mut low = 0;
    let mut high = cap;
    while low < high {
        let middle = low + (high - low).div_ceil(2);
        match media_stream_length_v2(middle) {
            Ok(length) if length <= cap => low = middle,
            Ok(_) | Err(_) => high = middle - 1,
        }
    }
    Ok(low)
}

fn field<'a>(
    object: &'a Map<String, Value>,
    name: &'static str,
) -> Result<&'a Value, MediaErrorV2> {
    object.get(name).ok_or(MediaErrorV2 { detail: name })
}

fn require_base64_len(
    object: &Map<String, Value>,
    name: &'static str,
    expected: usize,
) -> Result<(), MediaErrorV2> {
    let raw = field(object, name)?
        .as_str()
        .ok_or(MediaErrorV2 { detail: name })?;
    let decoded = decode_base64url_strict_v2(raw).map_err(|_| MediaErrorV2 { detail: name })?;
    if decoded.len() != expected {
        return Err(MediaErrorV2 { detail: name });
    }
    Ok(())
}

/// Validate a §11 `encryption` block and return its plaintext `size`.
///
/// # Errors
///
/// [`MediaErrorV2`] for unknown fields, `chunkSize != 65536`, wrong
/// key/header lengths, a non-integer or negative `size`, or an encrypted
/// stream over the per-kind cap.
pub fn validate_media_encryption_block_v2(
    block: &Value,
    kind: MediaKindV2,
) -> Result<usize, MediaErrorV2> {
    let object = block.as_object().ok_or(MediaErrorV2 {
        detail: "encryption must be an object",
    })?;
    if object.len() != MEDIA_BLOCK_KEYS.len()
        || object
            .keys()
            .any(|key| !MEDIA_BLOCK_KEYS.contains(&key.as_str()))
    {
        return Err(MediaErrorV2 {
            detail: "encryption fields",
        });
    }
    if field(object, "version")?.as_u64() != Some(FSCP_V2_MEDIA_ENCRYPTION_VERSION) {
        return Err(MediaErrorV2 {
            detail: "encryption.version",
        });
    }
    if field(object, "algorithm")?.as_str() != Some(FSCP_V2_MEDIA_ALGORITHM) {
        return Err(MediaErrorV2 {
            detail: "encryption.algorithm",
        });
    }
    if field(object, "chunkSize")?.as_u64() != Some(FSCP_V2_MEDIA_CHUNK_SIZE as u64) {
        return Err(MediaErrorV2 {
            detail: "encryption.chunkSize",
        });
    }
    require_base64_len(object, "keyBase64Url", FSCP_V2_MEDIA_KEY_BYTES)?;
    require_base64_len(object, "headerBase64Url", FSCP_V2_MEDIA_HEADER_BYTES)?;
    let size = field(object, "size")?
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
        .ok_or(MediaErrorV2 {
            detail: "encryption.size",
        })?;
    if media_stream_length_v2(size)? > kind.cap() {
        return Err(MediaErrorV2 {
            detail: "encrypted stream exceeds the per-kind cap",
        });
    }
    Ok(size)
}
