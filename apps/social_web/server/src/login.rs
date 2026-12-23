#![forbid(unsafe_code)]
//! Tier 1 `/login`: the shell-owned no-JS auth form (P6-1).
//!
//! The shell is the single browser auth edge: it renders the form, enforces the
//! form-token contract (origin, session CSRF, single use, honeypot, minimum
//! fill, anonymous rate limit), forwards the credentials to `flora-api` through
//! [`flora_shell::AuthUpstream`] and issues its own `__Host-` session/CSRF
//! cookies. Credentials and upstream bodies are never logged.
//!
//! The page is SSR-only: the hidden single-use token is render-time state and
//! is not part of the hydration payload, so no wasm loader tag is attached.
//! Hydrating form routes is the next P6-1 slice.

use std::net::SocketAddr;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_client_api_contracts::LoginRequest;
use flora_shell::csrf::new_csrf_token;
use flora_shell::form_token::{FormAdmission, FormTokenBinding, FormTokenRequest};
use flora_shell::no_js_form::{
    FORM_TOKEN_FIELD, FormFieldKind, FormFieldSpec, FormRejection, FormSchema, submitted_field,
    verify_submission_request, verify_submission_timing,
};
use flora_shell::{
    FormRateDecision, LoginOutcome, SESSION_TTL_SECONDS, SessionTokens, ShellState,
    cookies::{csrf_cookie, read_cookie, refresh_cookie},
    issue_form_token, verify_form_token,
};
use social_web_view::content::{LoginErrorKind, LoginRender, PageData, Route, Theme, resolve};
use social_web_view::hydration::HydrationAttributes;
use social_web_view::i18n::Locale;

use crate::view;

/// Route scope bound into the form token.
pub const LOGIN_ROUTE_SCOPE: &str = "login";
/// Form id of the credential form.
pub const LOGIN_FORM_ID: &str = "login";
/// Form id of the TOTP challenge form.
pub const LOGIN_TWO_FACTOR_FORM_ID: &str = "login-two-factor";
/// Same-origin form action.
pub const LOGIN_ACTION: &str = "/login";
/// Where a successful sign-in lands.
pub const LOGIN_SUCCESS_LOCATION: &str = "/feed";
/// Where a successful sign-in lands when the account still needs its profile
/// (upstream `requiresProfileCompletion`).
pub const PROFILE_COMPLETION_LOCATION: &str = "/profile";

const LOGIN_OK_FEED_DIGEST: &str = "login:redirect:/feed";
const LOGIN_OK_PROFILE_DIGEST: &str = "login:redirect:/profile";
const LOGIN_TWO_FACTOR_DIGEST: &str = "login:two-factor";
const LOGIN_REJECTED_DIGEST: &str = "login:invalid";
const LOGIN_UNAVAILABLE_DIGEST: &str = "login:unavailable";

/// GET `/login`.
pub async fn show(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    let locale = locale(&headers);
    if signed_in(&state, &headers) {
        return redirect_to_feed(StatusCode::SEE_OTHER);
    }
    render(&state, &headers, locale, None, false, StatusCode::OK, None)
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
                locale,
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
                locale,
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
                locale,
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
                locale,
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
            locale,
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
            return form_rejection_response(&state, &headers, locale, &rejection);
        }
    };
    let submitted = &fields.fields;
    if verify_submission_timing(&token, now, state.policy.form_min_fill_seconds).is_err() {
        return render(
            &state,
            &headers,
            locale,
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
                locale,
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
            return cached_response(&state, &headers, locale, record.status, &record.digest);
        }
        FormAdmission::InFlight {
            retry_after_seconds,
        } => {
            return render(
                &state,
                &headers,
                locale,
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
                locale,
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
            locale,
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
            // The upstream decides whether the account still needs its profile;
            // the idempotency digest carries that choice, so a replay lands on
            // the same page as the original attempt.
            let (location, digest) = if tokens.requires_profile_completion {
                (PROFILE_COMPLETION_LOCATION, LOGIN_OK_PROFILE_DIGEST)
            } else {
                (LOGIN_SUCCESS_LOCATION, LOGIN_OK_FEED_DIGEST)
            };
            if forms
                .complete(&handle, StatusCode::SEE_OTHER.as_u16(), digest, now)
                .await
                .is_err()
            {
                return render(
                    &state,
                    &headers,
                    locale,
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
                    locale,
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
                locale,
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
                locale,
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
                locale,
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
    locale: Locale,
    rejection: &FormRejection,
) -> Response {
    let two_factor = false;
    render(
        state,
        headers,
        locale,
        Some(LoginErrorKind::FormExpired),
        two_factor,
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
    match status_code {
        StatusCode::SEE_OTHER => {
            let location = if digest == LOGIN_OK_PROFILE_DIGEST {
                PROFILE_COMPLETION_LOCATION
            } else {
                LOGIN_SUCCESS_LOCATION
            };
            redirect(location, StatusCode::SEE_OTHER)
        }
        StatusCode::OK => render(state, headers, locale, None, true, StatusCode::OK, None),
        StatusCode::UNAUTHORIZED => render(
            state,
            headers,
            locale,
            Some(LoginErrorKind::InvalidCredentials),
            false,
            StatusCode::UNAUTHORIZED,
            None,
        ),
        _ => render(
            state,
            headers,
            locale,
            Some(LoginErrorKind::Unavailable),
            false,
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
        two_factor,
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
    use std::sync::Arc;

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

    fn policy() -> ShellPolicy {
        let mut policy = ShellPolicy::social();
        policy.form_min_fill_seconds = 0;
        policy
    }

    fn tokens() -> LoginOutcome {
        LoginOutcome::Success(LoginResponse {
            access_token: "access-token".to_string(),
            refresh_token: "refresh-token".to_string(),
            expires_at: "2026-11-23T10:00:00Z".to_string(),
            token_type: "Bearer".to_string(),
            requires_profile_completion: false,
        })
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
}
