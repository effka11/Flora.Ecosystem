#![forbid(unsafe_code)]
//! Comment proxies and mutations for feed post cards
//! (`/api/posts/{post_uuid}/comments` ...).
//!
//! Reads (`GET .../comments`, `GET .../comments/{id}/replies`) follow the
//! read-only proxy contract of `video_status`: session cookie → access token →
//! capped upstream JSON with `private, no-store`. Writes (create, like/unlike,
//! delete) share the feed action gate: same-origin → CSRF double-submit →
//! per-IP action limit → session cookie → server-side access token → upstream
//! mutation. Every upstream path component is validated as a UUID before it is
//! interpolated; comment text is bounded and trimmed here as well.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Json;
use axum::body::Body;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{ConnectInfo, Path, Query, State};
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

/// Mirrors `flora_content`'s comment text bound (`MAX_COMMENT_CONTENT_LENGTH`).
pub const MAX_COMMENT_CHARS: usize = 1000;
/// Page ceiling for root comments and replies.
pub const MAX_COMMENT_TAKE: u16 = 100;
/// Skip ceiling accepted from the query string.
pub const MAX_COMMENT_SKIP: u32 = 1000;
/// Request body cap for comment creation (JSON text <= 1000 chars).
pub const COMMENT_BODY_LIMIT: usize = 16 * 1024;

/// Query of `GET /api/posts/{post_uuid}/comments`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommentsQuery {
    skip: Option<u32>,
    take: Option<u16>,
    #[serde(rename = "includeReplies")]
    include_replies: Option<bool>,
}

/// Query of `GET /api/posts/{post_uuid}/comments/{comment_uuid}/replies`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepliesQuery {
    skip: Option<u32>,
    take: Option<u16>,
}

/// JSON body of `POST /api/posts/{post_uuid}/comments`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewCommentBody {
    content: String,
    #[serde(rename = "parentCommentUuid")]
    parent_comment_uuid: Option<String>,
}

/// GET `/api/posts/{post_uuid}/comments`: proxy the root comment thread.
pub async fn list_comments(
    State(state): State<ShellState>,
    Path(post_uuid): Path<String>,
    headers: HeaderMap,
    query: Result<Query<CommentsQuery>, QueryRejection>,
) -> Response {
    let (content, token, session_id) = match read_guard(&state, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let Some(post_uuid) = validated_uuid(&post_uuid) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid post uuid");
    };
    let Ok(Query(query)) = query else {
        return error_response(StatusCode::BAD_REQUEST, "invalid query");
    };
    let skip = query.skip.unwrap_or(0).min(MAX_COMMENT_SKIP);
    let take = query.take.unwrap_or(50).clamp(1, MAX_COMMENT_TAKE);
    let include_replies = query.include_replies.unwrap_or(true);
    let outcome = content
        .list_post_comments(&token, &post_uuid, skip, take, include_replies)
        .await;
    read_response(&state, &session_id, outcome)
}

/// GET `/api/posts/{post_uuid}/comments/{comment_uuid}/replies`: proxy direct replies.
pub async fn comment_replies(
    State(state): State<ShellState>,
    Path((post_uuid, comment_uuid)): Path<(String, String)>,
    headers: HeaderMap,
    query: Result<Query<RepliesQuery>, QueryRejection>,
) -> Response {
    let (content, token, session_id) = match read_guard(&state, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let Some(post_uuid) = validated_uuid(&post_uuid) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid post uuid");
    };
    let Some(comment_uuid) = validated_uuid(&comment_uuid) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid comment uuid");
    };
    let Ok(Query(query)) = query else {
        return error_response(StatusCode::BAD_REQUEST, "invalid query");
    };
    let skip = query.skip.unwrap_or(0).min(MAX_COMMENT_SKIP);
    let take = query
        .take
        .unwrap_or(MAX_COMMENT_TAKE)
        .clamp(1, MAX_COMMENT_TAKE);
    let outcome = content
        .list_comment_replies(&token, &post_uuid, &comment_uuid, skip, take)
        .await;
    read_response(&state, &session_id, outcome)
}

