#![forbid(unsafe_code)]
//! Public read-only pilot routes mounted on the shell listener.

use axum::Router;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use flora_shell::epoch_check::ShellState;
use flora_shell::render::{render_error_response, render_response};

use crate::i18n::Locale;
use crate::pilot;
use crate::view::{self, ErrorKind, FeedItem};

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
                view::error_page(locale, ErrorKind::InvalidPage),
                &state,
                StatusCode::BAD_REQUEST,
            );
        }
    };
    let total = pilot::total_pages();
    if page_number > total {
        return respond(
            view::error_page(locale, ErrorKind::NotFound),
            &state,
            StatusCode::NOT_FOUND,
        );
    }
    let items: Vec<FeedItem<'_>> = pilot::page(page_number)
        .iter()
        .map(|post| FeedItem {
            title: post.title,
            author: post.author,
            author_name: post.author_name,
            excerpt: post.excerpt,
        })
        .collect();
    respond(
        view::feed(
            locale,
            &state.policy.public_origin,
            page_number,
            total,
            &items,
        ),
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
    let Some(profile) = pilot::profile(&username) else {
        return respond(
            view::error_page(locale, ErrorKind::ProfileNotFound),
            &state,
            StatusCode::NOT_FOUND,
        );
    };
    let posts = pilot::posts_by(&username);
    respond(
        view::profile(locale, &state.policy.public_origin, profile, &posts),
        &state,
        StatusCode::OK,
    )
}

async fn rules(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    let locale = locale(&headers);
    respond(
        view::rules(locale, &state.policy.public_origin),
        &state,
        StatusCode::OK,
    )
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

fn respond(
    page: Result<render_contracts::Page, view::ViewError>,
    state: &ShellState,
    status: StatusCode,
) -> Response {
    let Ok(page) = page else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let rendered = if status == StatusCode::OK {
        render_response(&page, &state.policy)
    } else {
        render_error_response(&page, &state.policy, status)
    };
    match rendered {
        Ok(response) => {
            let mut response = response;
            *response.status_mut() = status;
            response
        }
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
