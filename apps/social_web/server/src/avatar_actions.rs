#![forbid(unsafe_code)]
//! Settings avatar mutations: `POST` / `DELETE /api/auth/profile/avatar`.
//!
//! The live script drives these endpoints from the avatar block on
//! `/settings` (`data-flora-avatar-upload` / `data-flora-avatar-delete`). Every
//! request passes the same gate as the other live actions: same-origin → CSRF
//! double-submit → per-IP action limit → session cookie → server-side access
//! token → auth upstream. The upload is capped before parsing and only
//! JPEG/PNG/WebP content types are forwarded. Responses are `private,
//! no-store`, vary on the cookie and carry no CORS headers; an upstream auth
//! failure drops the shell session.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{ConnectInfo, Multipart, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_shell::AccountOutcome;
use flora_shell::auth_upstream::AuthUpstream;
use flora_shell::csrf;
use flora_shell::epoch_check::ShellState;
use flora_shell::headers::is_same_origin_request;
use flora_shell::render::{COOKIE_VARY, PRIVATE_CACHE_CONTROL};
use flora_shell::session_guard::{self, AccessTokenOutcome};

use crate::routes::session_cookie;

/// 2 MiB image cap plus multipart framing headroom (same ceiling as
/// `flora_users::AVATAR_BODY_LIMIT`).
pub const AVATAR_BODY_LIMIT: usize = 2 * 1024 * 1024 + 64 * 1024;

/// Maximum accepted avatar image bytes (bytes beyond the cap are rejected
/// before the upstream call even when the multipart framing fits).
pub const MAX_AVATAR_BYTES: usize = 2 * 1024 * 1024;

struct AvatarGuard {
    auth: Arc<dyn AuthUpstream>,
    access_token: String,
    session_id: String,
}

struct AvatarFile {
    content_type: String,
    bytes: Vec<u8>,
}

/// POST `/api/auth/profile/avatar`: upload a new avatar image.
pub async fn upload(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    multipart: Result<Multipart, MultipartRejection>,
) -> Response {
    let guard = match authorize(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let Ok(multipart) = multipart else {
        return error_response(StatusCode::BAD_REQUEST, "invalid multipart body");
    };
    let file = match parse_avatar_file(multipart).await {
        Ok(Some(file)) => file,
        Ok(None) => return error_response(StatusCode::BAD_REQUEST, "avatar file is missing"),
        Err(response) => return response,
    };
    let outcome = match guard
        .auth
        .upload_avatar(&guard.access_token, &file.content_type, &file.bytes)
        .await
    {
        Ok(outcome) => outcome,
        Err(_) => AccountOutcome::Unavailable,
    };
    account_response(&state, &guard.session_id, outcome)
}

/// DELETE `/api/auth/profile/avatar`: remove the current avatar.
pub async fn delete(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let guard = match authorize(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let outcome = match guard.auth.delete_avatar(&guard.access_token).await {
        Ok(outcome) => outcome,
        Err(_) => AccountOutcome::Unavailable,
    };
    account_response(&state, &guard.session_id, outcome)
}

async fn authorize(
    state: &ShellState,
    addr: SocketAddr,
    headers: &HeaderMap,
) -> Result<AvatarGuard, Response> {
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
                "auth upstream is unavailable",
            ));
        }
    };
    Ok(AvatarGuard {
        auth,
        access_token: token,
        session_id,
    })
}

async fn parse_avatar_file(mut multipart: Multipart) -> Result<Option<AvatarFile>, Response> {
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| error_response(StatusCode::BAD_REQUEST, "invalid multipart body"))?
    {
        if field.name() != Some("file") {
            continue;
        }
        let content_type = field
            .content_type()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(
            content_type.as_str(),
            "image/jpeg" | "image/png" | "image/webp"
        ) {
            return Err(error_response(
                StatusCode::BAD_REQUEST,
                "unsupported avatar type",
            ));
        }
        let bytes = field
            .bytes()
            .await
            .map_err(|_| error_response(StatusCode::BAD_REQUEST, "invalid multipart body"))?;
        if bytes.is_empty() {
            return Ok(None);
        }
        if bytes.len() > MAX_AVATAR_BYTES {
            return Err(error_response(
                StatusCode::BAD_REQUEST,
                "avatar file is too large",
            ));
        }
        return Ok(Some(AvatarFile {
            content_type,
            bytes: bytes.to_vec(),
        }));
    }
    Ok(None)
}

