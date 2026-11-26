#![forbid(unsafe_code)]
//! Encrypted message media for the `chat` route group (`P6-2n`, `P6-2o`).
//!
//! The chat sends the same media blocks the TypeScript client sends
//! (`products/fscp/ts/src/envelope.ts`): an opaque, AES-256-GCM encrypted asset
//! plus the per-message key material inside the FSCP plaintext. The server only
//! stores ciphertext and never sees the asset key (`documents/security/fscp.md`).
//!
//! This module owns the host-testable half — the AES-GCM envelope, the
//! base64url key material, waveform quantisation, duration formatting and photo
//! re-encoding math. The browser recorder, decoder and `<audio>`/`<img>`
//! playback live in [`crate::web_chat`]; nothing here touches the DOM.
//!
//! # Boundaries
//!
//! The asset AEAD is **not** the FSCP wire AEAD: the message envelope stays the
//! frozen v1 envelope built by `fscp-client`, and the media bytes travel in a
//! separate opaque asset (`origin_bridge.md` §2, `/api/messaging/*-assets`).
//! Keys and nonces are drawn from the injected [`SecureRandom`], so no ambient
//! RNG (and no `getrandom`) enters the wasm graph.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use flora_client_web::fscp_profile::{SecureRandom, base64url};
use zeroize::Zeroizing;

/// Upload ceiling of `flora-messaging` (`MAX_VOICE_ASSET_BYTES`).
pub const MAX_VOICE_ASSET_BYTES: usize = 14 * 1024 * 1024;

/// Longest voice message `flora-messaging` accepts (`MAX_VOICE_ASSET_DURATION_MS`).
pub const MAX_VOICE_DURATION_MS: u64 = 30 * 60 * 1000;

/// Upload ceiling of `flora-messaging` (`MAX_MESSAGE_IMAGE_BYTES`).
pub const MAX_IMAGE_ASSET_BYTES: usize = 5 * 1024 * 1024;

/// Largest photo file the picker hands to the decoder; bigger files are
/// refused before they are read into wasm memory.
pub const MAX_IMAGE_INPUT_BYTES: f64 = 24.0 * 1024.0 * 1024.0;

/// Longest photo edge kept before re-encoding; a bigger photo is scaled down,
/// so one upload stays well below the server limit.
pub const IMAGE_MAX_EDGE: u32 = 2048;

/// JPEG quality of the re-encoded photo (the browser encoder default is 0.92).
pub const IMAGE_JPEG_QUALITY: f64 = 0.85;

/// Container the shell re-encodes every picked photo into: the canvas pass
/// normalises orientation and strips metadata, so the plaintext type is ours.
pub const PHOTO_MIME: &str = "image/jpeg";

/// Photo formats the picker accepts and the shell can re-encode. SVG is refused
/// on purpose: it is not a raster photo and canvas rasterisation would change
/// its meaning.
pub const PHOTO_INPUT_MIMES: [&str; 3] = ["image/jpeg", "image/png", "image/webp"];

/// Photo formats a bubble can hand to `<img>`. FRC-I is deliberately absent:
/// the web shell cannot decode the native codec (native parity — `P7-4`).
pub const PHOTO_RENDER_MIMES: [&str; 4] = ["image/jpeg", "image/png", "image/webp", "image/gif"];

/// Photos one collage message stages and sends.
///
/// The frozen v1 plaintext already carries any number of image blocks; the cap
/// is a composer limit so one staged grid stays readable and the upload burst
/// stays bounded (`P6-2q`, W7b2b collages).
pub const MAX_COLLAGE_PHOTOS: usize = 4;

/// How many of `picked` files fit into the staged collage after `staged`
/// photos are already waiting.
#[must_use]
pub fn collage_slots(staged: usize, picked: usize) -> usize {
    picked.min(MAX_COLLAGE_PHOTOS.saturating_sub(staged))
}

