//! FCS-2 portable primitives (feature `fcs2`).
//!
//! This module is the v2 counterpart of the frozen v1 surface above: it never
//! calls v1 wire, envelope, RKE or parser code, and it is feature-gated so the
//! default build is byte-identical in behaviour.
//!
//! Contents (`documents/security/fscp_v2.md` §2, §4, §5):
//!
//! - [`x25519`] — RFC 7748 agreement with the all-zero low-order reject;
//! - [`ml_kem`] — FIPS 203 ML-KEM-768, deterministic and RNG-driven encapsulation;
//! - [`hybrid`] — PQXDH hybrid combiner and the `flora.fscp.v2.root` KDF;
//! - [`kdf`] — `KDF_RK` / `KDF_CK` of the Double Ratchet;
//! - [`aead`] — XChaCha20-Poly1305 for the envelope body and recipient wraps;
//! - [`backup`] — §10 Argon2id backup/recovery KDF input and keys;
//! - [`secretstream`] / [`media`] — §11 libsodium secretstream chunk AEAD and
//!   the media wire framing wrapper;
//! - [`preview`] / [`d2d`] — §14/§10.4 HKDF wrap keys (classical ‖ PQ, info = AAD).
//!
//! Randomness is never ambient: every operation either takes explicit
//! randomness (`m` for ML-KEM-768) or a host [`SecureRandom`], mirroring the v1
//! `SecureRandom` contract. The crate stays I/O-free; `tools/check_fscp_purity.mjs`
//! enforces it.

pub mod aead;
pub mod backup;
pub mod d2d;
pub mod hybrid;
pub mod kdf;
pub mod media;
pub mod ml_kem;
pub mod preview;
pub mod secretstream;
pub mod x25519;

mod error;

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "backup_tests.rs"]
mod backup_tests;

#[cfg(test)]
#[path = "media_tests.rs"]
mod media_tests;

#[cfg(test)]
#[path = "wrap_tests.rs"]
mod wrap_tests;

pub use crate::random::SecureRandom;
pub use aead::{
    AEAD_KEY_BYTES, AEAD_NONCE_BYTES, AEAD_TAG_BYTES, aead_decrypt_v2, aead_encrypt_v2,
};
pub use backup::{
    backup_kdf_input_v2, derive_backup_key_v2, derive_recovery_key_v2,
    normalize_recovery_phrase_v2, recovery_kdf_input_v2,
};
pub use d2d::{D2D_WRAP_KEY_BYTES_V2, derive_d2d_wrap_key_v2};
pub use error::V2CryptoError;
pub use hybrid::{
    HybridSharedSecret, PQXDH_CLASSICAL_SECRET_WITH_OPK_BYTES,
    PQXDH_CLASSICAL_SECRET_WITHOUT_OPK_BYTES, PQXDH_TRANSCRIPT_BYTES, PqxdhClassicalSecret,
    ROOT_KDF_DOMAIN, combine_hybrid_secret, derive_root_key,
};
pub use kdf::{
    CHAIN_KEY_BYTES, ChainKey, MESSAGE_KEY_BYTES, MessageKey, RATCHET_KDF_DOMAIN, ROOT_KEY_BYTES,
    RootKey, kdf_ck, kdf_rk,
};
pub use media::{decrypt_media_stream_v2, encrypt_media_stream_v2};
pub use ml_kem::{
    ML_KEM_768_CIPHERTEXT_BYTES, ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES,
    ML_KEM_768_ENCAPSULATION_KEY_BYTES, ML_KEM_768_SHARED_SECRET_BYTES, MlKem768Ciphertext,
    MlKem768DecapsulationKey, MlKem768EncapsulationKey, MlKem768SharedSecret,
};
pub use preview::{PREVIEW_WRAP_KEY_BYTES_V2, derive_preview_wrap_key_v2};
pub use secretstream::{
    SECRETSTREAM_ABYTES, SECRETSTREAM_HEADER_BYTES, SECRETSTREAM_KEY_BYTES, SECRETSTREAM_TAG_BYTES,
    SECRETSTREAM_TAG_FINAL, SECRETSTREAM_TAG_MESSAGE, SECRETSTREAM_TAG_PUSH,
    SECRETSTREAM_TAG_REKEY, SecretstreamStateV2,
};
pub use x25519::{
    X25519_PUBLIC_KEY_BYTES, X25519_SECRET_KEY_BYTES, X25519_SHARED_SECRET_BYTES, X25519Keypair,
    X25519PublicKey, X25519SecretKey, X25519SharedSecret, diffie_hellman,
};

/// Fill a buffer from the host CSPRNG, folding the v1 primitive failure into
/// the v2 error surface.
pub(crate) fn fill_random_v2<R>(random: &mut R, dst: &mut [u8]) -> Result<(), V2CryptoError>
where
    R: SecureRandom + ?Sized,
{
    crate::random::fill_random(random, dst).map_err(|_| V2CryptoError::RandomSource)
}

/// Fixed-size draw from the host CSPRNG (keys, nonces, salts).
///
/// # Errors
///
/// [`V2CryptoError::RandomSource`] when the host source fails.
pub fn random_bytes_v2<const N: usize, R>(random: &mut R) -> Result<[u8; N], V2CryptoError>
where
    R: SecureRandom + ?Sized,
{
    let mut out = [0_u8; N];
    fill_random_v2(random, &mut out)?;
    Ok(out)
}

/// `HKDF-SHA-256(salt, IKM, info, L = 32)` for the D2D/preview wrap keys.
///
/// # Errors
///
/// [`V2CryptoError::KdfExpand`] if HKDF cannot produce 32 bytes (never for
/// SHA-256).
pub(crate) fn hkdf_expand_v2(
    ikm: &[u8],
    salt: &[u8; 32],
    info: &[u8],
) -> Result<zeroize::Zeroizing<[u8; 32]>, V2CryptoError> {
    let hkdf = hkdf::Hkdf::<sha2::Sha256>::new(Some(salt), ikm);
    let mut okm = zeroize::Zeroizing::new([0_u8; 32]);
    hkdf.expand(info, &mut okm[..])
        .map_err(|_| V2CryptoError::KdfExpand)?;
    Ok(okm)
}
