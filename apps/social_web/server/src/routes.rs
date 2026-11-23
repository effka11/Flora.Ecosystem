#![forbid(unsafe_code)]
//! Public read-only pilot routes mounted on the shell listener.
//!
//! Route handlers only parse the request, pick a [`Route`], and hand the
//! localized content to `view::page`; the shared content model and the
//! hydration attributes come from `social-web-view`, the same crate the P5-3
//! `wasm-entry` hydrates.

use axum::Router;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, RawQuery, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use flora_shell::cookies::{csrf_cookie, read_cookie};
use flora_shell::csrf::new_csrf_token;
use flora_shell::epoch_check::ShellState;
use flora_shell::render::{
    COOKIE_VARY, ERROR_CACHE_CONTROL, PILOT_CACHE_CONTROL, PRIVATE_CACHE_CONTROL,
    render_response_with_body_and_cache,
};
use flora_shell::session_is_live;
use serde::Deserialize;
use social_web_view::content::{self, AccountRender, ErrorKind, PageData, Route, Theme};
use social_web_view::hydration;
use social_web_view::i18n::Locale;
use social_web_view::pilot;

use crate::view;

/// Longest search text accepted by `/people`; the query travels in the hydration
/// payload, so the bound keeps the attribute small.
pub const PEOPLE_QUERY_MAX_CHARS: usize = 64;

/// Per-route rollback flags for the non-production Tier 1 dual-run.
///
/// The shell is not the production edge yet; a disabled route simply is not
/// mounted, so the front-door fallback (Next.js) keeps owning it. This is the
/// P6-1 rollback mechanism, not a second route table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteFlags {
    /// Mount `/login` on this shell.
    pub login: bool,
    /// Mount `/people` on this shell.
    pub people: bool,
}

impl RouteFlags {
    /// Flags from the deployment environment; routes are enabled by default.
    #[must_use]
    pub fn from_env() -> Self {
        Self {
            login: !disabled("SHELL_ROUTE_LOGIN"),
            people: !disabled("SHELL_ROUTE_PEOPLE"),
        }
    }

    /// All Tier 1 Rust routes mounted (tests/default).
    #[must_use]
    pub const fn all() -> Self {
        Self {
            login: true,
            people: true,
        }
    }
}

fn disabled(variable: &str) -> bool {
    std::env::var(variable).is_ok_and(|value| {
        let value = value.trim().to_ascii_lowercase();
        matches!(value.as_str(), "0" | "off" | "false" | "disabled")
    })
}

/// P5-1 pilot routes plus the P6-1 `/login` auth form; no other public
/// routes are added.
pub fn app() -> Router<ShellState> {
    app_with(RouteFlags::from_env())
}

/// Same routes with explicit rollback flags (tests/deployments).
pub fn app_with(flags: RouteFlags) -> Router<ShellState> {
    let mut router = Router::new()
        .route("/feed", get(feed))
        .route("/profile/{username}", get(profile))
        .route("/rules", get(rules))
        // Logout is an action, not a page: it stays mounted so a stale
        // session can always be torn down through the shell.
        .route("/logout", post(crate::logout::submit));
    if flags.people {
        router = router.route("/people", get(people));
    }
    if flags.login {
        router = router.route("/login", get(crate::login::show).post(crate::login::submit));
    }
    router
}

async fn feed(
    State(state): State<ShellState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let Ok(session) = page_session(&state, &headers) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let locale = locale(&headers);
    let page_number = match page_parameter(query.as_deref()) {
        Ok(Some(page)) => page,
        Ok(None) => 1,
        Err(()) => {
            return respond(
                data(
                    &session,
                    &state,
                    Route::Error {
                        kind: ErrorKind::InvalidPage,
                    },
                    locale,
                ),
                &session,
                &state,
                StatusCode::BAD_REQUEST,
            );
        }
    };
    if page_number > pilot::total_pages() {
        return respond(
            data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::NotFound,
                },
                locale,
            ),
            &session,
            &state,
            StatusCode::NOT_FOUND,
        );
    }
    respond(
        data(&session, &state, Route::Feed { page: page_number }, locale),
        &session,
        &state,
        StatusCode::OK,
    )
}

