#![forbid(unsafe_code)]
//! Shared route vocabulary and localized content model.
//!
//! `resolve` is the only place that turns a [`PageData`] request into titles,
//! navigation labels and view bodies. The `render-contracts` SSR renderer and
//! the Leptos hydration body both map the same [`PageContent`]; neither
//! re-localizes or re-resolves the pilot data. That is what keeps the hydrated
//! DOM structurally identical to the server-rendered one.

use render_contracts::Direction;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::i18n::{self, I18nError, Locale};
use crate::pilot;

/// Error page kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// Unknown route or missing resource.
    NotFound,
    /// Unknown profile username.
    ProfileNotFound,
    /// `?page=` is not a positive integer.
    InvalidPage,
}

/// Requested route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Route {
    /// `/feed` or `/feed?page=N`.
    Feed {
        /// One-based page number.
        page: usize,
    },
    /// `/profile/{username}`.
    Profile {
        /// URL username.
        username: String,
    },
    /// `/rules`.
    Rules,
    /// Localized error page.
    Error {
        /// Error kind.
        kind: ErrorKind,
    },
}

impl Route {
    /// Stable route key used for hydration ids and snapshot scoping.
    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::Feed { page } => format!("feed:{page}"),
            Self::Profile { username } => format!("profile:{username}"),
            Self::Rules => "rules".to_string(),
            Self::Error { kind } => format!("error:{}", error_key(*kind)),
        }
    }
}

const fn error_key(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::NotFound => "not-found",
        ErrorKind::ProfileNotFound => "profile-not-found",
        ErrorKind::InvalidPage => "invalid-page",
    }
}

/// Token theme. Only the committed dark token set exists; the attribute is
/// carried through hydration so a future light set does not change the view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Neutral Black backgrounds and Cold Silver content.
    #[default]
    Dark,
}

impl Theme {
    /// `data-flora-theme` value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
        }
    }
}

/// One render request: route plus locale/origin/theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageData {
    /// Requested route.
    pub route: Route,
    /// Negotiated locale.
    pub locale: Locale,
    /// Browser-facing origin, without a trailing slash requirement.
    pub origin: String,
    /// Token theme.
    pub theme: Theme,
}

/// Primary navigation href for `/feed`.
pub const FEED_HREF: &str = "/feed";

/// Primary navigation href for `/rules`.
pub const RULES_HREF: &str = "/rules";

/// Active primary navigation entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Active {
    /// `/feed`
    Feed,
    /// `/profile/{username}`
    Profile,
    /// `/rules`
    Rules,
}

impl Active {
    /// Href of the primary-navigation link this entry marks with `aria-current`.
    ///
    /// `Profile` is not in the primary navigation, so it marks no link. The
    /// client router uses the same mapping when it patches the non-hydrated
    /// header after a `<main>` swap.
    #[must_use]
    pub const fn nav_href(self) -> Option<&'static str> {
        match self {
            Self::Feed => Some(FEED_HREF),
            Self::Profile => None,
            Self::Rules => Some(RULES_HREF),
        }
    }
}

/// Localized chrome labels shared by every page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chrome {
    /// Site name.
    pub site_name: String,
    /// Skip-link label.
    pub skip_label: String,
    /// Primary navigation accessible name.
    pub nav_aria: String,
    /// Feed navigation label.
    pub feed_label: String,
    /// Rules navigation label.
    pub rules_label: String,
}

/// Robots directive for the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Robots {
    /// Indexable first page.
    IndexFollow,
    /// Crawlable but not indexed (pagination).
    NoIndexFollow,
    /// Error pages.
    NoIndexNoFollow,
}

impl Robots {
    /// `meta robots` value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IndexFollow => "index,follow",
            Self::NoIndexFollow => "noindex,follow",
            Self::NoIndexNoFollow => "noindex,nofollow",
        }
    }
}

/// One feed card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostCard {
    /// Post title.
    pub title: String,
    /// Author username (URL segment).
    pub author: String,
    /// Localized "by {name}" line.
    pub by: String,
    /// Short excerpt.
    pub excerpt: String,
}

/// One profile post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfilePost {
    /// Post title.
    pub title: String,
    /// Short excerpt.
    pub excerpt: String,
}

