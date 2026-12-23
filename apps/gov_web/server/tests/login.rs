//! HTTP conformance for the shell-owned Gov `/login` (no-JS auth).
//!
//! The form contract is shared with the social shell (`flora-shell`): origin,
//! form token, session CSRF, honeypot, minimum fill time, single-use/idempotency
//! and the anonymous per-IP limit. These tests pin the Gov composition: SSR
//! form, `__Host-` cookies, `303 /overview`, typed errors, 2FA challenge and
//! fail-closed paths.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::response::Response;
use axum::routing::get;
use axum::{Extension, Router};
use ed25519_dalek::SigningKey;
use flora_client_api_contracts::{LoginRequest, LoginResponse};
use flora_shell::{
    AuthUpstream, AuthUpstreamError, FormFuture, FormRateLimitConfig, LoginOutcome, MemorySessions,
    ReqwestEpochUpstream, ShellPolicy, ShellState, UpstreamKeyRing,
};
use gov_web_server::content;
use gov_web_server::login::{self, LOGIN_SUCCESS_LOCATION};
use tower::util::ServiceExt;

/// Auth stub: records calls and can answer the credential step with `TwoFactor`
/// and the code step with success.
struct StubAuth {
    outcome: LoginOutcome,
    calls: AtomicU32,
    refreshes: AtomicU32,
}

impl StubAuth {
    fn new(outcome: LoginOutcome) -> Self {
        Self {
            outcome,
            calls: AtomicU32::new(0),
            refreshes: AtomicU32::new(0),
        }
    }

    fn calls(&self) -> u32 {
        self.calls.load(Ordering::SeqCst)
    }

    fn refresh_calls(&self) -> u32 {
        self.refreshes.load(Ordering::SeqCst)
    }
}

impl AuthUpstream for StubAuth {
    fn login<'a>(
        &'a self,
        request: &'a LoginRequest,
    ) -> FormFuture<'a, Result<LoginOutcome, AuthUpstreamError>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let outcome = if self.outcome_is_two_factor()
            && request
                .two_factor_code
                .as_deref()
                .is_some_and(|code| !code.trim().is_empty())
        {
            success()
        } else {
            self.outcome.clone()
        };
        Box::pin(async move { Ok(outcome) })
    }

    fn refresh<'a>(
        &'a self,
        _request: &'a flora_client_api_contracts::RefreshRequest,
    ) -> FormFuture<'a, Result<flora_shell::RefreshOutcome, AuthUpstreamError>> {
        self.refreshes.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(flora_shell::RefreshOutcome::Rejected) })
    }

    fn logout<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> FormFuture<'a, Result<(), AuthUpstreamError>> {
        Box::pin(async { Ok(()) })
    }
}

impl StubAuth {
    fn outcome_is_two_factor(&self) -> bool {
        matches!(self.outcome, LoginOutcome::TwoFactor)
    }
}

fn success() -> LoginOutcome {
    LoginOutcome::Success(LoginResponse {
        access_token: "access-token".to_string(),
        refresh_token: "refresh-token".to_string(),
        expires_at: "2026-11-23T10:00:00Z".to_string(),
        token_type: "Bearer".to_string(),
        requires_profile_completion: false,
    })
}

fn policy() -> ShellPolicy {
    let mut policy = ShellPolicy::gov();
    policy.form_min_fill_seconds = 0;
    policy
}

fn state(outcome: LoginOutcome) -> (ShellState, Arc<MemorySessions>, Arc<StubAuth>) {
    build_state(policy(), outcome, true)
}

