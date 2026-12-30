#![forbid(unsafe_code)]
//! `/people` handler backed by `/api/auth/users/search` and recommended users.
//!
//! The page is signed-in only: an empty query reads the viewer's recommended
//! users, a non-blank query searches users by name or username. Both requests
//! use the shell-held Bearer access token. A dead token drops the session and
//! redirects to the login form; a transport, status or contract fault fails
//! closed with the localized retry page (`503`) while keeping the session.

use std::sync::Arc;

use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_shell::epoch_check::ShellState;
use flora_shell::people_upstream::{
    FollowUserDto, PeopleOutcome, PeopleUpstream, UserSearchItemDto, valid_follow_username,
};
use flora_shell::render::ERROR_CACHE_CONTROL;
use flora_shell::session_guard::{self, AccessTokenOutcome};
use serde::Deserialize;
use social_web_view::content::{self, ErrorKind, PeopleTabSource, PersonIdentity, Route};
use social_web_view::i18n::Locale;

use crate::routes::{
    PEOPLE_QUERY_MAX_CHARS, PageSession, locale, page_data, page_session, redirect_to_login,
    respond, respond_content, session_cookie,
};

/// Number of search rows requested from the upstream.
const PEOPLE_SEARCH_TAKE: u16 = 40;

/// Number of recommended users requested from the upstream.
const PEOPLE_RECOMMENDED_TAKE: u16 = 40;

/// Query of `/people`; unknown parameters are ignored. A repeated `q` is a
/// duplicate field, which serde rejects and the handler answers as a localized
/// `InvalidQuery` page.
#[derive(Debug, Deserialize)]
pub struct PeopleParams {
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    tab: Option<String>,
}

/// GET `/people`: search results or the viewer's recommended users.
pub async fn show(
    State(state): State<ShellState>,
    headers: HeaderMap,
    params: Result<Query<PeopleParams>, QueryRejection>,
) -> Response {
    // An unconfigured upstream would render an empty list; the page is not
    // mounted at all instead (fail closed, like feed and notifications).
    let Some(people) = state.people.clone() else {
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
    // A repeated or undecodable `q` is a client error; render the localized
    // page instead of axum's plain-text extractor rejection.
    let Ok(Query(params)) = params else {
        return respond_error(
            &session,
            &state,
            page_locale,
            ErrorKind::InvalidQuery,
            StatusCode::BAD_REQUEST,
        );
    };
    let query = params
        .q
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let tab = match params.tab.as_deref().map(str::trim) {
        Some(value) if value.eq_ignore_ascii_case("followers") => PeopleTabSource::Followers,
        Some(value) if value.eq_ignore_ascii_case("following") => PeopleTabSource::Following,
        _ => PeopleTabSource::Recommended,
    };
    if query
        .as_deref()
        .is_some_and(|value| !valid_people_query(value))
    {
        return respond_error(
            &session,
            &state,
            page_locale,
            ErrorKind::InvalidQuery,
            StatusCode::BAD_REQUEST,
        );
    }
    let read = match query.as_deref() {
        Some(search) => read_people(&state, &people, &session_id, Some(search)).await,
        None if tab == PeopleTabSource::Recommended => {
            read_people(&state, &people, &session_id, None).await
        }
        None => {
            let own_username = session
                .account
                .as_ref()
                .map(|account| {
                    account
                        .username
                        .trim()
                        .trim_start_matches('@')
                        .to_ascii_lowercase()
                })
                .unwrap_or_default();
            if valid_follow_username(&own_username) {
                read_follow_list(
                    &state,
                    &people,
                    &session_id,
                    &own_username,
                    tab == PeopleTabSource::Followers,
                )
                .await
            } else {
                PeopleRead::Loaded(Vec::new())
            }
        }
    };
    match read {
        PeopleRead::Loaded(identities) => {
            let data = page_data(
                &session,
                &state,
                Route::People {
                    query: query.clone(),
                },
                page_locale,
            );
            let Ok(content) = content::resolve_people_tab(&data, identities, tab) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            respond_content(&data, content, &session, &state, StatusCode::OK)
        }
        PeopleRead::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            redirect_to_login()
        }
        // A transient upstream failure keeps the session: the retry page links
        // back to the same route.
        PeopleRead::Unavailable => respond_error(
            &session,
            &state,
            page_locale,
            ErrorKind::Unavailable,
            StatusCode::SERVICE_UNAVAILABLE,
        ),
    }
}

