//! `render-contracts` documents for the Gov civic pages.
//!
//! The Gov route group has no Leptos view and no wasm entry yet, so the whole
//! document — `<head>` and `<body>` nodes — is built here and handed to
//! `flora_shell::render`, which owns escaping, the document skeleton, CSP and
//! response headers. The pages are progressive-enhancement-free by design:
//! they carry no script and no inline style.

use render_contracts::{Direction, Element, HeadTag, Page, RenderError, Tag};

use crate::content::{self, Block, CivicPage};

/// Builds one civic page with SEO head tags and the shell chrome.
///
/// # Errors
///
/// Returns [`RenderError`] when a head tag or an element attribute is invalid.
pub fn civic_page(civic: &CivicPage, public_origin: &str) -> Result<Page, RenderError> {
    let title = civic.title();
    let canonical = format!("{}{}", public_origin.trim_end_matches('/'), civic.path);
    let mut page = head(&title, civic.description, "index,follow", Some(&canonical))?;
    page.push(skip_link()?);
    page.push(header(Some(civic.path))?);
    page.push(main(civic)?);
    page.push(footer()?);
    Ok(page)
}

/// Builds the civic 404 page: no canonical, `noindex,nofollow`, `no-store` is
/// applied by the render path.
///
/// # Errors
///
/// Returns [`RenderError`] when a head tag or an element attribute is invalid.
pub fn not_found() -> Result<Page, RenderError> {
    let title = content::document_title(content::NOT_FOUND_LABEL);
    let mut page = head(
        &title,
        content::NOT_FOUND_DESCRIPTION,
        "noindex,nofollow",
        None,
    )?;
    page.push(skip_link()?);
    page.push(header(None)?);
    let mut article = Element::new(Tag::Article)
        .child(heading(content::NOT_FOUND_LABEL)?)
        .child(Element::new(Tag::Paragraph).text(content::NOT_FOUND_INTRO));
    article = article.child(nav_list(None)?);
    page.push(main_element(article)?);
    page.push(footer()?);
    Ok(page)
}

fn head(
    title: &str,
    description: &str,
    robots: &str,
    canonical: Option<&str>,
) -> Result<Page, RenderError> {
    let mut page = Page::new(title, content::LANG, Direction::Ltr)?;
    page.push_head(HeadTag::meta_name("description", description)?);
    page.push_head(HeadTag::meta_name("robots", robots)?);
    if let Some(canonical) = canonical {
        page.push_head(HeadTag::link("canonical", canonical)?);
        page.push_head(HeadTag::meta_property("og:url", canonical)?);
    }
    page.push_head(HeadTag::meta_property("og:title", title)?);
    page.push_head(HeadTag::meta_property("og:type", "website")?);
    page.push_head(HeadTag::meta_property("og:description", description)?);
    page.push_head(HeadTag::meta_property("og:locale", content::OG_LOCALE)?);
    Ok(page)
}

fn skip_link() -> Result<Element, RenderError> {
    Ok(Element::new(Tag::Anchor)
        .class("flora-skip-link")?
        .attr("href", format!("#{}", content::MAIN_ID))?
        .text(content::SKIP_LABEL))
}

fn header(active: Option<&str>) -> Result<Element, RenderError> {
    let brand = Element::new(Tag::Anchor)
        .class("flora-brand")?
        .attr("href", content::OVERVIEW.path)?
        .text(content::BRAND);
    let nav = Element::new(Tag::Nav)
        .attr("aria-label", content::NAV_LABEL)?
        .child(nav_list(active)?);
    Ok(Element::new(Tag::Header)
        .class("flora-site-header")?
        .child(brand)
        .child(nav))
}

fn nav_list(active: Option<&str>) -> Result<Element, RenderError> {
    let mut list = Element::new(Tag::List).class("flora-nav-list")?;
    for civic in content::CIVIC_PAGES {
        let mut link = Element::new(Tag::Anchor)
            .class("flora-nav-link")?
            .attr("href", civic.path)?;
        if active == Some(civic.path) {
            link = link.attr("aria-current", "page")?;
        }
        list = list.child(Element::new(Tag::ListItem).child(link.text(civic.label)));
    }
    Ok(list)
}

