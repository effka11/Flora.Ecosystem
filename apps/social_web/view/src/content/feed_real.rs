//! Real-data `/feed` content resolver (cutover workstream).
//!
//! The shell reads `GET /api/auth/feed` and maps the closed DTO into
//! [`FeedPageSource`]; this module turns that page into the shared
//! [`PageContent`] the SSR renderer and the Leptos view both consume. Titles,
//! canonical/robots and the signed-in composer link keep the vocabulary of
//! [`super::resolve`]'s pilot `/feed` arm; the post cards carry the upstream
//! author, media and engagement fields with Next-parity fallbacks.

use super::{
    Active, Body, COMPOSE_HREF, ContentError, FeedContent, NavLink, PageContent, PageData,
    Pagination, PostCard, PostReposter, PostVideo, PostVideoState, Robots, Route, account_chrome,
    chrome, flora_document_title, t, title_page_name,
};
use crate::i18n::{self, I18nError, Locale};
use crate::pilot;

/// Active feed tab rendered by the shared tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FeedKindSource {
    /// Recommendations tab (default `/feed`).
    #[default]
    Recommendations,
    /// Subscriptions tab (`/feed?kind=subscriptions`).
    Subscriptions,
}

/// One page read from the feed upstream (`FeedPageDto`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedPageSource {
    /// Feed cards in wire display order.
    pub items: Vec<FeedPostSource>,
    /// Whether the upstream reported another page.
    pub has_more: bool,
    /// Opaque cursor of the next page.
    pub next_cursor: Option<String>,
    /// The request carried a cursor, so a back-to-first link is rendered.
    pub has_previous: bool,
    /// Active tab (recommendations or subscriptions).
    pub kind: FeedKindSource,
    /// Search term when the page shows `/api/auth/feed/search` results.
    pub search_query: String,
}

/// One feed card mapped from `FeedPostDto`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedPostSource {
    /// Post uuid.
    pub post_uuid: String,
    /// Stored post body.
    pub content: String,
    /// ISO 8601 UTC creation timestamp.
    pub created_at: String,
    /// Short relative time label formatted by the shell.
    pub time_label: String,
    /// Author username.
    pub author_username: String,
    /// Author user uuid (feed-control mutations).
    pub author_user_uuid: String,
    /// Author display name.
    pub author_display_name: String,
    /// Author avatar uuid.
    pub author_avatar_uuid: Option<String>,
    /// Whether the author account is blocked.
    pub author_account_blocked: bool,
    /// Community name for a community post.
    pub community_name: Option<String>,
    /// Community uuid for a community post (dismiss mutation).
    pub community_id: Option<String>,
    /// Community slug for a community post.
    pub community_slug: Option<String>,
    /// Community avatar uuid.
    pub community_avatar_uuid: Option<String>,
    /// Owned image uuids in display order.
    pub image_uuids: Vec<String>,
    /// Attached video.
    pub video: Option<FeedVideoSource>,
    /// Likes counter.
    pub likes_count: u64,
    /// Comments counter.
    pub comments_count: u64,
    /// Reposts counter.
    pub reposts_count: u64,
    /// Views counter.
    pub views_count: u64,
    /// Viewer liked the post.
    pub liked: bool,
    /// Viewer reposted the post.
    pub reposted: bool,
    /// Viewer commented on the post.
    pub has_commented: bool,
    /// Accounts followed by the viewer that reposted the post.
    pub followed_reposts: Vec<FeedReposterSource>,
}

/// Video attached to a feed card mapped from `PostVideoDto`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedVideoSource {
    /// Video uuid.
    pub video_uuid: String,
    /// Processing state.
    pub state: PostVideoState,
    /// Width in pixels (0 until probed).
    pub width: u64,
    /// Height in pixels (0 until probed).
    pub height: u64,
    /// Duration in milliseconds.
    pub duration_ms: u64,
}

/// Followed reposter mapped from `FollowedReposterDto`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedReposterSource {
    /// Reposter username.
    pub username: String,
    /// Reposter display name.
    pub display_name: String,
    /// Reposter avatar uuid.
    pub avatar_uuid: Option<String>,
    /// Whether the reposter account is blocked.
    pub account_blocked: bool,
}

