//! Standalone signed `form_token` plus its single-use and idempotency gate.
//!
//! A form token is `f1.<kid>.<base64url(claims)>.<base64url(signature)>` with
//! `aud=web-form`, bound to form id, route scope, origin and — when the form is
//! session-bound — session and account. TTL follows the app policy:
//! [`FORM_TOKEN_SOCIAL_TTL_SECONDS`] or [`FORM_TOKEN_GOV_TTL_SECONDS`].
//!
//! Submission order is fixed (`form_token_contract_draft.md` §1): verify →
//! idempotency lookup → atomic consume + in-flight marker → execute → store
//! result. The consumed marker lives for the token's remaining lifetime, so a
//! token cannot be replayed once the shorter idempotency window ends; the
//! result record holds only the status and a response digest, never the body.
//!
//! The status after the idempotency window is fixed by P0-D11 (2026-11-22:
//! `403`/`Forbidden`); [`DEFAULT_AFTER_WINDOW_POLICY`] applies it, and
//! [`AfterWindowPolicy::Conflict`] stays available for an explicit override.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use http::{HeaderMap, HeaderValue, StatusCode};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::replay_store::{ReplayKey, ReplayStore, ReplayStoreError};
use crate::shell_contract::{
    FormToken, FormTokenAccountId, FormTokenFormId, FormTokenOrigin, FormTokenRouteScope,
    FormTokenSessionId, FormTokenSingleUse, FormTokenValue,
};
use crate::token_ring::{KeyRing, RingError};

/// Audience of a standalone form token.
pub const FORM_TOKEN_AUDIENCE: &str = "web-form";

/// Social form-token TTL (30 min).
pub const FORM_TOKEN_SOCIAL_TTL_SECONDS: u32 = 30 * 60;

/// Gov long-form token TTL (60 min).
pub const FORM_TOKEN_GOV_TTL_SECONDS: u32 = 60 * 60;

/// Accepted clock skew around `exp`/`iat`, seconds.
pub const FORM_TOKEN_CLOCK_SKEW_SECONDS: i64 = 60;

/// Replay window for a completed submission (`form_token_contract_draft.md` §1).
pub const FORM_IDEMPOTENCY_WINDOW_SECONDS: i64 = 10 * 60;

/// In-flight marker lifetime. Provisional operational value, not a contract
/// constant: a crashed submission stops blocking retries after this window.
pub const FORM_IN_FLIGHT_TTL_SECONDS: i64 = 30;

/// `Cache-Control` for pages that carry a form token.
pub const FORM_PAGE_CACHE_CONTROL: &str = "no-store";

/// `Vary` for pages that carry a form token.
pub const FORM_PAGE_VARY: &str = "Cookie";

/// Token prefix (`f1.<kid>.<payload>.<signature>`).
const TOKEN_PREFIX: &str = "f1";

/// Binding a form token is issued for and verified against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormTokenBinding {
    /// Form the token is bound to.
    pub form_id: String,
    /// Route scope the token is bound to.
    pub route_scope: String,
    /// Origin the form was rendered for.
    pub origin: String,
    /// Session binding; `None` for anonymous Gov/public forms.
    pub session_id: Option<String>,
    /// Account binding; `None` for anonymous Gov/public forms.
    pub account_id: Option<String>,
}

/// Request to issue a form token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormTokenRequest {
    /// Binding fields.
    pub binding: FormTokenBinding,
    /// TTL: [`FORM_TOKEN_SOCIAL_TTL_SECONDS`] or [`FORM_TOKEN_GOV_TTL_SECONDS`].
    pub ttl_seconds: u32,
}

/// Signed claims carried by the token value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct FormTokenClaims {
    aud: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    account_id: Option<String>,
    exp: i64,
    form_id: String,
    iat: i64,
    /// Per-issuance random value: the same binding+second must not reproduce
    /// the same single-use token after a re-render.
    #[serde(default)]
    nonce: String,
    origin: String,
    route_scope: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    session_id: Option<String>,
    single_use: bool,
}

/// Verified form token. No raw token value is retained: the replay keys carry
/// only its hash, so `Debug` output is safe to log.
#[derive(Clone, PartialEq, Eq)]
pub struct VerifiedFormToken {
    /// Form the token is bound to.
    pub form_id: String,
    /// Route scope the token is bound to.
    pub route_scope: String,
    /// Origin the form was rendered for.
    pub origin: String,
    /// Session binding, when present.
    pub session_id: Option<String>,
    /// Account binding, when present.
    pub account_id: Option<String>,
    /// Expiry, unix seconds.
    pub exp: i64,
    /// Issued at, unix seconds.
    pub iat: i64,
    consumed_key: ReplayKey,
}

impl VerifiedFormToken {
    /// Consumed-marker key (atomic single-use).
    #[must_use]
    pub fn consumed_key(&self) -> &ReplayKey {
        &self.consumed_key
    }

    /// Idempotency-record key of the same token.
    #[must_use]
    pub fn result_key(&self) -> ReplayKey {
        self.consumed_key.form_token_result()
    }

