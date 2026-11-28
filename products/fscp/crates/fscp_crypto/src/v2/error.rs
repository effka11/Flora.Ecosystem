//! Typed failures of the FCS-2 primitive layer.
//!
//! The layer is I/O-free, so every failure is a value-level cause: a malformed
//! length, a low-order X25519 point, an invalid ML-KEM-768 encapsulation key, a
//! KDF expansion failure or a refused entropy source.

/// Failure of an FCS-2 primitive (`fscp_v2.md` §2).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum V2CryptoError {
    /// A fixed-size input had an unexpected length.
    #[error("{context}: expected {expected} bytes, got {actual}")]
    Length {
        /// Logical field name, e.g. `"ml-kem-768 ciphertext"`.
        context: &'static str,
        /// Required length in bytes.
        expected: usize,
        /// Observed length in bytes.
        actual: usize,
    },
    /// X25519 produced the all-zero shared secret (low-order peer point).
    #[error("x25519: peer public key is a low-order point (all-zero shared secret)")]
    X25519WeakPublicKey,
    /// The ML-KEM-768 encapsulation key is not a valid FIPS 203 encoding.
    #[error("ml-kem-768: invalid encapsulation key encoding")]
    MlKemEncapsulationKey,
    /// HKDF expansion failed: the `info` or output length exceeds RFC 5869 limits.
    #[error("hkdf: expansion failed")]
    KdfExpand,
    /// HMAC-SHA-256 key initialization failed (defensive; a 32-byte key never does).
    #[error("hmac: chain key initialization failed")]
    HmacKey,
    /// The host-supplied CSPRNG refused to produce bytes.
    #[error("random: entropy source failed")]
    RandomSource,
    /// XChaCha20-Poly1305 authentication failed (tag, AAD or plaintext mismatch).
    #[error("aead: authentication failed")]
    AeadAuthentication,
    /// Argon2id parameters are absent, downgraded or rejected by the crate.
    #[error("argon2id: {0}")]
    KdfParameters(&'static str),
    /// A secretstream chunk is malformed or failed authentication.
    #[error("secretstream: {0}")]
    SecretStream(&'static str),
}
