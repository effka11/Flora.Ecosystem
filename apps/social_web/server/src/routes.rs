#![forbid(unsafe_code)]
//! Public Tier 1 routes mounted on the shell listener.
//!
//! Route handlers only parse the request, pick a [`Route`], and hand the
//! localized content to `view::page`; the shared content model and the
//! hydration attributes come from `social-web-view`, the same crate the P5-3
//! `wasm-entry` hydrates. `/` is an entry redirect, not a rendered page.

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use flora_shell::cookies::{csrf_cookie, read_cookie};
use flora_shell::csrf::new_csrf_token;
use flora_shell::epoch_check::ShellState;
use flora_shell::render::{
    COOKIE_VARY, ERROR_CACHE_CONTROL, PILOT_CACHE_CONTROL, PRIVATE_CACHE_CONTROL,
    render_response_with_body_and_cache,
};
use flora_shell::session_guard::{self, AccessTokenOutcome};
use flora_shell::session_is_live;
use flora_shell::{UnreadCounts, ViewerOutcome};
use social_web_view::content::{
    self, AccountRender, LOGIN_HREF, PageContent, PageData, Route, Theme,
};
use social_web_view::hydration;
use social_web_view::i18n::Locale;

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
    /// Mount the `/` entry redirect on this shell.
    pub root: bool,
    /// Mount `/login` on this shell.
    pub login: bool,
    /// Mount `/feed` on this shell.
    pub feed: bool,
    /// Mount the public `/profile/{username}` page on this shell.
    pub profile_public: bool,
    /// Mount `/rules` on this shell.
    pub rules: bool,
    /// Mount the public `/download` page on this shell.
    pub download: bool,
    /// Mount `/people` on this shell.
    pub people: bool,
    /// Mount the signed-in `/profile` page on this shell.
    pub profile: bool,
    /// Mount the `/feed/compose` composer and its `/compose` alias on this
    /// shell.
    pub compose: bool,
    /// Mount `/communities/own` on this shell.
    pub communities_own: bool,
    /// Mount `/communities` on this shell.
    pub communities: bool,
    /// Mount `/communities/{slug}` on this shell.
    pub community: bool,
    /// Mount `/communities/{slug}/settings` on this shell.
    pub community_settings: bool,
    /// Mount `/music/genre/{genre_id}` on this shell.
    pub music_genre: bool,
    /// Mount `/music/genre/{genre_id}/{subgenre_id}` on this shell.
    pub music_subgenre: bool,
    /// Mount `/music/artist/{artist_uuid}` on this shell.
    pub music_artist: bool,
    /// Mount `/music/playlist/{playlist_id}` on this shell.
    pub music_playlist: bool,
    /// Mount the `/music` hub on this shell.
    pub music: bool,
    /// Mount `/notifications` on this shell.
    pub notifications: bool,
    /// Mount `/messages` (the chat opener) and its script on this shell.
    pub messages: bool,
    /// Mount `/settings` on this shell.
    pub settings: bool,
}

impl RouteFlags {
    /// Flags from the deployment environment; routes are enabled by default.
    #[must_use]
    pub fn from_env() -> Self {
        Self {
            root: !disabled("SHELL_ROUTE_ROOT"),
            login: !disabled("SHELL_ROUTE_LOGIN"),
            feed: !disabled("SHELL_ROUTE_FEED"),
            profile_public: !disabled("SHELL_ROUTE_PROFILE_PUBLIC"),
            rules: !disabled("SHELL_ROUTE_RULES"),
            download: !disabled("SHELL_ROUTE_DOWNLOAD"),
            people: !disabled("SHELL_ROUTE_PEOPLE"),
            profile: !disabled("SHELL_ROUTE_PROFILE"),
            compose: !disabled("SHELL_ROUTE_COMPOSE"),
            communities_own: !disabled("SHELL_ROUTE_COMMUNITIES_OWN"),
            communities: !disabled("SHELL_ROUTE_COMMUNITIES"),
            community: !disabled("SHELL_ROUTE_COMMUNITY"),
            community_settings: !disabled("SHELL_ROUTE_COMMUNITY_SETTINGS"),
            music_genre: !disabled("SHELL_ROUTE_MUSIC_GENRE"),
            music_subgenre: !disabled("SHELL_ROUTE_MUSIC_SUBGENRE"),
            music_artist: !disabled("SHELL_ROUTE_MUSIC_ARTIST"),
            music_playlist: !disabled("SHELL_ROUTE_MUSIC_PLAYLIST"),
            music: !disabled("SHELL_ROUTE_MUSIC"),
            notifications: !disabled("SHELL_ROUTE_NOTIFICATIONS"),
            messages: !disabled("SHELL_ROUTE_MESSAGES"),
            settings: !disabled("SHELL_ROUTE_SETTINGS"),
        }
    }

