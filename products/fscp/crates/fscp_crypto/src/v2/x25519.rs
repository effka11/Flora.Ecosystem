//! FCS-2 X25519 key agreement (`fscp_v2.md` §2, §4).
//!
//! Public keys are 32-byte u-coordinates. Non-canonical values (≥ p) are
//! accepted and reduced by the RFC 7748 implementation; the operation is
//! rejected only when the resulting shared secret is all zero (low-order
//! peer point).

use x25519_dalek::{X25519_BASEPOINT_BYTES, x25519};
use zeroize::Zeroizing;

use super::error::V2CryptoError;
use super::fill_random_v2;
use crate::random::SecureRandom;

/// X25519 secret scalar length.
pub const X25519_SECRET_KEY_BYTES: usize = 32;
/// X25519 public key (u-coordinate) length.
pub const X25519_PUBLIC_KEY_BYTES: usize = 32;
/// X25519 shared secret length.
pub const X25519_SHARED_SECRET_BYTES: usize = 32;

/// FCS-2 X25519 private scalar; zeroized on drop and redacted in `Debug`.
#[derive(Clone)]
pub struct X25519SecretKey(Zeroizing<[u8; X25519_SECRET_KEY_BYTES]>);

impl X25519SecretKey {
    /// Wrap an existing scalar (restored device material or test vector).
    #[must_use]
    pub fn from_bytes(bytes: [u8; X25519_SECRET_KEY_BYTES]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// Wrap an existing scalar, rejecting every other length.
    ///
    /// # Errors
    ///
    /// [`V2CryptoError::Length`] unless `bytes` is exactly 32 bytes long.
    pub fn from_slice(bytes: &[u8]) -> Result<Self, V2CryptoError> {
        let array: [u8; X25519_SECRET_KEY_BYTES] =
            bytes.try_into().map_err(|_| V2CryptoError::Length {
                context: "x25519 secret key",
                expected: X25519_SECRET_KEY_BYTES,
                actual: bytes.len(),
            })?;
        Ok(Self::from_bytes(array))
    }

    /// Fresh scalar from the injected CSPRNG.
    ///
    /// # Errors
    ///
    /// [`V2CryptoError::RandomSource`] when the host source fails.
    pub fn generate<R>(random: &mut R) -> Result<Self, V2CryptoError>
    where
        R: SecureRandom + ?Sized,
    {
        let mut bytes = [0_u8; X25519_SECRET_KEY_BYTES];
        fill_random_v2(random, &mut bytes)?;
        Ok(Self::from_bytes(bytes))
    }

    /// Raw scalar bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; X25519_SECRET_KEY_BYTES] {
        &self.0
    }

    /// RFC 7748 public u-coordinate for this scalar.
    #[must_use]
    pub fn public_key(&self) -> X25519PublicKey {
        X25519PublicKey(x25519(*self.as_bytes(), X25519_BASEPOINT_BYTES))
    }
}

impl core::fmt::Debug for X25519SecretKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("X25519SecretKey(<redacted>)")
    }
}

/// X25519 public key (Montgomery u-coordinate); public data.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct X25519PublicKey([u8; X25519_PUBLIC_KEY_BYTES]);

impl X25519PublicKey {
    /// Wrap existing public key bytes.
    #[must_use]
    pub fn from_bytes(bytes: [u8; X25519_PUBLIC_KEY_BYTES]) -> Self {
        Self(bytes)
    }

    /// Wrap existing public key bytes, rejecting every other length.
    ///
    /// # Errors
    ///
    /// [`V2CryptoError::Length`] unless `bytes` is exactly 32 bytes long.
    pub fn from_slice(bytes: &[u8]) -> Result<Self, V2CryptoError> {
        let array: [u8; X25519_PUBLIC_KEY_BYTES] =
            bytes.try_into().map_err(|_| V2CryptoError::Length {
                context: "x25519 public key",
                expected: X25519_PUBLIC_KEY_BYTES,
                actual: bytes.len(),
            })?;
        Ok(Self::from_bytes(array))
    }

    /// Raw u-coordinate bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; X25519_PUBLIC_KEY_BYTES] {
        &self.0
    }
}

impl core::fmt::Debug for X25519PublicKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("X25519PublicKey").field(&self.0).finish()
    }
}

/// X25519 shared secret; zeroized on drop and redacted in `Debug`.
pub struct X25519SharedSecret(Zeroizing<[u8; X25519_SHARED_SECRET_BYTES]>);

impl X25519SharedSecret {
    /// Raw shared-secret bytes (the DH component of the PQXDH hybrid secret).
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; X25519_SHARED_SECRET_BYTES] {
        &self.0
    }
}

impl core::fmt::Debug for X25519SharedSecret {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("X25519SharedSecret(<redacted>)")
    }
}

/// X25519 keypair.
pub struct X25519Keypair {
    secret: X25519SecretKey,
    public: X25519PublicKey,
}

impl X25519Keypair {
    /// Keypair for an existing scalar.
    #[must_use]
    pub fn from_secret(secret: X25519SecretKey) -> Self {
        let public = secret.public_key();
        Self { secret, public }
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
        Ok(Self::from_secret(X25519SecretKey::generate(random)?))
    }

    /// Private half.
    #[must_use]
    pub fn secret_key(&self) -> &X25519SecretKey {
        &self.secret
    }

    /// Public half.
    #[must_use]
    pub fn public_key(&self) -> X25519PublicKey {
        self.public
    }
}

impl core::fmt::Debug for X25519Keypair {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("X25519Keypair")
            .field("public", &self.public)
            .finish_non_exhaustive()
    }
}

/// RFC 7748 X25519, rejecting the all-zero shared secret.
///
/// # Errors
///
/// [`V2CryptoError::X25519WeakPublicKey`] when `peer` is a low-order point.
pub fn diffie_hellman(
    secret: &X25519SecretKey,
    peer: &X25519PublicKey,
) -> Result<X25519SharedSecret, V2CryptoError> {
    let shared = x25519(*secret.as_bytes(), *peer.as_bytes());
    if shared == [0_u8; X25519_SHARED_SECRET_BYTES] {
        return Err(V2CryptoError::X25519WeakPublicKey);
    }
    Ok(X25519SharedSecret(Zeroizing::new(shared)))
}