async fn profile(
    State(state): State<ShellState>,
    headers: HeaderMap,
    Path(username): Path<String>,
) -> Response {
    let Ok(session) = page_session(&state, &headers) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let locale = locale(&headers);
    if pilot::profile(&username).is_none() {
        return respond(
            data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::ProfileNotFound,
                },
                locale,
            ),
            &session,
            &state,
            StatusCode::NOT_FOUND,
        );
    }
    respond(
        data(&session, &state, Route::Profile { username }, locale),
        &session,
        &state,
        StatusCode::OK,
    )
}

async fn rules(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    let Ok(session) = page_session(&state, &headers) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    respond(
        data(&session, &state, Route::Rules, locale(&headers)),
        &session,
        &state,
        StatusCode::OK,
    )
}

/// Query of `/people`; unknown parameters are ignored. A repeated `q` is a
/// duplicate field, which serde rejects and the handler answers as a localized
/// `InvalidQuery` page.
#[derive(Debug, Deserialize)]
struct PeopleParams {
    #[serde(default)]
    q: Option<String>,
}

async fn people(
    State(state): State<ShellState>,
    headers: HeaderMap,
    params: Result<Query<PeopleParams>, QueryRejection>,
) -> Response {
    let Ok(session) = page_session(&state, &headers) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let locale = locale(&headers);
    // A repeated or undecodable `q` is a client error; render the localized
    // page instead of axum's plain-text extractor rejection.
    let Ok(Query(params)) = params else {
        return respond(
            data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::InvalidQuery,
                },
                locale,
            ),
            &session,
            &state,
            StatusCode::BAD_REQUEST,
        );
    };
    let query = params
        .q
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    if query
        .as_deref()
        .is_some_and(|value| !valid_people_query(value))
    {
        return respond(
            data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::InvalidQuery,
                },
                locale,
            ),
            &session,
            &state,
            StatusCode::BAD_REQUEST,
        );
    }
    respond(
        data(&session, &state, Route::People { query }, locale),
        &session,
        &state,
        StatusCode::OK,
    )
}

/// A search text must be bounded and free of control characters: it is echoed
/// into the field and carried in the hydration payload.
fn valid_people_query(query: &str) -> bool {
    query.chars().count() <= PEOPLE_QUERY_MAX_CHARS && !query.chars().any(char::is_control)
}

/// Render-only signed-in chrome resolved from the session cookie.
struct PageSession {
    account: Option<AccountRender>,
    csrf_cookie: Option<String>,
    signed_in: bool,
}

/// Reads the session cookie into the header chrome state.
///
/// A live session always gets a CSRF value for the logout form: the existing
/// cookie when present, a freshly minted one (returned as `Set-Cookie`)
/// otherwise. Tokens never enter the hydration payload.
fn page_session(state: &ShellState, headers: &HeaderMap) -> Result<PageSession, ()> {
    let Some(session_id) = session_cookie(state, headers) else {
        return Ok(PageSession {
            account: None,
            csrf_cookie: None,
            signed_in: false,
        });
    };
    if !session_is_live(state, &session_id) {
        return Ok(PageSession {
            account: None,
            csrf_cookie: None,
            signed_in: false,
        });
    }
    let cookie_header = headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok());
    let existing = read_cookie(cookie_header, &state.policy.csrf_cookie)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let (csrf_token, csrf_cookie) = match existing {
        Some(token) => (token, None),
        None => {
            let token = new_csrf_token();
            let cookie = csrf_cookie(&state.policy, &token).map_err(|_| ())?;
            (token, Some(cookie))
        }
    };
    Ok(PageSession {
        account: Some(AccountRender { csrf_token }),
        csrf_cookie,
        signed_in: true,
    })
}

