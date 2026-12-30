#![forbid(unsafe_code)]
//! `/login` on the Gov shell: the shell-owned no-JS auth form.
//!
//! The browser auth edge is shared with the social shell: the form token,
//! same-origin check, session CSRF, single-use/idempotency gate, anonymous
//! per-IP rate limit, minimum fill time and `__Host-` session/CSRF cookies all
//! come from `flora-shell`. Only the page document and the landing page are Gov
//! owned, so this module composes the shared primitives instead of duplicating
//! the auth contract.
//!
//! The page is SSR-only: the single-use token is render-time state, so the
//! route carries no hydration payload and no wasm entry. Credentials and
//! upstream bodies are never logged.

use std::net::SocketAddr;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_client_api_contracts::LoginRequest;
use flora_shell::csrf::new_csrf_token;
use flora_shell::form_token::{
    FORM_PAGE_CACHE_CONTROL, FORM_PAGE_VARY, FormAdmission, FormTokenBinding, FormTokenRequest,
};
use flora_shell::no_js_form::{
    FORM_TOKEN_FIELD, FormFieldKind, FormFieldSpec, FormRejection, FormSchema, submitted_field,
    verify_submission_request, verify_submission_timing,
};
use flora_shell::{
    FormRateDecision, LoginOutcome, SESSION_TTL_SECONDS, SessionTokens, ShellState,
    cookies::{csrf_cookie, read_cookie, refresh_cookie},
    issue_form_token, verify_form_token,
};

use crate::content::{self, LoginErrorKind};
use crate::view::{self, LoginForm};

/// Route scope bound into the form token.
pub const LOGIN_ROUTE_SCOPE: &str = "login";

/// Form id of the credential form.
pub const LOGIN_FORM_ID: &str = "login";

/// Form id of the TOTP challenge form.
pub const LOGIN_TWO_FACTOR_FORM_ID: &str = "login-two-factor";

/// Same-origin form action.
pub const LOGIN_ACTION: &str = content::LOGIN_PATH;

/// Where a successful sign-in lands.
pub const LOGIN_SUCCESS_LOCATION: &str = content::OVERVIEW_PATH;

const LOGIN_OK_DIGEST: &str = "gov-login:redirect:/overview";
const LOGIN_TWO_FACTOR_DIGEST: &str = "gov-login:two-factor";
const LOGIN_REJECTED_DIGEST: &str = "gov-login:invalid";
const LOGIN_UNAVAILABLE_DIGEST: &str = "gov-login:unavailable";

/// GET `/login`: the credential form, or a bounce for a live session.
pub async fn show(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    if signed_in(&state, &headers) {
        return redirect(LOGIN_SUCCESS_LOCATION);
    }
    render(&state, &headers, None, false, StatusCode::OK, None)
}

