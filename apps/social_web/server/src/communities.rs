#![forbid(unsafe_code)]
//! `/communities` surfaces: the recommended list, the community page and the
//! empty owned list.
//!
//! The recommended list is the wave 167 read-only slice: the shell reads the
//! viewer's recommendations with its server-side access token and renders
//! avatar initial, community name and member counter. The community page (wave
//! 169) reads one profile by slug and renders the source header: name, member
//! counter, the owner-only privacy note and the link back to the list. The
//! The settings page (wave 177) reads the same profile: the owner reads the
//! source tabs as a read-only adaptation, a non-owner reads the source
//! forbidden notice and an absent community the not-found notice. Search,
//! join, create, posts and every settings mutation stay with the front-door
//! owner.
//!
//! `/communities/own` reads the owned list and redirects to the first owned
//! community, keeping the source "not found" surface when the list is empty.
//! All three pages are SSR-only and carry no hydration payload.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_client_api_contracts::RecommendedCommunitiesDto;
use flora_client_api_contracts::generated::CommunityProfileDto;
use flora_shell::communities_upstream::{CommunitiesOutcome, CommunitiesUpstream};
use flora_shell::epoch_check::ShellState;
use flora_shell::render::{COOKIE_VARY, ERROR_CACHE_CONTROL};
use flora_shell::session_guard::{self, AccessTokenOutcome};
use social_web_view::content::{
    self, CommunityCard, CommunityProfileCard, CommunityRole, CommunitySettingsCard, ErrorKind,
    Route,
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
    let Ok(session) = page_session(&state, &headers).await else {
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
    let Ok(session) = page_session(&state, &headers).await else {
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
/// every other role reads the forbidden notice inside the settings surface and
/// an absent community reads the not-found notice there. The owner page is the
/// read-only adaptation: save, avatar, delete and leave affordances stay with
/// the front-door owner.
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
    let Ok(session) = page_session(&state, &headers).await else {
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
        // The source keeps settings to the owner; a non-owner reads the
        // forbidden notice inside the settings surface, never the controls.
        ProfileRead::Loaded(_) => {
            let data = page_data(
                &session,
                &state,
                Route::CommunitySettings { slug },
                page_locale,
            );
            let Ok(content) = content::resolve_community_settings_denied(&data) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            respond_content(&data, content, &session, &state, StatusCode::OK)
        }
        // An absent community reads the source not-found notice in the same
        // settings surface.
        ProfileRead::NotFound => {
            let data = page_data(
                &session,
                &state,
                Route::CommunitySettings { slug },
                page_locale,
            );
            let Ok(content) = content::resolve_community_settings_missing(&data) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            respond_content(&data, content, &session, &state, StatusCode::OK)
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
///
/// Mirrors the Next page: the owned list is read first and a non-empty list
/// replaces the route with `/communities/{slug}`; an empty list (or an
/// anonymous/unconfigured shell) keeps the source "not found" surface.
pub async fn show_own(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    let Ok(session) = page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Some(communities) = state.communities.clone() else {
        return own_not_found(&session, &state);
    };
    if !session.signed_in {
        return own_not_found(&session, &state);
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return own_not_found(&session, &state);
    };
    match read_owned(&state, &communities, &session_id).await {
        OwnedRead::Loaded(items) => match items.first() {
            Some(first) if is_owned_redirect_slug(&first.slug) => {
                redirect_to_community(&first.slug)
            }
            _ => own_not_found(&session, &state),
        },
        OwnedRead::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            redirect_to_login()
        }
        OwnedRead::Unavailable => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::CommunitiesUnavailable,
                },
                Locale::Ru,
            );
            respond(data, &session, &state, StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

/// The source "not found" surface for `/communities/own` (Russian-only).
fn own_not_found(session: &PageSession, state: &ShellState) -> Response {
    respond(
        page_data(session, state, Route::CommunitiesOwn, Locale::Ru),
        session,
        state,
        StatusCode::OK,
    )
}

/// One owned-list read: the access-token guard and the upstream share one
/// verdict, exactly like the recommendation list.
enum OwnedRead {
    /// Owned communities in upstream order.
    Loaded(Vec<CommunityProfileDto>),
    /// The session or the upstream token is no longer valid.
    Unauthenticated,
    /// The upstream is unhealthy, broke the contract or could not be reached.
    Unavailable,
}

async fn read_owned(
    state: &ShellState,
    communities: &Arc<dyn CommunitiesUpstream>,
    session_id: &str,
) -> OwnedRead {
    match session_guard::access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => match communities.owned(&token).await {
            Ok(CommunitiesOutcome::Loaded(items)) => OwnedRead::Loaded(items),
            Ok(CommunitiesOutcome::Unauthenticated) => OwnedRead::Unauthenticated,
            Ok(CommunitiesOutcome::NotFound) | Ok(CommunitiesOutcome::Unavailable) | Err(_) => {
                OwnedRead::Unavailable
            }
        },
        AccessTokenOutcome::Unauthenticated => OwnedRead::Unauthenticated,
        AccessTokenOutcome::Unavailable => OwnedRead::Unavailable,
    }
}

/// The upstream slug alphabet accepted as a `Location` path segment.
fn is_owned_redirect_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn redirect_to_community(slug: &str) -> Response {
    let mut response = StatusCode::SEE_OTHER.into_response();
    let headers = response.headers_mut();
    if let Ok(location) = HeaderValue::from_str(&format!("/communities/{slug}")) {
        headers.insert(header::LOCATION, location);
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::VARY, HeaderValue::from_static(COOKIE_VARY));
    response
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
        .map(|item| {
            // Next `parseOwnedCommunity` maps a falsy `memberCount` to 1
            // (`readNum(...) || 1`); keep the same rendered counter.
            let member_count = if item.member_count == 0 {
                1
            } else {
                item.member_count
            };
            CommunityCard {
                community_id: item.community_id,
                name: item.name,
                members: content::member_count_label(member_count),
                href: format!("/communities/{}", item.slug),
                avatar_url: content::avatar_png_url(item.avatar_uuid.as_deref()),
            }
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
        community_id: profile.community_id,
        slug: profile.slug,
        member_count: profile.member_count,
        is_private: profile.is_private.is_some_and(|is_private| is_private),
        role: CommunityRole::from_upstream(profile.role.as_deref()),
        avatar_url: content::avatar_png_url(profile.avatar_uuid.as_deref()),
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
        avatar_url: content::avatar_png_url(profile.avatar_uuid.as_deref()),
    }
}

fn not_found() -> Response {
    let mut response = StatusCode::NOT_FOUND.into_response();
    if let Ok(value) = HeaderValue::from_str(ERROR_CACHE_CONTROL) {
        response.headers_mut().insert(header::CACHE_CONTROL, value);
    }
    response
}
