//! FSCP key/recovery-backup failure taxonomy — the pure half of
//! `products/fscp/ts/src/resilience.ts`.
//!
//! Scope boundary: this module carries the *classification* only, i.e. the three
//! ways a password or recovery backup can fail to open — AEAD authentication
//! (`aead_auth_failed`, the sole evidence about the password), KDF environment
//! failure (`kdf_failed`, no evidence about anything) and structural damage
//! (`malformed`, never an overwrite licence). The transport half of the TS module
//! (`withFscpRetry`, `FscpDeadline`, `sleep`, timers, and the network/HTTP failure
//! classification around `isNetworkError` / `isApiRequestError`) is deliberately
//! absent: retries and deadlines are transport behaviour owned by `flora-client`
//! (Stage 2A), while this crate is the I/O-free kernel and must not read a clock,
//! a timer or a socket (see the crate docs and `tools/check_fscp_purity.mjs`).
//!
//! The TS module also exposes `classifyTransportFailure`, which mixes both halves
//! (`FscpBackupErrorKind` plus `FscpTransportFailureClass`); only the
//! backup-error branch is in scope here, and it lives in the callers of
//! [`FscpBackupError::kind`].

use std::fmt;

/// Kind of a key/recovery-backup failure — byte-for-byte parity with the
/// `FscpBackupErrorKind` union in `products/fscp/ts/src/resilience.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpBackupErrorKind {
    /// Poly1305 tag mismatch: wrong password/phrase *or* corrupted ciphertext.
    /// The only kind that justifies asking the user for a password again.
    AeadAuthFailed,
    /// Argon2id did not run on this device (refused parameters, allocation).
    /// Says nothing about the password or the backup itself.
    KdfFailed,
    /// Structural problem: unparsable payload, unsupported shape, or a plaintext
    /// that no longer matches the outer epoch-set commitment.
    Malformed,
}

impl FscpBackupErrorKind {
    /// The frozen kind string used by the TS SoT and by telemetry.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AeadAuthFailed => "aead_auth_failed",
            Self::KdfFailed => "kdf_failed",
            Self::Malformed => "malformed",
        }
    }
}

impl fmt::Display for FscpBackupErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Typed key/recovery-backup failure.
///
/// The message is preserved verbatim from the TS SoT: consumers there still
/// classify by substring (`message.includes("Некорректный payload")`), so
/// [`kind`](Self::kind) is additive on top of the historical text, never instead
/// of it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct FscpBackupError {
    kind: FscpBackupErrorKind,
    message: String,
}

impl FscpBackupError {
    /// Fail with a kind and the SoT's message text.
    #[must_use]
    pub fn new(kind: FscpBackupErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    /// The frozen failure kind.
    #[must_use]
    pub const fn kind(&self) -> FscpBackupErrorKind {
        self.kind
    }

    /// The message text, identical to the TS SoT's `Error.message`.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_strings_are_frozen() {
        assert_eq!(
            FscpBackupErrorKind::AeadAuthFailed.as_str(),
            "aead_auth_failed"
        );
        assert_eq!(FscpBackupErrorKind::KdfFailed.as_str(), "kdf_failed");
        assert_eq!(FscpBackupErrorKind::Malformed.as_str(), "malformed");
    }

    #[test]
    fn error_carries_kind_and_message() {
        let error = FscpBackupError::new(
            FscpBackupErrorKind::Malformed,
            "Некорректный payload key-backup.",
        );
        assert_eq!(error.kind(), FscpBackupErrorKind::Malformed);
        assert_eq!(error.message(), "Некорректный payload key-backup.");
        assert_eq!(error.to_string(), "Некорректный payload key-backup.");
    }

    #[test]
    fn error_is_a_std_error() {
        let error: &dyn std::error::Error = &FscpBackupError::new(
            FscpBackupErrorKind::KdfFailed,
            "KDF резервной копии не выполнен: pwhash: parameters outside the Argon2id13 contract",
        );
        assert!(
            error
                .to_string()
                .contains("KDF резервной копии не выполнен")
        );
    }
}
