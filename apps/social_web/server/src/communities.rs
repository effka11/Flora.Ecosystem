#![forbid(unsafe_code)]
//! `/communities` surfaces: the recommended list, the community page and the
//! empty owned list.
//!
//! The recommended list is the wave 167 read-only slice: the shell reads the
//! viewer's recommendations with its server-side access token and renders
//! avatar initial, community name and member counter. The community page (wave
//! 169) reads one profile by slug and renders the source header: name, member
//! counter, the owner-only privacy note and the link back to the list. The
//! settings page (wave 177) reads the same profile and renders the source
//! owner-only tabs as a read-only adaptation. Search, join, create, posts and
//! every settings mutation stay with the front-door owner.
//!
//! `/communities/own` still renders the source "not found" state with a link
//! back to the list. All three pages are SSR-only and carry no hydration
//! payload.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_client_api_contracts::RecommendedCommunitiesDto;
use flora_client_api_contracts::generated::CommunityProfileDto;
use flora_shell::communities_upstream::{CommunitiesOutcome, CommunitiesUpstream};
use flora_shell::epoch_check::ShellState;
use flora_shell::render::ERROR_CACHE_CONTROL;
use flora_shell::session_guard::{self, AccessTokenOutcome};
use social_web_view::content::{
    self, CommunityCard, CommunityProfileCard, CommunitySettingsCard, ErrorKind, Route,
};
use social_web_view::i18n::Locale;

use crate::routes::{
    PageSession, page_data, page_session, redirect_to_login, respond, respond_content,
    session_cookie,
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

/// GET `/communities/{slug}`: one community profile for a signed-in browser.
pub async fn show_community(
    State(state): State<ShellState>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    // An unconfigured upstream would render a fake empty profile; the page is
    // not mounted at all instead (fail closed, like the recommendation list).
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
    // The source page is Russian-only, like the recommended list.
    let page_locale = Locale::Ru;
    match read_profile(&state, &communities, &session_id, &slug).await {
        ProfileRead::Loaded(profile) => {
            let data = page_data(&session, &state, Route::Community { slug }, page_locale);
            let Ok(content) = content::resolve_community(&data, profile_card(profile)) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            respond_content(&data, content, &session, &state, StatusCode::OK)
        }
        // The source renders its "not found" state for an absent or private
        // community; the shell reuses the existing error page.
        ProfileRead::NotFound => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::NotFound,
                },
                page_locale,
            );
            respond(data, &session, &state, StatusCode::NOT_FOUND)
        }
        ProfileRead::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            redirect_to_login()
        }
        // A transient upstream failure keeps the session and borrows the
        // existing shell error surface instead of showing a fake profile.
        ProfileRead::Unavailable => {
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

/// GET `/communities/{slug}/settings`: the owner-only settings page for a
/// signed-in browser.
///
/// The source page keeps settings to the owner (`role == Some("Owner")`);
/// every other role and an absent community read as the shell "not found"
/// page. The page is the read-only adaptation: save, avatar, delete and leave
/// affordances stay with the front-door owner.
pub async fn show_community_settings(
    State(state): State<ShellState>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    // An unconfigured upstream cannot prove ownership; the page is not mounted
    // at all instead (fail closed, like the community page).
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
    // The source page is Russian-only, like the community page.
    let page_locale = Locale::Ru;
    match read_profile(&state, &communities, &session_id, &slug).await {
        ProfileRead::Loaded(profile) if is_owner(&profile) => {
            let data = page_data(
                &session,
                &state,
                Route::CommunitySettings { slug },
                page_locale,
            );
            let Ok(content) = content::resolve_community_settings(&data, settings_card(profile))
            else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            respond_content(&data, content, &session, &state, StatusCode::OK)
        }
        // The source keeps settings to the owner; a non-owner reads the same
        // "not found" page as an absent community.
        ProfileRead::Loaded(_) | ProfileRead::NotFound => {
            community_not_found(&session, &state, page_locale)
        }
        ProfileRead::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            redirect_to_login()
        }
        // A transient upstream failure keeps the session and borrows the
        // existing shell error surface instead of showing fake settings.
        ProfileRead::Unavailable => {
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
                Ok(CommunitiesOutcome::NotFound) | Ok(CommunitiesOutcome::Unavailable) | Err(_) => {
                    RecommendedRead::Unavailable
                }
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

/// One community-profile read: the access-token guard and the upstream share
/// one verdict, exactly like the recommendation list.
enum ProfileRead {
    /// The closed upstream profile.
    Loaded(CommunityProfileDto),
    /// The community is absent or private without membership.
    NotFound,
    /// The session or the upstream token is no longer valid.
    Unauthenticated,
    /// The upstream is unhealthy, broke the contract or could not be reached.
    Unavailable,
}

async fn read_profile(
    state: &ShellState,
    communities: &Arc<dyn CommunitiesUpstream>,
    session_id: &str,
    slug: &str,
) -> ProfileRead {
    match session_guard::access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => match communities.profile(&token, slug).await {
            Ok(CommunitiesOutcome::Loaded(profile)) => ProfileRead::Loaded(profile),
            Ok(CommunitiesOutcome::NotFound) => ProfileRead::NotFound,
            Ok(CommunitiesOutcome::Unauthenticated) => ProfileRead::Unauthenticated,
            Ok(CommunitiesOutcome::Unavailable) | Err(_) => ProfileRead::Unavailable,
        },
        AccessTokenOutcome::Unauthenticated => ProfileRead::Unauthenticated,
        AccessTokenOutcome::Unavailable => ProfileRead::Unavailable,
    }
}

/// Maps the closed upstream profile to the view card; only an explicit
/// `isPrivate: true` raises the owner-only note.
fn profile_card(profile: CommunityProfileDto) -> CommunityProfileCard {
    CommunityProfileCard {
        name: profile.name,
        member_count: profile.member_count,
        is_private: profile.is_private.is_some_and(|is_private| is_private),
    }
}

/// The only role that may read `/communities/{slug}/settings`.
fn is_owner(profile: &CommunityProfileDto) -> bool {
    profile.role.as_deref() == Some("Owner")
}

/// Maps the closed upstream profile to the settings card; the toggle renders
/// `checked = !is_private`.
fn settings_card(profile: CommunityProfileDto) -> CommunitySettingsCard {
    CommunitySettingsCard {
        name: profile.name,
        slug: profile.slug,
        is_private: profile.is_private.is_some_and(|is_private| is_private),
    }
}

/// The shell "not found" page shared by an absent community and a non-owner.
fn community_not_found(session: &PageSession, state: &ShellState, locale: Locale) -> Response {
    let data = page_data(
        session,
        state,
        Route::Error {
            kind: ErrorKind::NotFound,
        },
        locale,
    );
    respond(data, session, state, StatusCode::NOT_FOUND)
}

fn not_found() -> Response {
    let mut response = StatusCode::NOT_FOUND.into_response();
    if let Ok(value) = HeaderValue::from_str(ERROR_CACHE_CONTROL) {
        response.headers_mut().insert(header::CACHE_CONTROL, value);
    }
    response
}
