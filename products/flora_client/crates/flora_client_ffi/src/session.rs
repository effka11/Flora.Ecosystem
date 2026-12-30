//! Native session/auth orchestration behind the bridge (`ffi_abi.md` §2.5).
//!
//! The core owns the session: it signs in, stores the token pair through the host TokenStore,
//! keeps server verification/reset/completion tokens and pending two-factor credentials in
//! process memory (zeroized, never crossing the bridge) and drives refresh single-flight. Every
//! command answers with a closed [`SessionAuthResultDto`] and emits `session.state` whenever the
//! token-free [`SessionStateDto`] changes.
//!
//! ## State lock
//!
//! All mutable session data lives behind one process-wide mutex paired with a `Condvar` for
//! parallel API refresh waiters. Host callbacks are always invoked with the lock released; a
//! command re-checks its captured epoch before committing, so a `session.sign_out` that lands
//! while an HTTP call is in flight discards the stale result. TokenStore writes/clears and the
//! matching session commit are serialized by a separate auth-mutation guard, because refresh
//! leaders run on the API pool while `session.*` mutations run on the single worker.

use std::collections::BTreeMap;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use flora_client_bridge_contracts::{
    BridgeSessionStatus, SessionAuthErrorCode, SessionAuthResultDto, SessionAuthStatus,
    SessionCompleteProfileRequest, SessionPasswordResetCompleteRequest,
    SessionPasswordResetStartRequest, SessionPasswordResetVerifyRequest,
    SessionRegisterCancelRequest, SessionRegisterRequest, SessionRegisterVerifyRequest,
    SessionSignInRequest, SessionStateDto, SessionStateDtoChallengeError,
    SessionTwoFactorCodeRequest, SessionTwoFactorPasswordRequest,
};
use flora_client_native::{Clock, NativeClock, SessionMeta, SessionState, SessionTokens};
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use zeroize::{Zeroize, Zeroizing};

use crate::abi::{FFI_HOST_ERROR, FFI_TRANSPORT_TIMEOUT_MS};
use crate::async_engine::{JobOutcome, is_cancelled};
use crate::host_services::{self, HostDpopRequest, HostError, HostHttpRequest, HostHttpResponse};

/// Skew inside which an access token is refreshed proactively before an API call.
pub(crate) const ACCESS_REFRESH_SKEW_MS: u64 = 120_000;

/// Bound for an API call waiting on an in-flight refresh leader; it exceeds the worst host HTTP
/// timeout (connect + read) so only a stuck leader expires a waiter. Tests inject a millisecond
/// bound.
const REFRESH_WAIT_TIMEOUT_MS: u64 = FFI_TRANSPORT_TIMEOUT_MS * 2;

/// Existing host-call timeout mapping (`FFI_HOST_ERROR`, detail `host timeout`).
const REFRESH_WAIT_TIMEOUT_DETAIL: &str = "host timeout";

/// Completed refresh outcomes kept for waiters that joined the single-flight slot.
const REFRESH_OUTCOME_HISTORY: usize = 16;

/// Recent API requests whose observed refresh epoch is remembered so a 401 retry coalesces with a
/// refresh another parallel call already completed.
const TRACKED_REQUEST_REFRESH_EPOCHS: usize = 64;

/// One asynchronous session command.
pub(crate) enum SessionJob {
    SignIn(SessionSignInRequest),
    TwoFactorPassword(SessionTwoFactorPasswordRequest),
    TwoFactorCode(SessionTwoFactorCodeRequest),
    Register(SessionRegisterRequest),
    RegisterVerify(SessionRegisterVerifyRequest),
    RegisterCancel(SessionRegisterCancelRequest),
    PasswordResetStart(SessionPasswordResetStartRequest),
    PasswordResetVerify(SessionPasswordResetVerifyRequest),
    PasswordResetComplete(SessionPasswordResetCompleteRequest),
    CompleteProfile(SessionCompleteProfileRequest),
    Refresh { observed_refresh_epoch: u64 },
}

struct PendingLogin {
    identifier: Zeroizing<String>,
    password: Zeroizing<String>,
}

#[derive(Default)]
struct ResetPending {
    reset_token: Option<Zeroizing<String>>,
    completion_token: Option<Zeroizing<String>>,
}

struct SessionInner {
    state: SessionState,
    tokens: Option<SessionTokens>,
    pending_login: Option<PendingLogin>,
    registrations: BTreeMap<String, Zeroizing<String>>,
    resets: BTreeMap<String, ResetPending>,
    refreshing: bool,
    /// Attempt id of the current/last refresh leader; waiters match their shared outcome on it.
    refresh_attempt: u64,
    /// Outcomes of recently finished refresh attempts, keyed by attempt id.
    refresh_outcomes: BTreeMap<u64, ApiRefreshOutcome>,
    /// Refresh epoch observed by recent API requests, keyed by request id.
    request_refresh_epochs: BTreeMap<u64, u64>,
    /// Number of API calls currently waiting on the refresh slot (tests synchronise on it).
    #[cfg(test)]
    refresh_waiters: usize,
    /// Bumped by a successful login, `session.sign_out` and a 401 refresh clear: invalidates
    /// in-flight commits.
    epoch: u64,
    /// Token-generation counter: a queued refresh that observed an older value coalesces.
    refresh_epoch: u64,
    /// Set when a logout could not clear the host TokenStore: a following handshake must not
    /// restore the leftover pair until the store is cleared.
    restore_blocked: bool,
}

impl SessionInner {
    fn new() -> Self {
        Self {
            state: SessionState::Anonymous,
            tokens: None,
            pending_login: None,
            registrations: BTreeMap::new(),
            resets: BTreeMap::new(),
            refreshing: false,
            refresh_attempt: 0,
            refresh_outcomes: BTreeMap::new(),
            request_refresh_epochs: BTreeMap::new(),
            #[cfg(test)]
            refresh_waiters: 0,
            epoch: 0,
            refresh_epoch: 0,
            restore_blocked: false,
        }
    }

    fn is_authenticated(&self) -> bool {
        matches!(self.state, SessionState::Authenticated(_))
    }

    fn meta(&self) -> Option<SessionMeta> {
        match self.state {
            SessionState::Authenticated(meta) => Some(meta),
            _ => None,
        }
    }
}

struct SessionSlot {
    state: Mutex<SessionInner>,
    refresh_ready: Condvar,
}

static SESSION: OnceLock<SessionSlot> = OnceLock::new();

fn session_slot() -> &'static SessionSlot {
    SESSION.get_or_init(|| SessionSlot {
        state: Mutex::new(SessionInner::new()),
        refresh_ready: Condvar::new(),
    })
}

fn lock_session() -> MutexGuard<'static, SessionInner> {
    session_slot()
        .state
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Serializes host TokenStore writes/clears with the matching in-memory session commit: refresh
/// leaders run on the API pool while `session.*` mutations run on the single worker.
static AUTH_MUTATION: Mutex<()> = Mutex::new(());

fn lock_auth_mutation() -> MutexGuard<'static, ()> {
    AUTH_MUTATION.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Wake every API call waiting on the single-flight refresh slot.
fn notify_refresh_waiters() {
    session_slot().refresh_ready.notify_all();
}

#[cfg(test)]
static REFRESH_WAIT_BOUND_MS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(REFRESH_WAIT_TIMEOUT_MS);

fn refresh_wait_bound() -> Duration {
    #[cfg(test)]
    let millis = REFRESH_WAIT_BOUND_MS.load(std::sync::atomic::Ordering::SeqCst);
    #[cfg(not(test))]
    let millis = REFRESH_WAIT_TIMEOUT_MS;
    Duration::from_millis(millis)
}

#[cfg(test)]
pub(crate) fn set_refresh_wait_bound_for_tests(millis: u64) {
    REFRESH_WAIT_BOUND_MS.store(millis, std::sync::atomic::Ordering::SeqCst);
}

