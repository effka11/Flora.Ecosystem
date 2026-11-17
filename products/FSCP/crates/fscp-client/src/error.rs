//! Typed errors of the FSCP client envelope surface.
//!
//! The client performs no I/O and reads no ambient clock or RNG, so every failure
//! is a value-level cause. Decryption failures carry the frozen
//! [`FscpDecryptFailureCategory`] so the session FSM (P2-F2b) can decide whether a
//! failure is attributable to the sender/transport or is evidence of a key
//! mismatch — the same split the TypeScript SoT encodes in `FscpDecryptError`.

use std::fmt;

/// Failure categories of wire decryption, byte-for-byte parity with the
/// `FscpDecryptFailureCategory` union in `products/FSCP/ts/src/envelope.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpDecryptFailureCategory {
    /// Wire does not start with `fscp1:`.
    NotFscpWire,
    /// Wire is not `fscp1:base64url(JSON)` with a `recipients` array.
    MalformedEnvelope,
    /// Envelope has no signing public key (downgrade to unsigned legacy).
    SignatureMissing,
    /// The detached Ed25519 signature did not verify.
    SignatureInvalid,
    /// No RKE row is addressed to the viewing user.
    NoRecipientEntry,
    /// The recipient key envelope did not unwrap (key mismatch or tampering).
    RkeUnwrapFailed,
    /// The message body AEAD did not decrypt (key/AAD mismatch or tampering).
    BodyDecryptFailed,
    /// The decrypted body is not a valid message plaintext.
    MalformedPlaintext,
}

impl FscpDecryptFailureCategory {
    /// The frozen category string carried on [`FscpDecryptError`].
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotFscpWire => "not_fscp_wire",
            Self::MalformedEnvelope => "malformed_envelope",
            Self::SignatureMissing => "signature_missing",
            Self::SignatureInvalid => "signature_invalid",
            Self::NoRecipientEntry => "no_recipient_entry",
            Self::RkeUnwrapFailed => "rke_unwrap_failed",
            Self::BodyDecryptFailed => "body_decrypt_failed",
            Self::MalformedPlaintext => "malformed_plaintext",
        }
    }
}

impl fmt::Display for FscpDecryptFailureCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Decryption failure with a category, parity with the TS `FscpDecryptError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpDecryptError {
    category: FscpDecryptFailureCategory,
    message: String,
}

impl FscpDecryptError {
    /// Fail closed with a category and a human-readable message.
    #[must_use]
    pub fn new(category: FscpDecryptFailureCategory, message: impl Into<String>) -> Self {
        Self {
            category,
            message: message.into(),
        }
    }

    /// The frozen failure category.
    #[must_use]
    pub const fn category(&self) -> FscpDecryptFailureCategory {
        self.category
    }
}

impl fmt::Display for FscpDecryptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FscpDecryptError {}

/// `fscpDecryptFailureCategory` parity: a foreign error maps to `malformed_envelope`,
/// while an [`FscpDecryptError`] reports its own category.
#[must_use]
pub fn fscp_decrypt_failure_category(
    error: &(dyn std::error::Error + 'static),
) -> FscpDecryptFailureCategory {
    error
        .downcast_ref::<FscpDecryptError>()
        .map(FscpDecryptError::category)
        .unwrap_or(FscpDecryptFailureCategory::MalformedEnvelope)
}

/// Failure building an FSCP wire envelope.
#[derive(Debug, thiserror::Error)]
pub enum EnvelopeBuildError {
    /// `senderSigningPrivateKey` is too short to yield an Ed25519 seed.
    #[error("fscp: senderSigningPrivateKey must be at least 32 bytes")]
    SigningKeyTooShort,
    /// A portable crypto primitive refused the input.
    #[error("fscp: crypto primitive failed: {0}")]
    Crypto(#[from] fscp_crypto::CryptoError),
    /// A recipient key envelope operation failed.
    #[error("fscp: RKE failed: {0}")]
    Rke(#[from] fscp_crypto::rke::RkeError),
    /// Plaintext/envelope JSON serialization failed.
    #[error("fscp: serialization failed: {0}")]
    Serialize(#[from] serde_json::Error),
}

/// Failure normalising a message plaintext (`normalizeFscpMessagePlaintext`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Неверный plaintext сообщения.")]
pub struct PlaintextError;