    /// Idempotency key: the token hash.
    #[must_use]
    pub fn submission_id(&self) -> String {
        self.consumed_key.digest_hex()
    }

    /// Remaining lifetime including the accepted clock skew, at least 1 s.
    #[must_use]
    pub fn remaining_ttl_seconds(&self, now: i64) -> i64 {
        (self.exp + FORM_TOKEN_CLOCK_SKEW_SECONDS - now).max(1)
    }
}

impl fmt::Debug for VerifiedFormToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("VerifiedFormToken")
            .field("form_id", &self.form_id)
            .field("route_scope", &self.route_scope)
            .field("exp", &self.exp)
            .field("submission_id", &self.submission_id())
            .finish_non_exhaustive()
    }
}

/// Form-token rejection. Every variant means `403`: the caller must render a
/// fresh form.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FormTokenError {
    /// Token is not `f1.<kid>.<payload>.<signature>`.
    #[error("malformed form token")]
    MalformedToken,
    /// Key id is unknown or revoked.
    #[error("unknown form token kid {0:?}")]
    UnknownKid(String),
    /// Signature verification failed.
    #[error("form token signature rejected")]
    InvalidSignature,
    /// Payload is not a valid claim set.
    #[error("invalid form token payload")]
    InvalidPayload,
    /// `aud` is not [`FORM_TOKEN_AUDIENCE`].
    #[error("form token audience mismatch")]
    WrongAudience,
    /// `single_use` is not `true`.
    #[error("form token must be single-use")]
    NotSingleUse,
    /// Token expired beyond the accepted skew.
    #[error("form token expired")]
    Expired,
    /// `iat` is further in the future than the accepted skew.
    #[error("form token is not valid yet")]
    NotYetValid,
    /// A binding field does not match the request.
    #[error("form token {0} binding mismatch")]
    Binding(&'static str),
    /// TTL is neither social nor Gov long-form.
    #[error("form token ttl must be 1800 or 3600 seconds, got {0}")]
    InvalidTtl(u32),
    /// A required binding field is empty.
    #[error("form token binding field {0} must not be empty")]
    EmptyField(&'static str),
    /// Payload serialization failed.
    #[error("form token payload: {0}")]
    Payload(String),
}

impl FormTokenError {
    /// HTTP status for a rejected token: always re-render the form.
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        StatusCode::FORBIDDEN
    }
}

impl From<RingError> for FormTokenError {
    fn from(error: RingError) -> Self {
        match error {
            RingError::UnknownKid(kid) => Self::UnknownKid(kid),
            RingError::InvalidSignature | RingError::MalformedSignature => Self::InvalidSignature,
            other => Self::Payload(other.to_string()),
        }
    }
}

fn newtype<T>(value: &str) -> Result<T, FormTokenError>
where
    T: TryFrom<String>,
    T::Error: std::fmt::Display,
{
    T::try_from(value.to_string()).map_err(|error| FormTokenError::Payload(error.to_string()))
}

/// Issues a standalone signed form token and its contract wrapper.
///
/// # Errors
///
/// Returns [`FormTokenError`] for an invalid TTL, an empty binding field or a
/// signing failure.
pub fn issue_form_token(
    ring: &KeyRing,
    request: &FormTokenRequest,
    now: i64,
) -> Result<(String, FormToken), FormTokenError> {
    let binding = &request.binding;
    if !matches!(
        request.ttl_seconds,
        FORM_TOKEN_SOCIAL_TTL_SECONDS | FORM_TOKEN_GOV_TTL_SECONDS
    ) {
        return Err(FormTokenError::InvalidTtl(request.ttl_seconds));
    }
    for (name, value) in [
        ("form_id", binding.form_id.as_str()),
        ("route_scope", binding.route_scope.as_str()),
        ("origin", binding.origin.as_str()),
    ] {
        if value.is_empty() {
            return Err(FormTokenError::EmptyField(name));
        }
    }
    if binding.session_id.as_deref().is_some_and(str::is_empty)
        || binding.account_id.as_deref().is_some_and(str::is_empty)
    {
        return Err(FormTokenError::EmptyField("session_id/account_id"));
    }
    let origin = normalize_origin(&binding.origin);
    if !(origin.starts_with("http://") || origin.starts_with("https://")) {
        return Err(FormTokenError::EmptyField("origin"));
    }
    let claims = FormTokenClaims {
        aud: FORM_TOKEN_AUDIENCE.to_string(),
        account_id: binding.account_id.clone(),
        exp: now + i64::from(request.ttl_seconds),
        form_id: binding.form_id.clone(),
        iat: now,
        nonce: new_nonce(),
        origin: origin.clone(),
        route_scope: binding.route_scope.clone(),
        session_id: binding.session_id.clone(),
        single_use: true,
    };
    let payload =
        serde_json::to_vec(&claims).map_err(|error| FormTokenError::Payload(error.to_string()))?;
    let (kid, signature) = ring.sign_payload(&payload)?;
    let value = format!(
        "{TOKEN_PREFIX}.{kid}.{}.{}",
        data_encoding::BASE64URL_NOPAD.encode(&payload),
        data_encoding::BASE64URL_NOPAD.encode(&signature)
    );
    let wrapper = FormToken {
        account_id: binding
            .account_id
            .as_deref()
            .map(newtype::<FormTokenAccountId>)
            .transpose()?,
        exp: claims.exp,
        form_id: newtype::<FormTokenFormId>(&claims.form_id)?,
        origin: Some(newtype::<FormTokenOrigin>(&claims.origin)?),
        route_scope: newtype::<FormTokenRouteScope>(&claims.route_scope)?,
        session_id: binding
            .session_id
            .as_deref()
            .map(newtype::<FormTokenSessionId>)
            .transpose()?,
        single_use: FormTokenSingleUse::try_from(true)
            .map_err(|error| FormTokenError::Payload(error.to_string()))?,
        value: newtype::<FormTokenValue>(&value)?,
    };
    Ok((value, wrapper))
}