#[cfg(test)]
pub(crate) fn refresh_waiters_for_tests() -> usize {
    lock_session().refresh_waiters
}

#[cfg(test)]
pub(crate) fn refresh_busy_for_tests() -> bool {
    lock_session().refreshing
}

fn session_epoch() -> u64 {
    lock_session().epoch
}

/// Token-generation counter for coalescing a refresh submitted before another one finished.
#[must_use]
pub(crate) fn refresh_epoch() -> u64 {
    lock_session().refresh_epoch
}

/// The token-free session state of the process, as the bridge event carries it.
#[must_use]
pub(crate) fn state_dto() -> SessionStateDto {
    let session = lock_session();
    match &session.state {
        SessionState::Authenticated(meta) => SessionStateDto {
            status: BridgeSessionStatus::Authenticated,
            expires_at_ms: Some(meta.expires_at_ms),
            requires_profile_completion: Some(meta.requires_profile_completion),
            two_factor_enabled: Some(meta.two_factor_enabled),
            challenge_error: None,
        },
        SessionState::TwoFactorPending { error } => SessionStateDto {
            status: BridgeSessionStatus::TwoFactorPending,
            expires_at_ms: None,
            requires_profile_completion: None,
            two_factor_enabled: None,
            challenge_error: error
                .as_deref()
                .filter(|text| !text.trim().is_empty())
                .and_then(|text| SessionStateDtoChallengeError::try_from(text.to_owned()).ok()),
        },
        SessionState::Anonymous => SessionStateDto {
            status: BridgeSessionStatus::Anonymous,
            expires_at_ms: None,
            requires_profile_completion: None,
            two_factor_enabled: None,
            challenge_error: None,
        },
        _ => SessionStateDto {
            status: BridgeSessionStatus::Anonymous,
            expires_at_ms: None,
            requires_profile_completion: None,
            two_factor_enabled: None,
            challenge_error: None,
        },
    }
}

/// The current access token when the session is authenticated.
#[must_use]
pub(crate) fn access_token() -> Option<String> {
    let session = lock_session();
    if !session.is_authenticated() {
        return None;
    }
    session
        .tokens
        .as_ref()
        .map(|tokens| tokens.access().to_owned())
        .filter(|token| !token.is_empty())
}

/// Restore a persisted token pair from the host TokenStore after the handshake.
///
/// A store failure or missing pair leaves the session anonymous (fail-closed); the identity is
/// only taken from a loadable, non-empty pair.
pub(crate) fn restore_session() -> bool {
    if lock_session().restore_blocked {
        // A previous logout could not clear the host TokenStore; retry the clear on the handshake
        // and keep the session anonymous, otherwise the leftover pair would resurrect it.
        if host_services::tokens_clear().is_ok() {
            clear_restore_blocked();
        }
        return false;
    }
    let Ok(Some(tokens)) = host_services::tokens_load() else {
        return false;
    };
    if tokens.access().is_empty() || tokens.refresh().is_empty() {
        return false;
    }
    let restored = {
        let mut session = lock_session();
        if session.is_authenticated() {
            return false;
        }
        let meta = SessionMeta::new(tokens.expires_at_ms());
        session.state = SessionState::Authenticated(meta);
        session.tokens = Some(tokens);
        session.refreshing = false;
        session.epoch = session.epoch.saturating_add(1);
        session.refresh_epoch = session.refresh_epoch.saturating_add(1);
        true
    };
    notify_refresh_waiters();
    restored
}

/// Drop every in-process session datum on `session.sign_out` (host store clear is the caller's
/// job so no callback runs under the runtime lock unless the worker owns it).
pub(crate) fn sign_out_local() {
    {
        let _auth = lock_auth_mutation();
        let mut session = lock_session();
        session.state = SessionState::Anonymous;
        session.tokens = None;
        session.pending_login = None;
        session.registrations.clear();
        session.resets.clear();
        session.refreshing = false;
        session.restore_blocked = false;
        session.request_refresh_epochs.clear();
        session.epoch = session.epoch.saturating_add(1);
        session.refresh_epoch = session.refresh_epoch.saturating_add(1);
    }
    notify_refresh_waiters();
}

/// Block restoring the host token pair until a pending logout clear succeeds.
pub(crate) fn mark_restore_blocked() {
    lock_session().restore_blocked = true;
}

/// Lift the restore block once the host TokenStore no longer holds a leftover pair.
pub(crate) fn clear_restore_blocked() {
    lock_session().restore_blocked = false;
}

#[cfg(test)]
pub(crate) fn reset_for_tests() {
    *lock_session() = SessionInner::new();
    REFRESH_WAIT_BOUND_MS.store(REFRESH_WAIT_TIMEOUT_MS, std::sync::atomic::Ordering::SeqCst);
    notify_refresh_waiters();
}

fn normalize_email(raw: &str) -> String {
    raw.trim().to_lowercase()
}

fn now_ms() -> u64 {
    NativeClock.now_ms()
}

fn meta_needs_refresh(meta: SessionMeta, skew_ms: u64) -> bool {
    now_ms().saturating_add(skew_ms) >= meta.expires_at_ms
}

fn ok_result(request_id: u64, status: SessionAuthStatus) -> SessionAuthResultDto {
    SessionAuthResultDto {
        request_id,
        status,
        error_code: None,
    }
}

fn rejected_result(request_id: u64, code: SessionAuthErrorCode) -> SessionAuthResultDto {
    SessionAuthResultDto {
        request_id,
        status: SessionAuthStatus::Rejected,
        error_code: Some(code),
    }
}