/// Pagination links for the feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pagination {
    /// Accessible name.
    pub aria_label: String,
    /// Previous-page link, if any.
    pub previous: Option<NavLink>,
    /// Next-page link, if any.
    pub next: Option<NavLink>,
    /// "Page N of M" status text.
    pub status: String,
}

/// One pagination link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavLink {
    /// Target href.
    pub href: String,
    /// Visible label.
    pub label: String,
}

/// Feed page body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedContent {
    /// H1.
    pub heading: String,
    /// Intro paragraph.
    pub intro: String,
    /// Accessible name of the posts list.
    pub posts_label: String,
    /// Empty-state text when the page has no posts.
    pub empty: Option<String>,
    /// Page posts.
    pub posts: Vec<PostCard>,
    /// Pagination, omitted for a single page.
    pub pagination: Option<Pagination>,
}

/// Profile page body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileContent {
    /// Display name (H1).
    pub name: String,
    /// `@username` line.
    pub handle: String,
    /// Bio paragraph.
    pub bio: String,
    /// Posts section heading.
    pub posts_label: String,
    /// Empty-state text.
    pub empty: Option<String>,
    /// Profile posts.
    pub posts: Vec<ProfilePost>,
    /// Back-to-feed label.
    pub back_label: String,
}

/// Rules page body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesContent {
    /// H1.
    pub heading: String,
    /// Intro paragraph.
    pub intro: String,
    /// Ordered rule texts.
    pub rules: Vec<String>,
}

/// Error page body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorContent {
    /// H1.
    pub heading: String,
    /// Optional explanation (invalid page).
    pub body: Option<String>,
    /// Back-to-feed label.
    pub back_label: String,
}

/// Route body variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    /// `/feed`
    Feed(FeedContent),
    /// `/profile/{username}`
    Profile(ProfileContent),
    /// `/rules`
    Rules(RulesContent),
    /// Localized error page.
    Error(ErrorContent),
}

/// Fully localized page ready for a renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageContent {
    /// Stable route key (`feed:1`, `profile:alice`, `rules`, ...).
    pub route_key: String,
    /// Locale used for `lang`/`Content-Language`.
    pub locale: Locale,
    /// Document direction.
    pub dir: Direction,
    /// Active navigation entry.
    pub active: Active,
    /// Shared chrome labels.
    pub chrome: Chrome,
    /// Document title.
    pub title: String,
    /// Meta description.
    pub description: String,
    /// Canonical URL; absent on error pages.
    pub canonical: Option<String>,
    /// Robots directive.
    pub robots: Robots,
    /// Token theme carried through hydration.
    pub theme: Theme,
    /// Page body.
    pub body: Body,
}

