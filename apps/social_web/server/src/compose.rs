#![forbid(unsafe_code)]
//! Tier 1 `/feed/compose`: authenticated no-JS composer (P6-1 closure).
//!
//! The page is SSR-only: the form carries a single-use token and is bound to the
//! shell session, so it never enters a hydration payload. The shell stays the
//! single browser edge: the post text travels to `flora-api` through
//! [`flora_shell::ContentUpstream`] with the server-side access token, never
//! from the browser.
//!
//! The submission order is the P0-D11 contract used by `/login` and `/settings`:
//! same-origin → form rate limit → token verify → request/timing verify →
//! idempotency lookup → atomic consume → upstream execute → store result.

use std::net::SocketAddr;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_client_api_contracts::CreatePostRequest;
use flora_client_api_contracts::generated::CreatePostRequestContent;
use flora_shell::form_token::{FormAdmission, FormTokenBinding, FormTokenRequest};
use flora_shell::no_js_form::{
    FORM_TOKEN_FIELD, FormFieldKind, FormFieldSpec, FormRejection, FormSchema, submitted_field,
    verify_submission_request, verify_submission_timing,
};
use flora_shell::render::{
    COOKIE_VARY, ERROR_CACHE_CONTROL, PRIVATE_CACHE_CONTROL, render_response_with_body,
};
use flora_shell::{
    AccessTokenOutcome, CreatePostOutcome, FormRateDecision, ShellState, access_token,
    issue_form_token, verify_form_token,
};
use social_web_view::content::{
    COMPOSE_HREF, COMPOSE_MAX_CHARS, ComposeErrorKind, ComposeRender, ComposeSurface, PageData,
    Route, Theme, resolve,
};
use social_web_view::hydration::HydrationAttributes;
use social_web_view::i18n::Locale;

use crate::routes::{PageSession, locale, page_session, redirect_to_login, session_cookie};
use crate::view;

/// Same-origin action of the composer form.
pub const COMPOSE_ACTION: &str = COMPOSE_HREF;
/// Route scope bound into the composer form token.
pub const COMPOSE_ROUTE_SCOPE: &str = "compose";
/// Form id of the composer.
pub const COMPOSE_FORM_ID: &str = "feed-compose";
/// Idempotency action of the composer form.
const COMPOSE_ACTION_ID: &str = "compose";

const CREATED_DIGEST: &str = "compose:redirect:/feed";
const LOGIN_DIGEST: &str = "compose:redirect:/login";
const REJECTED_DIGEST: &str = "compose:rejected";
const UNAVAILABLE_DIGEST: &str = "compose:unavailable";

/// GET `/feed/compose`.
pub async fn show(
    State(state): State<ShellState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    show_with_surface(state, headers, ComposeSurface::FeedCompose, query).await
}

/// GET `/compose`: the same composer form under the `compose` layout surface.
pub async fn show_alias(
    State(state): State<ShellState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    show_with_surface(state, headers, ComposeSurface::Compose, query).await
}

async fn show_with_surface(
    state: ShellState,
    headers: HeaderMap,
    surface: ComposeSurface,
    query: Option<String>,
) -> Response {
    let page_locale = locale(&headers);
    let Ok(session) = page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return redirect_to_login();
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return redirect_to_login();
    };
    let mode = parse_compose_mode(query.as_deref()).unwrap_or_default();
    render_with_surface(
        &state,
        &session,
        &session_id,
        page_locale,
        None,
        "",
        StatusCode::OK,
        surface,
        &mode,
    )
}