enum SessionFailure {
    Internal(&'static str),
}

#[derive(Clone, Copy)]
enum Endpoint {
    Login,
    TwoFactorPassword,
    TwoFactorCode,
    Register,
    RegisterVerify,
    RegisterCancel,
    PasswordResetStart,
    PasswordResetVerify,
    PasswordResetComplete,
    CompleteProfile,
    TwoFactorSetup,
    TwoFactorEnable,
    Refresh,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoginPayload {
    access_token: String,
    refresh_token: String,
    expires_at: String,
    #[serde(default)]
    requires_profile_completion: bool,
}

struct ParsedLogin {
    access_token: String,
    refresh_token: String,
    expires_at_ms: u64,
    requires_profile_completion: bool,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegisterInitPayload {
    verification_token: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct PasswordResetStartPayload {
    reset_token: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct PasswordResetVerifyPayload {
    completion_token: String,
}

#[derive(serde::Deserialize)]
struct PasswordResetCompletePayload {
    ok: bool,
}

fn parse_expires_at_ms(text: &str) -> Option<u64> {
    let parsed = OffsetDateTime::parse(text.trim(), &Rfc3339).ok()?;
    let millis = parsed.unix_timestamp().checked_mul(1000)? + i64::from(parsed.millisecond());
    Some(u64::try_from(millis).unwrap_or(0))
}

fn parse_login_payload(text: &str) -> Option<ParsedLogin> {
    let payload: LoginPayload = serde_json::from_str(text).ok()?;
    if payload.access_token.trim().is_empty() || payload.refresh_token.trim().is_empty() {
        return None;
    }
    let expires_at_ms = parse_expires_at_ms(&payload.expires_at)?;
    Some(ParsedLogin {
        access_token: payload.access_token,
        refresh_token: payload.refresh_token,
        expires_at_ms,
        requires_profile_completion: payload.requires_profile_completion,
    })
}

/// `Some(error)` when the 200 body is a two-factor challenge instead of a token pair.
fn two_factor_challenge(text: &str) -> Option<Option<String>> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let required = value
        .get("requiresTwoFactor")
        .or_else(|| value.get("RequiresTwoFactor"))
        .and_then(serde_json::Value::as_bool)?;
    if !required {
        return None;
    }
    let error = ["error", "Error", "errorMessage", "ErrorMessage"]
        .iter()
        .find_map(|key| value.get(*key).and_then(serde_json::Value::as_str))
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    Some(error)
}

fn error_code_lower(body: Option<&str>) -> Option<String> {
    let text = body?;
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    ["code", "Code"]
        .iter()
        .find_map(|key| value.get(*key).and_then(serde_json::Value::as_str))
        .map(str::to_ascii_lowercase)
}

fn error_message(body: Option<&str>) -> Option<String> {
    let text = body?;
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    ["error", "Error", "errorMessage", "ErrorMessage"]
        .iter()
        .find_map(|key| value.get(*key).and_then(serde_json::Value::as_str))
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn error_indicates_expired(body: Option<&str>) -> bool {
    if let Some(code) = error_code_lower(body)
        && (code.contains("expired") || code.contains("invalid_token"))
    {
        return true;
    }
    error_message(body).is_some_and(|message| {
        let lower = message.to_lowercase();
        lower.contains("expired") || lower.contains("истек")
    })
}

fn classify_failure(endpoint: Endpoint, status: u16, body: Option<&str>) -> SessionAuthErrorCode {
    if let Some(code) = error_code_lower(body) {
        if code.contains("expired") {
            return SessionAuthErrorCode::ExpiredCode;
        }
        if code.contains("invalid_code") {
            return SessionAuthErrorCode::InvalidCode;
        }
        if code.contains("invalid_token") {
            return SessionAuthErrorCode::ExpiredCode;
        }
        if code.contains("rate_limited") {
            return SessionAuthErrorCode::RateLimited;
        }
        if code.contains("blocked") {
            return SessionAuthErrorCode::AccountBlocked;
        }
        if code.contains("upgrade") {
            return SessionAuthErrorCode::UpgradeRequired;
        }
    }
    if matches!(status, 400 | 401) && error_indicates_expired(body) {
        return SessionAuthErrorCode::ExpiredCode;
    }
    match status {
        400 => match endpoint {
            Endpoint::TwoFactorSetup => SessionAuthErrorCode::InvalidCredentials,
            Endpoint::TwoFactorEnable => SessionAuthErrorCode::InvalidCode,
            _ => SessionAuthErrorCode::Malformed,
        },
        401 => match endpoint {
            Endpoint::RegisterVerify
            | Endpoint::PasswordResetVerify
            | Endpoint::PasswordResetComplete
            | Endpoint::TwoFactorCode
            | Endpoint::TwoFactorEnable => SessionAuthErrorCode::InvalidCode,
            _ => SessionAuthErrorCode::InvalidCredentials,
        },
        403 => SessionAuthErrorCode::AccountBlocked,
        409 => SessionAuthErrorCode::Conflict,
        426 => SessionAuthErrorCode::UpgradeRequired,
        429 => SessionAuthErrorCode::RateLimited,
        500..=599 => SessionAuthErrorCode::Unavailable,
        _ => SessionAuthErrorCode::Unknown,
    }
}

fn call_http(
    method: &str,
    path_and_query: &str,
    body: Option<serde_json::Value>,
    access_token: Option<&str>,
) -> Result<HostHttpResponse, HostError> {
    let body_text = body
        .map(|value| serde_json::to_string(&value))
        .transpose()
        .map_err(|_| HostError::Protocol)?;
    let mut headers = BTreeMap::new();
    if body_text.is_some() {
        headers.insert("content-type".to_owned(), "application/json".to_owned());
    }
    if let Some(token) = access_token {
        headers.insert("authorization".to_owned(), format!("Bearer {token}"));
    }
    let proof = host_services::dpop_sign(&HostDpopRequest {
        method: method.to_owned(),
        path_and_query: path_and_query.to_owned(),
        access_token: access_token.map(str::to_owned),
    })
    .map_err(|_| HostError::Unavailable)?;
    if let Some(proof) = proof
        && !proof.trim().is_empty()
    {
        headers.insert("dpop".to_owned(), proof);
    }
    host_services::http_execute(&HostHttpRequest {
        method: method.to_owned(),
        path_and_query: path_and_query.to_owned(),
        headers,
        body: body_text,
    })
}

fn host_network_to_auth_error(error: HostError) -> Result<(), SessionFailure> {
    match error {
        HostError::Network | HostError::Timeout | HostError::Storage => Ok(()),
        HostError::Unavailable | HostError::Protocol => {
            Err(SessionFailure::Internal("session: host HTTP failed"))
        }
    }
}

fn clear_tokens_host() -> Result<(), HostError> {
    host_services::tokens_clear()
}

fn commit_login(
    guard_epoch: u64,
    meta: SessionMeta,
    tokens: SessionTokens,
    clear_pending_login: bool,
    remove_registration: Option<&str>,
) -> bool {
    let committed = {
        let mut session = lock_session();
        if session.epoch != guard_epoch {
            return false;
        }
        session.state = SessionState::Authenticated(meta);
        session.tokens = Some(tokens);
        session.refreshing = false;
        session.epoch = session.epoch.saturating_add(1);
        session.refresh_epoch = session.refresh_epoch.saturating_add(1);
        if clear_pending_login {
            session.pending_login = None;
        }
        if let Some(email) = remove_registration {
            session.registrations.remove(email);
        }
        true
    };
    notify_refresh_waiters();
    committed
}

/// Store the pair through the host TokenStore and commit the authenticated session.
fn complete_login(
    request_id: u64,
    guard_epoch: u64,
    login: ParsedLogin,
    two_factor_enabled: bool,
    clear_pending_login: bool,
    remove_registration: Option<&str>,
) -> Result<SessionAuthResultDto, SessionFailure> {
    if is_cancelled(request_id) {
        return Ok(rejected_result(
            request_id,
            SessionAuthErrorCode::Unavailable,
        ));
    }
    let _auth = lock_auth_mutation();
    // A refresh leader on the API pool may commit while the login HTTP call is in flight; the
    // stale login must not overwrite and then roll back the already committed token pair.
    if !epoch_matches(guard_epoch) {
        return Ok(rejected_result(
            request_id,
            SessionAuthErrorCode::Unavailable,
        ));
    }
    let tokens = SessionTokens::new(login.access_token, login.refresh_token, login.expires_at_ms);
    match host_services::tokens_store(&tokens) {
        Ok(()) => clear_restore_blocked(),
        Err(HostError::Storage) => {
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
        Err(_) => {
            return Err(SessionFailure::Internal("session: token store unavailable"));
        }
    }
    if is_cancelled(request_id) {
        if clear_tokens_host().is_err() {
            mark_restore_blocked();
            return Err(SessionFailure::Internal(
                "session: token store rollback failed",
            ));
        }
        return Ok(rejected_result(
            request_id,
            SessionAuthErrorCode::Unavailable,
        ));
    }
    let meta = SessionMeta::new(login.expires_at_ms)
        .with_profile_completion(login.requires_profile_completion)
        .with_two_factor(two_factor_enabled);
    if !commit_login(
        guard_epoch,
        meta,
        tokens,
        clear_pending_login,
        remove_registration,
    ) {
        if clear_tokens_host().is_err() {
            mark_restore_blocked();
            return Err(SessionFailure::Internal(
                "session: token store rollback failed",
            ));
        }
        return Ok(rejected_result(
            request_id,
            SessionAuthErrorCode::Unavailable,
        ));
    }
    Ok(ok_result(request_id, SessionAuthStatus::Authenticated))
}

fn apply_pending_login(
    guard_epoch: u64,
    pending: PendingLogin,
    error: Option<String>,
) -> Option<bool> {
    let result = {
        let mut session = lock_session();
        if session.epoch != guard_epoch {
            return None;
        }
        let had_tokens = session.tokens.is_some();
        session.state = SessionState::TwoFactorPending { error };
        session.tokens = None;
        session.pending_login = Some(pending);
        session.refreshing = false;
        session.epoch = session.epoch.saturating_add(1);
        Some(had_tokens)
    };
    notify_refresh_waiters();
    result
}

fn reset_challenge_after_rejection(guard_epoch: u64) {
    let cleared = {
        let mut session = lock_session();
        if session.epoch != guard_epoch {
            return;
        }
        session.pending_login = None;
        if matches!(session.state, SessionState::TwoFactorPending { .. }) {
            session.state = SessionState::Anonymous;
            session.refreshing = false;
            true
        } else {
            false
        }
    };
    if cleared {
        notify_refresh_waiters();
    }
}

fn snapshot_pending_login() -> Option<(Zeroizing<String>, Zeroizing<String>)> {
    let session = lock_session();
    session.pending_login.as_ref().map(|pending| {
        (
            Zeroizing::new(pending.identifier.as_str().to_owned()),
            Zeroizing::new(pending.password.as_str().to_owned()),
        )
    })
}

fn update_pending_challenge(
    guard_epoch: u64,
    error: Option<String>,
    new_password: Option<&str>,
) -> bool {
    let mut session = lock_session();
    if session.epoch != guard_epoch {
        return false;
    }
    if let Some(password) = new_password
        && let Some(pending) = session.pending_login.as_mut()
    {
        pending.password = Zeroizing::new(password.to_owned());
    }
    if let SessionState::TwoFactorPending { error: slot } = &mut session.state {
        *slot = error;
    }
    true
}

fn set_two_factor_enabled(guard_epoch: u64, enabled: bool) -> bool {
    let mut session = lock_session();
    if session.epoch != guard_epoch {
        return false;
    }
    if let SessionState::Authenticated(meta) = session.state {
        session.state = SessionState::Authenticated(meta.with_two_factor(enabled));
    }
    true
}

fn set_profile_completion(guard_epoch: u64, required: bool) -> bool {
    let mut session = lock_session();
    if session.epoch != guard_epoch {
        return false;
    }
    if let SessionState::Authenticated(meta) = session.state {
        session.state = SessionState::Authenticated(meta.with_profile_completion(required));
    }
    true
}

fn sign_in(
    request_id: u64,
    request: SessionSignInRequest,
) -> Result<SessionAuthResultDto, SessionFailure> {
    let guard_epoch = session_epoch();
    let identifier = request.identifier.as_str().to_owned();
    let password = Zeroizing::new(request.password.as_str().to_owned());
    let body = json!({"email": identifier, "password": password.as_str()});
    let response = match call_http("POST", "/api/auth/login", Some(body), None) {
        Ok(response) => response,
        Err(error) => {
            host_network_to_auth_error(error)?;
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
    };
    if response.status == 200 {
        let mut text = response.body.unwrap_or_default();
        if let Some(error) = two_factor_challenge(&text) {
            text.zeroize();
            if is_cancelled(request_id) {
                return Ok(rejected_result(
                    request_id,
                    SessionAuthErrorCode::Unavailable,
                ));
            }
            let pending = PendingLogin {
                identifier: Zeroizing::new(identifier),
                password,
            };
            let applied = {
                let _auth = lock_auth_mutation();
                let applied = apply_pending_login(guard_epoch, pending, error);
                if matches!(applied, Some(true)) && clear_tokens_host().is_err() {
                    return Err(SessionFailure::Internal(
                        "session.signIn: token store rollback failed",
                    ));
                }
                applied
            };
            if applied.is_none() {
                return Ok(rejected_result(
                    request_id,
                    SessionAuthErrorCode::Unavailable,
                ));
            }
            if is_cancelled(request_id) {
                return Ok(rejected_result(
                    request_id,
                    SessionAuthErrorCode::Unavailable,
                ));
            }
            return Ok(ok_result(request_id, SessionAuthStatus::TwoFactorRequired));
        }
        let Some(login) = parse_login_payload(&text) else {
            text.zeroize();
            return Err(SessionFailure::Internal(
                "session.signIn: malformed login response",
            ));
        };
        text.zeroize();
        return complete_login(request_id, guard_epoch, login, false, true, None);
    }
    let code = classify_failure(Endpoint::Login, response.status, response.body.as_deref());
    reset_challenge_after_rejection(guard_epoch);
    Ok(rejected_result(request_id, code))
}

fn two_factor_password(
    request_id: u64,
    request: SessionTwoFactorPasswordRequest,
) -> Result<SessionAuthResultDto, SessionFailure> {
    let password = Zeroizing::new(request.password.as_str().to_owned());
    if let Some((identifier, _)) = snapshot_pending_login() {
        let guard_epoch = session_epoch();
        let body = json!({"email": identifier.as_str(), "password": password.as_str()});
        let response = match call_http("POST", "/api/auth/login", Some(body), None) {
            Ok(response) => response,
            Err(error) => {
                host_network_to_auth_error(error)?;
                return Ok(rejected_result(
                    request_id,
                    SessionAuthErrorCode::Unavailable,
                ));
            }
        };
        if response.status == 200 {
            let mut text = response.body.unwrap_or_default();
            if let Some(error) = two_factor_challenge(&text) {
                text.zeroize();
                if !update_pending_challenge(guard_epoch, error, Some(password.as_str())) {
                    return Ok(rejected_result(
                        request_id,
                        SessionAuthErrorCode::Unavailable,
                    ));
                }
                return Ok(ok_result(request_id, SessionAuthStatus::TwoFactorRequired));
            }
            let Some(login) = parse_login_payload(&text) else {
                text.zeroize();
                return Err(SessionFailure::Internal(
                    "session.twoFactorPassword: malformed login response",
                ));
            };
            text.zeroize();
            return complete_login(request_id, guard_epoch, login, true, true, None);
        }
        let code = classify_failure(
            Endpoint::TwoFactorPassword,
            response.status,
            response.body.as_deref(),
        );
        return Ok(rejected_result(request_id, code));
    }

    let guard_epoch = session_epoch();
    let Some(access) = access_token() else {
        return Ok(rejected_result(
            request_id,
            SessionAuthErrorCode::InvalidCredentials,
        ));
    };
    let body = json!({"password": password.as_str()});
    let response = match call_http("POST", "/api/auth/me/2fa/setup", Some(body), Some(&access)) {
        Ok(response) => response,
        Err(error) => {
            host_network_to_auth_error(error)?;
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
    };
    if (200..=299).contains(&response.status) {
        if !set_two_factor_enabled(guard_epoch, false) {
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
        return Ok(ok_result(request_id, SessionAuthStatus::Completed));
    }
    let code = classify_failure(
        Endpoint::TwoFactorSetup,
        response.status,
        response.body.as_deref(),
    );
    Ok(rejected_result(request_id, code))
}

fn two_factor_code(
    request_id: u64,
    request: SessionTwoFactorCodeRequest,
) -> Result<SessionAuthResultDto, SessionFailure> {
    let code = Zeroizing::new(request.code.as_str().to_owned());
    if let Some((identifier, password)) = snapshot_pending_login() {
        let guard_epoch = session_epoch();
        let body = json!({
            "email": identifier.as_str(),
            "password": password.as_str(),
            "twoFactorCode": code.as_str(),
        });
        let response = match call_http("POST", "/api/auth/login", Some(body), None) {
            Ok(response) => response,
            Err(error) => {
                host_network_to_auth_error(error)?;
                return Ok(rejected_result(
                    request_id,
                    SessionAuthErrorCode::Unavailable,
                ));
            }
        };
        if response.status == 200 {
            let mut text = response.body.unwrap_or_default();
            if let Some(error) = two_factor_challenge(&text) {
                text.zeroize();
                if !update_pending_challenge(guard_epoch, error, None) {
                    return Ok(rejected_result(
                        request_id,
                        SessionAuthErrorCode::Unavailable,
                    ));
                }
                return Ok(rejected_result(
                    request_id,
                    SessionAuthErrorCode::InvalidCode,
                ));
            }
            let Some(login) = parse_login_payload(&text) else {
                text.zeroize();
                return Err(SessionFailure::Internal(
                    "session.twoFactorCode: malformed login response",
                ));
            };
            text.zeroize();
            return complete_login(request_id, guard_epoch, login, true, true, None);
        }
        let failure = classify_failure(
            Endpoint::TwoFactorCode,
            response.status,
            response.body.as_deref(),
        );
        if matches!(
            failure,
            SessionAuthErrorCode::InvalidCode | SessionAuthErrorCode::ExpiredCode
        ) {
            let error = error_message(response.body.as_deref());
            if !update_pending_challenge(guard_epoch, error, None) {
                return Ok(rejected_result(
                    request_id,
                    SessionAuthErrorCode::Unavailable,
                ));
            }
        }
        return Ok(rejected_result(request_id, failure));
    }

    let guard_epoch = session_epoch();
    let Some(access) = access_token() else {
        return Ok(rejected_result(
            request_id,
            SessionAuthErrorCode::InvalidCredentials,
        ));
    };
    let body = json!({"code": code.as_str()});
    let response = match call_http("POST", "/api/auth/me/2fa/enable", Some(body), Some(&access)) {
        Ok(response) => response,
        Err(error) => {
            host_network_to_auth_error(error)?;
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
    };
    if (200..=299).contains(&response.status) {
        if !set_two_factor_enabled(guard_epoch, true) {
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
        return Ok(ok_result(request_id, SessionAuthStatus::Completed));
    }
    let failure = classify_failure(
        Endpoint::TwoFactorEnable,
        response.status,
        response.body.as_deref(),
    );
    Ok(rejected_result(request_id, failure))
}

fn register(
    request_id: u64,
    request: SessionRegisterRequest,
) -> Result<SessionAuthResultDto, SessionFailure> {
    let guard_epoch = session_epoch();
    let email_key = normalize_email(request.email.as_str());
    let password = Zeroizing::new(request.password.as_str().to_owned());
    let body = json!({"email": request.email.as_str(), "password": password.as_str()});
    let response = match call_http("POST", "/api/auth/register", Some(body), None) {
        Ok(response) => response,
        Err(error) => {
            host_network_to_auth_error(error)?;
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
    };
    if response.status == 200 {
        let text = response.body.unwrap_or_default();
        let Ok(payload) = serde_json::from_str::<RegisterInitPayload>(&text) else {
            return Err(SessionFailure::Internal(
                "session.register: malformed register response",
            ));
        };
        if payload.verification_token.trim().is_empty() {
            return Err(SessionFailure::Internal(
                "session.register: empty verification token",
            ));
        }
        if is_cancelled(request_id) {
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
        let stored = {
            let mut session = lock_session();
            if session.epoch != guard_epoch {
                false
            } else {
                session
                    .registrations
                    .insert(email_key, Zeroizing::new(payload.verification_token));
                true
            }
        };
        if !stored {
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
        return Ok(ok_result(
            request_id,
            SessionAuthStatus::VerificationPending,
        ));
    }
    let failure = classify_failure(
        Endpoint::Register,
        response.status,
        response.body.as_deref(),
    );
    Ok(rejected_result(request_id, failure))
}

fn register_verify(
    request_id: u64,
    request: SessionRegisterVerifyRequest,
) -> Result<SessionAuthResultDto, SessionFailure> {
    let guard_epoch = session_epoch();
    let email_key = normalize_email(request.email.as_str());
    let token = {
        let session = lock_session();
        session
            .registrations
            .get(&email_key)
            .map(|token| Zeroizing::new(token.as_str().to_owned()))
    };
    let Some(token) = token else {
        return Ok(rejected_result(
            request_id,
            SessionAuthErrorCode::ExpiredCode,
        ));
    };
    let code = Zeroizing::new(request.code.as_str().to_owned());
    let body = json!({
        "verificationToken": token.as_str(),
        "code": code.as_str(),
    });
    let response = match call_http("POST", "/api/auth/verify-registration", Some(body), None) {
        Ok(response) => response,
        Err(error) => {
            host_network_to_auth_error(error)?;
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
    };
    if response.status == 200 {
        let mut text = response.body.unwrap_or_default();
        let Some(login) = parse_login_payload(&text) else {
            text.zeroize();
            return Err(SessionFailure::Internal(
                "session.registerVerify: malformed login response",
            ));
        };
        text.zeroize();
        return complete_login(
            request_id,
            guard_epoch,
            login,
            false,
            true,
            Some(email_key.as_str()),
        );
    }
    let failure = classify_failure(
        Endpoint::RegisterVerify,
        response.status,
        response.body.as_deref(),
    );
    if matches!(
        failure,
        SessionAuthErrorCode::ExpiredCode | SessionAuthErrorCode::Conflict
    ) {
        let mut session = lock_session();
        if session.epoch == guard_epoch {
            session.registrations.remove(&email_key);
        }
    }
    Ok(rejected_result(request_id, failure))
}

fn register_cancel(
    request_id: u64,
    request: SessionRegisterCancelRequest,
) -> Result<SessionAuthResultDto, SessionFailure> {
    let guard_epoch = session_epoch();
    let email_key = normalize_email(request.email.as_str());
    let token = {
        let session = lock_session();
        session
            .registrations
            .get(&email_key)
            .map(|token| Zeroizing::new(token.as_str().to_owned()))
    };
    let Some(token) = token else {
        return Ok(ok_result(request_id, SessionAuthStatus::Completed));
    };
    let body = json!({"verificationToken": token.as_str()});
    let response = call_http("POST", "/api/auth/cancel-registration", Some(body), None);
    {
        let mut session = lock_session();
        if session.epoch == guard_epoch {
            session.registrations.remove(&email_key);
        }
    }
    match response {
        Ok(response) if (200..=299).contains(&response.status) => {
            Ok(ok_result(request_id, SessionAuthStatus::Completed))
        }
        Ok(response) => {
            let failure = classify_failure(
                Endpoint::RegisterCancel,
                response.status,
                response.body.as_deref(),
            );
            Ok(rejected_result(request_id, failure))
        }
        Err(HostError::Network | HostError::Timeout | HostError::Storage) => Ok(rejected_result(
            request_id,
            SessionAuthErrorCode::Unavailable,
        )),
        Err(_) => Err(SessionFailure::Internal(
            "session.registerCancel: host HTTP failed",
        )),
    }
}

fn password_reset_start(
    request_id: u64,
    request: SessionPasswordResetStartRequest,
) -> Result<SessionAuthResultDto, SessionFailure> {
    let guard_epoch = session_epoch();
    let email_key = normalize_email(request.email.as_str());
    let body = json!({"email": request.email.as_str()});
    let response = match call_http("POST", "/api/auth/password-reset/start", Some(body), None) {
        Ok(response) => response,
        Err(error) => {
            host_network_to_auth_error(error)?;
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
    };
    if response.status == 200 {
        let text = response.body.unwrap_or_default();
        let Ok(payload) = serde_json::from_str::<PasswordResetStartPayload>(&text) else {
            return Err(SessionFailure::Internal(
                "session.passwordResetStart: malformed response",
            ));
        };
        if payload.reset_token.trim().is_empty() {
            return Err(SessionFailure::Internal(
                "session.passwordResetStart: empty reset token",
            ));
        }
        if is_cancelled(request_id) {
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
        let stored = {
            let mut session = lock_session();
            if session.epoch != guard_epoch {
                false
            } else {
                session.resets.insert(
                    email_key,
                    ResetPending {
                        reset_token: Some(Zeroizing::new(payload.reset_token)),
                        completion_token: None,
                    },
                );
                true
            }
        };
        if !stored {
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
        return Ok(ok_result(
            request_id,
            SessionAuthStatus::VerificationPending,
        ));
    }
    let failure = classify_failure(
        Endpoint::PasswordResetStart,
        response.status,
        response.body.as_deref(),
    );
    Ok(rejected_result(request_id, failure))
}

fn password_reset_verify(
    request_id: u64,
    request: SessionPasswordResetVerifyRequest,
) -> Result<SessionAuthResultDto, SessionFailure> {
    let guard_epoch = session_epoch();
    let email_key = normalize_email(request.email.as_str());
    let token = {
        let session = lock_session();
        session
            .resets
            .get(&email_key)
            .and_then(|pending| pending.reset_token.as_ref())
            .map(|token| Zeroizing::new(token.as_str().to_owned()))
    };
    let Some(token) = token else {
        return Ok(rejected_result(
            request_id,
            SessionAuthErrorCode::ExpiredCode,
        ));
    };
    let code = Zeroizing::new(request.code.as_str().to_owned());
    let body = json!({"resetToken": token.as_str(), "code": code.as_str()});
    let response = match call_http("POST", "/api/auth/password-reset/verify", Some(body), None) {
        Ok(response) => response,
        Err(error) => {
            host_network_to_auth_error(error)?;
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
    };
    if response.status == 200 {
        let text = response.body.unwrap_or_default();
        let Ok(payload) = serde_json::from_str::<PasswordResetVerifyPayload>(&text) else {
            return Err(SessionFailure::Internal(
                "session.passwordResetVerify: malformed response",
            ));
        };
        if payload.completion_token.trim().is_empty() {
            return Err(SessionFailure::Internal(
                "session.passwordResetVerify: empty completion token",
            ));
        }
        let stored = {
            let mut session = lock_session();
            if session.epoch != guard_epoch {
                false
            } else {
                let entry = session.resets.entry(email_key).or_default();
                entry.reset_token = None;
                entry.completion_token = Some(Zeroizing::new(payload.completion_token));
                true
            }
        };
        if !stored {
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
        return Ok(ok_result(request_id, SessionAuthStatus::Completed));
    }
    let failure = classify_failure(
        Endpoint::PasswordResetVerify,
        response.status,
        response.body.as_deref(),
    );
    if matches!(failure, SessionAuthErrorCode::ExpiredCode) {
        let mut session = lock_session();
        if session.epoch == guard_epoch {
            session.resets.remove(&email_key);
        }
    }
    Ok(rejected_result(request_id, failure))
}

fn password_reset_complete(
    request_id: u64,
    request: SessionPasswordResetCompleteRequest,
) -> Result<SessionAuthResultDto, SessionFailure> {
    let guard_epoch = session_epoch();
    let email_key = normalize_email(request.email.as_str());
    let token = {
        let session = lock_session();
        session
            .resets
            .get(&email_key)
            .and_then(|pending| pending.completion_token.as_ref())
            .map(|token| Zeroizing::new(token.as_str().to_owned()))
    };
    let Some(token) = token else {
        return Ok(rejected_result(
            request_id,
            SessionAuthErrorCode::ExpiredCode,
        ));
    };
    let new_password = Zeroizing::new(request.new_password.as_str().to_owned());
    let body = json!({
        "completionToken": token.as_str(),
        "newPassword": new_password.as_str(),
    });
    let response = match call_http(
        "POST",
        "/api/auth/password-reset/complete",
        Some(body),
        None,
    ) {
        Ok(response) => response,
        Err(error) => {
            host_network_to_auth_error(error)?;
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
    };
    if response.status == 200 {
        let text = response.body.unwrap_or_default();
        let Ok(payload) = serde_json::from_str::<PasswordResetCompletePayload>(&text) else {
            return Err(SessionFailure::Internal(
                "session.passwordResetComplete: malformed response",
            ));
        };
        if !payload.ok {
            return Err(SessionFailure::Internal(
                "session.passwordResetComplete: not ok",
            ));
        }
        let mut session = lock_session();
        if session.epoch == guard_epoch {
            session.resets.remove(&email_key);
        }
        return Ok(ok_result(request_id, SessionAuthStatus::Completed));
    }
    let failure = classify_failure(
        Endpoint::PasswordResetComplete,
        response.status,
        response.body.as_deref(),
    );
    if matches!(failure, SessionAuthErrorCode::ExpiredCode) {
        let mut session = lock_session();
        if session.epoch == guard_epoch {
            session.resets.remove(&email_key);
        }
    }
    Ok(rejected_result(request_id, failure))
}

fn complete_profile(
    request_id: u64,
    request: SessionCompleteProfileRequest,
) -> Result<SessionAuthResultDto, SessionFailure> {
    let guard_epoch = session_epoch();
    let Some(access) = access_token() else {
        return Ok(rejected_result(
            request_id,
            SessionAuthErrorCode::InvalidCredentials,
        ));
    };
    let body = json!({
        "displayName": request.display_name.as_str(),
        "username": request.username.as_str(),
    });
    let response = match call_http("PATCH", "/api/auth/profile", Some(body), Some(&access)) {
        Ok(response) => response,
        Err(error) => {
            host_network_to_auth_error(error)?;
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
    };
    if (200..=299).contains(&response.status) {
        if !set_profile_completion(guard_epoch, false) {
            return Ok(rejected_result(
                request_id,
                SessionAuthErrorCode::Unavailable,
            ));
        }
        return Ok(ok_result(request_id, SessionAuthStatus::Completed));
    }
    let failure = classify_failure(
        Endpoint::CompleteProfile,
        response.status,
        response.body.as_deref(),
    );
    Ok(rejected_result(request_id, failure))
}

enum RefreshResult {
    Refreshed,
    Invalid,
    Transient(SessionAuthErrorCode),
    NotAuthenticated,
    Conflict,
    Internal(&'static str),
}

fn api_outcome_of(result: &RefreshResult) -> ApiRefreshOutcome {
    match result {
        RefreshResult::Refreshed => ApiRefreshOutcome::Refreshed,
        RefreshResult::Invalid => ApiRefreshOutcome::Invalid,
        RefreshResult::Transient(_) => ApiRefreshOutcome::Transient,
        RefreshResult::NotAuthenticated => ApiRefreshOutcome::NotAuthenticated,
        RefreshResult::Conflict => ApiRefreshOutcome::Fresh,
        RefreshResult::Internal(detail) => ApiRefreshOutcome::Internal(detail),
    }
}

/// Release one attempt's refreshed slot, publish its outcome to waiters and wake them.
fn finish_refresh_failure(attempt: u64, result: RefreshResult) -> RefreshResult {
    let outcome = api_outcome_of(&result);
    {
        let mut session = lock_session();
        finish_refresh_attempt_locked(&mut session, attempt, outcome);
    }
    notify_refresh_waiters();
    result
}

fn finish_refresh_attempt_locked(
    session: &mut SessionInner,
    attempt: u64,
    outcome: ApiRefreshOutcome,
) {
    if session.refreshing && session.refresh_attempt == attempt {
        session.refreshing = false;
    }
    session.refresh_outcomes.insert(attempt, outcome);
    while session.refresh_outcomes.len() > REFRESH_OUTCOME_HISTORY {
        let Some(oldest) = session.refresh_outcomes.keys().next().copied() else {
            break;
        };
        session.refresh_outcomes.remove(&oldest);
    }
}

enum RefreshStart {
    NotAuthenticated,
    Wait {
        attempt: u64,
        epoch: u64,
    },
    Leader {
        guard_epoch: u64,
        attempt: u64,
        refresh_token: Zeroizing<String>,
        previous_meta: SessionMeta,
    },
}

/// Non-forced API calls short-circuit with `Fresh` while the access token is far from expiry.
enum ApiRefreshStart {
    Fresh,
    Start(RefreshStart),
}

fn begin_refresh_locked(session: &mut SessionInner) -> RefreshStart {
    if !session.is_authenticated() || session.tokens.is_none() {
        return RefreshStart::NotAuthenticated;
    }
    let Some(meta) = session.meta() else {
        return RefreshStart::NotAuthenticated;
    };
    let refresh_token = match session.tokens.as_ref() {
        Some(tokens) if !tokens.refresh().is_empty() => Zeroizing::new(tokens.refresh().to_owned()),
        _ => return RefreshStart::NotAuthenticated,
    };
    if session.refreshing {
        return RefreshStart::Wait {
            attempt: session.refresh_attempt,
            epoch: session.refresh_epoch,
        };
    }
    session.refreshing = true;
    session.refresh_attempt = session.refresh_attempt.saturating_add(1);
    RefreshStart::Leader {
        guard_epoch: session.epoch,
        attempt: session.refresh_attempt,
        refresh_token,
        previous_meta: meta,
    }
}

fn begin_refresh() -> RefreshStart {
    let mut session = lock_session();
    begin_refresh_locked(&mut session)
}

fn begin_api_refresh(force: bool) -> ApiRefreshStart {
    let mut session = lock_session();
    if !force
        && session.is_authenticated()
        && session.tokens.is_some()
        && session
            .meta()
            .is_some_and(|meta| !meta_needs_refresh(meta, ACCESS_REFRESH_SKEW_MS))
    {
        return ApiRefreshStart::Fresh;
    }
    ApiRefreshStart::Start(begin_refresh_locked(&mut session))
}

fn epoch_matches(guard_epoch: u64) -> bool {
    lock_session().epoch == guard_epoch
}

fn perform_refresh(request_id: u64) -> RefreshResult {
    match begin_refresh() {
        RefreshStart::NotAuthenticated => RefreshResult::NotAuthenticated,
        RefreshStart::Wait { .. } => RefreshResult::Conflict,
        RefreshStart::Leader {
            guard_epoch,
            attempt,
            refresh_token,
            previous_meta,
        } => run_refresh(
            request_id,
            guard_epoch,
            attempt,
            refresh_token,
            previous_meta,
        ),
    }
}

fn run_refresh(
    request_id: u64,
    guard_epoch: u64,
    attempt: u64,
    refresh_token: Zeroizing<String>,
    previous_meta: SessionMeta,
) -> RefreshResult {
    if is_cancelled(request_id) {
        return finish_refresh_failure(
            attempt,
            RefreshResult::Transient(SessionAuthErrorCode::Unavailable),
        );
    }
    let body = json!({"refreshToken": refresh_token.as_str()});
    let response = match call_http("POST", "/api/auth/refresh", Some(body), None) {
        Ok(response) => response,
        Err(HostError::Network | HostError::Timeout | HostError::Storage) => {
            return finish_refresh_failure(
                attempt,
                RefreshResult::Transient(SessionAuthErrorCode::Unavailable),
            );
        }
        Err(_) => {
            return finish_refresh_failure(
                attempt,
                RefreshResult::Internal("session.refresh: host HTTP failed"),
            );
        }
    };
    if response.status == 200 {
        let mut text = response.body.unwrap_or_default();
        let Some(login) = parse_login_payload(&text) else {
            text.zeroize();
            return finish_refresh_failure(
                attempt,
                RefreshResult::Internal("session.refresh: malformed login response"),
            );
        };
        text.zeroize();
        if is_cancelled(request_id) {
            return finish_refresh_failure(
                attempt,
                RefreshResult::Transient(SessionAuthErrorCode::Unavailable),
            );
        }
        // A `session.sign_in`/`session.sign_out` on the worker can land while the refresh HTTP
        // call is in flight; the guard plus the login epoch bump keep the stale pair from
        // overwriting or clearing the fresh session.
        let auth = lock_auth_mutation();
        if !epoch_matches(guard_epoch) {
            drop(auth);
            return finish_refresh_failure(attempt, RefreshResult::NotAuthenticated);
        }
        let tokens =
            SessionTokens::new(login.access_token, login.refresh_token, login.expires_at_ms);
        match host_services::tokens_store(&tokens) {
            Ok(()) => clear_restore_blocked(),
            Err(HostError::Storage) => {
                drop(auth);
                return finish_refresh_failure(
                    attempt,
                    RefreshResult::Transient(SessionAuthErrorCode::Unavailable),
                );
            }
            Err(_) => {
                drop(auth);
                return finish_refresh_failure(
                    attempt,
                    RefreshResult::Internal("session.refresh: token store failed"),
                );
            }
        }
        if is_cancelled(request_id) || !epoch_matches(guard_epoch) {
            let cleared = clear_tokens_host();
            drop(auth);
            if cleared.is_err() {
                mark_restore_blocked();
                return finish_refresh_failure(
                    attempt,
                    RefreshResult::Internal("session.refresh: token rollback failed"),
                );
            }
            let result = if is_cancelled(request_id) {
                RefreshResult::Transient(SessionAuthErrorCode::Unavailable)
            } else {
                RefreshResult::NotAuthenticated
            };
            return finish_refresh_failure(attempt, result);
        }
        let meta = SessionMeta::new(login.expires_at_ms)
            .with_profile_completion(login.requires_profile_completion)
            .with_two_factor(previous_meta.two_factor_enabled);
        let committed = {
            let mut session = lock_session();
            if session.epoch != guard_epoch {
                false
            } else {
                session.state = SessionState::Authenticated(meta);
                session.tokens = Some(tokens);
                session.refresh_epoch = session.refresh_epoch.saturating_add(1);
                finish_refresh_attempt_locked(&mut session, attempt, ApiRefreshOutcome::Refreshed);
                true
            }
        };
        if !committed {
            let cleared = clear_tokens_host();
            drop(auth);
            notify_refresh_waiters();
            if cleared.is_err() {
                mark_restore_blocked();
                return finish_refresh_failure(
                    attempt,
                    RefreshResult::Internal("session.refresh: token rollback failed"),
                );
            }
            return finish_refresh_failure(attempt, RefreshResult::NotAuthenticated);
        }
        drop(auth);
        notify_refresh_waiters();
        return RefreshResult::Refreshed;
    }
    if response.status == 401 {
        if is_cancelled(request_id) {
            return finish_refresh_failure(
                attempt,
                RefreshResult::Transient(SessionAuthErrorCode::Unavailable),
            );
        }
        let auth = lock_auth_mutation();
        let cleared = {
            let mut session = lock_session();
            if session.epoch != guard_epoch {
                false
            } else {
                session.state = SessionState::Anonymous;
                session.tokens = None;
                session.pending_login = None;
                session.epoch = session.epoch.saturating_add(1);
                session.refresh_epoch = session.refresh_epoch.saturating_add(1);
                true
            }
        };
        let result = if !cleared {
            RefreshResult::Invalid
        } else {
            match clear_tokens_host() {
                Ok(()) => {
                    clear_restore_blocked();
                    RefreshResult::Invalid
                }
                Err(_) => {
                    mark_restore_blocked();
                    RefreshResult::Transient(SessionAuthErrorCode::Unavailable)
                }
            }
        };
        let outcome = api_outcome_of(&result);
        {
            let mut session = lock_session();
            finish_refresh_attempt_locked(&mut session, attempt, outcome);
        }
        drop(auth);
        notify_refresh_waiters();
        return result;
    }
    let failure = classify_failure(Endpoint::Refresh, response.status, response.body.as_deref());
    finish_refresh_failure(attempt, RefreshResult::Transient(failure))
}

fn wait_for_refresh(attempt: u64, epoch_at_join: u64) -> ApiRefreshOutcome {
    let deadline = Instant::now() + refresh_wait_bound();
    let mut session = lock_session();
    #[cfg(test)]
    {
        session.refresh_waiters = session.refresh_waiters.saturating_add(1);
    }
    let outcome = loop {
        if let Some(outcome) = session.refresh_outcomes.get(&attempt).copied() {
            break outcome;
        }
        if !session.refreshing || session.refresh_attempt != attempt {
            let authenticated = session.is_authenticated() && session.tokens.is_some();
            let epoch_advanced = session.refresh_epoch != epoch_at_join;
            break if authenticated {
                if epoch_advanced {
                    ApiRefreshOutcome::Refreshed
                } else {
                    ApiRefreshOutcome::Fresh
                }
            } else if epoch_advanced {
                ApiRefreshOutcome::Invalid
            } else {
                ApiRefreshOutcome::NotAuthenticated
            };
        }
        let now = Instant::now();
        if now >= deadline {
            break ApiRefreshOutcome::Internal(REFRESH_WAIT_TIMEOUT_DETAIL);
        }
        let (guard, _) = session_slot()
            .refresh_ready
            .wait_timeout(session, deadline.saturating_duration_since(now))
            .unwrap_or_else(PoisonError::into_inner);
        session = guard;
    };
    #[cfg(test)]
    {
        session.refresh_waiters = session.refresh_waiters.saturating_sub(1);
    }
    outcome
}

fn reuse_completed_refresh(request_id: u64) -> Option<ApiRefreshOutcome> {
    let session = lock_session();
    let observed = *session.request_refresh_epochs.get(&request_id)?;
    if session.refresh_epoch == observed {
        return None;
    }
    let authenticated = session.is_authenticated() && session.tokens.is_some();
    Some(if authenticated {
        ApiRefreshOutcome::Refreshed
    } else {
        ApiRefreshOutcome::NotAuthenticated
    })
}

fn remember_refresh_epoch(request_id: u64) {
    let mut session = lock_session();
    if !session.request_refresh_epochs.contains_key(&request_id)
        && session.request_refresh_epochs.len() >= TRACKED_REQUEST_REFRESH_EPOCHS
    {
        let Some(oldest) = session.request_refresh_epochs.keys().next().copied() else {
            return;
        };
        session.request_refresh_epochs.remove(&oldest);
    }
    let epoch = session.refresh_epoch;
    session.request_refresh_epochs.insert(request_id, epoch);
}

/// Outcome of a refresh requested by the API proxy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ApiRefreshOutcome {
    /// Access token is fresh enough; no refresh performed.
    Fresh,
    /// Server rotated and committed the pair.
    Refreshed,
    /// Refresh refused with 401 and the session was cleared.
    Invalid,
    /// Transient failure; the session is kept.
    Transient,
    /// No authenticated session to refresh.
    NotAuthenticated,
    /// Internal host failure; the API command fails.
    Internal(&'static str),
}

/// Refresh the session for an `api.*` call (single-flight; `force` is the 401 retry path).
///
/// When another call already holds the refresh slot, this call waits on the slot's `Condvar` with
/// a bounded timeout (no runtime/session lock held while waiting) and then reuses the leader's
/// outcome: success returns `Refreshed`, a growing `refresh_epoch` returns `Refreshed` without a
/// second HTTP call, and a leader failure returns that same failure to every waiter.
pub(crate) fn refresh_for_api(request_id: u64, force: bool) -> ApiRefreshOutcome {
    if force && let Some(outcome) = reuse_completed_refresh(request_id) {
        return outcome;
    }
    let outcome = match begin_api_refresh(force) {
        ApiRefreshStart::Fresh => ApiRefreshOutcome::Fresh,
        ApiRefreshStart::Start(RefreshStart::NotAuthenticated) => {
            ApiRefreshOutcome::NotAuthenticated
        }
        ApiRefreshStart::Start(RefreshStart::Wait { attempt, epoch }) => {
            wait_for_refresh(attempt, epoch)
        }
        ApiRefreshStart::Start(RefreshStart::Leader {
            guard_epoch,
            attempt,
            refresh_token,
            previous_meta,
        }) => match run_refresh(
            request_id,
            guard_epoch,
            attempt,
            refresh_token,
            previous_meta,
        ) {
            RefreshResult::Refreshed => ApiRefreshOutcome::Refreshed,
            RefreshResult::Invalid => ApiRefreshOutcome::Invalid,
            RefreshResult::Transient(_) => ApiRefreshOutcome::Transient,
            RefreshResult::NotAuthenticated => ApiRefreshOutcome::NotAuthenticated,
            RefreshResult::Conflict => ApiRefreshOutcome::Fresh,
            RefreshResult::Internal(detail) => ApiRefreshOutcome::Internal(detail),
        },
    };
    remember_refresh_epoch(request_id);
    outcome
}

fn session_refresh(
    request_id: u64,
    observed_refresh_epoch: u64,
) -> Result<SessionAuthResultDto, SessionFailure> {
    let (current_refresh_epoch, authenticated) = {
        let session = lock_session();
        (session.refresh_epoch, session.is_authenticated())
    };
    if current_refresh_epoch != observed_refresh_epoch {
        return Ok(if authenticated {
            ok_result(request_id, SessionAuthStatus::Authenticated)
        } else {
            rejected_result(request_id, SessionAuthErrorCode::InvalidCredentials)
        });
    }
    match perform_refresh(request_id) {
        RefreshResult::Refreshed => Ok(ok_result(request_id, SessionAuthStatus::Authenticated)),
        RefreshResult::Invalid | RefreshResult::NotAuthenticated => Ok(rejected_result(
            request_id,
            SessionAuthErrorCode::InvalidCredentials,
        )),
        RefreshResult::Transient(code) => Ok(rejected_result(request_id, code)),
        RefreshResult::Conflict => Ok(rejected_result(request_id, SessionAuthErrorCode::Conflict)),
        RefreshResult::Internal(detail) => Err(SessionFailure::Internal(detail)),
    }
}

/// Execute one session command on the worker and build its typed outcome.
pub(crate) fn run_session_job(request_id: u64, job: SessionJob) -> JobOutcome {
    let before = serde_json::to_string(&state_dto()).ok();
    let step = match job {
        SessionJob::SignIn(request) => sign_in(request_id, request),
        SessionJob::TwoFactorPassword(request) => two_factor_password(request_id, request),
        SessionJob::TwoFactorCode(request) => two_factor_code(request_id, request),
        SessionJob::Register(request) => register(request_id, request),
        SessionJob::RegisterVerify(request) => register_verify(request_id, request),
        SessionJob::RegisterCancel(request) => register_cancel(request_id, request),
        SessionJob::PasswordResetStart(request) => password_reset_start(request_id, request),
        SessionJob::PasswordResetVerify(request) => password_reset_verify(request_id, request),
        SessionJob::PasswordResetComplete(request) => password_reset_complete(request_id, request),
        SessionJob::CompleteProfile(request) => complete_profile(request_id, request),
        SessionJob::Refresh {
            observed_refresh_epoch,
        } => session_refresh(request_id, observed_refresh_epoch),
    };
    match step {
        Ok(result) => {
            let after_dto = state_dto();
            let after = serde_json::to_string(&after_dto).ok();
            let state_changed = if after != before {
                Some(after_dto)
            } else {
                None
            };
            JobOutcome::Session {
                result,
                state_changed,
            }
        }
        Err(SessionFailure::Internal(detail)) => JobOutcome::FailedCode {
            code: FFI_HOST_ERROR,
            detail: detail.to_owned(),
        },
    }
}
