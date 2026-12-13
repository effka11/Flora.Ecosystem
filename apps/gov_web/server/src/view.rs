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

/// `id` of the typed login failure; the fields reference it as a description.
const LOGIN_ERROR_ID: &str = "login-error";

/// `id` of the identifier hint paragraph.
const LOGIN_IDENTIFIER_HINT_ID: &str = "login-identifier-hint";

/// `id` of the TOTP hint paragraph.
const LOGIN_TWO_FACTOR_HINT_ID: &str = "login-two-factor-hint";

/// Trellis scope class of the Gov login surface.
const LOGIN_TRELLIS_SCOPE: &str = "flora-trellis-gov-login";

/// Trellis scope class shared by every civic page with an authored layout.
const CIVIC_TRELLIS_SCOPE: &str = "flora-trellis-gov-civic";

/// Prefix of the generated Gov placement classes.
const TRELLIS_GOV_PREFIX: &str = "flora-trellis-gov-";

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
    page.push(main_element(login_article(form)?, &[LOGIN_TRELLIS_SCOPE])?);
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
    page.push(main_element(article, &[])?);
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
    let Some(surface) = content::trellis_surface(civic.path) else {
        let mut article = Element::new(Tag::Article).child(heading(civic.label)?);
        for block in civic.blocks {
            article = article.child(block_element(block)?);
        }
        return main_element(article, &[]);
    };
    let scope = format!("{TRELLIS_GOV_PREFIX}{surface}");
    main_element(
        civic_article(civic, surface)?,
        &[scope.as_str(), CIVIC_TRELLIS_SCOPE],
    )
}

/// Builds the article of a civic page whose layout declares the block tree.
///
/// The article is the top-level `content` box; the H1 is `title` and every
/// body block is `block<i>` in reading order. Paragraph and subheading boxes
/// are `content`; a list box is a container whose rows repeat the
/// `block<i>_item` template, so each `<li>` carries that template class.
fn civic_article(civic: &CivicPage, surface: &str) -> Result<Element, RenderError> {
    let mut article = Element::new(Tag::Article).class(civic_box_class(surface, "content"))?;
    article = article.child(civic_title(civic, surface)?);
    for (index, block) in civic.blocks.iter().enumerate() {
        let number = index + 1;
        let block_class = civic_box_class(surface, &format!("block{number}"));
        let item_class = civic_box_class(surface, &format!("block{number}_item"));
        article = article.child(civic_block(block, &block_class, &item_class)?);
    }
    Ok(article)
}

/// Generated placement class of one declared box:
/// `flora-trellis-gov-<surface>-<box>`.
fn civic_box_class(surface: &str, box_id: &str) -> String {
    format!("{TRELLIS_GOV_PREFIX}{surface}-{box_id}")
}

fn civic_title(civic: &CivicPage, surface: &str) -> Result<Element, RenderError> {
    Ok(Element::new(Tag::Heading1)
        .class("flora-page__title")?
        .class(civic_box_class(surface, "title"))?
        .text(civic.label))
}

fn civic_block(block: &Block, block_class: &str, item_class: &str) -> Result<Element, RenderError> {
    Ok(match block {
        Block::Paragraph(text) => Element::new(Tag::Paragraph).class(block_class)?.text(*text),
        Block::Heading(text) => Element::new(Tag::Heading2).class(block_class)?.text(*text),
        Block::Unordered(items) => civic_item_list(Tag::List, items, block_class, item_class)?,
        Block::Ordered(items) => civic_item_list(Tag::OrderedList, items, block_class, item_class)?,
    })
}