/// POST `/feed/compose`.
pub async fn submit(
    State(state): State<ShellState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let page_locale = locale(&headers);
    let Ok(session) = page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return redirect_to_login();
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return redirect_to_login();
    };
    let (Some(content), Some(forms)) = (state.content.clone(), state.forms.clone()) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };

    let now = flora_shell::service_jwt::unix_now();
    if !flora_shell::headers::is_same_origin_request(&state.policy, &headers) {
        return render(
            &state,
            &session,
            &session_id,
            page_locale,
            Some(ComposeErrorKind::FormExpired),
            "",
            StatusCode::FORBIDDEN,
            "",
        );
    }
    let ip = flora_shell::headers::client_ip(&headers, client.ip());
    match forms.check_rate(ip, COMPOSE_ACTION_ID, now).await {
        FormRateDecision::Allow => {}
        FormRateDecision::Limited {
            retry_after_seconds,
        } => {
            let mut response = render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(ComposeErrorKind::RateLimited),
                "",
                StatusCode::TOO_MANY_REQUESTS,
                "",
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
                Some(ComposeErrorKind::Unavailable),
                "",
                StatusCode::SERVICE_UNAVAILABLE,
                "",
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
                Some(ComposeErrorKind::FormExpired),
                "",
                StatusCode::FORBIDDEN,
                "",
            );
        }
    };
    let Some((schema, token)) = verified_form(&state, &raw_token, now, &session_id) else {
        return render(
            &state,
            &session,
            &session_id,
            page_locale,
            Some(ComposeErrorKind::FormExpired),
            "",
            StatusCode::FORBIDDEN,
            "",
        );
    };
    let fields = match verify_submission_request(&state.policy, &schema, &token, &headers, &body) {
        Ok(fields) => fields.fields,
        Err(rejection) => {
            return form_rejection_response(&state, &session, &session_id, page_locale, &rejection);
        }
    };
    let mode = fields
        .get("mode")
        .and_then(|value| normalize_compose_mode(value))
        .unwrap_or_default();
    if verify_submission_timing(&token, now, state.policy.form_min_fill_seconds).is_err() {
        return render(
            &state,
            &session,
            &session_id,
            page_locale,
            Some(ComposeErrorKind::FormExpired),
            "",
            StatusCode::FORBIDDEN,
            &mode,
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
                Some(ComposeErrorKind::Unavailable),
                "",
                error.status(),
                &mode,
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
                &mode,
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
                Some(ComposeErrorKind::Unavailable),
                "",
                StatusCode::CONFLICT,
                &mode,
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
                Some(ComposeErrorKind::FormExpired),
                "",
                policy.status(),
                &mode,
            );
        }
    };

    let draft = fields.get("content").map_or("", String::as_str);
    let trimmed = draft.trim();
    if trimmed.is_empty() {
        let _ = forms
            .complete(
                &handle,
                StatusCode::BAD_REQUEST.as_u16(),
                REJECTED_DIGEST,
                now,
            )
            .await;
        return render(
            &state,
            &session,
            &session_id,
            page_locale,
            Some(ComposeErrorKind::Empty),
            draft,
            StatusCode::BAD_REQUEST,
            &mode,
        );
    }
    if trimmed.chars().count() > COMPOSE_MAX_CHARS {
        let _ = forms
            .complete(
                &handle,
                StatusCode::BAD_REQUEST.as_u16(),
                REJECTED_DIGEST,
                now,
            )
            .await;
        return render(
            &state,
            &session,
            &session_id,
            page_locale,
            Some(ComposeErrorKind::TooLong),
            draft,
            StatusCode::BAD_REQUEST,
            &mode,
        );
    }
    let Ok(text) = CreatePostRequestContent::try_from(trimmed) else {
        let _ = forms
            .complete(
                &handle,
                StatusCode::BAD_REQUEST.as_u16(),
                REJECTED_DIGEST,
                now,
            )
            .await;
        return render(
            &state,
            &session,
            &session_id,
            page_locale,
            Some(ComposeErrorKind::TooLong),
            draft,
            StatusCode::BAD_REQUEST,
            &mode,
        );
    };

    let mutation = match access_token(&state, &session_id).await {
        AccessTokenOutcome::Token(access_token) => {
            let request = CreatePostRequest {
                community_id: community_id_from_mode(&mode),
                content: Some(text),
            };
            match content.create_post(&access_token, &request).await {
                Ok(CreatePostOutcome::Created(_)) => Mutation::Created,
                Ok(CreatePostOutcome::Rejected { status: 403 | 409 }) => {
                    Mutation::Rejected(ComposeErrorKind::Forbidden, StatusCode::FORBIDDEN)
                }
                Ok(CreatePostOutcome::Rejected { .. }) => {
                    Mutation::Rejected(ComposeErrorKind::Rejected, StatusCode::BAD_REQUEST)
                }
                Ok(CreatePostOutcome::Unauthenticated) => Mutation::Unauthenticated,
                Ok(CreatePostOutcome::Unavailable) | Err(_) => Mutation::Unavailable,
            }
        }
        AccessTokenOutcome::Unauthenticated => Mutation::Unauthenticated,
        AccessTokenOutcome::Unavailable => Mutation::Unavailable,
    };

    match mutation {
        Mutation::Created => {
            let _ = forms
                .complete(&handle, StatusCode::SEE_OTHER.as_u16(), CREATED_DIGEST, now)
                .await;
            redirect_to_feed()
        }
        Mutation::Rejected(error, status) => {
            let _ = forms
                .complete(&handle, status.as_u16(), REJECTED_DIGEST, now)
                .await;
            render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(error),
                draft,
                status,
                &mode,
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
                Some(ComposeErrorKind::Unavailable),
                draft,
                StatusCode::SERVICE_UNAVAILABLE,
                &mode,
            )
        }
    }
}

