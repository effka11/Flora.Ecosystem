//! Transport failure typing and classification.
//!
//! This is the transport half of `products/fscp/ts/src/resilience.ts`
//! (`classifyTransportFailure`, `isNetworkError`, `isApiRequestError`). The other half — the
//! key/recovery-backup taxonomy (`aead_auth_failed` / `kdf_failed` / `malformed`) — stays in
//! the I/O-free kernel (`fscp-client::resilience`) and is never re-exported from here: the
//! core has no FSCP dependency (`next_architecture.md` §8.1).
//!
//! `wrong_password` therefore has no variant in [`TransportFailureClass`]: whether an AEAD tag
//! mismatch is worth asking for a password again is a domain decision made by the caller that
//! owns the backup format, not by the transport core.

use std::fmt;

/// A transport failure as produced by a [`Transport`](crate::Transport) adapter.
///
/// Adapters translate their platform error into exactly one of these variants, so the core can
/// classify without knowing the platform. The enum is non-exhaustive: adapters of new platforms
/// may need a new cause, and that is an additive change.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TransportError {
    /// The connection could not be established, or the body read failed at the network layer.
    #[error("network transport failure")]
    Network,
    /// The attempt ran past the caller's deadline; the server state stays unknown.
    #[error("transport deadline exceeded")]
    Deadline,
    /// The server answered with an HTTP status the stream cannot use.
    #[error("unexpected HTTP status {status}")]
    Status {
        /// HTTP status code of the response.
        status: u16,
    },
    /// The server answered with a body that is not a well-formed event stream.
    #[error("malformed event stream")]
    Protocol,
}

impl TransportError {
    /// A [`TransportError::Status`] for `status`.
    #[must_use]
    pub const fn status(status: u16) -> Self {
        Self::Status { status }
    }
}

/// How a transport failure should be treated by the caller.
///
/// Mirrors the transport subset of `FscpTransportFailureClass`: the `wrong_password` member of
/// the TS union is domain-only and is not representable here. The vocabulary is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransportFailureClass {
    /// Network blip, server hiccup or exhausted deadline — retry, never blame the user.
    Transient,
    /// The resource genuinely does not exist (HTTP 404) — retrying cannot help.
    NotFound,
    /// Everything else, including anything unrecognised — do not retry what we cannot explain.
    Permanent,
}

impl TransportFailureClass {
    /// Whether the failure justifies another attempt.
    #[must_use]
    pub const fn is_transient(self) -> bool {
        matches!(self, Self::Transient)
    }

    /// Stable machine-readable label, as used by telemetry.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Transient => "transient",
            Self::NotFound => "not_found",
            Self::Permanent => "permanent",
        }
    }
}

impl fmt::Display for TransportFailureClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Classify a transport failure into the retry decision the caller needs.
///
/// Port of the transport half of `classifyTransportFailure` in
/// `products/fscp/ts/src/resilience.ts`:
///
/// - a deadline and a network failure are `transient` (server state unknown);
/// - `404` is `not_found`;
/// - `408` / `425` / `429` and every `5xx` are `transient`;
/// - any other status and a malformed stream are `permanent`.
#[must_use]
pub fn classify(error: &TransportError) -> TransportFailureClass {
    match error {
        TransportError::Network | TransportError::Deadline => TransportFailureClass::Transient,
        TransportError::Status { status } => classify_status(*status),
        TransportError::Protocol => TransportFailureClass::Permanent,
    }
}

const fn classify_status(status: u16) -> TransportFailureClass {
    match status {
        404 => TransportFailureClass::NotFound,
        408 | 425 | 429 => TransportFailureClass::Transient,
        s if s >= 500 => TransportFailureClass::Transient,
        _ => TransportFailureClass::Permanent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_and_deadline_are_transient() {
        assert_eq!(
            classify(&TransportError::Network),
            TransportFailureClass::Transient
        );
        assert_eq!(
            classify(&TransportError::Deadline),
            TransportFailureClass::Transient
        );
    }

    #[test]
    fn missing_resource_is_not_found() {
        assert_eq!(
            classify(&TransportError::status(404)),
            TransportFailureClass::NotFound
        );
    }

    #[test]
    fn retryable_statuses_are_transient() {
        for status in [408, 425, 429, 500, 502, 503, 504, 599] {
            assert_eq!(
                classify(&TransportError::status(status)),
                TransportFailureClass::Transient,
                "{status}"
            );
        }
    }

    #[test]
    fn client_errors_are_permanent() {
        for status in [400, 401, 403, 409, 422, 426] {
            assert_eq!(
                classify(&TransportError::status(status)),
                TransportFailureClass::Permanent,
                "{status}"
            );
        }
    }

    #[test]
    fn malformed_stream_is_permanent() {
        assert_eq!(
            classify(&TransportError::Protocol),
            TransportFailureClass::Permanent
        );
    }

    #[test]
    fn only_transient_is_retryable() {
        assert!(TransportFailureClass::Transient.is_transient());
        assert!(!TransportFailureClass::NotFound.is_transient());
        assert!(!TransportFailureClass::Permanent.is_transient());
    }

    #[test]
    fn class_labels_are_stable() {
        assert_eq!(TransportFailureClass::Transient.as_str(), "transient");
        assert_eq!(TransportFailureClass::NotFound.as_str(), "not_found");
        assert_eq!(TransportFailureClass::Permanent.as_str(), "permanent");
        assert_eq!(TransportFailureClass::Permanent.to_string(), "permanent");
    }

    #[test]
    fn status_error_carries_the_code_in_its_message() {
        let error = TransportError::status(503);
        assert_eq!(error.to_string(), "unexpected HTTP status 503");
    }
}