/// Content resolution failure.
#[derive(Debug, Error)]
pub enum ContentError {
    /// Catalog lookup/rendering failed.
    #[error(transparent)]
    I18n(#[from] I18nError),
    /// A profile route names a username outside the pilot fixture.
    #[error("unknown profile {0:?}")]
    UnknownProfile(String),
}

/// Resolves a request into localized content.
///
/// # Errors
///
/// Returns [`ContentError`] when a catalog key is missing or a profile route
/// names an unknown username.
pub fn resolve(data: &PageData) -> Result<PageContent, ContentError> {
    let locale = data.locale;
    let site_name = t(locale, "site.name")?;
    let chrome = Chrome {
        site_name: site_name.clone(),
        skip_label: t(locale, "a11y.skip")?,
        nav_aria: t(locale, "nav.primary")?,
        feed_label: t(locale, "nav.feed")?,
        rules_label: t(locale, "nav.rules")?,
    };

    match &data.route {
        Route::Feed { page } => {
            let page = (*page).max(1);
            let total = pilot::total_pages();
            let heading = t(locale, "feed.title")?;
            let title = if page == 1 {
                format!("{heading} – {site_name}")
            } else {
                format!(
                    "{} – {site_name}",
                    i18n::message(locale, "feed.page_title", &[("page", &page.to_string())])?
                )
            };
            let description = t(locale, "feed.description")?;
            let base = data.origin.trim_end_matches('/');
            let canonical = if page == 1 {
                format!("{base}/feed")
            } else {
                format!("{base}/feed?page={page}")
            };
            let robots = if page == 1 {
                Robots::IndexFollow
            } else {
                Robots::NoIndexFollow
            };
            let posts: Vec<PostCard> = pilot::page(page)
                .iter()
                .map(|post| {
                    Ok(PostCard {
                        title: post.title.to_string(),
                        author: post.author.to_string(),
                        by: i18n::message(locale, "feed.by", &[("name", post.author_name)])?,
                        excerpt: post.excerpt.to_string(),
                    })
                })
                .collect::<Result<_, I18nError>>()?;
            let empty = if posts.is_empty() {
                Some(t(locale, "feed.empty")?)
            } else {
                None
            };
            let pagination = if total <= 1 {
                None
            } else {
                let previous = if page > 1 {
                    Some(NavLink {
                        href: format!("/feed?page={}", page - 1),
                        label: t(locale, "feed.previous")?,
                    })
                } else {
                    None
                };
                let next = if page < total {
                    Some(NavLink {
                        href: format!("/feed?page={}", page + 1),
                        label: t(locale, "feed.next")?,
                    })
                } else {
                    None
                };
                Some(Pagination {
                    aria_label: t(locale, "feed.pagination")?,
                    previous,
                    next,
                    status: i18n::message(
                        locale,
                        "feed.page",
                        &[("page", &page.to_string()), ("total", &total.to_string())],
                    )?,
                })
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
                body: Body::Feed(FeedContent {
                    heading,
                    intro: description,
                    posts_label: t(locale, "feed.posts")?,
                    empty,
                    posts,
                    pagination,
                }),
            })
        }
        Route::Profile { username } => {
            let profile = pilot::profile(username)
                .ok_or_else(|| ContentError::UnknownProfile(username.clone()))?;
            let posts: Vec<ProfilePost> = pilot::posts_by(username)
                .iter()
                .map(|post| ProfilePost {
                    title: post.title.to_string(),
                    excerpt: post.excerpt.to_string(),
                })
                .collect();
            let empty = if posts.is_empty() {
                Some(t(locale, "profile.empty")?)
            } else {
                None
            };
            Ok(PageContent {
                route_key: data.route.key(),
                locale,
                dir: locale.dir(),
                active: Active::Profile,
                chrome,
                title: i18n::message(locale, "profile.title", &[("name", profile.name)])?,
                description: i18n::message(
                    locale,
                    "profile.description",
                    &[("name", profile.name)],
                )?,
                canonical: Some(format!(
                    "{}/profile/{}",
                    data.origin.trim_end_matches('/'),
                    profile.username
                )),
                robots: Robots::IndexFollow,
                theme: data.theme,
                body: Body::Profile(ProfileContent {
                    name: profile.name.to_string(),
                    handle: format!("@{}", profile.username),
                    bio: profile.bio.to_string(),
                    posts_label: t(locale, "profile.posts")?,
                    empty,
                    posts,
                    back_label: t(locale, "profile.back")?,
                }),
            })
        }
        Route::Rules => {
            let rules = (1..=5)
                .map(|index| t(locale, &format!("rules.rule.{index}")))
                .collect::<Result<Vec<_>, I18nError>>()?;
            Ok(PageContent {
                route_key: data.route.key(),
                locale,
                dir: locale.dir(),
                active: Active::Rules,
                chrome,
                title: format!("{} – {site_name}", t(locale, "rules.title")?),
                description: t(locale, "rules.description")?,
                canonical: Some(format!("{}/rules", data.origin.trim_end_matches('/'))),
                robots: Robots::IndexFollow,
                theme: data.theme,
                body: Body::Rules(RulesContent {
                    heading: t(locale, "rules.heading")?,
                    intro: t(locale, "rules.intro")?,
                    rules,
                }),
            })
        }
        Route::Error { kind } => {
            let heading = t(locale, error_heading(*kind))?;
            let body = if *kind == ErrorKind::InvalidPage {
                Some(t(locale, "error.invalid_page_text")?)
            } else {
                None
            };
            Ok(PageContent {
                route_key: data.route.key(),
                locale,
                dir: locale.dir(),
                active: Active::Feed,
                chrome,
                title: format!("{heading} – {site_name}"),
                description: heading.clone(),
                canonical: None,
                robots: Robots::NoIndexNoFollow,
                theme: data.theme,
                body: Body::Error(ErrorContent {
                    heading,
                    body,
                    back_label: t(locale, "error.back")?,
                }),
            })
        }
    }
}

