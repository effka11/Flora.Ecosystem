#![forbid(unsafe_code)]
//! Tier 1 `/login`: the shell-owned no-JS auth flow (P6-1).
//!
//! The shell is the single browser auth edge: it renders the forms, enforces
//! the form-token contract (origin, session CSRF, single use, honeypot, minimum
//! fill, anonymous rate limit), forwards credentials to `flora-api` through
//! [`flora_shell::AuthUpstream`] and issues its own `__Host-` session/CSRF
//! cookies. Credentials and upstream bodies are never logged.
//!
//! One route serves every auth step; the hidden `__flora_form_id` selects the
//! submission schema (sign-in, TOTP challenge, registration, registration code,
//! password reset start/code/new password). Multi-step flows carry their opaque
//! upstream token in the hidden `flow_token` field, bound into the signed
//! form token (`FormTokenBinding::account_id`) so tampering breaks verification.
//!
//! The page is SSR-only: the hidden single-use token is render-time state and
//! is not part of the hydration payload, so no wasm loader tag is attached.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_client_api_contracts::{LoginRequest, LoginResponse};
use flora_shell::csrf::new_csrf_token;
use flora_shell::form_token::{FormSubmissionHandle, FormTokenBinding, FormTokenRequest};
use flora_shell::no_js_form::{
    FORM_TOKEN_FIELD, FormFieldKind, FormFieldSpec, FormRejection, FormSchema, submitted_field,
    verify_submission_request, verify_submission_timing,
};
use flora_shell::{
    FormAdmission, FormFlowPort, FormRateDecision, LoginOutcome, RegisterOutcome,
    RegisterVerifyOutcome, ResetCompleteOutcome, ResetStartOutcome, ResetVerifyOutcome,
    SESSION_TTL_SECONDS, SessionTokens, ShellState,
    cookies::{csrf_cookie, read_cookie, refresh_cookie},
    issue_form_token, valid_account_email, valid_flow_token, verify_form_token,
};
use social_web_view::content::{
    LoginErrorKind, LoginMode, LoginNotice, LoginRender, PageData, Route, Theme, resolve,
};
use social_web_view::hydration::HydrationAttributes;
use social_web_view::i18n::Locale;

use crate::view;

/// Route scope bound into the auth form tokens.
pub const LOGIN_ROUTE_SCOPE: &str = "login";
/// Form id of the credential form.
pub const LOGIN_FORM_ID: &str = "login";
/// Form id of the TOTP challenge form.
pub const LOGIN_TWO_FACTOR_FORM_ID: &str = "login-two-factor";
/// Form id of the registration credentials form.
pub const LOGIN_REGISTER_FORM_ID: &str = "login-register";
/// Form id of the registration confirmation-code form.
pub const LOGIN_VERIFY_FORM_ID: &str = "login-verify";
/// Form id of the password reset email form.
pub const LOGIN_RESET_START_FORM_ID: &str = "login-reset-start";
/// Form id of the password reset code form.
pub const LOGIN_RESET_CODE_FORM_ID: &str = "login-reset-code";
/// Form id of the new-password form.
pub const LOGIN_RESET_PASSWORD_FORM_ID: &str = "login-reset-password";
/// Hidden field carrying the opaque upstream flow token.
pub const LOGIN_FLOW_FIELD: &str = "flow_token";
/// Same-origin form action.
pub const LOGIN_ACTION: &str = "/login";
/// Where a successful sign-in lands.
pub const LOGIN_SUCCESS_LOCATION: &str = "/feed";
/// Where a successful sign-in lands when the account still needs its profile
/// (upstream `requiresProfileCompletion`).
pub const PROFILE_COMPLETION_LOCATION: &str = "/profile";
/// Where a completed password reset lands (login form with the success notice).
pub const LOGIN_RESET_SUCCESS_LOCATION: &str = "/login?status=reset";

const LOGIN_OK_FEED_DIGEST: &str = "login:redirect:/feed";
const LOGIN_OK_PROFILE_DIGEST: &str = "login:redirect:/profile";
const LOGIN_TWO_FACTOR_DIGEST: &str = "login:two-factor";
const LOGIN_REJECTED_DIGEST: &str = "login:invalid";
const LOGIN_UNAVAILABLE_DIGEST: &str = "login:unavailable";
const LOGIN_RESET_DONE_DIGEST: &str = "login:reset:done";
const LOGIN_REGISTER_INVALID_DIGEST: &str = "login:register:invalid";
const LOGIN_REGISTER_MISMATCH_DIGEST: &str = "login:register:mismatch";
const LOGIN_REGISTER_TAKEN_DIGEST: &str = "login:register:taken";
const LOGIN_REGISTER_UNAVAILABLE_DIGEST: &str = "login:register:unavailable";
const LOGIN_VERIFY_EXPIRED_DIGEST: &str = "login:verify:expired";
const LOGIN_VERIFY_TAKEN_DIGEST: &str = "login:verify:taken";
const LOGIN_RESET_START_INVALID_DIGEST: &str = "login:reset-start:invalid";
const LOGIN_RESET_START_RATE_DIGEST: &str = "login:reset-start:rate";
const LOGIN_RESET_START_UNAVAILABLE_DIGEST: &str = "login:reset-start:unavailable";
const LOGIN_RESET_CODE_EXPIRED_DIGEST: &str = "login:reset-code:expired";
const LOGIN_RESET_PASSWORD_EXPIRED_DIGEST: &str = "login:reset-password:expired";
const LOGIN_VERIFY_STEP_PREFIX: &str = "login:verify:flow:";
const LOGIN_RESET_CODE_STEP_PREFIX: &str = "login:reset-code:flow:";
const LOGIN_RESET_PASSWORD_STEP_PREFIX: &str = "login:reset-password:flow:";
const LOGIN_VERIFY_INVALID_PREFIX: &str = "login:verify:invalid:";
const LOGIN_VERIFY_UNAVAILABLE_PREFIX: &str = "login:verify:unavailable:";
const LOGIN_RESET_CODE_INVALID_PREFIX: &str = "login:reset-code:invalid:";
const LOGIN_RESET_CODE_UNAVAILABLE_PREFIX: &str = "login:reset-code:unavailable:";
const LOGIN_RESET_PASSWORD_INVALID_PREFIX: &str = "login:reset-password:invalid:";
const LOGIN_RESET_PASSWORD_MISMATCH_PREFIX: &str = "login:reset-password:mismatch:";
const LOGIN_RESET_PASSWORD_UNAVAILABLE_PREFIX: &str = "login:reset-password:unavailable:";

/// GET `/login` (optionally `?mode=register|reset`, `?status=reset`).
pub async fn show(
    State(state): State<ShellState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let locale = locale(&headers);
    if signed_in(&state, &headers) {
        return redirect_to_feed(StatusCode::SEE_OTHER);
    }
    let (mode, notice) = show_query(query.as_deref());
    render(
        &state,
        &headers,
        locale,
        mode,
        None,
        None,
        None,
        notice,
        StatusCode::OK,
        None,
    )
}

fn show_query(query: Option<&str>) -> (LoginMode, Option<LoginNotice>) {
    let mut mode = LoginMode::Login;
    let mut notice = None;
    for pair in query.unwrap_or_default().split('&') {
        match pair.split_once('=') {
            Some(("mode", "register")) => mode = LoginMode::Register,
            Some(("mode", "reset")) => mode = LoginMode::ResetEmail,
            Some(("status", "reset")) => notice = Some(LoginNotice::PasswordReset),
            _ => {}
        }
    }
    (mode, notice)
}

