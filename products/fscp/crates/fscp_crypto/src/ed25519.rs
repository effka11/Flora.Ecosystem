//! Ed25519 — envelope and receipt signing (`crypto_sign`, `crypto_sign_detached`).
//!
//! The secret key keeps the libsodium layout: 64 bytes of `seed ‖ public`
//! (`crypto_sign_SECRETKEYBYTES`), which is also what the TypeScript SoT persists
//! and what `crypto_sign_keypair` hands out. A keypair is only accepted when the
//! trailing public half is the one the seed derives, so a corrupted store fails
//! closed instead of signing under an unrelated key.
//!
//! Verification uses dalek's strict mode: non-canonical `S`, small-order `R`/`A`
//! and small-order components are rejected, matching libsodium's checks.

use ed25519_dalek::{Signature, Signer, SigningKey};
use zeroize::Zeroizing;

use crate::base64url;
use crate::error::CryptoError;
use crate::random::{SecureRandom, random_bytes};

/// `crypto_sign_SEEDBYTES`.
pub const ED25519_SEED_BYTES: usize = 32;
/// `crypto_sign_PUBLICKEYBYTES`.
pub const ED25519_PUBLIC_KEY_BYTES: usize = 32;
/// `crypto_sign_SECRETKEYBYTES` — `seed ‖ public`.
pub const ED25519_SECRET_KEY_BYTES: usize = 64;
/// `crypto_sign_BYTES`.
pub const ED25519_SIGNATURE_BYTES: usize = 64;

/// Ed25519 public key; public data, safe to log.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Ed25519PublicKey([u8; ED25519_PUBLIC_KEY_BYTES]);

impl Ed25519PublicKey {
    /// Wrap existing public key bytes.
    #[must_use]
    pub fn from_bytes(bytes: [u8; ED25519_PUBLIC_KEY_BYTES]) -> Self {
        Self(bytes)
    }

    /// Wrap existing public key bytes, rejecting every other length.
    ///
    /// # Errors
    ///
    /// [`CryptoError::Length`] unless `bytes` is exactly 32 bytes long.
    pub fn from_slice(bytes: &[u8]) -> Result<Self, CryptoError> {
        let array: [u8; ED25519_PUBLIC_KEY_BYTES] =
            bytes.try_into().map_err(|_| CryptoError::Length {
                context: "ed25519 public key",
                expected: ED25519_PUBLIC_KEY_BYTES,
                actual: bytes.len(),
            })?;
        Ok(Self::from_bytes(array))
    }

    /// Raw public key bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; ED25519_PUBLIC_KEY_BYTES] {
        &self.0
    }
}

impl core::fmt::Debug for Ed25519PublicKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Ed25519PublicKey({})", base64url::encode(&self.0))
    }
}

/// Detached Ed25519 signature; public data.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Ed25519Signature([u8; ED25519_SIGNATURE_BYTES]);

impl Ed25519Signature {
    /// Wrap existing signature bytes.
    #[must_use]
    pub fn from_bytes(bytes: [u8; ED25519_SIGNATURE_BYTES]) -> Self {
        Self(bytes)
    }

    /// Wrap existing signature bytes, rejecting every other length.
    ///
    /// # Errors
    ///
    /// [`CryptoError::Length`] unless `bytes` is exactly 64 bytes long.
    pub fn from_slice(bytes: &[u8]) -> Result<Self, CryptoError> {
        let array: [u8; ED25519_SIGNATURE_BYTES] =
            bytes.try_into().map_err(|_| CryptoError::Length {
                context: "ed25519 signature",
                expected: ED25519_SIGNATURE_BYTES,
                actual: bytes.len(),
            })?;
        Ok(Self::from_bytes(array))
    }

    /// Raw signature bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; ED25519_SIGNATURE_BYTES] {
        &self.0
    }
}

impl core::fmt::Debug for Ed25519Signature {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Ed25519Signature({})", base64url::encode(&self.0))
    }
}

/// Signing keypair. The wrapped dalek key zeroizes its seed on drop.
pub struct Ed25519Keypair {
    signing: SigningKey,
}