fn civic_item_list(
    tag: Tag,
    items: &[&'static str],
    list_class: &str,
    item_class: &str,
) -> Result<Element, RenderError> {
    let mut list = Element::new(tag).class(list_class)?;
    for item in items {
        list = list.child(Element::new(Tag::ListItem).class(item_class)?.text(*item));
    }
    Ok(list)
}

fn login_article(form: &LoginForm<'_>) -> Result<Element, RenderError> {
    // The article is the top-level trellis box `content`: it lays out the H1,
    // the intro and the form wrapper on the fine grid. The conditional error
    // lives inside the wrapper, so it never becomes a direct grid child.
    let mut form_box = Element::new(Tag::Div).class("flora-trellis-gov-login-form")?;
    if let Some(error) = form.error {
        form_box = form_box.child(
            Element::new(Tag::Paragraph)
                .class("flora-form__error")?
                .attr("id", LOGIN_ERROR_ID)?
                .attr("role", "alert")?
                .text(error.message()),
        );
    }
    form_box = form_box.child(login_form(form)?);
    Ok(Element::new(Tag::Article)
        .class("flora-trellis-gov-login-content")?
        .child(login_title()?)
        .child(login_intro()?)
        .child(form_box))
}

fn login_form(form: &LoginForm<'_>) -> Result<Element, RenderError> {
    // Only the typed failure that names a field marks it invalid; form-level
    // failures (expired token, rate limit, upstream) stay on the alert.
    let credentials_invalid = form.error == Some(LoginErrorKind::InvalidCredentials);
    let code_invalid = form.error == Some(LoginErrorKind::InvalidTwoFactor);
    let has_error = form.error.is_some();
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
        .child(described(
            input("text", "login-identifier", "identifier")?
                .attr("autocomplete", "username")?
                .attr("required", "")?,
            Some(LOGIN_IDENTIFIER_HINT_ID),
            has_error,
            credentials_invalid,
        )?)
        .child(
            Element::new(Tag::Paragraph)
                .attr("id", LOGIN_IDENTIFIER_HINT_ID)?
                .text(content::LOGIN_IDENTIFIER_HINT),
        )
        .child(field_label(
            "login-password",
            content::LOGIN_PASSWORD_LABEL,
        )?)
        .child(described(
            input("password", "login-password", "password")?
                .attr("autocomplete", "current-password")?
                .attr("required", "")?,
            None,
            has_error,
            credentials_invalid,
        )?);
    if form.two_factor {
        element = element
            .child(field_label(
                "login-two-factor",
                content::LOGIN_TWO_FACTOR_LABEL,
            )?)
            .child(described(
                input("text", "login-two-factor", "two_factor_code")?
                    .attr("inputmode", "numeric")?
                    .attr("autocomplete", "one-time-code")?
                    .attr("required", "")?,
                Some(LOGIN_TWO_FACTOR_HINT_ID),
                has_error,
                code_invalid,
            )?)
            .child(
                Element::new(Tag::Paragraph)
                    .attr("id", LOGIN_TWO_FACTOR_HINT_ID)?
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

/// Wires the field's accessible description: the hint (when the field has one)
/// plus the typed failure summary, and `aria-invalid` when the failure names
/// this field.
fn described(
    mut field: Element,
    hint_id: Option<&str>,
    has_error: bool,
    invalid: bool,
) -> Result<Element, RenderError> {
    let mut ids: Vec<&str> = Vec::new();
    if let Some(hint_id) = hint_id {
        ids.push(hint_id);
    }
    if has_error {
        ids.push(LOGIN_ERROR_ID);
    }
    if !ids.is_empty() {
        field = field.attr("aria-describedby", ids.join(" "))?;
    }
    if invalid {
        field = field.attr("aria-invalid", "true")?;
    }
    Ok(field)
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

fn main_element(article: Element, scopes: &[&str]) -> Result<Element, RenderError> {
    let mut main = Element::new(Tag::Main)
        .class("flora-page")?
        .attr("id", content::MAIN_ID)?
        .attr("tabindex", "-1")?
        .child(article);
    for scope in scopes {
        main = main.class(*scope)?;
    }
    Ok(main)
}

fn heading(label: &str) -> Result<Element, RenderError> {
    Ok(Element::new(Tag::Heading1)
        .class("flora-page__title")?
        .text(label))
}

fn login_title() -> Result<Element, RenderError> {
    Ok(Element::new(Tag::Heading1)
        .class("flora-page__title")?
        .class("flora-trellis-gov-login-title")?
        .text(content::LOGIN_LABEL))
}

fn login_intro() -> Result<Element, RenderError> {
    Ok(Element::new(Tag::Paragraph)
        .class("flora-page__intro")?
        .class("flora-trellis-gov-login-intro")?
        .text(content::LOGIN_INTRO))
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
    use render_contracts::{RenderNode, ViewRenderer};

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
        assert!(html.contains("<article class=\"flora-trellis-gov-overview-content\">"));
        assert!(html.contains(
            "<h1 class=\"flora-page__title flora-trellis-gov-overview-title\">Обзор</h1>"
        ));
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
        assert!(
            html.contains("<h2 class=\"flora-trellis-gov-constitution-block2\">Жёсткие права</h2>")
        );
        assert!(
            html.contains("<h2 class=\"flora-trellis-gov-constitution-block4\">Не-полномочия</h2>")
        );
        assert_eq!(html.matches("<li>").count(), 2, "two nav items");
        assert_eq!(
            html.matches("class=\"flora-trellis-gov-constitution-block3_item\"")
                .count(),
            7,
            "hard rights"
        );
        assert_eq!(
            html.matches("class=\"flora-trellis-gov-constitution-block6_item\"")
                .count(),
            8,
            "no-powers"
        );
        assert_eq!(
            html.matches("<ul class=\"flora-trellis-gov-constitution-block3\">")
                .count(),
            1,
            "hard rights"
        );
        assert_eq!(
            html.matches("<ol class=\"flora-trellis-gov-constitution-block6\">")
                .count(),
            1,
            "no-powers"
        );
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
        assert!(
            html.contains(
                "<h1 class=\"flora-page__title flora-trellis-gov-login-title\">Вход</h1>"
            )
        );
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
            !html.contains("<ul class=\"flora-nav-list\">"),
            "login carries no civic tabs"
        );
        assert!(
            !html.contains("aria-current=\"page\">"),
            "login is not a civic section"
        );
    }

    #[test]
    fn login_page_keeps_the_main_and_footer_landmarks_without_civic_chrome() {
        let form = LoginForm {
            form_id: "login",
            form_token: "token-1",
            csrf_token: "csrf-1",
            two_factor: false,
            error: None,
        };
        let html = html(&login_page(&form).expect("page"));
        assert_eq!(html.matches("<h1").count(), 1, "one top-level heading");
        assert_eq!(html.matches("<header ").count(), 0, "no banner landmark");
        assert_eq!(html.matches("<nav ").count(), 0, "no navigation landmark");
        assert_eq!(html.matches("<main ").count(), 1, "main landmark");
        assert_eq!(html.matches("<footer ").count(), 1, "contentinfo landmark");
        let skip = html.find("class=\"flora-skip-link\"").expect("skip link");
        let main = html.find("<main ").expect("main");
        assert!(skip < main, "the skip link comes before the skip target");
        assert!(html.contains(
            "<main class=\"flora-page flora-trellis-gov-login\" id=\"flora-main\" tabindex=\"-1\">"
        ));
        assert_eq!(html.matches("tabindex").count(), 1, "no positive tabindex");
        assert!(!html.contains("autofocus"));
    }

    #[test]
    fn login_errors_describe_themselves_and_mark_the_named_field() {
        let credentials = LoginForm {
            form_id: "login",
            form_token: "token-1",
            csrf_token: "csrf-1",
            two_factor: false,
            error: Some(LoginErrorKind::InvalidCredentials),
        };
        let credentials_html = html(&login_page(&credentials).expect("page"));
        assert!(
            credentials_html
                .contains("<p class=\"flora-form__error\" id=\"login-error\" role=\"alert\">"),
            "the failure summary is addressable and announced"
        );
        assert!(credentials_html.contains(
            "id=\"login-identifier\" name=\"identifier\" autocomplete=\"username\" required=\"\" aria-describedby=\"login-identifier-hint login-error\" aria-invalid=\"true\""
        ));
        assert!(credentials_html.contains(
            "id=\"login-password\" name=\"password\" autocomplete=\"current-password\" required=\"\" aria-describedby=\"login-error\" aria-invalid=\"true\""
        ));

        let code = LoginForm {
            form_id: "login-two-factor",
            form_token: "token-2",
            csrf_token: "csrf-1",
            two_factor: true,
            error: Some(LoginErrorKind::InvalidTwoFactor),
        };
        let code_html = html(&login_page(&code).expect("page"));
        assert!(code_html.contains(
            "name=\"two_factor_code\" inputmode=\"numeric\" autocomplete=\"one-time-code\" required=\"\" aria-describedby=\"login-two-factor-hint login-error\" aria-invalid=\"true\""
        ));
        assert!(
            !code_html.contains("name=\"identifier\" autocomplete=\"username\" required=\"\" aria-describedby=\"login-identifier-hint login-error\" aria-invalid=\"true\""),
            "a rejected code does not mark the credentials invalid"
        );

        let limited = LoginForm {
            form_id: "login",
            form_token: "token-3",
            csrf_token: "csrf-1",
            two_factor: false,
            error: Some(LoginErrorKind::RateLimited),
        };
        let limited_html = html(&login_page(&limited).expect("page"));
        assert!(limited_html.contains("id=\"login-error\""));
        assert!(
            !limited_html.contains("aria-invalid"),
            "form-level failures do not invalidate the fields"
        );
        assert!(limited_html.contains("aria-describedby=\"login-error\""));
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

    /// Top-level element names of a fragment; the void `input` tag does not
    /// open a depth level and quoted `>` characters do not end a tag.
    fn top_level_tags(html: &str) -> Vec<String> {
        const VOID: [&str; 1] = ["input"];
        let bytes = html.as_bytes();
        let mut tags = Vec::new();
        let mut depth = 0_usize;
        let mut index = 0_usize;
        while index < bytes.len() {
            if bytes[index] != b'<' {
                index += 1;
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
            if closing {
                depth = depth.saturating_sub(1);
            } else if VOID.contains(&name.as_str()) {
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

    fn login_article_inner(html: &str) -> &str {
        let article = element_slice(html, "article", "flora-trellis-gov-login-content");
        let open_end = article.find('>').expect("article opening tag") + 1;
        &article[open_end..article.len() - "</article>".len()]
    }

    #[test]
    fn login_page_carries_the_gov_trellis_scope_and_box_classes() {
        let form = LoginForm {
            form_id: "login",
            form_token: "token-1",
            csrf_token: "csrf-1",
            two_factor: false,
            error: Some(LoginErrorKind::InvalidCredentials),
        };
        let html = html(&login_page(&form).expect("page"));
        assert!(html.contains(
            "<main class=\"flora-page flora-trellis-gov-login\" id=\"flora-main\" tabindex=\"-1\">"
        ));
        for marker in [
            "<article class=\"flora-trellis-gov-login-content\">",
            "flora-page__title flora-trellis-gov-login-title",
            "flora-page__intro flora-trellis-gov-login-intro",
            "<div class=\"flora-trellis-gov-login-form\">",
        ] {
            assert!(html.contains(marker), "missing gov login box {marker}");
        }
    }

    #[test]
    fn login_two_factor_error_state_keeps_every_field_inside_the_form_wrapper() {
        let form = LoginForm {
            form_id: "login-two-factor",
            form_token: "token-2",
            csrf_token: "csrf-1",
            two_factor: true,
            error: Some(LoginErrorKind::InvalidTwoFactor),
        };
        let html = html(&login_page(&form).expect("page"));
        let article = login_article_inner(&html);
        assert_eq!(
            top_level_tags(article),
            ["h1", "p", "div"],
            "the H1, intro and form wrapper are the only direct grid children"
        );
        let wrapper = element_slice(&html, "div", "flora-trellis-gov-login-form");
        for marker in [
            "id=\"login-error\"",
            "id=\"login-two-factor\"",
            "id=\"login-identifier\"",
            "id=\"login-password\"",
            "type=\"submit\"",
        ] {
            assert!(wrapper.contains(marker), "the form wrapper keeps {marker}");
        }
        let error_at = wrapper.find("login-error").expect("error");
        let form_at = wrapper.find("<form").expect("credential form");
        assert!(
            error_at < form_at,
            "the failure summary sits above the form"
        );
        let wrapper_at = article
            .find("<div class=\"flora-trellis-gov-login-form\">")
            .expect("form wrapper");
        assert!(
            !article[..wrapper_at].contains("flora-form__error"),
            "the failure summary is not a direct grid child"
        );
    }

    #[test]
    fn civic_pages_stay_outside_the_gov_login_trellis_scope() {
        for civic in [
            &content::OVERVIEW,
            &content::CONSTITUTION,
            &content::MODERATION,
        ] {
            let html = html(&civic_page(civic, "https://gov.flora-s.net").expect("page"));
            let body = html
                .split("<body>")
                .nth(1)
                .and_then(|rest| rest.split("</body>").next())
                .expect("body");
            assert!(!body.contains("flora-trellis-gov-login"), "{}", civic.path);
        }
    }

    #[test]
    fn civic_trellis_pages_carry_the_scope_and_block_classes_in_order() {
        for (civic, surface) in [
            (&content::OVERVIEW, "overview"),
            (&content::JOURNAL, "journal"),
            (&content::PROPOSALS, "proposals"),
            (&content::SORTITION, "sortition"),
            (&content::TREASURY, "treasury"),
            (&content::CIRCLES, "circles"),
            (&content::MODERATION, "moderation"),
        ] {
            let html = html(&civic_page(civic, "https://gov.flora-s.net").expect("page"));
            assert!(html.contains(&format!(
                "<main class=\"flora-page flora-trellis-gov-{surface} flora-trellis-gov-civic\" id=\"{}\" tabindex=\"-1\">",
                content::MAIN_ID
            )));
            assert!(html.contains(&format!(
                "<article class=\"flora-trellis-gov-{surface}-content\">"
            )));
            assert!(html.contains(&format!(
                "<h1 class=\"flora-page__title flora-trellis-gov-{surface}-title\">{}</h1>",
                civic.label
            )));

            let mut previous = html
                .find(&format!("flora-trellis-gov-{surface}-title"))
                .expect("title box");
            for index in 1..=civic.blocks.len() {
                let class = format!("flora-trellis-gov-{surface}-block{index}");
                let at = html
                    .find(&format!("class=\"{class}\""))
                    .unwrap_or_else(|| panic!("{}: missing {class}", civic.path));
                assert!(
                    previous < at,
                    "{}: {class} is out of reading order",
                    civic.path
                );
                previous = at;
            }
            assert!(
                !html.contains(&format!(
                    "flora-trellis-gov-{surface}-block{}",
                    civic.blocks.len() + 1
                )),
                "{}: declares more boxes than blocks",
                civic.path
            );
        }
        assert_eq!(content::trellis_surface(content::LOGIN_PATH), None);
        let login = html(
            &login_page(&LoginForm {
                form_id: "login",
                form_token: "token-1",
                csrf_token: "csrf-1",
                two_factor: false,
                error: None,
            })
            .expect("page"),
        );
        let body = login
            .split("<body>")
            .nth(1)
            .and_then(|rest| rest.split("</body>").next())
            .expect("body");
        assert!(
            !body.contains("flora-trellis-gov-civic"),
            "the auth screen is not a civic trellis page"
        );
    }

    #[test]
    fn constitution_uses_the_civic_block_boxes() {
        assert_eq!(
            content::trellis_surface(content::CONSTITUTION_PATH),
            Some("constitution")
        );
        let html =
            html(&civic_page(&content::CONSTITUTION, "https://gov.flora-s.net").expect("page"));
        assert!(html.contains(&format!(
            "<main class=\"flora-page flora-trellis-gov-constitution flora-trellis-gov-civic\" id=\"{}\" tabindex=\"-1\">",
            content::MAIN_ID
        )));
        assert!(
            !html.contains("flora-trellis-gov-constitution-scroll"),
            "the constitution declares no scroll wrapper"
        );

        let article = element_slice(&html, "article", "flora-trellis-gov-constitution-content");
        let open_end = article.find('>').expect("article opening tag") + 1;
        let inner = &article[open_end..article.len() - "</article>".len()];
        assert_eq!(
            top_level_tags(inner),
            ["h1", "p", "h2", "ul", "h2", "p", "ol", "h2", "p", "h2", "p"],
            "the article carries the title and the ten blocks as direct grid children"
        );
        for index in 1..=content::CONSTITUTION.blocks.len() {
            let class = format!("flora-trellis-gov-constitution-block{index}\"");
            assert!(
                inner.contains(&class),
                "missing direct block box: block{index}"
            );
        }
        for index in [3, 6] {
            let item = format!("flora-trellis-gov-constitution-block{index}_item");
            assert!(
                inner.contains(&item),
                "list block{index} rows carry the repeat template class"
            );
        }
        for block in content::CONSTITUTION.blocks {
            match block {
                Block::Paragraph(text) | Block::Heading(text) => {
                    assert!(inner.contains(text), "missing block text: {text}");
                }
                Block::Unordered(items) | Block::Ordered(items) => {
                    for item in *items {
                        assert!(inner.contains(item), "missing list item: {item}");
                    }
                }
            }
        }
    }

    #[test]
    fn list_blocks_emit_the_repeat_template_class_on_every_item() {
        let list = civic_block(
            &Block::Ordered(&["one", "two"]),
            "flora-trellis-gov-overview-block2",
            "flora-trellis-gov-overview-block2_item",
        )
        .expect("list block");
        assert_eq!(list.classes().len(), 1);
        assert_eq!(list.classes()[0], "flora-trellis-gov-overview-block2");
        let items: Vec<&Element> = list
            .children()
            .iter()
            .filter_map(|node| match node {
                RenderNode::Element(element) => Some(element),
                RenderNode::Text(_) => None,
            })
            .collect();
        assert_eq!(items.len(), 2);
        for item in items {
            assert_eq!(item.classes().len(), 1);
            assert_eq!(
                item.classes()[0],
                "flora-trellis-gov-overview-block2_item",
                "every list item carries the repeat template class"
            );
        }
    }
}
