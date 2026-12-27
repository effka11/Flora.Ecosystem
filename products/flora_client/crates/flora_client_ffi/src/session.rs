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
//! All mutable session data lives behind one process-wide mutex. Host callbacks are always
//! invoked with the lock released; a command re-checks its captured epoch before committing, so
//! a `session.sign_out` that lands while an HTTP call is in flight discards the stale result.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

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

use crate::abi::FFI_HOST_ERROR;
use crate::async_engine::{JobOutcome, is_cancelled};
use crate::host_services::{self, HostDpopRequest, HostError, HostHttpRequest, HostHttpResponse};

/// Skew inside which an access token is refreshed proactively before an API call.
pub(crate) const ACCESS_REFRESH_SKEW_MS: u64 = 120_000;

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
    /// Bumped by `session.sign_out` (and a 401 refresh clear): invalidates in-flight commits.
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

static SESSION: OnceLock<Mutex<SessionInner>> = OnceLock::new();

fn session_slot() -> &'static Mutex<SessionInner> {
    SESSION.get_or_init(|| Mutex::new(SessionInner::new()))
}

fn lock_session() -> MutexGuard<'static, SessionInner> {
    session_slot()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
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
}

/// Drop every in-process session datum on `session.sign_out` (host store clear is the caller's
/// job so no callback runs under the runtime lock unless the worker owns it).
pub(crate) fn sign_out_local() {
    let mut session = lock_session();
    session.state = SessionState::Anonymous;
    session.tokens = None;
    session.pending_login = None;
    session.registrations.clear();
    session.resets.clear();
    session.refreshing = false;
    session.restore_blocked = false;
    session.epoch = session.epoch.saturating_add(1);
    session.refresh_epoch = session.refresh_epoch.saturating_add(1);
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
    let mut session = lock_session();
    if session.epoch != guard_epoch {
        return false;
    }
    session.state = SessionState::Authenticated(meta);
    session.tokens = Some(tokens);
    session.refreshing = false;
    session.refresh_epoch = session.refresh_epoch.saturating_add(1);
    if clear_pending_login {
        session.pending_login = None;
    }
    if let Some(email) = remove_registration {
        session.registrations.remove(email);
    }
    true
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
    let mut session = lock_session();
    if session.epoch != guard_epoch {
        return None;
    }
    let had_tokens = session.tokens.is_some();
    session.state = SessionState::TwoFactorPending { error };
    session.tokens = None;
    session.pending_login = Some(pending);
    session.refreshing = false;
    Some(had_tokens)
}