/// Resolves `/feed` with the upstream page.
pub(super) fn resolve_feed(
    data: &PageData,
    source: FeedPageSource,
) -> Result<PageContent, ContentError> {
    let locale = data.locale;
    let chrome = chrome(locale)?;
    let site_name = chrome.site_name.clone();
    let account = account_chrome(data);
    let page = match &data.route {
        Route::Feed { page } => (*page).max(1),
        _ => 1,
    };
    let heading = t(locale, "feed.title")?;
    let title = flora_document_title(&site_name, &title_page_name(locale, "Главная", "Feed"));
    let description = t(locale, "feed.description")?;
    let base = data.origin.trim_end_matches('/');
    let canonical = if page == 1 {
        format!("{base}/feed")
    } else {
        format!("{base}/feed?page={page}")
    };
    let robots = if page == 1 && source.search_query.trim().is_empty() {
        Robots::IndexFollow
    } else {
        Robots::NoIndexFollow
    };

    let mut posts = Vec::with_capacity(source.items.len());
    for item in source.items {
        posts.push(post_card(item, locale)?);
    }

    let empty = if posts.is_empty() {
        Some(t(locale, "feed.empty")?)
    } else {
        None
    };

    let previous = if source.has_previous {
        Some(NavLink {
            href: feed_href(source.kind, None, None),
            label: t(locale, "feed.previous")?,
        })
    } else {
        None
    };
    let next_cursor = source
        .next_cursor
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let next = if source.has_more {
        match next_cursor {
            Some(cursor) => Some(NavLink {
                href: feed_href(source.kind, Some(cursor), None),
                label: t(locale, "feed.next")?,
            }),
            None => None,
        }
    } else {
        None
    };
    let pagination = if previous.is_none() && next.is_none() {
        None
    } else {
        Some(Pagination {
            aria_label: t(locale, "feed.pagination")?,
            previous,
            next,
            status: String::new(),
        })
    };

    let compose = if account.is_some() {
        Some(NavLink {
            href: COMPOSE_HREF.to_string(),
            label: t(locale, "feed.compose")?,
        })
    } else {
        None
    };
    let search_query = source.search_query.trim().to_string();
    let recommendations_href = feed_href(FeedKindSource::Recommendations, None, None);
    let subscriptions_href = feed_href(FeedKindSource::Subscriptions, None, None);
    let refresh_href = if search_query.is_empty() {
        let base = feed_href(source.kind, None, None);
        format!(
            "{base}{}refresh=1",
            if base.contains('?') { '&' } else { '?' }
        )
    } else {
        feed_href(source.kind, None, Some(&search_query))
    };

    Ok(PageContent {
        route_key: data.route.key(),
        locale,
        dir: locale.dir(),
        active: Active::Feed,
        chrome,
        title,
        description: description.clone(),
        canonical: Some(canonical),
        robots,
        theme: data.theme,
        account,
        body: Body::Feed(FeedContent {
            heading,
            intro: description,
            posts_label: t(locale, "feed.posts")?,
            empty,
            posts,
            pagination,
            compose,
            active_kind: source.kind,
            search_query,
            recommendations_href,
            subscriptions_href,
            refresh_href,
        }),
    })
}

/// `/feed` href with the active tab and optional cursor/search state.
fn feed_href(kind: FeedKindSource, cursor: Option<&str>, query: Option<&str>) -> String {
    let mut href = String::from("/feed");
    let mut separator = '?';
    if kind == FeedKindSource::Subscriptions {
        href.push(separator);
        href.push_str("kind=subscriptions");
        separator = '&';
    }
    if let Some(cursor) = cursor {
        href.push(separator);
        separator = '&';
        href.push_str("cursor=");
        href.push_str(&encode_component(cursor));
    }
    if let Some(query) = query {
        href.push(separator);
        href.push_str("q=");
        href.push_str(&encode_component(query));
    }
    href
}

