#![forbid(unsafe_code)]
//! Live feed-settings and hidden-feed management for `/settings`
//! (`/api/auth/me/feed-settings`, `/api/auth/me/feed/*`, unhide/undismiss).
//!
//! Reads follow the read-only proxy contract: session cookie → access token →
//! capped upstream JSON with `private, no-store`. Mutations share the live
//! action gate: same-origin → CSRF double-submit → `actions_rate` → session
//! cookie → server-side access token → content upstream. The settings patch is
//! a closed field set with allow-listed values and a bounded body; the unhide
//! and undismiss paths validate their UUID before it reaches the upstream path.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Json;
use axum::body::Body;
use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_shell::content_upstream::{ContentJsonOutcome, ContentUpstream, PostReactionOutcome};
use flora_shell::csrf;
use flora_shell::epoch_check::ShellState;
use flora_shell::headers::{client_ip, is_same_origin_request};
use flora_shell::ids::valid_uuid;
use flora_shell::render::{COOKIE_VARY, PRIVATE_CACHE_CONTROL};
use flora_shell::session_guard::{self, AccessTokenOutcome};
use serde::Deserialize;

use crate::routes::session_cookie;

/// Maximum body accepted by the feed-settings PATCH (six short fields).
pub const FEED_SETTINGS_BODY_SIZE_LIMIT: usize = 8 * 1024;

/// Closed feed-settings PATCH payload (`FeedSettingsPatch` on `flora-content`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FeedSettingsPatch {
    freshness: Option<String>,
    exploration: Option<String>,
    show_reposts: Option<bool>,
    community_posts: Option<bool>,
    seen_posts: Option<String>,
    author_diversity: Option<String>,
}

struct FeedGuard {
    content: Arc<dyn ContentUpstream>,
    token: String,
    session_id: String,
}

/// GET `/api/auth/me/feed-settings`: proxy the viewer's feed settings.
pub async fn get_settings(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    let guard = match read_guard(&state, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let outcome = guard.content.read_feed_settings(&guard.token).await;
    content_json_response(&state, &guard.session_id, outcome)
}

/// PATCH `/api/auth/me/feed-settings`: update the viewer's feed settings.
pub async fn patch_settings(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Result<Json<FeedSettingsPatch>, JsonRejection>,
) -> Response {
    let guard = match write_guard(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let patch = match body {
        Ok(Json(patch)) => patch,
        Err(rejection) => {
            let status = if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
                StatusCode::PAYLOAD_TOO_LARGE
            } else {
                StatusCode::BAD_REQUEST
            };
            return error_response(status, "invalid feed settings body");
        }
    };
    let payload = match feed_settings_payload(&patch) {
        Ok(payload) => payload,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, message),
    };
    let outcome = guard
        .content
        .update_feed_settings(&guard.token, &payload)
        .await;
    content_json_response(&state, &guard.session_id, outcome)
}

