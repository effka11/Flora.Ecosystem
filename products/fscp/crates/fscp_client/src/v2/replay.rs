//! Duplicate and freshness classification for FCS-2 (`fscp_v2.md` §5.3, §7.7, D37).
//!
//! The persisted replay store is owned by the host (`FCS2-3b-1`); this module
//! only classifies. Exact duplicates are dropped idempotently **before** unwrap
//! and must not increase `key_mismatch_suspect`: both keys below are checked
//! first, and [`crate::v2::session::FscpV2SessionState::note_key_mismatch_suspect`]
//! is never called for a duplicate.
//!
//! Freshness is the client-side mirror of §7.7b: a non-replay send is accepted
//! within ±5 minutes of the local clock. Exact replays bypass this check.

use fscp_core::v2::parse_created_at_v2;
use fscp_core::v2::{
    MessageEnvelopeV2, RecipientV2, decode_base64url_strict_v2, parse_fscp2_wire_v2,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::v2::envelope::{OwnEnvelopeRecipientV2, recipient_entry_for_device_v2};
use crate::v2::error::{EnvelopeError, ReplayError};
use crate::v2::ratchet::{RatchetHeader, RatchetMessageClass, RatchetState};

/// Accepted `createdAt` skew for a non-replay message (§7.7b).
pub const FSCP_V2_MESSAGE_FRESHNESS_WINDOW_SECONDS: i64 = 300;

/// `(senderDeviceUuid, messageUuid)` replay key (§6.5/§7.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MessageReplayKeyV2 {
    /// Sending device.
    pub sender_device_uuid: Uuid,
    /// Message UUID (UUIDv7).
    pub message_uuid: Uuid,
}

impl MessageReplayKeyV2 {
    /// Build the key pair.
    #[must_use]
    pub fn new(sender_device_uuid: Uuid, message_uuid: Uuid) -> Self {
        Self {
            sender_device_uuid,
            message_uuid,
        }
    }
}

/// `(sessionId, dhPublic, n)` ratchet position (§5.3/§6.5).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RatchetPositionV2 {
    /// Session the chain belongs to.
    pub session_id: String,
    /// Ratchet DH public key bytes.
    pub dh_public: [u8; 32],
    /// Message number in the sending chain.
    pub n: u32,
}

impl RatchetPositionV2 {
    /// Position of an inbound header.
    #[must_use]
    pub fn from_header(header: &RatchetHeader) -> Self {
        Self {
            session_id: header.session_id.clone(),
            dh_public: *header.dh_public.as_bytes(),
            n: header.n,
        }
    }

    /// Position of a parsed recipient entry (pre-unwrap replay probe).
    ///
    /// # Errors
    ///
    /// [`EnvelopeError::Core`] if `dhPublicBase64Url` is not 32 bytes
    /// (defensive; parsing already enforces it).
    pub fn from_envelope_recipient(recipient: &RecipientV2) -> Result<Self, EnvelopeError> {
        let dh_public: [u8; 32] =
            decode_base64url_strict_v2(&recipient.ratchet_header.dh_public_base64_url)
                .map_err(|_| {
                    EnvelopeError::Core(fscp_core::v2::EnvelopeErrorV2::Malformed("dhPublic"))
                })?
                .try_into()
                .map_err(|_| {
                    EnvelopeError::Core(fscp_core::v2::EnvelopeErrorV2::Malformed("dhPublic"))
                })?;
        Ok(Self {
            session_id: recipient.ratchet_header.session_id_base64_url.clone(),
            dh_public,
            n: recipient.ratchet_header.n,
        })
    }
}

/// Duplicate verdict of a stored replay key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DuplicateStatusV2 {
    /// Not seen before; continue with unwrap/decrypt.
    Fresh,
    /// Exact duplicate; drop idempotently without counting a mismatch.
    Duplicate,
}