/// One composer mutation result; the post text never enters `Debug`.
enum Mutation {
    Created,
    Rejected(ComposeErrorKind, StatusCode),
    Unauthenticated,
    Unavailable,
}

fn verified_form(
    state: &ShellState,
    raw_token: &str,
    now: i64,
    session_id: &str,
) -> Option<(FormSchema, flora_shell::VerifiedFormToken)> {
    let schema = schema();
    let binding = binding(state, &schema, session_id);
    verify_form_token(&state.keys, raw_token, now, &binding)
        .ok()
        .map(|token| (schema, token))
}

fn schema() -> FormSchema {
    FormSchema::new(
        COMPOSE_FORM_ID,
        COMPOSE_ROUTE_SCOPE,
        COMPOSE_ACTION,
        vec![
            FormFieldSpec::new("content", FormFieldKind::TextArea, true),
            // The community scope is optional UI state, not a shell-owned
            // constant: the shell validates and normalizes it before use.
            FormFieldSpec::new("mode", FormFieldKind::Text, false),
        ],
    )
}

fn binding(state: &ShellState, schema: &FormSchema, session_id: &str) -> FormTokenBinding {
    FormTokenBinding {
        form_id: schema.form_id.clone(),
        route_scope: COMPOSE_ROUTE_SCOPE.to_string(),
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
    mode: &str,
) -> Response {
    match StatusCode::from_u16(status) {
        Ok(StatusCode::SEE_OTHER) if digest == CREATED_DIGEST => redirect_to_feed(),
        Ok(StatusCode::SEE_OTHER) if digest == LOGIN_DIGEST => redirect_to_login(),
        Ok(StatusCode::BAD_REQUEST) => render(
            state,
            session,
            session_id,
            page_locale,
            Some(ComposeErrorKind::Rejected),
            "",
            StatusCode::BAD_REQUEST,
            mode,
        ),
        Ok(StatusCode::SERVICE_UNAVAILABLE) => render(
            state,
            session,
            session_id,
            page_locale,
            Some(ComposeErrorKind::Unavailable),
            "",
            StatusCode::SERVICE_UNAVAILABLE,
            mode,
        ),
        _ => redirect_to_login(),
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
        Some(ComposeErrorKind::FormExpired),
        "",
        rejection.status(),
        "",
    )
}

fn redirect_to_feed() -> Response {
    let mut response = StatusCode::SEE_OTHER.into_response();
    response
        .headers_mut()
        .insert(header::LOCATION, HeaderValue::from_static("/feed"));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
        .headers_mut()
        .insert(header::VARY, HeaderValue::from_static(COOKIE_VARY));
    response
}

/// Prefix of a compose mode bound to a community draft scope.
const COMPOSE_COMMUNITY_MODE_PREFIX: &str = "community:";

/// Parses `?mode=community:<uuid>` into the canonical mode echoed in the form.
fn parse_compose_mode(query: Option<&str>) -> Option<String> {
    let query = query?;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if key == "mode" {
            return normalize_compose_mode(&crate::feed_page::percent_decode(value));
        }
    }
    None
}

/// Canonical `community:<uuid>` mode; any other value is a personal post.
fn normalize_compose_mode(raw: &str) -> Option<String> {
    let community = raw
        .trim()
        .strip_prefix(COMPOSE_COMMUNITY_MODE_PREFIX)?
        .trim()
        .to_ascii_lowercase();
    is_uuid(&community).then(|| format!("{COMPOSE_COMMUNITY_MODE_PREFIX}{community}"))
}

fn community_id_from_mode(mode: &str) -> Option<String> {
    mode.strip_prefix(COMPOSE_COMMUNITY_MODE_PREFIX)
        .map(str::to_string)
}

/// Canonical UUID shape (`8-4-4-4-12` hex).
fn is_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 8 | 13 | 18 | 23) {
            if *byte != b'-' {
                return false;
            }
        } else if !byte.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn render(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    error: Option<ComposeErrorKind>,
    draft: &str,
    status: StatusCode,
    mode: &str,
) -> Response {
    render_with_surface(
        state,
        session,
        session_id,
        page_locale,
        error,
        draft,
        status,
        ComposeSurface::FeedCompose,
        mode,
    )
}

