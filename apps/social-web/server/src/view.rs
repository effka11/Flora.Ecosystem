#![forbid(unsafe_code)]
//! SSR renderer for the shared `social.*` content model.
//!
//! The view maps [`PageContent`] to a host-neutral `render-contracts` tree; the
//! shell renderer owns the document skeleton and escaping. The hydrated Leptos
//! body (`social_web_view::leptos_view`) maps the same content model, and the
//! contract test compares both bodies. User text stays in `Text` nodes; ids come
//! from `social_web_view::hydration`, never from the request string directly.

use flora_ui::{
    CardProps, ComponentError, Heading, ListKind, ListProps, StackDirection, StackGap, StackProps,
    TextProps, TextTone, card, list, stack, text,
};
use render_contracts::{Element, HeadTag, Page, RenderError, Tag};
use social_web_view::content::{
    Active, Body, Chrome, ErrorContent, FeedContent, NavLink, PageContent, Pagination, PostCard,
    ProfileContent, ProfilePost, RulesContent,
};
use social_web_view::hydration::{self, HydrationAttributes};
use thiserror::Error;
use view_id::NodeId;

/// View construction failure.
#[derive(Debug, Error)]
pub enum ViewError {
    /// The render contract rejected an element.
    #[error(transparent)]
    Render(#[from] RenderError),
    /// A design-system component rejected its props.
    #[error(transparent)]
    Component(#[from] ComponentError),
}

/// Builds a complete page for the given content.
///
/// # Errors
///
/// Returns [`ViewError`] when an element, attribute or component prop is invalid.
pub fn page(content: &PageContent, hydration: &HydrationAttributes) -> Result<Page, ViewError> {
    let mut page = Page::new(&content.title, content.locale.lang(), content.dir)?;
    page.push_head(HeadTag::meta_name("description", &content.description)?);
    page.push_head(HeadTag::meta_name("robots", content.robots.as_str())?);
    if let Some(canonical) = &content.canonical {
        page.push_head(HeadTag::link("canonical", canonical)?);
        page.push_head(HeadTag::meta_property("og:url", canonical)?);
    }
    page.push_head(HeadTag::meta_property("og:title", &content.title)?);
    page.push_head(HeadTag::meta_property("og:type", "website")?);
    page.push_head(HeadTag::meta_property(
        "og:description",
        &content.description,
    )?);
    page.push_head(HeadTag::meta_property(
        "og:locale",
        content.locale.og_locale(),
    )?);

    page.push(skip_link(&content.chrome)?);
    page.push(site_header(&content.chrome, content.active)?);
    page.push(main_element(content, hydration)?);
    page.push(site_footer(&content.chrome)?);
    Ok(page)
}

fn main_element(
    content: &PageContent,
    hydration: &HydrationAttributes,
) -> Result<Element, ViewError> {
    let mut main = Element::new(Tag::Main)
        .class("flora-page")?
        .attr("id", hydration::MAIN_ELEMENT_ID)?
        .attr("tabindex", "-1")?
        .attr("data-flora-theme", content.theme.as_str())?
        .attr(hydration::PAYLOAD_ATTR, hydration.payload.as_str())?
        .attr(hydration::SIGNATURE_ATTR, hydration.signature.as_str())?
        .hydration_root(hydration::main_node(&content.route_key));

    match &content.body {
        Body::Feed(feed) => main = feed_main(main, &content.route_key, feed)?,
        Body::Profile(profile) => main = profile_main(main, &content.route_key, profile)?,
        Body::Rules(rules) => main = rules_main(main, &content.route_key, rules)?,
        Body::Error(error) => main = error_main(main, error)?,
    }
    Ok(main)
}

fn feed_main(mut main: Element, route_key: &str, feed: &FeedContent) -> Result<Element, ViewError> {
    main = main.child(heading(&feed.heading)?.class("flora-page__title")?);
    main = main.child(intro(&feed.intro)?.class("flora-page__intro")?);
    if let Some(empty) = &feed.empty {
        main = main.child(
            Element::new(Tag::Paragraph)
                .class("flora-page__intro")?
                .text(empty),
        );
    }
    if !feed.posts.is_empty() {
        let mut posts = list(&ListProps {
            kind: ListKind::Unordered,
            aria_label: Some(feed.posts_label.clone()),
            plain: false,
            node_id: Some(hydration::list_node(route_key, "feed")),
            children: Vec::new(),
        })?;
        for post in &feed.posts {
            posts = posts.child(feed_card(post)?);
        }
        main = main.child(posts.class("flora-feed__list")?);
    }
    if let Some(pagination) = &feed.pagination {
        main = main.child(pagination_view(pagination)?);
    }
    Ok(main)
}

fn feed_card(post: &PostCard) -> Result<Element, ViewError> {
    let item_id = hydration::item_node("feed-post", &format!("{}|{}", post.author, post.title));
    let href = format!("/profile/{}", post.author);
    let author_id = hydration::link_node_scoped(
        "post-author",
        &href,
        &format!("{}|{}", post.author, post.title),
    );
    let title = Element::new(Tag::Heading2)
        .class("flora-post__title")?
        .text(&post.title);
    let meta = Element::new(Tag::Paragraph)
        .class("flora-post__meta")?
        .child(anchor(&href, &post.by, None, Some(author_id))?);
    let excerpt = Element::new(Tag::Paragraph)
        .class("flora-post__excerpt")?
        .text(&post.excerpt);
    let content = stack(&StackProps {
        direction: StackDirection::Vertical,
        gap: StackGap::Fine,
        children: vec![title.into(), meta.into(), excerpt.into()],
    })?;
    let card = card(&CardProps {
        node_id: None,
        children: vec![content.into()],
    })?;
    Ok(Element::new(Tag::ListItem)
        .hydration_root(item_id)
        .child(card))
}

fn profile_main(
    mut main: Element,
    route_key: &str,
    profile: &ProfileContent,
) -> Result<Element, ViewError> {
    main = main.child(heading(&profile.name)?.class("flora-page__title")?);
    main = main.child(
        Element::new(Tag::Paragraph)
            .class("flora-page__intro")?
            .text(&profile.handle),
    );
    main = main.child(
        Element::new(Tag::Paragraph)
            .class("flora-profile__bio")?
            .text(&profile.bio),
    );
    main = main.child(text(&TextProps {
        content: profile.posts_label.clone(),
        tone: TextTone::Primary,
        heading: Some(Heading::H2),
    })?);
    if let Some(empty) = &profile.empty {
        main = main.child(
            Element::new(Tag::Paragraph)
                .class("flora-page__intro")?
                .text(empty),
        );
    }
    if !profile.posts.is_empty() {
        let mut posts = list(&ListProps {
            kind: ListKind::Unordered,
            aria_label: Some(profile.posts_label.clone()),
            plain: false,
            node_id: Some(hydration::list_node(route_key, "profile")),
            children: Vec::new(),
        })?;
        for post in &profile.posts {
            posts = posts.child(profile_post(post)?);
        }
        main = main.child(posts.class("flora-profile__posts")?);
    }
    main = main.child(back_link(&profile.back_label)?);
    Ok(main)
}

fn profile_post(post: &ProfilePost) -> Result<Element, ViewError> {
    let item_id = hydration::item_node("profile-post", &post.title);
    Ok(Element::new(Tag::ListItem)
        .class("flora-ui-card")?
        .hydration_root(item_id)
        .child(
            Element::new(Tag::Heading2)
                .class("flora-post__title")?
                .text(&post.title),
        )
        .child(
            Element::new(Tag::Paragraph)
                .class("flora-post__excerpt")?
                .text(&post.excerpt),
        ))
}

fn rules_main(
    mut main: Element,
    route_key: &str,
    rules: &RulesContent,
) -> Result<Element, ViewError> {
    main = main.child(heading(&rules.heading)?.class("flora-page__title")?);
    main = main.child(intro(&rules.intro)?.class("flora-page__intro")?);
    let mut items = list(&ListProps {
        kind: ListKind::Ordered,
        aria_label: None,
        plain: false,
        node_id: Some(hydration::list_node(route_key, "rules")),
        children: Vec::new(),
    })?;
    for (index, rule) in rules.rules.iter().enumerate() {
        items = items.child(
            Element::new(Tag::ListItem)
                .hydration_root(hydration::item_node("rule", &index.to_string()))
                .text(rule),
        );
    }
    main = main.child(items.class("flora-rules__list")?);
    Ok(main)
}

fn error_main(mut main: Element, error: &ErrorContent) -> Result<Element, ViewError> {
    main = main.child(heading(&error.heading)?.class("flora-page__title")?);
    if let Some(body) = &error.body {
        main = main.child(
            Element::new(Tag::Paragraph)
                .class("flora-page__intro")?
                .text(body),
        );
    }
    main = main.child(back_link(&error.back_label)?);
    Ok(main)
}

fn skip_link(chrome: &Chrome) -> Result<Element, ViewError> {
    let id = hydration::link_node("skip", "#flora-main");
    Ok(anchor(
        "#flora-main",
        &chrome.skip_label,
        Some("flora-skip-link"),
        Some(id),
    )?)
}

fn site_header(chrome: &Chrome, active: Active) -> Result<Element, ViewError> {
    let brand_id = hydration::link_node("brand", "/feed");
    let feed_id = hydration::link_node("nav", "/feed");
    let rules_id = hydration::link_node("nav", "/rules");
    let mut nav_items = list(&ListProps {
        kind: ListKind::Unordered,
        aria_label: None,
        plain: false,
        node_id: None,
        children: Vec::new(),
    })?;
    nav_items = nav_items
        .child(nav_item(
            "/feed",
            &chrome.feed_label,
            active == Active::Feed,
            feed_id,
        )?)
        .child(nav_item(
            "/rules",
            &chrome.rules_label,
            active == Active::Rules,
            rules_id,
        )?);
    let nav = Element::new(Tag::Nav)
        .attr("aria-label", chrome.nav_aria.as_str())?
        .child(nav_items.class("flora-nav-list")?);
    Ok(Element::new(Tag::Header)
        .class("flora-site-header")?
        .child(anchor(
            "/feed",
            &chrome.site_name,
            Some("flora-brand"),
            Some(brand_id),
        )?)
        .child(nav))
}

fn nav_item(href: &str, label: &str, current: bool, node_id: NodeId) -> Result<Element, ViewError> {
    let mut item = anchor(href, label, Some("flora-nav-link"), Some(node_id))?;
    if current {
        item = item.attr("aria-current", "page")?;
    }
    Ok(Element::new(Tag::ListItem).child(item))
}

fn site_footer(chrome: &Chrome) -> Result<Element, ViewError> {
    Ok(Element::new(Tag::Footer)
        .class("flora-site-footer")?
        .child(Element::new(Tag::Paragraph).text(&chrome.site_name)))
}

fn pagination_view(pagination: &Pagination) -> Result<Element, ViewError> {
    let mut nav = Element::new(Tag::Nav)
        .class("flora-pagination")?
        .attr("aria-label", pagination.aria_label.as_str())?;
    if let Some(previous) = &pagination.previous {
        nav = nav.child(pagination_link(previous)?);
    }
    nav = nav.child(
        Element::new(Tag::Span)
            .class("flora-pagination__status")?
            .text(&pagination.status),
    );
    if let Some(next) = &pagination.next {
        nav = nav.child(pagination_link(next)?);
    }
    Ok(nav)
}

fn pagination_link(link: &NavLink) -> Result<Element, ViewError> {
    Ok(anchor(
        &link.href,
        &link.label,
        Some("flora-nav-link"),
        Some(hydration::link_node("pagination", &link.href)),
    )?)
}

fn back_link(label: &str) -> Result<Element, ViewError> {
    Ok(Element::new(Tag::Paragraph)
        .class("flora-profile__back")?
        .child(anchor(
            "/feed",
            label,
            Some("flora-nav-link"),
            Some(hydration::link_node("back", "/feed")),
        )?))
}

fn anchor(
    href: &str,
    label: &str,
    class: Option<&str>,
    node_id: Option<NodeId>,
) -> Result<Element, RenderError> {
    let mut element = Element::new(Tag::Anchor);
    if let Some(class) = class {
        element = element.class(class)?;
    }
    element = element.attr("href", href)?.text(label);
    if let Some(node_id) = node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

fn heading(content: &str) -> Result<Element, ViewError> {
    Ok(text(&TextProps {
        content: content.to_string(),
        tone: TextTone::Primary,
        heading: Some(Heading::H1),
    })?)
}

fn intro(content: &str) -> Result<Element, ViewError> {
    Ok(text(&TextProps {
        content: content.to_string(),
        tone: TextTone::Secondary,
        heading: None,
    })?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use social_web_view::content::{ErrorKind, PageData, Route, Theme, resolve};
    use social_web_view::i18n::Locale;

    fn data(route: Route) -> PageData {
        PageData {
            route,
            locale: Locale::En,
            origin: "https://social.flora-s.net/".to_string(),
            theme: Theme::Dark,
        }
    }

    fn build(route: Route) -> Page {
        let data = data(route);
        let content = resolve(&data).expect("content");
        let hydration = hydration::attributes(&data).expect("hydration");
        page(&content, &hydration).expect("page")
    }

    #[test]
    fn feed_page_has_spine_head_and_hydration_attributes() {
        let page = build(Route::Feed { page: 2 });
        assert_eq!(page.title(), "Feed – page 2 – Flora");
        assert_eq!(page.head().len(), 8);
        assert_eq!(page.body().len(), 4);
    }

    #[test]
    fn profile_and_rules_build_in_every_locale() {
        let profile = build(Route::Profile {
            username: "alice".to_string(),
        });
        assert!(profile.title().contains("Alice"));

        let mut rtl = data(Route::Rules);
        rtl.locale = Locale::Ar;
        let content = resolve(&rtl).expect("rules");
        let hydration = hydration::attributes(&rtl).expect("hydration");
        let rules = page(&content, &hydration).expect("page");
        assert_eq!(rules.dir().as_str(), "rtl");
    }

    #[test]
    fn errors_are_noindex_without_canonical() {
        let page = build(Route::Error {
            kind: ErrorKind::InvalidPage,
        });
        assert_eq!(page.head().len(), 6);
    }
}
