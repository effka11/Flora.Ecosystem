#![forbid(unsafe_code)]
//! Voice-message media for the `chat` route group (`P6-2n`).
//!
//! The chat sends the same media blocks the TypeScript client sends
//! (`products/fscp/ts/src/envelope.ts`): an opaque, AES-256-GCM encrypted asset
//! plus the per-message key material inside the FSCP plaintext. The server only
//! stores ciphertext and never sees the asset key (`documents/security/fscp.md`).
//!
//! This module owns the host-testable half — the AES-GCM envelope, the
//! base64url key material, waveform quantisation and duration formatting. The
//! browser recorder, decoder and `<audio>` playback live in [`crate::web_chat`];
//! nothing here touches the DOM.
//!
//! # Boundaries
//!
//! The asset AEAD is **not** the FSCP wire AEAD: the message envelope stays the
//! frozen v1 envelope built by `fscp-client`, and the voice bytes travel in a
//! separate opaque asset (`origin_bridge.md` §2, `/api/messaging/voice-assets`).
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

/// Bars the recorder extracts per voice message (TS parity: 84).
pub const WAVEFORM_BARS: usize = 84;

/// Bars a voice bubble renders (TS parity: 48).
pub const VOICE_BUBBLE_BARS: usize = 48;

/// Discrete bar classes; the CSS maps `[data-level="0..=11"]` to a height.
pub const WAVEFORM_LEVEL_CLASSES: u8 = 11;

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
    let trimmed = content_type.trim();
    if trimmed.is_empty() || trimmed.contains(['\r', '\n']) {
        "audio/webm"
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
    fn duration_labels_round_up_and_mime_falls_back() {
        assert_eq!(format_duration(0), "0:00");
        assert_eq!(format_duration(1), "0:01");
        assert_eq!(format_duration(999), "0:01");
        assert_eq!(format_duration(1_500), "0:02");
        assert_eq!(format_duration(65_000), "1:05");
        assert_eq!(playback_mime(""), "audio/webm");
        assert_eq!(playback_mime("audio/ogg"), "audio/ogg");
        assert_eq!(playback_mime("audio/webm\r\n"), "audio/webm");
    }
}