/// Classify `(senderDeviceUuid, messageUuid)` against one user's stored keys.
#[must_use]
pub fn classify_message_replay_v2<'a>(
    seen: impl IntoIterator<Item = &'a MessageReplayKeyV2>,
    key: &MessageReplayKeyV2,
) -> DuplicateStatusV2 {
    if seen.into_iter().any(|candidate| candidate == key) {
        DuplicateStatusV2::Duplicate
    } else {
        DuplicateStatusV2::Fresh
    }
}

/// Classify `(sessionId, dhPublic, n)` against stored consumed positions.
#[must_use]
pub fn classify_ratchet_position_v2<'a>(
    seen: impl IntoIterator<Item = &'a RatchetPositionV2>,
    position: &RatchetPositionV2,
) -> DuplicateStatusV2 {
    if seen.into_iter().any(|candidate| candidate == position) {
        DuplicateStatusV2::Duplicate
    } else {
        DuplicateStatusV2::Fresh
    }
}

/// Classification of an inbound header against one live session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RatchetPositionStatusV2 {
    /// New position (or a new DH ratchet step) to process.
    Fresh,
    /// Already consumed or superseded (`(sessionId, dhPublic, n)`).
    Duplicate,
    /// No local session for this `sessionId`.
    UnknownSession,
}

/// Map the ratchet classifier to the replay vocabulary.
#[must_use]
pub fn classify_ratchet_position_in_state_v2(
    state: Option<&RatchetState>,
    header: &RatchetHeader,
) -> RatchetPositionStatusV2 {
    let Some(state) = state else {
        return RatchetPositionStatusV2::UnknownSession;
    };
    match state.classify(header) {
        RatchetMessageClass::Duplicate => RatchetPositionStatusV2::Duplicate,
        RatchetMessageClass::UnknownSession => RatchetPositionStatusV2::UnknownSession,
        _ => RatchetPositionStatusV2::Fresh,
    }
}

/// Freshness verdict of `createdAt` against the local clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FreshnessV2 {
    /// Within the ±5 minute window.
    Fresh,
    /// Older than the window.
    Stale,
    /// Newer than the window.
    Future,
}

/// Freshness plus the signed skew in whole seconds (`now - createdAt`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FreshnessCheckV2 {
    /// Verdict.
    pub status: FreshnessV2,
    /// `now - createdAt`, rounded down to whole seconds.
    pub delta_seconds: i64,
}

/// Classify `createdAt` against `now_unix_seconds` (§7.7b).
///
/// # Errors
///
/// [`ReplayError::Envelope`] when `createdAt` is not the exact §8 form.
pub fn classify_created_at_freshness_v2(
    created_at: &str,
    now_unix_seconds: i64,
) -> Result<FreshnessCheckV2, ReplayError> {
    let created_millis = parse_created_at_v2(created_at)?;
    let created_seconds = created_millis.div_euclid(1000);
    let delta_seconds =
        now_unix_seconds
            .checked_sub(created_seconds)
            .ok_or(ReplayError::Envelope(
                fscp_core::v2::EnvelopeErrorV2::Malformed("createdAt overflow"),
            ))?;
    let status = if delta_seconds > FSCP_V2_MESSAGE_FRESHNESS_WINDOW_SECONDS {
        FreshnessV2::Stale
    } else if delta_seconds < -FSCP_V2_MESSAGE_FRESHNESS_WINDOW_SECONDS {
        FreshnessV2::Future
    } else {
        FreshnessV2::Fresh
    };
    Ok(FreshnessCheckV2 {
        status,
        delta_seconds,
    })
}

/// The two replay keys of one inbound envelope, read without decrypting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboundReplayKeysV2 {
    /// `(senderDeviceUuid, messageUuid)`.
    pub message: MessageReplayKeyV2,
    /// `(sessionId, dhPublic, n)` of this device's recipient entry.
    pub position: RatchetPositionV2,
}

