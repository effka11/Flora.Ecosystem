#![forbid(unsafe_code)]
//! `/notifications` shell page and its data plane (`P6-2m`).
//!
//! The page is SSR-only: the rows come from the inbox upstream through the
//! shell-held access token and are per-user data, not route data the client
//! entry could re-render from `data-flora-payload`. The same module owns:
//!
//! - `GET /notifications` — the authenticated page;
//! - `GET /api/notifications?category=&search=` — the same-origin refresh the
//!   live script calls after an inbox signal on `GET /api/events` and when the
//!   viewer switches a tab or searches;
//! - `POST /api/notifications/read-all`, `POST /api/notifications/{uuid}/read`
//!   and `DELETE /api/notifications/all` — same-origin, CSRF-checked inbox
//!   mutations driven by the live script (row click, clear-all, open mark-all);
//! - the shell-owned live script, pinned by SRI like the `/messages` opener.
//!
//! Fail closed: an unconfigured upstream unmounts the page, an anonymous or
//! dead session is a `303` to the form (page) or `401` (refresh), and an
//! unavailable upstream renders a localized retry page instead of an empty
//! inbox.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::LazyLock;

use axum::body::Body;
use axum::extract::rejection::QueryRejection;
use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use data_encoding::{BASE64, HEXLOWER};
use flora_client_api_contracts::NotificationsPageDto;
use flora_shell::csrf;
use flora_shell::epoch_check::ShellState;
use flora_shell::headers::is_same_origin_request;
use flora_shell::notifications_upstream::{
    NotificationsActionOutcome, NotificationsCategory, NotificationsOutcome, NotificationsQuery,
    NotificationsUpstream, NotificationsUpstreamError, valid_notification_uuid,
    valid_notifications_search,
};
use flora_shell::render::{COOKIE_VARY, ERROR_CACHE_CONTROL, PRIVATE_CACHE_CONTROL};
use flora_shell::session_guard::{self, AccessTokenOutcome};
use render_contracts::HeadTag;
use serde::Deserialize;
use sha2::{Digest, Sha256, Sha384};
use social_web_view::content::{
    ErrorKind, NotificationKind, NotificationRow, NotificationsRender, Route,
};

use crate::routes::{locale, page_data, page_session, redirect_to_login, respond, session_cookie};

/// Same-origin path of the live-refresh script.
pub const LIVE_SCRIPT_PATH: &str = "/flora-shell/notifications_live.js";

/// Live-refresh script source, pinned by SRI from these exact bytes.
pub const LIVE_SCRIPT: &str = include_str!("notifications_live.js");

/// Live script content type.
pub const LIVE_SCRIPT_CONTENT_TYPE: &str = "text/javascript; charset=utf-8";

/// `Cache-Control` on the live script: revalidate, never reuse stale bytes
/// under a new integrity attribute.
pub const LIVE_SCRIPT_CACHE_CONTROL: &str = "no-cache";

/// `Retry-After` on a capped refresh, seconds.
pub const NOTIFICATIONS_RETRY_AFTER_SECONDS: u64 = 60;

struct ScriptAsset {
    etag: String,
    integrity: String,
    head_tag: HeadTag,
}

static SCRIPT_ASSET: LazyLock<ScriptAsset> = LazyLock::new(|| {
    let bytes = LIVE_SCRIPT.as_bytes();
    let etag = format!("\"{}\"", &HEXLOWER.encode(&Sha256::digest(bytes))[..16]);
    let integrity = format!("sha384-{}", BASE64.encode(&Sha384::digest(bytes)));
    let head_tag = HeadTag::script(LIVE_SCRIPT_PATH, integrity.clone())
        .expect("the notifications live script URL and integrity are static");
    ScriptAsset {
        etag,
        integrity,
        head_tag,
    }
});

/// `<script>` entry the notifications page pins in its head.
#[must_use]
pub fn live_script_head_tag() -> HeadTag {
    SCRIPT_ASSET.head_tag.clone()
}

/// Live script integrity, as pinned in the document.
#[must_use]
pub fn script_integrity() -> &'static str {
    &SCRIPT_ASSET.integrity
}

