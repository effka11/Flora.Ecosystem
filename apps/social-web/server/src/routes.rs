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
use axum::routing::get;
use flora_shell::epoch_check::ShellState;
use flora_shell::render::render_response_with_body;
use social_web_view::content::{self, ErrorKind, PageData, Route, Theme};
use social_web_view::hydration;
use social_web_view::i18n::Locale;
use social_web_view::pilot;

use crate::view;

/// P5-1 route set; no other public routes are added.
pub fn app() -> Router<ShellState> {
    Router::new()
        .route("/feed", get(feed))
        .route("/profile/{username}", get(profile))
        .route("/rules", get(rules))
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