/// Verifies a submitted token against the request binding.
///
/// # Errors
///
/// Returns [`FormTokenError`] for a bad signature/audience/lifetime or a
/// binding mismatch.
pub fn verify_form_token(
    ring: &KeyRing,
    token: &str,
    now: i64,
    expected: &FormTokenBinding,
) -> Result<VerifiedFormToken, FormTokenError> {
    let verified = parse_and_verify(ring, token, now)?;
    compare_binding(&verified, expected)?;
    Ok(verified)
}

/// Verifies a form token embedded in a `RenderContext`, cross-checking the
/// wrapper fields against the signed payload.
///
/// # Errors
///
/// Returns [`FormTokenError`] when the value, the expiry or any wrapper field
/// disagrees with the signed payload.
pub fn verify_embedded_form_token(
    ring: &KeyRing,
    form_token: &FormToken,
    now: i64,
) -> Result<VerifiedFormToken, FormTokenError> {
    if !*form_token.single_use {
        return Err(FormTokenError::NotSingleUse);
    }
    let verified = parse_and_verify(ring, form_token.value.as_str(), now)?;
    let wrapper_origin = form_token
        .origin
        .as_deref()
        .map(String::as_str)
        .map(normalize_origin);
    let session_matches =
        form_token.session_id.as_deref().map(String::as_str) == verified.session_id.as_deref();
    let account_matches =
        form_token.account_id.as_deref().map(String::as_str) == verified.account_id.as_deref();
    if verified.form_id != form_token.form_id.as_str()
        || verified.route_scope != form_token.route_scope.as_str()
        || verified.exp != form_token.exp
        || wrapper_origin.as_deref() != Some(verified.origin.as_str())
        || !session_matches
        || !account_matches
    {
        return Err(FormTokenError::Binding("render context"));
    }
    Ok(verified)
}

fn parse_and_verify(
    ring: &KeyRing,
    token: &str,
    now: i64,
) -> Result<VerifiedFormToken, FormTokenError> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 4 || parts[0] != TOKEN_PREFIX {
        return Err(FormTokenError::MalformedToken);
    }
    let payload = data_encoding::BASE64URL_NOPAD
        .decode(parts[2].as_bytes())
        .map_err(|_| FormTokenError::MalformedToken)?;
    let signature = data_encoding::BASE64URL_NOPAD
        .decode(parts[3].as_bytes())
        .map_err(|_| FormTokenError::MalformedToken)?;
    ring.verify_payload(parts[1], &payload, &signature)?;
    let claims: FormTokenClaims =
        serde_json::from_slice(&payload).map_err(|_| FormTokenError::InvalidPayload)?;
    if claims.aud != FORM_TOKEN_AUDIENCE {
        return Err(FormTokenError::WrongAudience);
    }
    if !claims.single_use {
        return Err(FormTokenError::NotSingleUse);
    }
    if claims.iat > now + FORM_TOKEN_CLOCK_SKEW_SECONDS {
        return Err(FormTokenError::NotYetValid);
    }
    if now - FORM_TOKEN_CLOCK_SKEW_SECONDS >= claims.exp {
        return Err(FormTokenError::Expired);
    }
    Ok(VerifiedFormToken {
        consumed_key: ReplayKey::form_token_consumed(token),
        form_id: claims.form_id,
        route_scope: claims.route_scope,
        origin: normalize_origin(&claims.origin),
        session_id: claims.session_id,
        account_id: claims.account_id,
        exp: claims.exp,
        iat: claims.iat,
    })
}

fn compare_binding(
    verified: &VerifiedFormToken,
    expected: &FormTokenBinding,
) -> Result<(), FormTokenError> {
    if verified.form_id != expected.form_id {
        return Err(FormTokenError::Binding("form_id"));
    }
    if verified.route_scope != expected.route_scope {
        return Err(FormTokenError::Binding("route_scope"));
    }
    if verified.origin != normalize_origin(&expected.origin) {
        return Err(FormTokenError::Binding("origin"));
    }
    if verified.session_id != expected.session_id {
        return Err(FormTokenError::Binding("session_id"));
    }
    if verified.account_id != expected.account_id {
        return Err(FormTokenError::Binding("account_id"));
    }
    Ok(())
}

