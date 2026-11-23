//! X25519 — device agreement keys (`crypto_box_keypair`, `crypto_scalarmult`).
//!
//! Scalars are clamped exactly like libsodium: the byte-oriented
//! `x25519_dalek::x25519` applies the RFC 7748 clamp, and [`scalarmult_base`]
//! multiplies the base point u = 9. `x25519()` itself propagates an all-zero
//! result for low-order peer points; this layer rejects it, which is the `-1`
//! return of libsodium's `crypto_scalarmult` for attacker-controlled points.

use x25519_dalek::{X25519_BASEPOINT_BYTES, x25519};
use zeroize::Zeroizing;

use crate::base64url;
use crate::error::CryptoError;
use crate::random::{SecureRandom, random_bytes};

/// `crypto_box_SECRETKEYBYTES` / `crypto_scalarmult_SCALARBYTES`.
pub const X25519_SECRET_KEY_BYTES: usize = 32;
/// `crypto_box_PUBLICKEYBYTES` / `crypto_scalarmult_BYTES`.
pub const X25519_PUBLIC_KEY_BYTES: usize = 32;
/// `crypto_scalarmult_BYTES` — a shared secret is one u-coordinate.
pub const X25519_SHARED_SECRET_BYTES: usize = 32;

/// X25519 private scalar; zeroized on drop and redacted in `Debug`.
pub struct X25519SecretKey(Zeroizing<[u8; X25519_SECRET_KEY_BYTES]>);

impl X25519SecretKey {
    /// Wrap an existing scalar (the client key store persists exactly these bytes).
    #[must_use]
    pub fn from_bytes(bytes: [u8; X25519_SECRET_KEY_BYTES]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// Wrap an existing scalar, rejecting every other length.
    ///
    /// # Errors
    ///
    /// [`CryptoError::Length`] unless `bytes` is exactly 32 bytes long.
    pub fn from_slice(bytes: &[u8]) -> Result<Self, CryptoError> {
        let array: [u8; X25519_SECRET_KEY_BYTES] =
            bytes.try_into().map_err(|_| CryptoError::Length {
                context: "x25519 secret key",
                expected: X25519_SECRET_KEY_BYTES,
                actual: bytes.len(),
            })?;
        Ok(Self::from_bytes(array))
    }

    /// Raw scalar bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; X25519_SECRET_KEY_BYTES] {
        &self.0
    }

    /// `crypto_scalarmult_base` — the published agreement public key.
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

/// X25519 public key (Montgomery u-coordinate); public data, safe to log.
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
    /// [`CryptoError::Length`] unless `bytes` is exactly 32 bytes long.
    pub fn from_slice(bytes: &[u8]) -> Result<Self, CryptoError> {
        let array: [u8; X25519_PUBLIC_KEY_BYTES] =
            bytes.try_into().map_err(|_| CryptoError::Length {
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
        write!(f, "X25519PublicKey({})", base64url::encode(&self.0))
    }
}

/// X25519 shared secret; zeroized on drop and redacted in `Debug`.
pub struct X25519SharedSecret(Zeroizing<[u8; X25519_SHARED_SECRET_BYTES]>);

impl X25519SharedSecret {
    /// Raw shared-secret bytes (HKDF input for the RKE layer).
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

/// Agreement keypair.
pub struct X25519Keypair {
    secret: X25519SecretKey,
    public: X25519PublicKey,
}

impl X25519Keypair {
    /// Keypair for an existing scalar (restored backup or server-issued material).
    #[must_use]
    pub fn from_secret(secret: X25519SecretKey) -> Self {
        let public = secret.public_key();
        Self { secret, public }
    }

    /// Fresh keypair: 32 bytes from the host CSPRNG, as `crypto_box_keypair`.
    ///
    /// # Errors
    ///
    /// [`CryptoError::RandomSource`] when the host source fails.
    pub fn generate<R>(random: &mut R) -> Result<Self, CryptoError>
    where
        R: SecureRandom + ?Sized,
    {
        let bytes = random_bytes::<X25519_SECRET_KEY_BYTES, R>(random)?;
        Ok(Self::from_secret(X25519SecretKey::from_bytes(bytes)))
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

/// libsodium `crypto_scalarmult_base`.
#[must_use]
pub fn scalarmult_base(secret: &X25519SecretKey) -> X25519PublicKey {
    secret.public_key()
}

/// libsodium `crypto_scalarmult`.
///
/// # Errors
///
/// [`CryptoError::X25519WeakPublicKey`] when the peer point is low-order and the
/// shared secret is all zero.
pub fn scalarmult(
    secret: &X25519SecretKey,
    peer: &X25519PublicKey,
) -> Result<X25519SharedSecret, CryptoError> {
    let shared = x25519(*secret.as_bytes(), *peer.as_bytes());
    if shared == [0_u8; X25519_SHARED_SECRET_BYTES] {
        return Err(CryptoError::X25519WeakPublicKey);
    }
    Ok(X25519SharedSecret(Zeroizing::new(shared)))
}
