//! `render-contracts` documents for the Gov pages.
//!
//! The Gov route group has no Leptos view and no wasm entry, so the whole
//! document — `<head>` and `<body>` nodes — is built here and handed to
//! `flora_shell::render`, which owns escaping, the document skeleton, CSP and
//! response headers. The pages are progressive-enhancement-free by design:
//! they carry no script and no inline style, and the login form is a plain
//! same-origin `POST`.

use flora_shell::no_js_form::{
    FORM_CSRF_FIELD, FORM_ENCTYPE, FORM_HONEYPOT_FIELD, FORM_ID_FIELD, FORM_METHOD_POST,
    FORM_TOKEN_FIELD,
};
use render_contracts::{Direction, Element, HeadTag, Page, RenderError, Tag};

use crate::content::{self, Block, CivicPage, LoginErrorKind};

/// Render-time state of the shell-owned `/login` form.
///
/// The single-use token and the CSRF value are render state: they are not part
/// of a hydration payload because the page has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginForm<'a> {
    /// Shell schema form id.
    pub form_id: &'a str,
    /// Single-use form token.
    pub form_token: &'a str,
    /// Session CSRF value (double-submitted against the cookie).
    pub csrf_token: &'a str,
    /// Render the TOTP field (two-factor challenge).
    pub two_factor: bool,
    /// Typed failure shown above the fields.
    pub error: Option<LoginErrorKind>,
}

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

/// Builds the shell-owned `/login` page: no canonical, `noindex,nofollow`, no
/// script. The response path applies `no-store` and `Vary: Cookie`.
///
/// # Errors
///
/// Returns [`RenderError`] when a head tag or an element attribute is invalid.
pub fn login_page(form: &LoginForm<'_>) -> Result<Page, RenderError> {
    let title = content::document_title(content::LOGIN_LABEL);
    let mut page = head(&title, content::LOGIN_DESCRIPTION, "noindex,nofollow", None)?;
    page.push(skip_link()?);
    page.push(main_element(login_article(form)?)?);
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
    article = article.child(nav_list(&content::CIVIC_PAGES, None)?);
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
        .child(nav_list(&content::CIVIC_NAV, active)?);
    Ok(Element::new(Tag::Header)
        .class("flora-site-header")?
        .child(brand)
        .child(nav))
}

