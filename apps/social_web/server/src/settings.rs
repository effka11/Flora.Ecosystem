#![forbid(unsafe_code)]
//! Tier 1 `/settings`: authenticated account-security forms (P6-1f).
//!
//! The page is SSR-only: every form carries a single-use token, and a
//! successful enrolment response carries the one-time TOTP secret, so none of
//! that state may enter a hydration payload. The shell stays the single browser
//! edge: credentials/codes travel to `flora-api` through [`flora_shell::AuthUpstream`]
//! with the server-side access token, never from the browser.
//!
//! The upstream has no closed `2FA status` contract, so the page does not claim
//! the current state: it offers enrolment and disablement, and reports the
//! outcome of the action the browser actually submitted.

use std::net::SocketAddr;

use axum::body::Bytes;
use axum::extract::rejection::QueryRejection;
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_client_api_contracts::{
    DisableTwoFactorRequest, TwoFactorCodeRequest, TwoFactorPasswordRequest,
};
use flora_shell::form_token::{FormAdmission, FormTokenBinding, FormTokenRequest};
use flora_shell::no_js_form::{
    FORM_TOKEN_FIELD, FormFieldKind, FormFieldSpec, FormRejection, FormSchema, submitted_field,
    verify_submission_request, verify_submission_timing,
};
use flora_shell::render::{
    COOKIE_VARY, ERROR_CACHE_CONTROL, PRIVATE_CACHE_CONTROL, render_response_with_body,
};
use flora_shell::{
    AccessTokenOutcome, AccountOutcome, FormRateDecision, SetupOutcome, ShellState, access_token,
    issue_form_token, verify_form_token,
};
use serde::Deserialize;
use social_web_view::content::{
    EnrollmentRender, PageData, Route, SETTINGS_HREF, SettingsErrorKind, SettingsFormRender,
    SettingsNotice, SettingsRender, Theme, resolve,
};
use social_web_view::hydration::HydrationAttributes;
use social_web_view::i18n::Locale;

use crate::routes::{PageSession, locale, page_session, redirect_to_login, session_cookie};
use crate::view;

/// Same-origin action of every settings form.
pub const SETTINGS_ACTION: &str = SETTINGS_HREF;
/// Route scope bound into the settings form tokens.
pub const SETTINGS_ROUTE_SCOPE: &str = "settings";
/// Form id of the enrolment setup form.
pub const SETTINGS_SETUP_FORM_ID: &str = "settings-2fa-setup";
/// Form id of the enrolment confirmation form.
pub const SETTINGS_ENABLE_FORM_ID: &str = "settings-2fa-enable";
/// Form id of the disable form.
pub const SETTINGS_DISABLE_FORM_ID: &str = "settings-2fa-disable";

const SETUP_OK_DIGEST: &str = "settings:2fa:setup-ok";
const ENABLED_DIGEST: &str = "settings:redirect:enabled";
const DISABLED_DIGEST: &str = "settings:redirect:disabled";
const LOGIN_DIGEST: &str = "settings:redirect:login";
const REJECTED_DIGEST: &str = "settings:2fa:rejected";
const UNAVAILABLE_DIGEST: &str = "settings:2fa:unavailable";

/// Query of `/settings`; only the post-redirect notice selector is read.
#[derive(Debug, Deserialize)]
pub struct SettingsParams {
    #[serde(default)]
    status: Option<String>,
}

/// GET `/settings`.
pub async fn show(
    State(state): State<ShellState>,
    headers: HeaderMap,
    params: Result<Query<SettingsParams>, QueryRejection>,
) -> Response {
    let page_locale = locale(&headers);
    let Ok(session) = page_session(&state, &headers) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return redirect_to_login();
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return redirect_to_login();
    };
    // A malformed or unknown `status` simply shows no notice; the value is only
    // a selector, never trusted content.
    let notice = params
        .ok()
        .and_then(|Query(params)| params.status)
        .as_deref()
        .and_then(SettingsNotice::from_status);
    render(
        &state,
        &session,
        &session_id,
        page_locale,
        None,
        notice,
        None,
        StatusCode::OK,
    )
}