/// GET `/notifications`: SSR inbox for a signed-in browser.
pub async fn show(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    // An unconfigured upstream would render an empty inbox; the page is not
    // mounted at all instead (fail closed, like the chat opener without a
    // messaging origin).
    let Some(notifications) = state.notifications.clone() else {
        return not_found();
    };
    let Ok(session) = page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return redirect_to_login();
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return redirect_to_login();
    };
    let page_locale = locale(&headers);
    let outcome = read_inbox(
        &state,
        &notifications,
        &session_id,
        &NotificationsQuery::default(),
    )
    .await;
    match outcome {
        InboxRead::Loaded(page) => {
            let mut data = page_data(&session, &state, Route::Notifications, page_locale);
            data.notifications = Some(NotificationsRender {
                items: page
                    .items
                    .iter()
                    .map(|item| NotificationRow {
                        uuid: item.notification_uuid.clone(),
                        text: item.text.clone(),
                        is_read: item.is_read,
                        kind: NotificationKind::from_wire(&item.type_),
                        created_at: item.created_at.clone(),
                    })
                    .collect(),
                unread: page.unread_count,
            });
            respond(data, &session, &state, StatusCode::OK)
        }
        InboxRead::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            redirect_to_login()
        }
        // A transient upstream failure keeps the session: the retry page links
        // back to the same route, and the live script is not linked.
        InboxRead::Unavailable => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::NotificationsUnavailable,
                },
                page_locale,
            );
            respond(data, &session, &state, StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

/// GET `/api/notifications`: the same-origin refresh used by the live script.
///
/// The session cookie is the only credential; the response is `private,
/// no-store`, varies on the cookie and carries no CORS headers, so a
/// cross-origin page can neither read it nor reuse a cached copy.
pub async fn data(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    query: Result<Query<NotificationsDataQuery>, QueryRejection>,
    headers: HeaderMap,
) -> Response {
    let Some(notifications) = state.notifications.clone() else {
        return not_found();
    };
    if !is_same_origin_request(&state.policy, &headers) {
        return error_response(StatusCode::FORBIDDEN, "refresh is not same-origin");
    }
    if !state
        .notifications_rate
        .allow(flora_shell::headers::client_ip(&headers, addr.ip()))
    {
        let mut response = error_response(StatusCode::TOO_MANY_REQUESTS, "refresh rate limit");
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        return response;
    }
    let Ok(Query(query)) = query else {
        return error_response(StatusCode::BAD_REQUEST, "invalid notifications query");
    };
    let Ok(query) = parse_data_query(&query) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid notifications query");
    };
    let Some(session_id) = session_cookie(&state, &headers) else {
        return error_response(StatusCode::UNAUTHORIZED, "session cookie is missing");
    };
    match read_inbox(&state, &notifications, &session_id, &query).await {
        InboxRead::Loaded(page) => json_response(StatusCode::OK, &page),
        InboxRead::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            error_response(StatusCode::UNAUTHORIZED, "session is not active")
        }
        InboxRead::Unavailable => error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "notification inbox is unavailable",
        ),
    }
}

/// Query of `GET /api/notifications` (`category`, `search`).
#[derive(Debug, Deserialize)]
pub struct NotificationsDataQuery {
    category: Option<String>,
    search: Option<String>,
}

/// Validates the raw data-plane query and sanitizes it into the upstream query.
fn parse_data_query(raw: &NotificationsDataQuery) -> Result<NotificationsQuery, ()> {
    if let Some(category) = raw
        .category
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        && NotificationsCategory::parse(category).is_none()
        && !category.eq_ignore_ascii_case("all")
    {
        return Err(());
    }
    if let Some(search) = raw
        .search
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        && !valid_notifications_search(search)
    {
        return Err(());
    }
    Ok(NotificationsQuery::from_raw(
        raw.category.as_deref(),
        raw.search.as_deref(),
    ))
}

/// One authorized inbox mutation against the upstream.
struct ActionGuard {
    notifications: Arc<dyn NotificationsUpstream>,
    access_token: String,
    session_id: String,
}

/// Shared guard for inbox mutations: same-origin, double-submit CSRF, rate
/// limit and a live shell session with a refreshed access token.
async fn authorize_action(
    state: &ShellState,
    addr: SocketAddr,
    headers: &HeaderMap,
) -> Result<ActionGuard, Response> {
    let Some(notifications) = state.notifications.clone() else {
        return Err(not_found());
    };
    if !is_same_origin_request(&state.policy, headers) {
        return Err(error_response(
            StatusCode::FORBIDDEN,
            "mutation is not same-origin",
        ));
    }
    if let Err(error) = csrf::verify(&state.policy, headers) {
        return Err(error_response(
            StatusCode::FORBIDDEN,
            &format!("csrf: {error}"),
        ));
    }
    if !state
        .notifications_rate
        .allow(flora_shell::headers::client_ip(headers, addr.ip()))
    {
        let mut response = error_response(StatusCode::TOO_MANY_REQUESTS, "refresh rate limit");
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        return Err(response);
    }
    let Some(session_id) = session_cookie(state, headers) else {
        return Err(error_response(
            StatusCode::UNAUTHORIZED,
            "session cookie is missing",
        ));
    };
    let token = match session_guard::access_token(state, &session_id).await {
        AccessTokenOutcome::Token(token) => token,
        AccessTokenOutcome::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            return Err(error_response(
                StatusCode::UNAUTHORIZED,
                "session is not active",
            ));
        }
        AccessTokenOutcome::Unavailable => {
            return Err(error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "notification inbox is unavailable",
            ));
        }
    };
    Ok(ActionGuard {
        notifications,
        access_token: token,
        session_id,
    })
}

