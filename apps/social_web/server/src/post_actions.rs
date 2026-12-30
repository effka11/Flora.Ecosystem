#![forbid(unsafe_code)]
//! Same-origin, CSRF-checked like/repost mutations for feed and profile post
//! cards (`/api/posts/{post_uuid}/like`, `/api/posts/{post_uuid}/repost`).
//!
//! The live script drives these endpoints from `data-flora-post-like` /
//! `data-flora-post-repost` controls. Every request passes the same gate as
//! the people and notifications data planes: same-origin → CSRF double-submit
//! → per-IP action limit → session cookie → server-side access token →
//! upstream mutation. Responses are `private, no-store`, vary on the cookie
//! and carry no CORS headers; an upstream auth failure drops the shell session.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Json;
use axum::body::Body;
use axum::extract::Path;
use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_shell::content_upstream::{ContentUpstream, PostReactionOutcome};
use flora_shell::csrf;
use flora_shell::epoch_check::ShellState;
use flora_shell::headers::is_same_origin_request;
use flora_shell::ids::valid_uuid;
use flora_shell::render::{COOKIE_VARY, PRIVATE_CACHE_CONTROL};
use flora_shell::session_guard::{self, AccessTokenOutcome};
use serde::Deserialize;

use crate::routes::session_cookie;

/// JSON body for the like/repost endpoints: `{ "on": true }` applies the
/// reaction, `{ "on": false }` removes it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReactionBody {
    on: bool,
}

/// JSON body for the no-payload feed-control mutations: must be `{}`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlBody {}

struct ReactionGuard {
    content: Arc<dyn ContentUpstream>,
    access_token: String,
    session_id: String,
}