/// POST `/settings`.
pub async fn submit(
    State(state): State<ShellState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let page_locale = locale(&headers);
    let Ok(session) = page_session(&state, &headers) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return redirect_to_login();
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return redirect_to_login();
    };
    let (Some(auth), Some(forms)) = (state.auth.clone(), state.forms.clone()) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };

    let now = flora_shell::service_jwt::unix_now();
    if !flora_shell::headers::is_same_origin_request(&state.policy, &headers) {
        return render(
            &state,
            &session,
            &session_id,
            page_locale,
            Some(SettingsErrorKind::FormExpired),
            None,
            None,
            StatusCode::FORBIDDEN,
        );
    }
    match forms.check_rate(client.ip(), SETTINGS_ACTION, now).await {
        FormRateDecision::Allow => {}
        FormRateDecision::Limited {
            retry_after_seconds,
        } => {
            let mut response = render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::RateLimited),
                None,
                None,
                StatusCode::TOO_MANY_REQUESTS,
            );
            if let Ok(value) = HeaderValue::from_str(&retry_after_seconds.to_string()) {
                response.headers_mut().insert(header::RETRY_AFTER, value);
            }
            return response;
        }
        FormRateDecision::Unavailable => {
            return render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::Unavailable),
                None,
                None,
                StatusCode::SERVICE_UNAVAILABLE,
            );
        }
    }

    let raw_token = match submitted_field(&body, FORM_TOKEN_FIELD) {
        Ok(Some(token)) => token,
        Ok(None) | Err(_) => {
            return render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::FormExpired),
                None,
                None,
                StatusCode::FORBIDDEN,
            );
        }
    };
    let Some((schema, token)) = verified_form(&state, &raw_token, now, &session_id) else {
        return render(
            &state,
            &session,
            &session_id,
            page_locale,
            Some(SettingsErrorKind::FormExpired),
            None,
            None,
            StatusCode::FORBIDDEN,
        );
    };
    let fields = match verify_submission_request(&state.policy, &schema, &token, &headers, &body) {
        Ok(fields) => fields.fields,
        Err(rejection) => {
            return form_rejection_response(&state, &session, &session_id, page_locale, &rejection);
        }
    };
    if verify_submission_timing(&token, now, state.policy.form_min_fill_seconds).is_err() {
        return render(
            &state,
            &session,
            &session_id,
            page_locale,
            Some(SettingsErrorKind::FormExpired),
            None,
            None,
            StatusCode::FORBIDDEN,
        );
    }

    let admission = match forms.begin(&token, now).await {
        Ok(admission) => admission,
        Err(error) => {
            return render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::Unavailable),
                None,
                None,
                error.status(),
            );
        }
    };
    let handle = match admission {
        FormAdmission::Proceed(handle) => handle,
        FormAdmission::Cached(record) => {
            return cached_response(
                &state,
                &session,
                &session_id,
                page_locale,
                record.status,
                &record.digest,
            );
        }
        FormAdmission::InFlight {
            retry_after_seconds,
        } => {
            let mut response = render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::Unavailable),
                None,
                None,
                StatusCode::CONFLICT,
            );
            if let Ok(value) = HeaderValue::from_str(&retry_after_seconds.to_string()) {
                response.headers_mut().insert(header::RETRY_AFTER, value);
            }
            return response;
        }
        FormAdmission::AfterWindow { policy } => {
            return render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::FormExpired),
                None,
                None,
                policy.status(),
            );
        }
    };

    let mutation = match schema.form_id.as_str() {
        SETTINGS_SETUP_FORM_ID => {
            let password = fields.get("password").cloned().unwrap_or_default();
            match access_token(&state, &session_id).await {
                AccessTokenOutcome::Token(token) => {
                    match auth
                        .begin_two_factor_setup(
                            &token,
                            &TwoFactorPasswordRequest {
                                password: Some(password),
                            },
                        )
                        .await
                    {
                        Ok(SetupOutcome::Setup(setup)) => Mutation::Setup(setup),
                        Ok(SetupOutcome::Rejected) => Mutation::Rejected,
                        Ok(SetupOutcome::Unauthenticated) => Mutation::Unauthenticated,
                        Ok(SetupOutcome::Unavailable) | Err(_) => Mutation::Unavailable,
                    }
                }
                AccessTokenOutcome::Unauthenticated => Mutation::Unauthenticated,
                AccessTokenOutcome::Unavailable => Mutation::Unavailable,
            }
        }
        SETTINGS_ENABLE_FORM_ID => {
            let code = fields.get("code").cloned().unwrap_or_default();
            match access_token(&state, &session_id).await {
                AccessTokenOutcome::Token(token) => {
                    match auth
                        .enable_two_factor(&token, &TwoFactorCodeRequest { code: Some(code) })
                        .await
                    {
                        Ok(AccountOutcome::Done) => Mutation::Enabled,
                        Ok(AccountOutcome::Rejected) => Mutation::Rejected,
                        Ok(AccountOutcome::Unauthenticated) => Mutation::Unauthenticated,
                        Ok(AccountOutcome::Unavailable) | Err(_) => Mutation::Unavailable,
                    }
                }
                AccessTokenOutcome::Unauthenticated => Mutation::Unauthenticated,
                AccessTokenOutcome::Unavailable => Mutation::Unavailable,
            }
        }
        SETTINGS_DISABLE_FORM_ID => {
            let password = fields.get("password").cloned().unwrap_or_default();
            let code = fields.get("code").cloned().unwrap_or_default();
            match access_token(&state, &session_id).await {
                AccessTokenOutcome::Token(token) => {
                    match auth
                        .disable_two_factor(
                            &token,
                            &DisableTwoFactorRequest {
                                password: Some(password),
                                code: Some(code),
                            },
                        )
                        .await
                    {
                        Ok(AccountOutcome::Done) => Mutation::Disabled,
                        Ok(AccountOutcome::Rejected) => Mutation::Rejected,
                        Ok(AccountOutcome::Unauthenticated) => Mutation::Unauthenticated,
                        Ok(AccountOutcome::Unavailable) | Err(_) => Mutation::Unavailable,
                    }
                }
                AccessTokenOutcome::Unauthenticated => Mutation::Unauthenticated,
                AccessTokenOutcome::Unavailable => Mutation::Unavailable,
            }
        }
        // `verified_form` only admits the three ids above.
        _ => Mutation::Unavailable,
    };

    match mutation {
        Mutation::Setup(setup) => {
            let _ = forms.complete(&handle, 200, SETUP_OK_DIGEST, now).await;
            render(
                &state,
                &session,
                &session_id,
                page_locale,
                None,
                None,
                Some(EnrollmentRender {
                    secret: setup.secret,
                    otpauth_uri: setup.otp_auth_uri,
                }),
                StatusCode::OK,
            )
        }
        Mutation::Enabled => {
            let _ = forms
                .complete(&handle, StatusCode::SEE_OTHER.as_u16(), ENABLED_DIGEST, now)
                .await;
            redirect_to_notice(SettingsNotice::Enabled)
        }
        Mutation::Disabled => {
            let _ = forms
                .complete(
                    &handle,
                    StatusCode::SEE_OTHER.as_u16(),
                    DISABLED_DIGEST,
                    now,
                )
                .await;
            redirect_to_notice(SettingsNotice::Disabled)
        }
        Mutation::Rejected => {
            let _ = forms
                .complete(
                    &handle,
                    StatusCode::BAD_REQUEST.as_u16(),
                    REJECTED_DIGEST,
                    now,
                )
                .await;
            render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::InvalidConfirmation),
                None,
                None,
                StatusCode::BAD_REQUEST,
            )
        }
        Mutation::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            let _ = forms
                .complete(&handle, StatusCode::SEE_OTHER.as_u16(), LOGIN_DIGEST, now)
                .await;
            redirect_to_login()
        }
        Mutation::Unavailable => {
            let _ = forms
                .complete(
                    &handle,
                    StatusCode::SERVICE_UNAVAILABLE.as_u16(),
                    UNAVAILABLE_DIGEST,
                    now,
                )
                .await;
            render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::Unavailable),
                None,
                None,
                StatusCode::SERVICE_UNAVAILABLE,
            )
        }
    }
}

