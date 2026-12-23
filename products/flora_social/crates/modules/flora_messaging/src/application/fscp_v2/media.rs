//! Media v2 upload framing (`fscp_v2.md` §11; task `FCS2-4a`).
//!
//! The server never decrypts media: `encryption.keyBase64Url`,
//! `encryption.headerBase64Url` and the chunk AEAD are client-side. What the
//! server can see is the declared plaintext `size`, the declared `chunkSize`
//! and the uploaded encrypted stream length. This module enforces exactly
//! those §11 rules:
//!
//! * `version == 2`, `algorithm == "xchacha20-poly1305-stream"`,
//!   `chunkSize == 65536`;
//! * stream length `24 + size + 17 × max(1, ceil(size / 65536))`;
//! * the stream length fits the per-kind cap (`MAX_MESSAGE_IMAGE_BYTES` /
//!   `MAX_VOICE_ASSET_BYTES` / `MAX_MESSAGE_VIDEO_BYTES`).
//!
//! `size == decrypted plaintext length` is a client-side rule: the server has
//! no key and cannot re-derive it. Chunk authentication and the mandatory final
//! tag are likewise client-side and covered by the `fscp_crypto` tests below.

use flora_messaging_contracts::{MediaEncryptionDescriptorV2Dto, MediaKindV2Dto};
use fscp_core::v2::media::{
    FSCP_V2_MEDIA_ALGORITHM, FSCP_V2_MEDIA_CHUNK_SIZE, FSCP_V2_MEDIA_ENCRYPTION_VERSION,
    MediaKindV2, media_max_plaintext_size_v2, media_stream_length_v2,
};

/// v2 media upload request handed to [`crate::application::AssetService`].
#[derive(Debug, Clone)]
pub struct MediaV2Upload<'a> {
    /// §11 media kind.
    pub kind: MediaKindV2Dto,
    /// DM peer (`toUserUuid`).
    pub to_user_uuid: uuid::Uuid,
    /// Server-visible part of the §11 `encryption` block.
    pub descriptor: &'a MediaEncryptionDescriptorV2Dto,
    /// Encrypted `header(24) || chunk…` stream.
    pub bytes: &'a [u8],
    /// Voice/video duration carried as opaque metadata (v1 storage parity).
    pub duration_ms: Option<i32>,
    /// Declared container, normalized like the v1 upload.
    pub content_type: Option<&'a str>,
    /// Multipart part content type (`fileContentType` parity).
    pub file_content_type: Option<&'a str>,
}

/// Which §11 rule the upload violates.
///
/// The HTTP layer maps every variant to the existing per-kind asset-limit
/// error (§11 revision 20: "over-cap or mismatch → … existing asset-limit
/// server error"); the variants exist so tests pin the exact rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaV2Reject {
    /// `version`/`algorithm`/`chunkSize`/`size` is not the §11 value
    /// (`malformed_plaintext`).
    Malformed,
    /// Uploaded bytes are not `24 + size + 17 × max(1, ceil(size / 65536))`.
    StreamLengthMismatch,
    /// Encrypted stream length exceeds the per-kind cap.
    OverCap,
}

/// Validated §11 framing of one uploaded stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaV2Validated {
    /// Declared plaintext size (bytes).
    pub size: usize,
    /// Stream length implied by `size`.
    pub stream_length: usize,
    /// Encrypted-stream cap of the kind.
    pub cap: usize,
}

/// `MediaKindV2Dto` → `fscp_core` kind (one §11 vocabulary, two layers).
#[must_use]
pub const fn media_kind_v2(kind: MediaKindV2Dto) -> MediaKindV2 {
    match kind {
        MediaKindV2Dto::Image => MediaKindV2::Image,
        MediaKindV2Dto::Voice => MediaKindV2::Voice,
        MediaKindV2Dto::Video => MediaKindV2::Video,
    }
}

/// Per-kind encrypted-stream cap used by the upload check (§11).
#[must_use]
pub fn media_cap_v2(kind: MediaKindV2Dto) -> usize {
    media_kind_v2(kind).cap()
}

