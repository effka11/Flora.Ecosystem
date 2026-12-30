//! Outbound send persistence and retry policy (`fscp_v2.md` §7.16a, D37/D59).
//!
//! The exact `fscp2:` wire — including the hedged ML-DSA signature — is
//! persisted until the server acknowledges it. A retry of the *same*
//! `messageUuid` re-sends those exact bytes and never re-signs; rebuilding the
//! envelope and signing again is a new send with a new `messageUuid`.
//!
//! A `409 messaging.e2e.wire.recipients_incomplete` means the recipient set is
//! stale (a device appeared, was revoked, or the sender's epoch rotated): the
//! client must re-fetch devices, rebuild `recipients`, re-sign and send with a
//! **new** `messageUuid` (D59/M15), never repeat the old wire.
//!
//! `(sessionId, dhPublic, n)` duplicates are handled by the inbound side; this
//! module only binds `messageUuid` to the persisted bytes.

use uuid::Uuid;

use crate::v2::envelope::BuiltDmEnvelopeV2;

/// One outbound message whose wire is persisted until ack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistedOutboundSendV2 {
    /// `messageUuid` the wire was signed with.
    pub message_uuid: Uuid,
    /// Exact `fscp2:` wire, byte-for-byte as sent.
    pub wire: String,
    /// `createdAt` the wire carries.
    pub created_at: String,
    /// Whether the server acknowledged it.
    pub acknowledged: bool,
}

impl PersistedOutboundSendV2 {
    /// Persist a freshly built envelope's exact wire.
    #[must_use]
    pub fn from_built(built: &BuiltDmEnvelopeV2) -> Self {
        Self {
            message_uuid: built.parsed.message_uuid,
            wire: built.wire.clone(),
            created_at: built.parsed.created_at.clone(),
            acknowledged: false,
        }
    }

    /// The exact bytes a same-`messageUuid` retry must send.
    ///
    /// # Errors
    ///
    /// [`OutboundError::AlreadyAcknowledged`] when the message was acked and
    /// must not be re-sent.
    pub fn wire_for_retry(&self) -> Result<&str, OutboundError> {
        if self.acknowledged {
            return Err(OutboundError::AlreadyAcknowledged);
        }
        Ok(&self.wire)
    }

    /// Mark the stored wire acknowledged (the caller still persists/clears it).
    pub fn mark_acknowledged(&mut self) {
        self.acknowledged = true;
    }
}

/// Failure of the outbound retry policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum OutboundError {
    /// A registered send outcome reuses the acknowledged `messageUuid`.
    #[error("outbound: message was already acknowledged")]
    AlreadyAcknowledged,
    /// The rebuild path was given the same `messageUuid` as the stored send.
    #[error("outbound: rebuild must use a new messageUuid")]
    MessageUuidNotRegenerated,
}

/// Outcome of one send attempt, as the transport reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SendAttemptOutcomeV2 {
    /// Stored and accepted.
    Acked,
    /// Network/timeout/deadline: the server may or may not have stored it.
    TransportFailure,
    /// `409 messaging.e2e.wire.recipients_incomplete`.
    RecipientsIncomplete,
    /// `409 messaging.e2e.wire.message_uuid_conflict`.
    MessageUuidConflict,
    /// Any other non-retryable rejection.
    Rejected,
}

/// What to do with the persisted send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SendRetryActionV2 {
    /// Clear the stored wire; the send is done.
    ClearStored {
        /// Acknowledged message.
        message_uuid: Uuid,
    },
    /// Re-send the stored exact wire, unchanged, under the same `messageUuid`.
    RetryPersistedWire {
        /// Message to retry.
        message_uuid: Uuid,
    },
    /// Re-fetch devices, rebuild recipients/signature and send under a new
    /// `messageUuid`.
    Rebuild {
        /// Fresh `messageUuid` for the rebuilt send.
        new_message_uuid: Uuid,
    },
    /// Stop retrying.
    Fail {
        /// Message that failed.
        message_uuid: Uuid,
        /// Stable reason code.
        code: &'static str,
    },
}

/// Map a send attempt to the retry action.
///
/// # Errors
///
/// [`OutboundError::MessageUuidNotRegenerated`] when the caller asks to rebuild
/// with the message's own `messageUuid` (a rebuild always gets a fresh one).
pub fn send_retry_action_v2(
    persisted: &PersistedOutboundSendV2,
    outcome: SendAttemptOutcomeV2,
    regenerated_message_uuid: Uuid,
) -> Result<SendRetryActionV2, OutboundError> {
    match outcome {
        SendAttemptOutcomeV2::Acked => Ok(SendRetryActionV2::ClearStored {
            message_uuid: persisted.message_uuid,
        }),
        SendAttemptOutcomeV2::TransportFailure => Ok(SendRetryActionV2::RetryPersistedWire {
            message_uuid: persisted.message_uuid,
        }),
        SendAttemptOutcomeV2::RecipientsIncomplete => {
            if regenerated_message_uuid == persisted.message_uuid {
                return Err(OutboundError::MessageUuidNotRegenerated);
            }
            Ok(SendRetryActionV2::Rebuild {
                new_message_uuid: regenerated_message_uuid,
            })
        }
        SendAttemptOutcomeV2::MessageUuidConflict => Ok(SendRetryActionV2::Fail {
            message_uuid: persisted.message_uuid,
            code: "message_uuid_conflict",
        }),
        SendAttemptOutcomeV2::Rejected => Ok(SendRetryActionV2::Fail {
            message_uuid: persisted.message_uuid,
            code: "envelope_rejected",
        }),
    }
}

/// Exact bytes to send for an action, or `None` when the action is not a
/// resend of the persisted wire.
///
/// # Errors
///
/// [`OutboundError::AlreadyAcknowledged`] if the stored send was already acked.
pub fn retry_wire_v2<'a>(
    persisted: &'a PersistedOutboundSendV2,
    action: &SendRetryActionV2,
) -> Result<Option<&'a str>, OutboundError> {
    match action {
        SendRetryActionV2::RetryPersistedWire { .. } => persisted.wire_for_retry().map(Some),
        SendRetryActionV2::ClearStored { .. }
        | SendRetryActionV2::Rebuild { .. }
        | SendRetryActionV2::Fail { .. } => Ok(None),
    }
}