/// DELETE `/api/auth/me/feed/not-interested`: clear all "not interested" marks.
pub async fn clear_not_interested(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let guard = match write_guard(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let outcome = guard.content.clear_not_interested(&guard.token).await;
    mutation_response(&state, &guard.session_id, outcome)
}

/// GET `/api/auth/me/feed/hidden-authors`: proxy the hidden authors list.
pub async fn list_hidden_authors(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    let guard = match read_guard(&state, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let outcome = guard.content.list_hidden_authors(&guard.token).await;
    content_json_response(&state, &guard.session_id, outcome)
}

/// GET `/api/auth/me/feed/dismissed-communities`: proxy the dismissed list.
pub async fn list_dismissed_communities(
    State(state): State<ShellState>,
    headers: HeaderMap,
) -> Response {
    let guard = match read_guard(&state, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let outcome = guard.content.list_dismissed_communities(&guard.token).await;
    content_json_response(&state, &guard.session_id, outcome)
}

/// DELETE `/api/feed/authors/{author_uuid}/hide`: unhide one feed author.
pub async fn unhide_author(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(author_uuid): Path<String>,
    headers: HeaderMap,
) -> Response {
    let guard = match write_guard(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let Some(author_uuid) = validated_uuid(&author_uuid) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid author uuid");
    };
    let outcome = guard
        .content
        .unhide_author(&guard.token, &author_uuid)
        .await;
    mutation_response(&state, &guard.session_id, outcome)
}

/// DELETE `/api/communities/{community_id}/dismiss`: restore one community.
pub async fn undismiss_community(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(community_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let guard = match write_guard(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let Some(community_id) = validated_uuid(&community_id) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid community id");
    };
    let outcome = guard
        .content
        .undismiss_community(&guard.token, &community_id)
        .await;
    mutation_response(&state, &guard.session_id, outcome)
}

fn validated_uuid(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    valid_uuid(trimmed).then_some(trimmed.to_string())
}

fn feed_settings_payload(patch: &FeedSettingsPatch) -> Result<serde_json::Value, &'static str> {
    let freshness: &[&str] = &["fresh", "balanced", "popular"];
    let exploration: &[&str] = &["off", "low", "standard", "high"];
    let seen_posts: &[&str] = &["show", "demote", "hide"];
    let author_diversity: &[&str] = &["strict", "standard", "off"];
    let mut map = serde_json::Map::new();
    insert_choice(
        &mut map,
        "freshness",
        patch.freshness.as_deref(),
        freshness,
        "freshness",
    )?;
    insert_choice(
        &mut map,
        "exploration",
        patch.exploration.as_deref(),
        exploration,
        "exploration",
    )?;
    insert_choice(
        &mut map,
        "seenPosts",
        patch.seen_posts.as_deref(),
        seen_posts,
        "seenPosts",
    )?;
    insert_choice(
        &mut map,
        "authorDiversity",
        patch.author_diversity.as_deref(),
        author_diversity,
        "authorDiversity",
    )?;
    if let Some(value) = patch.show_reposts {
        map.insert("showReposts".to_string(), serde_json::Value::Bool(value));
    }
    if let Some(value) = patch.community_posts {
        map.insert("communityPosts".to_string(), serde_json::Value::Bool(value));
    }
    if map.is_empty() {
        return Err("empty feed settings patch");
    }
    Ok(serde_json::Value::Object(map))
}

fn insert_choice(
    map: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
    value: Option<&str>,
    allowed: &[&str],
    field: &'static str,
) -> Result<(), &'static str> {
    let Some(raw) = value else {
        return Ok(());
    };
    let normalized = raw.trim().to_ascii_lowercase();
    if !allowed.contains(&normalized.as_str()) {
        return Err(field);
    }
    map.insert(key.to_string(), serde_json::Value::String(normalized));
    Ok(())
}

async fn read_guard(state: &ShellState, headers: &HeaderMap) -> Result<FeedGuard, Response> {
    let Some(content) = state.content.clone() else {
        return Err(not_found());
    };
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
                "content upstream is unavailable",
            ));
        }
    };
    Ok(FeedGuard {
        content,
        token,
        session_id,
    })
}

async fn write_guard(
    state: &ShellState,
    addr: SocketAddr,
    headers: &HeaderMap,
) -> Result<FeedGuard, Response> {
    let Some(content) = state.content.clone() else {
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
    if !state.actions_rate.allow(client_ip(headers, addr.ip())) {
        let mut response = error_response(StatusCode::TOO_MANY_REQUESTS, "action rate limit");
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
                "content upstream is unavailable",
            ));
        }
    };
    Ok(FeedGuard {
        content,
        token,
        session_id,
    })
}

fn content_json_response(
    state: &ShellState,
    session_id: &str,
    outcome: ContentJsonOutcome,
) -> Response {
    match outcome {
        ContentJsonOutcome::Loaded(body) => json_response(body),
        ContentJsonOutcome::Rejected => error_response(StatusCode::BAD_REQUEST, "rejected"),
        ContentJsonOutcome::NotFound => error_response(StatusCode::NOT_FOUND, "not found"),
        ContentJsonOutcome::Unauthenticated => {
            state.sessions.remove_session(session_id);
            error_response(StatusCode::UNAUTHORIZED, "session is not active")
        }
        ContentJsonOutcome::Unavailable => error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "content upstream is unavailable",
        ),
    }
}

