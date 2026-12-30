#![forbid(unsafe_code)]
//! Same-origin, CSRF-checked follow/unfollow and dismiss mutations for the
//! people directory and public profiles (`/api/people/follow`, `/api/people/dismiss`).
//!
//! The live script drives these endpoints from `data-flora-follow` /
//! `data-flora-dismiss` controls. Every request passes the same gate as the
//! notifications data plane: same-origin → CSRF double-submit → per-IP action
//! limit → session cookie → server-side access token → upstream mutation.
//! Responses are `private, no-store`, vary on the cookie and carry no CORS
//! headers; an upstream auth failure drops the shell session.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Json;
use axum::body::Body;
use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_shell::csrf;
use flora_shell::epoch_check::ShellState;
use flora_shell::headers::is_same_origin_request;
use flora_shell::people_upstream::{
    PeopleMutationOutcome, PeopleUpstream, valid_follow_username, valid_user_uuid,
};
use flora_shell::render::{COOKIE_VARY, PRIVATE_CACHE_CONTROL};
use flora_shell::session_guard::{self, AccessTokenOutcome};
use serde::Deserialize;

use crate::routes::session_cookie;

/// `POST /api/people/follow` JSON body.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FollowBody {
    username: String,
    follow: bool,
}

/// `POST /api/people/dismiss` JSON body.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DismissBody {
    user_uuid: String,
}

struct ActionGuard {
    people: Arc<dyn PeopleUpstream>,
    access_token: String,
    session_id: String,
}

/// POST `/api/people/follow`: follow or unfollow one username.
pub async fn follow(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Result<Json<FollowBody>, JsonRejection>,
) -> Response {
    let guard = match authorize(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let Ok(Json(body)) = body else {
        return error_response(StatusCode::BAD_REQUEST, "invalid follow body");
    };
    let username = body
        .username
        .trim()
        .trim_start_matches('@')
        .to_ascii_lowercase();
    if !valid_follow_username(&username) {
        return error_response(StatusCode::BAD_REQUEST, "invalid username");
    }
    let outcome = guard
        .people
        .set_follow(&guard.access_token, &username, body.follow)
        .await;
    mutation_response(&state, &guard.session_id, outcome)
}

/// POST `/api/people/dismiss`: hide one recommended user.
pub async fn dismiss(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Result<Json<DismissBody>, JsonRejection>,
) -> Response {
    let guard = match authorize(&state, addr, &headers).await {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let Ok(Json(body)) = body else {
        return error_response(StatusCode::BAD_REQUEST, "invalid dismiss body");
    };
    let user_uuid = body.user_uuid.trim().to_string();
    if !valid_user_uuid(&user_uuid) {
        return error_response(StatusCode::BAD_REQUEST, "invalid user uuid");
    }
    let outcome = guard
        .people
        .dismiss_user(&guard.access_token, &user_uuid)
        .await;
    mutation_response(&state, &guard.session_id, outcome)
}

async fn authorize(
    state: &ShellState,
    addr: SocketAddr,
    headers: &HeaderMap,
) -> Result<ActionGuard, Response> {
    let Some(people) = state.people.clone() else {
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
                "people upstream is unavailable",
            ));
        }
    };
    Ok(ActionGuard {
        people,
        access_token: token,
        session_id,
    })
}