fn nav_list(entries: &[&CivicPage], active: Option<&str>) -> Result<Element, RenderError> {
    let mut list = Element::new(Tag::List).class("flora-nav-list")?;
    for civic in entries {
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

fn login_article(form: &LoginForm<'_>) -> Result<Element, RenderError> {
    let mut article = Element::new(Tag::Article)
        .child(heading(content::LOGIN_LABEL)?)
        .child(Element::new(Tag::Paragraph).text(content::LOGIN_INTRO));
    if let Some(error) = form.error {
        article = article.child(
            Element::new(Tag::Paragraph)
                .class("flora-form__error")?
                .attr("role", "alert")?
                .text(error.message()),
        );
    }
    article = article.child(login_form(form)?);
    Ok(article)
}

fn login_form(form: &LoginForm<'_>) -> Result<Element, RenderError> {
    let mut element = Element::new(Tag::Form)
        .class("flora-ui-form")?
        .attr("method", FORM_METHOD_POST)?
        .attr("action", content::LOGIN_PATH)?
        .attr("enctype", FORM_ENCTYPE)?
        .attr("aria-label", content::LOGIN_LABEL)?;
    for (name, value) in [
        (FORM_ID_FIELD, form.form_id),
        (FORM_TOKEN_FIELD, form.form_token),
        (FORM_CSRF_FIELD, form.csrf_token),
        // Must stay empty; the shell rejects a filled honeypot (P0-D11).
        (FORM_HONEYPOT_FIELD, ""),
    ] {
        element = element.child(hidden_input(name, value)?);
    }
    element = element
        .child(field_label(
            "login-identifier",
            content::LOGIN_IDENTIFIER_LABEL,
        )?)
        .child(
            input("text", "login-identifier", "identifier")?
                .attr("autocomplete", "username")?
                .attr("aria-describedby", "login-identifier-hint")?
                .attr("required", "")?,
        )
        .child(
            Element::new(Tag::Paragraph)
                .attr("id", "login-identifier-hint")?
                .text(content::LOGIN_IDENTIFIER_HINT),
        )
        .child(field_label(
            "login-password",
            content::LOGIN_PASSWORD_LABEL,
        )?)
        .child(
            input("password", "login-password", "password")?
                .attr("autocomplete", "current-password")?
                .attr("required", "")?,
        );
    if form.two_factor {
        element = element
            .child(field_label(
                "login-two-factor",
                content::LOGIN_TWO_FACTOR_LABEL,
            )?)
            .child(
                input("text", "login-two-factor", "two_factor_code")?
                    .attr("inputmode", "numeric")?
                    .attr("autocomplete", "one-time-code")?
                    .attr("aria-describedby", "login-two-factor-hint")?
                    .attr("required", "")?,
            )
            .child(
                Element::new(Tag::Paragraph)
                    .attr("id", "login-two-factor-hint")?
                    .text(content::LOGIN_TWO_FACTOR_HINT),
            );
    }
    let submit = if form.two_factor {
        content::LOGIN_TWO_FACTOR_SUBMIT_LABEL
    } else {
        content::LOGIN_SUBMIT_LABEL
    };
    Ok(element.child(
        Element::new(Tag::Button)
            .attr("type", "submit")?
            .text(submit),
    ))
}

fn hidden_input(name: &str, value: &str) -> Result<Element, RenderError> {
    Element::new(Tag::Input)
        .attr("type", "hidden")?
        .attr("name", name)?
        .attr("value", value)
}

fn input(kind: &str, id: &str, name: &str) -> Result<Element, RenderError> {
    Element::new(Tag::Input)
        .attr("type", kind)?
        .attr("id", id)?
        .attr("name", name)
}

fn field_label(for_id: &str, label: &str) -> Result<Element, RenderError> {
    Ok(Element::new(Tag::Label).attr("for", for_id)?.text(label))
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
    fn the_header_nav_carries_the_source_tabs_only() {
        let page = civic_page(&content::CONSTITUTION, "https://gov.flora-s.net").expect("page");
        let html = html(&page);
        assert!(html.contains("<a class=\"flora-nav-link\" href=\"/overview\">Обзор</a>"));
        assert!(
            html.contains("<a class=\"flora-nav-link\" href=\"/moderation\">Модерация</a>"),
            "GOV_NAV_ITEMS order is restored"
        );
        assert!(!html.contains("aria-current=\"page\">"));
        assert!(
            !html.contains("href=\"/constitution\""),
            "shell pages outside GOV_NAV_ITEMS are not header tabs"
        );
    }

    #[test]
    fn not_found_is_noindex_without_canonical() {
        let page = not_found().expect("page");
        assert_eq!(page.head().len(), 6, "description + robots + four og tags");
        let html = html(&page);
        assert!(!html.contains("rel=\"canonical\""));
        assert!(html.contains("<meta name=\"robots\" content=\"noindex,nofollow\">"));
        assert!(html.contains(content::NOT_FOUND_LABEL));
        for civic in content::CIVIC_PAGES {
            assert!(
                html.contains(&format!("href=\"{}\"", civic.path)),
                "the 404 lists every mounted section: {}",
                civic.path
            );
        }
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

    #[test]
    fn login_page_is_a_plain_no_js_form() {
        let form = LoginForm {
            form_id: "login",
            form_token: "token-1",
            csrf_token: "csrf-1",
            two_factor: false,
            error: Some(LoginErrorKind::InvalidCredentials),
        };
        let page = login_page(&form).expect("page");
        let html = html(&page);
        assert!(html.contains("<title>Flora Gov\u{a0}\u{a0}\u{2013}\u{a0}\u{a0}Вход</title>"));
        assert!(html.contains("<meta name=\"robots\" content=\"noindex,nofollow\">"));
        assert!(!html.contains("rel=\"canonical\""));
        assert!(html.contains("<h1 class=\"flora-page__title\">Вход</h1>"));
        assert!(html.contains("<form class=\"flora-ui-form\" method=\"post\" action=\"/login\""));
        assert!(html.contains("enctype=\"application/x-www-form-urlencoded\""));
        assert!(html.contains("<input type=\"hidden\" name=\"__flora_form_id\" value=\"login\">"));
        assert!(
            html.contains("<input type=\"hidden\" name=\"__flora_form_token\" value=\"token-1\">")
        );
        assert!(html.contains("<input type=\"hidden\" name=\"__flora_csrf\" value=\"csrf-1\">"));
        assert!(html.contains("<input type=\"hidden\" name=\"__flora_website\" value=\"\">"));
        assert!(html.contains("<label for=\"login-identifier\">Почта или телефон</label>"));
        assert!(html.contains("<input type=\"text\" id=\"login-identifier\" name=\"identifier\""));
        assert!(html.contains("<label for=\"login-password\">Пароль</label>"));
        assert!(html.contains("<input type=\"password\" id=\"login-password\" name=\"password\""));
        assert!(!html.contains("name=\"two_factor_code\""));
        assert!(html.contains("<button type=\"submit\">Войти</button>"));
        assert!(html.contains("role=\"alert\""));
        assert!(!html.contains("<script"));
        assert!(
            !html.contains("<ul class=\"flora-nav-list\""),
            "login has no civic tabs"
        );
    }

    #[test]
    fn the_two_factor_challenge_opens_the_code_field() {
        let form = LoginForm {
            form_id: "login-two-factor",
            form_token: "token-2",
            csrf_token: "csrf-1",
            two_factor: true,
            error: None,
        };
        let html = html(&login_page(&form).expect("page"));
        assert!(html.contains("value=\"login-two-factor\""));
        assert!(
            html.contains("<label for=\"login-two-factor\">Код двухфакторной проверки</label>")
        );
        assert!(html.contains("name=\"two_factor_code\""));
        assert!(html.contains("autocomplete=\"one-time-code\""));
        assert!(html.contains("<button type=\"submit\">Подтвердить</button>"));
    }
}
