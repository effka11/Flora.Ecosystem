//! `FscpV1ConversationSession` — the pure 1:1 conversation-session FSM.
//!
//! Byte-for-byte port of the TypeScript source of truth
//! (`products/fscp/ts/src/conversation_session.ts`, `documents/fscp/FSCP.md`
//! §Session state and §Device revocation). The session is keyed by the pair
//! `(conversationUuid, keyEpochId)` and lives outside the wire norm (memory or
//! local storage); the transitions are pure functions over an immutable snapshot,
//! so the crate stays I/O-free and portable (Web / Mobile / Rust).
//!
//! The type is **local state, not wire**: the `serde` representation uses
//! `camelCase` keys so the persisted JSON mirrors the TS object, but no FSCP wire
//! version consumes it. `fscp_protocol_version` is always `1`.
//!
//! Frozen semantics (do not re-decide here):
//!
//! - `uninitialized` — no envelope successfully processed for the pair yet;
//! - `ready` — at least one message successfully processed;
//! - `compromised_local` — device revoke, epoch-identity change, UI reset, or
//!   `FSCP_DECRYPT_COMPROMISE_THRESHOLD` consecutive key-mismatch decrypt
//!   failures; outbound is paused until re-handshake.

use serde::{Deserialize, Serialize};

use crate::error::FscpDecryptFailureCategory;

/// `fscpProtocolVersion` is pinned to `1` for the v1 conversation session.
pub const FSCP_PROTOCOL_VERSION: u8 = 1;

/// Threshold of consecutive key-mismatch decrypt failures that flips a session to
/// `compromised_local`. Mirrors `FSCP_DECRYPT_COMPROMISE_THRESHOLD` in the TS SoT.
pub const FSCP_DECRYPT_COMPROMISE_THRESHOLD: u32 = 3;

/// `FscpSessionState`: `uninitialized | ready | compromised_local`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FscpSessionState {
    Uninitialized,
    Ready,
    CompromisedLocal,
}

/// Reason a session was moved to `compromised_local` — for UX and telemetry
/// without plaintext context.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FscpSessionCompromiseReason {
    DeviceRevoked,
    EpochIdentityChanged,
    UserReset,
    DecryptFailure,
}

/// Device-binding status from the server-attested list
/// (`GET epochs/{id}/devices`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum FscpDeviceBindingStatus {
    Active,
    Pending,
    Revoked,
}

/// The local 1:1 conversation-session snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FscpV1ConversationSession {
    pub conversation_uuid: String,
    pub key_epoch_id: String,
    pub peer_user_uuid: String,
    pub fscp_protocol_version: u8,
    pub session_state: FscpSessionState,
    /// Anti-duplicate UX: the most recent successfully processed inbound message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_processed_inbound_message_uuid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_accepted_outbound_message_uuid: Option<String>,
    /// Set only while `compromised_local`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compromise_reason: Option<FscpSessionCompromiseReason>,
    /// Consecutive key-mismatch decrypt failures; reset by a successful decrypt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consecutive_decrypt_failures: Option<u32>,
}

/// Outcome of [`note_inbound_decrypted`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpInboundDecryptOutcome {
    pub session: FscpV1ConversationSession,
    /// `false` for a re-delivered `messageUuid` — the UX does not show it again.
    pub is_new_message: bool,
}

/// Impact class of a decrypt failure (anti-DoS classification).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FscpDecryptFailureImpact {
    /// Key-sync evidence — counts toward the `compromised_local` threshold.
    KeyMismatchSuspect,
    /// Envelope rejected on form/signature — attributable to the sender, session
    /// is not touched.
    EnvelopeRejected,
}

/// Outcome of [`note_inbound_decrypt_failure`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpDecryptFailureOutcome {
    pub session: FscpV1ConversationSession,
    /// `true` only when this specific failure flipped the session.
    pub compromised_now: bool,
}

/// Outcome of [`evaluate_inbound_sender_device`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpInboundSenderDevicePolicyOutcome {
    pub session: FscpV1ConversationSession,
    /// `false` — the envelope must not be decrypted or shown.
    pub accept_inbound: bool,
}