fn reset_challenge_after_rejection(guard_epoch: u64) {
    let mut session = lock_session();
    if session.epoch != guard_epoch {
        return;
    }
    session.pending_login = None;
    if matches!(session.state, SessionState::TwoFactorPending { .. }) {
        session.state = SessionState::Anonymous;
        session.refreshing = false;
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
            match apply_pending_login(guard_epoch, pending, error) {
                None => {
                    return Ok(rejected_result(
                        request_id,
                        SessionAuthErrorCode::Unavailable,
                    ));
                }
                Some(true) => {
                    if clear_tokens_host().is_err() {
                        return Err(SessionFailure::Internal(
                            "session.signIn: token store rollback failed",
                        ));
                    }
                }
                Some(false) => {}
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

fn abandon_refresh(guard_epoch: u64) {
    let mut session = lock_session();
    if session.epoch == guard_epoch {
        session.refreshing = false;
    }
}

fn epoch_matches(guard_epoch: u64) -> bool {
    lock_session().epoch == guard_epoch
}

fn perform_refresh(request_id: u64) -> RefreshResult {
    let guard_epoch = session_epoch();
    let (refresh_token, previous_meta) = {
        let mut session = lock_session();
        let Some(meta) = session.meta() else {
            return RefreshResult::NotAuthenticated;
        };
        let refresh_token = match session.tokens.as_ref() {
            Some(tokens) if !tokens.refresh().is_empty() => {
                Zeroizing::new(tokens.refresh().to_owned())
            }
            _ => return RefreshResult::NotAuthenticated,
        };
        if session.refreshing {
            return RefreshResult::Conflict;
        }
        session.refreshing = true;
        (refresh_token, meta)
    };
    if is_cancelled(request_id) {
        abandon_refresh(guard_epoch);
        return RefreshResult::Transient(SessionAuthErrorCode::Unavailable);
    }
    let body = json!({"refreshToken": refresh_token.as_str()});
    let response = match call_http("POST", "/api/auth/refresh", Some(body), None) {
        Ok(response) => response,
        Err(HostError::Network | HostError::Timeout | HostError::Storage) => {
            abandon_refresh(guard_epoch);
            return RefreshResult::Transient(SessionAuthErrorCode::Unavailable);
        }
        Err(_) => {
            abandon_refresh(guard_epoch);
            return RefreshResult::Internal("session.refresh: host HTTP failed");
        }
    };
    if response.status == 200 {
        let mut text = response.body.unwrap_or_default();
        let Some(login) = parse_login_payload(&text) else {
            text.zeroize();
            abandon_refresh(guard_epoch);
            return RefreshResult::Internal("session.refresh: malformed login response");
        };
        text.zeroize();
        if is_cancelled(request_id) {
            abandon_refresh(guard_epoch);
            return RefreshResult::Transient(SessionAuthErrorCode::Unavailable);
        }
        if !epoch_matches(guard_epoch) {
            return RefreshResult::NotAuthenticated;
        }
        let tokens =
            SessionTokens::new(login.access_token, login.refresh_token, login.expires_at_ms);
        match host_services::tokens_store(&tokens) {
            Ok(()) => clear_restore_blocked(),
            Err(HostError::Storage) => {
                abandon_refresh(guard_epoch);
                return RefreshResult::Transient(SessionAuthErrorCode::Unavailable);
            }
            Err(_) => {
                abandon_refresh(guard_epoch);
                return RefreshResult::Internal("session.refresh: token store failed");
            }
        }
        if is_cancelled(request_id) || !epoch_matches(guard_epoch) {
            if clear_tokens_host().is_err() {
                mark_restore_blocked();
                return RefreshResult::Internal("session.refresh: token rollback failed");
            }
            abandon_refresh(guard_epoch);
            return if is_cancelled(request_id) {
                RefreshResult::Transient(SessionAuthErrorCode::Unavailable)
            } else {
                RefreshResult::NotAuthenticated
            };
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
                session.refreshing = false;
                session.refresh_epoch = session.refresh_epoch.saturating_add(1);
                true
            }
        };
        if !committed {
            if clear_tokens_host().is_err() {
                mark_restore_blocked();
                return RefreshResult::Internal("session.refresh: token rollback failed");
            }
            return RefreshResult::NotAuthenticated;
        }
        return RefreshResult::Refreshed;
    }
    if response.status == 401 {
        if is_cancelled(request_id) {
            abandon_refresh(guard_epoch);
            return RefreshResult::Transient(SessionAuthErrorCode::Unavailable);
        }
        let cleared = {
            let mut session = lock_session();
            if session.epoch != guard_epoch {
                false
            } else {
                session.state = SessionState::Anonymous;
                session.tokens = None;
                session.pending_login = None;
                session.refreshing = false;
                session.epoch = session.epoch.saturating_add(1);
                session.refresh_epoch = session.refresh_epoch.saturating_add(1);
                true
            }
        };
        if !cleared {
            return RefreshResult::Invalid;
        }
        return match clear_tokens_host() {
            Ok(()) => {
                clear_restore_blocked();
                RefreshResult::Invalid
            }
            Err(_) => {
                mark_restore_blocked();
                RefreshResult::Transient(SessionAuthErrorCode::Unavailable)
            }
        };
    }
    abandon_refresh(guard_epoch);
    let failure = classify_failure(Endpoint::Refresh, response.status, response.body.as_deref());
    RefreshResult::Transient(failure)
}

/// Outcome of a refresh requested by the API proxy.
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
pub(crate) fn refresh_for_api(request_id: u64, force: bool) -> ApiRefreshOutcome {
    {
        let session = lock_session();
        if !session.is_authenticated() || session.tokens.is_none() {
            return ApiRefreshOutcome::NotAuthenticated;
        }
        let Some(meta) = session.meta() else {
            return ApiRefreshOutcome::NotAuthenticated;
        };
        if !force && !meta_needs_refresh(meta, ACCESS_REFRESH_SKEW_MS) {
            return ApiRefreshOutcome::Fresh;
        }
    }
    match perform_refresh(request_id) {
        RefreshResult::Refreshed => ApiRefreshOutcome::Refreshed,
        RefreshResult::Invalid => ApiRefreshOutcome::Invalid,
        RefreshResult::Transient(_) => ApiRefreshOutcome::Transient,
        RefreshResult::NotAuthenticated => ApiRefreshOutcome::NotAuthenticated,
        RefreshResult::Conflict => ApiRefreshOutcome::Fresh,
        RefreshResult::Internal(detail) => ApiRefreshOutcome::Internal(detail),
    }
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