fn normalize_origin(value: &str) -> String {
    value.trim_end_matches('/').to_ascii_lowercase()
}

fn new_nonce() -> String {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).expect("os rng");
    data_encoding::BASE64URL_NOPAD.encode(&bytes)
}

/// Status choice after the idempotency window. P0-D11 recorded `Forbidden`
/// (`403`) on 2026-11-22; both values remain contract-compatible
/// (`form_token_contract_draft.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterWindowPolicy {
    /// `409`: explicit retry path, requires the server to remember that the
    /// result was lost.
    Conflict,
    /// `403`: the client must render a new form.
    Forbidden,
}

impl AfterWindowPolicy {
    /// HTTP status for the chosen policy.
    #[must_use]
    pub const fn status(self) -> StatusCode {
        match self {
            Self::Conflict => StatusCode::CONFLICT,
            Self::Forbidden => StatusCode::FORBIDDEN,
        }
    }
}

/// Default after-window status: `403` (P0-D11, 2026-11-22).
///
/// `409` is reserved for an in-flight duplicate; an explicit
/// [`AfterWindowPolicy::Conflict`] is still available through
/// [`FormSubmissionGate::with_after_window_policy`].
pub const DEFAULT_AFTER_WINDOW_POLICY: AfterWindowPolicy = AfterWindowPolicy::Forbidden;

/// Stored idempotency record: status and digest only, never the body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletedSubmission {
    /// Idempotency key (token hash).
    pub submission_id: String,
    /// HTTP status of the completed mutation.
    pub status: u16,
    /// Response digest; the body is never stored.
    pub digest: String,
    /// Completion time, unix seconds.
    pub completed_at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum StoredSubmission {
    InFlight { claimed_at: i64 },
    Completed { record: CompletedSubmission },
}

/// Handle for a submission that is allowed to execute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormSubmissionHandle {
    result_key: ReplayKey,
    submission_id: String,
}

impl FormSubmissionHandle {
    /// Idempotency key (token hash).
    #[must_use]
    pub fn submission_id(&self) -> &str {
        &self.submission_id
    }
}

/// Admission decision for one submission attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormAdmission {
    /// Execute the mutation, then call [`FormSubmissionGate::complete`].
    Proceed(FormSubmissionHandle),
    /// Within the replay window: return the cached status/digest.
    Cached(CompletedSubmission),
    /// The same token is executing right now.
    InFlight {
        /// Value for `Retry-After`.
        retry_after_seconds: u32,
    },
    /// Consumed, but the idempotency record has expired.
    AfterWindow {
        /// Policy that maps this variant to a status.
        policy: AfterWindowPolicy,
    },
}

impl FormAdmission {
    /// Response status, or `None` when the caller must execute the mutation.
    #[must_use]
    pub fn status(&self) -> Option<StatusCode> {
        match self {
            Self::Proceed(_) => None,
            Self::Cached(record) => Some(
                StatusCode::from_u16(record.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            ),
            Self::InFlight { .. } => Some(StatusCode::CONFLICT),
            Self::AfterWindow { policy } => Some(policy.status()),
        }
    }

    /// `Retry-After` value for an in-flight duplicate.
    #[must_use]
    pub const fn retry_after_seconds(&self) -> Option<u32> {
        match self {
            Self::InFlight {
                retry_after_seconds,
            } => Some(*retry_after_seconds),
            _ => None,
        }
    }
}

/// Gate failure. Store and corrupt-state failures map to `503` (fail closed);
/// invalid records built by the caller map to `500`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FormGateError {
    /// The replay store is unavailable.
    #[error(transparent)]
    Store(#[from] ReplayStoreError),
    /// The stored record is not a valid record.
    #[error("form idempotency record is corrupt")]
    CorruptRecord,
    /// Status is not a valid HTTP status.
    #[error("form submission status must be 100..=599, got {0}")]
    InvalidStatus(u16),
    /// Digest is empty or too long.
    #[error("form submission digest must be 1..=128 characters")]
    InvalidDigest,
    /// Record encoding failed.
    #[error("form idempotency record: {0}")]
    Encode(String),
}

impl FormGateError {
    /// HTTP status for the failure.
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        match self {
            Self::Store(_) | Self::CorruptRecord => StatusCode::SERVICE_UNAVAILABLE,
            Self::InvalidStatus(_) | Self::InvalidDigest | Self::Encode(_) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        }
    }
}

/// Single-use + idempotency gate over a [`ReplayStore`].
pub struct FormSubmissionGate<S: ReplayStore> {
    store: Arc<S>,
    after_window: AfterWindowPolicy,
}

impl<S: ReplayStore> FormSubmissionGate<S> {
    /// Gate with the P0-D11 after-window policy (`403`) and the contract
    /// windows.
    pub fn new(store: Arc<S>) -> Self {
        Self {
            store,
            after_window: DEFAULT_AFTER_WINDOW_POLICY,
        }
    }

    /// Overrides the after-window policy (P0-D11 decision).
    #[must_use]
    pub fn with_after_window_policy(mut self, policy: AfterWindowPolicy) -> Self {
        self.after_window = policy;
        self
    }

