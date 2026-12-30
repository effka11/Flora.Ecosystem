#![forbid(unsafe_code)]
//! Live privacy and blocklist actions for `/settings`
//! (`/api/auth/me/privacy`, `/api/auth/me/blocks`).
//!
//! Reads follow the read-only proxy contract: session cookie → access token →
//! capped upstream JSON with `private, no-store`. Mutations share the live
//! action gate: same-origin → CSRF double-submit → `actions_rate` → session
//! cookie → server-side access token → auth upstream. The privacy payload is a
//! closed field set with allow-listed values and a bounded body; blocklist
//! usernames are normalized and validated before they enter the upstream path.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Json;
use axum::body::Body;
use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_shell::auth_upstream::{AuthUpstream, BlocklistOutcome, PrivacyOutcome};
use flora_shell::csrf;
use flora_shell::epoch_check::ShellState;
use flora_shell::headers::{client_ip, is_same_origin_request};
use flora_shell::people_upstream::valid_follow_username;
use flora_shell::render::{COOKIE_VARY, PRIVATE_CACHE_CONTROL};
use flora_shell::session_guard::{self, AccessTokenOutcome};
use serde::Deserialize;

use crate::routes::session_cookie;

/// Maximum accepted privacy PATCH body (nine short string fields).
pub const PRIVACY_BODY_SIZE_LIMIT: usize = 8 * 1024;

/// Closed privacy PATCH payload (`UpdatePrivacyRequest` on `flora-users`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PrivacyPatch {
    friends_visibility: Option<String>,
    subscriptions_visibility: Option<String>,
    posts_visibility: Option<String>,
    likes_visibility: Option<String>,
    reposts_visibility: Option<String>,
    messages_from: Option<String>,
    comments_from: Option<String>,
    online_friends: Option<String>,
    online_strangers: Option<String>,
}

/// GET `/api/auth/me/privacy`: proxy the viewer's privacy settings.
pub async fn get_privacy(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    let (auth, token, session_id) = match read_guard(&state, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let outcome = match auth.read_privacy(&token).await {
        Ok(outcome) => outcome,
        Err(_) => PrivacyOutcome::Unavailable,
    };
    privacy_response(&state, &session_id, outcome)
}

/// PATCH `/api/auth/me/privacy`: update the viewer's privacy settings.
pub async fn update_privacy(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Result<Json<PrivacyPatch>, JsonRejection>,
) -> Response {
    let (auth, token, session_id) = match write_guard(&state, addr, &headers).await {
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
            return error_response(status, "invalid privacy body");
        }
    };
    let payload = match privacy_payload(&patch) {
        Ok(payload) => payload,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, message),
    };
    let outcome = match auth.update_privacy(&token, &payload).await {
        Ok(outcome) => outcome,
        Err(_) => PrivacyOutcome::Unavailable,
    };
    privacy_response(&state, &session_id, outcome)
}

/// GET `/api/auth/me/blocks`: proxy the viewer's blocklist.
pub async fn list_blocks(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    let (auth, token, session_id) = match read_guard(&state, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let outcome = match auth.list_blocks(&token).await {
        Ok(outcome) => outcome,
        Err(_) => BlocklistOutcome::Unavailable,
    };
    blocklist_read_response(&state, &session_id, outcome)
}

/// POST `/api/auth/me/blocks/{username}`: block one user.
pub async fn block_user(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(username): Path<String>,
    headers: HeaderMap,
) -> Response {
    blocklist_mutation(state, addr, username, headers, true).await
}

/// DELETE `/api/auth/me/blocks/{username}`: unblock one user.
pub async fn unblock_user(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(username): Path<String>,
    headers: HeaderMap,
) -> Response {
    blocklist_mutation(state, addr, username, headers, false).await
}

async fn blocklist_mutation(
    state: ShellState,
    addr: SocketAddr,
    username: String,
    headers: HeaderMap,
    block: bool,
) -> Response {
    let (auth, token, session_id) = match write_guard(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let Some(username) = normalize_block_username(&username) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid username");
    };
    let outcome = if block {
        auth.block_user(&token, &username).await
    } else {
        auth.unblock_user(&token, &username).await
    };
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(_) => BlocklistOutcome::Unavailable,
    };
    blocklist_mutation_response(&state, &session_id, outcome)
}

fn normalize_block_username(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_start_matches('@').to_ascii_lowercase();
    valid_follow_username(&trimmed).then_some(trimmed)
}