/// `createConversationSession`: a fresh `uninitialized` session with the three
/// identifiers lowercased.
#[must_use]
pub fn create_conversation_session(
    conversation_uuid: &str,
    key_epoch_id: &str,
    peer_user_uuid: &str,
) -> FscpV1ConversationSession {
    FscpV1ConversationSession {
        conversation_uuid: conversation_uuid.to_lowercase(),
        key_epoch_id: key_epoch_id.to_lowercase(),
        peer_user_uuid: peer_user_uuid.to_lowercase(),
        fscp_protocol_version: FSCP_PROTOCOL_VERSION,
        session_state: FscpSessionState::Uninitialized,
        last_processed_inbound_message_uuid: None,
        last_accepted_outbound_message_uuid: None,
        compromise_reason: None,
        consecutive_decrypt_failures: None,
    }
}

/// `canSendOutbound`: outbound is allowed in every state except
/// `compromised_local`.
#[must_use]
pub fn can_send_outbound(session: &FscpV1ConversationSession) -> bool {
    session.session_state != FscpSessionState::CompromisedLocal
}

/// `noteInboundDecrypted`: success sets `ready` unless already
/// `compromised_local`, records the message UUID and resets the failure counter.
#[must_use]
pub fn note_inbound_decrypted(
    session: FscpV1ConversationSession,
    message_uuid: &str,
) -> FscpInboundDecryptOutcome {
    let uuid = message_uuid.to_lowercase();
    if session.last_processed_inbound_message_uuid.as_deref() == Some(uuid.as_str()) {
        return FscpInboundDecryptOutcome {
            session,
            is_new_message: false,
        };
    }
    let session_state = if session.session_state == FscpSessionState::CompromisedLocal {
        FscpSessionState::CompromisedLocal
    } else {
        FscpSessionState::Ready
    };
    FscpInboundDecryptOutcome {
        session: FscpV1ConversationSession {
            session_state,
            last_processed_inbound_message_uuid: Some(uuid),
            consecutive_decrypt_failures: Some(0),
            ..session
        },
        is_new_message: true,
    }
}

/// `classifyDecryptFailure`: map a decrypt category to its anti-DoS impact class.
#[must_use]
pub fn classify_decrypt_failure(category: FscpDecryptFailureCategory) -> FscpDecryptFailureImpact {
    match category {
        FscpDecryptFailureCategory::RkeUnwrapFailed
        | FscpDecryptFailureCategory::BodyDecryptFailed => {
            FscpDecryptFailureImpact::KeyMismatchSuspect
        }
        _ => FscpDecryptFailureImpact::EnvelopeRejected,
    }
}

/// `noteInboundDecryptFailure`: accumulate consecutive key-mismatch failures and
/// flip to `compromised_local` at the threshold; `envelope_rejected` and an
/// already-compromised session are no-ops.
#[must_use]
pub fn note_inbound_decrypt_failure(
    session: FscpV1ConversationSession,
    category: FscpDecryptFailureCategory,
) -> FscpDecryptFailureOutcome {
    if session.session_state == FscpSessionState::CompromisedLocal {
        return FscpDecryptFailureOutcome {
            session,
            compromised_now: false,
        };
    }
    if classify_decrypt_failure(category) == FscpDecryptFailureImpact::EnvelopeRejected {
        return FscpDecryptFailureOutcome {
            session,
            compromised_now: false,
        };
    }
    let failures = session.consecutive_decrypt_failures.unwrap_or(0) + 1;
    if failures >= FSCP_DECRYPT_COMPROMISE_THRESHOLD {
        return FscpDecryptFailureOutcome {
            session: FscpV1ConversationSession {
                session_state: FscpSessionState::CompromisedLocal,
                compromise_reason: Some(FscpSessionCompromiseReason::DecryptFailure),
                consecutive_decrypt_failures: Some(failures),
                ..session
            },
            compromised_now: true,
        };
    }
    FscpDecryptFailureOutcome {
        session: FscpV1ConversationSession {
            consecutive_decrypt_failures: Some(failures),
            ..session
        },
        compromised_now: false,
    }
}

/// `noteOutboundAccepted`: the server accepted an outbound envelope, so the
/// session is `ready`. Calling this while `compromised_local` is a usage error.
///
/// # Errors
///
/// [`FscpSessionError::OutboundPaused`] when outbound must already have been
/// blocked by [`can_send_outbound`].
pub fn note_outbound_accepted(
    session: FscpV1ConversationSession,
    message_uuid: &str,
) -> Result<FscpV1ConversationSession, FscpSessionError> {
    if session.session_state == FscpSessionState::CompromisedLocal {
        return Err(FscpSessionError::OutboundPaused);
    }
    Ok(FscpV1ConversationSession {
        session_state: FscpSessionState::Ready,
        last_accepted_outbound_message_uuid: Some(message_uuid.to_lowercase()),
        ..session
    })
}