/// Upload ceiling of `flora-messaging` (`MAX_MESSAGE_VIDEO_BYTES`).
pub const MAX_VIDEO_ASSET_BYTES: usize = 36 * 1024 * 1024;

/// Largest source video the picker hands to the preparer.
pub const MAX_VIDEO_INPUT_BYTES: f64 = 100.0 * 1024.0 * 1024.0;

/// Largest prepared video sent without transcoding (TS parity: 25 MiB leaves
/// room for the AES-GCM tag below the server ceiling).
pub const MAX_VIDEO_SEND_BYTES: u64 = 25 * 1024 * 1024;

/// Longest video message the composer accepts (TS parity: 5 minutes).
pub const MAX_VIDEO_DURATION_MS: u64 = 5 * 60 * 1000;

/// Longest edge of a transcoded clip (TS parity).
pub const VIDEO_MAX_EDGE: u32 = 1280;

/// Video bitrate of the client transcode (TS parity).
pub const VIDEO_BITS_PER_SECOND: u32 = 1_500_000;

/// Audio bitrate of the client transcode (TS parity).
pub const VIDEO_AUDIO_BITS_PER_SECOND: u32 = 96_000;

/// Video formats the picker accepts and the shell can re-encode.
pub const VIDEO_INPUT_MIMES: [&str; 3] = ["video/mp4", "video/quicktime", "video/webm"];

/// Video formats a bubble can hand to `<video>`. FRC-V is deliberately absent:
/// the web shell cannot decode the native codec (native parity — `P7-4`).
pub const VIDEO_RENDER_MIMES: [&str; 4] =
    ["video/webm", "video/mp4", "video/quicktime", "video/ogg"];

/// Recorder containers tried in quality order for the client transcode.
pub const VIDEO_RECORDER_MIMES: [&str; 6] = [
    "video/webm;codecs=av01,opus",
    "video/webm;codecs=av01",
    "video/webm;codecs=vp9,opus",
    "video/webm;codecs=vp9",
    "video/webm;codecs=vp8,opus",
    "video/webm",
];

/// Conservative container of a video bubble.
pub const VIDEO_MIME: &str = "video/webm";

/// Bars the recorder extracts per voice message (TS parity: 84).
pub const WAVEFORM_BARS: usize = 84;

/// Bars a voice bubble renders (TS parity: 48).
pub const VOICE_BUBBLE_BARS: usize = 48;

/// Discrete bar classes; the CSS maps `[data-level="0..=11"]` to a height.
pub const WAVEFORM_LEVEL_CLASSES: u8 = 11;

/// Display floor of one live-meter bar (TS parity `VOICE_WAVE_MIN_LEVEL`).
pub const VOICE_WAVE_MIN_LEVEL: f64 = 0.12;

/// Live-meter sampling interval in milliseconds (TS parity
/// `VOICE_LIVE_METER_INTERVAL_MS`).
pub const VOICE_LIVE_METER_INTERVAL_MS: u32 = 60;

/// Analyser gain of the live meter only; the decoded-waveform path does not use
/// it (TS parity `VOICE_LIVE_METER_GAIN`).
pub const VOICE_LIVE_METER_GAIN: f64 = 2.4;

/// Bars of the composer's live meter.
///
/// The TS composer draws an 84-bar strip; the shell recorder panel is narrower,
/// so it shows the same scrolling window at the bubble width (48).
pub const VOICE_LIVE_METER_BARS: usize = VOICE_BUBBLE_BARS;

/// Peak the live window is lifted to when the take is quieter than the decoded
/// waveform (TS parity `VOICE_EXTRACT_DISPLAY_PEAK_TARGET`).
const VOICE_EXTRACT_DISPLAY_PEAK_TARGET: f64 = 0.78;

/// AES-256 key length of the asset envelope.
pub const ASSET_KEY_BYTES: usize = 32;