fn privacy_payload(patch: &PrivacyPatch) -> Result<serde_json::Value, &'static str> {
    let visibility: &[&str] = &["all", "friends", "none"];
    let messages: &[&str] = &["all", "friends"];
    let online: &[&str] = &["visible", "hidden"];
    let mut map = serde_json::Map::new();
    insert_choice(
        &mut map,
        "friendsVisibility",
        patch.friends_visibility.as_deref(),
        visibility,
        "friendsVisibility",
    )?;
    insert_choice(
        &mut map,
        "subscriptionsVisibility",
        patch.subscriptions_visibility.as_deref(),
        visibility,
        "subscriptionsVisibility",
    )?;
    insert_choice(
        &mut map,
        "postsVisibility",
        patch.posts_visibility.as_deref(),
        visibility,
        "postsVisibility",
    )?;
    insert_choice(
        &mut map,
        "likesVisibility",
        patch.likes_visibility.as_deref(),
        visibility,
        "likesVisibility",
    )?;
    insert_choice(
        &mut map,
        "repostsVisibility",
        patch.reposts_visibility.as_deref(),
        visibility,
        "repostsVisibility",
    )?;
    insert_choice(
        &mut map,
        "messagesFrom",
        patch.messages_from.as_deref(),
        messages,
        "messagesFrom",
    )?;
    insert_choice(
        &mut map,
        "commentsFrom",
        patch.comments_from.as_deref(),
        visibility,
        "commentsFrom",
    )?;
    insert_choice(
        &mut map,
        "onlineFriends",
        patch.online_friends.as_deref(),
        online,
        "onlineFriends",
    )?;
    insert_choice(
        &mut map,
        "onlineStrangers",
        patch.online_strangers.as_deref(),
        online,
        "onlineStrangers",
    )?;
    if map.is_empty() {
        return Err("empty privacy patch");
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

async fn read_guard(
    state: &ShellState,
    headers: &HeaderMap,
) -> Result<(Arc<dyn AuthUpstream>, String, String), Response> {
    let Some(auth) = state.auth.clone() else {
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
                "auth upstream is unavailable",
            ));
        }
    };
    Ok((auth, token, session_id))
}

async fn write_guard(
    state: &ShellState,
    addr: SocketAddr,
    headers: &HeaderMap,
) -> Result<(Arc<dyn AuthUpstream>, String, String), Response> {
    let Some(auth) = state.auth.clone() else {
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
                "auth upstream is unavailable",
            ));
        }
    };
    Ok((auth, token, session_id))
}

fn privacy_response(state: &ShellState, session_id: &str, outcome: PrivacyOutcome) -> Response {
    match outcome {
        PrivacyOutcome::Loaded(body) => json_response(body),
        PrivacyOutcome::Rejected => error_response(StatusCode::BAD_REQUEST, "rejected"),
        PrivacyOutcome::Unauthenticated => {
            state.sessions.remove_session(session_id);
            error_response(StatusCode::UNAUTHORIZED, "session is not active")
        }
        PrivacyOutcome::Unavailable => error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "auth upstream is unavailable",
        ),
    }
}

fn blocklist_read_response(
    state: &ShellState,
    session_id: &str,
    outcome: BlocklistOutcome,
) -> Response {
    match outcome {
        BlocklistOutcome::Loaded(body) => json_response(body),
        BlocklistOutcome::Unauthenticated => {
            state.sessions.remove_session(session_id);
            error_response(StatusCode::UNAUTHORIZED, "session is not active")
        }
        _ => error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "auth upstream is unavailable",
        ),
    }
}

