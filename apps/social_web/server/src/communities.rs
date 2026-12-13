#![forbid(unsafe_code)]
//! `/communities` surfaces: the recommended list and the empty owned list.
//!
//! The recommended list is the wave 167 read-only slice: the shell reads the
//! viewer's recommendations with its server-side access token and renders
//! avatar initial, community name and member counter. Search, tabs, join,
//! create and the community page itself stay with the front-door owner.
//!
//! `/communities/own` still renders the source "not found" state with a link
//! back to the list. Both pages are SSR-only and carry no hydration payload.

use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_client_api_contracts::RecommendedCommunitiesDto;
use flora_shell::communities_upstream::{CommunitiesOutcome, CommunitiesUpstream};
use flora_shell::epoch_check::ShellState;
use flora_shell::render::ERROR_CACHE_CONTROL;
use flora_shell::session_guard::{self, AccessTokenOutcome};
use social_web_view::content::{self, CommunityCard, ErrorKind, Route};
use social_web_view::i18n::Locale;

use crate::routes::{
    page_data, page_session, redirect_to_login, respond, respond_content, session_cookie,
};

/// Recommended cards requested from the upstream; the source page shows a
/// short recommendation set, and the upstream clamps the value anyway.
const RECOMMENDED_TAKE: u16 = 30;

/// GET `/communities`: SSR recommendations for a signed-in browser.
pub async fn show(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    // An unconfigured upstream would render an empty recommendation list; the
    // page is not mounted at all instead (fail closed, like notifications).
    let Some(communities) = state.communities.clone() else {
        return not_found();
    };
    let Ok(session) = page_session(&state, &headers) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return redirect_to_login();
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return redirect_to_login();
    };
    // The source page is Russian-only, like `/communities/own` and `/download`.
    let page_locale = Locale::Ru;
    let data = page_data(&session, &state, Route::Communities, page_locale);
    match read_recommended(&state, &communities, &session_id).await {
        RecommendedRead::Loaded(items) => {
            let Ok(content) = content::resolve_communities(&data, items) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            respond_content(&data, content, &session, &state, StatusCode::OK)
        }
        RecommendedRead::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            redirect_to_login()
        }
        // A transient upstream failure keeps the session and borrows the
        // existing shell error surface instead of showing an empty list.
        RecommendedRead::Unavailable => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::CommunitiesUnavailable,
                },
                page_locale,
            );
            respond(data, &session, &state, StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

/// GET `/communities/own`.
pub async fn show_own(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    let Ok(session) = page_session(&state, &headers) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    // The source page is Russian-only and this slice renders its fixed empty
    // state, so the document language is pinned like `/download`.
    respond(
        page_data(&session, &state, Route::CommunitiesOwn, Locale::Ru),
        &session,
        &state,
        StatusCode::OK,
    )
}

/// One recommendation read: the access-token guard and the upstream share one
/// verdict, exactly like the notification inbox.
enum RecommendedRead {
    /// Cards normalized for the view.
    Loaded(Vec<CommunityCard>),
    /// The session or the upstream token is no longer valid.
    Unauthenticated,
    /// The upstream is unhealthy, broke the contract or could not be reached.
    Unavailable,
}

async fn read_recommended(
    state: &ShellState,
    communities: &Arc<dyn CommunitiesUpstream>,
    session_id: &str,
) -> RecommendedRead {
    match session_guard::access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => {
            match communities.recommended(&token, RECOMMENDED_TAKE).await {
                Ok(CommunitiesOutcome::Loaded(page)) => RecommendedRead::Loaded(cards(page)),
                Ok(CommunitiesOutcome::Unauthenticated) => RecommendedRead::Unauthenticated,
                Ok(CommunitiesOutcome::Unavailable) | Err(_) => RecommendedRead::Unavailable,
            }
        }
        AccessTokenOutcome::Unauthenticated => RecommendedRead::Unauthenticated,
        AccessTokenOutcome::Unavailable => RecommendedRead::Unavailable,
    }
}

/// Maps the closed upstream page to the view cards.
fn cards(page: RecommendedCommunitiesDto) -> Vec<CommunityCard> {
    page.items
        .into_iter()
        .map(|item| CommunityCard {
            name: item.name,
            members: content::member_count_label(item.member_count),
        })
        .collect()
}

fn not_found() -> Response {
    let mut response = StatusCode::NOT_FOUND.into_response();
    if let Ok(value) = HeaderValue::from_str(ERROR_CACHE_CONTROL) {
        response.headers_mut().insert(header::CACHE_CONTROL, value);
    }
    response
}
