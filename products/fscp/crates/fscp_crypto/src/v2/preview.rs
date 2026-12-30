//! FCS-2 notification-preview installation-key wrap (`fscp_v2.md` §14).
//!
//! `wrapKey = HKDF-SHA-256(salt = preview salt (32 B), IKM = ss_x25519 ‖
//! ss_mlkem, info = AAD)`; the output length is `L = 32` because the body is
//! XChaCha20-Poly1305 with a 32-byte key. The spec does not print `L`, so the
//! length is forced by the AEAD, not chosen here.
//!
//! §14 defines the AAD line as the HKDF `info`; it does not state a separate
//! AEAD AAD. Callers pass the AEAD AAD explicitly to
//! [`super::aead::aead_encrypt_v2`]/[`super::aead::aead_decrypt_v2`].

use zeroize::Zeroizing;

use super::error::V2CryptoError;
use super::hkdf_expand_v2;

/// Wrap key length (XChaCha20-Poly1305 key).
pub const PREVIEW_WRAP_KEY_BYTES_V2: usize = 32;

/// `HKDF-SHA-256(salt, ss_x25519 ‖ ss_mlkem, info=AAD, L=32)`.
///
/// # Errors
///
/// [`V2CryptoError::KdfExpand`] if HKDF cannot produce 32 bytes (never for
/// SHA-256).
pub fn derive_preview_wrap_key_v2(
    x25519_shared: &[u8; 32],
    ml_kem_shared: &[u8; 32],
    salt: &[u8; 32],
    aad: &str,
) -> Result<Zeroizing<[u8; PREVIEW_WRAP_KEY_BYTES_V2]>, V2CryptoError> {
    let mut ikm = Zeroizing::new(Vec::with_capacity(64));
    ikm.extend_from_slice(x25519_shared);
    ikm.extend_from_slice(ml_kem_shared);
    hkdf_expand_v2(&ikm, salt, aad.as_bytes())
}