    /// All Tier 1 Rust routes mounted (tests/default).
    #[must_use]
    pub const fn all() -> Self {
        Self {
            root: true,
            login: true,
            feed: true,
            profile_public: true,
            rules: true,
            download: true,
            people: true,
            profile: true,
            compose: true,
            communities_own: true,
            communities: true,
            community: true,
            community_settings: true,
            music_genre: true,
            music_subgenre: true,
            music_artist: true,
            music_playlist: true,
            music: true,
            notifications: true,
            messages: true,
            settings: true,
        }
    }
}

fn disabled(variable: &str) -> bool {
    std::env::var(variable).is_ok_and(|value| {
        let value = value.trim().to_ascii_lowercase();
        matches!(value.as_str(), "0" | "off" | "false" | "disabled")
    })
}

/// P5-1 pilot routes plus the P6-1 Tier 1 routes and the `/` entry redirect;
/// no other public routes are added.
pub fn app() -> Router<ShellState> {
    app_with(RouteFlags::from_env())
}

/// Same routes with explicit rollback flags (tests/deployments).
pub fn app_with(flags: RouteFlags) -> Router<ShellState> {
    let mut router = Router::new()
        // Logout is an action, not a page: it stays mounted so a stale
        // session can always be torn down through the shell.
        .route("/logout", post(crate::logout::submit))
        // The live plane (badge counters and their SRI-pinned script) serves
        // every signed-in dashboard page, so it is not tied to a page flag.
        .route(crate::unread::UNREAD_PATH, get(crate::unread::data))
        .route(
            crate::notifications::LIVE_SCRIPT_PATH,
            get(crate::notifications::script),
        )
        // Post reactions are actions on feed and profile cards, gated by the
        // content upstream and the live session rather than by a page flag.
        .route(
            "/api/posts/{post_uuid}/like",
            post(crate::post_actions::like),
        )
        .route(
            "/api/posts/{post_uuid}/repost",
            post(crate::post_actions::repost),
        )
        .route(
            "/api/posts/{post_uuid}",
            delete(crate::post_actions::delete_post),
        )
        // Comment thread proxies and mutations for feed post cards.
        .route(
            "/api/posts/{post_uuid}/comments",
            get(crate::comment_actions::list_comments)
                .post(crate::comment_actions::create_comment)
                .layer(axum::extract::DefaultBodyLimit::max(
                    crate::comment_actions::COMMENT_BODY_LIMIT,
                )),
        )
        .route(
            "/api/posts/{post_uuid}/comments/{comment_uuid}",
            delete(crate::comment_actions::delete_comment),
        )
        .route(
            "/api/posts/{post_uuid}/comments/{comment_uuid}/replies",
            get(crate::comment_actions::comment_replies),
        )
        .route(
            "/api/posts/{post_uuid}/comments/{comment_uuid}/like",
            post(crate::comment_actions::like_comment)
                .delete(crate::comment_actions::unlike_comment),
        )
        // Read-only transcoding poll for processing video plates; the live
        // script drives it from `data-flora-video-poll`.
        .route(
            "/api/posts/{post_uuid}/video/status",
            get(crate::video_status::status),
        )
        .route(
            "/api/posts/{post_uuid}/not-interested",
            post(crate::post_actions::not_interested),
        )
        .route(
            "/api/feed/authors/{author_uuid}/hide",
            post(crate::post_actions::hide_author)
                .delete(crate::feed_settings_actions::unhide_author),
        )
        .route(
            "/api/communities/{community_id}/dismiss",
            post(crate::post_actions::dismiss_community)
                .delete(crate::feed_settings_actions::undismiss_community),
        )
        // Feed settings and hidden-feed reads/writes for the settings page.
        .route(
            "/api/auth/me/feed-settings",
            get(crate::feed_settings_actions::get_settings)
                .patch(crate::feed_settings_actions::patch_settings)
                .layer(axum::extract::DefaultBodyLimit::max(
                    crate::feed_settings_actions::FEED_SETTINGS_BODY_SIZE_LIMIT,
                )),
        )
        .route(
            "/api/auth/me/feed/not-interested",
            delete(crate::feed_settings_actions::clear_not_interested),
        )
        .route(
            "/api/auth/me/feed/hidden-authors",
            get(crate::feed_settings_actions::list_hidden_authors),
        )
        .route(
            "/api/auth/me/feed/dismissed-communities",
            get(crate::feed_settings_actions::list_dismissed_communities),
        )
        .route(
            "/api/communities/{community_id}/join",
            post(crate::post_actions::join_community).delete(crate::post_actions::leave_community),
        )
        // Settings avatar mutations share the live-action gate (same-origin →
        // CSRF → action rate → session → access token); the body limit caps the
        // multipart upload before the handler parses it.
        .route(
            "/api/auth/profile/avatar",
            post(crate::avatar_actions::upload)
                .delete(crate::avatar_actions::delete)
                .layer(axum::extract::DefaultBodyLimit::max(
                    crate::avatar_actions::AVATAR_BODY_LIMIT,
                )),
        )
        // Live privacy and blocklist actions for `/settings`; the PATCH body is
        // a closed field set with a small cap, and blocklist usernames are
        // validated inside the handler before they reach the upstream path.
        .route(
            "/api/auth/me/privacy",
            get(crate::settings_actions::get_privacy)
                .patch(crate::settings_actions::update_privacy)
                .layer(axum::extract::DefaultBodyLimit::max(
                    crate::settings_actions::PRIVACY_BODY_SIZE_LIMIT,
                )),
        )
        .route(
            "/api/auth/me/blocks",
            get(crate::settings_actions::list_blocks),
        )
        .route(
            "/api/auth/me/blocks/{username}",
            post(crate::settings_actions::block_user).delete(crate::settings_actions::unblock_user),
        );
    if flags.root {
        router = router.route("/", get(root));
    }
    if flags.feed {
        router = router.route("/feed", get(crate::feed_page::show));
    }
    if flags.profile_public {
        router = router.route(
            "/profile/{username}",
            get(crate::profile_page::show_public_limited),
        );
    }
    if flags.rules {
        router = router.route("/rules", get(rules));
    }
    if flags.download {
        router = router.route("/download", get(download));
    }
    if flags.people {
        router = router
            .route("/people", get(crate::people_page::show))
            .route("/api/people/follow", post(crate::people_actions::follow))
            .route("/api/people/dismiss", post(crate::people_actions::dismiss));
    }
    if flags.profile {
        router = router.route(
            "/profile",
            get(crate::profile_page::show_own).post(crate::profile_page::submit_own),
        );
    }
    if flags.settings {
        router = router.route(
            "/settings",
            get(crate::settings::show).post(crate::settings::submit),
        );
    }
    if flags.compose {
        router = router
            .route(
                "/feed/compose",
                get(crate::compose::show).post(crate::compose::submit),
            )
            .route("/compose", get(crate::compose::show_alias));
    }
    if flags.communities_own {
        router = router.route("/communities/own", get(crate::communities::show_own));
    }
    if flags.communities {
        router = router.route("/communities", get(crate::communities::show));
    }
    if flags.community {
        // The static `/communities/own` route wins over this dynamic segment
        // (matchit gives static segments priority).
        router = router.route(
            "/communities/{slug}",
            get(crate::communities::show_community),
        );
    }
    if flags.community_settings {
        router = router.route(
            "/communities/{slug}/settings",
            get(crate::communities::show_community_settings),
        );
    }
    if flags.music {
        router = router.route("/music", get(crate::music::show_hub));
    }
    if flags.music_genre {
        router = router.route("/music/genre/{genre_id}", get(crate::music::show_genre));
    }
    if flags.music_subgenre {
        router = router.route(
            "/music/genre/{genre_id}/{subgenre_id}",
            get(crate::music::show_subgenre),
        );
    }
    if flags.music_artist {
        router = router.route(
            "/music/artist/{artist_uuid}",
            get(crate::music::show_artist),
        );
    }
    if flags.music_playlist {
        router = router.route(
            "/music/playlist/{playlist_id}",
            get(crate::music::show_playlist),
        );
    }
    if flags.notifications {
        router = router
            .route("/notifications", get(crate::notifications::show))
            .route("/api/notifications", get(crate::notifications::data))
            .route(
                "/api/notifications/read-all",
                post(crate::notifications::mark_all_read),
            )
            .route(
                "/api/notifications/all",
                delete(crate::notifications::delete_all),
            )
            .route(
                "/api/notifications/{notification_uuid}/read",
                post(crate::notifications::mark_read),
            );
    }
    if flags.login {
        router = router.route("/login", get(crate::login::show).post(crate::login::submit));
    }
    if flags.messages {
        router = router.route("/messages", get(crate::opener::show)).route(
            crate::opener::OPENER_SCRIPT_PATH,
            get(crate::opener::script),
        );
    }
    router
}