impl Ed25519Keypair {
    /// Deterministic keypair from a 32-byte seed (`crypto_sign_seed_keypair`).
    #[must_use]
    pub fn from_seed(seed: &[u8; ED25519_SEED_BYTES]) -> Self {
        Self {
            signing: SigningKey::from_bytes(seed),
        }
    }

    /// Deterministic keypair from a seed slice, rejecting every other length.
    ///
    /// # Errors
    ///
    /// [`CryptoError::Length`] unless `seed` is exactly 32 bytes long.
    pub fn from_seed_slice(seed: &[u8]) -> Result<Self, CryptoError> {
        let array: [u8; ED25519_SEED_BYTES] = seed.try_into().map_err(|_| CryptoError::Length {
            context: "ed25519 seed",
            expected: ED25519_SEED_BYTES,
            actual: seed.len(),
        })?;
        Ok(Self::from_seed(&array))
    }

    /// Keypair from the libsodium 64-byte secret key (`seed ‖ public`).
    ///
    /// # Errors
    ///
    /// [`CryptoError::Length`] for a non-64-byte input, and
    /// [`CryptoError::Ed25519Keypair`] when the public half does not match the seed.
    pub fn from_secret_key_bytes(
        bytes: &[u8; ED25519_SECRET_KEY_BYTES],
    ) -> Result<Self, CryptoError> {
        SigningKey::from_keypair_bytes(bytes)
            .map(|signing| Self { signing })
            .map_err(|_| CryptoError::Ed25519Keypair)
    }

    /// Keypair from a libsodium secret key slice.
    ///
    /// # Errors
    ///
    /// [`CryptoError::Length`] unless `bytes` is exactly 64 bytes long, and
    /// [`CryptoError::Ed25519Keypair`] when the public half does not match the seed.
    pub fn from_secret_key_slice(bytes: &[u8]) -> Result<Self, CryptoError> {
        let array: [u8; ED25519_SECRET_KEY_BYTES] =
            bytes.try_into().map_err(|_| CryptoError::Length {
                context: "ed25519 secret key",
                expected: ED25519_SECRET_KEY_BYTES,
                actual: bytes.len(),
            })?;
        Self::from_secret_key_bytes(&array)
    }

    /// Fresh keypair: 32 seed bytes from the host CSPRNG (`crypto_sign_keypair`).
    ///
    /// # Errors
    ///
    /// [`CryptoError::RandomSource`] when the host source fails.
    pub fn generate<R>(random: &mut R) -> Result<Self, CryptoError>
    where
        R: SecureRandom + ?Sized,
    {
        let seed = random_bytes::<ED25519_SEED_BYTES, R>(random)?;
        Ok(Self::from_seed(&seed))
    }

    /// Public half.
    #[must_use]
    pub fn public_key(&self) -> Ed25519PublicKey {
        Ed25519PublicKey(self.signing.verifying_key().to_bytes())
    }

    /// libsodium secret key (`seed ‖ public`), zeroized on drop.
    #[must_use]
    pub fn secret_key_bytes(&self) -> Zeroizing<[u8; ED25519_SECRET_KEY_BYTES]> {
        Zeroizing::new(self.signing.to_keypair_bytes())
    }

    /// `crypto_sign_detached` — Ed25519 is deterministic, so equal inputs give equal bytes.
    #[must_use]
    pub fn sign_detached(&self, message: &[u8]) -> Ed25519Signature {
        Ed25519Signature(self.signing.sign(message).to_bytes())
    }
}

impl core::fmt::Debug for Ed25519Keypair {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Ed25519Keypair")
            .field("public_key", &self.public_key())
            .finish_non_exhaustive()
    }
}

/// `crypto_sign_verify_detached`.
///
/// # Errors
///
/// [`CryptoError::Ed25519Verification`] for a malformed public key, a signature
/// that does not verify, or a message that does not match the signature.
pub fn verify_detached(
    public_key: &Ed25519PublicKey,
    message: &[u8],
    signature: &Ed25519Signature,
) -> Result<(), CryptoError> {
    ed25519_dalek::VerifyingKey::from_bytes(public_key.as_bytes())
        .map_err(|_| CryptoError::Ed25519Verification)?
        .verify_strict(message, &Signature::from_bytes(signature.as_bytes()))
        .map_err(|_| CryptoError::Ed25519Verification)
}