/// One authenticated mutation result; secrets stay out of `Debug`.
enum Mutation {
    Setup(flora_client_api_contracts::TwoFactorSetupResponse),
    Enabled,
    Disabled,
    Rejected,
    Unauthenticated,
    Unavailable,
}

fn verified_form(
    state: &ShellState,
    raw_token: &str,
    now: i64,
    session_id: &str,
) -> Option<(FormSchema, flora_shell::VerifiedFormToken)> {
    for form_id in [
        SETTINGS_SETUP_FORM_ID,
        SETTINGS_ENABLE_FORM_ID,
        SETTINGS_DISABLE_FORM_ID,
    ] {
        let schema = schema(form_id);
        let binding = binding(state, &schema, session_id);
        if let Ok(token) = verify_form_token(&state.keys, raw_token, now, &binding) {
            return Some((schema, token));
        }
    }
    None
}

fn schema(form_id: &str) -> FormSchema {
    let fields = match form_id {
        SETTINGS_SETUP_FORM_ID => vec![FormFieldSpec::new("password", FormFieldKind::Text, true)],
        SETTINGS_ENABLE_FORM_ID => vec![FormFieldSpec::new("code", FormFieldKind::Text, true)],
        _ => vec![
            FormFieldSpec::new("password", FormFieldKind::Text, true),
            FormFieldSpec::new("code", FormFieldKind::Text, true),
        ],
    };
    FormSchema::new(form_id, SETTINGS_ROUTE_SCOPE, SETTINGS_ACTION, fields)
}

