//! ML-KEM-768 (FIPS 203) key encapsulation (`fscp_v2.md` §2, §4).
//!
//! Sizes are fixed: encapsulation key 1184 B, ciphertext 1088 B, shared secret
//! 32 B, decapsulation seed 64 B (`d ‖ z`). Encapsulation randomness is never
//! drawn inside the crate: callers pass the 32-byte `m` explicitly or an
//! injected [`SecureRandom`]. Decapsulation keeps FIPS 203 implicit rejection:
//! a tampered ciphertext yields a pseudo-random shared secret instead of an
//! error, so the AEAD layer is what rejects it.

use ml_kem::array::Array;
use ml_kem::{
    Ciphertext as RustCryptoCiphertext, Decapsulate as _, DecapsulationKey, EncapsulationKey,
    KeyExport as _, MlKem768, SharedKey,
};
use zeroize::Zeroizing;

use super::error::V2CryptoError;
use super::fill_random_v2;
use crate::random::SecureRandom;

/// FIPS 203 ML-KEM-768 encapsulation key length.
pub const ML_KEM_768_ENCAPSULATION_KEY_BYTES: usize = 1184;
/// FIPS 203 ML-KEM-768 decapsulation seed length (`d ‖ z`).
pub const ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES: usize = 64;
/// FIPS 203 ML-KEM-768 ciphertext length.
pub const ML_KEM_768_CIPHERTEXT_BYTES: usize = 1088;
/// FIPS 203 ML-KEM-768 shared secret length.
pub const ML_KEM_768_SHARED_SECRET_BYTES: usize = 32;

/// ML-KEM-768 encapsulation key (public).
#[derive(Clone)]
pub struct MlKem768EncapsulationKey(EncapsulationKey<MlKem768>);

impl MlKem768EncapsulationKey {
    /// Decode and validate a published encapsulation key.
    ///
    /// # Errors
    ///
    /// [`V2CryptoError::Length`] on a non-1184-byte input;
    /// [`V2CryptoError::MlKemEncapsulationKey`] when FIPS 203 input checks fail.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, V2CryptoError> {
        let array: [u8; ML_KEM_768_ENCAPSULATION_KEY_BYTES] =
            bytes.try_into().map_err(|_| V2CryptoError::Length {
                context: "ml-kem-768 encapsulation key",
                expected: ML_KEM_768_ENCAPSULATION_KEY_BYTES,
                actual: bytes.len(),
            })?;
        let key = EncapsulationKey::<MlKem768>::new(&Array::from(array))
            .map_err(|_| V2CryptoError::MlKemEncapsulationKey)?;
        Ok(Self(key))
    }

    /// Encoded encapsulation key.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; ML_KEM_768_ENCAPSULATION_KEY_BYTES] {
        self.0.to_bytes().into()
    }

    /// Deterministic encapsulation with the FIPS 203 `m` value.
    ///
    /// This is the ACVP/KAT entry point; production callers use
    /// [`Self::encapsulate_with_rng`] so `m` never repeats.
    #[must_use]
    pub fn encapsulate_deterministic(
        &self,
        m: &[u8; ML_KEM_768_SHARED_SECRET_BYTES],
    ) -> (MlKem768Ciphertext, MlKem768SharedSecret) {
        let (ciphertext, shared) = self.0.encapsulate_deterministic(&Array::from(*m));
        (
            MlKem768Ciphertext::from_array(ciphertext.into()),
            MlKem768SharedSecret::from_array(shared),
        )
    }

    /// Encapsulation with `m` drawn from the injected CSPRNG.
    ///
    /// # Errors
    ///
    /// [`V2CryptoError::RandomSource`] when the host source fails.
    pub fn encapsulate_with_rng<R>(
        &self,
        random: &mut R,
    ) -> Result<(MlKem768Ciphertext, MlKem768SharedSecret), V2CryptoError>
    where
        R: SecureRandom + ?Sized,
    {
        let mut m = [0_u8; ML_KEM_768_SHARED_SECRET_BYTES];
        fill_random_v2(random, &mut m)?;
        Ok(self.encapsulate_deterministic(&m))
    }
}

impl core::fmt::Debug for MlKem768EncapsulationKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("MlKem768EncapsulationKey(<1184 bytes>)")
    }
}

/// ML-KEM-768 decapsulation key; secret material, redacted in `Debug`.
///
/// The wrapper keeps the FIPS 203 `d ‖ z` seed next to the expanded key: seed
/// expansion is one-way, and a sealed-vault/backup adapter can only write the
/// material back by persisting the seed ([`Self::as_seed_bytes`]).
pub struct MlKem768DecapsulationKey {
    key: DecapsulationKey<MlKem768>,
    seed: Zeroizing<[u8; ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES]>,
}

impl MlKem768DecapsulationKey {
    /// Rebuild the keypair from the FIPS 203 `d ‖ z` seed.
    #[must_use]
    pub fn from_seed(seed: &[u8; ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES]) -> Self {
        Self {
            key: DecapsulationKey::from_seed(Array::from(*seed)),
            seed: Zeroizing::new(*seed),
        }
    }