    /// Step 2–3 of the submission contract: idempotency lookup, then atomic
    /// consume with an in-flight marker.
    ///
    /// # Errors
    ///
    /// Returns [`FormGateError`] when the store is unavailable or holds an
    /// unreadable record.
    pub async fn begin(
        &self,
        token: &VerifiedFormToken,
        now: i64,
    ) -> Result<FormAdmission, FormGateError> {
        let result_key = token.result_key();
        if let Some(stored) = self.store.get(&result_key).await? {
            return decode(&stored).map(|stored| match stored {
                StoredSubmission::Completed { record } => FormAdmission::Cached(record),
                StoredSubmission::InFlight { claimed_at } => FormAdmission::InFlight {
                    retry_after_seconds: retry_after(claimed_at, now),
                },
            });
        }
        let consumed_ttl =
            Duration::from_secs(u64::try_from(token.remaining_ttl_seconds(now)).unwrap_or(1));
        let fresh = self
            .store
            .insert_if_absent(token.consumed_key(), b"1", consumed_ttl)
            .await?;
        if fresh {
            let marker = encode(&StoredSubmission::InFlight { claimed_at: now })?;
            self.store
                .replace(
                    &result_key,
                    &marker,
                    Duration::from_secs(u64::try_from(FORM_IN_FLIGHT_TTL_SECONDS).unwrap_or(1)),
                )
                .await?;
            return Ok(FormAdmission::Proceed(FormSubmissionHandle {
                result_key,
                submission_id: token.submission_id(),
            }));
        }
        match self.store.get(&result_key).await? {
            Some(stored) => decode(&stored).map(|stored| match stored {
                StoredSubmission::Completed { record } => FormAdmission::Cached(record),
                StoredSubmission::InFlight { claimed_at } => FormAdmission::InFlight {
                    retry_after_seconds: retry_after(claimed_at, now),
                },
            }),
            None => Ok(FormAdmission::AfterWindow {
                policy: self.after_window,
            }),
        }
    }

    /// Step 5: stores the status and response digest for the replay window.
    ///
    /// # Errors
    ///
    /// Returns [`FormGateError`] for an invalid record or an unavailable store.
    pub async fn complete(
        &self,
        handle: &FormSubmissionHandle,
        status: u16,
        digest: &str,
        now: i64,
    ) -> Result<(), FormGateError> {
        if !(100..=599).contains(&status) {
            return Err(FormGateError::InvalidStatus(status));
        }
        if digest.is_empty() || digest.len() > 128 {
            return Err(FormGateError::InvalidDigest);
        }
        let record = StoredSubmission::Completed {
            record: CompletedSubmission {
                submission_id: handle.submission_id.clone(),
                status,
                digest: digest.to_string(),
                completed_at: now,
            },
        };
        let encoded = encode(&record)?;
        self.store
            .replace(
                &handle.result_key,
                &encoded,
                Duration::from_secs(u64::try_from(FORM_IDEMPOTENCY_WINDOW_SECONDS).unwrap_or(1)),
            )
            .await?;
        Ok(())
    }
}

impl<S: ReplayStore> fmt::Debug for FormSubmissionGate<S> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FormSubmissionGate")
            .field("after_window", &self.after_window)
            .finish_non_exhaustive()
    }
}

fn decode(stored: &[u8]) -> Result<StoredSubmission, FormGateError> {
    serde_json::from_slice(stored).map_err(|_| FormGateError::CorruptRecord)
}

fn encode(stored: &StoredSubmission) -> Result<Vec<u8>, FormGateError> {
    serde_json::to_vec(stored).map_err(|error| FormGateError::Encode(error.to_string()))
}

fn retry_after(claimed_at: i64, now: i64) -> u32 {
    let remaining = claimed_at + FORM_IN_FLIGHT_TTL_SECONDS - now;
    u32::try_from(remaining.max(1)).unwrap_or(1)
}