/// Maps one upstream post into a view card.
fn post_card(source: FeedPostSource, locale: Locale) -> Result<PostCard, I18nError> {
    let community_name = source
        .community_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let (display_name, handle, author_href, avatar_initials, account_blocked) = match community_name
    {
        Some(name) => {
            let href = source
                .community_slug
                .as_deref()
                .map(str::trim)
                .filter(|slug| !slug.is_empty())
                .map(|slug| format!("/communities/{}", encode_component(slug)))
                .unwrap_or_else(|| profile_href(&source.author_username));
            (
                name.to_string(),
                String::new(),
                href,
                community_initials(name),
                false,
            )
        }
        None => (
            profile_display_name(&source.author_display_name, &source.author_username),
            format_at_handle(&source.author_username),
            profile_href(&source.author_username),
            profile_initials(&source.author_display_name, &source.author_username),
            source.author_account_blocked,
        ),
    };
    let avatar_uuid = if community_name.is_some() {
        source.community_avatar_uuid
    } else {
        source.author_avatar_uuid
    };
    let by = i18n::message(locale, "feed.by", &[("name", &display_name)])?;
    let video = source.video.map(|video| PostVideo {
        video_uuid: video.video_uuid,
        state: video.state,
        width: video.width,
        height: video.height,
        duration_ms: video.duration_ms,
    });
    let followed_reposts = source
        .followed_reposts
        .into_iter()
        .map(|reposter| PostReposter {
            username: reposter.username,
            display_name: reposter.display_name,
            avatar_uuid: reposter.avatar_uuid,
            account_blocked: reposter.account_blocked,
        })
        .collect();
    Ok(PostCard {
        post_uuid: source.post_uuid,
        title: String::new(),
        author: source.author_username,
        author_user_uuid: source.author_user_uuid,
        community_id: source.community_id,
        by,
        excerpt: source.content,
        author_href,
        display_name,
        handle,
        avatar_initials,
        avatar_uuid,
        created_at: source.created_at,
        time_label: source.time_label,
        image_uuids: source.image_uuids,
        video,
        likes: source.likes_count,
        comments: source.comments_count,
        reposts: source.reposts_count,
        views: source.views_count,
        liked: source.liked,
        reposted: source.reposted,
        has_commented: source.has_commented,
        account_blocked,
        followed_reposts,
    })
}

/// Maps one deterministic pilot post into the same card shape, so the pilot
/// resolver and the hydrated route keep rendering through one view path.
pub(super) fn pilot_card(post: &pilot::Post, locale: Locale) -> Result<PostCard, I18nError> {
    Ok(PostCard {
        post_uuid: format!("pilot:{}:{}", post.author, post.title),
        title: post.title.to_string(),
        author: post.author.to_string(),
        author_user_uuid: String::new(),
        community_id: None,
        by: i18n::message(locale, "feed.by", &[("name", post.author_name)])?,
        excerpt: post.excerpt.to_string(),
        author_href: format!("/profile/{}", post.author),
        display_name: post.author_name.to_string(),
        handle: format!("@{}", post.author),
        avatar_initials: profile_initials(post.author_name, post.author),
        avatar_uuid: None,
        created_at: String::new(),
        time_label: String::new(),
        image_uuids: Vec::new(),
        video: None,
        likes: 0,
        comments: 0,
        reposts: 0,
        views: 0,
        liked: false,
        reposted: false,
        has_commented: false,
        account_blocked: false,
        followed_reposts: Vec::new(),
    })
}

/// Source-page `profileDisplayName`: trimmed display name, then a renderable
/// username, then the generic profile label.
fn profile_display_name(display_name: &str, username: &str) -> String {
    let display = display_name.trim();
    if !display.is_empty() {
        return display.to_string();
    }
    if is_renderable_username(username) {
        return normalized_handle(username);
    }
    "Профиль".to_string()
}

/// Source-page `formatAtHandle`: `@username`, or `@…` when the wire username is
/// not renderable.
fn format_at_handle(username: &str) -> String {
    if is_renderable_username(username) {
        format!("@{}", normalized_handle(username))
    } else {
        "@…".to_string()
    }
}

fn normalized_handle(username: &str) -> String {
    username.trim().trim_start_matches('@').to_string()
}

fn is_renderable_username(username: &str) -> bool {
    let normalized = normalized_handle(username);
    let length = normalized.chars().count();
    length >= 2 && !normalized.chars().all(|ch| ch == '_')
}

fn profile_initials(display_name: &str, username: &str) -> String {
    let display: Vec<char> = display_name.trim().chars().collect();
    if display.len() >= 2 {
        return uppercase_chars(display.iter().take(2).copied());
    }
    if display.len() == 1 {
        let second = if is_renderable_username(username) {
            normalized_handle(username).chars().next()
        } else {
            None
        };
        return uppercase_chars(std::iter::once(display[0]).chain(second));
    }
    if !is_renderable_username(username) {
        return "?".to_string();
    }
    let normalized: Vec<char> = normalized_handle(username).chars().collect();
    if normalized.len() >= 2 {
        uppercase_chars(normalized.iter().take(2).copied())
    } else if normalized.len() == 1 {
        uppercase_chars(std::iter::once(normalized[0]).chain(std::iter::once('?')))
    } else {
        "?".to_string()
    }
}

