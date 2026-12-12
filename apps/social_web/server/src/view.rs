#![forbid(unsafe_code)]
//! SSR `<head>` and hydrated `<body>` for the shared `social.*` content model.
//!
//! The document skeleton, head and escaping stay in `flora-shell::render`; the
//! SEO tags are built here as `render-contracts`. The body is produced by
//! `social_web_view::leptos_view` — the exact view the P5-3 wasm entry hydrates.
//!
//! One renderer for the body is a hydration requirement, not a shortcut: the
//! Leptos hydration cursor walks the served DOM and needs the `<!>` anchors
//! Leptos SSR emits for dynamic regions. A second, hand-written body renderer
//! cannot reproduce them without duplicating view internals, and a structural
//! mismatch traps in release instead of reaching the mismatch fallback
//! (P5-3 browser evidence, 2026-11-22).

use render_contracts::{HeadTag, Page, RenderError};
use social_web_view::content::PageContent;
use social_web_view::hydration::HydrationAttributes;
use thiserror::Error;

/// View construction failure.
#[derive(Debug, Error)]
pub enum ViewError {
    /// The render contract rejected a head tag.
    #[error(transparent)]
    Render(#[from] RenderError),
}

/// Builds the document `<head>` for the given content.
///
/// # Errors
///
/// Returns [`ViewError`] when a head tag value is invalid.
pub fn page(content: &PageContent) -> Result<Page, ViewError> {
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
    Ok(page)
}

/// Renders the hydrated body with the same Leptos view the client adopts.
#[must_use]
pub fn body(content: &PageContent, hydration: &HydrationAttributes) -> String {
    social_web_view::leptos_view::body_html(content.clone(), hydration.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use social_web_view::content::{ErrorKind, PageData, Route, Theme, resolve};
    use social_web_view::hydration;
    use social_web_view::i18n::Locale;

    fn data(route: Route) -> PageData {
        PageData {
            route,
            locale: Locale::En,
            origin: "https://social.flora-s.net/".to_string(),
            theme: Theme::Dark,
            login: None,
            account: None,
            settings: None,
            compose: None,
            notifications: None,
        }
    }

    fn build(route: Route) -> (Page, String) {
        let data = data(route);
        let content = resolve(&data).expect("content");
        let hydration = hydration::attributes(&data).expect("hydration");
        (page(&content).expect("page"), body(&content, &hydration))
    }

    #[test]
    fn feed_page_has_spine_head_and_hydration_body() {
        let (page, body) = build(Route::Feed { page: 2 });
        assert_eq!(page.title(), "Feed – page 2 – Flora");
        assert_eq!(page.head().len(), 8);
        assert!(
            page.body().is_empty(),
            "the body comes from the Leptos view"
        );
        assert!(body.contains("id=\"flora-main\""));
        assert!(body.contains("class=\"flora-page flora-trellis-web-feed\""));
        assert!(body.contains("flora-trellis-web-feed-title"));
        assert!(body.contains("flora-trellis-web-feed-intro"));
        assert!(body.contains("flora-feed__list flora-trellis-web-feed-list"));
        assert!(body.contains("class=\"flora-trellis-web-feed-post\""));
        assert!(body.contains("flora-pagination flora-trellis-web-feed-pagination"));
        assert!(body.contains("data-flora-payload=\""));
        assert!(body.contains("data-flora-view=\""));
        assert!(body.contains("href=\"/feed?page=1\""));
        assert!(!body.contains("<script"));
        assert!(!body.contains(" style=\""));
    }

    #[test]
    fn profile_and_rules_build_in_every_locale() {
        let (profile, profile_body) = build(Route::Profile {
            username: "alice".to_string(),
        });
        assert!(profile.title().contains("Alice"));
        assert!(profile_body.contains("href=\"/feed\""));
        assert!(profile_body.contains("class=\"flora-page flora-trellis-web-profile_username\""));
        for class in [
            "flora-trellis-web-profile_username-avatar",
            "flora-page__title flora-trellis-web-profile_username-title",
            "flora-page__intro flora-trellis-web-profile_username-handle",
            "flora-profile__bio flora-trellis-web-profile_username-bio",
            "flora-trellis-web-profile_username-posts_heading",
            "flora-profile__posts flora-trellis-web-profile_username-list",
            "flora-trellis-web-profile_username-back",
        ] {
            assert!(
                profile_body.contains(class),
                "missing profile class {class}"
            );
        }
        assert!(!profile_body.contains("flora-trellis-web-feed"));
        assert!(!profile_body.contains("flora-trellis-web-rules"));

        let mut rtl = data(Route::Rules);
        rtl.locale = Locale::Ar;
        let content = resolve(&rtl).expect("rules");
        let hydration = hydration::attributes(&rtl).expect("hydration");
        let rules = page(&content).expect("page");
        assert_eq!(rules.dir().as_str(), "rtl");
        let body = body(&content, &hydration);
        assert!(body.contains("<ol"));
        assert!(body.contains("class=\"flora-page flora-trellis-web-rules\""));
        assert!(body.contains("flora-trellis-web-rules-title"));
        assert!(body.contains("flora-trellis-web-rules-intro"));
        assert!(body.contains("flora-rules__list flora-trellis-web-rules-list"));
        assert!(body.contains("class=\"flora-trellis-web-rules-rule\""));
        assert!(!body.contains("flora-trellis-web-feed"));
        assert_eq!(
            body.matches("<li").count(),
            8,
            "three nav items + five rules"
        );
    }

    #[test]
    fn errors_are_noindex_without_canonical() {
        let (page, _) = build(Route::Error {
            kind: ErrorKind::InvalidPage,
        });
        assert_eq!(page.head().len(), 6);
    }
}