fn main(civic: &CivicPage) -> Result<Element, RenderError> {
    let mut article = Element::new(Tag::Article).child(heading(civic.label)?);
    for block in civic.blocks {
        article = article.child(block_element(block)?);
    }
    main_element(article)
}

fn main_element(article: Element) -> Result<Element, RenderError> {
    Ok(Element::new(Tag::Main)
        .class("flora-page")?
        .attr("id", content::MAIN_ID)?
        .attr("tabindex", "-1")?
        .child(article))
}

fn heading(label: &str) -> Result<Element, RenderError> {
    Ok(Element::new(Tag::Heading1)
        .class("flora-page__title")?
        .text(label))
}

fn footer() -> Result<Element, RenderError> {
    Ok(Element::new(Tag::Footer)
        .class("flora-site-footer")?
        .child(Element::new(Tag::Paragraph).text(content::BRAND)))
}

fn block_element(block: &Block) -> Result<Element, RenderError> {
    Ok(match block {
        Block::Paragraph(text) => Element::new(Tag::Paragraph).text(*text),
        Block::Heading(text) => Element::new(Tag::Heading2).text(*text),
        Block::Unordered(items) => item_list(Tag::List, items),
        Block::Ordered(items) => item_list(Tag::OrderedList, items),
    })
}

fn item_list(tag: Tag, items: &[&'static str]) -> Element {
    let mut list = Element::new(tag);
    for item in items {
        list = list.child(Element::new(Tag::ListItem).text(*item));
    }
    list
}

#[cfg(test)]
mod tests {
    use flora_shell::render::{HtmlRenderer, stylesheet};
    use render_contracts::ViewRenderer;

    use super::*;

    fn html(page: &Page) -> String {
        HtmlRenderer::new("testnonce0123456789", stylesheet())
            .expect("renderer")
            .render(page)
            .expect("document")
    }

    #[test]
    fn civic_page_has_seo_head_and_semantic_body() {
        let page = civic_page(&content::OVERVIEW, "https://gov.flora-s.net").expect("page");
        assert_eq!(
            page.title(),
            format!("Flora Gov{}Обзор", content::TITLE_SEPARATOR)
        );
        assert_eq!(page.lang(), "ru");
        let html = html(&page);
        assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
        assert!(
            html.contains("<link rel=\"canonical\" href=\"https://gov.flora-s.net/overview\">")
        );
        assert!(html.contains("<meta name=\"robots\" content=\"index,follow\">"));
        assert!(html.contains("<meta property=\"og:locale\" content=\"ru_RU\">"));
        assert!(html.contains("id=\"flora-main\""));
        assert!(html.contains("class=\"flora-skip-link\""));
        assert!(html.contains("<article>"));
        assert!(html.contains("<h1 class=\"flora-page__title\">Обзор</h1>"));
        assert!(html.contains("aria-current=\"page\">Обзор<"));
        assert!(!html.contains("<script"));
        assert!(!html.contains(" style=\""));
    }

    #[test]
    fn not_found_is_noindex_without_canonical() {
        let page = not_found().expect("page");
        assert_eq!(page.head().len(), 6, "description + robots + four og tags");
        let html = html(&page);
        assert!(!html.contains("rel=\"canonical\""));
        assert!(html.contains("<meta name=\"robots\" content=\"noindex,nofollow\">"));
        assert!(html.contains(content::NOT_FOUND_LABEL));
        assert!(
            !html.contains("aria-current=\"page\">"),
            "the 404 page has no current section"
        );
    }

    #[test]
    fn constitution_keeps_both_list_kinds() {
        let page = civic_page(&content::CONSTITUTION, "https://gov.flora-s.net").expect("page");
        let html = html(&page);
        assert!(html.contains("<h2>Жёсткие права</h2>"));
        assert!(html.contains("<h2>Не-полномочия</h2>"));
        assert_eq!(html.matches("<li>").count(), 17, "two nav items + 7 + 8");
        assert_eq!(html.matches("<ul>").count(), 1, "hard rights");
        assert_eq!(html.matches("<ol>").count(), 1, "no-powers");
    }
}