/// Read both replay keys of an inbound wire before any unwrap (§5.3/§6.5).
///
/// Only structural parsing and recipient lookup run; no signature, bundle,
/// epoch or freshness check happens here, so the caller can consult its
/// persisted replay store before the expensive/credential path.
///
/// # Errors
///
/// [`EnvelopeError`] when the wire is malformed or has no single recipient
/// entry for this device.
pub fn inbound_replay_keys_v2(
    wire: &str,
    own: &OwnEnvelopeRecipientV2,
) -> Result<InboundReplayKeysV2, EnvelopeError> {
    let envelope = parse_fscp2_wire_v2(wire)?;
    let recipient = recipient_entry_for_device_v2(&envelope, own)?;
    let position = RatchetPositionV2::from_envelope_recipient(recipient)?;
    Ok(InboundReplayKeysV2 {
        message: MessageReplayKeyV2::new(envelope.sender_device_uuid, envelope.message_uuid),
        position,
    })
}

/// Result stored after the first successful open of one inbound message.
///
/// A later exact replay returns this value without touching the session or any
/// sender-credential check (D37). Debug redacts the plaintext.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredInboundResultV2 {
    /// Both replay keys of the accepted wire.
    pub keys: InboundReplayKeysV2,
    /// Validated padded plaintext.
    pub padded_plaintext: String,
    /// Unpadded compact JSON.
    pub plaintext_json: String,
    /// Local acceptance time in Unix seconds.
    pub stored_at_unix_seconds: i64,
}

impl core::fmt::Debug for StoredInboundResultV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("StoredInboundResultV2")
            .field("keys", &self.keys)
            .field("stored_at_unix_seconds", &self.stored_at_unix_seconds)
            .finish_non_exhaustive()
    }
}

/// Build the stored replay result from an already opened envelope.
///
/// # Errors
///
/// [`EnvelopeError::Core`] if the parsed `dhPublic` is not 32 bytes (defensive;
/// parsing already enforces it).
pub fn stored_inbound_result_v2(
    envelope: &MessageEnvelopeV2,
    recipient: &RecipientV2,
    padded_plaintext: &str,
    plaintext_json: &str,
    stored_at_unix_seconds: i64,
) -> Result<StoredInboundResultV2, EnvelopeError> {
    Ok(StoredInboundResultV2 {
        keys: InboundReplayKeysV2 {
            message: MessageReplayKeyV2::new(envelope.sender_device_uuid, envelope.message_uuid),
            position: RatchetPositionV2::from_envelope_recipient(recipient)?,
        },
        padded_plaintext: padded_plaintext.to_string(),
        plaintext_json: plaintext_json.to_string(),
        stored_at_unix_seconds,
    })
}

/// Build the stored replay result directly from a wire and this device's
/// recipient view.
///
/// # Errors
///
/// [`EnvelopeError`] when the wire is malformed or has no single entry for
/// this device.
pub fn stored_inbound_result_from_wire_v2(
    wire: &str,
    own: &OwnEnvelopeRecipientV2,
    padded_plaintext: &str,
    plaintext_json: &str,
    stored_at_unix_seconds: i64,
) -> Result<StoredInboundResultV2, EnvelopeError> {
    let envelope = parse_fscp2_wire_v2(wire)?;
    let recipient = recipient_entry_for_device_v2(&envelope, own)?;
    stored_inbound_result_v2(
        &envelope,
        recipient,
        padded_plaintext,
        plaintext_json,
        stored_at_unix_seconds,
    )
}

/// Replay classification of one inbound wire against the persisted store.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum InboundReplayVerdictV2 {
    /// Not seen before; continue with credential checks and unwrap.
    Fresh {
        /// Replay keys of this wire.
        keys: InboundReplayKeysV2,
    },
    /// Exact duplicate with a stored result; return it idempotently.
    ExactStoredReplay {
        /// Replay keys of this wire.
        keys: InboundReplayKeysV2,
        /// Result stored at first acceptance.
        stored: StoredInboundResultV2,
    },
    /// `(sessionId, dhPublic, n)` already consumed, no stored plaintext (for
    /// example an entry evicted by the store). Drop idempotently.
    DuplicateWithoutStoredResult {
        /// Replay keys of this wire.
        keys: InboundReplayKeysV2,
    },
}

