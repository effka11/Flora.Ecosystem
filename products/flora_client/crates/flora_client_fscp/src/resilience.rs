//! Restore/login-sync resilience — the transport half of `products/fscp/ts/src/resilience.ts`.
//!
//! This is the login-sync / restore domain (`e2e-security`), deliberately not the per-message
//! decrypt taxonomy of `envelope.ts`. [`with_fscp_retry`] wraps **idempotent reads only**: never
//! wrap a write such as [`crate::E2eApi::put_key_backup`] — a lost response would replay a stale
//! revision and clobber a newer backup. The deadline race abandons the awaited future; it cannot
//! cancel an in-flight request.

use std::fmt;
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::task::Poll;

use flora_client::{Clock, Rng, TransportError};
use fscp_client::{FscpBackupError, FscpBackupErrorKind, FscpTransportFailureClass};

use crate::port::Sleeper;

/// Whole-resolve time budget in milliseconds: retries are spent inside it, not on top of it.
pub const FSCP_RESOLVE_DEADLINE_MS: u64 = 12_000;

/// Default number of attempts for one idempotent read.
pub const FSCP_RETRY_ATTEMPTS: u32 = 3;

/// Default backoff before attempts 2 and 3 (the last value repeats for later attempts).
pub const FSCP_RETRY_DELAYS_MS: [u64; 3] = [300, 900, 2500];

/// Failure of one FSCP restore/login-sync operation.
///
/// A closed union of the two existing taxonomies plus the shared-deadline abort; it introduces no
/// new failure kinds. `Transport` carries the transport layer ([`TransportError`]), `Backup`
/// carries the key/recovery-backup layer ([`FscpBackupError`]), and `DeadlineExceeded` is the
/// shared-budget abort (TS `FscpDeadlineExceededError`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum FscpOperationError {
    /// The shared budget ran out; the server state stays unknown.
    #[error("FSCP: истёк бюджет времени на восстановление ключей.")]
    DeadlineExceeded,
    /// Transport-layer failure: network, HTTP status or protocol.
    #[error(transparent)]
    Transport(#[from] TransportError),
    /// Key/recovery-backup failure: AEAD authentication, KDF or structural damage.
    #[error(transparent)]
    Backup(#[from] FscpBackupError),
}

impl FscpOperationError {
    /// Whether this is the shared-deadline abort.
    #[must_use]
    pub const fn is_deadline_exceeded(&self) -> bool {
        matches!(self, Self::DeadlineExceeded)
    }
}

/// A shared wall-clock budget, so one deadline can cover several retried reads within a single
/// resolve. Time is read from the injected [`Clock`]; the deadline never reads an ambient clock.
#[derive(Clone, Copy)]
pub struct FscpDeadline<'a> {
    clock: &'a dyn Clock,
    ends_at_ms: u64,
}

impl<'a> FscpDeadline<'a> {
    /// A budget of `budget_ms` starting now, according to `clock`.
    #[must_use]
    pub fn new(clock: &'a dyn Clock, budget_ms: u64) -> Self {
        Self {
            clock,
            ends_at_ms: clock.now_ms().saturating_add(budget_ms),
        }
    }

    /// Milliseconds left, never negative.
    #[must_use]
    pub fn remaining_ms(&self) -> u64 {
        self.ends_at_ms.saturating_sub(self.clock.now_ms())
    }

    /// Whether the budget is spent.
    #[must_use]
    pub fn expired(&self) -> bool {
        self.clock.now_ms() >= self.ends_at_ms
    }
}

impl fmt::Debug for FscpDeadline<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FscpDeadline")
            .field("ends_at_ms", &self.ends_at_ms)
            .finish_non_exhaustive()
    }
}

/// A deadline with the default [`FSCP_RESOLVE_DEADLINE_MS`] budget.
#[must_use]
pub fn create_fscp_deadline(clock: &dyn Clock) -> FscpDeadline<'_> {
    FscpDeadline::new(clock, FSCP_RESOLVE_DEADLINE_MS)
}