/// `/` is the entry redirect, not a screen: it always points at the auth form
/// and lets that route bounce a signed-in browser to `/feed`, matching the
/// TypeScript root page. The redirect is never cached.
async fn root() -> Response {
    redirect_to_login()
}

async fn rules(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    let Ok(session) = page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    respond(
        page_data(&session, &state, Route::Rules, locale(&headers)),
        &session,
        &state,
        StatusCode::OK,
    )
}

/// `/download` is the public, Russian-only APK channel page. The source page
/// reads `releases.json`; this SSR slice renders the recorded channel snapshot
/// from the content model, so the document language is pinned to Russian instead
/// of negotiating a locale the page does not have.
async fn download(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    let Ok(session) = page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    respond(
        page_data(&session, &state, Route::Download, Locale::Ru),
        &session,
        &state,
        StatusCode::OK,
    )
}

// `/profile` lives in `crate::profile_page` (own + public read through the
// profile upstream), `/feed` in `crate::feed_page` and `/people` in
// `crate::people_page`; those handlers supersede the pilot renderers removed
// from this file.
//
// `/notifications` lives in `crate::notifications`: the page is SSR-only and
// reads the inbox upstream, and the same module owns the `/api/notifications`
// refresh route and its live script.
//
// The notifications module is mounted by `app_with`; this file keeps the
// rollback flag and the shared page helpers it uses.