impl InboundReplayVerdictV2 {
    /// Replay keys of the wire.
    #[must_use]
    pub fn keys(&self) -> &InboundReplayKeysV2 {
        match self {
            Self::Fresh { keys }
            | Self::ExactStoredReplay { keys, .. }
            | Self::DuplicateWithoutStoredResult { keys } => keys,
        }
    }

    /// Whether the wire is a duplicate that must not reach unwrap/decrypt.
    #[must_use]
    pub fn is_duplicate(&self) -> bool {
        !matches!(self, Self::Fresh { .. })
    }
}

/// Why a stored replay cannot be honoured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum InboundReplayRejectionV2 {
    /// `messageUuid` was stored with a different `(sessionId, dhPublic, n)`.
    #[error("replay: messageUuid was stored with a different wire")]
    MessageUuidConflict,
}

/// Classify an inbound wire from the store lookups.
///
/// Both keys are consulted: a stored message result wins over the ratchet
/// position. A stored result whose position differs from the wire is a
/// `messageUuid` conflict (§7.7a analogue), never an idempotent replay.
///
/// # Errors
///
/// [`InboundReplayRejectionV2::MessageUuidConflict`] when `messageUuid` is
/// known with different ratchet coordinates.
pub fn classify_inbound_replay_v2(
    keys: InboundReplayKeysV2,
    stored: Option<StoredInboundResultV2>,
    position_seen: bool,
) -> Result<InboundReplayVerdictV2, InboundReplayRejectionV2> {
    if let Some(stored) = stored.filter(|stored| stored.keys.message == keys.message) {
        if stored.keys.position != keys.position {
            return Err(InboundReplayRejectionV2::MessageUuidConflict);
        }
        return Ok(InboundReplayVerdictV2::ExactStoredReplay { keys, stored });
    }
    if position_seen {
        return Ok(InboundReplayVerdictV2::DuplicateWithoutStoredResult { keys });
    }
    Ok(InboundReplayVerdictV2::Fresh { keys })
}

/// What the caller must emit for a replay verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplayEmitV2 {
    /// Drop the wire before unwrap/decrypt.
    pub drop_before_unwrap: bool,
    /// Never call `note_key_mismatch_suspect` for a duplicate (D37).
    pub increment_key_mismatch_suspect: bool,
    /// Never flip the session to `compromised_local` for a duplicate.
    pub mark_compromised_local: bool,
    /// Never raise a key-change warning for a duplicate.
    pub key_change_warning: bool,
}

/// Emission contract of a replay verdict: duplicates are silent drops.
#[must_use]
pub fn replay_emit_v2(verdict: &InboundReplayVerdictV2) -> ReplayEmitV2 {
    if verdict.is_duplicate() {
        ReplayEmitV2 {
            drop_before_unwrap: true,
            increment_key_mismatch_suspect: false,
            mark_compromised_local: false,
            key_change_warning: false,
        }
    } else {
        ReplayEmitV2 {
            drop_before_unwrap: false,
            increment_key_mismatch_suspect: false,
            mark_compromised_local: false,
            key_change_warning: false,
        }
    }
}

/// Credential checks still required after a replay verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InboundCredentialChecksV2 {
    /// Verify the sender bundle/signature on the wire.
    pub verify_sender_signature: bool,
    /// Require the sender device to be `active`.
    pub check_sender_device_status: bool,
    /// Require the sender device's epoch to be current.
    pub check_sender_epoch_current: bool,
    /// Require `bundleRevision` to be inside the retained window.
    pub check_retained_bundle_revision: bool,
    /// Apply the ±5 minute `createdAt` window.
    pub check_created_at_freshness: bool,
}