/// One people read: the access-token guard and the upstream share one verdict.
enum PeopleRead {
    /// User rows parsed from search, recommendations or a follow list.
    Loaded(Vec<PersonIdentity>),
    /// The session or the upstream token is no longer valid.
    Unauthenticated,
    /// The upstream is unhealthy, broke the contract or could not be reached.
    Unavailable,
}

async fn read_people(
    state: &ShellState,
    people: &Arc<dyn PeopleUpstream>,
    session_id: &str,
    query: Option<&str>,
) -> PeopleRead {
    let token = match session_guard::access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => token,
        AccessTokenOutcome::Unauthenticated => return PeopleRead::Unauthenticated,
        AccessTokenOutcome::Unavailable => return PeopleRead::Unavailable,
    };
    match query {
        Some(query) => match people.search(&token, query, 0, PEOPLE_SEARCH_TAKE).await {
            Ok(PeopleOutcome::Loaded(items)) => {
                PeopleRead::Loaded(items.into_iter().map(person_identity).collect())
            }
            Ok(PeopleOutcome::Unauthenticated) => PeopleRead::Unauthenticated,
            Ok(PeopleOutcome::Unavailable) | Err(_) => PeopleRead::Unavailable,
        },
        None => match people.recommended(&token, PEOPLE_RECOMMENDED_TAKE).await {
            Ok(PeopleOutcome::Loaded(page)) => {
                PeopleRead::Loaded(page.items.into_iter().map(person_identity).collect())
            }
            Ok(PeopleOutcome::Unauthenticated) => PeopleRead::Unauthenticated,
            Ok(PeopleOutcome::Unavailable) | Err(_) => PeopleRead::Unavailable,
        },
    }
}

async fn read_follow_list(
    state: &ShellState,
    people: &Arc<dyn PeopleUpstream>,
    session_id: &str,
    username: &str,
    followers: bool,
) -> PeopleRead {
    let token = match session_guard::access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => token,
        AccessTokenOutcome::Unauthenticated => return PeopleRead::Unauthenticated,
        AccessTokenOutcome::Unavailable => return PeopleRead::Unavailable,
    };
    match people
        .follow_list(&token, username, followers, 0, PEOPLE_RECOMMENDED_TAKE)
        .await
    {
        Ok(PeopleOutcome::Loaded(items)) => PeopleRead::Loaded(
            items
                .into_iter()
                .map(|item| follow_identity(item, !followers))
                .collect(),
        ),
        Ok(PeopleOutcome::Unauthenticated) => PeopleRead::Unauthenticated,
        Ok(PeopleOutcome::Unavailable) | Err(_) => PeopleRead::Unavailable,
    }
}

fn follow_identity(item: FollowUserDto, following: bool) -> PersonIdentity {
    PersonIdentity {
        user_uuid: item.user_uuid,
        username: item.username,
        display_name: item.display_name,
        avatar_uuid: item.avatar_uuid,
        follower_count: item.follower_count,
        is_following: following,
        is_online: item.is_online,
        last_seen_at: item.last_seen_at,
        account_blocked: item.account_blocked,
    }
}

/// A search text must be bounded and free of control characters: it is echoed
/// into the field and carried in the hydration payload.
fn valid_people_query(query: &str) -> bool {
    query.chars().count() <= PEOPLE_QUERY_MAX_CHARS && !query.chars().any(char::is_control)
}

fn person_identity(item: UserSearchItemDto) -> PersonIdentity {
    PersonIdentity {
        user_uuid: item.user_uuid,
        username: item.username,
        display_name: item.display_name,
        avatar_uuid: item.avatar_uuid,
        follower_count: u64::try_from(item.follower_count).unwrap_or(0),
        is_following: item.is_following,
        is_online: item.is_online,
        last_seen_at: item.last_seen_at,
        account_blocked: item.account_blocked,
    }
}

fn respond_error(
    session: &PageSession,
    state: &ShellState,
    page_locale: Locale,
    kind: ErrorKind,
    status: StatusCode,
) -> Response {
    let data = page_data(session, state, Route::Error { kind }, page_locale);
    respond(data, session, state, status)
}