/// Enforce the server-visible §11 rules on an uploaded stream.
///
/// # Errors
///
/// [`MediaV2Reject`] — see the variants. Negative declarations (`size < 0`)
/// and non-integer-looking values surface as [`MediaV2Reject::Malformed`].
pub fn validate_media_stream_v2(
    kind: MediaKindV2Dto,
    descriptor: &MediaEncryptionDescriptorV2Dto,
    stream: &[u8],
) -> Result<MediaV2Validated, MediaV2Reject> {
    let version = u64::try_from(descriptor.version).map_err(|_| MediaV2Reject::Malformed)?;
    if version != FSCP_V2_MEDIA_ENCRYPTION_VERSION {
        return Err(MediaV2Reject::Malformed);
    }
    if descriptor.algorithm != FSCP_V2_MEDIA_ALGORITHM {
        return Err(MediaV2Reject::Malformed);
    }
    let chunk_size = u64::try_from(descriptor.chunk_size).map_err(|_| MediaV2Reject::Malformed)?;
    if chunk_size != u64::try_from(FSCP_V2_MEDIA_CHUNK_SIZE).unwrap_or(u64::MAX) {
        return Err(MediaV2Reject::Malformed);
    }
    let size = usize::try_from(descriptor.size).map_err(|_| MediaV2Reject::Malformed)?;
    let stream_length = media_stream_length_v2(size).map_err(|_| MediaV2Reject::Malformed)?;
    let cap = media_cap_v2(kind);
    if stream_length > cap {
        return Err(MediaV2Reject::OverCap);
    }
    if stream.len() != stream_length {
        return Err(MediaV2Reject::StreamLengthMismatch);
    }
    // Same cap, expressed on the declared plaintext: `media_stream_length_v2` is
    // strictly monotonic, so the binary-search ceiling is exact.
    let max_size = media_max_plaintext_size_v2(cap).map_err(|_| MediaV2Reject::Malformed)?;
    if size > max_size {
        return Err(MediaV2Reject::OverCap);
    }
    Ok(MediaV2Validated {
        size,
        stream_length,
        cap,
    })
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use serde_json::Value;

    use super::*;
    use flora_messaging_contracts::{
        FSCP_V2_MAX_MEDIA_IMAGE_BYTES, FSCP_V2_MAX_MEDIA_VIDEO_BYTES, FSCP_V2_MAX_MEDIA_VOICE_BYTES,
    };

    const MEDIA_GOLDEN: &str =
        include_str!("../../../../../../../../tools/fscp_harness/goldens/media_v2.json");

    fn golden() -> Value {
        serde_json::from_str(MEDIA_GOLDEN).expect("media golden")
    }

    fn number(value: &Value, field: &str) -> usize {
        usize::try_from(value[field].as_u64().expect(field)).expect("usize")
    }

    fn descriptor(block: &Value) -> MediaEncryptionDescriptorV2Dto {
        MediaEncryptionDescriptorV2Dto {
            version: i64::try_from(block["version"].as_u64().expect("version")).expect("i64"),
            algorithm: block["algorithm"].as_str().expect("algorithm").to_string(),
            chunk_size: i64::try_from(block["chunkSize"].as_u64().expect("chunkSize"))
                .expect("i64"),
            size: i64::try_from(block["size"].as_u64().expect("size")).expect("i64"),
        }
    }

    fn zeros(length: usize) -> Vec<u8> {
        vec![0; length]
    }

    /// Validator accepts a precisely framed stream of `size` zero bytes.
    fn accepts(kind: MediaKindV2Dto, size: usize) -> Result<MediaV2Validated, MediaV2Reject> {
        let mut block = descriptor(&golden()["encryptionBlock"]["block"]);
        block.size = i64::try_from(size).expect("i64");
        let stream = zeros(media_stream_length_v2(size).expect("stream length"));
        validate_media_stream_v2(kind, &block, &stream)
    }

    #[test]
    fn formula_and_kind_caps_match_the_harness() {
        let golden = golden();
        for case in golden["sizes"].as_array().expect("sizes") {
            let size = number(case, "size");
            assert_eq!(
                media_stream_length_v2(size).expect("length"),
                number(case, "streamLength"),
                "size {size}"
            );
        }
        for (kind, golden_key, contract_cap) in [
            (
                MediaKindV2Dto::Image,
                "image",
                FSCP_V2_MAX_MEDIA_IMAGE_BYTES,
            ),
            (
                MediaKindV2Dto::Voice,
                "voice",
                FSCP_V2_MAX_MEDIA_VOICE_BYTES,
            ),
            (
                MediaKindV2Dto::Video,
                "video",
                FSCP_V2_MAX_MEDIA_VIDEO_BYTES,
            ),
        ] {
            let limits = &golden["kindLimits"][golden_key];
            let cap = number(limits, "cap");
            let max_size = number(limits, "maxSize");
            assert_eq!(media_cap_v2(kind), cap);
            assert_eq!(cap, contract_cap);
            assert_eq!(
                media_max_plaintext_size_v2(cap).expect("max size"),
                max_size
            );
            assert_eq!(
                accepts(kind, max_size).map(|validated| validated.size),
                Ok(max_size),
                "{golden_key}: cap boundary is inclusive"
            );
            assert_eq!(
                accepts(kind, max_size + 1),
                Err(MediaV2Reject::OverCap),
                "{golden_key}: one byte above maxSize is over the cap"
            );
        }
    }

    #[test]
    fn encryption_block_round_trips_and_golden_negatives_reject() {
        let golden = golden();
        let block = &golden["encryptionBlock"];
        let published = descriptor(&block["block"]);
        let size = usize::try_from(published.size).expect("size");
        let stream = zeros(media_stream_length_v2(size).expect("stream length"));
        let validated =
            validate_media_stream_v2(MediaKindV2Dto::Image, &published, &stream).expect("valid");
        assert_eq!(validated.size, size);
        assert_eq!(validated.stream_length, stream.len());

        for case in golden["negativeBlocks"].as_array().expect("negatives") {
            let label = case["label"].as_str().unwrap_or("");
            let kind = match label {
                label if label.starts_with("voice") => MediaKindV2Dto::Voice,
                label if label.starts_with("video") => MediaKindV2Dto::Video,
                _ => MediaKindV2Dto::Image,
            };
            let candidate = descriptor(&case["block"]);
            let size = usize::try_from(candidate.size.max(0)).expect("size");
            let stream = zeros(media_stream_length_v2(size).expect("stream length"));
            assert!(
                validate_media_stream_v2(kind, &candidate, &stream).is_err(),
                "negative {label:?} must reject"
            );
        }

        for case in golden["streamLengthNegatives"]
            .as_array()
            .expect("stream negatives")
        {
            let kind = match case["kind"].as_str().expect("kind") {
                "voice" => MediaKindV2Dto::Voice,
                "video" => MediaKindV2Dto::Video,
                _ => MediaKindV2Dto::Image,
            };
            let mut block = descriptor(&golden["encryptionBlock"]["block"]);
            block.size = i64::try_from(number(case, "size")).expect("i64");
            let stream = zeros(number(case, "streamLength"));
            assert_eq!(
                validate_media_stream_v2(kind, &block, &stream),
                Err(MediaV2Reject::StreamLengthMismatch),
                "{}",
                case["label"].as_str().unwrap_or("")
            );
        }
    }

    #[test]
    fn chunk_size_other_than_65536_is_malformed() {
        let golden = golden();
        let mut descriptor = descriptor(&golden["encryptionBlock"]["block"]);
        descriptor.size = 0;
        let stream = zeros(media_stream_length_v2(0).expect("empty stream"));
        for chunk_size in [0, 65_535, 65_537, -1] {
            descriptor.chunk_size = chunk_size;
            assert_eq!(
                validate_media_stream_v2(MediaKindV2Dto::Image, &descriptor, &stream),
                Err(MediaV2Reject::Malformed),
                "chunkSize {chunk_size}"
            );
        }
        descriptor.chunk_size = i64::from(FSCP_V2_MEDIA_CHUNK_SIZE as i32);
        descriptor.version = 1;
        assert_eq!(
            validate_media_stream_v2(MediaKindV2Dto::Image, &descriptor, &stream),
            Err(MediaV2Reject::Malformed),
            "version 1 is v1 wire"
        );
        descriptor.version = 2;
        descriptor.algorithm = "aes-256-gcm".into();
        assert_eq!(
            validate_media_stream_v2(MediaKindV2Dto::Image, &descriptor, &stream),
            Err(MediaV2Reject::Malformed),
            "v1 AES-GCM descriptor is not read"
        );
        descriptor.algorithm = FSCP_V2_MEDIA_ALGORITHM.into();
        descriptor.size = -1;
        assert_eq!(
            validate_media_stream_v2(MediaKindV2Dto::Image, &descriptor, &stream),
            Err(MediaV2Reject::Malformed),
            "negative size"
        );
    }

    #[test]
    fn golden_chunk_auth_accepts_libsodium_bytes_and_rejects_tampering() {
        let golden = golden();
        let key: [u8; 32] = URL_SAFE_NO_PAD
            .decode(golden["keyBytesBase64Url"].as_str().expect("key"))
            .expect("key")
            .try_into()
            .expect("32-byte key");
        let stream = URL_SAFE_NO_PAD
            .decode(golden["tiny"]["streamBase64Url"].as_str().expect("stream"))
            .expect("stream");
        let plaintext = URL_SAFE_NO_PAD
            .decode(
                golden["tiny"]["plaintextBase64Url"]
                    .as_str()
                    .expect("plaintext"),
            )
            .expect("plaintext");
        assert_eq!(
            fscp_crypto::v2::media::decrypt_media_stream_v2(&key, &stream, plaintext.len()),
            Ok(plaintext.clone())
        );

        let mut tampered = stream.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        assert!(
            fscp_crypto::v2::media::decrypt_media_stream_v2(&key, &tampered, plaintext.len())
                .is_err(),
            "chunk auth must reject a flipped ciphertext byte"
        );
        assert!(
            fscp_crypto::v2::media::decrypt_media_stream_v2(
                &key,
                &stream[..stream.len() - 1],
                plaintext.len()
            )
            .is_err(),
            "a truncated stream must not authenticate"
        );
    }
}