fn community_initials(name: &str) -> String {
    let trimmed: Vec<char> = name.trim().chars().collect();
    match trimmed.len() {
        0 => "?".to_string(),
        1 => uppercase_chars(std::iter::once(trimmed[0]).chain(std::iter::once('?'))),
        _ => uppercase_chars(trimmed.iter().take(2).copied()),
    }
}

fn uppercase_chars(chars: impl Iterator<Item = char>) -> String {
    chars.flat_map(char::to_uppercase).collect::<String>()
}

fn profile_href(username: &str) -> String {
    let slug = normalized_handle(username);
    let slug = if slug.is_empty() { "user" } else { &slug };
    format!("/profile/{}", encode_component(slug))
}

/// Percent-encodes one path or query segment (`encodeURIComponent` shape).
fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~');
        if unreserved {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(upper_hex(byte >> 4));
            out.push(upper_hex(byte & 0x0f));
        }
    }
    out
}

const fn upper_hex(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        _ => (b'A' + (nibble - 10)) as char,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{AccountRender, PageData, Route, Theme};

    fn data() -> PageData {
        PageData {
            route: Route::Feed { page: 1 },
            locale: Locale::Ru,
            origin: "https://social.flora-s.net/".to_string(),
            theme: Theme::Dark,
            login: None,
            account: None,
            settings: None,
            compose: None,
            notifications: None,
        }
    }

    fn post(overrides: impl FnOnce(&mut FeedPostSource)) -> FeedPostSource {
        let mut post = FeedPostSource {
            post_uuid: "44444444-4444-4444-8444-444444444444".to_string(),
            content: "Hello feed".to_string(),
            created_at: "2026-11-24T09:00:00Z".to_string(),
            time_label: "2 ч".to_string(),
            author_username: "alice".to_string(),
            author_user_uuid: "22222222-2222-4222-8222-222222222222".to_string(),
            author_display_name: "Alice".to_string(),
            author_avatar_uuid: Some("11111111-1111-4111-8111-111111111111".to_string()),
            author_account_blocked: false,
            community_name: None,
            community_id: None,
            community_slug: None,
            community_avatar_uuid: None,
            image_uuids: vec!["33333333-3333-4333-8333-333333333333".to_string()],
            video: None,
            likes_count: 5,
            comments_count: 2,
            reposts_count: 1,
            views_count: 42,
            liked: true,
            reposted: false,
            has_commented: false,
            followed_reposts: Vec::new(),
        };
        overrides(&mut post);
        post
    }

    #[test]
    fn a_real_page_keeps_titles_canonical_and_cards() {
        let page = resolve_feed(
            &data(),
            FeedPageSource {
                items: vec![post(|_| {})],
                has_more: true,
                next_cursor: Some("cursor-1".to_string()),
                has_previous: false,
                kind: FeedKindSource::Recommendations,
                search_query: String::new(),
            },
        )
        .expect("feed");
        assert_eq!(
            page.title,
            "Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}Главная"
        );
        assert_eq!(
            page.canonical.as_deref(),
            Some("https://social.flora-s.net/feed")
        );
        assert_eq!(page.robots, Robots::IndexFollow);
        assert_eq!(page.route_key, "feed:1");
        let Body::Feed(feed) = &page.body else {
            panic!("feed body");
        };
        assert_eq!(feed.posts.len(), 1);
        let card = &feed.posts[0];
        assert_eq!(card.author, "alice");
        assert_eq!(card.display_name, "Alice");
        assert_eq!(card.handle, "@alice");
        assert_eq!(card.author_href, "/profile/alice");
        assert_eq!(card.avatar_initials, "AL");
        assert_eq!(card.likes, 5);
        assert_eq!(card.comments, 2);
        assert_eq!(card.reposts, 1);
        assert_eq!(card.views, 42);
        assert!(card.liked);
        assert_eq!(card.excerpt, "Hello feed");
        assert_eq!(card.time_label, "2 ч");
        assert_eq!(card.image_uuids.len(), 1);
        assert_eq!(
            feed.pagination
                .as_ref()
                .and_then(|pagination| pagination.next.as_ref())
                .map(|next| next.href.as_str()),
            Some("/feed?cursor=cursor-1")
        );
    }

    #[test]
    fn community_posts_show_the_community_name_and_href() {
        let page = resolve_feed(
            &data(),
            FeedPageSource {
                items: vec![post(|post| {
                    post.community_name = Some("Quiet Corner".to_string());
                    post.community_slug = Some("quiet-corner".to_string());
                })],
                has_more: false,
                next_cursor: None,
                has_previous: false,
                kind: FeedKindSource::Recommendations,
                search_query: String::new(),
            },
        )
        .expect("feed");
        let Body::Feed(feed) = &page.body else {
            panic!("feed body");
        };
        let card = &feed.posts[0];
        assert_eq!(card.display_name, "Quiet Corner");
        assert_eq!(card.handle, "");
        assert_eq!(card.author_href, "/communities/quiet-corner");
        assert_eq!(card.avatar_initials, "QU");
        assert!(feed.pagination.is_none());
    }

    #[test]
    fn an_empty_page_has_the_empty_state_and_compose_only_when_signed_in() {
        let mut signed_in = data();
        signed_in.account = Some(AccountRender {
            csrf_token: "csrf".to_string(),
            ..AccountRender::default()
        });
        let page = resolve_feed(
            &signed_in,
            FeedPageSource {
                items: Vec::new(),
                has_more: false,
                next_cursor: None,
                has_previous: false,
                kind: FeedKindSource::Recommendations,
                search_query: String::new(),
            },
        )
        .expect("feed");
        let Body::Feed(feed) = &page.body else {
            panic!("feed body");
        };
        assert!(feed.posts.is_empty());
        assert_eq!(feed.empty.as_deref(), Some("Постов пока нет"));
        assert_eq!(
            feed.compose.as_ref().map(|link| link.href.as_str()),
            Some("/feed/compose")
        );
    }

    #[test]
    fn cursor_pages_render_a_back_link_and_encode_the_cursor() {
        let page = resolve_feed(
            &data(),
            FeedPageSource {
                items: vec![post(|_| {})],
                has_more: true,
                next_cursor: Some("a/b+c".to_string()),
                has_previous: true,
                kind: FeedKindSource::Recommendations,
                search_query: String::new(),
            },
        )
        .expect("feed");
        let Body::Feed(feed) = &page.body else {
            panic!("feed body");
        };
        let pagination = feed.pagination.as_ref().expect("pagination");
        assert_eq!(
            pagination.previous.as_ref().map(|link| link.href.as_str()),
            Some("/feed")
        );
        assert_eq!(
            pagination.next.as_ref().map(|link| link.href.as_str()),
            Some("/feed?cursor=a%2Fb%2Bc")
        );
    }

    #[test]
    fn initials_match_the_source_helpers() {
        assert_eq!(profile_initials("Anna Moroz", "anna_m"), "AN");
        assert_eq!(profile_initials("", "boris_krav"), "BO");
        assert_eq!(profile_initials("", "x"), "?");
        assert_eq!(community_initials("Quiet Corner"), "QU");
        assert_eq!(community_initials("X"), "X?");
        assert_eq!(format_at_handle("alice"), "@alice");
        assert_eq!(format_at_handle("_"), "@…");
        assert_eq!(profile_display_name("  ", "alice"), "alice");
        assert_eq!(profile_display_name("", "a"), "Профиль");
    }

    #[test]
    fn subscriptions_tab_keeps_kind_in_links_and_refresh_href() {
        let page = resolve_feed(
            &data(),
            FeedPageSource {
                items: vec![post(|_| {})],
                has_more: false,
                next_cursor: None,
                has_previous: false,
                kind: FeedKindSource::Subscriptions,
                search_query: String::new(),
            },
        )
        .expect("feed");
        let Body::Feed(feed) = &page.body else {
            panic!("feed body");
        };
        assert_eq!(feed.active_kind, FeedKindSource::Subscriptions);
        assert_eq!(feed.recommendations_href, "/feed");
        assert_eq!(feed.subscriptions_href, "/feed?kind=subscriptions");
        assert_eq!(feed.refresh_href, "/feed?kind=subscriptions&refresh=1");
        assert_eq!(page.robots, Robots::IndexFollow);
    }

    #[test]
    fn search_query_marks_the_page_noindex_and_encodes_refresh_href() {
        let page = resolve_feed(
            &data(),
            FeedPageSource {
                items: vec![post(|_| {})],
                has_more: false,
                next_cursor: None,
                has_previous: false,
                kind: FeedKindSource::Recommendations,
                search_query: "a b".to_string(),
            },
        )
        .expect("feed");
        let Body::Feed(feed) = &page.body else {
            panic!("feed body");
        };
        assert_eq!(feed.search_query, "a b");
        assert_eq!(feed.refresh_href, "/feed?q=a%20b");
        assert_eq!(page.robots, Robots::NoIndexFollow);
    }
}