fn not_found() -> Response {
    let mut response = StatusCode::NOT_FOUND.into_response();
    if let Ok(value) = HeaderValue::from_str(ERROR_CACHE_CONTROL) {
        response.headers_mut().insert(header::CACHE_CONTROL, value);
    }
    response
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use ed25519_dalek::SigningKey;
    use flora_shell::epoch_check::BoxFuture;
    use flora_shell::people_upstream::{PeopleUpstreamError, RecommendedUsersDto};
    use flora_shell::session_guard::session_is_live;
    use flora_shell::{
        MemorySessions, ReqwestEpochUpstream, SessionTokens, ShellPolicy, UpstreamKeyRing,
        service_jwt::unix_now,
    };

    use super::*;

    const SESSION: &str = "__Host-flora_refresh=session-1";

    #[derive(Clone, Copy)]
    enum Stub {
        Loaded,
        Unauthenticated,
        Unavailable,
        Error,
    }

    type SeenCalls = Arc<Mutex<Vec<SeenCall>>>;

    struct SeenCall {
        kind: &'static str,
        token: String,
        query: Option<String>,
        skip: u32,
        take: u16,
    }

    struct StubPeople {
        search: Vec<UserSearchItemDto>,
        recommended: Vec<UserSearchItemDto>,
        outcome: Stub,
        seen: SeenCalls,
    }

    impl PeopleUpstream for StubPeople {
        fn search<'a>(
            &'a self,
            access_token: &'a str,
            query: &'a str,
            skip: u32,
            take: u16,
        ) -> BoxFuture<'a, Result<PeopleOutcome<Vec<UserSearchItemDto>>, PeopleUpstreamError>>
        {
            let outcome = self.outcome;
            let items = self.search.clone();
            let seen = Arc::clone(&self.seen);
            Box::pin(async move {
                seen.lock().expect("seen").push(SeenCall {
                    kind: "search",
                    token: access_token.to_string(),
                    query: Some(query.to_string()),
                    skip,
                    take,
                });
                match outcome {
                    Stub::Loaded => Ok(PeopleOutcome::Loaded(items)),
                    Stub::Unauthenticated => Ok(PeopleOutcome::Unauthenticated),
                    Stub::Unavailable => Ok(PeopleOutcome::Unavailable),
                    Stub::Error => Err(PeopleUpstreamError::Client),
                }
            })
        }

        fn recommended<'a>(
            &'a self,
            access_token: &'a str,
            take: u16,
        ) -> BoxFuture<'a, Result<PeopleOutcome<RecommendedUsersDto>, PeopleUpstreamError>>
        {
            let outcome = self.outcome;
            let items = self.recommended.clone();
            let seen = Arc::clone(&self.seen);
            Box::pin(async move {
                seen.lock().expect("seen").push(SeenCall {
                    kind: "recommended",
                    token: access_token.to_string(),
                    query: None,
                    skip: 0,
                    take,
                });
                match outcome {
                    Stub::Loaded => Ok(PeopleOutcome::Loaded(RecommendedUsersDto {
                        items,
                        generated_at: "2026-11-17T09:00:00Z".to_string(),
                        expires_at: "2026-11-17T10:00:00Z".to_string(),
                    })),
                    Stub::Unauthenticated => Ok(PeopleOutcome::Unauthenticated),
                    Stub::Unavailable => Ok(PeopleOutcome::Unavailable),
                    Stub::Error => Err(PeopleUpstreamError::Client),
                }
            })
        }
    }

    fn item(username: &str, display_name: &str) -> UserSearchItemDto {
        UserSearchItemDto {
            user_uuid: format!("uuid-{username}"),
            username: username.to_string(),
            display_name: display_name.to_string(),
            avatar_uuid: Some(format!("avatar-{username}")),
            follower_count: 42,
            is_following: true,
            is_online: true,
            last_seen_at: Some("2026-11-17T09:00:00Z".to_string()),
            account_blocked: false,
        }
    }

    fn base_state() -> ShellState {
        let sessions = Arc::new(MemorySessions::new());
        sessions.insert_with_id(
            "session-1",
            SessionTokens {
                access_token: "access-1".to_string(),
                refresh_token: "refresh-1".to_string(),
                expires_at: unix_now() + 600,
            },
        );
        ShellState::new(
            ShellPolicy::social(),
            sessions,
            Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base")),
            Arc::new(
                UpstreamKeyRing::new("kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
            ),
        )
    }

    fn state_with(
        outcome: Stub,
        search: Vec<UserSearchItemDto>,
        recommended: Vec<UserSearchItemDto>,
    ) -> (ShellState, SeenCalls) {
        let seen: SeenCalls = Arc::new(Mutex::new(Vec::new()));
        let upstream = Arc::new(StubPeople {
            search,
            recommended,
            outcome,
            seen: Arc::clone(&seen),
        });
        (base_state().with_people(upstream), seen)
    }

    fn headers(cookie: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(cookie) = cookie {
            headers.insert(
                header::COOKIE,
                HeaderValue::from_str(cookie).expect("cookie"),
            );
        }
        headers
    }

    fn params(query: Option<&str>) -> Result<Query<PeopleParams>, QueryRejection> {
        params_with_tab(query, None)
    }

    fn params_with_tab(
        query: Option<&str>,
        tab: Option<&str>,
    ) -> Result<Query<PeopleParams>, QueryRejection> {
        Ok(Query(PeopleParams {
            q: query.map(ToOwned::to_owned),
            tab: tab.map(ToOwned::to_owned),
        }))
    }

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
    async fn anonymous_browsers_are_sent_to_login_before_any_upstream_call() {
        let (state, seen) = state_with(Stub::Loaded, vec![item("anna", "Anna")], Vec::new());
        let response = show(State(state), headers(None), params(None)).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
        assert!(seen.lock().expect("seen").is_empty());
    }

    #[tokio::test]
    async fn a_query_searches_with_the_token_and_renders_real_people_rows() {
        let (state, seen) = state_with(
            Stub::Loaded,
            vec![item("anna_moroz", "Anna Moroz")],
            Vec::new(),
        );
        let response = show(State(state), headers(Some(SESSION)), params(Some(" anna "))).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("private, no-store")
        );
        let html = body_text(response).await;
        assert!(
            html.contains("<title>Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}People</title>")
        );
        assert!(html.contains("content=\"noindex,follow\""));
        assert!(html.contains("Anna Moroz"));
        assert!(html.contains("@anna_moroz"));
        assert!(html.contains("src=\"/api/auth/avatar/avatar-anna_moroz?fmt=png\""));
        assert!(html.contains("42"));
        assert!(html.contains("flora-people__online-badge--visible"));
        assert!(html.contains("flora-people__followers"));
        assert!(html.contains("flora-people__action--icon"));
        assert!(html.contains("Написать") || html.contains("Message"));
        assert!(html.contains("value=\"anna\""));
        assert!(!html.contains("Найдено: 1") && !html.contains("Found: 1"));
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].kind, "search");
        assert_eq!(seen[0].token, "access-1");
        assert_eq!(seen[0].query.as_deref(), Some("anna"));
        assert_eq!(seen[0].skip, 0);
        assert_eq!(seen[0].take, 40);
    }

    #[tokio::test]
    async fn a_blank_query_reads_recommendations_and_stays_indexable() {
        let mut followed = item("bob", "Bob");
        followed.is_following = false;
        let (state, seen) = state_with(
            Stub::Loaded,
            Vec::new(),
            vec![followed, item("carol", "Carol")],
        );
        let response = show(State(state), headers(Some(SESSION)), params(Some("   "))).await;
        assert_eq!(response.status(), StatusCode::OK);
        let html = body_text(response).await;
        assert!(html.contains("content=\"index,follow\""));
        assert!(html.contains("Bob"));
        assert!(html.contains("Carol"));
        assert!(html.contains("flora-people__action--icon"));
        assert!(html.contains("Написать") || html.contains("Message"));
        assert!(html.contains("Подписаться") || html.contains("Follow"));
        assert!(html.contains("data-flora-follow=\""));
        assert!(html.contains("data-flora-dismiss=\""));
        assert!(html.contains("data-flora-csrf=\""));
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].kind, "recommended");
        assert_eq!(seen[0].take, 40);
        assert_eq!(seen[0].query, None);
    }

    #[tokio::test]
    async fn an_overlong_or_control_query_is_a_localized_400() {
        let (state, seen) = state_with(Stub::Loaded, Vec::new(), Vec::new());
        for query in [
            "a".repeat(PEOPLE_QUERY_MAX_CHARS + 1),
            "bad\u{0007}query".to_string(),
        ] {
            let response = show(
                State(state.clone()),
                headers(Some(SESSION)),
                params(Some(&query)),
            )
            .await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
            assert_eq!(
                header_value(&response, header::CACHE_CONTROL),
                Some("no-store")
            );
            let html = body_text(response).await;
            assert!(html.contains("Invalid search"));
        }
        assert!(seen.lock().expect("seen").is_empty());
    }

    #[tokio::test]
    async fn an_expired_token_drops_the_session_and_redirects_to_login() {
        let (state, _seen) = state_with(Stub::Unauthenticated, Vec::new(), Vec::new());
        let response = show(State(state.clone()), headers(Some(SESSION)), params(None)).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
        assert!(!session_is_live(&state, "session-1"));
    }

    #[tokio::test]
    async fn an_unavailable_or_failing_upstream_renders_the_retry_page() {
        for outcome in [Stub::Unavailable, Stub::Error] {
            let (state, _seen) = state_with(outcome, Vec::new(), Vec::new());
            let response = show(State(state.clone()), headers(Some(SESSION)), params(None)).await;
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(
                header_value(&response, header::CACHE_CONTROL),
                Some("no-store")
            );
            let html = body_text(response).await;
            assert!(html.contains("Service temporarily unavailable"));
            assert!(session_is_live(&state, "session-1"));
        }
    }

    #[tokio::test]
    async fn an_unconfigured_people_upstream_unmounts_the_page() {
        let state = base_state();
        let response = show(State(state), headers(Some(SESSION)), params(None)).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("no-store")
        );
    }

    #[test]
    fn query_validation_matches_the_route_contract() {
        assert!(valid_people_query("anna"));
        assert!(valid_people_query(&"a".repeat(PEOPLE_QUERY_MAX_CHARS)));
        assert!(!valid_people_query(&"a".repeat(PEOPLE_QUERY_MAX_CHARS + 1)));
        assert!(!valid_people_query("line\nbreak"));
        assert!(!valid_people_query("bell\u{0007}"));
    }

    #[tokio::test]
    async fn following_tab_reads_the_follow_list_with_the_own_username() {
        use flora_client_api_contracts::{LoginRequest, MeResponse, RefreshRequest};
        use flora_shell::auth_upstream::{
            AuthUpstream, AuthUpstreamError, LoginOutcome, RefreshOutcome, ViewerOutcome,
        };
        use flora_shell::people_upstream::FollowUserDto;

        struct StubAuth;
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

            fn me<'a>(
                &'a self,
                _access_token: &'a str,
            ) -> BoxFuture<'a, Result<ViewerOutcome, AuthUpstreamError>> {
                Box::pin(async {
                    Ok(ViewerOutcome::Viewer(Box::new(MeResponse {
                        account_blocked: false,
                        account_blocked_until: None,
                        avatar_uuid: None,
                        birth_date: None,
                        display_name: "Anna Moroz".to_string(),
                        email: String::new(),
                        followers_count: 1,
                        following_count: 1,
                        gender: None,
                        phone: String::new(),
                        status: String::new(),
                        user_uuid: "0191a000-0000-7000-8000-0000000000a1".to_string(),
                        username: "anna_moroz".to_string(),
                    })))
                })
            }
        }

        struct FollowStub {
            calls: Arc<Mutex<Vec<(String, u32, u16)>>>,
        }

        impl PeopleUpstream for FollowStub {
            fn search<'a>(
                &'a self,
                _access_token: &'a str,
                _query: &'a str,
                _skip: u32,
                _take: u16,
            ) -> BoxFuture<'a, Result<PeopleOutcome<Vec<UserSearchItemDto>>, PeopleUpstreamError>>
            {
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

            fn follow_list<'a>(
                &'a self,
                _access_token: &'a str,
                username: &'a str,
                followers: bool,
                skip: u32,
                take: u16,
            ) -> BoxFuture<'a, Result<PeopleOutcome<Vec<FollowUserDto>>, PeopleUpstreamError>>
            {
                self.calls.lock().expect("calls").push((
                    format!(
                        "{username}:{}",
                        if followers { "followers" } else { "following" }
                    ),
                    skip,
                    take,
                ));
                Box::pin(async {
                    Ok(PeopleOutcome::Loaded(vec![FollowUserDto {
                        user_uuid: "0191a000-0000-7000-8000-0000000000a2".to_string(),
                        username: "bob".to_string(),
                        display_name: "Bob".to_string(),
                        avatar_uuid: None,
                        follower_count: 3,
                        is_online: false,
                        last_seen_at: None,
                        account_blocked: false,
                    }]))
                })
            }
        }

        let calls = Arc::new(Mutex::new(Vec::new()));
        let state = base_state()
            .with_auth(Arc::new(StubAuth))
            .with_people(Arc::new(FollowStub {
                calls: Arc::clone(&calls),
            }));
        let response = show(
            State(state),
            headers(Some(SESSION)),
            params_with_tab(None, Some("following")),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let html = body_text(response).await;
        assert!(html.contains("Bob"));
        assert!(html.contains("content=\"noindex,follow\""));
        assert!(html.contains("class=\"flora-people__tab flora-people__tab--active\""));
        assert!(html.contains("href=\"/people?tab=following\""));
        assert!(html.contains("data-flora-follow=\"bob\""));
        assert!(html.contains("data-flora-following=\"true\""));
        assert!(!html.contains("data-flora-dismiss="));
        assert_eq!(
            calls.lock().expect("calls").as_slice(),
            &[("anna_moroz:following".to_string(), 0, 40)]
        );
    }
}