fn binding(state: &ShellState, schema: &FormSchema, session_id: &str) -> FormTokenBinding {
    FormTokenBinding {
        form_id: schema.form_id.clone(),
        route_scope: SETTINGS_ROUTE_SCOPE.to_string(),
        origin: state.policy.public_origin.clone(),
        session_id: Some(session_id.to_string()),
        account_id: None,
    }
}

fn cached_response(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    status: u16,
    digest: &str,
) -> Response {
    match StatusCode::from_u16(status) {
        Ok(StatusCode::SEE_OTHER) => match digest {
            ENABLED_DIGEST => redirect_to_notice(SettingsNotice::Enabled),
            DISABLED_DIGEST => redirect_to_notice(SettingsNotice::Disabled),
            // A replay of a lost session cannot be authenticated again.
            _ => redirect_to_login(),
        },
        Ok(StatusCode::OK) => render(
            state,
            session,
            session_id,
            page_locale,
            // The enrolment secret is shown exactly once; a replay must restart.
            Some(SettingsErrorKind::FormExpired),
            None,
            None,
            StatusCode::OK,
        ),
        Ok(StatusCode::BAD_REQUEST) => render(
            state,
            session,
            session_id,
            page_locale,
            Some(SettingsErrorKind::InvalidConfirmation),
            None,
            None,
            StatusCode::BAD_REQUEST,
        ),
        _ => render(
            state,
            session,
            session_id,
            page_locale,
            Some(SettingsErrorKind::Unavailable),
            None,
            None,
            StatusCode::SERVICE_UNAVAILABLE,
        ),
    }
}

fn form_rejection_response(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    rejection: &FormRejection,
) -> Response {
    render(
        state,
        session,
        session_id,
        page_locale,
        Some(SettingsErrorKind::FormExpired),
        None,
        None,
        rejection.status(),
    )
}

fn redirect_to_notice(notice: SettingsNotice) -> Response {
    let location = match notice {
        SettingsNotice::Enabled => "/settings?status=enabled",
        SettingsNotice::Disabled => "/settings?status=disabled",
    };
    let mut response = StatusCode::SEE_OTHER.into_response();
    response
        .headers_mut()
        .insert(header::LOCATION, HeaderValue::from_static(location));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[allow(clippy::too_many_arguments)]
fn render(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    error: Option<SettingsErrorKind>,
    notice: Option<SettingsNotice>,
    enrollment: Option<EnrollmentRender>,
    status: StatusCode,
) -> Response {
    let Some(account) = &session.account else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let now = flora_shell::service_jwt::unix_now();
    let Ok(setup) = issue_form(state, session_id, SETTINGS_SETUP_FORM_ID, now) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Ok(disable) = issue_form(state, session_id, SETTINGS_DISABLE_FORM_ID, now) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let enable = match &enrollment {
        Some(_) => match issue_form(state, session_id, SETTINGS_ENABLE_FORM_ID, now) {
            Ok(form) => Some(form),
            Err(()) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        },
        None => None,
    };

    let mut data = PageData::new(
        Route::Settings,
        page_locale,
        state.policy.public_origin.clone(),
        Theme::Dark,
    );
    data.account = session.account.clone();
    data.settings = Some(SettingsRender {
        action: SETTINGS_ACTION.to_string(),
        csrf_token: account.csrf_token.clone(),
        error,
        notice,
        enrollment,
        setup,
        enable,
        disable,
    });
    let Ok(content) = resolve(&data) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    // Every form carries a single-use token and a successful enrolment carries
    // the TOTP secret: the page must not invite hydration.
    let hydration = HydrationAttributes::ssr_only();
    let Ok(page) = view::page(&content) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let body = view::body(&content, &hydration);
    let Ok(mut response) = render_response_with_body(&page, &body, &state.policy, status) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    *response.status_mut() = status;
    let headers = response.headers_mut();
    let cache_control = if status == StatusCode::OK {
        PRIVATE_CACHE_CONTROL
    } else {
        ERROR_CACHE_CONTROL
    };
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control),
    );
    headers.insert(header::VARY, HeaderValue::from_static(COOKIE_VARY));
    if let Some(cookie) = &session.csrf_cookie
        && let Ok(value) = HeaderValue::from_str(cookie)
    {
        headers.append(header::SET_COOKIE, value);
    }
    response
}