fn account_response(state: &ShellState, session_id: &str, outcome: AccountOutcome) -> Response {
    match outcome {
        AccountOutcome::Done => empty_response(StatusCode::NO_CONTENT),
        AccountOutcome::Rejected => error_response(StatusCode::BAD_REQUEST, "rejected"),
        AccountOutcome::Unauthenticated => {
            state.sessions.remove_session(session_id);
            error_response(StatusCode::UNAUTHORIZED, "session is not active")
        }
        AccountOutcome::Unavailable => error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "auth upstream is unavailable",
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

    use axum::http::Request;
    use ed25519_dalek::SigningKey;
    use flora_client_api_contracts::{LoginRequest, RefreshRequest};
    use flora_shell::auth_upstream::{LoginOutcome, RefreshOutcome};
    use flora_shell::epoch_check::BoxFuture;
    use flora_shell::{
        AuthUpstream, AuthUpstreamError, MemorySessions, ReqwestEpochUpstream, SessionTokens,
        ShellPolicy, UpstreamKeyRing, service_jwt::unix_now,
    };
    use tower::ServiceExt;

    use super::*;
    use crate::routes::{RouteFlags, app_with};

    const MUTATION_COOKIE: &str = "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1";

    struct StubAuth {
        outcome: AccountOutcome,
        calls: Mutex<Vec<String>>,
    }

    impl StubAuth {
        fn new(outcome: AccountOutcome) -> Arc<Self> {
            Arc::new(Self {
                outcome,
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

        fn upload_avatar<'a>(
            &'a self,
            access_token: &'a str,
            content_type: &'a str,
            bytes: &'a [u8],
        ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
            self.calls.lock().expect("calls").push(format!(
                "upload:{access_token}:{content_type}:{}",
                bytes.len()
            ));
            let outcome = self.outcome;
            Box::pin(async move { Ok(outcome) })
        }

        fn delete_avatar<'a>(
            &'a self,
            access_token: &'a str,
        ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("delete:{access_token}"));
            let outcome = self.outcome;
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

    fn multipart_body(content_type: &str, data: &str) -> String {
        format!(
            "--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"avatar\"\r\nContent-Type: {content_type}\r\n\r\n{data}\r\n--B--\r\n"
        )
    }

    fn upload_request(
        cookie: Option<&str>,
        csrf: Option<&str>,
        origin: bool,
        content_type: &str,
        data: &str,
    ) -> Request<Body> {
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/auth/profile/avatar")
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=B");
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
            .body(Body::from(multipart_body(content_type, data)))
            .expect("request")
    }

    fn delete_request(cookie: Option<&str>, csrf: Option<&str>, origin: bool) -> Request<Body> {
        let mut builder = Request::builder()
            .method("DELETE")
            .uri("/api/auth/profile/avatar");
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
    async fn upload_requires_same_origin_and_csrf_and_session() {
        let stub = StubAuth::new(AccountOutcome::Done);

        let cross_origin = send(
            state(Some(stub.clone())),
            upload_request(
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                false,
                "image/png",
                "png",
            ),
        )
        .await;
        assert_eq!(cross_origin.status(), StatusCode::FORBIDDEN);

        let no_csrf = send(
            state(Some(stub.clone())),
            upload_request(Some(MUTATION_COOKIE), None, true, "image/png", "png"),
        )
        .await;
        assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);

        let no_session = send(
            state(Some(stub.clone())),
            upload_request(
                Some("__Host-flora_csrf=csrf-1"),
                Some("csrf-1"),
                true,
                "image/png",
                "png",
            ),
        )
        .await;
        assert_eq!(no_session.status(), StatusCode::UNAUTHORIZED);

        assert!(stub.calls().is_empty());
    }

    #[tokio::test]
    async fn upload_rejects_unsupported_types_before_the_upstream() {
        let stub = StubAuth::new(AccountOutcome::Done);
        let bad_type = send(
            state(Some(stub.clone())),
            upload_request(
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                "text/html",
                "hello",
            ),
        )
        .await;
        assert_eq!(bad_type.status(), StatusCode::BAD_REQUEST);
        assert!(stub.calls().is_empty());
    }

    #[tokio::test]
    async fn upload_and_delete_proxy_the_avatar_mutation() {
        let stub = StubAuth::new(AccountOutcome::Done);
        let uploaded = send(
            state(Some(stub.clone())),
            upload_request(
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                "image/png",
                "pngdata",
            ),
        )
        .await;
        assert_eq!(uploaded.status(), StatusCode::NO_CONTENT);
        assert!(
            stub.calls()
                .contains(&"upload:access-1:image/png:7".to_string())
        );

        let deleted = send(
            state(Some(stub.clone())),
            delete_request(Some(MUTATION_COOKIE), Some("csrf-1"), true),
        )
        .await;
        assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
        assert!(stub.calls().contains(&"delete:access-1".to_string()));
    }

    #[tokio::test]
    async fn avatar_outcomes_and_missing_upstream_map_to_closed_statuses() {
        let rejected = send(
            state(Some(StubAuth::new(AccountOutcome::Rejected))),
            delete_request(Some(MUTATION_COOKIE), Some("csrf-1"), true),
        )
        .await;
        assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);

        let unauthenticated = send(
            state(Some(StubAuth::new(AccountOutcome::Unauthenticated))),
            delete_request(Some(MUTATION_COOKIE), Some("csrf-1"), true),
        )
        .await;
        assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);

        let unavailable = send(
            state(Some(StubAuth::new(AccountOutcome::Unavailable))),
            delete_request(Some(MUTATION_COOKIE), Some("csrf-1"), true),
        )
        .await;
        assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);

        let no_upstream = send(
            state(None),
            delete_request(Some(MUTATION_COOKIE), Some("csrf-1"), true),
        )
        .await;
        assert_eq!(no_upstream.status(), StatusCode::NOT_FOUND);
    }
}