fn session_cookie(state: &ShellState, headers: &HeaderMap) -> Option<String> {
    let cookie_header = headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())?;
    read_cookie(Some(cookie_header), &state.policy.session_cookie).map(str::to_string)
}

fn data(session: &PageSession, state: &ShellState, route: Route, locale: Locale) -> PageData {
    let mut data = PageData::new(
        route,
        locale,
        state.policy.public_origin.clone(),
        Theme::Dark,
    );
    data.account = session.account.clone();
    data
}

fn locale(headers: &HeaderMap) -> Locale {
    Locale::negotiate(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    )
}

/// Reads `page=` without pulling a query-deserializer; a non-numeric or
/// non-positive value is a client error, an absent value is page 1.
fn page_parameter(query: Option<&str>) -> Result<Option<usize>, ()> {
    let Some(query) = query else {
        return Ok(None);
    };
    for pair in query.split('&') {
        let Some(value) = pair.strip_prefix("page=") else {
            continue;
        };
        let page: usize = value.parse().map_err(|_| ())?;
        if page == 0 {
            return Err(());
        }
        return Ok(Some(page));
    }
    Ok(None)
}

/// Renders one page with the cache policy of its session state.
///
/// Signed-in pages are per-user (`private, no-store`); both variants vary on
/// the session cookie because the header offers either the logout form or the
/// sign-in link.
fn respond(
    data: PageData,
    session: &PageSession,
    state: &ShellState,
    status: StatusCode,
) -> Response {
    let Ok(content) = content::resolve(&data) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Ok(hydration) = hydration::attributes(&data) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Ok(mut page) = view::page(&content) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    // The hydrated route group carries exactly one external, SRI-pinned loader
    // tag; without the opt-in asset registry the pages stay script-free.
    if let Some(assets) = &state.assets {
        page.push_head(assets.head_tag().clone());
    }
    let body = view::body(&content, &hydration);
    let cache_control = if status != StatusCode::OK {
        ERROR_CACHE_CONTROL
    } else if session.signed_in {
        PRIVATE_CACHE_CONTROL
    } else {
        PILOT_CACHE_CONTROL
    };
    let rendered = render_response_with_body_and_cache(
        &page,
        &body,
        &state.policy,
        status,
        cache_control,
        COOKIE_VARY,
    );
    match rendered {
        Ok(mut response) => {
            *response.status_mut() = status;
            if let Some(cookie) = &session.csrf_cookie
                && let Ok(value) = axum::http::HeaderValue::from_str(cookie)
            {
                response.headers_mut().append(header::SET_COOKIE, value);
            }
            response
        }
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::Request;
    use ed25519_dalek::SigningKey;
    use flora_shell::{MemorySessions, ReqwestEpochUpstream, ShellPolicy, UpstreamKeyRing};
    use tower::ServiceExt;

    use super::*;

    fn state() -> ShellState {
        ShellState::new(
            ShellPolicy::social(),
            Arc::new(MemorySessions::new()),
            Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base")),
            Arc::new(
                UpstreamKeyRing::new("kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
            ),
        )
    }

    #[tokio::test]
    async fn the_login_rollback_flag_unmounts_only_that_route() {
        let app = app_with(RouteFlags {
            login: false,
            people: true,
        })
        .with_state(state());
        let login = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/login")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("login");
        assert_eq!(login.status(), StatusCode::NOT_FOUND);
        let feed = app
            .oneshot(
                Request::builder()
                    .uri("/feed")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("feed");
        assert_eq!(feed.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn the_people_rollback_flag_unmounts_only_that_route() {
        let app = app_with(RouteFlags {
            login: true,
            people: false,
        })
        .with_state(state());
        let people = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/people")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("people");
        assert_eq!(people.status(), StatusCode::NOT_FOUND);
        let rules = app
            .oneshot(
                Request::builder()
                    .uri("/rules")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("rules");
        assert_eq!(rules.status(), StatusCode::OK);
    }

    #[test]
    fn route_flags_default_to_every_tier_one_route() {
        assert!(RouteFlags::all().login);
        assert!(RouteFlags::all().people);
    }
}