/// Classify a failure into the retry decision the caller needs.
///
/// Port of `classifyTransportFailure` in `products/fscp/ts/src/resilience.ts`: a deadline and a
/// network failure are `transient`; a backup AEAD tag mismatch is the only `wrong_password` (a
/// broken KDF or a structurally invalid payload says nothing about the password); HTTP `404` is
/// `not_found`; `408`/`425`/`429` and every `5xx` are `transient`; a malformed stream is
/// `permanent`; anything unexplained is `permanent` — never retry what we cannot explain.
#[must_use]
pub fn classify_transport_failure(error: &FscpOperationError) -> FscpTransportFailureClass {
    match error {
        FscpOperationError::DeadlineExceeded => FscpTransportFailureClass::Transient,
        FscpOperationError::Backup(backup) => classify_backup_kind(backup.kind()),
        FscpOperationError::Transport(transport) => classify_transport_error(transport),
    }
}

fn classify_backup_kind(kind: FscpBackupErrorKind) -> FscpTransportFailureClass {
    match kind {
        FscpBackupErrorKind::AeadAuthFailed => FscpTransportFailureClass::WrongPassword,
        _ => FscpTransportFailureClass::Permanent,
    }
}

fn classify_transport_error(error: &TransportError) -> FscpTransportFailureClass {
    match error {
        TransportError::Network | TransportError::Deadline => FscpTransportFailureClass::Transient,
        TransportError::Status { status } => classify_status(*status),
        TransportError::Protocol => FscpTransportFailureClass::Permanent,
        _ => FscpTransportFailureClass::Permanent,
    }
}

const fn classify_status(status: u16) -> FscpTransportFailureClass {
    match status {
        404 => FscpTransportFailureClass::NotFound,
        408 | 425 | 429 => FscpTransportFailureClass::Transient,
        s if s >= 500 => FscpTransportFailureClass::Transient,
        _ => FscpTransportFailureClass::Permanent,
    }
}

/// Tuning for [`with_fscp_retry`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpRetryOptions {
    /// Maximum attempts (at least 1).
    pub attempts: u32,
    /// Backoff before attempt `n + 1`; the last value repeats for later attempts.
    pub delays_ms: Vec<u64>,
    /// Whether to spread each delay by ±25% using the injected [`Rng`].
    pub jitter: bool,
}

impl Default for FscpRetryOptions {
    fn default() -> Self {
        Self {
            attempts: FSCP_RETRY_ATTEMPTS,
            delays_ms: FSCP_RETRY_DELAYS_MS.to_vec(),
            jitter: true,
        }
    }
}

impl FscpRetryOptions {
    /// Default options.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

/// The retry plumbing a bootstrap/restore orchestration passes down.
///
/// Bundles exactly what [`with_fscp_retry`] needs, so one value carries the whole retry surface
/// and a single [`FscpDeadline`] can cover several idempotent reads within one resolve. Holding
/// `rng` mutably keeps the jitter path deterministic under an injected port.
pub struct FscpRetryContext<'a, 'clock, Sl, R, O> {
    /// Timer for the backoff between attempts.
    pub sleeper: &'a Sl,
    /// Randomness for the jitter path.
    pub rng: &'a mut R,
    /// Optional shared wall-clock budget.
    pub deadline: Option<&'a FscpDeadline<'clock>>,
    /// Retry tuning (attempts, backoff, jitter).
    pub options: &'a FscpRetryOptions,
    /// Attempt observer (`()` is a no-op).
    pub observer: &'a O,
}

/// Observability seam for retry attempts, parity with the TS `onAttemptStarted` /
/// `onAttemptFailed`. The retry driver reports here; telemetry (`login_sync_outcome`) stays in the
/// caller. `()` is a no-op observer.
pub trait RetryAttemptObserver {
    /// Called before attempt `attempt` (1-based) runs.
    fn on_attempt_started(&self, _attempt: u32) {}

