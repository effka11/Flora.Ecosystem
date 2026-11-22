#![forbid(unsafe_code)]
//! View layer for the P5-1 read-only routes.
//!
//! Views only build `render-contracts` trees: no HTTP, no direct HTML, no user
//! content in attributes. The shell renderer escapes every text/attribute value
//! and owns the document skeleton.

use flora_ui::{
    CardProps, Heading, StackDirection, StackGap, StackProps, TextProps, TextTone, card, stack,
    text,
};
use render_contracts::{Element, HeadTag, Page, RenderError, Tag};
use thiserror::Error;

use crate::i18n::{self, I18nError, Locale};
use crate::pilot::{Post, Profile};

/// View construction failure.
#[derive(Debug, Error)]
pub enum ViewError {
    /// Catalog lookup/rendering failed.
    #[error(transparent)]
    I18n(#[from] I18nError),
    /// The render contract rejected an element.
    #[error(transparent)]
    Render(#[from] RenderError),
    /// A design-system component rejected its props.
    #[error(transparent)]
    Component(#[from] flora_ui::ComponentError),
}

/// Active navigation entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Active {
    /// `/feed`
    Feed,
    /// `/profile/{username}`
    Profile,
    /// `/rules`
    Rules,
}

/// One feed item passed to the feed view.
#[derive(Debug, Clone, Copy)]
pub struct FeedItem<'a> {
    /// Post title.
    pub title: &'a str,
    /// Author username (URL segment).
    pub author: &'a str,
    /// Author display name.
    pub author_name: &'a str,
    /// Short excerpt.
    pub excerpt: &'a str,
}

/// Error page kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Unknown resource.
    NotFound,
    /// Unknown profile username.
    ProfileNotFound,
    /// `?page=` is not a positive integer.
    InvalidPage,
}

impl ErrorKind {
    const fn heading_key(self) -> &'static str {
        match self {
            Self::NotFound => "error.heading",
            Self::ProfileNotFound => "profile.not_found",
            Self::InvalidPage => "error.invalid_page",
        }
    }
}