    /// Rebuild the keypair from a seed slice.
    ///
    /// # Errors
    ///
    /// [`V2CryptoError::Length`] unless `seed` is exactly 64 bytes long.
    pub fn from_seed_slice(seed: &[u8]) -> Result<Self, V2CryptoError> {
        let array: [u8; ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES] =
            seed.try_into().map_err(|_| V2CryptoError::Length {
                context: "ml-kem-768 decapsulation key seed",
                expected: ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES,
                actual: seed.len(),
            })?;
        Ok(Self::from_seed(&array))
    }

    /// Fresh keypair from the injected CSPRNG.
    ///
    /// # Errors
    ///
    /// [`V2CryptoError::RandomSource`] when the host source fails.
    pub fn generate<R>(random: &mut R) -> Result<Self, V2CryptoError>
    where
        R: SecureRandom + ?Sized,
    {
        let mut seed = Zeroizing::new([0_u8; ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES]);
        fill_random_v2(random, &mut seed[..])?;
        Ok(Self::from_seed(&seed))
    }

    /// FIPS 203 `d ‖ z` seed this keypair was expanded from.
    ///
    /// The seed is the only form that survives a round trip through storage;
    /// the expanded key itself cannot be inverted. Zeroized with the key.
    #[must_use]
    pub fn as_seed_bytes(&self) -> &[u8; ML_KEM_768_DECAPSULATION_KEY_SEED_BYTES] {
        &self.seed
    }

    /// Associated public encapsulation key.
    #[must_use]
    pub fn encapsulation_key(&self) -> MlKem768EncapsulationKey {
        MlKem768EncapsulationKey(self.key.encapsulation_key().clone())
    }

    /// FIPS 203 decapsulation. Implicit rejection is preserved: any 1088-byte
    /// ciphertext produces a 32-byte shared secret.
    #[must_use]
    pub fn decapsulate(&self, ciphertext: &MlKem768Ciphertext) -> MlKem768SharedSecret {
        let ciphertext: RustCryptoCiphertext<MlKem768> = Array::from(*ciphertext.as_bytes());
        MlKem768SharedSecret::from_array(self.key.decapsulate(&ciphertext))
    }

    /// Decapsulation from raw bytes.
    ///
    /// # Errors
    ///
    /// [`V2CryptoError::Length`] unless `ciphertext` is exactly 1088 bytes long.
    pub fn decapsulate_slice(
        &self,
        ciphertext: &[u8],
    ) -> Result<MlKem768SharedSecret, V2CryptoError> {
        let ciphertext = MlKem768Ciphertext::from_bytes(ciphertext)?;
        Ok(self.decapsulate(&ciphertext))
    }
}

impl core::fmt::Debug for MlKem768DecapsulationKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("MlKem768DecapsulationKey(<redacted>)")
    }
}

/// ML-KEM-768 ciphertext (public).
#[derive(Clone, PartialEq, Eq)]
pub struct MlKem768Ciphertext([u8; ML_KEM_768_CIPHERTEXT_BYTES]);

impl MlKem768Ciphertext {
    /// Wrap ciphertext bytes.
    #[must_use]
    pub fn from_array(bytes: [u8; ML_KEM_768_CIPHERTEXT_BYTES]) -> Self {
        Self(bytes)
    }

    /// Wrap ciphertext bytes, rejecting every other length.
    ///
    /// # Errors
    ///
    /// [`V2CryptoError::Length`] unless `bytes` is exactly 1088 bytes long.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, V2CryptoError> {
        let array: [u8; ML_KEM_768_CIPHERTEXT_BYTES] =
            bytes.try_into().map_err(|_| V2CryptoError::Length {
                context: "ml-kem-768 ciphertext",
                expected: ML_KEM_768_CIPHERTEXT_BYTES,
                actual: bytes.len(),
            })?;
        Ok(Self(array))
    }

    /// Raw ciphertext bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; ML_KEM_768_CIPHERTEXT_BYTES] {
        &self.0
    }
}

impl core::fmt::Debug for MlKem768Ciphertext {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("MlKem768Ciphertext(<1088 bytes>)")
    }
}

/// ML-KEM-768 shared secret; zeroized on drop and redacted in `Debug`.
pub struct MlKem768SharedSecret(Zeroizing<[u8; ML_KEM_768_SHARED_SECRET_BYTES]>);

impl MlKem768SharedSecret {
    fn from_array(shared: SharedKey) -> Self {
        let bytes: [u8; ML_KEM_768_SHARED_SECRET_BYTES] = shared.into();
        Self(Zeroizing::new(bytes))
    }

    /// Raw shared-secret bytes (the PQ component of the PQXDH hybrid secret).
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; ML_KEM_768_SHARED_SECRET_BYTES] {
        &self.0
    }
}

impl core::fmt::Debug for MlKem768SharedSecret {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("MlKem768SharedSecret(<redacted>)")
    }
}