/// POST `/api/posts/{post_uuid}/like`: like or unlike one post.
pub async fn like(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(post_uuid): Path<String>,
    headers: HeaderMap,
    body: Result<Json<ReactionBody>, JsonRejection>,
) -> Response {
    let guard = match authorize(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let post_uuid = match validated_post_uuid(&post_uuid) {
        Some(value) => value,
        None => return error_response(StatusCode::BAD_REQUEST, "invalid post uuid"),
    };
    let Ok(Json(body)) = body else {
        return error_response(StatusCode::BAD_REQUEST, "invalid reaction body");
    };
    let outcome = guard
        .content
        .set_like(&guard.access_token, &post_uuid, body.on)
        .await;
    reaction_response(&state, &guard.session_id, outcome)
}

/// POST `/api/posts/{post_uuid}/repost`: repost or unrepost one post.
pub async fn repost(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(post_uuid): Path<String>,
    headers: HeaderMap,
    body: Result<Json<ReactionBody>, JsonRejection>,
) -> Response {
    let guard = match authorize(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let post_uuid = match validated_post_uuid(&post_uuid) {
        Some(value) => value,
        None => return error_response(StatusCode::BAD_REQUEST, "invalid post uuid"),
    };
    let Ok(Json(body)) = body else {
        return error_response(StatusCode::BAD_REQUEST, "invalid reaction body");
    };
    let outcome = guard
        .content
        .set_repost(&guard.access_token, &post_uuid, body.on)
        .await;
    reaction_response(&state, &guard.session_id, outcome)
}

/// POST `/api/posts/{post_uuid}/not-interested`: hide one post from the feed.
pub async fn not_interested(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(post_uuid): Path<String>,
    headers: HeaderMap,
    body: Result<Json<ControlBody>, JsonRejection>,
) -> Response {
    let (guard, post_uuid) = match prepare_control(&state, addr, &headers, &post_uuid, body).await {
        Ok(prepared) => prepared,
        Err(response) => return response,
    };
    let outcome = guard
        .content
        .mark_not_interested(&guard.access_token, &post_uuid)
        .await;
    reaction_response(&state, &guard.session_id, outcome)
}

/// POST `/api/feed/authors/{author_uuid}/hide`: hide one author from recommendations.
pub async fn hide_author(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(author_uuid): Path<String>,
    headers: HeaderMap,
    body: Result<Json<ControlBody>, JsonRejection>,
) -> Response {
    let (guard, author_uuid) =
        match prepare_control(&state, addr, &headers, &author_uuid, body).await {
            Ok(prepared) => prepared,
            Err(response) => return response,
        };
    let outcome = guard
        .content
        .hide_author(&guard.access_token, &author_uuid)
        .await;
    reaction_response(&state, &guard.session_id, outcome)
}

/// POST `/api/communities/{community_id}/dismiss`: hide one community from recommendations.
pub async fn dismiss_community(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(community_id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<ControlBody>, JsonRejection>,
) -> Response {
    let (guard, community_id) =
        match prepare_control(&state, addr, &headers, &community_id, body).await {
            Ok(prepared) => prepared,
            Err(response) => return response,
        };
    let outcome = guard
        .content
        .dismiss_community(&guard.access_token, &community_id)
        .await;
    reaction_response(&state, &guard.session_id, outcome)
}

/// POST `/api/communities/{community_id}/join`: join one community.
pub async fn join_community(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(community_id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<ControlBody>, JsonRejection>,
) -> Response {
    let (guard, community_id) =
        match prepare_control(&state, addr, &headers, &community_id, body).await {
            Ok(prepared) => prepared,
            Err(response) => return response,
        };
    let outcome = guard
        .content
        .set_community_join(&guard.access_token, &community_id, true)
        .await;
    reaction_response(&state, &guard.session_id, outcome)
}

/// DELETE `/api/communities/{community_id}/join`: leave one community.
pub async fn leave_community(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(community_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let guard = match authorize(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let Some(community_id) = validated_post_uuid(&community_id) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid id");
    };
    let outcome = guard
        .content
        .set_community_join(&guard.access_token, &community_id, false)
        .await;
    reaction_response(&state, &guard.session_id, outcome)
}

/// DELETE `/api/posts/{post_uuid}`: delete one post owned by the viewer.
pub async fn delete_post(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(post_uuid): Path<String>,
    headers: HeaderMap,
) -> Response {
    let guard = match authorize(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let Some(post_uuid) = validated_post_uuid(&post_uuid) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid post uuid");
    };
    let outcome = guard
        .content
        .delete_post(&guard.access_token, &post_uuid)
        .await;
    reaction_response(&state, &guard.session_id, outcome)
}

async fn prepare_control(
    state: &ShellState,
    addr: SocketAddr,
    headers: &HeaderMap,
    raw_uuid: &str,
    body: Result<Json<ControlBody>, JsonRejection>,
) -> Result<(ReactionGuard, String), Response> {
    let guard = authorize(state, addr, headers).await?;
    let Some(uuid) = validated_post_uuid(raw_uuid) else {
        return Err(error_response(StatusCode::BAD_REQUEST, "invalid id"));
    };
    if body.is_err() {
        return Err(error_response(StatusCode::BAD_REQUEST, "invalid body"));
    }
    Ok((guard, uuid))
}

fn validated_post_uuid(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    valid_uuid(trimmed).then(|| trimmed.to_string())
}

async fn authorize(
    state: &ShellState,
    addr: SocketAddr,
    headers: &HeaderMap,
) -> Result<ReactionGuard, Response> {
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
    if !state
        .actions_rate
        .allow(flora_shell::headers::client_ip(headers, addr.ip()))
    {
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
    Ok(ReactionGuard {
        content,
        access_token: token,
        session_id,
    })
}

fn reaction_response(
    state: &ShellState,
    session_id: &str,
    outcome: PostReactionOutcome,
) -> Response {
    match outcome {
        PostReactionOutcome::Done => empty_response(StatusCode::NO_CONTENT),
        PostReactionOutcome::NotFound => error_response(StatusCode::NOT_FOUND, "post not found"),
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

fn empty_response(status: StatusCode) -> Response {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = status;
    apply_data_plane_headers(&mut response);
    response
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
    const POST_UUID: &str = "0191a000-0000-7000-8000-0000000000b2";

    struct Stub {
        outcome: PostReactionOutcome,
        calls: Mutex<Vec<String>>,
    }

    impl Stub {
        fn new(outcome: PostReactionOutcome) -> Arc<Self> {
            Arc::new(Self {
                outcome,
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
        ) -> BoxFuture<
            'a,
            Result<
                flora_shell::content_upstream::CreatePostOutcome,
                flora_shell::content_upstream::ContentUpstreamError,
            >,
        > {
            Box::pin(async { Ok(flora_shell::content_upstream::CreatePostOutcome::Unavailable) })
        }

        fn set_like<'a>(
            &'a self,
            access_token: &'a str,
            post_uuid: &'a str,
            liked: bool,
        ) -> BoxFuture<'a, PostReactionOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("like:{access_token}:{post_uuid}:{liked}"));
            let outcome = self.outcome;
            Box::pin(async move { outcome })
        }

        fn set_repost<'a>(
            &'a self,
            access_token: &'a str,
            post_uuid: &'a str,
            reposted: bool,
        ) -> BoxFuture<'a, PostReactionOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("repost:{access_token}:{post_uuid}:{reposted}"));
            let outcome = self.outcome;
            Box::pin(async move { outcome })
        }

        fn mark_not_interested<'a>(
            &'a self,
            access_token: &'a str,
            post_uuid: &'a str,
        ) -> BoxFuture<'a, PostReactionOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("not-interested:{access_token}:{post_uuid}"));
            let outcome = self.outcome;
            Box::pin(async move { outcome })
        }

        fn hide_author<'a>(
            &'a self,
            access_token: &'a str,
            author_uuid: &'a str,
        ) -> BoxFuture<'a, PostReactionOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("hide-author:{access_token}:{author_uuid}"));
            let outcome = self.outcome;
            Box::pin(async move { outcome })
        }

        fn dismiss_community<'a>(
            &'a self,
            access_token: &'a str,
            community_id: &'a str,
        ) -> BoxFuture<'a, PostReactionOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("dismiss-community:{access_token}:{community_id}"));
            let outcome = self.outcome;
            Box::pin(async move { outcome })
        }

        fn set_community_join<'a>(
            &'a self,
            access_token: &'a str,
            community_id: &'a str,
            join: bool,
        ) -> BoxFuture<'a, PostReactionOutcome> {
            self.calls.lock().expect("calls").push(format!(
                "community-join:{access_token}:{community_id}:{join}"
            ));
            let outcome = self.outcome;
            Box::pin(async move { outcome })
        }

        fn delete_post<'a>(
            &'a self,
            access_token: &'a str,
            post_uuid: &'a str,
        ) -> BoxFuture<'a, PostReactionOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("delete-post:{access_token}:{post_uuid}"));
            let outcome = self.outcome;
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

    fn post_request(
        uri: &str,
        cookie: Option<&str>,
        csrf: Option<&str>,
        origin: bool,
        body: serde_json::Value,
    ) -> Request<Body> {
        let mut builder = Request::builder()
            .method("POST")
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json");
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
            .body(Body::from(body.to_string()))
            .expect("request")
    }

    fn delete_request(
        uri: &str,
        cookie: Option<&str>,
        csrf: Option<&str>,
        origin: bool,
    ) -> Request<Body> {
        let mut builder = Request::builder().method("DELETE").uri(uri);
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

    async fn send(state: ShellState, request: Request<Body>) -> Response {
        app_with(RouteFlags::all())
            .with_state(state)
            .oneshot(request)
            .await
            .expect("response")
    }

    #[tokio::test]
    async fn reactions_require_same_origin_and_csrf_before_any_upstream_call() {
        let stub = Stub::new(PostReactionOutcome::Done);
        let uri = format!("/api/posts/{POST_UUID}/like");
        let body = serde_json::json!({ "on": true });

        let no_csrf = send(
            state(Some(stub.clone())),
            post_request(&uri, Some(MUTATION_COOKIE), None, true, body.clone()),
        )
        .await;
        assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);

        let cross_origin = send(
            state(Some(stub.clone())),
            post_request(
                &uri,
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                false,
                body.clone(),
            ),
        )
        .await;
        assert_eq!(cross_origin.status(), StatusCode::FORBIDDEN);

        assert!(
            stub.calls().is_empty(),
            "rejected requests never reach upstream"
        );

        let accepted = send(
            state(Some(stub.clone())),
            post_request(&uri, Some(MUTATION_COOKIE), Some("csrf-1"), true, body),
        )
        .await;
        assert_eq!(accepted.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            stub.calls(),
            vec![format!("like:access-1:{POST_UUID}:true")]
        );
    }

    #[tokio::test]
    async fn reactions_validate_the_post_uuid_and_body() {
        let stub = Stub::new(PostReactionOutcome::Done);

        let bad_uuid = send(
            state(Some(stub.clone())),
            post_request(
                "/api/posts/not-a-uuid/like",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                serde_json::json!({ "on": true }),
            ),
        )
        .await;
        assert_eq!(bad_uuid.status(), StatusCode::BAD_REQUEST);

        let injected = send(
            state(Some(stub.clone())),
            post_request(
                &format!("/api/posts/{POST_UUID}%2F../x/like"),
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                serde_json::json!({ "on": true }),
            ),
        )
        .await;
        assert_ne!(injected.status(), StatusCode::NO_CONTENT);

        let bad_body = send(
            state(Some(stub.clone())),
            post_request(
                &format!("/api/posts/{POST_UUID}/like"),
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                serde_json::json!({ "on": true, "extra": 1 }),
            ),
        )
        .await;
        assert_eq!(bad_body.status(), StatusCode::BAD_REQUEST);

        assert!(
            stub.calls().is_empty(),
            "invalid input never reaches upstream"
        );
    }

    #[tokio::test]
    async fn reaction_outcomes_map_to_closed_statuses() {
        let cases = [
            (PostReactionOutcome::Done, StatusCode::NO_CONTENT),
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
            let stub = Stub::new(outcome);
            let state = state(Some(stub.clone()));
            let response = send(
                state.clone(),
                post_request(
                    &format!("/api/posts/{POST_UUID}/repost"),
                    Some(MUTATION_COOKIE),
                    Some("csrf-1"),
                    true,
                    serde_json::json!({ "on": false }),
                ),
            )
            .await;
            assert_eq!(response.status(), expected, "outcome {outcome:?}");
            assert_eq!(
                stub.calls(),
                vec![format!("repost:access-1:{POST_UUID}:false")]
            );
            let cache = response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string();
            assert_eq!(cache, PRIVATE_CACHE_CONTROL, "outcome {outcome:?}");
            if outcome == PostReactionOutcome::Unauthenticated {
                assert!(!session_is_live(&state, "session-1"));
            } else {
                assert!(session_is_live(&state, "session-1"));
            }
        }
    }

    #[tokio::test]
    async fn reactions_are_rate_limited_and_need_a_session() {
        let stub = Stub::new(PostReactionOutcome::Done);
        let state = state(Some(stub.clone()));

        let anonymous = send(
            state.clone(),
            post_request(
                &format!("/api/posts/{POST_UUID}/like"),
                Some(SESSION_COOKIE),
                Some("csrf-1"),
                true,
                serde_json::json!({ "on": true }),
            ),
        )
        .await;
        assert_eq!(anonymous.status(), StatusCode::FORBIDDEN, "no csrf cookie");

        let missing_session = send(
            state.clone(),
            post_request(
                &format!("/api/posts/{POST_UUID}/like"),
                Some("__Host-flora_refresh=missing; __Host-flora_csrf=csrf-1"),
                Some("csrf-1"),
                true,
                serde_json::json!({ "on": true }),
            ),
        )
        .await;
        assert_eq!(missing_session.status(), StatusCode::UNAUTHORIZED);

        let mut last = StatusCode::NO_CONTENT;
        for _ in 0..200 {
            let response = send(
                state.clone(),
                post_request(
                    &format!("/api/posts/{POST_UUID}/like"),
                    Some(MUTATION_COOKIE),
                    Some("csrf-1"),
                    true,
                    serde_json::json!({ "on": true }),
                ),
            )
            .await;
            if response.status() == StatusCode::TOO_MANY_REQUESTS {
                let retry = response
                    .headers()
                    .get(header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_string();
                assert_eq!(retry, "60");
                last = StatusCode::TOO_MANY_REQUESTS;
                break;
            }
            last = response.status();
        }
        assert_eq!(
            last,
            StatusCode::TOO_MANY_REQUESTS,
            "the shared action limiter bounds reactions"
        );
    }

    #[tokio::test]
    async fn reactions_are_unmounted_without_content_upstream() {
        let response = send(
            state(None),
            post_request(
                &format!("/api/posts/{POST_UUID}/like"),
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                serde_json::json!({ "on": true }),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn feed_controls_pass_the_gate_and_map_statuses() {
        let stub = Stub::new(PostReactionOutcome::Done);
        let cases = [
            (
                format!("/api/posts/{POST_UUID}/not-interested"),
                format!("not-interested:access-1:{POST_UUID}"),
            ),
            (
                format!("/api/feed/authors/{POST_UUID}/hide"),
                format!("hide-author:access-1:{POST_UUID}"),
            ),
            (
                format!("/api/communities/{POST_UUID}/dismiss"),
                format!("dismiss-community:access-1:{POST_UUID}"),
            ),
        ];
        for (uri, expected_call) in cases {
            let response = send(
                state(Some(stub.clone())),
                post_request(
                    &uri,
                    Some(MUTATION_COOKIE),
                    Some("csrf-1"),
                    true,
                    serde_json::json!({}),
                ),
            )
            .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT, "{uri}");
            assert!(
                stub.calls().contains(&expected_call),
                "missing {expected_call} for {uri}"
            );
        }

        // Community join/leave share the same gate and upstream port.
        let joined = send(
            state(Some(stub.clone())),
            post_request(
                &format!("/api/communities/{POST_UUID}/join"),
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                serde_json::json!({}),
            ),
        )
        .await;
        assert_eq!(joined.status(), StatusCode::NO_CONTENT);
        assert!(
            stub.calls()
                .contains(&format!("community-join:access-1:{POST_UUID}:true"))
        );
        let left = send(
            state(Some(stub.clone())),
            delete_request(
                &format!("/api/communities/{POST_UUID}/join"),
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
            ),
        )
        .await;
        assert_eq!(left.status(), StatusCode::NO_CONTENT);
        assert!(
            stub.calls()
                .contains(&format!("community-join:access-1:{POST_UUID}:false"))
        );
        let bad_join = send(
            state(Some(Stub::new(PostReactionOutcome::Done))),
            post_request(
                "/api/communities/not-a-uuid/join",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                serde_json::json!({}),
            ),
        )
        .await;
        assert_eq!(bad_join.status(), StatusCode::BAD_REQUEST);

        // Own-post deletion shares the gate and the upstream port.
        let deleted = send(
            state(Some(stub.clone())),
            delete_request(
                &format!("/api/posts/{POST_UUID}"),
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
            ),
        )
        .await;
        assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
        assert!(
            stub.calls()
                .contains(&format!("delete-post:access-1:{POST_UUID}"))
        );
        let bad_delete = send(
            state(Some(Stub::new(PostReactionOutcome::Done))),
            delete_request(
                "/api/posts/not-a-uuid",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
            ),
        )
        .await;
        assert_eq!(bad_delete.status(), StatusCode::BAD_REQUEST);

        let cross_origin = send(
            state(Some(Stub::new(PostReactionOutcome::Done))),
            post_request(
                &format!("/api/posts/{POST_UUID}/not-interested"),
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                false,
                serde_json::json!({}),
            ),
        )
        .await;
        assert_eq!(cross_origin.status(), StatusCode::FORBIDDEN);

        let extra_body = send(
            state(Some(Stub::new(PostReactionOutcome::Done))),
            post_request(
                &format!("/api/posts/{POST_UUID}/not-interested"),
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                serde_json::json!({ "on": true }),
            ),
        )
        .await;
        assert_eq!(extra_body.status(), StatusCode::BAD_REQUEST);

        let invalid_uuid = send(
            state(Some(Stub::new(PostReactionOutcome::Done))),
            post_request(
                "/api/feed/authors/not-a-uuid/hide",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                serde_json::json!({}),
            ),
        )
        .await;
        assert_eq!(invalid_uuid.status(), StatusCode::BAD_REQUEST);
    }
}
