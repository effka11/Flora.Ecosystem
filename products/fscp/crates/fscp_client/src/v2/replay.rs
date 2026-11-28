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
use uuid::Uuid;

use crate::v2::error::ReplayError;
use crate::v2::ratchet::{RatchetHeader, RatchetMessageClass, RatchetState};

/// Accepted `createdAt` skew for a non-replay message (§7.7b).
pub const FSCP_V2_MESSAGE_FRESHNESS_WINDOW_SECONDS: i64 = 300;

/// `(senderDeviceUuid, messageUuid)` replay key (§6.5/§7.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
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
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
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
