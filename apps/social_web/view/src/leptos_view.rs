#![forbid(unsafe_code)]
//! Leptos body view for the shared `social.*` content model.
//!
//! The module is feature-gated: `leptos-ssr` renders the same body the shell
//! emits through `render-contracts`, and `leptos-hydrate` adopts that DOM in
//! the P5-3 `wasm-entry`. Both renderers consume [`PageContent`] and
//! [`HydrationAttributes`], so localization, list identity and the hydration
//! signature cannot drift between server and client.

#[cfg(feature = "leptos-ssr")]
use flora_ui::leptos_view::Textarea;
use flora_ui::leptos_view::{
    Avatar, Button, Card, EmptyState, Field, Form, HiddenInput, List, Stack, Text,
};
use flora_ui::{
    AvatarSize, ButtonType, ButtonVariant, FormMethod, Heading, InputType, ListKind, StackGap,
    TextTone,
};
use leptos::prelude::*;

use crate::content::{
    AccountChrome, Active, Body, Chrome, CommunitiesContent, CommunitiesOwnContent, CommunityCard,
    CommunityContent, ComposeSurface, DownloadContent, ErrorContent, FEED_HREF, FeedContent,
    LOGIN_HREF, LOGOUT_ACTION, LoginContent, MusicGenreSurface, NOTIFICATIONS_EMPTY_ID,
    NOTIFICATIONS_HREF, NOTIFICATIONS_LIST_ID, NOTIFICATIONS_STATUS_ID, NOTIFICATIONS_UNREAD_ID,
    NotificationsContent, PEOPLE_HREF, PROFILE_HREF, PageContent, Pagination, PeopleContent,
    PersonCard, PostCard, ProfileContent, ProfileOwnContent, ProfilePost, RULES_HREF, RulesContent,
    SETTINGS_HREF,
};
#[cfg(feature = "leptos-ssr")]
use crate::content::{
    CommunitySettingsCard, CommunitySettingsContent, ComposeContent, EnrollmentContent,
    MessagesContent, MusicArtistContent, MusicCollectionContent, MusicGenreContent,
    MusicHubContent, MusicPlaylistContent, MusicTrackCard, SettingsContent, SettingsField,
    SettingsFieldKind, SettingsForm, music_track_count_label, track_duration_label,
};
use crate::hydration::{self, HydrationAttributes, MAIN_ELEMENT_ID};