fn mutation_response(
    state: &ShellState,
    session_id: &str,
    outcome: PeopleMutationOutcome,
) -> Response {
    match outcome {
        PeopleMutationOutcome::Done => empty_response(StatusCode::NO_CONTENT),
        PeopleMutationOutcome::NotFound => error_response(StatusCode::NOT_FOUND, "user not found"),
        PeopleMutationOutcome::Rejected => error_response(StatusCode::BAD_REQUEST, "rejected"),
        PeopleMutationOutcome::Unauthenticated => {
            state.sessions.remove_session(session_id);
            error_response(StatusCode::UNAUTHORIZED, "session is not active")
        }
        PeopleMutationOutcome::Unavailable => error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "people upstream is unavailable",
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
    use flora_shell::epoch_check::BoxFuture;
    use flora_shell::people_upstream::{PeopleOutcome, PeopleUpstreamError, RecommendedUsersDto};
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
    const USER_UUID: &str = "0191a000-0000-7000-8000-0000000000a1";

    struct Stub {
        outcome: PeopleMutationOutcome,
        calls: Mutex<Vec<String>>,
    }

    impl Stub {
        fn new(outcome: PeopleMutationOutcome) -> Arc<Self> {
            Arc::new(Self {
                outcome,
                calls: Mutex::new(Vec::new()),
            })
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("calls").clone()
        }
    }

    impl PeopleUpstream for Stub {
        fn search<'a>(
            &'a self,
            _access_token: &'a str,
            _query: &'a str,
            _skip: u32,
            _take: u16,
        ) -> BoxFuture<
            'a,
            Result<
                PeopleOutcome<Vec<flora_shell::people_upstream::UserSearchItemDto>>,
                PeopleUpstreamError,
            >,
        > {
            Box::pin(async { Ok(PeopleOutcome::Unavailable) })
        }

        fn recommended<'a>(
            &'a self,
            _access_token: &'a str,
            _take: u16,
        ) -> BoxFuture<'a, Result<PeopleOutcome<RecommendedUsersDto>, PeopleUpstreamError>>
        {
            Box::pin(async { Ok(PeopleOutcome::Unavailable) })
        }

        fn set_follow<'a>(
            &'a self,
            access_token: &'a str,
            username: &'a str,
            follow: bool,
        ) -> BoxFuture<'a, PeopleMutationOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("follow:{access_token}:{username}:{follow}"));
            let outcome = self.outcome;
            Box::pin(async move { outcome })
        }

        fn dismiss_user<'a>(
            &'a self,
            access_token: &'a str,
            user_uuid: &'a str,
        ) -> BoxFuture<'a, PeopleMutationOutcome> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("dismiss:{access_token}:{user_uuid}"));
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
            Some(stub) => state.with_people(stub),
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

    async fn send(state: ShellState, request: Request<Body>) -> Response {
        app_with(RouteFlags::all())
            .with_state(state)
            .oneshot(request)
            .await
            .expect("response")
    }

    #[tokio::test]
    async fn follow_requires_same_origin_and_csrf_before_any_upstream_call() {
        let stub = Stub::new(PeopleMutationOutcome::Done);
        let body = serde_json::json!({ "username": "anna_moroz", "follow": true });
        let forbidden = send(
            state(Some(Arc::clone(&stub))),
            post_request(
                "/api/people/follow",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                false,
                body.clone(),
            ),
        )
        .await;
        assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
        let no_csrf = send(
            state(Some(Arc::clone(&stub))),
            post_request(
                "/api/people/follow",
                Some(SESSION_COOKIE),
                None,
                true,
                body.clone(),
            ),
        )
        .await;
        assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);
        let mismatch = send(
            state(Some(Arc::clone(&stub))),
            post_request(
                "/api/people/follow",
                Some(MUTATION_COOKIE),
                Some("csrf-2"),
                true,
                body.clone(),
            ),
        )
        .await;
        assert_eq!(mismatch.status(), StatusCode::FORBIDDEN);
        assert!(stub.calls().is_empty());

        let ok = send(
            state(Some(Arc::clone(&stub))),
            post_request(
                "/api/people/follow",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                body,
            ),
        )
        .await;
        assert_eq!(ok.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            ok.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some(PRIVATE_CACHE_CONTROL)
        );
        assert_eq!(
            stub.calls(),
            vec!["follow:access-1:anna_moroz:true".to_string()]
        );
    }

    #[tokio::test]
    async fn follow_validates_input_and_maps_upstream_outcomes() {
        let stub = Stub::new(PeopleMutationOutcome::Done);
        for username in ["", "../etc", "a b", "a/b", "anna!"] {
            let response = send(
                state(Some(Arc::clone(&stub))),
                post_request(
                    "/api/people/follow",
                    Some(MUTATION_COOKIE),
                    Some("csrf-1"),
                    true,
                    serde_json::json!({ "username": username, "follow": true }),
                ),
            )
            .await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{username}");
        }
        assert!(stub.calls().is_empty());

        let body = serde_json::json!({ "username": "@Anna_Moroz", "follow": false });
        let cases = [
            (PeopleMutationOutcome::Done, StatusCode::NO_CONTENT),
            (PeopleMutationOutcome::NotFound, StatusCode::NOT_FOUND),
            (PeopleMutationOutcome::Rejected, StatusCode::BAD_REQUEST),
            (
                PeopleMutationOutcome::Unauthenticated,
                StatusCode::UNAUTHORIZED,
            ),
            (
                PeopleMutationOutcome::Unavailable,
                StatusCode::SERVICE_UNAVAILABLE,
            ),
        ];
        for (outcome, expected) in cases {
            let response = send(
                state(Some(Stub::new(outcome))),
                post_request(
                    "/api/people/follow",
                    Some(MUTATION_COOKIE),
                    Some("csrf-1"),
                    true,
                    body.clone(),
                ),
            )
            .await;
            assert_eq!(response.status(), expected, "{outcome:?}");
            assert_eq!(
                response
                    .headers()
                    .get(header::CACHE_CONTROL)
                    .and_then(|v| v.to_str().ok()),
                Some(PRIVATE_CACHE_CONTROL)
            );
        }

        // Upstream auth failure drops the shell session.
        let dead = state(Some(Stub::new(PeopleMutationOutcome::Unauthenticated)));
        let response = send(
            dead.clone(),
            post_request(
                "/api/people/follow",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                body,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(!session_is_live(&dead, "session-1"));
    }

    #[tokio::test]
    async fn dismiss_validates_uuid_and_maps_outcome() {
        let stub = Stub::new(PeopleMutationOutcome::Done);
        let bad = send(
            state(Some(Arc::clone(&stub))),
            post_request(
                "/api/people/dismiss",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                serde_json::json!({ "user_uuid": "../x" }),
            ),
        )
        .await;
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
        assert!(stub.calls().is_empty());

        let ok = send(
            state(Some(Arc::clone(&stub))),
            post_request(
                "/api/people/dismiss",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                serde_json::json!({ "user_uuid": USER_UUID }),
            ),
        )
        .await;
        assert_eq!(ok.status(), StatusCode::NO_CONTENT);
        assert_eq!(stub.calls(), vec![format!("dismiss:access-1:{USER_UUID}")]);
    }

    #[tokio::test]
    async fn actions_are_rate_limited_and_unmounted_without_upstream() {
        let mut limited = state(Some(Stub::new(PeopleMutationOutcome::Done)));
        limited.actions_rate = Arc::new(flora_shell::epoch_check::RateLimiter::new(1));
        let body = serde_json::json!({ "username": "anna_moroz", "follow": true });
        let first = send(
            limited.clone(),
            post_request(
                "/api/people/follow",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                body.clone(),
            ),
        )
        .await;
        assert_eq!(first.status(), StatusCode::NO_CONTENT);
        let second = send(
            limited,
            post_request(
                "/api/people/follow",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                body.clone(),
            ),
        )
        .await;
        assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            second
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok()),
            Some("60")
        );

        let unmounted = send(
            state(None),
            post_request(
                "/api/people/follow",
                Some(MUTATION_COOKIE),
                Some("csrf-1"),
                true,
                body,
            ),
        )
        .await;
        assert_eq!(unmounted.status(), StatusCode::NOT_FOUND);
    }
}
