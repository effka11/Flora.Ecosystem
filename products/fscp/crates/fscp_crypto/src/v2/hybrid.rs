//! PQXDH hybrid combiner (`fscp_v2.md` §4 step 5).
//!
//! The classical component is `DH1 ‖ DH2 ‖ DH3 [‖ DH4]` (96 or 128 bytes,
//! `DH4` only when a one-time pre-key was used); the PQ component is the
//! ML-KEM-768 shared secret. IKM order is fixed: classical first, PQ second.
//!
//! ```text
//! SK = HKDF-SHA-256(salt = 0^32, IKM = ss_x25519 ‖ ss_mlkem,
//!                   info = "flora.fscp.v2.root" ‖ transcript, L = 32)
//! ```

use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

use super::error::V2CryptoError;
use super::kdf::RootKey;
use super::ml_kem::MlKem768SharedSecret;
use super::x25519::X25519SharedSecret;

/// Root KDF domain (`fscp_v2.md` §8).
pub const ROOT_KDF_DOMAIN: &str = "flora.fscp.v2.root";
/// Classical component length without a one-time pre-key (`DH1‖DH2‖DH3`).
pub const PQXDH_CLASSICAL_SECRET_WITHOUT_OPK_BYTES: usize = 96;
/// Classical component length with a one-time pre-key (`DH1‖DH2‖DH3‖DH4`).
pub const PQXDH_CLASSICAL_SECRET_WITH_OPK_BYTES: usize = 128;
/// PQXDH transcript digest length.
pub const PQXDH_TRANSCRIPT_BYTES: usize = 32;

/// Classical PQXDH component, in the exact DH order of §4 step 2.
pub struct PqxdhClassicalSecret(Zeroizing<Vec<u8>>);

impl PqxdhClassicalSecret {
    /// `DH1 ‖ DH2 ‖ DH3` — signed-pre-key fallback.
    #[must_use]
    pub fn without_one_time_pre_key(
        dh1: &X25519SharedSecret,
        dh2: &X25519SharedSecret,
        dh3: &X25519SharedSecret,
    ) -> Self {
        let mut bytes =
            Zeroizing::new(Vec::with_capacity(PQXDH_CLASSICAL_SECRET_WITHOUT_OPK_BYTES));
        bytes.extend_from_slice(dh1.as_bytes());
        bytes.extend_from_slice(dh2.as_bytes());
        bytes.extend_from_slice(dh3.as_bytes());
        Self(bytes)
    }

    /// `DH1 ‖ DH2 ‖ DH3 ‖ DH4` — one-time pre-key used.
    #[must_use]
    pub fn with_one_time_pre_key(
        dh1: &X25519SharedSecret,
        dh2: &X25519SharedSecret,
        dh3: &X25519SharedSecret,
        dh4: &X25519SharedSecret,
    ) -> Self {
        let mut bytes = Zeroizing::new(Vec::with_capacity(PQXDH_CLASSICAL_SECRET_WITH_OPK_BYTES));
        bytes.extend_from_slice(dh1.as_bytes());
        bytes.extend_from_slice(dh2.as_bytes());
        bytes.extend_from_slice(dh3.as_bytes());
        bytes.extend_from_slice(dh4.as_bytes());
        Self(bytes)
    }

    /// Concatenated DH outputs.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl core::fmt::Debug for PqxdhClassicalSecret {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("PqxdhClassicalSecret(<redacted>)")
    }
}

/// `ss_x25519 ‖ ss_mlkem`; zeroized on drop and redacted in `Debug`.
pub struct HybridSharedSecret(Zeroizing<Vec<u8>>);

impl HybridSharedSecret {
    /// Concatenated hybrid secret (IKM of the root KDF).
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl core::fmt::Debug for HybridSharedSecret {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("HybridSharedSecret(<redacted>)")
    }
}

/// Hybrid KEM combiner: `ss_x25519 ‖ ss_mlkem` (classical first).
#[must_use]
pub fn combine_hybrid_secret(
    classical: &PqxdhClassicalSecret,
    pq: &MlKem768SharedSecret,
) -> HybridSharedSecret {
    let mut bytes = Zeroizing::new(Vec::with_capacity(
        classical.as_bytes().len() + pq.as_bytes().len(),
    ));
    bytes.extend_from_slice(classical.as_bytes());
    bytes.extend_from_slice(pq.as_bytes());
    HybridSharedSecret(bytes)
}

/// Root key derivation from the hybrid secret and the PQXDH transcript.
///
/// `info = UTF8("flora.fscp.v2.root") ‖ transcript`, salt is 32 zero bytes.
///
/// # Errors
///
/// [`V2CryptoError::KdfExpand`] if HKDF cannot produce 32 bytes (never for
/// SHA-256).
pub fn derive_root_key(
    hybrid: &HybridSharedSecret,
    transcript: &[u8; PQXDH_TRANSCRIPT_BYTES],
) -> Result<RootKey, V2CryptoError> {
    let mut info = Vec::with_capacity(ROOT_KDF_DOMAIN.len() + PQXDH_TRANSCRIPT_BYTES);
    info.extend_from_slice(ROOT_KDF_DOMAIN.as_bytes());
    info.extend_from_slice(transcript);

    let hkdf = Hkdf::<Sha256>::new(Some(&[0_u8; 32]), hybrid.as_bytes());
    let mut okm = Zeroizing::new([0_u8; super::kdf::ROOT_KEY_BYTES]);
    hkdf.expand(&info, &mut okm[..])
        .map_err(|_| V2CryptoError::KdfExpand)?;
    Ok(RootKey::from_bytes(*okm))
}