/// AES-GCM nonce length of the asset envelope.
pub const ASSET_NONCE_BYTES: usize = 12;

/// Why one asset could not be encrypted, decrypted or parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AssetCryptoError {
    /// The platform entropy source failed.
    #[error("asset key randomness is unavailable")]
    Random,
    /// The message carries a key that is not 32 base64url bytes.
    #[error("asset key is malformed")]
    Key,
    /// The message carries a nonce that is not 12 base64url bytes.
    #[error("asset nonce is malformed")]
    Nonce,
    /// AES-GCM rejected the bytes (wrong key, truncated ciphertext, tampering).
    #[error("asset ciphertext is not authentic")]
    Cipher,
}

/// One AES-256-GCM asset key exactly as the FSCP voice block carries it.
pub struct AssetKey {
    key: Zeroizing<[u8; ASSET_KEY_BYTES]>,
    nonce: [u8; ASSET_NONCE_BYTES],
}

impl AssetKey {
    /// Draws a fresh key and nonce from the platform CSPRNG.
    ///
    /// # Errors
    ///
    /// [`AssetCryptoError::Random`] when the entropy source fails.
    pub fn random<R>(rng: &mut R) -> Result<Self, AssetCryptoError>
    where
        R: SecureRandom + ?Sized,
    {
        let mut key = Zeroizing::new([0_u8; ASSET_KEY_BYTES]);
        let mut nonce = [0_u8; ASSET_NONCE_BYTES];
        rng.fill_bytes(key.as_mut())
            .map_err(|_| AssetCryptoError::Random)?;
        rng.fill_bytes(&mut nonce)
            .map_err(|_| AssetCryptoError::Random)?;
        Ok(Self { key, nonce })
    }

    /// Rebuilds the key from the base64url strings of a voice block.
    ///
    /// # Errors
    ///
    /// [`AssetCryptoError::Key`] / [`AssetCryptoError::Nonce`] when the values
    /// are not canonical unpadded base64url of the expected length.
    pub fn from_base64(key: &str, nonce: &str) -> Result<Self, AssetCryptoError> {
        let key_bytes = base64url::decode(key).map_err(|_| AssetCryptoError::Key)?;
        let key: [u8; ASSET_KEY_BYTES] = key_bytes.try_into().map_err(|_| AssetCryptoError::Key)?;
        let nonce_bytes = base64url::decode(nonce).map_err(|_| AssetCryptoError::Nonce)?;
        let nonce: [u8; ASSET_NONCE_BYTES] = nonce_bytes
            .try_into()
            .map_err(|_| AssetCryptoError::Nonce)?;
        Ok(Self {
            key: Zeroizing::new(key),
            nonce,
        })
    }

    /// Key as canonical unpadded base64url, for the FSCP voice block.
    #[must_use]
    pub fn key_base64_url(&self) -> String {
        base64url::encode(self.key.as_ref())
    }

    /// Nonce as canonical unpadded base64url, for the FSCP voice block.
    #[must_use]
    pub fn nonce_base64_url(&self) -> String {
        base64url::encode(&self.nonce)
    }

    /// Encrypts one asset; the returned bytes include the GCM tag.
    ///
    /// # Errors
    ///
    /// [`AssetCryptoError::Cipher`] when the AEAD rejects the input.
    pub fn encrypt(&self, plaintext: &[u8]) -> Result<Vec<u8>, AssetCryptoError> {
        let cipher =
            Aes256Gcm::new_from_slice(self.key.as_ref()).map_err(|_| AssetCryptoError::Cipher)?;
        cipher
            .encrypt(Nonce::from_slice(&self.nonce), plaintext)
            .map_err(|_| AssetCryptoError::Cipher)
    }