/// Redirects an anonymous browser to the auth form without caching the verdict.
pub(crate) fn redirect_to_login() -> Response {
    let mut response = StatusCode::SEE_OTHER.into_response();
    let headers = response.headers_mut();
    headers.insert(header::LOCATION, HeaderValue::from_static(LOGIN_HREF));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::VARY, HeaderValue::from_static("Cookie"));
    response
}

/// Render-only signed-in chrome resolved from the session cookie.
pub(crate) struct PageSession {
    pub(crate) account: Option<AccountRender>,
    pub(crate) csrf_cookie: Option<String>,
    pub(crate) signed_in: bool,
}

/// Reads the session cookie into the header chrome state.
///
/// A live session always gets a CSRF value for the logout form: the existing
/// cookie when present, a freshly minted one (returned as `Set-Cookie`)
/// otherwise. Tokens never enter the hydration payload.
pub(crate) async fn page_session(
    state: &ShellState,
    headers: &HeaderMap,
) -> Result<PageSession, ()> {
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
    let identity = viewer_identity(state, &session_id).await;
    Ok(PageSession {
        account: Some(AccountRender {
            csrf_token,
            ..identity.unwrap_or_default()
        }),
        csrf_cookie,
        signed_in: true,
    })
}

/// Signed-in account chrome identity from `GET /api/auth/me` plus the sidebar
/// unread counters.
///
/// Authentication/transport failures keep the session live and leave the
/// sidebar on its neutral fallback instead of failing the whole page; each
/// unread counter fails closed to `0`.
async fn viewer_identity(state: &ShellState, session_id: &str) -> Option<AccountRender> {
    let access_token = match session_guard::access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => token,
        AccessTokenOutcome::Unauthenticated | AccessTokenOutcome::Unavailable => return None,
    };
    let me_future = async {
        let auth = state.auth.as_ref()?;
        match auth.me(&access_token).await {
            Ok(ViewerOutcome::Viewer(me)) => Some(me),
            Ok(ViewerOutcome::Unauthenticated | ViewerOutcome::Unavailable) | Err(_) => None,
        }
    };
    let unread_future = async {
        match state.unread.as_ref() {
            Some(upstream) => upstream.counts(&access_token).await,
            None => UnreadCounts::default(),
        }
    };
    let (me, unread) = tokio::join!(me_future, unread_future);
    let me = me?;
    Some(AccountRender {
        user_uuid: me.user_uuid.clone(),
        display_name: me.display_name.clone(),
        username: me.username.clone(),
        email: me.email.clone(),
        phone: me.phone.clone(),
        avatar_uuid: me.avatar_uuid.clone(),
        birth_date: me.birth_date.clone().unwrap_or_default(),
        status: me.status.clone(),
        account_blocked: me.account_blocked,
        account_blocked_until: me.account_blocked_until.clone().unwrap_or_default(),
        unread_messages: unread.messages,
        unread_notifications: unread.notifications,
        ..AccountRender::default()
    })
}