fn build_state(
    policy: ShellPolicy,
    outcome: LoginOutcome,
    with_forms: bool,
) -> (ShellState, Arc<MemorySessions>, Arc<StubAuth>) {
    let sessions = Arc::new(MemorySessions::new());
    let keys = Arc::new(
        UpstreamKeyRing::new("form-kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
    );
    let upstream = Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base"));
    let auth = Arc::new(StubAuth::new(outcome));
    let mut state =
        ShellState::new(policy.clone(), sessions.clone(), upstream, keys).with_auth(auth.clone());
    if with_forms {
        state = state
            .with_forms(flora_shell::memory_form_runtime(policy.form_rate_limit).expect("forms"));
    }
    (state, sessions, auth)
}

fn app(state: ShellState) -> Router {
    Router::new()
        .route(content::LOGIN_PATH, get(login::show).post(login::submit))
        .with_state(state)
        .layer(Extension(ConnectInfo(SocketAddr::from((
            Ipv4Addr::new(127, 0, 0, 1),
            1234,
        )))))
}

fn request(method: &str, body: String, cookie: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(content::LOGIN_PATH);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    if method == "POST" {
        builder = builder
            .header(header::ORIGIN, "https://gov.flora-s.net")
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

fn cookie_header_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    for raw in headers.get_all(header::SET_COOKIE) {
        let value = raw.to_str().ok()?;
        let pair = value.split(';').next()?;
        let (key, _) = pair.split_once('=')?;
        if key == name {
            return Some(value);
        }
    }
    None
}

fn form_body(body: &str, extra: &[(&str, &str)]) -> String {
    let mut pairs = vec![
        ("__flora_form_id", hidden(body, "__flora_form_id")),
        ("__flora_form_token", hidden(body, "__flora_form_token")),
        ("__flora_csrf", hidden(body, "__flora_csrf")),
        ("__flora_website", String::new()),
    ];
    for (name, value) in extra {
        pairs.push((*name, (*value).to_string()));
    }
    pairs
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("&")
}

async fn body_string(response: Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    String::from_utf8(bytes.to_vec()).expect("utf8")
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
    let vary = response
        .headers()
        .get(header::VARY)
        .and_then(|v| v.to_str().ok())
        .expect("vary");
    assert_eq!(vary, "Cookie");
    let csrf = cookie_value(response.headers(), "__Host-flora_csrf")
        .expect("csrf cookie")
        .to_string();
    let body = body_string(response).await;
    (body, csrf)
}

#[tokio::test]
async fn the_get_form_carries_security_fields_and_no_script() {
    let (state, _, _) = state(success());
    let response = app(state)
        .oneshot(request("GET", String::new(), None))
        .await
        .expect("get");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("text/html; charset=utf-8")
    );
    let csrf_cookie = cookie_header_value(response.headers(), "__Host-flora_csrf")
        .expect("csrf cookie")
        .to_string();
    assert!(csrf_cookie.starts_with("__Host-flora_csrf="));
    assert!(csrf_cookie.contains("Path=/"));
    assert!(csrf_cookie.contains("Secure"));
    assert!(csrf_cookie.contains("SameSite=Strict"));
    assert!(
        !csrf_cookie.contains("HttpOnly"),
        "the CSRF cookie is readable"
    );
    assert!(!csrf_cookie.contains("Domain="));
    let csp = response
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .expect("csp");
    assert!(csp.contains("default-src 'self'"));
    assert!(csp.contains("form-action 'self'"));
    assert!(csp.contains("frame-ancestors 'none'"));
    assert!(csp.contains("script-src 'self' 'nonce-"));
    assert_eq!(
        response
            .headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        response
            .headers()
            .get(header::REFERRER_POLICY)
            .and_then(|v| v.to_str().ok()),
        Some("strict-origin-when-cross-origin")
    );
    assert_eq!(
        response
            .headers()
            .get("cross-origin-opener-policy")
            .and_then(|v| v.to_str().ok()),
        Some("same-origin")
    );

    let body = body_string(response).await;
    assert!(body.contains("<form"));
    assert!(body.contains("action=\"/login\""));
    assert!(body.contains("method=\"post\""));
    assert!(body.contains("enctype=\"application/x-www-form-urlencoded\""));
    assert!(body.contains("name=\"identifier\""));
    assert!(body.contains("name=\"password\""));
    assert!(!body.contains("name=\"two_factor_code\""));
    assert!(body.contains("name=\"__flora_website\""));
    assert!(body.contains("<meta name=\"robots\" content=\"noindex,nofollow\">"));
    assert!(body.contains(&format!(
        "<title>Flora Gov{}Вход</title>",
        content::TITLE_SEPARATOR
    )));
    assert!(!body.contains("<script"));
    assert!(
        !body.contains(" onkeydown=") && !body.contains(" oncompositionstart="),
        "no key or IME handler is installed before the native form"
    );
    assert!(!body.contains("data-flora-payload"), "no hydration payload");
    assert!(
        !body.contains("<ul class=\"flora-nav-list\">"),
        "login is not a civic screen"
    );
}

#[tokio::test]
async fn a_successful_post_issues_shell_cookies_and_redirects_to_overview() {
    let (state, sessions, auth) = state(success());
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
    assert_eq!(LOGIN_SUCCESS_LOCATION, content::OVERVIEW_PATH);
    assert_eq!(
        response
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let session_cookie = cookie_header_value(response.headers(), "__Host-flora_refresh")
        .expect("session cookie")
        .to_string();
    assert!(session_cookie.starts_with("__Host-flora_refresh="));
    assert!(session_cookie.contains("Path=/"));
    assert!(session_cookie.contains("HttpOnly"));
    assert!(session_cookie.contains("Secure"));
    assert!(session_cookie.contains("SameSite=Strict"));
    assert!(session_cookie.contains("Max-Age="));
    assert!(!session_cookie.contains("Domain="));
    let csrf_refresh = cookie_header_value(response.headers(), "__Host-flora_csrf")
        .expect("rotated csrf cookie")
        .to_string();
    assert!(csrf_refresh.contains("Path=/"));
    assert!(csrf_refresh.contains("Secure"));
    assert!(csrf_refresh.contains("SameSite=Strict"));
    assert!(!csrf_refresh.contains("HttpOnly"));
    assert!(!csrf_refresh.contains("Domain="));
    let session = cookie_value(response.headers(), "__Host-flora_refresh").expect("session id");
    let tokens = sessions.tokens(session).expect("server-side session");
    assert_eq!(tokens.access_token, "access-token");
    assert_eq!(tokens.refresh_token, "refresh-token");
    assert_eq!(tokens.expires_at, 1_795_428_000, "expiresAt parsed");
    assert_eq!(auth.calls(), 1);
}

#[tokio::test]
async fn a_wrong_password_re_renders_with_a_fresh_token_and_is_not_replayed() {
    let (state, _, auth) = state(LoginOutcome::Rejected);
    let app = app(state);
    let (body, csrf) = get_login(&app).await;
    let token = hidden(&body, "__flora_form_token");
    let form = form_body(
        &body,
        &[("identifier", "alice@example.com"), ("password", "wrong")],
    );
    let cookie = format!("__Host-flora_csrf={csrf}");
    let response = app
        .clone()
        .oneshot(request("POST", form.clone(), Some(&cookie)))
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
    assert!(cookie_value(response.headers(), "__Host-flora_refresh").is_none());
    let rerendered = body_string(response).await;
    assert!(rerendered.contains("role=\"alert\""));
    assert!(rerendered.contains(content::LoginErrorKind::InvalidCredentials.message()));
    assert!(
        rerendered.contains("<p class=\"flora-form__error\" id=\"login-error\" role=\"alert\">"),
        "the failure summary is an addressable alert"
    );
    assert!(
        rerendered.contains(
            "name=\"identifier\" autocomplete=\"username\" required=\"\" aria-describedby=\"login-identifier-hint login-error\" aria-invalid=\"true\""
        ),
        "the rejected credentials are described and marked invalid"
    );
    assert!(
        rerendered.contains(
            "name=\"password\" autocomplete=\"current-password\" required=\"\" aria-describedby=\"login-error\" aria-invalid=\"true\""
        ),
        "the password field is described by the alert"
    );
    assert_ne!(hidden(&rerendered, "__flora_form_token"), token);

    // A replay of the consumed token answers the cached 401: the upstream is not
    // called a second time (no replay after a rejected mutation).
    let replay = app
        .clone()
        .oneshot(request("POST", form, Some(&cookie)))
        .await
        .expect("replay");
    assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);
    let replayed = body_string(replay).await;
    assert!(replayed.contains(content::LoginErrorKind::InvalidCredentials.message()));
    assert_eq!(auth.calls(), 1, "a consumed token is never forwarded again");

    // The re-rendered token is a new admission: the user can retry once with it.
    let retry = app
        .oneshot(request(
            "POST",
            form_body(
                &rerendered,
                &[("identifier", "alice@example.com"), ("password", "wrong")],
            ),
            Some(&cookie),
        ))
        .await
        .expect("retry");
    assert_eq!(retry.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(auth.calls(), 2, "the rotated token is accepted once");
}

#[tokio::test]
async fn a_two_factor_challenge_opens_the_code_field_and_completes() {
    let (state, _, _) = state(LoginOutcome::TwoFactor);
    let app = app(state);
    let (body, csrf) = get_login(&app).await;
    let response = app
        .clone()
        .oneshot(request(
            "POST",
            form_body(
                &body,
                &[("identifier", "alice@example.com"), ("password", "secret")],
            ),
            Some(&format!("__Host-flora_csrf={csrf}")),
        ))
        .await
        .expect("challenge");
    assert_eq!(response.status(), StatusCode::OK);
    let challenge = body_string(response).await;
    assert!(challenge.contains("name=\"two_factor_code\""));
    assert!(challenge.contains("name=\"__flora_form_id\" value=\"login-two-factor\""));
    assert!(
        challenge.contains("aria-describedby=\"login-two-factor-hint\""),
        "the code field is described by its hint"
    );
    assert!(
        !challenge.contains("aria-invalid"),
        "an untouched challenge marks no field invalid"
    );
    assert!(challenge.contains("<button type=\"submit\">Подтвердить</button>"));

    let complete = app
        .oneshot(request(
            "POST",
            form_body(
                &challenge,
                &[
                    ("identifier", "alice@example.com"),
                    ("password", "secret"),
                    ("two_factor_code", "123456"),
                ],
            ),
            Some(&format!("__Host-flora_csrf={csrf}")),
        ))
        .await
        .expect("complete");
    assert_eq!(complete.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        complete
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok()),
        Some(LOGIN_SUCCESS_LOCATION)
    );
    assert!(cookie_value(complete.headers(), "__Host-flora_refresh").is_some());
}

#[tokio::test]
async fn missing_csrf_counterfeit_fields_honeypot_and_cross_origin_are_rejected() {
    let (state, _, auth) = state(success());
    let app = app(state);
    let (body, csrf) = get_login(&app).await;
    let cookie = format!("__Host-flora_csrf={csrf}");

    let no_csrf = app
        .clone()
        .oneshot(request(
            "POST",
            form_body(&body, &[("identifier", "a@b.c"), ("password", "x")]),
            None,
        ))
        .await
        .expect("no csrf");
    assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);

    let mut hostile = form_body(&body, &[("identifier", "a@b.c"), ("password", "x")]);
    hostile.push_str("&injected=1");
    let unknown_field = app
        .clone()
        .oneshot(request("POST", hostile, Some(&cookie)))
        .await
        .expect("unknown field");
    assert_eq!(unknown_field.status(), StatusCode::FORBIDDEN);

    let filled = form_body(&body, &[("identifier", "a@b.c"), ("password", "x")])
        .replace("__flora_website=", "__flora_website=bot");
    let honeypot = app
        .clone()
        .oneshot(request("POST", filled, Some(&cookie)))
        .await
        .expect("honeypot");
    assert_eq!(honeypot.status(), StatusCode::FORBIDDEN);

    let mut cross_origin = request(
        "POST",
        form_body(&body, &[("identifier", "a@b.c"), ("password", "x")]),
        Some(&cookie),
    );
    cross_origin.headers_mut().insert(
        header::ORIGIN,
        "https://evil.example".parse().expect("origin"),
    );
    let cross = app.oneshot(cross_origin).await.expect("cross origin");
    assert_eq!(cross.status(), StatusCode::FORBIDDEN);

    assert_eq!(auth.calls(), 0, "the upstream never sees a rejected form");
}