/// Applies `Cache-Control: no-store` and `Vary: Cookie` to a page that carries
/// a form token (`form_token_contract_draft.md` §4).
pub fn apply_form_page_headers(headers: &mut HeaderMap) {
    headers.insert(
        http::header::CACHE_CONTROL,
        HeaderValue::from_static(FORM_PAGE_CACHE_CONTROL),
    );
    headers.insert(http::header::VARY, HeaderValue::from_static(FORM_PAGE_VARY));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay_store::{InMemoryReplayStore, ManualClock, ReplayKey};
    use ed25519_dalek::SigningKey;

    type Store = InMemoryReplayStore<ManualClock>;

    fn ring(seed: u8) -> KeyRing {
        KeyRing::new("kid-a", SigningKey::from_bytes(&[seed; 32])).expect("ring")
    }

    fn binding() -> FormTokenBinding {
        FormTokenBinding {
            form_id: "statement-request".to_string(),
            route_scope: "gov/forms/statement".to_string(),
            origin: "https://gov.flora-s.net".to_string(),
            session_id: Some("sess-1".to_string()),
            account_id: Some("acct-1".to_string()),
        }
    }

    fn anonymous_binding() -> FormTokenBinding {
        FormTokenBinding {
            form_id: "feedback".to_string(),
            route_scope: "gov/forms/feedback".to_string(),
            origin: "https://gov.flora-s.net".to_string(),
            session_id: None,
            account_id: None,
        }
    }

    fn request(ttl_seconds: u32) -> FormTokenRequest {
        FormTokenRequest {
            binding: binding(),
            ttl_seconds,
        }
    }

    fn store() -> Arc<Store> {
        Arc::new(InMemoryReplayStore::with_clock(ManualClock::new(0)))
    }

    #[test]
    fn issues_and_verifies_with_bindings() {
        let ring = ring(7);
        let (value, wrapper) =
            issue_form_token(&ring, &request(FORM_TOKEN_GOV_TTL_SECONDS), 1_000).expect("issue");
        assert_eq!(wrapper.exp, 1_000 + i64::from(FORM_TOKEN_GOV_TTL_SECONDS));
        assert_eq!(wrapper.form_id.as_str(), "statement-request");
        assert!(*wrapper.single_use);
        assert_eq!(wrapper.value.as_str(), value);
        let verified = verify_form_token(&ring, &value, 1_010, &binding()).expect("verify");
        assert_eq!(verified.submission_id().len(), 64);
        assert_eq!(verified.remaining_ttl_seconds(1_010), 3_650);
        let debug = format!("{verified:?}");
        assert!(!debug.contains(&value));
    }

    #[test]
    fn re_issuing_the_same_binding_and_second_yields_a_distinct_single_use_token() {
        let ring = ring(7);
        let (first, _) =
            issue_form_token(&ring, &request(FORM_TOKEN_GOV_TTL_SECONDS), 1_000).expect("first");
        let (second, _) =
            issue_form_token(&ring, &request(FORM_TOKEN_GOV_TTL_SECONDS), 1_000).expect("second");
        assert_ne!(
            first, second,
            "a re-render must not replay an already consumed token"
        );
        verify_form_token(&ring, &first, 1_010, &binding()).expect("first verifies");
        verify_form_token(&ring, &second, 1_010, &binding()).expect("second verifies");
    }

    #[test]
    fn anonymous_tokens_bind_route_form_origin() {
        let ring = ring(7);
        let (value, wrapper) = issue_form_token(
            &ring,
            &FormTokenRequest {
                binding: anonymous_binding(),
                ttl_seconds: FORM_TOKEN_GOV_TTL_SECONDS,
            },
            1_000,
        )
        .expect("issue");
        assert!(wrapper.session_id.is_none());
        assert!(wrapper.account_id.is_none());
        verify_form_token(&ring, &value, 1_010, &anonymous_binding()).expect("verify");
        let mut bound = anonymous_binding();
        bound.session_id = Some("sess-1".to_string());
        assert_eq!(
            verify_form_token(&ring, &value, 1_010, &bound).expect_err("bound"),
            FormTokenError::Binding("session_id")
        );
    }

    #[test]
    fn rejects_binding_ttl_skew_and_tampering() {
        let ring = ring(7);
        let (value, _) =
            issue_form_token(&ring, &request(FORM_TOKEN_SOCIAL_TTL_SECONDS), 1_000).expect("issue");

        let mut wrong = binding();
        wrong.form_id = "other".to_string();
        assert_eq!(
            verify_form_token(&ring, &value, 1_010, &wrong).expect_err("form"),
            FormTokenError::Binding("form_id")
        );
        let mut wrong = binding();
        wrong.route_scope = "gov/other".to_string();
        assert_eq!(
            verify_form_token(&ring, &value, 1_010, &wrong).expect_err("route"),
            FormTokenError::Binding("route_scope")
        );
        let mut wrong = binding();
        wrong.origin = "https://evil.example".to_string();
        assert_eq!(
            verify_form_token(&ring, &value, 1_010, &wrong).expect_err("origin"),
            FormTokenError::Binding("origin")
        );
        let mut wrong = binding();
        wrong.account_id = None;
        assert_eq!(
            verify_form_token(&ring, &value, 1_010, &wrong).expect_err("account"),
            FormTokenError::Binding("account_id")
        );

        assert!(verify_form_token(&ring, &value, 2_859, &binding()).is_ok());
        assert_eq!(
            verify_form_token(&ring, &value, 2_860, &binding()).expect_err("expired"),
            FormTokenError::Expired
        );
        assert_eq!(
            verify_form_token(&ring, &value, 939, &binding()).expect_err("future"),
            FormTokenError::NotYetValid
        );

        let mut parts: Vec<String> = value.split('.').map(str::to_string).collect();
        parts[1] = "kid-unknown".to_string();
        assert!(matches!(
            verify_form_token(&ring, &parts.join("."), 1_010, &binding()),
            Err(FormTokenError::UnknownKid(_))
        ));
        parts[1] = "kid-a".to_string();
        let mut payload = data_encoding::BASE64URL_NOPAD
            .decode(parts[2].as_bytes())
            .expect("payload");
        payload[0] ^= 1;
        parts[2] = data_encoding::BASE64URL_NOPAD.encode(&payload);
        assert_eq!(
            verify_form_token(&ring, &parts.join("."), 1_010, &binding()).expect_err("sig"),
            FormTokenError::InvalidSignature
        );

        assert_eq!(
            issue_form_token(&ring, &request(60), 1_000).expect_err("ttl"),
            FormTokenError::InvalidTtl(60)
        );
        assert_eq!(
            verify_form_token(&ring, "", 1_010, &binding()).expect_err("empty"),
            FormTokenError::MalformedToken
        );
        assert_eq!(FormTokenError::Expired.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn gate_consumes_once_and_replays_completed_results() {
        let ring = ring(7);
        let store = store();
        let gate = FormSubmissionGate::new(Arc::clone(&store));
        let (value, _) =
            issue_form_token(&ring, &request(FORM_TOKEN_SOCIAL_TTL_SECONDS), 0).expect("issue");
        let verified = verify_form_token(&ring, &value, 0, &binding()).expect("verify");

        let FormAdmission::Proceed(handle) = gate.begin(&verified, 0).await.expect("begin") else {
            panic!("first submission must proceed");
        };
        assert_eq!(handle.submission_id(), verified.submission_id());
        let in_flight = gate.begin(&verified, 1).await.expect("in flight");
        assert_eq!(
            in_flight,
            FormAdmission::InFlight {
                retry_after_seconds: 29
            }
        );
        assert_eq!(in_flight.retry_after_seconds(), Some(29));
        assert_eq!(in_flight.status(), Some(StatusCode::CONFLICT));
        gate.complete(&handle, 201, "sha256:abc", 2)
            .await
            .expect("complete");
        assert_eq!(
            gate.begin(&verified, 3).await.expect("cached"),
            FormAdmission::Cached(CompletedSubmission {
                submission_id: verified.submission_id(),
                status: 201,
                digest: "sha256:abc".to_string(),
                completed_at: 2,
            })
        );
        assert_eq!(
            gate.begin(&verified, 3).await.expect("cached").status(),
            Some(StatusCode::CREATED)
        );
    }

    #[tokio::test]
    async fn cached_redirect_status_is_replayed_inside_the_window() {
        let ring = ring(7);
        let store = store();
        let gate = FormSubmissionGate::new(Arc::clone(&store));
        let (value, _) =
            issue_form_token(&ring, &request(FORM_TOKEN_SOCIAL_TTL_SECONDS), 0).expect("issue");
        let verified = verify_form_token(&ring, &value, 0, &binding()).expect("verify");
        let FormAdmission::Proceed(handle) = gate.begin(&verified, 0).await.expect("begin") else {
            panic!("first submission must proceed");
        };
        gate.complete(&handle, 303, "sha256:see-other", 1)
            .await
            .expect("complete");
        let cached = gate.begin(&verified, 2).await.expect("cached");
        assert!(matches!(cached, FormAdmission::Cached(_)));
        assert_eq!(cached.status(), Some(StatusCode::SEE_OTHER));
    }

    #[tokio::test]
    async fn gate_reports_after_window_for_both_policies() {
        let ring = ring(7);
        for (policy, expected) in [
            (AfterWindowPolicy::Conflict, StatusCode::CONFLICT),
            (AfterWindowPolicy::Forbidden, StatusCode::FORBIDDEN),
        ] {
            let store = store();
            let gate = FormSubmissionGate::new(Arc::clone(&store)).with_after_window_policy(policy);
            let (value, _) =
                issue_form_token(&ring, &request(FORM_TOKEN_SOCIAL_TTL_SECONDS), 0).expect("issue");
            let verified = verify_form_token(&ring, &value, 0, &binding()).expect("verify");
            let FormAdmission::Proceed(handle) = gate.begin(&verified, 0).await.expect("begin")
            else {
                panic!("first submission must proceed");
            };
            gate.complete(&handle, 204, "sha256:def", 0)
                .await
                .expect("complete");
            store.clock().advance(
                u64::try_from(FORM_IDEMPOTENCY_WINDOW_SECONDS + 1).expect("window") * 1_000,
            );
            let after = gate
                .begin(&verified, FORM_IDEMPOTENCY_WINDOW_SECONDS + 1)
                .await
                .expect("after window");
            assert_eq!(after, FormAdmission::AfterWindow { policy });
            assert_eq!(after.status(), Some(expected));
        }
    }

    struct FailingStore;

    impl ReplayStore for FailingStore {
        fn insert_if_absent<'a>(
            &'a self,
            _key: &'a ReplayKey,
            _value: &'a [u8],
            _ttl: Duration,
        ) -> crate::replay_store::StoreFuture<'a, Result<bool, ReplayStoreError>> {
            Box::pin(async { Err(ReplayStoreError::Unavailable("down".to_string())) })
        }

        fn get<'a>(
            &'a self,
            _key: &'a ReplayKey,
        ) -> crate::replay_store::StoreFuture<'a, Result<Option<Vec<u8>>, ReplayStoreError>>
        {
            Box::pin(async { Err(ReplayStoreError::Unavailable("down".to_string())) })
        }

        fn replace<'a>(
            &'a self,
            _key: &'a ReplayKey,
            _value: &'a [u8],
            _ttl: Duration,
        ) -> crate::replay_store::StoreFuture<'a, Result<(), ReplayStoreError>> {
            Box::pin(async { Err(ReplayStoreError::Unavailable("down".to_string())) })
        }

        fn remove<'a>(
            &'a self,
            _key: &'a ReplayKey,
        ) -> crate::replay_store::StoreFuture<'a, Result<bool, ReplayStoreError>> {
            Box::pin(async { Err(ReplayStoreError::Unavailable("down".to_string())) })
        }

        fn increment_with_ttl<'a>(
            &'a self,
            _key: &'a ReplayKey,
            _ttl: Duration,
        ) -> crate::replay_store::StoreFuture<'a, Result<u64, ReplayStoreError>> {
            Box::pin(async { Err(ReplayStoreError::Unavailable("down".to_string())) })
        }
    }

    #[tokio::test]
    async fn parallel_submissions_execute_exactly_once() {
        let ring = ring(7);
        let store = store();
        let gate = FormSubmissionGate::new(Arc::clone(&store));
        let (value, _) =
            issue_form_token(&ring, &request(FORM_TOKEN_SOCIAL_TTL_SECONDS), 0).expect("issue");
        let verified = verify_form_token(&ring, &value, 0, &binding()).expect("verify");
        let (first, second) = tokio::join!(gate.begin(&verified, 0), gate.begin(&verified, 0));
        let proceeds = [first, second]
            .iter()
            .filter(|result| matches!(result, Ok(FormAdmission::Proceed(_))))
            .count();
        assert_eq!(proceeds, 1, "exactly one caller may execute the mutation");
    }

    #[test]
    fn after_window_default_is_forbidden() {
        assert_eq!(DEFAULT_AFTER_WINDOW_POLICY, AfterWindowPolicy::Forbidden);
        assert_eq!(DEFAULT_AFTER_WINDOW_POLICY.status(), StatusCode::FORBIDDEN);
        assert_eq!(AfterWindowPolicy::Conflict.status(), StatusCode::CONFLICT);
        assert_eq!(AfterWindowPolicy::Forbidden.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn default_gate_forbids_after_the_idempotency_window() {
        let ring = ring(7);
        let store = store();
        let gate = FormSubmissionGate::new(Arc::clone(&store));
        let (value, _) =
            issue_form_token(&ring, &request(FORM_TOKEN_SOCIAL_TTL_SECONDS), 0).expect("issue");
        let verified = verify_form_token(&ring, &value, 0, &binding()).expect("verify");
        let FormAdmission::Proceed(handle) = gate.begin(&verified, 0).await.expect("begin") else {
            panic!("first submission must proceed");
        };
        gate.complete(&handle, 204, "sha256:def", 0)
            .await
            .expect("complete");
        store
            .clock()
            .advance(u64::try_from(FORM_IDEMPOTENCY_WINDOW_SECONDS + 1).expect("window") * 1_000);
        let after = gate
            .begin(&verified, FORM_IDEMPOTENCY_WINDOW_SECONDS + 1)
            .await
            .expect("after window");
        assert_eq!(
            after,
            FormAdmission::AfterWindow {
                policy: AfterWindowPolicy::Forbidden
            }
        );
        assert_eq!(after.status(), Some(StatusCode::FORBIDDEN));
    }

    #[tokio::test]
    async fn gate_fails_closed_when_the_store_is_unavailable() {
        let ring = ring(7);
        let gate = FormSubmissionGate::new(Arc::new(FailingStore));
        let (value, _) =
            issue_form_token(&ring, &request(FORM_TOKEN_SOCIAL_TTL_SECONDS), 0).expect("issue");
        let verified = verify_form_token(&ring, &value, 0, &binding()).expect("verify");
        let error = gate.begin(&verified, 0).await.expect_err("fail closed");
        assert_eq!(error.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn gate_rejects_invalid_completion_records() {
        let store = store();
        let gate = FormSubmissionGate::new(store);
        let handle = FormSubmissionHandle {
            result_key: ReplayKey::form_token_consumed("x").form_token_result(),
            submission_id: "id".to_string(),
        };
        assert_eq!(
            gate.complete(&handle, 99, "digest", 0)
                .await
                .expect_err("status"),
            FormGateError::InvalidStatus(99)
        );
        assert_eq!(
            gate.complete(&handle, 200, "", 0)
                .await
                .expect_err("digest"),
            FormGateError::InvalidDigest
        );
    }

    #[test]
    fn form_pages_are_not_cacheable() {
        let mut headers = HeaderMap::new();
        apply_form_page_headers(&mut headers);
        assert_eq!(
            headers
                .get(http::header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store")
        );
        assert_eq!(
            headers
                .get(http::header::VARY)
                .and_then(|value| value.to_str().ok()),
            Some("Cookie")
        );
    }
}