/// POST `/login`.
pub async fn submit(
    State(state): State<ShellState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let locale = locale(&headers);
    if signed_in(&state, &headers) {
        return redirect_to_feed(StatusCode::SEE_OTHER);
    }
    let (Some(auth), Some(forms)) = (state.auth.clone(), state.forms.clone()) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };

    let now = flora_shell::service_jwt::unix_now();
    if !flora_shell::headers::is_same_origin_request(&state.policy, &headers) {
        return render(
            &state,
            &headers,
            locale,
            LoginMode::Login,
            Some(LoginErrorKind::FormExpired),
            None,
            None,
            None,
            StatusCode::FORBIDDEN,
            None,
        );
    }

    let ip = flora_shell::headers::client_ip(&headers, client.ip());
    // Trusted per-client rate key forwarded to `flora-api`: the upstream
    // anonymous-auth buckets are per IP, not one shared `anon` across shell users.
    let client_key = ip.to_string();
    match forms.check_rate(ip, LOGIN_ACTION, now).await {
        FormRateDecision::Allow => {}
        FormRateDecision::Limited {
            retry_after_seconds,
        } => {
            return render(
                &state,
                &headers,
                locale,
                LoginMode::Login,
                Some(LoginErrorKind::RateLimited),
                None,
                None,
                None,
                StatusCode::TOO_MANY_REQUESTS,
                Some(retry_after_seconds),
            );
        }
        FormRateDecision::Unavailable => {
            return render(
                &state,
                &headers,
                locale,
                LoginMode::Login,
                Some(LoginErrorKind::Unavailable),
                None,
                None,
                None,
                StatusCode::SERVICE_UNAVAILABLE,
                None,
            );
        }
    }

    let raw_token = match submitted_field(&body, FORM_TOKEN_FIELD) {
        Ok(Some(token)) => token,
        Ok(None) => {
            return render(
                &state,
                &headers,
                locale,
                LoginMode::Login,
                Some(LoginErrorKind::FormExpired),
                None,
                None,
                None,
                StatusCode::FORBIDDEN,
                None,
            );
        }
        Err(rejection) => {
            return render(
                &state,
                &headers,
                locale,
                LoginMode::Login,
                Some(LoginErrorKind::FormExpired),
                None,
                None,
                None,
                rejection.status(),
                None,
            );
        }
    };

    let flow_token = match submitted_field(&body, LOGIN_FLOW_FIELD) {
        Ok(Some(value)) if valid_flow_token(&value) => Some(value),
        _ => None,
    };

    // The token binding selects the rendered form: the schema form id and the
    // flow token are both signed into the token.
    let Some((mode, schema, token)) = verified_form(&state, &raw_token, now, flow_token.as_deref())
    else {
        return render(
            &state,
            &headers,
            locale,
            LoginMode::Login,
            Some(LoginErrorKind::FormExpired),
            None,
            None,
            None,
            StatusCode::FORBIDDEN,
            None,
        );
    };

    let fields = match verify_submission_request(&state.policy, &schema, &token, &headers, &body) {
        Ok(fields) => fields,
        Err(rejection) => {
            return form_rejection_response(
                &state,
                &headers,
                locale,
                mode,
                flow_token.as_deref(),
                &rejection,
            );
        }
    };
    let submitted = &fields.fields;
    if verify_submission_timing(&token, now, state.policy.form_min_fill_seconds).is_err() {
        return render(
            &state,
            &headers,
            locale,
            mode,
            Some(LoginErrorKind::FormExpired),
            flow_token.as_deref(),
            None,
            None,
            StatusCode::FORBIDDEN,
            None,
        );
    }

    let admission = match forms.begin(&token, now).await {
        Ok(admission) => admission,
        Err(error) => {
            return render(
                &state,
                &headers,
                locale,
                mode,
                Some(LoginErrorKind::Unavailable),
                flow_token.as_deref(),
                None,
                None,
                error.status(),
                None,
            );
        }
    };
    let handle = match admission {
        FormAdmission::Proceed(handle) => handle,
        FormAdmission::Cached(record) => {
            return cached_response(&state, &headers, locale, record.status, &record.digest);
        }
        FormAdmission::InFlight {
            retry_after_seconds,
        } => {
            return render(
                &state,
                &headers,
                locale,
                mode,
                Some(LoginErrorKind::Unavailable),
                flow_token.as_deref(),
                None,
                None,
                StatusCode::CONFLICT,
                Some(retry_after_seconds),
            );
        }
        FormAdmission::AfterWindow { policy } => {
            return render(
                &state,
                &headers,
                locale,
                mode,
                Some(LoginErrorKind::FormExpired),
                flow_token.as_deref(),
                None,
                None,
                policy.status(),
                None,
            );
        }
    };

    match mode {
        LoginMode::Login | LoginMode::TwoFactor => {
            submit_sign_in(
                &state,
                &forms,
                &auth,
                &handle,
                submitted,
                &headers,
                &client_key,
                locale,
                now,
                mode,
            )
            .await
        }
        LoginMode::Register => {
            submit_register(
                &state,
                &forms,
                &auth,
                &handle,
                submitted,
                &headers,
                &client_key,
                locale,
                now,
            )
            .await
        }
        LoginMode::Verify => {
            let Some(flow) = flow_token.as_deref() else {
                return render(
                    &state,
                    &headers,
                    locale,
                    LoginMode::Register,
                    Some(LoginErrorKind::RegistrationExpired),
                    None,
                    None,
                    None,
                    StatusCode::BAD_REQUEST,
                    None,
                );
            };
            submit_verify(
                &state,
                &forms,
                &auth,
                &handle,
                submitted,
                flow,
                &headers,
                &client_key,
                locale,
                now,
            )
            .await
        }
        LoginMode::ResetEmail => {
            submit_reset_start(
                &state,
                &forms,
                &auth,
                &handle,
                submitted,
                &headers,
                &client_key,
                locale,
                now,
            )
            .await
        }
        LoginMode::ResetCode => {
            let Some(flow) = flow_token.as_deref() else {
                return render(
                    &state,
                    &headers,
                    locale,
                    LoginMode::ResetEmail,
                    Some(LoginErrorKind::ResetExpired),
                    None,
                    None,
                    None,
                    StatusCode::BAD_REQUEST,
                    None,
                );
            };
            submit_reset_code(
                &state,
                &forms,
                &auth,
                &handle,
                submitted,
                flow,
                &headers,
                &client_key,
                locale,
                now,
            )
            .await
        }
        LoginMode::ResetPassword => {
            let Some(flow) = flow_token.as_deref() else {
                return render(
                    &state,
                    &headers,
                    locale,
                    LoginMode::ResetEmail,
                    Some(LoginErrorKind::ResetExpired),
                    None,
                    None,
                    None,
                    StatusCode::BAD_REQUEST,
                    None,
                );
            };
            submit_reset_password(
                &state,
                &forms,
                &auth,
                &handle,
                submitted,
                flow,
                &headers,
                &client_key,
                locale,
                now,
            )
            .await
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn submit_sign_in(
    state: &ShellState,
    forms: &Arc<dyn FormFlowPort>,
    auth: &Arc<dyn flora_shell::AuthUpstream>,
    handle: &FormSubmissionHandle,
    submitted: &std::collections::BTreeMap<String, String>,
    headers: &HeaderMap,
    client_key: &str,
    locale: Locale,
    now: i64,
    mode: LoginMode,
) -> Response {
    let identifier = submitted
        .get("identifier")
        .map(|value| value.trim().to_string())
        .unwrap_or_default();
    let password = submitted.get("password").cloned().unwrap_or_default();
    if identifier.is_empty() || password.is_empty() {
        let _ = forms
            .complete(
                handle,
                StatusCode::UNAUTHORIZED.as_u16(),
                LOGIN_REJECTED_DIGEST,
                now,
            )
            .await;
        return render(
            state,
            headers,
            locale,
            mode,
            Some(LoginErrorKind::InvalidCredentials),
            None,
            None,
            None,
            StatusCode::UNAUTHORIZED,
            None,
        );
    }
    let request = LoginRequest {
        email: identifier.contains('@').then(|| identifier.clone()),
        phone: (!identifier.contains('@')).then_some(identifier),
        password: Some(password.clone()),
        two_factor_code: submitted
            .get("two_factor_code")
            .filter(|value| !value.trim().is_empty())
            .cloned(),
    };
    let challenge_had_code = request.two_factor_code.is_some();
    match auth.login_scoped(&request, client_key).await {
        Ok(LoginOutcome::Success(tokens)) => {
            complete_sign_in(
                state,
                forms,
                handle,
                tokens,
                headers,
                locale,
                now,
                Some(password.as_str()),
            )
            .await
        }
        Ok(LoginOutcome::TwoFactor) => {
            let _ = forms
                .complete(
                    handle,
                    StatusCode::OK.as_u16(),
                    LOGIN_TWO_FACTOR_DIGEST,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::TwoFactor,
                challenge_had_code.then_some(LoginErrorKind::InvalidTwoFactor),
                None,
                None,
                None,
                StatusCode::OK,
                None,
            )
        }
        Ok(LoginOutcome::Rejected) => {
            let _ = forms
                .complete(
                    handle,
                    StatusCode::UNAUTHORIZED.as_u16(),
                    LOGIN_REJECTED_DIGEST,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                mode,
                Some(LoginErrorKind::InvalidCredentials),
                None,
                None,
                None,
                StatusCode::UNAUTHORIZED,
                None,
            )
        }
        Ok(LoginOutcome::Unavailable) | Err(_) => {
            let _ = forms
                .complete(
                    handle,
                    StatusCode::SERVICE_UNAVAILABLE.as_u16(),
                    LOGIN_UNAVAILABLE_DIGEST,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                mode,
                Some(LoginErrorKind::Unavailable),
                None,
                None,
                None,
                StatusCode::SERVICE_UNAVAILABLE,
                None,
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn submit_register(
    state: &ShellState,
    forms: &Arc<dyn FormFlowPort>,
    auth: &Arc<dyn flora_shell::AuthUpstream>,
    handle: &FormSubmissionHandle,
    submitted: &std::collections::BTreeMap<String, String>,
    headers: &HeaderMap,
    client_key: &str,
    locale: Locale,
    now: i64,
) -> Response {
    let email = submitted
        .get("email")
        .map(|value| value.trim().to_string())
        .unwrap_or_default();
    let password = submitted.get("password").cloned().unwrap_or_default();
    let confirm = submitted
        .get("confirm_password")
        .cloned()
        .unwrap_or_default();
    if !valid_account_email(&email) || password.is_empty() {
        let _ = forms
            .complete(
                handle,
                StatusCode::BAD_REQUEST.as_u16(),
                LOGIN_REGISTER_INVALID_DIGEST,
                now,
            )
            .await;
        return render(
            state,
            headers,
            locale,
            LoginMode::Register,
            Some(LoginErrorKind::InvalidInput),
            None,
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        );
    }
    if password != confirm {
        let _ = forms
            .complete(
                handle,
                StatusCode::BAD_REQUEST.as_u16(),
                LOGIN_REGISTER_MISMATCH_DIGEST,
                now,
            )
            .await;
        return render(
            state,
            headers,
            locale,
            LoginMode::Register,
            Some(LoginErrorKind::PasswordMismatch),
            None,
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        );
    }
    match auth.register_scoped(&email, &password, client_key).await {
        Ok(RegisterOutcome::Started {
            verification_token,
            dev_verification_code,
        }) => {
            // The verify form only carries the code: keep the proven password
            // in memory until the email code signs the account in, so the
            // messaging origin can restore the v2 backup without a second prompt.
            state
                .account_passwords
                .remember_pending_registration(&verification_token, &password);
            let digest = format!("{LOGIN_VERIFY_STEP_PREFIX}{verification_token}");
            let _ = forms
                .complete(handle, StatusCode::OK.as_u16(), &digest, now)
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::Verify,
                None,
                Some(&verification_token),
                dev_verification_code.as_deref(),
                None,
                StatusCode::OK,
                None,
            )
        }
        Ok(RegisterOutcome::EmailTaken) => {
            let _ = forms
                .complete(
                    handle,
                    StatusCode::BAD_REQUEST.as_u16(),
                    LOGIN_REGISTER_TAKEN_DIGEST,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::Register,
                Some(LoginErrorKind::EmailTaken),
                None,
                None,
                None,
                StatusCode::BAD_REQUEST,
                None,
            )
        }
        Ok(RegisterOutcome::Rejected) => {
            let _ = forms
                .complete(
                    handle,
                    StatusCode::BAD_REQUEST.as_u16(),
                    LOGIN_REGISTER_INVALID_DIGEST,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::Register,
                Some(LoginErrorKind::InvalidInput),
                None,
                None,
                None,
                StatusCode::BAD_REQUEST,
                None,
            )
        }
        Ok(RegisterOutcome::Unavailable) | Err(_) => {
            let _ = forms
                .complete(
                    handle,
                    StatusCode::SERVICE_UNAVAILABLE.as_u16(),
                    LOGIN_REGISTER_UNAVAILABLE_DIGEST,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::Register,
                Some(LoginErrorKind::Unavailable),
                None,
                None,
                None,
                StatusCode::SERVICE_UNAVAILABLE,
                None,
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn submit_verify(
    state: &ShellState,
    forms: &Arc<dyn FormFlowPort>,
    auth: &Arc<dyn flora_shell::AuthUpstream>,
    handle: &FormSubmissionHandle,
    submitted: &std::collections::BTreeMap<String, String>,
    flow: &str,
    headers: &HeaderMap,
    client_key: &str,
    locale: Locale,
    now: i64,
) -> Response {
    let code = submitted
        .get("code")
        .map(|value| value.trim().to_string())
        .unwrap_or_default();
    if code.is_empty() {
        let digest = format!("{LOGIN_VERIFY_INVALID_PREFIX}{flow}");
        let _ = forms
            .complete(handle, StatusCode::BAD_REQUEST.as_u16(), &digest, now)
            .await;
        return render(
            state,
            headers,
            locale,
            LoginMode::Verify,
            Some(LoginErrorKind::InvalidCode),
            Some(flow),
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        );
    }
    match auth
        .verify_registration_scoped(flow, &code, client_key)
        .await
    {
        Ok(RegisterVerifyOutcome::Verified(tokens)) => {
            let account_password = state.account_passwords.take_pending_registration(flow);
            complete_sign_in(
                state,
                forms,
                handle,
                tokens,
                headers,
                locale,
                now,
                account_password.as_ref().map(|value| value.as_str()),
            )
            .await
        }
        Ok(RegisterVerifyOutcome::InvalidCode) => {
            let digest = format!("{LOGIN_VERIFY_INVALID_PREFIX}{flow}");
            let _ = forms
                .complete(handle, StatusCode::BAD_REQUEST.as_u16(), &digest, now)
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::Verify,
                Some(LoginErrorKind::InvalidCode),
                Some(flow),
                None,
                None,
                StatusCode::BAD_REQUEST,
                None,
            )
        }
        Ok(RegisterVerifyOutcome::Expired) => {
            let _ = auth.cancel_registration_scoped(flow, client_key).await;
            let _ = forms
                .complete(
                    handle,
                    StatusCode::BAD_REQUEST.as_u16(),
                    LOGIN_VERIFY_EXPIRED_DIGEST,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::Register,
                Some(LoginErrorKind::RegistrationExpired),
                None,
                None,
                None,
                StatusCode::BAD_REQUEST,
                None,
            )
        }
        Ok(RegisterVerifyOutcome::EmailTaken) => {
            let _ = forms
                .complete(
                    handle,
                    StatusCode::BAD_REQUEST.as_u16(),
                    LOGIN_VERIFY_TAKEN_DIGEST,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::Register,
                Some(LoginErrorKind::EmailTaken),
                None,
                None,
                None,
                StatusCode::BAD_REQUEST,
                None,
            )
        }
        Ok(RegisterVerifyOutcome::Unavailable) | Err(_) => {
            let digest = format!("{LOGIN_VERIFY_UNAVAILABLE_PREFIX}{flow}");
            let _ = forms
                .complete(
                    handle,
                    StatusCode::SERVICE_UNAVAILABLE.as_u16(),
                    &digest,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::Verify,
                Some(LoginErrorKind::Unavailable),
                Some(flow),
                None,
                None,
                StatusCode::SERVICE_UNAVAILABLE,
                None,
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn submit_reset_start(
    state: &ShellState,
    forms: &Arc<dyn FormFlowPort>,
    auth: &Arc<dyn flora_shell::AuthUpstream>,
    handle: &FormSubmissionHandle,
    submitted: &std::collections::BTreeMap<String, String>,
    headers: &HeaderMap,
    client_key: &str,
    locale: Locale,
    now: i64,
) -> Response {
    let email = submitted
        .get("email")
        .map(|value| value.trim().to_string())
        .unwrap_or_default();
    if !valid_account_email(&email) {
        let _ = forms
            .complete(
                handle,
                StatusCode::BAD_REQUEST.as_u16(),
                LOGIN_RESET_START_INVALID_DIGEST,
                now,
            )
            .await;
        return render(
            state,
            headers,
            locale,
            LoginMode::ResetEmail,
            Some(LoginErrorKind::InvalidEmail),
            None,
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        );
    }
    match auth.password_reset_start_scoped(&email, client_key).await {
        Ok(ResetStartOutcome::Started {
            reset_token,
            dev_verification_code,
        }) => {
            let digest = format!("{LOGIN_RESET_CODE_STEP_PREFIX}{reset_token}");
            let _ = forms
                .complete(handle, StatusCode::OK.as_u16(), &digest, now)
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::ResetCode,
                None,
                Some(&reset_token),
                dev_verification_code.as_deref(),
                None,
                StatusCode::OK,
                None,
            )
        }
        Ok(ResetStartOutcome::Rejected) => {
            let _ = forms
                .complete(
                    handle,
                    StatusCode::BAD_REQUEST.as_u16(),
                    LOGIN_RESET_START_INVALID_DIGEST,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::ResetEmail,
                Some(LoginErrorKind::InvalidEmail),
                None,
                None,
                None,
                StatusCode::BAD_REQUEST,
                None,
            )
        }
        Ok(ResetStartOutcome::RateLimited) => {
            let _ = forms
                .complete(
                    handle,
                    StatusCode::TOO_MANY_REQUESTS.as_u16(),
                    LOGIN_RESET_START_RATE_DIGEST,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::ResetEmail,
                Some(LoginErrorKind::RateLimited),
                None,
                None,
                None,
                StatusCode::TOO_MANY_REQUESTS,
                Some(60),
            )
        }
        Ok(ResetStartOutcome::Unavailable) | Err(_) => {
            let _ = forms
                .complete(
                    handle,
                    StatusCode::SERVICE_UNAVAILABLE.as_u16(),
                    LOGIN_RESET_START_UNAVAILABLE_DIGEST,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::ResetEmail,
                Some(LoginErrorKind::Unavailable),
                None,
                None,
                None,
                StatusCode::SERVICE_UNAVAILABLE,
                None,
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn submit_reset_code(
    state: &ShellState,
    forms: &Arc<dyn FormFlowPort>,
    auth: &Arc<dyn flora_shell::AuthUpstream>,
    handle: &FormSubmissionHandle,
    submitted: &std::collections::BTreeMap<String, String>,
    flow: &str,
    headers: &HeaderMap,
    client_key: &str,
    locale: Locale,
    now: i64,
) -> Response {
    let code = submitted
        .get("code")
        .map(|value| value.trim().to_string())
        .unwrap_or_default();
    if code.is_empty() {
        let digest = format!("{LOGIN_RESET_CODE_INVALID_PREFIX}{flow}");
        let _ = forms
            .complete(handle, StatusCode::BAD_REQUEST.as_u16(), &digest, now)
            .await;
        return render(
            state,
            headers,
            locale,
            LoginMode::ResetCode,
            Some(LoginErrorKind::InvalidCode),
            Some(flow),
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        );
    }
    match auth
        .password_reset_verify_scoped(flow, &code, client_key)
        .await
    {
        Ok(ResetVerifyOutcome::Verified { completion_token }) => {
            let digest = format!("{LOGIN_RESET_PASSWORD_STEP_PREFIX}{completion_token}");
            let _ = forms
                .complete(handle, StatusCode::OK.as_u16(), &digest, now)
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::ResetPassword,
                None,
                Some(&completion_token),
                None,
                None,
                StatusCode::OK,
                None,
            )
        }
        Ok(ResetVerifyOutcome::InvalidCode) => {
            let digest = format!("{LOGIN_RESET_CODE_INVALID_PREFIX}{flow}");
            let _ = forms
                .complete(handle, StatusCode::BAD_REQUEST.as_u16(), &digest, now)
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::ResetCode,
                Some(LoginErrorKind::InvalidCode),
                Some(flow),
                None,
                None,
                StatusCode::BAD_REQUEST,
                None,
            )
        }
        Ok(ResetVerifyOutcome::Expired) => {
            let _ = forms
                .complete(
                    handle,
                    StatusCode::BAD_REQUEST.as_u16(),
                    LOGIN_RESET_CODE_EXPIRED_DIGEST,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::ResetEmail,
                Some(LoginErrorKind::ResetExpired),
                None,
                None,
                None,
                StatusCode::BAD_REQUEST,
                None,
            )
        }
        Ok(ResetVerifyOutcome::Unavailable) | Err(_) => {
            let digest = format!("{LOGIN_RESET_CODE_UNAVAILABLE_PREFIX}{flow}");
            let _ = forms
                .complete(
                    handle,
                    StatusCode::SERVICE_UNAVAILABLE.as_u16(),
                    &digest,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::ResetCode,
                Some(LoginErrorKind::Unavailable),
                Some(flow),
                None,
                None,
                StatusCode::SERVICE_UNAVAILABLE,
                None,
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn submit_reset_password(
    state: &ShellState,
    forms: &Arc<dyn FormFlowPort>,
    auth: &Arc<dyn flora_shell::AuthUpstream>,
    handle: &FormSubmissionHandle,
    submitted: &std::collections::BTreeMap<String, String>,
    flow: &str,
    headers: &HeaderMap,
    client_key: &str,
    locale: Locale,
    now: i64,
) -> Response {
    let password = submitted.get("password").cloned().unwrap_or_default();
    let confirm = submitted
        .get("confirm_password")
        .cloned()
        .unwrap_or_default();
    if password.is_empty() {
        let digest = format!("{LOGIN_RESET_PASSWORD_INVALID_PREFIX}{flow}");
        let _ = forms
            .complete(handle, StatusCode::BAD_REQUEST.as_u16(), &digest, now)
            .await;
        return render(
            state,
            headers,
            locale,
            LoginMode::ResetPassword,
            Some(LoginErrorKind::PasswordInvalid),
            Some(flow),
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        );
    }
    if password != confirm {
        let digest = format!("{LOGIN_RESET_PASSWORD_MISMATCH_PREFIX}{flow}");
        let _ = forms
            .complete(handle, StatusCode::BAD_REQUEST.as_u16(), &digest, now)
            .await;
        return render(
            state,
            headers,
            locale,
            LoginMode::ResetPassword,
            Some(LoginErrorKind::PasswordMismatch),
            Some(flow),
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        );
    }
    match auth
        .password_reset_complete_scoped(flow, &password, client_key)
        .await
    {
        Ok(ResetCompleteOutcome::Done) => {
            let _ = forms
                .complete(
                    handle,
                    StatusCode::SEE_OTHER.as_u16(),
                    LOGIN_RESET_DONE_DIGEST,
                    now,
                )
                .await;
            redirect(LOGIN_RESET_SUCCESS_LOCATION, StatusCode::SEE_OTHER)
        }
        Ok(ResetCompleteOutcome::Rejected) => {
            let digest = format!("{LOGIN_RESET_PASSWORD_INVALID_PREFIX}{flow}");
            let _ = forms
                .complete(handle, StatusCode::BAD_REQUEST.as_u16(), &digest, now)
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::ResetPassword,
                Some(LoginErrorKind::PasswordInvalid),
                Some(flow),
                None,
                None,
                StatusCode::BAD_REQUEST,
                None,
            )
        }
        Ok(ResetCompleteOutcome::Expired) => {
            let _ = forms
                .complete(
                    handle,
                    StatusCode::BAD_REQUEST.as_u16(),
                    LOGIN_RESET_PASSWORD_EXPIRED_DIGEST,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::ResetEmail,
                Some(LoginErrorKind::ResetExpired),
                None,
                None,
                None,
                StatusCode::BAD_REQUEST,
                None,
            )
        }
        Ok(ResetCompleteOutcome::Unavailable) | Err(_) => {
            let digest = format!("{LOGIN_RESET_PASSWORD_UNAVAILABLE_PREFIX}{flow}");
            let _ = forms
                .complete(
                    handle,
                    StatusCode::SERVICE_UNAVAILABLE.as_u16(),
                    &digest,
                    now,
                )
                .await;
            render(
                state,
                headers,
                locale,
                LoginMode::ResetPassword,
                Some(LoginErrorKind::Unavailable),
                Some(flow),
                None,
                None,
                StatusCode::SERVICE_UNAVAILABLE,
                None,
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn complete_sign_in(
    state: &ShellState,
    forms: &Arc<dyn FormFlowPort>,
    handle: &FormSubmissionHandle,
    tokens: LoginResponse,
    headers: &HeaderMap,
    locale: Locale,
    now: i64,
    account_password: Option<&str>,
) -> Response {
    let (location, digest) = if tokens.requires_profile_completion {
        (PROFILE_COMPLETION_LOCATION, LOGIN_OK_PROFILE_DIGEST)
    } else {
        (LOGIN_SUCCESS_LOCATION, LOGIN_OK_FEED_DIGEST)
    };
    if forms
        .complete(handle, StatusCode::SEE_OTHER.as_u16(), digest, now)
        .await
        .is_err()
    {
        return render(
            state,
            headers,
            locale,
            LoginMode::Login,
            Some(LoginErrorKind::Unavailable),
            None,
            None,
            None,
            StatusCode::SERVICE_UNAVAILABLE,
            None,
        );
    }
    let Some(session_id) = state.sessions.create_session(SessionTokens {
        access_token: tokens.access_token,
        refresh_token: tokens.refresh_token,
        expires_at: flora_shell::parse_expires_at(&tokens.expires_at).unwrap_or(0),
    }) else {
        return render(
            state,
            headers,
            locale,
            LoginMode::Login,
            Some(LoginErrorKind::Unavailable),
            None,
            None,
            None,
            StatusCode::SERVICE_UNAVAILABLE,
            None,
        );
    };
    // Hand the proven sign-in password to the messaging origin for one short
    // TTL so a fresh browser restores the account key backup without asking
    // again; it stays in process memory only (`account_password.rs`).
    if let Some(password) = account_password {
        state.account_passwords.remember(&session_id, password);
    }
    let csrf = new_csrf_token();
    let Ok(session_cookie) = refresh_cookie(
        &state.policy,
        &session_id,
        u64::try_from(SESSION_TTL_SECONDS).unwrap_or(2_592_000),
    ) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Ok(csrf_value) = csrf_cookie(&state.policy, &csrf) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let mut response = redirect(location, StatusCode::SEE_OTHER);
    let headers_mut = response.headers_mut();
    headers_mut.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Ok(value) = HeaderValue::from_str(&session_cookie) {
        headers_mut.append(header::SET_COOKIE, value);
    }
    if let Ok(value) = HeaderValue::from_str(&csrf_value) {
        headers_mut.append(header::SET_COOKIE, value);
    }
    response
}

fn verified_form(
    state: &ShellState,
    raw_token: &str,
    now: i64,
    flow_token: Option<&str>,
) -> Option<(LoginMode, FormSchema, flora_shell::VerifiedFormToken)> {
    for mode in [
        LoginMode::Login,
        LoginMode::TwoFactor,
        LoginMode::Register,
        LoginMode::Verify,
        LoginMode::ResetEmail,
        LoginMode::ResetCode,
        LoginMode::ResetPassword,
    ] {
        if mode.has_flow_token() && flow_token.is_none() {
            continue;
        }
        let schema = schema_for_mode(mode, flow_token);
        let binding = binding(state, &schema, flow_token);
        if let Ok(token) = verify_form_token(&state.keys, raw_token, now, &binding) {
            return Some((mode, schema, token));
        }
    }
    None
}

fn schema_for_mode(mode: LoginMode, flow_token: Option<&str>) -> FormSchema {
    let fields = match mode {
        LoginMode::Login => vec![
            FormFieldSpec::new("identifier", FormFieldKind::Text, true),
            FormFieldSpec::new("password", FormFieldKind::Text, true),
        ],
        LoginMode::TwoFactor => vec![
            FormFieldSpec::new("identifier", FormFieldKind::Text, true),
            FormFieldSpec::new("password", FormFieldKind::Text, true),
            FormFieldSpec::new("two_factor_code", FormFieldKind::Text, true),
        ],
        LoginMode::Register => vec![
            FormFieldSpec::new("email", FormFieldKind::Text, true),
            FormFieldSpec::new("password", FormFieldKind::Text, true),
            FormFieldSpec::new("confirm_password", FormFieldKind::Text, true),
        ],
        LoginMode::Verify => vec![
            FormFieldSpec::hidden(LOGIN_FLOW_FIELD, flow_token.unwrap_or_default()),
            FormFieldSpec::new("code", FormFieldKind::Text, true),
        ],
        LoginMode::ResetEmail => vec![FormFieldSpec::new("email", FormFieldKind::Text, true)],
        LoginMode::ResetCode => vec![
            FormFieldSpec::hidden(LOGIN_FLOW_FIELD, flow_token.unwrap_or_default()),
            FormFieldSpec::new("code", FormFieldKind::Text, true),
        ],
        LoginMode::ResetPassword => vec![
            FormFieldSpec::hidden(LOGIN_FLOW_FIELD, flow_token.unwrap_or_default()),
            FormFieldSpec::new("password", FormFieldKind::Text, true),
            FormFieldSpec::new("confirm_password", FormFieldKind::Text, true),
        ],
    };
    FormSchema::new(
        form_id_for_mode(mode),
        LOGIN_ROUTE_SCOPE,
        LOGIN_ACTION,
        fields,
    )
}

fn form_id_for_mode(mode: LoginMode) -> &'static str {
    match mode {
        LoginMode::Login => LOGIN_FORM_ID,
        LoginMode::TwoFactor => LOGIN_TWO_FACTOR_FORM_ID,
        LoginMode::Register => LOGIN_REGISTER_FORM_ID,
        LoginMode::Verify => LOGIN_VERIFY_FORM_ID,
        LoginMode::ResetEmail => LOGIN_RESET_START_FORM_ID,
        LoginMode::ResetCode => LOGIN_RESET_CODE_FORM_ID,
        LoginMode::ResetPassword => LOGIN_RESET_PASSWORD_FORM_ID,
    }
}

fn binding(state: &ShellState, schema: &FormSchema, flow_token: Option<&str>) -> FormTokenBinding {
    FormTokenBinding {
        form_id: schema.form_id.clone(),
        route_scope: LOGIN_ROUTE_SCOPE.to_string(),
        origin: state.policy.public_origin.clone(),
        session_id: None,
        account_id: flow_token.map(str::to_string),
    }
}

fn form_rejection_response(
    state: &ShellState,
    headers: &HeaderMap,
    locale: Locale,
    mode: LoginMode,
    flow_token: Option<&str>,
    rejection: &FormRejection,
) -> Response {
    render(
        state,
        headers,
        locale,
        mode,
        Some(LoginErrorKind::FormExpired),
        flow_token,
        None,
        None,
        rejection.status(),
        None,
    )
}

fn cached_response(
    state: &ShellState,
    headers: &HeaderMap,
    locale: Locale,
    status: u16,
    digest: &str,
) -> Response {
    let status_code = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    if let Some(flow) = digest.strip_prefix(LOGIN_VERIFY_STEP_PREFIX) {
        return render(
            state,
            headers,
            locale,
            LoginMode::Verify,
            None,
            Some(flow),
            None,
            None,
            StatusCode::OK,
            None,
        );
    }
    if let Some(flow) = digest.strip_prefix(LOGIN_RESET_CODE_STEP_PREFIX) {
        return render(
            state,
            headers,
            locale,
            LoginMode::ResetCode,
            None,
            Some(flow),
            None,
            None,
            StatusCode::OK,
            None,
        );
    }
    if let Some(flow) = digest.strip_prefix(LOGIN_RESET_PASSWORD_STEP_PREFIX) {
        return render(
            state,
            headers,
            locale,
            LoginMode::ResetPassword,
            None,
            Some(flow),
            None,
            None,
            StatusCode::OK,
            None,
        );
    }
    if let Some(flow) = digest.strip_prefix(LOGIN_VERIFY_INVALID_PREFIX) {
        return render(
            state,
            headers,
            locale,
            LoginMode::Verify,
            Some(LoginErrorKind::InvalidCode),
            Some(flow),
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        );
    }
    if let Some(flow) = digest.strip_prefix(LOGIN_VERIFY_UNAVAILABLE_PREFIX) {
        return render(
            state,
            headers,
            locale,
            LoginMode::Verify,
            Some(LoginErrorKind::Unavailable),
            Some(flow),
            None,
            None,
            StatusCode::SERVICE_UNAVAILABLE,
            None,
        );
    }
    if let Some(flow) = digest.strip_prefix(LOGIN_RESET_CODE_INVALID_PREFIX) {
        return render(
            state,
            headers,
            locale,
            LoginMode::ResetCode,
            Some(LoginErrorKind::InvalidCode),
            Some(flow),
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        );
    }
    if let Some(flow) = digest.strip_prefix(LOGIN_RESET_CODE_UNAVAILABLE_PREFIX) {
        return render(
            state,
            headers,
            locale,
            LoginMode::ResetCode,
            Some(LoginErrorKind::Unavailable),
            Some(flow),
            None,
            None,
            StatusCode::SERVICE_UNAVAILABLE,
            None,
        );
    }
    if let Some(flow) = digest.strip_prefix(LOGIN_RESET_PASSWORD_INVALID_PREFIX) {
        return render(
            state,
            headers,
            locale,
            LoginMode::ResetPassword,
            Some(LoginErrorKind::PasswordInvalid),
            Some(flow),
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        );
    }
    if let Some(flow) = digest.strip_prefix(LOGIN_RESET_PASSWORD_MISMATCH_PREFIX) {
        return render(
            state,
            headers,
            locale,
            LoginMode::ResetPassword,
            Some(LoginErrorKind::PasswordMismatch),
            Some(flow),
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        );
    }
    if let Some(flow) = digest.strip_prefix(LOGIN_RESET_PASSWORD_UNAVAILABLE_PREFIX) {
        return render(
            state,
            headers,
            locale,
            LoginMode::ResetPassword,
            Some(LoginErrorKind::Unavailable),
            Some(flow),
            None,
            None,
            StatusCode::SERVICE_UNAVAILABLE,
            None,
        );
    }
    match (status_code, digest) {
        (StatusCode::SEE_OTHER, LOGIN_OK_PROFILE_DIGEST) => {
            redirect(PROFILE_COMPLETION_LOCATION, StatusCode::SEE_OTHER)
        }
        (StatusCode::SEE_OTHER, LOGIN_OK_FEED_DIGEST) => {
            redirect(LOGIN_SUCCESS_LOCATION, StatusCode::SEE_OTHER)
        }
        (StatusCode::SEE_OTHER, LOGIN_RESET_DONE_DIGEST) => {
            redirect(LOGIN_RESET_SUCCESS_LOCATION, StatusCode::SEE_OTHER)
        }
        (StatusCode::OK, LOGIN_TWO_FACTOR_DIGEST) => render(
            state,
            headers,
            locale,
            LoginMode::TwoFactor,
            None,
            None,
            None,
            None,
            StatusCode::OK,
            None,
        ),
        (_, LOGIN_REJECTED_DIGEST) => render(
            state,
            headers,
            locale,
            LoginMode::Login,
            Some(LoginErrorKind::InvalidCredentials),
            None,
            None,
            None,
            StatusCode::UNAUTHORIZED,
            None,
        ),
        (_, LOGIN_REGISTER_INVALID_DIGEST) => render(
            state,
            headers,
            locale,
            LoginMode::Register,
            Some(LoginErrorKind::InvalidInput),
            None,
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        ),
        (_, LOGIN_REGISTER_MISMATCH_DIGEST) => render(
            state,
            headers,
            locale,
            LoginMode::Register,
            Some(LoginErrorKind::PasswordMismatch),
            None,
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        ),
        (_, LOGIN_REGISTER_TAKEN_DIGEST) => render(
            state,
            headers,
            locale,
            LoginMode::Register,
            Some(LoginErrorKind::EmailTaken),
            None,
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        ),
        (_, LOGIN_REGISTER_UNAVAILABLE_DIGEST) => render(
            state,
            headers,
            locale,
            LoginMode::Register,
            Some(LoginErrorKind::Unavailable),
            None,
            None,
            None,
            StatusCode::SERVICE_UNAVAILABLE,
            None,
        ),
        (_, LOGIN_VERIFY_EXPIRED_DIGEST) | (_, LOGIN_VERIFY_TAKEN_DIGEST) => render(
            state,
            headers,
            locale,
            LoginMode::Register,
            Some(if digest == LOGIN_VERIFY_TAKEN_DIGEST {
                LoginErrorKind::EmailTaken
            } else {
                LoginErrorKind::RegistrationExpired
            }),
            None,
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        ),
        (_, LOGIN_RESET_START_INVALID_DIGEST) => render(
            state,
            headers,
            locale,
            LoginMode::ResetEmail,
            Some(LoginErrorKind::InvalidEmail),
            None,
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        ),
        (_, LOGIN_RESET_START_RATE_DIGEST) => render(
            state,
            headers,
            locale,
            LoginMode::ResetEmail,
            Some(LoginErrorKind::RateLimited),
            None,
            None,
            None,
            StatusCode::TOO_MANY_REQUESTS,
            Some(60),
        ),
        (_, LOGIN_RESET_START_UNAVAILABLE_DIGEST) => render(
            state,
            headers,
            locale,
            LoginMode::ResetEmail,
            Some(LoginErrorKind::Unavailable),
            None,
            None,
            None,
            StatusCode::SERVICE_UNAVAILABLE,
            None,
        ),
        (_, LOGIN_RESET_CODE_EXPIRED_DIGEST) | (_, LOGIN_RESET_PASSWORD_EXPIRED_DIGEST) => render(
            state,
            headers,
            locale,
            LoginMode::ResetEmail,
            Some(LoginErrorKind::ResetExpired),
            None,
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        ),
        (_, LOGIN_UNAVAILABLE_DIGEST) => render(
            state,
            headers,
            locale,
            LoginMode::Login,
            Some(LoginErrorKind::Unavailable),
            None,
            None,
            None,
            status_code,
            None,
        ),
        _ => render(
            state,
            headers,
            locale,
            LoginMode::Login,
            Some(LoginErrorKind::Unavailable),
            None,
            None,
            None,
            status_code,
            None,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn render(
    state: &ShellState,
    request_headers: &HeaderMap,
    locale: Locale,
    mode: LoginMode,
    error: Option<LoginErrorKind>,
    flow_token: Option<&str>,
    dev_code: Option<&str>,
    notice: Option<LoginNotice>,
    status: StatusCode,
    retry_after_seconds: Option<u32>,
) -> Response {
    let now = flora_shell::service_jwt::unix_now();
    let cookie_header = request_headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok());
    let existing_csrf = read_cookie(cookie_header, &state.policy.csrf_cookie)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let (csrf_token, set_csrf) =
        existing_csrf.map_or_else(|| (new_csrf_token(), true), |token| (token, false));

    let form_schema = schema_for_mode(mode, flow_token);
    let (form_token, _) = match issue_form_token(
        &state.keys,
        &FormTokenRequest {
            binding: binding(state, &form_schema, flow_token),
            ttl_seconds: state.policy.form_token_ttl_seconds,
        },
        now,
    ) {
        Ok(issued) => issued,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };

    let mut data = PageData::new(
        Route::Login,
        locale,
        state.policy.public_origin.clone(),
        Theme::Dark,
    );
    data.login = Some(LoginRender {
        action: LOGIN_ACTION.to_string(),
        form_id: form_schema.form_id.clone(),
        form_token,
        csrf_token: csrf_token.clone(),
        error,
        two_factor: mode == LoginMode::TwoFactor,
        mode,
        flow_token: flow_token.map(str::to_string),
        dev_code: dev_code.map(str::to_string),
        notice,
    });
    let Ok(content) = resolve(&data) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    // `/login` is SSR-only: the single-use token is render state, so the page
    // carries no hydration payload and the client router falls back to a native
    // navigation instead of adopting a root it cannot hydrate.
    let hydration = HydrationAttributes::ssr_only();
    let Ok(page) = view::page(&content) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let body = view::body(&content, &hydration);
    let Ok(mut response) =
        flora_shell::render::render_response_with_body(&page, &body, &state.policy, status)
    else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    *response.status_mut() = status;
    let headers_mut = response.headers_mut();
    headers_mut.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers_mut.insert(
        header::VARY,
        HeaderValue::from_static(flora_shell::render::COOKIE_VARY),
    );
    if let Some(retry_after) = retry_after_seconds
        && let Ok(value) = HeaderValue::from_str(&retry_after.to_string())
    {
        headers_mut.insert(header::RETRY_AFTER, value);
    }
    if set_csrf
        && let Ok(cookie) = csrf_cookie(&state.policy, &csrf_token)
        && let Ok(value) = HeaderValue::from_str(&cookie)
    {
        headers_mut.append(header::SET_COOKIE, value);
    }
    response
}

fn redirect_to_feed(status: StatusCode) -> Response {
    redirect(LOGIN_SUCCESS_LOCATION, status)
}

fn redirect(location: &'static str, status: StatusCode) -> Response {
    let mut response = status.into_response();
    response
        .headers_mut()
        .insert(header::LOCATION, HeaderValue::from_static(location));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn signed_in(state: &ShellState, headers: &HeaderMap) -> bool {
    session_id(state, headers).is_some_and(|id| flora_shell::session_is_live(state, &id))
}

fn session_id(state: &ShellState, headers: &HeaderMap) -> Option<String> {
    let cookie_header = headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())?;
    read_cookie(Some(cookie_header), &state.policy.session_cookie).map(str::to_string)
}

fn locale(headers: &HeaderMap) -> Locale {
    Locale::negotiate(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    )
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};
    use std::sync::{Arc, Mutex};

    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::{HeaderMap, Request, header};
    use axum::routing::get;
    use axum::{Extension, Router};
    use ed25519_dalek::SigningKey;
    use flora_client_api_contracts::{LoginRequest, LoginResponse};
    use flora_shell::{
        AuthUpstream, AuthUpstreamError, FormRateLimitConfig, MemorySessions, ReqwestEpochUpstream,
        ShellPolicy, UpstreamKeyRing,
    };
    use tower::ServiceExt;

    use super::*;

    struct StubAuth {
        outcome: LoginOutcome,
    }

    impl AuthUpstream for StubAuth {
        fn login<'a>(
            &'a self,
            _request: &'a LoginRequest,
        ) -> flora_shell::FormFuture<'a, Result<LoginOutcome, AuthUpstreamError>> {
            let outcome = self.outcome.clone();
            Box::pin(async move { Ok(outcome) })
        }

        fn refresh<'a>(
            &'a self,
            _request: &'a flora_client_api_contracts::RefreshRequest,
        ) -> flora_shell::FormFuture<'a, Result<flora_shell::RefreshOutcome, AuthUpstreamError>>
        {
            Box::pin(async { Ok(flora_shell::RefreshOutcome::Rejected) })
        }

        fn logout<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> flora_shell::FormFuture<'a, Result<(), AuthUpstreamError>> {
            Box::pin(async { Ok(()) })
        }
    }

    struct StubFlowAuth {
        login: LoginOutcome,
        register: RegisterOutcome,
        verify: RegisterVerifyOutcome,
        reset_start: ResetStartOutcome,
        reset_verify: ResetVerifyOutcome,
        reset_complete: ResetCompleteOutcome,
        cancel_calls: Mutex<Vec<String>>,
        completed_passwords: Mutex<Vec<String>>,
    }

    impl StubFlowAuth {
        fn new() -> Self {
            Self {
                login: LoginOutcome::Rejected,
                register: RegisterOutcome::Unavailable,
                verify: RegisterVerifyOutcome::Unavailable,
                reset_start: ResetStartOutcome::Unavailable,
                reset_verify: ResetVerifyOutcome::Unavailable,
                reset_complete: ResetCompleteOutcome::Unavailable,
                cancel_calls: Mutex::new(Vec::new()),
                completed_passwords: Mutex::new(Vec::new()),
            }
        }
    }

    impl AuthUpstream for StubFlowAuth {
        fn login<'a>(
            &'a self,
            _request: &'a LoginRequest,
        ) -> flora_shell::FormFuture<'a, Result<LoginOutcome, AuthUpstreamError>> {
            let outcome = self.login.clone();
            Box::pin(async move { Ok(outcome) })
        }

        fn refresh<'a>(
            &'a self,
            _request: &'a flora_client_api_contracts::RefreshRequest,
        ) -> flora_shell::FormFuture<'a, Result<flora_shell::RefreshOutcome, AuthUpstreamError>>
        {
            Box::pin(async { Ok(flora_shell::RefreshOutcome::Rejected) })
        }

        fn logout<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> flora_shell::FormFuture<'a, Result<(), AuthUpstreamError>> {
            Box::pin(async { Ok(()) })
        }

        fn register<'a>(
            &'a self,
            _email: &'a str,
            _password: &'a str,
        ) -> flora_shell::FormFuture<'a, Result<RegisterOutcome, AuthUpstreamError>> {
            let outcome = self.register.clone();
            Box::pin(async move { Ok(outcome) })
        }

        fn verify_registration<'a>(
            &'a self,
            _verification_token: &'a str,
            _code: &'a str,
        ) -> flora_shell::FormFuture<'a, Result<RegisterVerifyOutcome, AuthUpstreamError>> {
            let outcome = self.verify.clone();
            Box::pin(async move { Ok(outcome) })
        }

        fn cancel_registration<'a>(
            &'a self,
            verification_token: &'a str,
        ) -> flora_shell::FormFuture<'a, Result<(), AuthUpstreamError>> {
            self.cancel_calls
                .lock()
                .expect("cancel lock")
                .push(verification_token.to_string());
            Box::pin(async { Ok(()) })
        }

        fn password_reset_start<'a>(
            &'a self,
            _email: &'a str,
        ) -> flora_shell::FormFuture<'a, Result<ResetStartOutcome, AuthUpstreamError>> {
            let outcome = self.reset_start.clone();
            Box::pin(async move { Ok(outcome) })
        }

        fn password_reset_verify<'a>(
            &'a self,
            _reset_token: &'a str,
            _code: &'a str,
        ) -> flora_shell::FormFuture<'a, Result<ResetVerifyOutcome, AuthUpstreamError>> {
            let outcome = self.reset_verify.clone();
            Box::pin(async move { Ok(outcome) })
        }

        fn password_reset_complete<'a>(
            &'a self,
            _completion_token: &'a str,
            new_password: &'a str,
        ) -> flora_shell::FormFuture<'a, Result<ResetCompleteOutcome, AuthUpstreamError>> {
            self.completed_passwords
                .lock()
                .expect("password lock")
                .push(new_password.to_string());
            let outcome = self.reset_complete;
            Box::pin(async move { Ok(outcome) })
        }
    }

    fn state_with_auth(auth: Arc<dyn AuthUpstream>) -> (ShellState, Arc<MemorySessions>) {
        let policy = policy();
        let sessions = Arc::new(MemorySessions::new());
        let keys = Arc::new(
            UpstreamKeyRing::new("form-kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
        );
        let upstream = Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base"));
        let forms = flora_shell::memory_form_runtime(policy.form_rate_limit).expect("forms");
        let state = ShellState::new(policy, sessions.clone(), upstream, keys)
            .with_auth(auth)
            .with_forms(forms);
        (state, sessions)
    }

    async fn get_uri(app: &Router, uri: &str) -> (String, String) {
        let request = Request::builder()
            .method("GET")
            .uri(uri)
            .header(header::ACCEPT_LANGUAGE, "en")
            .body(Body::empty())
            .expect("request");
        let response = app.clone().oneshot(request).await.expect("get");
        assert_eq!(response.status(), StatusCode::OK, "GET {uri}");
        let csrf = cookie_value(response.headers(), "__Host-flora_csrf")
            .expect("csrf cookie")
            .to_string();
        (body_string(response).await, csrf)
    }

    fn location(response: &Response) -> Option<&str> {
        response
            .headers()
            .get(header::LOCATION)
            .and_then(|value| value.to_str().ok())
    }

    fn policy() -> ShellPolicy {
        let mut policy = ShellPolicy::social();
        policy.form_min_fill_seconds = 0;
        policy
    }

    fn sign_in_response() -> LoginResponse {
        LoginResponse {
            access_token: "access-token".to_string(),
            refresh_token: "refresh-token".to_string(),
            expires_at: "2026-11-23T10:00:00Z".to_string(),
            token_type: "Bearer".to_string(),
            requires_profile_completion: false,
        }
    }

    fn tokens() -> LoginOutcome {
        LoginOutcome::Success(sign_in_response())
    }

    fn tokens_requiring_profile_completion() -> LoginOutcome {
        let LoginOutcome::Success(mut response) = tokens() else {
            unreachable!("tokens");
        };
        response.requires_profile_completion = true;
        LoginOutcome::Success(response)
    }

    fn state(outcome: LoginOutcome) -> (ShellState, Arc<MemorySessions>) {
        let policy = policy();
        let sessions = Arc::new(MemorySessions::new());
        let keys = Arc::new(
            UpstreamKeyRing::new("form-kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
        );
        let upstream = Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base"));
        let forms = flora_shell::memory_form_runtime(policy.form_rate_limit).expect("forms");
        let state = ShellState::new(policy, sessions.clone(), upstream, keys)
            .with_auth(Arc::new(StubAuth { outcome }))
            .with_forms(forms);
        (state, sessions)
    }

    fn app(state: ShellState) -> Router {
        Router::new()
            .route("/login", get(show).post(submit))
            .with_state(state)
            .layer(Extension(ConnectInfo(SocketAddr::from((
                Ipv4Addr::new(127, 0, 0, 1),
                1234,
            )))))
    }

    fn request(method: &str, body: String, cookie: Option<&str>) -> Request<Body> {
        let mut builder = Request::builder()
            .method(method)
            .uri("/login")
            .header(header::ACCEPT_LANGUAGE, "en");
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        if method == "POST" {
            builder = builder
                .header(header::ORIGIN, "https://social.flora-s.net")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        }
        builder.body(Body::from(body)).expect("request")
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

    fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
        let mut found = None;
        for value in headers.get_all(header::SET_COOKIE) {
            let value = value.to_str().ok()?;
            let pair = value.split(';').next()?;
            let (key, rest) = pair.split_once('=')?;
            if key == name {
                found = Some(rest);
            }
        }
        found
    }

    fn form_body(body: &str, extra: &[(&str, &str)]) -> String {
        let mut pairs = vec![
            ("__flora_form_id", hidden(body, "__flora_form_id")),
            ("__flora_form_token", hidden(body, "__flora_form_token")),
            ("__flora_csrf", hidden(body, "__flora_csrf")),
            ("__flora_website", String::new()),
        ];
        if body.contains("name=\"flow_token\"") {
            pairs.push(("flow_token", hidden(body, "flow_token")));
        }
        for (name, value) in extra {
            pairs.push((name, (*value).to_string()));
        }
        pairs
            .into_iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("&")
    }

    async fn get_login(app: &Router) -> (String, String) {
        let response = app
            .clone()
            .oneshot(request("GET", String::new(), None))
            .await
            .expect("get");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        let query = response
            .headers()
            .get(header::VARY)
            .and_then(|v| v.to_str().ok())
            .expect("vary");
        assert!(query.contains("Cookie"), "{query}");
        let csrf = cookie_value(response.headers(), "__Host-flora_csrf")
            .expect("csrf cookie")
            .to_string();
        let body = body_string(response).await;
        (body, csrf)
    }

    async fn body_string(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        String::from_utf8(bytes.to_vec()).expect("utf8")
    }

    #[tokio::test]
    async fn the_get_form_carries_security_fields_and_no_script() {
        let (state, _) = state(tokens());
        let (body, _) = get_login(&app(state)).await;
        assert!(body.contains("<form"));
        assert!(body.contains("action=\"/login\""));
        assert!(body.contains("method=\"post\""));
        assert!(body.contains("name=\"identifier\""));
        assert!(body.contains("name=\"password\""));
        assert!(!body.contains("name=\"two_factor_code\""));
        assert!(body.contains("name=\"__flora_website\""));
        assert!(!body.contains("<script"));
        assert!(!body.contains("<img"));
    }

    #[tokio::test]
    async fn a_successful_post_issues_shell_cookies_and_redirects() {
        let (state, sessions) = state(tokens());
        let account_passwords = state.account_passwords.clone();
        let app = app(state);
        let (body, csrf) = get_login(&app).await;
        let form = form_body(
            &body,
            &[("identifier", "alice@example.com"), ("password", "secret")],
        );
        let response = app
            .clone()
            .oneshot(request(
                "POST",
                form,
                Some(&format!("__Host-flora_csrf={csrf}")),
            ))
            .await
            .expect("post");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            response
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok()),
            Some(LOGIN_SUCCESS_LOCATION)
        );
        let session = cookie_value(response.headers(), "__Host-flora_refresh")
            .expect("session cookie")
            .to_string();
        assert!(cookie_value(response.headers(), "__Host-flora_csrf").is_some());
        let tokens = sessions.tokens(&session).expect("server-side session");
        assert_eq!(tokens.access_token, "access-token");
        assert_eq!(tokens.refresh_token, "refresh-token");
        assert_eq!(tokens.expires_at, 1_795_428_000, "expiresAt parsed");
        assert_eq!(
            account_passwords.peek(&session).as_deref(),
            Some("secret"),
            "the proven sign-in password is handed off for the key restore"
        );
        assert!(
            !body.contains("data-flora-payload"),
            "an SSR-only form must not invite the client router to hydrate it"
        );

        // Replaying the same token within the window is a cached 303, not a second session.
        let replay = app
            .oneshot(request(
                "POST",
                form_body(
                    &body,
                    &[("identifier", "alice@example.com"), ("password", "secret")],
                ),
                Some(&format!("__Host-flora_csrf={csrf}")),
            ))
            .await
            .expect("replay");
        assert_eq!(replay.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            replay
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok()),
            Some(LOGIN_SUCCESS_LOCATION),
            "a cached success replays the same landing page"
        );
        assert!(cookie_value(replay.headers(), "__Host-flora_refresh").is_none());
    }

    #[tokio::test]
    async fn an_incomplete_profile_lands_on_the_own_profile_page() {
        let (state, _) = state(tokens_requiring_profile_completion());
        let app = app(state);
        let (body, csrf) = get_login(&app).await;
        let form = form_body(
            &body,
            &[("identifier", "alice@example.com"), ("password", "secret")],
        );
        let response = app
            .clone()
            .oneshot(request(
                "POST",
                form.clone(),
                Some(&format!("__Host-flora_csrf={csrf}")),
            ))
            .await
            .expect("post");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            response
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok()),
            Some(PROFILE_COMPLETION_LOCATION)
        );

        // The idempotency record knows which landing page the attempt chose.
        let replay = app
            .oneshot(request(
                "POST",
                form,
                Some(&format!("__Host-flora_csrf={csrf}")),
            ))
            .await
            .expect("replay");
        assert_eq!(replay.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            replay
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok()),
            Some(PROFILE_COMPLETION_LOCATION)
        );
    }

    #[tokio::test]
    async fn missing_csrf_counterfeit_fields_and_honeypot_are_rejected() {
        let (state, _) = state(tokens());
        let app = app(state);
        let (body, csrf) = get_login(&app).await;
        let cookie = format!("__Host-flora_csrf={csrf}");

        let response = app
            .clone()
            .oneshot(request(
                "POST",
                form_body(&body, &[("identifier", "a@b.c"), ("password", "x")]),
                None,
            ))
            .await
            .expect("no csrf");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let mut hostile = form_body(&body, &[("identifier", "a@b.c"), ("password", "x")]);
        hostile.push_str("&injected=1");
        let response = app
            .clone()
            .oneshot(request("POST", hostile, Some(&cookie)))
            .await
            .expect("unknown field");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let mut filled = form_body(&body, &[("identifier", "a@b.c"), ("password", "x")]);
        filled = filled.replace("__flora_website=", "__flora_website=bot");
        let response = app
            .oneshot(request("POST", filled, Some(&cookie)))
            .await
            .expect("honeypot");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn rejected_credentials_re_render_with_a_fresh_token() {
        let (state, _) = state(LoginOutcome::Rejected);
        let app = app(state);
        let (body, csrf) = get_login(&app).await;
        let token = hidden(&body, "__flora_form_token");
        let response = app
            .oneshot(request(
                "POST",
                form_body(
                    &body,
                    &[("identifier", "alice@example.com"), ("password", "wrong")],
                ),
                Some(&format!("__Host-flora_csrf={csrf}")),
            ))
            .await
            .expect("post");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        let body = body_string(response).await;
        assert!(body.contains("role=\"alert\""));
        assert_ne!(hidden(&body, "__flora_form_token"), token);
    }

    #[tokio::test]
    async fn a_two_factor_challenge_opens_the_code_field() {
        let (state, _) = state(LoginOutcome::TwoFactor);
        let app = app(state);
        let (body, csrf) = get_login(&app).await;
        let response = app
            .oneshot(request(
                "POST",
                form_body(
                    &body,
                    &[("identifier", "alice@example.com"), ("password", "secret")],
                ),
                Some(&format!("__Host-flora_csrf={csrf}")),
            ))
            .await
            .expect("post");
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_string(response).await;
        assert!(body.contains("name=\"two_factor_code\""));
        assert!(body.contains("name=\"__flora_form_id\" value=\"login-two-factor\""));
    }

    #[tokio::test]
    async fn the_anonymous_limit_stops_repeated_submissions() {
        let policy = {
            let mut policy = policy();
            policy.form_rate_limit = FormRateLimitConfig {
                per_minute: 1,
                per_day: 100,
            };
            policy
        };
        let sessions = Arc::new(MemorySessions::new());
        let keys = Arc::new(
            UpstreamKeyRing::new("form-kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
        );
        let upstream = Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base"));
        let forms = flora_shell::memory_form_runtime(policy.form_rate_limit).expect("forms");
        let state = ShellState::new(policy, sessions, upstream, keys)
            .with_auth(Arc::new(StubAuth {
                outcome: LoginOutcome::Rejected,
            }))
            .with_forms(forms);
        let app = app(state);
        let (body, csrf) = get_login(&app).await;
        let cookie = format!("__Host-flora_csrf={csrf}");
        let form = form_body(&body, &[("identifier", "a@b.c"), ("password", "x")]);
        let first = app
            .clone()
            .oneshot(request("POST", form.clone(), Some(&cookie)))
            .await
            .expect("first");
        assert_eq!(first.status(), StatusCode::UNAUTHORIZED);
        let second = app
            .oneshot(request("POST", form, Some(&cookie)))
            .await
            .expect("second");
        assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(second.headers().get(header::RETRY_AFTER).is_some());
    }

    #[tokio::test]
    async fn a_shell_without_an_auth_upstream_fails_closed() {
        let policy = policy();
        let sessions = Arc::new(MemorySessions::new());
        let keys = Arc::new(
            UpstreamKeyRing::new("form-kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
        );
        let upstream = Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base"));
        let state = ShellState::new(policy, sessions, upstream, keys);
        let response = app(state)
            .oneshot(request("POST", String::new(), None))
            .await
            .expect("post");
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn the_request_is_mapped_to_email_or_phone() {
        fn build(identifier: &str, password: &str) -> LoginRequest {
            LoginRequest {
                email: identifier.contains('@').then(|| identifier.to_string()),
                phone: (!identifier.contains('@')).then_some(identifier.to_string()),
                password: Some(password.to_string()),
                two_factor_code: None,
            }
        }
        let email = build("alice@example.com", "secret");
        assert_eq!(email.email.as_deref(), Some("alice@example.com"));
        assert!(email.phone.is_none());
        let phone = build("+79000000000", "secret");
        assert!(phone.email.is_none());
        assert_eq!(phone.phone.as_deref(), Some("+79000000000"));
    }

    #[tokio::test]
    async fn registration_walks_from_credentials_to_the_code_form_and_signs_in() {
        let auth = Arc::new(StubFlowAuth {
            register: RegisterOutcome::Started {
                verification_token: "verify-token-1".to_string(),
                dev_verification_code: Some("123456".to_string()),
            },
            verify: RegisterVerifyOutcome::Verified(sign_in_response()),
            ..StubFlowAuth::new()
        });
        let (state, sessions) = state_with_auth(auth);
        let account_passwords = state.account_passwords.clone();
        let app = app(state);
        let (page, csrf) = get_uri(&app, "/login?mode=register").await;
        assert!(page.contains("name=\"email\""));
        assert!(page.contains("name=\"password\""));
        assert!(page.contains("name=\"confirm_password\""));
        assert!(page.contains("data-login-three-fields=\"true\""));
        assert!(!page.contains("name=\"identifier\""));
        assert!(page.contains("href=\"/login\""));

        let cookie = format!("__Host-flora_csrf={csrf}");
        let started = app
            .clone()
            .oneshot(request(
                "POST",
                form_body(
                    &page,
                    &[
                        ("email", "alice@example.com"),
                        ("password", "secret"),
                        ("confirm_password", "secret"),
                    ],
                ),
                Some(&cookie),
            ))
            .await
            .expect("register");
        assert_eq!(started.status(), StatusCode::OK);
        let verify_page = body_string(started).await;
        assert!(verify_page.contains("name=\"__flora_form_id\" value=\"login-verify\""));
        assert!(verify_page.contains("name=\"flow_token\" value=\"verify-token-1\""));
        assert!(verify_page.contains("name=\"code\""));
        assert!(verify_page.contains("Dev code: 123456"));
        assert!(!verify_page.contains("name=\"password\""));

        // Tampering with the bound flow token breaks the signed form.
        let tampered = form_body(&verify_page, &[("code", "123456")])
            .replace("flow_token=verify-token-1", "flow_token=other-token");
        assert_ne!(tampered, form_body(&verify_page, &[("code", "123456")]));
        let rejected = app
            .clone()
            .oneshot(request("POST", tampered, Some(&cookie)))
            .await
            .expect("tamper");
        assert_eq!(rejected.status(), StatusCode::FORBIDDEN);

        let verified = app
            .clone()
            .oneshot(request(
                "POST",
                form_body(&verify_page, &[("code", "123456")]),
                Some(&cookie),
            ))
            .await
            .expect("verify");
        assert_eq!(verified.status(), StatusCode::SEE_OTHER);
        assert_eq!(location(&verified), Some(LOGIN_SUCCESS_LOCATION));
        let session = cookie_value(verified.headers(), "__Host-flora_refresh")
            .expect("session cookie")
            .to_string();
        assert_eq!(
            sessions.tokens(&session).expect("session").access_token,
            "access-token"
        );
        assert_eq!(
            account_passwords.peek(&session).as_deref(),
            Some("secret"),
            "the registration password is handed off for the v2 key backup"
        );
    }

    #[tokio::test]
    async fn a_wrong_registration_code_re_renders_the_verify_form_with_the_same_flow() {
        let auth = Arc::new(StubFlowAuth {
            register: RegisterOutcome::Started {
                verification_token: "verify-token-1".to_string(),
                dev_verification_code: None,
            },
            verify: RegisterVerifyOutcome::InvalidCode,
            ..StubFlowAuth::new()
        });
        let (state, _) = state_with_auth(auth);
        let app = app(state);
        let (page, csrf) = get_uri(&app, "/login?mode=register").await;
        let cookie = format!("__Host-flora_csrf={csrf}");
        let started = app
            .clone()
            .oneshot(request(
                "POST",
                form_body(
                    &page,
                    &[
                        ("email", "alice@example.com"),
                        ("password", "secret"),
                        ("confirm_password", "secret"),
                    ],
                ),
                Some(&cookie),
            ))
            .await
            .expect("register");
        assert_eq!(started.status(), StatusCode::OK);
        let verify_page = body_string(started).await;
        let verify_token = hidden(&verify_page, "__flora_form_token");

        let wrong = app
            .clone()
            .oneshot(request(
                "POST",
                form_body(&verify_page, &[("code", "000000")]),
                Some(&cookie),
            ))
            .await
            .expect("wrong code");
        assert_eq!(wrong.status(), StatusCode::BAD_REQUEST);
        let wrong_page = body_string(wrong).await;
        assert!(wrong_page.contains("The code from the message is invalid."));
        assert!(wrong_page.contains("name=\"__flora_form_id\" value=\"login-verify\""));
        assert!(wrong_page.contains("name=\"flow_token\" value=\"verify-token-1\""));
        assert_ne!(hidden(&wrong_page, "__flora_form_token"), verify_token);

        // A replayed submission is the cached 400 for the same flow, not a new upstream call.
        let replay = app
            .oneshot(request(
                "POST",
                form_body(&verify_page, &[("code", "000000")]),
                Some(&cookie),
            ))
            .await
            .expect("replay");
        assert_eq!(replay.status(), StatusCode::BAD_REQUEST);
        let replay_page = body_string(replay).await;
        assert!(replay_page.contains("name=\"flow_token\" value=\"verify-token-1\""));
    }

    #[tokio::test]
    async fn registration_rejects_bad_input_mismatch_and_taken_email() {
        let auth = Arc::new(StubFlowAuth {
            register: RegisterOutcome::EmailTaken,
            ..StubFlowAuth::new()
        });
        let (state, _) = state_with_auth(auth);
        let app = app(state);

        let (page, csrf) = get_uri(&app, "/login?mode=register").await;
        let cookie = format!("__Host-flora_csrf={csrf}");
        let bad = app
            .clone()
            .oneshot(request(
                "POST",
                form_body(
                    &page,
                    &[
                        ("email", "not-an-email"),
                        ("password", "secret"),
                        ("confirm_password", "secret"),
                    ],
                ),
                Some(&cookie),
            ))
            .await
            .expect("bad email");
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
        let body = body_string(bad).await;
        assert!(body.contains("Check your email and password."));
        assert!(body.contains("name=\"__flora_form_id\" value=\"login-register\""));

        let (page, csrf) = get_uri(&app, "/login?mode=register").await;
        let cookie = format!("__Host-flora_csrf={csrf}");
        let mismatch = app
            .clone()
            .oneshot(request(
                "POST",
                form_body(
                    &page,
                    &[
                        ("email", "alice@example.com"),
                        ("password", "secret"),
                        ("confirm_password", "other"),
                    ],
                ),
                Some(&cookie),
            ))
            .await
            .expect("mismatch");
        assert_eq!(mismatch.status(), StatusCode::BAD_REQUEST);
        let body = body_string(mismatch).await;
        assert!(body.contains("Passwords do not match."));
        assert!(body.contains("name=\"__flora_form_id\" value=\"login-register\""));

        let (page, csrf) = get_uri(&app, "/login?mode=register").await;
        let cookie = format!("__Host-flora_csrf={csrf}");
        let taken = app
            .oneshot(request(
                "POST",
                form_body(
                    &page,
                    &[
                        ("email", "alice@example.com"),
                        ("password", "secret"),
                        ("confirm_password", "secret"),
                    ],
                ),
                Some(&cookie),
            ))
            .await
            .expect("taken");
        assert_eq!(taken.status(), StatusCode::BAD_REQUEST);
        let body = body_string(taken).await;
        assert!(body.contains("An account with this email already exists."));
        assert!(body.contains("name=\"__flora_form_id\" value=\"login-register\""));
    }

    #[tokio::test]
    async fn an_expired_registration_code_cancels_and_returns_to_the_register_form() {
        let stub = Arc::new(StubFlowAuth {
            register: RegisterOutcome::Started {
                verification_token: "verify-token-1".to_string(),
                dev_verification_code: None,
            },
            verify: RegisterVerifyOutcome::Expired,
            ..StubFlowAuth::new()
        });
        let auth: Arc<dyn AuthUpstream> = stub.clone();
        let (state, _) = state_with_auth(auth);
        let app = app(state);
        let (page, csrf) = get_uri(&app, "/login?mode=register").await;
        let cookie = format!("__Host-flora_csrf={csrf}");
        let started = app
            .clone()
            .oneshot(request(
                "POST",
                form_body(
                    &page,
                    &[
                        ("email", "alice@example.com"),
                        ("password", "secret"),
                        ("confirm_password", "secret"),
                    ],
                ),
                Some(&cookie),
            ))
            .await
            .expect("register");
        assert_eq!(started.status(), StatusCode::OK);
        let verify_page = body_string(started).await;
        let expired = app
            .oneshot(request(
                "POST",
                form_body(&verify_page, &[("code", "123456")]),
                Some(&cookie),
            ))
            .await
            .expect("expired");
        assert_eq!(expired.status(), StatusCode::BAD_REQUEST);
        let body = body_string(expired).await;
        assert!(body.contains("The registration session expired. Register again."));
        assert!(body.contains("name=\"__flora_form_id\" value=\"login-register\""));
        assert!(!body.contains("name=\"flow_token\""));
        assert_eq!(
            stub.cancel_calls.lock().expect("cancel lock").as_slice(),
            ["verify-token-1"]
        );
    }

    #[tokio::test]
    async fn password_reset_walks_from_email_to_the_code_and_new_password() {
        let stub = Arc::new(StubFlowAuth {
            reset_start: ResetStartOutcome::Started {
                reset_token: "reset-token-1".to_string(),
                dev_verification_code: None,
            },
            reset_verify: ResetVerifyOutcome::Verified {
                completion_token: "complete-token-1".to_string(),
            },
            reset_complete: ResetCompleteOutcome::Done,
            ..StubFlowAuth::new()
        });
        let auth: Arc<dyn AuthUpstream> = stub.clone();
        let (state, _) = state_with_auth(auth);
        let app = app(state);

        let (page, csrf) = get_uri(&app, "/login?mode=reset").await;
        assert!(page.contains("name=\"email\""));
        assert!(!page.contains("name=\"identifier\""));
        assert!(!page.contains("name=\"password\""));
        let cookie = format!("__Host-flora_csrf={csrf}");

        let started = app
            .clone()
            .oneshot(request(
                "POST",
                form_body(&page, &[("email", "alice@example.com")]),
                Some(&cookie),
            ))
            .await
            .expect("reset start");
        assert_eq!(started.status(), StatusCode::OK);
        let code_page = body_string(started).await;
        assert!(code_page.contains("name=\"__flora_form_id\" value=\"login-reset-code\""));
        assert!(code_page.contains("name=\"flow_token\" value=\"reset-token-1\""));
        assert!(code_page.contains("name=\"code\""));

        let verified = app
            .clone()
            .oneshot(request(
                "POST",
                form_body(&code_page, &[("code", "654321")]),
                Some(&cookie),
            ))
            .await
            .expect("reset code");
        assert_eq!(verified.status(), StatusCode::OK);
        let password_page = body_string(verified).await;
        assert!(password_page.contains("name=\"__flora_form_id\" value=\"login-reset-password\""));
        assert!(password_page.contains("name=\"flow_token\" value=\"complete-token-1\""));
        assert!(password_page.contains("name=\"password\""));
        assert!(password_page.contains("name=\"confirm_password\""));

        let mismatch = app
            .clone()
            .oneshot(request(
                "POST",
                form_body(
                    &password_page,
                    &[("password", "new-secret"), ("confirm_password", "other")],
                ),
                Some(&cookie),
            ))
            .await
            .expect("mismatch");
        assert_eq!(mismatch.status(), StatusCode::BAD_REQUEST);
        let mismatch_page = body_string(mismatch).await;
        assert!(mismatch_page.contains("Passwords do not match."));
        assert!(mismatch_page.contains("name=\"flow_token\" value=\"complete-token-1\""));
        assert!(stub.completed_passwords.lock().expect("lock").is_empty());

        let changed = app
            .clone()
            .oneshot(request(
                "POST",
                form_body(
                    &mismatch_page,
                    &[
                        ("password", "new-secret"),
                        ("confirm_password", "new-secret"),
                    ],
                ),
                Some(&cookie),
            ))
            .await
            .expect("complete");
        assert_eq!(changed.status(), StatusCode::SEE_OTHER);
        assert_eq!(location(&changed), Some(LOGIN_RESET_SUCCESS_LOCATION));
        assert_eq!(
            stub.completed_passwords.lock().expect("lock").as_slice(),
            ["new-secret"]
        );

        let (notice_page, _) = get_uri(&app, "/login?status=reset").await;
        assert!(notice_page.contains("Password changed. You can sign in with your new password."));
        assert!(notice_page.contains("name=\"__flora_form_id\" value=\"login\""));
    }

    #[tokio::test]
    async fn password_reset_rejects_invalid_email_and_reports_rate_limits() {
        let auth = Arc::new(StubFlowAuth {
            reset_start: ResetStartOutcome::RateLimited,
            ..StubFlowAuth::new()
        });
        let (state, _) = state_with_auth(auth);
        let app = app(state);

        let (page, csrf) = get_uri(&app, "/login?mode=reset").await;
        let cookie = format!("__Host-flora_csrf={csrf}");
        let bad = app
            .clone()
            .oneshot(request(
                "POST",
                form_body(&page, &[("email", "still-not-an-email")]),
                Some(&cookie),
            ))
            .await
            .expect("bad email");
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
        let body = body_string(bad).await;
        assert!(body.contains("Enter a valid email address."));
        assert!(body.contains("name=\"__flora_form_id\" value=\"login-reset-start\""));

        let (page, csrf) = get_uri(&app, "/login?mode=reset").await;
        let cookie = format!("__Host-flora_csrf={csrf}");
        let limited = app
            .oneshot(request(
                "POST",
                form_body(&page, &[("email", "alice@example.com")]),
                Some(&cookie),
            ))
            .await
            .expect("rate limited");
        assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            limited
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok()),
            Some("60")
        );
        let body = body_string(limited).await;
        assert!(body.contains("Too many sign-in attempts. Wait a minute and try again."));
    }

    #[tokio::test]
    async fn an_expired_reset_session_returns_to_the_email_form() {
        let auth = Arc::new(StubFlowAuth {
            reset_start: ResetStartOutcome::Started {
                reset_token: "reset-token-1".to_string(),
                dev_verification_code: None,
            },
            reset_verify: ResetVerifyOutcome::Expired,
            ..StubFlowAuth::new()
        });
        let (state, _) = state_with_auth(auth);
        let app = app(state);
        let (page, csrf) = get_uri(&app, "/login?mode=reset").await;
        let cookie = format!("__Host-flora_csrf={csrf}");
        let started = app
            .clone()
            .oneshot(request(
                "POST",
                form_body(&page, &[("email", "alice@example.com")]),
                Some(&cookie),
            ))
            .await
            .expect("reset start");
        assert_eq!(started.status(), StatusCode::OK);
        let code_page = body_string(started).await;
        let expired = app
            .oneshot(request(
                "POST",
                form_body(&code_page, &[("code", "654321")]),
                Some(&cookie),
            ))
            .await
            .expect("expired");
        assert_eq!(expired.status(), StatusCode::BAD_REQUEST);
        let body = body_string(expired).await;
        assert!(body.contains("The reset session expired. Start again."));
        assert!(body.contains("name=\"__flora_form_id\" value=\"login-reset-start\""));
        assert!(!body.contains("name=\"flow_token\""));
    }
}