fn error_heading(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::NotFound => "error.heading",
        ErrorKind::ProfileNotFound => "profile.not_found",
        ErrorKind::InvalidPage => "error.invalid_page",
    }
}

fn t(locale: Locale, key: &str) -> Result<String, I18nError> {
    i18n::message(locale, key, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(route: Route) -> PageData {
        PageData {
            route,
            locale: Locale::En,
            origin: "https://social.flora-s.net/".to_string(),
            theme: Theme::Dark,
        }
    }

    #[test]
    fn feed_resolves_titles_canonical_and_pagination() {
        let first = resolve(&data(Route::Feed { page: 1 })).expect("feed 1");
        assert_eq!(first.title, "Feed – Flora");
        assert_eq!(
            first.canonical.as_deref(),
            Some("https://social.flora-s.net/feed")
        );
        assert_eq!(first.route_key, "feed:1");
        let Body::Feed(feed) = &first.body else {
            panic!("feed body");
        };
        assert_eq!(feed.posts.len(), pilot::PAGE_SIZE);
        assert_eq!(
            feed.pagination
                .as_ref()
                .and_then(|p| p.next.as_ref())
                .map(|n| n.href.as_str()),
            Some("/feed?page=2")
        );

        let second = resolve(&data(Route::Feed { page: 2 })).expect("feed 2");
        assert_eq!(second.title, "Feed – page 2 – Flora");
        assert_eq!(second.robots, Robots::NoIndexFollow);
        assert_eq!(
            second.canonical.as_deref(),
            Some("https://social.flora-s.net/feed?page=2")
        );
        assert_eq!(second.route_key, "feed:2");
    }

    #[test]
    fn profile_and_rules_localize_into_rtl() {
        let mut request = data(Route::Profile {
            username: "alice".to_string(),
        });
        request.locale = Locale::Ar;
        let profile = resolve(&request).expect("profile");
        assert_eq!(profile.dir, Direction::Rtl);
        assert_eq!(profile.locale, Locale::Ar);
        assert!(profile.title.contains("Alice"));
        let Body::Profile(body) = &profile.body else {
            panic!("profile body");
        };
        assert_eq!(body.handle, "@alice");
        assert_eq!(body.posts.len(), 3);

        let rules = resolve(&PageData {
            route: Route::Rules,
            locale: Locale::Ru,
            origin: "https://social.flora-s.net".to_string(),
            theme: Theme::Dark,
        })
        .expect("rules");
        let Body::Rules(body) = &rules.body else {
            panic!("rules body");
        };
        assert_eq!(body.rules.len(), 5);
        assert_eq!(rules.dir, Direction::Ltr);
    }

    #[test]
    fn active_nav_href_marks_only_primary_entries() {
        assert_eq!(Active::Feed.nav_href(), Some(FEED_HREF));
        assert_eq!(Active::Rules.nav_href(), Some(RULES_HREF));
        assert_eq!(Active::Profile.nav_href(), None);
        assert_eq!(
            resolve(&data(Route::Feed { page: 2 }))
                .expect("feed")
                .active
                .nav_href(),
            Some("/feed")
        );
        assert_eq!(
            resolve(&data(Route::Profile {
                username: "alice".to_string()
            }))
            .expect("profile")
            .active
            .nav_href(),
            None
        );
    }

    #[test]
    fn unknown_profile_and_error_pages_are_distinct() {
        assert!(matches!(
            resolve(&data(Route::Profile {
                username: "nobody".to_string()
            })),
            Err(ContentError::UnknownProfile(_))
        ));

        let error = resolve(&data(Route::Error {
            kind: ErrorKind::InvalidPage,
        }))
        .expect("error");
        assert_eq!(error.robots, Robots::NoIndexNoFollow);
        assert!(error.canonical.is_none());
        let Body::Error(body) = &error.body else {
            panic!("error body");
        };
        assert!(body.body.is_some());
    }
}