pub(crate) fn session_cookie(state: &ShellState, headers: &HeaderMap) -> Option<String> {
    let cookie_header = headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())?;
    read_cookie(Some(cookie_header), &state.policy.session_cookie).map(str::to_string)
}

pub(crate) fn page_data(
    session: &PageSession,
    state: &ShellState,
    route: Route,
    locale: Locale,
) -> PageData {
    let mut data = PageData::new(
        route,
        locale,
        state.policy.public_origin.clone(),
        Theme::Dark,
    );
    data.account = session.account.clone();
    data
}

pub(crate) fn locale(headers: &HeaderMap) -> Locale {
    Locale::negotiate(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    )
}

/// Renders one page with the cache policy of its session state.
///
/// Signed-in pages are per-user (`private, no-store`); both variants vary on
/// the session cookie because the header offers either the logout form or the
/// sign-in link.
pub(crate) fn respond(
    data: PageData,
    session: &PageSession,
    state: &ShellState,
    status: StatusCode,
) -> Response {
    let Ok(content) = content::resolve(&data) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    respond_content(&data, content, session, state, status)
}

/// Renders one already-resolved page.
///
/// `/communities` reads per-user cards after the plain resolver ran, so its
/// route builds the content itself and hands it here; the cache policy, the
/// SSR-only decision and the response assembly stay identical to [`respond`].
pub(crate) fn respond_content(
    data: &PageData,
    content: PageContent,
    session: &PageSession,
    state: &ShellState,
    status: StatusCode,
) -> Response {
    // `/notifications`, `/download`, the composers, every `/communities`
    // surface and every `/music` page are SSR-only. The notification, community
    // and music rows are per-user data read from upstreams, not route data the
    // client entry could re-render from the payload; `/download` and
    // `/communities/own` render static snapshots with no client router state;
    // the composer carries single-use form tokens. None of these pages links the
    // wasm loader. The live script (inbox refresh + sidebar badge counters) is
    // pinned on `/notifications` and on every signed-in dashboard page whose
    // chrome carries the badges.
    let ssr_only = matches!(
        data.route,
        Route::Feed { .. }
            | Route::Profile { .. }
            | Route::ProfileOwn
            | Route::People { .. }
            | Route::Settings
            | Route::Communities
            | Route::Community { .. }
            | Route::CommunitySettings { .. }
            | Route::CommunitiesOwn
            | Route::MusicGenre { .. }
            | Route::MusicSubgenre { .. }
            | Route::MusicArtist { .. }
            | Route::MusicPlaylist { .. }
            | Route::Music
            | Route::Notifications
            | Route::Messages
            | Route::Download
            | Route::Compose
    );
    let live_badges = data
        .account
        .as_ref()
        .is_some_and(|account| !account.account_blocked)
        && !matches!(data.route, Route::Login | Route::Rules | Route::Download);
    let live_script = matches!(data.route, Route::Notifications) || live_badges;
    let hydration = if ssr_only {
        hydration::HydrationAttributes::ssr_only()
    } else {
        let Ok(hydration) = hydration::attributes(data) else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        hydration
    };
    let Ok(mut page) = view::page(&content) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if live_script {
        page.push_head(crate::notifications::live_script_head_tag());
    }
    // The hydrated route group carries exactly one external, SRI-pinned loader
    // tag; without the opt-in asset registry the pages stay script-free.
    if let Some(assets) = &state.assets
        && !ssr_only
    {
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
    use flora_shell::people_upstream::ReqwestPeopleUpstream;
    use flora_shell::profile_upstream::ReqwestProfileUpstream;
    use flora_shell::{
        MemorySessions, ReqwestEpochUpstream, SessionTokens, ShellPolicy, UpstreamKeyRing,
        service_jwt::unix_now,
    };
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
        .with_profile(Arc::new(
            ReqwestProfileUpstream::new("http://127.0.0.1:9").expect("profile upstream"),
        ))
        .with_people(Arc::new(
            ReqwestPeopleUpstream::new("http://127.0.0.1:9").expect("people upstream"),
        ))
    }

    /// Shell with one live session under `session-1`.
    fn state_with_session() -> ShellState {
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
        .with_profile(Arc::new(
            ReqwestProfileUpstream::new("http://127.0.0.1:9").expect("profile upstream"),
        ))
        .with_people(Arc::new(
            ReqwestPeopleUpstream::new("http://127.0.0.1:9").expect("people upstream"),
        ))
    }

    fn get(uri: &str, cookie: Option<&str>) -> Request<Body> {
        let mut builder = Request::builder().uri(uri);
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        builder.body(Body::empty()).expect("request")
    }

    fn header_value(response: &Response, name: header::HeaderName) -> Option<&str> {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    }

    #[tokio::test]
    async fn the_login_rollback_flag_unmounts_only_that_route() {
        let app = app_with(RouteFlags {
            login: false,
            ..RouteFlags::all()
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

    #[tokio::test]
    async fn the_people_rollback_flag_unmounts_only_that_route() {
        let app = app_with(RouteFlags {
            people: false,
            ..RouteFlags::all()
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
        let all = RouteFlags::all();
        assert!(all.root);
        assert!(all.login);
        assert!(all.feed);
        assert!(all.profile_public);
        assert!(all.rules);
        assert!(all.download);
        assert!(all.people);
        assert!(all.profile);
        assert!(all.compose);
        assert!(all.communities_own);
        assert!(all.communities);
        assert!(all.community);
        assert!(all.community_settings);
        assert!(all.notifications);
        assert!(all.messages);
    }

    #[test]
    fn the_music_genre_rollback_flag_is_on_by_default() {
        assert!(RouteFlags::all().music_genre);
        assert!(RouteFlags::all().music_subgenre);
        assert!(RouteFlags::all().music_artist);
        assert!(RouteFlags::all().music_playlist);
        assert!(RouteFlags::all().music);
    }

    #[tokio::test]
    async fn the_messages_rollback_flag_unmounts_only_that_route() {
        let app = app_with(RouteFlags {
            messages: false,
            ..RouteFlags::all()
        })
        .with_state(state());
        let messages = app
            .clone()
            .oneshot(get("/messages", None))
            .await
            .expect("messages");
        assert_eq!(messages.status(), StatusCode::NOT_FOUND);
        let script = app
            .clone()
            .oneshot(get(crate::opener::OPENER_SCRIPT_PATH, None))
            .await
            .expect("script");
        assert_eq!(script.status(), StatusCode::NOT_FOUND);
        let rules = app.oneshot(get("/rules", None)).await.expect("rules");
        assert_eq!(rules.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn the_root_route_redirects_to_the_form_without_caching() {
        let app = app_with(RouteFlags::all()).with_state(state());
        for cookie in [None, Some("__Host-flora_refresh=session-1")] {
            let response = app.clone().oneshot(get("/", cookie)).await.expect("root");
            assert_eq!(response.status(), StatusCode::SEE_OTHER);
            assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
            assert_eq!(
                header_value(&response, header::CACHE_CONTROL),
                Some("no-store")
            );
            assert_eq!(header_value(&response, header::VARY), Some("Cookie"));
        }
    }

    #[tokio::test]
    async fn the_root_rollback_flag_unmounts_only_that_route() {
        let app = app_with(RouteFlags {
            root: false,
            ..RouteFlags::all()
        })
        .with_state(state());
        let root = app.clone().oneshot(get("/", None)).await.expect("root");
        assert_eq!(root.status(), StatusCode::NOT_FOUND);
        let login = app.oneshot(get("/login", None)).await.expect("login");
        assert_eq!(login.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn the_feed_rollback_flag_unmounts_only_that_route() {
        let app = app_with(RouteFlags {
            feed: false,
            ..RouteFlags::all()
        })
        .with_state(state());
        let feed = app.clone().oneshot(get("/feed", None)).await.expect("feed");
        assert_eq!(feed.status(), StatusCode::NOT_FOUND);
        let rules = app.oneshot(get("/rules", None)).await.expect("rules");
        assert_eq!(rules.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn the_public_profile_rollback_flag_unmounts_only_that_page() {
        let app = app_with(RouteFlags {
            profile_public: false,
            ..RouteFlags::all()
        })
        .with_state(state_with_session());
        let public = app
            .clone()
            .oneshot(get("/profile/alice", None))
            .await
            .expect("public profile");
        assert_eq!(public.status(), StatusCode::NOT_FOUND);
        let own = app
            .oneshot(get("/profile", Some("__Host-flora_refresh=session-1")))
            .await
            .expect("own profile");
        assert_ne!(own.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn the_rules_rollback_flag_unmounts_only_that_route() {
        let app = app_with(RouteFlags {
            rules: false,
            ..RouteFlags::all()
        })
        .with_state(state());
        let rules = app
            .clone()
            .oneshot(get("/rules", None))
            .await
            .expect("rules");
        assert_eq!(rules.status(), StatusCode::NOT_FOUND);
        let download = app.oneshot(get("/download", None)).await.expect("download");
        assert_eq!(download.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn the_download_rollback_flag_unmounts_only_that_route() {
        let app = app_with(RouteFlags {
            download: false,
            ..RouteFlags::all()
        })
        .with_state(state());
        let download = app
            .clone()
            .oneshot(get("/download", None))
            .await
            .expect("download");
        assert_eq!(download.status(), StatusCode::NOT_FOUND);
        let rules = app.oneshot(get("/rules", None)).await.expect("rules");
        assert_eq!(rules.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn profile_own_anonymous_and_stale_sessions_redirect_to_login() {
        let app = app_with(RouteFlags::all()).with_state(state());
        let anonymous = app
            .clone()
            .oneshot(get("/profile", None))
            .await
            .expect("anonymous profile");
        assert_eq!(anonymous.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&anonymous, header::LOCATION), Some("/login"));
        assert_eq!(
            header_value(&anonymous, header::CACHE_CONTROL),
            Some("no-store")
        );

        let stale = app
            .oneshot(get("/profile", Some("__Host-flora_refresh=gone")))
            .await
            .expect("stale profile");
        assert_eq!(stale.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&stale, header::LOCATION), Some("/login"));
    }

    #[tokio::test]
    async fn the_profile_rollback_flag_unmounts_only_that_route() {
        let app = app_with(RouteFlags {
            profile: false,
            ..RouteFlags::all()
        })
        .with_state(state_with_session());
        let profile = app
            .clone()
            .oneshot(get("/profile", Some("__Host-flora_refresh=session-1")))
            .await
            .expect("profile");
        assert_eq!(profile.status(), StatusCode::NOT_FOUND);
        let public = app
            .clone()
            .oneshot(get("/profile/alice", None))
            .await
            .expect("public profile");
        assert_eq!(public.status(), StatusCode::SERVICE_UNAVAILABLE);
        let people = app.oneshot(get("/people", None)).await.expect("people");
        assert_eq!(people.status(), StatusCode::SEE_OTHER);
    }

    #[tokio::test]
    async fn the_community_settings_rollback_flag_unmounts_only_that_route() {
        let app = app_with(RouteFlags {
            community_settings: false,
            ..RouteFlags::all()
        })
        .with_state(state_with_session());
        let settings = app
            .clone()
            .oneshot(get(
                "/communities/rustaceans/settings",
                Some("__Host-flora_refresh=session-1"),
            ))
            .await
            .expect("community settings");
        assert_eq!(settings.status(), StatusCode::NOT_FOUND);
        let own = app
            .oneshot(get("/communities/own", None))
            .await
            .expect("communities own");
        assert_eq!(own.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn the_compose_rollback_flag_unmounts_only_that_route() {
        let app = app_with(RouteFlags {
            compose: false,
            ..RouteFlags::all()
        })
        .with_state(state_with_session());
        let compose = app
            .clone()
            .oneshot(get("/feed/compose", None))
            .await
            .expect("compose");
        assert_eq!(compose.status(), StatusCode::NOT_FOUND);
        let alias = app
            .clone()
            .oneshot(get("/compose", None))
            .await
            .expect("compose alias");
        assert_eq!(alias.status(), StatusCode::NOT_FOUND);
        let rules = app.oneshot(get("/rules", None)).await.expect("rules");
        assert_eq!(rules.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn the_communities_own_rollback_flag_unmounts_only_that_route() {
        let app = app_with(RouteFlags {
            communities_own: false,
            ..RouteFlags::all()
        })
        .with_state(state());
        let own = app
            .clone()
            .oneshot(get("/communities/own", None))
            .await
            .expect("communities own");
        assert_eq!(own.status(), StatusCode::NOT_FOUND);
        let rules = app.oneshot(get("/rules", None)).await.expect("rules");
        assert_eq!(rules.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn the_notifications_rollback_flag_unmounts_only_that_route() {
        let app = app_with(RouteFlags {
            notifications: false,
            ..RouteFlags::all()
        })
        .with_state(state_with_session());
        let notifications = app
            .clone()
            .oneshot(get(
                "/notifications",
                Some("__Host-flora_refresh=session-1"),
            ))
            .await
            .expect("notifications");
        assert_eq!(notifications.status(), StatusCode::NOT_FOUND);
        let rules = app.oneshot(get("/rules", None)).await.expect("rules");
        assert_eq!(rules.status(), StatusCode::OK);
    }
}