/// Maps one upstream mutation outcome into the data-plane response.
fn action_response(
    state: &ShellState,
    guard: &ActionGuard,
    outcome: Result<NotificationsActionOutcome, NotificationsUpstreamError>,
    single: bool,
) -> Response {
    match outcome {
        Ok(NotificationsActionOutcome::Done) => {
            let mut response = StatusCode::NO_CONTENT.into_response();
            apply_data_plane_headers(&mut response);
            response
        }
        Ok(NotificationsActionOutcome::NotFound) if single => {
            error_response(StatusCode::NOT_FOUND, "notification not found")
        }
        Ok(NotificationsActionOutcome::NotFound)
        | Ok(NotificationsActionOutcome::Unavailable)
        | Err(_) => error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "notification inbox is unavailable",
        ),
        Ok(NotificationsActionOutcome::Unauthenticated) => {
            state.sessions.remove_session(&guard.session_id);
            error_response(StatusCode::UNAUTHORIZED, "session is not active")
        }
    }
}

/// POST `/api/notifications/read-all`: marks the viewer's inbox read.
pub async fn mark_all_read(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let guard = match authorize_action(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let outcome = guard.notifications.mark_all_read(&guard.access_token).await;
    action_response(&state, &guard, outcome, false)
}

/// POST `/api/notifications/{notification_uuid}/read`: marks one row read.
pub async fn mark_read(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(notification_uuid): Path<String>,
    headers: HeaderMap,
) -> Response {
    let guard = match authorize_action(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    if !valid_notification_uuid(&notification_uuid) {
        return error_response(StatusCode::BAD_REQUEST, "invalid notification uuid");
    }
    let outcome = guard
        .notifications
        .mark_read(&guard.access_token, &notification_uuid)
        .await;
    action_response(&state, &guard, outcome, true)
}

/// DELETE `/api/notifications/all`: deletes the viewer's inbox.
pub async fn delete_all(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let guard = match authorize_action(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let outcome = guard.notifications.delete_all(&guard.access_token).await;
    action_response(&state, &guard, outcome, false)
}

/// One inbox read: the access-token guard and the upstream share one verdict.
enum InboxRead {
    /// Rows and counter parsed from the closed contract.
    Loaded(NotificationsPageDto),
    /// The session or the upstream token is no longer valid.
    Unauthenticated,
    /// The upstream is unhealthy, broke the contract or could not be reached.
    Unavailable,
}

async fn read_inbox(
    state: &ShellState,
    notifications: &Arc<dyn NotificationsUpstream>,
    session_id: &str,
    query: &NotificationsQuery,
) -> InboxRead {
    match session_guard::access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => match notifications.page_query(&token, query).await {
            Ok(NotificationsOutcome::Loaded(page)) => InboxRead::Loaded(page),
            Ok(NotificationsOutcome::Unauthenticated) => InboxRead::Unauthenticated,
            Ok(NotificationsOutcome::Unavailable) | Err(_) => InboxRead::Unavailable,
        },
        AccessTokenOutcome::Unauthenticated => InboxRead::Unauthenticated,
        AccessTokenOutcome::Unavailable => InboxRead::Unavailable,
    }
}

/// GET `/flora-shell/notifications_live.js`: the shell-owned live script.
pub async fn script(headers: HeaderMap) -> Response {
    let asset = &*SCRIPT_ASSET;
    let mut response = if if_none_match(&headers, &asset.etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let mut response = Response::new(Body::from(LIVE_SCRIPT));
        insert(
            &mut response,
            header::CONTENT_TYPE,
            LIVE_SCRIPT_CONTENT_TYPE,
        );
        response
    };
    insert(
        &mut response,
        header::CACHE_CONTROL,
        LIVE_SCRIPT_CACHE_CONTROL,
    );
    insert(&mut response, header::ETAG, &asset.etag);
    insert(&mut response, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    insert(
        &mut response,
        header::HeaderName::from_static("cross-origin-resource-policy"),
        "same-origin",
    );
    response
}

fn json_response(status: StatusCode, page: &NotificationsPageDto) -> Response {
    match serde_json::to_vec(page) {
        Ok(body) => {
            let mut response = Response::new(Body::from(body));
            *response.status_mut() = status;
            insert(
                &mut response,
                header::CONTENT_TYPE,
                "application/json; charset=utf-8",
            );
            apply_data_plane_headers(&mut response);
            response
        }
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn error_response(status: StatusCode, message: &str) -> Response {
    let body = serde_json::json!({ "error": message }).to_string();
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = status;
    insert(
        &mut response,
        header::CONTENT_TYPE,
        "application/json; charset=utf-8",
    );
    apply_data_plane_headers(&mut response);
    response
}

fn apply_data_plane_headers(response: &mut Response) {
    insert(response, header::CACHE_CONTROL, PRIVATE_CACHE_CONTROL);
    insert(response, header::VARY, COOKIE_VARY);
    insert(response, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
}

fn if_none_match(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.split(',').any(|candidate| candidate.trim() == etag))
}

fn insert(response: &mut Response, name: header::HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        response.headers_mut().insert(name, value);
    }
}

fn not_found() -> Response {
    let mut response = StatusCode::NOT_FOUND.into_response();
    insert(&mut response, header::CACHE_CONTROL, ERROR_CACHE_CONTROL);
    response
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::Request;
    use ed25519_dalek::SigningKey;
    use flora_client_api_contracts::NotificationItemDto;
    use flora_shell::epoch_check::BoxFuture;
    use flora_shell::notifications_upstream::NotificationsUpstreamError;
    use flora_shell::{
        MemorySessions, ReqwestEpochUpstream, SessionTokens, ShellPolicy, UpstreamKeyRing,
        service_jwt::unix_now,
    };
    use tower::ServiceExt;

    use super::*;
    use crate::routes::{RouteFlags, app_with};
    use social_web_view::content::NOTIFICATIONS_LIST_ID;

    #[derive(Clone, Copy)]
    enum Stub {
        Page,
        Unauthenticated,
        Unavailable,
    }

    struct StubNotifications(Stub);

    impl NotificationsUpstream for StubNotifications {
        fn page<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<NotificationsOutcome, NotificationsUpstreamError>> {
            let outcome = self.0;
            Box::pin(async move {
                Ok(match outcome {
                    Stub::Page => NotificationsOutcome::Loaded(page()),
                    Stub::Unauthenticated => NotificationsOutcome::Unauthenticated,
                    Stub::Unavailable => NotificationsOutcome::Unavailable,
                })
            })
        }

        fn mark_read<'a>(
            &'a self,
            _access_token: &'a str,
            _notification_uuid: &'a str,
        ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>> {
            let outcome = stub_action(self.0);
            Box::pin(async move { Ok(outcome) })
        }

        fn mark_all_read<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>> {
            let outcome = stub_action(self.0);
            Box::pin(async move { Ok(outcome) })
        }

        fn delete_all<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>> {
            let outcome = stub_action(self.0);
            Box::pin(async move { Ok(outcome) })
        }
    }

    fn stub_action(stub: Stub) -> NotificationsActionOutcome {
        match stub {
            Stub::Page => NotificationsActionOutcome::Done,
            Stub::Unauthenticated => NotificationsActionOutcome::Unauthenticated,
            Stub::Unavailable => NotificationsActionOutcome::Unavailable,
        }
    }

    /// Stub inbox that records every mutation call and answers the same outcome.
    struct ActionStub {
        outcome: NotificationsActionOutcome,
        calls: std::sync::Mutex<Vec<String>>,
    }

    impl ActionStub {
        fn new(outcome: NotificationsActionOutcome) -> Self {
            Self {
                outcome,
                calls: std::sync::Mutex::new(Vec::new()),
            }
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("action calls").clone()
        }
    }

    impl NotificationsUpstream for ActionStub {
        fn page<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<NotificationsOutcome, NotificationsUpstreamError>> {
            Box::pin(async { Ok(NotificationsOutcome::Unavailable) })
        }

        fn mark_read<'a>(
            &'a self,
            _access_token: &'a str,
            notification_uuid: &'a str,
        ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>> {
            self.calls
                .lock()
                .expect("action calls")
                .push(format!("mark_read:{notification_uuid}"));
            let outcome = self.outcome;
            Box::pin(async move { Ok(outcome) })
        }

        fn mark_all_read<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>> {
            self.calls
                .lock()
                .expect("action calls")
                .push("mark_all_read".to_string());
            let outcome = self.outcome;
            Box::pin(async move { Ok(outcome) })
        }

        fn delete_all<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>> {
            self.calls
                .lock()
                .expect("action calls")
                .push("delete_all".to_string());
            let outcome = self.outcome;
            Box::pin(async move { Ok(outcome) })
        }
    }

    /// Stub inbox that captures the exact query the shell forwards upstream.
    struct QueryInbox {
        queries: std::sync::Mutex<Vec<NotificationsQuery>>,
    }

    impl QueryInbox {
        fn new() -> Self {
            Self {
                queries: std::sync::Mutex::new(Vec::new()),
            }
        }

        fn queries(&self) -> Vec<NotificationsQuery> {
            self.queries.lock().expect("queries").clone()
        }
    }

    impl NotificationsUpstream for QueryInbox {
        fn page<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<NotificationsOutcome, NotificationsUpstreamError>> {
            Box::pin(async { Ok(NotificationsOutcome::Loaded(page())) })
        }

        fn page_query<'a>(
            &'a self,
            _access_token: &'a str,
            query: &'a NotificationsQuery,
        ) -> BoxFuture<'a, Result<NotificationsOutcome, NotificationsUpstreamError>> {
            self.queries.lock().expect("queries").push(query.clone());
            Box::pin(async { Ok(NotificationsOutcome::Loaded(page())) })
        }

        fn mark_read<'a>(
            &'a self,
            _access_token: &'a str,
            _notification_uuid: &'a str,
        ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>> {
            Box::pin(async { Ok(NotificationsActionOutcome::Done) })
        }

        fn mark_all_read<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>> {
            Box::pin(async { Ok(NotificationsActionOutcome::Done) })
        }

        fn delete_all<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>> {
            Box::pin(async { Ok(NotificationsActionOutcome::Done) })
        }
    }

    fn page() -> NotificationsPageDto {
        NotificationsPageDto {
            items: vec![
                NotificationItemDto {
                    category: "social".to_string(),
                    comment_uuid: None,
                    created_at: "2026-11-24T10:00:00Z".to_string(),
                    is_read: false,
                    notification_uuid: "44444444-4444-4444-8444-444444444444".to_string(),
                    post_uuid: Some("8e3f8f7c-3a0f-4c12-9d6f-3a8a4f2b1c9d".to_string()),
                    text: "Alice liked your post".to_string(),
                    type_: "like".to_string(),
                },
                NotificationItemDto {
                    category: "social".to_string(),
                    comment_uuid: None,
                    created_at: "2026-11-23T18:00:00Z".to_string(),
                    is_read: true,
                    notification_uuid: "77777777-7777-4777-8777-777777777777".to_string(),
                    post_uuid: None,
                    text: "Carol started following you".to_string(),
                    type_: "follow".to_string(),
                },
            ],
            unread_count: 1,
        }
    }

    fn state(stub: Option<Stub>) -> ShellState {
        let sessions = Arc::new(MemorySessions::new());
        sessions.insert_with_id(
            "session-1",
            SessionTokens {
                access_token: "access-1".to_string(),
                refresh_token: "refresh-1".to_string(),
                expires_at: unix_now() + 600,
            },
        );
        let state = ShellState::new(
            ShellPolicy::social(),
            sessions,
            Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base")),
            Arc::new(
                UpstreamKeyRing::new("kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
            ),
        );
        match stub {
            Some(stub) => state.with_notifications(Arc::new(StubNotifications(stub))),
            None => state,
        }
    }

    fn app(stub: Option<Stub>) -> axum::Router {
        app_with(RouteFlags::all()).with_state(state(stub))
    }

    fn get(uri: &str, cookie: Option<&str>, same_origin: bool) -> Request<Body> {
        let mut builder = Request::builder().uri(uri);
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        if same_origin {
            builder = builder.header("sec-fetch-site", "same-origin");
        }
        builder
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 4000))))
            .body(Body::empty())
            .expect("request")
    }

    /// Same-origin mutation request with an explicit method, cookie and CSRF header.
    fn mutation(
        method: &str,
        uri: &str,
        cookie: Option<&str>,
        csrf: Option<&str>,
        origin: bool,
    ) -> Request<Body> {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        if let Some(csrf) = csrf {
            builder = builder.header("x-flora-csrf", csrf);
        }
        if origin {
            builder = builder.header(header::ORIGIN, "https://social.flora-s.net");
        }
        builder
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 4000))))
            .body(Body::empty())
            .expect("request")
    }

    const SESSION: &str = "__Host-flora_refresh=session-1";
    const MUTATION_COOKIE: &str = "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1";

    fn header_value(response: &Response, name: header::HeaderName) -> Option<&str> {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    }

    async fn body_text(response: Response) -> String {
        let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("body");
        String::from_utf8(body.to_vec()).expect("utf8")
    }

    #[tokio::test]
    async fn anonymous_and_stale_sessions_are_sent_to_the_form() {
        for cookie in [None, Some("__Host-flora_refresh=gone")] {
            let response = app(Some(Stub::Page))
                .oneshot(get("/notifications", cookie, false))
                .await
                .expect("notifications");
            assert_eq!(response.status(), StatusCode::SEE_OTHER);
            assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
            assert_eq!(
                header_value(&response, header::CACHE_CONTROL),
                Some("no-store")
            );
        }
    }

    #[tokio::test]
    async fn the_page_is_ssr_only_and_renders_upstream_rows() {
        let response = app(Some(Stub::Page))
            .oneshot(get("/notifications", Some(SESSION), false))
            .await
            .expect("notifications");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(PRIVATE_CACHE_CONTROL)
        );
        assert_eq!(header_value(&response, header::VARY), Some(COOKIE_VARY));
        let html = body_text(response).await;
        assert!(html.contains("Alice liked your post"));
        assert!(html.contains("Carol started following you"));
        assert!(html.contains("flora-notifications__icon flora-notifications__icon--like"));
        assert!(html.contains("flora-notifications__icon flora-notifications__icon--reply"));
        assert!(html.contains("class=\"flora-notifications__body\""));
        assert!(html.contains("data-flora-unread=\"true\""));
        assert!(html.contains(NOTIFICATIONS_LIST_ID));
        assert!(html.contains("Unread: 1"));
        assert!(html.contains("notifications_live.js\" integrity=\"sha384-"));
        assert!(
            !html.contains("data-flora-payload=\""),
            "the page carries no hydration payload"
        );
        assert!(
            !html.contains("/flora-assets/"),
            "the wasm loader is not linked on the SSR-only page"
        );
        assert!(html.contains("data-flora-label-error="));
    }

    #[tokio::test]
    async fn an_empty_inbox_shows_the_empty_sentence() {
        struct Empty;
        impl NotificationsUpstream for Empty {
            fn page<'a>(
                &'a self,
                _access_token: &'a str,
            ) -> BoxFuture<'a, Result<NotificationsOutcome, NotificationsUpstreamError>>
            {
                Box::pin(async move {
                    Ok(NotificationsOutcome::Loaded(NotificationsPageDto {
                        items: Vec::new(),
                        unread_count: 0,
                    }))
                })
            }

            fn mark_read<'a>(
                &'a self,
                _access_token: &'a str,
                _notification_uuid: &'a str,
            ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>>
            {
                Box::pin(async { Ok(NotificationsActionOutcome::Unavailable) })
            }

            fn mark_all_read<'a>(
                &'a self,
                _access_token: &'a str,
            ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>>
            {
                Box::pin(async { Ok(NotificationsActionOutcome::Unavailable) })
            }

            fn delete_all<'a>(
                &'a self,
                _access_token: &'a str,
            ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>>
            {
                Box::pin(async { Ok(NotificationsActionOutcome::Unavailable) })
            }
        }
        let state = state(None).with_notifications(Arc::new(Empty));
        let response = app_with(RouteFlags::all())
            .with_state(state)
            .oneshot(get("/notifications", Some(SESSION), false))
            .await
            .expect("notifications");
        assert_eq!(response.status(), StatusCode::OK);
        let html = body_text(response).await;
        assert!(
            html.contains(
                "Пока нет уведомлений. Здесь появятся лайки, комментарии и другие события."
            )
        );
        assert!(html.contains("Стереть уведомления"));
        assert!(html.contains("Поиск по уведомлениям"));
        assert!(!html.contains("flora-notifications__item\""));
    }

    #[tokio::test]
    async fn an_unavailable_upstream_renders_a_retry_page() {
        let response = app(Some(Stub::Unavailable))
            .oneshot(get("/notifications", Some(SESSION), false))
            .await
            .expect("notifications");
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(ERROR_CACHE_CONTROL)
        );
        let html = body_text(response).await;
        assert!(html.contains("Notifications are unavailable"));
        assert!(html.contains("Try again"));
    }

    #[tokio::test]
    async fn an_unconfigured_upstream_unmounts_the_page() {
        let response = app(None)
            .oneshot(get("/notifications", Some(SESSION), false))
            .await
            .expect("notifications");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn the_refresh_route_is_same_origin_private_and_cookie_bound() {
        let response = app(Some(Stub::Page))
            .oneshot(get("/api/notifications", Some(SESSION), true))
            .await
            .expect("refresh");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(PRIVATE_CACHE_CONTROL)
        );
        assert_eq!(header_value(&response, header::VARY), Some(COOKIE_VARY));
        assert_eq!(
            header_value(&response, header::CONTENT_TYPE),
            Some("application/json; charset=utf-8")
        );
        let value: serde_json::Value =
            serde_json::from_str(&body_text(response).await).expect("json");
        assert_eq!(value["unreadCount"], serde_json::json!(1));
        assert_eq!(
            value["items"][0]["notificationUuid"],
            serde_json::json!("44444444-4444-4444-8444-444444444444")
        );
        assert_eq!(value["items"][1]["postUuid"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn the_refresh_route_rejects_cross_origin_and_missing_sessions() {
        let cross = app(Some(Stub::Page))
            .oneshot(get("/api/notifications", Some(SESSION), false))
            .await
            .expect("refresh");
        assert_eq!(cross.status(), StatusCode::FORBIDDEN);

        let anonymous = app(Some(Stub::Page))
            .oneshot(get("/api/notifications", None, true))
            .await
            .expect("refresh");
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

        let stale = app(Some(Stub::Page))
            .oneshot(get(
                "/api/notifications",
                Some("__Host-flora_refresh=gone"),
                true,
            ))
            .await
            .expect("refresh");
        assert_eq!(stale.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn upstream_auth_and_availability_failures_stay_distinct() {
        let rejected = app(Some(Stub::Unauthenticated))
            .oneshot(get("/api/notifications", Some(SESSION), true))
            .await
            .expect("refresh");
        assert_eq!(rejected.status(), StatusCode::UNAUTHORIZED);

        let unavailable = app(Some(Stub::Unavailable))
            .oneshot(get("/api/notifications", Some(SESSION), true))
            .await
            .expect("refresh");
        assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            header_value(&unavailable, header::CACHE_CONTROL),
            Some(PRIVATE_CACHE_CONTROL)
        );
    }

    #[tokio::test]
    async fn the_live_script_revalidates_by_etag_and_never_caches_stale_bytes() {
        let app = app(Some(Stub::Page));
        let first = app
            .clone()
            .oneshot(get(LIVE_SCRIPT_PATH, None, false))
            .await
            .expect("script");
        assert_eq!(first.status(), StatusCode::OK);
        assert_eq!(
            header_value(&first, header::CONTENT_TYPE),
            Some(LIVE_SCRIPT_CONTENT_TYPE)
        );
        assert_eq!(
            header_value(&first, header::CACHE_CONTROL),
            Some(LIVE_SCRIPT_CACHE_CONTROL)
        );
        assert_eq!(
            header_value(&first, header::X_CONTENT_TYPE_OPTIONS),
            Some("nosniff")
        );
        let etag = header_value(&first, header::ETAG)
            .expect("etag")
            .to_string();
        let body = body_text(first).await;
        assert!(body.contains("new window.EventSource(EVENTS_PATH)"));
        assert!(body.contains("var EVENTS_PATH = \"/api/events\""));

        let second = app
            .oneshot(
                Request::builder()
                    .uri(LIVE_SCRIPT_PATH)
                    .header(header::IF_NONE_MATCH, etag)
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("script");
        assert_eq!(second.status(), StatusCode::NOT_MODIFIED);
    }

    #[test]
    fn the_live_script_speaks_the_closed_dom_contract() {
        for needle in [
            "flora-notifications-list",
            "flora-notifications-empty",
            "flora-notifications-unread",
            "flora-notifications-status",
            "data-flora-unread-template",
            "data-flora-nav-badge",
            "data-flora-nav-icon",
            "var UNREAD_PATH = \"/api/unread\"",
            "var DATA_PATH = \"/api/notifications\"",
            "var READ_ALL_PATH = \"/api/notifications/read-all\"",
            "var CLEAR_ALL_PATH = \"/api/notifications/all\"",
            "data-flora-csrf",
            "data-flora-tab",
            "data-flora-created-at",
            "flora-notifications__time",
            "x-flora-csrf",
            "method: method",
            "flora-dash-nav__badge",
            "textContent",
            "credentials: \"same-origin\"",
            "cache: \"no-store\"",
            "notification_removed",
            "resync",
            "\"message\"",
            "\"read\"",
            "\"connected\"",
        ] {
            assert!(LIVE_SCRIPT.contains(needle), "{needle}");
        }
        for forbidden in ["innerHTML", "document.write", "eval(", "new Function"] {
            assert!(!LIVE_SCRIPT.contains(forbidden), "{forbidden}");
        }
        assert!(script_integrity().starts_with("sha384-"));
    }

    #[tokio::test]
    async fn the_read_all_action_requires_origin_csrf_and_session() {
        let stub = Arc::new(ActionStub::new(NotificationsActionOutcome::Done));
        let state = state(None).with_notifications(stub.clone());
        let app = app_with(RouteFlags::all()).with_state(state);

        let response = app
            .clone()
            .oneshot(mutation(
                "POST",
                "/api/notifications/read-all",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
            ))
            .await
            .expect("read-all");
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(PRIVATE_CACHE_CONTROL)
        );
        assert_eq!(header_value(&response, header::VARY), Some(COOKIE_VARY));
        assert_eq!(stub.calls(), vec!["mark_all_read".to_string()]);

        let no_origin = app
            .clone()
            .oneshot(mutation(
                "POST",
                "/api/notifications/read-all",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                false,
            ))
            .await
            .expect("read-all");
        assert_eq!(no_origin.status(), StatusCode::FORBIDDEN);

        let no_csrf_header = app
            .clone()
            .oneshot(mutation(
                "POST",
                "/api/notifications/read-all",
                Some(MUTATION_COOKIE),
                None,
                true,
            ))
            .await
            .expect("read-all");
        assert_eq!(no_csrf_header.status(), StatusCode::FORBIDDEN);

        let mismatched = app
            .clone()
            .oneshot(mutation(
                "POST",
                "/api/notifications/read-all",
                Some(MUTATION_COOKIE),
                Some("csrf-2"),
                true,
            ))
            .await
            .expect("read-all");
        assert_eq!(mismatched.status(), StatusCode::FORBIDDEN);

        let anonymous = app
            .oneshot(mutation(
                "POST",
                "/api/notifications/read-all",
                Some("__Host-flora_csrf=csrf-1"),
                Some("csrf-1"),
                true,
            ))
            .await
            .expect("read-all");
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            stub.calls().len(),
            1,
            "rejected mutations never reach the upstream"
        );
    }

    #[tokio::test]
    async fn a_single_mark_read_validates_the_uuid_and_maps_not_found() {
        let uuid = "44444444-4444-4444-8444-444444444444";
        let path = format!("/api/notifications/{uuid}/read");
        let done = Arc::new(ActionStub::new(NotificationsActionOutcome::Done));
        let app =
            app_with(RouteFlags::all()).with_state(state(None).with_notifications(done.clone()));
        let response = app
            .oneshot(mutation(
                "POST",
                &path,
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
            ))
            .await
            .expect("mark read");
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(done.calls(), vec![format!("mark_read:{uuid}")]);

        let missing = Arc::new(ActionStub::new(NotificationsActionOutcome::NotFound));
        let app =
            app_with(RouteFlags::all()).with_state(state(None).with_notifications(missing.clone()));
        let not_found = app
            .clone()
            .oneshot(mutation(
                "POST",
                &path,
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
            ))
            .await
            .expect("mark read");
        assert_eq!(not_found.status(), StatusCode::NOT_FOUND);

        let invalid = app
            .oneshot(mutation(
                "POST",
                "/api/notifications/not-a-uuid/read",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
            ))
            .await
            .expect("mark read");
        assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            missing.calls(),
            vec![format!("mark_read:{uuid}")],
            "an invalid uuid never reaches the upstream"
        );
    }

    #[tokio::test]
    async fn deleting_the_inbox_reaches_the_upstream_and_fails_closed() {
        let done = Arc::new(ActionStub::new(NotificationsActionOutcome::Done));
        let shell = state(None).with_notifications(done.clone());
        let app = app_with(RouteFlags::all()).with_state(shell);
        let response = app
            .oneshot(mutation(
                "DELETE",
                "/api/notifications/all",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
            ))
            .await
            .expect("delete all");
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(done.calls(), vec!["delete_all".to_string()]);

        let rejected = Arc::new(ActionStub::new(NotificationsActionOutcome::Unauthenticated));
        let shell = state(None).with_notifications(rejected);
        let app = app_with(RouteFlags::all()).with_state(shell.clone());
        let unauthorized = app
            .oneshot(mutation(
                "DELETE",
                "/api/notifications/all",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
            ))
            .await
            .expect("delete all");
        assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);
        assert!(
            shell.sessions.tokens("session-1").is_none(),
            "an upstream 401 drops the shell session"
        );

        let unavailable = Arc::new(ActionStub::new(NotificationsActionOutcome::Unavailable));
        let app =
            app_with(RouteFlags::all()).with_state(state(None).with_notifications(unavailable));
        let response = app
            .oneshot(mutation(
                "DELETE",
                "/api/notifications/all",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
            ))
            .await
            .expect("delete all");
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn the_data_plane_accepts_filters_and_rejects_malformed_queries() {
        let inbox = Arc::new(QueryInbox::new());
        let app =
            app_with(RouteFlags::all()).with_state(state(None).with_notifications(inbox.clone()));

        let filtered = app
            .clone()
            .oneshot(get(
                "/api/notifications?category=social&search=%D0%BA%D0%BE%D1%82",
                Some(SESSION),
                true,
            ))
            .await
            .expect("filtered");
        assert_eq!(filtered.status(), StatusCode::OK);
        assert_eq!(inbox.queries().len(), 1);
        assert_eq!(
            inbox.queries()[0].category,
            Some(NotificationsCategory::Social)
        );
        assert_eq!(inbox.queries()[0].search.as_deref(), Some("кот"));

        let all_categories = app
            .clone()
            .oneshot(get("/api/notifications?category=all", Some(SESSION), true))
            .await
            .expect("all");
        assert_eq!(all_categories.status(), StatusCode::OK);
        assert_eq!(inbox.queries()[1].category, None);

        let unknown_category = app
            .clone()
            .oneshot(get(
                "/api/notifications?category=music",
                Some(SESSION),
                true,
            ))
            .await
            .expect("unknown category");
        assert_eq!(unknown_category.status(), StatusCode::BAD_REQUEST);

        let control_search = app
            .clone()
            .oneshot(get("/api/notifications?search=a%0Ab", Some(SESSION), true))
            .await
            .expect("control search");
        assert_eq!(control_search.status(), StatusCode::BAD_REQUEST);

        let long = "a".repeat(101);
        let overlong = app
            .oneshot(get(
                &format!("/api/notifications?search={long}"),
                Some(SESSION),
                true,
            ))
            .await
            .expect("overlong search");
        assert_eq!(overlong.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            inbox.queries().len(),
            2,
            "rejected queries never reach the upstream"
        );
    }
}