/// `markCompromisedLocal`: move the session to `compromised_local`. Idempotent —
/// the first reason wins.
#[must_use]
pub fn mark_compromised_local(
    session: FscpV1ConversationSession,
    reason: FscpSessionCompromiseReason,
) -> FscpV1ConversationSession {
    if session.session_state == FscpSessionState::CompromisedLocal {
        return session;
    }
    FscpV1ConversationSession {
        session_state: FscpSessionState::CompromisedLocal,
        compromise_reason: Some(reason),
        ..session
    }
}

/// `evaluateInboundSenderDevice`: inbound device-revocation policy. A `Revoked`
/// sender device rejects the envelope and moves the session to
/// `compromised_local` (`device_revoked`); `Active`/`Pending`/unknown accept.
#[must_use]
pub fn evaluate_inbound_sender_device(
    session: FscpV1ConversationSession,
    sender_device_status: Option<FscpDeviceBindingStatus>,
) -> FscpInboundSenderDevicePolicyOutcome {
    if sender_device_status == Some(FscpDeviceBindingStatus::Revoked) {
        FscpInboundSenderDevicePolicyOutcome {
            session: mark_compromised_local(session, FscpSessionCompromiseReason::DeviceRevoked),
            accept_inbound: false,
        }
    } else {
        FscpInboundSenderDevicePolicyOutcome {
            session,
            accept_inbound: true,
        }
    }
}

/// `reHandshake`: a fresh `uninitialized` session for the same conversation, with
/// the new epoch when given. Counters reset — the old UUIDs belong to the old
/// `(conversationUuid, keyEpochId)` pair.
#[must_use]
pub fn re_handshake(
    session: FscpV1ConversationSession,
    new_key_epoch_id: Option<&str>,
) -> FscpV1ConversationSession {
    let key_epoch_id = new_key_epoch_id.unwrap_or(&session.key_epoch_id);
    create_conversation_session(
        &session.conversation_uuid,
        key_epoch_id,
        &session.peer_user_uuid,
    )
}