/// Renders the hydrated `<body>` content: skip link, header, main and footer.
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
    let main = main_element(
        &route_key,
        theme.as_str(),
        &hydration,
        main_body(content),
        trellis,
    );
    let skip = skip_link(&chrome);
    let header = site_header(&chrome, active, account.as_ref());
    let footer = site_footer(&chrome);
    view! {
        {skip}
        {header}
        {main}
        {footer}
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
    let PageContent {
        route_key, body, ..
    } = content;
    match body {
        Body::Feed(feed) => feed_children(&route_key, feed),
        Body::Profile(profile) => profile_children(&route_key, profile),
        Body::ProfileOwn(profile) => profile_own_children(&route_key, profile),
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
        Body::Communities(communities) => communities_children(communities),
        Body::Community(community) => community_children(community),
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
        Body::People(people) => people_children(&route_key, people),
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

fn skip_link(chrome: &Chrome) -> AnyView {
    let id = hydration::link_node("skip", "#flora-main").dom_attr();
    let label = chrome.skip_label.clone();
    view! {
        <a class="flora-skip-link" href="#flora-main" data-flora-id=id>{label}</a>
    }
    .into_any()
}

fn site_header(chrome: &Chrome, active: Active, account: Option<&AccountChrome>) -> AnyView {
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
    // Own profile and notifications are authenticated Tier 1 routes: a
    // signed-out browser gets no dead primary-navigation entry.
    let profile_link = account.is_some().then(|| {
        view! {
            <li>
                <a class="flora-nav-link" href=PROFILE_HREF aria-current=profile_current data-flora-id=profile_id>
                    {profile}
                </a>
            </li>
        }
        .into_any()
    });
    let notifications_link = account.is_some().then(|| {
        view! {
            <li>
                <a class="flora-nav-link" href=NOTIFICATIONS_HREF aria-current=notifications_current data-flora-id=notifications_id>
                    {notifications}
                </a>
            </li>
        }
        .into_any()
    });
    let account = account_area(chrome, account);
    view! {
        <header class="flora-site-header">
            <a class="flora-brand" href=FEED_HREF data-flora-id=brand_id>{site}</a>
            <nav aria-label=nav_aria>
                <List class="flora-nav-list">
                    <li>
                        <a class="flora-nav-link" href=FEED_HREF aria-current=feed_current data-flora-id=feed_id>
                            {feed}
                        </a>
                    </li>
                    <li>
                        <a class="flora-nav-link" href=PEOPLE_HREF aria-current=people_current data-flora-id=people_id>
                            {people}
                        </a>
                    </li>
                    {profile_link}
                    {notifications_link}
                    <li>
                        <a class="flora-nav-link" href=RULES_HREF aria-current=rules_current data-flora-id=rules_id>
                            {rules}
                        </a>
                    </li>
                </List>
            </nav>
            {account}
        </header>
    }
    .into_any()
}

/// Signed-in logout form or the signed-out sign-in link.
///
/// The header is server markup and is not hydrated, so the CSRF value stays in
/// the rendered DOM and never enters the hydration payload.
fn account_area(chrome: &Chrome, account: Option<&AccountChrome>) -> AnyView {
    match account {
        Some(state) => {
            let csrf = state.csrf_token.clone();
            let label = chrome.logout_label.clone();
            let aria = chrome.logout_label.clone();
            view! {
                <div class="flora-account">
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
                <div class="flora-account">
                    <a class="flora-nav-link" href=LOGIN_HREF data-flora-id=id>{label}</a>
                </div>
            }
            .into_any()
        }
    }
}

fn site_footer(chrome: &Chrome) -> AnyView {
    let site = chrome.site_name.clone();
    view! { <footer class="flora-site-footer"><p>{site}</p></footer> }.into_any()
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

fn main_element(
    route_key: &str,
    theme: &str,
    hydration: &HydrationAttributes,
    children: Vec<AnyView>,
    trellis: TrellisSurface,
) -> AnyView {
    let id = hydration::main_node(route_key).dom_attr();
    let class = trellis.class();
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

fn feed_children(route_key: &str, feed: FeedContent) -> Vec<AnyView> {
    let FeedContent {
        heading: heading_text,
        intro: intro_text,
        posts_label,
        empty,
        posts,
        pagination,
        compose,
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
    if let Some(empty) = empty {
        children.push(view! { <EmptyState title=empty/> }.into_any());
    }
    if !posts.is_empty() {
        let items: Vec<AnyView> = posts.into_iter().map(post_card).collect();
        let list_id = hydration::list_node(route_key, "feed");
        children.push(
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
        children.push(pagination_view(pagination));
    }
    children
}

fn post_card(post: PostCard) -> AnyView {
    let item_id =
        hydration::item_node("feed-post", &format!("{}|{}", post.author, post.title)).dom_attr();
    let href = format!("/profile/{}", post.author);
    let author_id = hydration::link_node_scoped(
        "post-author",
        &href,
        &format!("{}|{}", post.author, post.title),
    )
    .dom_attr();
    let PostCard {
        title,
        author: _,
        by,
        excerpt,
    } = post;
    view! {
        <li class="flora-trellis-web-feed-post" data-flora-id=item_id>
            <Card>
                <Stack gap=StackGap::Fine>
                    <h2 class="flora-post__title">{title}</h2>
                    <p class="flora-post__meta">
                        <a href=href data-flora-id=author_id>{by}</a>
                    </p>
                    <p class="flora-post__excerpt">{excerpt}</p>
                </Stack>
            </Card>
        </li>
    }
    .into_any()
}

fn profile_children(route_key: &str, profile: ProfileContent) -> Vec<AnyView> {
    let ProfileContent {
        name,
        handle,
        bio,
        posts_label,
        empty,
        posts,
        back_label,
    } = profile;
    let mut children = vec![
        view! {
            <div class="flora-trellis-web-profile_username-avatar">
                <Avatar display_name=name.clone() initials=avatar_initials(&name)/>
            </div>
        }
        .into_any(),
        view! {
            <Text
                content=name
                heading=Some(Heading::H1)
                class="flora-page__title flora-trellis-web-profile_username-title"
            />
        }
        .into_any(),
        view! {
            <p class="flora-page__intro flora-trellis-web-profile_username-handle">{handle}</p>
        }
        .into_any(),
        view! {
            <p class="flora-profile__bio flora-trellis-web-profile_username-bio">{bio}</p>
        }
        .into_any(),
        view! {
            <Text
                content=posts_label.clone()
                heading=Some(Heading::H2)
                class="flora-trellis-web-profile_username-posts_heading"
            />
        }
        .into_any(),
    ];
    if let Some(empty) = empty {
        children.push(view! { <EmptyState title=empty/> }.into_any());
    }
    // The authored profile layout keeps a list row even when a profile has no
    // posts, so the public surface renders an empty list instead of omitting it.
    children.push(profile_posts_list(
        route_key,
        "profile",
        posts_label,
        posts,
        "flora-trellis-web-profile_username-list",
        "flora-trellis-web-profile_username-profile_post",
        None,
    ));
    children.push(profile_back_link(back_label));
    children
}

fn profile_own_children(route_key: &str, profile: ProfileOwnContent) -> Vec<AnyView> {
    let ProfileOwnContent {
        name,
        handle,
        bio,
        posts_label,
        empty,
        posts,
        public_label,
        public_href,
        people_label,
        settings_label,
        back_label,
    } = profile;
    let mut children = vec![
        view! {
            <div class="flora-trellis-web-profile-avatar">
                <Avatar display_name=name.clone() initials=avatar_initials(&name)/>
            </div>
        }
        .into_any(),
        view! {
            <Text
                content=name
                heading=Some(Heading::H1)
                class="flora-page__title flora-trellis-web-profile-title"
            />
        }
        .into_any(),
        view! {
            <p class="flora-page__intro flora-trellis-web-profile-handle">{handle}</p>
        }
        .into_any(),
        view! { <p class="flora-profile__bio flora-trellis-web-profile-bio">{bio}</p> }.into_any(),
        view! {
            <Text
                content=posts_label.clone()
                heading=Some(Heading::H2)
                class="flora-trellis-web-profile-posts_heading"
            />
        }
        .into_any(),
    ];
    // The authored layout keeps one list box in every state; the empty state is
    // a row inside it, so no conditional direct grid child can shift the grid.
    children.push(profile_posts_list(
        route_key,
        "profile-own",
        posts_label,
        posts,
        "flora-trellis-web-profile-list",
        "flora-trellis-web-profile-profile_post",
        empty,
    ));
    let public_id = hydration::link_node("profile-own-public", &public_href).dom_attr();
    let people_id = hydration::link_node("profile-own-people", PEOPLE_HREF).dom_attr();
    let settings_id = hydration::link_node("profile-own-settings", SETTINGS_HREF).dom_attr();
    children.push(
        view! {
            <p class="flora-profile__links flora-trellis-web-profile-links">
                <a href=public_href data-flora-id=public_id>{public_label}</a>
                " "
                <a href=PEOPLE_HREF data-flora-id=people_id>{people_label}</a>
                " "
                <a href=SETTINGS_HREF data-flora-id=settings_id>{settings_label}</a>
            </p>
        }
        .into_any(),
    );
    children.push(profile_own_back_link(back_label));
    children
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
) -> AnyView {
    let empty_row = empty.map(|title| {
        view! {
            <li class="flora-profile__posts-empty">
                <EmptyState title=title/>
            </li>
        }
        .into_any()
    });
    let items: Vec<AnyView> = posts
        .into_iter()
        .map(|post| {
            let item_id = hydration::item_node("profile-post", &post.title).dom_attr();
            let class = if item_class.is_empty() {
                "flora-ui-card".to_string()
            } else {
                format!("flora-ui-card {item_class}")
            };
            view! {
                <li class=class data-flora-id=item_id>
                    <h2 class="flora-post__title">{post.title}</h2>
                    <p class="flora-post__excerpt">{post.excerpt}</p>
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

/// Own profile back link: the shared paragraph plus its generated box class.
fn profile_own_back_link(label: String) -> AnyView {
    let id = hydration::link_node("back", FEED_HREF).dom_attr();
    view! {
        <p class="flora-profile__back flora-trellis-web-profile-back">
            <a class="flora-nav-link" href=FEED_HREF data-flora-id=id>{label}</a>
        </p>
    }
    .into_any()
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

/// `/settings` H1: the shared title plus its generated trellis box class.
#[cfg(feature = "leptos-ssr")]
fn settings_heading(content: String) -> AnyView {
    view! {
        <Text
            content=content
            heading=Some(Heading::H1)
            class="flora-page__title flora-trellis-web-settings-title"
        />
    }
    .into_any()
}

/// `/settings` intro: the shared intro plus its generated trellis box class.
#[cfg(feature = "leptos-ssr")]
fn settings_intro(content: String) -> AnyView {
    view! {
        <Text
            content=content
            tone=TextTone::Secondary
            class="flora-page__intro flora-trellis-web-settings-intro"
        />
    }
    .into_any()
}

/// Security section heading inside its declared box.
#[cfg(feature = "leptos-ssr")]
fn settings_security_heading(content: String) -> AnyView {
    view! {
        <Text
            content=content
            heading=Some(Heading::H2)
            class="flora-trellis-web-settings-security_heading"
        />
    }
    .into_any()
}

/// Security section intro inside its declared box.
#[cfg(feature = "leptos-ssr")]
fn settings_security_intro(content: String) -> AnyView {
    view! {
        <Text
            content=content
            tone=TextTone::Secondary
            class="flora-page__intro flora-trellis-web-settings-security_intro"
        />
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn settings_children(settings: SettingsContent) -> Vec<AnyView> {
    let SettingsContent {
        heading: heading_text,
        intro: intro_text,
        security_heading,
        security_intro,
        error,
        notice,
        action,
        csrf_token,
        setup,
        enrollment,
        disable,
        back_label,
    } = settings;
    // Both status messages are conditional, so they render inside one
    // always-present container under the intro: the box keeps its declared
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
    // The one-time enrolment belongs to the setup flow, so it renders as the
    // tail of the setup section: the enrolment state adds no grid child either.
    let enrollment_views = enrollment.map_or_else(Vec::new, |enrollment| {
        let EnrollmentContent {
            intro: enrollment_intro,
            secret_label,
            secret,
            uri_label,
            uri,
            enable,
        } = enrollment;
        vec![
            intro(enrollment_intro),
            view! {
                <p class="flora-post__meta">{secret_label}</p>
                <p><code class="flora-settings__secret">{secret}</code></p>
                <p class="flora-post__meta">{uri_label}</p>
                <p><code class="flora-settings__secret">{uri}</code></p>
            }
            .into_any(),
            settings_form_view("enable", enable, &csrf_token, &action, "", Vec::new()),
        ]
    });
    vec![
        settings_heading(heading_text),
        settings_intro(intro_text),
        alerts,
        settings_security_heading(security_heading),
        settings_security_intro(security_intro),
        settings_form_view(
            "setup",
            setup,
            &csrf_token,
            &action,
            "flora-trellis-web-settings-setup",
            enrollment_views,
        ),
        settings_form_view(
            "disable",
            disable,
            &csrf_token,
            &action,
            "flora-trellis-web-settings-disable",
            Vec::new(),
        ),
        settings_back_link(back_label),
    ]
}

/// Settings back link: the shared paragraph plus its generated box class.
#[cfg(feature = "leptos-ssr")]
fn settings_back_link(label: String) -> AnyView {
    let id = hydration::link_node("settings-back", PROFILE_HREF).dom_attr();
    view! {
        <p class="flora-profile__back flora-trellis-web-settings-back">
            <a class="flora-nav-link" href=PROFILE_HREF data-flora-id=id>{label}</a>
        </p>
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
    let SettingsForm {
        legend,
        form_id,
        form_token,
        fields,
        submit_label,
    } = form;
    let mut form_children: Vec<AnyView> = vec![
        view! { <HiddenInput name="__flora_form_id" value=form_id.clone()/> }.into_any(),
        view! { <HiddenInput name="__flora_form_token" value=form_token/> }.into_any(),
        view! { <HiddenInput name="__flora_csrf" value=csrf_token.to_string()/> }.into_any(),
        // Must stay empty; the shell rejects a filled honeypot (P0-D11).
        view! { <HiddenInput name="__flora_website" value=""/> }.into_any(),
    ];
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
        };
        form_children.push(input);
    }
    form_children
        .push(view! { <Button label=submit_label button_type=ButtonType::Submit/> }.into_any());
    let section_id = hydration::item_node("settings-form", key).dom_attr();
    let class = if box_class.is_empty() {
        "flora-settings__section".to_string()
    } else {
        format!("flora-settings__section {box_class}")
    };
    view! {
        <section class=class data-flora-id=section_id>
            <Text content=legend.clone() heading=Some(Heading::H3)/>
            <Form action=action.to_string() method=FormMethod::Post aria_label=Some(legend)>
                {form_children}
            </Form>
            {trailing}
        </section>
    }
    .into_any()
}

fn people_children(route_key: &str, people: PeopleContent) -> Vec<AnyView> {
    let PeopleContent {
        heading: heading_text,
        intro: intro_text,
        search_label,
        search_hint,
        submit_label,
        clear_label,
        query,
        found,
        results_label,
        empty,
        people,
    } = people;
    let field_node = hydration::item_node("people-search", route_key);
    let has_query = query.is_some();
    let search = view! {
        <Field
            id="people-q"
            name="q"
            label=search_label
            kind=InputType::Search
            value=query
            hint=Some(search_hint)
            node_id=Some(field_node)
        />
    }
    .into_any();
    let submit = view! { <Button label=submit_label button_type=ButtonType::Submit/> }.into_any();
    // The clear link is conditional, so it lives inside the search form instead
    // of being a direct grid child of `<main>`: a missing grid item would shift
    // every later box. It shares the action row with the submit button.
    let clear = has_query.then(|| {
        let clear_id = hydration::link_node("people-clear", PEOPLE_HREF).dom_attr();
        view! {
            <p class="flora-people__clear">
                <a class="flora-nav-link" href=PEOPLE_HREF data-flora-id=clear_id>{clear_label}</a>
            </p>
        }
        .into_any()
    });
    let mut children = vec![
        people_heading(heading_text),
        people_intro(intro_text),
        view! {
            <div class="flora-trellis-web-people-search">
                <Form action=PEOPLE_HREF method=FormMethod::Get>
                    {search}
                    <div class="flora-ui-form__actions">
                        {submit}
                        {clear}
                    </div>
                </Form>
            </div>
        }
        .into_any(),
    ];
    // The result sentence and the conditional empty state share one wrapper so
    // the empty state never becomes a direct grid child of `<main>`.
    let mut summary: Vec<AnyView> =
        vec![view! { <p class="flora-page__intro">{found}</p> }.into_any()];
    if let Some(empty) = empty {
        summary.push(view! { <EmptyState title=empty/> }.into_any());
    }
    children
        .push(view! { <div class="flora-trellis-web-people-summary">{summary}</div> }.into_any());
    if !people.is_empty() {
        let items: Vec<AnyView> = people.into_iter().map(person_card).collect();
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

/// People page H1: the shared title plus its generated trellis box class.
fn people_heading(content: String) -> AnyView {
    view! {
        <Text
            content=content
            heading=Some(Heading::H1)
            class="flora-page__title flora-trellis-web-people-title"
        />
    }
    .into_any()
}

/// People page intro: the shared intro plus its generated trellis box class.
fn people_intro(content: String) -> AnyView {
    view! {
        <Text
            content=content
            tone=TextTone::Secondary
            class="flora-page__intro flora-trellis-web-people-intro"
        />
    }
    .into_any()
}

/// Uppercases the first character of up to two whitespace-separated words.
fn avatar_initials(name: &str) -> Option<String> {
    let mut words = name.split_whitespace();
    let first = words.next()?.chars().next()?;
    let mut initials = String::with_capacity(8);
    initials.extend(first.to_uppercase());
    if let Some(second) = words.next().and_then(|word| word.chars().next()) {
        initials.extend(second.to_uppercase());
    }
    Some(initials)
}

fn person_card(person: PersonCard) -> AnyView {
    let handle = person.handle.clone();
    let item_id = hydration::item_node("person", &handle).dom_attr();
    let link_id = hydration::link_node_scoped("person-profile", &person.href, &handle).dom_attr();
    let initials = avatar_initials(&person.name);
    view! {
        <li class="flora-trellis-web-people-person" data-flora-id=item_id>
            <Card>
                <Stack gap=StackGap::Fine>
                    <Avatar
                        display_name=person.name.clone()
                        initials=initials
                        size=AvatarSize::Small
                    />
                    <h2 class="flora-post__title">{person.name}</h2>
                    <p class="flora-post__meta">{handle}</p>
                    <p class="flora-post__excerpt">{person.bio}</p>
                    <p>
                        <a href=person.href data-flora-id=link_id>{person.open_label}</a>
                    </p>
                </Stack>
            </Card>
        </li>
    }
    .into_any()
}

/// `/notifications` H1: the shared title plus its generated trellis box class.
fn notifications_heading(content: String) -> AnyView {
    view! {
        <Text
            content=content
            heading=Some(Heading::H1)
            class="flora-page__title flora-trellis-web-notifications-title"
        />
    }
    .into_any()
}

/// `/notifications` intro: the shared intro plus its generated trellis box class.
fn notifications_intro(content: String) -> AnyView {
    view! {
        <Text
            content=content
            tone=TextTone::Secondary
            class="flora-page__intro flora-trellis-web-notifications-intro"
        />
    }
    .into_any()
}

fn notifications_children(_route_key: &str, notifications: NotificationsContent) -> Vec<AnyView> {
    let NotificationsContent {
        heading: heading_text,
        intro: intro_text,
        list_label,
        empty_label,
        unread_count,
        unread_label,
        unread_template,
        refresh_error,
        items,
    } = notifications;
    let is_empty = items.is_empty();
    let mut children = vec![
        notifications_heading(heading_text),
        notifications_intro(intro_text),
    ];
    children.push(
        view! {
            <p id=NOTIFICATIONS_UNREAD_ID
                class="flora-notifications__unread flora-trellis-web-notifications-unread"
                data-flora-unread-template=unread_template
                hidden=unread_count == 0>
                {unread_label}
            </p>
        }
        .into_any(),
    );
    let rows: Vec<AnyView> = items
        .into_iter()
        .map(|item| {
            let unread = if item.unread { "true" } else { "false" };
            view! {
                <li class="flora-notifications__item flora-trellis-web-notifications-notification"
                    data-flora-notification=item.uuid
                    data-flora-unread=unread>
                    <p class="flora-post__title">{item.text}</p>
                </li>
            }
            .into_any()
        })
        .collect();
    // The live refresh replaces this list's children in place; the ids and the
    // row attributes are its only contract with the SSR markup.
    children.push(
        view! {
            <ul id=NOTIFICATIONS_LIST_ID
                class="flora-notifications__list flora-trellis-web-notifications-list"
                aria-label=list_label
                aria-live="polite"
                data-flora-label-error=refresh_error>
                {rows}
            </ul>
        }
        .into_any(),
    );
    children.push(
        view! {
            <p id=NOTIFICATIONS_EMPTY_ID class="flora-notifications__empty" hidden=!is_empty>
                {empty_label}
            </p>
        }
        .into_any(),
    );
    children.push(
        view! {
            <p id=NOTIFICATIONS_STATUS_ID
                class="flora-notifications__status"
                role="status"
                hidden=true></p>
        }
        .into_any(),
    );
    children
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

/// Rules page intro: the shared intro plus its generated trellis box class.
fn rules_intro(content: String) -> AnyView {
    view! {
        <Text
            content=content
            tone=TextTone::Secondary
            class="flora-page__intro flora-trellis-web-rules-intro"
        />
    }
    .into_any()
}

fn rules_children(route_key: &str, rules: RulesContent) -> Vec<AnyView> {
    let RulesContent {
        heading: heading_text,
        intro: intro_text,
        rules,
    } = rules;
    let items: Vec<AnyView> = rules
        .into_iter()
        .enumerate()
        .map(|(index, rule)| {
            let item_id = hydration::item_node("rule", &index.to_string()).dom_attr();
            view! { <li class="flora-trellis-web-rules-rule" data-flora-id=item_id>{rule}</li> }
                .into_any()
        })
        .collect();
    let list_id = hydration::list_node(route_key, "rules");
    let children = vec![
        rules_heading(heading_text),
        rules_intro(intro_text),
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
    ];
    children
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

/// Download page body: the primary CTA, its version meta and the older rows.
///
/// The source groups the CTA and meta in `section[aria-label]` and the heading
/// and list in `section[aria-labelledby]`. Both sections keep that semantics and
/// are layout-transparent (`display: contents`), so every generated box class
/// still lands on a direct grid item of `<main>` and keeps the frame-relative
/// rectangles declared by the layout.
fn download_children(route_key: &str, download: DownloadContent) -> Vec<AnyView> {
    let DownloadContent {
        heading: heading_text,
        intro: intro_text,
        primary_label,
        latest,
        older_heading,
        download_label,
        older,
    } = download;
    let cta_label = primary_label.clone();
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
    vec![
        download_heading(heading_text),
        download_intro(intro_text),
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
                <p class="flora-download__meta flora-trellis-web-download-meta">
                    {latest.meta}
                </p>
            </section>
        }
        .into_any(),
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
    ]
}

#[cfg(feature = "leptos-ssr")]
fn compose_heading(content: String, surface: &str) -> AnyView {
    let class = format!("flora-page__title flora-trellis-web-{surface}-title");
    view! {
        <Text content=content heading=Some(Heading::H1) class=class/>
    }
    .into_any()
}

/// Compose intro: the shared intro plus its generated trellis box class.
#[cfg(feature = "leptos-ssr")]
fn compose_intro(content: String, surface: &str) -> AnyView {
    let class = format!("flora-page__intro flora-trellis-web-{surface}-intro");
    view! {
        <Text content=content tone=TextTone::Secondary class=class/>
    }
    .into_any()
}

#[cfg(feature = "leptos-ssr")]
fn compose_children(compose: ComposeContent) -> Vec<AnyView> {
    let ComposeContent {
        surface,
        heading: heading_text,
        intro,
        label,
        hint,
        submit_label,
        cancel_label,
        max_length,
        value,
        error,
        action,
        form_id,
        form_token,
        csrf_token,
    } = compose;
    let surface = surface.as_str();
    let form_label = label.clone();
    let form_class = format!("flora-trellis-web-{surface}-form");
    let cancel_class = format!("flora-profile__links flora-trellis-web-{surface}-cancel");
    vec![
        compose_heading(heading_text, surface),
        compose_intro(intro, surface),
        // The wrapper owns the generated form box. Field errors render inside
        // the field, so the conditional error state never becomes a direct grid
        // child of `<main>` and never shifts the declared rectangle.
        view! {
            <div class=form_class>
                <Form action=action method=FormMethod::Post aria_label=Some(form_label)>
                    <HiddenInput name="__flora_form_id" value=form_id/>
                    <HiddenInput name="__flora_form_token" value=form_token/>
                    <HiddenInput name="__flora_csrf" value=csrf_token/>
                    <HiddenInput name="__flora_website" value=""/>
                    <Textarea
                        id="compose-content"
                        name="content"
                        label=label.clone()
                        value=Some(value)
                        rows=8
                        max_length=Some(u32::try_from(max_length).unwrap_or(u32::MAX))
                        required=true
                        hint=Some(hint)
                        error=error
                    />
                    <div class="flora-ui-form__actions">
                        <Button label=submit_label button_type=ButtonType::Submit/>
                    </div>
                </Form>
            </div>
        }
        .into_any(),
        // The cancel paragraph is a 34 px inline-block link; its box carries
        // seven fine cells so the whole link stays visible.
        view! {
            <p class=cancel_class>
                <a class="flora-nav-link" href=FEED_HREF>{cancel_label}</a>
            </p>
        }
        .into_any(),
    ]
}

/// `/communities` H1, repeat list, empty hint and the link to the owned
/// communities. The cards are server-rendered upstream data; the page is
/// SSR-only, so no element carries a hydration node id.
fn communities_children(communities: CommunitiesContent) -> Vec<AnyView> {
    let CommunitiesContent {
        heading: heading_text,
        list_label,
        empty,
        own_label,
        own_href,
        items,
    } = communities;
    let is_empty = items.is_empty();
    let cards: Vec<AnyView> = items.into_iter().map(community_card).collect();
    vec![
        view! {
            <Text
                content=heading_text
                heading=Some(Heading::H1)
                class="flora-page__title flora-trellis-web-communities-title"
            />
        }
        .into_any(),
        view! {
            <ul
                class="flora-communities__list flora-trellis-web-communities-list"
                aria-label=list_label
            >
                {cards}
            </ul>
        }
        .into_any(),
        // The empty box stays in the grid in both states so the declared
        // rectangle does not jump; the scoped CSS keeps a hidden hint out of
        // sight while its box remains measurable.
        view! {
            <p
                class="flora-page__empty flora-communities__empty flora-trellis-web-communities-empty"
                hidden=!is_empty
            >
                {empty}
            </p>
        }
        .into_any(),
        view! {
            <p class="flora-communities__own flora-trellis-web-communities-own">
                <a class="flora-nav-link" href=own_href>{own_label}</a>
            </p>
        }
        .into_any(),
    ]
}

/// First character of the community name, as the source avatar fallback.
fn community_initial(name: &str) -> Option<String> {
    let first = name.split_whitespace().next()?.chars().next()?;
    Some(first.to_uppercase().collect())
}

fn community_card(card: CommunityCard) -> AnyView {
    let initial = community_initial(&card.name).unwrap_or_default();
    view! {
        <li class="flora-communities__card flora-trellis-web-communities-card">
            <span class="flora-communities__avatar" aria-hidden="true">
                {initial}
            </span>
            <span class="flora-communities__body">
                <span class="flora-communities__name">{card.name}</span>
                <span class="flora-communities__members">{card.members}</span>
            </span>
        </li>
    }
    .into_any()
}

/// `/communities/{slug}` header: the community name, the member counter, the
/// owner-only privacy note and the link back to the list.
///
/// The profile is server-rendered upstream data; the page is SSR-only, so no
/// element carries a hydration node id. The privacy box keeps its declared grid
/// row in both states: the scoped CSS hides it with `visibility` instead of
/// removing the grid item.
fn community_children(community: CommunityContent) -> Vec<AnyView> {
    let CommunityContent {
        heading: heading_text,
        members,
        private_note,
        back_label,
        back_href,
    } = community;
    let privacy_hidden = private_note.is_none();
    vec![
        view! {
            <Text
                content=heading_text
                heading=Some(Heading::H1)
                class="flora-page__title flora-trellis-web-community-title"
            />
        }
        .into_any(),
        view! {
            <p class="flora-community__members flora-trellis-web-community-members">{members}</p>
        }
        .into_any(),
        view! {
            <p
                class="flora-community__privacy flora-trellis-web-community-privacy"
                hidden=privacy_hidden
            >
                {private_note.unwrap_or_default()}
            </p>
        }
        .into_any(),
        view! {
            <p class="flora-profile__back flora-trellis-web-community-back">
                <a class="flora-nav-link" href=back_href>{back_label}</a>
            </p>
        }
        .into_any(),
    ]
}

/// `/communities/{slug}/settings`: the source owner-only settings page as a
/// read-only adaptation. All three sections render at once, so the tab links
/// are in-page anchors and every declared box keeps its row; save, avatar,
/// delete and leave affordances stay with the front-door owner.
///
/// The community is server-rendered upstream data; the page is SSR-only, so no
/// element carries a hydration node id and the toggle and delete button are
/// inert.
#[cfg(feature = "leptos-ssr")]
fn community_settings_children(settings: CommunitySettingsContent) -> Vec<AnyView> {
    let CommunitySettingsContent { community } = settings;
    let CommunitySettingsCard {
        name,
        slug,
        is_private,
    } = community;
    let is_public = !is_private;
    let toggle_state = if is_public {
        "Включено"
    } else {
        "Выключено"
    };
    let address_hint = format!("Адрес сообщества: /communities/{slug}");
    let community_href = format!("/communities/{slug}");
    vec![
        view! {
            <Text
                content="Настройки сообщества"
                heading=Some(Heading::H1)
                class="flora-page__title flora-trellis-web-community_settings-title"
            />
        }
        .into_any(),
        view! {
            <nav
                class="flora-community-settings__tabs flora-trellis-web-community_settings-tabs"
                aria-label="Разделы настроек сообщества"
            >
                <a class="flora-community-settings__tab" href="#general">"Основное"</a>
                <a class="flora-community-settings__tab" href="#privacy">"Приватность"</a>
                <a class="flora-community-settings__tab" href="#danger">"Опасная зона"</a>
            </nav>
        }
        .into_any(),
        view! {
            <h2
                id="general"
                class="flora-community-settings__heading flora-trellis-web-community_settings-general_heading"
            >
                "Основное"
            </h2>
        }
        .into_any(),
        view! {
            <div class="flora-community-settings__fields flora-trellis-web-community_settings-general_fields">
                <p class="flora-community-settings__field">
                    <span class="flora-community-settings__label">"Название"</span>
                    <span class="flora-community-settings__value">{name}</span>
                </p>
                <p class="flora-community-settings__field">
                    <span class="flora-community-settings__label">"Ссылка"</span>
                    <span class="flora-community-settings__value">{slug}</span>
                </p>
                <p class="flora-community-settings__hint">{address_hint}</p>
            </div>
        }
        .into_any(),
        view! {
            <h2
                id="privacy"
                class="flora-community-settings__heading flora-trellis-web-community_settings-privacy_heading"
            >
                "Приватность"
            </h2>
        }
        .into_any(),
        view! {
            <div class="flora-community-settings__card flora-trellis-web-community_settings-privacy_card">
                <div class="flora-community-settings__card-info">
                    <p class="flora-community-settings__card-title">"Публичное сообщество"</p>
                    <p class="flora-community-settings__card-desc">
                        "Если включено — сообщество видно в поиске и рекомендациях, на него можно подписаться. Если выключено — доступ только для участников."
                    </p>
                </div>
                <label class="flora-community-settings__toggle">
                    <input type="checkbox" checked=is_public disabled=true />
                    <span class="flora-community-settings__toggle-state">{toggle_state}</span>
                </label>
            </div>
        }
        .into_any(),
        view! {
            <h2
                id="danger"
                class="flora-community-settings__heading flora-trellis-web-community_settings-danger_heading"
            >
                "Опасная зона"
            </h2>
        }
        .into_any(),
        view! {
            <div class="flora-community-settings__danger-hint flora-trellis-web-community_settings-danger_hint">
                <p class="flora-community-settings__card-title">"Удаление сообщества"</p>
                <p class="flora-community-settings__hint">
                    "Это действие необратимо. Все участники, посты и настройки сообщества будут удалены."
                </p>
            </div>
        }
        .into_any(),
        view! {
            <div class="flora-community-settings__danger-action flora-trellis-web-community_settings-danger_action">
                <button
                    type="button"
                    class="flora-community-settings__danger"
                    disabled=true
                >
                    "Удалить сообщество"
                </button>
            </div>
        }
        .into_any(),
        view! {
            <p class="flora-profile__back flora-trellis-web-community_settings-back">
                <a class="flora-nav-link" href=community_href>"К сообществу"</a>
            </p>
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

/// `/music`: the source hub header (title, search, browse tabs) above the
/// genres carousel; every genre card links to its genre page.
///
/// The catalog is server-rendered upstream data; the page is SSR-only, so no
/// element carries a hydration node id and the tabs stay inert text.
#[cfg(feature = "leptos-ssr")]
fn music_hub_children(hub: MusicHubContent) -> Vec<AnyView> {
    let MusicHubContent {
        heading: heading_text,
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
            view! { <span class=class>{tab.label}</span> }.into_any()
        })
        .collect();
    let genre_views: Vec<AnyView> = genres
        .into_iter()
        .map(|genre| {
            view! {
                <a class="flora-music__genre flora-trellis-web-music-genre" href=genre.href>
                    <span class="flora-music__genre-art" aria-hidden="true"></span>
                    <span class="flora-music__genre-title">{genre.title}</span>
                </a>
            }
            .into_any()
        })
        .collect();
    let placeholder = search_placeholder.clone();
    vec![
        view! {
            <div class="flora-music__heading flora-trellis-web-music-title">
                <h1 class="flora-music__title">{heading_text}</h1>
            </div>
        }
        .into_any(),
        view! {
            <div class="flora-music__search flora-trellis-web-music-search">
                <input
                    class="flora-ui-input flora-music__search-input"
                    type="search"
                    placeholder=placeholder
                    aria-label=search_placeholder
                />
            </div>
        }
        .into_any(),
        view! {
            <div class="flora-music__tabs flora-trellis-web-music-tabs">{tab_views}</div>
        }
        .into_any(),
        view! {
            <h2 class="flora-music__genres-heading flora-trellis-web-music-genres_heading">
                {genres_heading}
            </h2>
        }
        .into_any(),
        view! {
            <div class="flora-music__genres flora-trellis-web-music-genres">{genre_views}</div>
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
        kicker,
        heading: heading_text,
        chips,
        collections,
        empty,
    } = genre;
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
    let mut children = vec![
        view! {
            <div class=title_class>
                <p class="flora-music-genre__kicker">{kicker}</p>
                <h1 class="flora-music-genre__title">{heading_text}</h1>
            </div>
        }
        .into_any(),
        view! {
            <div class=chips_class>
                {chip_views}
            </div>
        }
        .into_any(),
    ];
    for (index, collection) in collections.into_iter().enumerate() {
        let slot = match index {
            0 => "popular",
            1 => "fresh",
            _ => "",
        };
        children.push(music_genre_collection(
            surface, index, slot, collection, &empty,
        ));
    }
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
        view! { <p class="flora-music-genre__empty">{empty.to_string()}</p> }.into_any()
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

/// One inert track card: cover initial, title, artist and duration.
#[cfg(feature = "leptos-ssr")]
fn music_track_card(track: MusicTrackCard) -> AnyView {
    view! {
        <li class="flora-music-genre__track">
            <span class="flora-music-genre__cover" aria-hidden="true">
                {track.initial}
            </span>
            <span class="flora-music-genre__track-body">
                <span class="flora-music-genre__track-title">{track.title}</span>
                <span class="flora-music-genre__track-artist">{track.artist}</span>
            </span>
            <span class="flora-music-genre__track-duration">{track.duration}</span>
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
    let MusicArtistContent { artist, tracks } = page;
    let heading = artist.display_name;
    let count = music_track_count_label(artist.tracks_count);
    let profile = artist.linked_user_uuid.map(|uuid| {
        view! {
            <a class="flora-music-artist__profile" href=format!("/profile/{uuid}")>
                "Профиль"
            </a>
        }
        .into_any()
    });
    let empty = tracks.is_empty();
    let rows: Vec<AnyView> = tracks
        .into_iter()
        .map(|track| {
            view! {
                <li class="flora-music-artist__track flora-trellis-web-music_artist-track">
                    <span class="flora-music-artist__track-body">
                        <span class="flora-music-artist__track-title">{track.title}</span>
                        <span class="flora-music-artist__track-artist">{track.artist}</span>
                    </span>
                    <span class="flora-music-artist__track-duration">
                        {track_duration_label(track.duration_ms)}
                    </span>
                </li>
            }
            .into_any()
        })
        .collect();
    let list = if empty {
        view! { <p class="flora-music-artist__empty">"У этого артиста пока нет треков."</p> }
            .into_any()
    } else {
        view! { <ol class="flora-music-artist__list">{rows}</ol> }.into_any()
    };
    vec![
        view! {
            <p class="flora-music-artist__kicker flora-trellis-web-music_artist-kicker">"Артист"</p>
        }
        .into_any(),
        view! {
            <h1 class="flora-music-artist__title flora-trellis-web-music_artist-title">{heading}</h1>
        }
        .into_any(),
        view! {
            <p class="flora-music-artist__meta flora-trellis-web-music_artist-meta">
                <span class="flora-music-artist__count">{count}</span>
                {profile}
            </p>
        }
        .into_any(),
        view! {
            <div class="flora-music-artist__actions flora-trellis-web-music_artist-actions">
                <button type="button" class="flora-music-artist__listen" disabled=empty>
                    "Слушать"
                </button>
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
    ]
}

/// `/music/playlist/{playlistId}`: the source playlist header (plain cover
/// tile, kicker, title, track counter and the inert listen button) above the
/// divider and the playlist tracks.
///
/// The page is server-rendered upstream data; the page is SSR-only, so no
/// element carries a hydration node id. The track container keeps its declared
/// box in the empty state and shows the source empty sentence inside it.
#[cfg(feature = "leptos-ssr")]
fn music_playlist_children(page: MusicPlaylistContent) -> Vec<AnyView> {
    let MusicPlaylistContent { playlist } = page;
    let heading = playlist.title;
    let count = music_track_count_label(playlist.track_count);
    let empty = playlist.tracks.is_empty();
    let rows: Vec<AnyView> = playlist
        .tracks
        .into_iter()
        .map(|track| {
            view! {
                <li class="flora-music-playlist__track flora-trellis-web-music_playlist-track">
                    <span class="flora-music-playlist__track-body">
                        <span class="flora-music-playlist__track-title">{track.title}</span>
                        <span class="flora-music-playlist__track-artist">{track.artist}</span>
                    </span>
                    <span class="flora-music-playlist__track-duration">
                        {track_duration_label(track.duration_ms)}
                    </span>
                </li>
            }
            .into_any()
        })
        .collect();
    let list = if empty {
        view! {
            <p class="flora-music-playlist__empty">"В этом плейлисте пока нет треков."</p>
        }
        .into_any()
    } else {
        view! { <ol class="flora-music-playlist__list">{rows}</ol> }.into_any()
    };
    vec![
        view! {
            <div
                class="flora-music-playlist__cover flora-trellis-web-music_playlist-cover"
                aria-hidden="true"
            ></div>
        }
        .into_any(),
        view! {
            <p class="flora-music-playlist__kicker flora-trellis-web-music_playlist-kicker">
                "Плейлист"
            </p>
        }
        .into_any(),
        view! {
            <h1 class="flora-music-playlist__title flora-trellis-web-music_playlist-title">{heading}</h1>
        }
        .into_any(),
        view! {
            <p class="flora-music-playlist__meta flora-trellis-web-music_playlist-meta">{count}</p>
        }
        .into_any(),
        view! {
            <div class="flora-music-playlist__actions flora-trellis-web-music_playlist-actions">
                <button type="button" class="flora-music-playlist__listen" disabled=empty>
                    "Слушать"
                </button>
            </div>
        }
        .into_any(),
        view! {
            <hr class="flora-music-playlist__divider flora-trellis-web-music_playlist-divider"/>
        }
        .into_any(),
        view! {
            <div class="flora-music-playlist__tracks flora-trellis-web-music_playlist-tracks">
                {list}
            </div>
        }
        .into_any(),
    ]
}

/// Owned-communities empty surface: the H1 and the source "not found"
/// sentence with its link back to the list. No data is fetched.
fn communities_own_children(own: CommunitiesOwnContent) -> Vec<AnyView> {
    let CommunitiesOwnContent {
        heading: heading_text,
        empty,
        link_label,
        link_href,
    } = own;
    vec![
        view! {
            <Text
                content=heading_text
                heading=Some(Heading::H1)
                class="flora-page__title flora-trellis-web-communities_own-title"
            />
        }
        .into_any(),
        // The trailing space keeps the source sentence and the link in one
        // text run: "Сообщество не найдено. К списку".
        view! {
            <p class="flora-page__empty flora-trellis-web-communities_own-empty">
                {format!("{empty} ")}
                <a class="flora-nav-link" href=link_href>{link_label}</a>
            </p>
        }
        .into_any(),
    ]
}

/// Login page H1: the shared title plus its generated trellis box class.
fn login_heading(content: String) -> AnyView {
    view! {
        <Text
            content=content
            heading=Some(Heading::H1)
            class="flora-page__title flora-trellis-web-login-title"
        />
    }
    .into_any()
}

/// Login page intro: the shared intro plus its generated trellis box class.
fn login_intro(content: String) -> AnyView {
    view! {
        <Text
            content=content
            tone=TextTone::Secondary
            class="flora-page__intro flora-trellis-web-login-intro"
        />
    }
    .into_any()
}

fn login_children(login: LoginContent) -> Vec<AnyView> {
    let LoginContent {
        heading: heading_text,
        form_label,
        intro: intro_text,
        identifier_label,
        identifier_hint,
        password_label,
        two_factor_label,
        two_factor_hint,
        submit_label,
        error,
        action,
        form_id,
        form_token,
        csrf_token,
        two_factor,
    } = login;
    let mut form_children: Vec<AnyView> = vec![
        view! { <HiddenInput name="__flora_form_id" value=form_id/> }.into_any(),
        view! { <HiddenInput name="__flora_form_token" value=form_token/> }.into_any(),
        view! { <HiddenInput name="__flora_csrf" value=csrf_token/> }.into_any(),
        // Must stay empty; the shell rejects a filled honeypot (P0-D11).
        view! { <HiddenInput name="__flora_website" value=""/> }.into_any(),
        view! {
            <Field
                id="login-identifier"
                name="identifier"
                label=identifier_label
                hint=Some(identifier_hint)
                required=true
                autocomplete=Some("username".to_string())
            />
        }
        .into_any(),
        view! {
            <Field
                id="login-password"
                name="password"
                label=password_label
                kind=InputType::Password
                required=true
                autocomplete=Some("current-password".to_string())
            />
        }
        .into_any(),
    ];
    if two_factor {
        form_children.push(
            view! {
                <Field
                    id="login-two-factor"
                    name="two_factor_code"
                    label=two_factor_label
                    hint=Some(two_factor_hint)
                    required=true
                    autocomplete=Some("one-time-code".to_string())
                />
            }
            .into_any(),
        );
    }
    form_children
        .push(view! { <Button label=submit_label button_type=ButtonType::Submit/> }.into_any());
    // The failure message is conditional, so it lives inside the form box above
    // the <Form>: a direct grid child that exists only in the error state would
    // shift the declared form rectangle. The box is sized for the largest state
    // (identifier + password + two-factor + hints + submit + error).
    let mut form_box: Vec<AnyView> = Vec::new();
    if let Some(error) = error {
        form_box.push(view! { <p class="flora-form__error" role="alert">{error}</p> }.into_any());
    }
    form_box.push(
        view! {
            <Form action=action method=FormMethod::Post aria_label=Some(form_label)>
                {form_children}
            </Form>
        }
        .into_any(),
    );
    vec![
        login_heading(heading_text),
        login_intro(intro_text),
        view! { <div class="flora-trellis-web-login-form">{form_box}</div> }.into_any(),
    ]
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
    fn feed_body_carries_the_trellis_web_pilot_classes() {
        let mut data = feed_request(1);
        data.account = Some(AccountRender {
            csrf_token: "csrf-value".to_string(),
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
            "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-people-title",
            "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-people-intro",
            "flora-trellis-web-people-search",
            "flora-trellis-web-people-summary",
            "flora-ui-list flora-people__list flora-trellis-web-people-list",
        ] {
            assert!(html.contains(class), "missing people class {class}");
        }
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
        assert!(html.contains("Found: 3"));
        assert_eq!(
            html.matches("class=\"flora-ui-avatar flora-ui-avatar--small\"")
                .count(),
            3,
            "one compact avatar per pilot profile"
        );
        assert!(html.contains("role=\"img\" aria-label=\"Alice\""));
        assert!(
            html.contains(">A</span>"),
            "Alice falls back to one initial"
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
        assert!(empty_html.contains("Found: 0"));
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
                item.contains(&format!("Open profile of {name}</a>")),
                "{name} keeps the visible profile link label inside the list item"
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
            html.contains(">A</span>"),
            "Alice falls back to one initial"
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
                posts_label: "Posts".to_string(),
                empty: Some("No posts yet".to_string()),
                posts: Vec::new(),
                back_label: "Back to feed".to_string(),
            },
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
                posts_label: "Your posts".to_string(),
                empty: Some("No posts yet".to_string()),
                posts: Vec::new(),
                public_label: "Public profile".to_string(),
                public_href: "/profile/dana".to_string(),
                people_label: "People".to_string(),
                settings_label: "Settings".to_string(),
                back_label: "Back to feed".to_string(),
            },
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
            8,
            "three nav items + five rules"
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
        });
        data.notifications = Some(NotificationsRender {
            items: vec![NotificationRow {
                uuid: "44444444-4444-4444-8444-444444444444".to_string(),
                text: "Alice liked your post".to_string(),
                is_read: false,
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
        assert!(html.contains("form action=\"/logout\""));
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
        });
        data.notifications = Some(NotificationsRender {
            items: vec![
                NotificationRow {
                    uuid: "44444444-4444-4444-8444-444444444444".to_string(),
                    text: "Alice liked your post".to_string(),
                    is_read: false,
                },
                NotificationRow {
                    uuid: "55555555-5555-4555-8555-555555555555".to_string(),
                    text: "Bob started following you".to_string(),
                    is_read: false,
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
            "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-notifications-title",
            "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-notifications-intro",
            "flora-notifications__unread flora-trellis-web-notifications-unread",
            "flora-notifications__list flora-trellis-web-notifications-list",
        ] {
            assert!(html.contains(class), "missing notifications class {class}");
        }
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
        assert_eq!(html.matches("href=\"/profile/alice\"").count(), 1);
        assert!(html.contains("href=\"/profile\""));
        assert!(html.contains("href=\"/settings\""));
        assert!(html.contains("aria-current=\"page\""));
        assert!(html.contains("form action=\"/logout\""));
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
            "flora-profile__links flora-trellis-web-profile-links",
            "flora-profile__back flora-trellis-web-profile-back",
        ] {
            assert!(html.contains(class), "missing own profile class {class}");
        }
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
        });
        let html = body(
            resolve(&data).expect("settings"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert_eq!(
            html.matches("action=\"/settings\"").count(),
            3,
            "setup + enable + disable"
        );
        assert!(html.contains("form action=\"/logout\""));
        assert!(html.contains("action=\"/settings\""));
        assert!(html.contains("settings-2fa-setup-password"));
        assert!(html.contains("settings-2fa-enable-code"));
        assert!(html.contains("settings-2fa-disable-code"));
        assert_eq!(html.matches("type=\"password\"").count(), 2);
        assert!(html.contains("role=\"alert\""));
        assert!(html.contains("JBSWY3DPEHPK3PXP"));
        assert!(html.contains("otpauth://totp/Flora:alice"));
        assert!(html.contains("class=\"flora-page flora-trellis-web-settings\""));
        for class in [
            "flora-page__title flora-trellis-web-settings-title",
            "flora-page__intro flora-trellis-web-settings-intro",
            "class=\"flora-trellis-web-settings-alerts\"",
            "flora-trellis-web-settings-security_heading",
            "flora-page__intro flora-trellis-web-settings-security_intro",
            "flora-settings__section flora-trellis-web-settings-setup",
            "flora-settings__section flora-trellis-web-settings-disable",
            "flora-profile__back flora-trellis-web-settings-back",
        ] {
            assert!(html.contains(class), "missing settings class {class}");
        }
        assert!(
            !html.contains("href=\"otpauth://"),
            "the setup link is rendered as text, not as navigation"
        );
        assert!(
            !html.contains("href=\"/settings\""),
            "settings is not in the primary navigation"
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
        let marker = format!("<{tag} class=\"{class}\"");
        let start = html.find(&marker).expect("element opening tag");
        let open = format!("<{tag}");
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
            "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-login-title",
            "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-login-intro",
            "class=\"flora-trellis-web-login-form\"",
        ] {
            assert!(html.contains(class), "missing login class {class}");
        }
        let main_html = main_body_html(content);
        let form_box = element_slice(&main_html, "div", "flora-trellis-web-login-form");
        let error_at = form_box.find("class=\"flora-form__error\"").expect("error");
        let form_at = form_box.find("<form").expect("credential form");
        assert!(
            error_at < form_at,
            "the failure message sits above the form inside its box"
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
                ["h1", "p", "div"],
                "the login page always has exactly three grid children of main"
            );
        }
        let form_box = element_slice(&challenge, "div", "flora-trellis-web-login-form");
        assert!(
            form_box.contains("id=\"login-two-factor\""),
            "the TOTP field belongs to the same form box as the credentials"
        );
        assert!(
            form_box.contains("role=\"alert\" class=\"flora-form__error\""),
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
            });
            data.compose = Some(crate::content::ComposeRender {
                surface: crate::content::ComposeSurface::FeedCompose,
                action: "/feed/compose".to_string(),
                form_id: "compose".to_string(),
                form_token: "compose.token".to_string(),
                csrf_token: "csrf-value".to_string(),
                error,
                value: value.to_string(),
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
        assert!(error_form.contains("for=\"compose-content\""));
        assert!(error_form.contains("id=\"compose-content\""));
        assert!(error_form.contains("name=\"content\""));
        assert!(error_form.contains("rows=\"8\""));
        assert!(error_form.contains("maxlength=\"5000\""));
        assert!(error_form.contains("required"));
        assert!(
            error_form
                .contains("class=\"flora-ui-input flora-ui-textarea flora-ui-input--invalid\"")
        );
        assert!(error_form.contains("aria-invalid=\"true\""));
        assert!(
            error_form.contains("aria-describedby=\"compose-content-hint compose-content-error\"")
        );
        assert!(error_form.contains("id=\"compose-content-hint\""));
        assert!(error_form.contains("Up to 5000 characters."));
        assert!(error_form.contains("id=\"compose-content-error\""));
        assert!(error_form.contains("role=\"alert\""));
        assert!(error_form.contains("Write something before publishing."));
        assert!(error_form.contains(">Draft text</textarea>"));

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
        assert_eq!(error_form.matches("type=\"submit\"").count(), 1);
        assert!(error_form.contains(">Publish</button>"));
        assert!(error_html.contains("href=\"/feed\""));
        assert!(error_html.contains("Back to feed"));

        let plain_html = compose_html(None, "");
        let plain_form = compose_form(&plain_html);
        assert!(plain_form.contains("class=\"flora-ui-input flora-ui-textarea\""));
        assert!(!plain_form.contains("flora-ui-input--invalid"));
        assert!(!plain_form.contains("aria-invalid"));
        assert!(plain_form.contains("aria-describedby=\"compose-content-hint\""));
        assert!(!plain_form.contains("compose-content-error"));
        assert!(plain_form.contains("Up to 5000 characters."));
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
        });
        data.compose = Some(crate::content::ComposeRender {
            surface: crate::content::ComposeSurface::Compose,
            action: "/feed/compose".to_string(),
            form_id: "feed-compose".to_string(),
            form_token: "compose.token".to_string(),
            csrf_token: "csrf-value".to_string(),
            error: None,
            value: String::new(),
        });
        let html = body(
            resolve(&data).expect("compose alias"),
            HydrationAttributes::ssr_only(),
        )
        .into_view()
        .to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-compose\""));
        for class in [
            "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-compose-title",
            "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-compose-intro",
            "class=\"flora-trellis-web-compose-form\"",
            "flora-profile__links flora-trellis-web-compose-cancel",
        ] {
            assert!(html.contains(class), "missing compose alias class {class}");
        }
        assert!(html.contains("action=\"/feed/compose\""));
        assert!(!html.contains("flora-trellis-web-feed_compose"));
        assert!(!html.contains("data-flora-payload=\""));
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
                    name: "Rustaceans".to_string(),
                    members: "48 участников".to_string(),
                },
                CommunityCard {
                    name: "Quiet Corner".to_string(),
                    members: "0 участников".to_string(),
                },
            ],
        )
        .expect("communities");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("class=\"flora-page flora-trellis-web-communities\""));
        assert!(html.contains("flora-page__title flora-trellis-web-communities-title"));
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
        assert!(html.contains("48 участников"));
        assert!(html.contains("Quiet Corner"));
        assert!(html.contains("0 участников"));
        assert!(
            html.contains("class=\"flora-communities__own flora-trellis-web-communities-own\"")
        );
        assert!(html.contains("href=\"/communities/own\""));
        assert!(html.contains(">Ваши сообщества</a>"));
        assert!(html.contains("flora-trellis-web-communities-empty"));
        assert!(!html.contains("flora-trellis-web-communities_own"));
        assert!(!html.contains("data-flora-payload=\""));
        assert!(!html.contains("data-flora-view=\""));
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
                member_count: 48,
                is_private: true,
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
            "flora-profile__back flora-trellis-web-community-back",
        ] {
            assert!(html.contains(class), "missing community class {class}");
        }
        assert!(html.contains("Rustaceans"));
        assert!(html.contains("48 участников"));
        assert!(html.contains("Приватное сообщество"));
        assert!(html.contains("href=\"/communities\""));
        assert!(html.contains(">К списку</a>"));
        assert!(!html.contains("class=\"flora-page flora-trellis-web-communities\""));
        assert!(!html.contains("class=\"flora-page flora-trellis-web-communities_own\""));
        assert!(!html.contains("data-flora-payload=\""));
        assert!(!html.contains("data-flora-view=\""));
    }

    #[test]
    fn a_public_community_keeps_the_privacy_box_without_its_note() {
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
                member_count: 0,
                is_private: false,
            },
        )
        .expect("community");
        let html = body(content, HydrationAttributes::ssr_only())
            .into_view()
            .to_html();
        assert!(html.contains("flora-community__privacy flora-trellis-web-community-privacy"));
        assert!(!html.contains("Приватное сообщество"));
        assert!(html.contains("0 участников"));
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
            "flora-page__title flora-trellis-web-community_settings-title",
            "flora-community-settings__tabs flora-trellis-web-community_settings-tabs",
            "flora-community-settings__heading flora-trellis-web-community_settings-general_heading",
            "flora-community-settings__fields flora-trellis-web-community_settings-general_fields",
            "flora-community-settings__heading flora-trellis-web-community_settings-privacy_heading",
            "flora-community-settings__card flora-trellis-web-community_settings-privacy_card",
            "flora-community-settings__heading flora-trellis-web-community_settings-danger_heading",
            "flora-community-settings__danger-hint flora-trellis-web-community_settings-danger_hint",
            "flora-community-settings__danger-action flora-trellis-web-community_settings-danger_action",
            "flora-profile__back flora-trellis-web-community_settings-back",
        ] {
            assert!(
                html.contains(class),
                "missing community settings class {class}"
            );
        }
        for text in [
            "Настройки сообщества",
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
        for anchor in ["general", "privacy", "danger"] {
            assert!(html.contains(&format!("id=\"{anchor}\"")));
            assert!(html.contains(&format!("href=\"#{anchor}\"")));
        }
        assert!(html.contains("href=\"/communities/rustaceans\""));
        assert!(html.contains("type=\"checkbox\""));
        assert!(html.contains("disabled"));
        assert!(!html.contains("checked"));
        assert!(!html.contains("<form"));
        assert!(!html.contains("data-flora-payload=\""));
        assert!(!html.contains("data-flora-view=\""));
    }

    #[test]
    fn a_public_community_settings_toggle_is_checked_and_read_only() {
        let html = community_settings_html(false);
        assert!(html.contains("checked"));
        assert!(html.contains("Включено"));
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
            "Музыка",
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
        assert!(html.contains("flora-music__tab--active\">Рекомендации<"));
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
            },
            MusicTrackSourceCard {
                title: "Первый свет".to_string(),
                artist: "Аврора".to_string(),
                duration_ms: 241_000,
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
    fn an_empty_music_artist_renders_the_source_hint_and_disables_listening() {
        let content =
            resolve_music_artist(&music_artist_page(), music_artist_card(true), Vec::new())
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
            }],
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
        assert!(html.contains("flora-page__title flora-trellis-web-communities_own-title"));
        assert!(
            html.contains("class=\"flora-page__empty flora-trellis-web-communities_own-empty\"")
        );
        assert!(html.contains("Ваши сообщества"));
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
