//! FSCP epoch check — the client half of `client_state_envelope.md` §6.
//!
//! The server validates the client's `last_epoch`/`last_sequence` against the user's watermark
//! (`fscp-core::epoch_check`, routed through the shell as `/api/fscp/epoch-check`). This module
//! sends the primitives the client has applied and turns the verdict into a typed outcome.
//!
//! Two rules from the spec are kept in the types:
//!
//! - [`FscpEpochOutcome::ReUnlockRequired`] is a **value**, not an error, so a caller cannot
//!   swallow it as a transient failure: the session must go through re-unlock and key-backup
//!   restore.
//! - There is no "reset" variant. A silent local reset is not representable.
//!
//! The check is deliberately not wired into `sync_fscp_on_login` yet. FSCP v1 has no client-side
//! applied-sequence counter (the counter belongs to `fscp.session` in the envelope, P3-4); sending
//! a constant primitive would ask the server to re-unlock on every login once any device advances
//! the watermark, which the security review already flags as an unbounded-watermark DoS. The shell
//! calls [`check_fscp_epoch`] where it owns a real counter.

use flora_client::TransportError;
use flora_client_api_contracts::{FscpEpochCheckRequest, FscpEpochCheckResponse};

use crate::port::E2eApi;

/// The last server epoch and sequence this client applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FscpClientEpoch {
    /// Last server epoch applied by the client.
    pub epoch: u64,
    /// Last sequence applied inside that epoch.
    pub sequence: u64,
}

/// The server's epoch verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FscpEpochOutcome {
    /// The client is current; the watermark may be persisted.
    Accepted {
        /// Current server epoch.
        epoch: u64,
        /// Current server sequence inside that epoch.
        sequence: u64,
    },
    /// The client fell behind or diverged: re-unlock and key-backup restore are required.
    ///
    /// This is not an error and must not be retried as one; it is the signal the caller acts on.
    ReUnlockRequired {
        /// Current server epoch.
        current_epoch: u64,
        /// Current server sequence inside that epoch.
        current_sequence: u64,
    },
}

/// Why no verdict was produced.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FscpEpochError {
    /// The shell call failed; classify it with [`flora_client::classify`] as usual.
    #[error("epoch check transport: {0}")]
    Transport(#[from] TransportError),
    /// The response was not the frozen contract shape.
    #[error("epoch check response is malformed")]
    Malformed,
}

/// Ask the server whether this client's epoch/sequence is current.
///
/// # Errors
///
/// [`FscpEpochError::Transport`] when the call fails, [`FscpEpochError::Malformed`] when the
/// response does not match `FscpEpochCheckResponse` (strict: unknown fields and missing
/// `reUnlockRequired` are rejected).
pub async fn check_fscp_epoch<A: E2eApi>(
    api: &A,
    applied: FscpClientEpoch,
) -> Result<FscpEpochOutcome, FscpEpochError> {
    let request = FscpEpochCheckRequest {
        last_epoch: applied.epoch,
        last_sequence: applied.sequence,
    };
    let payload = serde_json::to_value(request).map_err(|_| FscpEpochError::Malformed)?;
    let raw = api.check_fscp_epoch(&payload).await?;
    let response: FscpEpochCheckResponse =
        serde_json::from_value(raw).map_err(|_| FscpEpochError::Malformed)?;

    Ok(if response.re_unlock_required {
        FscpEpochOutcome::ReUnlockRequired {
            current_epoch: response.current_epoch,
            current_sequence: response.current_sequence,
        }
    } else {
        FscpEpochOutcome::Accepted {
            epoch: response.current_epoch,
            sequence: response.current_sequence,
        }
    })
}
