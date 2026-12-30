//! XChaCha20-Poly1305 IETF (`crypto_aead_xchacha20poly1305_ietf_*`).
//!
//! The ciphertext layout is `ciphertext ‖ 16-byte tag`, the same combined form
//! libsodium writes and the TypeScript SoT feeds to `crypto_aead_*_decrypt`.
//! A public nonce is 24 bytes; AAD is optional and byte-exact — the AAD builders
//! in [`crate::aad`] are the only sanctioned producers for FSCP lines. Decryption
//! fails closed: every authentication failure collapses to
//! [`CryptoError::AeadAuthentication`] without distinguishing key, nonce, AAD or
//! ciphertext damage.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

use crate::base64url;
use crate::error::CryptoError;

/// `crypto_aead_xchacha20poly1305_ietf_KEYBYTES`.
pub const XCHACHA20_POLY1305_KEY_BYTES: usize = 32;
/// `crypto_aead_xchacha20poly1305_ietf_NPUBBYTES`.
pub const XCHACHA20_POLY1305_NONCE_BYTES: usize = 24;
/// `crypto_aead_xchacha20poly1305_ietf_ABYTES`.
pub const XCHACHA20_POLY1305_TAG_BYTES: usize = 16;

/// AEAD key; zeroized on drop and redacted in `Debug`.
pub struct AeadKey(Zeroizing<[u8; XCHACHA20_POLY1305_KEY_BYTES]>);

impl AeadKey {
    /// Wrap existing key bytes (message key, RKE wrap key, backup wrap key).
    #[must_use]
    pub fn from_bytes(bytes: [u8; XCHACHA20_POLY1305_KEY_BYTES]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// Wrap existing key bytes, rejecting every other length.
    ///
    /// # Errors
    ///
    /// [`CryptoError::Length`] unless `bytes` is exactly 32 bytes long.
    pub fn from_slice(bytes: &[u8]) -> Result<Self, CryptoError> {
        let array: [u8; XCHACHA20_POLY1305_KEY_BYTES] =
            bytes.try_into().map_err(|_| CryptoError::Length {
                context: "aead key",
                expected: XCHACHA20_POLY1305_KEY_BYTES,
                actual: bytes.len(),
            })?;
        Ok(Self::from_bytes(array))
    }

    /// Raw key bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; XCHACHA20_POLY1305_KEY_BYTES] {
        &self.0
    }
}

impl core::fmt::Debug for AeadKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("AeadKey(<redacted>)")
    }
}

/// Public 24-byte AEAD nonce.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AeadNonce([u8; XCHACHA20_POLY1305_NONCE_BYTES]);

impl AeadNonce {
    /// Wrap existing nonce bytes.
    #[must_use]
    pub fn from_bytes(bytes: [u8; XCHACHA20_POLY1305_NONCE_BYTES]) -> Self {
        Self(bytes)
    }

    /// Wrap existing nonce bytes, rejecting every other length.
    ///
    /// # Errors
    ///
    /// [`CryptoError::Length`] unless `bytes` is exactly 24 bytes long.
    pub fn from_slice(bytes: &[u8]) -> Result<Self, CryptoError> {
        let array: [u8; XCHACHA20_POLY1305_NONCE_BYTES] =
            bytes.try_into().map_err(|_| CryptoError::Length {
                context: "aead nonce",
                expected: XCHACHA20_POLY1305_NONCE_BYTES,
                actual: bytes.len(),
            })?;
        Ok(Self::from_bytes(array))
    }

    /// Raw nonce bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; XCHACHA20_POLY1305_NONCE_BYTES] {
        &self.0
    }
}

impl core::fmt::Debug for AeadNonce {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "AeadNonce({})", base64url::encode(&self.0))
    }
}

/// `crypto_aead_xchacha20poly1305_ietf_encrypt` — returns `ciphertext ‖ tag`.
///
/// `aad: None` is the empty AAD, which libsodium spells `null`.
///
/// # Errors
///
/// [`CryptoError::AeadEncryption`] when the plaintext exceeds the cipher's limit.
pub fn encrypt(
    key: &AeadKey,
    nonce: &AeadNonce,
    aad: Option<&[u8]>,
    plaintext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    XChaCha20Poly1305::new(&Key::from(*key.0))
        .encrypt(
            &XNonce::from(nonce.0),
            Payload {
                msg: plaintext,
                aad: aad.unwrap_or_default(),
            },
        )
        .map_err(|_| CryptoError::AeadEncryption)
}

/// `crypto_aead_xchacha20poly1305_ietf_decrypt` — verifies the tag and returns the plaintext.
///
/// The plaintext is zeroized on drop: the RKE layer decrypts 32-byte message keys
/// through this call.
///
/// # Errors
///
/// [`CryptoError::AeadAuthentication`] for a wrong key, nonce or AAD, a tampered
/// ciphertext, or a ciphertext shorter than the 16-byte tag.
pub fn decrypt(
    key: &AeadKey,
    nonce: &AeadNonce,
    aad: Option<&[u8]>,
    ciphertext: &[u8],
) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
    XChaCha20Poly1305::new(&Key::from(*key.0))
        .decrypt(
            &XNonce::from(nonce.0),
            Payload {
                msg: ciphertext,
                aad: aad.unwrap_or_default(),
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| CryptoError::AeadAuthentication)
}