    /// Decrypts one asset; the input must carry the GCM tag.
    ///
    /// # Errors
    ///
    /// [`AssetCryptoError::Cipher`] for a wrong key, a truncated ciphertext or a
    /// tampered asset. The plaintext is never returned on failure.
    pub fn decrypt(&self, ciphertext: &[u8]) -> Result<Vec<u8>, AssetCryptoError> {
        let cipher =
            Aes256Gcm::new_from_slice(self.key.as_ref()).map_err(|_| AssetCryptoError::Cipher)?;
        cipher
            .decrypt(Nonce::from_slice(&self.nonce), ciphertext)
            .map_err(|_| AssetCryptoError::Cipher)
    }
}

/// Quantises one `0.0..=1.0` level into a CSS bar class.
#[must_use]
pub fn quantize_level(value: f64) -> u8 {
    if !value.is_finite() {
        return 0;
    }
    let clamped = value.clamp(0.0, 1.0);
    (clamped * f64::from(WAVEFORM_LEVEL_CLASSES)).round() as u8
}

/// Quantises the wire waveform (float levels, TS parity) into bar classes.
#[must_use]
pub fn quantize_waveform(values: &[f64]) -> Vec<u8> {
    values.iter().copied().map(quantize_level).collect()
}

/// Clamps one analyser peak into the meter's display range (TS
/// `waveLevelFromPeakAbs`).
#[must_use]
pub fn wave_level_from_peak(peak_abs: f64) -> f64 {
    if peak_abs.is_finite() {
        peak_abs.clamp(VOICE_WAVE_MIN_LEVEL, 1.0)
    } else {
        VOICE_WAVE_MIN_LEVEL
    }
}

/// Peak of one float time-domain analyser window (TS `measurePeakFromFloatTimeDomain`).
#[must_use]
pub fn peak_from_float(samples: &[f32]) -> f64 {
    samples.iter().fold(0.0_f64, |peak, sample| {
        let value = f64::from(*sample);
        if value.is_finite() {
            peak.max(value.abs())
        } else {
            peak
        }
    })
}

/// Peak of one byte time-domain analyser window centred at 128 (TS
/// `measurePeakFromTimeDomainBytes`).
#[must_use]
pub fn peak_from_bytes(samples: &[u8]) -> f64 {
    samples.iter().fold(0.0_f64, |peak, sample| {
        peak.max((f64::from(*sample) - 128.0).abs() / 128.0)
    })
}

/// Pads the newest `total` levels with the display floor and lifts the visible
/// shape to the decoded-waveform peak target when the take is quiet (TS
/// `buildScrollingInlineWaveform` + `boostLiveWaveformForDisplay`).
#[must_use]
pub fn scrolling_levels(source: &[f64], total: usize) -> Vec<f64> {
    if total == 0 {
        return Vec::new();
    }
    let start = source.len().saturating_sub(total);
    let visible = &source[start..];
    let mut padded = vec![VOICE_WAVE_MIN_LEVEL; total - visible.len()];
    padded.extend(visible.iter().copied().map(wave_level_from_peak));
    boost_live_levels(&padded)
}

fn boost_live_levels(levels: &[f64]) -> Vec<f64> {
    let max = levels.iter().copied().fold(0.0_f64, f64::max);
    if max <= VOICE_WAVE_MIN_LEVEL + 0.02 {
        return levels.to_vec();
    }
    let headroom = VOICE_EXTRACT_DISPLAY_PEAK_TARGET - VOICE_WAVE_MIN_LEVEL;
    let source_headroom = max - VOICE_WAVE_MIN_LEVEL;
    let scale = headroom / source_headroom;
    levels
        .iter()
        .map(|level| {
            if *level <= VOICE_WAVE_MIN_LEVEL + 0.01 {
                VOICE_WAVE_MIN_LEVEL
            } else {
                wave_level_from_peak(VOICE_WAVE_MIN_LEVEL + (*level - VOICE_WAVE_MIN_LEVEL) * scale)
            }
        })
        .collect()
}