    /// Called after attempt `attempt` fails, with its classification.
    fn on_attempt_failed(&self, _attempt: u32, _failure: FscpTransportFailureClass) {}
}

impl RetryAttemptObserver for () {}

/// Retries `operation` while — and only while — its failure classifies as `transient`.
///
/// Anything else (wrong password, `404`, permanent) is returned immediately, unchanged.
///
/// `operation` is an idempotent read. `sleeper` supplies the async timer and `rng` the jitter, so
/// the whole run is deterministic under fakes. When `deadline` is set, each attempt races against
/// it and the backoff is skipped once it no longer fits the budget.
///
/// # Errors
///
/// Returns the last [`FscpOperationError`]: the operation's own failure when it is permanent or
/// the attempt cap is reached, or [`FscpOperationError::DeadlineExceeded`] when the shared budget
/// runs out.
pub async fn with_fscp_retry<T, F, Fut, S, R, O>(
    mut operation: F,
    sleeper: &S,
    rng: &mut R,
    deadline: Option<&FscpDeadline<'_>>,
    options: &FscpRetryOptions,
    observer: &O,
) -> Result<T, FscpOperationError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, FscpOperationError>>,
    S: Sleeper,
    R: Rng,
    O: RetryAttemptObserver,
{
    let attempts = options.attempts.max(1);
    let mut last_error: Option<FscpOperationError> = None;

    for attempt in 1..=attempts {
        if let Some(deadline) = deadline
            && deadline.expired()
        {
            return Err(last_error.unwrap_or(FscpOperationError::DeadlineExceeded));
        }

        observer.on_attempt_started(attempt);
        let outcome = match deadline {
            Some(deadline) => race_deadline(operation(), sleeper, deadline.remaining_ms()).await,
            None => operation().await,
        };

        match outcome {
            Ok(value) => return Ok(value),
            Err(error) => {
                let failure = classify_transport_failure(&error);
                observer.on_attempt_failed(attempt, failure);
                if failure != FscpTransportFailureClass::Transient || attempt >= attempts {
                    return Err(error);
                }

                let base = delay_for_attempt(&options.delays_ms, attempt);
                let delay = jittered_delay_ms(base, options.jitter, rng);
                // No budget left for the backoff itself — stop now instead of sleeping past it.
                if let Some(deadline) = deadline
                    && delay >= deadline.remaining_ms()
                {
                    return Err(error);
                }
                if delay > 0 {
                    sleeper.sleep(delay).await;
                }
                last_error = Some(error);
            }
        }
    }

    Err(last_error.unwrap_or(FscpOperationError::DeadlineExceeded))
}

/// Backoff before attempt `attempt + 1`; the last configured delay repeats.
fn delay_for_attempt(delays: &[u64], attempt: u32) -> u64 {
    if delays.is_empty() {
        return 0;
    }
    let index = (attempt.saturating_sub(1) as usize).min(delays.len() - 1);
    delays[index]
}

/// ±25% spread: decorrelates clients retrying together without changing the backoff magnitude.
fn jittered_delay_ms(base: u64, jitter: bool, rng: &mut impl Rng) -> u64 {
    if !jitter || base == 0 {
        return base;
    }
    let spread = base / 4;
    let span = spread * 2;
    if span == 0 {
        return base;
    }
    base - spread + (rng.next_u64() % span)
}

/// Races one attempt against the remaining budget, so a hung call cannot hold the resolve forever.
async fn race_deadline<T, F, S>(
    operation: F,
    sleeper: &S,
    remaining_ms: u64,
) -> Result<T, FscpOperationError>
where
    F: Future<Output = Result<T, FscpOperationError>>,
    S: Sleeper,
{
    if remaining_ms == 0 {
        // The budget is already spent: abandon the attempt without polling it.
        return Err(FscpOperationError::DeadlineExceeded);
    }

    let mut operation = pin!(operation);
    let mut timer = pin!(sleeper.sleep(remaining_ms));

    poll_fn(|cx| {
        if let Poll::Ready(result) = operation.as_mut().poll(cx) {
            return Poll::Ready(result);
        }
        if timer.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Err(FscpOperationError::DeadlineExceeded));
        }
        Poll::Pending
    })
    .await
}
