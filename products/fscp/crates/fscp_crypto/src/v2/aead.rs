//! XChaCha20-Poly1305 for FCS-2 (`fscp_v2.md` §2, §6.3).
//!
//! The envelope body and every recipient key wrap use the same suite with a
//! 24-byte nonce and a 16-byte Poly1305 tag. Keys and nonces are caller-owned;
//! the module is I/O-free and never derives a nonce itself.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

use super::error::V2CryptoError;

/// AEAD key length.
pub const AEAD_KEY_BYTES: usize = 32;
/// AEAD nonce length.
pub const AEAD_NONCE_BYTES: usize = 24;
/// Poly1305 tag length appended to every ciphertext.
pub const AEAD_TAG_BYTES: usize = 16;

/// `XChaCha20-Poly1305(key, nonce24, aad, plaintext)`.
///
/// # Errors
///
/// [`V2CryptoError::Length`] for a wrong key or nonce length;
/// [`V2CryptoError::AeadAuthentication`] is impossible on encryption but kept
/// for a single error surface.
pub fn aead_encrypt_v2(
    key: &[u8; AEAD_KEY_BYTES],
    nonce: &[u8; AEAD_NONCE_BYTES],
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, V2CryptoError> {
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher
        .encrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| V2CryptoError::AeadAuthentication)
}

/// `XChaCha20-Poly1305` open; any tag/AAD/plaintext mismatch is one failure.
///
/// # Errors
///
/// [`V2CryptoError::Length`] for a wrong key or nonce length;
/// [`V2CryptoError::AeadAuthentication`] when authentication fails.
pub fn aead_decrypt_v2(
    key: &[u8; AEAD_KEY_BYTES],
    nonce: &[u8; AEAD_NONCE_BYTES],
    aad: &[u8],
    ciphertext: &[u8],
) -> Result<Vec<u8>, V2CryptoError> {
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| V2CryptoError::AeadAuthentication)
}