/// POST `/login`: validate the shell form contract, then forward credentials to
/// the auth upstream through the shared port.
pub async fn submit(
    State(state): State<ShellState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if signed_in(&state, &headers) {
        return redirect(LOGIN_SUCCESS_LOCATION);
    }
    let (Some(auth), Some(forms)) = (state.auth.clone(), state.forms.clone()) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };

    let now = flora_shell::service_jwt::unix_now();
    if !flora_shell::headers::is_same_origin_request(&state.policy, &headers) {
        return render(
            &state,
            &headers,
            Some(LoginErrorKind::FormExpired),
            false,
            StatusCode::FORBIDDEN,
            None,
        );
    }

    let ip = client.ip();
    match forms.check_rate(ip, LOGIN_ACTION, now).await {
        FormRateDecision::Allow => {}
        FormRateDecision::Limited {
            retry_after_seconds,
        } => {
            return render(
                &state,
                &headers,
                Some(LoginErrorKind::RateLimited),
                false,
                StatusCode::TOO_MANY_REQUESTS,
                Some(retry_after_seconds),
            );
        }
        FormRateDecision::Unavailable => {
            return render(
                &state,
                &headers,
                Some(LoginErrorKind::Unavailable),
                false,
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
                Some(LoginErrorKind::FormExpired),
                false,
                StatusCode::FORBIDDEN,
                None,
            );
        }
        Err(rejection) => {
            return render(
                &state,
                &headers,
                Some(LoginErrorKind::FormExpired),
                false,
                rejection.status(),
                None,
            );
        }
    };

    // The token binding selects the rendered form: the initial form has no TOTP
    // field, the challenge form does.
    let Some((schema, token)) = verified_form(&state, &raw_token, now) else {
        return render(
            &state,
            &headers,
            Some(LoginErrorKind::FormExpired),
            false,
            StatusCode::FORBIDDEN,
            None,
        );
    };
    let two_factor_form = schema.form_id == LOGIN_TWO_FACTOR_FORM_ID;

    let fields = match verify_submission_request(&state.policy, &schema, &token, &headers, &body) {
        Ok(fields) => fields,
        Err(rejection) => {
            return form_rejection_response(&state, &headers, two_factor_form, &rejection);
        }
    };
    let submitted = &fields.fields;
    if verify_submission_timing(&token, now, state.policy.form_min_fill_seconds).is_err() {
        return render(
            &state,
            &headers,
            Some(LoginErrorKind::FormExpired),
            two_factor_form,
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
                Some(LoginErrorKind::Unavailable),
                two_factor_form,
                error.status(),
                None,
            );
        }
    };
    let handle = match admission {
        FormAdmission::Proceed(handle) => handle,
        FormAdmission::Cached(record) => {
            return cached_response(&state, &headers, record.status);
        }
        FormAdmission::InFlight {
            retry_after_seconds,
        } => {
            return render(
                &state,
                &headers,
                Some(LoginErrorKind::Unavailable),
                two_factor_form,
                StatusCode::CONFLICT,
                Some(retry_after_seconds),
            );
        }
        FormAdmission::AfterWindow { policy } => {
            return render(
                &state,
                &headers,
                Some(LoginErrorKind::FormExpired),
                two_factor_form,
                policy.status(),
                None,
            );
        }
    };

    let identifier = submitted
        .get("identifier")
        .map(|value| value.trim().to_string())
        .unwrap_or_default();
    let password = submitted.get("password").cloned().unwrap_or_default();
    if identifier.is_empty() || password.is_empty() {
        let _ = forms
            .complete(
                &handle,
                StatusCode::UNAUTHORIZED.as_u16(),
                LOGIN_REJECTED_DIGEST,
                now,
            )
            .await;
        return render(
            &state,
            &headers,
            Some(LoginErrorKind::InvalidCredentials),
            two_factor_form,
            StatusCode::UNAUTHORIZED,
            None,
        );
    }
    let request = LoginRequest {
        email: identifier.contains('@').then(|| identifier.clone()),
        phone: (!identifier.contains('@')).then_some(identifier),
        password: Some(password),
        two_factor_code: submitted
            .get("two_factor_code")
            .filter(|value| !value.trim().is_empty())
            .cloned(),
    };
    let challenge_had_code = request.two_factor_code.is_some();

    match auth.login(&request).await {
        Ok(LoginOutcome::Success(tokens)) => {
            // Gov has no profile-completion page; every accepted account lands
            // on the first civic screen.
            if forms
                .complete(
                    &handle,
                    StatusCode::SEE_OTHER.as_u16(),
                    LOGIN_OK_DIGEST,
                    now,
                )
                .await
                .is_err()
            {
                return render(
                    &state,
                    &headers,
                    Some(LoginErrorKind::Unavailable),
                    false,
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
                    &state,
                    &headers,
                    Some(LoginErrorKind::Unavailable),
                    false,
                    StatusCode::SERVICE_UNAVAILABLE,
                    None,
                );
            };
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
            let mut response = redirect(LOGIN_SUCCESS_LOCATION);
            let headers_mut = response.headers_mut();
            if let Ok(value) = HeaderValue::from_str(&session_cookie) {
                headers_mut.append(header::SET_COOKIE, value);
            }
            if let Ok(value) = HeaderValue::from_str(&csrf_value) {
                headers_mut.append(header::SET_COOKIE, value);
            }
            response
        }
        Ok(LoginOutcome::TwoFactor) => {
            let _ = forms
                .complete(
                    &handle,
                    StatusCode::OK.as_u16(),
                    LOGIN_TWO_FACTOR_DIGEST,
                    now,
                )
                .await;
            render(
                &state,
                &headers,
                challenge_had_code.then_some(LoginErrorKind::InvalidTwoFactor),
                true,
                StatusCode::OK,
                None,
            )
        }
        Ok(LoginOutcome::Rejected) => {
            let _ = forms
                .complete(
                    &handle,
                    StatusCode::UNAUTHORIZED.as_u16(),
                    LOGIN_REJECTED_DIGEST,
                    now,
                )
                .await;
            render(
                &state,
                &headers,
                Some(LoginErrorKind::InvalidCredentials),
                two_factor_form,
                StatusCode::UNAUTHORIZED,
                None,
            )
        }
        Ok(LoginOutcome::Unavailable) | Err(_) => {
            let _ = forms
                .complete(
                    &handle,
                    StatusCode::SERVICE_UNAVAILABLE.as_u16(),
                    LOGIN_UNAVAILABLE_DIGEST,
                    now,
                )
                .await;
            render(
                &state,
                &headers,
                Some(LoginErrorKind::Unavailable),
                two_factor_form,
                StatusCode::SERVICE_UNAVAILABLE,
                None,
            )
        }
    }
}

