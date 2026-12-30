#![forbid(unsafe_code)]
//! `GET /api/posts/{post_uuid}/video/status` — read-only proxy for the live
//! script's transcoding poll (`data-flora-video-poll` on processing plates).
//!
//! The route is side-effect free and needs no CSRF gate: it requires the
//! session cookie, resolves the server-side access token and forwards the
//! closed upstream JSON body with `private, no-store` headers. An upstream
//! auth failure drops the shell session.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_shell::content_upstream::VideoStatusOutcome;
use flora_shell::epoch_check::ShellState;
use flora_shell::ids::valid_uuid;
use flora_shell::render::{COOKIE_VARY, PRIVATE_CACHE_CONTROL};
use flora_shell::session_guard::{self, AccessTokenOutcome};

use crate::routes::session_cookie;

/// GET `/api/posts/{post_uuid}/video/status`: poll one processing video.
pub async fn status(
    State(state): State<ShellState>,
    Path(post_uuid): Path<String>,
    headers: HeaderMap,
) -> Response {
    let Some(content) = state.content.clone() else {
        return not_found();
    };
    let trimmed = post_uuid.trim();
    if !valid_uuid(trimmed) {
        return error_response(StatusCode::BAD_REQUEST, "invalid post uuid");
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return error_response(StatusCode::UNAUTHORIZED, "session cookie is missing");
    };
    let token = match session_guard::access_token(&state, &session_id).await {
        AccessTokenOutcome::Token(token) => token,
        AccessTokenOutcome::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            return error_response(StatusCode::UNAUTHORIZED, "session is not active");
        }
        AccessTokenOutcome::Unavailable => {
            return error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "content upstream is unavailable",
            );
        }
    };
    match content.post_video_status(&token, trimmed).await {
        VideoStatusOutcome::Loaded(body) => json_response(body),
        VideoStatusOutcome::NotFound => {
            error_response(StatusCode::NOT_FOUND, "video status not found")
        }
        VideoStatusOutcome::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            error_response(StatusCode::UNAUTHORIZED, "session is not active")
        }
        VideoStatusOutcome::Unavailable => error_response(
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
    use flora_client_api_contracts::CreatePostRequest;
    use flora_shell::content_upstream::{ContentUpstream, ContentUpstreamError, CreatePostOutcome};
    use flora_shell::epoch_check::BoxFuture;
    use flora_shell::{
        MemorySessions, ReqwestEpochUpstream, SessionTokens, ShellPolicy, UpstreamKeyRing,
        service_jwt::unix_now,
    };
    use tower::ServiceExt;

    use super::*;
    use crate::routes::{RouteFlags, app_with};

    const POST_UUID: &str = "0191a000-0000-7000-8000-0000000000b2";
    const SESSION_COOKIE: &str = "__Host-flora_refresh=session-1";

    struct Stub {
        outcome: VideoStatusOutcome,
        calls: Mutex<Vec<String>>,
    }

    impl Stub {
        fn new(outcome: VideoStatusOutcome) -> std::sync::Arc<Self> {
            std::sync::Arc::new(Self {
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
        ) -> BoxFuture<'a, Result<CreatePostOutcome, ContentUpstreamError>> {
            Box::pin(async { Ok(CreatePostOutcome::Unavailable) })
        }

        fn post_video_status<'a>(
            &'a self,
            access_token: &'a str,
            post_uuid: &'a str,
        ) -> BoxFuture<'a, VideoStatusOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("status:{access_token}:{post_uuid}"));
            let outcome = self.outcome.clone();
            Box::pin(async move { outcome })
        }
    }

    fn state(stub: Option<std::sync::Arc<Stub>>) -> ShellState {
        let sessions = std::sync::Arc::new(MemorySessions::new());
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
            std::sync::Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base")),
            std::sync::Arc::new(
                UpstreamKeyRing::new("kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
            ),
        );
        match stub {
            Some(stub) => state.with_content(stub),
            None => state,
        }
    }

    fn request(uri: &str, cookie: Option<&str>) -> Request<Body> {
        let mut builder = Request::builder().method("GET").uri(uri);
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        builder.body(Body::empty()).expect("request")
    }

    async fn send(state: ShellState, request: Request<Body>) -> Response {
        app_with(RouteFlags::all())
            .with_state(state)
            .oneshot(request)
            .await
            .expect("response")
    }

    #[tokio::test]
    async fn video_status_requires_a_valid_uuid_and_a_session() {
        let stub = Stub::new(VideoStatusOutcome::Loaded(b"{}".to_vec()));

        let invalid = send(
            state(Some(stub.clone())),
            request("/api/posts/not-a-uuid/video/status", Some(SESSION_COOKIE)),
        )
        .await;
        assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);

        let anonymous = send(
            state(Some(stub.clone())),
            request(&format!("/api/posts/{POST_UUID}/video/status"), None),
        )
        .await;
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

        assert!(stub.calls().is_empty());
    }

    #[tokio::test]
    async fn video_status_is_forwarded_with_private_headers() {
        let body =
            br#"{"videoUuid":"v1","status":"ready","width":640,"height":360,"durationMs":1000}"#;
        let stub = Stub::new(VideoStatusOutcome::Loaded(body.to_vec()));
        let response = send(
            state(Some(stub.clone())),
            request(
                &format!("/api/posts/{POST_UUID}/video/status"),
                Some(SESSION_COOKIE),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some(PRIVATE_CACHE_CONTROL)
        );
        assert_eq!(
            response
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        let bytes = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .expect("body");
        assert_eq!(bytes.as_ref(), body);
        assert_eq!(stub.calls(), vec![format!("status:access-1:{POST_UUID}")]);
    }

    #[tokio::test]
    async fn video_status_maps_closed_outcomes() {
        let not_found = send(
            state(Some(Stub::new(VideoStatusOutcome::NotFound))),
            request(
                &format!("/api/posts/{POST_UUID}/video/status"),
                Some(SESSION_COOKIE),
            ),
        )
        .await;
        assert_eq!(not_found.status(), StatusCode::NOT_FOUND);

        let unauthenticated = send(
            state(Some(Stub::new(VideoStatusOutcome::Unauthenticated))),
            request(
                &format!("/api/posts/{POST_UUID}/video/status"),
                Some(SESSION_COOKIE),
            ),
        )
        .await;
        assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);

        let unavailable = send(
            state(Some(Stub::new(VideoStatusOutcome::Unavailable))),
            request(
                &format!("/api/posts/{POST_UUID}/video/status"),
                Some(SESSION_COOKIE),
            ),
        )
        .await;
        assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);

        let no_upstream = send(
            state(None),
            request(
                &format!("/api/posts/{POST_UUID}/video/status"),
                Some(SESSION_COOKIE),
            ),
        )
        .await;
        assert_eq!(no_upstream.status(), StatusCode::NOT_FOUND);
    }
}
