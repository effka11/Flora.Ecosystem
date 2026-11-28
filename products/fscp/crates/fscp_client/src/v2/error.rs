//! Typed failures of the FCS-2 client core.
//!
//! The crate is I/O-free: every failure is a value-level cause. Bundle
//! verification delegates to the single `fscp_core` hybrid verifier and only
//! wraps its message.

use fscp_core::v2::{EnvelopeErrorV2, MessagePlaintextErrorV2, PlaintextPadErrorV2};
use fscp_crypto::v2::V2CryptoError;

/// Failure of PQXDH derivation or bundle material selection (`fscp_v2.md` §4).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PqxdhError {
    /// A primitive rejected its input.
    #[error(transparent)]
    Crypto(#[from] V2CryptoError),
    /// The active device bundle failed signature/binding verification.
    #[error("pqxdh: device bundle rejected: {0}")]
    BundleRejected(String),
    /// A field is missing or malformed after the bundle signature verified.
    #[error("pqxdh: device bundle field `{0}` is missing or malformed")]
    BundleField(&'static str),
    /// The bundle does not describe the expected user/device/epoch.
    #[error("pqxdh: device bundle does not match the expected user, device, deviceKeyId or epoch")]
    BundleExpectationMismatch,
    /// The handshake references a one-time pre-key that is not in the signed bundle.
    #[error("pqxdh: one-time pre-key is not part of the signed bundle")]
    OneTimePreKeyUnavailable,
    /// `handshake.recipientDeviceKeyId` is not this device.
    #[error("pqxdh: handshake recipientDeviceKeyId does not match this device")]
    RecipientDeviceKeyMismatch,
    /// `handshake.recipientSignedPreKeyId` is not this device's signed pre-key.
    #[error("pqxdh: handshake recipientSignedPreKeyId does not match the signed pre-key")]
    SignedPreKeyMismatch,
    /// `handshake.recipientOneTimePreKeyId` and the local one-time pre-key disagree.
    #[error("pqxdh: handshake recipientOneTimePreKeyId does not match the local one-time pre-key")]
    OneTimePreKeyMismatch,
    /// The recomputed `sessionId` differs from `handshake.sessionIdBase64Url`.
    #[error("pqxdh: handshake sessionId does not match the derived PQXDH transcript")]
    SessionIdMismatch,
    /// `sessionId` derivation failed (defensive; the transcript is 32 bytes).
    #[error("pqxdh: sessionId derivation failed")]
    SessionIdDerivation,
    /// A transcript field exceeds the `u16` length prefix.
    #[error("pqxdh: transcript field exceeds the u16 length prefix")]
    TranscriptFieldTooLong,
}

/// Failure of the Double Ratchet state machine (`fscp_v2.md` §5).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RatchetError {
    /// A primitive rejected its input.
    #[error(transparent)]
    Crypto(#[from] V2CryptoError),
    /// The header belongs to another session.
    #[error("ratchet: header sessionId does not match this session")]
    SessionIdMismatch,
    /// The message position was already consumed; drop it idempotently.
    #[error("ratchet: duplicate or stale message position")]
    Duplicate,
    /// The responder has not derived a sending chain yet.
    #[error("ratchet: sending chain is not ready")]
    SendingChainNotReady,
    /// A receiving chain is required but absent.
    #[error("ratchet: receiving chain is not ready")]
    ReceivingChainNotReady,
    /// The message counter would overflow `u32`.
    #[error("ratchet: message counter overflow")]
    MessageNumberOverflow,
    /// Skipped-key or forward-jump limit (`ratchet_limit_exceeded`).
    #[error("ratchet: skipped-key or forward-jump limit exceeded")]
    RatchetLimitExceeded,
    /// Outgoing messages are paused after `compromised_local`.
    #[error("ratchet: session is compromised_local; outgoing messages are paused")]
    SessionCompromised,
}

/// Failure of DM envelope build/open (`fscp_v2.md` §6, §8).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum EnvelopeError {
    /// Structural or recipient-policy failure from `fscp_core::v2`.
    #[error(transparent)]
    Core(#[from] EnvelopeErrorV2),
    /// A primitive rejected its input.
    #[error(transparent)]
    Crypto(#[from] V2CryptoError),
    /// The ratchet rejected the position (duplicates are mapped to
    /// [`Self::Duplicate`] before this variant).
    #[error(transparent)]
    Ratchet(#[from] RatchetError),
    /// §6.2 padding is absent or non-canonical.
    #[error(transparent)]
    Padding(#[from] PlaintextPadErrorV2),
    /// §6.2 plaintext block/replyTo/franking rules failed.
    #[error(transparent)]
    Plaintext(#[from] MessagePlaintextErrorV2),
    /// The plaintext is not a JSON object and cannot be padded.
    #[error("envelope: plaintext must be a JSON object")]
    PlaintextNotObject,
    /// `createdAt` is not `YYYY-MM-DDTHH:MM:SS.sssZ`.
    #[error("envelope: createdAt is not the exact §8 form")]
    InvalidCreatedAt,
    /// No `recipients[]` entry belongs to this device.
    #[error("envelope: no recipient entry for this device")]
    RecipientNotFound,
    /// More than one `recipients[]` entry claims this device.
    #[error("envelope: duplicate recipient entries for this device")]
    RecipientAmbiguous,
    /// `handshake.recipientDeviceKeyId` is not the entry's device key id.
    #[error("envelope: handshake names a different device key")]
    HandshakeDeviceKeyMismatch,
    /// `handshake` presence and `senderDeviceKeyBundle` disagree (§6.1).
    #[error("envelope: handshake presence and senderDeviceKeyBundle disagree")]
    HandshakeBundleMismatch,
    /// The message position was already consumed; drop it idempotently.
    #[error("envelope: duplicate or stale message position")]
    Duplicate,
    /// No local session for this `sessionId` and no handshake (§5.4).
    #[error("envelope: unknown session without a handshake")]
    UnknownSession,
    /// The injected signer refused the preimage.
    #[error("envelope: signer: {0}")]
    Signer(String),
    /// The unwrapped body key is not 32 bytes.
    #[error("envelope: body key must be 32 bytes after unwrap")]
    BodyKeyLength,
}

impl EnvelopeError {
    /// Stable spec-facing code (`messaging.e2e.wire.*` without the prefix).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Core(error) => error.code(),
            Self::Padding(error) => error.code(),
            Self::Duplicate => "duplicate",
            Self::UnknownSession => "key_mismatch_suspect",
            Self::RecipientNotFound | Self::RecipientAmbiguous => "envelope_rejected",
            Self::HandshakeDeviceKeyMismatch | Self::HandshakeBundleMismatch => "envelope_rejected",
            Self::Crypto(_) | Self::Ratchet(_) | Self::BodyKeyLength => "envelope_rejected",
            Self::PlaintextNotObject | Self::InvalidCreatedAt => "malformed_envelope",
            Self::Plaintext(error) => error.code(),
            Self::Signer(_) => "envelope_rejected",
        }
    }
}

/// Failure of safety number v2 (`fscp_v2.md` §9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SafetyNumberError {
    /// An identity ML-DSA-65 public key is not 1952 bytes.
    #[error("safety number: ML-DSA-65 public key must be 1952 bytes")]
    MlDsaKeyLength,
    /// Both identities carry identical signing keys, so ordering is ambiguous.
    #[error("safety number: both identities carry identical signing keys")]
    IdenticalSigningKeys,
}

/// Failure of replay/freshness classification (`fscp_v2.md` §5.3/§7.7).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ReplayError {
    /// `createdAt` is not the exact §8 form.
    #[error(transparent)]
    Envelope(#[from] EnvelopeErrorV2),
}

/// Failure of the §10.1 ratchet-state JSON shape.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum StateBackupError {
    /// A field is missing, non-canonical or malformed.
    #[error("ratchet state backup: {0}")]
    Malformed(&'static str),
    /// A primitive rejected its input.
    #[error(transparent)]
    Crypto(#[from] V2CryptoError),
    /// The ratchet rejected the restored state.
    #[error(transparent)]
    Ratchet(#[from] RatchetError),
    /// `dhSelfPublic` does not derive from `dhSelfPrivate`.
    #[error("ratchet state backup: dhSelfPublic does not derive from dhSelfPrivate")]
    SelfKeyMismatch,
    /// The encoded `ratchetStateBase64Url` exceeds 96 KiB (§10.1/§18).
    #[error("ratchet state backup: encoded state exceeds 96 KiB")]
    TooLarge,
}