/// Which credential checks a verdict still needs.
///
/// An exact stored replay needs none: the wire was fully validated at first
/// acceptance and the stored result is returned even if the sender device is
/// now `pending`/`revoked`, its epoch rotated or its `bundleRevision` window
/// evicted (D37/D42). A position-only duplicate is dropped, so it needs none
/// either.
#[must_use]
pub fn inbound_credential_checks_v2(verdict: &InboundReplayVerdictV2) -> InboundCredentialChecksV2 {
    if verdict.is_duplicate() {
        InboundCredentialChecksV2 {
            verify_sender_signature: false,
            check_sender_device_status: false,
            check_sender_epoch_current: false,
            check_retained_bundle_revision: false,
            check_created_at_freshness: false,
        }
    } else {
        InboundCredentialChecksV2 {
            verify_sender_signature: true,
            check_sender_device_status: true,
            check_sender_epoch_current: true,
            check_retained_bundle_revision: true,
            check_created_at_freshness: true,
        }
    }
}

/// Sender-device facts the caller reads from its registry/cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SenderInboundStateV2 {
    /// Registry status of the sender device.
    pub status: SenderDeviceStatusV2,
    /// Whether the sender device's `keyEpochId` is its current primary epoch.
    pub epoch_current: bool,
    /// Whether `bundleRevision` is stored or inside the retained window.
    pub bundle_revision_retained: bool,
}

/// Registry status of the sender device (client mirror).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SenderDeviceStatusV2 {
    /// Trusted in the epoch.
    Active,
    /// Registered, awaiting approve.
    Pending,
    /// Revoked.
    Revoked,
    /// Not in the local registry snapshot.
    Unknown,
}

/// Rejection of a fresh inbound wire before unwrap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum InboundRejectV2 {
    /// The sender device is not active (`pending`/`revoked`/unknown).
    #[error("inbound: sender device is not active")]
    SenderDeviceNotActive,
    /// The sender device's epoch is no longer current.
    #[error("inbound: sender device epoch is not current")]
    SenderEpochRotated,
    /// `bundleRevision` is outside the stored/retained window.
    #[error("inbound: sender bundleRevision is outside the retained window")]
    BundleRevisionOutsideRetainedWindow,
    /// `messageUuid` is known with a different wire.
    #[error("inbound: messageUuid was stored with a different wire")]
    MessageUuidConflict,
}

impl InboundRejectV2 {
    /// Stable reason code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::SenderDeviceNotActive
            | Self::SenderEpochRotated
            | Self::BundleRevisionOutsideRetainedWindow => "envelope_rejected",
            Self::MessageUuidConflict => "message_uuid_conflict",
        }
    }
}

/// Apply the sender-credential gate to a replay verdict.
///
/// Duplicates pass through unchanged: a stored exact replay is returned even
/// for a now-revoked/pending device, a rotated epoch and an evicted revision
/// window. Only a [`InboundReplayVerdictV2::Fresh`] wire is gated.
///
/// # Errors
///
/// [`InboundRejectV2`] for a non-active sender device, a rotated epoch, a
/// revision outside the retained window or a stored `messageUuid` conflict.
pub fn inbound_gate_from_verdict_v2(
    verdict: InboundReplayVerdictV2,
    sender: &SenderInboundStateV2,
) -> Result<InboundReplayVerdictV2, InboundRejectV2> {
    if verdict.is_duplicate() {
        return Ok(verdict);
    }
    if sender.status != SenderDeviceStatusV2::Active {
        return Err(InboundRejectV2::SenderDeviceNotActive);
    }
    if !sender.epoch_current {
        return Err(InboundRejectV2::SenderEpochRotated);
    }
    if !sender.bundle_revision_retained {
        return Err(InboundRejectV2::BundleRevisionOutsideRetainedWindow);
    }
    Ok(verdict)
}
