//! Typed failures of the FCS-2 client core.
//!
//! The crate is I/O-free: every failure is a value-level cause. Bundle
//! verification delegates to the single `fscp_core` hybrid verifier and only
//! wraps its message.

use fscp_core::v2::{BackupErrorV2, EnvelopeErrorV2, MessagePlaintextErrorV2, PlaintextPadErrorV2};
use fscp_crypto::v2::V2CryptoError;
use uuid::Uuid;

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

/// Failure of key-backup/Recovery v2 build and seal (`fscp_v2.md` §10.1–§10.2).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BackupSealError {
    /// The assembled plaintext violates §10.1 (shape, binding or a D62 limit).
    #[error(transparent)]
    Plaintext(#[from] BackupErrorV2),
    /// A primitive rejected its input (KDF parameters or encryption).
    #[error(transparent)]
    Crypto(#[from] V2CryptoError),
    /// A build input is missing or malformed.
    #[error("backup seal: {0}")]
    Malformed(&'static str),
    /// A session record is filed under an epoch that is not its own-direction
    /// epoch (§10.1: locally initiated ⇒ `initiatorKeyEpochId`, peer-initiated
    /// ⇒ `responderKeyEpochId`).
    #[error("backup seal: session {session} does not bind epoch {key_epoch_id}")]
    SessionEpochMismatch {
        /// Enclosing `keyEpochs[].keyEpochId`.
        key_epoch_id: String,
        /// `sessionIdBase64Url` of the offending record.
        session: String,
    },
    /// The canonical outer record exceeds `FSCP_V2_MAX_BACKUP_BYTES` (§10.1).
    #[error("backup seal: outer record exceeds 12 MiB")]
    TooLarge,
}

/// Failure of key-backup/Recovery v2 open (`fscp_v2.md` §10.1–§10.2, §16).
///
/// [`Self::is_decrypt_failure`] is the UI classifier: a v1 backup, a wrong
/// passphrase/phrase, a tampered record and a broken plaintext all map to the
/// exact §16 text `Не удалось расшифровать`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BackupOpenError {
    /// `version`/`backupFormatVersion` is not 2 (v1 records land here).
    #[error("backup open: only version 2 is accepted")]
    UnsupportedVersion,
    /// KDF/AEAD metadata is absent, downgraded or below the §10 minimums.
    #[error("backup open: kdf/aead metadata not allowed ({0})")]
    KdfNotAllowed(&'static str),
    /// AEAD authentication failed (wrong secret or tampered bytes).
    #[error("backup open: authentication failed")]
    Decrypt,
    /// A field is missing, extra or malformed.
    #[error("backup open: {0}")]
    Malformed(&'static str),
    /// The outer and plaintext `primaryKeyEpochId` disagree, or the record does
    /// not belong to the epoch the caller is operating on.
    #[error("backup open: primaryKeyEpochId mismatch")]
    EpochMismatch,
    /// A commitment/manifest field does not match the authenticated plaintext.
    #[error("backup open: manifest mismatch ({0})")]
    ManifestMismatch(&'static str),
    /// The record belongs to another user.
    #[error("backup open: record belongs to another user")]
    UserMismatch,
    /// The record revision differs from the one the caller expected.
    #[error("backup open: expected revision {expected}, found {found}")]
    RevisionMismatch {
        /// Expected `backupRevision`/`recoveryRevision`.
        expected: u64,
        /// Revision in the record.
        found: u64,
    },
    /// A §10.1/D62 limit is exceeded.
    #[error("backup open: limit exceeded ({0})")]
    Limit(&'static str),
    /// A primitive rejected its input.
    #[error(transparent)]
    Crypto(#[from] V2CryptoError),
}

impl BackupOpenError {
    /// Whether the UI must show the exact §16 decrypt text.
    #[must_use]
    pub fn is_decrypt_failure(&self) -> bool {
        !matches!(
            self,
            Self::UserMismatch | Self::RevisionMismatch { .. } | Self::EpochMismatch
        )
    }
}

impl From<BackupErrorV2> for BackupOpenError {
    fn from(error: BackupErrorV2) -> Self {
        match error {
            BackupErrorV2::UnsupportedVersion => Self::UnsupportedVersion,
            BackupErrorV2::KdfNotAllowed(field) => Self::KdfNotAllowed(field),
            BackupErrorV2::WordlistAadMismatch(field) => Self::ManifestMismatch(field),
            BackupErrorV2::ManifestMismatch(field) => Self::ManifestMismatch(field),
            BackupErrorV2::MalformedPlaintext(field) => Self::Malformed(field),
            BackupErrorV2::TooLarge(field) => Self::Limit(field),
            // `BackupErrorV2` is `#[non_exhaustive]`: an unknown future variant
            // fails closed as a malformed record instead of being accepted.
            _ => Self::Malformed("backup"),
        }
    }
}

/// Failure of the D22/D26/D35 revision pin, watermark and CAS decisions.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BackupSyncError {
    /// A record revision is below the pinned client watermark (D22).
    #[error("backup sync: {field} {found} is below the pinned {pinned}")]
    RevisionBelowPin {
        /// `backupRevision`/`recoveryRevision`/`epochSetRevision`.
        field: &'static str,
        /// Pinned value.
        pinned: u64,
        /// Observed value.
        found: u64,
    },
    /// A record revision is below the server watermark (D26).
    #[error("backup sync: revision {found} is below the server watermark {watermark}")]
    RevisionBelowWatermark {
        /// Server watermark.
        watermark: u64,
        /// Observed revision.
        found: u64,
    },
    /// The record belongs to a primary epoch that is not the current one.
    #[error("backup sync: record primary epoch is not the current primary epoch")]
    EpochMismatch,
    /// The write is not `stored + 1` (CAS, §10.1/§10.2).
    #[error("backup sync: revision {candidate} is not stored({stored}) + 1")]
    RevisionConflict {
        /// Stored revision (`0` when none).
        stored: u64,
        /// Candidate revision.
        candidate: u64,
    },
}

/// Failure of the D44 merge of a local and a server backup plaintext.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BackupMergeError {
    /// A plaintext is structurally malformed (limits are checked separately).
    #[error(transparent)]
    Plaintext(#[from] BackupErrorV2),
    /// A field required for merge decisions is missing.
    #[error("backup merge: {0}")]
    Malformed(&'static str),
    /// `primaryKeyEpochId` is not the authorized (current) primary epoch.
    #[error("backup merge: primaryKeyEpochId is not the authorized primary epoch")]
    EpochMismatch,
    /// A duplicate `keyEpochId` carries different material (`merge_conflict`).
    #[error("backup merge: epoch {key_epoch_id} conflicts on {field}")]
    Conflict {
        /// `keyEpochId` whose copies disagree.
        key_epoch_id: String,
        /// Offending field (`status`, `rootKeyBase64Url`, identity half).
        field: &'static str,
    },
}

/// Failure of the D62/D66 budget/prune planner.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BackupBudgetError {
    /// The plaintext is structurally malformed.
    #[error(transparent)]
    Plaintext(#[from] BackupErrorV2),
    /// A field required for pruning is missing or malformed.
    #[error("backup budget: {0}")]
    Malformed(&'static str),
}

/// Failure of the recovery phrase surface (`fscp_v2.md` §10.2).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RecoveryPhraseError {
    /// The phrase is empty after normalization.
    #[error("recovery phrase: empty")]
    Empty,
    /// The phrase does not have 24 words.
    #[error("recovery phrase: expected 24 words")]
    WordCount,
    /// A word is not in `flora-recovery-en-v2`.
    #[error("recovery phrase: word `{0}` is not in the wordlist")]
    UnknownWord(String),
    /// The BIP39 checksum byte does not match the entropy.
    #[error("recovery phrase: checksum mismatch")]
    Checksum,
    /// The entropy source failed.
    #[error(transparent)]
    Crypto(#[from] V2CryptoError),
}

/// Failure of the `unlock-complete.v2` assembly (§10.3).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum UnlockCompleteError {
    /// The backup record or plaintext is malformed.
    #[error(transparent)]
    Backup(#[from] BackupOpenError),
    /// The backup plaintext violates §10.1.
    #[error(transparent)]
    Plaintext(#[from] BackupErrorV2),
    /// A field required for the payload is missing or malformed.
    #[error("unlock-complete: {0}")]
    Malformed(&'static str),
    /// `recoveredKeyEpochIds` is empty or names an epoch absent from the backup.
    #[error("unlock-complete: recovered epoch set is empty or not contained in the backup")]
    RecoveredEpochs,
    /// The signer refused or returned a malformed half.
    #[error("unlock-complete: signer: {0}")]
    Signer(String),
    /// The claimed payload is not the one the outer `keyBackup` and the
    /// plaintext produce (`manifest_mismatch` / `epoch_mismatch`).
    #[error("unlock-complete: signed payload does not bind the outer keyBackup")]
    BackupBinding,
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

/// Failure of an approve v2 record (§3.4, D30).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum DeviceApproveError {
    /// A field is missing, non-canonical or malformed.
    #[error("device approve: malformed `{0}`")]
    Malformed(&'static str),
    /// The hybrid approve signature did not verify.
    #[error("device approve: signature rejected: {0}")]
    SignatureRejected(String),
    /// The approving device is not `active` in the target's epoch.
    #[error("device approve: the approving device is not active in this epoch")]
    ApproverNotActive,
    /// The approving device is registered in another epoch.
    #[error("device approve: the approving device belongs to another epoch")]
    ApproverEpochMismatch,
    /// A device cannot approve itself.
    #[error("device approve: a device cannot approve itself")]
    ApproverIsTarget,
    /// The record names a device other than the registry binding provided.
    #[error("device approve: record names another approving device")]
    ApproverMismatch,
    /// `newDeviceKeyId` is not the UUIDv5 derivation of user/device/epoch.
    #[error("device approve: newDeviceKeyId does not match the UUIDv5 derivation")]
    KeyIdDerivation,
    /// The record does not cover the pending bundle's security fields.
    #[error("device approve: record does not cover `{0}`")]
    TargetMismatch(&'static str),
    /// The host signer failed or returned a malformed half.
    #[error("device approve: signer failed: {0}")]
    Signer(String),
}

impl DeviceApproveError {
    /// Stable client-facing reason code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Signer(_) => "device_approve_signer_failed",
            Self::Malformed(_) => "device_approve_malformed",
            _ => "device_approve_rejected",
        }
    }
}

/// Failure of the §10.4 device-to-device recovery.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum D2dRecoveryError {
    /// Device-to-device recovery does not apply; offer the recovery phrase.
    #[error("d2d: recovery phrase only ({})", .0.code())]
    RecoveryPhraseOnly(crate::v2::d2d::D2dRecoveryPhraseReasonV2),
    /// Structural envelope rejection (`recover_key_envelope_invalid`, 400).
    #[error("d2d: invalid envelope `{0}`")]
    EnvelopeInvalid(&'static str),
    /// Structural envelope rejection with a dynamic detail.
    #[error("d2d: invalid envelope: {0}")]
    EnvelopeInvalidOwned(String),
    /// Envelope/epoch/staged plaintext above a cap (`recover_key_envelope_too_large`, 413).
    #[error("d2d: too large `{0}`")]
    EnvelopeTooLarge(&'static str),
    /// Target-local `envelope_rejected` (ids, signature, unwrap, epoch set).
    #[error("d2d: envelope_rejected ({0})")]
    EnvelopeRejected(&'static str),
    /// Target-local `envelope_rejected` with a dynamic detail.
    #[error("d2d: envelope_rejected ({0})")]
    EnvelopeRejectedOwned(String),
    /// The stored envelope reached the target at or after its server TTL (§10.4).
    #[error("d2d: the envelope expired")]
    Expired,
    /// A `pending` target arrived without an approve record (§10.4).
    #[error("d2d: a pending target requires an approve record")]
    ApprovalRequired,
    /// The build ran without the user's explicit confirmation (D30).
    #[error("d2d: the user did not confirm the target fingerprint")]
    ConfirmationRequired,
    /// The confirmation does not match the verified target fingerprint.
    #[error("d2d: the confirmed fingerprint does not match the target")]
    FingerprintMismatch,
    /// The target's approve record did not verify or did not cover its bundle.
    #[error(transparent)]
    Approve(#[from] DeviceApproveError),
    /// A primitive rejected its input.
    #[error(transparent)]
    Crypto(#[from] V2CryptoError),
    /// A build/open input is empty or malformed.
    #[error("d2d: malformed `{0}`")]
    Malformed(&'static str),
    /// The host signer failed or returned a malformed half.
    #[error("d2d: signer failed: {0}")]
    Signer(String),
}

impl D2dRecoveryError {
    /// The §16 code this failure maps to.
    #[must_use]
    pub fn code(&self) -> &str {
        match self {
            Self::RecoveryPhraseOnly(reason) => reason.code(),
            Self::EnvelopeInvalid(_) | Self::EnvelopeInvalidOwned(_) => {
                "messaging.e2e.devices.recover_key_envelope_invalid"
            }
            Self::EnvelopeTooLarge(_) => "messaging.e2e.devices.recover_key_envelope_too_large",
            Self::EnvelopeRejected(_)
            | Self::EnvelopeRejectedOwned(_)
            | Self::Expired
            | Self::ApprovalRequired
            | Self::ConfirmationRequired
            | Self::FingerprintMismatch
            | Self::Approve(_)
            | Self::Crypto(_)
            | Self::Malformed(_)
            | Self::Signer(_) => "envelope_rejected",
        }
    }
}

impl From<fscp_core::v2::D2dErrorV2> for D2dRecoveryError {
    fn from(error: fscp_core::v2::D2dErrorV2) -> Self {
        match error {
            fscp_core::v2::D2dErrorV2::EnvelopeInvalid(detail) => Self::EnvelopeInvalid(detail),
            fscp_core::v2::D2dErrorV2::EnvelopeTooLarge(detail) => Self::EnvelopeTooLarge(detail),
            fscp_core::v2::D2dErrorV2::EnvelopeRejected(detail) => Self::EnvelopeRejected(detail),
            _ => Self::EnvelopeInvalidOwned("D2D envelope".to_owned()),
        }
    }
}

/// Failure of the local normal-rotation plan, bundle or request (`§3.7`, D41).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum EpochRotationErrorV2 {
    /// A required id is nil or a field is structurally broken.
    #[error("epoch rotation: malformed `{0}`")]
    Malformed(&'static str),
    /// A `locked` rotation needs the fresh account-recovery session (D29).
    #[error("epoch rotation: accountRecoverySessionId is required")]
    RecoverySessionRequired,
    /// The new active bundle failed the single §3.2 verifier.
    #[error("epoch rotation: bundle rejected: {0}")]
    BundleRejected(String),
    /// The bundle does not bind the request's epoch, identity or device.
    #[error("epoch rotation: {0}")]
    Binding(&'static str),
    /// The backup outer record is not a valid v2 record.
    #[error(transparent)]
    Backup(#[from] BackupOpenError),
    /// The new epoch backup must start at `backupRevision = 1` (§3.7/D41).
    #[error("epoch rotation: backupRevision {0} is not the first revision")]
    BackupRevisionNotInitial(u64),
    /// The new epoch backup must start at `epochSetRevision = 1`.
    #[error("epoch rotation: epochSetRevision {0} is not the first revision")]
    EpochSetRevisionNotInitial(u64),
    /// `epochSetHashBase64Url` does not match the plaintext epoch set.
    #[error("epoch rotation: epochSetHash does not match the plaintext")]
    EpochSetHashMismatch,
    /// A plaintext carrying a previous epoch would keep the old history readable.
    #[error("epoch rotation: the new backup still carries the previous epoch {0}")]
    PreviousEpochInBackup(Uuid),
    /// `keyEpochs` is not exactly one active epoch without sessions.
    #[error("epoch rotation: the new backup must carry exactly one active epoch")]
    BackupEpochSet,
    /// The plaintext is structurally invalid for §10.1.
    #[error(transparent)]
    Plaintext(#[from] BackupErrorV2),
    /// The plaintext could not be built or sealed.
    #[error(transparent)]
    Seal(#[from] BackupSealError),
    /// The host signer failed or returned a malformed half.
    #[error("epoch rotation: signer failed: {0}")]
    Signer(String),
}

/// §16 verdict of one `POST .../epochs` refusal, as mapped by the host adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EpochRotationRejectV2 {
    /// `409 epochs.not_allowed_in_current_account_state`: terminal, no local change.
    NotAllowed,
    /// `403 epochs.step_up_required`.
    StepUpRequired,
    /// `409 key_backup.revision_conflict`.
    RevisionConflict,
    /// `409 key_backup.epoch_mismatch`.
    EpochMismatch,
    /// `409 key_backup.identity_conflict`.
    IdentityConflict,
    /// `400 key_backup.unsupported_version`.
    UnsupportedVersion,
    /// `400 key_backup.kdf_not_allowed`.
    KdfNotAllowed,
    /// A code this client version does not know.
    Unknown,
}

impl EpochRotationRejectV2 {
    /// Whether the refusal leaves the account in the same state, so the exact
    /// same request may be retried after the operator resolves the cause.
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::NotAllowed)
    }
}