/// Builds the `/feed` page.
///
/// # Errors
///
/// Returns [`ViewError`] when a catalog key is missing or an element is invalid.
pub fn feed(
    locale: Locale,
    origin: &str,
    page_number: usize,
    total_pages: usize,
    items: &[FeedItem<'_>],
) -> Result<Page, ViewError> {
    let heading = t(locale, "feed.title")?;
    let site = t(locale, "site.name")?;
    let title = if page_number == 1 {
        format!("{heading} – {site}")
    } else {
        format!(
            "{} – {site}",
            i18n::message(
                locale,
                "feed.page_title",
                &[("page", &page_number.to_string())]
            )?
        )
    };
    let description = t(locale, "feed.description")?;
    let canonical = if page_number == 1 {
        format!("{}/feed", origin.trim_end_matches('/'))
    } else {
        format!("{}/feed?page={page_number}", origin.trim_end_matches('/'))
    };
    let robots = if page_number == 1 {
        "index,follow"
    } else {
        "noindex,follow"
    };

    let mut main = main_element()?;
    main = main.child(
        text(&TextProps {
            content: heading.clone(),
            tone: TextTone::Primary,
            heading: Some(Heading::H1),
        })?
        .class("flora-page__title")?,
    );
    main = main.child(
        text(&TextProps {
            content: description.clone(),
            tone: TextTone::Secondary,
            heading: None,
        })?
        .class("flora-page__intro")?,
    );

    if items.is_empty() {
        main = main.child(
            Element::new(Tag::Paragraph)
                .class("flora-page__intro")?
                .text(t(locale, "feed.empty")?),
        );
    } else {
        let mut list = Element::new(Tag::List)
            .class("flora-feed__list")?
            .attr("aria-label", t(locale, "feed.posts")?.as_str())?;
        for item in items {
            list = list.child(feed_card(locale, item)?);
        }
        main = main.child(list);
    }
    if let Some(pagination) = pagination(locale, page_number, total_pages)? {
        main = main.child(pagination);
    }

    layout(
        locale,
        Active::Feed,
        &title,
        &description,
        Some(&canonical),
        robots,
        main,
    )
}

/// Builds one `/profile/{username}` page.
///
/// # Errors
///
/// Returns [`ViewError`] when a catalog key is missing or an element is invalid.
pub fn profile(
    locale: Locale,
    origin: &str,
    profile: &Profile,
    posts: &[&Post],
) -> Result<Page, ViewError> {
    let title = i18n::message(locale, "profile.title", &[("name", profile.name)])?;
    let description = i18n::message(locale, "profile.description", &[("name", profile.name)])?;
    let canonical = format!(
        "{}/profile/{}",
        origin.trim_end_matches('/'),
        profile.username
    );

    let mut main = main_element()?;
    main = main.child(
        text(&TextProps {
            content: profile.name.to_string(),
            tone: TextTone::Primary,
            heading: Some(Heading::H1),
        })?
        .class("flora-page__title")?,
    );
    main = main.child(
        Element::new(Tag::Paragraph)
            .class("flora-page__intro")?
            .text(format!("@{}", profile.username)),
    );
    main = main.child(
        Element::new(Tag::Paragraph)
            .class("flora-profile__bio")?
            .text(profile.bio),
    );
    main = main.child(text(&TextProps {
        content: t(locale, "profile.posts")?,
        tone: TextTone::Primary,
        heading: Some(Heading::H2),
    })?);
    if posts.is_empty() {
        main = main.child(
            Element::new(Tag::Paragraph)
                .class("flora-page__intro")?
                .text(t(locale, "profile.empty")?),
        );
    } else {
        let mut list = Element::new(Tag::List)
            .class("flora-profile__posts")?
            .attr("aria-label", t(locale, "profile.posts")?.as_str())?;
        for post in posts {
            list = list.child(post_item(post)?);
        }
        main = main.child(list);
    }
    main = main.child(
        Element::new(Tag::Paragraph)
            .class("flora-profile__back")?
            .child(link("/feed", t(locale, "profile.back")?, "flora-nav-link")?),
    );

    layout(
        locale,
        Active::Profile,
        &title,
        &description,
        Some(&canonical),
        "index,follow",
        main,
    )
}

/// Builds the static `/rules` page.
///
/// # Errors
///
/// Returns [`ViewError`] when a catalog key is missing or an element is invalid.
pub fn rules(locale: Locale, origin: &str) -> Result<Page, ViewError> {
    let heading = t(locale, "rules.heading")?;
    let description = t(locale, "rules.description")?;
    let title = format!(
        "{} – {}",
        t(locale, "rules.title")?,
        t(locale, "site.name")?
    );
    let canonical = format!("{}/rules", origin.trim_end_matches('/'));

    let mut main = main_element()?;
    main = main.child(
        text(&TextProps {
            content: heading.clone(),
            tone: TextTone::Primary,
            heading: Some(Heading::H1),
        })?
        .class("flora-page__title")?,
    );
    main = main.child(
        text(&TextProps {
            content: t(locale, "rules.intro")?,
            tone: TextTone::Secondary,
            heading: None,
        })?
        .class("flora-page__intro")?,
    );
    let mut list = Element::new(Tag::OrderedList).class("flora-rules__list")?;
    for index in 1..=5 {
        let key = format!("rules.rule.{index}");
        list = list.child(Element::new(Tag::ListItem).text(t(locale, &key)?));
    }
    main = main.child(list);

    layout(
        locale,
        Active::Rules,
        &title,
        &description,
        Some(&canonical),
        "index,follow",
        main,
    )
}

/// Builds a localized error page.
///
/// # Errors
///
/// Returns [`ViewError`] when a catalog key is missing or an element is invalid.
pub fn error_page(locale: Locale, kind: ErrorKind) -> Result<Page, ViewError> {
    let heading = t(locale, kind.heading_key())?;
    let title = format!("{heading} – {}", t(locale, "site.name")?);
    let mut main = main_element()?;
    main = main.child(
        text(&TextProps {
            content: heading.clone(),
            tone: TextTone::Primary,
            heading: Some(Heading::H1),
        })?
        .class("flora-page__title")?,
    );
    if kind == ErrorKind::InvalidPage {
        main = main.child(
            Element::new(Tag::Paragraph)
                .class("flora-page__intro")?
                .text(t(locale, "error.invalid_page_text")?),
        );
    }
    main = main.child(
        Element::new(Tag::Paragraph)
            .class("flora-profile__back")?
            .child(link("/feed", t(locale, "error.back")?, "flora-nav-link")?),
    );

    layout(
        locale,
        Active::Feed,
        &title,
        &heading,
        None,
        "noindex,nofollow",
        main,
    )
}

fn t(locale: Locale, key: &str) -> Result<String, I18nError> {
    i18n::message(locale, key, &[])
}

fn layout(
    locale: Locale,
    active: Active,
    title: &str,
    description: &str,
    canonical: Option<&str>,
    robots: &str,
    main: Element,
) -> Result<Page, ViewError> {
    let mut page = Page::new(title, locale.lang(), locale.dir())?;
    page.push_head(HeadTag::meta_name("description", description)?);
    page.push_head(HeadTag::meta_name("robots", robots)?);
    if let Some(canonical) = canonical {
        page.push_head(HeadTag::link("canonical", canonical)?);
        page.push_head(HeadTag::meta_property("og:url", canonical)?);
    }
    page.push_head(HeadTag::meta_property("og:title", title)?);
    page.push_head(HeadTag::meta_property("og:type", "website")?);
    page.push_head(HeadTag::meta_property("og:description", description)?);
    page.push_head(HeadTag::meta_property("og:locale", locale.og_locale())?);

    page.push(skip_link(locale)?);
    page.push(site_header(locale, active)?);
    page.push(main);
    page.push(site_footer(locale)?);
    Ok(page)
}

fn main_element() -> Result<Element, RenderError> {
    Element::new(Tag::Main)
        .class("flora-page")?
        .attr("id", "flora-main")?
        .attr("tabindex", "-1")
}

fn skip_link(locale: Locale) -> Result<Element, ViewError> {
    Ok(link(
        "#flora-main",
        t(locale, "a11y.skip")?,
        "flora-skip-link",
    )?)
}

fn site_header(locale: Locale, active: Active) -> Result<Element, ViewError> {
    let nav = Element::new(Tag::Nav)
        .attr("aria-label", t(locale, "nav.primary")?.as_str())?
        .child(
            Element::new(Tag::List)
                .class("flora-nav-list")?
                .child(nav_item(
                    locale,
                    "/feed",
                    "nav.feed",
                    active == Active::Feed,
                )?)
                .child(nav_item(
                    locale,
                    "/rules",
                    "nav.rules",
                    active == Active::Rules,
                )?),
        );
    Ok(Element::new(Tag::Header)
        .class("flora-site-header")?
        .child(link("/feed", t(locale, "site.name")?, "flora-brand")?)
        .child(nav))
}

fn nav_item(locale: Locale, href: &str, key: &str, current: bool) -> Result<Element, ViewError> {
    let mut anchor = Element::new(Tag::Anchor)
        .class("flora-nav-link")?
        .attr("href", href)?
        .text(t(locale, key)?);
    if current {
        anchor = anchor.attr("aria-current", "page")?;
    }
    Ok(Element::new(Tag::ListItem).child(anchor))
}

fn site_footer(locale: Locale) -> Result<Element, ViewError> {
    Ok(Element::new(Tag::Footer)
        .class("flora-site-footer")?
        .child(Element::new(Tag::Paragraph).text(t(locale, "site.name")?)))
}

fn feed_card(locale: Locale, item: &FeedItem<'_>) -> Result<Element, ViewError> {
    let title = Element::new(Tag::Heading2)
        .class("flora-post__title")?
        .text(item.title);
    let by = i18n::message(locale, "feed.by", &[("name", item.author_name)])?;
    let meta = Element::new(Tag::Paragraph)
        .class("flora-post__meta")?
        .child(
            Element::new(Tag::Anchor)
                .attr("href", format!("/profile/{}", item.author))?
                .text(by),
        );
    let excerpt = Element::new(Tag::Paragraph)
        .class("flora-post__excerpt")?
        .text(item.excerpt);
    let content = stack(&StackProps {
        direction: StackDirection::Vertical,
        gap: StackGap::Fine,
        children: vec![title.into(), meta.into(), excerpt.into()],
    })?;
    let card = card(&CardProps {
        node_id: None,
        children: vec![content.into()],
    })?;
    Ok(Element::new(Tag::ListItem).child(card))
}

fn post_item(post: &Post) -> Result<Element, RenderError> {
    Ok(Element::new(Tag::ListItem)
        .class("flora-ui-card")?
        .child(
            Element::new(Tag::Heading2)
                .class("flora-post__title")?
                .text(post.title),
        )
        .child(
            Element::new(Tag::Paragraph)
                .class("flora-post__excerpt")?
                .text(post.excerpt),
        ))
}

fn pagination(
    locale: Locale,
    page: usize,
    total_pages: usize,
) -> Result<Option<Element>, ViewError> {
    if total_pages <= 1 {
        return Ok(None);
    }
    let mut nav = Element::new(Tag::Nav)
        .class("flora-pagination")?
        .attr("aria-label", t(locale, "feed.pagination")?.as_str())?;
    if page > 1 {
        nav = nav.child(link(
            &format!("/feed?page={}", page - 1),
            t(locale, "feed.previous")?,
            "flora-nav-link",
        )?);
    }
    nav = nav.child(
        Element::new(Tag::Span)
            .class("flora-pagination__status")?
            .text(i18n::message(
                locale,
                "feed.page",
                &[
                    ("page", &page.to_string()),
                    ("total", &total_pages.to_string()),
                ],
            )?),
    );
    if page < total_pages {
        nav = nav.child(link(
            &format!("/feed?page={}", page + 1),
            t(locale, "feed.next")?,
            "flora-nav-link",
        )?);
    }
    Ok(Some(nav))
}

fn link(href: &str, label: String, class: &str) -> Result<Element, RenderError> {
    Ok(Element::new(Tag::Anchor)
        .class(class)?
        .attr("href", href)?
        .text(label))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Locale;

    #[test]
    fn feed_page_has_spine_head_and_crawlable_links() {
        let items = [FeedItem {
            title: "<script>alert(1)</script>",
            author: "alice",
            author_name: "Alice",
            excerpt: "x & y",
        }];
        let page = feed(Locale::En, "https://social.flora-s.net/", 2, 3, &items).expect("feed");
        assert_eq!(page.title(), "Feed – page 2 – Flora");
        assert_eq!(page.head().len(), 8);
        assert_eq!(page.body().len(), 4);
    }

    #[test]
    fn profile_and_rules_build() {
        let author = &crate::pilot::PROFILES[0];
        let posts = crate::pilot::posts_by(author.username);
        let page =
            profile(Locale::Ru, "https://social.flora-s.net", author, &posts).expect("profile");
        assert!(page.title().contains("Alice"));
        let rules = rules(Locale::Ar, "https://social.flora-s.net").expect("rules");
        assert_eq!(rules.dir().as_str(), "rtl");
    }

    #[test]
    fn errors_are_noindex_without_canonical() {
        let page = error_page(Locale::En, ErrorKind::InvalidPage).expect("error");
        assert_eq!(page.head().len(), 6);
    }
}