/// Errors of the conversation-session FSM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FscpSessionError {
    /// Outbound was attempted while `compromised_local`. Golden string kept
    /// byte-for-byte from the TS SoT so callers and tests share one message.
    #[error("FSCP session: исходящие приостановлены до re-handshake (compromised_local).")]
    OutboundPaused,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::FscpDecryptFailureCategory;

    const CONVERSATION_UUID: &str = "B338D82E-EE40-53A4-A6C4-BD587CD2F7C1";
    const KEY_EPOCH_ID: &str = "00000000-0000-4000-8000-000000000001";
    const PEER_USER_UUID: &str = "77777777-7777-4777-8777-777777777777";
    const MSG_1: &str = "33333333-3333-4333-8333-333333333333";
    const MSG_2: &str = "44444444-4444-4444-8444-444444444444";

    fn fresh() -> FscpV1ConversationSession {
        create_conversation_session(CONVERSATION_UUID, KEY_EPOCH_ID, PEER_USER_UUID)
    }

    #[test]
    fn creates_uninitialized_and_lowercases_identifiers() {
        let s = fresh();
        assert_eq!(s.session_state, FscpSessionState::Uninitialized);
        assert_eq!(s.fscp_protocol_version, 1);
        assert_eq!(s.conversation_uuid, CONVERSATION_UUID.to_lowercase());
        assert_eq!(s.key_epoch_id, KEY_EPOCH_ID.to_lowercase());
        assert_eq!(s.peer_user_uuid, PEER_USER_UUID.to_lowercase());
        assert!(can_send_outbound(&s));
    }

    #[test]
    fn receiver_becomes_ready_after_first_successful_decrypt() {
        let outcome = note_inbound_decrypted(fresh(), MSG_1);
        assert!(outcome.is_new_message);
        assert_eq!(outcome.session.session_state, FscpSessionState::Ready);
        assert_eq!(
            outcome
                .session
                .last_processed_inbound_message_uuid
                .as_deref(),
            Some(MSG_1)
        );
    }

    #[test]
    fn redelivery_of_the_same_message_uuid_is_not_new() {
        let s1 = note_inbound_decrypted(fresh(), &MSG_1.to_uppercase()).session;
        let second = note_inbound_decrypted(s1.clone(), MSG_1);
        assert!(!second.is_new_message);
        assert_eq!(second.session, s1);
    }

    #[test]
    fn accepted_outbound_moves_to_ready() {
        let s = note_outbound_accepted(fresh(), MSG_2).expect("not compromised");
        assert_eq!(s.session_state, FscpSessionState::Ready);
        assert_eq!(
            s.last_accepted_outbound_message_uuid.as_deref(),
            Some(MSG_2)
        );
    }

    #[test]
    fn every_compromise_reason_blocks_outbound() {
        for reason in [
            FscpSessionCompromiseReason::DeviceRevoked,
            FscpSessionCompromiseReason::EpochIdentityChanged,
            FscpSessionCompromiseReason::UserReset,
            FscpSessionCompromiseReason::DecryptFailure,
        ] {
            let ready = note_outbound_accepted(fresh(), MSG_1).expect("not compromised");
            let s = mark_compromised_local(ready, reason);
            assert_eq!(s.session_state, FscpSessionState::CompromisedLocal);
            assert_eq!(s.compromise_reason, Some(reason));
            assert!(!can_send_outbound(&s));
            let err = note_outbound_accepted(s, MSG_2).expect_err("outbound must be blocked");
            assert!(err.to_string().contains("re-handshake"));
        }
    }

    #[test]
    fn mark_compromised_local_is_idempotent_and_keeps_the_first_reason() {
        let s0 = mark_compromised_local(fresh(), FscpSessionCompromiseReason::DeviceRevoked);
        let s1 = mark_compromised_local(s0.clone(), FscpSessionCompromiseReason::DecryptFailure);
        assert_eq!(s1, s0);
        assert_eq!(
            s1.compromise_reason,
            Some(FscpSessionCompromiseReason::DeviceRevoked)
        );
    }

    #[test]
    fn inbound_still_reads_in_compromised_local_but_does_not_heal() {
        let s0 = mark_compromised_local(fresh(), FscpSessionCompromiseReason::UserReset);
        let outcome = note_inbound_decrypted(s0, MSG_1);
        assert!(outcome.is_new_message);
        assert_eq!(
            outcome.session.session_state,
            FscpSessionState::CompromisedLocal
        );
    }

    #[test]
    fn re_handshake_returns_a_fresh_session_for_same_or_new_epoch() {
        let compromised = mark_compromised_local(
            note_outbound_accepted(fresh(), MSG_1).expect("not compromised"),
            FscpSessionCompromiseReason::EpochIdentityChanged,
        );
        let same_epoch = re_handshake(compromised.clone(), None);
        assert_eq!(same_epoch.session_state, FscpSessionState::Uninitialized);
        assert_eq!(same_epoch.key_epoch_id, KEY_EPOCH_ID);
        assert_eq!(same_epoch.last_accepted_outbound_message_uuid, None);
        assert_eq!(same_epoch.compromise_reason, None);

        let new_epoch = re_handshake(compromised, Some("00000000-0000-4000-8000-00000000000A"));
        assert_eq!(
            new_epoch.key_epoch_id,
            "00000000-0000-4000-8000-00000000000a"
        );
        assert!(can_send_outbound(&new_epoch));
        assert_eq!(
            note_outbound_accepted(new_epoch, MSG_2)
                .expect("not compromised")
                .session_state,
            FscpSessionState::Ready
        );
    }

    // ── Anti-DoS block (envelope_hardening.test.ts) ────────────────────────────

    #[test]
    fn rejected_envelope_categories_do_not_touch_the_session() {
        let s0 = note_inbound_decrypted(fresh(), "33333333-3333-4333-8333-333333333333").session;
        for category in [
            FscpDecryptFailureCategory::NotFscpWire,
            FscpDecryptFailureCategory::MalformedEnvelope,
            FscpDecryptFailureCategory::SignatureMissing,
            FscpDecryptFailureCategory::SignatureInvalid,
            FscpDecryptFailureCategory::NoRecipientEntry,
            FscpDecryptFailureCategory::MalformedPlaintext,
        ] {
            let outcome = note_inbound_decrypt_failure(s0.clone(), category);
            assert!(!outcome.compromised_now);
            assert_eq!(outcome.session.session_state, FscpSessionState::Ready);
            assert_eq!(outcome.session.consecutive_decrypt_failures, Some(0));
            assert_eq!(
                classify_decrypt_failure(category),
                FscpDecryptFailureImpact::EnvelopeRejected
            );
        }
    }

    #[test]
    fn a_single_key_mismatch_failure_does_not_freeze_outbound() {
        let outcome =
            note_inbound_decrypt_failure(fresh(), FscpDecryptFailureCategory::RkeUnwrapFailed);
        assert!(!outcome.compromised_now);
        assert_eq!(
            outcome.session.session_state,
            FscpSessionState::Uninitialized
        );
        assert_eq!(outcome.session.consecutive_decrypt_failures, Some(1));
    }

    #[test]
    fn three_consecutive_key_mismatch_failures_compromise_the_session() {
        let mut session = fresh();
        let mut compromised = false;
        for (i, category) in [
            FscpDecryptFailureCategory::RkeUnwrapFailed,
            FscpDecryptFailureCategory::BodyDecryptFailed,
            FscpDecryptFailureCategory::RkeUnwrapFailed,
        ]
        .into_iter()
        .enumerate()
        {
            let outcome = note_inbound_decrypt_failure(session, category);
            session = outcome.session;
            compromised = outcome.compromised_now;
            assert_eq!(session.consecutive_decrypt_failures, Some((i as u32) + 1));
        }
        assert!(compromised);
        assert_eq!(session.session_state, FscpSessionState::CompromisedLocal);
        assert_eq!(
            session.compromise_reason,
            Some(FscpSessionCompromiseReason::DecryptFailure)
        );
    }

    #[test]
    fn a_successful_decrypt_resets_the_failure_counter() {
        let mut session = fresh();
        session =
            note_inbound_decrypt_failure(session, FscpDecryptFailureCategory::RkeUnwrapFailed)
                .session;
        session =
            note_inbound_decrypt_failure(session, FscpDecryptFailureCategory::BodyDecryptFailed)
                .session;
        session = note_inbound_decrypted(session, "44444444-4444-4444-8444-444444444444").session;
        assert_eq!(session.consecutive_decrypt_failures, Some(0));
        let after =
            note_inbound_decrypt_failure(session, FscpDecryptFailureCategory::RkeUnwrapFailed);
        assert_eq!(after.session.consecutive_decrypt_failures, Some(1));
        assert_eq!(after.session.session_state, FscpSessionState::Ready);
    }

    #[test]
    fn failures_are_idempotent_inside_compromised_local() {
        let mut session = fresh();
        for _ in 0..FSCP_DECRYPT_COMPROMISE_THRESHOLD {
            session =
                note_inbound_decrypt_failure(session, FscpDecryptFailureCategory::RkeUnwrapFailed)
                    .session;
        }
        let before = session.clone();
        let outcome =
            note_inbound_decrypt_failure(session, FscpDecryptFailureCategory::RkeUnwrapFailed);
        assert!(!outcome.compromised_now);
        assert_eq!(outcome.session, before);
    }

    #[test]
    fn session_serializes_to_camel_case_local_state() {
        let session = create_conversation_session("ABCD", "EFGH", "IJKL");
        let value: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&session).expect("serialize"))
                .expect("json");
        assert_eq!(value["conversationUuid"], "abcd");
        assert_eq!(value["keyEpochId"], "efgh");
        assert_eq!(value["peerUserUuid"], "ijkl");
        assert_eq!(value["fscpProtocolVersion"], 1);
        assert_eq!(value["sessionState"], "uninitialized");
        assert!(value.get("compromiseReason").is_none());
        assert!(value.get("lastProcessedInboundMessageUuid").is_none());
    }

    #[test]
    fn enum_strings_match_the_ts_union() {
        assert_eq!(
            serde_json::to_string(&FscpSessionState::CompromisedLocal).expect("serialize"),
            "\"compromised_local\""
        );
        assert_eq!(
            serde_json::to_string(&FscpSessionCompromiseReason::DeviceRevoked).expect("serialize"),
            "\"device_revoked\""
        );
        assert_eq!(
            serde_json::to_string(&FscpSessionCompromiseReason::EpochIdentityChanged)
                .expect("serialize"),
            "\"epoch_identity_changed\""
        );
        assert_eq!(
            serde_json::to_string(&FscpSessionCompromiseReason::UserReset).expect("serialize"),
            "\"user_reset\""
        );
        assert_eq!(
            serde_json::to_string(&FscpSessionCompromiseReason::DecryptFailure).expect("serialize"),
            "\"decrypt_failure\""
        );
        assert_eq!(
            serde_json::to_string(&FscpDeviceBindingStatus::Revoked).expect("serialize"),
            "\"Revoked\""
        );
    }
}
