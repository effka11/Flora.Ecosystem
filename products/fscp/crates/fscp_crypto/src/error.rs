//! Typed errors of the portable FSCP primitive layer.
//!
//! The layer performs no I/O, so every failure is a value-level cause: a length
//! mismatch, a rejected encoding, a failed authentication tag or a refused
//! entropy source. Later plan parts (RKE, franking) map these onto their own
//! domain errors instead of re-deriving them.

/// Failure of a portable FSCP primitive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CryptoError {
    /// Input is not canonical, unpadded base64url.
    #[error("base64url: input is not canonical unpadded base64url")]
    Base64Url,
    /// A fixed-size input had an unexpected length.
    #[error("{context}: expected {expected} bytes, got {actual}")]
    Length {
        /// Logical field name, e.g. `"x25519 secret key"`.
        context: &'static str,
        /// Required length in bytes.
        expected: usize,
        /// Observed length in bytes.
        actual: usize,
    },
    /// X25519 produced the all-zero shared secret (low-order peer point).
    #[error("x25519: peer public key is a low-order point (all-zero shared secret)")]
    X25519WeakPublicKey,
    /// Ed25519 keypair bytes are not `seed ‖ public` of one key.
    #[error("ed25519: keypair bytes are not seed followed by the matching public key")]
    Ed25519Keypair,
    /// Ed25519 detached signature verification failed.
    #[error("ed25519: detached signature verification failed")]
    Ed25519Verification,
    /// AEAD authentication failed.
    #[error("aead: authentication failed")]
    AeadAuthentication,
    /// AEAD encryption failed.
    #[error("aead: encryption failed")]
    AeadEncryption,
    /// Argon2id parameters are outside the libsodium `crypto_pwhash` contract.
    #[error("pwhash: parameters outside the Argon2id13 contract")]
    PwhashParameters,
    /// Argon2id derivation failed (internal allocation).
    #[error("pwhash: Argon2id derivation failed")]
    PwhashDerivation,
    /// The host-provided CSPRNG refused to produce bytes.
    #[error("random: entropy source failed")]
    RandomSource,
}
