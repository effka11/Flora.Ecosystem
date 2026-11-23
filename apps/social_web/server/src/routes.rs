#![forbid(unsafe_code)]
//! Public read-only pilot routes mounted on the shell listener.
//!
//! Route handlers only parse the request, pick a [`Route`], and hand the
//! localized content to `view::page`; the shared content model and the
//! hydration attributes come from `social-web-view`, the same crate the P5-3
//! `wasm-entry` hydrates.

use axum::Router;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use flora_shell::epoch_check::ShellState;
use flora_shell::render::render_response_with_body;
use social_web_view::content::{self, ErrorKind, PageData, Route, Theme};
use social_web_view::hydration;
use social_web_view::i18n::Locale;
use social_web_view::pilot;

use crate::view;

/// Per-route rollback flags for the non-production Tier 1 dual-run.
///
/// The shell is not the production edge yet; a disabled route simply is not
/// mounted, so the front-door fallback (Next.js) keeps owning it. This is the
/// P6-1 rollback mechanism, not a second route table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteFlags {
    /// Mount `/login` on this shell.
    pub login: bool,
}

impl RouteFlags {
    /// Flags from the deployment environment; routes are enabled by default.
    #[must_use]
    pub fn from_env() -> Self {
        Self {
            login: !disabled("SHELL_ROUTE_LOGIN"),
        }
    }

    /// All Tier 1 Rust routes mounted (tests/default).
    #[must_use]
    pub const fn all() -> Self {
        Self { login: true }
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
    let locale = locale(&headers);
    let page_number = match page_parameter(query.as_deref()) {
        Ok(Some(page)) => page,
        Ok(None) => 1,
        Err(()) => {
            return respond(
                data(
                    &state,
                    Route::Error {
                        kind: ErrorKind::InvalidPage,
                    },
                    locale,
                ),
                &state,
                StatusCode::BAD_REQUEST,
            );
        }
    };
    if page_number > pilot::total_pages() {
        return respond(
            data(
                &state,
                Route::Error {
                    kind: ErrorKind::NotFound,
                },
                locale,
            ),
            &state,
            StatusCode::NOT_FOUND,
        );
    }
    respond(
        data(&state, Route::Feed { page: page_number }, locale),
        &state,
        StatusCode::OK,
    )
}

async fn profile(
    State(state): State<ShellState>,
    headers: HeaderMap,
    Path(username): Path<String>,
) -> Response {
    let locale = locale(&headers);
    if pilot::profile(&username).is_none() {
        return respond(
            data(
                &state,
                Route::Error {
                    kind: ErrorKind::ProfileNotFound,
                },
                locale,
            ),
            &state,
            StatusCode::NOT_FOUND,
        );
    }
    respond(
        data(&state, Route::Profile { username }, locale),
        &state,
        StatusCode::OK,
    )
}

async fn rules(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    respond(
        data(&state, Route::Rules, locale(&headers)),
        &state,
        StatusCode::OK,
    )
}

fn data(state: &ShellState, route: Route, locale: Locale) -> PageData {
    PageData {
        route,
        locale,
        origin: state.policy.public_origin.clone(),
        theme: Theme::Dark,
        login: None,
    }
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

fn respond(data: PageData, state: &ShellState, status: StatusCode) -> Response {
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
    let rendered = render_response_with_body(&page, &body, &state.policy, status);
    match rendered {
        Ok(response) => {
            let mut response = response;
            *response.status_mut() = status;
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
        let app = app_with(RouteFlags { login: false }).with_state(state());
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

    #[test]
    fn route_flags_default_to_every_tier_one_route() {
        assert!(RouteFlags::all().login);
    }
}