#[tokio::test]
async fn the_anonymous_limit_stops_repeated_submissions() {
    let mut policy = policy();
    policy.form_rate_limit = FormRateLimitConfig {
        per_minute: 1,
        per_day: 100,
    };
    let (state, _, _) = build_state(policy, LoginOutcome::Rejected, true);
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
async fn a_live_session_bounces_from_the_form_to_overview() {
    let (state, sessions, _) = state(success());
    let session_id = sessions.insert_new(flora_shell::SessionTokens {
        access_token: "seeded".to_string(),
        refresh_token: "seeded-refresh".to_string(),
        expires_at: flora_shell::service_jwt::unix_now() + 600,
    });
    let response = app(state)
        .oneshot(request(
            "GET",
            String::new(),
            Some(&format!("__Host-flora_refresh={session_id}")),
        ))
        .await
        .expect("get");
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        response
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok()),
        Some(content::OVERVIEW_PATH)
    );
    assert_eq!(
        response
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
}

#[tokio::test]
async fn the_no_js_form_submits_once_without_script_or_a_session_refresh() {
    let (state, _, auth) = state(success());
    let app = app(state);
    let (body, csrf) = get_login(&app).await;

    // The served document is a plain browser form: no script, no key or IME
    // handlers, native inputs. Free text keeps the browser's composition path.
    assert!(!body.contains("<script"));
    for handler in [
        " onkeydown=",
        " onkeyup=",
        " oninput=",
        " onbeforeinput=",
        " oncompositionstart=",
        " oncompositionend=",
        " onpaste=",
    ] {
        assert!(!body.contains(handler), "the SSR form installs {handler}");
    }
    assert!(!body.contains("contenteditable"));
    let identifier = body.find("id=\"login-identifier\"").expect("identifier");
    let password = body.find("id=\"login-password\"").expect("password");
    let submit = body.find("<button type=\"submit\">").expect("submit");
    assert!(
        identifier < password && password < submit,
        "the tab order follows the reading order"
    );

    let response = app
        .clone()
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
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(auth.calls(), 1, "the no-JS form reaches the auth upstream");
    assert_eq!(
        auth.refresh_calls(),
        0,
        "the anonymous login POST has no access token, so nothing is refreshed"
    );
}