fn mutation_response(
    state: &ShellState,
    session_id: &str,
    outcome: PostReactionOutcome,
) -> Response {
    match outcome {
        PostReactionOutcome::Done => empty_response(StatusCode::NO_CONTENT),
        PostReactionOutcome::NotFound => error_response(StatusCode::NOT_FOUND, "not found"),
        PostReactionOutcome::Rejected => error_response(StatusCode::BAD_REQUEST, "rejected"),
        PostReactionOutcome::Unauthenticated => {
            state.sessions.remove_session(session_id);
            error_response(StatusCode::UNAUTHORIZED, "session is not active")
        }
        PostReactionOutcome::Unavailable => error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "content upstream is unavailable",
        ),
    }
}

fn json_response(body: Vec<u8>) -> Response {
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = StatusCode::OK;
    insert(
        &mut response,
        header::CONTENT_TYPE,
        "application/json; charset=utf-8",
    );
    apply_data_plane_headers(&mut response);
    response
}

fn empty_response(status: StatusCode) -> Response {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = status;
    apply_data_plane_headers(&mut response);
    response
}

fn error_response(status: StatusCode, message: &str) -> Response {
    let mut response = Response::new(Body::from(
        serde_json::json!({ "error": message }).to_string(),
    ));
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

fn insert(response: &mut Response, name: HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        response.headers_mut().insert(name, value);
    }
}