/// Resamples a waveform to `size` bars, taking the loudest level per bucket.
///
/// An empty waveform stays empty (the bubble then renders no bars); a waveform
/// shorter than `size` is stretched, not repeated, so the shape is preserved.
#[must_use]
pub fn bucket_waveform(levels: &[u8], size: usize) -> Vec<u8> {
    if levels.is_empty() || size == 0 {
        return Vec::new();
    }
    (0..size)
        .map(|index| {
            let start = index * levels.len() / size;
            let end = (((index + 1) * levels.len() / size).max(start + 1)).min(levels.len());
            levels[start..end].iter().copied().max().unwrap_or(0)
        })
        .collect()
}

/// `m:ss` label of a voice duration; any positive duration shows at least `0:01`.
#[must_use]
pub fn format_duration(duration_ms: u64) -> String {
    let seconds = if duration_ms == 0 {
        0
    } else {
        duration_ms.div_ceil(1000)
    };
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Playback MIME: the FSCP content type, or a conservative browser default.
///
/// The asset bytes are opaque to the server and the payload names the container
/// the recorder produced; the declared type is the only classification the
/// bubble needs. An empty or malformed value falls back to `audio/webm`.
#[must_use]
pub fn playback_mime(content_type: &str) -> &str {
    sanitize_mime(content_type, "audio/webm")
}

/// MIME of one photo bubble: the FSCP content type, or `image/jpeg`.
#[must_use]
pub fn photo_mime(content_type: &str) -> &str {
    sanitize_mime(content_type, "image/jpeg")
}

/// Whether the picker may decode and re-encode this MIME.
#[must_use]
pub fn is_supported_photo_mime(content_type: &str) -> bool {
    let declared = normalize_mime(content_type);
    PHOTO_INPUT_MIMES.contains(&declared.as_str())
}

/// Whether a bubble can display this MIME without the native FRC-I codec.
#[must_use]
pub fn is_renderable_photo_mime(content_type: &str) -> bool {
    let declared = normalize_mime(content_type);
    PHOTO_RENDER_MIMES.contains(&declared.as_str())
}

/// MIME of one video bubble: the FSCP content type, or `video/webm`.
#[must_use]
pub fn video_mime(content_type: &str) -> &str {
    sanitize_mime(content_type, VIDEO_MIME)
}

/// Whether the picker may probe and re-encode this MIME.
#[must_use]
pub fn is_supported_video_mime(content_type: &str) -> bool {
    let declared = normalize_mime(content_type);
    VIDEO_INPUT_MIMES.contains(&declared.as_str())
}

/// Whether a bubble can open this MIME without the native FRC-V codec.
#[must_use]
pub fn is_renderable_video_mime(content_type: &str) -> bool {
    let declared = normalize_mime(content_type);
    VIDEO_RENDER_MIMES.contains(&declared.as_str())
}

/// Whether the picked clip must be re-encoded before it is sent.
///
/// MP4/MOV always go through the canvas recorder (TS parity: browsers rarely
/// record them, and the recorder yields a smaller AV1/VP9 WebM), and any clip
/// above [`MAX_VIDEO_SEND_BYTES`] is re-encoded even when it is already WebM.
#[must_use]
pub fn video_needs_transcode(content_type: &str, size_bytes: u64) -> bool {
    if size_bytes > MAX_VIDEO_SEND_BYTES {
        return true;
    }
    matches!(
        normalize_mime(content_type).as_str(),
        "video/mp4" | "video/quicktime"
    )
}

/// Target `(width, height)` of a transcoded clip: even edges, longest side
/// capped at `max_edge`, never upscaled, never zero.
#[must_use]
pub fn video_dimensions(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let width = width.max(1);
    let height = height.max(1);
    let max_edge = max_edge.max(2);
    let longest = width.max(height);
    let scaled = |edge: u32| {
        let value = if longest > max_edge {
            (u64::from(edge) * u64::from(max_edge) + u64::from(longest) / 2) / u64::from(longest)
        } else {
            u64::from(edge)
        };
        u32::try_from((value.max(2) / 2) * 2).unwrap_or(max_edge)
    };
    (scaled(width), scaled(height))
}

/// Milliseconds of a probed media duration; unknown or non-finite stays `0`.
#[must_use]
pub fn video_duration_ms(seconds: f64) -> u64 {
    if !seconds.is_finite() || seconds <= 0.0 {
        return 0;
    }
    let millis = (seconds * 1000.0).round();
    if millis >= u64::MAX as f64 {
        u64::MAX
    } else {
        millis as u64
    }
}

/// Scales `(width, height)` so neither edge exceeds `max_edge`.
///
/// Never upscales and never returns a zero edge; a zero-sized input stays
/// `(1, 1)` so the canvas and the encoder get a valid bitmap.
#[must_use]
pub fn scale_dimensions(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let width = width.max(1);
    let height = height.max(1);
    let max_edge = max_edge.max(1);
    let longest = width.max(height);
    if longest <= max_edge {
        return (width, height);
    }
    let scaled = |edge: u32| {
        let value =
            (u64::from(edge) * u64::from(max_edge) + u64::from(longest) / 2) / u64::from(longest);
        u32::try_from(value.max(1)).unwrap_or(max_edge)
    };
    (scaled(width), scaled(height))
}

fn normalize_mime(content_type: &str) -> String {
    content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

fn sanitize_mime<'a>(content_type: &'a str, fallback: &'a str) -> &'a str {
    let trimmed = content_type.trim();
    if trimmed.is_empty() || trimmed.contains(['\r', '\n']) {
        fallback
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rng(seed: u8) -> impl SecureRandom {
        let mut state = u64::from(seed) | 1;
        move |dst: &mut [u8]| {
            for byte in dst {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                *byte = (state >> 33) as u8;
            }
            Ok(())
        }
    }

    #[test]
    fn asset_round_trips_and_rejects_tampering() {
        let key = AssetKey::random(&mut rng(1)).expect("key");
        let plaintext = b"voice bytes";
        let ciphertext = key.encrypt(plaintext).expect("encrypt");
        assert_ne!(ciphertext.as_slice(), plaintext);
        assert_eq!(key.decrypt(&ciphertext).expect("decrypt"), plaintext);

        let restored = AssetKey::from_base64(&key.key_base64_url(), &key.nonce_base64_url())
            .expect("restored");
        assert_eq!(restored.decrypt(&ciphertext).expect("decrypt"), plaintext);

        let mut tampered = ciphertext.clone();
        tampered[0] ^= 0xFF;
        assert_eq!(restored.decrypt(&tampered), Err(AssetCryptoError::Cipher));
        assert_eq!(
            AssetKey::from_base64("AAAA", &key.nonce_base64_url()).map(|_| ()),
            Err(AssetCryptoError::Key)
        );
        assert_eq!(
            AssetKey::from_base64(&key.key_base64_url(), "AAAA").map(|_| ()),
            Err(AssetCryptoError::Nonce)
        );
    }

    #[test]
    fn waveforms_quantize_and_bucket_without_losing_peaks() {
        assert_eq!(quantize_level(-1.0), 0);
        assert_eq!(quantize_level(0.0), 0);
        assert_eq!(quantize_level(0.5), 6);
        assert_eq!(quantize_level(1.0), 11);
        assert_eq!(quantize_level(f64::NAN), 0);

        let levels = quantize_waveform(&[0.0, 1.0, 0.5, 0.25]);
        assert_eq!(levels, vec![0, 11, 6, 3]);
        assert_eq!(bucket_waveform(&levels, 2), vec![11, 6]);
        assert_eq!(bucket_waveform(&levels, 8).len(), 8);
        assert_eq!(bucket_waveform(&[], 4), Vec::<u8>::new());
        assert_eq!(bucket_waveform(&levels, 0), Vec::<u8>::new());
    }

    #[test]
    fn live_meter_levels_match_the_ts_scale() {
        assert!((wave_level_from_peak(0.0) - VOICE_WAVE_MIN_LEVEL).abs() < f64::EPSILON);
        assert!((wave_level_from_peak(0.5) - 0.5).abs() < f64::EPSILON);
        assert!((wave_level_from_peak(2.0) - 1.0).abs() < f64::EPSILON);
        assert!((wave_level_from_peak(f64::NAN) - VOICE_WAVE_MIN_LEVEL).abs() < f64::EPSILON);

        assert!((peak_from_float(&[0.25, -0.5]) - 0.5).abs() < f64::EPSILON);
        assert!(peak_from_float(&[]).abs() < f64::EPSILON);
        assert!((peak_from_float(&[f32::NAN, -0.25]) - 0.25).abs() < f64::EPSILON);
        assert!(peak_from_bytes(&[128, 128]).abs() < f64::EPSILON);
        assert!((peak_from_bytes(&[0, 128]) - 1.0).abs() < f64::EPSILON);
        assert!(peak_from_bytes(&[]).abs() < f64::EPSILON);
    }

    #[test]
    fn live_meter_window_scrolls_and_lifts_the_quiet_shape() {
        let padded = scrolling_levels(&[0.2, 0.4], 4);
        assert_eq!(padded.len(), 4);
        assert!((padded[0] - VOICE_WAVE_MIN_LEVEL).abs() < f64::EPSILON);
        assert!((padded[1] - VOICE_WAVE_MIN_LEVEL).abs() < f64::EPSILON);
        assert!((padded[3] - VOICE_EXTRACT_DISPLAY_PEAK_TARGET).abs() < 1e-9);
        assert!(padded[2] > VOICE_WAVE_MIN_LEVEL && padded[2] < padded[3]);

        let source: Vec<f64> = (0..60).map(|index| f64::from(index) / 100.0).collect();
        let window = scrolling_levels(&source, 48);
        assert_eq!(window.len(), 48);
        assert!((window[47] - VOICE_EXTRACT_DISPLAY_PEAK_TARGET).abs() < 1e-9);
        assert!(scrolling_levels(&[], 0).is_empty());
        assert_eq!(scrolling_levels(&[], 3).len(), 3);
        assert!(
            scrolling_levels(&[], 3)
                .iter()
                .all(|level| (*level - VOICE_WAVE_MIN_LEVEL).abs() < f64::EPSILON)
        );
    }

    #[test]
    fn duration_labels_round_up_and_mime_falls_back() {
        assert_eq!(format_duration(0), "0:00");
        assert_eq!(format_duration(1), "0:01");
        assert_eq!(format_duration(999), "0:01");
        assert_eq!(format_duration(1_500), "0:02");
        assert_eq!(format_duration(65_000), "1:05");
        assert_eq!(playback_mime(""), "audio/webm");
        assert_eq!(playback_mime("audio/ogg"), "audio/ogg");
        assert_eq!(playback_mime("audio/webm\r\n"), "audio/webm");
        assert_eq!(photo_mime(""), "image/jpeg");
        assert_eq!(photo_mime("image/png"), "image/png");
        assert_eq!(photo_mime("image/png\n"), "image/png");
    }

    #[test]
    fn photo_mimes_are_split_between_the_picker_and_the_bubble() {
        assert!(is_supported_photo_mime("image/jpeg"));
        assert!(is_supported_photo_mime("IMAGE/PNG; q=1"));
        assert!(is_supported_photo_mime("image/webp"));
        assert!(!is_supported_photo_mime("image/gif"));
        assert!(!is_supported_photo_mime("image/svg+xml"));
        assert!(!is_supported_photo_mime("image/x-flora-frc-i"));
        assert!(is_renderable_photo_mime("image/gif"));
        assert!(is_renderable_photo_mime("image/jpeg"));
        assert!(!is_renderable_photo_mime("image/x-flora-frc-i"));
        assert!(!is_renderable_photo_mime(""));
    }

    #[test]
    fn photo_scaling_fits_the_longest_edge_without_upscaling() {
        assert_eq!(scale_dimensions(800, 600, 2048), (800, 600));
        assert_eq!(scale_dimensions(4096, 2048, 2048), (2048, 1024));
        assert_eq!(scale_dimensions(1000, 4000, 2048), (512, 2048));
        assert_eq!(scale_dimensions(0, 0, 2048), (1, 1));
        assert_eq!(scale_dimensions(3000, 1, 2048), (2048, 1));
        assert_eq!(scale_dimensions(10, 10, 1), (1, 1));
    }

    #[test]
    fn video_mimes_split_between_the_picker_the_bubble_and_the_transcoder() {
        assert!(is_supported_video_mime("video/mp4"));
        assert!(is_supported_video_mime("VIDEO/WEBM; codecs=vp9"));
        assert!(is_supported_video_mime("video/quicktime"));
        assert!(!is_supported_video_mime("video/x-flora-frc-v"));
        assert!(!is_supported_video_mime("video/ogg"));
        assert!(!is_supported_video_mime(""));
        assert!(is_renderable_video_mime("video/webm"));
        assert!(is_renderable_video_mime("video/mp4"));
        assert!(!is_renderable_video_mime("video/x-flora-frc-v"));
        assert_eq!(video_mime(""), "video/webm");
        assert_eq!(video_mime("video/mp4\r\n"), "video/mp4");

        assert!(!video_needs_transcode("video/webm", MAX_VIDEO_SEND_BYTES));
        assert!(video_needs_transcode(
            "video/webm",
            MAX_VIDEO_SEND_BYTES + 1
        ));
        assert!(video_needs_transcode("video/mp4", 1024));
        assert!(video_needs_transcode("video/quicktime", 1024));
    }

    #[test]
    fn video_dimensions_stay_even_and_fit_the_transcode_edge() {
        assert_eq!(video_dimensions(640, 480, VIDEO_MAX_EDGE), (640, 480));
        assert_eq!(video_dimensions(641, 481, VIDEO_MAX_EDGE), (640, 480));
        assert_eq!(video_dimensions(1920, 1080, VIDEO_MAX_EDGE), (1280, 720));
        assert_eq!(video_dimensions(1080, 1920, VIDEO_MAX_EDGE), (720, 1280));
        assert_eq!(video_dimensions(0, 0, VIDEO_MAX_EDGE), (2, 2));
        assert_eq!(video_dimensions(1, 4000, VIDEO_MAX_EDGE), (2, 1280));
    }

    #[test]
    fn collage_slots_fill_the_cap_in_pick_order() {
        assert_eq!(collage_slots(0, 2), 2);
        assert_eq!(collage_slots(3, 2), 1);
        assert_eq!(collage_slots(MAX_COLLAGE_PHOTOS, 2), 0);
        assert_eq!(collage_slots(MAX_COLLAGE_PHOTOS + 1, 2), 0);
        assert_eq!(collage_slots(0, 10), MAX_COLLAGE_PHOTOS);
        assert_eq!(collage_slots(2, 0), 0);
    }

    #[test]
    fn video_durations_round_and_unknown_stays_zero() {
        assert_eq!(video_duration_ms(0.0), 0);
        assert_eq!(video_duration_ms(-1.0), 0);
        assert_eq!(video_duration_ms(f64::NAN), 0);
        assert_eq!(video_duration_ms(f64::INFINITY), 0);
        assert_eq!(video_duration_ms(0.001), 1);
        assert_eq!(video_duration_ms(1.5), 1_500);
        assert_eq!(video_duration_ms(65.25), 65_250);
    }
}