/// POST `/api/posts/{post_uuid}/comments`: create a comment or a reply.
pub async fn create_comment(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(post_uuid): Path<String>,
    headers: HeaderMap,
    body: Result<Json<NewCommentBody>, JsonRejection>,
) -> Response {
    let (content, token, session_id) = match write_guard(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let Some(post_uuid) = validated_uuid(&post_uuid) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid post uuid");
    };
    let body = match body {
        Ok(Json(body)) => body,
        Err(rejection) => {
            let status = if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
                StatusCode::PAYLOAD_TOO_LARGE
            } else {
                StatusCode::BAD_REQUEST
            };
            return error_response(status, "invalid comment body");
        }
    };
    let text = body.content.trim();
    if text.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "empty comment");
    }
    if text.chars().count() > MAX_COMMENT_CHARS {
        return error_response(StatusCode::BAD_REQUEST, "comment is too long");
    }
    let parent = body
        .parent_comment_uuid
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let parent = match parent {
        None => None,
        Some(value) if valid_uuid(value) => Some(value),
        Some(_) => return error_response(StatusCode::BAD_REQUEST, "invalid parent uuid"),
    };
    let outcome = content
        .create_comment(&token, &post_uuid, text, parent)
        .await;
    mutation_response(&state, &session_id, outcome)
}

