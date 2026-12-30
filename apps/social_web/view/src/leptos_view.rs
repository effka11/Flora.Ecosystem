#![forbid(unsafe_code)]
//! Leptos body view for the shared `social.*` content model.
//!
//! The module is feature-gated: `leptos-ssr` renders the same body the shell
//! emits through `render-contracts`, and `leptos-hydrate` adopts that DOM in
//! the P5-3 `wasm-entry`. Both renderers consume [`PageContent`] and
//! [`HydrationAttributes`], so localization, list identity and the hydration
//! signature cannot drift between server and client.

use flora_ui::leptos_view::{Avatar, Button, EmptyState, Field, Form, HiddenInput, List, Text};
use flora_ui::{
    AvatarSize, ButtonType, ButtonVariant, FormMethod, Heading, InputType, ListKind, TextTone,
};
use leptos::prelude::*;

use crate::content::{
    AccountChrome, Active, Body, COMPOSE_HREF, Chrome, CommunitiesContent, CommunitiesOwnContent,
    CommunityCard, CommunityContent, CommunityRole, ComposeSurface, DownloadContent, ErrorContent,
    FEED_HREF, FLORA_TITLE_SEPARATOR, FeedContent, FeedKindSource, LOGIN_HREF, LOGOUT_ACTION,
    LoginContent, LoginMode, MusicGenreSurface, NOTIFICATIONS_EMPTY_ID, NOTIFICATIONS_HREF,
    NOTIFICATIONS_LIST_ID, NOTIFICATIONS_STATUS_ID, NOTIFICATIONS_UNREAD_ID, NotificationKind,
    NotificationsContent, PEOPLE_HREF, PROFILE_HREF, PageContent, Pagination, PeopleContent,
    PeopleTabSource, PersonCard, PostCard, PostReposter, PostVideo, PostVideoState, ProfileContent,
    ProfileOwnContent, ProfilePost, ProfileSetupForm, RULES_HREF, RulesContent, SETTINGS_HREF,
};
#[cfg(feature = "leptos-ssr")]
use crate::content::{
    CommunitySettingsCard, CommunitySettingsContent, ComposeContent, EmailChangeContent,
    EnrollmentContent, MessagesContent, MusicArtistContent, MusicCollectionContent,
    MusicGenreContent, MusicHubContent, MusicPlaylistContent, MusicTrackCard, MusicTrackSourceCard,
    SettingsContent, SettingsField, SettingsFieldKind, SettingsForm, SettingsProfile,
    SettingsProfileForm, SettingsSecurityContent, music_cover_color_id, music_track_count_label,
    music_track_kind, track_duration_label,
};
use crate::hydration::{self, HydrationAttributes, MAIN_ELEMENT_ID};

/// Renders the hydrated `<body>` content: header and main.
///
/// SSR renders this whole body; the P5-3 client entry adopts only [`main_body`],
/// the same children the main element is built from, so the router can hydrate a
/// swapped `<main>` without a second view definition.
#[must_use]
pub fn body(content: PageContent, hydration: HydrationAttributes) -> AnyView {
    let chrome = content.chrome.clone();
    let active = content.active;
    let account = content.account.clone();
    let route_key = content.route_key.clone();
    let theme = content.theme;
    let trellis = TrellisSurface::of(&content.body);
    let public_site = matches!(
        &content.body,
        Body::Rules(_) | Body::Download(_) | Body::Login(_)
    );
    let blocked = !public_site && account.as_ref().is_some_and(|state| state.account_blocked);
    let dashboard = account.is_some() && !public_site && !blocked;
    let unread = NavUnread::of(account.as_ref(), &content.body);
    let main = main_element(
        &route_key,
        theme.as_str(),
        &hydration,
        main_body(content),
        trellis,
        dashboard,
    );
    let header = (!blocked).then(|| {
        site_header(
            &chrome,
            active,
            account.as_ref(),
            public_site,
            &route_key,
            unread,
        )
    });
    let dock = dashboard
        .then(|| view! { <div class="flora-flow-mini-dock" aria-hidden="true"></div> }.into_any());
    view! {
        {header}
        {main}
        {dock}
    }
    .into_any()
}

/// Children of the hydration root `<main>`.
///
/// This is the unit the client router adopts after it replaces `<main>`: the
/// initial body hydration and every route transition use the same view, so the
/// served DOM and the hydrated DOM cannot drift.
#[must_use]
pub fn main_body(content: PageContent) -> Vec<AnyView> {
    let public_site = matches!(
        &content.body,
        Body::Rules(_) | Body::Download(_) | Body::Login(_)
    );
    if !public_site
        && let Some(account) = content
            .account
            .as_ref()
            .filter(|account| account.account_blocked)
    {
        return vec![blocked_wall(account)];
    }
    let csrf_token = content
        .account
        .as_ref()
        .map(|account| account.csrf_token.clone())
        .unwrap_or_default();
    let viewer_username = content
        .account
        .as_ref()
        .map(|account| {
            account
                .handle
                .trim()
                .trim_start_matches('@')
                .to_ascii_lowercase()
        })
        .unwrap_or_default();
    let PageContent {
        route_key, body, ..
    } = content;
    match body {
        Body::Feed(feed) => feed_children(&route_key, feed, &csrf_token, &viewer_username),
        Body::Profile(profile) => profile_children(&route_key, profile, &csrf_token),
        Body::ProfileOwn(profile) => profile_own_children(&route_key, profile, &csrf_token),
        // `/settings` is SSR-only and never carries a hydration payload, so the
        // settings view is not linked into the wasm route-group artifact.
        #[cfg(feature = "leptos-ssr")]
        Body::Settings(settings) => settings_children(*settings),
        #[cfg(not(feature = "leptos-ssr"))]
        Body::Settings(_) => Vec::new(),
        #[cfg(feature = "leptos-ssr")]
        Body::Compose(compose) => compose_children(compose),
        #[cfg(not(feature = "leptos-ssr"))]
        Body::Compose(_) => Vec::new(),
        Body::Communities(communities) => communities_children(communities, &csrf_token),
        Body::Community(community) => community_children(community, &csrf_token),
        // `/communities/{slug}/settings` is SSR-only and never carries a
        // hydration payload, so the settings view is not linked into the wasm
        // artifact.
        #[cfg(feature = "leptos-ssr")]
        Body::CommunitySettings(settings) => community_settings_children(settings),
        #[cfg(not(feature = "leptos-ssr"))]
        Body::CommunitySettings(_) => Vec::new(),
        Body::CommunitiesOwn(own) => communities_own_children(own),
        // `/music/genre/{genreId}` is SSR-only and never carries a hydration
        // payload, so the genre view is not linked into the wasm artifact.
        #[cfg(feature = "leptos-ssr")]
        Body::MusicGenre(genre) => music_genre_children(genre),
        #[cfg(not(feature = "leptos-ssr"))]
        Body::MusicGenre(_) => Vec::new(),
        // `/music/artist/{artistUuid}` is SSR-only and never carries a
        // hydration payload, so the artist view is not linked into the wasm
        // artifact.
        #[cfg(feature = "leptos-ssr")]
        Body::MusicArtist(artist) => music_artist_children(artist),
        #[cfg(not(feature = "leptos-ssr"))]
        Body::MusicArtist(_) => Vec::new(),
        // `/music/playlist/{playlistId}` is SSR-only and never carries a
        // hydration payload, so the playlist view is not linked into the wasm
        // artifact.
        #[cfg(feature = "leptos-ssr")]
        Body::MusicPlaylist(playlist) => music_playlist_children(playlist),
        #[cfg(not(feature = "leptos-ssr"))]
        Body::MusicPlaylist(_) => Vec::new(),
        // `/music` is SSR-only and never carries a hydration payload, so the
        // hub view is not linked into the wasm artifact.
        #[cfg(feature = "leptos-ssr")]
        Body::Music(hub) => music_hub_children(hub),
        #[cfg(not(feature = "leptos-ssr"))]
        Body::Music(_) => Vec::new(),
        Body::People(people) => people_children(&route_key, people, &csrf_token),
        Body::Notifications(notifications) => notifications_children(&route_key, notifications),
        // `/messages` is SSR-only and never carries a hydration payload, so the
        // read-only list shell is not linked into the wasm artifact.
        #[cfg(feature = "leptos-ssr")]
        Body::Messages(messages) => messages_children(messages),
        #[cfg(not(feature = "leptos-ssr"))]
        Body::Messages(_) => Vec::new(),
        Body::Rules(rules) => rules_children(&route_key, rules),
        Body::Download(download) => download_children(&route_key, download),
        Body::Login(login) => login_children(login),
        Body::Error(error) => error_children(error),
    }
}

/// SSR document body with only the blocked-account wall (no header, no opener frame).
#[cfg(feature = "leptos-ssr")]
#[must_use]
pub fn blocked_wall_html(account: &AccountChrome) -> String {
    let wall = blocked_wall(account);
    view! {
        <main
            class="flora-page flora-blocked-wall-page"
            id=MAIN_ELEMENT_ID
            tabindex="-1"
            data-flora-theme="dark"
        >
            {wall}
        </main>
    }
    .into_view()
    .to_html()
}

/// SSR helper for the hydration contract test: the same body as HTML.
#[cfg(feature = "leptos-ssr")]
#[must_use]
pub fn body_html(content: PageContent, hydration: HydrationAttributes) -> String {
    body(content, hydration).into_view().to_html()
}

/// SSR helper for the router hydration contract: `<main>` children as HTML.
#[cfg(feature = "leptos-ssr")]
#[must_use]
pub fn main_body_html(content: PageContent) -> String {
    main_body(content).into_view().to_html()
}

/// Dashboard-chrome glyph shared with the Next sidebar navigation.
fn nav_icon(path: &'static str) -> AnyView {
    view! {
        <svg class="flora-nav-icon" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
            <path d=path></path>
        </svg>
    }
    .into_any()
}

fn site_header(
    chrome: &Chrome,
    active: Active,
    account: Option<&AccountChrome>,
    public_site: bool,
    route_key: &str,
    unread: NavUnread,
) -> AnyView {
    if public_site {
        return public_header(chrome);
    }
    if let Some(state) = account {
        return dashboard_header(chrome, active, state, route_key, unread);
    }
    default_header(chrome, active, account)
}

/// Public `/rules`, `/download` and `/login` chrome: logo + sign-in link.
fn public_header(chrome: &Chrome) -> AnyView {
    let site = chrome.site_name.clone();
    let sign_in = chrome.sign_in_label.clone();
    let brand_id = hydration::link_node("brand", LOGIN_HREF).dom_attr();
    let login_id = hydration::link_node("account", LOGIN_HREF).dom_attr();
    let brand_aria = format!("Flora{}вход", FLORA_TITLE_SEPARATOR);
    view! {
        <header class="flora-site-header flora-site-header--public">
            <div class="flora-site-header__inner">
                <a class="flora-brand" href=LOGIN_HREF aria-label=brand_aria data-flora-id=brand_id>
                    <span class="flora-logo-mark" aria-hidden="true">
                        <span class="flora-logo-mark__glyph"></span>
                    </span>
                    <span class="flora-brand__text">{site}</span>
                </a>
                <a class="flora-public-login" href=LOGIN_HREF data-flora-id=login_id>{sign_in}</a>
            </div>
        </header>
    }
    .into_any()
}

fn default_header(chrome: &Chrome, active: Active, account: Option<&AccountChrome>) -> AnyView {
    let brand_id = hydration::link_node("brand", FEED_HREF).dom_attr();
    let feed_id = hydration::link_node("nav", FEED_HREF).dom_attr();
    let people_id = hydration::link_node("nav", PEOPLE_HREF).dom_attr();
    let profile_id = hydration::link_node("nav", PROFILE_HREF).dom_attr();
    let notifications_id = hydration::link_node("nav", NOTIFICATIONS_HREF).dom_attr();
    let rules_id = hydration::link_node("nav", RULES_HREF).dom_attr();
    let site = chrome.site_name.clone();
    let feed = chrome.feed_label.clone();
    let people = chrome.people_label.clone();
    let profile = chrome.profile_label.clone();
    let notifications = chrome.notifications_label.clone();
    let rules = chrome.rules_label.clone();
    let nav_aria = chrome.nav_aria.clone();
    let feed_current = (active == Active::Feed).then_some("page");
    let people_current = (active == Active::People).then_some("page");
    let profile_current = (active == Active::ProfileOwn).then_some("page");
    let notifications_current = (active == Active::Notifications).then_some("page");
    let rules_current = (active == Active::Rules).then_some("page");
    let feed_icon = nav_icon("M12 2L2 10v12h7v-6h6v6h7V10L12 2z");
    let people_icon = nav_icon(
        "M12 2C8.13 2 5 5.13 5 9c0 5.25 7 13 7 13s7-7.75 7-13c0-3.87-3.13-7-7-7zm0 9.5a2.5 2.5 0 1 1 0-5 2.5 2.5 0 0 1 0 5z",
    );
    let profile_icon = nav_icon(
        "M12 12a5 5 0 1 0 0-10 5 5 0 0 0 0 10zm0 2c-4.42 0-8 2.24-8 5v1h16v-1c0-2.76-3.58-5-8-5z",
    );
    let notifications_icon = nav_icon(
        "M12 22c1.1 0 2-.9 2-2h-4c0 1.1.89 2 2 2zm6-6v-5c0-3.07-1.64-5.64-4.5-6.32V4c0-.83-.67-1.5-1.5-1.5s-1.5.67-1.5 1.5v.68C7.63 5.36 6 7.92 6 11v5l-2 2v1h16v-1l-2-2z",
    );
    let rules_icon = nav_icon(
        "M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8l-6-6zm2 16H8v-2h8v2zm0-4H8v-2h8v2zm-3-5V3.5L18.5 9H13z",
    );
    // Own profile and notifications are authenticated Tier 1 routes: a
    // signed-out browser gets no dead primary-navigation entry.
    let profile_link = account.is_some().then(|| {
        view! {
            <li>
                <a class="flora-nav-link" href=PROFILE_HREF aria-current=profile_current data-flora-id=profile_id>
                    {profile_icon}
                    <span class="flora-nav-text">{profile}</span>
                </a>
            </li>
        }
        .into_any()
    });
    let notifications_link = account.is_some().then(|| {
        view! {
            <li>
                <a class="flora-nav-link" href=NOTIFICATIONS_HREF aria-current=notifications_current data-flora-id=notifications_id>
                    {notifications_icon}
                    <span class="flora-nav-text">{notifications}</span>
                </a>
            </li>
        }
        .into_any()
    });
    let account = account_area(chrome, account);
    view! {
        <header class="flora-site-header">
            <div class="flora-site-header__inner">
                <div class="flora-site-header__start">
                    <a class="flora-brand" href=FEED_HREF data-flora-id=brand_id>
                        <span class="flora-logo-mark" aria-hidden="true">
                            <span class="flora-logo-mark__glyph"></span>
                        </span>
                        <span class="flora-brand__text">{site}</span>
                    </a>
                    <nav aria-label=nav_aria class="flora-site-nav">
                        <List class="flora-nav-list">
                            <li>
                                <a class="flora-nav-link" href=FEED_HREF aria-current=feed_current data-flora-id=feed_id>
                                    {feed_icon}
                                    <span class="flora-nav-text">{feed}</span>
                                </a>
                            </li>
                            <li>
                                <a class="flora-nav-link" href=PEOPLE_HREF aria-current=people_current data-flora-id=people_id>
                                    {people_icon}
                                    <span class="flora-nav-text">{people}</span>
                                </a>
                            </li>
                            {profile_link}
                            {notifications_link}
                            <li>
                                <a class="flora-nav-link" href=RULES_HREF aria-current=rules_current data-flora-id=rules_id>
                                    {rules_icon}
                                    <span class="flora-nav-text">{rules}</span>
                                </a>
                            </li>
                        </List>
                    </nav>
                </div>
                {account}
            </div>
        </header>
    }
    .into_any()
}

/// Signed-in logout form or the signed-out sign-in link.
///
/// The header is server markup and is not hydrated, so the CSRF value stays in
/// the rendered DOM and never enters the hydration payload.
fn account_area(chrome: &Chrome, account: Option<&AccountChrome>) -> AnyView {
    account_area_with_class(chrome, account, "flora-account")
}

fn account_area_with_class(
    chrome: &Chrome,
    account: Option<&AccountChrome>,
    class: &str,
) -> AnyView {
    match account {
        Some(state) => {
            let csrf = state.csrf_token.clone();
            let label = chrome.logout_label.clone();
            let aria = chrome.logout_label.clone();
            view! {
                <div class=class>
                    <Form action=LOGOUT_ACTION method=FormMethod::Post aria_label=Some(aria)>
                        <HiddenInput name="__flora_csrf" value=csrf/>
                        <Button
                            label=label
                            variant=ButtonVariant::Secondary
                            button_type=ButtonType::Submit
                        />
                    </Form>
                </div>
            }
            .into_any()
        }
        None => {
            let label = chrome.sign_in_label.clone();
            let id = hydration::link_node("account", LOGIN_HREF).dom_attr();
            view! {
                <div class=class>
                    <a class="flora-nav-link" href=LOGIN_HREF data-flora-id=id>{label}</a>
                </div>
            }
            .into_any()
        }
    }
}

/// Unread counters for the signed-in sidebar badges.
#[derive(Clone, Copy, Default)]
struct NavUnread {
    /// Unread conversations for the messages badge.
    messages: u32,
    /// Unread notifications for the notifications badge.
    notifications: u32,
}

impl NavUnread {
    fn of(account: Option<&AccountChrome>, body: &Body) -> Self {
        let body_notifications = match body {
            Body::Notifications(notifications) => notifications.unread_count,
            _ => 0,
        };
        let (messages, notifications) = account
            .map(|state| (state.unread_messages, state.unread_notifications))
            .unwrap_or_default();
        Self {
            messages,
            notifications: notifications.max(body_notifications),
        }
    }

    fn from_account(account: &AccountChrome) -> Self {
        Self {
            messages: account.unread_messages,
            notifications: account.unread_notifications,
        }
    }
}

const DASHBOARD_COMPOSE_HREF: &str = "/compose";
const MESSAGES_HREF: &str = "/messages";
const COMMUNITIES_HREF: &str = "/communities";
const MUSIC_HREF: &str = "/music";

const DASHBOARD_MESSAGES_PATH: &str =
    "M19 4H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h3l2.5 4.5 2.5-4.5H19a2 2 0 0 0 2-2V6a2 2 0 0 0-2-2z";
const DASHBOARD_COMMUNITIES_PATH_A: &str = "m 468.5,-0.5 c 10.182,15.7071 17.682,32.7071 22.5,51 14.82,49.839 18.82,100.505 12,152 -6.136,38.781 -23.636,71.281 -52.5,97.5 -9.791,8.726 -20.125,16.726 -31,24 -20.012,11.674 -40.346,22.841 -61,33.5 -5.047,-17.639 -8.68359,-31.79237 -16.30359,-48.48637 C 339.86777,303.31115 331.667,290.833 331.5,290.5 c 9.47518,-15.50394 38.41171,-12.81385 111.45787,-132.58612 0.50434,-0.89875 1.00561,-1.7994 1.5038,-2.70195 4.03394,-7.30798 7.86648,-14.74043 11.4962,-22.29805 0.671,-5.644 -1.829,-8.977 -7.5,-10 -2.714,0.44 -4.88,1.774 -6.5,4 -15.271,29.414 -33.105,57.081 -53.5,83 -25.19441,31.18979 -32.32882,38.7519 -66.95787,66.58612 -13.701,-16.698 -29.367,-31.365 -47,-44 7.594,-19.09 18.927,-35.59 34,-49.5 28.25,-22.246 55.917,-45.246 83,-69 20.072,-18.7261 37.906,-39.2261 53.5,-61.5 10.063,-16.3586 23.5,-53 23.5,-53 z";
const DASHBOARD_COMMUNITIES_PATH_B: &str = "m 343.5,511.5 c -0.131,-0.003 -6.05445,-1.45517 -7,-6.5 C 341.493,447.648 320.74463,394.69938 282.62548,352.56801 257.38782,325.52523 224.85509,308.94062 194.5,286 159.954,259.123 115.91525,238.95695 87.128253,205.83395 c -8.9478,-4.274 -13.1145,-1.44 -12.5,8.5 1.6667,2.333 3.3333,4.667 5,7 C 111.66125,256.37295 158.867,278.373 196.5,307 c 28.6749,21.53576 43.3548,27.8791 70.21437,54.93494 C 307.44723,410.21666 322.915,454.58 322.5,491.5 305.571,477.862 286.904,467.029 266.5,459 232.891,448.514 199.224,438.181 165.5,428 132.779,416.312 102.779,399.979 75.5,379 59.1627,363.179 46.6627,344.679 38,323.5 23.0021,285.508 13.3355,246.175 9,205.5 4.93041,170.273 3.59708,134.939 5,99.5 c 0.54659,-14.4663 2.21326,-28.7997 5,-43 6.712144,-32.483659 -7.5907512,-10.117391 49,58 30.49,30.814 64.657,56.647 102.5,77.5 33.657,17.829 67.657,35.162 102,52 42.174,28.24 68.674,67.407 79.5,117.5 11.123,49.974 11.29,99.974 0.5,150 z";
const DASHBOARD_MUSIC_PATH: &str = "M 429.5,-0.5 C 433.5,-0.5 437.5,-0.5 441.5,-0.5C 445.479,1.31481 448.312,4.31481 450,8.5C 450.667,125.167 450.667,241.833 450,358.5C 445.141,385.385 430.307,404.552 405.5,416C 370.58,428.312 340.746,420.812 316,393.5C 299.166,369.676 295.833,344.01 306,316.5C 325.33,279.588 355.497,265.421 396.5,274C 404.672,276.669 412.172,280.502 419,285.5C 419.833,232.83 419.667,180.164 418.5,127.5C 349.539,153.765 280.539,179.932 211.5,206C 210.988,288.466 210.154,370.966 209,453.5C 199.92,485.083 179.42,504.417 147.5,511.5C 139.5,511.5 131.5,511.5 123.5,511.5C 92.018,504.523 71.518,485.523 62,454.5C 55.3383,414.657 69.8383,385.49 105.5,367C 131.726,357.28 156.392,360.113 179.5,375.5C 180.005,282.421 180.838,189.421 182,96.5C 183.765,93.527 186.265,91.3604 189.5,90C 269.715,60.0993 349.715,29.9326 429.5,-0.5 Z";
const DASHBOARD_COMPOSE_PATH: &str = "M3 17.25V21h3.75L17.8 9.94l-3.75-3.75L3 17.25zm18-11.5a1 1 0 0 0 0-1.41l-1.34-1.34a1 1 0 0 0-1.41 0l-1.83 1.83 3.75 3.75L21 5.75z";
const DASHBOARD_SETTINGS_PATH: &str = "M19.14 12.94c.04-.31.06-.63.06-.94 0-.31-.02-.63-.06-.94l2.03-1.58c.18-.14.23-.41.12-.61l-1.92-3.32c-.12-.22-.37-.29-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54c-.04-.24-.24-.41-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.04.31-.06.63-.06.94s.02.63.06.94l-2.03 1.58c-.18.14-.23.41-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.04.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z";

fn dashboard_icon(kind: &'static str, view_box: &'static str, paths: &[&'static str]) -> AnyView {
    let shapes: Vec<AnyView> = paths
        .iter()
        .map(|path| {
            let path = *path;
            view! { <path d=path></path> }.into_any()
        })
        .collect();
    view! {
        <svg
            class="flora-nav-icon"
            viewBox=view_box
            fill="currentColor"
            aria-hidden="true"
            data-flora-icon=kind
        >
            {shapes}
        </svg>
    }
    .into_any()
}

fn nav_badge(kind: &'static str, count: u32) -> Option<AnyView> {
    if count == 0 {
        return None;
    }
    let label = if count > 99 {
        "99+".to_string()
    } else {
        count.to_string()
    };
    let aria = format!("Непрочитанных: {count}");
    Some(
        view! {
            <span class="flora-dash-nav__badge" aria-label=aria data-flora-nav-badge=kind>
                {label}
            </span>
        }
        .into_any(),
    )
}

/// Signed-in dashboard chrome for SSR-only pages that render outside the
/// shared [`PageContent`] body (the `/messages` opener).
#[cfg(feature = "leptos-ssr")]
pub(crate) fn dashboard_header_ssr(
    chrome: &Chrome,
    active: Active,
    account: &AccountChrome,
    route_key: &str,
) -> AnyView {
    dashboard_header(
        chrome,
        active,
        account,
        route_key,
        NavUnread::from_account(account),
    )
}

fn dashboard_header(
    chrome: &Chrome,
    active: Active,
    account: &AccountChrome,
    route_key: &str,
    unread: NavUnread,
) -> AnyView {
    let brand_id = hydration::link_node("brand", FEED_HREF).dom_attr();
    let feed_id = hydration::link_node("nav", FEED_HREF).dom_attr();
    let messages_id = hydration::link_node("nav", MESSAGES_HREF).dom_attr();
    let people_id = hydration::link_node("nav", PEOPLE_HREF).dom_attr();
    let communities_id = hydration::link_node("nav", COMMUNITIES_HREF).dom_attr();
    let music_id = hydration::link_node("nav", MUSIC_HREF).dom_attr();
    let notifications_id = hydration::link_node("nav", NOTIFICATIONS_HREF).dom_attr();
    let compose_id = hydration::link_node("nav", DASHBOARD_COMPOSE_HREF).dom_attr();
    let settings_id = hydration::link_node("nav", SETTINGS_HREF).dom_attr();
    let profile_id = hydration::link_node("nav", PROFILE_HREF).dom_attr();
    let site = chrome.site_name.clone();
    let nav_aria = chrome.nav_aria.clone();
    let feed_current = (active == Active::Feed && route_key != "compose").then_some("page");
    let messages_current = (route_key == "messages").then_some("page");
    let people_current = (active == Active::People).then_some("page");
    let communities_current = (route_key == "communities"
        || route_key == "communities_own"
        || route_key.starts_with("community:")
        || route_key.starts_with("community_settings:"))
    .then_some("page");
    let music_current = (route_key == "music" || route_key.starts_with("music_")).then_some("page");
    let notifications_current = (active == Active::Notifications).then_some("page");
    let compose_current = (route_key == "compose").then_some("page");
    let profile_current = (active == Active::ProfileOwn).then_some("page");
    let feed_icon = dashboard_icon("feed", "0 0 24 24", &["M12 2L2 10v12h7v-6h6v6h7V10L12 2z"]);
    let messages_icon = dashboard_icon("messages", "0 0 24 24", &[DASHBOARD_MESSAGES_PATH]);
    let people_icon = dashboard_icon(
        "people",
        "0 0 24 24",
        &[
            "M12 2C8.13 2 5 5.13 5 9c0 5.25 7 13 7 13s7-7.75 7-13c0-3.87-3.13-7-7-7zm0 9.5a2.5 2.5 0 1 1 0-5 2.5 2.5 0 0 1 0 5z",
        ],
    );
    let communities_icon = dashboard_icon(
        "communities",
        "0 0 512 512",
        &[DASHBOARD_COMMUNITIES_PATH_A, DASHBOARD_COMMUNITIES_PATH_B],
    );
    let music_icon = view! {
        <svg
            class="flora-nav-icon"
            viewBox="0 0 512 512"
            fill="currentColor"
            aria-hidden="true"
            data-flora-icon="music"
        >
            <path
                fill-rule="evenodd"
                clip-rule="evenodd"
                d=DASHBOARD_MUSIC_PATH
            ></path>
        </svg>
    }
    .into_any();
    let notifications_icon = dashboard_icon(
        "notifications",
        "0 0 24 24",
        &[
            "M12 22c1.1 0 2-.9 2-2h-4c0 1.1.89 2 2 2zm6-6v-5c0-3.07-1.64-5.64-4.5-6.32V4c0-.83-.67-1.5-1.5-1.5s-1.5.67-1.5 1.5v.68C7.63 5.36 6 7.92 6 11v5l-2 2v1h16v-1l-2-2z",
        ],
    );
    let compose_icon = dashboard_icon("compose", "0 0 24 24", &[DASHBOARD_COMPOSE_PATH]);
    let messages_badge = nav_badge("messages", unread.messages);
    let notifications_badge = nav_badge("notifications", unread.notifications);
    let settings_link = view! {
        <a
            class="flora-dash-settings"
            href=SETTINGS_HREF
            aria-label="Настройки"
            data-flora-id=settings_id
        >
            <svg
                class="flora-dash-settings__icon"
                viewBox="0 0 24 24"
                fill="currentColor"
                aria-hidden="true"
            >
                <path d=DASHBOARD_SETTINGS_PATH></path>
            </svg>
        </a>
    }
    .into_any();
    let display_name = account.display_name.clone();
    let handle = account.handle.clone();
    let initials = account.initials.clone();
    let avatar_image = account.avatar_url.clone().map(|src| {
        view! {
            <img class="flora-dash-user__avatar-image" src=src alt="" loading="lazy"/>
        }
        .into_any()
    });
    let avatar_initials = account.avatar_url.is_none().then(|| {
        view! {
            <span class="flora-dash-user__initials" aria-hidden="true">{initials}</span>
        }
        .into_any()
    });
    let profile_aria = format!("Профиль: {display_name}, {handle}");
    view! {
        <header class="flora-site-header" data-flora-shell="dashboard">
            <a
                class="flora-dash-logo"
                href=FEED_HREF
                aria-label="Flora главная"
                data-flora-id=brand_id
            >
                <span class="flora-logo-mark" aria-hidden="true">
                    <span class="flora-logo-mark__glyph"></span>
                </span>
                <span class="flora-dash-logo__text">{site}</span>
            </a>
            <nav aria-label=nav_aria class="flora-dash-nav">
                <ul class="flora-dash-nav__list">
                    <li>
                        <a
                            class="flora-dash-nav__link flora-type-16"
                            href=FEED_HREF
                            aria-current=feed_current
                            data-flora-id=feed_id
                        >
                            <span class="flora-dash-nav__icon-wrap">{feed_icon}</span>
                            <span class="flora-dash-nav__text">"Главная"</span>
                        </a>
                    </li>
                    <li>
                        <a
                            class="flora-dash-nav__link flora-type-16"
                            href=MESSAGES_HREF
                            aria-current=messages_current
                            data-flora-id=messages_id
                        >
                            <span class="flora-dash-nav__icon-wrap" data-flora-nav-icon="messages">
                                {messages_icon}
                                {messages_badge}
                            </span>
                            <span class="flora-dash-nav__text">"Сообщения"</span>
                        </a>
                    </li>
                    <li>
                        <a
                            class="flora-dash-nav__link flora-type-16"
                            href=PEOPLE_HREF
                            aria-current=people_current
                            data-flora-id=people_id
                        >
                            <span class="flora-dash-nav__icon-wrap">{people_icon}</span>
                            <span class="flora-dash-nav__text">"Люди"</span>
                        </a>
                    </li>
                    <li>
                        <a
                            class="flora-dash-nav__link flora-type-16"
                            href=COMMUNITIES_HREF
                            aria-current=communities_current
                            data-flora-id=communities_id
                        >
                            <span class="flora-dash-nav__icon-wrap">{communities_icon}</span>
                            <span class="flora-dash-nav__text">"Сообщества"</span>
                        </a>
                    </li>
                    <li>
                        <a
                            class="flora-dash-nav__link flora-type-16"
                            href=MUSIC_HREF
                            aria-current=music_current
                            data-flora-id=music_id
                        >
                            <span class="flora-dash-nav__icon-wrap">{music_icon}</span>
                            <span class="flora-dash-nav__text">"Музыка"</span>
                        </a>
                    </li>
                    <li>
                        <a
                            class="flora-dash-nav__link flora-type-16"
                            href=NOTIFICATIONS_HREF
                            aria-current=notifications_current
                            data-flora-id=notifications_id
                        >
                            <span class="flora-dash-nav__icon-wrap" data-flora-nav-icon="notifications">
                                {notifications_icon}
                                {notifications_badge}
                            </span>
                            <span class="flora-dash-nav__text">"Уведомления"</span>
                        </a>
                    </li>
                </ul>
            </nav>
            <a
                class="flora-dash-compose flora-type-16"
                href=DASHBOARD_COMPOSE_HREF
                aria-label="Создать пост"
                aria-current=compose_current
                data-flora-id=compose_id
            >
                {compose_icon}
                <span class="flora-dash-nav__text">"Создать пост"</span>
            </a>
            <div class="flora-dash-bottom">
                {settings_link}
                <div class="flora-dash-user">
                    <a class="flora-dash-user__avatar" href=PROFILE_HREF aria-label=profile_aria.clone()>
                        {avatar_initials}
                        {avatar_image}
                    </a>
                    <div class="flora-dash-user__meta">
                        <a
                            class="flora-dash-user__stack"
                            href=PROFILE_HREF
                            aria-label=profile_aria
                            aria-current=profile_current
                            data-flora-id=profile_id
                        >
                            <span class="flora-dash-user__name flora-type-15">{display_name}</span>
                            <span class="flora-dash-user__handle flora-type-15">{handle}</span>
                        </a>
                    </div>
                </div>
            </div>
        </header>
    }
    .into_any()
}

/// Web surface laid out by the client trellis.
///
/// The generated box classes only resolve inside the matching scope class on
/// `<main>`, so every laid-out surface selects exactly one scope and every
/// other surface keeps the plain page class.
#[derive(Clone, Copy)]
enum TrellisSurface {
    /// No authored layout: the plain shared page.
    Plain,
    /// `/feed` pilot (wave 152).
    Feed,
    /// `/rules` (wave 153).
    Rules,
    /// `/profile/{username}` (wave 153b).
    ProfileUsername,
    /// `/profile` own profile (wave 156).
    ProfileOwn,
    /// `/people` (wave 154a).
    People,
    /// `/login` (wave 155).
    Login,
    /// `/feed/compose` (wave 157).
    FeedCompose,
    /// `/compose` alias of the composer (wave 164).
    Compose,
    /// `/settings` (wave 158).
    Settings,
    /// `/notifications` (wave 159).
    Notifications,
    /// `/download` (wave 163).
    Download,
    /// `/communities` recommended list (wave 167).
    Communities,
    /// `/communities/{slug}` community page (wave 169).
    Community,
    /// `/communities/{slug}/settings` owner-only settings page (wave 177).
    CommunitySettings,
    /// `/communities/own` (wave 164).
    CommunitiesOwn,
    /// `/music/genre/{genreId}` genre page (wave 171).
    MusicGenre,
    /// `/music/genre/{genreId}/{subgenreId}` subgenre-scoped genre page
    /// (wave 172).
    MusicSubgenre,
    /// `/music/artist/{artistUuid}` artist page (wave 175).
    MusicArtist,
    /// `/music/playlist/{playlistId}` playlist page (wave 176).
    MusicPlaylist,
    /// `/music` hub (wave 173).
    Music,
    /// `/messages` read-only list shell (wave 178).
    Messages,
}

impl TrellisSurface {
    fn of(body: &Body) -> Self {
        match body {
            Body::Feed(_) => Self::Feed,
            Body::Rules(_) => Self::Rules,
            Body::Profile(_) => Self::ProfileUsername,
            Body::ProfileOwn(_) => Self::ProfileOwn,
            Body::People(_) => Self::People,
            Body::Login(_) => Self::Login,
            // The variant exists in both builds; only the payload type is
            // SSR-only, so one arm selects the scope for server and hydrate.
            // Both composer URLs share `Body::Compose`; the render-only surface
            // selects the authored layout (`feed_compose` or `compose`).
            Body::Compose(compose) => match compose.surface {
                ComposeSurface::FeedCompose => Self::FeedCompose,
                ComposeSurface::Compose => Self::Compose,
            },
            Body::Settings(_) => Self::Settings,
            Body::Notifications(_) => Self::Notifications,
            Body::Download(_) => Self::Download,
            Body::Communities(_) => Self::Communities,
            Body::Community(_) => Self::Community,
            Body::CommunitySettings(_) => Self::CommunitySettings,
            Body::CommunitiesOwn(_) => Self::CommunitiesOwn,
            Body::MusicGenre(genre) => match genre.surface {
                MusicGenreSurface::Genre => Self::MusicGenre,
                MusicGenreSurface::Subgenre => Self::MusicSubgenre,
            },
            Body::MusicArtist(_) => Self::MusicArtist,
            Body::MusicPlaylist(_) => Self::MusicPlaylist,
            Body::Music(_) => Self::Music,
            Body::Messages(_) => Self::Messages,
            _ => Self::Plain,
        }
    }

    const fn class(self) -> &'static str {
        match self {
            Self::Plain => "flora-page",
            Self::Feed => "flora-page flora-trellis-web-feed",
            Self::Rules => "flora-page flora-trellis-web-rules",
            Self::ProfileUsername => "flora-page flora-trellis-web-profile_username",
            Self::ProfileOwn => "flora-page flora-trellis-web-profile",
            Self::People => "flora-page flora-trellis-web-people",
            Self::Login => "flora-page flora-trellis-web-login",
            Self::FeedCompose => "flora-page flora-trellis-web-feed_compose",
            Self::Compose => "flora-page flora-trellis-web-compose",
            Self::Settings => "flora-page flora-trellis-web-settings",
            Self::Notifications => "flora-page flora-trellis-web-notifications",
            Self::Download => "flora-page flora-trellis-web-download",
            Self::Communities => "flora-page flora-trellis-web-communities",
            Self::Community => "flora-page flora-trellis-web-community",
            Self::CommunitySettings => "flora-page flora-trellis-web-community_settings",
            Self::CommunitiesOwn => "flora-page flora-trellis-web-communities_own",
            Self::MusicGenre => "flora-page flora-trellis-web-music_genre",
            Self::MusicSubgenre => "flora-page flora-trellis-web-music_subgenre",
            Self::MusicArtist => "flora-page flora-trellis-web-music_artist",
            Self::MusicPlaylist => "flora-page flora-trellis-web-music_playlist",
            Self::Music => "flora-page flora-trellis-web-music",
            Self::Messages => "flora-page flora-trellis-web-messages",
        }
    }
}

/// Signed-account wall (`AccountBlockedWall` parity): replaces the whole dashboard
/// chrome while a sanction is active.
fn blocked_wall(account: &AccountChrome) -> AnyView {
    let csrf = account.csrf_token.clone();
    let until = blocked_until_message(&account.account_blocked_until)
        .map(|message| view! { <p class="flora-blocked-wall__until">{message}</p> }.into_any());
    view! {
        <section class="flora-blocked-wall" aria-labelledby="flora-blocked-wall-heading">
            <div class="flora-blocked-wall__inner">
                <h1 class="flora-blocked-wall__heading" id="flora-blocked-wall-heading">
                    "Аккаунт заблокирован"
                </h1>
                <p class="flora-blocked-wall__intro">
                    "Доступ к Flora Social для этого аккаунта ограничен. Вы не можете пользоваться лентой, сообщениями и другими функциями, пока действует блокировка."
                </p>
                {until}
                <div class="flora-blocked-wall__actions">
                    <form action=LOGOUT_ACTION method="post" class="flora-blocked-wall__form">
                        <input type="hidden" name="__flora_csrf" value=csrf/>
                        <button type="submit" class="flora-blocked-wall__logout">"Выйти"</button>
                    </form>
                </div>
            </div>
        </section>
    }
    .into_any()
}

fn blocked_until_message(until: &str) -> Option<String> {
    let trimmed = until.trim();
    if trimmed.is_empty() {
        return Some("Блокировка бессрочная.".to_string());
    }
    const MONTHS: [&str; 12] = [
        "января",
        "февраля",
        "марта",
        "апреля",
        "мая",
        "июня",
        "июля",
        "августа",
        "сентября",
        "октября",
        "ноября",
        "декабря",
    ];
    let date = trimmed.get(..10).unwrap_or(trimmed);
    let mut parts = date.split('-');
    if let (Some(year), Some(month), Some(day)) = (parts.next(), parts.next(), parts.next())
        && let (Ok(year), Ok(month), Ok(day)) = (
            year.parse::<u32>(),
            month.parse::<usize>(),
            day.parse::<u32>(),
        )
        && (1..=12).contains(&month)
    {
        return Some(format!(
            "Блокировка действует до {day} {} {year} г.",
            MONTHS[month - 1]
        ));
    }
    Some(format!("Блокировка действует до {trimmed}."))
}

fn main_element(
    route_key: &str,
    theme: &str,
    hydration: &HydrationAttributes,
    children: Vec<AnyView>,
    trellis: TrellisSurface,
    dashboard: bool,
) -> AnyView {
    let id = hydration::main_node(route_key).dom_attr();
    let class = trellis.class();
    let shell = dashboard.then_some("dashboard");
    // An SSR-only route carries no payload/signature: the router then treats a
    // click as a native navigation instead of adopting a root it cannot hydrate.
    let hydratable = hydration.hydratable();
    let payload = hydratable.then(|| hydration.payload.clone());
    let signature = hydratable.then(|| hydration.signature.clone());
    view! {
        <main
            class=class
            id=MAIN_ELEMENT_ID
            tabindex="-1"
            data-flora-theme=theme
            data-flora-payload=payload
            data-flora-view=signature
            data-flora-id=id
            data-flora-shell=shell
        >
            {children}
        </main>
    }
    .into_any()
}

fn heading(content: String) -> AnyView {
    view! {
        <Text content=content heading=Some(Heading::H1) class="flora-page__title"/>
    }
    .into_any()
}

/// Shared secondary paragraph used by the SSR-only enrolment block.
#[cfg(feature = "leptos-ssr")]
fn intro(content: String) -> AnyView {
    view! {
        <Text content=content tone=TextTone::Secondary class="flora-page__intro"/>
    }
    .into_any()
}

/// Feed pilot H1: the shared title plus its generated trellis box class.
fn feed_heading(content: String) -> AnyView {
    view! {
        <Text
            content=content
            heading=Some(Heading::H1)
            class="flora-page__title flora-trellis-web-feed-title"
        />
    }
    .into_any()
}

/// Feed pilot intro: the shared intro plus its generated trellis box class.
fn feed_intro(content: String) -> AnyView {
    view! {
        <Text
            content=content
            tone=TextTone::Secondary
            class="flora-page__intro flora-trellis-web-feed-intro"
        />
    }
    .into_any()
}

fn feed_children(
    route_key: &str,
    feed: FeedContent,
    csrf_token: &str,
    viewer_username: &str,
) -> Vec<AnyView> {
    let FeedContent {
        heading: heading_text,
        intro: intro_text,
        posts_label,
        empty,
        posts,
        pagination,
        compose,
        active_kind,
        search_query,
        recommendations_href,
        subscriptions_href,
        refresh_href,
    } = feed;
    let mut children = vec![feed_heading(heading_text), feed_intro(intro_text)];
    match compose {
        Some(compose) => {
            let compose_id = hydration::link_node("feed-compose", &compose.href).dom_attr();
            children.push(
                view! {
                    <p class="flora-profile__links flora-trellis-web-feed-compose">
                        <a href=compose.href data-flora-id=compose_id>{compose.label}</a>
                    </p>
                }
                .into_any(),
            );
        }
        // The declared trellis compose box keeps its grid row in the signed-out
        // state, so the /feed geometry is identical for both session states.
        None => children.push(
            view! {
                <p
                    class="flora-profile__links flora-trellis-web-feed-compose"
                    aria-hidden="true"
                ></p>
            }
            .into_any(),
        ),
    }
    children.push(feed_top_block(
        active_kind,
        search_query,
        recommendations_href,
        subscriptions_href,
        refresh_href,
    ));
    let mut list_body: Vec<AnyView> = Vec::new();
    if let Some(empty) = empty {
        list_body.push(
            view! {
                <div class="flora-feed-empty">
                    <EmptyState title=empty/>
                </div>
            }
            .into_any(),
        );
    }
    if !posts.is_empty() {
        let items: Vec<AnyView> = posts
            .into_iter()
            .map(|post| post_card(post, csrf_token, viewer_username))
            .collect();
        let list_id = hydration::list_node(route_key, "feed");
        list_body.push(
            view! {
                <List
                    class="flora-feed__list flora-trellis-web-feed-list"
                    aria_label=Some(posts_label)
                    node_id=Some(list_id)
                >
                    {items}
                </List>
            }
            .into_any(),
        );
    }
    if let Some(pagination) = pagination {
        list_body.push(pagination_view(pagination));
    }
    children.push(
        view! {
            <div class="flora-feed-list">
                <div class="flora-feed-list-section">
                    <section class="flora-feed">
                        <div class="flora-feed-list-content">
                            <div class="flora-feed-list-body">{list_body}</div>
                        </div>
                    </section>
                </div>
            </div>
        }
        .into_any(),
    );
    children
}

/// Next feed top block: search form, feed tab links and the refresh action.
fn feed_top_block(
    active_kind: FeedKindSource,
    search_query: String,
    recommendations_href: String,
    subscriptions_href: String,
    refresh_href: String,
) -> AnyView {
    let recommendations_active = active_kind == FeedKindSource::Recommendations;
    let subscriptions_active = active_kind == FeedKindSource::Subscriptions;
    let recommendations_class = if recommendations_active {
        "flora-feed-tab flora-feed-tab--active"
    } else {
        "flora-feed-tab"
    };
    let subscriptions_class = if subscriptions_active {
        "flora-feed-tab flora-feed-tab--active"
    } else {
        "flora-feed-tab"
    };
    let recommendations_current = recommendations_active.then_some("page");
    let subscriptions_current = subscriptions_active.then_some("page");
    view! {
        <div class="flora-feed-top">
            <div class="flora-feed-top-inner">
                <div class="flora-feed-search-header">
                    <div class="flora-feed-search-wrap">
                        <form
                            class="flora-feed-search-box"
                            action="/feed"
                            method="get"
                            role="search"
                        >
                            <svg
                                class="flora-feed-search-icon"
                                viewBox="0 0 24 24"
                                fill="currentColor"
                                aria-hidden="true"
                            >
                                <path d="M15.5 14h-.79l-.28-.27C15.41 12.59 16 11.11 16 9.5 16 5.91 13.09 3 9.5 3S3 5.91 3 9.5 5.91 16 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z"/>
                            </svg>
                            <input
                                type="text"
                                class="flora-feed-search-input"
                                name="q"
                                value=search_query
                                placeholder="Поиск в ленте"
                                aria-label="Поиск в ленте"
                                data-flora-mono-text=""
                            />
                        </form>
                    </div>
                </div>
                <div class="flora-feed-filters">
                    <div class="flora-feed-tabs-wrap">
                        <div class="flora-feed-tabs">
                            <a
                                class=recommendations_class
                                href=recommendations_href
                                aria-current=recommendations_current
                            >
                                <span class="flora-feed-tab-label" data-flora-mono-text="">"Рекомендации"</span>
                            </a>
                            <a
                                class=subscriptions_class
                                href=subscriptions_href
                                aria-current=subscriptions_current
                            >
                                <span class="flora-feed-tab-label" data-flora-mono-text="">"Подписки"</span>
                            </a>
                        </div>
                    </div>
                    <a
                        class="flora-feed-refresh"
                        href=refresh_href
                        aria-label="Обновить ленту"
                    >
                        <span class="flora-feed-refresh-label flora-type-15" data-flora-mono-text="">
                            "Обновить"
                        </span>
                        <span class="flora-feed-refresh-spin" aria-hidden="true">
                            <svg
                                class="flora-feed-refresh-icon"
                                viewBox="0 0 24 24"
                                fill="none"
                                stroke="currentColor"
                                stroke-width="2"
                                aria-hidden="true"
                            >
                                <path d="M21 12a9 9 0 1 1-2.64-6.36"/>
                                <path d="M21 3v6h-6"/>
                            </svg>
                        </span>
                    </a>
                </div>
            </div>
        </div>
    }
    .into_any()
}

/// The shell renders a plain `<img>`, so request the browser-decodable PNG
/// avatar variant instead of the FRC wire format the Next client decodes itself.
fn feed_avatar_image_url(avatar_uuid: Option<&str>) -> Option<String> {
    crate::content::avatar_image_url(avatar_uuid).map(|url| url.replacen("fmt=fri", "fmt=png", 1))
}

fn post_card(post: PostCard, csrf_token: &str, viewer_username: &str) -> AnyView {
    let is_own_post = !viewer_username.is_empty()
        && post
            .author
            .trim()
            .trim_start_matches('@')
            .eq_ignore_ascii_case(viewer_username);
    let key = if post.post_uuid.is_empty() {
        format!("{}|{}", post.author, post.title)
    } else {
        post.post_uuid.clone()
    };
    let item_id = hydration::item_node("feed-post", &key).dom_attr();
    let author_href = post.author_href.clone();
    let author_id = hydration::link_node_scoped("post-author", &author_href, &key).dom_attr();
    let avatar_id = hydration::link_node_scoped("post-avatar", &author_href, &key).dom_attr();
    let media = post_media(&post);
    let PostCard {
        post_uuid,
        title,
        author: _,
        author_user_uuid,
        community_id,
        by: _,
        excerpt,
        author_href: _,
        display_name,
        handle,
        avatar_initials,
        avatar_uuid,
        created_at,
        time_label,
        image_uuids: _,
        video: _,
        likes,
        comments,
        reposts,
        views,
        liked,
        reposted,
        has_commented: _,
        account_blocked,
        followed_reposts,
    } = post;
    let avatar_class = if account_blocked {
        "flora-parity-feed-avatar flora-parity-feed-avatar--blocked"
    } else {
        "flora-parity-feed-avatar"
    };
    let avatar_image = if account_blocked {
        None
    } else {
        feed_avatar_image_url(avatar_uuid.as_deref())
    };
    let avatar_art = match avatar_image {
        Some(src) => view! {
            <img class="flora-parity-feed-avatar-image" src=src alt="" loading="lazy"/>
        }
        .into_any(),
        None => view! {
            <span class="flora-parity-feed-avatar-initials">{avatar_initials}</span>
        }
        .into_any(),
    };
    let show_handle = !handle.is_empty();
    let has_title = !title.is_empty();
    let has_excerpt = !excerpt.trim().is_empty();
    let show_time = !time_label.is_empty();
    let likes_text = likes.to_string();
    let comments_text = comments.to_string();
    let reposts_text = reposts.to_string();
    let views_text = views.to_string();
    let like_class = if liked {
        "flora-parity-feed-action flora-parity-feed-action--liked"
    } else {
        "flora-parity-feed-action"
    };
    let repost_class = if reposted {
        "flora-parity-feed-action flora-parity-feed-action--reposted"
    } else {
        "flora-parity-feed-action"
    };
    let like_fill = if liked { "currentColor" } else { "none" };
    let like_pressed = if liked { "true" } else { "false" };
    let repost_pressed = if reposted { "true" } else { "false" };
    let like_label = if liked {
        "Убрать лайк"
    } else {
        "Лайкнуть пост"
    };
    let repost_label = if reposted {
        "Убрать репост"
    } else {
        "Сделать репост"
    };
    let reaction_enabled = !csrf_token.is_empty() && !post_uuid.is_empty();
    let reaction_uuid = reaction_enabled.then(|| post_uuid.clone());
    let reaction_csrf = reaction_enabled.then(|| csrf_token.to_string());
    let liked_attr = reaction_enabled.then_some(if liked { "true" } else { "false" });
    let reposted_attr = reaction_enabled.then_some(if reposted { "true" } else { "false" });
    let label_like = reaction_enabled.then_some("Лайкнуть пост");
    let label_unlike = reaction_enabled.then_some("Убрать лайк");
    let label_repost = reaction_enabled.then_some("Сделать репост");
    let label_unrepost = reaction_enabled.then_some("Убрать репост");
    let not_interested_uuid = (!is_own_post && reaction_enabled).then(|| post_uuid.clone());
    let delete_uuid = (is_own_post && reaction_enabled).then(|| post_uuid.clone());
    let community_id = community_id.filter(|id| !id.trim().is_empty());
    let has_community = community_id.is_some();
    let community_attr = (!is_own_post && !csrf_token.is_empty())
        .then(|| community_id.clone())
        .flatten();
    let author_attr =
        (!is_own_post && !csrf_token.is_empty() && !has_community && !author_user_uuid.is_empty())
            .then(|| author_user_uuid.clone());
    let menu_csrf = (!csrf_token.is_empty()).then(|| csrf_token.to_string());
    let comments_attr = reaction_enabled.then(|| post_uuid.clone());
    let comments_csrf = reaction_enabled.then(|| csrf_token.to_string());
    let comments_viewer = (!viewer_username.is_empty()).then(|| viewer_username.to_string());
    let hide_source_label = if has_community {
        "Скрыть сообщество"
    } else {
        "Скрыть автора"
    };
    let menu_items: Vec<AnyView> = if is_own_post {
        vec![
            view! {
                <button
                    type="button"
                    role="menuitem"
                    class="flora-parity-feed-menu-item flora-parity-feed-menu-item--danger"
                    data-flora-post-delete=delete_uuid
                    data-flora-csrf=menu_csrf
                >"Удалить пост"</button>
            }
            .into_any(),
        ]
    } else {
        vec![
            view! {
                <button
                    type="button"
                    role="menuitem"
                    class="flora-parity-feed-menu-item"
                    data-flora-post-not-interested=not_interested_uuid
                    data-flora-csrf=menu_csrf.clone()
                >"Не интересно"</button>
            }
            .into_any(),
            view! {
                <button
                    type="button"
                    role="menuitem"
                    class="flora-parity-feed-menu-item"
                    data-flora-hide-author=author_attr
                    data-flora-dismiss-community=community_attr
                    data-flora-csrf=menu_csrf
                >{hide_source_label}</button>
            }
            .into_any(),
        ]
    };
    let repost_stack = followed_repost_stack(&followed_reposts);
    view! {
        <li class="flora-trellis-web-feed-post" data-flora-id=item_id>
            <a
                class=avatar_class
                href=author_href.clone()
                data-flora-id=avatar_id
            >
                {avatar_art}
            </a>
            <div class="flora-parity-feed-head">
                <div class="flora-parity-feed-meta">
                    <a class="flora-parity-feed-meta-link" href=author_href data-flora-id=author_id>
                        <span class="flora-parity-feed-author flora-type-15" data-flora-mono-text="">
                            {display_name}
                        </span>
                        {show_handle.then(|| {
                            view! {
                                <span class="flora-parity-feed-handle flora-type-15" data-flora-mono-text="">
                                    {handle}
                                </span>
                            }
                            .into_any()
                        })}
                    </a>
                </div>
                <div class="flora-parity-feed-more-wrap">
                    <button
                        type="button"
                        class="flora-parity-feed-more"
                        title="Ещё"
                        aria-label="Меню поста"
                        aria-haspopup="menu"
                        aria-expanded="false"
                        data-flora-post-menu="true"
                    >
                        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                            <circle cx="12" cy="6" r="1.5"/>
                            <circle cx="12" cy="12" r="1.5"/>
                            <circle cx="12" cy="18" r="1.5"/>
                        </svg>
                    </button>
                    <div class="flora-parity-feed-menu" role="menu" hidden=true>
                        {menu_items}
                    </div>
                </div>
            </div>
            <div class="flora-parity-feed-body">
                {has_title.then(|| view! { <h2 class="flora-post__title">{title}</h2> }.into_any())}
                {has_excerpt.then(|| {
                    view! { <p class="flora-parity-feed-content flora-type-15">{excerpt}</p> }.into_any()
                })}
                {media}
                <div class="flora-parity-feed-bar">
                    <div class="flora-parity-feed-actions">
                        <button
                            type="button"
                            class=like_class
                            aria-pressed=like_pressed
                            aria-label=like_label
                            data-flora-post-like=reaction_uuid.clone()
                            data-flora-liked=liked_attr
                            data-flora-csrf=reaction_csrf.clone()
                            data-flora-label-like=label_like
                            data-flora-label-unlike=label_unlike
                        >
                            <svg
                                viewBox="0 0 24 24"
                                fill=like_fill
                                stroke="currentColor"
                                stroke-width="2"
                                aria-hidden="true"
                            >
                                <path d="M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 0 0 0-7.78z"/>
                            </svg>
                            <span data-flora-mono-text="">{likes_text}</span>
                        </button>
                        <button
                            type="button"
                            class="flora-parity-feed-action"
                            aria-expanded="false"
                            aria-label="Показать комментарии к посту"
                            data-flora-post-comments=comments_attr.clone()
                            data-flora-csrf=comments_csrf
                            data-flora-viewer=comments_viewer
                        >
                            <svg
                                viewBox="0 0 24 24"
                                fill="none"
                                stroke="currentColor"
                                stroke-width="2"
                                aria-hidden="true"
                            >
                                <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>
                            </svg>
                            <span data-flora-mono-text="">{comments_text}</span>
                        </button>
                        <button
                            type="button"
                            class=repost_class
                            aria-pressed=repost_pressed
                            aria-label=repost_label
                            data-flora-post-repost=reaction_uuid
                            data-flora-reposted=reposted_attr
                            data-flora-csrf=reaction_csrf
                            data-flora-label-repost=label_repost
                            data-flora-label-unrepost=label_unrepost
                        >
                            <svg
                                viewBox="0 0 24 24"
                                fill="none"
                                stroke="currentColor"
                                stroke-width="2"
                                aria-hidden="true"
                            >
                                <path d="M17 1l4 4-4 4"/>
                                <path d="M3 11V9a4 4 0 0 1 4-4h14"/>
                                <path d="M7 23l-4-4 4-4"/>
                                <path d="M21 13v2a4 4 0 0 1-4 4H3"/>
                            </svg>
                            <span data-flora-mono-text="">{reposts_text}</span>
                        </button>
                        {repost_stack}
                    </div>
                    <div class="flora-parity-feed-meta-right">
                        {show_time.then(|| {
                            view! {
                                <time
                                    class="flora-parity-feed-time"
                                    datetime=created_at
                                    data-flora-mono-text=""
                                >
                                    {time_label}
                                </time>
                            }
                            .into_any()
                        })}
                        <span class="flora-parity-feed-views">
                            <svg
                                viewBox="0 0 24 24"
                                fill="none"
                                stroke="currentColor"
                                stroke-width="2"
                                aria-hidden="true"
                            >
                                <path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z"/>
                                <circle cx="12" cy="12" r="3"/>
                            </svg>
                            <span data-flora-mono-text="">{views_text}</span>
                        </span>
                    </div>
                </div>
            </div>
            <div
                class="flora-parity-feed-comments-region"
                data-flora-comments-region=comments_attr
            ></div>
        </li>
    }
    .into_any()
}

/// Media block of one feed card: the image collage and the attached video.
fn post_media(post: &PostCard) -> Option<AnyView> {
    let visible_images: Vec<&String> = post.image_uuids.iter().take(10).collect();
    let images = if visible_images.is_empty() {
        None
    } else {
        let count = visible_images.len().to_string();
        let cells: Vec<AnyView> = visible_images
            .into_iter()
            .map(|uuid| {
                let src = format!("/api/auth/posts/images/{}?fmt=png", uuid.trim());
                view! {
                    <div class="flora-parity-feed-media-cell">
                        <img
                            class="flora-parity-feed-image"
                            src=src
                            alt=""
                            loading="lazy"
                        />
                    </div>
                }
                .into_any()
            })
            .collect();
        Some(
            view! {
                <div class="flora-parity-feed-media" data-count=count>
                    {cells}
                </div>
            }
            .into_any(),
        )
    };
    let video = post
        .video
        .as_ref()
        .map(|video| post_video_view(video, &post.post_uuid));
    if images.is_none() && video.is_none() {
        return None;
    }
    Some(
        view! {
            <div class="flora-parity-feed-media-slot">
                {images}
                {video}
            </div>
        }
        .into_any(),
    )
}

/// Attached video: a player for a ready video, a status plate otherwise.
fn post_video_view(video: &PostVideo, post_uuid: &str) -> AnyView {
    let src = format!("/api/auth/posts/videos/{}", video.video_uuid.trim());
    match video.state {
        PostVideoState::Ready => {
            let poster = format!("{src}/poster?fmt=png");
            view! {
                <div class="flora-parity-feed-video-wrap">
                    <video
                        class="flora-parity-feed-video"
                        src=src
                        poster=poster
                        controls=true
                        preload="metadata"
                    ></video>
                </div>
            }
            .into_any()
        }
        PostVideoState::Processing => {
            let poll_post = (!post_uuid.trim().is_empty()).then(|| post_uuid.to_string());
            let video_uuid = video.video_uuid.clone();
            view! {
                <div class="flora-parity-feed-video-wrap">
                    <div
                        class="flora-parity-feed-video-placeholder"
                        data-flora-video-poll=poll_post
                        data-flora-video-uuid=video_uuid
                    >
                        <span class="flora-parity-feed-video-spinner" aria-hidden="true"></span>
                        <span class="flora-parity-feed-video-label">"Видео обрабатывается…"</span>
                    </div>
                </div>
            }
            .into_any()
        }
        PostVideoState::Failed => view! {
            <div class="flora-parity-feed-video-wrap">
                <div class="flora-parity-feed-video-placeholder">
                    <span class="flora-parity-feed-video-label">"Не удалось обработать видео."</span>
                </div>
            </div>
        }
        .into_any(),
    }
}

/// Minimal stack of followed reposters, shown next to the repost action.
fn followed_repost_stack(reposters: &[PostReposter]) -> Option<AnyView> {
    if reposters.is_empty() {
        return None;
    }
    let visible_count = reposters.len().min(3);
    let extra = reposters.len().saturating_sub(visible_count);
    let avatars: Vec<AnyView> = reposters
        .iter()
        .take(visible_count)
        .map(|reposter| {
            let href = format!(
                "/profile/{}",
                reposter.username.trim().trim_start_matches('@')
            );
            let initials = reposter_initials(reposter);
            let class = if reposter.account_blocked {
                "flora-parity-feed-reposter flora-parity-feed-reposter--blocked"
            } else {
                "flora-parity-feed-reposter"
            };
            let image = if reposter.account_blocked {
                None
            } else {
                feed_avatar_image_url(reposter.avatar_uuid.as_deref())
            };
            let art = match image {
                Some(src) => view! {
                    <img class="flora-parity-feed-reposter-image" src=src alt="" loading="lazy"/>
                }
                .into_any(),
                None => view! {
                    <span class="flora-parity-feed-reposter-initials">{initials}</span>
                }
                .into_any(),
            };
            view! {
                <a class=class href=href>
                    {art}
                </a>
            }
            .into_any()
        })
        .collect();
    let extra_view = (extra > 0).then(|| {
        let label = format!("и ещё {extra}");
        let aria_label = format!("И ещё {extra} {}", reposter_extra_label(extra));
        let title: String = reposters
            .iter()
            .skip(visible_count)
            .map(|reposter| reposter.display_name.trim())
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        view! {
            <button
                type="button"
                class="flora-parity-feed-reposter-more"
                title=title
                aria-label=aria_label
            >
                <span class="flora-parity-feed-reposter-more-label flora-type-15">{label}</span>
                <svg
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="2"
                    aria-hidden="true"
                >
                    <path d="M6 9l6 6 6-6" stroke-linecap="round" stroke-linejoin="round"/>
                </svg>
            </button>
        }
        .into_any()
    });
    Some(
        view! {
            <div class="flora-parity-feed-reposters" aria-label="Репосты от ваших подписок">
                <div class="flora-parity-feed-reposter-stack">{avatars}</div>
                {extra_view}
            </div>
        }
        .into_any(),
    )
}

/// Russian plural for the hidden reposter count (source `extraLabel`).
fn reposter_extra_label(count: usize) -> &'static str {
    let mod10 = count % 10;
    let mod100 = count % 100;
    if mod10 == 1 && mod100 != 11 {
        "репост"
    } else if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
        "репоста"
    } else {
        "репостов"
    }
}

fn reposter_initials(reposter: &PostReposter) -> String {
    let source = if !reposter.display_name.trim().is_empty() {
        reposter.display_name.trim()
    } else if !reposter.username.trim().is_empty() {
        reposter.username.trim().trim_start_matches('@')
    } else {
        "?"
    };
    let initials: String = source
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    if initials.is_empty() {
        "?".to_string()
    } else {
        initials
    }
}

fn profile_children(route_key: &str, profile: ProfileContent, csrf_token: &str) -> Vec<AnyView> {
    let ProfileContent {
        name,
        handle,
        bio,
        avatar_url,
        is_online,
        followers_label,
        following_label,
        is_following,
        can_message: _,
        follow_label,
        unfollow_label,
        message_label,
        message_href,
        posts_label,
        empty,
        posts,
        back_label,
    } = profile;
    let username = handle.trim_start_matches('@').to_string();
    let initials = profile_initials(&name, &username);
    let online_class = if is_online {
        "flora-profile__online-badge flora-profile__online-badge--visible"
    } else {
        "flora-profile__online-badge"
    };
    let stats = profile_stats_view(followers_label, following_label);
    let actions = profile_actions_view(
        is_following,
        follow_label,
        unfollow_label,
        message_label,
        message_href,
        &username,
        csrf_token,
    );
    let author = ProfilePostAuthor {
        display_name: name.clone(),
        handle: handle.clone(),
        initials: initials.clone(),
        href: format!("/profile/{username}"),
    };
    let status = (!bio.trim().is_empty()).then(|| {
        view! {
            <div class="flora-profile__status">
                <p class="flora-profile__bio flora-trellis-web-profile_username-bio">{bio}</p>
            </div>
        }
        .into_any()
    });
    let header = view! {
        <div class="flora-profile__header">
            <div class="flora-profile__cover" aria-hidden="true"></div>
            <div class="flora-profile__info">
                <div class="flora-profile__info-top">
                    <div class="flora-trellis-web-profile_username-avatar flora-profile__avatar-wrap">
                        <Avatar
                            display_name=name.clone()
                            image_url=avatar_url.clone()
                            initials=Some(initials)
                        />
                        <span class=online_class aria-hidden="true"></span>
                    </div>
                    {status}
                </div>
                <div class="flora-profile__name-row">
                    <Text
                        content=name
                        heading=Some(Heading::H1)
                        class="flora-page__title flora-trellis-web-profile_username-title"
                    />
                    <p class="flora-page__intro flora-trellis-web-profile_username-handle">{handle}</p>
                </div>
                {stats}
                {actions}
            </div>
        </div>
    }
    .into_any();
    let mut children = vec![header];
    children.push(
        view! {
            <Text
                content=posts_label.clone()
                heading=Some(Heading::H2)
                class="flora-trellis-web-profile_username-posts_heading"
            />
        }
        .into_any(),
    );
    // The authored profile layout keeps a list row even when a profile has no
    // posts, so the public surface renders an empty list instead of omitting it.
    children.push(profile_posts_list(
        route_key,
        "profile",
        posts_label,
        posts,
        "flora-trellis-web-profile_username-list",
        "flora-trellis-web-profile_username-profile_post",
        empty,
        author,
        csrf_token,
    ));
    children.push(profile_back_link(back_label));
    children
}

fn profile_own_children(
    route_key: &str,
    profile: ProfileOwnContent,
    csrf_token: &str,
) -> Vec<AnyView> {
    let ProfileOwnContent {
        name,
        handle,
        bio,
        avatar_url,
        is_online,
        followers_label,
        following_label,
        compose_label,
        settings_label,
        posts_label,
        empty,
        posts,
        public_label: _,
        public_href: _,
        people_label: _,
        back_label: _,
        setup,
    } = profile;
    if let Some(setup) = setup {
        return profile_setup_children(setup);
    }
    let username = handle.trim_start_matches('@').to_string();
    let initials = profile_initials(&name, &username);
    let online_class = if is_online {
        "flora-profile__online-badge flora-profile__online-badge--visible"
    } else {
        "flora-profile__online-badge"
    };
    let stats = profile_stats_view(followers_label, following_label);
    let mut action_items: Vec<AnyView> = Vec::new();
    if !compose_label.is_empty() {
        action_items.push(
            view! { <a class="flora-profile__action" href=COMPOSE_HREF>{compose_label}</a> }
                .into_any(),
        );
    }
    if !settings_label.is_empty() {
        action_items.push(
            view! { <a class="flora-profile__action" href=SETTINGS_HREF>{settings_label}</a> }
                .into_any(),
        );
    }
    let actions = (!action_items.is_empty())
        .then(|| view! { <div class="flora-profile__actions">{action_items}</div> }.into_any());
    let author = ProfilePostAuthor {
        display_name: name.clone(),
        handle: handle.clone(),
        initials: initials.clone(),
        href: format!("/profile/{username}"),
    };
    let posts_view = profile_posts_list(
        route_key,
        "profile-own",
        posts_label.clone(),
        posts,
        "flora-trellis-web-profile-list",
        "flora-trellis-web-profile-profile_post",
        empty,
        author,
        csrf_token,
    );
    let header = view! {
        <div class="flora-profile__card" data-profile-status-measure="">
            <div class="flora-profile__cover" aria-hidden="true"></div>
            <div class="flora-profile__info">
                <div class="flora-profile__info-top">
                    <div class="flora-trellis-web-profile-avatar">
                        <div class="flora-profile__avatar">
                            <Avatar
                                display_name=name.clone()
                                image_url=avatar_url.clone()
                                initials=Some(initials)
                            />
                        </div>
                        <span class=online_class aria-hidden="true"></span>
                    </div>
                    <p class="flora-profile__status flora-profile__bio flora-trellis-web-profile-bio">
                        <span class="flora-profile__status-text">{bio}</span>
                    </p>
                </div>
                <div class="flora-profile__name-row">
                    <Text
                        content=name
                        heading=Some(Heading::H1)
                        class="flora-page__title flora-trellis-web-profile-title"
                    />
                    <p class="flora-page__intro flora-trellis-web-profile-handle">{handle}</p>
                </div>
                {stats}
                {actions}
                <div class="flora-profile__details-trigger-wrap">
                    <button
                        type="button"
                        class="flora-profile__details-trigger"
                        aria-label="Описание профиля"
                        title="Описание профиля"
                    >
                        <svg
                            class="flora-profile__details-trigger-icon"
                            viewBox="0 0 24 24"
                            fill="none"
                            stroke="currentColor"
                            stroke-width="2"
                            stroke-linecap="round"
                            stroke-linejoin="round"
                            aria-hidden="true"
                        >
                            <path d="M21 11.5a8.38 8.38 0 0 1-.9 3.8 8.5 8.5 0 0 1-7.6 4.7 8.38 8.38 0 0 1-3.8-.9L3 21l1.9-5.7a8.38 8.38 0 0 1-.9-3.8 8.5 8.5 0 0 1 4.7-7.6 8.38 8.38 0 0 1 3.8-.9h.5a8.48 8.48 0 0 1 8 8v.5z"></path>
                            <line x1="8" y1="12" x2="16" y2="12"></line>
                            <line x1="8" y1="9" x2="16" y2="9"></line>
                            <line x1="8" y1="15" x2="14" y2="15"></line>
                        </svg>
                    </button>
                </div>
            </div>
        </div>
    }
    .into_any();
    let mut children = vec![header];
    // The authored layout keeps one list box in every state; the empty state is
    // a row inside it, so no conditional direct grid child can shift the grid.
    children.push(
        view! {
            <section class="flora-profile__section">
                <Text
                    content=posts_label
                    heading=Some(Heading::H2)
                    class="flora-trellis-web-profile-posts_heading"
                />
                {posts_view}
            </section>
        }
        .into_any(),
    );
    children
}

/// Profile completion form shown on `/profile` until the account has a display
/// name. The form is SSR-only: hidden fields carry the shell single-use token,
/// the session CSRF value and the honeypot.
fn profile_setup_children(setup: ProfileSetupForm) -> Vec<AnyView> {
    let ProfileSetupForm {
        heading,
        intro,
        error,
        action,
        csrf_token,
        form_id,
        form_token,
        name_label,
        name_value,
        username_label,
        username_value,
        submit_label,
    } = setup;
    let error_view = error.map(|message| {
        view! { <p class="flora-form__error" role="alert">{message}</p> }.into_any()
    });
    let form_label = heading.clone();
    let form = view! {
        <form
            class="flora-profile__setup-form"
            action=action
            method="post"
            aria-label=form_label
            autocomplete="off"
        >
            <HiddenInput name="__flora_form_id" value=form_id/>
            <HiddenInput name="__flora_form_token" value=form_token/>
            <HiddenInput name="__flora_csrf" value=csrf_token/>
            // Must stay empty; the shell rejects a filled honeypot (P0-D11).
            <HiddenInput name="__flora_website" value=""/>
            <label class="flora-profile__setup-label" for="profile-setup-name">
                {name_label}
            </label>
            <input
                id="profile-setup-name"
                class="flora-profile__setup-input"
                type="text"
                name="display_name"
                maxlength="100"
                autocomplete="name"
                required=true
                value=name_value
            />
            <label class="flora-profile__setup-label" for="profile-setup-username">
                {username_label}
            </label>
            <input
                id="profile-setup-username"
                class="flora-profile__setup-input"
                type="text"
                name="username"
                maxlength="50"
                autocomplete="username"
                spellcheck="false"
                required=true
                value=username_value
            />
            <button type="submit" class="flora-profile__setup-submit">
                {submit_label}
            </button>
        </form>
    }
    .into_any();
    vec![
        view! {
            <section class="flora-profile__setup">
                <h1 class="flora-profile__setup-heading">{heading}</h1>
                <p class="flora-profile__setup-intro">{intro}</p>
                {error_view}
                {form}
            </section>
        }
        .into_any(),
    ]
}

/// Author shown in each wall post card on a profile page.
struct ProfilePostAuthor {
    display_name: String,
    handle: String,
    initials: String,
    href: String,
}

/// Localized `N followers` / `N following` counters, split into a bold number
/// and its unit the way the Next profile card renders them.
fn profile_stats_view(followers_label: String, following_label: String) -> Option<AnyView> {
    let mut items: Vec<AnyView> = Vec::new();
    for (index, label) in [followers_label, following_label].into_iter().enumerate() {
        if label.trim().is_empty() {
            continue;
        }
        let (number, rest) = match label.split_once(' ') {
            Some((number, rest)) => (number.to_string(), format!("\u{a0}{rest}")),
            None => (label, String::new()),
        };
        let aria_label = if index == 0 {
            "Показать подписчиков"
        } else {
            "Показать подписки"
        };
        items.push(
            view! {
                <button type="button" class="flora-profile__stat" aria-label=aria_label>
                    <strong>{number}</strong>{rest}
                </button>
            }
            .into_any(),
        );
    }
    (!items.is_empty())
        .then(|| view! { <div class="flora-profile__stats">{items}</div> }.into_any())
}

/// Profile actions: follow/unfollow is driven by the live script when a session
/// CSRF token is present, and the message action links to the chat deep link
/// when the peer id is known.
fn profile_actions_view(
    is_following: bool,
    follow_label: String,
    unfollow_label: String,
    message_label: String,
    message_href: Option<String>,
    username: &str,
    csrf_token: &str,
) -> Option<AnyView> {
    let mut items: Vec<AnyView> = Vec::new();
    // The source shows "Написать" for every public profile link, regardless of
    // the viewer's `canMessageByMe` flag.
    if !message_label.is_empty() {
        let message = match message_href {
            Some(href) => view! {
                <a class="flora-profile__action" href=href>{message_label}</a>
            }
            .into_any(),
            None => view! {
                <button type="button" class="flora-profile__action">
                    {message_label}
                </button>
            }
            .into_any(),
        };
        items.push(message);
    }
    let (label, class) = if is_following {
        (
            unfollow_label.clone(),
            "flora-profile__action flora-profile__action--secondary",
        )
    } else {
        (follow_label.clone(), "flora-profile__action")
    };
    if !label.is_empty() {
        let follow_enabled = !csrf_token.is_empty() && !username.is_empty();
        let follow_attr = follow_enabled.then(|| username.to_string());
        let csrf_attr = follow_enabled.then(|| csrf_token.to_string());
        let following_attr = follow_enabled.then_some(if is_following { "true" } else { "false" });
        let pressed = if is_following { "true" } else { "false" };
        let label_follow = (!follow_label.is_empty()).then_some(follow_label);
        let label_unfollow = (!unfollow_label.is_empty()).then_some(unfollow_label);
        items.push(
            view! {
                <button
                    type="button"
                    class=class
                    aria-pressed=pressed
                    data-flora-follow=follow_attr
                    data-flora-following=following_attr
                    data-flora-csrf=csrf_attr
                    data-flora-label-follow=label_follow
                    data-flora-label-unfollow=label_unfollow
                >{label}</button>
            }
            .into_any(),
        );
    }
    (!items.is_empty())
        .then(|| view! { <div class="flora-profile__actions">{items}</div> }.into_any())
}

/// Profile post list box. `list_class` and `item_class` carry generated trellis
/// box classes; `empty` renders the empty state as a row inside the list box.
fn profile_posts_list(
    route_key: &str,
    kind: &str,
    label: String,
    posts: Vec<ProfilePost>,
    list_class: &str,
    item_class: &str,
    empty: Option<String>,
    author: ProfilePostAuthor,
    csrf_token: &str,
) -> AnyView {
    let empty_row = empty.map(|title| {
        view! {
            <li class="flora-profile__posts-empty">
                <EmptyState title=title/>
            </li>
        }
        .into_any()
    });
    let author_name = if author.display_name.trim().is_empty() {
        author.handle.clone()
    } else {
        author.display_name.clone()
    };
    let author_href = author.href.clone();
    let author_initials = if author.initials.trim().is_empty() {
        profile_initials(&author.display_name, author.handle.trim_start_matches('@'))
    } else {
        author.initials.clone()
    };
    let items: Vec<AnyView> = posts
        .into_iter()
        .map(|post| {
            let ProfilePost {
                title,
                excerpt,
                post_uuid,
                created_at,
                time_label,
                image_uuids,
                video,
                likes_count,
                comments_count,
                reposts_count,
                views_count,
                liked,
                reposted,
            } = post;
            let key = if post_uuid.is_empty() {
                title.clone()
            } else {
                post_uuid.clone()
            };
            let item_id = hydration::item_node("profile-post", &key).dom_attr();
            let class = if item_class.is_empty() {
                "flora-ui-card".to_string()
            } else {
                format!("flora-ui-card {item_class}")
            };
            let has_title = !title.is_empty();
            let has_excerpt = !excerpt.trim().is_empty();
            let show_time = !time_label.is_empty();
            let media = profile_post_media(&image_uuids, video.as_ref(), &post_uuid);
            let show_bar = !post_uuid.is_empty()
                || !time_label.is_empty()
                || !image_uuids.is_empty()
                || video.is_some()
                || likes_count > 0
                || comments_count > 0
                || reposts_count > 0
                || views_count > 0
                || liked
                || reposted;
            let likes_text = likes_count.to_string();
            let comments_text = comments_count.to_string();
            let reposts_text = reposts_count.to_string();
            let views_text = views_count.to_string();
            let like_class = if liked {
                "flora-profile-post__action flora-profile-post__action--liked"
            } else {
                "flora-profile-post__action"
            };
            let repost_class = if reposted {
                "flora-profile-post__action flora-profile-post__action--reposted"
            } else {
                "flora-profile-post__action"
            };
            let like_fill = if liked { "currentColor" } else { "none" };
            let like_label = if liked {
                "Убрать лайк"
            } else {
                "Лайкнуть пост"
            };
            let repost_label = if reposted {
                "Убрать репост"
            } else {
                "Сделать репост"
            };
            let reaction_enabled = !csrf_token.is_empty() && !post_uuid.is_empty();
            let reaction_uuid = reaction_enabled.then(|| post_uuid.clone());
            let reaction_csrf = reaction_enabled.then(|| csrf_token.to_string());
            let liked_attr = reaction_enabled.then_some(if liked { "true" } else { "false" });
            let reposted_attr = reaction_enabled.then_some(if reposted { "true" } else { "false" });
            let label_like = reaction_enabled.then_some("Лайкнуть пост");
            let label_unlike = reaction_enabled.then_some("Убрать лайк");
            let label_repost = reaction_enabled.then_some("Сделать репост");
            let label_unrepost = reaction_enabled.then_some("Убрать репост");
            let author_view = view! {
                <a class="flora-profile-post__author" href=author_href.clone()>
                    <span class="flora-profile-post__name">{author_name.clone()}</span>
                    <span class="flora-profile-post__handle">{author.handle.clone()}</span>
                </a>
            }
            .into_any();
            let bar = show_bar.then(|| {
                view! {
                    <div class="flora-profile-post__bar">
                        <div class="flora-profile-post__actions">
                            <button
                                type="button"
                                class=like_class
                                aria-pressed=liked
                                aria-label=like_label
                                data-flora-post-like=reaction_uuid.clone()
                                data-flora-liked=liked_attr
                                data-flora-csrf=reaction_csrf.clone()
                                data-flora-label-like=label_like
                                data-flora-label-unlike=label_unlike
                            >
                                <svg
                                    viewBox="0 0 24 24"
                                    fill=like_fill
                                    stroke="currentColor"
                                    stroke-width="2"
                                    aria-hidden="true"
                                >
                                    <path d="M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 0 0 0-7.78z"/>
                                </svg>
                                <span>{likes_text}</span>
                            </button>
                            <button
                                type="button"
                                class="flora-profile-post__action"
                                aria-expanded="false"
                                aria-label="Показать комментарии к посту"
                            >
                                <svg
                                    viewBox="0 0 24 24"
                                    fill="none"
                                    stroke="currentColor"
                                    stroke-width="2"
                                    aria-hidden="true"
                                >
                                    <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>
                                </svg>
                                <span>{comments_text}</span>
                            </button>
                            <button
                                type="button"
                                class=repost_class
                                aria-pressed=reposted
                                aria-label=repost_label
                                data-flora-post-repost=reaction_uuid
                                data-flora-reposted=reposted_attr
                                data-flora-csrf=reaction_csrf
                                data-flora-label-repost=label_repost
                                data-flora-label-unrepost=label_unrepost
                            >
                                <svg
                                    viewBox="0 0 24 24"
                                    fill="none"
                                    stroke="currentColor"
                                    stroke-width="2"
                                    aria-hidden="true"
                                >
                                    <path d="M17 1l4 4-4 4"/>
                                    <path d="M3 11V9a4 4 0 0 1 4-4h14"/>
                                    <path d="M7 23l-4-4 4-4"/>
                                    <path d="M21 13v2a4 4 0 0 1-4 4H3"/>
                                </svg>
                                <span>{reposts_text}</span>
                            </button>
                        </div>
                        <div class="flora-profile-post__meta-right">
                            {show_time.then(|| {
                                view! {
                                    <time class="flora-profile-post__time" datetime=created_at>
                                        {time_label}
                                    </time>
                                }
                                .into_any()
                            })}
                            <span class="flora-profile-post__views">
                                <svg
                                    viewBox="0 0 24 24"
                                    fill="none"
                                    stroke="currentColor"
                                    stroke-width="2"
                                    aria-hidden="true"
                                >
                                    <path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z"/>
                                    <circle cx="12" cy="12" r="3"/>
                                </svg>
                                <span>{views_text}</span>
                            </span>
                        </div>
                    </div>
                }
                .into_any()
            });
            let article = view! {
                <article class="flora-profile-post">
                    <a class="flora-profile-post__avatar" href=author_href.clone()>
                        <Avatar
                            display_name=author_name.clone()
                            initials=Some(author_initials.clone())
                        />
                    </a>
                    <div class="flora-profile-post__head">
                        {author_view}
                        <div class="flora-profile-post__more-wrap">
                            <button
                                type="button"
                                class="flora-profile-post__more"
                                title="Ещё"
                                aria-label="Меню поста"
                                aria-haspopup="dialog"
                                aria-expanded="false"
                            >
                                <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                                    <circle cx="12" cy="6" r="1.5"/>
                                    <circle cx="12" cy="12" r="1.5"/>
                                    <circle cx="12" cy="18" r="1.5"/>
                                </svg>
                            </button>
                        </div>
                    </div>
                    <div class="flora-profile-post__body">
                        {has_title.then(|| view! { <h2 class="flora-post__title">{title}</h2> }.into_any())}
                        {has_excerpt.then(|| view! { <p class="flora-post__excerpt">{excerpt}</p> }.into_any())}
                        {media}
                        {bar}
                    </div>
                </article>
            }
            .into_any();
            view! {
                <li class=class data-flora-id=item_id>
                    {article}
                </li>
            }
            .into_any()
        })
        .collect();
    let list_id = hydration::list_node(route_key, kind);
    let class = if list_class.is_empty() {
        "flora-profile__posts".to_string()
    } else {
        format!("flora-profile__posts {list_class}")
    };
    view! {
        <List class=class aria_label=Some(label) node_id=Some(list_id)>
            {empty_row}
            {items}
        </List>
    }
    .into_any()
}

/// Media block of one profile wall card: the image collage and the attached
/// video, mirroring the profile variant of the source feed card.
fn profile_post_media(
    image_uuids: &[String],
    video: Option<&PostVideo>,
    post_uuid: &str,
) -> Option<AnyView> {
    let visible_images: Vec<&String> = image_uuids.iter().take(10).collect();
    let images = if visible_images.is_empty() {
        None
    } else {
        let count = visible_images.len().to_string();
        let cells: Vec<AnyView> = visible_images
            .into_iter()
            .map(|uuid| {
                let src = format!("/api/auth/posts/images/{}?fmt=png", uuid.trim());
                view! {
                    <div class="flora-profile-post__media-cell">
                        <img class="flora-profile-post__image" src=src alt="" loading="lazy"/>
                    </div>
                }
                .into_any()
            })
            .collect();
        Some(
            view! {
                <div class="flora-profile-post__media" data-count=count>
                    {cells}
                </div>
            }
            .into_any(),
        )
    };
    let video = video.map(|video| profile_post_video_view(video, post_uuid));
    if images.is_none() && video.is_none() {
        return None;
    }
    Some(
        view! {
            <div class="flora-profile-post__media-slot">
                {images}
                {video}
            </div>
        }
        .into_any(),
    )
}

/// Attached profile-post video: a player for a ready video, a status plate
/// otherwise.
fn profile_post_video_view(video: &PostVideo, post_uuid: &str) -> AnyView {
    let src = format!("/api/auth/posts/videos/{}", video.video_uuid.trim());
    match video.state {
        PostVideoState::Ready => {
            let poster = format!("{src}/poster?fmt=png");
            view! {
                <div class="flora-profile-post__video-wrap">
                    <video
                        class="flora-profile-post__video"
                        src=src
                        poster=poster
                        controls=true
                        preload="metadata"
                    ></video>
                </div>
            }
            .into_any()
        }
        PostVideoState::Processing => {
            let poll_post = (!post_uuid.trim().is_empty()).then(|| post_uuid.to_string());
            let video_uuid = video.video_uuid.clone();
            view! {
                <div class="flora-profile-post__video-wrap">
                    <div
                        class="flora-profile-post__video-placeholder"
                        data-flora-video-poll=poll_post
                        data-flora-video-uuid=video_uuid
                    >
                        <span class="flora-profile-post__video-spinner" aria-hidden="true"></span>
                        <span class="flora-profile-post__video-label">"Видео обрабатывается…"</span>
                    </div>
                </div>
            }
            .into_any()
        }
        PostVideoState::Failed => view! {
            <div class="flora-profile-post__video-wrap">
                <div class="flora-profile-post__video-placeholder">
                    <span class="flora-profile-post__video-label">"Не удалось обработать видео."</span>
                </div>
            </div>
        }
        .into_any(),
    }
}

/// Public profile back link: the shared paragraph plus its generated box class.
fn profile_back_link(label: String) -> AnyView {
    let id = hydration::link_node("back", FEED_HREF).dom_attr();
    view! {
        <p class="flora-profile__back flora-trellis-web-profile_username-back">
            <a class="flora-nav-link" href=FEED_HREF data-flora-id=id>{label}</a>
        </p>
    }
    .into_any()
}

/// `/settings`: the Next settings layout (sidebar sections plus every tab
/// panel) rendered as an SSR-only adaptation. The security tab keeps the real
/// two-factor forms and their single-use tokens; the remaining controls are
/// inert visuals. Tab switching and the two modal panels use pure CSS
/// (radio/checkbox state), so the page needs no script. The Next page has no
/// visible page heading or intro, so `<main>` starts directly with the alerts
/// box and the account content.
#[cfg(feature = "leptos-ssr")]
fn settings_children(settings: SettingsContent) -> Vec<AnyView> {
    let focus_security = settings.enrollment.is_some()
        || ((settings.error.is_some() || settings.notice.is_some()) && !settings.focus_account);
    let SettingsContent {
        heading: _,
        error,
        notice,
        action,
        csrf_token,
        setup,
        enrollment,
        disable,
        password,
        email,
        email_change,
        phone,
        delete,
        profile_form,
        profile,
        focus_account: _,
        security,
    } = settings;
    // Both status messages are conditional, so they render inside one
    // always-present container above the content: the box keeps its declared
    // height in the clean state, and neither message can become a direct grid
    // child of `<main>` and shift the boxes below it.
    let error_view = error
        .map(|error| view! { <p class="flora-form__error" role="alert">{error}</p> }.into_any());
    let notice_view = notice.map(|notice| {
        view! { <p class="flora-form__notice" role="status">{notice}</p> }.into_any()
    });
    let alerts = view! {
        <div class="flora-trellis-web-settings-alerts">{error_view}{notice_view}</div>
    }
    .into_any();
    vec![
        alerts,
        settings_setup_section(
            &action,
            &csrf_token,
            setup,
            enrollment,
            focus_security,
            password,
            email,
            email_change,
            phone,
            profile_form,
            profile,
            security,
        ),
        settings_disable_section(&action, &csrf_token, disable, delete),
    ]
}

/// The declared setup box becomes the visual grid host: its `display: contents`
/// exposes the content column and the sticky sidebar to the page grid, while
/// the real setup form and the one-time enrolment live in the security panel.
#[cfg(feature = "leptos-ssr")]
#[allow(clippy::too_many_arguments)]
fn settings_setup_section(
    action: &str,
    csrf_token: &str,
    setup: SettingsForm,
    enrollment: Option<EnrollmentContent>,
    focus_security: bool,
    password: SettingsForm,
    email: SettingsForm,
    email_change: Option<EmailChangeContent>,
    phone: SettingsForm,
    profile_form: SettingsProfileForm,
    profile: SettingsProfile,
    security: SettingsSecurityContent,
) -> AnyView {
    let section_id = hydration::item_node("settings-form", "setup").dom_attr();
    let content = settings_content(
        action,
        csrf_token,
        setup,
        enrollment,
        focus_security,
        password,
        email,
        email_change,
        phone,
        profile_form,
        profile,
        security,
    );
    let sidebar = settings_sidebar();
    view! {
        <section
            class="flora-settings__section flora-trellis-web-settings-setup"
            data-flora-id=section_id
        >
            {content}
            {sidebar}
        </section>
    }
    .into_any()
}

/// Content column: hidden tab radios, every visual panel and the section list.
#[cfg(feature = "leptos-ssr")]
#[allow(clippy::too_many_arguments)]
fn settings_content(
    action: &str,
    csrf_token: &str,
    setup: SettingsForm,
    enrollment: Option<EnrollmentContent>,
    focus_security: bool,
    password: SettingsForm,
    email: SettingsForm,
    email_change: Option<EmailChangeContent>,
    phone: SettingsForm,
    profile_form: SettingsProfileForm,
    profile: SettingsProfile,
    security: SettingsSecurityContent,
) -> AnyView {
    let account_checked = !focus_security;
    let security_checked = focus_security;
    let account_panel = settings_account_panel(action, csrf_token, &profile, profile_form);
    let privacy_panel = settings_privacy_panel(csrf_token);
    let feed_panel = settings_feed_panel(csrf_token);
    let security_panel = settings_security_panel(
        action,
        csrf_token,
        setup,
        enrollment,
        password,
        email,
        email_change,
        phone,
        security,
    );
    let notifications_panel = settings_notifications_panel();
    let customization_panel = settings_customization_panel();
    view! {
        <div class="flora-settings__content">
            <input
                type="radio"
                name="flora-settings-section"
                id="flora-settings-tab-account"
                class="flora-settings__tab-input flora-settings__tab-input--account"
                checked=account_checked
            />
            <input
                type="radio"
                name="flora-settings-section"
                id="flora-settings-tab-privacy"
                class="flora-settings__tab-input flora-settings__tab-input--privacy"
            />
            <input
                type="radio"
                name="flora-settings-section"
                id="flora-settings-tab-feed"
                class="flora-settings__tab-input flora-settings__tab-input--feed"
            />
            <input
                type="radio"
                name="flora-settings-section"
                id="flora-settings-tab-security"
                class="flora-settings__tab-input flora-settings__tab-input--security"
                checked=security_checked
            />
            <input
                type="radio"
                name="flora-settings-section"
                id="flora-settings-tab-notifications"
                class="flora-settings__tab-input flora-settings__tab-input--notifications"
            />
            <input
                type="radio"
                name="flora-settings-section"
                id="flora-settings-tab-customization"
                class="flora-settings__tab-input flora-settings__tab-input--customization"
            />
            <div class="flora-settings__panels">
                <div class="flora-settings__panel flora-settings__panel--account">{account_panel}</div>
                <div class="flora-settings__panel flora-settings__panel--privacy">{privacy_panel}</div>
                <div class="flora-settings__panel flora-settings__panel--feed">{feed_panel}</div>
                <div class="flora-settings__panel flora-settings__panel--security">{security_panel}</div>
                <div class="flora-settings__panel flora-settings__panel--notifications">
                    {notifications_panel}
                </div>
                <div class="flora-settings__panel flora-settings__panel--customization">
                    {customization_panel}
                </div>
            </div>
        </div>
    }
    .into_any()
}

/// Section list and its save/back actions (Next `SettingsSidebar`).
#[cfg(feature = "leptos-ssr")]
fn settings_sidebar() -> AnyView {
    view! {
        <aside class="flora-settings__sidebar" aria-label="Разделы настроек">
            <nav class="flora-settings__sidebar-nav">
                <ul class="flora-settings__nav-list">
                    <li>
                        <label class="flora-settings__nav-item" for="flora-settings-tab-account">
                            "Аккаунт"
                        </label>
                    </li>
                    <li>
                        <label class="flora-settings__nav-item" for="flora-settings-tab-privacy">
                            "Приватность"
                        </label>
                    </li>
                    <li>
                        <label class="flora-settings__nav-item" for="flora-settings-tab-feed">
                            "Лента"
                        </label>
                    </li>
                    <li>
                        <label class="flora-settings__nav-item" for="flora-settings-tab-security">
                            "Безопасность"
                        </label>
                    </li>
                    <li>
                        <label
                            class="flora-settings__nav-item"
                            for="flora-settings-tab-notifications"
                        >
                            "Уведомления"
                        </label>
                    </li>
                    <li>
                        <label
                            class="flora-settings__nav-item"
                            for="flora-settings-tab-customization"
                        >
                            "Кастомизация"
                        </label>
                    </li>
                </ul>
                <div class="flora-settings__sidebar-actions">
                    <button
                        type="button"
                        class="flora-settings__nav-item flora-settings__nav-item--green"
                        disabled=true
                    >
                        "Сохранить"
                    </button>
                    <a class="flora-settings__nav-item" href=PROFILE_HREF>"Назад"</a>
                </div>
            </nav>
        </aside>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_toggle(checked: bool) -> AnyView {
    view! {
        <label class="flora-settings__toggle">
            <input
                type="checkbox"
                class="flora-settings__toggle-input"
                checked=checked
                disabled=true
            />
            <span class="flora-settings__toggle-track" aria-hidden="true">
                <span class="flora-settings__toggle-thumb"></span>
            </span>
        </label>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_live_toggle(field: &str, checked: bool) -> AnyView {
    let field_name = field.to_string();
    view! {
        <label class="flora-settings__toggle">
            <input
                type="checkbox"
                class="flora-settings__toggle-input"
                checked=checked
                data-flora-feed-toggle=field_name
            />
            <span class="flora-settings__toggle-track">
                <span class="flora-settings__toggle-thumb"></span>
            </span>
        </label>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_checkbox(checked: bool) -> AnyView {
    view! {
        <input
            type="checkbox"
            class="flora-settings__checkbox"
            checked=checked
            disabled=true
        />
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_account_panel(
    action: &str,
    csrf_token: &str,
    profile: &SettingsProfile,
    profile_form: SettingsProfileForm,
) -> AnyView {
    let SettingsProfileForm {
        form_id,
        form_token,
    } = profile_form;
    let form_action = action.to_string();
    let form_label = "Личная информация".to_string();
    let form_csrf = csrf_token.to_string();
    let form_id_value = form_id.clone();
    let display_name = profile.display_name.clone();
    let username = profile.username.clone();
    let birth_date = profile.birth_date.clone();
    let birth_date_iso = profile.birth_date_iso.clone();
    let status = profile.status.clone();
    let initials = profile.initials.clone();
    let avatar = match profile.avatar_url.clone() {
        Some(url) => view! {
            <img class="flora-settings__avatar-image" src=url alt=""/>
        }
        .into_any(),
        None => view! {
            <span class="flora-settings__avatar-initials">{initials}</span>
        }
        .into_any(),
    };
    let avatar_missing = profile.avatar_url.is_none();
    let avatar_upload_enabled = (!csrf_token.is_empty()).then_some("true");
    let avatar_delete_enabled = (!csrf_token.is_empty() && !avatar_missing).then_some("true");
    let avatar_csrf = (!csrf_token.is_empty()).then(|| csrf_token.to_string());
    let logout_csrf = csrf_token.to_string();
    view! {
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">"Аватар"</h3>
            <div class="flora-settings__avatar-block">
                <span class="flora-settings__avatar" aria-hidden="true">
                    {avatar}
                </span>
                <div class="flora-settings__avatar-actions">
                    <input
                        id="settings-avatar-file"
                        type="file"
                        accept="image/jpeg,image/png,image/webp"
                        class="flora-settings__visually-hidden"
                        data-flora-avatar-file="true"
                    />
                    <button
                        type="button"
                        class="flora-settings__btn-main"
                        data-flora-avatar-upload=avatar_upload_enabled
                        data-flora-csrf=avatar_csrf.clone()
                    >
                        "Изменить аватар"
                    </button>
                    <button
                        type="button"
                        class="flora-settings__btn flora-settings__btn--ghost"
                        disabled=avatar_missing
                        data-flora-avatar-delete=avatar_delete_enabled
                        data-flora-csrf=avatar_csrf
                    >
                        "Удалить аватар"
                    </button>
                </div>
            </div>
        </div>
        <form
            id=form_id
            class="flora-settings__profile-form"
            action=form_action
            method="post"
            aria-label=form_label
            autocomplete="off"
        >
            <HiddenInput name="__flora_form_id" value=form_id_value/>
            <HiddenInput name="__flora_form_token" value=form_token/>
            <HiddenInput name="__flora_csrf" value=form_csrf/>
            // Must stay empty; the shell rejects a filled honeypot (P0-D11).
            <HiddenInput name="__flora_website" value=""/>
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">"Личная информация"</h3>
            <div class="flora-settings__row">
                <div class="flora-settings__group">
                    <label class="flora-settings__label" for="settings-display-name">"Имя"</label>
                    <input
                        id="settings-display-name"
                        name="display_name"
                        type="text"
                        class="flora-settings__input"
                        autocomplete="name"
                        maxlength="100"
                        required=true
                        value=display_name
                    />
                </div>
                <div class="flora-settings__group">
                    <label class="flora-settings__label" for="settings-username">"Никнейм"</label>
                    <input
                        id="settings-username"
                        name="username"
                        type="text"
                        class="flora-settings__input"
                        autocomplete="username"
                        spellcheck="false"
                        maxlength="50"
                        required=true
                        value=username
                    />
                </div>
            </div>
            <div class="flora-settings__row">
                <div class="flora-settings__group">
                    <label class="flora-settings__label" for="settings-birth-date">
                        "Дата рождения"
                    </label>
                    <div class="flora-settings__birth-date">
                        <input
                            id="settings-birth-date"
                            name="birth_date"
                            type="text"
                            inputmode="numeric"
                            autocomplete="bday"
                            class="flora-settings__input"
                            placeholder="__.__.____"
                            aria-describedby="settings-birth-date-calendar"
                            maxlength="10"
                            value=birth_date
                        />
                        <button
                            type="button"
                            class="flora-settings__calendar-btn"
                            aria-label="Выбрать дату в календаре"
                            title="Календарь"
                        >
                            <svg
                                width="18"
                                height="18"
                                viewBox="0 0 24 24"
                                fill="none"
                                stroke="currentColor"
                                stroke-width="2"
                                aria-hidden="true"
                            >
                                <rect x="3" y="4" width="18" height="18" rx="2"></rect>
                                <path d="M16 2v4M8 2v4M3 10h18"></path>
                            </svg>
                        </button>
                        <input
                            id="settings-birth-date-calendar"
                            type="date"
                            class="flora-settings__visually-hidden"
                            value=birth_date_iso
                            tabindex="-1"
                            aria-hidden="true"
                        />
                    </div>
                </div>
            </div>
            <div class="flora-settings__group">
                <label class="flora-settings__label" for="settings-status">"Описание"</label>
                <textarea
                    id="settings-status"
                    name="status"
                    class="flora-settings__textarea"
                    rows="4"
                    maxlength="150"
                >{status}</textarea>
            </div>
            <div class="flora-settings__profile-actions">
                <button type="submit" class="flora-settings__btn-main">"Сохранить"</button>
            </div>
        </div>
        </form>
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">"Сессия"</h3>
            <div class="flora-settings__card">
                <div class="flora-settings__card-info">
                    <p class="flora-settings__card-title">"Выйти из аккаунта"</p>
                    <p class="flora-settings__card-desc">
                        "Завершить текущую сессию на этом устройстве"
                    </p>
                </div>
                <Form action=LOGOUT_ACTION method=FormMethod::Post aria_label=Some("Выйти".to_string())>
                    <HiddenInput name="__flora_csrf" value=logout_csrf/>
                    <button type="submit" class="flora-settings__btn flora-settings__btn--danger">
                        "Выйти"
                    </button>
                </Form>
            </div>
        </div>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_privacy_panel(csrf_token: &str) -> AnyView {
    let privacy_csrf = (!csrf_token.is_empty()).then(|| csrf_token.to_string());
    let visibility = [
        ("all", "Все пользователи"),
        ("friends", "Только друзья"),
        ("none", "Никто"),
    ];
    let messages = [("all", "Все пользователи"), ("friends", "Только друзья")];
    let online = [("visible", "Виден"), ("hidden", "Не виден")];
    view! {
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">"Видимость профиля"</h3>
            <div class="flora-settings__row">
                {settings_live_select_group(
                    "Кто видит моих друзей",
                    "privacy-friends",
                    "friendsVisibility",
                    &visibility,
                    "all",
                )}
                {settings_live_select_group(
                    "Кто видит мои подписки",
                    "privacy-subscriptions",
                    "subscriptionsVisibility",
                    &visibility,
                    "all",
                )}
            </div>
            <div class="flora-settings__row">
                {settings_live_select_group(
                    "Кто видит мои публикации",
                    "privacy-posts",
                    "postsVisibility",
                    &visibility,
                    "all",
                )}
                {settings_live_select_group(
                    "Кто видит мои лайки",
                    "privacy-likes",
                    "likesVisibility",
                    &visibility,
                    "all",
                )}
            </div>
            <div class="flora-settings__row">
                {settings_live_select_group(
                    "Кто видит мои репосты",
                    "privacy-reposts",
                    "repostsVisibility",
                    &visibility,
                    "all",
                )}
            </div>
        </div>
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">"Взаимодействие"</h3>
            <div class="flora-settings__row">
                {settings_live_select_group(
                    "Кто может мне писать",
                    "privacy-messages",
                    "messagesFrom",
                    &messages,
                    "all",
                )}
                {settings_live_select_group(
                    "Кто может комментировать мои посты",
                    "privacy-comments",
                    "commentsFrom",
                    &visibility,
                    "all",
                )}
            </div>
        </div>
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">"Видимость онлайна"</h3>
            <div class="flora-settings__row">
                {settings_live_select_group(
                    "Для друзей",
                    "privacy-online-friends",
                    "onlineFriends",
                    &online,
                    "visible",
                )}
                {settings_live_select_group(
                    "Для незнакомых",
                    "privacy-online-strangers",
                    "onlineStrangers",
                    &online,
                    "hidden",
                )}
            </div>
        </div>
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">"Черный список"</h3>
            <div class="flora-settings__group">
                <p class="flora-settings__hint-text">
                    "Пользователи из черного списка не смогут просматривать ваш профиль и писать вам сообщения."
                </p>
                <input
                    type="checkbox"
                    id="flora-settings-modal-blocklist"
                    class="flora-settings__modal-toggle"
                />
                <label
                    class="flora-settings__btn flora-settings__btn--ghost flora-settings__align-start"
                    for="flora-settings-modal-blocklist"
                >
                    "Управление черным списком"
                </label>
                <div class="flora-settings__modal flora-settings__modal--blocklist" role="presentation">
                    <label
                        class="flora-settings__modal-backdrop"
                        for="flora-settings-modal-blocklist"
                        aria-label="Закрыть"
                    ></label>
                    <div
                        class="flora-settings__modal-dialog"
                        role="dialog"
                        aria-modal="true"
                        aria-labelledby="flora-settings-blocklist-title"
                    >
                        <div class="flora-settings__modal-header">
                            <h2 id="flora-settings-blocklist-title" class="flora-settings__modal-title">
                                "Чёрный список"
                            </h2>
                            <label
                                class="flora-settings__modal-close"
                                for="flora-settings-modal-blocklist"
                                aria-label="Закрыть"
                            >
                                "×"
                            </label>
                        </div>
                        <div class="flora-settings__modal-body">
                            <p class="flora-settings__modal-text">
                                "Заблокированные пользователи не смогут просматривать ваш профиль и писать вам сообщения."
                            </p>
                            <div class="flora-settings__inline-row flora-settings__inline-row--modal">
                                <input
                                    id="flora-settings-blocklist-input"
                                    type="text"
                                    class="flora-settings__input"
                                    placeholder="Юзернейм"
                                    autocomplete="off"
                                    data-flora-blocklist-input="true"
                                />
                                <button
                                    type="button"
                                    class="flora-settings__btn flora-settings__btn--primary"
                                    data-flora-blocklist-add="true"
                                    data-flora-csrf=privacy_csrf.clone()
                                >
                                    "Заблокировать"
                                </button>
                            </div>
                            <p
                                class="flora-settings__hint-text"
                                data-flora-blocklist-error="true"
                                role="alert"
                            ></p>
                            <p
                                class="flora-settings__card-desc flora-settings__modal-empty"
                                data-flora-blocklist-empty="true"
                            >
                                "Список пуст."
                            </p>
                            <ul
                                class="flora-settings__blocklist"
                                data-flora-blocklist-list="true"
                                hidden=true
                            ></ul>
                        </div>
                        <div class="flora-settings__modal-actions">
                            <label
                                class="flora-settings__btn flora-settings__btn--ghost"
                                for="flora-settings-modal-blocklist"
                            >
                                "Закрыть"
                            </label>
                        </div>
                    </div>
                </div>
            </div>
        </div>
        <div class="flora-settings__block">
            <div class="flora-settings__inline-row">
                <button
                    type="button"
                    class="flora-settings__btn-main"
                    data-flora-privacy-save="true"
                    data-flora-csrf=privacy_csrf
                >
                    "Сохранить настройки приватности"
                </button>
            </div>
            <p
                class="flora-settings__hint-text"
                data-flora-privacy-status="true"
                role="status"
            ></p>
        </div>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_live_select_group(
    label: &str,
    id: &str,
    field: &str,
    options: &[(&str, &str)],
    selected: &str,
) -> AnyView {
    let label_text = label.to_string();
    let group_id = id.to_string();
    let select_id = id.to_string();
    let field_name = field.to_string();
    let option_views: Vec<AnyView> = options
        .iter()
        .map(|(value, label)| {
            let value = value.to_string();
            let label = label.to_string();
            let is_selected = value.as_str() == selected;
            view! {
                <option value=value selected=is_selected>{label}</option>
            }
            .into_any()
        })
        .collect();
    view! {
        <div class="flora-settings__group">
            <label class="flora-settings__label" for=group_id>{label_text}</label>
            <span class="flora-settings__select-wrap">
                <select
                    id=select_id
                    class="flora-settings__select"
                    data-flora-privacy-field=field_name
                >
                    {option_views}
                </select>
            </span>
        </div>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_feed_select_group(
    label: &str,
    id: &str,
    field: &str,
    options: &[(&str, &str)],
    selected: &str,
) -> AnyView {
    let label_text = label.to_string();
    let group_id = id.to_string();
    let select_id = id.to_string();
    let field_name = field.to_string();
    let option_views: Vec<AnyView> = options
        .iter()
        .map(|(value, label)| {
            let value = value.to_string();
            let label = label.to_string();
            let is_selected = value.as_str() == selected;
            view! {
                <option value=value selected=is_selected>{label}</option>
            }
            .into_any()
        })
        .collect();
    view! {
        <div class="flora-settings__group">
            <label class="flora-settings__label" for=group_id>{label_text}</label>
            <span class="flora-settings__select-wrap">
                <select
                    id=select_id
                    class="flora-settings__select"
                    data-flora-feed-field=field_name
                >
                    {option_views}
                </select>
            </span>
        </div>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_matrix_row(label: &str, in_app: bool, push: bool, email: bool) -> AnyView {
    let label = label.to_string();
    view! {
        <tr>
            <td>{label}</td>
            <td>{settings_checkbox(in_app)}</td>
            <td>{settings_checkbox(push)}</td>
            <td>{settings_checkbox(email)}</td>
        </tr>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_feed_panel(csrf_token: &str) -> AnyView {
    let feed_csrf = (!csrf_token.is_empty()).then(|| csrf_token.to_string());
    let freshness = [
        ("fresh", "Свежее – приоритет новым постам"),
        ("balanced", "Сбалансированно"),
        ("popular", "Популярное – лучшие за неделю"),
    ];
    let exploration = [
        ("off", "Выкл – только знакомые темы"),
        ("low", "Меньше нового"),
        ("standard", "Стандартно"),
        ("high", "Больше нового"),
    ];
    let author_diversity = [
        ("strict", "Строгое – не чаще 1 поста подряд"),
        ("standard", "Стандартное – до 2 постов подряд"),
        ("off", "Выкл – как ранжирует алгоритм"),
    ];
    let seen_posts = [
        ("show", "Показывать как обычно"),
        ("demote", "Показывать реже"),
        ("hide", "Скрывать"),
    ];
    view! {
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">"Рекомендации"</h3>
            <div class="flora-settings__row">
                {settings_feed_select_group(
                    "Баланс свежести",
                    "feed-freshness",
                    "freshness",
                    &freshness,
                    "balanced",
                )}
                {settings_feed_select_group(
                    "Открытие нового",
                    "feed-exploration",
                    "exploration",
                    &exploration,
                    "standard",
                )}
            </div>
            <div class="flora-settings__row">
                {settings_feed_select_group(
                    "Разнообразие авторов",
                    "feed-author-diversity",
                    "authorDiversity",
                    &author_diversity,
                    "standard",
                )}
                {settings_feed_select_group(
                    "Просмотренные посты",
                    "feed-seen-posts",
                    "seenPosts",
                    &seen_posts,
                    "demote",
                )}
            </div>
        </div>
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">"Содержимое ленты"</h3>
            <div class="flora-settings__card">
                <div class="flora-settings__card-info">
                    <p class="flora-settings__card-title">"Репосты"</p>
                    <p class="flora-settings__card-desc">
                        "Показывать репосты в рекомендациях и подписках"
                    </p>
                </div>
                {settings_live_toggle("showReposts", true)}
            </div>
            <div class="flora-settings__card">
                <div class="flora-settings__card-info">
                    <p class="flora-settings__card-title">"Посты сообществ"</p>
                    <p class="flora-settings__card-desc">
                        "Показывать посты сообществ в рекомендациях"
                    </p>
                </div>
                {settings_live_toggle("communityPosts", true)}
            </div>
        </div>
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">"Скрытое и «не интересно»"</h3>
            <div class="flora-settings__group">
                <p class="flora-settings__hint-text">
                    "Скрытые авторы и сообщества не попадают в рекомендации. Отметки «не интересно» мягко снижают похожие посты в ленте."
                </p>
                <input
                    type="checkbox"
                    id="flora-settings-modal-feed-hidden"
                    class="flora-settings__modal-toggle"
                />
                <div class="flora-settings__inline-actions">
                    <label
                        class="flora-settings__btn flora-settings__btn--ghost"
                        for="flora-settings-modal-feed-hidden"
                    >
                        "Скрытые авторы и сообщества"
                    </label>
                    <button
                        type="button"
                        class="flora-settings__btn flora-settings__btn--ghost"
                        data-flora-feed-clear="true"
                        data-flora-csrf=feed_csrf.clone()
                    >
                        "Сбросить отметки «не интересно»"
                    </button>
                </div>
                <div class="flora-settings__modal flora-settings__modal--feed-hidden" role="presentation">
                    <label
                        class="flora-settings__modal-backdrop"
                        for="flora-settings-modal-feed-hidden"
                        aria-label="Закрыть"
                    ></label>
                    <div
                        class="flora-settings__modal-dialog"
                        role="dialog"
                        aria-modal="true"
                        aria-labelledby="flora-settings-feed-hidden-title"
                    >
                        <div class="flora-settings__modal-header">
                            <h2
                                id="flora-settings-feed-hidden-title"
                                class="flora-settings__modal-title"
                            >
                                "Скрытое в ленте"
                            </h2>
                            <label
                                class="flora-settings__modal-close"
                                for="flora-settings-modal-feed-hidden"
                                aria-label="Закрыть"
                            >
                                "×"
                            </label>
                        </div>
                        <div class="flora-settings__modal-body">
                            <p class="flora-settings__modal-text">
                                "Скрытые авторы не попадают в рекомендации; скрытые сообщества не предлагаются в подборках."
                            </p>
                            <p
                                class="flora-settings__hint-text"
                                data-flora-hidden-error="true"
                                role="alert"
                            ></p>
                            <h3 class="flora-settings__section-title flora-settings__modal-section-title">
                                "Скрытые авторы"
                            </h3>
                            <p
                                class="flora-settings__card-desc"
                                data-flora-hidden-authors-empty="true"
                            >
                                "Нет скрытых авторов."
                            </p>
                            <ul
                                class="flora-settings__blocklist"
                                data-flora-hidden-authors-list="true"
                                hidden=true
                            ></ul>
                            <h3 class="flora-settings__section-title flora-settings__modal-section-title">
                                "Скрытые сообщества"
                            </h3>
                            <p
                                class="flora-settings__card-desc"
                                data-flora-dismissed-communities-empty="true"
                            >
                                "Нет скрытых сообществ."
                            </p>
                            <ul
                                class="flora-settings__blocklist"
                                data-flora-dismissed-communities-list="true"
                                hidden=true
                            ></ul>
                        </div>
                        <div class="flora-settings__modal-actions">
                            <label
                                class="flora-settings__btn flora-settings__btn--ghost"
                                for="flora-settings-modal-feed-hidden"
                            >
                                "Закрыть"
                            </label>
                        </div>
                    </div>
                </div>
            </div>
        </div>
        <div class="flora-settings__block">
            <div class="flora-settings__inline-row">
                <button
                    type="button"
                    class="flora-settings__btn-main"
                    data-flora-feed-save="true"
                    data-flora-csrf=feed_csrf
                >
                    "Сохранить настройки ленты"
                </button>
            </div>
            <p
                class="flora-settings__hint-text"
                data-flora-feed-status="true"
                role="status"
            ></p>
        </div>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
#[allow(clippy::too_many_arguments)]
fn settings_security_panel(
    action: &str,
    csrf_token: &str,
    setup: SettingsForm,
    enrollment: Option<EnrollmentContent>,
    password: SettingsForm,
    email: SettingsForm,
    email_change: Option<EmailChangeContent>,
    phone: SettingsForm,
    security: SettingsSecurityContent,
) -> AnyView {
    let email_badge = security.email_verified_badge.clone().map(|text| {
        view! { <span class="flora-settings__verified-badge">{text}</span> }.into_any()
    });
    let phone_badge = security.phone_verified_badge.clone().map(|text| {
        view! { <span class="flora-settings__verified-badge">{text}</span> }.into_any()
    });
    let two_factor_status = security.two_factor_status.clone().map(|text| {
        view! { <p class="flora-settings__card-desc flora-settings__security-status">{text}</p> }
            .into_any()
    });
    let setup_legend = setup.legend.clone();
    let setup_form = settings_form(setup, csrf_token, action);
    let enrollment_view = enrollment.map(|enrollment| {
        let EnrollmentContent {
            intro: enrollment_intro,
            secret_label,
            secret,
            uri_label,
            uri,
            enable,
        } = enrollment;
        let enable_view = settings_form_view("enable", enable, csrf_token, action, "", Vec::new());
        view! {
            <div class="flora-settings__enrollment">
                {intro(enrollment_intro)}
                <p class="flora-settings__meta">{secret_label}</p>
                <p class="flora-settings__code-row">
                    <code class="flora-settings__secret">{secret}</code>
                </p>
                <p class="flora-settings__meta">{uri_label}</p>
                <p class="flora-settings__code-row">
                    <code class="flora-settings__secret">{uri}</code>
                </p>
                {enable_view}
            </div>
        }
        .into_any()
    });
    let email_control = match email_change {
        Some(change) => {
            let EmailChangeContent {
                intro: email_intro,
                dev_code_hint,
                confirm,
                restart_label,
            } = change;
            let confirm_form = settings_form(confirm, csrf_token, action);
            let dev_hint = dev_code_hint
                .map(|text| view! { <p class="flora-settings__meta">{text}</p> }.into_any());
            view! {
                <div class="flora-settings__pending">
                    <p class="flora-form__notice" role="status">{email_intro}</p>
                    {dev_hint}
                    {confirm_form}
                    <p class="flora-settings__meta">
                        <a class="flora-settings__link" href="/settings">{restart_label}</a>
                    </p>
                </div>
            }
            .into_any()
        }
        None => {
            let email_form = settings_form(email, csrf_token, action);
            view! {
                <div class="flora-settings__field-stack">
                    <div class="flora-settings__inline-row">
                        <input
                            id="settings-email"
                            type="email"
                            class="flora-settings__input"
                            placeholder="Не указан"
                            value=security.email_value.clone()
                            readonly=true
                        />
                    </div>
                    <details class="flora-settings__details">
                        <summary class="flora-settings__btn flora-settings__btn--ghost">
                            "Изменить"
                        </summary>
                        {email_form}
                    </details>
                </div>
            }
            .into_any()
        }
    };
    let phone_control = {
        let phone_form = settings_form(phone, csrf_token, action);
        view! {
            <div class="flora-settings__field-stack">
                <div class="flora-settings__inline-row">
                    <input
                        id="settings-phone"
                        type="tel"
                        class="flora-settings__input"
                        placeholder="Не указан"
                        value=security.phone_value.clone()
                        readonly=true
                    />
                </div>
                <details class="flora-settings__details">
                    <summary class="flora-settings__btn flora-settings__btn--ghost">
                        "Изменить"
                    </summary>
                    {phone_form}
                </details>
            </div>
        }
        .into_any()
    };
    let password_control = {
        let password_form = settings_form(password, csrf_token, action);
        view! {
            <div class="flora-settings__field-stack">
                <div class="flora-settings__inline-row">
                    <input
                        id="settings-password-static"
                        type="text"
                        class="flora-settings__input flora-settings__input--masked"
                        value="********"
                        disabled=true
                        readonly=true
                    />
                </div>
                <details class="flora-settings__details">
                    <summary class="flora-settings__btn flora-settings__btn--ghost">
                        "Изменить"
                    </summary>
                    {password_form}
                </details>
            </div>
        }
        .into_any()
    };
    view! {
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">"Данные для входа"</h3>
            {two_factor_status}
            <div class="flora-settings__row">
                <div class="flora-settings__group">
                    <label class="flora-settings__label" for="settings-email">
                        "Email"
                        {email_badge}
                    </label>
                    {email_control}
                </div>
                <div class="flora-settings__group">
                    <label class="flora-settings__label" for="settings-phone">
                        "Номер телефона"
                        {phone_badge}
                    </label>
                    {phone_control}
                </div>
            </div>
            <div class="flora-settings__row">
                <div class="flora-settings__group">
                    <label class="flora-settings__label" for="settings-password-static">
                        "Пароль"
                    </label>
                    {password_control}
                </div>
            </div>
        </div>
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">{setup_legend}</h3>
            {setup_form}
            {enrollment_view}
        </div>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_delete_section(action: &str, csrf_token: &str, delete: SettingsForm) -> AnyView {
    let form = settings_form(delete, csrf_token, action);
    view! {
        <div class="flora-settings__block flora-settings__block--danger">
            <h3 class="flora-settings__section-title">"Удаление аккаунта"</h3>
            <div class="flora-settings__card flora-settings__card--column">
                <div class="flora-settings__card-info">
                    <p class="flora-settings__card-title">"Безвозвратное удаление"</p>
                    <p class="flora-settings__card-desc">
                        "Аккаунт, профиль и сессии будут удалены с сервера. Это действие нельзя отменить."
                    </p>
                </div>
                <details class="flora-settings__details">
                    <summary class="flora-settings__btn flora-settings__btn--danger">
                        "Удалить аккаунт"
                    </summary>
                    {form}
                </details>
            </div>
        </div>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_notifications_panel() -> AnyView {
    view! {
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">"Каналы уведомлений"</h3>
            <div class="flora-settings__card">
                <div class="flora-settings__card-info">
                    <p class="flora-settings__card-title">"Браузерные уведомления (Push)"</p>
                    <p class="flora-settings__card-desc">
                        "Получать уведомления, когда вкладка закрыта"
                    </p>
                </div>
                {settings_toggle(true)}
            </div>
            <div class="flora-settings__card">
                <div class="flora-settings__card-info">
                    <p class="flora-settings__card-title">"Email уведомления"</p>
                    <p class="flora-settings__card-desc">
                        "Дайджесты и важные оповещения на почту"
                    </p>
                </div>
                {settings_toggle(true)}
            </div>
        </div>
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">"Режим тишины"</h3>
            <div class="flora-settings__card flora-settings__card--column">
                <div class="flora-settings__card-top">
                    <div class="flora-settings__card-info">
                        <p class="flora-settings__card-title">"Тихий режим по расписанию"</p>
                        <p class="flora-settings__card-desc">
                            "Отключать звуки и push-уведомления в заданное время"
                        </p>
                    </div>
                    {settings_toggle(true)}
                </div>
                <div class="flora-settings__quiet-expand">
                    <div class="flora-settings__quiet-times">
                        <div class="flora-settings__group">
                            <label class="flora-settings__label" for="notifications-quiet-from">
                                "С"
                            </label>
                            <input
                                id="notifications-quiet-from"
                                type="time"
                                class="flora-settings__input"
                                value="23:00"
                                disabled=true
                                readonly=true
                            />
                        </div>
                        <div class="flora-settings__group">
                            <label class="flora-settings__label" for="notifications-quiet-to">
                                "До"
                            </label>
                            <input
                                id="notifications-quiet-to"
                                type="time"
                                class="flora-settings__input"
                                value="08:00"
                                disabled=true
                                readonly=true
                            />
                        </div>
                    </div>
                    <label class="flora-settings__checkbox-wrap">
                        <input type="checkbox" class="flora-settings__checkbox" checked=true disabled=true />
                        <span>"Оставлять важные уведомления (упоминания, личные сообщения)"</span>
                    </label>
                </div>
            </div>
        </div>
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">"Матрица событий"</h3>
            <div class="flora-settings__matrix-wrap">
                <table class="flora-settings__matrix">
                    <thead>
                        <tr>
                            <th>"Событие"</th>
                            <th>"В приложении"</th>
                            <th>"Браузер (Push)"</th>
                            <th>"Email"</th>
                        </tr>
                    </thead>
                    <tbody>
                        {settings_matrix_row("Личные сообщения", true, true, true)}
                        {settings_matrix_row("Упоминания (@никнейм)", true, true, true)}
                        {settings_matrix_row("Заявки в друзья", true, true, true)}
                        {settings_matrix_row("Лайки и реакции", true, true, false)}
                        {settings_matrix_row("Новые посты друзей", true, false, false)}
                        {settings_matrix_row("Приглашения в сообщества", true, true, true)}
                    </tbody>
                </table>
            </div>
        </div>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_theme_card(id: &str, label: &str, desc: &str, active: bool) -> AnyView {
    let preview_class =
        format!("flora-settings__theme-preview flora-settings__theme-preview--{id}");
    let card_class = if active {
        "flora-settings__preview-card flora-settings__preview-card--active"
    } else {
        "flora-settings__preview-card"
    };
    let label = label.to_string();
    let desc = desc.to_string();
    view! {
        <button type="button" class=card_class>
            <span class=preview_class>
                <span class="flora-settings__theme-preview-sidebar">
                    <span class="flora-settings__theme-preview-line"></span>
                    <span class="flora-settings__theme-preview-line flora-settings__theme-preview-line--short"></span>
                </span>
                <span class="flora-settings__theme-preview-main">
                    <span class="flora-settings__theme-preview-bubble"></span>
                    <span class="flora-settings__theme-preview-bubble flora-settings__theme-preview-bubble--right"></span>
                    <span class="flora-settings__theme-preview-bubble flora-settings__theme-preview-bubble--short"></span>
                </span>
            </span>
            <span class="flora-settings__preview-card-text">
                <span class="flora-settings__preview-card-title">{label}</span>
                <span class="flora-settings__preview-card-desc">{desc}</span>
            </span>
        </button>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_anim_card(kind: &str, label: &str, desc: &str, active: bool) -> AnyView {
    let dot_class = format!("flora-settings__anim-dot flora-settings__anim-dot--{kind}");
    let card_class = if active {
        "flora-settings__preview-card flora-settings__preview-card--active"
    } else {
        "flora-settings__preview-card"
    };
    let label = label.to_string();
    let desc = desc.to_string();
    view! {
        <button type="button" class=card_class>
            <span class="flora-settings__anim-preview">
                <span class=dot_class></span>
            </span>
            <span class="flora-settings__preview-card-text">
                <span class="flora-settings__preview-card-title">{label}</span>
                <span class="flora-settings__preview-card-desc">{desc}</span>
            </span>
        </button>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_customization_panel() -> AnyView {
    view! {
        <div class="flora-settings__block">
            <h3 class="flora-settings__section-title">"Тема оформления"</h3>
            <div class="flora-settings__cards">
                {settings_theme_card(
                    "dark",
                    "Тёмная",
                    "Нейтральный чёрный и холодное серебро",
                    true,
                )}
                {settings_theme_card(
                    "light",
                    "Светлая",
                    "Светлый холст и чернила",
                    false,
                )}
                {settings_theme_card(
                    "flora",
                    "Flora (старая)",
                    "Зелёный акцент прежней Flora",
                    false,
                )}
            </div>
        </div>
        <div class="flora-settings__block">
            <div class="flora-settings__block-header">
                <h3 class="flora-settings__section-title">"Анимации и эффекты"</h3>
                <div class="flora-settings__header-toggle">
                    <span class="flora-settings__toggle-label">"Включить анимации"</span>
                    {settings_toggle(true)}
                </div>
            </div>
            <div class="flora-settings__cards">
                {settings_anim_card(
                    "smooth",
                    "Плавные",
                    "Мягкие и естественные переходы",
                    true,
                )}
                {settings_anim_card(
                    "fast",
                    "Динамичные",
                    "Быстрые и резкие анимации",
                    false,
                )}
                {settings_anim_card(
                    "reduced",
                    "Минимальные",
                    "Только необходимые эффекты (fade)",
                    false,
                )}
            </div>
            <div class="flora-settings__card flora-settings__card--spaced">
                <div class="flora-settings__card-info">
                    <p class="flora-settings__card-title">"Размытие фона (Blur)"</p>
                    <p class="flora-settings__card-desc">
                        "Эффект матового стекла под меню и шапками"
                    </p>
                </div>
                {settings_toggle(true)}
            </div>
        </div>
    }
    .into_any()
}

/// The disable section keeps the real disable form and carries the static
/// danger block, so the security tab reads: login data, enable, disable, delete.
#[cfg(feature = "leptos-ssr")]
fn settings_disable_section(
    action: &str,
    csrf_token: &str,
    disable: SettingsForm,
    delete: SettingsForm,
) -> AnyView {
    let deletion = settings_delete_section(action, csrf_token, delete);
    settings_form_view(
        "disable",
        disable,
        csrf_token,
        action,
        "flora-trellis-web-settings-disable",
        vec![deletion],
    )
}

/// Form controls of one functional settings form (hidden shell fields, declared
/// fields in render order and the submit button).
#[cfg(feature = "leptos-ssr")]
fn settings_form(form: SettingsForm, csrf_token: &str, action: &str) -> AnyView {
    let SettingsForm {
        legend,
        form_id,
        form_token,
        fields,
        submit_label,
        flow_token,
    } = form;
    let mut form_children: Vec<AnyView> = vec![
        view! { <HiddenInput name="__flora_form_id" value=form_id.clone()/> }.into_any(),
        view! { <HiddenInput name="__flora_form_token" value=form_token/> }.into_any(),
        view! { <HiddenInput name="__flora_csrf" value=csrf_token.to_string()/> }.into_any(),
        // Must stay empty; the shell rejects a filled honeypot (P0-D11).
        view! { <HiddenInput name="__flora_website" value=""/> }.into_any(),
    ];
    if let Some(flow) = flow_token {
        form_children.push(view! { <HiddenInput name="flow_token" value=flow/> }.into_any());
    }
    for field in fields {
        let SettingsField {
            name,
            label,
            kind,
            hint,
            autocomplete,
        } = field;
        let id = format!("{form_id}-{name}");
        let input = match kind {
            SettingsFieldKind::Password => view! {
                <Field
                    id=id
                    name=name
                    label=label
                    kind=InputType::Password
                    hint=hint
                    required=true
                    autocomplete=autocomplete
                />
            }
            .into_any(),
            SettingsFieldKind::Email => view! {
                <Field
                    id=id
                    name=name
                    label=label
                    kind=InputType::Email
                    hint=hint
                    required=true
                    autocomplete=autocomplete
                />
            }
            .into_any(),
            SettingsFieldKind::Text => view! {
                <Field
                    id=id
                    name=name
                    label=label
                    hint=hint
                    required=true
                    autocomplete=autocomplete
                />
            }
            .into_any(),
            SettingsFieldKind::Checkbox => view! {
                <label class="flora-settings__checkbox-wrap">
                    <input
                        type="checkbox"
                        name=name
                        value="1"
                        class="flora-settings__checkbox"
                        required=true
                    />
                    <span>{label}</span>
                </label>
            }
            .into_any(),
        };
        form_children.push(input);
    }
    form_children
        .push(view! { <Button label=submit_label button_type=ButtonType::Submit/> }.into_any());
    view! {
        <Form action=action.to_string() method=FormMethod::Post aria_label=Some(legend)>
            {form_children}
        </Form>
    }
    .into_any()
}

/// One settings `<section>`: legend, form and any trailing section content.
///
/// `box_class` is the generated trellis box of a declared section; the
/// enrolment's confirmation form passes an empty class because it is not a
/// surface box and lives inside the setup section.
#[cfg(feature = "leptos-ssr")]
fn settings_form_view(
    key: &str,
    form: SettingsForm,
    csrf_token: &str,
    action: &str,
    box_class: &str,
    trailing: Vec<AnyView>,
) -> AnyView {
    let legend = form.legend.clone();
    let form_view = settings_form(form, csrf_token, action);
    let section_id = hydration::item_node("settings-form", key).dom_attr();
    let class = if box_class.is_empty() {
        "flora-settings__section".to_string()
    } else {
        format!("flora-settings__section {box_class}")
    };
    view! {
        <section class=class data-flora-id=section_id>
            <Text content=legend heading=Some(Heading::H3) class="flora-settings__section-title"/>
            {form_view}
            {trailing}
        </section>
    }
    .into_any()
}

fn people_children(route_key: &str, people: PeopleContent, csrf_token: &str) -> Vec<AnyView> {
    let PeopleContent {
        heading: _,
        intro: _,
        search_label,
        search_hint: _,
        submit_label,
        clear_label,
        query,
        found: _,
        results_label,
        empty,
        people,
        active_tab,
        recommended_href,
        followers_href,
        following_href,
    } = people;
    let field_node = hydration::item_node("people-search", route_key);
    let field_id = field_node.dom_attr();
    let has_query = query.is_some();
    // The clear link is conditional, so it lives inside the search form instead
    // of being a direct child of `<main>`: a missing box would shift the layout.
    let clear = has_query.then(|| {
        let clear_id = hydration::link_node("people-clear", PEOPLE_HREF).dom_attr();
        view! {
            <p class="flora-people__clear">
                <a class="flora-nav-link" href=PEOPLE_HREF data-flora-id=clear_id>{clear_label}</a>
            </p>
        }
        .into_any()
    });
    let submit = has_query.then(|| {
        view! {
            <button
                type="submit"
                class="flora-people__search-submit"
                aria-label=submit_label
            >
                <svg
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="2"
                    aria-hidden="true"
                >
                    <path d="M22 2L11 13"/>
                    <path d="M22 2L15 22L11 13L2 9L22 2Z"/>
                </svg>
            </button>
        }
        .into_any()
    });
    let tabs = (!has_query).then(|| {
        let recommended_class = if active_tab == PeopleTabSource::Recommended {
            "flora-people__tab flora-people__tab--active"
        } else {
            "flora-people__tab"
        };
        let followers_class = if active_tab == PeopleTabSource::Followers {
            "flora-people__tab flora-people__tab--active"
        } else {
            "flora-people__tab"
        };
        let following_class = if active_tab == PeopleTabSource::Following {
            "flora-people__tab flora-people__tab--active"
        } else {
            "flora-people__tab"
        };
        let recommended_current = (active_tab == PeopleTabSource::Recommended).then_some("page");
        let followers_current = (active_tab == PeopleTabSource::Followers).then_some("page");
        let following_current = (active_tab == PeopleTabSource::Following).then_some("page");
        view! {
            <div class="flora-people__filters">
                <div class="flora-people__tabs-wrap">
                    <div class="flora-people__tabs">
                        <a
                            class=recommended_class
                            href=recommended_href
                            aria-current=recommended_current
                        >
                            <span class="flora-people__tab-label">"Рекомендации"</span>
                        </a>
                        <a
                            class=followers_class
                            href=followers_href
                            aria-current=followers_current
                        >
                            <span class="flora-people__tab-label">"Подписчики"</span>
                        </a>
                        <a
                            class=following_class
                            href=following_href
                            aria-current=following_current
                        >
                            <span class="flora-people__tab-label">"Подписки"</span>
                        </a>
                    </div>
                </div>
            </div>
        }
        .into_any()
    });
    let mut children = vec![
        view! {
            <div class="flora-people__top">
                <div class="flora-trellis-web-people-search">
                    <Form action=PEOPLE_HREF method=FormMethod::Get>
                        <div class="flora-people__search-box">
                            <svg
                                class="flora-people__search-icon"
                                viewBox="0 0 24 24"
                                fill="currentColor"
                                aria-hidden="true"
                            >
                                <path d="M15.5 14h-.79l-.28-.27C15.41 12.59 16 11.11 16 9.5 16 5.91 13.09 3 9.5 3S3 5.91 3 9.5 5.91 16 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z"/>
                            </svg>
                            <div class="flora-ui-field" data-flora-id=field_id>
                                <input
                                    class="flora-ui-input"
                                    id="people-q"
                                    name="q"
                                    type="text"
                                    value=query
                                    placeholder="Поиск по имени или нику"
                                    aria-label=search_label
                                />
                            </div>
                            {submit}
                            {clear}
                        </div>
                    </Form>
                </div>
                {tabs}
            </div>
        }
        .into_any(),
    ];
    // The conditional empty state shares one wrapper so it never becomes a
    // direct grid child of `<main>`.
    if let Some(empty) = empty {
        children.push(
            view! {
                <div class="flora-trellis-web-people-summary">
                    <EmptyState title=empty/>
                </div>
            }
            .into_any(),
        );
    }
    if !people.is_empty() {
        let items: Vec<AnyView> = people
            .into_iter()
            .map(|person| person_card(person, csrf_token))
            .collect();
        let list_id = hydration::list_node(route_key, "people");
        children.push(
            view! {
                <List
                    class="flora-people__list flora-trellis-web-people-list"
                    aria_label=Some(results_label)
                    node_id=Some(list_id)
                >
                    {items}
                </List>
            }
            .into_any(),
        );
    }
    children
}

/// First letter of the first word plus the first letter of the second word
/// (a single-word name keeps one initial).

/// Two letters for the avatar, mirroring `profileInitials(displayName, username)`:
/// the first two characters of the display name, falling back to the username
/// when the name is shorter than two characters.
fn profile_initials(name: &str, handle: &str) -> String {
    let display = name.trim();
    let display_chars: Vec<char> = display.chars().collect();
    let username = handle.trim().trim_start_matches('@');
    let user_chars: Vec<char> = if username == "…" {
        Vec::new()
    } else {
        username.chars().collect()
    };
    if display_chars.len() >= 2 {
        return display_chars[..2].iter().collect::<String>().to_uppercase();
    }
    if display_chars.len() == 1 {
        let first = display_chars[0].to_uppercase().to_string();
        let second = user_chars
            .first()
            .map_or_else(|| "?".to_string(), |ch| ch.to_uppercase().to_string());
        return format!("{first}{second}");
    }
    if user_chars.len() >= 2 {
        return user_chars[..2].iter().collect::<String>().to_uppercase();
    }
    if user_chars.len() == 1 {
        return format!("{}?", user_chars[0].to_uppercase().to_string());
    }
    "?".to_string()
}

fn person_card(person: PersonCard, csrf_token: &str) -> AnyView {
    let PersonCard {
        user_uuid,
        dismissible,
        name,
        handle,
        bio,
        avatar_url,
        is_online,
        followers_label,
        is_following,
        account_blocked,
        href,
        open_label,
        follow_label,
        unfollow_label,
        message_label,
        message_href,
    } = person;
    let username = handle.trim_start_matches('@').to_string();
    let follow_enabled = !csrf_token.is_empty() && !username.is_empty();
    let follow_attr = follow_enabled.then(|| username.clone());
    let csrf_attr = follow_enabled.then(|| csrf_token.to_string());
    let dismiss_enabled = !csrf_token.is_empty() && !user_uuid.is_empty();
    let dismiss_attr = dismiss_enabled.then(|| user_uuid.clone());
    let dismiss_csrf_attr = dismiss_enabled.then(|| csrf_token.to_string());
    let label_follow = (!follow_label.is_empty()).then(|| follow_label.clone());
    let label_unfollow = (!unfollow_label.is_empty()).then(|| unfollow_label.clone());
    let item_id = hydration::item_node("person", &handle).dom_attr();
    let link_id = hydration::link_node_scoped("person-profile", &href, &handle).dom_attr();
    let initials = profile_initials(&name, &handle);
    let online_class = if is_online && !account_blocked {
        "flora-people__online-badge flora-people__online-badge--visible"
    } else {
        "flora-people__online-badge"
    };
    let followers = if followers_label.trim().is_empty() {
        None
    } else {
        let (count, word) = followers_label
            .trim()
            .split_once(' ')
            .unwrap_or((followers_label.trim(), ""));
        let count = count.to_string();
        let word = word.to_string();
        Some(
            view! {
                <p class="flora-people__followers">
                    <strong>{count}</strong>
                    <span>{word}</span>
                </p>
            }
            .into_any(),
        )
    };
    let bio = (!bio.trim().is_empty())
        .then(|| view! { <p class="flora-post__excerpt">{bio}</p> }.into_any());
    let mut action_items: Vec<AnyView> = Vec::new();
    if is_following {
        if !unfollow_label.is_empty() {
            let label = unfollow_label.clone();
            action_items.push(
                view! {
                    <button
                        type="button"
                        class="flora-people__action flora-people__action--icon"
                        aria-label=label
                        aria-pressed="true"
                        data-flora-follow=follow_attr.clone()
                        data-flora-following=follow_enabled.then_some("true")
                        data-flora-follow-icon=follow_enabled.then_some("true")
                        data-flora-csrf=csrf_attr.clone()
                        data-flora-label-follow=label_follow.clone()
                        data-flora-label-unfollow=label_unfollow.clone()
                    >
                        <svg
                            viewBox="0 0 24 24"
                            fill="none"
                            stroke="currentColor"
                            stroke-width="1.5"
                            aria-hidden="true"
                        >
                            <path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" stroke-linecap="round" stroke-linejoin="round"/>
                            <circle cx="9" cy="7" r="4" stroke-linecap="round" stroke-linejoin="round"/>
                            <path d="M22 11 18 7M18 11l4-4" stroke-linecap="round" stroke-linejoin="round"/>
                        </svg>
                    </button>
                }
                .into_any(),
            );
        }
        if !message_label.is_empty() {
            let message = match message_href {
                Some(href) => view! {
                    <a class="flora-people__action" href=href>{message_label}</a>
                }
                .into_any(),
                None => view! {
                    <button type="button" class="flora-people__action">{message_label}</button>
                }
                .into_any(),
            };
            action_items.push(message);
        }
    } else if !follow_label.is_empty() {
        let dismiss_label = format!("Не интересно: {name}");
        if dismissible {
            action_items.push(
                view! {
                    <button
                        type="button"
                        class="flora-people__action flora-people__action--icon"
                        title="Не интересно"
                        aria-label=dismiss_label
                        data-flora-dismiss=dismiss_attr
                        data-flora-csrf=dismiss_csrf_attr
                    >
                        <svg
                            viewBox="0 0 24 24"
                            fill="none"
                            stroke="currentColor"
                            stroke-width="1.5"
                            aria-hidden="true"
                        >
                            <path d="M18 6 6 18M6 6l12 12" stroke-linecap="round"/>
                        </svg>
                    </button>
                }
                .into_any(),
            );
        }
        action_items.push(
            view! {
                <button
                    type="button"
                    class="flora-people__action"
                    aria-pressed="false"
                    data-flora-follow=follow_attr
                    data-flora-following=follow_enabled.then_some("false")
                    data-flora-csrf=csrf_attr
                    data-flora-label-follow=label_follow
                    data-flora-label-unfollow=label_unfollow
                >{follow_label}</button>
            }
            .into_any(),
        );
    }
    let actions = (!action_items.is_empty())
        .then(|| view! { <div class="flora-people__actions">{action_items}</div> }.into_any());
    view! {
        <li class="flora-trellis-web-people-person" data-flora-id=item_id>
            <div class="flora-people__row">
                <a
                    class="flora-people__main"
                    href=href
                    data-flora-id=link_id
                    aria-label=open_label
                >
                    <span class="flora-people__avatar-wrap">
                        <Avatar
                            display_name=name.clone()
                            image_url=avatar_url
                            initials=Some(initials)
                            size=AvatarSize::Small
                        />
                        <span class=online_class aria-hidden="true"></span>
                    </span>
                    <div class="flora-people__body">
                        <div class="flora-people__primary">
                            <h2 class="flora-post__title">{name}</h2>
                            <p class="flora-post__meta">{handle}</p>
                        </div>
                        {followers}
                        {bio}
                    </div>
                </a>
                {actions}
            </div>
        </li>
    }
    .into_any()
}

/// Decorative row icon matching the notification kind; the row text carries
/// the meaning, so the icon stays hidden from assistive technology.
fn notification_icon(kind: NotificationKind) -> AnyView {
    match kind {
        NotificationKind::Like => view! {
            <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                <path d="M12 21.35l-1.45-1.32C5.4 15.36 2 12.28 2 8.5 2 5.42 4.42 3 7.5 3c1.74 0 3.41.81 4.5 2.09C13.09 3.81 14.76 3 16.5 3 19.58 3 22 5.42 22 8.5c0 3.78-3.4 6.86-8.55 11.54L12 21.35z"/>
            </svg>
        }
        .into_any(),
        NotificationKind::Reply => view! {
            <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                <path d="M10 9V5l-7 7 7 7v-4.1c5 0 8.5 1.6 11 5.1-1.5-1.4-3-1.9-4.3-1.9-1.1 0-2 .2-2.7.6V17c-1.2-.8-2.5-1.2-3.8-1.2-3.4 0-6.2 2.8-6.2 6.2 0 1.2.3 2.3.9 3.3L5 17.4c-.6-1.1-.9-2.3-.9-3.6 0-4 3.2-7.2 7.2-7.2 1.9 0 3.6.7 4.9 1.9l.9-.9z"/>
            </svg>
        }
        .into_any(),
        NotificationKind::Developer => view! {
            <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                <path d="M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm-1 17.93c-3.95-.49-7-3.85-7-7.93 0-.62.08-1.21.21-1.79L9 15v1c0 1.1.9 2 2 2v1.93zm6.9-2.54c-.26-.81-1-1.39-1.9-1.39h-1v-3c0-.55-.45-1-1-1H8v-2h2c.55 0 1-.45 1-1V7h2c1.1 0 2-.9 2-2v-.41c2.93 1.19 5 4.06 5 7.41 0 2.08-.8 3.97-2.1 5.39z"/>
            </svg>
        }
        .into_any(),
        NotificationKind::Default => view! {
            <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                <path d="M12 22c1.1 0 2-.9 2-2h-4c0 1.1.89 2 2 2zm6-6v-5c0-3.07-1.64-5.64-4.5-6.32V4c0-.83-.67-1.5-1.5-1.5s-1.5.67-1.5 1.5v.68C7.63 5.36 6 7.92 6 11v5l-2 2v1h16v-1l-2-2z"/>
            </svg>
        }
        .into_any(),
    }
}

fn notifications_children(_route_key: &str, notifications: NotificationsContent) -> Vec<AnyView> {
    let NotificationsContent {
        list_label,
        empty_label,
        unread_count,
        unread_label,
        unread_template,
        refresh_error,
        csrf_token,
        items,
    } = notifications;
    let is_empty = items.is_empty();
    let rows: Vec<AnyView> = items
        .into_iter()
        .map(|item| {
            let unread = if item.unread { "true" } else { "false" };
            let icon_class = format!(
                "flora-notifications__icon flora-notifications__icon--{}",
                item.kind.modifier()
            );
            let icon = notification_icon(item.kind);
            view! {
                <li class="flora-notifications__item flora-trellis-web-notifications-notification"
                    data-flora-notification=item.uuid
                    data-flora-unread=unread
                    data-flora-created-at=item.created_at>
                    <span class=icon_class aria-hidden="true">{icon}</span>
                    <div class="flora-notifications__body">
                        <p class="flora-notifications__text">{item.text}</p>
                        <span class="flora-notifications__time" data-flora-time="true"></span>
                    </div>
                </li>
            }
            .into_any()
        })
        .collect();
    // The live refresh replaces this list's children in place; the ids and the
    // row attributes are its only contract with the SSR markup.
    vec![
        view! {
            <div class="flora-notifications__scroll" id="central-scroll-notifications">
                <div class="flora-notifications__topBlock">
                    <div class="flora-notifications__topInner">
                        <div class="flora-notifications__searchHeader">
                            <div class="flora-notifications__searchWrap">
                                <div class="flora-notifications__searchBox">
                                    <svg class="flora-notifications__searchIcon" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                                        <path d="M15.5 14h-.79l-.28-.27C15.41 12.59 16 11.11 16 9.5 16 5.91 13.09 3 9.5 3S3 5.91 3 9.5 5.91 16 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z"/>
                                    </svg>
                                    <input
                                        class="flora-notifications__searchInput"
                                        type="text"
                                        placeholder="Поиск по уведомлениям"
                                    />
                                </div>
                            </div>
                        </div>
                        <div class="flora-notifications__filtersBlock">
                            <div class="flora-notifications__tabsWrap" id="notifications-tabs-wrap">
                                <div class="flora-notifications__tabs">
                                    <button type="button" class="flora-notifications__tab flora-type-15 flora-notifications__tab--active" data-flora-tab="all" aria-pressed="true">
                                        <span class="flora-notifications__tabLabel">"Все"</span>
                                    </button>
                                    <button type="button" class="flora-notifications__tab flora-type-15" data-flora-tab="social" aria-pressed="false">
                                        <span class="flora-notifications__tabLabel">"Социальные"</span>
                                    </button>
                                    <button type="button" class="flora-notifications__tab flora-type-15" data-flora-tab="developer" aria-pressed="false">
                                        <span class="flora-notifications__tabLabel">"От разработчика"</span>
                                    </button>
                                </div>
                                <div class="flora-notifications__tabIndicator" aria-hidden="true"></div>
                            </div>
                            <button type="button" class="flora-notifications__clearBtn" aria-label="Стереть уведомления">
                                "Стереть уведомления"
                                <svg class="flora-notifications__clearBtnIcon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
                                    <path d="M18 6L6 18M6 6l12 12"/>
                                </svg>
                            </button>
                        </div>
                    </div>
                </div>
                <div class="flora-notifications__listSection">
                    <div class="flora-notifications__listContent">
                        <p
                            id=NOTIFICATIONS_UNREAD_ID
                            class="flora-notifications__unread flora-trellis-web-notifications-unread"
                            data-flora-unread-template=unread_template
                            hidden=unread_count == 0
                        >
                            {unread_label}
                        </p>
                        <ul
                            id=NOTIFICATIONS_LIST_ID
                            class="flora-notifications__list flora-trellis-web-notifications-list"
                            aria-label=list_label
                            aria-live="polite"
                            data-flora-label-error=refresh_error
                            data-flora-csrf=csrf_token
                        >
                            {rows}
                        </ul>
                        <p id=NOTIFICATIONS_EMPTY_ID class="flora-notifications__empty" hidden=!is_empty>
                            {empty_label}
                        </p>
                        <p
                            id=NOTIFICATIONS_STATUS_ID
                            class="flora-notifications__status"
                            role="status"
                            hidden=true
                        ></p>
                    </div>
                </div>
            </div>
        }
        .into_any(),
    ]
}

/// Rules page H1: the shared title plus its generated trellis box class.
fn rules_heading(content: String) -> AnyView {
    view! {
        <Text
            content=content
            heading=Some(Heading::H1)
            class="flora-page__title flora-trellis-web-rules-title"
        />
    }
    .into_any()
}

/// Escapes a text segment for `inner_html` composition (mirrors React text nodes).
fn escape_html_segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\u{00A0}' => out.push_str("&nbsp;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Joins segments with the empty bogus comment `<!>`: the HTML parser turns it
/// into an empty comment node, matching React's `<!-- -->` text-node split
/// without passing `<!--` through `flora_shell::render::check_body`.
fn split_html_with_markers(segments: &[&str]) -> String {
    segments
        .iter()
        .map(|segment| escape_html_segment(segment))
        .collect::<Vec<_>>()
        .join("<!>")
}

/// Mirrors the JSX split of the primary version line:
/// `Версия {version}` / ` · {date}` / ` · {size}`.
fn download_meta_html(meta: &str, version: &str) -> String {
    let prefix = format!("Версия {version}");
    let Some(rest) = meta.strip_prefix(&prefix) else {
        return escape_html_segment(meta);
    };
    let mut segments: Vec<String> = vec!["Версия ".to_string(), version.to_string()];
    for part in rest.split(" · ").filter(|part| !part.is_empty()) {
        segments.push(format!(" · {part}"));
    }
    let refs: Vec<&str> = segments.iter().map(String::as_str).collect();
    split_html_with_markers(&refs)
}

/// Rules page intro: the shared intro plus its generated trellis box class.
fn rules_intro(content: String) -> AnyView {
    let parts: Vec<&str> = content.split(FLORA_TITLE_SEPARATOR).collect();
    let mut segments: Vec<&str> = Vec::with_capacity(parts.len());
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            segments.push(FLORA_TITLE_SEPARATOR);
        }
        segments.push(part);
    }
    let inner = split_html_with_markers(&segments);
    view! {
        <p
            class="flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-rules-intro"
            inner_html=inner
        ></p>
    }
    .into_any()
}

fn rules_children(route_key: &str, rules: RulesContent) -> Vec<AnyView> {
    let RulesContent {
        heading: heading_text,
        intro: intro_text,
        rules,
        footer_note,
    } = rules;
    let items: Vec<AnyView> = rules
        .into_iter()
        .enumerate()
        .map(|(index, rule)| {
            let item_id = hydration::item_node("rule", &index.to_string()).dom_attr();
            let index_label = format!("{:02}", index + 1);
            let paragraphs: Vec<AnyView> = rule
                .paragraphs
                .into_iter()
                .map(|paragraph| {
                    view! { <p class="flora-rules__item-body">{paragraph}</p> }.into_any()
                })
                .collect();
            view! {
                <li class="flora-trellis-web-rules-rule" data-flora-id=item_id>
                    <span class="flora-rules__item-index" aria-hidden="true">{index_label}</span>
                    <div class="flora-rules__item-content">
                        <h2 class="flora-rules__item-title">{rule.title}</h2>
                        {paragraphs}
                    </div>
                </li>
            }
            .into_any()
        })
        .collect();
    let list_id = hydration::list_node(route_key, "rules");
    let hero_heading = rules_heading(heading_text);
    let hero_intro = rules_intro(intro_text);
    vec![
        view! {
            <div class="flora-rules__hero">{hero_heading} {hero_intro}</div>
        }
        .into_any(),
        view! {
            <List
                kind=ListKind::Ordered
                class="flora-rules__list flora-trellis-web-rules-list"
                node_id=Some(list_id)
            >
                {items}
            </List>
        }
        .into_any(),
        view! { <p class="flora-rules__footer-note">{footer_note}</p> }.into_any(),
    ]
}

/// Download page H1: the shared title plus its generated trellis box class.
fn download_heading(content: String) -> AnyView {
    view! {
        <Text
            content=content
            heading=Some(Heading::H1)
            class="flora-page__title flora-trellis-web-download-title"
        />
    }
    .into_any()
}

/// Download page intro: the shared intro plus its generated trellis box class.
fn download_intro(content: String) -> AnyView {
    view! {
        <Text
            content=content
            tone=TextTone::Secondary
            class="flora-page__intro flora-trellis-web-download-intro"
        />
    }
    .into_any()
}

/// Download page body: the primary CTA, its version meta and the older rows,
/// or the channel-empty paragraph when the catalog has no releases.
///
/// The source groups the CTA and meta in `section[aria-label]` and the heading
/// and list in `section[aria-labelledby]`; the older-versions section is
/// omitted when there are no older releases.
fn download_children(route_key: &str, download: DownloadContent) -> Vec<AnyView> {
    let DownloadContent {
        heading: heading_text,
        intro: intro_text,
        primary_label,
        latest,
        empty,
        older_heading,
        download_label,
        older,
    } = download;
    let hero_heading = download_heading(heading_text);
    let hero_intro = download_intro(intro_text);
    let mut children: Vec<AnyView> = vec![
        view! {
            <div class="flora-download__hero">{hero_heading} {hero_intro}</div>
        }
        .into_any(),
    ];
    if let Some(empty) = empty {
        let message = empty.message;
        let link_label = empty.link_label;
        let link_href = empty.link_href;
        children.push(
            view! {
                <p class="flora-download__empty">
                    {message}
                    " "
                    <a href=link_href rel="noopener noreferrer">{link_label}</a>
                    "."
                </p>
            }
            .into_any(),
        );
        return children;
    }
    let cta_label = primary_label.clone();
    let meta_html = download_meta_html(&latest.meta, &latest.version);
    children.push(
        view! {
            <section class="flora-download__primary" aria-label=primary_label>
                <a
                    class="flora-download__cta flora-trellis-web-download-cta"
                    href=latest.apk_url
                    rel="noopener noreferrer"
                >
                    <svg
                        class="flora-download__cta-icon"
                        viewBox="0 0 24 24"
                        fill="currentColor"
                        aria-hidden="true"
                    >
                        <path d="M17.6 9.48 19.44 6.3a.55.55 0 0 0-.95-.55l-1.88 3.26A11.3 11.3 0 0 0 12 8.4c-1.64 0-3.18.37-4.61 1.01L5.51 5.75a.55.55 0 1 0-.95.55L6.4 9.48C3.94 11.02 2.4 13.5 2.4 16.4v.4c0 .66.54 1.2 1.2 1.2h16.8c.66 0 1.2-.54 1.2-1.2v-.4c0-2.9-1.54-5.38-4-6.92ZM8.1 14.2a.9.9 0 1 1 0-1.8.9.9 0 0 1 0 1.8Zm7.8 0a.9.9 0 1 1 0-1.8.9.9 0 0 1 0 1.8Z"/>
                    </svg>
                    {cta_label}
                </a>
                <p
                    class="flora-download__meta flora-trellis-web-download-meta"
                    inner_html=meta_html
                ></p>
            </section>
        }
        .into_any(),
    );
    if older.is_empty() {
        return children;
    }
    let rows: Vec<AnyView> = older
        .into_iter()
        .map(|release| {
            let item_id = hydration::item_node("download-version", &release.version).dom_attr();
            let link_id =
                hydration::link_node_scoped("download-apk", &release.apk_url, &release.version)
                    .dom_attr();
            let label = download_label.clone();
            view! {
                <li
                    class="flora-download__row flora-trellis-web-download-version"
                    data-flora-id=item_id
                >
                    <div class="flora-download__row-main">
                        <span class="flora-download__row-version">{release.version}</span>
                        <span class="flora-download__row-meta">{release.meta}</span>
                    </div>
                    <a
                        class="flora-download__row-link"
                        href=release.apk_url
                        rel="noopener noreferrer"
                        data-flora-id=link_id
                    >
                        {label}
                    </a>
                </li>
            }
            .into_any()
        })
        .collect();
    let list_id = hydration::list_node(route_key, "download").dom_attr();
    children.push(
        view! {
            <section class="flora-download__versions" aria-labelledby="other-versions-heading">
                <h2
                    id="other-versions-heading"
                    class="flora-download__versions-heading flora-trellis-web-download-versions_heading"
                >
                    {older_heading}
                </h2>
                <ul
                    class="flora-download__list flora-trellis-web-download-versions_list"
                    data-flora-id=list_id
                >
                    {rows}
                </ul>
            </section>
        }
        .into_any(),
    );
    children
}

#[cfg(feature = "leptos-ssr")]
fn compose_children(compose: ComposeContent) -> Vec<AnyView> {
    let ComposeContent {
        surface,
        heading: _,
        intro: _,
        label,
        hint: _,
        submit_label,
        cancel_label: _,
        display_name,
        handle,
        avatar_url,
        avatar_initials,
        save_label,
        max_length,
        value,
        error,
        action,
        form_id,
        form_token,
        csrf_token,
        mode,
    } = compose;
    let surface = surface.as_str();
    let form_label = label.clone();
    let textarea_label = label;
    let form_class = format!("flora-trellis-web-{surface}-form");
    // The SSR composer is a static visual shell of the Next page: the mode tab,
    // drafts sidebar and action buttons are inert, while the submit button keeps
    // the real POST form contract.
    let body_placeholder = "Вчера в Краснодарском крае...";
    let clear_disabled = value.is_empty();
    let save_disabled = value.trim().is_empty();
    let max_length = max_length.to_string();
    let textarea_class = if error.is_some() {
        "flora-ui-input flora-ui-textarea flora-ui-input--invalid"
    } else {
        "flora-ui-input flora-ui-textarea"
    };
    let aria_invalid = error.as_ref().map(|_| "true");
    let described_by = error.as_ref().map(|_| "compose-content-error");
    let error_view = error.map(|message| {
        view! {
            <p class="composePublishError" id="compose-content-error" role="alert">
                {message}
            </p>
        }
    });
    let avatar_view = match avatar_url {
        Some(src) => {
            view! { <img class="composeAvatarImage" src=src alt="" loading="lazy"/> }.into_any()
        }
        None => view! { <span class="composeAvatarInitials">{avatar_initials}</span> }.into_any(),
    };
    let mode_input = (!mode.is_empty()).then(|| view! { <HiddenInput name="mode" value=mode/> });
    vec![
        // The wrapper owns the generated form box. Field errors render inside
        // the body stack, so the conditional error state never becomes a direct
        // grid child of `<main>` and never shifts the declared rectangle.
        view! {
            <div class=form_class>
                <Form action=action method=FormMethod::Post aria_label=Some(form_label)>
                    <HiddenInput name="__flora_form_id" value=form_id/>
                    <HiddenInput name="__flora_form_token" value=form_token/>
                    <HiddenInput name="__flora_csrf" value=csrf_token/>
                    <HiddenInput name="__flora_website" value=""/>
                    {mode_input}
                    <div class="composeTopBlock">
                        <div class="composeTopBlockInner">
                            <div class="composeSearchHeader">
                                <div class="composeSearchWrap">
                                    <div class="composeSearchBox">
                                        <svg
                                            class="composeSearchIcon"
                                            viewBox="0 0 24 24"
                                            fill="currentColor"
                                            aria-hidden="true"
                                        >
                                            <path d="M15.5 14h-.79l-.28-.27C15.41 12.59 16 11.11 16 9.5 16 5.91 13.09 3 9.5 3S3 5.91 3 9.5 5.91 16 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z"/>
                                        </svg>
                                        <input
                                            class="composeSearchInput"
                                            type="text"
                                            placeholder="Поиск по тексту"
                                            aria-label="Поиск по тексту"
                                            readonly=true
                                        />
                                    </div>
                                </div>
                            </div>
                            <div class="composeTabsBlock">
                                <div class="composeTabsWrap">
                                    <div
                                        class="composeTabs"
                                        role="tablist"
                                        aria-label="Режимы публикации"
                                    >
                                        <button
                                            type="button"
                                            role="tab"
                                            aria-selected="true"
                                            class="composeTab flora-type-15 composeTabActive"
                                        >
                                            <span class="composeTabLabel">{display_name.clone()}</span>
                                        </button>
                                    </div>
                                    <div class="composeTabIndicator" aria-hidden="true"></div>
                                </div>
                            </div>
                        </div>
                    </div>
                    <div class="flora-compose__layout">
                        <div class="composeMainColumn">
                            <div class="composeScroll">
                                <div class="flora-compose__editor">
                                    <div class="composeDraftScope composeDraftScopeIn">
                                        <span class="composeAvatar" aria-hidden="true">
                                            {avatar_view}
                                        </span>
                                        <header class="composeHeader">
                                            <div class="composeIdentity">
                                                <span class="composeDisplayName flora-type-15">
                                                    {display_name.clone()}
                                                </span>
                                                <span class="composeHandle flora-type-15">
                                                    {handle.clone()}
                                                </span>
                                            </div>
                                        </header>
                                        <div class="composeBody">
                                            <div class="composeBodyStack">
                                                {error_view}
                                                <div class="composeFieldWrap">
                                                    <textarea
                                                        class=textarea_class
                                                        id="compose-content"
                                                        name="content"
                                                        rows="1"
                                                        required=true
                                                        placeholder=body_placeholder
                                                        maxlength=max_length
                                                        spellcheck="false"
                                                        aria-label=textarea_label
                                                        aria-invalid=aria_invalid
                                                        aria-describedby=described_by
                                                    >{value}</textarea>
                                                </div>
                                                <hr class="composeFieldDivider" aria-hidden="true"/>
                                                <div class="composeActions">
                                                    <button
                                                        type="button"
                                                        class="composeClearAllBtn"
                                                        disabled=clear_disabled
                                                        aria-label="Стереть все"
                                                    >
                                                        "Стереть все"
                                                        <svg
                                                            class="composeClearAllBtnIcon"
                                                            viewBox="0 0 24 24"
                                                            fill="none"
                                                            stroke="currentColor"
                                                            stroke-width="2"
                                                            stroke-linecap="round"
                                                            aria-hidden="true"
                                                        >
                                                            <path d="M18 6L6 18M6 6l12 12"/>
                                                        </svg>
                                                    </button>
                                                    <div class="composeActionsTrailing">
                                                        <div class="composeActionsLeading">
                                                            <button
                                                                type="button"
                                                                class="composeToolBtn composeToolBtnAttach"
                                                                aria-label="Стикеры и эмодзи"
                                                                title="Стикеры и эмодзи"
                                                                aria-controls="compose-sticker-panel"
                                                                aria-expanded="false"
                                                            >
                                                                <svg
                                                                    class="composeEmojiStickerIcon"
                                                                    viewBox="0 0 24 24"
                                                                    fill="none"
                                                                    aria-hidden="true"
                                                                >
                                                                    <path
                                                                        d="M12 20.2a8.2 8.2 0 1 0 0-16.4 8.2 8.2 0 0 0 0 16.4Z"
                                                                        stroke="currentColor"
                                                                        stroke-width="1.55"
                                                                    />
                                                                    <path
                                                                        d="M16.65 17.25c1.04-.24 1.98-.82 2.72-1.65-.42 2.02-1.85 3.46-3.92 3.9.63-.57 1.04-1.35 1.2-2.25Z"
                                                                        stroke="currentColor"
                                                                        stroke-width="1.55"
                                                                        stroke-linecap="round"
                                                                        stroke-linejoin="round"
                                                                    />
                                                                    <path
                                                                        d="M9.25 11.15h.01M15.1 11.15h.01"
                                                                        stroke="currentColor"
                                                                        stroke-width="2.1"
                                                                        stroke-linecap="round"
                                                                    />
                                                                    <path
                                                                        d="M9.4 14.6c1.28 1.1 3.62 1.1 4.9 0"
                                                                        stroke="currentColor"
                                                                        stroke-width="1.45"
                                                                        stroke-linecap="round"
                                                                    />
                                                                </svg>
                                                            </button>
                                                            <div class="composeAttachWrap">
                                                                <button
                                                                    type="button"
                                                                    class="composeAttachTrigger"
                                                                    aria-label="Вложения"
                                                                    title="Вложения"
                                                                    aria-haspopup="dialog"
                                                                    aria-expanded="false"
                                                                >
                                                                    <svg
                                                                        class="composeAttachIcon"
                                                                        viewBox="0 0 24 24"
                                                                        fill="none"
                                                                        stroke="currentColor"
                                                                        stroke-width="1.7"
                                                                        stroke-linecap="round"
                                                                        stroke-linejoin="round"
                                                                        aria-hidden="true"
                                                                    >
                                                                        <path d="M21.44 11.05l-9.2 9.19a5 5 0 1 1-7.07-7.07l9.19-9.2a3 3 0 0 1 4.24 4.24l-9.2 9.2"/>
                                                                    </svg>
                                                                </button>
                                                            </div>
                                                        </div>
                                                        <button
                                                            type="button"
                                                            class="flora-grid-action-btn composeSaveBtn"
                                                            disabled=save_disabled
                                                        >
                                                            {save_label}
                                                        </button>
                                                        <button
                                                            type="submit"
                                                            class="flora-grid-action-btn composePublishBtn"
                                                        >
                                                            {submit_label}
                                                        </button>
                                                    </div>
                                                </div>
                                            </div>
                                        </div>
                                    </div>
                                </div>
                            </div>
                        </div>
                        <aside class="flora-compose__sidebar" aria-label="Черновики">
                            <nav class="composeDraftsSidebarNav">
                                <ul class="composeDraftsNavList">
                                    <li class="composeDraftsFooter composeDraftsFooterFlush">
                                        <ul class="composeDraftsFooterList">
                                            <li>
                                                <button
                                                    type="button"
                                                    class="composeDraftNavItem composeDraftAddNavItem"
                                                    aria-label="Новый черновик"
                                                >
                                                    "Новый черновик"
                                                </button>
                                            </li>
                                            <li>
                                                <button
                                                    type="button"
                                                    class="composeDraftNavItem composeDraftReturnNavItem"
                                                    aria-label="Вернуться к нейтральному посту"
                                                >
                                                    "Вернуться"
                                                </button>
                                            </li>
                                        </ul>
                                    </li>
                                </ul>
                            </nav>
                        </aside>
                    </div>
                </Form>
            </div>
        }
        .into_any(),
    ]
}

/// `/communities`: the search/tabs top block, the recommendation list or
/// empty hint. The cards are server-rendered upstream data; the page is
/// SSR-only, so no element carries a hydration node id.
fn communities_children(communities: CommunitiesContent, csrf_token: &str) -> Vec<AnyView> {
    let CommunitiesContent {
        list_label,
        empty,
        items,
    } = communities;
    let is_empty = items.is_empty();
    let cards: Vec<AnyView> = items
        .into_iter()
        .map(|card| community_card(card, csrf_token))
        .collect();
    let tab_views: Vec<AnyView> = [
        ("Рекомендации", true),
        ("Подписки", false),
        ("Ваши сообщества", false),
    ]
    .into_iter()
    .map(|(label, active)| {
        let class = if active {
            "flora-communities__tab flora-communities__tab--active"
        } else {
            "flora-communities__tab"
        };
        view! {
            <button type="button" class=class>
                <span class="flora-communities__tab-label">{label}</span>
            </button>
        }
        .into_any()
    })
    .collect();
    let list = if is_empty {
        view! {
            <p class="flora-page__empty flora-communities__empty flora-trellis-web-communities-empty">
                {empty}
            </p>
        }
        .into_any()
    } else {
        view! {
            <ul
                class="flora-communities__list flora-trellis-web-communities-list"
                aria-label=list_label
            >
                {cards}
            </ul>
        }
        .into_any()
    };
    vec![
        // The source top block: search field, browse tabs and the create
        // affordance. The shell is read-only, so the field is readonly and the
        // controls stay inert.
        view! {
            <div class="flora-communities__top">
                <div class="flora-communities__search-header">
                    <div class="flora-communities__search-box">
                        <svg
                            class="flora-communities__search-icon"
                            viewBox="0 0 24 24"
                            fill="currentColor"
                            aria-hidden="true"
                        >
                            <path d="M15.5 14h-.79l-.28-.27C15.41 12.59 16 11.11 16 9.5 16 5.91 13.09 3 9.5 3S3 5.91 3 9.5 5.91 16 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z"/>
                        </svg>
                        <input
                            class="flora-communities__search-input"
                            type="text"
                            placeholder="Поиск по названию или ссылке"
                            aria-label="Поиск по названию или ссылке"
                            readonly=true
                        />
                    </div>
                </div>
                <div class="flora-communities__filters">
                    <div class="flora-communities__tabs-wrap">
                        <div class="flora-communities__tabs">{tab_views}</div>
                    </div>
                    <button
                        type="button"
                        class="flora-communities__create"
                        disabled=true
                    >
                        "Создать сообщество"
                    </button>
                </div>
            </div>
        }
        .into_any(),
        view! {
            <div class="flora-communities__list-section">
                <div class="flora-communities__list-content">{list}</div>
            </div>
        }
        .into_any(),
    ]
}

/// Two-character community avatar fallback, matching the source
/// `communityInitials`.
fn community_initials(name: &str) -> String {
    let trimmed = name.trim();
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return "?".to_string();
    };
    match chars.next() {
        Some(second) => format!("{}{}", first.to_uppercase(), second.to_uppercase()),
        None => format!("{}?", first.to_uppercase()),
    }
}

fn community_card(card: CommunityCard, csrf_token: &str) -> AnyView {
    let CommunityCard {
        community_id,
        name,
        members,
        href,
        avatar_url,
    } = card;
    let initials = community_initials(&name);
    let dismiss_label = format!("Не интересно: {name}");
    let actions_enabled = !csrf_token.is_empty() && !community_id.is_empty();
    let dismiss_uuid = actions_enabled.then(|| community_id.clone());
    let join_uuid = actions_enabled.then(|| community_id.clone());
    let csrf_attr = actions_enabled.then(|| csrf_token.to_string());
    let (member_count, member_unit) = match members.split_once(' ') {
        Some((count, unit)) => (count.to_string(), unit.to_string()),
        None => (members.clone(), String::new()),
    };
    view! {
        <li class="flora-communities__card flora-trellis-web-communities-card">
            <a class="flora-communities__row" href=href>
                <span class="flora-communities__avatar-wrap">
                    <Avatar
                        display_name=name.clone()
                        image_url=avatar_url
                        initials=Some(initials)
                    />
                </span>
                <span class="flora-communities__body">
                    <span class="flora-communities__name">{name}</span>
                    <span class="flora-communities__members">
                        <strong class="flora-communities__members-count">{member_count}</strong>
                        <span class="flora-communities__members-unit">{member_unit}</span>
                    </span>
                </span>
            </a>
            <div class="flora-communities__actions">
                <button
                    type="button"
                    class="flora-communities__dismiss"
                    title="Не интересно"
                    aria-label=dismiss_label
                    data-flora-dismiss-community=dismiss_uuid
                    data-flora-csrf=csrf_attr.clone()
                >
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
                        <path d="M18 6 6 18M6 6l12 12" stroke-linecap="round"></path>
                    </svg>
                </button>
                <button
                    type="button"
                    class="flora-communities__join"
                    data-flora-community-join=join_uuid
                    data-flora-joined="false"
                    data-flora-csrf=csrf_attr
                    data-flora-label-join="Подписаться"
                    data-flora-label-leave="Отписаться"
                >"Подписаться"</button>
            </div>
        </li>
    }
    .into_any()
}

/// `/communities/{slug}`: the community profile card (cover, ring avatar,
/// name, member counter, action buttons and the owner description trigger)
/// and the empty wall section. The source page has no back link.
///
/// The profile is server-rendered upstream data; the page is SSR-only, so no
/// element carries a hydration node id.
fn community_children(community: CommunityContent, csrf_token: &str) -> Vec<AnyView> {
    let CommunityContent {
        heading: heading_text,
        community_id,
        slug,
        member_count,
        private_note,
        role,
        avatar_url,
    } = community;
    let initials = community_initials(&heading_text);
    let member_unit = format!("\u{a0}участников");
    let settings_href = format!("/communities/{slug}/settings");
    let compose_href = format!("/compose?mode=community%3A{community_id}");
    let actions_enabled = !csrf_token.is_empty() && !community_id.is_empty();
    let join_uuid = actions_enabled.then(|| community_id.clone());
    let leave_uuid = actions_enabled.then(|| community_id.clone());
    let csrf_attr = actions_enabled.then(|| csrf_token.to_string());
    let actions = match role {
        CommunityRole::Owner => view! {
            <div class="flora-community__actions">
                <a class="flora-community__action" href=compose_href>"Сделать пост"</a>
                <a class="flora-community__action" href=settings_href>"Настройки"</a>
            </div>
        }
        .into_any(),
        CommunityRole::Member => view! {
            <div class="flora-community__actions">
                <button
                    type="button"
                    class="flora-community__action flora-community__action--secondary"
                    data-flora-community-leave=leave_uuid
                    data-flora-joined="true"
                    data-flora-csrf=csrf_attr.clone()
                    data-flora-label-join="Подписаться"
                    data-flora-label-leave="Отписаться"
                >
                    "Отписаться"
                </button>
            </div>
        }
        .into_any(),
        CommunityRole::Viewer => view! {
            <div class="flora-community__actions">
                <button
                    type="button"
                    class="flora-community__action"
                    data-flora-community-join=join_uuid
                    data-flora-joined="false"
                    data-flora-csrf=csrf_attr
                    data-flora-label-join="Подписаться"
                    data-flora-label-leave="Отписаться"
                >"Подписаться"</button>
            </div>
        }
        .into_any(),
    };
    let details_trigger = (role == CommunityRole::Owner).then(|| {
        view! {
            <div class="flora-community__details-trigger-wrap">
                <button
                    type="button"
                    class="flora-community__details-trigger"
                    aria-label="Описание сообщества"
                    title="Описание сообщества"
                >
                    <svg
                        class="flora-community__details-trigger-icon"
                        viewBox="0 0 24 24"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="2"
                        stroke-linecap="round"
                        stroke-linejoin="round"
                        aria-hidden="true"
                    >
                        <path d="M21 11.5a8.38 8.38 0 0 1-.9 3.8 8.5 8.5 0 0 1-7.6 4.7 8.38 8.38 0 0 1-3.8-.9L3 21l1.9-5.7a8.38 8.38 0 0 1-.9-3.8 8.5 8.5 0 0 1 4.7-7.6 8.38 8.38 0 0 1 3.8-.9h.5a8.48 8.48 0 0 1 8 8v.5z"></path>
                        <line x1="8" y1="12" x2="16" y2="12"></line>
                        <line x1="8" y1="9" x2="16" y2="9"></line>
                        <line x1="8" y1="15" x2="14" y2="15"></line>
                    </svg>
                </button>
            </div>
        }
        .into_any()
    });
    let empty_posts = if role == CommunityRole::Owner {
        "Пока нет постов в сообществе. Нажмите «Сделать пост» в шапке."
    } else {
        "Пока нет постов в сообществе. Загляните позже."
    };
    vec![
        view! {
            <div class="flora-community__card">
                <div class="flora-community__cover" aria-hidden="true"></div>
                <div class="flora-community__info">
                    <div class="flora-community__info-top">
                        <div class="flora-community__avatar-wrap">
                            <div class="flora-community__avatar">
                                <Avatar
                                    display_name=heading_text.clone()
                                    image_url=avatar_url
                                    initials=Some(initials)
                                />
                            </div>
                        </div>
                        {private_note.map(|note| view! {
                            <p class="flora-community__privacy flora-trellis-web-community-privacy">
                                {note}
                            </p>
                        }.into_any())}
                    </div>
                    <div class="flora-community__name-row">
                        <Text
                            content=heading_text
                            heading=Some(Heading::H2)
                            class="flora-page__title flora-trellis-web-community-title"
                        />
                    </div>
                    <div class="flora-community__stats">
                        <button
                            type="button"
                            class="flora-community__members flora-trellis-web-community-members"
                            aria-label="Показать участников"
                        >
                            <strong>{member_count}</strong>{member_unit}
                        </button>
                    </div>
                    {actions}
                    {details_trigger}
                </div>
            </div>
        }
        .into_any(),
        view! {
            <section class="flora-community__section">
                <p class="flora-community__empty">{empty_posts}</p>
            </section>
        }
        .into_any(),
    ]
}

/// Source `communityAvatarLabel`: two words take the first letter of each, a
/// single word takes its first two letters, capped with `?` when empty.
#[cfg(feature = "leptos-ssr")]
fn community_avatar_label(name: &str) -> String {
    let parts: Vec<&str> = name
        .split_whitespace()
        .filter(|part| !part.is_empty())
        .collect();
    let label = if parts.len() >= 2 {
        let mut initials = String::new();
        for part in parts.iter().take(2) {
            if let Some(first) = part.chars().next() {
                initials.extend(first.to_uppercase());
            }
        }
        initials
    } else {
        name.trim()
            .chars()
            .take(2)
            .collect::<String>()
            .to_uppercase()
    };
    if label.is_empty() {
        "?".to_string()
    } else {
        label
    }
}

/// `/communities/{slug}/settings`: the source settings page as a read-only
/// adaptation. Non-owners read the source forbidden card; an absent community
/// reads the not-found card; both are decided by the server before the view.
///
/// The owner view mirrors the source DOM: the active tab panel inside the
/// 54-column feed (all three tabs are reachable with pure CSS radios), plus
/// the 16-column section sidebar hanging off the frame at column 92. Save,
/// avatar, toggle and delete affordances stay inert because the page is
/// SSR-only and no hydration payload is shipped.
#[cfg(feature = "leptos-ssr")]
fn community_settings_children(settings: CommunitySettingsContent) -> Vec<AnyView> {
    let community = match settings {
        CommunitySettingsContent::Owner(community) => community,
        CommunitySettingsContent::Forbidden => {
            return community_settings_notice("Настройки доступны только владельцу сообщества.");
        }
        CommunitySettingsContent::NotFound => {
            return community_settings_notice("Сообщество не найдено.");
        }
    };
    let CommunitySettingsCard {
        name,
        slug,
        is_private,
        avatar_url,
    } = community;
    let is_public = !is_private;
    let avatar_label = community_avatar_label(&name);
    let confirm_value = name.clone();
    let address_hint = format!("Адрес сообщества: /communities/{slug}");
    let community_href = format!("/communities/{slug}");
    let avatar = match avatar_url {
        Some(url) => view! {
            <img src=url alt="" class="flora-community-settings__avatar-image" />
        }
        .into_any(),
        None => view! { {avatar_label} }.into_any(),
    };
    vec![
        view! {
            <div class="flora-community-settings__feed">
                <div class="flora-community-settings__feed-inner">
                    <input
                        type="radio"
                        name="flora-community-settings-section"
                        id="flora-community-settings-tab-general"
                        class="flora-community-settings__tab-input flora-community-settings__tab-input--general"
                        checked=true
                    />
                    <input
                        type="radio"
                        name="flora-community-settings-section"
                        id="flora-community-settings-tab-privacy"
                        class="flora-community-settings__tab-input flora-community-settings__tab-input--privacy"
                    />
                    <input
                        type="radio"
                        name="flora-community-settings-section"
                        id="flora-community-settings-tab-danger"
                        class="flora-community-settings__tab-input flora-community-settings__tab-input--danger"
                    />
                    <div class="flora-community-settings__panels">
                        <div class="flora-community-settings__panel flora-community-settings__panel--general">
                            <div class="flora-community-settings__tab-content">
                                <div class="flora-community-settings__form-section flora-trellis-web-community_settings-general_section">
                                    <h3 class="flora-community-settings__heading flora-trellis-web-community_settings-general_heading">
                                        "Основное"
                                    </h3>
                                    <div class="flora-community-settings__form-row flora-trellis-web-community_settings-general_fields">
                                        <div class="flora-community-settings__form-group">
                                            <label
                                                class="flora-community-settings__label"
                                                for="flora-community-settings-name"
                                            >
                                                "Название"
                                            </label>
                                            <input
                                                id="flora-community-settings-name"
                                                type="text"
                                                class="flora-community-settings__input"
                                                value=name
                                                maxlength="100"
                                                readonly=true
                                            />
                                        </div>
                                        <div class="flora-community-settings__form-group">
                                            <label
                                                class="flora-community-settings__label"
                                                for="flora-community-settings-slug"
                                            >
                                                "Ссылка"
                                            </label>
                                            <input
                                                id="flora-community-settings-slug"
                                                type="text"
                                                class="flora-community-settings__input"
                                                value=slug
                                                maxlength="100"
                                                spellcheck="false"
                                                readonly=true
                                            />
                                        </div>
                                    </div>
                                    <p class="flora-community-settings__hint">{address_hint}</p>
                                </div>
                                <div class="flora-community-settings__form-section flora-trellis-web-community_settings-appearance_section">
                                    <h3 class="flora-community-settings__heading flora-trellis-web-community_settings-appearance_heading">
                                        "Оформление"
                                    </h3>
                                    <div class="flora-community-settings__avatar-block">
                                        <div class="flora-community-settings__avatar" aria-hidden="true">
                                            {avatar}
                                        </div>
                                        <div class="flora-community-settings__avatar-actions">
                                            <input
                                                type="file"
                                                accept="image/jpeg,image/png,image/webp"
                                                class="flora-community-settings__visually-hidden"
                                                disabled=true
                                            />
                                            <button
                                                type="button"
                                                class="flora-community-settings__btn-main"
                                                disabled=true
                                            >
                                                "Изменить аватар"
                                            </button>
                                        </div>
                                    </div>
                                    <p class="flora-community-settings__hint">
                                        "JPEG, PNG или WebP, до 2 МБ."
                                    </p>
                                </div>
                            </div>
                        </div>
                        <div class="flora-community-settings__panel flora-community-settings__panel--privacy">
                            <div class="flora-community-settings__tab-content">
                                <div class="flora-community-settings__form-section flora-trellis-web-community_settings-privacy_section">
                                    <h3 class="flora-community-settings__heading flora-trellis-web-community_settings-privacy_heading">
                                        "Видимость"
                                    </h3>
                                    <div class="flora-community-settings__card flora-trellis-web-community_settings-privacy_card">
                                        <div class="flora-community-settings__card-info">
                                            <p class="flora-community-settings__card-title">"Публичное сообщество"</p>
                                            <p class="flora-community-settings__card-desc">
                                                "Если включено — сообщество видно в поиске и рекомендациях, на него можно подписаться. Если выключено — доступ только для участников."
                                            </p>
                                        </div>
                                        <label class="flora-community-settings__toggle">
                                            <input type="checkbox" checked=is_public disabled=true />
                                            <span class="flora-community-settings__toggle-track" aria-hidden="true">
                                                <span class="flora-community-settings__toggle-thumb"></span>
                                            </span>
                                        </label>
                                    </div>
                                </div>
                            </div>
                        </div>
                        <div class="flora-community-settings__panel flora-community-settings__panel--danger">
                            <div class="flora-community-settings__tab-content">
                                <div class="flora-community-settings__form-section flora-trellis-web-community_settings-danger_section">
                                    <h3 class="flora-community-settings__heading flora-trellis-web-community_settings-danger_heading">
                                        "Удаление сообщества"
                                    </h3>
                                    <div class="flora-community-settings__danger-hint flora-trellis-web-community_settings-danger_hint">
                                        <p class="flora-community-settings__hint">
                                            "Это действие необратимо. Все участники, посты и настройки сообщества будут удалены."
                                        </p>
                                    </div>
                                    <div class="flora-community-settings__form-group flora-trellis-web-community_settings-danger_confirm">
                                        <label
                                            class="flora-community-settings__label"
                                            for="community-delete-confirm"
                                        >
                                            "Введите название сообщества для подтверждения"
                                        </label>
                                        <input
                                            id="community-delete-confirm"
                                            type="text"
                                            class="flora-community-settings__input"
                                            placeholder=confirm_value
                                            autocomplete="off"
                                            readonly=true
                                        />
                                    </div>
                                    <div class="flora-community-settings__danger-action flora-trellis-web-community_settings-danger_action">
                                        <button
                                            type="button"
                                            class="flora-community-settings__btn-danger"
                                            disabled=true
                                        >
                                            "Удалить сообщество"
                                        </button>
                                    </div>
                                </div>
                            </div>
                        </div>
                    </div>
                </div>
            </div>
        }
        .into_any(),
        view! {
            <aside
                class="flora-community-settings__sidebar flora-trellis-web-community_settings-sidebar"
                aria-label="Разделы настроек сообщества"
            >
                <nav class="flora-community-settings__sidebar-nav">
                    <ul class="flora-community-settings__nav-list">
                        <li>
                            <label
                                class="flora-community-settings__nav-item"
                                for="flora-community-settings-tab-general"
                            >
                                "Основное"
                            </label>
                        </li>
                        <li>
                            <label
                                class="flora-community-settings__nav-item"
                                for="flora-community-settings-tab-privacy"
                            >
                                "Приватность"
                            </label>
                        </li>
                        <li>
                            <label
                                class="flora-community-settings__nav-item"
                                for="flora-community-settings-tab-danger"
                            >
                                "Опасная зона"
                            </label>
                        </li>
                    </ul>
                    <div class="flora-community-settings__sidebar-actions">
                        <button
                            type="button"
                            class="flora-community-settings__nav-item flora-community-settings__nav-item--green"
                            disabled=true
                        >
                            "Сохранить"
                        </button>
                        <button type="button" class="flora-community-settings__nav-item">
                            "Назад"
                        </button>
                        <a class="flora-community-settings__nav-item" href=community_href>
                            "К сообществу"
                        </a>
                    </div>
                </nav>
            </aside>
        }
        .into_any(),
    ]
}

#[cfg(feature = "leptos-ssr")]
fn community_settings_notice(message: &str) -> Vec<AnyView> {
    vec![
        view! {
            <div class="flora-community-settings__feed">
                <div class="flora-community-settings__feed-inner">
                    <p class="flora-community-settings__placeholder">{message}</p>
                </div>
            </div>
        }
        .into_any(),
    ]
}

/// `/messages`: the read-only conversation list shell.
///
/// The source list header (search, sort and sender filters, folder chips) and
/// its empty sentence are inert here; the thread, folders, create menu and
/// composer stay with the front-door owner. The page is SSR-only, so no
/// element carries a hydration node id.
#[cfg(feature = "leptos-ssr")]
fn messages_children(_messages: MessagesContent) -> Vec<AnyView> {
    vec![
        view! {
            <Text
                content="Сообщения"
                heading=Some(Heading::H1)
                class="flora-page__title flora-trellis-web-messages-title"
            />
        }
        .into_any(),
        view! {
            <div class="flora-trellis-web-messages-search">
                <input
                    class="flora-ui-input flora-trellis-web-messages-search-input"
                    type="search"
                    placeholder="Поиск чатов и сообщений"
                    aria-label="Поиск чатов и сообщений"
                    readonly=true
                />
            </div>
        }
        .into_any(),
        view! {
            <button type="button" class="flora-trellis-web-messages-sort" disabled=true>
                "Последние"
            </button>
        }
        .into_any(),
        view! {
            <button type="button" class="flora-trellis-web-messages-filter" disabled=true>
                "От всех"
            </button>
        }
        .into_any(),
        view! {
            <div class="flora-trellis-web-messages-folders">
                <button
                    type="button"
                    class="flora-trellis-web-messages-folder"
                    disabled=true
                >
                    "Архив"
                </button>
            </div>
        }
        .into_any(),
        view! {
            <p class="flora-trellis-web-messages-empty">
                "Пока нет переписок. Найдите человека во вкладке «Люди»."
            </p>
        }
        .into_any(),
    ]
}

/// Close-link glyph shared by the genre, artist and playlist detail pages.
#[cfg(feature = "leptos-ssr")]
fn music_close_link(href: &str, label: &str) -> AnyView {
    view! {
        <a class="flora-music__close" href=href aria-label=label>
            <svg
                class="flora-music__close-icon"
                viewBox="0 0 24 24"
                fill="none"
                aria-hidden="true"
            >
                <path
                    d="M18 6 6 18M6 6l12 12"
                    stroke="currentColor"
                    stroke-width="1.5"
                    stroke-linecap="round"
                />
            </svg>
        </a>
    }
    .into_any()
}

/// Play triangle shared by the listen and track controls.
#[cfg(feature = "leptos-ssr")]
fn music_play_icon(class: &str) -> AnyView {
    view! {
        <svg class=class viewBox="0 0 24 24" aria-hidden="true">
            <path d="M8.5 5.8v12.4L18 12 8.5 5.8z" fill="currentColor" />
        </svg>
    }
    .into_any()
}

/// Default track cover art: the palette colour comes from `data-cover` and
/// the glyph from the track kind, matching the source default cover.
#[cfg(feature = "leptos-ssr")]
fn music_track_cover_art(cover: &str, kind: &str, class: &str) -> AnyView {
    let icon = music_kind_icon(kind);
    view! {
        <span class=class data-cover=cover aria-hidden="true">{icon}</span>
    }
    .into_any()
}

/// Stroke 24×24 track-kind glyph, matching the source `MusicTrackKindIcon`.
#[cfg(feature = "leptos-ssr")]
fn music_kind_icon(kind: &str) -> AnyView {
    match kind {
        "podcast" => view! {
            <svg class="flora-music__kind-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M3 14h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a9 9 0 0 1 18 0v7a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3"/>
            </svg>
        }
        .into_any(),
        "mic" => view! {
            <svg class="flora-music__kind-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <rect x="9" y="4" width="6" height="9" rx="3"/>
                <path d="M6.5 12.2a5.5 5.5 0 0 0 11 0"/>
                <path d="M9.5 20H14.5"/>
                <path d="M12 18.4V20" stroke-linecap="butt"/>
            </svg>
        }
        .into_any(),
        "mixer" => view! {
            <svg class="flora-music__kind-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <line x1="4" y1="21" x2="4" y2="14"/>
                <line x1="4" y1="10" x2="4" y2="3"/>
                <line x1="12" y1="21" x2="12" y2="12"/>
                <line x1="12" y1="8" x2="12" y2="3"/>
                <line x1="20" y1="21" x2="20" y2="16"/>
                <line x1="20" y1="12" x2="20" y2="3"/>
                <line x1="1" y1="14" x2="7" y2="14"/>
                <line x1="9" y1="8" x2="15" y2="8"/>
                <line x1="17" y1="16" x2="23" y2="16"/>
            </svg>
        }
        .into_any(),
        "idea" => view! {
            <svg class="flora-music__kind-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.9 1.2 1.5 1.5 2.5"/>
                <path d="M9 18h6"/>
                <path d="M10 22h4"/>
            </svg>
        }
        .into_any(),
        "live" => view! {
            <svg class="flora-music__kind-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M23 7l-7 5 7 5V7z"/>
                <rect x="1" y="5" width="15" height="14" rx="2" ry="2"/>
            </svg>
        }
        .into_any(),
        "demo" => view! {
            <svg class="flora-music__kind-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z"/>
                <polyline points="14 2 14 8 20 8"/>
                <line x1="16" y1="13" x2="8" y2="13"/>
                <line x1="16" y1="17" x2="8" y2="17"/>
                <line x1="10" y1="9" x2="8" y2="9"/>
            </svg>
        }
        .into_any(),
        "art" => view! {
            <svg class="flora-music__kind-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M13.5 6.5v.01"/>
                <path d="M17.5 10.5v.01"/>
                <path d="M8.5 7.5v.01"/>
                <path d="M6.5 12.5v.01"/>
                <path d="M12 2C6.5 2 2 6.5 2 12s4.5 10 10 10c.926 0 1.648-.746 1.648-1.688 0-.437-.18-.835-.437-1.125-.29-.289-.438-.652-.438-1.125a1.64 1.64 0 0 1 1.668-1.668h1.996c3.051 0 5.555-2.503 5.555-5.554C21.965 6.012 17.461 2 12 2z"/>
            </svg>
        }
        .into_any(),
        _ => view! {
            <svg class="flora-music__kind-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M12 17.5V5.5c3-.4 5.5 2.2 5 5.2M12 17.5c0 1.6-1.3 2.9-2.9 2.9s-2.9-1.3-2.9-2.9 1.3-2.9 2.9-2.9 2.9 1.3 2.9 2.9z"/>
            </svg>
        }
        .into_any(),
    }
}

/// Genre tile illustration, mirroring the source `GenreArt*` glyphs.
#[cfg(feature = "leptos-ssr")]
fn genre_art(genre_id: &str) -> AnyView {
    match genre_id {
        "hiphop" => view! {
            <svg class="flora-music__art-svg" viewBox="0 0 144 144" fill="none" xmlns="http://www.w3.org/2000/svg" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
                <defs>
                    <filter id="glow-hiphop" x="-20%" y="-20%" width="140%" height="140%">
                        <feGaussianBlur stdDeviation="3" result="blur"/>
                        <feComposite in="SourceGraphic" in2="blur" operator="over"/>
                    </filter>
                </defs>
                <g stroke="var(--genre-color)" stroke-linecap="round" stroke-linejoin="round" filter="url(#glow-hiphop)">
                    <path d="M 10,120 L 40,50 L 70,100 L 100,40 L 140,80" stroke-width="2" opacity="0.6"/>
                    <path d="M 20,130 L 50,60 L 80,110 L 110,50 L 150,90" stroke-width="1" opacity="0.3"/>
                </g>
            </svg>
        }
        .into_any(),
        "rnb" => view! {
            <svg class="flora-music__art-svg" viewBox="0 0 144 144" fill="none" xmlns="http://www.w3.org/2000/svg" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
                <defs>
                    <filter id="glow-rnb" x="-20%" y="-20%" width="140%" height="140%">
                        <feGaussianBlur stdDeviation="3" result="blur"/>
                        <feComposite in="SourceGraphic" in2="blur" operator="over"/>
                    </filter>
                </defs>
                <g stroke="var(--genre-color)" stroke-linecap="round" stroke-linejoin="round" filter="url(#glow-rnb)">
                    <path d="M -10,60 C 40,10 100,110 154,60" stroke-width="2" opacity="0.6"/>
                    <path d="M -10,75 C 40,25 100,125 154,75" stroke-width="1" opacity="0.3"/>
                </g>
            </svg>
        }
        .into_any(),
        "rock" => view! {
            <svg class="flora-music__art-svg" viewBox="0 0 144 144" fill="none" xmlns="http://www.w3.org/2000/svg" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
                <defs>
                    <filter id="glow-rock" x="-20%" y="-20%" width="140%" height="140%">
                        <feGaussianBlur stdDeviation="3" result="blur"/>
                        <feComposite in="SourceGraphic" in2="blur" operator="over"/>
                    </filter>
                </defs>
                <g stroke="var(--genre-color)" stroke-linecap="round" stroke-linejoin="round" filter="url(#glow-rock)">
                    <path d="M 100,20 L 60,70 L 90,75 L 40,130" stroke-width="2" opacity="0.6"/>
                    <path d="M 110,30 L 70,80 L 100,85 L 50,140" stroke-width="1" opacity="0.3"/>
                </g>
            </svg>
        }
        .into_any(),
        "electronics" => view! {
            <svg class="flora-music__art-svg" viewBox="0 0 144 144" fill="none" xmlns="http://www.w3.org/2000/svg" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
                <defs>
                    <filter id="glow-elec" x="-20%" y="-20%" width="140%" height="140%">
                        <feGaussianBlur stdDeviation="3" result="blur"/>
                        <feComposite in="SourceGraphic" in2="blur" operator="over"/>
                    </filter>
                </defs>
                <g stroke="var(--genre-color)" stroke-linecap="round" stroke-linejoin="round" filter="url(#glow-elec)">
                    <path d="M -10,80 Q 30,30 72,80 T 154,80" stroke-width="1.5" opacity="0.6"/>
                    <path d="M -10,95 Q 30,45 72,95 T 154,95" stroke-width="1" opacity="0.3"/>
                </g>
                <g fill="var(--genre-color)" opacity="0.5">
                    <circle cx="30" cy="55" r="1.5"/>
                    <circle cx="114" cy="105" r="2"/>
                    <circle cx="72" cy="80" r="1"/>
                </g>
            </svg>
        }
        .into_any(),
        "folk" => view! {
            <svg class="flora-music__art-svg" viewBox="0 0 144 144" fill="none" xmlns="http://www.w3.org/2000/svg" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
                <defs>
                    <filter id="glow-folk" x="-20%" y="-20%" width="140%" height="140%">
                        <feGaussianBlur stdDeviation="3" result="blur"/>
                        <feComposite in="SourceGraphic" in2="blur" operator="over"/>
                    </filter>
                </defs>
                <g stroke="var(--genre-color)" stroke-linecap="round" stroke-linejoin="round" filter="url(#glow-folk)">
                    <path d="M 20,120 C 20,60 80,20 120,20 C 80,40 40,80 40,120" stroke-width="1.5" opacity="0.6"/>
                    <path d="M 40,130 C 40,70 100,30 140,30 C 100,50 60,90 60,130" stroke-width="1" opacity="0.3"/>
                </g>
            </svg>
        }
        .into_any(),
        "jazz" => view! {
            <svg class="flora-music__art-svg" viewBox="0 0 144 144" fill="none" xmlns="http://www.w3.org/2000/svg" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
                <defs>
                    <filter id="glow-jazz" x="-20%" y="-20%" width="140%" height="140%">
                        <feGaussianBlur stdDeviation="3" result="blur"/>
                        <feComposite in="SourceGraphic" in2="blur" operator="over"/>
                    </filter>
                </defs>
                <g stroke="var(--genre-color)" stroke-linecap="round" stroke-linejoin="round" filter="url(#glow-jazz)">
                    <path d="M 20,80 Q 50,20 90,60 T 140,40" stroke-width="1.5" opacity="0.6"/>
                    <circle cx="40" cy="90" r="2" fill="var(--genre-color)" opacity="0.5" stroke="none"/>
                    <circle cx="100" cy="30" r="3" fill="var(--genre-color)" opacity="0.4" stroke="none"/>
                    <circle cx="120" cy="80" r="1.5" fill="var(--genre-color)" opacity="0.6" stroke="none"/>
                </g>
            </svg>
        }
        .into_any(),
        "instrumental" => view! {
            <svg class="flora-music__art-svg" viewBox="0 0 144 144" fill="none" xmlns="http://www.w3.org/2000/svg" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
                <defs>
                    <filter id="glow-inst" x="-20%" y="-20%" width="140%" height="140%">
                        <feGaussianBlur stdDeviation="3" result="blur"/>
                        <feComposite in="SourceGraphic" in2="blur" operator="over"/>
                    </filter>
                </defs>
                <g stroke="var(--genre-color)" stroke-linecap="round" stroke-linejoin="round" filter="url(#glow-inst)">
                    <path d="M 20,20 L 120,120" stroke-width="1" opacity="0.5"/>
                    <path d="M 30,10 L 130,110" stroke-width="1.5" opacity="0.4"/>
                    <path d="M 40,0 L 140,100" stroke-width="1" opacity="0.3"/>
                    <path d="M 10,30 L 110,130" stroke-width="1.5" opacity="0.6"/>
                </g>
            </svg>
        }
        .into_any(),
        _ => view! {
            <svg class="flora-music__art-svg" viewBox="0 0 144 144" fill="none" xmlns="http://www.w3.org/2000/svg" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
                <defs>
                    <filter id="glow-pop" x="-20%" y="-20%" width="140%" height="140%">
                        <feGaussianBlur stdDeviation="3" result="blur"/>
                        <feComposite in="SourceGraphic" in2="blur" operator="over"/>
                    </filter>
                </defs>
                <g stroke="var(--genre-color)" stroke-linecap="round" stroke-linejoin="round" filter="url(#glow-pop)">
                    <circle cx="110" cy="40" r="25" stroke-width="1.5" opacity="0.4"/>
                    <circle cx="30" cy="110" r="15" stroke-width="1" opacity="0.3"/>
                    <path d="M 10,80 C 50,120 90,20 140,60" stroke-width="2" opacity="0.5"/>
                </g>
            </svg>
        }
        .into_any(),
    }
}

/// Deck/SVG flow illustration shared by the hub and genre flow cards.
#[cfg(feature = "leptos-ssr")]
fn music_flow_art() -> AnyView {
    view! {
        <svg
            class="flora-music__flow-art"
            viewBox="0 0 800 200"
            fill="none"
            xmlns="http://www.w3.org/2000/svg"
            preserveAspectRatio="xMaxYMid slice"
            aria-hidden="true"
        >
            <g stroke="url(#flow-art-grad)" stroke-linecap="round" stroke-linejoin="round">
                <path
                    d="M 100,250 C 300,100 400,20 500,100 C 600,180 700,80 850,120"
                    stroke-width="1"
                    opacity="0.3"
                />
                <path
                    d="M 50,220 C 250,120 380,40 480,120 C 580,200 680,100 850,140"
                    stroke-width="1.5"
                    opacity="0.5"
                />
                <path
                    d="M 0,190 C 200,140 360,60 460,140 C 560,220 660,120 850,160"
                    stroke-width="2"
                    opacity="0.7"
                />
                <path
                    d="M -50,160 C 150,160 340,80 440,160 C 540,240 640,140 850,180"
                    stroke-width="1"
                    opacity="0.4"
                />
                <path
                    d="M -100,130 C 100,180 320,100 420,180 C 520,260 620,160 850,200"
                    stroke-width="0.5"
                    opacity="0.2"
                />
            </g>
            <g
                stroke="url(#flow-art-grad)"
                stroke-linecap="round"
                stroke-linejoin="round"
                filter="url(#flow-glow)"
                opacity="0.5"
            >
                <path
                    d="M 0,190 C 200,140 360,60 460,140 C 560,220 660,120 850,160"
                    stroke-width="4"
                />
                <path
                    d="M 50,220 C 250,120 380,40 480,120 C 580,200 680,100 850,140"
                    stroke-width="3"
                />
            </g>
            <defs>
                <linearGradient id="flow-art-grad" x1="0" y1="0" x2="800" y2="0" gradientUnits="userSpaceOnUse">
                    <stop stop-color="var(--flora-green-light)" stop-opacity="0"/>
                    <stop offset="0.4" stop-color="var(--flora-green-light)" stop-opacity="0.3"/>
                    <stop offset="0.8" stop-color="var(--flora-green-light)" stop-opacity="0.8"/>
                    <stop offset="1" stop-color="var(--flora-green-light)" stop-opacity="0.6"/>
                </linearGradient>
                <filter id="flow-glow" x="-20%" y="-20%" width="140%" height="140%">
                    <feGaussianBlur stdDeviation="6" result="blur"/>
                    <feComposite in="SourceGraphic" in2="blur" operator="over"/>
                </filter>
            </defs>
        </svg>
    }
    .into_any()
}

/// Play mark of the static flow card.
#[cfg(feature = "leptos-ssr")]
fn music_flow_play_icon() -> AnyView {
    view! {
        <svg class="flora-music__flow-icon" viewBox="0 0 24 24" aria-hidden="true">
            <path
                d="M9.5 7.2v9.6c0 .62.67 1.01 1.2.65l7.8-4.8c.53-.33.53-1.07 0-1.4l-7.8-4.85a.78.78 0 0 0-1.2.64z"
                fill="currentColor"
            />
        </svg>
    }
    .into_any()
}

/// Static «Мой поток» flow card: the full hub card or the compact genre card.
#[cfg(feature = "leptos-ssr")]
fn music_flow_player(variant: &str, subtitle: &str) -> AnyView {
    let class = if variant == "genreMini" {
        "flora-music__flow flora-music__flow--mini"
    } else {
        "flora-music__flow"
    };
    let art = music_flow_art();
    let icon = music_flow_play_icon();
    let subtitle = subtitle.to_string();
    view! {
        <div class=class>
            <div class="flora-music__flow-bg" aria-hidden="true">{art}</div>
            <div class="flora-music__flow-content">
                <button
                    type="button"
                    class="flora-music__flow-btn"
                    aria-label="Слушать Мой поток"
                >
                    {icon}
                </button>
                <div class="flora-music__flow-info">
                    <h2 class="flora-music__flow-title">"Мой поток"</h2>
                    <p class="flora-music__flow-subtitle">{subtitle}</p>
                </div>
            </div>
        </div>
    }
    .into_any()
}

/// `/music`: the source hub header (add affordance, search, browse tabs)
/// above the flow card and the genres carousel; every genre card links
/// to its genre page.
///
/// The catalog is server-rendered upstream data; the page is SSR-only, so no
/// element carries a hydration node id and the tabs stay inert text.
#[cfg(feature = "leptos-ssr")]
fn music_hub_children(hub: MusicHubContent) -> Vec<AnyView> {
    let MusicHubContent {
        heading: _,
        search_placeholder,
        tabs,
        genres_heading,
        genres,
    } = hub;
    let tab_views: Vec<AnyView> = tabs
        .into_iter()
        .map(|tab| {
            let class = if tab.active {
                "flora-music__tab flora-music__tab--active"
            } else {
                "flora-music__tab"
            };
            view! {
                <span class=class>
                    <span class="flora-music__tab-label">{tab.label}</span>
                </span>
            }
            .into_any()
        })
        .collect();
    let genre_views: Vec<AnyView> = genres
        .into_iter()
        .map(|genre| {
            let art = genre_art(&genre.id);
            view! {
                <a
                    class="flora-music__genre flora-trellis-web-music-genre"
                    href=genre.href
                    data-genre=genre.id
                >
                    <span class="flora-music__genre-bg" aria-hidden="true"></span>
                    <span class="flora-music__genre-art" aria-hidden="true">{art}</span>
                    <span class="flora-music__genre-title">{genre.title}</span>
                </a>
            }
            .into_any()
        })
        .collect();
    let placeholder = search_placeholder.clone();
    let flow = music_flow_player("default", "Бесконечный микс из публичных треков");
    vec![
        view! {
            <div class="flora-music__top">
                <div class="flora-music__heading flora-trellis-web-music-title">
                    <span class="flora-music__add">
                        <span id="flora-music-add-label" class="flora-music__add-text">
                            "Добавить трек"
                        </span>
                        <button
                            type="button"
                            class="flora-music__add-btn"
                            aria-labelledby="flora-music-add-label"
                        >
                            <svg
                                class="flora-music__add-icon"
                                viewBox="0 0 24 24"
                                fill="none"
                                aria-hidden="true"
                            >
                                <path
                                    d="M12 7.5v9M7.5 12h9"
                                    stroke="currentColor"
                                    stroke-width="1.75"
                                    stroke-linecap="round"
                                />
                            </svg>
                        </button>
                    </span>
                </div>
                <div class="flora-music__search flora-trellis-web-music-search">
                    <div class="flora-music__search-box">
                        <svg
                            class="flora-music__search-icon"
                            viewBox="0 0 24 24"
                            fill="currentColor"
                            aria-hidden="true"
                        >
                            <path d="M15.5 14h-.79l-.28-.27C15.41 12.59 16 11.11 16 9.5 16 5.91 13.09 3 9.5 3S3 5.91 3 9.5 5.91 16 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z"/>
                        </svg>
                        <input
                            class="flora-ui-input flora-music__search-input"
                            type="text"
                            placeholder=placeholder
                            aria-label=search_placeholder
                            readonly=true
                        />
                    </div>
                </div>
                <div class="flora-music__tabs flora-trellis-web-music-tabs">{tab_views}</div>
            </div>
        }
        .into_any(),
        view! {
            <div class="flora-music__panel">
                {flow}
                <hr class="flora-music__divider" aria-hidden="true"/>
                <section
                    class="flora-music__genres-section"
                    aria-labelledby="music-genres-title"
                >
                    <div class="flora-music__genres-heading flora-trellis-web-music-genres_heading">
                        <h2 id="music-genres-title" class="flora-music__genres-title">
                            {genres_heading}
                        </h2>
                        <div class="flora-music__genres-nav">
                            <button
                                type="button"
                                class="flora-music__genres-nav-btn flora-music__genres-nav-btn--inactive"
                                aria-label="Предыдущие жанры"
                                aria-disabled="true"
                                tabindex="-1"
                            >
                                <svg
                                    class="flora-music__genres-nav-icon"
                                    viewBox="0 0 24 24"
                                    fill="none"
                                    aria-hidden="true"
                                >
                                    <path
                                        d="M14.5 6.5 9 12l5.5 5.5"
                                        stroke="currentColor"
                                        stroke-width="1.5"
                                        stroke-linecap="round"
                                        stroke-linejoin="round"
                                    />
                                </svg>
                            </button>
                            <button
                                type="button"
                                class="flora-music__genres-nav-btn"
                                aria-label="Следующие жанры"
                                tabindex="-1"
                            >
                                <svg
                                    class="flora-music__genres-nav-icon"
                                    viewBox="0 0 24 24"
                                    fill="none"
                                    aria-hidden="true"
                                >
                                    <path
                                        d="M9.5 6.5 15 12l-5.5 5.5"
                                        stroke="currentColor"
                                        stroke-width="1.5"
                                        stroke-linecap="round"
                                        stroke-linejoin="round"
                                    />
                                </svg>
                            </button>
                        </div>
                    </div>
                    <div class="flora-music__genres flora-trellis-web-music-genres">
                        {genre_views}
                    </div>
                </section>
            </div>
        }
        .into_any(),
    ]
}

/// `/music/genre/{genreId}` and `/music/genre/{genreId}/{subgenreId}`: the
/// source header (kicker, genre title, inert subgenre chips) and the track
/// collections; the subgenre route marks its chip active.
///
/// The genre page is server-rendered upstream data; the page is SSR-only, so no
/// element carries a hydration node id. The two collection slots map to the
/// declared `popular` and `fresh` boxes in wire order; a collection without
/// tracks keeps its box and shows the source empty sentence inside it.
#[cfg(feature = "leptos-ssr")]
fn music_genre_children(genre: MusicGenreContent) -> Vec<AnyView> {
    let MusicGenreContent {
        surface,
        genre_id,
        kicker,
        heading: heading_text,
        chips,
        collections,
        empty,
    } = genre;
    let active_subgenre = chips
        .iter()
        .find(|chip| chip.active && chip.title != "Всё")
        .map(|chip| chip.title.clone());
    let flow_subtitle = match active_subgenre {
        Some(subgenre) => format!("По жанру {heading_text} / {subgenre}"),
        None => format!("По жанру {heading_text}"),
    };
    let chip_views: Vec<AnyView> = chips
        .into_iter()
        .map(|chip| {
            let class = if chip.active {
                format!(
                    "flora-music-genre__chip {} flora-music-genre__chip--active",
                    surface.box_class("chip")
                )
            } else {
                format!("flora-music-genre__chip {}", surface.box_class("chip"))
            };
            view! { <span class=class>{chip.title}</span> }.into_any()
        })
        .collect();
    let title_class = format!("flora-music-genre__heading {}", surface.box_class("title"));
    let chips_class = format!("flora-music-genre__chips {}", surface.box_class("chips"));
    let art = genre_art(&genre_id);
    let flow = music_flow_player("genreMini", &flow_subtitle);
    let mut children = vec![
        music_close_link("/music", "Закрыть жанр"),
        view! {
            <div class="flora-music-genre__hero">
                <div class="flora-music-genre__hero-cover" data-genre=genre_id aria-hidden="true">
                    <span class="flora-music-genre__hero-bg"></span>
                    <span class="flora-music-genre__hero-art">{art}</span>
                </div>
                <div class=title_class>
                    <div class="flora-music-genre__hero-top">
                        <div class="flora-music-genre__hero-info">
                            <p class="flora-music-genre__kicker">{kicker}</p>
                            <h1 class="flora-music-genre__title">{heading_text}</h1>
                        </div>
                        <div class="flora-music-genre__flow-card">{flow}</div>
                    </div>
                    <div class="flora-music-genre__subgenres">
                        <div class="flora-music-genre__subgenres-header">
                            <div class="flora-music-genre__chips-nav">
                                <button
                                    type="button"
                                    class="flora-music-genre__chip-arrow flora-music-genre__chip-arrow--inactive"
                                    aria-label="Предыдущие поджанры"
                                    aria-disabled="true"
                                    tabindex="-1"
                                >
                                    <svg
                                        class="flora-music-genre__chip-arrow-icon"
                                        viewBox="0 0 24 24"
                                        fill="none"
                                        aria-hidden="true"
                                    >
                                        <path
                                            d="M14.5 6.5 9 12l5.5 5.5"
                                            stroke="currentColor"
                                            stroke-width="1.5"
                                            stroke-linecap="round"
                                            stroke-linejoin="round"
                                        />
                                    </svg>
                                </button>
                                <button
                                    type="button"
                                    class="flora-music-genre__chip-arrow"
                                    aria-label="Следующие поджанры"
                                    tabindex="-1"
                                >
                                    <svg
                                        class="flora-music-genre__chip-arrow-icon"
                                        viewBox="0 0 24 24"
                                        fill="none"
                                        aria-hidden="true"
                                    >
                                        <path
                                            d="M9.5 6.5 15 12l-5.5 5.5"
                                            stroke="currentColor"
                                            stroke-width="1.5"
                                            stroke-linecap="round"
                                            stroke-linejoin="round"
                                        />
                                    </svg>
                                </button>
                            </div>
                        </div>
                        <div class="flora-music-genre__chips-wrap">
                            <div class=chips_class>{chip_views}</div>
                        </div>
                    </div>
                </div>
            </div>
        }
        .into_any(),
    ];
    let mut collection_views: Vec<AnyView> = Vec::new();
    for (index, collection) in collections.into_iter().enumerate() {
        let slot = match index {
            0 => "popular",
            1 => "fresh",
            _ => "",
        };
        collection_views.push(music_genre_collection(
            surface, index, slot, collection, &empty,
        ));
    }
    children.push(
        view! {
            <div class="flora-music-genre__collections">{collection_views}</div>
        }
        .into_any(),
    );
    children
}

/// One collection section inside its declared `popular`/`fresh` box.
#[cfg(feature = "leptos-ssr")]
fn music_genre_collection(
    surface: MusicGenreSurface,
    index: usize,
    slot: &str,
    collection: MusicCollectionContent,
    empty: &str,
) -> AnyView {
    let heading_id = format!("music-genre-collection-{index}");
    let label_id = heading_id.clone();
    let class = if slot.is_empty() {
        "flora-music-genre__collection".to_string()
    } else {
        format!("flora-music-genre__collection {}", surface.box_class(slot))
    };
    let content = if collection.tracks.is_empty() {
        view! { <p class="flora-music-genre__empty flora-type-15">{empty.to_string()}</p> }
            .into_any()
    } else {
        let tracks: Vec<AnyView> = collection
            .tracks
            .into_iter()
            .map(music_track_card)
            .collect();
        view! { <ul class="flora-music-genre__tracks">{tracks}</ul> }.into_any()
    };
    view! {
        <section class=class aria-labelledby=label_id>
            <h2 id=heading_id class="flora-music-genre__collection-title">
                {collection.title}
            </h2>
            {content}
        </section>
    }
    .into_any()
}

/// One inert track card: cover art with duration and play overlays, title
/// and artist. The play control stays decorative on the read-only page.
#[cfg(feature = "leptos-ssr")]
fn music_track_card(track: MusicTrackCard) -> AnyView {
    let MusicTrackCard {
        title,
        artist,
        duration,
        cover,
        kind,
        ..
    } = track;
    let label = format!("Слушать «{title}»");
    let cover_art = music_track_cover_art(&cover, &kind, "flora-music-genre__cover-art");
    view! {
        <li class="flora-music-genre__track">
            <button type="button" class="flora-music-genre__cover" aria-label=label>
                {cover_art}
                <span class="flora-music-genre__cover-time" aria-label="Длительность">
                    {duration}
                </span>
                <span class="flora-music-genre__play" aria-hidden="true"></span>
            </button>
            <span class="flora-music-genre__track-body">
                <span class="flora-music-genre__track-title">{title}</span>
                <span class="flora-music-genre__track-artist">{artist}</span>
            </span>
        </li>
    }
    .into_any()
}

/// One track row shared by the artist and playlist detail pages: mirrors the
/// source `MyMusicTracksList` row (default cover art with the kind glyph, the
/// hover transport overlay, title and artist lines, duration, remove action and
/// the more-menu trigger).
#[cfg(feature = "leptos-ssr")]
fn music_detail_track_row(
    prefix: &'static str,
    scope: &'static str,
    track: MusicTrackSourceCard,
) -> AnyView {
    let MusicTrackSourceCard {
        title,
        artist,
        duration_ms,
        cover_color_id,
        track_kind_id,
        own_platform,
    } = track;
    let cover = music_cover_color_id(cover_color_id.as_deref());
    let kind = music_track_kind(track_kind_id.as_deref());
    let duration = track_duration_label(duration_ms);
    let listen_label = format!("Слушать «{title}»");
    let remove_label = if own_platform {
        format!("Удалить «{title}» с площадки")
    } else {
        format!("Удалить «{title}»")
    };
    let more_label = format!("Действия с «{title}»");
    let cover_art_class =
        format!("trackDefaultCoverArt {prefix}__track-cover-art myMusicTrackCoverArt");
    let cover_art = music_track_cover_art(cover, kind, &cover_art_class);
    let row_class = format!("{prefix}__track {scope}-track myMusicTrackRow");
    let cover_button_class = format!("{prefix}__track-cover myMusicTrackCoverBtn");
    let overlay_class = format!("{prefix}__track-cover-overlay myMusicTrackCoverOverlay");
    let body_class = format!("{prefix}__track-body myMusicTrackBody");
    let title_row_class = format!("{prefix}__track-title-row myMusicTrackTitleRow");
    let title_class = format!("{prefix}__track-title myMusicTrackTitle flora-type-15");
    let artist_class = format!("{prefix}__track-artist myMusicTrackArtist flora-type-15");
    let duration_class = format!("{prefix}__track-duration myMusicTrackDuration flora-type-15");
    let action_class =
        format!("{prefix}__track-action myMusicTrackActionBtn myMusicTrackRemoveBtn");
    let more_wrap_class = format!("{prefix}__track-more-wrap myMusicTrackMoreWrap");
    let more_button_class = format!("{prefix}__track-more myMusicTrackMoreBtn");
    let title_row = if own_platform {
        view! {
            <div class=title_row_class>
                <span class=title_class>{title}</span>
                <span
                    class="myMusicTrackOwnBadgeWrap"
                    tabindex="0"
                    aria-label="Это ваш трек, публично загруженный на площадку"
                >
                    <span class="myMusicTrackOwnBadge" aria-hidden="true">
                        <svg
                            class="myMusicTrackOwnBadgeIcon"
                            viewBox="0 0 24 24"
                            fill="none"
                            aria-hidden="true"
                        >
                            <circle cx="11" cy="11" r="7" stroke="currentColor" stroke-width="1.45"/>
                            <path
                                d="M4.5 11h13M11 4c2 1.9 3 4.2 3 7s-1 5.1-3 7M11 4c-2 1.9-3 4.2-3 7s1 5.1 3 7"
                                stroke="currentColor"
                                stroke-width="1.15"
                                stroke-linecap="round"
                                opacity="0.78"
                            />
                            <path
                                class="myMusicTrackOwnBadgeCheck"
                                d="m15.3 17.1 2 2 3.6-4.4"
                                stroke="currentColor"
                                stroke-width="1.8"
                                stroke-linecap="round"
                                stroke-linejoin="round"
                            />
                        </svg>
                    </span>
                    <span class="myMusicTrackOwnBadgeTooltip" role="tooltip">
                        "Это ваш трек, публично загруженный на площадку"
                    </span>
                </span>
            </div>
        }
        .into_any()
    } else {
        view! {
            <div class=title_row_class>
                <span class=title_class>{title}</span>
            </div>
        }
        .into_any()
    };
    view! {
        <li class=row_class>
            <button
                type="button"
                class=cover_button_class
                aria-label=listen_label
                aria-pressed="false"
            >
                {cover_art}
                <span class=overlay_class aria-hidden="true">
                    <span class="myMusicTrackCoverTransport">
                        <span class="myMusicTrackCoverIcon">
                            <span class="myMusicTrackCoverPlayMark"></span>
                            <span class="myMusicTrackCoverPauseMark">
                                <span></span>
                                <span></span>
                            </span>
                        </span>
                    </span>
                    <span class="myMusicTrackCoverEqualizer">
                        <span></span>
                        <span></span>
                        <span></span>
                        <span></span>
                    </span>
                </span>
            </button>
            <div class=body_class>
                {title_row}
                <span class=artist_class>{artist}</span>
            </div>
            <span class=duration_class aria-label="Длительность">{duration}</span>
            <button type="button" class=action_class aria-label=remove_label>
                <svg
                    width="18"
                    height="18"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="1.5"
                    aria-hidden="true"
                >
                    <path d="M18 6 6 18M6 6l12 12" stroke-linecap="round"/>
                </svg>
            </button>
            <div class=more_wrap_class>
                <button
                    type="button"
                    class=more_button_class
                    title="Ещё"
                    aria-label=more_label
                    aria-haspopup="dialog"
                    aria-expanded="false"
                >
                    <span class="myMusicTrackMoreGlyph" aria-hidden="true">
                        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                            <circle cx="12" cy="6" r="1.5"/>
                            <circle cx="12" cy="12" r="1.5"/>
                            <circle cx="12" cy="18" r="1.5"/>
                        </svg>
                    </span>
                </button>
            </div>
        </li>
    }
    .into_any()
}

/// `/music/artist/{artistUuid}`: the source artist header (kicker, name, track
/// counter, optional profile link and the inert listen button) above the
/// divider and the first page of the artist's tracks.
///
/// The page is server-rendered upstream data; the page is SSR-only, so no
/// element carries a hydration node id. The track container keeps its declared
/// box in the empty state and shows the source empty sentence inside it.
#[cfg(feature = "leptos-ssr")]
fn music_artist_children(page: MusicArtistContent) -> Vec<AnyView> {
    let MusicArtistContent {
        artist,
        tracks,
        total_count,
    } = page;
    let heading = artist.display_name;
    let counter = if artist.tracks_count == 0 {
        total_count
    } else {
        artist.tracks_count
    };
    let count = music_track_count_label(counter);
    let initial = heading
        .trim()
        .chars()
        .next()
        .map(|first| first.to_uppercase().to_string())
        .unwrap_or_else(|| "A".to_string());
    let profile = artist.linked_user_uuid.map(|uuid| {
        view! {
            <a
                class="flora-music-artist__profile flora-trellis-web-music_artist-profile flora-type-15"
                href=format!("/profile/{uuid}")
            >
                "Профиль"
            </a>
        }
        .into_any()
    });
    let empty = tracks.is_empty();
    let has_more = (tracks.len() as u32) < total_count;
    let rows: Vec<AnyView> = tracks
        .into_iter()
        .map(|track| {
            music_detail_track_row(
                "flora-music-artist",
                "flora-trellis-web-music_artist",
                track,
            )
        })
        .collect();
    let list = if empty {
        view! {
            <p class="flora-music-artist__empty playlistEmptyHint">
                "У этого артиста пока нет треков."
            </p>
        }
        .into_any()
    } else {
        view! {
            <section class="myMusicTracksSection" aria-label="Треки">
                <ul class="myMusicTracksList">{rows}</ul>
            </section>
        }
        .into_any()
    };
    let mut children = vec![
        music_close_link("/music", "Закрыть артиста"),
        view! {
            <div class="flora-music-artist__hero">
                <div class="flora-music-artist__cover" aria-hidden="true">
                    <span class="flora-music-artist__cover-initial">{initial}</span>
                </div>
                <div class="flora-music-artist__side">
                    <div class="flora-music-artist__info">
                        <p class="flora-music-artist__kicker flora-trellis-web-music_artist-kicker flora-type-15">
                            "Артист"
                        </p>
                        <h1 class="flora-music-artist__title flora-trellis-web-music_artist-title">
                            {heading}
                        </h1>
                        {profile}
                        <p class="flora-music-artist__meta flora-trellis-web-music_artist-meta flora-type-15">
                            <span class="flora-music-artist__count">{count}</span>
                        </p>
                    </div>
                    <div
                        class="flora-music-artist__actions flora-trellis-web-music_artist-actions"
                        aria-label="Действия с артистом"
                    >
                        <button
                            type="button"
                            class="flora-music-artist__listen"
                            aria-pressed="false"
                            disabled=empty
                        >
                            {music_play_icon("flora-music__play-icon")}
                            <span>"Слушать"</span>
                        </button>
                    </div>
                </div>
            </div>
        }
        .into_any(),
        view! { <hr class="flora-music-artist__divider flora-trellis-web-music_artist-divider"/> }
            .into_any(),
        view! {
            <div class="flora-music-artist__tracks flora-trellis-web-music_artist-tracks">
                {list}
            </div>
        }
        .into_any(),
    ];
    if has_more {
        children.push(
            view! {
                <button type="button" class="artistTracksMoreBtn flora-type-15">
                    "Показать ещё"
                </button>
            }
            .into_any(),
        );
    }
    children
}

/// `/music/playlist/{playlistId}`: the source playlist header (plain cover
/// tile, kicker, title, author line, track counter and the inert actions)
/// above the divider and the playlist tracks.
///
/// The page is server-rendered upstream data; the page is SSR-only, so no
/// element carries a hydration node id. The track container keeps its declared
/// box in the empty state and shows the source empty sentence inside it.
#[cfg(feature = "leptos-ssr")]
fn music_playlist_children(page: MusicPlaylistContent) -> Vec<AnyView> {
    let MusicPlaylistContent { playlist, author } = page;
    let heading = playlist.title;
    let count = music_track_count_label(playlist.track_count);
    let variant = playlist.variant;
    let cover = playlist.cover;
    let can_delete = playlist.can_delete;
    let empty = playlist.tracks.is_empty();
    let rows: Vec<AnyView> = playlist
        .tracks
        .into_iter()
        .map(|track| {
            music_detail_track_row(
                "flora-music-playlist",
                "flora-trellis-web-music_playlist",
                track,
            )
        })
        .collect();
    let list = if empty {
        view! {
            <p class="flora-music-playlist__empty playlistEmptyHint">
                "В этом плейлисте пока нет треков."
            </p>
        }
        .into_any()
    } else {
        view! {
            <section class="myMusicTracksSection" aria-label="Треки">
                <ul class="myMusicTracksList">{rows}</ul>
            </section>
        }
        .into_any()
    };
    let mut children = vec![music_close_link("/music", "Закрыть плейлист")];
    if can_delete {
        children.push(
            view! {
                <div class="flora-music-playlist__header">
                    <button type="button" class="flora-music-playlist__delete">
                        "Удалить"
                    </button>
                </div>
            }
            .into_any(),
        );
    }
    children.push(
        view! {
            <div class="flora-music-playlist__hero">
                <div
                    class="flora-music-playlist__cover flora-trellis-web-music_playlist-cover"
                    data-variant=variant
                    data-cover=cover
                    aria-hidden="true"
                >
                    <span class="flora-music-playlist__cover-bg"></span>
                </div>
                <div class="flora-music-playlist__side">
                    <div class="flora-music-playlist__info">
                        <p class="flora-music-playlist__kicker flora-trellis-web-music_playlist-kicker flora-type-15">
                            "Плейлист"
                        </p>
                        <h1 class="flora-music-playlist__title flora-trellis-web-music_playlist-title">
                            {heading}
                        </h1>
                        <p class="flora-music-playlist__author flora-trellis-web-music_playlist-author flora-type-15">
                            {author}
                        </p>
                        <p class="flora-music-playlist__meta flora-trellis-web-music_playlist-meta flora-type-15">
                            {count}
                        </p>
                    </div>
                    <div
                        class="flora-music-playlist__actions flora-trellis-web-music_playlist-actions"
                        aria-label="Действия с плейлистом"
                    >
                        <button
                            type="button"
                            class="flora-music-playlist__listen"
                            aria-pressed="false"
                            disabled=empty
                        >
                            {music_play_icon("flora-music__play-icon")}
                            <span>"Слушать"</span>
                        </button>
                        <button
                            type="button"
                            class="flora-music-playlist__action"
                            aria-label="Лайкнуть плейлист"
                        >
                            <svg
                                class="flora-music-playlist__action-icon"
                                viewBox="0 0 24 24"
                                fill="none"
                                aria-hidden="true"
                            >
                                <path
                                    d="M12 20s-7-4.4-7-10.1A3.9 3.9 0 0 1 12 7.5a3.9 3.9 0 0 1 7 2.4C19 15.6 12 20 12 20z"
                                    stroke="currentColor"
                                    stroke-width="1.6"
                                    stroke-linecap="round"
                                    stroke-linejoin="round"
                                />
                            </svg>
                        </button>
                        <button
                            type="button"
                            class="flora-music-playlist__action"
                            aria-label="Скачать плейлист"
                        >
                            <svg
                                class="flora-music-playlist__action-icon"
                                viewBox="0 0 24 24"
                                fill="none"
                                aria-hidden="true"
                            >
                                <path
                                    d="M12 4.5v9m0 0 4-4m-4 4-4-4M5.5 18.5h13"
                                    stroke="currentColor"
                                    stroke-width="1.6"
                                    stroke-linecap="round"
                                    stroke-linejoin="round"
                                />
                            </svg>
                        </button>
                        <button
                            type="button"
                            class="flora-music-playlist__action"
                            aria-label="Ещё"
                        >
                            <svg
                                class="flora-music-playlist__action-icon"
                                viewBox="0 0 24 24"
                                fill="none"
                                aria-hidden="true"
                            >
                                <path
                                    d="M6.5 12h.01M12 12h.01M17.5 12h.01"
                                    stroke="currentColor"
                                    stroke-width="2.4"
                                    stroke-linecap="round"
                                    stroke-linejoin="round"
                                />
                            </svg>
                        </button>
                    </div>
                </div>
            </div>
        }
        .into_any(),
    );
    children.push(
        view! {
            <hr class="flora-music-playlist__divider flora-trellis-web-music_playlist-divider"/>
        }
        .into_any(),
    );
    children.push(
        view! {
            <div class="flora-music-playlist__tracks flora-trellis-web-music_playlist-tracks">
                {list}
            </div>
        }
        .into_any(),
    );
    children
}

/// Owned-communities empty surface: the source "not found" sentence with its
/// link back to the list. No data is fetched.
fn communities_own_children(own: CommunitiesOwnContent) -> Vec<AnyView> {
    let CommunitiesOwnContent {
        empty,
        link_label,
        link_href,
    } = own;
    // The trailing space keeps the source sentence and the link in one text
    // run: "Сообщество не найдено. К списку".
    vec![
        view! {
            <p class="flora-page__empty flora-trellis-web-communities_own-empty">
                {format!("{empty} ")}
                <a class="flora-nav-link" href=link_href>{link_label}</a>
            </p>
        }
        .into_any(),
    ]
}

fn login_icon_envelope() -> AnyView {
    view! {
        <svg class="flora-login__icon-svg" viewBox="0 0 18 18" fill="none" aria-hidden="true">
            <path
                d="M1 3h16v12H1V3Zm0 0 8 6 8-6"
                stroke="currentColor"
                stroke-width="1.2"
                stroke-linejoin="round"
            />
        </svg>
    }
    .into_any()
}

fn login_icon_lock() -> AnyView {
    view! {
        <svg
            class="flora-login__icon-svg flora-login__password-icon-svg"
            viewBox="0 0 18 18"
            fill="none"
            aria-hidden="true"
        >
            <path
                d="M5 8h8c.6 0 1 .4 1 1v6c0 .6-.4 1-1 1H5c-.6 0-1-.4-1-1V9c0-.6.4-1 1-1Zm1 0V6.2C6 4.5 7.3 3.2 9 3.2s3 1.3 3 2.8V8"
                stroke="currentColor"
                stroke-width="1.2"
                stroke-linecap="round"
                stroke-linejoin="round"
            />
        </svg>
    }
    .into_any()
}

fn login_icon_eye_off() -> AnyView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" aria-hidden="true">
            <path
                d="M1 12s4.5-7.5 11-7.5S23 12 23 12s-4.5 7.5-11 7.5S1 12 1 12Z"
                stroke="currentColor"
                stroke-width="1.3"
                stroke-linecap="round"
                stroke-linejoin="round"
            />
            <path
                d="M15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 0 1 7 0Z"
                stroke="currentColor"
                stroke-width="1.3"
                stroke-linecap="round"
                stroke-linejoin="round"
            />
            <path
                d="M3.5 3.5 20.5 20.5"
                stroke="currentColor"
                stroke-width="1.3"
                stroke-linecap="round"
            />
        </svg>
    }
    .into_any()
}

#[allow(clippy::too_many_arguments)]
fn login_field_block(
    id: &'static str,
    name: &'static str,
    input_type: &'static str,
    autocomplete: &'static str,
    inputmode: Option<&'static str>,
    icon_class: &'static str,
    icon: AnyView,
    placeholder: String,
    label: String,
    trailing: Option<AnyView>,
) -> AnyView {
    let icon_wrap_class = format!("flora-login__icon-cell {icon_class}");
    let underline_class = if icon_class.contains("password") {
        "flora-login__underline-track flora-login__password-underline-track"
    } else if icon_class.contains("code") {
        "flora-login__underline-track flora-login__code-underline-track"
    } else {
        "flora-login__underline-track flora-login__email-underline-track"
    };
    view! {
        <div class="flora-login__field-block">
            <div class="flora-login__field-row">
                <div class=icon_wrap_class>{icon}</div>
                <div class="flora-login__field-input-wrap">
                    <input
                        id=id
                        name=name
                        type=input_type
                        autocomplete=autocomplete
                        inputmode=inputmode
                        class="flora-login__field-input"
                        placeholder=placeholder
                        aria-label=label
                        data-flora-mono-text=""
                        required=true
                    />
                    {trailing}
                </div>
            </div>
            <div class=underline_class>
                <span class="flora-login__underline-active"></span>
            </div>
        </div>
    }
    .into_any()
}

fn login_password_toggle() -> AnyView {
    view! {
        <button
            type="button"
            class="flora-login__password-toggle"
            aria-label="Показать пароль"
        >
            {login_icon_eye_off()}
        </button>
    }
    .into_any()
}

fn login_children(login: LoginContent) -> Vec<AnyView> {
    let LoginContent {
        form_label,
        identifier_label,
        identifier_placeholder,
        email_label,
        code_label,
        code_placeholder,
        password_label,
        confirm_password_label,
        two_factor_label,
        two_factor_placeholder,
        submit_label,
        submit_two_factor_label,
        create_account_label,
        restore_password_label,
        back_to_login_label,
        has_account_label,
        dev_code_hint,
        notice,
        error,
        action,
        form_id,
        form_token,
        csrf_token,
        two_factor,
        mode,
        flow_token,
        ..
    } = login;
    let mode = if mode == LoginMode::Login && two_factor {
        LoginMode::TwoFactor
    } else {
        mode
    };
    let submit_text = if mode == LoginMode::TwoFactor {
        submit_two_factor_label
    } else {
        submit_label
    };
    let logo = view! {
        <div class="flora-login__logo-row" aria-label="FLORA ID">
            <span class="flora-login__logo-letter" data-flora-mono-text="">{"F"}</span>
            <span class="flora-login__logo-letter" data-flora-mono-text="">{"L"}</span>
            <span class="flora-login__logo-letter" data-flora-mono-text="">{"O"}</span>
            <span class="flora-login__logo-letter" data-flora-mono-text="">{"R"}</span>
            <span class="flora-login__logo-letter" data-flora-mono-text="">{"A"}</span>
            <span class="flora-login__logo-letter flora-login__logo-id-first" data-flora-mono-text="">{"I"}</span>
            <span class="flora-login__logo-letter" data-flora-mono-text="">{"D"}</span>
        </div>
    }
    .into_any();
    let mut fields: Vec<AnyView> = Vec::new();
    match mode {
        LoginMode::Login | LoginMode::TwoFactor => {
            fields.push(login_field_block(
                "login-identifier",
                "identifier",
                "text",
                "username",
                None,
                "flora-login__email-icon-cell",
                login_icon_envelope(),
                identifier_placeholder,
                identifier_label,
                None,
            ));
            let trailing = (mode == LoginMode::Login).then(login_password_toggle);
            fields.push(login_field_block(
                "login-password",
                "password",
                "password",
                "current-password",
                None,
                "flora-login__password-icon-cell",
                login_icon_lock(),
                password_label.clone(),
                password_label,
                trailing,
            ));
            if mode == LoginMode::TwoFactor {
                fields.push(login_field_block(
                    "login-two-factor",
                    "two_factor_code",
                    "text",
                    "one-time-code",
                    Some("numeric"),
                    "flora-login__code-icon-cell",
                    login_icon_lock(),
                    two_factor_placeholder,
                    two_factor_label,
                    None,
                ));
            }
        }
        LoginMode::Register => {
            fields.push(login_field_block(
                "login-email",
                "email",
                "email",
                "email",
                None,
                "flora-login__email-icon-cell",
                login_icon_envelope(),
                email_label.clone(),
                email_label,
                None,
            ));
            fields.push(login_field_block(
                "login-password",
                "password",
                "password",
                "new-password",
                None,
                "flora-login__password-icon-cell",
                login_icon_lock(),
                password_label.clone(),
                password_label,
                Some(login_password_toggle()),
            ));
            fields.push(login_field_block(
                "login-confirm-password",
                "confirm_password",
                "password",
                "new-password",
                None,
                "flora-login__code-icon-cell",
                login_icon_lock(),
                confirm_password_label.clone(),
                confirm_password_label,
                None,
            ));
        }
        LoginMode::Verify | LoginMode::ResetCode => {
            fields.push(login_field_block(
                "login-code",
                "code",
                "text",
                "one-time-code",
                Some("numeric"),
                "flora-login__email-icon-cell",
                login_icon_envelope(),
                code_placeholder,
                code_label,
                None,
            ));
        }
        LoginMode::ResetEmail => {
            fields.push(login_field_block(
                "login-email",
                "email",
                "email",
                "email",
                None,
                "flora-login__email-icon-cell",
                login_icon_envelope(),
                email_label.clone(),
                email_label,
                None,
            ));
        }
        LoginMode::ResetPassword => {
            fields.push(login_field_block(
                "login-password",
                "password",
                "password",
                "new-password",
                None,
                "flora-login__email-icon-cell",
                login_icon_lock(),
                password_label.clone(),
                password_label,
                Some(login_password_toggle()),
            ));
            fields.push(login_field_block(
                "login-confirm-password",
                "confirm_password",
                "password",
                "new-password",
                None,
                "flora-login__password-icon-cell",
                login_icon_lock(),
                confirm_password_label.clone(),
                confirm_password_label,
                None,
            ));
        }
    }
    if let Some(notice) = notice {
        fields.push(
            view! { <p class="flora-form__notice" role="status" data-flora-mono-text="">{notice}</p> }
                .into_any(),
        );
    }
    if let Some(hint) = dev_code_hint {
        fields.push(view! { <p class="flora-login__hint" role="status">{hint}</p> }.into_any());
    }
    if let Some(error) = error {
        fields.push(
            view! { <p role="alert" class="flora-form__error" data-flora-mono-text="">{error}</p> }
                .into_any(),
        );
    }
    fields.push(
        view! {
            <button type="submit" class="flora-login__submit" data-flora-mono-text="">
                {submit_text}
            </button>
        }
        .into_any(),
    );
    let flow_input =
        flow_token.map(|token| view! { <HiddenInput name="flow_token" value=token/> }.into_any());
    let form = view! {
        <form
            class="flora-login__form-stack"
            action=action
            method="post"
            aria-label=form_label
            autocomplete="off"
            novalidate=true
        >
            <HiddenInput name="__flora_form_id" value=form_id/>
            <HiddenInput name="__flora_form_token" value=form_token/>
            <HiddenInput name="__flora_csrf" value=csrf_token/>
            // Must stay empty; the shell rejects a filled honeypot (P0-D11).
            <HiddenInput name="__flora_website" value=""/>
            {flow_input}
            {fields}
        </form>
    }
    .into_any();
    let two_factor_attr = (mode == LoginMode::TwoFactor).then_some("true");
    let three_fields_attr = (mode == LoginMode::Register).then_some("true");
    let links = match mode {
        LoginMode::Login | LoginMode::TwoFactor => view! {
            <div class="flora-login__links">
                <a class="flora-login__link-accent" href="/login?mode=register" data-flora-mono-text="">
                    {create_account_label}
                </a>
                <span class="flora-login__link-muted" aria-hidden="true" data-flora-mono-text="">
                    {"·"}
                </span>
                <a class="flora-login__link-muted" href="/login?mode=reset" data-flora-mono-text="">
                    {restore_password_label}
                </a>
            </div>
        }
        .into_any(),
        LoginMode::Register => view! {
            <div class="flora-login__links">
                <a class="flora-login__link-muted" href="/login" data-flora-mono-text="">
                    {has_account_label}
                </a>
            </div>
        }
        .into_any(),
        LoginMode::Verify | LoginMode::ResetEmail | LoginMode::ResetCode
        | LoginMode::ResetPassword => view! {
            <div class="flora-login__links">
                <a class="flora-login__link-muted" href="/login" data-flora-mono-text="">
                    {back_to_login_label}
                </a>
            </div>
        }
        .into_any(),
    };
    let form_box = view! {
        <div
            class="flora-trellis-web-login-form"
            data-two-factor=two_factor_attr
            data-login-three-fields=three_fields_attr
        >
            {form}
            {links}
        </div>
    }
    .into_any();
    vec![logo, form_box]
}

fn error_children(error: ErrorContent) -> Vec<AnyView> {
    let ErrorContent {
        heading: heading_text,
        body,
        back_label,
    } = error;
    let mut children = vec![heading(heading_text)];
    if let Some(body) = body {
        children.push(view! { <p class="flora-page__intro">{body}</p> }.into_any());
    }
    children.push(back_link(back_label));
    children
}

fn back_link(label: String) -> AnyView {
    let id = hydration::link_node("back", FEED_HREF).dom_attr();
    view! {
        <p class="flora-profile__back">
            <a class="flora-nav-link" href=FEED_HREF data-flora-id=id>{label}</a>
        </p>
    }
    .into_any()
}

fn pagination_view(pagination: Pagination) -> AnyView {
    let Pagination {
        aria_label,
        previous,
        next,
        status,
    } = pagination;
    let previous = previous.map(|link| {
        let id = hydration::link_node("pagination", &link.href).dom_attr();
        view! { <a class="flora-nav-link" href=link.href rel="prev" data-flora-id=id>{link.label}</a> }
            .into_any()
    });
    let next = next.map(|link| {
        let id = hydration::link_node("pagination", &link.href).dom_attr();
        view! { <a class="flora-nav-link" href=link.href rel="next" data-flora-id=id>{link.label}</a> }
            .into_any()
    });
    view! {
        <nav class="flora-pagination flora-trellis-web-feed-pagination" aria-label=aria_label>
            {previous}
            <span class="flora-pagination__status">{status}</span>
            {next}
        </nav>
    }
    .into_any()
}

#[cfg(all(test, feature = "leptos-ssr"))]
mod tests {
    use super::*;
    use crate::content::{
        AccountRender, CommunityCard, CommunityProfileCard, CommunitySettingsCard,
        EnrollmentRender, ErrorKind, LoginErrorKind, LoginRender, MusicArtistCard,
        MusicCollectionCard, MusicGenreCard, MusicGenreLinkSource, MusicHubCard, MusicPlaylistCard,
        MusicSubgenreSourceCard, MusicTrackSourceCard, NotificationRow, NotificationsRender,
        PageData, Route, SettingsErrorKind, SettingsFormRender, SettingsRender, Theme, resolve,
        resolve_communities, resolve_community, resolve_community_settings, resolve_messages,
        resolve_music_artist, resolve_music_genre, resolve_music_hub, resolve_music_playlist,
    };
    use crate::i18n::Locale;

    fn feed_request(page: usize) -> PageData {
        PageData {
            route: Route::Feed { page },
            locale: Locale::En,
            origin: "https://social.flora-s.net".to_string(),
            theme: Theme::Dark,
            login: None,
            account: None,
            settings: None,
            compose: None,
            notifications: None,
        }
    }

    #[test]
    fn blocked_account_renders_wall_instead_of_dashboard() {
        let mut request = feed_request(1);
        request.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            account_blocked: true,
            account_blocked_until: "2026-12-31T00:00:00Z".to_string(),
            ..AccountRender::default()
        });
        let html = body(
            resolve(&request).expect("feed content"),
            hydration::attributes(&request).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(html.contains("class=\"flora-blocked-wall\""));
        assert!(html.contains("Аккаунт заблокирован"));
        assert!(html.contains("Блокировка действует до 31 декабря 2026 г."));
        assert!(!html.contains("data-flora-shell=\"dashboard\""));
        assert!(!html.contains("class=\"flora-site-header\""));
        assert!(html.contains("action=\"/logout\""));
        assert!(html.contains("__flora_csrf"));
    }

    #[test]
    fn blocked_account_keeps_public_pages_without_wall() {
        let mut request = feed_request(1);
        request.route = Route::Rules;
        request.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            account_blocked: true,
            ..AccountRender::default()
        });
        let html = body(
            resolve(&request).expect("rules content"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert!(!html.contains("flora-blocked-wall"));
        assert!(html.contains("flora-site-header--public"));
    }

    #[test]
    fn body_emits_hydration_root_ids_and_payload() {
        let data = feed_request(1);
        let content = resolve(&data).expect("content");
        let hydration = hydration::attributes(&data).expect("hydration");
        let html = body(content, hydration.clone()).into_view().to_html();
        assert!(html.contains("id=\"flora-main\""));
        assert!(html.contains("data-flora-theme=\"dark\""));
        assert!(html.contains(&format!("{}=\"", hydration::PAYLOAD_ATTR)));
        assert!(html.contains(&format!(
            "{}=\"{}\"",
            hydration::SIGNATURE_ATTR,
            hydration.signature
        )));
        assert!(
            html.contains("class=\"flora-ui-list flora-feed__list flora-trellis-web-feed-list\"")
        );
        assert!(html.contains("class=\"flora-trellis-web-feed-post\""));
        assert!(html.matches("data-flora-id=\"").count() > 5);
        assert!(!html.contains("<script"));
        assert!(!html.contains(" style=\""));
    }

    #[test]
    fn feed_post_reactions_render_controls_only_for_a_signed_in_viewer() {
        let anonymous_html = body(
            resolve(&feed_request(1)).expect("feed content"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert!(!anonymous_html.contains("data-flora-post-like"));
        assert!(!anonymous_html.contains("data-flora-post-repost"));

        let mut signed_in = feed_request(1);
        signed_in.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            ..AccountRender::default()
        });
        let content = resolve(&signed_in).expect("feed content");
        let post_uuid = match &content.body {
            Body::Feed(feed) => feed.posts[0].post_uuid.clone(),
            _ => panic!("feed body"),
        };
        let html = body(
            content,
            hydration::attributes(&signed_in).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(html.contains(&format!("data-flora-post-like=\"{post_uuid}\"")));
        assert!(
            html.contains(&format!("data-flora-post-repost=\"{post_uuid}\"")),
            "the repost button carries the reaction uuid"
        );
        assert!(html.contains("data-flora-liked=\"false\""));
        assert!(html.contains("data-flora-csrf=\"csrf-value\""));
        assert!(html.contains("data-flora-label-like=\"Лайкнуть пост\""));
        assert!(html.contains("data-flora-label-unrepost=\"Убрать репост\""));
        assert!(html.contains("data-flora-post-menu=\"true\""));
        assert!(html.contains("class=\"flora-parity-feed-menu\""));
        assert!(
            html.contains(&format!("data-flora-post-not-interested=\"{post_uuid}\"")),
            "the post menu carries the not-interested action"
        );
    }

    #[test]
    fn feed_menu_actions_render_for_a_signed_in_viewer() {
        use crate::content::{FeedKindSource, FeedPageSource, FeedPostSource, resolve_feed};

        let mut request = feed_request(1);
        request.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            ..AccountRender::default()
        });
        let post = FeedPostSource {
            post_uuid: "0191a000-0000-7000-8000-000000000001".to_string(),
            content: "Hello".to_string(),
            created_at: "2026-11-24T09:00:00Z".to_string(),
            time_label: "2 ч".to_string(),
            author_username: "alice".to_string(),
            author_user_uuid: "0191a000-0000-7000-8000-0000000000a1".to_string(),
            author_display_name: "Alice".to_string(),
            author_avatar_uuid: None,
            author_account_blocked: false,
            community_name: None,
            community_id: None,
            community_slug: None,
            community_avatar_uuid: None,
            image_uuids: Vec::new(),
            video: None,
            likes_count: 0,
            comments_count: 0,
            reposts_count: 0,
            views_count: 0,
            liked: false,
            reposted: false,
            has_commented: false,
            followed_reposts: Vec::new(),
        };
        let source = FeedPageSource {
            items: vec![post],
            has_more: false,
            next_cursor: None,
            has_previous: false,
            kind: FeedKindSource::Recommendations,
            search_query: String::new(),
        };
        let content = resolve_feed(&request, source).expect("feed");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(
            html.contains("data-flora-hide-author=\"0191a000-0000-7000-8000-0000000000a1\""),
            "the post menu carries the author-hide action"
        );
        assert!(
            html.contains(
                "data-flora-post-not-interested=\"0191a000-0000-7000-8000-000000000001\""
            ),
            "the post menu carries the not-interested action"
        );
        assert!(html.contains(">Скрыть автора</button>"));
        assert!(!html.contains("data-flora-dismiss-community="));
    }

    #[test]
    fn feed_menu_offers_delete_for_own_posts_and_controls_for_others() {
        use crate::content::{FeedKindSource, FeedPageSource, FeedPostSource, resolve_feed};

        fn menu_html(viewer: &str, author_username: &str) -> String {
            let mut request = feed_request(1);
            request.account = Some(AccountRender {
                csrf_token: "csrf-value".to_string(),
                username: viewer.to_string(),
                ..AccountRender::default()
            });
            let source = FeedPageSource {
                items: vec![FeedPostSource {
                    post_uuid: "0191a000-0000-7000-8000-000000000001".to_string(),
                    content: "Hello".to_string(),
                    created_at: "2026-11-24T09:00:00Z".to_string(),
                    time_label: "2 ч".to_string(),
                    author_username: author_username.to_string(),
                    author_user_uuid: "0191a000-0000-7000-8000-0000000000a1".to_string(),
                    author_display_name: "Alice".to_string(),
                    author_avatar_uuid: None,
                    author_account_blocked: false,
                    community_name: None,
                    community_id: None,
                    community_slug: None,
                    community_avatar_uuid: None,
                    image_uuids: Vec::new(),
                    video: None,
                    likes_count: 0,
                    comments_count: 0,
                    reposts_count: 0,
                    views_count: 0,
                    liked: false,
                    reposted: false,
                    has_commented: false,
                    followed_reposts: Vec::new(),
                }],
                has_more: false,
                next_cursor: None,
                has_previous: false,
                kind: FeedKindSource::Recommendations,
                search_query: String::new(),
            };
            let content = resolve_feed(&request, source).expect("feed");
            body(content, HydrationAttributes::ssr_only())
                .into_view()
                .to_html()
        }

        let own = menu_html("Alice", "@alice");
        assert!(
            own.contains("data-flora-post-delete=\"0191a000-0000-7000-8000-000000000001\""),
            "own post carries the delete action"
        );
        assert!(own.contains("Удалить пост"));
        assert!(!own.contains("data-flora-post-not-interested="));
        assert!(!own.contains("data-flora-hide-author="));

        let foreign = menu_html("alice", "bob");
        assert!(
            foreign.contains(
                "data-flora-post-not-interested=\"0191a000-0000-7000-8000-000000000001\""
            )
        );
        assert!(foreign.contains("data-flora-hide-author="));
        assert!(!foreign.contains("data-flora-post-delete="));
        assert!(!foreign.contains("Удалить пост"));
    }

    #[test]
    fn feed_comment_controls_carry_uuid_viewer_and_csrf() {
        use crate::content::{FeedKindSource, FeedPageSource, FeedPostSource, resolve_feed};

        let mut request = feed_request(1);
        request.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            username: "alice".to_string(),
            ..AccountRender::default()
        });
        let source = FeedPageSource {
            items: vec![FeedPostSource {
                post_uuid: "0191a000-0000-7000-8000-000000000001".to_string(),
                content: "Hello".to_string(),
                created_at: "2026-11-24T09:00:00Z".to_string(),
                time_label: "1 ч".to_string(),
                author_username: "alice".to_string(),
                author_user_uuid: "0191a000-0000-7000-8000-0000000000a1".to_string(),
                author_display_name: "Alice".to_string(),
                author_avatar_uuid: None,
                author_account_blocked: false,
                community_name: None,
                community_id: None,
                community_slug: None,
                community_avatar_uuid: None,
                image_uuids: Vec::new(),
                video: None,
                likes_count: 0,
                comments_count: 0,
                reposts_count: 0,
                views_count: 0,
                liked: false,
                reposted: false,
                has_commented: false,
                followed_reposts: Vec::new(),
            }],
            has_more: false,
            next_cursor: None,
            has_previous: false,
            kind: FeedKindSource::Recommendations,
            search_query: String::new(),
        };
        let content = resolve_feed(&request, source).expect("feed");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(
            html.contains("data-flora-post-comments=\"0191a000-0000-7000-8000-000000000001\""),
            "comment button carries the post uuid"
        );
        assert!(
            html.contains("data-flora-comments-region=\"0191a000-0000-7000-8000-000000000001\"")
        );
        assert!(html.contains("data-flora-viewer=\"alice\""));
        assert!(html.contains("data-flora-csrf=\"csrf-value\""));

        let anonymous = feed_request(1);
        let anon_html = body(
            resolve(&anonymous).expect("feed content"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert!(!anon_html.contains("data-flora-post-comments="));
        assert!(!anon_html.contains("data-flora-comments-region="));
    }

    #[test]
    fn chrome_renders_public_and_dashboard_header_variants() {
        let mut public = feed_request(1);
        public.route = Route::Rules;
        let public_html = body(
            resolve(&public).expect("rules content"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert!(public_html.contains("class=\"flora-site-header flora-site-header--public\""));
        assert!(public_html.contains("class=\"flora-logo-mark\""));
        assert!(public_html.contains("class=\"flora-logo-mark__glyph\""));
        assert!(public_html.contains("class=\"flora-brand__text\">Flora</span>"));
        assert!(public_html.contains("href=\"/login\""));
        assert!(!public_html.contains("action=\"/logout\""));
        assert!(!public_html.contains("flora-skip-link"));
        assert!(!public_html.contains("flora-site-footer"));

        let mut signed_in = feed_request(1);
        signed_in.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            ..AccountRender::default()
        });
        let signed_in_html = body(
            resolve(&signed_in).expect("feed content"),
            hydration::attributes(&signed_in).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(signed_in_html.contains("class=\"flora-site-header\""));
        assert!(signed_in_html.contains("data-flora-shell=\"dashboard\""));
        assert!(!signed_in_html.contains("flora-site-header--public"));
        assert!(signed_in_html.contains("class=\"flora-logo-mark\""));
        assert!(signed_in_html.contains("class=\"flora-nav-icon\""));
        assert!(!signed_in_html.contains("flora-skip-link"));
        assert!(!signed_in_html.contains("action=\"/logout\""));
    }

    #[test]
    fn dashboard_sidebar_renders_unread_badges_and_avatar_fallback() {
        let mut data = feed_request(1);
        data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            display_name: "Local QA".to_string(),
            username: "localqa".to_string(),
            avatar_uuid: Some("avatar-1".to_string()),
            unread_messages: 1,
            unread_notifications: 3,
            ..AccountRender::default()
        });
        let html = body(
            resolve(&data).expect("feed content"),
            hydration::attributes(&data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(html.contains("src=\"/api/auth/avatar/avatar-1?fmt=png\""));
        assert!(!html.contains("flora-dash-user__initials"));
        assert!(!html.contains("action=\"/logout\""));
        assert_eq!(html.matches("flora-dash-nav__badge").count(), 2);
        assert!(html.contains("aria-label=\"Непрочитанных: 1\""));
        assert!(html.contains("aria-label=\"Непрочитанных: 3\""));

        let mut fallback = feed_request(1);
        fallback.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            display_name: "Local QA".to_string(),
            username: "localqa".to_string(),
            ..AccountRender::default()
        });
        let fallback_html = body(
            resolve(&fallback).expect("feed content"),
            hydration::attributes(&fallback).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(fallback_html.contains("flora-dash-user__initials"));
        assert!(fallback_html.contains(">LO</span>"));
        assert!(!fallback_html.contains("flora-dash-nav__badge"));
    }

    #[test]
    fn feed_body_carries_the_trellis_web_pilot_classes() {
        let mut data = feed_request(1);
        data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            ..AccountRender::default()
        });
        let content = resolve(&data).expect("content");
        let Body::Feed(feed) = &content.body else {
            panic!("feed body");
        };
        let expected_posts = feed.posts.len();
        let hydration = hydration::attributes(&data).expect("hydration");
        let html = body(content, hydration).into_view().to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-feed\""));
        for class in [
            "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-feed-title",
            "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-feed-intro",
            "flora-profile__links flora-trellis-web-feed-compose",
            "flora-ui-list flora-feed__list flora-trellis-web-feed-list",
            "class=\"flora-trellis-web-feed-post\"",
            "flora-pagination flora-trellis-web-feed-pagination",
        ] {
            assert!(html.contains(class), "missing pilot class {class}");
        }
        assert_eq!(
            html.matches("class=\"flora-trellis-web-feed-post\"")
                .count(),
            expected_posts,
            "one generated box class per rendered post"
        );
    }

    #[test]
    fn other_surfaces_stay_outside_the_feed_trellis_scope() {
        for route in [
            Route::Profile {
                username: "alice".to_string(),
            },
            Route::People { query: None },
            Route::Rules,
        ] {
            let mut data = feed_request(1);
            data.route = route;
            let content = resolve(&data).expect("content");
            let hydration = hydration::attributes(&data).expect("hydration");
            let html = body(content, hydration).into_view().to_html();
            assert!(
                !html.contains("flora-trellis-web-feed"),
                "{} must not carry the feed pilot scope",
                data.route.key()
            );
        }
    }

    #[test]
    fn rules_body_carries_the_trellis_web_rules_classes() {
        let mut data = feed_request(1);
        data.route = Route::Rules;
        let content = resolve(&data).expect("content");
        let Body::Rules(rules) = &content.body else {
            panic!("rules body");
        };
        let expected_rules = rules.rules.len();
        let hydration = hydration::attributes(&data).expect("hydration");
        let html = body(content, hydration).into_view().to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-rules\""));
        for class in [
            "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-rules-title",
            "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-rules-intro",
            "flora-ui-list flora-rules__list flora-trellis-web-rules-list",
        ] {
            assert!(html.contains(class), "missing rules class {class}");
        }
        assert_eq!(
            html.matches("class=\"flora-trellis-web-rules-rule\"")
                .count(),
            expected_rules,
            "one generated box class per rendered rule"
        );
        assert!(html.contains("class=\"flora-rules__hero\""));
        assert!(html.contains("class=\"flora-rules__item-index\""));
        assert!(html.contains("class=\"flora-rules__item-title\""));
        assert!(html.contains("class=\"flora-rules__item-body\""));
        assert!(html.contains("class=\"flora-rules__footer-note\""));
    }

    #[test]
    fn download_body_carries_the_trellis_web_download_classes() {
        let mut data = feed_request(1);
        data.route = Route::Download;
        let content = resolve(&data).expect("content");
        let Body::Download(download) = &content.body else {
            panic!("download body");
        };
        let expected_rows = download.older.len();
        let hydration = hydration::attributes(&data).expect("hydration");
        let html = body(content, hydration).into_view().to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-download\""));
        for class in [
            "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-download-title",
            "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-download-intro",
            "flora-download__cta flora-trellis-web-download-cta",
            "flora-download__meta flora-trellis-web-download-meta",
            "flora-download__versions-heading flora-trellis-web-download-versions_heading",
            "flora-download__list flora-trellis-web-download-versions_list",
        ] {
            assert!(html.contains(class), "missing download class {class}");
        }
        assert_eq!(
            html.matches("class=\"flora-download__row flora-trellis-web-download-version\"")
                .count(),
            expected_rows,
            "one generated box class per rendered older release"
        );
        assert!(html.contains("aria-label=\"Скачать для Android\""));
        assert!(html.contains("aria-labelledby=\"other-versions-heading\""));
        assert!(html.contains("id=\"other-versions-heading\""));
        assert!(html.contains("Скачать Flora Social"));
        assert!(html.contains("Другие версии"));
    }

    #[test]
    fn non_download_surfaces_stay_outside_the_download_trellis_scope() {
        for route in [
            Route::Feed { page: 1 },
            Route::Rules,
            Route::People { query: None },
            Route::Profile {
                username: "alice".to_string(),
            },
        ] {
            let mut data = feed_request(1);
            data.route = route;
            let content = resolve(&data).expect("content");
            let hydration = hydration::attributes(&data).expect("hydration");
            let html = body(content, hydration).into_view().to_html();
            assert!(
                !html.contains("flora-trellis-web-download"),
                "{} must not carry the download scope",
                data.route.key()
            );
        }
    }

    #[test]
    fn profile_body_carries_the_trellis_web_profile_username_classes() {
        let mut data = feed_request(1);
        data.route = Route::Profile {
            username: "alice".to_string(),
        };
        let content = resolve(&data).expect("content");
        let Body::Profile(profile) = &content.body else {
            panic!("profile body");
        };
        let expected_posts = profile.posts.len();
        let hydration = hydration::attributes(&data).expect("hydration");
        let html = body(content, hydration).into_view().to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-profile_username\""));
        for class in [
            "flora-trellis-web-profile_username-avatar",
            "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-profile_username-title",
            "flora-page__intro flora-trellis-web-profile_username-handle",
            "flora-profile__bio flora-trellis-web-profile_username-bio",
            "flora-ui-text flora-ui-text--primary flora-trellis-web-profile_username-posts_heading",
            "flora-ui-list flora-profile__posts flora-trellis-web-profile_username-list",
            "flora-profile__back flora-trellis-web-profile_username-back",
        ] {
            assert!(html.contains(class), "missing profile class {class}");
        }
        assert_eq!(
            html.matches("class=\"flora-ui-card flora-trellis-web-profile_username-profile_post\"")
                .count(),
            expected_posts,
            "one generated box class per rendered profile post"
        );
    }

    #[test]
    fn non_profile_surfaces_stay_outside_the_profile_username_trellis_scope() {
        for route in [
            Route::Feed { page: 1 },
            Route::Rules,
            Route::People { query: None },
        ] {
            let mut data = feed_request(1);
            data.route = route;
            let content = resolve(&data).expect("content");
            let hydration = hydration::attributes(&data).expect("hydration");
            let html = body(content, hydration).into_view().to_html();
            assert!(
                !html.contains("flora-trellis-web-profile_username"),
                "{} must not carry the profile trellis scope",
                data.route.key()
            );
        }
    }

    #[test]
    fn non_rules_surfaces_stay_outside_the_rules_trellis_scope() {
        for route in [
            Route::Feed { page: 1 },
            Route::Profile {
                username: "alice".to_string(),
            },
            Route::People { query: None },
        ] {
            let mut data = feed_request(1);
            data.route = route;
            let content = resolve(&data).expect("content");
            let hydration = hydration::attributes(&data).expect("hydration");
            let html = body(content, hydration).into_view().to_html();
            assert!(
                !html.contains("flora-trellis-web-rules"),
                "{} must not carry the rules trellis scope",
                data.route.key()
            );
        }
    }

    #[test]
    fn people_body_carries_the_trellis_web_people_classes() {
        let mut data = feed_request(1);
        data.route = Route::People { query: None };
        let content = resolve(&data).expect("content");
        let Body::People(people) = &content.body else {
            panic!("people body");
        };
        let expected_people = people.people.len();
        let hydration = hydration::attributes(&data).expect("hydration");
        let html = body(content, hydration).into_view().to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-people\""));
        for class in [
            "flora-trellis-web-people-search",
            "flora-ui-list flora-people__list flora-trellis-web-people-list",
        ] {
            assert!(html.contains(class), "missing people class {class}");
        }
        assert!(!html.contains("flora-trellis-web-people-title"));
        assert!(!html.contains("flora-trellis-web-people-intro"));
        assert!(!html.contains("flora-trellis-web-people-summary"));
        assert_eq!(
            html.matches("class=\"flora-trellis-web-people-person\"")
                .count(),
            expected_people,
            "one generated box class per rendered person"
        );
    }

    #[test]
    fn people_conditional_elements_stay_inside_their_boxes() {
        let origin = "https://social.flora-s.net".to_string();
        let filtered = PageData::new(
            Route::People {
                query: Some("ali".to_string()),
            },
            Locale::En,
            origin.clone(),
            Theme::Dark,
        );
        let filtered_html = body(
            resolve(&filtered).expect("filtered people"),
            hydration::attributes(&filtered).expect("hydration"),
        )
        .into_view()
        .to_html();
        let form_start = filtered_html.find("<form").expect("search form");
        let form_end = form_start
            + filtered_html[form_start..]
                .find("</form>")
                .expect("form end");
        let clear_at = filtered_html
            .find("flora-people__clear")
            .expect("clear link");
        assert!(
            clear_at > form_start && clear_at < form_end,
            "the clear-search link belongs to the search form"
        );

        let empty = PageData::new(
            Route::People {
                query: Some("nobody".to_string()),
            },
            Locale::En,
            origin,
            Theme::Dark,
        );
        let empty_html = body(
            resolve(&empty).expect("empty people"),
            hydration::attributes(&empty).expect("hydration"),
        )
        .into_view()
        .to_html();
        let summary_open = empty_html
            .find("class=\"flora-trellis-web-people-summary\"")
            .expect("summary wrapper");
        let summary_close = summary_open
            + empty_html[summary_open..]
                .find("</div>")
                .expect("summary end");
        let empty_state_at = empty_html
            .find("flora-ui-empty-state")
            .expect("empty state");
        assert!(
            empty_state_at > summary_open && empty_state_at < summary_close,
            "the empty state belongs to the summary wrapper"
        );
    }

    #[test]
    fn non_people_surfaces_stay_outside_the_people_trellis_scope() {
        for route in [
            Route::Feed { page: 1 },
            Route::Rules,
            Route::Profile {
                username: "alice".to_string(),
            },
        ] {
            let mut data = feed_request(1);
            data.route = route;
            let content = resolve(&data).expect("content");
            let hydration = hydration::attributes(&data).expect("hydration");
            let html = body(content, hydration).into_view().to_html();
            assert!(
                !html.contains("flora-trellis-web-people"),
                "{} must not carry the people trellis scope",
                data.route.key()
            );
        }
    }

    #[test]
    fn body_wraps_the_router_hydration_root() {
        // The client router adopts `main_body` after replacing `<main>`; the
        // served main must be exactly that view, or every route transition
        // could hydrate against a drifted subtree.
        for data in [
            feed_request(1),
            PageData {
                route: Route::Profile {
                    username: "alice".to_string(),
                },
                locale: Locale::En,
                origin: "https://social.flora-s.net".to_string(),
                theme: Theme::Dark,
                login: None,
                account: None,
                settings: None,
                compose: None,
                notifications: None,
            },
            PageData {
                route: Route::Rules,
                locale: Locale::Ar,
                origin: "https://social.flora-s.net".to_string(),
                theme: Theme::Dark,
                login: None,
                account: None,
                settings: None,
                compose: None,
                notifications: None,
            },
            PageData {
                route: Route::ProfileOwn,
                locale: Locale::En,
                origin: "https://social.flora-s.net".to_string(),
                theme: Theme::Dark,
                login: None,
                account: Some(AccountRender {
                    csrf_token: "csrf-value".to_string(),
                    ..AccountRender::default()
                }),
                settings: None,
                compose: None,
                notifications: None,
            },
            PageData {
                route: Route::People {
                    query: Some("ali".to_string()),
                },
                locale: Locale::En,
                origin: "https://social.flora-s.net".to_string(),
                theme: Theme::Dark,
                login: None,
                account: None,
                settings: None,
                compose: None,
                notifications: None,
            },
        ] {
            let content = resolve(&data).expect("content");
            let hydration = hydration::attributes(&data).expect("hydration");
            let children = main_body_html(content.clone());
            let html = body(content, hydration).into_view().to_html();
            let start = html.find("<main").expect("main tag");
            let open_end = start + html[start..].find('>').expect("main tag end") + 1;
            let end = html.rfind("</main>").expect("main close");
            assert_eq!(&html[open_end..end], children, "{}", data.route.key());
            assert!(!children.is_empty());
        }
    }

    #[test]
    fn body_covers_list_detail_back_and_rtl() {
        let feed = resolve(&feed_request(1)).expect("feed");
        let feed_html = body(
            feed,
            hydration::attributes(&feed_request(1)).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(feed_html.contains("href=\"/profile/alice\""));

        let profile_data = PageData {
            route: Route::Profile {
                username: "alice".to_string(),
            },
            locale: Locale::Ar,
            origin: "https://social.flora-s.net".to_string(),
            theme: Theme::Dark,
            login: None,
            account: None,
            settings: None,
            compose: None,
            notifications: None,
        };
        let profile_html = body(
            resolve(&profile_data).expect("profile"),
            hydration::attributes(&profile_data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(profile_html.contains("href=\"/feed\""));
        assert!(profile_html.contains(
            "class=\"flora-ui-list flora-profile__posts flora-trellis-web-profile_username-list\""
        ));
        assert!(profile_html.contains("data-flora-id=\""));
    }

    #[test]
    fn people_render_avatars_and_the_empty_state() {
        let origin = "https://social.flora-s.net".to_string();
        let data = PageData::new(
            Route::People { query: None },
            Locale::En,
            origin.clone(),
            Theme::Dark,
        );
        let html = body(
            resolve(&data).expect("people"),
            hydration::attributes(&data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(
            html.contains(
                "class=\"flora-ui-list flora-people__list flora-trellis-web-people-list\""
            )
        );
        assert!(!html.contains("Found: 3"));
        assert!(!html.contains("flora-trellis-web-people-title"));
        assert!(!html.contains("flora-trellis-web-people-intro"));
        assert_eq!(
            html.matches("class=\"flora-ui-avatar flora-ui-avatar--small\"")
                .count(),
            3,
            "one compact avatar per pilot profile"
        );
        assert!(html.contains("role=\"img\" aria-label=\"Alice\""));
        assert!(
            html.contains(">AL</span>"),
            "Alice falls back to the first two letters of the name"
        );
        let avatar_at = html.find("flora-ui-avatar").expect("avatar");
        let name_at = html
            .find("<h2 class=\"flora-post__title\">Alice")
            .expect("card name");
        assert!(avatar_at < name_at, "the avatar precedes the card name");

        let empty_data = PageData::new(
            Route::People {
                query: Some("nobody".to_string()),
            },
            Locale::En,
            origin,
            Theme::Dark,
        );
        let empty_html = body(
            resolve(&empty_data).expect("empty people"),
            hydration::attributes(&empty_data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(empty_html.contains("<section class=\"flora-ui-empty-state\""));
        assert!(empty_html.contains("<h2 class=\"flora-ui-empty-state__title\""));
        assert!(!empty_html.contains("Found: 0"));
        assert!(!empty_html.contains("flora-ui-list flora-people__list"));
    }

    #[test]
    fn person_cards_keep_every_field_and_link_inside_the_list_item() {
        let data = PageData::new(
            Route::People { query: None },
            Locale::En,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        let html = body(
            resolve(&data).expect("people"),
            hydration::attributes(&data).expect("hydration"),
        )
        .into_view()
        .to_html();
        let mut cursor = 0;
        for (name, handle, bio, href) in [
            (
                "Alice",
                "@alice",
                "Building small tools and reading too much.",
                "/profile/alice",
            ),
            (
                "Bob",
                "@bob",
                "Coffee, code, and long walks.",
                "/profile/bob",
            ),
            (
                "Carol",
                "@carol",
                "Design systems and typography.",
                "/profile/carol",
            ),
        ] {
            let class_at = html[cursor..]
                .find("class=\"flora-trellis-web-people-person\"")
                .map(|at| cursor + at)
                .expect("person list item class");
            let start = html[..class_at].rfind("<li ").expect("person list item");
            let end = start + html[start..].find("</li>").expect("person item end");
            let item = &html[start..end];
            assert!(
                item.contains("class=\"flora-ui-avatar flora-ui-avatar--small\""),
                "{name} keeps the compact avatar inside the list item"
            );
            assert!(
                item.contains(&format!("<h2 class=\"flora-post__title\">{name}</h2>")),
                "{name} keeps the name inside the list item"
            );
            assert!(
                item.contains(&format!("<p class=\"flora-post__meta\">{handle}</p>")),
                "{name} keeps the handle inside the list item"
            );
            assert!(
                item.contains(&format!("<p class=\"flora-post__excerpt\">{bio}</p>")),
                "{name} keeps the bio inside the list item"
            );
            assert!(
                item.contains(&format!("href=\"{href}\"")),
                "{name} keeps the profile link inside the list item"
            );
            assert!(
                item.contains(&format!("aria-label=\"Open profile of {name}\"")),
                "{name} keeps the accessible profile link label inside the list item"
            );
            cursor = end;
        }
    }

    #[test]
    fn profiles_render_the_owner_avatar_and_the_empty_state() {
        let origin = "https://social.flora-s.net".to_string();
        let profile_data = PageData::new(
            Route::Profile {
                username: "alice".to_string(),
            },
            Locale::En,
            origin.clone(),
            Theme::Dark,
        );
        let html = body(
            resolve(&profile_data).expect("profile"),
            hydration::attributes(&profile_data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(html.contains("class=\"flora-ui-avatar flora-ui-avatar--medium\""));
        assert!(html.contains("role=\"img\" aria-label=\"Alice\""));
        assert!(
            html.contains(">AL</span>"),
            "Alice falls back to two initials"
        );
        let avatar_at = html.find("flora-ui-avatar").expect("avatar");
        let heading_at = html.find("<h1").expect("profile heading");
        assert!(
            avatar_at < heading_at,
            "the owner avatar precedes the profile heading"
        );
        assert!(html.contains(
            "class=\"flora-ui-list flora-profile__posts flora-trellis-web-profile_username-list\""
        ));

        let mut own_data = PageData::new(Route::ProfileOwn, Locale::En, origin, Theme::Dark);
        own_data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            ..AccountRender::default()
        });
        let own_html = body(
            resolve(&own_data).expect("own profile"),
            hydration::attributes(&own_data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(own_html.contains("class=\"flora-ui-avatar flora-ui-avatar--medium\""));
        assert!(own_html.contains("role=\"img\" aria-label=\"Alice\""));
        let own_avatar_at = own_html.find("flora-ui-avatar").expect("own avatar");
        let own_heading_at = own_html.find("<h1").expect("own profile heading");
        assert!(
            own_avatar_at < own_heading_at,
            "the owner avatar precedes the own-profile heading"
        );

        // Page three is past the pilot feed: it renders the native empty state
        // instead of a list.
        let empty_feed = feed_request(3);
        let empty_html = body(
            resolve(&empty_feed).expect("empty feed"),
            hydration::attributes(&empty_feed).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(empty_html.contains("<section class=\"flora-ui-empty-state\""));
        assert!(empty_html.contains("<h2 class=\"flora-ui-empty-state__title\">No posts yet</h2>"));
        assert!(
            !empty_html.contains("flora-ui-list flora-feed__list"),
            "an empty feed renders no list"
        );

        // The pilot profiles all have posts, so the profile empty branches are
        // rendered from their content model directly.
        let empty_profile_html = profile_children(
            "profile",
            ProfileContent {
                name: "Dana".to_string(),
                handle: "@dana".to_string(),
                bio: "New here.".to_string(),
                avatar_url: None,
                is_online: false,
                followers_label: String::new(),
                following_label: String::new(),
                is_following: false,
                can_message: false,
                follow_label: String::new(),
                unfollow_label: String::new(),
                message_label: String::new(),
                message_href: None,
                posts_label: "Posts".to_string(),
                empty: Some("No posts yet".to_string()),
                posts: Vec::new(),
                back_label: "Back to feed".to_string(),
            },
            "",
        )
        .into_view()
        .to_html();
        assert!(empty_profile_html.contains("<section class=\"flora-ui-empty-state\""));
        assert!(
            empty_profile_html
                .contains("<h2 class=\"flora-ui-empty-state__title\">No posts yet</h2>")
        );
        assert!(empty_profile_html.contains(
            "class=\"flora-ui-list flora-profile__posts flora-trellis-web-profile_username-list\""
        ));
        assert!(
            !empty_profile_html.contains("flora-trellis-web-profile_username-profile_post"),
            "an empty profile list has no rows"
        );

        let empty_own_html = profile_own_children(
            "profile-own",
            ProfileOwnContent {
                name: "Dana".to_string(),
                handle: "@dana".to_string(),
                bio: "New here.".to_string(),
                avatar_url: None,
                is_online: false,
                followers_label: String::new(),
                following_label: String::new(),
                compose_label: String::new(),
                settings_label: String::new(),
                posts_label: "Your posts".to_string(),
                empty: Some("No posts yet".to_string()),
                posts: Vec::new(),
                public_label: "Public profile".to_string(),
                public_href: "/profile/dana".to_string(),
                people_label: "People".to_string(),
                back_label: "Back to feed".to_string(),
                setup: None,
            },
            "",
        )
        .into_view()
        .to_html();
        assert!(empty_own_html.contains("<section class=\"flora-ui-empty-state\""));
        assert!(empty_own_html.contains(
            "class=\"flora-ui-list flora-profile__posts flora-trellis-web-profile-list\""
        ));
        assert!(
            !empty_own_html.contains("flora-trellis-web-profile-profile_post"),
            "an empty own profile list has no rows"
        );
    }

    #[test]
    fn rules_and_errors_keep_ordered_lists_and_no_canonical_marker() {
        let rules_data = PageData {
            route: Route::Rules,
            locale: Locale::Ru,
            origin: "https://social.flora-s.net".to_string(),
            theme: Theme::Dark,
            login: None,
            account: None,
            settings: None,
            compose: None,
            notifications: None,
        };
        let rules_html = body(
            resolve(&rules_data).expect("rules"),
            hydration::attributes(&rules_data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(rules_html.contains("<ol"));
        assert!(
            rules_html
                .contains("class=\"flora-ui-list flora-rules__list flora-trellis-web-rules-list\"")
        );
        assert_eq!(
            rules_html.matches("<li").count(),
            17,
            "seventeen rules; the Next public header has no nav list"
        );

        let error_data = PageData {
            route: Route::Error {
                kind: ErrorKind::NotFound,
            },
            locale: Locale::En,
            origin: "https://social.flora-s.net".to_string(),
            theme: Theme::Dark,
            login: None,
            account: None,
            settings: None,
            compose: None,
            notifications: None,
        };
        let error_html = body(
            resolve(&error_data).expect("error"),
            hydration::attributes(&error_data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(error_html.contains("Page not found"));
        assert!(error_html.contains("data-flora-theme=\"dark\""));
    }

    #[test]
    fn notifications_render_the_authenticated_list_and_nav_entry() {
        let origin = "https://social.flora-s.net".to_string();
        let mut data = PageData::new(
            Route::Notifications,
            Locale::En,
            origin.clone(),
            Theme::Dark,
        );
        data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            ..AccountRender::default()
        });
        data.notifications = Some(NotificationsRender {
            items: vec![NotificationRow {
                uuid: "44444444-4444-4444-8444-444444444444".to_string(),
                text: "Alice liked your post".to_string(),
                is_read: false,
                kind: NotificationKind::Like,
                created_at: "2026-11-24T10:00:00Z".to_string(),
            }],
            unread: 1,
        });
        let hydration = hydration::attributes(&data).expect("hydration");
        let html = body(resolve(&data).expect("notifications"), hydration)
            .into_view()
            .to_html();
        assert!(html.contains("href=\"/notifications\""));
        assert!(html.contains("aria-current=\"page\""));
        assert!(
            html.contains(
                "class=\"flora-notifications__list flora-trellis-web-notifications-list\""
            )
        );
        assert!(html.contains("data-flora-notification=\"44444444-4444-4444-8444-444444444444\""));
        assert!(html.contains("data-flora-unread=\"true\""));
        assert!(html.contains("data-flora-unread-template=\"Unread: {count}\""));
        assert!(html.contains("Unread: 1"));
        assert!(html.contains("Alice liked your post"));
        assert!(html.contains("flora-notifications__icon flora-notifications__icon--like"));
        assert!(html.contains("class=\"flora-notifications__body\""));
        assert!(html.contains("flora-dash-nav__badge"));
        assert!(html.contains("aria-label=\"Непрочитанных: 1\""));
        assert!(!html.contains("<script"));

        let signed_out = body(
            resolve(&PageData::new(
                Route::Notifications,
                Locale::En,
                origin,
                Theme::Dark,
            ))
            .expect("signed-out notifications"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert!(
            !signed_out.contains("href=\"/notifications\""),
            "signed-out chrome must not advertise the authenticated route"
        );
    }

    #[test]
    fn notifications_body_carries_the_trellis_web_notifications_classes() {
        let origin = "https://social.flora-s.net".to_string();
        let mut data = PageData::new(Route::Notifications, Locale::En, origin, Theme::Dark);
        data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            ..AccountRender::default()
        });
        data.notifications = Some(NotificationsRender {
            items: vec![
                NotificationRow {
                    uuid: "44444444-4444-4444-8444-444444444444".to_string(),
                    text: "Alice liked your post".to_string(),
                    is_read: false,
                    kind: NotificationKind::Like,
                    created_at: "2026-11-24T10:00:00Z".to_string(),
                },
                NotificationRow {
                    uuid: "55555555-5555-4555-8555-555555555555".to_string(),
                    text: "Bob started following you".to_string(),
                    is_read: false,
                    kind: NotificationKind::Reply,
                    created_at: "2026-11-24T09:00:00Z".to_string(),
                },
            ],
            unread: 2,
        });
        let hydration = hydration::attributes(&data).expect("hydration");
        let html = body(resolve(&data).expect("notifications"), hydration)
            .into_view()
            .to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-notifications\""));
        for class in [
            "flora-notifications__scroll",
            "flora-notifications__searchBox",
            "flora-notifications__tabsWrap",
            "flora-notifications__tab flora-type-15 flora-notifications__tab--active",
            "flora-notifications__clearBtn",
            "flora-notifications__listSection",
            "flora-notifications__unread flora-trellis-web-notifications-unread",
            "flora-notifications__list flora-trellis-web-notifications-list",
        ] {
            assert!(html.contains(class), "missing notifications class {class}");
        }
        // The Next inbox has no heading/intro above the search and tabs.
        assert!(!html.contains("flora-trellis-web-notifications-title"));
        assert!(!html.contains("flora-trellis-web-notifications-intro"));
        assert!(html.contains("placeholder=\"Поиск по уведомлениям\""));
        assert!(html.contains("<span class=\"flora-notifications__tabLabel\">Все</span>"));
        assert!(html.contains("<span class=\"flora-notifications__tabLabel\">Социальные</span>"));
        assert!(
            html.contains("<span class=\"flora-notifications__tabLabel\">От разработчика</span>")
        );
        assert!(html.contains("aria-label=\"Стереть уведомления\""));
        assert!(
            html.contains(
                "Пока нет уведомлений. Здесь появятся лайки, комментарии и другие события."
            )
        );
        assert_eq!(
            html.matches(
                "class=\"flora-notifications__item flora-trellis-web-notifications-notification\""
            )
            .count(),
            2,
            "one generated box class per rendered notification"
        );
        // The empty label and the refresh status stay unboxed: the live refresh
        // owns them by id, and a generated class there would place a hidden
        // element on the trellis.
        assert!(!html.contains("flora-trellis-web-notifications-empty"));
        assert!(!html.contains("flora-trellis-web-notifications-status"));
        for id in [
            NOTIFICATIONS_LIST_ID,
            NOTIFICATIONS_EMPTY_ID,
            NOTIFICATIONS_UNREAD_ID,
            NOTIFICATIONS_STATUS_ID,
        ] {
            assert!(html.contains(&format!("id=\"{id}\"")), "missing {id}");
        }
        assert!(html.contains("aria-live=\"polite\""));
        assert!(html.contains("data-flora-unread-template=\"Unread: {count}\""));
        assert!(html.contains("data-flora-label-error="));
        assert!(html.contains("data-flora-unread=\"true\""));
        assert!(html.contains("Unread: 2"));
    }

    #[test]
    fn non_notifications_surfaces_stay_outside_the_notifications_trellis_scope() {
        for route in [
            Route::Feed { page: 1 },
            Route::Profile {
                username: "alice".to_string(),
            },
            Route::People { query: None },
            Route::Rules,
            Route::Error {
                kind: ErrorKind::NotFound,
            },
        ] {
            let mut data = feed_request(1);
            data.route = route;
            let content = resolve(&data).expect("content");
            let hydration = hydration::attributes(&data).expect("hydration");
            let html = body(content, hydration).into_view().to_html();
            assert!(
                !html.contains("flora-trellis-web-notifications"),
                "{} must not carry the notifications trellis scope",
                data.route.key()
            );
        }
    }

    #[test]
    fn the_own_profile_renders_viewer_posts_and_linked_chrome() {
        let mut data = PageData::new(
            Route::ProfileOwn,
            Locale::En,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            ..AccountRender::default()
        });
        let html = body(
            resolve(&data).expect("own profile"),
            hydration::attributes(&data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(html.contains("Alice"));
        assert!(html.contains("@alice"));
        assert!(html.contains("Your posts"));
        assert!(html.contains(
            "class=\"flora-ui-list flora-profile__posts flora-trellis-web-profile-list\""
        ));
        assert_eq!(
            html.matches("class=\"flora-ui-card flora-trellis-web-profile-profile_post\"")
                .count(),
            3,
            "the viewer fixture has three posts"
        );
        assert_eq!(
            html.matches("href=\"/profile/alice\"").count(),
            6,
            "two author links (avatar and name) per viewer post, as in Next"
        );
        assert!(html.contains("href=\"/profile\""));
        assert!(html.contains("aria-current=\"page\""));
        assert!(html.contains("data-flora-shell=\"dashboard\""));
        assert!(!html.contains("action=\"/logout\""));
        assert!(!html.contains("<script"));

        let signed_out = body(
            resolve(&PageData::new(
                Route::ProfileOwn,
                Locale::En,
                "https://social.flora-s.net".to_string(),
                Theme::Dark,
            ))
            .expect("signed-out own profile"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert!(
            !signed_out.contains("href=\"/profile\""),
            "signed-out chrome must not advertise the authenticated route"
        );
    }

    #[test]
    fn own_profile_body_carries_the_trellis_web_profile_classes() {
        let mut data = PageData::new(
            Route::ProfileOwn,
            Locale::En,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            ..AccountRender::default()
        });
        let html = body(
            resolve(&data).expect("own profile"),
            hydration::attributes(&data).expect("hydration"),
        )
        .into_view()
        .to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-profile\""));
        for class in [
            "class=\"flora-trellis-web-profile-avatar\"",
            "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-profile-title",
            "flora-page__intro flora-trellis-web-profile-handle",
            "flora-profile__bio flora-trellis-web-profile-bio",
            "flora-ui-text flora-ui-text--primary flora-trellis-web-profile-posts_heading",
            "flora-ui-list flora-profile__posts flora-trellis-web-profile-list",
        ] {
            assert!(html.contains(class), "missing own profile class {class}");
        }
        assert!(
            !html.contains("flora-profile__links flora-trellis-web-profile-links"),
            "the own profile has no extra links after the Next actions"
        );
        assert!(
            !html.contains("flora-trellis-web-profile-back"),
            "the own profile has no back link"
        );
        assert_eq!(
            html.matches("class=\"flora-ui-card flora-trellis-web-profile-profile_post\"")
                .count(),
            3,
            "one generated box class per viewer post"
        );
        assert!(
            !html.contains("flora-trellis-web-profile_username"),
            "the own profile must not carry the public profile scope"
        );
    }

    #[test]
    fn the_settings_body_renders_three_forms_and_the_one_time_enrolment() {
        let mut data = PageData::new(
            Route::Settings,
            Locale::En,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            display_name: "Local QA".to_string(),
            username: "localqa".to_string(),
            avatar_uuid: Some("avatar-1".to_string()),
            birth_date: "1984-08-17".to_string(),
            status: "Hello".to_string(),
            ..AccountRender::default()
        });
        data.settings = Some(SettingsRender {
            action: "/settings".to_string(),
            csrf_token: "csrf-value".to_string(),
            error: Some(SettingsErrorKind::InvalidConfirmation),
            notice: None,
            enrollment: Some(EnrollmentRender {
                secret: "JBSWY3DPEHPK3PXP".to_string(),
                otpauth_uri: "otpauth://totp/Flora:alice?secret=JBSWY3DPEHPK3PXP".to_string(),
            }),
            setup: SettingsFormRender {
                form_id: "settings-2fa-setup".to_string(),
                form_token: "setup.token".to_string(),
            },
            enable: Some(SettingsFormRender {
                form_id: "settings-2fa-enable".to_string(),
                form_token: "enable.token".to_string(),
            }),
            disable: SettingsFormRender {
                form_id: "settings-2fa-disable".to_string(),
                form_token: "disable.token".to_string(),
            },
            password: SettingsFormRender {
                form_id: "settings-password".to_string(),
                form_token: "password.token".to_string(),
            },
            email: SettingsFormRender {
                form_id: "settings-email".to_string(),
                form_token: "email.token".to_string(),
            },
            email_change: None,
            phone: SettingsFormRender {
                form_id: "settings-phone".to_string(),
                form_token: "phone.token".to_string(),
            },
            delete: SettingsFormRender {
                form_id: "settings-delete".to_string(),
                form_token: "delete.token".to_string(),
            },
            profile_form: SettingsFormRender {
                form_id: "settings-profile".to_string(),
                form_token: "profile.token".to_string(),
            },
            security: None,
        });
        let html = body(
            resolve(&data).expect("settings"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert_eq!(
            html.matches("action=\"/settings\"").count(),
            8,
            "2fa setup + enable + disable, password, email, phone, delete, profile"
        );
        assert_eq!(
            html.matches("form action=\"/logout\"").count(),
            1,
            "account session logout; the sidebar has none"
        );
        assert!(html.contains("action=\"/settings\""));
        assert!(html.contains("value=\"Local QA\""));
        assert!(html.contains("value=\"localqa\""));
        assert!(html.contains("value=\"17.08.1984\""));
        assert!(html.contains("src=\"/api/auth/avatar/avatar-1?fmt=png\""));
        assert!(html.contains("data-flora-avatar-file=\"true\""));
        assert!(html.contains("data-flora-avatar-upload=\"true\""));
        assert!(html.contains("data-flora-avatar-delete=\"true\""));
        assert!(html.contains("data-flora-csrf=\"csrf-value\""));
        assert!(html.contains("Hello"));
        assert!(html.contains("href=\"/profile\""));
        assert!(html.contains(">Назад</a>"));
        assert!(html.contains("settings-2fa-setup-password"));
        assert!(html.contains("settings-2fa-enable-code"));
        assert!(html.contains("settings-2fa-disable-code"));
        assert!(html.contains("settings-password-current_password"));
        assert!(html.contains("settings-password-new_password"));
        assert!(html.contains("settings-email-new_email"));
        assert!(html.contains("settings-phone-phone"));
        assert!(html.contains("id=\"settings-profile\""));
        assert!(html.contains("name=\"display_name\""));
        assert!(html.contains("name=\"birth_date\""));
        assert!(html.contains("name=\"status\""));
        assert!(html.contains(">Сохранить</button>"));
        assert!(html.contains("name=\"confirm\" value=\"1\""));
        assert_eq!(html.matches("type=\"password\"").count(), 8);
        assert!(html.contains("role=\"alert\""));
        assert!(html.contains("JBSWY3DPEHPK3PXP"));
        assert!(html.contains("otpauth://totp/Flora:alice"));
        assert!(html.contains("class=\"flora-page flora-trellis-web-settings\""));
        for class in [
            "class=\"flora-trellis-web-settings-alerts\"",
            "flora-settings__section flora-trellis-web-settings-setup",
            "flora-settings__section flora-trellis-web-settings-disable",
            "flora-settings__avatar-image",
        ] {
            assert!(html.contains(class), "missing settings class {class}");
        }
        for removed in [
            "flora-trellis-web-settings-title",
            "flora-trellis-web-settings-intro",
            "flora-trellis-web-settings-security_heading",
            "flora-trellis-web-settings-security_intro",
            "flora-trellis-web-settings-back",
            "Вернуться к профилю",
        ] {
            assert!(!html.contains(removed), "removed settings markup {removed}");
        }
        assert!(
            !html.contains("href=\"otpauth://"),
            "the setup link is rendered as text, not as navigation"
        );
        let nav_start = html
            .find("class=\"flora-dash-nav\"")
            .expect("dashboard nav");
        let nav_end = nav_start + html[nav_start..].find("</nav>").expect("nav close");
        assert!(
            !html[nav_start..nav_end].contains("href=\"/settings\""),
            "settings is not in the primary navigation"
        );
        assert!(html.contains("class=\"flora-dash-settings\""));
        assert_eq!(
            html.matches("data-flora-privacy-field=").count(),
            9,
            "nine live privacy selects"
        );
        for needle in [
            "data-flora-privacy-save=\"true\"",
            "data-flora-privacy-status=\"true\"",
            "data-flora-blocklist-input=\"true\"",
            "data-flora-blocklist-add=\"true\"",
            "data-flora-blocklist-list=\"true\"",
            "data-flora-blocklist-empty=\"true\"",
            "data-flora-feed-save=\"true\"",
            "data-flora-feed-status=\"true\"",
            "data-flora-feed-clear=\"true\"",
            "data-flora-feed-toggle=\"showReposts\"",
            "data-flora-feed-toggle=\"communityPosts\"",
            "data-flora-hidden-error=\"true\"",
            "data-flora-hidden-authors-list=\"true\"",
            "data-flora-dismissed-communities-list=\"true\"",
        ] {
            assert!(html.contains(needle), "missing settings hook {needle}");
        }
        assert_eq!(
            html.matches("data-flora-feed-field=").count(),
            4,
            "four live feed selects"
        );
        assert!(
            !html.contains("data-flora-payload") && !html.contains("data-flora-view"),
            "settings carries single-use tokens and must not invite hydration"
        );
        assert!(!html.contains("<script"));
    }

    #[test]
    fn the_login_body_renders_the_shell_form_without_script() {
        let mut data = PageData::new(
            Route::Login,
            Locale::En,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        data.login = Some(LoginRender {
            action: "/login".to_string(),
            form_id: "login".to_string(),
            form_token: "f1.token".to_string(),
            csrf_token: "csrf-token".to_string(),
            error: Some(LoginErrorKind::InvalidCredentials),
            two_factor: false,
            mode: LoginMode::Login,
            flow_token: None,
            dev_code: None,
            notice: None,
        });
        let html = body(
            resolve(&data).expect("login"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert!(html.contains("<form"));
        assert!(html.contains("action=\"/login\""));
        assert!(html.contains("aria-label=\"Log in\""));
        assert!(html.contains("method=\"post\""));
        assert!(html.contains("name=\"__flora_form_id\""));
        assert!(html.contains("name=\"__flora_form_token\""));
        assert!(html.contains("name=\"__flora_csrf\""));
        assert!(html.contains("name=\"__flora_website\""));
        assert!(html.contains("name=\"identifier\""));
        assert!(html.contains("name=\"password\""));
        assert!(html.contains("type=\"password\""));
        assert!(html.contains("role=\"alert\""));
        assert!(!html.contains("name=\"two_factor_code\""));
        assert!(!html.contains("<script"));
        assert!(
            !html.contains("data-flora-payload") && !html.contains("data-flora-view"),
            "an SSR-only route must not carry a hydration payload"
        );
    }

    fn login_request(error: Option<LoginErrorKind>, two_factor: bool) -> PageData {
        let mut data = PageData::new(
            Route::Login,
            Locale::En,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        data.login = Some(LoginRender {
            action: "/login".to_string(),
            form_id: if two_factor {
                "login-two-factor"
            } else {
                "login"
            }
            .to_string(),
            form_token: "f1.token".to_string(),
            csrf_token: "csrf-token".to_string(),
            error,
            two_factor,
            mode: LoginMode::Login,
            flow_token: None,
            dev_code: None,
            notice: None,
        });
        data
    }

    /// Tag names of the fragment's top-level elements, in document order.
    ///
    /// Text, Leptos `<!>` anchors and comments are skipped; tags are scanned
    /// with quote awareness so an attribute value cannot break the depth count.
    fn top_level_tags(html: &str) -> Vec<String> {
        const VOID: [&str; 6] = ["input", "img", "br", "hr", "meta", "link"];
        let bytes = html.as_bytes();
        let mut tags = Vec::new();
        let mut depth = 0_usize;
        let mut index = 0_usize;
        while index < bytes.len() {
            if bytes[index] != b'<' {
                index += 1;
                continue;
            }
            if html[index..].starts_with("<!") {
                index += html[index..].find('>').map_or(1, |end| end + 1);
                continue;
            }
            let closing = html[index..].starts_with("</");
            let name_start = index + if closing { 2 } else { 1 };
            let mut cursor = name_start;
            while cursor < bytes.len() && bytes[cursor].is_ascii_alphanumeric() {
                cursor += 1;
            }
            let name = html[name_start..cursor].to_ascii_lowercase();
            let mut tag_end = cursor;
            let mut quote = None;
            while tag_end < bytes.len() {
                let byte = bytes[tag_end];
                match quote {
                    Some(expected) => {
                        if byte == expected {
                            quote = None;
                        }
                    }
                    None if byte == b'"' || byte == b'\'' => quote = Some(byte),
                    None if byte == b'>' => break,
                    None => {}
                }
                tag_end += 1;
            }
            let self_closing = html[cursor..tag_end].trim_end().ends_with('/');
            if closing {
                depth = depth.saturating_sub(1);
            } else if self_closing || VOID.contains(&name.as_str()) {
                if depth == 0 {
                    tags.push(name);
                }
            } else {
                if depth == 0 {
                    tags.push(name.clone());
                }
                depth += 1;
            }
            index = tag_end + 1;
        }
        tags
    }

    /// Slice of the element carrying `class`, from its opening tag to its
    /// closing tag, counting nested elements of the same name.
    fn element_slice<'a>(html: &'a str, tag: &str, class: &str) -> &'a str {
        let open = format!("<{tag}");
        let class_attr = format!("class=\"{class}\"");
        let mut search = 0_usize;
        let start = loop {
            let at = html[search..].find(&open).expect("element opening tag") + search;
            let tag_end = at + html[at..].find('>').expect("opening tag end") + 1;
            if html[at..tag_end].contains(&class_attr) {
                break at;
            }
            search = tag_end;
        };
        let close = format!("</{tag}>");
        let mut depth = 1_usize;
        let mut cursor = start + html[start..].find('>').expect("opening tag end") + 1;
        loop {
            let next_open = html[cursor..].find(&open).map(|at| cursor + at);
            let next_close = html[cursor..].find(&close).map(|at| cursor + at);
            let open_first = match (next_open, next_close) {
                (Some(open_at), Some(close_at)) => open_at < close_at,
                (Some(_), None) => true,
                (None, Some(_)) => false,
                (None, None) => panic!("element {tag}.{class} is not closed"),
            };
            if open_first {
                depth += 1;
                cursor = next_open.expect("opening tag") + open.len();
            } else {
                depth -= 1;
                let close_at = next_close.expect("closing tag");
                if depth == 0 {
                    return &html[start..close_at + close.len()];
                }
                cursor = close_at + close.len();
            }
        }
    }

    #[test]
    fn login_body_carries_the_trellis_web_login_classes() {
        let data = login_request(Some(LoginErrorKind::InvalidCredentials), false);
        let content = resolve(&data).expect("login");
        let html = body(content.clone(), HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-login\""));
        for class in [
            "class=\"flora-login__logo-row\"",
            "class=\"flora-trellis-web-login-form\"",
            "flora-login__email-icon-cell",
            "flora-login__password-icon-cell",
            "class=\"flora-login__submit\"",
            "class=\"flora-login__link-accent\"",
        ] {
            assert!(html.contains(class), "missing login class {class}");
        }
        assert!(
            !html.contains("flora-login__sr-only"),
            "the reference /login page has no extra heading"
        );
        assert!(
            html.contains("class=\"flora-login__password-toggle\"")
                && html.contains("aria-label=\"Показать пароль\""),
            "the password field keeps the reference visibility toggle"
        );
        assert!(html.contains("data-flora-mono-text=\"\""));
        let main_html = main_body_html(content);
        let form_box = element_slice(&main_html, "div", "flora-trellis-web-login-form");
        let form_at = form_box.find("<form").expect("credential form");
        let error_at = form_box.find("class=\"flora-form__error\"").expect("error");
        let submit_at = form_box
            .find("class=\"flora-login__submit\"")
            .expect("submit");
        assert!(
            form_at < error_at && error_at < submit_at,
            "the failure message sits inside the form before the submit button"
        );
        assert!(form_box.contains("id=\"login-identifier\""));
        assert!(form_box.contains("id=\"login-password\""));
        assert!(form_box.contains("type=\"submit\""));
    }

    #[test]
    fn login_two_factor_state_keeps_the_extra_field_inside_the_form_box() {
        let ordinary = main_body_html(resolve(&login_request(None, false)).expect("login"));
        let challenge = main_body_html(
            resolve(&login_request(Some(LoginErrorKind::InvalidTwoFactor), true))
                .expect("two-factor login"),
        );
        for html in [&ordinary, &challenge] {
            assert_eq!(
                top_level_tags(html),
                ["div", "div"],
                "the login page keeps the logo row and form box"
            );
        }
        assert!(!ordinary.contains("data-two-factor"));
        assert!(challenge.contains("data-two-factor=\"true\""));
        let form_box = element_slice(&challenge, "div", "flora-trellis-web-login-form");
        assert!(
            form_box.contains("id=\"login-two-factor\""),
            "the TOTP field belongs to the same form box as the credentials"
        );
        assert!(
            form_box.contains("flora-form__error") && form_box.contains("role=\"alert\""),
            "the failure message stays inside the form box"
        );
        assert!(form_box.contains("type=\"submit\""));
    }

    #[test]
    fn compose_renders_the_shared_textarea_with_the_error_contract() {
        fn compose_html(error: Option<crate::content::ComposeErrorKind>, value: &str) -> String {
            let mut data = PageData::new(
                Route::Compose,
                Locale::En,
                "https://social.flora-s.net".to_string(),
                Theme::Dark,
            );
            data.account = Some(AccountRender {
                csrf_token: "csrf-value".to_string(),
                display_name: "Local QA".to_string(),
                username: "localqa".to_string(),
                ..AccountRender::default()
            });
            data.compose = Some(crate::content::ComposeRender {
                surface: crate::content::ComposeSurface::FeedCompose,
                action: "/feed/compose".to_string(),
                form_id: "compose".to_string(),
                form_token: "compose.token".to_string(),
                csrf_token: "csrf-value".to_string(),
                error,
                value: value.to_string(),
                mode: String::new(),
            });
            body(
                resolve(&data).expect("compose"),
                HydrationAttributes::ssr_only(),
            )
            .into_view()
            .to_html()
        }

        fn compose_form(html: &str) -> &str {
            let action_at = html
                .find("action=\"/feed/compose\"")
                .expect("compose action");
            let form_at = html[..action_at].rfind("<form").expect("compose form");
            let form_end = form_at + html[form_at..].find("</form>").expect("compose form close");
            &html[form_at..form_end]
        }

        let error_html = compose_html(Some(crate::content::ComposeErrorKind::Empty), "Draft text");
        let error_form = compose_form(&error_html);
        assert!(error_form.contains("method=\"post\""));
        assert!(error_form.contains("aria-label=\"Post text\""));
        assert!(!error_form.contains("flora-ui-field__label"));
        assert!(!error_form.contains("flora-ui-field__hint"));
        assert!(!error_form.contains("for=\"compose-content\""));
        assert!(error_form.contains("id=\"compose-content\""));
        assert!(error_form.contains("name=\"content\""));
        assert!(error_form.contains("rows=\"1\""));
        assert!(error_form.contains("maxlength=\"5000\""));
        assert!(error_form.contains("required"));
        assert!(
            error_form
                .contains("class=\"flora-ui-input flora-ui-textarea flora-ui-input--invalid\"")
        );
        assert!(error_form.contains("aria-invalid=\"true\""));
        assert!(error_form.contains("aria-describedby=\"compose-content-error\""));
        assert!(!error_form.contains("compose-content-hint"));
        assert!(!error_form.contains("Up to 5000 characters."));
        assert!(error_form.contains("id=\"compose-content-error\""));
        assert!(error_form.contains("role=\"alert\""));
        assert!(error_form.contains("Write something before publishing."));
        assert!(error_form.contains(">Draft text</textarea>"));
        assert!(error_form.contains("Local QA"));
        assert!(error_form.contains("@localqa"));
        assert!(!error_form.contains("ПР"));
        assert!(!error_form.contains("Профиль"));

        let hidden_fields = [
            "name=\"__flora_form_id\" value=\"compose\"",
            "name=\"__flora_form_token\" value=\"compose.token\"",
            "name=\"__flora_csrf\" value=\"csrf-value\"",
            "name=\"__flora_website\" value=\"\"",
        ];
        let mut cursor = 0;
        for field in hidden_fields {
            let at = error_form[cursor..]
                .find(field)
                .unwrap_or_else(|| panic!("missing or out of order: {field}"));
            cursor += at + field.len();
        }
        assert!(error_form.contains("class=\"flora-compose__layout\""));
        assert!(error_form.contains("class=\"flora-compose__editor\""));
        assert!(error_form.contains("class=\"flora-compose__sidebar\""));
        assert!(error_form.contains("aria-hidden=\"true\""));
        assert!(error_form.contains(">Save</button>"));
        assert_eq!(error_form.matches("type=\"submit\"").count(), 1);
        assert!(error_form.contains(">Publish</button>"));
        assert!(!error_form.contains("Back to feed"));
        assert!(!error_html.contains("compose-cancel"));

        let plain_html = compose_html(None, "");
        let plain_form = compose_form(&plain_html);
        assert!(plain_form.contains("class=\"flora-ui-input flora-ui-textarea\""));
        assert!(!plain_form.contains("flora-ui-input--invalid"));
        assert!(!plain_form.contains("aria-invalid"));
        assert!(!plain_form.contains("aria-describedby"));
        assert!(!plain_form.contains("compose-content-error"));
        assert!(!plain_form.contains("Up to 5000 characters."));
        assert!(plain_form.contains("placeholder=\"Вчера в Краснодарском крае...\""));
    }

    #[test]
    fn compose_alias_body_carries_the_trellis_web_compose_classes() {
        let mut data = PageData::new(
            Route::Compose,
            Locale::En,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            ..AccountRender::default()
        });
        data.compose = Some(crate::content::ComposeRender {
            surface: crate::content::ComposeSurface::Compose,
            action: "/feed/compose".to_string(),
            form_id: "feed-compose".to_string(),
            form_token: "compose.token".to_string(),
            csrf_token: "csrf-value".to_string(),
            error: None,
            value: String::new(),
            mode: String::new(),
        });
        let html = body(
            resolve(&data).expect("compose alias"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-compose\""));
        for class in [
            "class=\"flora-trellis-web-compose-form\"",
            "class=\"flora-compose__layout\"",
            "class=\"flora-compose__editor\"",
            "class=\"flora-compose__sidebar\"",
        ] {
            assert!(html.contains(class), "missing compose alias class {class}");
        }
        assert!(!html.contains("flora-trellis-web-compose-title"));
        assert!(!html.contains("flora-trellis-web-compose-intro"));
        assert!(!html.contains("compose-cancel"));
        assert!(html.contains("action=\"/feed/compose\""));
        assert!(!html.contains("flora-trellis-web-feed_compose"));
        assert!(!html.contains("data-flora-payload=\""));
    }

    #[test]
    fn processing_video_exposes_the_status_poll() {
        let video = PostVideo {
            video_uuid: "vid-1".to_string(),
            state: PostVideoState::Processing,
            width: 640,
            height: 360,
            duration_ms: 1000,
        };
        let html = post_video_view(&video, "0191a000-0000-7000-8000-000000000001")
            .into_view()
            .to_html();
        assert!(html.contains("data-flora-video-poll=\"0191a000-0000-7000-8000-000000000001\""));
        assert!(html.contains("data-flora-video-uuid=\"vid-1\""));

        let anonymous = post_video_view(&video, "").into_view().to_html();
        assert!(!anonymous.contains("data-flora-video-poll="));
    }

    #[test]
    fn communities_body_carries_the_trellis_web_communities_classes() {
        let data = PageData::new(
            Route::Communities,
            Locale::Ru,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        let content = resolve_communities(
            &data,
            vec![
                CommunityCard {
                    community_id: "0b5a1d5e-1f4e-4d59-9f2a-6c1f2a7f4c11".to_string(),
                    name: "Rustaceans".to_string(),
                    members: "48 участников".to_string(),
                    href: "/communities/rustaceans".to_string(),
                    avatar_url: None,
                },
                CommunityCard {
                    community_id: "1c6b2e6f-2a5f-4e6a-8f3b-7d2f3b8f5d22".to_string(),
                    name: "Quiet Corner".to_string(),
                    members: "0 участников".to_string(),
                    href: "/communities/quiet-corner".to_string(),
                    avatar_url: None,
                },
            ],
        )
        .expect("communities");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-communities\""));
        assert!(!html.contains("flora-trellis-web-communities-title"));
        assert!(
            html.contains("class=\"flora-communities__list flora-trellis-web-communities-list\"")
        );
        assert_eq!(
            html.matches("class=\"flora-communities__card flora-trellis-web-communities-card\"")
                .count(),
            2,
            "one generated box class per recommended card"
        );
        assert!(html.contains("Rustaceans"));
        assert!(html.contains("<strong class=\"flora-communities__members-count\">48</strong>"));
        assert!(html.contains("Quiet Corner"));
        assert!(html.contains("<strong class=\"flora-communities__members-count\">0</strong>"));
        assert_eq!(
            html.matches("class=\"flora-communities__join\"").count(),
            2,
            "every recommendation card carries the Next join button"
        );
        assert!(html.contains("aria-label=\"Не интересно: Rustaceans\""));
        assert!(!html.contains("flora-communities__own"));
        assert!(!html.contains("/communities/own"));
        assert!(!html.contains("flora-trellis-web-communities-empty"));
        assert!(!html.contains("flora-trellis-web-communities_own"));
        assert!(!html.contains("data-flora-payload=\""));
        assert!(!html.contains("data-flora-view=\""));
    }

    #[test]
    fn communities_actions_render_for_a_signed_in_viewer() {
        let mut data = PageData::new(
            Route::Communities,
            Locale::Ru,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            ..AccountRender::default()
        });
        let content = resolve_communities(
            &data,
            vec![CommunityCard {
                community_id: "0b5a1d5e-1f4e-4d59-9f2a-6c1f2a7f4c11".to_string(),
                name: "Rustaceans".to_string(),
                members: "48 участников".to_string(),
                href: "/communities/rustaceans".to_string(),
                avatar_url: None,
            }],
        )
        .expect("communities");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(
            html.contains("data-flora-community-join=\"0b5a1d5e-1f4e-4d59-9f2a-6c1f2a7f4c11\""),
            "join button carries the community uuid"
        );
        assert!(
            html.contains("data-flora-dismiss-community=\"0b5a1d5e-1f4e-4d59-9f2a-6c1f2a7f4c11\""),
            "dismiss button carries the community uuid"
        );
        assert!(html.contains("data-flora-csrf=\"csrf-value\""));
        assert!(html.contains("data-flora-label-leave=\"Отписаться\""));
    }

    #[test]
    fn community_member_sees_a_leave_action_with_csrf() {
        let mut data = PageData::new(
            Route::Community {
                slug: "rustaceans".to_string(),
            },
            Locale::Ru,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            ..AccountRender::default()
        });
        let content = resolve_community(
            &data,
            CommunityProfileCard {
                name: "Rustaceans".to_string(),
                community_id: "11111111-1111-4111-8111-111111111111".to_string(),
                slug: "rustaceans".to_string(),
                member_count: 48,
                is_private: false,
                role: CommunityRole::Member,
                avatar_url: None,
            },
        )
        .expect("community");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(
            html.contains("data-flora-community-leave=\"11111111-1111-4111-8111-111111111111\"")
        );
        assert!(html.contains("data-flora-csrf=\"csrf-value\""));
        assert!(html.contains("data-flora-label-join=\"Подписаться\""));
    }

    #[test]
    fn a_community_body_carries_the_trellis_web_community_classes() {
        let data = PageData::new(
            Route::Community {
                slug: "rustaceans".to_string(),
            },
            Locale::Ru,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        let content = resolve_community(
            &data,
            CommunityProfileCard {
                name: "Rustaceans".to_string(),
                community_id: "11111111-1111-4111-8111-111111111111".to_string(),
                slug: "rustaceans".to_string(),
                member_count: 48,
                is_private: true,
                role: CommunityRole::Owner,
                avatar_url: None,
            },
        )
        .expect("community");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-community\""));
        for class in [
            "flora-page__title flora-trellis-web-community-title",
            "flora-community__members flora-trellis-web-community-members",
            "flora-community__privacy flora-trellis-web-community-privacy",
        ] {
            assert!(html.contains(class), "missing community class {class}");
        }
        assert!(html.contains("<h2 class=\"flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-community-title\">Rustaceans</h2>"));
        assert!(html.contains("Rustaceans"));
        assert!(html.contains("<strong>48</strong>\u{a0}участников"));
        assert!(html.contains("Приватное сообщество"));
        assert!(!html.contains("flora-profile__back"));
        assert!(!html.contains("href=\"/communities\""));
        assert!(!html.contains(">К списку</a>"));
        assert!(!html.contains("class=\"flora-page flora-trellis-web-communities\""));
        assert!(!html.contains("class=\"flora-page flora-trellis-web-communities_own\""));
        assert!(!html.contains("data-flora-payload=\""));
        assert!(!html.contains("data-flora-view=\""));
    }

    #[test]
    fn a_public_community_renders_no_privacy_note() {
        let data = PageData::new(
            Route::Community {
                slug: "quiet-corner".to_string(),
            },
            Locale::Ru,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        let content = resolve_community(
            &data,
            CommunityProfileCard {
                name: "Quiet Corner".to_string(),
                community_id: "22222222-2222-4222-8222-222222222222".to_string(),
                slug: "quiet-corner".to_string(),
                member_count: 0,
                is_private: false,
                role: CommunityRole::Viewer,
                avatar_url: None,
            },
        )
        .expect("community");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(!html.contains("flora-community__privacy"));
        assert!(!html.contains("Приватное сообщество"));
        assert!(html.contains("<strong>0</strong>\u{a0}участников"));
    }

    #[test]
    fn a_messages_body_carries_the_trellis_web_messages_shell() {
        let data = PageData::new(
            Route::Messages,
            Locale::Ru,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        let content = resolve_messages(&data).expect("messages");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-messages\""));
        for class in [
            "flora-page__title flora-trellis-web-messages-title",
            "flora-trellis-web-messages-search",
            "flora-trellis-web-messages-sort",
            "flora-trellis-web-messages-filter",
            "flora-trellis-web-messages-folders",
            "flora-trellis-web-messages-empty",
        ] {
            assert!(html.contains(class), "missing messages class {class}");
        }
        assert!(html.contains("placeholder=\"Поиск чатов и сообщений\""));
        assert!(html.contains("readonly"));
        for text in [
            "Сообщения",
            "Последние",
            "От всех",
            "Архив",
            "Пока нет переписок. Найдите человека во вкладке «Люди».",
        ] {
            assert!(html.contains(text), "missing messages text {text}");
        }
        assert!(!html.contains("data-flora-payload="));
        assert!(!html.contains("data-flora-view="));
        assert!(!html.contains("<script"));
    }

    fn community_settings_html(is_private: bool) -> String {
        let data = PageData::new(
            Route::CommunitySettings {
                slug: "rustaceans".to_string(),
            },
            Locale::Ru,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        let content = resolve_community_settings(
            &data,
            CommunitySettingsCard {
                name: "Rustaceans".to_string(),
                slug: "rustaceans".to_string(),
                is_private,
                avatar_url: None,
            },
        )
        .expect("community settings");
        body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html()
    }

    #[test]
    fn a_community_settings_body_carries_the_trellis_web_community_settings_classes() {
        let html = community_settings_html(true);
        assert!(html.contains("class=\"flora-page flora-trellis-web-community_settings\""));
        for class in [
            "flora-community-settings__feed",
            "flora-community-settings__sidebar flora-trellis-web-community_settings-sidebar",
            "flora-community-settings__heading flora-trellis-web-community_settings-general_heading",
            "flora-community-settings__form-row flora-trellis-web-community_settings-general_fields",
            "flora-community-settings__heading flora-trellis-web-community_settings-privacy_heading",
            "flora-community-settings__card flora-trellis-web-community_settings-privacy_card",
            "flora-community-settings__heading flora-trellis-web-community_settings-danger_heading",
            "flora-community-settings__danger-hint flora-trellis-web-community_settings-danger_hint",
            "flora-community-settings__danger-action flora-trellis-web-community_settings-danger_action",
        ] {
            assert!(
                html.contains(class),
                "missing community settings class {class}"
            );
        }
        for text in [
            "Основное",
            "Приватность",
            "Опасная зона",
            "Название",
            "Ссылка",
            "Rustaceans",
            "Адрес сообщества: /communities/rustaceans",
            "Публичное сообщество",
            "Удаление сообщества",
            "Это действие необратимо. Все участники, посты и настройки сообщества будут удалены.",
            "Удалить сообщество",
            "К сообществу",
        ] {
            assert!(
                html.contains(text),
                "missing community settings text {text}"
            );
        }
        for section in ["general", "privacy", "danger"] {
            assert!(html.contains(&format!("id=\"flora-community-settings-tab-{section}\"")));
        }
        assert!(html.contains("href=\"/communities/rustaceans\""));
        assert!(html.contains("value=\"Rustaceans\""));
        assert!(html.contains("value=\"rustaceans\""));
        assert!(html.contains("type=\"radio\""));
        assert!(html.contains("type=\"checkbox\""));
        assert!(html.contains("type=\"file\""));
        assert!(html.contains("disabled"));
        assert_eq!(html.matches(" checked").count(), 1);
        assert!(!html.contains("<form"));
        assert!(!html.contains("data-flora-payload=\""));
        assert!(!html.contains("data-flora-view=\""));
    }

    #[test]
    fn a_public_community_settings_toggle_is_checked_and_read_only() {
        let html = community_settings_html(false);
        assert_eq!(html.matches(" checked").count(), 2);
        assert!(!html.contains("Включено"));
        assert!(!html.contains("Выключено"));
        assert!(html.contains("disabled"));
        assert!(!html.contains("<form"));
    }

    fn music_hub_card() -> MusicHubCard {
        MusicHubCard {
            genres: [
                "pop",
                "hiphop",
                "electronics",
                "rock",
                "instrumental",
                "jazz",
                "folk",
                "rnb",
            ]
            .into_iter()
            .zip([
                "Поп",
                "Хип-хоп",
                "Электроника",
                "Рок",
                "Инструментальная",
                "Джаз",
                "Фолк",
                "R&B",
            ])
            .map(|(id, title)| MusicGenreLinkSource {
                id: id.to_string(),
                title: title.to_string(),
            })
            .collect(),
        }
    }

    #[test]
    fn a_music_hub_body_carries_the_trellis_web_music_classes_and_genre_links() {
        let data = PageData::new(
            Route::Music,
            Locale::Ru,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        let content = resolve_music_hub(&data, music_hub_card()).expect("music hub");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-music\""));
        for class in [
            "flora-music__heading flora-trellis-web-music-title",
            "flora-music__search flora-trellis-web-music-search",
            "flora-music__tabs flora-trellis-web-music-tabs",
            "flora-music__genres-heading flora-trellis-web-music-genres_heading",
            "flora-music__genres flora-trellis-web-music-genres",
            "flora-music__genre flora-trellis-web-music-genre",
        ] {
            assert!(html.contains(class), "missing music hub class {class}");
        }
        for text in [
            "Поиск по музыке",
            "Рекомендации",
            "Моя музыка",
            "Жанры",
            "Поп",
            "Хип-хоп",
            "Электроника",
            "Рок",
            "Инструментальная",
            "Джаз",
            "Фолк",
            "R&amp;B",
        ] {
            assert!(html.contains(text), "missing music hub text {text}");
        }
        assert!(
            !html.contains("<h1"),
            "the source hub has no visible title heading"
        );
        let mut cursor = 0;
        for genre in [
            "pop",
            "hiphop",
            "electronics",
            "rock",
            "instrumental",
            "jazz",
            "folk",
            "rnb",
        ] {
            let needle = format!("href=\"/music/genre/{genre}\"");
            let offset = html[cursor..]
                .find(&needle)
                .unwrap_or_else(|| panic!("missing genre link {genre}"));
            cursor += offset + needle.len();
        }
        assert_eq!(
            html.matches("flora-trellis-web-music-genre\"").count(),
            8,
            "one card per catalog genre"
        );
        assert_eq!(
            html.matches("flora-music__tab--active").count(),
            1,
            "only «Рекомендации» is active"
        );
        assert!(html.contains(
            "flora-music__tab--active\"><span class=\"flora-music__tab-label\">Рекомендации</span>"
        ));
        assert!(html.contains("href=\"/music/genre/rock\""));
        assert!(!html.contains("data-flora-payload=\""));
        assert!(!html.contains("data-flora-view=\""));
        assert!(!html.contains("<script"));
    }

    fn music_genre_card() -> MusicGenreCard {
        MusicGenreCard {
            title: "Рок".to_string(),
            subgenres: vec![
                MusicSubgenreSourceCard {
                    id: "indie".to_string(),
                    title: "Инди".to_string(),
                },
                MusicSubgenreSourceCard {
                    id: "punk".to_string(),
                    title: "Панк".to_string(),
                },
            ],
            collections: vec![
                MusicCollectionCard {
                    title: "Популярное".to_string(),
                    tracks: vec![MusicTrackSourceCard {
                        title: "Ночной город".to_string(),
                        artist: "Аврора".to_string(),
                        duration_ms: 225_000,
                        cover_color_id: None,
                        track_kind_id: None,
                        own_platform: false,
                    }],
                },
                MusicCollectionCard {
                    title: "Новое".to_string(),
                    tracks: Vec::new(),
                },
            ],
        }
    }

    #[test]
    fn a_music_genre_body_carries_the_trellis_web_music_genre_classes() {
        let data = PageData::new(
            Route::MusicGenre {
                genre_id: "rock".to_string(),
            },
            Locale::Ru,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        let content = resolve_music_genre(&data, music_genre_card(), None).expect("music genre");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-music_genre\""));
        for class in [
            "flora-music-genre__heading flora-trellis-web-music_genre-title",
            "flora-music-genre__chips flora-trellis-web-music_genre-chips",
            "flora-music-genre__collection flora-trellis-web-music_genre-popular",
            "flora-music-genre__collection flora-trellis-web-music_genre-fresh",
            "flora-music-genre__chip flora-trellis-web-music_genre-chip",
        ] {
            assert!(html.contains(class), "missing music genre class {class}");
        }
        for text in [
            "Жанр",
            "Рок",
            "Всё",
            "Инди",
            "Панк",
            "Популярное",
            "Новое",
            "Ночной город",
            "Аврора",
            "3:45",
            "Н",
            "Здесь появятся треки жанра.",
        ] {
            assert!(html.contains(text), "missing music genre text {text}");
        }
        assert_eq!(
            html.matches("flora-music-genre__chip ").count(),
            3,
            "«Всё» plus two subgenre chips"
        );
        assert_eq!(
            html.matches("flora-music-genre__chip--active").count(),
            1,
            "only «Всё» is active on the genre route"
        );
        assert!(html.contains("flora-music-genre__chip--active\">Всё<"));
        assert!(!html.contains("data-flora-payload=\""));
        assert!(!html.contains("data-flora-view=\""));
        assert!(!html.contains("<script"));
    }

    #[test]
    fn a_music_subgenre_body_carries_the_trellis_web_music_subgenre_classes() {
        let data = PageData::new(
            Route::MusicSubgenre {
                genre_id: "rock".to_string(),
                subgenre_id: "punk".to_string(),
            },
            Locale::Ru,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        let content =
            resolve_music_genre(&data, music_genre_card(), Some("punk")).expect("music subgenre");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-music_subgenre\""));
        for class in [
            "flora-music-genre__heading flora-trellis-web-music_subgenre-title",
            "flora-music-genre__chips flora-trellis-web-music_subgenre-chips",
            "flora-music-genre__collection flora-trellis-web-music_subgenre-popular",
            "flora-music-genre__collection flora-trellis-web-music_subgenre-fresh",
            "flora-music-genre__chip flora-trellis-web-music_subgenre-chip",
        ] {
            assert!(html.contains(class), "missing music subgenre class {class}");
        }
        assert_eq!(
            html.matches("flora-music-genre__chip ").count(),
            3,
            "«Всё» plus two subgenre chips"
        );
        assert_eq!(
            html.matches("flora-music-genre__chip--active").count(),
            1,
            "exactly one matching chip is active"
        );
        assert!(html.contains("flora-music-genre__chip--active\">Панк<"));
        assert!(!html.contains("flora-music-genre__chip--active\">Всё<"));
        assert!(!html.contains("flora-trellis-web-music_genre-"));
        assert!(!html.contains("data-flora-payload=\""));
        assert!(!html.contains("<script"));
    }

    fn music_artist_card(linked: bool) -> MusicArtistCard {
        MusicArtistCard {
            display_name: "Аврора".to_string(),
            tracks_count: 2,
            linked_user_uuid: linked.then(|| "11111111-1111-4111-8111-111111111111".to_string()),
        }
    }

    fn music_artist_tracks() -> Vec<MusicTrackSourceCard> {
        vec![
            MusicTrackSourceCard {
                title: "Ночной город".to_string(),
                artist: "Аврора".to_string(),
                duration_ms: 225_000,
                cover_color_id: None,
                track_kind_id: None,
                own_platform: false,
            },
            MusicTrackSourceCard {
                title: "Первый свет".to_string(),
                artist: "Аврора".to_string(),
                duration_ms: 241_000,
                cover_color_id: None,
                track_kind_id: None,
                own_platform: false,
            },
        ]
    }

    fn music_artist_page() -> PageData {
        PageData::new(
            Route::MusicArtist {
                artist_uuid: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".to_string(),
            },
            Locale::Ru,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        )
    }

    #[test]
    fn a_music_artist_body_carries_the_trellis_web_music_artist_classes() {
        let content = resolve_music_artist(
            &music_artist_page(),
            music_artist_card(true),
            music_artist_tracks(),
            2,
        )
        .expect("music artist");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-music_artist\""));
        for class in [
            "flora-music-artist__kicker flora-trellis-web-music_artist-kicker",
            "flora-music-artist__title flora-trellis-web-music_artist-title",
            "flora-music-artist__meta flora-trellis-web-music_artist-meta",
            "flora-music-artist__actions flora-trellis-web-music_artist-actions",
            "flora-music-artist__divider flora-trellis-web-music_artist-divider",
            "flora-music-artist__tracks flora-trellis-web-music_artist-tracks",
            "flora-music-artist__track flora-trellis-web-music_artist-track",
        ] {
            assert!(html.contains(class), "missing music artist class {class}");
        }
        for text in [
            "Артист",
            "Аврора",
            "2 трека",
            "Слушать",
            "Ночной город",
            "3:45",
            "Первый свет",
            "4:01",
            "Профиль",
        ] {
            assert!(html.contains(text), "missing music artist text {text}");
        }
        assert!(html.contains("href=\"/profile/11111111-1111-4111-8111-111111111111\""));
        assert_eq!(
            html.matches("flora-music-artist__track flora-trellis")
                .count(),
            2,
            "one row per artist track"
        );
        assert!(!html.contains("disabled"));
        assert!(!html.contains("data-flora-payload=\""));
        assert!(!html.contains("data-flora-view=\""));
        assert!(!html.contains("<script"));
    }

    #[test]
    fn a_music_artist_without_a_linked_user_renders_no_profile_link() {
        let content = resolve_music_artist(
            &music_artist_page(),
            music_artist_card(false),
            music_artist_tracks(),
            2,
        )
        .expect("music artist");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("Аврора"));
        assert!(!html.contains("flora-music-artist__profile"));
        assert!(!html.contains(">Профиль<"));
    }

    #[test]
    fn a_music_artist_falls_back_to_the_first_page_total_and_shows_more() {
        let mut artist = music_artist_card(true);
        artist.tracks_count = 0;
        let content = resolve_music_artist(&music_artist_page(), artist, music_artist_tracks(), 3)
            .expect("music artist");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains(">3 трека<"));
        assert!(!html.contains(">0 треков<"));
        assert!(html.contains("artistTracksMoreBtn"));
        assert!(html.contains("Показать ещё"));
    }

    #[test]
    fn an_empty_music_artist_renders_the_source_hint_and_disables_listening() {
        let content =
            resolve_music_artist(&music_artist_page(), music_artist_card(true), Vec::new(), 0)
                .expect("music artist");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("У этого артиста пока нет треков."));
        assert!(html.contains("flora-music-artist__tracks flora-trellis-web-music_artist-tracks"));
        assert!(html.contains("disabled"));
        assert!(!html.contains("flora-music-artist__track flora-trellis"));
    }

    fn music_playlist_card() -> MusicPlaylistCard {
        MusicPlaylistCard {
            title: "Избранное".to_string(),
            track_count: 1,
            tracks: vec![MusicTrackSourceCard {
                title: "Ночной город".to_string(),
                artist: "Аврора".to_string(),
                duration_ms: 225_000,
                cover_color_id: None,
                track_kind_id: None,
                own_platform: false,
            }],
            variant: "user".to_string(),
            cover: String::new(),
            can_delete: false,
        }
    }

    fn music_playlist_page() -> PageData {
        PageData::new(
            Route::MusicPlaylist {
                playlist_id: "playlist-favorites".to_string(),
            },
            Locale::Ru,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        )
    }

    #[test]
    fn a_music_playlist_body_carries_the_trellis_web_music_playlist_classes() {
        let content = resolve_music_playlist(&music_playlist_page(), music_playlist_card())
            .expect("music playlist");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-music_playlist\""));
        for class in [
            "flora-music-playlist__cover flora-trellis-web-music_playlist-cover",
            "flora-music-playlist__kicker flora-trellis-web-music_playlist-kicker",
            "flora-music-playlist__title flora-trellis-web-music_playlist-title",
            "flora-music-playlist__meta flora-trellis-web-music_playlist-meta",
            "flora-music-playlist__actions flora-trellis-web-music_playlist-actions",
            "flora-music-playlist__divider flora-trellis-web-music_playlist-divider",
            "flora-music-playlist__tracks flora-trellis-web-music_playlist-tracks",
            "flora-music-playlist__track flora-trellis-web-music_playlist-track",
        ] {
            assert!(html.contains(class), "missing music playlist class {class}");
        }
        for text in [
            "Плейлист",
            "Избранное",
            "Профиль",
            "1 трек",
            "Слушать",
            "Ночной город",
            "Аврора",
            "3:45",
        ] {
            assert!(html.contains(text), "missing music playlist text {text}");
        }
        assert_eq!(
            html.matches("flora-music-playlist__track flora-trellis")
                .count(),
            1,
            "one row per playlist track"
        );
        assert!(!html.contains("disabled"));
        assert!(!html.contains("data-flora-payload=\""));
        assert!(!html.contains("data-flora-view=\""));
        assert!(!html.contains("<script"));
    }

    #[test]
    fn a_music_playlist_renders_the_signed_in_author_and_delete_action() {
        let mut page = music_playlist_page();
        page.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
            display_name: "Local QA".to_string(),
            username: "localqa".to_string(),
            ..AccountRender::default()
        });
        let mut playlist = music_playlist_card();
        playlist.can_delete = true;
        let content = resolve_music_playlist(&page, playlist).expect("music playlist");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("flora-music-playlist__header"));
        assert!(html.contains("flora-music-playlist__delete"));
        assert!(html.contains(">Удалить<"));
        assert!(html.contains(">Local QA<"));
        assert!(!html.contains(">Профиль<"));
    }

    #[test]
    fn a_music_playlist_renders_the_own_platform_track_badge_and_remove_label() {
        let mut playlist = music_playlist_card();
        playlist.tracks[0].own_platform = true;
        let content =
            resolve_music_playlist(&music_playlist_page(), playlist).expect("music playlist");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("myMusicTrackOwnBadgeWrap"));
        assert!(html.contains("myMusicTrackOwnBadgeIcon"));
        assert!(html.contains("Это ваш трек, публично загруженный на площадку"));
        assert!(html.contains("aria-label=\"Удалить «Ночной город» с площадки\""));

        let plain = resolve_music_playlist(&music_playlist_page(), music_playlist_card())
            .expect("music playlist");
        let plain_html = body(plain, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(!plain_html.contains("myMusicTrackOwnBadgeWrap"));
        assert!(!plain_html.contains("с площадки"));
    }

    #[test]
    fn an_empty_music_playlist_renders_the_source_hint_and_disables_listening() {
        let mut playlist = music_playlist_card();
        playlist.track_count = 0;
        playlist.tracks = Vec::new();
        let content =
            resolve_music_playlist(&music_playlist_page(), playlist).expect("music playlist");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("В этом плейлисте пока нет треков."));
        assert!(
            html.contains("flora-music-playlist__tracks flora-trellis-web-music_playlist-tracks")
        );
        assert!(html.contains("disabled"));
        assert!(!html.contains("flora-music-playlist__track flora-trellis"));
        assert!(html.contains("0 треков"));
    }

    #[test]
    fn an_empty_communities_list_renders_the_source_hint() {
        let data = PageData::new(
            Route::Communities,
            Locale::Ru,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        let content = resolve(&data).expect("communities empty");
        let Body::Communities(page) = &content.body else {
            panic!("communities body");
        };
        assert!(page.items.is_empty());
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("Пока нет рекомендаций"));
        assert!(!html.contains("flora-trellis-web-communities-card"));
    }

    #[test]
    fn non_communities_surfaces_stay_outside_the_communities_trellis_scope() {
        for route in [
            Route::Feed { page: 1 },
            Route::Rules,
            Route::Download,
            Route::People { query: None },
            Route::CommunitiesOwn,
        ] {
            let mut data = feed_request(1);
            data.route = route;
            let content = resolve(&data).expect("content");
            let html = body(content, HydrationAttributes::ssr_only())
                .into_view()
                .to_html();
            assert!(
                !html.contains("class=\"flora-page flora-trellis-web-communities\""),
                "{} must not carry the communities trellis scope",
                data.route.key()
            );
        }
    }

    #[test]
    fn communities_own_body_carries_the_trellis_web_communities_own_classes() {
        let data = PageData::new(
            Route::CommunitiesOwn,
            Locale::Ru,
            "https://social.flora-s.net".to_string(),
            Theme::Dark,
        );
        let html = body(
            resolve(&data).expect("communities own"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-communities_own\""));
        assert!(!html.contains("flora-trellis-web-communities_own-title"));
        assert!(
            html.contains("class=\"flora-page__empty flora-trellis-web-communities_own-empty\"")
        );
        assert!(!html.contains("Ваши сообщества"));
        assert!(html.contains("Сообщество не найдено."));
        assert!(html.contains("href=\"/communities\""));
        assert!(html.contains(">К списку</a>"));
        assert!(!html.contains("data-flora-payload=\""));
    }

    #[test]
    fn other_surfaces_stay_outside_the_new_tier_two_trellis_scopes() {
        for route in [
            Route::Feed { page: 1 },
            Route::Rules,
            Route::Download,
            Route::People { query: None },
        ] {
            let mut data = feed_request(1);
            data.route = route;
            let content = resolve(&data).expect("content");
            let html = body(content, HydrationAttributes::ssr_only())
                .into_view()
                .to_html();
            assert!(
                !html.contains("flora-trellis-web-compose"),
                "{} must not carry the compose alias scope",
                data.route.key()
            );
            assert!(
                !html.contains("flora-trellis-web-communities_own"),
                "{} must not carry the communities_own scope",
                data.route.key()
            );
        }
    }

    #[test]
    fn feed_pagination_links_carry_rel_prev_and_next() {
        use crate::content::NavLink;

        fn pagination(previous: Option<NavLink>, next: Option<NavLink>) -> Pagination {
            Pagination {
                aria_label: "Feed pages".to_string(),
                previous,
                next,
                status: "Page 2 of 3".to_string(),
            }
        }

        fn link(href: &str, label: &str) -> NavLink {
            NavLink {
                href: href.to_string(),
                label: label.to_string(),
            }
        }

        let both = pagination(
            Some(link("/feed?page=1", "Previous")),
            Some(link("/feed?page=3", "Next")),
        );
        let both_html = pagination_view(both).into_view().to_html();
        assert_eq!(both_html.matches("rel=\"prev\"").count(), 1);
        assert_eq!(both_html.matches("rel=\"next\"").count(), 1);
        assert!(both_html.contains("href=\"/feed?page=1\""));
        assert!(both_html.contains("href=\"/feed?page=3\""));
        assert!(both_html.contains("Page 2 of 3"));

        let previous_only = pagination(Some(link("/feed?page=1", "Previous")), None);
        let previous_html = pagination_view(previous_only).into_view().to_html();
        assert_eq!(previous_html.matches("rel=\"prev\"").count(), 1);
        assert!(!previous_html.contains("rel=\"next\""));

        let next_only = pagination(None, Some(link("/feed?page=3", "Next")));
        let next_html = pagination_view(next_only).into_view().to_html();
        assert_eq!(next_html.matches("rel=\"next\"").count(), 1);
        assert!(!next_html.contains("rel=\"prev\""));

        let none_html = pagination_view(pagination(None, None))
            .into_view()
            .to_html();
        assert!(!none_html.contains("rel=\"prev\""));
        assert!(!none_html.contains("rel=\"next\""));
        assert!(none_html.contains("Page 2 of 3"));
    }
}
