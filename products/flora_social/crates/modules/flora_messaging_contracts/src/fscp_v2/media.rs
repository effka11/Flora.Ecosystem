//! Media v2 upload descriptor and response (`fscp_v2.md` §11; task `FCS2-4a`).
//!
//! The §11 `encryption` block lives in the message plaintext, which the server
//! never decrypts. The upload carries only the server-visible part of that
//! block — `version`, `algorithm`, `chunkSize` and the declared plaintext
//! `size`; `keyBase64Url` and `headerBase64Url` stay client-side.
//!
//! Framing validation (`24 + size + 17 × max(1, ceil(size / 65536))`) and the
//! per-kind caps are owned by `flora-messaging` (`fscp_core::v2::media`) — the
//! contracts crate only describes the wire form.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// §11 media `kind` accepted by the v2 upload path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaKindV2Dto {
    /// `image` — cap `FSCP_V2_MAX_MEDIA_IMAGE_BYTES`.
    Image,
    /// `voice` — cap `FSCP_V2_MAX_MEDIA_VOICE_BYTES`.
    Voice,
    /// `video` — cap `FSCP_V2_MAX_MEDIA_VIDEO_BYTES`.
    Video,
}

impl MediaKindV2Dto {
    /// Exact §11 `kind` string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Voice => "voice",
            Self::Video => "video",
        }
    }
}

/// Server-visible part of the §11 `encryption` block.
///
/// Sent as the `encryption` multipart field of a v2 media upload. Unknown
/// fields are rejected so a client cannot smuggle a descriptor the server does
/// not understand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaEncryptionDescriptorV2Dto {
    /// `encryption.version`; must be `2` (§11).
    pub version: i64,
    /// `encryption.algorithm`; must be `xchacha20-poly1305-stream` (§11).
    pub algorithm: String,
    /// `encryption.chunkSize`; must be exactly `65536` (§11).
    pub chunk_size: i64,
    /// `encryption.size` — declared plaintext length in bytes (§11).
    pub size: i64,
}

/// Response of the v2 media upload.
///
/// The asset is stored opaque; `size`/`streamLength` echo the validated §11
/// framing so the client can bind `assetUuid`/`size` in the message plaintext.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadMediaAssetV2ResultDto {
    /// Stored asset UUID (bound as `assetUuid` in the §11 plaintext block).
    pub media_asset_uuid: Uuid,
    /// Uploaded media kind.
    pub kind: MediaKindV2Dto,
    /// Declared plaintext size that the stream length was validated against.
    pub size: u64,
    /// Encrypted stream length (`24 + size + 17 × max(1, ceil(size / 65536))`).
    pub stream_length: u64,
}