/// Renders the one composer form under the requested authored layout surface.
#[allow(clippy::too_many_arguments)]
fn render_with_surface(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    error: Option<ComposeErrorKind>,
    draft: &str,
    status: StatusCode,
    surface: ComposeSurface,
    mode: &str,
) -> Response {
    let Some(account) = &session.account else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let now = flora_shell::service_jwt::unix_now();
    let Ok((form_token, form_id)) = issue_form(state, session_id, now) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };

    let mut data = PageData::new(
        Route::Compose,
        page_locale,
        state.policy.public_origin.clone(),
        Theme::Dark,
    );
    data.account = session.account.clone();
    data.compose = Some(ComposeRender {
        surface,
        action: COMPOSE_ACTION.to_string(),
        form_id,
        form_token,
        csrf_token: account.csrf_token.clone(),
        error,
        value: draft.to_string(),
        mode: mode.to_string(),
    });
    let Ok(content) = resolve(&data) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    // The form carries a single-use token: the page must not invite hydration.
    let hydration = HydrationAttributes::ssr_only();
    let Ok(mut page) = view::page(&content) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !account.account_blocked {
        page.push_head(crate::notifications::live_script_head_tag());
    }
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

fn issue_form(state: &ShellState, session_id: &str, now: i64) -> Result<(String, String), ()> {
    let schema = schema();
    let (form_token, _) = issue_form_token(
        &state.keys,
        &FormTokenRequest {
            binding: binding(state, &schema, session_id),
            ttl_seconds: state.policy.form_token_ttl_seconds,
        },
        now,
    )
    .map_err(|_| ())?;
    Ok((form_token, schema.form_id))
}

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
    use flora_client_api_contracts::{CreatePostResponse, LoginRequest, RefreshRequest};
    use flora_shell::{
        AuthUpstream, AuthUpstreamError, ContentUpstream, ContentUpstreamError, FormFuture,
        FormRateLimitConfig, LoginOutcome, MemorySessions, RefreshOutcome, ReqwestEpochUpstream,
        ShellPolicy, UpstreamKeyRing, service_jwt::unix_now,
    };
    use tower::ServiceExt;

    use super::*;

    struct StubAuth;

    impl AuthUpstream for StubAuth {
        fn login<'a>(
            &'a self,
            _request: &'a LoginRequest,
        ) -> FormFuture<'a, Result<LoginOutcome, AuthUpstreamError>> {
            Box::pin(async { Ok(LoginOutcome::Unavailable) })
        }

        fn refresh<'a>(
            &'a self,
            _request: &'a RefreshRequest,
        ) -> FormFuture<'a, Result<RefreshOutcome, AuthUpstreamError>> {
            Box::pin(async { Ok(RefreshOutcome::Rejected) })
        }

        fn logout<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> FormFuture<'a, Result<(), AuthUpstreamError>> {
            Box::pin(async { Ok(()) })
        }
    }

    struct StubContent {
        outcome: CreatePostOutcome,
        calls: AtomicU32,
        last_content: std::sync::Mutex<Option<String>>,
        last_community: std::sync::Mutex<Option<String>>,
    }

    impl StubContent {
        fn new(outcome: CreatePostOutcome) -> Arc<Self> {
            Arc::new(Self {
                outcome,
                calls: AtomicU32::new(0),
                last_content: std::sync::Mutex::new(None),
                last_community: std::sync::Mutex::new(None),
            })
        }
    }

    impl ContentUpstream for StubContent {
        fn create_post<'a>(
            &'a self,
            _access_token: &'a str,
            request: &'a CreatePostRequest,
        ) -> FormFuture<'a, Result<CreatePostOutcome, ContentUpstreamError>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            *self.last_content.lock().expect("content lock") =
                request.content.as_ref().map(|value| value.to_string());
            *self.last_community.lock().expect("community lock") = request.community_id.clone();
            let outcome = self.outcome.clone();
            Box::pin(async move { Ok(outcome) })
        }
    }

    fn policy() -> ShellPolicy {
        let mut policy = ShellPolicy::social();
        policy.form_min_fill_seconds = 0;
        policy
    }

    fn state(content: Arc<StubContent>) -> (ShellState, Arc<MemorySessions>) {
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
        let forms = flora_shell::memory_form_runtime(FormRateLimitConfig {
            per_minute: 100,
            per_day: 1000,
        })
        .expect("forms");
        let auth = Arc::new(StubAuth);
        let state = ShellState::new(policy(), sessions.clone(), upstream, keys)
            .with_auth(auth)
            .with_content(content)
            .with_forms(forms);
        (state, sessions)
    }

    fn app(state: ShellState) -> Router {
        Router::new()
            .route(COMPOSE_ACTION, get(show).post(submit))
            .with_state(state)
            .layer(Extension(ConnectInfo(SocketAddr::from((
                Ipv4Addr::new(127, 0, 0, 1),
                1234,
            )))))
    }

    const TEST_COOKIE: &str = "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-value";

    fn get_request(cookie: Option<&str>) -> Request<Body> {
        let mut builder = Request::builder()
            .uri(COMPOSE_ACTION)
            .header(header::ACCEPT_LANGUAGE, "en");
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        builder.body(Body::empty()).expect("request")
    }

    fn get_request_query(query: &str, cookie: Option<&str>) -> Request<Body> {
        let mut builder = Request::builder()
            .uri(format!("{COMPOSE_ACTION}?{query}"))
            .header(header::ACCEPT_LANGUAGE, "en");
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        builder.body(Body::empty()).expect("request")
    }

    fn post(body: String, cookie: &str) -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri(COMPOSE_ACTION)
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

    fn form_body(token: &str, csrf: &str, content: &str) -> String {
        [
            ("__flora_form_id", COMPOSE_FORM_ID.to_string()),
            ("__flora_form_token", token.to_string()),
            ("__flora_csrf", csrf.to_string()),
            ("__flora_website", String::new()),
            ("content", content.to_string()),
        ]
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("&")
    }

    fn form_body_with_mode(token: &str, csrf: &str, content: &str, mode: &str) -> String {
        format!("{}&mode={mode}", form_body(token, csrf, content))
    }

    async fn body_string(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        String::from_utf8(bytes.to_vec()).expect("utf8")
    }

    fn created() -> CreatePostOutcome {
        CreatePostOutcome::Created(CreatePostResponse {
            post_uuid: "8e3f8f7c-3a0f-4c12-9d6f-3a8a4f2b1c9d".to_string(),
            content: "hello".try_into().expect("content"),
            created_at: "2026-11-23T10:00:00Z".to_string(),
        })
    }

    #[tokio::test]
    async fn the_composer_requires_a_live_session() {
        let (state, _) = state(StubContent::new(created()));
        let response = app(state)
            .oneshot(get_request(None))
            .await
            .expect("anonymous compose");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
    }

    #[tokio::test]
    async fn the_page_is_private_ssr_only_and_renders_one_form() {
        let (state, _) = state(StubContent::new(created()));
        let response = app(state)
            .oneshot(get_request(Some(TEST_COOKIE)))
            .await
            .expect("compose");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(PRIVATE_CACHE_CONTROL)
        );
        assert_eq!(header_value(&response, header::VARY), Some(COOKIE_VARY));
        let body = body_string(response).await;
        assert!(body.contains("action=\"/feed/compose\""));
        assert!(body.contains("<textarea"));
        assert!(body.contains("name=\"content\""));
        assert!(body.contains("maxlength=\"5000\""));
        assert!(body.contains("name=\"__flora_form_token\""));
        assert!(body.contains("name=\"__flora_csrf\""));
        assert!(!body.contains("data-flora-payload"));
        let pinned = format!(
            "<script src=\"{}\" integrity=\"{}\" defer></script>",
            crate::notifications::LIVE_SCRIPT_PATH,
            crate::notifications::script_integrity()
        );
        assert!(body.contains(&pinned), "the live badge script is linked");
        assert!(
            !body.replace(&pinned, "").contains("<script"),
            "no inline script"
        );
    }

    #[tokio::test]
    async fn a_valid_submission_reaches_the_upstream_once_and_redirects_to_the_feed() {
        let content = StubContent::new(created());
        let (state, _) = state(content.clone());
        let app = app(state);
        let page = body_string(
            app.clone()
                .oneshot(get_request(Some(TEST_COOKIE)))
                .await
                .expect("page"),
        )
        .await;
        let token = hidden(&page, "__flora_form_token");
        let csrf = hidden(&page, "__flora_csrf");
        let response = app
            .oneshot(post(
                form_body(&token, &csrf, "  Hello Flora  "),
                TEST_COOKIE,
            ))
            .await
            .expect("submit");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/feed"));
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("no-store")
        );
        assert_eq!(content.calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            content
                .last_content
                .lock()
                .expect("content lock")
                .as_deref(),
            Some("Hello Flora")
        );
    }

    #[tokio::test]
    async fn an_empty_submission_is_rejected_before_the_upstream() {
        let content = StubContent::new(created());
        let (state, _) = state(content.clone());
        let app = app(state);
        let page = body_string(
            app.clone()
                .oneshot(get_request(Some(TEST_COOKIE)))
                .await
                .expect("page"),
        )
        .await;
        let token = hidden(&page, "__flora_form_token");
        let csrf = hidden(&page, "__flora_csrf");
        let response = app
            .oneshot(post(form_body(&token, &csrf, "   "), TEST_COOKIE))
            .await
            .expect("submit");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(ERROR_CACHE_CONTROL)
        );
        assert_eq!(content.calls.load(Ordering::SeqCst), 0);
        let body = body_string(response).await;
        assert!(body.contains("role=\"alert\""));
        assert!(body.contains("Write something before publishing."));
    }

    #[tokio::test]
    async fn an_unauthenticated_upstream_response_drops_the_shell_session() {
        let content = StubContent::new(CreatePostOutcome::Unauthenticated);
        let (state, sessions) = state(content);
        let app = app(state);
        let page = body_string(
            app.clone()
                .oneshot(get_request(Some(TEST_COOKIE)))
                .await
                .expect("page"),
        )
        .await;
        let token = hidden(&page, "__flora_form_token");
        let csrf = hidden(&page, "__flora_csrf");
        let response = app
            .oneshot(post(form_body(&token, &csrf, "hello"), TEST_COOKIE))
            .await
            .expect("submit");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
        assert!(sessions.tokens("session-1").is_none());
    }

    #[tokio::test]
    async fn a_rejected_upstream_write_returns_the_draft_with_an_error() {
        let content = StubContent::new(CreatePostOutcome::Rejected { status: 403 });
        let (state, _) = state(content);
        let app = app(state);
        let page = body_string(
            app.clone()
                .oneshot(get_request(Some(TEST_COOKIE)))
                .await
                .expect("page"),
        )
        .await;
        let token = hidden(&page, "__flora_form_token");
        let csrf = hidden(&page, "__flora_csrf");
        let response = app
            .oneshot(post(form_body(&token, &csrf, "hello"), TEST_COOKIE))
            .await
            .expect("submit");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let body = body_string(response).await;
        assert!(body.contains("role=\"alert\""));
        assert!(body.contains("hello"));
    }

    #[tokio::test]
    async fn a_community_mode_renders_a_hidden_mode_and_posts_it_as_community_id() {
        let content = StubContent::new(created());
        let (state, _) = state(content.clone());
        let app = app(state);
        let community_id = "8e3f8f7c-3a0f-4c12-9d6f-3a8a4f2b1c9d";
        let mode = format!("community:{community_id}");
        let page = body_string(
            app.clone()
                .oneshot(get_request_query(
                    &format!("mode={mode}"),
                    Some(TEST_COOKIE),
                ))
                .await
                .expect("page"),
        )
        .await;
        assert_eq!(hidden(&page, "mode"), mode);
        let token = hidden(&page, "__flora_form_token");
        let csrf = hidden(&page, "__flora_csrf");
        let response = app
            .oneshot(post(
                form_body_with_mode(&token, &csrf, "Community hello", &mode),
                TEST_COOKIE,
            ))
            .await
            .expect("submit");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/feed"));
        assert_eq!(content.calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            content
                .last_community
                .lock()
                .expect("community lock")
                .as_deref(),
            Some(community_id)
        );
    }

    #[tokio::test]
    async fn an_invalid_community_mode_is_ignored_and_never_selects_a_community() {
        let content = StubContent::new(created());
        let (state, _) = state(content.clone());
        let app = app(state);
        let page = body_string(
            app.clone()
                .oneshot(get_request_query(
                    "mode=community:not-a-uuid",
                    Some(TEST_COOKIE),
                ))
                .await
                .expect("page"),
        )
        .await;
        assert!(!page.contains("name=\"mode\""));
        let token = hidden(&page, "__flora_form_token");
        let csrf = hidden(&page, "__flora_csrf");
        let response = app
            .oneshot(post(
                form_body_with_mode(&token, &csrf, "Personal hello", "community:not-a-uuid"),
                TEST_COOKIE,
            ))
            .await
            .expect("submit");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(content.calls.load(Ordering::SeqCst), 1);
        assert!(
            content
                .last_community
                .lock()
                .expect("community lock")
                .is_none()
        );
    }
}