fn blocklist_mutation_response(
    state: &ShellState,
    session_id: &str,
    outcome: BlocklistOutcome,
) -> Response {
    match outcome {
        BlocklistOutcome::Done => empty_response(StatusCode::NO_CONTENT),
        BlocklistOutcome::NotFound => error_response(StatusCode::NOT_FOUND, "user not found"),
        BlocklistOutcome::Rejected => error_response(StatusCode::BAD_REQUEST, "rejected"),
        BlocklistOutcome::Unauthenticated => {
            state.sessions.remove_session(session_id);
            error_response(StatusCode::UNAUTHORIZED, "session is not active")
        }
        BlocklistOutcome::Loaded(_) | BlocklistOutcome::Unavailable => error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "auth upstream is unavailable",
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
    use flora_client_api_contracts::{LoginRequest, RefreshRequest};
    use flora_shell::auth_upstream::{LoginOutcome, RefreshOutcome};
    use flora_shell::epoch_check::BoxFuture;
    use flora_shell::session_guard::session_is_live;
    use flora_shell::{
        AuthUpstreamError, MemorySessions, ReqwestEpochUpstream, SessionTokens, ShellPolicy,
        UpstreamKeyRing, service_jwt::unix_now,
    };
    use tower::ServiceExt;

    use super::*;
    use crate::routes::{RouteFlags, app_with};

    const SESSION_COOKIE: &str = "__Host-flora_refresh=session-1";
    const MUTATION_COOKIE: &str = "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1";

    struct StubAuth {
        privacy: PrivacyOutcome,
        blocklist: BlocklistOutcome,
        blocks_read: BlocklistOutcome,
        calls: Mutex<Vec<String>>,
    }

    impl StubAuth {
        fn new(privacy: PrivacyOutcome, blocklist: BlocklistOutcome) -> Arc<Self> {
            Self::with_blocks_read(privacy, blocklist, BlocklistOutcome::Loaded(b"[]".to_vec()))
        }

        fn with_blocks_read(
            privacy: PrivacyOutcome,
            blocklist: BlocklistOutcome,
            blocks_read: BlocklistOutcome,
        ) -> Arc<Self> {
            Arc::new(Self {
                privacy,
                blocklist,
                blocks_read,
                calls: Mutex::new(Vec::new()),
            })
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("calls").clone()
        }
    }

    impl AuthUpstream for StubAuth {
        fn login<'a>(
            &'a self,
            _request: &'a LoginRequest,
        ) -> BoxFuture<'a, Result<LoginOutcome, AuthUpstreamError>> {
            Box::pin(async { Ok(LoginOutcome::Unavailable) })
        }

        fn refresh<'a>(
            &'a self,
            _request: &'a RefreshRequest,
        ) -> BoxFuture<'a, Result<RefreshOutcome, AuthUpstreamError>> {
            Box::pin(async { Ok(RefreshOutcome::Rejected) })
        }

        fn logout<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<(), AuthUpstreamError>> {
            Box::pin(async { Ok(()) })
        }

        fn read_privacy<'a>(
            &'a self,
            access_token: &'a str,
        ) -> BoxFuture<'a, Result<PrivacyOutcome, AuthUpstreamError>> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("privacy_get:{access_token}"));
            let outcome = self.privacy.clone();
            Box::pin(async move { Ok(outcome) })
        }

        fn update_privacy<'a>(
            &'a self,
            access_token: &'a str,
            payload: &'a serde_json::Value,
        ) -> BoxFuture<'a, Result<PrivacyOutcome, AuthUpstreamError>> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("privacy_patch:{access_token}:{payload}"));
            let outcome = self.privacy.clone();
            Box::pin(async move { Ok(outcome) })
        }

        fn list_blocks<'a>(
            &'a self,
            access_token: &'a str,
        ) -> BoxFuture<'a, Result<BlocklistOutcome, AuthUpstreamError>> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("blocks_get:{access_token}"));
            let outcome = self.blocks_read.clone();
            Box::pin(async move { Ok(outcome) })
        }

        fn block_user<'a>(
            &'a self,
            access_token: &'a str,
            username: &'a str,
        ) -> BoxFuture<'a, Result<BlocklistOutcome, AuthUpstreamError>> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("block:{access_token}:{username}"));
            let outcome = self.blocklist.clone();
            Box::pin(async move { Ok(outcome) })
        }

        fn unblock_user<'a>(
            &'a self,
            access_token: &'a str,
            username: &'a str,
        ) -> BoxFuture<'a, Result<BlocklistOutcome, AuthUpstreamError>> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("unblock:{access_token}:{username}"));
            let outcome = self.blocklist.clone();
            Box::pin(async move { Ok(outcome) })
        }
    }

    fn state(stub: Option<Arc<StubAuth>>) -> ShellState {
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
            Some(stub) => state.with_auth(stub),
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
    async fn privacy_read_requires_a_session_and_a_patch_requires_the_gate() {
        let stub = StubAuth::new(
            PrivacyOutcome::Loaded(br#"{"friendsVisibility":"all"}"#.to_vec()),
            BlocklistOutcome::Done,
        );

        let anonymous = send(
            state(Some(stub.clone())),
            get_request("/api/auth/me/privacy", None),
        )
        .await;
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

        let no_upstream = send(
            state(None),
            get_request("/api/auth/me/privacy", Some(SESSION_COOKIE)),
        )
        .await;
        assert_eq!(no_upstream.status(), StatusCode::NOT_FOUND);

        let no_csrf = send(
            state(Some(stub.clone())),
            mutation_request(
                "PATCH",
                "/api/auth/me/privacy",
                Some(MUTATION_COOKIE),
                None,
                true,
                Some(serde_json::json!({ "friendsVisibility": "all" })),
            ),
        )
        .await;
        assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);

        let cross_origin = send(
            state(Some(stub.clone())),
            mutation_request(
                "PATCH",
                "/api/auth/me/privacy",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                false,
                Some(serde_json::json!({ "friendsVisibility": "all" })),
            ),
        )
        .await;
        assert_eq!(cross_origin.status(), StatusCode::FORBIDDEN);

        for bad in [
            serde_json::json!({}),
            serde_json::json!({ "friendsVisibility": "all", "extra": 1 }),
            serde_json::json!({ "friendsVisibility": "everyone" }),
            serde_json::json!({ "messagesFrom": "none" }),
            serde_json::json!({ "onlineFriends": "maybe" }),
        ] {
            let response = send(
                state(Some(stub.clone())),
                mutation_request(
                    "PATCH",
                    "/api/auth/me/privacy",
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
    }

    #[tokio::test]
    async fn privacy_round_trips_json_with_private_headers() {
        let body =
            br#"{"friendsVisibility":"friends","messagesFrom":"all","onlineStrangers":"hidden"}"#;
        let stub = StubAuth::new(
            PrivacyOutcome::Loaded(body.to_vec()),
            BlocklistOutcome::Done,
        );
        let get = send(
            state(Some(stub.clone())),
            get_request("/api/auth/me/privacy", Some(SESSION_COOKIE)),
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

        let patch = send(
            state(Some(stub.clone())),
            mutation_request(
                "PATCH",
                "/api/auth/me/privacy",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                Some(serde_json::json!({
                    "friendsVisibility": "Friends",
                    "messagesFrom": " ALL ",
                    "onlineStrangers": "hidden"
                })),
            ),
        )
        .await;
        assert_eq!(patch.status(), StatusCode::OK);

        let oversized = send(
            state(Some(stub.clone())),
            mutation_request(
                "PATCH",
                "/api/auth/me/privacy",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                Some(serde_json::json!({
                    "friendsVisibility": "all",
                    "padding": "a".repeat(20_000)
                })),
            ),
        )
        .await;
        assert_eq!(oversized.status(), StatusCode::PAYLOAD_TOO_LARGE);

        assert_eq!(
            stub.calls(),
            vec![
                "privacy_get:access-1".to_string(),
                "privacy_patch:access-1:{\"friendsVisibility\":\"friends\",\"messagesFrom\":\"all\",\"onlineStrangers\":\"hidden\"}".to_string(),
            ]
        );
    }

    #[tokio::test]
    async fn privacy_outcomes_map_to_closed_statuses() {
        let cases = [
            (PrivacyOutcome::Rejected, StatusCode::BAD_REQUEST),
            (PrivacyOutcome::Unauthenticated, StatusCode::UNAUTHORIZED),
            (PrivacyOutcome::Unavailable, StatusCode::SERVICE_UNAVAILABLE),
        ];
        for (outcome, expected) in cases {
            let state = state(Some(StubAuth::new(outcome.clone(), BlocklistOutcome::Done)));
            let response = send(
                state.clone(),
                get_request("/api/auth/me/privacy", Some(SESSION_COOKIE)),
            )
            .await;
            assert_eq!(response.status(), expected, "outcome {outcome:?}");
            if outcome == PrivacyOutcome::Unauthenticated {
                assert!(!session_is_live(&state, "session-1"));
            } else {
                assert!(session_is_live(&state, "session-1"));
            }
        }
    }

    #[tokio::test]
    async fn blocks_read_and_mutations_gate_and_normalize_usernames() {
        let stub = StubAuth::with_blocks_read(
            PrivacyOutcome::Loaded(b"{}".to_vec()),
            BlocklistOutcome::Done,
            BlocklistOutcome::Loaded(br#"[{"username":"spam"}]"#.to_vec()),
        );
        let list = send(
            state(Some(stub.clone())),
            get_request("/api/auth/me/blocks", Some(SESSION_COOKIE)),
        )
        .await;
        assert_eq!(list.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(list.into_body(), 4096)
            .await
            .expect("body");
        assert_eq!(bytes.as_ref(), br#"[{"username":"spam"}]"#);

        let anonymous = send(
            state(Some(stub.clone())),
            get_request("/api/auth/me/blocks", None),
        )
        .await;
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

        let no_csrf = send(
            state(Some(stub.clone())),
            mutation_request(
                "POST",
                "/api/auth/me/blocks/anna_moroz",
                Some(MUTATION_COOKIE),
                None,
                true,
                None,
            ),
        )
        .await;
        assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);

        for bad in ["@", "bad%20user", "%20"] {
            let response = send(
                state(Some(stub.clone())),
                mutation_request(
                    "POST",
                    &format!("/api/auth/me/blocks/{bad}"),
                    Some(MUTATION_COOKIE),
                    Some("csrf-1"),
                    true,
                    None,
                ),
            )
            .await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{bad}");
        }

        let blocked = send(
            state(Some(stub.clone())),
            mutation_request(
                "POST",
                "/api/auth/me/blocks/%40Anna_Moroz",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                None,
            ),
        )
        .await;
        assert_eq!(blocked.status(), StatusCode::NO_CONTENT);

        let unblocked = send(
            state(Some(stub.clone())),
            mutation_request(
                "DELETE",
                "/api/auth/me/blocks/anna_moroz",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                None,
            ),
        )
        .await;
        assert_eq!(unblocked.status(), StatusCode::NO_CONTENT);

        assert_eq!(
            stub.calls(),
            vec![
                "blocks_get:access-1".to_string(),
                "block:access-1:anna_moroz".to_string(),
                "unblock:access-1:anna_moroz".to_string(),
            ]
        );
    }

    #[tokio::test]
    async fn blocklist_outcomes_map_and_writes_are_rate_limited() {
        let cases = [
            (BlocklistOutcome::Done, StatusCode::NO_CONTENT),
            (BlocklistOutcome::NotFound, StatusCode::NOT_FOUND),
            (BlocklistOutcome::Rejected, StatusCode::BAD_REQUEST),
            (BlocklistOutcome::Unauthenticated, StatusCode::UNAUTHORIZED),
            (
                BlocklistOutcome::Unavailable,
                StatusCode::SERVICE_UNAVAILABLE,
            ),
        ];
        for (outcome, expected) in cases {
            let state = state(Some(StubAuth::new(
                PrivacyOutcome::Unavailable,
                outcome.clone(),
            )));
            let response = send(
                state.clone(),
                mutation_request(
                    "POST",
                    "/api/auth/me/blocks/anna_moroz",
                    Some(MUTATION_COOKIE),
                    Some("csrf-1"),
                    true,
                    None,
                ),
            )
            .await;
            assert_eq!(response.status(), expected, "outcome {outcome:?}");
            if outcome == BlocklistOutcome::Unauthenticated {
                assert!(!session_is_live(&state, "session-1"));
            } else {
                assert!(session_is_live(&state, "session-1"));
            }
        }

        let read_cases = [
            (BlocklistOutcome::Loaded(b"[]".to_vec()), StatusCode::OK),
            (BlocklistOutcome::Unauthenticated, StatusCode::UNAUTHORIZED),
            (
                BlocklistOutcome::Unavailable,
                StatusCode::SERVICE_UNAVAILABLE,
            ),
        ];
        for (outcome, expected) in read_cases {
            let state = state(Some(StubAuth::with_blocks_read(
                PrivacyOutcome::Unavailable,
                BlocklistOutcome::Done,
                outcome.clone(),
            )));
            let response = send(
                state.clone(),
                get_request("/api/auth/me/blocks", Some(SESSION_COOKIE)),
            )
            .await;
            assert_eq!(response.status(), expected, "outcome {outcome:?}");
        }

        let stub = StubAuth::new(PrivacyOutcome::Unavailable, BlocklistOutcome::Done);
        let state = state(Some(stub.clone()));
        let mut limited = false;
        for _ in 0..200 {
            let response = send(
                state.clone(),
                mutation_request(
                    "POST",
                    "/api/auth/me/blocks/anna_moroz",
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