fn not_found() -> Response {
    StatusCode::NOT_FOUND.into_response()
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use axum::body::Body;
    use axum::http::Request;
    use ed25519_dalek::SigningKey;
    use flora_client_api_contracts::CreatePostRequest;
    use flora_shell::content_upstream::{ContentUpstreamError, CreatePostOutcome};
    use flora_shell::epoch_check::BoxFuture;
    use flora_shell::session_guard::session_is_live;
    use flora_shell::{
        MemorySessions, ReqwestEpochUpstream, SessionTokens, ShellPolicy, UpstreamKeyRing,
        service_jwt::unix_now,
    };
    use tower::ServiceExt;

    use super::*;
    use crate::routes::{RouteFlags, app_with};

    const SESSION_COOKIE: &str = "__Host-flora_refresh=session-1";
    const MUTATION_COOKIE: &str = "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1";
    const AUTHOR_UUID: &str = "0191a000-0000-7000-8000-0000000000a1";
    const COMMUNITY_UUID: &str = "0191a000-0000-7000-8000-0000000000c2";

    struct Stub {
        read: ContentJsonOutcome,
        mutation: PostReactionOutcome,
        calls: Mutex<Vec<String>>,
    }

    impl Stub {
        fn new(read: ContentJsonOutcome, mutation: PostReactionOutcome) -> Arc<Self> {
            Arc::new(Self {
                read,
                mutation,
                calls: Mutex::new(Vec::new()),
            })
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("calls").clone()
        }
    }

    impl ContentUpstream for Stub {
        fn create_post<'a>(
            &'a self,
            _access_token: &'a str,
            _request: &'a CreatePostRequest,
        ) -> BoxFuture<'a, Result<CreatePostOutcome, ContentUpstreamError>> {
            Box::pin(async { Ok(CreatePostOutcome::Unavailable) })
        }

        fn read_feed_settings<'a>(
            &'a self,
            access_token: &'a str,
        ) -> BoxFuture<'a, ContentJsonOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("settings_get:{access_token}"));
            let outcome = self.read.clone();
            Box::pin(async move { outcome })
        }

        fn update_feed_settings<'a>(
            &'a self,
            access_token: &'a str,
            patch: &'a serde_json::Value,
        ) -> BoxFuture<'a, ContentJsonOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("settings_patch:{access_token}:{patch}"));
            let outcome = self.read.clone();
            Box::pin(async move { outcome })
        }

        fn clear_not_interested<'a>(
            &'a self,
            access_token: &'a str,
        ) -> BoxFuture<'a, PostReactionOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("clear:{access_token}"));
            let outcome = self.mutation;
            Box::pin(async move { outcome })
        }

        fn list_hidden_authors<'a>(
            &'a self,
            access_token: &'a str,
        ) -> BoxFuture<'a, ContentJsonOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("hidden:{access_token}"));
            let outcome = self.read.clone();
            Box::pin(async move { outcome })
        }

        fn unhide_author<'a>(
            &'a self,
            access_token: &'a str,
            author_uuid: &'a str,
        ) -> BoxFuture<'a, PostReactionOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("unhide:{access_token}:{author_uuid}"));
            let outcome = self.mutation;
            Box::pin(async move { outcome })
        }

        fn list_dismissed_communities<'a>(
            &'a self,
            access_token: &'a str,
        ) -> BoxFuture<'a, ContentJsonOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("dismissed:{access_token}"));
            let outcome = self.read.clone();
            Box::pin(async move { outcome })
        }

        fn undismiss_community<'a>(
            &'a self,
            access_token: &'a str,
            community_id: &'a str,
        ) -> BoxFuture<'a, PostReactionOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("undismiss:{access_token}:{community_id}"));
            let outcome = self.mutation;
            Box::pin(async move { outcome })
        }
    }

    fn state(stub: Option<Arc<Stub>>) -> ShellState {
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
            Some(stub) => state.with_content(stub),
            None => state,
        }
    }

    fn get_request(uri: &str, cookie: Option<&str>) -> Request<Body> {
        let mut builder = Request::builder().method("GET").uri(uri);
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        builder.body(Body::empty()).expect("request")
    }

    fn mutation_request(
        method: &str,
        uri: &str,
        cookie: Option<&str>,
        csrf: Option<&str>,
        origin: bool,
        body: Option<serde_json::Value>,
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
        let payload = match body {
            Some(body) => {
                builder = builder.header(header::CONTENT_TYPE, "application/json");
                body.to_string()
            }
            None => String::new(),
        };
        builder
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 4000))))
            .body(Body::from(payload))
            .expect("request")
    }

    async fn send(state: ShellState, request: Request<Body>) -> Response {
        app_with(RouteFlags::all())
            .with_state(state)
            .oneshot(request)
            .await
            .expect("response")
    }

    #[tokio::test]
    async fn feed_settings_read_and_patch_require_gate_and_validate() {
        let stub = Stub::new(
            ContentJsonOutcome::Loaded(br#"{"freshness":"balanced"}"#.to_vec()),
            PostReactionOutcome::Done,
        );

        let anonymous = send(
            state(Some(stub.clone())),
            get_request("/api/auth/me/feed-settings", None),
        )
        .await;
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

        let no_upstream = send(
            state(None),
            get_request("/api/auth/me/feed-settings", Some(SESSION_COOKIE)),
        )
        .await;
        assert_eq!(no_upstream.status(), StatusCode::NOT_FOUND);

        let no_csrf = send(
            state(Some(stub.clone())),
            mutation_request(
                "PATCH",
                "/api/auth/me/feed-settings",
                Some(MUTATION_COOKIE),
                None,
                true,
                Some(serde_json::json!({ "freshness": "fresh" })),
            ),
        )
        .await;
        assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);

        let cross_origin = send(
            state(Some(stub.clone())),
            mutation_request(
                "PATCH",
                "/api/auth/me/feed-settings",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                false,
                Some(serde_json::json!({ "freshness": "fresh" })),
            ),
        )
        .await;
        assert_eq!(cross_origin.status(), StatusCode::FORBIDDEN);

        for bad in [
            serde_json::json!({}),
            serde_json::json!({ "freshness": "fresh", "extra": 1 }),
            serde_json::json!({ "freshness": "stale" }),
            serde_json::json!({ "exploration": "max" }),
            serde_json::json!({ "seenPosts": "all" }),
            serde_json::json!({ "authorDiversity": "loose" }),
            serde_json::json!({ "showReposts": "yes" }),
        ] {
            let response = send(
                state(Some(stub.clone())),
                mutation_request(
                    "PATCH",
                    "/api/auth/me/feed-settings",
                    Some(MUTATION_COOKIE),
                    Some("csrf-1"),
                    true,
                    Some(bad),
                ),
            )
            .await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        }

        assert!(
            stub.calls().is_empty(),
            "rejected input never reaches upstream"
        );

        let patches = send(
            state(Some(stub.clone())),
            mutation_request(
                "PATCH",
                "/api/auth/me/feed-settings",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                Some(serde_json::json!({
                    "freshness": "Fresh",
                    "exploration": " HIGH ",
                    "showReposts": false,
                    "seenPosts": "show"
                })),
            ),
        )
        .await;
        assert_eq!(patches.status(), StatusCode::OK);
        assert_eq!(
            stub.calls(),
            vec![
                "settings_patch:access-1:{\"freshness\":\"fresh\",\"exploration\":\"high\",\"seenPosts\":\"show\",\"showReposts\":false}".to_string()
            ]
        );

        let oversized = send(
            state(Some(stub.clone())),
            mutation_request(
                "PATCH",
                "/api/auth/me/feed-settings",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                Some(serde_json::json!({
                    "freshness": "fresh",
                    "padding": "x".repeat(20_000)
                })),
            ),
        )
        .await;
        assert_eq!(oversized.status(), StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[tokio::test]
    async fn feed_settings_round_trip_and_outcomes_map() {
        let body = br#"{"freshness":"fresh","exploration":"high","showReposts":false,"communityPosts":true,"seenPosts":"show","authorDiversity":"tight"}"#;
        let stub = Stub::new(
            ContentJsonOutcome::Loaded(body.to_vec()),
            PostReactionOutcome::Done,
        );
        let get = send(
            state(Some(stub.clone())),
            get_request("/api/auth/me/feed-settings", Some(SESSION_COOKIE)),
        )
        .await;
        assert_eq!(get.status(), StatusCode::OK);
        assert_eq!(
            get.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some(PRIVATE_CACHE_CONTROL)
        );
        let bytes = axum::body::to_bytes(get.into_body(), 4096)
            .await
            .expect("body");
        assert_eq!(bytes.as_ref(), body);

        let cases = [
            (ContentJsonOutcome::Rejected, StatusCode::BAD_REQUEST),
            (
                ContentJsonOutcome::Unauthenticated,
                StatusCode::UNAUTHORIZED,
            ),
            (
                ContentJsonOutcome::Unavailable,
                StatusCode::SERVICE_UNAVAILABLE,
            ),
        ];
        for (outcome, expected) in cases {
            let state = state(Some(Stub::new(outcome.clone(), PostReactionOutcome::Done)));
            let response = send(
                state.clone(),
                get_request("/api/auth/me/feed-settings", Some(SESSION_COOKIE)),
            )
            .await;
            assert_eq!(response.status(), expected, "outcome {outcome:?}");
            if outcome == ContentJsonOutcome::Unauthenticated {
                assert!(!session_is_live(&state, "session-1"));
            }
        }
    }

    #[tokio::test]
    async fn hidden_lists_and_clear_not_interested_require_gate() {
        let body = br#"{"items":[]}"#;
        let stub = Stub::new(
            ContentJsonOutcome::Loaded(body.to_vec()),
            PostReactionOutcome::Done,
        );

        let anonymous = send(
            state(Some(stub.clone())),
            get_request("/api/auth/me/feed/hidden-authors", None),
        )
        .await;
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

        for uri in [
            "/api/auth/me/feed/hidden-authors",
            "/api/auth/me/feed/dismissed-communities",
        ] {
            let response = send(
                state(Some(stub.clone())),
                get_request(uri, Some(SESSION_COOKIE)),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
        }

        let no_csrf = send(
            state(Some(stub.clone())),
            mutation_request(
                "DELETE",
                "/api/auth/me/feed/not-interested",
                Some(MUTATION_COOKIE),
                None,
                true,
                None,
            ),
        )
        .await;
        assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);

        let cleared = send(
            state(Some(stub.clone())),
            mutation_request(
                "DELETE",
                "/api/auth/me/feed/not-interested",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                None,
            ),
        )
        .await;
        assert_eq!(cleared.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            stub.calls(),
            vec![
                "hidden:access-1".to_string(),
                "dismissed:access-1".to_string(),
                "clear:access-1".to_string(),
            ]
        );
    }

    #[tokio::test]
    async fn unhide_and_undismiss_validate_uuid_and_map_outcomes() {
        let stub = Stub::new(
            ContentJsonOutcome::Loaded(b"{}".to_vec()),
            PostReactionOutcome::Done,
        );

        let no_csrf = send(
            state(Some(stub.clone())),
            mutation_request(
                "DELETE",
                &format!("/api/feed/authors/{AUTHOR_UUID}/hide"),
                Some(MUTATION_COOKIE),
                None,
                true,
                None,
            ),
        )
        .await;
        assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);

        let bad_author = send(
            state(Some(stub.clone())),
            mutation_request(
                "DELETE",
                "/api/feed/authors/not-a-uuid/hide",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                None,
            ),
        )
        .await;
        assert_eq!(bad_author.status(), StatusCode::BAD_REQUEST);

        let bad_community = send(
            state(Some(stub.clone())),
            mutation_request(
                "DELETE",
                "/api/communities/not-a-uuid/dismiss",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                None,
            ),
        )
        .await;
        assert_eq!(bad_community.status(), StatusCode::BAD_REQUEST);

        let unhide = send(
            state(Some(stub.clone())),
            mutation_request(
                "DELETE",
                &format!("/api/feed/authors/{AUTHOR_UUID}/hide"),
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                None,
            ),
        )
        .await;
        assert_eq!(unhide.status(), StatusCode::NO_CONTENT);

        let undismiss = send(
            state(Some(stub.clone())),
            mutation_request(
                "DELETE",
                &format!("/api/communities/{COMMUNITY_UUID}/dismiss"),
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                None,
            ),
        )
        .await;
        assert_eq!(undismiss.status(), StatusCode::NO_CONTENT);

        let cases = [
            (PostReactionOutcome::NotFound, StatusCode::NOT_FOUND),
            (PostReactionOutcome::Rejected, StatusCode::BAD_REQUEST),
            (
                PostReactionOutcome::Unauthenticated,
                StatusCode::UNAUTHORIZED,
            ),
            (
                PostReactionOutcome::Unavailable,
                StatusCode::SERVICE_UNAVAILABLE,
            ),
        ];
        for (outcome, expected) in cases {
            let state = state(Some(Stub::new(ContentJsonOutcome::Unavailable, outcome)));
            let response = send(
                state.clone(),
                mutation_request(
                    "DELETE",
                    &format!("/api/feed/authors/{AUTHOR_UUID}/hide"),
                    Some(MUTATION_COOKIE),
                    Some("csrf-1"),
                    true,
                    None,
                ),
            )
            .await;
            assert_eq!(response.status(), expected, "outcome {outcome:?}");
            if outcome == PostReactionOutcome::Unauthenticated {
                assert!(!session_is_live(&state, "session-1"));
            } else {
                assert!(session_is_live(&state, "session-1"));
            }
        }

        assert_eq!(
            stub.calls(),
            vec![
                format!("unhide:access-1:{AUTHOR_UUID}"),
                format!("undismiss:access-1:{COMMUNITY_UUID}"),
            ]
        );
    }

    #[tokio::test]
    async fn feed_mutations_are_rate_limited() {
        let stub = Stub::new(ContentJsonOutcome::Unavailable, PostReactionOutcome::Done);
        let state = state(Some(stub.clone()));
        let mut limited = false;
        for _ in 0..200 {
            let response = send(
                state.clone(),
                mutation_request(
                    "DELETE",
                    "/api/auth/me/feed/not-interested",
                    Some(MUTATION_COOKIE),
                    Some("csrf-1"),
                    true,
                    None,
                ),
            )
            .await;
            if response.status() == StatusCode::TOO_MANY_REQUESTS {
                assert_eq!(
                    response
                        .headers()
                        .get(header::RETRY_AFTER)
                        .and_then(|value| value.to_str().ok()),
                    Some("60")
                );
                limited = true;
                break;
            }
        }
        assert!(limited, "the action limiter must engage on repeated writes");
    }
}