/// POST `/api/posts/{post_uuid}/comments/{comment_uuid}/like`: like one comment.
pub async fn like_comment(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path((post_uuid, comment_uuid)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    comment_like(state, addr, post_uuid, comment_uuid, headers, true).await
}

/// DELETE `/api/posts/{post_uuid}/comments/{comment_uuid}/like`: unlike one comment.
pub async fn unlike_comment(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path((post_uuid, comment_uuid)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    comment_like(state, addr, post_uuid, comment_uuid, headers, false).await
}

async fn comment_like(
    state: ShellState,
    addr: SocketAddr,
    post_uuid: String,
    comment_uuid: String,
    headers: HeaderMap,
    like: bool,
) -> Response {
    let (content, token, session_id) = match write_guard(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let Some(post_uuid) = validated_uuid(&post_uuid) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid post uuid");
    };
    let Some(comment_uuid) = validated_uuid(&comment_uuid) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid comment uuid");
    };
    let outcome = content
        .set_comment_like(&token, &post_uuid, &comment_uuid, like)
        .await;
    mutation_response(&state, &session_id, outcome)
}

/// DELETE `/api/posts/{post_uuid}/comments/{comment_uuid}`: delete a comment.
pub async fn delete_comment(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path((post_uuid, comment_uuid)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let (content, token, session_id) = match write_guard(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let Some(post_uuid) = validated_uuid(&post_uuid) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid post uuid");
    };
    let Some(comment_uuid) = validated_uuid(&comment_uuid) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid comment uuid");
    };
    let outcome = content
        .delete_comment(&token, &post_uuid, &comment_uuid)
        .await;
    mutation_response(&state, &session_id, outcome)
}

fn validated_uuid(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    valid_uuid(trimmed).then(|| trimmed.to_string())
}

async fn read_guard(
    state: &ShellState,
    headers: &HeaderMap,
) -> Result<(Arc<dyn ContentUpstream>, String, String), Response> {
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
    Ok((content, token, session_id))
}

async fn write_guard(
    state: &ShellState,
    addr: SocketAddr,
    headers: &HeaderMap,
) -> Result<(Arc<dyn ContentUpstream>, String, String), Response> {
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
            "session is missing",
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
    Ok((content, token, session_id))
}

fn read_response(state: &ShellState, session_id: &str, outcome: ContentJsonOutcome) -> Response {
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

    const POST_UUID: &str = "0191a000-0000-7000-8000-0000000000b2";
    const COMMENT_UUID: &str = "0191a000-0000-7000-8000-0000000000c3";
    const SESSION_COOKIE: &str = "__Host-flora_refresh=session-1";
    const MUTATION_COOKIE: &str = "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1";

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

        fn list_post_comments<'a>(
            &'a self,
            access_token: &'a str,
            post_uuid: &'a str,
            skip: u32,
            take: u16,
            include_replies: bool,
        ) -> BoxFuture<'a, ContentJsonOutcome> {
            self.calls.lock().expect("calls").push(format!(
                "list:{access_token}:{post_uuid}:{skip}:{take}:{include_replies}"
            ));
            let outcome = self.read.clone();
            Box::pin(async move { outcome })
        }

        fn list_comment_replies<'a>(
            &'a self,
            access_token: &'a str,
            post_uuid: &'a str,
            comment_uuid: &'a str,
            skip: u32,
            take: u16,
        ) -> BoxFuture<'a, ContentJsonOutcome> {
            self.calls.lock().expect("calls").push(format!(
                "replies:{access_token}:{post_uuid}:{comment_uuid}:{skip}:{take}"
            ));
            let outcome = self.read.clone();
            Box::pin(async move { outcome })
        }

        fn create_comment<'a>(
            &'a self,
            access_token: &'a str,
            post_uuid: &'a str,
            content: &'a str,
            parent_comment_uuid: Option<&'a str>,
        ) -> BoxFuture<'a, PostReactionOutcome> {
            self.calls.lock().expect("calls").push(format!(
                "create:{access_token}:{post_uuid}:{content}:{}",
                parent_comment_uuid.unwrap_or("-")
            ));
            let outcome = self.mutation;
            Box::pin(async move { outcome })
        }

        fn set_comment_like<'a>(
            &'a self,
            access_token: &'a str,
            post_uuid: &'a str,
            comment_uuid: &'a str,
            like: bool,
        ) -> BoxFuture<'a, PostReactionOutcome> {
            self.calls.lock().expect("calls").push(format!(
                "like:{access_token}:{post_uuid}:{comment_uuid}:{like}"
            ));
            let outcome = self.mutation;
            Box::pin(async move { outcome })
        }

        fn delete_comment<'a>(
            &'a self,
            access_token: &'a str,
            post_uuid: &'a str,
            comment_uuid: &'a str,
        ) -> BoxFuture<'a, PostReactionOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("delete:{access_token}:{post_uuid}:{comment_uuid}"));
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
    async fn comment_reads_require_a_valid_uuid_and_a_session() {
        let stub = Stub::new(
            ContentJsonOutcome::Loaded(b"[]".to_vec()),
            PostReactionOutcome::Done,
        );

        let bad_post = send(
            state(Some(stub.clone())),
            get_request("/api/posts/not-a-uuid/comments", Some(SESSION_COOKIE)),
        )
        .await;
        assert_eq!(bad_post.status(), StatusCode::BAD_REQUEST);

        let bad_comment = send(
            state(Some(stub.clone())),
            get_request(
                &format!("/api/posts/{POST_UUID}/comments/not-a-uuid/replies"),
                Some(SESSION_COOKIE),
            ),
        )
        .await;
        assert_eq!(bad_comment.status(), StatusCode::BAD_REQUEST);

        let anonymous = send(
            state(Some(stub.clone())),
            get_request(&format!("/api/posts/{POST_UUID}/comments"), None),
        )
        .await;
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

        let no_upstream = send(
            state(None),
            get_request(
                &format!("/api/posts/{POST_UUID}/comments"),
                Some(SESSION_COOKIE),
            ),
        )
        .await;
        assert_eq!(no_upstream.status(), StatusCode::NOT_FOUND);

        assert!(stub.calls().is_empty());
    }

    #[tokio::test]
    async fn comment_reads_forward_clamped_query_with_private_headers() {
        let stub = Stub::new(
            ContentJsonOutcome::Loaded(br#"[{"commentUuid":"c1"}]"#.to_vec()),
            PostReactionOutcome::Done,
        );
        let response = send(
            state(Some(stub.clone())),
            get_request(
                &format!("/api/posts/{POST_UUID}/comments?skip=5000&take=999&includeReplies=false"),
                Some(SESSION_COOKIE),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some(PRIVATE_CACHE_CONTROL)
        );
        assert_eq!(
            response
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|value| value.to_str().ok()),
            Some("nosniff")
        );
        let bytes = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .expect("body");
        assert_eq!(bytes.as_ref(), br#"[{"commentUuid":"c1"}]"#);

        let replies = send(
            state(Some(stub.clone())),
            get_request(
                &format!("/api/posts/{POST_UUID}/comments/{COMMENT_UUID}/replies?take=999"),
                Some(SESSION_COOKIE),
            ),
        )
        .await;
        assert_eq!(replies.status(), StatusCode::OK);

        let unknown_query = send(
            state(Some(stub.clone())),
            get_request(
                &format!("/api/posts/{POST_UUID}/comments?extra=1"),
                Some(SESSION_COOKIE),
            ),
        )
        .await;
        assert_eq!(unknown_query.status(), StatusCode::BAD_REQUEST);

        assert_eq!(
            stub.calls(),
            vec![
                format!("list:access-1:{POST_UUID}:1000:100:false"),
                format!("replies:access-1:{POST_UUID}:{COMMENT_UUID}:0:100"),
            ]
        );
    }

    #[tokio::test]
    async fn comment_read_outcomes_map_to_closed_statuses() {
        let cases = [
            (ContentJsonOutcome::NotFound, StatusCode::NOT_FOUND),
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
                get_request(
                    &format!("/api/posts/{POST_UUID}/comments"),
                    Some(SESSION_COOKIE),
                ),
            )
            .await;
            assert_eq!(response.status(), expected, "outcome {outcome:?}");
            if outcome == ContentJsonOutcome::Unauthenticated {
                assert!(!session_is_live(&state, "session-1"));
            } else {
                assert!(session_is_live(&state, "session-1"));
            }
        }
    }

    #[tokio::test]
    async fn comment_writes_pass_the_gate_and_bound_the_body() {
        let stub = Stub::new(
            ContentJsonOutcome::Loaded(b"[]".to_vec()),
            PostReactionOutcome::Done,
        );
        let create_uri = format!("/api/posts/{POST_UUID}/comments");

        let no_csrf = send(
            state(Some(stub.clone())),
            post_request(
                &create_uri,
                Some(MUTATION_COOKIE),
                None,
                true,
                serde_json::json!({ "content": "hi" }),
            ),
        )
        .await;
        assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);

        let cross_origin = send(
            state(Some(stub.clone())),
            post_request(
                &create_uri,
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                false,
                serde_json::json!({ "content": "hi" }),
            ),
        )
        .await;
        assert_eq!(cross_origin.status(), StatusCode::FORBIDDEN);

        for bad in [
            serde_json::json!({ "content": "hi", "extra": 1 }),
            serde_json::json!({ "content": "   " }),
            serde_json::json!({ "content": "a".repeat(MAX_COMMENT_CHARS + 1) }),
            serde_json::json!({ "content": "ok", "parentCommentUuid": "nope" }),
        ] {
            let response = send(
                state(Some(stub.clone())),
                post_request(
                    &create_uri,
                    Some(MUTATION_COOKIE),
                    Some("csrf-1"),
                    true,
                    bad,
                ),
            )
            .await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        }

        let too_large = send(
            state(Some(stub.clone())),
            post_request(
                &create_uri,
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                serde_json::json!({ "content": "a".repeat(20_000) }),
            ),
        )
        .await;
        assert_eq!(too_large.status(), StatusCode::PAYLOAD_TOO_LARGE);

        assert!(
            stub.calls().is_empty(),
            "rejected input never reaches upstream"
        );

        let created = send(
            state(Some(stub.clone())),
            post_request(
                &create_uri,
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                serde_json::json!({ "content": "  привет  " }),
            ),
        )
        .await;
        assert_eq!(created.status(), StatusCode::NO_CONTENT);

        let replied = send(
            state(Some(stub.clone())),
            post_request(
                &create_uri,
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                serde_json::json!({ "content": "ответ", "parentCommentUuid": COMMENT_UUID }),
            ),
        )
        .await;
        assert_eq!(replied.status(), StatusCode::NO_CONTENT);

        let liked = send(
            state(Some(stub.clone())),
            post_request(
                &format!("/api/posts/{POST_UUID}/comments/{COMMENT_UUID}/like"),
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                serde_json::json!({}),
            ),
        )
        .await;
        assert_eq!(liked.status(), StatusCode::NO_CONTENT);

        let unliked = send(
            state(Some(stub.clone())),
            delete_request(
                &format!("/api/posts/{POST_UUID}/comments/{COMMENT_UUID}/like"),
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
            ),
        )
        .await;
        assert_eq!(unliked.status(), StatusCode::NO_CONTENT);

        let deleted = send(
            state(Some(stub.clone())),
            delete_request(
                &format!("/api/posts/{POST_UUID}/comments/{COMMENT_UUID}"),
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
            ),
        )
        .await;
        assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

        let bad_uuid = send(
            state(Some(stub.clone())),
            delete_request(
                &format!("/api/posts/{POST_UUID}/comments/not-a-uuid"),
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
            ),
        )
        .await;
        assert_eq!(bad_uuid.status(), StatusCode::BAD_REQUEST);

        assert_eq!(
            stub.calls(),
            vec![
                format!("create:access-1:{POST_UUID}:привет:-"),
                format!("create:access-1:{POST_UUID}:ответ:{COMMENT_UUID}"),
                format!("like:access-1:{POST_UUID}:{COMMENT_UUID}:true"),
                format!("like:access-1:{POST_UUID}:{COMMENT_UUID}:false"),
                format!("delete:access-1:{POST_UUID}:{COMMENT_UUID}"),
            ]
        );
    }

    #[tokio::test]
    async fn comment_write_outcomes_map_to_closed_statuses() {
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
            let state = state(Some(Stub::new(ContentJsonOutcome::Unavailable, outcome)));
            let response = send(
                state.clone(),
                delete_request(
                    &format!("/api/posts/{POST_UUID}/comments/{COMMENT_UUID}"),
                    Some(MUTATION_COOKIE),
                    Some("csrf-1"),
                    true,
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
    }

    #[tokio::test]
    async fn comment_writes_are_rate_limited() {
        let stub = Stub::new(ContentJsonOutcome::Unavailable, PostReactionOutcome::Done);
        let state = state(Some(stub.clone()));
        let mut limited = false;
        for _ in 0..200 {
            let response = send(
                state.clone(),
                post_request(
                    &format!("/api/posts/{POST_UUID}/comments/{COMMENT_UUID}/like"),
                    Some(MUTATION_COOKIE),
                    Some("csrf-1"),
                    true,
                    serde_json::json!({}),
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