fn issue_form(
    state: &ShellState,
    session_id: &str,
    form_id: &str,
    now: i64,
) -> Result<SettingsFormRender, ()> {
    let schema = schema(form_id);
    let (form_token, _) = issue_form_token(
        &state.keys,
        &FormTokenRequest {
            binding: binding(state, &schema, session_id),
            ttl_seconds: state.policy.form_token_ttl_seconds,
        },
        now,
    )
    .map_err(|_| ())?;
    Ok(SettingsFormRender {
        form_id: form_id.to_string(),
        form_token,
    })
}

/// Session CSRF value sent by the browser.
#[cfg(test)]
const TEST_COOKIE: &str = "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-value";

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::Request;
    use axum::routing::get;
    use axum::{Extension, Router};
    use ed25519_dalek::SigningKey;
    use flora_client_api_contracts::{LoginRequest, TwoFactorSetupResponse};
    use flora_shell::{
        AuthUpstream, AuthUpstreamError, FormFuture, FormRateLimitConfig, MemorySessions,
        ReqwestEpochUpstream, ShellPolicy, UpstreamKeyRing, service_jwt::unix_now,
    };
    use tower::ServiceExt;

    use super::*;

    struct StubAuth {
        setup: SetupOutcome,
        enable: AccountOutcome,
        disable: AccountOutcome,
        setup_calls: AtomicU32,
        enable_calls: AtomicU32,
        disable_calls: AtomicU32,
    }

    impl StubAuth {
        fn new(setup: SetupOutcome, enable: AccountOutcome, disable: AccountOutcome) -> Arc<Self> {
            Arc::new(Self {
                setup,
                enable,
                disable,
                setup_calls: AtomicU32::new(0),
                enable_calls: AtomicU32::new(0),
                disable_calls: AtomicU32::new(0),
            })
        }
    }

    impl AuthUpstream for StubAuth {
        fn login<'a>(
            &'a self,
            _request: &'a LoginRequest,
        ) -> FormFuture<'a, Result<flora_shell::LoginOutcome, AuthUpstreamError>> {
            Box::pin(async { Ok(flora_shell::LoginOutcome::Unavailable) })
        }

        fn refresh<'a>(
            &'a self,
            _request: &'a flora_client_api_contracts::RefreshRequest,
        ) -> FormFuture<'a, Result<flora_shell::RefreshOutcome, AuthUpstreamError>> {
            Box::pin(async { Ok(flora_shell::RefreshOutcome::Rejected) })
        }

        fn logout<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> FormFuture<'a, Result<(), AuthUpstreamError>> {
            Box::pin(async { Ok(()) })
        }

        fn begin_two_factor_setup<'a>(
            &'a self,
            _access_token: &'a str,
            _request: &'a TwoFactorPasswordRequest,
        ) -> FormFuture<'a, Result<SetupOutcome, AuthUpstreamError>> {
            self.setup_calls.fetch_add(1, Ordering::SeqCst);
            let outcome = self.setup.clone();
            Box::pin(async move { Ok(outcome) })
        }

        fn enable_two_factor<'a>(
            &'a self,
            _access_token: &'a str,
            _request: &'a TwoFactorCodeRequest,
        ) -> FormFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
            self.enable_calls.fetch_add(1, Ordering::SeqCst);
            let outcome = self.enable;
            Box::pin(async move { Ok(outcome) })
        }

        fn disable_two_factor<'a>(
            &'a self,
            _access_token: &'a str,
            _request: &'a DisableTwoFactorRequest,
        ) -> FormFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
            self.disable_calls.fetch_add(1, Ordering::SeqCst);
            let outcome = self.disable;
            Box::pin(async move { Ok(outcome) })
        }
    }

    fn policy() -> ShellPolicy {
        let mut policy = ShellPolicy::social();
        policy.form_min_fill_seconds = 0;
        policy
    }

    fn state(auth: Arc<StubAuth>) -> (ShellState, Arc<MemorySessions>) {
        state_with_limits(auth, policy().form_rate_limit)
    }

    fn state_with_limits(
        auth: Arc<StubAuth>,
        limits: FormRateLimitConfig,
    ) -> (ShellState, Arc<MemorySessions>) {
        let policy = policy();
        let sessions = Arc::new(MemorySessions::new());
        sessions.insert_with_id(
            "session-1",
            flora_shell::SessionTokens {
                access_token: "access-1".to_string(),
                refresh_token: "refresh-1".to_string(),
                expires_at: unix_now() + 600,
            },
        );
        let keys = Arc::new(
            UpstreamKeyRing::new("form-kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
        );
        let upstream = Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base"));
        let forms = flora_shell::memory_form_runtime(limits).expect("forms");
        let state = ShellState::new(policy, sessions.clone(), upstream, keys)
            .with_auth(auth)
            .with_forms(forms);
        (state, sessions)
    }

    fn app(state: ShellState) -> Router {
        Router::new()
            .route("/settings", get(show).post(submit))
            .with_state(state)
            .layer(Extension(ConnectInfo(SocketAddr::from((
                Ipv4Addr::new(127, 0, 0, 1),
                1234,
            )))))
    }

    fn get_request(cookie: Option<&str>) -> Request<Body> {
        let mut builder = Request::builder()
            .uri("/settings")
            .header(header::ACCEPT_LANGUAGE, "en");
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        builder.body(Body::empty()).expect("request")
    }

    fn post(body: String, cookie: &str) -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri("/settings")
            .header(header::ACCEPT_LANGUAGE, "en")
            .header(header::ORIGIN, "https://social.flora-s.net")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::COOKIE, cookie)
            .body(Body::from(body))
            .expect("request")
    }

    fn header_value(response: &Response, name: header::HeaderName) -> Option<&str> {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    }

    fn hidden(body: &str, name: &str) -> String {
        let marker = format!("name=\"{name}\"");
        let start = body
            .find(&marker)
            .unwrap_or_else(|| panic!("missing {name}"))
            + marker.len();
        let value = "value=\"";
        let start = body[start..]
            .find(value)
            .unwrap_or_else(|| panic!("missing value for {name}"))
            + start
            + value.len();
        let end = body[start..].find('"').expect("value end");
        body[start..start + end].to_string()
    }

    fn form_token(body: &str, form_id: &str) -> String {
        let marker = format!("value=\"{form_id}\"");
        let start = body
            .find(&marker)
            .unwrap_or_else(|| panic!("missing form {form_id}"))
            + marker.len();
        hidden(&body[start..], "__flora_form_token")
    }

    fn form_body(form_id: &str, token: &str, csrf: &str, extra: &[(&str, &str)]) -> String {
        let mut pairs = vec![
            ("__flora_form_id", form_id.to_string()),
            ("__flora_form_token", token.to_string()),
            ("__flora_csrf", csrf.to_string()),
            ("__flora_website", String::new()),
        ];
        for (name, value) in extra {
            pairs.push((name, (*value).to_string()));
        }
        pairs
            .into_iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("&")
    }

    async fn get_page(app: &Router) -> String {
        let response = app
            .clone()
            .oneshot(get_request(Some(TEST_COOKIE)))
            .await
            .expect("get");
        assert_eq!(response.status(), StatusCode::OK);
        body_string(response).await
    }

    async fn body_string(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        String::from_utf8(bytes.to_vec()).expect("utf8")
    }

    fn enrolment() -> SetupOutcome {
        SetupOutcome::Setup(TwoFactorSetupResponse {
            secret: "JBSWY3DPEHPK3PXP".to_string(),
            otp_auth_uri: "otpauth://totp/Flora:alice?secret=JBSWY3DPEHPK3PXP".to_string(),
        })
    }

    #[tokio::test]
    async fn settings_require_a_live_session() {
        let auth = StubAuth::new(enrolment(), AccountOutcome::Done, AccountOutcome::Done);
        let (state, _) = state(auth);
        let response = app(state)
            .oneshot(get_request(None))
            .await
            .expect("anonymous settings");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
    }

    #[tokio::test]
    async fn the_page_is_private_ssr_only_and_carries_the_two_forms() {
        let auth = StubAuth::new(enrolment(), AccountOutcome::Done, AccountOutcome::Done);
        let (state, _) = state(auth);
        let app = app(state);
        let response = app
            .clone()
            .oneshot(get_request(Some(TEST_COOKIE)))
            .await
            .expect("settings");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(PRIVATE_CACHE_CONTROL)
        );
        assert_eq!(header_value(&response, header::VARY), Some(COOKIE_VARY));
        let body = body_string(response).await;
        assert_eq!(
            body.matches("action=\"/settings\"").count(),
            2,
            "setup + disable"
        );
        assert!(body.contains("name=\"password\""));
        assert!(body.contains("name=\"code\""));
        assert!(body.contains("settings-2fa-setup"));
        assert!(body.contains("settings-2fa-disable"));
        assert!(!body.contains("settings-2fa-enable"));
        assert!(body.contains("name=\"__flora_csrf\" value=\"csrf-value\""));
        assert!(
            !body.contains("data-flora-payload") && !body.contains("data-flora-view"),
            "a single-use form page must not invite hydration"
        );
        assert!(!body.contains("<script"));
        assert!(!body.contains("data-flora-hydrated"));
    }

    #[tokio::test]
    async fn a_missing_csrf_cookie_is_minted_for_the_forms() {
        let auth = StubAuth::new(enrolment(), AccountOutcome::Done, AccountOutcome::Done);
        let (state, _) = state(auth);
        let response = app(state)
            .oneshot(get_request(Some("__Host-flora_refresh=session-1")))
            .await
            .expect("settings");
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response
                .headers()
                .get_all(header::SET_COOKIE)
                .iter()
                .any(|value| value
                    .to_str()
                    .is_ok_and(|cookie| cookie.starts_with("__Host-flora_csrf="))),
            "a missing CSRF cookie is minted for the forms"
        );
    }

    #[tokio::test]
    async fn setup_shows_the_secret_once_and_never_replays_it() {
        let auth = StubAuth::new(enrolment(), AccountOutcome::Done, AccountOutcome::Done);
        let (state, _) = state(auth.clone());
        let app = app(state);
        let body = get_page(&app).await;
        let token = form_body(
            SETTINGS_SETUP_FORM_ID,
            &form_token(&body, SETTINGS_SETUP_FORM_ID),
            "csrf-value",
            &[("password", "secret")],
        );
        let response = app
            .clone()
            .oneshot(post(token.clone(), TEST_COOKIE))
            .await
            .expect("setup");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(PRIVATE_CACHE_CONTROL)
        );
        let html = body_string(response).await;
        assert!(html.contains("JBSWY3DPEHPK3PXP"));
        assert!(html.contains("otpauth://totp/Flora:alice"));
        assert!(html.contains("settings-2fa-enable"));
        assert_eq!(auth.setup_calls.load(Ordering::SeqCst), 1);

        // Same single-use token: the secret is not stored, so a replay can only
        // report an expired form and must not call the upstream again.
        let replay = app.oneshot(post(token, TEST_COOKIE)).await.expect("replay");
        assert_eq!(replay.status(), StatusCode::OK);
        let html = body_string(replay).await;
        assert!(!html.contains("JBSWY3DPEHPK3PXP"));
        assert!(html.contains("expired"));
        assert_eq!(auth.setup_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn rejected_confirmation_re_renders_the_forms() {
        let auth = StubAuth::new(
            SetupOutcome::Rejected,
            AccountOutcome::Done,
            AccountOutcome::Done,
        );
        let (state, _) = state(auth);
        let app = app(state);
        let body = get_page(&app).await;
        let token = form_body(
            SETTINGS_SETUP_FORM_ID,
            &form_token(&body, SETTINGS_SETUP_FORM_ID),
            "csrf-value",
            &[("password", "wrong")],
        );
        let response = app
            .oneshot(post(token, TEST_COOKIE))
            .await
            .expect("rejected setup");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(ERROR_CACHE_CONTROL)
        );
        let html = body_string(response).await;
        assert!(html.contains("role=\"alert\""));
        assert!(html.contains("rejected"));
        assert_eq!(html.matches("action=\"/settings\"").count(), 2);
    }

    #[tokio::test]
    async fn enable_and_disable_redirect_to_their_notice() {
        let auth = StubAuth::new(enrolment(), AccountOutcome::Done, AccountOutcome::Done);
        let (state, _) = state(auth.clone());
        let app = app(state);
        let body = get_page(&app).await;

        // Enrolment must be started first: the enable form token exists only
        // after the setup response rendered it.
        let setup = form_body(
            SETTINGS_SETUP_FORM_ID,
            &form_token(&body, SETTINGS_SETUP_FORM_ID),
            "csrf-value",
            &[("password", "secret")],
        );
        let enrolled = app
            .clone()
            .oneshot(post(setup, TEST_COOKIE))
            .await
            .expect("setup");
        let enrolled = body_string(enrolled).await;
        let enable = form_body(
            SETTINGS_ENABLE_FORM_ID,
            &form_token(&enrolled, SETTINGS_ENABLE_FORM_ID),
            "csrf-value",
            &[("code", "123456")],
        );
        let response = app
            .clone()
            .oneshot(post(enable, TEST_COOKIE))
            .await
            .expect("enable");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            header_value(&response, header::LOCATION),
            Some("/settings?status=enabled")
        );
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("no-store")
        );

        let body = get_page(&app).await;
        let disable = form_body(
            SETTINGS_DISABLE_FORM_ID,
            &form_token(&body, SETTINGS_DISABLE_FORM_ID),
            "csrf-value",
            &[("password", "secret"), ("code", "654321")],
        );
        let response = app
            .oneshot(post(disable, TEST_COOKIE))
            .await
            .expect("disable");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            header_value(&response, header::LOCATION),
            Some("/settings?status=disabled")
        );
        assert_eq!(auth.enable_calls.load(Ordering::SeqCst), 1);
        assert_eq!(auth.disable_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_token_bound_to_another_session_is_rejected() {
        let auth = StubAuth::new(enrolment(), AccountOutcome::Done, AccountOutcome::Done);
        let (state, sessions) = state(auth);
        sessions.insert_with_id(
            "session-2",
            flora_shell::SessionTokens {
                access_token: "access-2".to_string(),
                refresh_token: "refresh-2".to_string(),
                expires_at: unix_now() + 600,
            },
        );
        let app = app(state);
        let body = get_page(&app).await;
        let token = form_body(
            SETTINGS_SETUP_FORM_ID,
            &form_token(&body, SETTINGS_SETUP_FORM_ID),
            "csrf-value",
            &[("password", "secret")],
        );
        let response = app
            .oneshot(post(
                token,
                "__Host-flora_refresh=session-2; __Host-flora_csrf=csrf-value",
            ))
            .await
            .expect("foreign token");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn a_revoked_upstream_token_removes_the_shell_session() {
        let auth = StubAuth::new(
            SetupOutcome::Unauthenticated,
            AccountOutcome::Done,
            AccountOutcome::Unauthenticated,
        );
        let (state, sessions) = state(auth);
        let app = app(state);
        let body = get_page(&app).await;
        let token = form_body(
            SETTINGS_SETUP_FORM_ID,
            &form_token(&body, SETTINGS_SETUP_FORM_ID),
            "csrf-value",
            &[("password", "secret")],
        );
        let response = app
            .oneshot(post(token, TEST_COOKIE))
            .await
            .expect("revoked");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
        assert!(
            sessions.tokens("session-1").is_none(),
            "a revoked token must drop the shell session"
        );
    }

    #[tokio::test]
    async fn a_submitted_form_id_must_match_the_signed_token() {
        let auth = StubAuth::new(enrolment(), AccountOutcome::Done, AccountOutcome::Done);
        let (state, _) = state(auth);
        let app = app(state);
        let body = get_page(&app).await;
        let token = form_body(
            "settings-2fa-unknown",
            &form_token(&body, SETTINGS_SETUP_FORM_ID),
            "csrf-value",
            &[("password", "secret")],
        );
        let response = app
            .oneshot(post(token, TEST_COOKIE))
            .await
            .expect("unknown form");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn the_rate_limit_stops_repeated_submissions() {
        let auth = StubAuth::new(enrolment(), AccountOutcome::Done, AccountOutcome::Done);
        let (state, _) = state_with_limits(
            auth,
            FormRateLimitConfig {
                per_minute: 2,
                per_day: 10,
            },
        );
        let app = app(state);
        let body = get_page(&app).await;
        let token = form_body(
            SETTINGS_SETUP_FORM_ID,
            &form_token(&body, SETTINGS_SETUP_FORM_ID),
            "csrf-value",
            &[("password", "secret")],
        );
        let response = app
            .clone()
            .oneshot(post(token, TEST_COOKIE))
            .await
            .expect("first");
        assert_eq!(response.status(), StatusCode::OK);
        let body = get_page(&app).await;
        let token = form_body(
            SETTINGS_SETUP_FORM_ID,
            &form_token(&body, SETTINGS_SETUP_FORM_ID),
            "csrf-value",
            &[("password", "secret")],
        );
        let response = app
            .clone()
            .oneshot(post(token, TEST_COOKIE))
            .await
            .expect("second");
        assert_eq!(response.status(), StatusCode::OK);
        let body = get_page(&app).await;
        let token = form_body(
            SETTINGS_SETUP_FORM_ID,
            &form_token(&body, SETTINGS_SETUP_FORM_ID),
            "csrf-value",
            &[("password", "secret")],
        );
        let response = app.oneshot(post(token, TEST_COOKIE)).await.expect("third");
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(header_value(&response, header::RETRY_AFTER).is_some());
    }
}