#[tokio::test]
async fn a_consumed_success_token_is_not_replayed_and_issues_no_second_session() {
    let (state, _, auth) = state(success());
    let app = app(state);
    let (body, csrf) = get_login(&app).await;
    let cookie = format!("__Host-flora_csrf={csrf}");
    let form = form_body(
        &body,
        &[("identifier", "alice@example.com"), ("password", "secret")],
    );
    let first = app
        .clone()
        .oneshot(request("POST", form.clone(), Some(&cookie)))
        .await
        .expect("first");
    assert_eq!(first.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        first
            .headers()
            .get_all(header::SET_COOKIE)
            .into_iter()
            .count(),
        2
    );

    let replay = app
        .oneshot(request("POST", form, Some(&cookie)))
        .await
        .expect("replay");
    assert_eq!(replay.status(), StatusCode::SEE_OTHER, "cached outcome");
    assert_eq!(
        replay
            .headers()
            .get_all(header::SET_COOKIE)
            .into_iter()
            .count(),
        0,
        "a replay mints no second session"
    );
    assert_eq!(
        replay
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    assert_eq!(
        auth.calls(),
        1,
        "a consumed token never reaches the upstream"
    );
}

#[tokio::test]
async fn a_live_session_post_is_bounced_without_refresh_or_upstream() {
    let (state, sessions, auth) = state(success());
    let session_id = sessions.insert_new(flora_shell::SessionTokens {
        access_token: "seeded".to_string(),
        refresh_token: "seeded-refresh".to_string(),
        expires_at: flora_shell::service_jwt::unix_now() + 600,
    });
    let response = app(state)
        .oneshot(request(
            "POST",
            "identifier=alice%40example.com&password=secret".to_string(),
            Some(&format!("__Host-flora_refresh={session_id}")),
        ))
        .await
        .expect("post");
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        response
            .headers()
            .get(header::LOCATION)
            .and_then(|value| value.to_str().ok()),
        Some(content::OVERVIEW_PATH)
    );
    assert_eq!(
        auth.calls(),
        0,
        "a signed-in POST never reaches the upstream"
    );
    assert_eq!(
        auth.refresh_calls(),
        0,
        "the signed-in login POST is not an authenticated mutation"
    );
}

#[tokio::test]
async fn a_shell_without_an_auth_upstream_or_form_runtime_fails_closed() {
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