fn verified_form(
    state: &ShellState,
    raw_token: &str,
    now: i64,
) -> Option<(FormSchema, flora_shell::VerifiedFormToken)> {
    for two_factor in [false, true] {
        let schema = schema(two_factor);
        let binding = binding(state, &schema);
        if let Ok(token) = verify_form_token(&state.keys, raw_token, now, &binding) {
            return Some((schema, token));
        }
    }
    None
}

fn schema(two_factor: bool) -> FormSchema {
    let mut fields = vec![
        FormFieldSpec::new("identifier", FormFieldKind::Text, true),
        FormFieldSpec::new("password", FormFieldKind::Text, true),
    ];
    if two_factor {
        fields.push(FormFieldSpec::new(
            "two_factor_code",
            FormFieldKind::Text,
            true,
        ));
    }
    FormSchema::new(
        if two_factor {
            LOGIN_TWO_FACTOR_FORM_ID
        } else {
            LOGIN_FORM_ID
        },
        LOGIN_ROUTE_SCOPE,
        LOGIN_ACTION,
        fields,
    )
}

fn binding(state: &ShellState, schema: &FormSchema) -> FormTokenBinding {
    FormTokenBinding {
        form_id: schema.form_id.clone(),
        route_scope: LOGIN_ROUTE_SCOPE.to_string(),
        origin: state.policy.public_origin.clone(),
        session_id: None,
        account_id: None,
    }
}

fn form_rejection_response(
    state: &ShellState,
    headers: &HeaderMap,
    two_factor: bool,
    rejection: &FormRejection,
) -> Response {
    render(
        state,
        headers,
        Some(LoginErrorKind::FormExpired),
        two_factor,
        rejection.status(),
        None,
    )
}

fn cached_response(state: &ShellState, headers: &HeaderMap, status: u16) -> Response {
    let status_code = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    match status_code {
        StatusCode::SEE_OTHER => redirect(LOGIN_SUCCESS_LOCATION),
        StatusCode::OK => render(state, headers, None, true, StatusCode::OK, None),
        StatusCode::UNAUTHORIZED => render(
            state,
            headers,
            Some(LoginErrorKind::InvalidCredentials),
            false,
            StatusCode::UNAUTHORIZED,
            None,
        ),
        _ => render(
            state,
            headers,
            Some(LoginErrorKind::Unavailable),
            false,
            status_code,
            None,
        ),
    }
}

fn render(
    state: &ShellState,
    request_headers: &HeaderMap,
    error: Option<LoginErrorKind>,
    two_factor: bool,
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

    let form_schema = schema(two_factor);
    let (form_token, _) = match issue_form_token(
        &state.keys,
        &FormTokenRequest {
            binding: binding(state, &form_schema),
            ttl_seconds: state.policy.form_token_ttl_seconds,
        },
        now,
    ) {
        Ok(issued) => issued,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };

    let form = LoginForm {
        form_id: &form_schema.form_id,
        form_token: &form_token,
        csrf_token: &csrf_token,
        two_factor,
        error,
    };
    let Ok(page) = view::login_page(&form) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let mut response = if status == StatusCode::OK {
        match flora_shell::render::render_response(&page, &state.policy) {
            Ok(response) => response,
            Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    } else {
        match flora_shell::render::render_error_response(&page, &state.policy, status) {
            Ok(response) => response,
            Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    };
    let headers_mut = response.headers_mut();
    headers_mut.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(FORM_PAGE_CACHE_CONTROL),
    );
    headers_mut.insert(header::VARY, HeaderValue::from_static(FORM_PAGE_VARY));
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

fn redirect(location: &'static str) -> Response {
    let mut response = StatusCode::SEE_OTHER.into_response();
    let headers = response.headers_mut();
    headers.insert(header::LOCATION, HeaderValue::from_static(location));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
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
