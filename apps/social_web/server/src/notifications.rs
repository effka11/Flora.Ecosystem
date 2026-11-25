#![forbid(unsafe_code)]
//! `/notifications` shell page and its data plane (`P6-2m`).
//!
//! The page is SSR-only: the rows come from the inbox upstream through the
//! shell-held access token and are per-user data, not route data the client
//! entry could re-render from `data-flora-payload`. The same module owns:
//!
//! - `GET /notifications` — the authenticated page;
//! - `GET /api/notifications` — the same-origin refresh the live script calls
//!   after an inbox signal on `GET /api/events`;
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
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use data_encoding::{BASE64, HEXLOWER};
use flora_client_api_contracts::NotificationsPageDto;
use flora_shell::epoch_check::ShellState;
use flora_shell::headers::is_same_origin_request;
use flora_shell::notifications_upstream::{NotificationsOutcome, NotificationsUpstream};
use flora_shell::render::{COOKIE_VARY, ERROR_CACHE_CONTROL, PRIVATE_CACHE_CONTROL};
use flora_shell::session_guard::{self, AccessTokenOutcome};
use render_contracts::HeadTag;
use sha2::{Digest, Sha256, Sha384};
use social_web_view::content::{ErrorKind, NotificationRow, NotificationsRender, Route};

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
    let Ok(session) = page_session(&state, &headers) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return redirect_to_login();
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return redirect_to_login();
    };
    let page_locale = locale(&headers);
    let outcome = read_inbox(&state, &notifications, &session_id).await;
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
    headers: HeaderMap,
) -> Response {
    let Some(notifications) = state.notifications.clone() else {
        return not_found();
    };
    if !is_same_origin_request(&state.policy, &headers) {
        return error_response(StatusCode::FORBIDDEN, "refresh is not same-origin");
    }
    if !state.notifications_rate.allow(addr.ip()) {
        let mut response = error_response(StatusCode::TOO_MANY_REQUESTS, "refresh rate limit");
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        return response;
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return error_response(StatusCode::UNAUTHORIZED, "session cookie is missing");
    };
    match read_inbox(&state, &notifications, &session_id).await {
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
) -> InboxRead {
    match session_guard::access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => match notifications.page(&token).await {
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

    const SESSION: &str = "__Host-flora_refresh=session-1";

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
        }
        let state = state(None).with_notifications(Arc::new(Empty));
        let response = app_with(RouteFlags::all())
            .with_state(state)
            .oneshot(get("/notifications", Some(SESSION), false))
            .await
            .expect("notifications");
        assert_eq!(response.status(), StatusCode::OK);
        let html = body_text(response).await;
        assert!(html.contains("No notifications yet."));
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
            "textContent",
            "credentials: \"same-origin\"",
            "cache: \"no-store\"",
            "notification_removed",
            "resync",
        ] {
            assert!(LIVE_SCRIPT.contains(needle), "{needle}");
        }
        for forbidden in ["innerHTML", "document.write", "eval(", "new Function"] {
            assert!(!LIVE_SCRIPT.contains(forbidden), "{forbidden}");
        }
        assert!(script_integrity().starts_with("sha384-"));
    }
}
