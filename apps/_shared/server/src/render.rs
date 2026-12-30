#![forbid(unsafe_code)]
//! Server-side HTML renderer for shell-owned SSR pages (P5-1 / W7b1-ssr).
//!
//! Views build a host-neutral [`Page`]; this module owns the document skeleton,
//! escaping and response headers. Pages are script-free unless a view adds the
//! single external, SRI-pinned loader tag (P5-3 asset delivery); inline scripts
//! and styles remain impossible.

use axum::body::Body;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_LANGUAGE, CONTENT_SECURITY_POLICY, CONTENT_TYPE, REFERRER_POLICY, VARY,
    X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::Response;
use render_contracts::{HeadTagRef, Page, RenderNode, Tag, ViewRenderer};
use thiserror::Error;

use crate::csp::{self, CspError, PERMISSIONS_POLICY};
use crate::html::write_escaped;
use crate::policy::ShellPolicy;

/// Public pilot pages: short shared-cache lifetime, locale varies by header.
pub const PILOT_CACHE_CONTROL: &str = "public, max-age=60";
/// Signed-in pages: the body or chrome depends on the session cookie, so no
/// shared cache may store the response.
pub const PRIVATE_CACHE_CONTROL: &str = "private, no-store";
/// Error pages are not cacheable.
pub const ERROR_CACHE_CONTROL: &str = "no-store";
/// Public `Vary` for pages that only localize.
pub const LOCALE_VARY: &str = "Accept-Language";
/// `Vary` for pages whose chrome changes with the session cookie.
pub const COOKIE_VARY: &str = "Cookie, Accept-Language";

/// `Cross-Origin-Opener-Policy` a shell page is served with (ADR-10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenerPolicy {
    /// Every shell page: a cross-origin opener is severed from this document.
    SameOrigin,
    /// The `/messages` opener: a cross-origin popup opened here keeps its
    /// opener reference so the origin bridge can talk to it
    /// (`origin_bridge.md` §2). No other page may relax this.
    SameOriginAllowPopups,
}

impl OpenerPolicy {
    /// Header value of the policy.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SameOrigin => "same-origin",
            Self::SameOriginAllowPopups => "same-origin-allow-popups",
        }
    }
}

/// Origin-framing policy for a page that steps outside the shell baseline.
///
/// The `/messages` opener frames the messaging origin and opens it as a popup;
/// every other page keeps [`FramePolicy::none`].
#[derive(Debug, Clone, Copy)]
pub struct FramePolicy<'a> {
    /// Origins allowed in CSP `frame-src`; empty keeps `'none'`.
    pub frame_src: &'a [&'a str],
    /// COOP the page is served with.
    pub opener: OpenerPolicy,
    /// `Permissions-Policy` override; `None` keeps the baseline (no feature is
    /// delegated). The `/messages` opener names the framed messaging origin so
    /// the chat may ask for the microphone.
    pub permissions_policy: Option<&'a str>,
}

impl Default for FramePolicy<'_> {
    fn default() -> Self {
        Self::none()
    }
}

impl<'a> FramePolicy<'a> {
    /// Baseline: nothing is frameable and cross-origin openers are severed.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            frame_src: &[],
            opener: OpenerPolicy::SameOrigin,
            permissions_policy: None,
        }
    }
}

/// Per-shell override CSS appended after [`PAGE_CSS`]; each shell owns one
/// `page_css/*.css` file so concurrent shell work does not edit `PAGE_CSS`.
const CHROME_CSS: &str = include_str!("page_css/chrome.css");
const FEED_CSS: &str = include_str!("page_css/feed.css");
const COMPOSE_CSS: &str = include_str!("page_css/compose.css");
const PROFILE_CSS: &str = include_str!("page_css/profile.css");
const PROFILE_PUBLIC_CSS: &str = include_str!("page_css/profile_public.css");
const PEOPLE_CSS: &str = include_str!("page_css/people.css");
const NOTIFICATIONS_CSS: &str = include_str!("page_css/notifications.css");
const COMMUNITIES_CSS: &str = include_str!("page_css/communities.css");
const COMMUNITY_CSS: &str = include_str!("page_css/community.css");
const COMMUNITY_SETTINGS_CSS: &str = include_str!("page_css/community_settings.css");
const MUSIC_HUB_CSS: &str = include_str!("page_css/music_hub.css");
const MUSIC_DETAIL_CSS: &str = include_str!("page_css/music_detail.css");
const SETTINGS_CSS: &str = include_str!("page_css/settings.css");
const MESSAGES_CSS: &str = include_str!("page_css/messages.css");
const OPENER_CSS: &str = include_str!("page_css/opener.css");
const LOGIN_CSS: &str = include_str!("page_css/login.css");
const PUBLIC_CSS: &str = include_str!("page_css/public.css");

/// Overrides for the shell rendered in `body_html`. `chrome.css` ships on
/// every page; each shell CSS only on its own routes so a page does not carry
/// the other shells' overrides (and stays well below the inline CSS budget).
fn page_overrides(body_html: &str) -> String {
    let has = |needle: &str| body_html.contains(needle);
    let mut css = String::from(CHROME_CSS);
    if has("flora-trellis-web-feed_compose") || has("flora-trellis-web-compose") {
        css.push_str(COMPOSE_CSS);
    } else if has("flora-trellis-web-feed") {
        css.push_str(FEED_CSS);
    }
    if has("flora-trellis-web-profile_username") {
        css.push_str(PROFILE_PUBLIC_CSS);
    } else if has("flora-trellis-web-profile\"") || has("flora-trellis-web-profile ") {
        css.push_str(PROFILE_CSS);
    }
    if has("flora-trellis-web-people") {
        css.push_str(PEOPLE_CSS);
    }
    if has("flora-trellis-web-notifications") {
        css.push_str(NOTIFICATIONS_CSS);
    }
    if has("flora-trellis-web-communities") {
        css.push_str(COMMUNITIES_CSS);
    }
    if has("flora-trellis-web-community_settings") {
        css.push_str(COMMUNITY_SETTINGS_CSS);
    } else if has("flora-trellis-web-community\"") || has("flora-trellis-web-community ") {
        css.push_str(COMMUNITY_CSS);
    }
    if has("flora-trellis-web-music_genre")
        || has("flora-trellis-web-music_subgenre")
        || has("flora-trellis-web-music\"")
        || has("flora-trellis-web-music ")
    {
        css.push_str(MUSIC_HUB_CSS);
    }
    if has("flora-trellis-web-music_artist") || has("flora-trellis-web-music_playlist") {
        css.push_str(MUSIC_DETAIL_CSS);
    }
    if has("flora-trellis-web-settings") {
        css.push_str(SETTINGS_CSS);
    }
    if has("flora-page--chat") || has("flora-trellis-web-messages") {
        css.push_str(MESSAGES_CSS);
    }
    if has("flora-page--opener") {
        css.push_str(OPENER_CSS);
    }
    if has("flora-trellis-web-login") {
        css.push_str(LOGIN_CSS);
    }
    if has("flora-trellis-web-rules") || has("flora-trellis-web-download") {
        css.push_str(PUBLIC_CSS);
    }
    css
}

/// Mirrors Next's `MonoTextLayer` statically: the client layer marks the parent
/// of every text node (and form fields) with `data-flora-mono-text`, which
/// switches ClearType for a grayscale layer and trims the variable axis to the
/// dark-theme weight. The same declarations on leaf text parents, form fields
/// and mixed text+icon controls keep shell and messaging-origin pages byte-for-
/// byte identical without shipping a script on SSR-only routes.
const MONO_TEXT_CSS: &str = r#"
:is(h1,h2,h3,h4,h5,h6,p,span,a,button,label,strong,em,b,i,small,time,th,td,dt,dd,legend,caption,summary,figcaption,blockquote,code,pre,kbd,samp,output,address,cite,q,mark,abbr,del,ins,sub,sup,s,u):not(:has(*)):not(:empty),
:is(input,textarea,select,option):not([data-flora-mono-plain]),
.flora-download__cta,
.composeClearAllBtn,
.flora-profile__stat,
.flora-notifications__clearBtn,
.flora-page__empty,
.flora-community__members {
  filter: blur(0);
  font-variation-settings: "wght" 245;
}
"#;

fn all_page_overrides() -> String {
    let mut css = page_overrides("");
    for extra in [
        FEED_CSS,
        COMPOSE_CSS,
        PROFILE_CSS,
        PROFILE_PUBLIC_CSS,
        PEOPLE_CSS,
        NOTIFICATIONS_CSS,
        COMMUNITIES_CSS,
        COMMUNITY_CSS,
        COMMUNITY_SETTINGS_CSS,
        MUSIC_HUB_CSS,
        MUSIC_DETAIL_CSS,
        SETTINGS_CSS,
        MESSAGES_CSS,
        OPENER_CSS,
        LOGIN_CSS,
        PUBLIC_CSS,
    ] {
        css.push_str(extra);
    }
    css
}

/// Stylesheet for shell-owned pages: generated tokens, trellis classes,
/// component CSS, layout and every shell override (token/parity checks).
#[must_use]
pub fn stylesheet() -> String {
    format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        flora_tokens::TOKENS_CSS,
        flora_tokens::TRELLIS_CSS,
        flora_ui::COMPONENT_CSS,
        PAGE_CSS,
        all_page_overrides(),
        MONO_TEXT_CSS
    )
}

fn stylesheet_for_body(body_html: &str) -> Result<String, RenderError> {
    let base = base_stylesheet()?;
    let overrides = page_overrides(body_html);
    if stylesheet_contains_forbidden(&overrides) {
        return Err(RenderError::UnsafeStylesheet);
    }
    let mut stylesheet =
        String::with_capacity(base.len() + overrides.len() + 1 + MONO_TEXT_CSS.len());
    stylesheet.push_str(base);
    stylesheet.push_str(&overrides);
    stylesheet.push('\n');
    stylesheet.push_str(MONO_TEXT_CSS);
    Ok(stylesheet)
}

/// Static stylesheet prefix (tokens, trellis, components, page CSS and mono
/// text) validated once; per-page overrides are validated cheaply per render.
fn base_stylesheet() -> Result<&'static str, RenderError> {
    static BASE: std::sync::OnceLock<Result<String, ()>> = std::sync::OnceLock::new();
    let entry = BASE.get_or_init(|| {
        let base = format!(
            "{}\n{}\n{}\n{}\n",
            flora_tokens::TOKENS_CSS,
            flora_tokens::TRELLIS_CSS,
            flora_ui::COMPONENT_CSS,
            PAGE_CSS
        );
        if stylesheet_contains_forbidden(&base) || stylesheet_contains_forbidden(MONO_TEXT_CSS) {
            Err(())
        } else {
            Ok(base)
        }
    });
    entry
        .as_ref()
        .map(String::as_str)
        .map_err(|()| RenderError::UnsafeStylesheet)
}

fn stylesheet_contains_forbidden(css: &str) -> bool {
    contains_ascii_case_insensitive(css.as_bytes(), b"</style")
        || contains_ascii_case_insensitive(css.as_bytes(), b"<!--")
}

fn contains_ascii_case_insensitive(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack.len() >= needle.len()
        && haystack
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle))
}

/// Renderer failure.
#[derive(Debug, Error)]
pub enum RenderError {
    /// CSP nonce/report-group validation failed.
    #[error(transparent)]
    Csp(#[from] CspError),
    /// The platform RNG failed to produce a nonce.
    #[error("csp nonce generation failed")]
    Nonce,
    /// A stylesheet must not be able to close the `<style>` element.
    #[error("stylesheet contains forbidden markup")]
    UnsafeStylesheet,
    /// The app-rendered body carries executable markup.
    #[error("body contains forbidden markup")]
    UnsafeBody,
}

/// Renders [`Page`] trees into a complete HTML document.
pub struct HtmlRenderer {
    nonce: String,
    stylesheet: String,
}

impl HtmlRenderer {
    /// Builds a renderer around a validated CSP nonce and a trusted stylesheet.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::Csp`] for a malformed nonce and
    /// [`RenderError::UnsafeStylesheet`] when the stylesheet can escape its
    /// `<style>` element.
    pub fn new(
        nonce: impl Into<String>,
        stylesheet: impl Into<String>,
    ) -> Result<Self, RenderError> {
        let nonce = nonce.into();
        csp::content_security_policy(&nonce, None)?;
        let stylesheet = stylesheet.into();
        if stylesheet_contains_forbidden(&stylesheet) {
            return Err(RenderError::UnsafeStylesheet);
        }
        Ok(Self { nonce, stylesheet })
    }

    /// Builds a renderer from a stylesheet the caller already validated
    /// (static base validated once + per-render overrides scanned).
    fn from_validated_stylesheet(
        nonce: impl Into<String>,
        stylesheet: String,
    ) -> Result<Self, RenderError> {
        let nonce = nonce.into();
        csp::content_security_policy(&nonce, None)?;
        Ok(Self { nonce, stylesheet })
    }

    /// Nonce embedded in the rendered `<style>` element.
    #[must_use]
    pub fn nonce(&self) -> &str {
        &self.nonce
    }

    /// Renders a document around an app-rendered `<body>`.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::UnsafeBody`] when the body contains executable
    /// markup; the body is otherwise injected as the exact hydration target.
    pub fn render_body(&self, page: &Page, body_html: &str) -> Result<String, RenderError> {
        check_body(body_html)?;
        Ok(render_document(
            page,
            body_html,
            &self.nonce,
            &self.stylesheet,
        ))
    }
}

impl ViewRenderer for HtmlRenderer {
    type Output = String;
    type Error = RenderError;

    fn render(&mut self, page: &Page) -> Result<Self::Output, Self::Error> {
        Ok(render_document(
            page,
            &render_body(page),
            &self.nonce,
            &self.stylesheet,
        ))
    }
}

/// Renders a complete document whose body is already produced by the app view.
///
/// The hydration contract test uses this seam to compare the served body with
/// the Leptos body; production goes through [`render_response_with_body`].
///
/// # Errors
///
/// Returns [`RenderError`] for a malformed nonce, an unsafe stylesheet or an
/// unsafe body.
pub fn render_document_with_body(
    page: &Page,
    body_html: &str,
    nonce: &str,
    stylesheet: &str,
) -> Result<String, RenderError> {
    let renderer = HtmlRenderer::new(nonce.to_string(), stylesheet.to_string())?;
    renderer.render_body(page, body_html)
}

/// Renders a `200` pilot page with the public cache policy.
///
/// # Errors
///
/// Returns [`RenderError`] when the nonce or CSP cannot be built.
pub fn render_response(page: &Page, policy: &ShellPolicy) -> Result<Response, RenderError> {
    let body = render_body(page);
    render_response_with_body(page, &body, policy, StatusCode::OK)
}

/// Renders an error page with `no-store`.
///
/// # Errors
///
/// Returns [`RenderError`] when the nonce or CSP cannot be built.
pub fn render_error_response(
    page: &Page,
    policy: &ShellPolicy,
    status: StatusCode,
) -> Result<Response, RenderError> {
    let body = render_body(page);
    render_response_with_body(page, &body, policy, status)
}

/// Renders a page whose body was produced by the app's Leptos view.
///
/// This is the P5-3 hydrated path: the document skeleton, head and headers stay
/// shell-owned, while the body is exactly the render the client entry adopts.
/// A second body renderer would break the hydration cursor, so the body is
/// injected verbatim and only executable markup is rejected.
///
/// # Errors
///
/// Returns [`RenderError`] when the nonce or CSP cannot be built or the body
/// carries `<script>`/`<style>`/comment markup.
pub fn render_response_with_body(
    page: &Page,
    body_html: &str,
    policy: &ShellPolicy,
    status: StatusCode,
) -> Result<Response, RenderError> {
    let cache_control = if status == StatusCode::OK {
        PILOT_CACHE_CONTROL
    } else {
        ERROR_CACHE_CONTROL
    };
    render_response_with(
        page,
        body_html,
        policy,
        status,
        cache_control,
        LOCALE_VARY,
        FramePolicy::none(),
    )
}

/// Renders a page with an explicit cache policy and `Vary` list.
///
/// Session-aware pages use [`PRIVATE_CACHE_CONTROL`] and [`COOKIE_VARY`]: the
/// chrome (and the body on a data route) differs per signed-in user, so a
/// shared cache must not reuse the document.
///
/// # Errors
///
/// Returns [`RenderError`] when the nonce or CSP cannot be built or the body
/// carries `<script>`/`<style>`/comment markup.
pub fn render_response_with_body_and_cache(
    page: &Page,
    body_html: &str,
    policy: &ShellPolicy,
    status: StatusCode,
    cache_control: &str,
    vary: &str,
) -> Result<Response, RenderError> {
    render_response_with(
        page,
        body_html,
        policy,
        status,
        cache_control,
        vary,
        FramePolicy::none(),
    )
}

/// Renders a page that may frame an explicit origin (the shell `/messages`
/// opener frames the messaging origin and opens it as a popup). Every other
/// CSP directive stays at the baseline, so the framed page is not a relaxed
/// CSP; the opener policy is explicit instead of the shell default.
///
/// # Errors
///
/// Returns [`RenderError`] when the nonce or CSP cannot be built or the body
/// carries `<script>`/`<style>`/comment markup.
pub fn render_response_with_body_cache_and_frames(
    page: &Page,
    body_html: &str,
    policy: &ShellPolicy,
    status: StatusCode,
    cache_control: &str,
    vary: &str,
    frames: FramePolicy<'_>,
) -> Result<Response, RenderError> {
    render_response_with(page, body_html, policy, status, cache_control, vary, frames)
}

fn render_response_with(
    page: &Page,
    body_html: &str,
    policy: &ShellPolicy,
    status: StatusCode,
    cache_control: &str,
    vary: &str,
    frames: FramePolicy<'_>,
) -> Result<Response, RenderError> {
    let nonce = csp::nonce().map_err(|_| RenderError::Nonce)?;
    let renderer =
        HtmlRenderer::from_validated_stylesheet(nonce.clone(), stylesheet_for_body(body_html)?)?;
    let html = renderer.render_body(page, body_html)?;
    let csp = csp::content_security_policy_with_frames(
        &nonce,
        policy.csp_report_to.as_deref(),
        frames.frame_src,
    )?;

    let mut response = Response::new(Body::from(html));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    insert(headers, CONTENT_TYPE, "text/html; charset=utf-8");
    insert(headers, CONTENT_SECURITY_POLICY, &csp);
    insert(headers, CACHE_CONTROL, cache_control);
    insert(headers, VARY, vary);
    insert(headers, CONTENT_LANGUAGE, page.lang());
    insert(
        headers,
        HeaderName::from_static("permissions-policy"),
        frames.permissions_policy.unwrap_or(PERMISSIONS_POLICY),
    );
    insert(headers, REFERRER_POLICY, csp::REFERRER_POLICY);
    insert(headers, X_CONTENT_TYPE_OPTIONS, "nosniff");
    insert(
        headers,
        HeaderName::from_static("cross-origin-opener-policy"),
        frames.opener.as_str(),
    );
    Ok(response)
}

fn insert(headers: &mut HeaderMap, name: HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        headers.insert(name, value);
    }
}

fn render_document(page: &Page, body_html: &str, nonce: &str, stylesheet: &str) -> String {
    let mut html = String::with_capacity(1024 + stylesheet.len() + body_html.len());
    html.push_str("<!DOCTYPE html>\n<html lang=\"");
    write_escaped(&mut html, page.lang());
    html.push_str("\" dir=\"");
    html.push_str(page.dir().as_str());
    html.push_str("\">\n<head>\n<meta charset=\"utf-8\">\n");
    html.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    html.push_str("<title>");
    write_escaped(&mut html, page.title());
    html.push_str("</title>\n");
    for tag in page.head() {
        render_head_tag(&mut html, tag.tag());
    }
    html.push_str("<style nonce=\"");
    write_escaped(&mut html, nonce);
    html.push_str("\">\n");
    html.push_str(stylesheet);
    // No whitespace between `<body>` and the app body: the hydration cursor
    // starts at the first body child and must find the first view element.
    html.push_str("\n</style>\n</head>\n<body>");
    html.push_str(body_html);
    html.push_str("</body>\n</html>\n");
    html
}

/// App bodies come from the same Leptos view the client adopts; executable
/// markup or comments there would bypass the renderer's guarantees.
fn check_body(body_html: &str) -> Result<(), RenderError> {
    let bytes = body_html.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        let Some(relative) = bytes[index..].iter().position(|byte| *byte == b'<') else {
            break;
        };
        let start = index + relative;
        let rest = &bytes[start..];
        if rest.starts_with(b"<!--")
            || starts_with_ignore_ascii_case(&rest[1..], b"script")
            || starts_with_ignore_ascii_case(&rest[1..], b"style")
        {
            return Err(RenderError::UnsafeBody);
        }
        index = start + 1;
    }
    Ok(())
}

fn starts_with_ignore_ascii_case(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.len() >= needle.len() && haystack[..needle.len()].eq_ignore_ascii_case(needle)
}

fn render_body(page: &Page) -> String {
    let mut body = String::with_capacity(256);
    for node in page.body() {
        render_node(&mut body, node);
    }
    body
}

fn render_head_tag(html: &mut String, tag: HeadTagRef<'_>) {
    match tag {
        HeadTagRef::MetaName { name, content } => {
            html.push_str("<meta name=\"");
            write_escaped(html, name);
            html.push_str("\" content=\"");
            write_escaped(html, content);
            html.push_str("\">\n");
        }
        HeadTagRef::MetaProperty { property, content } => {
            html.push_str("<meta property=\"");
            write_escaped(html, property);
            html.push_str("\" content=\"");
            write_escaped(html, content);
            html.push_str("\">\n");
        }
        HeadTagRef::Link {
            rel,
            href,
            hreflang,
        } => {
            html.push_str("<link rel=\"");
            write_escaped(html, rel);
            html.push_str("\" href=\"");
            write_escaped(html, href);
            html.push('"');
            if let Some(hreflang) = hreflang {
                html.push_str(" hreflang=\"");
                write_escaped(html, hreflang);
                html.push('"');
            }
            html.push_str(">\n");
        }
        HeadTagRef::Script {
            src,
            integrity,
            data,
        } => {
            // External, deferred and SRI-pinned: the document never carries an
            // inline script, so `script-src 'self'` plus `integrity` is enough.
            html.push_str("<script src=\"");
            write_escaped(html, src);
            html.push_str("\" integrity=\"");
            write_escaped(html, integrity);
            html.push('"');
            for (name, value) in data {
                html.push(' ');
                html.push_str(name);
                html.push_str("=\"");
                write_escaped(html, value);
                html.push('"');
            }
            html.push_str(" defer></script>\n");
        }
    }
}

fn render_node(html: &mut String, node: &RenderNode) {
    match node {
        RenderNode::Text(text) => write_escaped(html, text),
        RenderNode::Element(element) => {
            let tag = element.tag();
            html.push('<');
            html.push_str(tag.as_str());
            if !element.classes().is_empty() {
                html.push_str(" class=\"");
                for (index, class) in element.classes().iter().enumerate() {
                    if index > 0 {
                        html.push(' ');
                    }
                    write_escaped(html, class);
                }
                html.push('"');
            }
            for (name, value) in element.attrs() {
                html.push(' ');
                html.push_str(name);
                html.push_str("=\"");
                write_escaped(html, value);
                html.push('"');
            }
            if let Some(node_id) = element.node_id() {
                html.push_str(" data-flora-id=\"");
                write_escaped(html, &node_id.dom_attr());
                html.push('"');
            }
            html.push('>');
            if is_void(tag) {
                return;
            }
            for child in element.children() {
                render_node(html, child);
            }
            html.push_str("</");
            html.push_str(tag.as_str());
            html.push('>');
        }
    }
}

const fn is_void(tag: Tag) -> bool {
    matches!(tag, Tag::Image | Tag::Input)
}

/// Layout CSS for shell-owned pages; consumes generated tokens only.
pub const PAGE_CSS: &str = r#"
/* Manrope variable font from the Next build (same-origin /_next/static/media). */
@font-face { font-family: manrope; src: url(/_next/static/media/fedf4c9280b16369-s.p.woff2) format("woff2"); font-display: swap; font-weight: 200 800; font-style: normal; }
@font-face { font-family: manrope; src: url(/_next/static/media/f5cc761075de5e43-s.p.woff2) format("woff2"); font-display: swap; font-weight: 200 800; font-style: normal; }
@font-face { font-family: manrope; src: url(/_next/static/media/2ffcac4f26fda28c-s.p.woff2) format("woff2"); font-display: swap; font-weight: 200 800; font-style: normal; }
@font-face { font-family: manrope; src: url(/_next/static/media/d199036473b62475-s.p.woff2) format("woff2"); font-display: swap; font-weight: 200 800; font-style: normal; }
@font-face { font-family: "manrope Fallback"; src: local("Arial"); ascent-override: 106.60%; descent-override: 30.00%; line-gap-override: 0.00%; size-adjust: 100.00%; }

/* Web grid template ladder (design/flora_grid.md): same s as the Next shell at
   the same viewport, without JS. Largest s in 0.6..2 whose 128x63 canvas fits. */
:root {
  color-scheme: dark;
  --flora-grid-s: 0.6;
  --flora-grid-step: 9px;
  --flora-grid-step-fine: 3px;
  --flora-sPx-2: max(1px, calc(1px * round(2 * var(--flora-grid-s))));
  --flora-sPx-3: max(1px, calc(1px * round(3 * var(--flora-grid-s))));
  --flora-sPx-4: max(1px, calc(1px * round(4 * var(--flora-grid-s))));
  --flora-sPx-6: max(1px, calc(1px * round(6 * var(--flora-grid-s))));
  --flora-sPx-7: max(1px, calc(1px * round(7 * var(--flora-grid-s))));
  --flora-sPx-8: max(1px, calc(1px * round(8 * var(--flora-grid-s))));
  --flora-sPx-10: max(1px, calc(1px * round(10 * var(--flora-grid-s))));
  --flora-sPx-11: max(1px, calc(1px * round(11 * var(--flora-grid-s))));
  --flora-sPx-12: max(1px, calc(1px * round(12 * var(--flora-grid-s))));
  --flora-sPx-13: max(1px, calc(1px * round(13 * var(--flora-grid-s))));
  --flora-sPx-14: max(1px, calc(1px * round(14 * var(--flora-grid-s))));
  --flora-sPx-15: max(1px, calc(1px * round(15 * var(--flora-grid-s))));
  --flora-sPx-16: max(1px, calc(1px * round(16 * var(--flora-grid-s))));
  --flora-sPx-17: max(1px, calc(1px * round(17 * var(--flora-grid-s))));
  --flora-sPx-18: max(1px, calc(1px * round(18 * var(--flora-grid-s))));
  --flora-sPx-20: max(1px, calc(1px * round(20 * var(--flora-grid-s))));
  --flora-sPx-22: max(1px, calc(1px * round(22 * var(--flora-grid-s))));
  --flora-sPx-24: max(1px, calc(1px * round(24 * var(--flora-grid-s))));
}
@media (min-width: 1440px) and (min-height: 756px) {
  :root { --flora-grid-s: 0.8; --flora-grid-step: 12px; --flora-grid-step-fine: 4px; }
}
@media (min-width: 1800px) and (min-height: 945px) {
  :root { --flora-grid-s: 1; --flora-grid-step: 15px; --flora-grid-step-fine: 5px; }
}
@media (min-width: 2160px) and (min-height: 1134px) {
  :root { --flora-grid-s: 1.2; --flora-grid-step: 18px; --flora-grid-step-fine: 6px; }
}
@media (min-width: 2520px) and (min-height: 1323px) {
  :root { --flora-grid-s: 1.4; --flora-grid-step: 21px; --flora-grid-step-fine: 7px; }
}
@media (min-width: 2880px) and (min-height: 1512px) {
  :root { --flora-grid-s: 1.6; --flora-grid-step: 24px; --flora-grid-step-fine: 8px; }
}
@media (min-width: 3240px) and (min-height: 1701px) {
  :root { --flora-grid-s: 1.8; --flora-grid-step: 27px; --flora-grid-step-fine: 9px; }
}
@media (min-width: 3600px) and (min-height: 1890px) {
  :root { --flora-grid-s: 2; --flora-grid-step: 30px; --flora-grid-step-fine: 10px; }
}

*,
*::before,
*::after {
  box-sizing: border-box;
  font-weight: 300 !important;
}

html,
body {
  margin: 0;
  min-height: 100%;
  background: var(--flora-bg);
}

html {
  font-size: max(1px, var(--flora-sPx-16));
  font-family: manrope, "manrope Fallback";
  -webkit-font-smoothing: antialiased;
  text-rendering: optimizeLegibility;
  font-synthesis: none;
}

body {
  font-family: inherit;
  font-size: max(1px, var(--flora-sPx-15));
  font-weight: 300;
}

button,
input,
textarea,
select,
option {
  font-family: manrope, "manrope Fallback" !important;
  font-style: normal !important;
}

[data-flora-mono-text] {
  filter: blur(0);
  font-variation-settings: "wght" 245;
}

.flora-type-15 {
  font-family: manrope, "manrope Fallback", system-ui, sans-serif;
  font-weight: 300;
  font-size: max(1px, var(--flora-sPx-15));
  letter-spacing: calc(0.45px * var(--flora-grid-s));
}

.flora-type-16 {
  font-family: manrope, "manrope Fallback", system-ui, sans-serif;
  font-weight: 300;
  font-size: max(1px, var(--flora-sPx-16));
  letter-spacing: calc(0.48px * var(--flora-grid-s));
}

a { color: var(--flora-accent); text-decoration: underline; text-underline-offset: var(--flora-sPx-3); }
a:hover { color: var(--flora-white-template); }
:focus-visible { outline: 2px solid var(--flora-white-template); outline-offset: 2px; }
#flora-main:focus { outline: none; }
.flora-skip-link {
  position: absolute;
  inset-inline-start: -9999px;
  top: 0;
  z-index: 10;
  padding: var(--flora-grid-step-fine) var(--flora-grid-step);
  background: var(--flora-bg);
  color: var(--flora-white-template);
}
.flora-skip-link:focus { inset-inline-start: 0; }
/* Shell chrome: sticky 73-column bar on the 128-column frame, matching the
   Next PublicSiteHeader geometry; nav links carry the dashboard type ramp. */
.flora-site-header {
  position: sticky;
  top: 0;
  z-index: 10;
  border-block-end: 1px solid color-mix(in srgb, var(--flora-gray) 14%, var(--flora-bg) 86%);
  background: var(--flora-bg);
  box-sizing: border-box;
  padding-top: calc(2 * var(--flora-grid-step));
  padding-bottom: calc(2 * var(--flora-grid-step));
}
.flora-site-header__inner,
.flora-site-footer__inner {
  width: min(calc(73 * var(--flora-grid-step)), 100%);
  margin-inline-start: max(0px, calc((100% - 72 * var(--flora-grid-step)) / 2));
  margin-inline-end: auto;
  padding-inline: calc(2 * var(--flora-grid-step));
  box-sizing: border-box;
}
.flora-site-header__inner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: calc(2 * var(--flora-grid-step));
  min-height: calc(2 * var(--flora-grid-step));
}
.flora-site-header:not(:has(.flora-site-header__inner)) {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--flora-grid-step);
  padding-inline: calc(2 * var(--flora-grid-step));
}
@media (max-width: 720px) {
  .flora-site-header__inner,
  .flora-site-footer__inner { padding-inline: var(--flora-grid-step); }
  .flora-page { padding-inline: var(--flora-grid-step); }
}
.flora-site-header__start {
  display: flex;
  align-items: center;
  gap: calc(2 * var(--flora-grid-step));
  min-width: 0;
}
.flora-brand {
  display: inline-flex;
  align-items: center;
  gap: var(--flora-grid-step);
  color: var(--flora-accent);
  text-decoration: none;
  letter-spacing: calc(var(--flora-grid-step-fine) - 1px);
  font-weight: 300;
  font-size: max(1px, var(--flora-sPx-17));
  min-height: calc(2 * var(--flora-grid-step));
}
.flora-brand:hover { color: var(--flora-gray-hover); }
.flora-brand__text { line-height: 1; text-transform: uppercase; }
.flora-logo-mark {
  width: calc(2 * var(--flora-grid-step));
  height: calc(2 * var(--flora-grid-step));
  border-radius: var(--flora-sPx-10);
  overflow: hidden;
  display: block;
  flex-shrink: 0;
  color: var(--flora-accent);
  background: color-mix(in srgb, var(--flora-accent) 20%, transparent);
}
.flora-logo-mark__glyph {
  width: 100%;
  height: 100%;
  display: block;
  background-color: currentColor;
  -webkit-mask: url("/logo-mark.svg") center / contain no-repeat;
  mask: url("/logo-mark.svg") center / contain no-repeat;
  -webkit-mask-mode: alpha;
  mask-mode: alpha;
}
.flora-site-nav { display: flex; align-items: center; min-width: 0; }
.flora-site-header--public .flora-site-nav { display: none; }
.flora-nav-list li { display: flex; align-items: center; }
.flora-nav-list {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: calc(var(--flora-grid-step) - var(--flora-grid-step-fine));
  margin: 0;
  padding: 0;
  list-style: none;
}
.flora-nav-link {
  display: inline-flex;
  align-items: center;
  gap: calc(var(--flora-grid-step) - var(--flora-grid-step-fine));
  height: calc(2 * var(--flora-grid-step));
  padding: 0 calc(var(--flora-grid-step) - var(--flora-grid-step-fine));
  border-radius: 999px;
  color: var(--flora-white-template);
  font-size: max(1px, var(--flora-sPx-16));
  letter-spacing: calc(0.48px * var(--flora-grid-s));
  text-decoration: none;
  white-space: nowrap;
}
.flora-nav-icon {
  width: var(--flora-sPx-22);
  height: var(--flora-sPx-22);
  min-width: var(--flora-sPx-22);
  min-height: var(--flora-sPx-22);
  flex-shrink: 0;
}
.flora-nav-text { line-height: 1; }
.flora-nav-link:hover { color: var(--flora-accent); }
.flora-nav-link[aria-current="page"] { color: var(--flora-accent); }
.flora-page {
  box-sizing: border-box;
  max-width: min(calc(73 * var(--flora-grid-step)), 100%);
  margin-inline-start: max(0px, calc((100% - 72 * var(--flora-grid-step)) / 2));
  margin-inline-end: auto;
  padding: calc(3 * var(--flora-grid-step)) calc(2 * var(--flora-grid-step)) calc(5 * var(--flora-grid-step));
}
.flora-page__title { font-size: max(1px, calc(1px * round(36 * var(--flora-grid-s)))); line-height: 1.2; letter-spacing: calc(0.2px * var(--flora-grid-s)); margin-block: 0 var(--flora-grid-step); }
.flora-page__intro { margin-block: 0 var(--flora-grid-step); color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-16)); line-height: 1.7; }
.flora-ui-form { max-width: calc(48 * var(--flora-grid-step)); }
.flora-form__error { margin: 0 0 var(--flora-grid-step); color: var(--flora-signal); }
.flora-form__notice { margin: 0 0 var(--flora-grid-step); color: var(--flora-white-template); }
.flora-settings__section { margin-block-end: calc(2 * var(--flora-grid-step)); }
.flora-settings__section > h3 { margin-block: 0 var(--flora-grid-step-fine); }
.flora-settings__secret { overflow-wrap: anywhere; }
.flora-feed__list, .flora-profile__posts, .flora-people__list {
  display: flex;
  flex-direction: column;
  gap: var(--flora-grid-step);
  margin: 0;
  padding: 0;
  list-style: none;
}
/* Client trellis pilot: /feed scopes the generated web-feed box classes. */
.flora-page.flora-trellis-web-feed { display: flex; flex-direction: column; align-items: center; gap: var(--flora-grid-step); max-inline-size: none; margin: 0; padding: var(--flora-grid-step); }
.flora-trellis-web-feed .flora-page__title,
.flora-trellis-web-feed .flora-page__intro,
.flora-trellis-web-feed .flora-profile__links,
.flora-trellis-web-feed .flora-pagination { margin: 0; overflow: hidden; }
.flora-trellis-web-feed .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-web-feed .flora-page__title,
.flora-trellis-web-feed .flora-page__intro,
.flora-trellis-web-feed .flora-profile__links,
.flora-trellis-web-feed .flora-feed__list,
.flora-trellis-web-feed .flora-pagination { inline-size: min(100%, calc(54 * var(--flora-grid-step))); max-inline-size: 100%; margin-inline: auto; }
.flora-trellis-web-feed .flora-profile__links a { color: var(--flora-accent); }
.flora-trellis-web-feed .flora-feed__list { display: flex; flex-direction: column; gap: 0; margin-block: 0; padding: 0; list-style: none; }
.flora-trellis-web-feed .flora-feed__list > li { overflow: visible; }
/* Next feed card: avatar column + header/body, full-width divider below. */
.flora-trellis-web-feed .flora-trellis-web-feed-post { display: grid; grid-template-columns: calc(3 * var(--flora-grid-step)) minmax(0, 1fr); grid-template-rows: auto auto; grid-template-areas: "post-avatar post-head" ". post-body"; column-gap: calc(var(--flora-grid-step) + var(--flora-grid-step-fine)); row-gap: var(--flora-grid-step-fine); align-items: start; box-sizing: border-box; inline-size: 100%; margin: 0; padding: calc(2 * var(--flora-grid-step)) calc(3 * var(--flora-grid-step)) calc(2 * var(--flora-grid-step) + var(--flora-sPx-2)) var(--flora-grid-step); }
.flora-trellis-web-feed .flora-trellis-web-feed-post:first-child { padding-block-start: var(--flora-grid-step); }
.flora-trellis-web-feed .flora-trellis-web-feed-post:not(:first-child) { padding-block-start: calc(2 * var(--flora-grid-step) - 2 * var(--flora-grid-step-fine)); }
.flora-trellis-web-feed .flora-trellis-web-feed-post:not(:last-child) { background-image: linear-gradient(to right, #1e1e1f, #1e1e1f); background-size: 100% 1px; background-position: left calc(100% - (2 * var(--flora-grid-step-fine) - 1px)); background-repeat: no-repeat; }
.flora-parity-feed-avatar { grid-area: post-avatar; display: flex; align-items: center; justify-content: center; inline-size: calc(3 * var(--flora-grid-step)); block-size: calc(3 * var(--flora-grid-step)); min-inline-size: calc(3 * var(--flora-grid-step)); min-block-size: calc(3 * var(--flora-grid-step)); border-radius: 50%; background: var(--flora-accent-dark); color: var(--flora-accent); font-family: inherit; font-size: var(--flora-sPx-16); font-weight: 300; letter-spacing: 0.5px; line-height: 1; text-decoration: none; overflow: hidden; position: relative; flex-shrink: 0; }
.flora-parity-feed-avatar:hover { opacity: 0.9; }
.flora-parity-feed-avatar--blocked::after { content: ""; position: absolute; inset-inline-start: 50%; inset-block-start: 50%; inline-size: 141%; block-size: var(--flora-sPx-2); background: var(--flora-signal-solid); transform: translate(-50%, -50%) rotate(-45deg); pointer-events: none; }
.flora-parity-feed-avatar-initials { line-height: 1; }
.flora-parity-feed-avatar-image { position: absolute; inset: 0; display: block; inline-size: 100%; block-size: 100%; border-radius: 50%; object-fit: cover; }
.flora-parity-feed-head { grid-area: post-head; display: flex; align-items: flex-start; justify-content: space-between; gap: calc(2 * var(--flora-grid-step-fine)); min-inline-size: 0; margin-inline-start: calc(-1 * var(--flora-grid-step-fine)); padding-block-start: calc(2 * var(--flora-grid-step-fine)); }
.flora-parity-feed-meta { display: flex; flex-wrap: wrap; align-items: baseline; gap: var(--flora-grid-step-fine) calc(var(--flora-grid-step) - var(--flora-sPx-2)); min-inline-size: 0; }
.flora-parity-feed-meta-link { display: inline-flex; flex-wrap: wrap; align-items: baseline; gap: var(--flora-grid-step-fine) calc(var(--flora-grid-step) - var(--flora-sPx-2)); color: inherit; text-decoration: none; }
.flora-parity-feed-meta-link:hover { color: inherit; }
.flora-parity-feed-meta-link:hover .flora-parity-feed-author,
.flora-parity-feed-meta-link:hover .flora-parity-feed-handle { color: inherit; text-decoration: underline; text-underline-offset: var(--flora-sPx-2); }
.flora-parity-feed-author { position: relative; top: calc(-1 * var(--flora-grid-step-fine)); color: var(--flora-white-template); font-size: var(--flora-sPx-15); font-weight: 300; line-height: 1; }
.flora-parity-feed-handle { position: relative; top: calc(-1 * var(--flora-grid-step-fine)); color: var(--flora-gray); font-size: var(--flora-sPx-15); font-weight: 300; line-height: 1; }
.flora-parity-feed-more { margin-inline-start: auto; margin-inline-end: calc(-1 * var(--flora-grid-step) - var(--flora-grid-step-fine) - 1px); display: grid; place-items: center; box-sizing: border-box; min-inline-size: calc(2 * var(--flora-grid-step-fine) + var(--flora-sPx-18)); min-block-size: calc(2 * var(--flora-grid-step-fine) + var(--flora-sPx-18)); padding: var(--flora-grid-step-fine); border: none; border-radius: var(--flora-sPx-6); background: none; color: var(--flora-gray); line-height: 0; cursor: pointer; transform: translateY(calc(var(--flora-grid-step-fine) + var(--flora-sPx-3))); transition: color 0.2s ease, background-color 0.2s ease, transform 0.15s ease; }
.flora-parity-feed-more svg { inline-size: var(--flora-sPx-18); block-size: var(--flora-sPx-18); }
.flora-parity-feed-more:hover { color: rgba(221, 226, 232, 0.78); background: rgba(221, 226, 232, 0.08); }
.flora-parity-feed-more:active { transform: translateY(calc(var(--flora-grid-step-fine) + var(--flora-sPx-3))) scale(0.92); }
.flora-parity-feed-body { grid-area: post-body; min-inline-size: 0; margin-inline-start: calc(-1 * var(--flora-grid-step-fine)); margin-block-start: calc(-1 * var(--flora-grid-step-fine)); }
.flora-trellis-web-feed .flora-post__title { margin: 0 0 var(--flora-grid-step-fine); font-size: var(--flora-sPx-18); font-weight: 500; line-height: 1.4; }
.flora-parity-feed-content { margin: 0 0 var(--flora-grid-step); padding-block-start: var(--flora-grid-step-fine); color: var(--flora-white-template); font-size: var(--flora-sPx-15); font-weight: 300; line-height: 1.7; white-space: pre-wrap; word-break: break-word; }
.flora-parity-feed-media-slot { display: block; min-inline-size: 0; }
.flora-parity-feed-media { display: grid; grid-template-columns: repeat(12, minmax(0, 1fr)); grid-auto-flow: dense; grid-auto-rows: calc(7 * var(--flora-grid-step)); gap: var(--flora-grid-step-fine); margin-block: var(--flora-grid-step-fine) var(--flora-sPx-12); border-radius: var(--flora-sPx-12); overflow: hidden; inline-size: 100%; max-inline-size: min(100%, calc(48 * var(--flora-grid-step))); }
.flora-parity-feed-media[data-count="1"] { display: block; max-inline-size: 100%; border-radius: 0; overflow: visible; }
.flora-parity-feed-media-cell { position: relative; inline-size: 100%; max-inline-size: 100%; min-inline-size: 0; overflow: hidden; border-radius: var(--flora-sPx-10); background: rgba(221, 226, 232, 0.05); grid-column: span 4; }
.flora-parity-feed-media[data-count="1"] .flora-parity-feed-media-cell { display: inline-block; inline-size: auto; max-inline-size: 100%; border-radius: var(--flora-sPx-15); background: none; line-height: 0; overflow: hidden; }
.flora-parity-feed-image { display: block; inline-size: 100%; max-inline-size: 100%; block-size: 100%; object-fit: cover; object-position: center; border-radius: 0; }
.flora-parity-feed-media[data-count="1"] .flora-parity-feed-image { inline-size: auto; block-size: auto; max-inline-size: min(100%, calc(22 * var(--flora-grid-step))); max-block-size: calc(24 * var(--flora-grid-step)); object-fit: contain; border-radius: var(--flora-sPx-15); }
.flora-parity-feed-media[data-count="2"] .flora-parity-feed-media-cell { grid-column: span 6; grid-row: span 2; }
.flora-parity-feed-media[data-count="3"] .flora-parity-feed-media-cell:first-child { grid-column: span 8; grid-row: span 2; }
.flora-parity-feed-media[data-count="4"] .flora-parity-feed-media-cell { grid-column: span 6; }
.flora-parity-feed-media[data-count="5"] .flora-parity-feed-media-cell:nth-child(-n + 2),
.flora-parity-feed-media[data-count="7"] .flora-parity-feed-media-cell:nth-child(-n + 2),
.flora-parity-feed-media[data-count="8"] .flora-parity-feed-media-cell:nth-child(-n + 2),
.flora-parity-feed-media[data-count="10"] .flora-parity-feed-media-cell:nth-child(-n + 2) { grid-column: span 6; grid-row: span 2; }
.flora-parity-feed-media[data-count="7"] .flora-parity-feed-media-cell:nth-child(n + 6) { grid-column: span 6; }
.flora-parity-feed-media[data-count="10"] .flora-parity-feed-media-cell:nth-child(n + 3) { grid-column: span 3; }
.flora-parity-feed-video-wrap { inline-size: 100%; margin-block-start: calc(2 * var(--flora-grid-step-fine)); }
.flora-parity-feed-video { display: block; inline-size: 100%; max-inline-size: 100%; max-block-size: calc(24 * var(--flora-grid-step)); border-radius: calc(2 * var(--flora-grid-step-fine)); background: #000; }
.flora-parity-feed-video-placeholder { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: calc(2 * var(--flora-grid-step-fine)); inline-size: 100%; aspect-ratio: 16 / 9; max-block-size: calc(24 * var(--flora-grid-step)); border-radius: calc(2 * var(--flora-grid-step-fine)); border: 1px solid #1e1e1f; background: #171717; }
.flora-parity-feed-video-spinner { inline-size: calc(4 * var(--flora-grid-step-fine)); block-size: calc(4 * var(--flora-grid-step-fine)); border-radius: 50%; border: var(--flora-sPx-2) solid rgba(221, 226, 232, 0.3); border-top-color: var(--flora-accent); animation: flora-parity-feed-spin 0.9s linear infinite; }
.flora-parity-feed-video-label { color: var(--flora-gray); font-size: var(--flora-sPx-13); }
@keyframes flora-parity-feed-spin { to { transform: rotate(360deg); } }
.flora-parity-feed-bar { position: relative; display: flex; align-items: center; justify-content: space-between; gap: var(--flora-grid-step); inline-size: 100%; box-sizing: border-box; margin-block-start: calc(4 * var(--flora-grid-step-fine)); }
.flora-parity-feed-actions { display: block; position: relative; flex: 1; min-inline-size: 0; min-block-size: calc(var(--flora-grid-step) + 2 * var(--flora-grid-step-fine)); }
.flora-parity-feed-action { position: absolute; inset-block: 0; display: inline-flex; align-items: center; gap: var(--flora-grid-step-fine); padding: 0; margin: 0; border: none; background: none; color: var(--flora-gray); cursor: pointer; font-family: inherit; font-size: var(--flora-sPx-14); letter-spacing: calc(0.45px * var(--flora-grid-s)); line-height: normal; transition: color 0.15s ease; }
.flora-parity-feed-action:nth-child(1) { inset-inline-start: 0; }
.flora-parity-feed-action:nth-child(2) { inset-inline-start: calc(6 * var(--flora-grid-step)); }
.flora-parity-feed-action:nth-child(3) { inset-inline-start: calc(12 * var(--flora-grid-step)); }
.flora-parity-feed-action svg { position: absolute; inset-inline-start: 0; inset-block-start: 50%; transform: translateY(-50%); inline-size: var(--flora-sPx-18); block-size: var(--flora-sPx-18); }
.flora-parity-feed-action span { position: absolute; inset-inline-start: calc(2 * var(--flora-grid-step)); inset-block-start: 50%; transform: translateY(-50%); white-space: nowrap; }
.flora-parity-feed-action:hover { color: color-mix(in srgb, var(--flora-accent) 10%, rgba(221, 226, 232, 0.76)); }
.flora-parity-feed-action--liked { color: color-mix(in srgb, var(--flora-signal) 92%, var(--flora-gray) 8%); }
.flora-parity-feed-action--reposted { color: color-mix(in srgb, var(--flora-accent) 78%, var(--flora-gray) 22%); }
.flora-parity-feed-reposters { position: absolute; inset-block: 0; inset-inline-start: calc(16 * var(--flora-grid-step)); display: flex; align-items: center; flex-shrink: 0; }
.flora-parity-feed-reposter-stack { display: inline-flex; align-items: center; }
.flora-parity-feed-reposter { display: inline-flex; align-items: center; justify-content: center; inline-size: calc(4 * var(--flora-grid-step-fine)); block-size: calc(4 * var(--flora-grid-step-fine)); border-radius: 50%; background: var(--flora-accent-dark); color: var(--flora-accent); font-family: inherit; font-size: var(--flora-sPx-10); font-weight: 300; letter-spacing: 0.3px; line-height: 1; text-decoration: none; overflow: hidden; box-shadow: 0 0 0 1px var(--flora-bg), 0 1px var(--flora-sPx-3) rgba(0, 0, 0, 0.55); position: relative; transition: transform 0.15s ease; }
.flora-parity-feed-reposter:not(:first-child) { margin-inline-start: calc(-1 * var(--flora-sPx-8)); }
.flora-parity-feed-reposter:hover { transform: translateY(-1px); z-index: 10; }
.flora-parity-feed-reposter-image { position: absolute; inset: 0; display: block; inline-size: 100%; block-size: 100%; border-radius: 50%; object-fit: cover; }
.flora-parity-feed-reposter--blocked::after { content: ""; position: absolute; inset-inline-start: 50%; inset-block-start: 50%; inline-size: 141%; block-size: var(--flora-sPx-2); background: var(--flora-signal-solid); transform: translate(-50%, -50%) rotate(-45deg); pointer-events: none; }
.flora-parity-feed-reposter-more { display: inline-flex; align-items: center; gap: var(--flora-sPx-2); margin-inline-start: calc(2 * var(--flora-grid-step-fine)); padding: 0; border: none; background: none; color: var(--flora-gray); font-family: inherit; cursor: pointer; white-space: nowrap; transition: color 0.15s ease; }
.flora-parity-feed-reposter-more:hover { color: color-mix(in srgb, var(--flora-accent) 70%, var(--flora-gray) 30%); }
.flora-parity-feed-reposter-more-label { font-size: var(--flora-sPx-12); letter-spacing: calc(0.45px * var(--flora-grid-s)); }
.flora-parity-feed-reposter-more svg { flex-shrink: 0; inline-size: var(--flora-sPx-12); block-size: var(--flora-sPx-12); opacity: 0.85; }
.flora-parity-feed-meta-right { position: absolute; inset-block: 0; inset-inline-end: 0; inset-inline-start: auto; inline-size: min(100%, calc(50 * var(--flora-grid-step))); max-inline-size: 100%; box-sizing: border-box; color: var(--flora-gray); font-size: var(--flora-sPx-13); pointer-events: none; }
.flora-parity-feed-meta-right > * { pointer-events: auto; }
.flora-parity-feed-time { position: absolute; inset-inline-end: calc(7 * var(--flora-grid-step) - 2 * var(--flora-grid-step-fine)); inset-block-start: 50%; transform: translateY(-50%); margin: 0; color: var(--flora-gray); font-size: var(--flora-sPx-13); letter-spacing: calc(0.39px * var(--flora-grid-s)); white-space: nowrap; }
.flora-parity-feed-views { display: block; margin: 0; padding: 0; color: var(--flora-gray); font-size: var(--flora-sPx-13); letter-spacing: calc(0.39px * var(--flora-grid-s)); white-space: nowrap; }
.flora-parity-feed-views svg { position: absolute; inset-inline-start: 94%; inset-block-start: 50%; transform: translateY(-50%); inline-size: var(--flora-sPx-16); block-size: var(--flora-sPx-16); }
.flora-parity-feed-views span { position: absolute; inset-inline-start: calc(94% + var(--flora-sPx-16) + var(--flora-grid-step)); inset-block-start: 50%; transform: translateY(-50%); white-space: nowrap; }
.flora-trellis-web-feed .flora-pagination { display: flex; align-items: center; gap: var(--flora-grid-step); }
.flora-trellis-web-feed .flora-pagination__status { color: var(--flora-text-secondary); font-size: var(--flora-sPx-13); }
@media (max-width: 520px) {
  .flora-parity-feed-media { grid-auto-rows: calc(6 * var(--flora-grid-step)); }
}
/* Client trellis: /rules scopes the generated web-rules box classes. */
.flora-page.flora-trellis-web-rules { display: block; max-inline-size: none; width: min(calc(73 * var(--flora-grid-step)), 100%); margin-left: max(0px, calc((100% - 72 * var(--flora-grid-step)) / 2)); margin-right: auto; padding: calc(3 * var(--flora-grid-step)) calc(2 * var(--flora-grid-step)) calc(5 * var(--flora-grid-step)); box-sizing: border-box; color: var(--flora-white-template); font-family: manrope, "manrope Fallback"; font-weight: 300; }
.flora-page.flora-trellis-web-rules, .flora-page.flora-trellis-web-rules * { box-sizing: border-box; }
.flora-trellis-web-rules .flora-rules__hero { margin-bottom: calc(3 * var(--flora-grid-step)); }
.flora-trellis-web-rules .flora-page__title { margin: 0 0 calc(3 * var(--flora-grid-step)); color: var(--flora-white-template); font-size: max(1px, calc(1px * round(36 * var(--flora-grid-s)))); font-weight: 300; line-height: 1.2; letter-spacing: calc(0.2px * var(--flora-grid-s)); }
.flora-trellis-web-rules .flora-page__intro { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-16)); font-weight: 300; line-height: 1.7; }
.flora-trellis-web-rules .flora-rules__list { display: flex; flex-direction: column; gap: 0; margin: 0; padding: 0; list-style: none; }
.flora-trellis-web-rules .flora-trellis-web-rules-rule { display: grid; grid-template-columns: calc(4 * var(--flora-grid-step)) minmax(0, 1fr); gap: var(--flora-grid-step); margin: 0; padding: calc(2 * var(--flora-grid-step)) 0; border-top: 1px solid color-mix(in srgb, var(--flora-gray) 14%, var(--flora-bg) 86%); overflow: visible; }
.flora-trellis-web-rules .flora-trellis-web-rules-rule:last-of-type { border-bottom: 1px solid color-mix(in srgb, var(--flora-gray) 14%, var(--flora-bg) 86%); }
.flora-trellis-web-rules .flora-rules__item-index { color: var(--flora-accent); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: calc(1px * var(--flora-grid-s)); line-height: 1.5; }
.flora-trellis-web-rules .flora-rules__item-content { min-width: 0; }
.flora-trellis-web-rules .flora-rules__item-title { margin: 0 0 calc(2 * var(--flora-grid-step)); color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-18)); font-weight: 300; line-height: 1.35; letter-spacing: calc(0.15px * var(--flora-grid-s)); }
.flora-trellis-web-rules .flora-rules__item-body { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1.7; }
.flora-trellis-web-rules .flora-rules__item-body + .flora-rules__item-body { margin-top: var(--flora-grid-step); }
.flora-trellis-web-rules .flora-rules__footer-note { margin: calc(3 * var(--flora-grid-step)) 0 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-13)); font-weight: 300; line-height: 1.65; }
@media (max-width: 720px) {
  .flora-page.flora-trellis-web-rules { padding-left: var(--flora-grid-step); padding-right: var(--flora-grid-step); }
  .flora-trellis-web-rules .flora-trellis-web-rules-rule { grid-template-columns: calc(3 * var(--flora-grid-step)) minmax(0, 1fr); gap: var(--flora-grid-step); padding: calc(2 * var(--flora-grid-step)) 0; }
  .flora-trellis-web-rules .flora-rules__item-title { font-size: max(1px, var(--flora-sPx-16)); }
}
/* Client trellis: /profile scopes the generated web-profile box classes.
   The profile card mirrors the Next profile header: cover, round avatar with
   an online dot, name/handle, status, counters, action buttons and the wall
   of post cards. */
.flora-page.flora-trellis-web-profile,
.flora-page.flora-trellis-web-profile_username { display: flex; flex-direction: column; inline-size: min(100%, calc(54 * var(--flora-grid-step))); max-inline-size: none; margin-inline: auto; padding: 0 0 calc(3 * var(--flora-grid-step)); color: var(--flora-white-template); }
.flora-trellis-web-profile .flora-page__title,
.flora-trellis-web-profile .flora-page__intro,
.flora-trellis-web-profile .flora-profile__bio,
.flora-trellis-web-profile .flora-profile__links,
.flora-trellis-web-profile .flora-profile__back,
.flora-trellis-web-profile_username .flora-page__title,
.flora-trellis-web-profile_username .flora-page__intro,
.flora-trellis-web-profile_username .flora-profile__bio,
.flora-trellis-web-profile_username .flora-profile__links,
.flora-trellis-web-profile_username .flora-profile__back { margin: 0; overflow: visible; }
.flora-trellis-web-profile .flora-profile__header,
.flora-trellis-web-profile_username .flora-profile__header { position: relative; padding-top: calc(7 * var(--flora-grid-step)); }
.flora-trellis-web-profile .flora-profile__cover,
.flora-trellis-web-profile_username .flora-profile__cover { position: absolute; inset-inline: 0; top: 0; block-size: calc(8 * var(--flora-grid-step)); border-radius: var(--flora-sPx-12); background: var(--flora-accent-dark); pointer-events: none; }
.flora-trellis-web-profile .flora-profile__info,
.flora-trellis-web-profile_username .flora-profile__info { position: relative; display: flex; align-items: flex-start; gap: var(--flora-grid-step); padding: 0 var(--flora-grid-step) calc(2 * var(--flora-grid-step)) var(--flora-grid-step-fine); margin-top: calc(-1 * var(--flora-grid-step)); }
.flora-trellis-web-profile .flora-profile__avatar-wrap,
.flora-trellis-web-profile_username .flora-profile__avatar-wrap,
.flora-trellis-web-profile .flora-trellis-web-profile-avatar { position: relative; flex-shrink: 0; box-sizing: border-box; inline-size: calc(6 * var(--flora-grid-step) + 2 * var(--flora-sPx-4)); block-size: calc(6 * var(--flora-grid-step) + 2 * var(--flora-sPx-4)); min-inline-size: calc(6 * var(--flora-grid-step) + 2 * var(--flora-sPx-4)); min-block-size: calc(6 * var(--flora-grid-step) + 2 * var(--flora-sPx-4)); border: var(--flora-sPx-4) solid var(--flora-bg); border-radius: 50%; background: var(--flora-accent-dark); overflow: visible; }
.flora-trellis-web-profile .flora-profile__avatar-wrap .flora-ui-avatar,
.flora-trellis-web-profile_username .flora-profile__avatar-wrap .flora-ui-avatar,
.flora-trellis-web-profile .flora-trellis-web-profile-avatar .flora-ui-avatar { inline-size: 100%; block-size: 100%; border-radius: 50%; overflow: hidden; }
.flora-trellis-web-profile .flora-profile__avatar-wrap .flora-ui-avatar__image,
.flora-trellis-web-profile_username .flora-profile__avatar-wrap .flora-ui-avatar__image,
.flora-trellis-web-profile .flora-trellis-web-profile-avatar .flora-ui-avatar__image { display: block; inline-size: 100%; block-size: 100%; border-radius: 50%; object-fit: cover; }
.flora-trellis-web-profile .flora-profile__avatar-wrap .flora-ui-avatar__initials,
.flora-trellis-web-profile_username .flora-profile__avatar-wrap .flora-ui-avatar__initials,
.flora-trellis-web-profile .flora-trellis-web-profile-avatar .flora-ui-avatar__initials { inline-size: 100%; block-size: 100%; font-size: calc(6 * var(--flora-grid-step) * 0.36); }
.flora-trellis-web-profile .flora-profile__online-badge,
.flora-trellis-web-profile_username .flora-profile__online-badge { position: absolute; inset-inline-end: calc(-1 * var(--flora-sPx-2)); inset-block-end: calc(-1 * var(--flora-sPx-2)); inline-size: var(--flora-sPx-10); block-size: var(--flora-sPx-10); box-sizing: border-box; border-radius: 50%; background: var(--flora-accent); border: var(--flora-sPx-2) solid var(--flora-bg); opacity: 0; transform: scale(0.55); pointer-events: none; }
.flora-trellis-web-profile .flora-profile__online-badge--visible,
.flora-trellis-web-profile_username .flora-profile__online-badge--visible { opacity: 1; transform: scale(1); }
.flora-trellis-web-profile .flora-profile__details,
.flora-trellis-web-profile_username .flora-profile__details { display: flex; flex-direction: column; min-inline-size: 0; flex: 1; padding-top: calc(3 * var(--flora-grid-step)); }
.flora-trellis-web-profile .flora-profile__status,
.flora-trellis-web-profile_username .flora-profile__status { min-block-size: calc(2 * var(--flora-grid-step)); }
.flora-trellis-web-profile .flora-profile__bio,
.flora-trellis-web-profile_username .flora-profile__bio { margin: 0; padding-inline-start: var(--flora-grid-step); color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); line-height: 1.6; text-align: end; white-space: pre-wrap; overflow-wrap: anywhere; text-decoration-line: underline; text-decoration-color: rgba(221, 226, 232, 0.08); text-decoration-thickness: 1px; text-underline-offset: var(--flora-grid-step-fine); }
.flora-trellis-web-profile .flora-profile__name-row,
.flora-trellis-web-profile_username .flora-profile__name-row { display: flex; flex-wrap: wrap; align-items: baseline; gap: var(--flora-grid-step); min-inline-size: 0; margin-top: calc(1 * var(--flora-grid-step)); }
.flora-trellis-web-profile .flora-profile__name-row .flora-page__title,
.flora-trellis-web-profile_username .flora-profile__name-row .flora-page__title { margin: 0; color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-20)); font-weight: 300; line-height: 1.2; }
.flora-trellis-web-profile .flora-profile__name-row .flora-page__intro,
.flora-trellis-web-profile_username .flora-profile__name-row .flora-page__intro { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); line-height: 1.2; }
.flora-trellis-web-profile .flora-profile__stats,
.flora-trellis-web-profile_username .flora-profile__stats { display: flex; flex-wrap: wrap; align-items: center; gap: var(--flora-grid-step); margin-top: calc(1 * var(--flora-grid-step) - var(--flora-grid-step-fine)); }
.flora-trellis-web-profile .flora-profile__stat,
.flora-trellis-web-profile_username .flora-profile__stat { display: inline-flex; align-items: baseline; gap: var(--flora-grid-step-fine); margin: 0; padding: 0; border: none; background: transparent; color: var(--flora-gray); font: inherit; font-size: max(1px, var(--flora-sPx-14)); line-height: 1; cursor: pointer; }
.flora-trellis-web-profile .flora-profile__stat strong,
.flora-trellis-web-profile_username .flora-profile__stat strong { color: var(--flora-white-template); font-weight: 300; }
.flora-trellis-web-profile .flora-profile__stat:hover,
.flora-trellis-web-profile .flora-profile__stat:hover strong,
.flora-trellis-web-profile_username .flora-profile__stat:hover,
.flora-trellis-web-profile_username .flora-profile__stat:hover strong { color: var(--flora-accent); }
.flora-trellis-web-profile .flora-profile__actions,
.flora-trellis-web-profile_username .flora-profile__actions { display: flex; flex-wrap: wrap; align-items: center; gap: var(--flora-grid-step); margin-top: calc(2 * var(--flora-grid-step) - var(--flora-grid-step-fine)); }
.flora-trellis-web-profile .flora-profile__action,
.flora-trellis-web-profile_username .flora-profile__action { display: inline-flex; align-items: center; justify-content: center; box-sizing: border-box; block-size: calc(3 * var(--flora-grid-step) - var(--flora-grid-step-fine)); padding: 0 calc(4 * var(--flora-grid-step-fine)); border: 1px solid color-mix(in srgb, var(--flora-accent) 40%, transparent); border-radius: calc(2 * var(--flora-grid-step-fine)); background: transparent; color: var(--flora-accent); font-family: inherit; font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1.25; text-decoration: none; white-space: nowrap; cursor: pointer; }
.flora-trellis-web-profile .flora-profile__action:hover,
.flora-trellis-web-profile_username .flora-profile__action:hover { background: color-mix(in srgb, var(--flora-accent) 10%, transparent); color: var(--flora-accent); }
.flora-trellis-web-profile .flora-profile__action--secondary,
.flora-trellis-web-profile_username .flora-profile__action--secondary { color: var(--flora-gray); border-color: rgba(221, 226, 232, 0.2); }
.flora-trellis-web-profile .flora-profile__action--secondary:hover,
.flora-trellis-web-profile_username .flora-profile__action--secondary:hover { color: var(--flora-accent); border-color: color-mix(in srgb, var(--flora-accent) 30%, transparent); background: color-mix(in srgb, var(--flora-accent) 10%, transparent); }
.flora-trellis-web-profile .flora-profile__posts,
.flora-trellis-web-profile_username .flora-profile__posts { display: flex; flex-direction: column; gap: 0; margin: 0; padding: 0 var(--flora-grid-step); list-style: none; }
.flora-trellis-web-profile .flora-profile__posts > li,
.flora-trellis-web-profile_username .flora-profile__posts > li { margin: 0; padding: 0; overflow: visible; background: transparent; border-radius: 0; }
.flora-trellis-web-profile .flora-profile__posts > li.flora-ui-card,
.flora-trellis-web-profile_username .flora-profile__posts > li.flora-ui-card { background: transparent; padding: 0; }
.flora-trellis-web-profile .flora-profile__posts-empty,
.flora-trellis-web-profile_username .flora-profile__posts-empty { padding-block: calc(2 * var(--flora-grid-step)); }
.flora-profile-post { display: grid; grid-template-columns: calc(3 * var(--flora-grid-step)) minmax(0, 1fr); column-gap: calc(var(--flora-grid-step) + var(--flora-grid-step-fine)); align-items: start; padding: calc(2 * var(--flora-grid-step)) 0 calc(2 * var(--flora-grid-step) + var(--flora-sPx-2)); }
.flora-profile-post__avatar { inline-size: calc(3 * var(--flora-grid-step)); block-size: calc(3 * var(--flora-grid-step)); }
.flora-profile-post__avatar .flora-ui-avatar { inline-size: 100%; block-size: 100%; }
.flora-profile-post__avatar .flora-ui-avatar__initials { font-size: max(1px, var(--flora-sPx-16)); }
.flora-profile-post__body { min-inline-size: 0; display: flex; flex-direction: column; gap: var(--flora-grid-step-fine); }
.flora-profile-post__head { display: flex; align-items: center; justify-content: space-between; gap: var(--flora-grid-step-fine); }
.flora-profile-post__author { display: inline-flex; align-items: baseline; gap: calc(var(--flora-grid-step) - var(--flora-sPx-2)); min-inline-size: 0; color: inherit; text-decoration: none; }
.flora-profile-post__author:hover { color: inherit; }
.flora-profile-post__name { color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-15)); line-height: 1.2; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.flora-profile-post__handle { color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); line-height: 1.2; }
.flora-profile-post .flora-post__title { margin: 0 0 var(--flora-grid-step-fine); font-size: max(1px, var(--flora-sPx-18)); font-weight: 500; line-height: 1.4; }
.flora-profile-post .flora-post__excerpt { margin: 0; color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-15)); line-height: 1.7; white-space: pre-wrap; overflow-wrap: anywhere; }
.flora-profile-post__bar { display: flex; align-items: center; justify-content: space-between; gap: var(--flora-grid-step); margin-top: calc(4 * var(--flora-grid-step-fine)); }
.flora-profile-post__actions { display: flex; align-items: center; gap: calc(2 * var(--flora-grid-step)); }
.flora-profile-post__action { display: inline-flex; align-items: center; gap: var(--flora-grid-step-fine); margin: 0; padding: 0; border: none; background: none; color: var(--flora-gray); font: inherit; font-size: max(1px, var(--flora-sPx-14)); line-height: normal; cursor: pointer; }
.flora-profile-post__action svg { inline-size: var(--flora-sPx-18); block-size: var(--flora-sPx-18); }
.flora-profile-post__action:hover { color: var(--flora-gray-hover); }
.flora-profile-post__action--liked { color: var(--flora-signal); }
.flora-profile-post__action--reposted { color: var(--flora-accent); }
.flora-profile-post__views { display: inline-flex; align-items: center; gap: var(--flora-grid-step-fine); color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-13)); }
.flora-profile-post__views svg { inline-size: var(--flora-sPx-16); block-size: var(--flora-sPx-16); }
.flora-trellis-web-profile .flora-profile__posts > li:not(:last-child) .flora-profile-post,
.flora-trellis-web-profile_username .flora-profile__posts > li:not(:last-child) .flora-profile-post { border-block-end: 1px solid color-mix(in srgb, var(--flora-gray) 14%, var(--flora-bg) 86%); }
.flora-trellis-web-profile .flora-trellis-web-profile-posts_heading,
.flora-trellis-web-profile_username .flora-trellis-web-profile_username-posts_heading { margin: calc(2 * var(--flora-grid-step)) var(--flora-grid-step) var(--flora-grid-step); color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-18)); font-weight: 300; line-height: 1.2; }
.flora-trellis-web-profile .flora-profile__links,
.flora-trellis-web-profile_username .flora-profile__links { display: flex; flex-wrap: wrap; gap: var(--flora-grid-step); margin: calc(2 * var(--flora-grid-step)) var(--flora-grid-step) 0; color: var(--flora-gray); }
.flora-trellis-web-profile .flora-profile__links a,
.flora-trellis-web-profile_username .flora-profile__links a { color: var(--flora-accent); text-decoration: none; }
.flora-trellis-web-profile .flora-profile__back,
.flora-trellis-web-profile_username .flora-profile__back { margin: calc(2 * var(--flora-grid-step)) var(--flora-grid-step) 0; }
.flora-trellis-web-profile .flora-profile__back a,
.flora-trellis-web-profile_username .flora-profile__back a { color: var(--flora-gray); text-decoration: none; }
.flora-trellis-web-profile .flora-profile__back a:hover,
.flora-trellis-web-profile_username .flora-profile__back a:hover { color: var(--flora-accent); }
/* Client trellis: /profile/{username} scopes the generated web-profile_username box classes. */
/* Client trellis: /people scopes the generated web-people box classes.
   Rows mirror the Next people list: round avatar with an online dot, name and
   handle, follower counter, and the follow/message controls on the right. */
.flora-page.flora-trellis-web-people { display: flex; flex-direction: column; inline-size: min(100%, calc(54 * var(--flora-grid-step))); max-inline-size: none; margin-inline: auto; padding: var(--flora-grid-step) 0 calc(3 * var(--flora-grid-step)); color: var(--flora-white-template); }
.flora-trellis-web-people > .flora-trellis-web-people-title,
.flora-trellis-web-people > .flora-trellis-web-people-intro,
.flora-trellis-web-people > .flora-trellis-web-people-search,
.flora-trellis-web-people > .flora-trellis-web-people-summary { margin: 0; padding-inline: var(--flora-grid-step); }
.flora-trellis-web-people > .flora-trellis-web-people-title { margin-bottom: var(--flora-grid-step-fine); color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-20)); font-weight: 300; line-height: 1.2; }
.flora-trellis-web-people > .flora-trellis-web-people-intro { margin-bottom: var(--flora-grid-step); color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1.5; }
.flora-trellis-web-people .flora-trellis-web-people-search { margin-bottom: var(--flora-grid-step); padding-block: var(--flora-grid-step); box-sizing: border-box; }
.flora-trellis-web-people .flora-trellis-web-people-search .flora-ui-form { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: var(--flora-grid-step); max-width: none; margin: 0; }
.flora-trellis-web-people .flora-trellis-web-people-search .flora-ui-field { position: relative; gap: 0; min-inline-size: 0; }
.flora-trellis-web-people .flora-trellis-web-people-search .flora-ui-field__label,
.flora-trellis-web-people .flora-trellis-web-people-search .flora-ui-field__hint { position: absolute; inline-size: 1px; block-size: 1px; margin: -1px; padding: 0; overflow: hidden; clip-path: inset(50%); white-space: nowrap; border: 0; }
.flora-trellis-web-people .flora-trellis-web-people-search .flora-ui-input { box-sizing: border-box; inline-size: 100%; block-size: calc(3 * var(--flora-grid-step)); min-height: calc(3 * var(--flora-grid-step)); padding: 0 var(--flora-grid-step); border: 1px solid var(--flora-accent-dark); border-radius: var(--flora-sPx-12); background: transparent; color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-15)); line-height: 1; }
.flora-trellis-web-people .flora-trellis-web-people-search .flora-ui-input::placeholder { color: var(--flora-gray); }
.flora-trellis-web-people .flora-trellis-web-people-search .flora-ui-input:focus { outline: 1px solid color-mix(in srgb, var(--flora-accent) 55%, transparent); outline-offset: var(--flora-sPx-2); }
.flora-trellis-web-people .flora-trellis-web-people-search .flora-ui-form__actions { display: inline-flex; align-items: center; gap: var(--flora-grid-step-fine); flex-wrap: nowrap; }
.flora-trellis-web-people .flora-trellis-web-people-search .flora-ui-button { box-sizing: border-box; block-size: calc(3 * var(--flora-grid-step)); min-height: calc(3 * var(--flora-grid-step)); padding: 0 calc(2 * var(--flora-grid-step)); border: 1px solid color-mix(in srgb, var(--flora-accent) 40%, transparent); border-radius: calc(2 * var(--flora-grid-step-fine)); background: transparent; color: var(--flora-accent); font-size: max(1px, var(--flora-sPx-15)); cursor: pointer; }
.flora-trellis-web-people .flora-trellis-web-people-search .flora-ui-button:hover { background: color-mix(in srgb, var(--flora-accent) 10%, transparent); }
.flora-trellis-web-people .flora-trellis-web-people-search .flora-people__clear { margin: 0; }
.flora-trellis-web-people .flora-trellis-web-people-search .flora-people__clear a { color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-13)); text-decoration: none; white-space: nowrap; }
.flora-trellis-web-people > .flora-trellis-web-people-summary { display: flex; flex-direction: column; gap: var(--flora-grid-step-fine); margin-bottom: var(--flora-grid-step); }
.flora-trellis-web-people .flora-trellis-web-people-summary .flora-page__intro { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-13)); }
.flora-trellis-web-people .flora-people__list { display: flex; flex-direction: column; gap: 0; margin: 0; padding: 0; list-style: none; }
.flora-trellis-web-people .flora-people__list > li { margin: 0; overflow: visible; }
.flora-trellis-web-people .flora-people__list > li p { margin: 0; }
.flora-trellis-web-people .flora-trellis-web-people-person { position: relative; border-block-end: 1px solid rgba(221, 226, 232, 0.06); }
.flora-trellis-web-people .flora-trellis-web-people-person:hover { background: rgba(221, 226, 232, 0.04); }
.flora-trellis-web-people .flora-people__row { display: flex; align-items: center; justify-content: space-between; gap: var(--flora-grid-step); padding: calc(2 * var(--flora-grid-step) - 1px) var(--flora-grid-step) calc(2 * var(--flora-grid-step) - var(--flora-sPx-2)); }
.flora-trellis-web-people .flora-people__main { min-inline-size: 0; flex: 1; display: flex; align-items: center; gap: var(--flora-grid-step); color: inherit; text-decoration: none; border-radius: var(--flora-sPx-6); }
.flora-trellis-web-people .flora-people__main:hover { color: inherit; }
.flora-trellis-web-people .flora-people__avatar-wrap { position: relative; flex-shrink: 0; inline-size: calc(3 * var(--flora-grid-step)); block-size: calc(3 * var(--flora-grid-step)); }
.flora-trellis-web-people .flora-people__avatar-wrap .flora-ui-avatar { inline-size: 100%; block-size: 100%; }
.flora-trellis-web-people .flora-people__avatar-wrap .flora-ui-avatar__image { display: block; inline-size: 100%; block-size: 100%; border-radius: 50%; object-fit: cover; }
.flora-trellis-web-people .flora-people__avatar-wrap .flora-ui-avatar__initials { inline-size: 100%; block-size: 100%; font-size: max(1px, var(--flora-sPx-14)); }
.flora-trellis-web-people .flora-people__online-badge { position: absolute; inset-inline-end: -1px; inset-block-end: -1px; inline-size: var(--flora-sPx-10); block-size: var(--flora-sPx-10); box-sizing: border-box; border-radius: 50%; background: var(--flora-accent); border: var(--flora-sPx-2) solid var(--flora-bg); opacity: 0; transform: scale(0.55); pointer-events: none; }
.flora-trellis-web-people .flora-people__online-badge--visible { opacity: 1; transform: scale(1); }
.flora-trellis-web-people .flora-people__body { min-inline-size: 0; flex: 1; display: flex; flex-direction: column; gap: var(--flora-grid-step-fine); }
.flora-trellis-web-people .flora-people__primary { min-inline-size: 0; display: flex; align-items: baseline; gap: calc(2 * var(--flora-grid-step-fine)); overflow: hidden; white-space: nowrap; }
.flora-trellis-web-people .flora-people__primary .flora-post__title { margin: 0; color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1.2; overflow: hidden; text-overflow: ellipsis; }
.flora-trellis-web-people .flora-people__primary .flora-post__meta { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); line-height: 1.2; flex-shrink: 0; }
.flora-trellis-web-people .flora-people__followers { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); line-height: 1.2; }
.flora-trellis-web-people .flora-people__followers:empty { display: none; }
.flora-trellis-web-people .flora-people__body .flora-post__excerpt { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-13)); line-height: 1.4; }
.flora-trellis-web-people .flora-people__body .flora-post__excerpt:empty { display: none; }
.flora-trellis-web-people .flora-people__actions { display: inline-flex; align-items: center; gap: var(--flora-grid-step); flex-shrink: 0; }
.flora-trellis-web-people .flora-people__action { display: inline-flex; align-items: center; justify-content: center; box-sizing: border-box; block-size: calc(3 * var(--flora-grid-step)); padding: 0 calc(2 * var(--flora-grid-step)); border: 1px solid color-mix(in srgb, var(--flora-accent) 45%, transparent); border-radius: calc(2 * var(--flora-grid-step-fine)); background: transparent; color: var(--flora-accent); font-family: inherit; font-size: max(1px, var(--flora-sPx-15)); line-height: 1; white-space: nowrap; cursor: pointer; }
.flora-trellis-web-people .flora-people__action:hover { background: color-mix(in srgb, var(--flora-accent) 12%, transparent); }
.flora-trellis-web-people .flora-people__action--icon { inline-size: calc(3 * var(--flora-grid-step)); padding: 0; border: none; color: var(--flora-gray); }
.flora-trellis-web-people .flora-people__action svg { inline-size: var(--flora-sPx-18); block-size: var(--flora-sPx-18); display: block; }
.flora-trellis-web-people .flora-people__open { position: absolute; inline-size: 1px; block-size: 1px; margin: -1px; padding: 0; overflow: hidden; clip-path: inset(50%); white-space: nowrap; border: 0; }
@media (max-width: 720px) {
  .flora-page.flora-trellis-web-profile,
  .flora-page.flora-trellis-web-profile_username,
  .flora-page.flora-trellis-web-people { inline-size: 100%; }
  .flora-trellis-web-profile .flora-profile__info,
  .flora-trellis-web-profile_username .flora-profile__info { flex-direction: column; }
}
/* Client trellis: /login scopes the generated web-login box classes. */
body:has(#flora-main.flora-trellis-web-login) .flora-site-header,
body:has(#flora-main.flora-trellis-web-login) .flora-site-footer { display: none; }
.flora-page.flora-trellis-web-login { display: flex; align-items: center; justify-content: center; min-height: 100vh; width: 100%; max-inline-size: none; margin: 0; padding: var(--flora-sPx-16) calc(4 * var(--flora-grid-step-fine)) calc(2 * var(--flora-grid-step) - var(--flora-sPx-2)); box-sizing: border-box; background: var(--flora-bg); color: var(--flora-white-template); font-family: manrope, "manrope Fallback"; font-weight: 300; position: relative; isolation: isolate; overflow: hidden; opacity: 0.999; }
.flora-page.flora-trellis-web-login, .flora-page.flora-trellis-web-login * { box-sizing: border-box; }
.flora-trellis-web-login .flora-login__sr-only { position: absolute; width: 1px; height: 1px; padding: 0; margin: -1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; border: 0; }
.flora-trellis-web-login .flora-login__logo-row { position: fixed; left: calc(50% - 10 * var(--flora-grid-step)); top: calc(50vh - 11.5 * var(--flora-grid-step)); display: flex; flex-wrap: wrap; justify-content: flex-start; align-items: baseline; gap: 0 var(--flora-sPx-12); margin: 0; min-height: calc(4 * var(--flora-grid-step) + var(--flora-sPx-6)); z-index: 31; }
.flora-page.flora-trellis-web-login:has([data-two-factor]) .flora-login__logo-row { top: calc(50vh - 13.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-login__logo-letter { font-size: max(1px, calc(8 * var(--flora-grid-step-fine))); font-weight: 300; line-height: calc(2 * var(--flora-grid-step)); color: var(--flora-accent); letter-spacing: calc(var(--flora-grid-step-fine) - var(--flora-sPx-2)); user-select: none; }
.flora-trellis-web-login .flora-login__logo-id-first { margin-left: calc(var(--flora-grid-step) + var(--flora-sPx-12)); }
.flora-trellis-web-login .flora-trellis-web-login-form { width: 100%; max-width: calc(25 * var(--flora-grid-step) + var(--flora-grid-step-fine)); margin: 0 auto; }
.flora-trellis-web-login .flora-login__form-stack { display: flex; flex-direction: column; gap: var(--flora-sPx-14); margin: 0; max-width: none; }
.flora-trellis-web-login .flora-login__field-block { display: flex; flex-direction: column; gap: var(--flora-sPx-4); }
.flora-trellis-web-login .flora-login__field-row { display: grid; grid-template-columns: var(--flora-sPx-24) 1fr calc(2 * var(--flora-grid-step) - var(--flora-sPx-4)); column-gap: var(--flora-sPx-11); align-items: center; min-height: calc(2 * var(--flora-grid-step) + var(--flora-sPx-12)); }
.flora-trellis-web-login .flora-login__icon-cell { display: flex; align-items: center; justify-content: center; width: var(--flora-sPx-24); }
.flora-trellis-web-login .flora-login__email-icon-cell,
.flora-trellis-web-login .flora-login__password-icon-cell,
.flora-trellis-web-login .flora-login__code-icon-cell { position: fixed; width: var(--flora-grid-step); height: var(--flora-grid-step); z-index: 31; left: calc(50% - 13 * var(--flora-grid-step) - 2 * var(--flora-grid-step-fine)); }
.flora-trellis-web-login .flora-login__email-icon-cell { top: calc(50vh - 4.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-login__password-icon-cell { top: calc(50vh - 0.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-login__code-icon-cell { top: calc(50vh + 1.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-login__icon-svg { width: var(--flora-sPx-18); height: var(--flora-sPx-18); color: color-mix(in srgb, var(--flora-white-template) 86%, var(--flora-gray)); flex-shrink: 0; transition: color 0.2s ease; }
.flora-trellis-web-login .flora-login__password-icon-svg { width: calc(var(--flora-grid-step) + var(--flora-sPx-8)); height: calc(var(--flora-grid-step) + var(--flora-sPx-8)); }
.flora-trellis-web-login .flora-login__field-input-wrap { position: fixed; left: calc(50% - 11 * var(--flora-grid-step)); width: calc(25 * var(--flora-grid-step)); min-height: calc(var(--flora-grid-step) + var(--flora-sPx-4)); z-index: 31; display: flex; align-items: center; }
.flora-trellis-web-login .flora-login__email-icon-cell + .flora-login__field-input-wrap { top: calc(50vh - 4.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-login__password-icon-cell + .flora-login__field-input-wrap { top: calc(50vh - 0.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-login__code-icon-cell + .flora-login__field-input-wrap { top: calc(50vh + 1.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-trellis-web-login-form[data-two-factor] .flora-login__email-icon-cell { top: calc(50vh - 6.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-trellis-web-login-form[data-two-factor] .flora-login__password-icon-cell { top: calc(50vh - 2.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-trellis-web-login-form[data-two-factor] .flora-login__email-icon-cell + .flora-login__field-input-wrap { top: calc(50vh - 6.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-trellis-web-login-form[data-two-factor] .flora-login__password-icon-cell + .flora-login__field-input-wrap { top: calc(50vh - 2.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-login__field-input { font-weight: 300; font-size: max(1px, var(--flora-sPx-15)) !important; font-family: manrope, "manrope Fallback", system-ui, -apple-system, "Segoe UI", Roboto, Arial, sans-serif !important; width: 100%; min-height: calc(var(--flora-grid-step) + var(--flora-sPx-4)); border: none; outline: none; background: transparent !important; color: var(--flora-white-template); letter-spacing: calc(1.8px * var(--flora-grid-s)) !important; font-style: normal !important; line-height: 1.2 !important; padding: 0 0 var(--flora-sPx-2) 0; padding-right: calc(var(--flora-grid-step) + var(--flora-sPx-4)); }
.flora-trellis-web-login .flora-login__field-input::placeholder { color: color-mix(in srgb, var(--flora-gray) 92%, transparent); transition: color 0.2s ease; }
.flora-trellis-web-login .flora-login__field-input:-webkit-autofill,
.flora-trellis-web-login .flora-login__field-input:-webkit-autofill:hover,
.flora-trellis-web-login .flora-login__field-input:-webkit-autofill:focus,
.flora-trellis-web-login .flora-login__field-input:-webkit-autofill:active { font-weight: 300; font-size: max(1px, var(--flora-sPx-15)) !important; font-family: manrope, "manrope Fallback", system-ui, -apple-system, "Segoe UI", Roboto, Arial, sans-serif !important; letter-spacing: calc(1.8px * var(--flora-grid-s)) !important; font-style: normal !important; -webkit-text-fill-color: var(--flora-white-template); box-shadow: 0 0 0 calc(80 * var(--flora-grid-step)) transparent inset !important; background-color: transparent !important; transition: background-color 9999s ease-in-out 0s; }
.flora-trellis-web-login .flora-login__field-input:-webkit-autofill::first-line { font-weight: 300; font-size: max(1px, var(--flora-sPx-15)) !important; font-family: manrope, "manrope Fallback", system-ui, -apple-system, "Segoe UI", Roboto, Arial, sans-serif !important; letter-spacing: calc(1.8px * var(--flora-grid-s)) !important; }
.flora-trellis-web-login .flora-login__underline-track { position: fixed; left: calc(50% - 14 * var(--flora-grid-step)); width: calc(28 * var(--flora-grid-step)); height: 1px; background: color-mix(in srgb, var(--flora-gray) 78%, transparent); z-index: 31; }
.flora-trellis-web-login .flora-login__email-underline-track { top: calc(50vh - 2.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-login__password-underline-track { top: calc(50vh + 1.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-login__code-underline-track { top: calc(50vh + 3.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-trellis-web-login-form[data-two-factor] .flora-login__email-underline-track { top: calc(50vh - 4.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-trellis-web-login-form[data-two-factor] .flora-login__password-underline-track { top: calc(50vh - 0.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-login__underline-active { position: absolute; left: 0; right: 0; top: 0; height: 1px; background: var(--flora-accent); transform-origin: center; transform: scaleX(0.35); opacity: 0; transition: transform 0.18s cubic-bezier(0.33, 1, 0.68, 1), opacity 0.18s ease; }
.flora-trellis-web-login .flora-login__field-block:focus-within .flora-login__underline-active { transform: scaleX(1); opacity: 1; }
.flora-trellis-web-login .flora-login__submit { position: fixed; left: calc(50% - 14 * var(--flora-grid-step)); top: calc(50vh + 4.5 * var(--flora-grid-step)); width: calc(28 * var(--flora-grid-step)); height: calc(4 * var(--flora-grid-step)); margin-top: 0; z-index: 31; border-radius: calc(4 * var(--flora-grid-step-fine)); border: 1px solid var(--flora-gray); background: transparent; color: var(--flora-white-template); font-weight: 300; font-size: max(1px, var(--flora-sPx-15)) !important; font-family: manrope, "manrope Fallback", system-ui, -apple-system, "Segoe UI", Roboto, Arial, sans-serif !important; letter-spacing: calc(1.6px * var(--flora-grid-s)) !important; padding: 0 var(--flora-sPx-22) var(--flora-sPx-3); cursor: pointer; box-shadow: none; transition: background 0.15s ease, border-color 0.15s ease, transform 0.12s ease, opacity 0.15s ease, box-shadow 0.2s ease; }
.flora-trellis-web-login .flora-trellis-web-login-form[data-two-factor] .flora-login__submit { top: calc(50vh + 6.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-login__submit:hover:not(:disabled) { background: color-mix(in srgb, var(--flora-accent-dark) 22%, transparent); border-color: var(--flora-accent); box-shadow: none; }
.flora-trellis-web-login .flora-login__submit:active:not(:disabled) { transform: scale(0.988); opacity: 0.94; }
.flora-trellis-web-login .flora-login__submit:disabled { opacity: 0.45; cursor: not-allowed; }
.flora-trellis-web-login .flora-login__links { position: fixed; left: calc(50% - 14 * var(--flora-grid-step)); top: calc(50vh + 10.5 * var(--flora-grid-step)); width: calc(28 * var(--flora-grid-step)); margin-top: 0; display: flex; justify-content: center; align-items: center; gap: var(--flora-grid-step); flex-wrap: wrap; z-index: 31; }
.flora-trellis-web-login .flora-trellis-web-login-form[data-two-factor] .flora-login__links { top: calc(50vh + 12.5 * var(--flora-grid-step)); }
.flora-trellis-web-login .flora-login__link-muted,
.flora-trellis-web-login .flora-login__link-accent { font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: calc(1.8px * var(--flora-grid-s)); background: none; border: none; cursor: pointer; font-family: inherit; padding: 0; }
.flora-trellis-web-login .flora-login__link-muted { color: var(--flora-gray); }
.flora-trellis-web-login .flora-login__link-accent { color: var(--flora-accent); }
.flora-trellis-web-login .flora-login__link-muted:hover,
.flora-trellis-web-login .flora-login__link-accent:hover { text-decoration: underline; }
.flora-trellis-web-login .flora-form__error { font-size: max(1px, var(--flora-sPx-12)); font-weight: 300; color: var(--flora-signal); text-align: center; line-height: 1.4; margin: 0 0 var(--flora-sPx-4); }
/* Client trellis: Gov /login scopes the generated gov-login box classes.
   The article is the declared `content` box and lays out the H1, intro and
   form wrapper on the fine grid; the wrapper keeps the error inside it. */
.flora-page.flora-trellis-gov-login { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-gov-login .flora-trellis-gov-login-content { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); margin: 0; padding: 0; }
.flora-trellis-gov-login .flora-page__title,
.flora-trellis-gov-login .flora-page__intro { margin: 0; overflow: hidden; }
.flora-trellis-gov-login .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-gov-login .flora-trellis-gov-login-form { margin: 0; }
.flora-trellis-gov-login .flora-trellis-gov-login-form .flora-ui-form { max-width: none; margin: 0; }
/* Client trellis: Gov civic pages scope the generated gov-<surface> box classes.
   The article is the declared `content` box: it lays out the H1 (`title`) and
   every body block (`block1`, `block2`, ...) on the fine grid. Paragraph and
   subheading boxes are `content`; a list box is a container whose rows repeat
   its `block<i>_item` template, so the list owns the row rhythm and every list
   item fills one template row. */
.flora-page.flora-trellis-gov-civic { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-gov-civic > article { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); block-size: calc(189 * var(--flora-grid-step-fine)); margin: 0; padding: 0; }
.flora-trellis-gov-civic .flora-page__title,
.flora-trellis-gov-civic > article > p,
.flora-trellis-gov-civic > article > h2 { margin: 0; overflow: hidden; }
.flora-trellis-gov-civic .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-gov-civic > article > ul,
.flora-trellis-gov-civic > article > ol { display: grid; grid-template-columns: minmax(0, 1fr); grid-auto-rows: calc(var(--flora-trellis-repeat-item-h) * var(--flora-grid-step-fine)); row-gap: calc(var(--flora-trellis-repeat-gap) * var(--flora-grid-step-fine)); margin: 0; padding: 0; overflow: hidden; list-style: disc; list-style-position: inside; }
.flora-trellis-gov-civic > article > ol { list-style-type: decimal; }
.flora-trellis-gov-civic > article > ul > li,
.flora-trellis-gov-civic > article > ol > li { margin: 0; overflow: hidden; }
/* Client trellis: /feed/compose scopes the generated web-feed_compose box classes. */
.flora-page.flora-trellis-web-feed_compose { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-feed_compose .flora-page__title,
.flora-trellis-web-feed_compose .flora-page__intro,
.flora-trellis-web-feed_compose .flora-profile__links { margin: 0; overflow: hidden; }
.flora-trellis-web-feed_compose .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-web-feed_compose .flora-trellis-web-feed_compose-form { margin: 0; block-size: 100%; min-block-size: 0; overflow: hidden; }
.flora-trellis-web-feed_compose .flora-trellis-web-feed_compose-form .flora-ui-form { max-width: none; block-size: 100%; min-block-size: 0; margin: 0; }
.flora-trellis-web-feed_compose .flora-trellis-web-feed_compose-form .flora-ui-textarea { box-sizing: border-box; inline-size: 100%; }
/* Client trellis: /compose scopes the generated web-compose box classes. The
   alias renders the same composer DOM as /feed/compose. */
.flora-page.flora-trellis-web-compose { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-compose .flora-page__title,
.flora-trellis-web-compose .flora-page__intro,
.flora-trellis-web-compose .flora-profile__links { margin: 0; overflow: hidden; }
.flora-trellis-web-compose .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-web-compose .flora-trellis-web-compose-form { margin: 0; block-size: 100%; min-block-size: 0; overflow: hidden; }
.flora-trellis-web-compose .flora-trellis-web-compose-form .flora-ui-form { max-width: none; block-size: 100%; min-block-size: 0; margin: 0; }
.flora-trellis-web-compose .flora-trellis-web-compose-form .flora-ui-textarea { box-sizing: border-box; inline-size: 100%; }
/* Composer surface: the Next layout puts the editor beside the drafts sidebar,
   with a borderless growing textarea and the Save/Publish actions on the
   divider underneath. The sidebar is a visual-only shell (no draft state). */
.flora-compose__layout { display: grid; grid-template-columns: minmax(0, 1fr) calc(16 * var(--flora-grid-step)); column-gap: calc(2 * var(--flora-grid-step)); block-size: 100%; min-block-size: 0; }
.flora-compose__editor { display: flex; flex-direction: column; min-inline-size: 0; min-block-size: 0; }
.flora-compose__editor .flora-ui-field { flex: 1; min-block-size: 0; gap: var(--flora-grid-step-fine); }
.flora-compose__editor .flora-ui-field__label { color: var(--flora-text-secondary); font-size: var(--flora-sPx-13); font-weight: 400; }
.flora-compose__editor .flora-ui-textarea { flex: 1; min-block-size: calc(10 * var(--flora-grid-step)); margin: 0; padding: var(--flora-grid-step-fine) 0; border: none; border-radius: 0; background: transparent; color: var(--flora-white-template); font-size: var(--flora-sPx-15); line-height: calc(5 * var(--flora-grid-step-fine)); resize: none; }
.flora-compose__editor .flora-ui-field__hint,
.flora-compose__editor .flora-ui-field__error { font-size: var(--flora-sPx-13); }
.flora-compose__actions { display: flex; align-items: center; justify-content: flex-end; gap: var(--flora-grid-step); padding-block-start: var(--flora-grid-step); border-block-start: 1px solid color-mix(in srgb, var(--flora-white-template) 8%, transparent); }
.flora-compose__save { display: inline-flex; align-items: center; justify-content: center; box-sizing: border-box; min-height: calc(3 * var(--flora-grid-step) - var(--flora-grid-step-fine)); padding-inline: calc(3 * var(--flora-grid-step-fine)); border: 1px solid color-mix(in srgb, var(--flora-white-template) 18%, transparent); border-radius: 999px; background: transparent; color: var(--flora-white-template); font: inherit; font-size: var(--flora-sPx-15); white-space: nowrap; cursor: pointer; }
.flora-compose__save:hover:not(:disabled) { background: color-mix(in srgb, var(--flora-white-template) 8%, transparent); }
.flora-compose__save:disabled { opacity: 0.38; cursor: not-allowed; }
.flora-compose__actions .flora-ui-button { min-height: calc(3 * var(--flora-grid-step) - var(--flora-grid-step-fine)); padding-inline: calc(3 * var(--flora-grid-step-fine)); border: 1px solid color-mix(in srgb, var(--flora-accent) 40%, transparent); border-radius: 999px; background: transparent; color: var(--flora-accent); font-size: var(--flora-sPx-15); white-space: nowrap; }
.flora-compose__actions .flora-ui-button:hover { background: color-mix(in srgb, var(--flora-accent) 10%, transparent); }
.flora-compose__sidebar { display: flex; flex-direction: column; gap: var(--flora-grid-step-fine); min-block-size: 0; padding: calc(2 * var(--flora-grid-step)) calc(2 * var(--flora-grid-step-fine)); overflow: hidden; border-inline-start: 1px solid color-mix(in srgb, var(--flora-white-template) 8%, transparent); }
.flora-compose__draft { display: flex; align-items: center; box-sizing: border-box; inline-size: 100%; block-size: calc(8 * var(--flora-grid-step-fine)); padding-inline: calc(2 * var(--flora-grid-step-fine)); overflow: hidden; border-radius: var(--flora-sPx-8); color: var(--flora-gray); font-size: var(--flora-sPx-15); text-overflow: ellipsis; white-space: nowrap; }
.flora-compose__draft--add { color: var(--flora-accent); background: color-mix(in srgb, var(--flora-accent) 12%, transparent); }
/* Client trellis: /settings scopes the generated web-settings box classes. */
.flora-page.flora-trellis-web-settings { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-settings .flora-page__title,
.flora-trellis-web-settings .flora-page__intro,
.flora-trellis-web-settings .flora-trellis-web-settings-security_heading,
.flora-trellis-web-settings .flora-profile__back { margin: 0; overflow: hidden; }
.flora-trellis-web-settings .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
/* The setup box keeps its declared 36-cell height: a one-time enrolment
   (secret, otpauth URI, confirmation form) scrolls inside the section. */
.flora-trellis-web-settings .flora-settings__section { margin: 0; overflow-x: hidden; overflow-y: auto; }
.flora-trellis-web-settings .flora-settings__section .flora-ui-form { max-width: none; margin: 0; }
.flora-trellis-web-settings .flora-trellis-web-settings-alerts { display: flex; flex-direction: column; margin: 0; overflow: hidden; }
.flora-trellis-web-settings .flora-trellis-web-settings-alerts .flora-form__error,
.flora-trellis-web-settings .flora-trellis-web-settings-alerts .flora-form__notice { margin: 0; }
/* Client trellis: /notifications scopes the generated web-notifications box classes. */
.flora-page.flora-trellis-web-notifications { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-notifications .flora-page__title,
.flora-trellis-web-notifications .flora-page__intro,
.flora-trellis-web-notifications .flora-notifications__unread { margin: 0; overflow: hidden; }
.flora-trellis-web-notifications .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-web-notifications .flora-notifications__list { display: grid; grid-template-columns: minmax(0, 1fr); grid-auto-rows: calc(var(--flora-trellis-repeat-item-h) * var(--flora-grid-step-fine)); row-gap: calc(var(--flora-trellis-repeat-gap) * var(--flora-grid-step-fine)); margin: 0; padding: 0; list-style: none; }
.flora-trellis-web-notifications .flora-notifications__list > li { margin: 0; overflow: hidden; block-size: 100%; }
.flora-trellis-web-notifications .flora-notifications__list > li .flora-notifications__text { margin: 0; }
/* The empty sentence and the refresh status stay unboxed: each is visible only
   when the unread badge is hidden, so both borrow the badge's row and span and
   never add an auto-placed grid item to the measured state. */
.flora-trellis-web-notifications .flora-notifications__empty,
.flora-trellis-web-notifications .flora-notifications__status { grid-column: 49 / span 288; grid-row: 21 / span 5; margin: 0; overflow: hidden; }
/* Client trellis: /download scopes the generated web-download box classes.
   The source groups the CTA/meta and the heading/list in sections with an
   accessible name. */
.flora-page.flora-trellis-web-download { display: block; max-inline-size: none; width: min(calc(73 * var(--flora-grid-step)), 100%); margin-left: max(0px, calc((100% - 72 * var(--flora-grid-step)) / 2)); margin-right: auto; padding: calc(3 * var(--flora-grid-step)) calc(2 * var(--flora-grid-step)) calc(5 * var(--flora-grid-step)); box-sizing: border-box; color: var(--flora-white-template); font-family: manrope, "manrope Fallback"; font-weight: 300; }
.flora-page.flora-trellis-web-download, .flora-page.flora-trellis-web-download * { box-sizing: border-box; }
.flora-trellis-web-download .flora-download__hero { margin-bottom: calc(4 * var(--flora-grid-step)); }
.flora-trellis-web-download .flora-page__title { margin: 0 0 calc(2 * var(--flora-grid-step)); color: var(--flora-white-template); font-size: max(1px, calc(1px * round(36 * var(--flora-grid-s)))); font-weight: 300; line-height: 1.2; letter-spacing: calc(0.2px * var(--flora-grid-s)); }
.flora-trellis-web-download .flora-page__intro { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-16)); font-weight: 300; line-height: 1.7; max-width: 42em; }
.flora-trellis-web-download .flora-download__primary { margin-bottom: calc(4 * var(--flora-grid-step)); }
.flora-trellis-web-download .flora-download__cta {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: var(--flora-grid-step);
  min-height: calc(3 * var(--flora-grid-step));
  padding: 0 calc(2 * var(--flora-grid-step));
  border: 1px solid color-mix(in srgb, var(--flora-accent) 55%, var(--flora-gray));
  border-radius: calc(0.6 * var(--flora-grid-step));
  background: color-mix(in srgb, var(--flora-accent) 18%, var(--flora-bg));
  color: var(--flora-accent);
  font-size: max(1px, var(--flora-sPx-15));
  font-weight: 300;
  letter-spacing: calc(0.45px * var(--flora-grid-s));
  text-decoration: none;
  white-space: nowrap;
}
.flora-trellis-web-download .flora-download__cta:hover { background: color-mix(in srgb, var(--flora-accent) 28%, var(--flora-bg)); color: var(--flora-gray-hover); }
.flora-trellis-web-download .flora-download__cta-icon { width: calc(1.2 * var(--flora-grid-step)); height: calc(1.2 * var(--flora-grid-step)); flex-shrink: 0; }
.flora-trellis-web-download .flora-download__meta { margin: calc(2 * var(--flora-grid-step)) 0 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-14)); font-weight: 300; line-height: 1.5; letter-spacing: calc(0.45px * var(--flora-grid-s)); }
.flora-trellis-web-download .flora-download__versions-heading { margin: 0 0 calc(2 * var(--flora-grid-step)); color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-18)); font-weight: 500; line-height: 1.35; letter-spacing: calc(0.15px * var(--flora-grid-s)); }
.flora-trellis-web-download .flora-download__list { display: flex; flex-direction: column; margin: 0; padding: 0; list-style: none; }
.flora-trellis-web-download .flora-download__row { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: var(--flora-grid-step); align-items: baseline; margin: 0; padding: calc(2 * var(--flora-grid-step)) 0; border-top: 1px solid color-mix(in srgb, var(--flora-gray) 14%, var(--flora-bg) 86%); }
.flora-trellis-web-download .flora-download__row:last-of-type { border-bottom: 1px solid color-mix(in srgb, var(--flora-gray) 14%, var(--flora-bg) 86%); }
.flora-trellis-web-download .flora-download__row-main { min-width: 0; display: flex; flex-wrap: wrap; gap: var(--flora-grid-step); align-items: baseline; }
.flora-trellis-web-download .flora-download__row-version { color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: calc(0.15px * var(--flora-grid-s)); }
.flora-trellis-web-download .flora-download__row-meta { color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-13)); font-weight: 300; letter-spacing: calc(0.45px * var(--flora-grid-s)); }
.flora-trellis-web-download .flora-download__row-link { margin-right: calc(2 * var(--flora-grid-step)); color: var(--flora-accent); font-size: max(1px, var(--flora-sPx-14)); font-weight: 300; letter-spacing: calc(0.45px * var(--flora-grid-s)); text-decoration: none; white-space: nowrap; }
.flora-trellis-web-download .flora-download__row-link:hover { color: var(--flora-gray-hover); }
.flora-trellis-web-download .flora-download__empty { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); line-height: 1.7; }
.flora-trellis-web-download .flora-download__empty a { color: var(--flora-accent); text-decoration: none; }
.flora-trellis-web-download .flora-download__empty a:hover { color: var(--flora-gray-hover); }
@media (max-width: 720px) {
  .flora-page.flora-trellis-web-download { padding-left: var(--flora-grid-step); padding-right: var(--flora-grid-step); }
  .flora-trellis-web-download .flora-download__row { grid-template-columns: 1fr; gap: calc(0.5 * var(--flora-grid-step)); }
  .flora-trellis-web-download .flora-download__cta { width: 100%; }
}
/* Client trellis: /communities/own scopes the generated web-communities_own
   box classes. The surface is the source "not found" state: an H1 and the
   sentence with its link back to the communities list. */
.flora-trellis-web-communities_own,
.flora-trellis-web-communities,
.flora-trellis-web-community,
.flora-trellis-web-community_settings,
.flora-trellis-web-music,
.flora-trellis-web-music_genre,
.flora-trellis-web-music_subgenre,
.flora-trellis-web-music_artist,
.flora-trellis-web-music_playlist {
  --flora-white-template-rgb: 221, 226, 232;
  --flora-ease-out: cubic-bezier(0.33, 1, 0.2, 1);
  --flora-tracking-15: calc(0.45px * var(--flora-grid-s));
  --flora-tracking-16: calc(0.48px * var(--flora-grid-s));
}
.flora-trellis-web-music,
.flora-trellis-web-music_genre,
.flora-trellis-web-music_subgenre { --genre-color: var(--flora-white-template); }
.flora-page.flora-trellis-web-communities_own { display: flex; flex-direction: column; inline-size: min(100%, calc(52 * var(--flora-grid-step))); max-inline-size: none; margin: 0 auto; padding: calc(2 * var(--flora-grid-step)) 0 calc(3 * var(--flora-grid-step)); box-sizing: border-box; color: var(--flora-white-template); font-family: manrope, "manrope Fallback"; font-weight: 300; }
.flora-trellis-web-communities_own .flora-page__title { margin: 0 0 var(--flora-grid-step); color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-20)); font-weight: 300; line-height: 1.2; letter-spacing: calc(0.2px * var(--flora-grid-s)); }
.flora-trellis-web-communities_own .flora-page__empty { margin: 0; padding: calc(2 * var(--flora-grid-step)) calc(4 * var(--flora-grid-step-fine)); color: var(--flora-signal); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1.45; letter-spacing: var(--flora-tracking-15); }
.flora-trellis-web-communities_own .flora-page__empty .flora-nav-link { padding: 0; color: var(--flora-accent); text-decoration: underline; text-underline-offset: var(--flora-sPx-3); }
.flora-trellis-web-communities_own .flora-page__empty .flora-nav-link:hover { color: var(--flora-white-template); }
/* Client trellis: /communities scopes the generated web-communities box
   classes. The top block mirrors the source search header, browse tabs and
   create affordance; list rows mirror the source people-style rows with the
   round avatar, name and member counter. */
.flora-page.flora-trellis-web-communities { display: flex; flex-direction: column; inline-size: min(100%, calc(52 * var(--flora-grid-step))); max-inline-size: none; margin: 0 auto; padding: calc(2 * var(--flora-grid-step)) 0 calc(4 * var(--flora-grid-step)); box-sizing: border-box; color: var(--flora-white-template); font-family: manrope, "manrope Fallback"; font-weight: 300; }
.flora-trellis-web-communities .flora-page__title { margin: 0 0 calc(1.5 * var(--flora-grid-step)); padding-inline: var(--flora-grid-step); color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-20)); font-weight: 300; line-height: 1.2; letter-spacing: calc(0.2px * var(--flora-grid-s)); }
.flora-trellis-web-communities .flora-communities__top { display: flex; flex-direction: column; margin-bottom: calc(1.5 * var(--flora-grid-step)); border-block-end: 1px solid rgba(var(--flora-white-template-rgb), 0.08); }
.flora-trellis-web-communities .flora-communities__search-header { padding: calc(1.5 * var(--flora-grid-step)) var(--flora-grid-step) var(--flora-grid-step); }
.flora-trellis-web-communities .flora-communities__search-box { display: flex; align-items: center; gap: calc(2 * var(--flora-grid-step-fine)); inline-size: 100%; block-size: calc(3 * var(--flora-grid-step)); padding: 0 calc(var(--flora-grid-step) - 1px); box-sizing: border-box; border: 1px solid var(--flora-accent-dark); border-radius: var(--flora-sPx-12); background: transparent; }
.flora-trellis-web-communities .flora-communities__search-icon { inline-size: var(--flora-sPx-20); block-size: var(--flora-sPx-20); flex-shrink: 0; color: var(--flora-gray); }
.flora-trellis-web-communities .flora-communities__search-input { flex: 1; min-inline-size: 0; min-block-size: 0; margin: 0; padding: 0; border: none; outline: none; background: transparent; color: var(--flora-white-template); font-family: inherit; font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1; letter-spacing: var(--flora-tracking-15); }
.flora-trellis-web-communities .flora-communities__search-input::placeholder { color: var(--flora-gray); }
.flora-trellis-web-communities .flora-communities__filters { display: flex; align-items: center; justify-content: space-between; gap: var(--flora-grid-step); padding: 0 var(--flora-grid-step); }
.flora-trellis-web-communities .flora-communities__tabs { display: flex; align-items: center; gap: 0; padding: 0; }
.flora-trellis-web-communities .flora-communities__tab { position: relative; display: inline-flex; align-items: center; justify-content: center; block-size: calc(2 * var(--flora-grid-step) + var(--flora-grid-step-fine)); padding: 0 calc(2 * var(--flora-grid-step)); border-radius: 999px; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); line-height: 1; white-space: nowrap; }
.flora-trellis-web-communities .flora-communities__tab--active { color: var(--flora-accent); }
.flora-trellis-web-communities .flora-communities__create { margin: 0; padding: 0 0 0 var(--flora-grid-step); border: none; background: transparent; color: var(--flora-gray); font-family: inherit; font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1; letter-spacing: var(--flora-tracking-15); white-space: nowrap; cursor: default; }
.flora-trellis-web-communities .flora-communities__list { display: flex; flex-direction: column; margin: 0; padding: 0; list-style: none; }
.flora-trellis-web-communities .flora-communities__card { position: relative; display: flex; align-items: center; gap: var(--flora-grid-step); margin: 0; padding: calc(2 * var(--flora-grid-step) - 1px) var(--flora-grid-step) calc(2 * var(--flora-grid-step) - var(--flora-sPx-2)); border-block-end: 1px solid rgba(var(--flora-white-template-rgb), 0.06); transition: background 0.15s; }
.flora-trellis-web-communities .flora-communities__card:hover { background: rgba(var(--flora-white-template-rgb), 0.04); }
.flora-trellis-web-communities .flora-communities__row { flex: 1; min-inline-size: 0; display: flex; align-items: center; gap: var(--flora-grid-step); color: inherit; text-decoration: none; }
.flora-trellis-web-communities .flora-communities__row:hover { color: inherit; }
.flora-trellis-web-communities .flora-communities__avatar-wrap { position: relative; flex-shrink: 0; inline-size: calc(3 * var(--flora-grid-step)); block-size: calc(3 * var(--flora-grid-step)); }
.flora-trellis-web-communities .flora-communities__avatar-wrap .flora-ui-avatar { inline-size: 100%; block-size: 100%; border-radius: 50%; overflow: hidden; }
.flora-trellis-web-communities .flora-communities__avatar-wrap .flora-ui-avatar__image { display: block; inline-size: 100%; block-size: 100%; border-radius: 50%; object-fit: cover; }
.flora-trellis-web-communities .flora-communities__avatar-wrap .flora-ui-avatar__initials { inline-size: 100%; block-size: 100%; font-size: calc(3 * var(--flora-grid-step) * 0.36); font-weight: 300; letter-spacing: calc(3 * var(--flora-grid-step) * 0.01067); }
.flora-trellis-web-communities .flora-communities__body { min-inline-size: 0; flex: 1; display: flex; flex-direction: column; gap: var(--flora-grid-step-fine); }
.flora-trellis-web-communities .flora-communities__name { overflow: hidden; color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); line-height: 1.2; text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-communities .flora-communities__members { overflow: hidden; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); line-height: 1.2; text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-communities .flora-communities__empty { margin: 0; padding: calc(2 * var(--flora-grid-step)) calc(4 * var(--flora-grid-step-fine)); color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1.45; letter-spacing: var(--flora-tracking-15); }
.flora-trellis-web-communities .flora-communities__empty[hidden] { display: none; }
.flora-trellis-web-communities .flora-communities__own { margin: calc(2 * var(--flora-grid-step)) 0 0; padding: 0 var(--flora-grid-step); }
.flora-trellis-web-communities .flora-communities__own .flora-nav-link { padding: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); text-decoration: none; }
.flora-trellis-web-communities .flora-communities__own .flora-nav-link:hover { color: var(--flora-accent); }
/* Client trellis: /communities/{slug} scopes the generated web-community box
   classes. The page mirrors the source community profile header: cover, round
   avatar with the name, member counter, optional privacy note, action buttons
   and the link back to the list. */
.flora-page.flora-trellis-web-community { display: flex; flex-direction: column; inline-size: min(100%, calc(54 * var(--flora-grid-step))); max-inline-size: none; margin: 0 auto; padding: 0 0 calc(3 * var(--flora-grid-step)); box-sizing: border-box; color: var(--flora-white-template); font-family: manrope, "manrope Fallback"; font-weight: 300; }
.flora-trellis-web-community .flora-community__header { position: relative; padding-top: calc(7 * var(--flora-grid-step)); }
.flora-trellis-web-community .flora-community__cover { position: absolute; inset-inline: 0; top: 0; block-size: calc(8 * var(--flora-grid-step)); border-radius: var(--flora-sPx-12); background: var(--flora-accent-dark); pointer-events: none; }
.flora-trellis-web-community .flora-community__info { position: relative; display: flex; align-items: flex-start; gap: var(--flora-grid-step); padding: 0 var(--flora-grid-step) calc(2 * var(--flora-grid-step)) var(--flora-grid-step-fine); margin-top: calc(-1 * var(--flora-grid-step)); }
.flora-trellis-web-community .flora-community__avatar-wrap { position: relative; flex-shrink: 0; box-sizing: border-box; inline-size: calc(6 * var(--flora-grid-step) + 2 * var(--flora-sPx-4)); block-size: calc(6 * var(--flora-grid-step) + 2 * var(--flora-sPx-4)); min-inline-size: calc(6 * var(--flora-grid-step) + 2 * var(--flora-sPx-4)); min-block-size: calc(6 * var(--flora-grid-step) + 2 * var(--flora-sPx-4)); border: var(--flora-sPx-4) solid var(--flora-bg); border-radius: 50%; background: var(--flora-accent-dark); overflow: hidden; }
.flora-trellis-web-community .flora-community__avatar-wrap .flora-ui-avatar { inline-size: 100%; block-size: 100%; border-radius: 50%; overflow: hidden; }
.flora-trellis-web-community .flora-community__avatar-wrap .flora-ui-avatar__image { display: block; inline-size: 100%; block-size: 100%; border-radius: 50%; object-fit: cover; }
.flora-trellis-web-community .flora-community__avatar-wrap .flora-ui-avatar__initials { inline-size: 100%; block-size: 100%; font-size: calc(6 * var(--flora-grid-step) * 0.36); font-weight: 300; letter-spacing: calc(6 * var(--flora-grid-step) * 0.01067); }
.flora-trellis-web-community .flora-community__details { display: flex; flex-direction: column; gap: calc(0.5 * var(--flora-grid-step)); min-inline-size: 0; flex: 1; padding-top: calc(3 * var(--flora-grid-step)); }
.flora-trellis-web-community .flora-community__details .flora-page__title { margin: 0; color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-20)); font-weight: 300; line-height: 1.2; }
.flora-trellis-web-community .flora-community__members { display: flex; align-items: baseline; gap: var(--flora-grid-step-fine); margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-14)); letter-spacing: var(--flora-tracking-15); line-height: 1; }
.flora-trellis-web-community .flora-community__members strong { color: var(--flora-white-template); font-weight: 400; }
.flora-trellis-web-community .flora-community__privacy { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1.4; }
.flora-trellis-web-community .flora-community__privacy[hidden] { display: block; visibility: hidden; }
.flora-trellis-web-community .flora-community__actions { display: flex; flex-wrap: wrap; align-items: center; gap: var(--flora-grid-step); margin-top: calc(2 * var(--flora-grid-step)); }
.flora-trellis-web-community .flora-community__action { display: inline-flex; align-items: center; justify-content: center; box-sizing: border-box; block-size: calc(3 * var(--flora-grid-step) - var(--flora-grid-step-fine)); padding: 0 calc(4 * var(--flora-grid-step-fine)); border: 1px solid color-mix(in srgb, var(--flora-accent) 40%, transparent); border-radius: calc(2 * var(--flora-grid-step-fine)); background: transparent; color: var(--flora-accent); font-family: inherit; font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1.25; letter-spacing: var(--flora-tracking-15); text-decoration: none; white-space: nowrap; cursor: pointer; transition: background 0.15s ease; }
.flora-trellis-web-community .flora-community__action:hover { background: color-mix(in srgb, var(--flora-accent) 10%, transparent); }
.flora-trellis-web-community .flora-community__action--secondary { color: var(--flora-gray); border-color: rgba(var(--flora-white-template-rgb), 0.2); }
.flora-trellis-web-community .flora-community__action--secondary:hover { color: var(--flora-accent); border-color: color-mix(in srgb, var(--flora-accent) 30%, transparent); background: color-mix(in srgb, var(--flora-accent) 10%, transparent); }
.flora-trellis-web-community .flora-profile__back { margin: calc(3 * var(--flora-grid-step)) var(--flora-grid-step) 0; }
.flora-trellis-web-community .flora-profile__back .flora-nav-link { padding: 0; color: var(--flora-gray); text-decoration: none; }
.flora-trellis-web-community .flora-profile__back .flora-nav-link:hover { color: var(--flora-accent); }
/* Client trellis: /communities/{slug}/settings scopes the generated
   web-community_settings box classes. The page is the read-only adaptation of
   the source owner-only settings tabs: all three sections render at once, so
   the tab links are in-page anchors; fields mirror the source read-only inputs,
   the privacy card mirrors the source switch card and the danger action keeps
   the source destructive button styling. */
.flora-page.flora-trellis-web-community_settings { display: flex; flex-direction: column; inline-size: min(100%, calc(54 * var(--flora-grid-step))); max-inline-size: none; margin: 0 auto; padding: 0 0 calc(3 * var(--flora-grid-step)); box-sizing: border-box; color: var(--flora-white-template); font-family: manrope, "manrope Fallback"; font-weight: 300; }
.flora-trellis-web-community_settings .flora-page__title { margin: 0 0 var(--flora-grid-step); color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-20)); font-weight: 300; line-height: 1.2; }
.flora-trellis-web-community_settings .flora-community-settings__tabs { display: flex; flex-wrap: wrap; align-items: center; gap: var(--flora-grid-step-fine); margin: calc(1 * var(--flora-grid-step)) 0 0; }
.flora-trellis-web-community_settings .flora-community-settings__tab { display: inline-flex; align-items: center; inline-size: auto; min-block-size: calc(8 * var(--flora-grid-step-fine)); padding: 0 calc(2 * var(--flora-grid-step-fine)); border-radius: var(--flora-sPx-8); color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1; letter-spacing: var(--flora-tracking-15); text-decoration: none; white-space: nowrap; transition: color 0.15s ease, background-color 0.15s ease; }
.flora-trellis-web-community_settings .flora-community-settings__tab:hover { color: rgba(var(--flora-white-template-rgb), 0.86); background: rgba(var(--flora-white-template-rgb), 0.06); }
.flora-trellis-web-community_settings .flora-community-settings__tab--active { color: var(--flora-accent); background: color-mix(in srgb, var(--flora-accent) 12%, transparent); }
.flora-trellis-web-community_settings .flora-community-settings__heading { position: relative; margin: calc(2.5 * var(--flora-grid-step)) 0 var(--flora-grid-step); padding-block-end: calc(var(--flora-grid-step) - 1px); color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-16)); font-weight: 400; line-height: calc(2 * var(--flora-grid-step)); letter-spacing: var(--flora-tracking-16); }
.flora-trellis-web-community_settings .flora-community-settings__heading::after { content: ""; position: absolute; inset-inline: 0; bottom: 0; block-size: 1px; background: rgba(var(--flora-white-template-rgb), 0.08); pointer-events: none; }
.flora-trellis-web-community_settings .flora-community-settings__fields { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: calc(2 * var(--flora-grid-step)); align-items: start; }
.flora-trellis-web-community_settings .flora-community-settings__field { display: flex; flex-direction: column; gap: 0; min-inline-size: 0; margin: 0; }
.flora-trellis-web-community_settings .flora-community-settings__label { display: flex; align-items: flex-end; box-sizing: border-box; block-size: calc(2 * var(--flora-grid-step)); padding: 0 0 var(--flora-grid-step-fine) var(--flora-sPx-2); color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-13)); font-weight: 300; line-height: 1; letter-spacing: var(--flora-tracking-15); }
.flora-trellis-web-community_settings .flora-community-settings__value { display: flex; align-items: center; box-sizing: border-box; block-size: calc(3 * var(--flora-grid-step)); padding: 0 calc(1 * var(--flora-grid-step)); border: 1px solid rgba(var(--flora-white-template-rgb), 0.15); border-radius: var(--flora-sPx-10); overflow: hidden; color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: calc(3 * var(--flora-grid-step) - 2px); text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-community_settings .flora-community-settings__hint { grid-column: 1 / -1; margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-12)); font-weight: 300; line-height: 1.4; }
.flora-trellis-web-community_settings .flora-community-settings__card { display: flex; align-items: center; justify-content: space-between; gap: calc(2 * var(--flora-grid-step)); box-sizing: border-box; min-block-size: calc(5 * var(--flora-grid-step)); padding: calc(1 * var(--flora-grid-step)) calc(1.5 * var(--flora-grid-step)); border: 1px solid rgba(var(--flora-white-template-rgb), 0.08); border-radius: var(--flora-sPx-12); background: color-mix(in srgb, var(--flora-white-template) 2%, var(--flora-bg)); }
.flora-trellis-web-community_settings .flora-community-settings__card-info { display: flex; flex-direction: column; gap: var(--flora-grid-step-fine); min-inline-size: 0; }
.flora-trellis-web-community_settings .flora-community-settings__card-title { margin: 0; color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-15)); font-weight: 400; line-height: calc(1 * var(--flora-grid-step)); }
.flora-trellis-web-community_settings .flora-community-settings__card-desc { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-13)); font-weight: 300; line-height: calc(1 * var(--flora-grid-step)); }
.flora-trellis-web-community_settings .flora-community-settings__toggle { position: relative; display: inline-flex; flex: none; align-items: center; margin: 0; padding: 0; cursor: default; }
.flora-trellis-web-community_settings .flora-community-settings__toggle input { position: absolute; inset-inline-start: 0; inset-block-start: 50%; inline-size: 1px; block-size: 1px; margin: 0; padding: 0; opacity: 0; }
.flora-trellis-web-community_settings .flora-community-settings__toggle-track { position: relative; display: block; inline-size: calc(3 * var(--flora-grid-step)); block-size: calc(5 * var(--flora-grid-step-fine)); border-radius: 999px; background: rgba(var(--flora-white-template-rgb), 0.15); transition: background 0.2s ease; }
.flora-trellis-web-community_settings .flora-community-settings__toggle-thumb { position: absolute; top: var(--flora-sPx-2); left: var(--flora-sPx-2); inline-size: calc(5 * var(--flora-grid-step-fine) - var(--flora-sPx-4)); block-size: calc(5 * var(--flora-grid-step-fine) - var(--flora-sPx-4)); border-radius: 50%; background: var(--flora-white-template); transition: transform 0.2s cubic-bezier(0.22, 1, 0.36, 1); }
.flora-trellis-web-community_settings .flora-community-settings__toggle input:checked + .flora-community-settings__toggle-track { background: var(--flora-accent); }
.flora-trellis-web-community_settings .flora-community-settings__toggle input:checked + .flora-community-settings__toggle-track .flora-community-settings__toggle-thumb { transform: translateX(calc(3 * var(--flora-grid-step) - 5 * var(--flora-grid-step-fine))); background: var(--flora-bg); }
.flora-trellis-web-community_settings .flora-community-settings__toggle-state { position: absolute; inline-size: 1px; block-size: 1px; margin: -1px; padding: 0; overflow: hidden; clip-path: inset(50%); white-space: nowrap; border: 0; }
.flora-trellis-web-community_settings .flora-community-settings__danger-hint { display: flex; flex-direction: column; gap: var(--flora-grid-step); }
.flora-trellis-web-community_settings .flora-community-settings__danger-hint .flora-community-settings__card-title { font-size: max(1px, var(--flora-sPx-16)); font-weight: 400; line-height: calc(2 * var(--flora-grid-step)); }
.flora-trellis-web-community_settings .flora-community-settings__danger-action { display: flex; align-items: center; margin-top: calc(1 * var(--flora-grid-step)); }
.flora-trellis-web-community_settings .flora-community-settings__danger { display: inline-flex; align-items: center; justify-content: center; box-sizing: border-box; block-size: calc(3 * var(--flora-grid-step)); padding: 0 calc(2 * var(--flora-grid-step)); border: none; border-radius: var(--flora-sPx-8); background: color-mix(in srgb, #f6a8a8 15%, transparent); color: #f6a8a8; font-family: inherit; font-size: max(1px, var(--flora-sPx-14)); font-weight: 300; line-height: calc(3 * var(--flora-grid-step)); white-space: nowrap; cursor: not-allowed; }
.flora-trellis-web-community_settings .flora-community-settings__danger:disabled { opacity: 0.45; }
.flora-trellis-web-community_settings .flora-profile__back { margin: calc(3 * var(--flora-grid-step)) 0 0; }
.flora-trellis-web-community_settings .flora-profile__back .flora-nav-link { display: inline-flex; align-items: center; padding: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; text-decoration: none; }
.flora-trellis-web-community_settings .flora-profile__back .flora-nav-link:hover { color: var(--flora-accent); }
/* Shared music detail chrome: close link, play glyph, default cover art and
   the genre palette/cover palette tokens. */
.flora-music__close { position: absolute; top: calc(2.5 * var(--flora-grid-step)); inset-inline-end: calc(-1 * var(--flora-grid-step)); display: inline-flex; align-items: center; justify-content: center; inline-size: calc(2 * var(--flora-grid-step) + 2 * var(--flora-grid-step-fine)); block-size: calc(2 * var(--flora-grid-step) + 2 * var(--flora-grid-step-fine)); color: var(--flora-gray); text-decoration: none; transition: color 0.12s ease; }
.flora-music__close:hover { color: var(--flora-signal); }
.flora-music__close-icon { display: block; inline-size: var(--flora-sPx-18); block-size: var(--flora-sPx-18); }
.flora-music__play-icon { display: block; flex-shrink: 0; inline-size: var(--flora-sPx-16); block-size: var(--flora-sPx-16); }
.flora-music__kind-icon { display: block; inline-size: 54%; block-size: 54%; color: rgba(var(--flora-white-template-rgb), 0.92); filter: drop-shadow(0 1px var(--flora-sPx-6) rgba(0, 0, 0, 0.45)); pointer-events: none; }
.flora-music__art-svg { display: block; inline-size: 100%; block-size: 100%; }
.flora-trellis-web-music_genre [data-cover="wine"],
.flora-trellis-web-music_subgenre [data-cover="wine"],
.flora-trellis-web-music_artist [data-cover="wine"],
.flora-trellis-web-music_playlist [data-cover="wine"] { --cover-color: #5a3540; }
.flora-trellis-web-music_genre [data-cover="ember"],
.flora-trellis-web-music_subgenre [data-cover="ember"],
.flora-trellis-web-music_artist [data-cover="ember"],
.flora-trellis-web-music_playlist [data-cover="ember"] { --cover-color: #5c423c; }
.flora-trellis-web-music_genre [data-cover="clay"],
.flora-trellis-web-music_subgenre [data-cover="clay"],
.flora-trellis-web-music_artist [data-cover="clay"],
.flora-trellis-web-music_playlist [data-cover="clay"] { --cover-color: #7a5c45; }
.flora-trellis-web-music_genre [data-cover="ochre"],
.flora-trellis-web-music_subgenre [data-cover="ochre"],
.flora-trellis-web-music_artist [data-cover="ochre"],
.flora-trellis-web-music_playlist [data-cover="ochre"] { --cover-color: #655c38; }
.flora-trellis-web-music_genre [data-cover="forest"],
.flora-trellis-web-music_subgenre [data-cover="forest"],
.flora-trellis-web-music_artist [data-cover="forest"],
.flora-trellis-web-music_playlist [data-cover="forest"] { --cover-color: #303132; }
.flora-trellis-web-music_genre [data-cover="slate"],
.flora-trellis-web-music_subgenre [data-cover="slate"],
.flora-trellis-web-music_artist [data-cover="slate"],
.flora-trellis-web-music_playlist [data-cover="slate"] { --cover-color: #3d4a5c; }
.flora-trellis-web-music_genre [data-cover="dusk"],
.flora-trellis-web-music_subgenre [data-cover="dusk"],
.flora-trellis-web-music_artist [data-cover="dusk"],
.flora-trellis-web-music_playlist [data-cover="dusk"] { --cover-color: #4a3d5a; }
.flora-trellis-web-music_genre [data-cover="ink"],
.flora-trellis-web-music_subgenre [data-cover="ink"],
.flora-trellis-web-music_artist [data-cover="ink"],
.flora-trellis-web-music_playlist [data-cover="ink"] { --cover-color: #1a1a22; }
.flora-trellis-web-music [data-genre="pop"],
.flora-trellis-web-music_genre [data-genre="pop"],
.flora-trellis-web-music_subgenre [data-genre="pop"] { --genre-color: #ff7eb3; }
.flora-trellis-web-music [data-genre="hiphop"],
.flora-trellis-web-music_genre [data-genre="hiphop"],
.flora-trellis-web-music_subgenre [data-genre="hiphop"] { --genre-color: #ff9966; }
.flora-trellis-web-music [data-genre="rnb"],
.flora-trellis-web-music_genre [data-genre="rnb"],
.flora-trellis-web-music_subgenre [data-genre="rnb"] { --genre-color: #c471ed; }
.flora-trellis-web-music [data-genre="rock"],
.flora-trellis-web-music_genre [data-genre="rock"],
.flora-trellis-web-music_subgenre [data-genre="rock"] { --genre-color: #ff4b1f; }
.flora-trellis-web-music [data-genre="electronics"],
.flora-trellis-web-music_genre [data-genre="electronics"],
.flora-trellis-web-music_subgenre [data-genre="electronics"] { --genre-color: var(--flora-accent); }
.flora-trellis-web-music [data-genre="folk"],
.flora-trellis-web-music_genre [data-genre="folk"],
.flora-trellis-web-music_subgenre [data-genre="folk"] { --genre-color: #f6d365; }
.flora-trellis-web-music [data-genre="jazz"],
.flora-trellis-web-music_genre [data-genre="jazz"],
.flora-trellis-web-music_subgenre [data-genre="jazz"] { --genre-color: #2193b0; }
.flora-trellis-web-music [data-genre="instrumental"],
.flora-trellis-web-music_genre [data-genre="instrumental"],
.flora-trellis-web-music_subgenre [data-genre="instrumental"] { --genre-color: #4facfe; }
/* Client trellis: /music/genre/{genreId} and
   /music/genre/{genreId}/{subgenreId} share the genre view and scope the
   generated web-music_genre / web-music_subgenre box classes. The page is the
   source genre view: the genre cover tile with its palette art, the kicker and
   title, the subgenre chips and the track card carousels. */
.flora-page.flora-trellis-web-music_genre,
.flora-page.flora-trellis-web-music_subgenre { position: relative; display: flex; flex-direction: column; inline-size: min(100%, calc(52 * var(--flora-grid-step))); max-inline-size: none; margin: 0 auto; padding: calc(2 * var(--flora-grid-step)) 0 calc(4 * var(--flora-grid-step)); box-sizing: border-box; color: var(--flora-white-template); font-family: manrope, "manrope Fallback"; font-weight: 300; }
.flora-music-genre__hero { display: flex; align-items: stretch; gap: calc(3 * var(--flora-grid-step)); margin-bottom: calc(2 * var(--flora-grid-step)); }
.flora-music-genre__hero-cover { position: relative; flex: 0 0 calc(18 * var(--flora-grid-step)); inline-size: calc(18 * var(--flora-grid-step)); block-size: calc(18 * var(--flora-grid-step)); border-radius: var(--flora-sPx-22); overflow: hidden; background: #101011; box-shadow: 0 var(--flora-sPx-18) calc(var(--flora-sPx-24) + var(--flora-sPx-22)) rgba(0, 0, 0, 0.24); }
.flora-music-genre__hero-bg { position: absolute; inset: 0; z-index: 0; border-radius: inherit; background: linear-gradient(145deg, color-mix(in srgb, var(--genre-color) 22%, #101011) 0%, #101011 100%); }
.flora-music-genre__hero-bg::after { content: ""; position: absolute; inset: 0; background: radial-gradient(circle at 80% 20%, color-mix(in srgb, var(--genre-color) 15%, transparent) 0%, transparent 60%); }
.flora-music-genre__hero-art { position: absolute; inset: 0; z-index: 1; display: block; opacity: 0.9; mix-blend-mode: screen; pointer-events: none; }
.flora-music-genre__heading { display: flex; flex-direction: column; justify-content: flex-start; flex: 1 1 auto; min-inline-size: 0; padding: calc(1 * var(--flora-grid-step)) 0; box-sizing: border-box; }
.flora-music-genre__kicker { margin: 0 0 calc(0.5 * var(--flora-grid-step)); color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); line-height: 1.2; }
.flora-music-genre__title { margin: 0; color: var(--flora-white-template); font-size: max(1px, calc(var(--flora-sPx-24) + var(--flora-sPx-12))); font-weight: 400; line-height: 1.08; letter-spacing: -0.02em; overflow-wrap: anywhere; }
.flora-music-genre__chips { display: flex; align-items: center; gap: calc(2 * var(--flora-grid-step-fine)); margin: 0 0 calc(2 * var(--flora-grid-step)); padding: 0 0 calc(1 * var(--flora-grid-step)); overflow-x: auto; overflow-y: hidden; scrollbar-width: none; }
.flora-music-genre__chips::-webkit-scrollbar { display: none; }
.flora-music-genre__chip { flex: 0 0 auto; display: inline-flex; align-items: center; justify-content: center; min-block-size: calc(2 * var(--flora-grid-step) + var(--flora-grid-step-fine)); padding: 0 calc(1.5 * var(--flora-grid-step)); border: 1px solid rgba(var(--flora-white-template-rgb), 0.08); border-radius: calc(64 * var(--flora-grid-step)); background: rgba(var(--flora-white-template-rgb), 0.04); color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); line-height: 1; text-decoration: none; white-space: nowrap; transition: border-color 0.2s ease, background 0.2s ease, color 0.2s ease; }
.flora-music-genre__chip:hover { color: var(--flora-gray-hover); border-color: rgba(var(--flora-white-template-rgb), 0.16); background: rgba(var(--flora-white-template-rgb), 0.07); }
.flora-music-genre__chip--active,
.flora-music-genre__chip--active:hover { color: var(--flora-on-accent); border-color: var(--flora-accent); background: var(--flora-accent); }
.flora-music-genre__collection { display: flex; flex-direction: column; min-inline-size: 0; margin: 0; }
.flora-music-genre__collection + .flora-music-genre__collection { margin-top: calc(3 * var(--flora-grid-step) - var(--flora-sPx-10)); }
.flora-music-genre__collection-title { margin: 0 0 calc(1.25 * var(--flora-grid-step) - 1px); color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-20)); font-weight: 300; line-height: 1.2; letter-spacing: calc(0.57px * var(--flora-grid-s)); }
.flora-music-genre__tracks { display: flex; gap: calc(3 * var(--flora-grid-step-fine)); margin: 0; padding: var(--flora-sPx-4) 0 calc(2 * var(--flora-grid-step-fine)); list-style: none; overflow-x: auto; overflow-y: hidden; overscroll-behavior-x: contain; scrollbar-width: none; scroll-snap-type: x proximity; }
.flora-music-genre__tracks::-webkit-scrollbar { display: none; }
.flora-music-genre__track { flex: 0 0 calc(11 * var(--flora-grid-step)); inline-size: calc(11 * var(--flora-grid-step)); display: flex; flex-direction: column; min-inline-size: 0; margin: 0; padding: 0; scroll-snap-align: start; }
.flora-music-genre__cover { position: relative; display: block; inline-size: 100%; block-size: calc(11 * var(--flora-grid-step)); margin: 0; padding: 0; border: none; border-radius: var(--flora-sPx-16); overflow: hidden; background: transparent; color: inherit; font: inherit; text-align: left; cursor: pointer; box-shadow: inset 0 0 0 1px rgba(var(--flora-white-template-rgb), 0.08); transition: transform 0.2s var(--flora-ease-out), box-shadow 0.2s var(--flora-ease-out); }
.flora-music-genre__cover:hover,
.flora-music-genre__cover:focus-visible { transform: translateY(calc(-1 * var(--flora-sPx-2))); box-shadow: inset 0 0 0 1px rgba(var(--flora-white-template-rgb), 0.12), 0 var(--flora-sPx-14) calc(var(--flora-sPx-24) + var(--flora-sPx-4)) rgba(0, 0, 0, 0.22); }
.flora-music-genre__cover::after { content: ""; position: absolute; inset: 0; z-index: 1; background: linear-gradient(180deg, transparent 40%, rgba(0, 0, 0, 0.58) 100%); opacity: 0.7; pointer-events: none; }
.flora-music-genre__cover-art { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; background-color: var(--cover-color, var(--flora-accent-dark)); }
.flora-music-genre__cover-time { position: absolute; right: calc(2 * var(--flora-grid-step-fine)); bottom: calc(2 * var(--flora-grid-step-fine)); z-index: 2; padding: 1px calc(2 * var(--flora-grid-step-fine)); border-radius: calc(100 * var(--flora-grid-step)); background: rgba(0, 0, 0, 0.45); color: rgba(242, 244, 246, 0.96); font-size: max(1px, var(--flora-sPx-12)); line-height: var(--flora-sPx-18); letter-spacing: calc(0.36px * var(--flora-grid-s)); pointer-events: none; }
.flora-music-genre__play { position: absolute; left: 50%; top: 50%; z-index: 3; display: grid; place-items: center; inline-size: calc(6 * var(--flora-grid-step-fine)); block-size: calc(6 * var(--flora-grid-step-fine)); border-radius: 50%; background: color-mix(in srgb, #000 42%, transparent); color: var(--flora-white-template); box-shadow: inset 0 0 0 1px rgba(var(--flora-white-template-rgb), 0.12); opacity: 0; transform: translate(-50%, -50%) scale(0.92); transition: opacity 0.2s var(--flora-ease-out), transform 0.2s var(--flora-ease-out); }
.flora-music-genre__play::before { content: ""; inline-size: 0; block-size: 0; border-top: var(--flora-grid-step-fine) solid transparent; border-bottom: var(--flora-grid-step-fine) solid transparent; border-left: var(--flora-sPx-8) solid currentColor; }
.flora-music-genre__cover:hover .flora-music-genre__play,
.flora-music-genre__cover:focus-visible .flora-music-genre__play { opacity: 1; transform: translate(-50%, -50%) scale(1); }
.flora-music-genre__track-body { display: flex; flex-direction: column; gap: calc(0.5 * var(--flora-grid-step-fine)); padding-top: calc(1 * var(--flora-grid-step-fine)); min-inline-size: 0; }
.flora-music-genre__track-title { overflow: hidden; color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-15)); font-weight: 400; line-height: 1.24; letter-spacing: var(--flora-tracking-15); text-overflow: ellipsis; white-space: nowrap; }
.flora-music-genre__track-artist { overflow: hidden; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1.2; letter-spacing: var(--flora-tracking-15); text-overflow: ellipsis; white-space: nowrap; }
.flora-music-genre__empty { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1.45; letter-spacing: var(--flora-tracking-15); }
/* Client trellis: /music hub. The page is the source music header (title, add
   affordance, search, browse tabs) above the «Жанры» carousel; every genre
   card is a square palette tile with its art and title, linked to its genre
   page. */
.flora-page.flora-trellis-web-music { display: flex; flex-direction: column; inline-size: min(100%, calc(52 * var(--flora-grid-step))); max-inline-size: none; margin: 0 auto; padding: calc(2 * var(--flora-grid-step)) 0 calc(4 * var(--flora-grid-step)); box-sizing: border-box; color: var(--flora-white-template); font-family: manrope, "manrope Fallback"; font-weight: 300; }
.flora-trellis-web-music .flora-music__heading { display: flex; align-items: center; justify-content: space-between; gap: var(--flora-grid-step); margin: 0 0 calc(1.5 * var(--flora-grid-step)); padding: 0 var(--flora-grid-step); }
.flora-trellis-web-music .flora-music__title { margin: 0; color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-20)); font-weight: 300; line-height: 1.2; letter-spacing: calc(0.2px * var(--flora-grid-s)); }
.flora-trellis-web-music .flora-music__add { display: inline-flex; align-items: center; gap: calc(2 * var(--flora-grid-step-fine)); color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); line-height: 1; white-space: nowrap; }
.flora-trellis-web-music .flora-music__add-btn { display: grid; place-items: center; inline-size: calc(2 * var(--flora-grid-step)); block-size: calc(2 * var(--flora-grid-step)); margin: 0; padding: 0; border: none; background: transparent; color: var(--flora-accent); cursor: pointer; }
.flora-trellis-web-music .flora-music__add-icon { display: block; inline-size: var(--flora-sPx-20); block-size: var(--flora-sPx-20); }
.flora-trellis-web-music .flora-music__search { padding: 0 var(--flora-grid-step); margin: 0 0 calc(1.5 * var(--flora-grid-step)); }
.flora-trellis-web-music .flora-music__search-box { display: flex; align-items: center; gap: calc(2 * var(--flora-grid-step-fine)); box-sizing: border-box; inline-size: 100%; block-size: calc(3 * var(--flora-grid-step)); padding: 0 calc(var(--flora-grid-step) - 1px); border: 1px solid var(--flora-accent-dark); border-radius: var(--flora-sPx-12); background: transparent; }
.flora-trellis-web-music .flora-music__search-icon { inline-size: var(--flora-sPx-20); block-size: var(--flora-sPx-20); flex-shrink: 0; color: var(--flora-gray); }
.flora-trellis-web-music .flora-music__search-input { flex: 1; min-inline-size: 0; min-block-size: 0; margin: 0; padding: 0; border: none; outline: none; background: transparent; color: var(--flora-white-template); font-family: inherit; font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1; letter-spacing: var(--flora-tracking-15); }
.flora-trellis-web-music .flora-music__search-input::placeholder { color: var(--flora-gray); }
.flora-trellis-web-music .flora-music__tabs { display: flex; align-items: center; gap: 0; padding: 0 var(--flora-grid-step); margin: 0 0 calc(2 * var(--flora-grid-step)); }
.flora-trellis-web-music .flora-music__tab { position: relative; display: inline-flex; align-items: center; justify-content: center; block-size: calc(2 * var(--flora-grid-step) + var(--flora-grid-step-fine)); padding: 0 calc(2 * var(--flora-grid-step)); border-radius: calc(64 * var(--flora-grid-step)); color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); line-height: 1; white-space: nowrap; }
.flora-trellis-web-music .flora-music__tab--active { color: var(--flora-accent); }
.flora-trellis-web-music .flora-music__tab--active::after { content: ""; position: absolute; inset-inline: 0; bottom: calc(-1 * var(--flora-sPx-2)); block-size: var(--flora-sPx-2); border-radius: 999px; background: var(--flora-accent); }
.flora-trellis-web-music .flora-music__genres-heading { display: flex; align-items: center; justify-content: space-between; gap: var(--flora-grid-step); margin: 0 0 calc(1.5 * var(--flora-grid-step)); padding: 0 var(--flora-grid-step); }
.flora-trellis-web-music .flora-music__genres-title { margin: 0; color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-20)); font-weight: 300; line-height: 1.2; letter-spacing: calc(0.57px * var(--flora-grid-s)); }
.flora-trellis-web-music .flora-music__genres-nav { display: flex; align-items: center; gap: calc(2 * var(--flora-grid-step-fine)); flex-shrink: 0; transform: translateX(calc(-1 * var(--flora-grid-step))); }
.flora-trellis-web-music .flora-music__genres-nav-btn { display: grid; place-items: center; inline-size: calc(2 * var(--flora-grid-step)); block-size: calc(2 * var(--flora-grid-step)); margin: 0; padding: 0; border: 1px solid color-mix(in srgb, var(--flora-accent) 28%, transparent); border-radius: 50%; background: transparent; color: var(--flora-accent); cursor: pointer; }
.flora-trellis-web-music .flora-music__genres-nav-btn--inactive { opacity: 0.28; border-color: rgba(var(--flora-white-template-rgb), 0.08); color: var(--flora-gray); cursor: default; }
.flora-trellis-web-music .flora-music__genres-nav-icon { display: block; inline-size: var(--flora-sPx-18); block-size: var(--flora-sPx-18); }
.flora-trellis-web-music .flora-music__genres { display: flex; flex-direction: row; align-items: flex-start; gap: calc(4 * var(--flora-grid-step-fine)); margin: 0; padding: var(--flora-sPx-4) var(--flora-grid-step) calc(var(--flora-sPx-12) + 4 * var(--flora-grid-step-fine)); overflow-x: auto; overflow-y: hidden; overscroll-behavior-x: contain; scrollbar-width: none; scroll-snap-type: x mandatory; }
.flora-trellis-web-music .flora-music__genres::-webkit-scrollbar { display: none; }
.flora-trellis-web-music .flora-music__genre { position: relative; flex: 0 0 calc(12 * var(--flora-grid-step)); inline-size: calc(12 * var(--flora-grid-step)); block-size: calc(12 * var(--flora-grid-step)); box-sizing: border-box; display: flex; flex-direction: column; align-items: flex-start; justify-content: flex-end; padding: calc(1.2 * var(--flora-grid-step)); overflow: hidden; border-radius: var(--flora-sPx-16); background: #101011; color: inherit; text-align: left; text-decoration: none; scroll-snap-align: start; transition: transform 0.3s var(--flora-ease-out), box-shadow 0.3s var(--flora-ease-out); }
.flora-trellis-web-music .flora-music__genre:hover,
.flora-trellis-web-music .flora-music__genre:focus-visible { transform: translateY(calc(-1 * var(--flora-sPx-4))); box-shadow: 0 var(--flora-sPx-12) var(--flora-sPx-24) rgba(0, 0, 0, 0.2); color: inherit; }
.flora-trellis-web-music .flora-music__genre-bg { position: absolute; inset: 0; z-index: 0; border-radius: inherit; background: linear-gradient(145deg, color-mix(in srgb, var(--genre-color) 22%, #101011) 0%, #101011 100%); }
.flora-trellis-web-music .flora-music__genre-bg::after { content: ""; position: absolute; inset: 0; background: radial-gradient(circle at 80% 20%, color-mix(in srgb, var(--genre-color) 15%, transparent) 0%, transparent 60%); }
.flora-trellis-web-music .flora-music__genre-art { position: absolute; inset: 0; z-index: 1; display: block; opacity: 0.7; pointer-events: none; transition: transform 0.4s var(--flora-ease-out), opacity 0.4s var(--flora-ease-out); }
.flora-trellis-web-music .flora-music__genre:hover .flora-music__genre-art,
.flora-trellis-web-music .flora-music__genre:focus-visible .flora-music__genre-art { transform: scale(1.05); opacity: 1; }
.flora-trellis-web-music .flora-music__genre-title { position: relative; z-index: 2; color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-16)); font-weight: 400; line-height: 1.2; letter-spacing: calc(0.2px * var(--flora-grid-s)); }
/* Client trellis: /music/artist/{artistUuid} scopes the generated
   web-music_artist box classes. The page mirrors the source artist hero
   (cover tile with the initial, kicker, name, optional profile link, track
   counter and the inert listen button) above the divider and the first page
   of artist tracks. */
.flora-page.flora-trellis-web-music_artist { position: relative; display: flex; flex-direction: column; inline-size: min(100%, calc(52 * var(--flora-grid-step))); max-inline-size: none; margin: 0 auto; padding: calc(2 * var(--flora-grid-step)) 0 calc(4 * var(--flora-grid-step)); box-sizing: border-box; color: var(--flora-white-template); font-family: manrope, "manrope Fallback"; font-weight: 300; }
.flora-music-artist__hero { display: flex; align-items: flex-start; gap: calc(3 * var(--flora-grid-step)); }
.flora-music-artist__cover { position: relative; flex: 0 0 calc(16 * var(--flora-grid-step)); inline-size: calc(16 * var(--flora-grid-step)); block-size: calc(16 * var(--flora-grid-step)); border-radius: var(--flora-sPx-16); overflow: hidden; border: 1px solid rgba(var(--flora-white-template-rgb), 0.06); background: linear-gradient(145deg, color-mix(in srgb, var(--flora-accent) 24%, #101011) 0%, #101011 100%); display: grid; place-items: center; }
.flora-music-artist__cover::after { content: ""; position: absolute; inset: 0; background: radial-gradient(circle at 76% 18%, color-mix(in srgb, var(--flora-accent) 18%, transparent) 0%, transparent 58%); }
.flora-music-artist__cover-initial { position: relative; z-index: 1; color: var(--flora-accent); font-size: max(1px, calc(3 * var(--flora-sPx-24))); font-weight: 400; line-height: 1; }
.flora-music-artist__side { min-inline-size: 0; flex: 1 1 auto; block-size: calc(16 * var(--flora-grid-step)); display: flex; flex-direction: column; justify-content: space-between; box-sizing: border-box; }
.flora-music-artist__info { display: flex; flex-direction: column; gap: calc(0.5 * var(--flora-grid-step)); margin-top: calc(1 * var(--flora-grid-step)); min-inline-size: 0; }
.flora-music-artist__kicker { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); line-height: 1.2; }
.flora-music-artist__title { margin: 0; color: var(--flora-white-template); font-size: max(1px, calc(var(--flora-sPx-24) + var(--flora-sPx-8))); font-weight: 400; line-height: 1.15; overflow-wrap: anywhere; }
.flora-music-artist__profile { align-self: flex-start; color: var(--flora-accent); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); text-decoration: none; }
.flora-music-artist__profile:hover { color: color-mix(in srgb, var(--flora-accent) 86%, #fff 14%); text-decoration: underline; text-underline-offset: var(--flora-sPx-3); }
.flora-music-artist__meta { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); line-height: 1.2; }
.flora-music-artist__actions { display: flex; align-items: center; gap: var(--flora-grid-step); margin-bottom: calc(1 * var(--flora-grid-step)); }
.flora-music-artist__listen { display: inline-flex; align-items: center; justify-content: center; gap: calc(1 * var(--flora-grid-step-fine)); box-sizing: border-box; block-size: calc(3 * var(--flora-grid-step)); padding: 0 calc(2 * var(--flora-grid-step)); border: 1px solid color-mix(in srgb, var(--flora-accent) 45%, transparent); border-radius: calc(2 * var(--flora-grid-step-fine)); background: transparent; color: var(--flora-accent); font-family: inherit; font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); white-space: nowrap; cursor: pointer; transition: background 0.15s ease; }
.flora-music-artist__listen:hover:not(:disabled) { background: color-mix(in srgb, var(--flora-accent) 12%, transparent); }
.flora-music-artist__listen:disabled { opacity: 0.5; cursor: default; }
.flora-music-artist__divider { margin: calc(2 * var(--flora-grid-step)) 0 0; border: 0; border-block-start: 1px solid rgba(var(--flora-white-template-rgb), 0.08); }
.flora-music-artist__tracks { margin-top: calc(2 * var(--flora-grid-step)); }
.flora-music-artist__empty { margin: 0; padding: calc(2 * var(--flora-grid-step)) 0 0; text-align: center; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1.45; letter-spacing: var(--flora-tracking-15); }
/* Client trellis: /music/playlist/{playlistId} scopes the generated
   web-music_playlist box classes. The page mirrors the source playlist hero
   (variant-coloured cover tile, kicker, title, track counter and the inert
   actions) above the divider and the playlist tracks. */
.flora-page.flora-trellis-web-music_playlist { position: relative; display: flex; flex-direction: column; inline-size: min(100%, calc(52 * var(--flora-grid-step))); max-inline-size: none; margin: 0 auto; padding: calc(2 * var(--flora-grid-step)) 0 calc(4 * var(--flora-grid-step)); box-sizing: border-box; color: var(--flora-white-template); font-family: manrope, "manrope Fallback"; font-weight: 300; }
.flora-music-playlist__hero { display: flex; align-items: flex-start; gap: calc(3 * var(--flora-grid-step)); }
.flora-music-playlist__cover { --playlist-color: var(--cover-color, #7eb8ff); position: relative; flex: 0 0 calc(16 * var(--flora-grid-step)); inline-size: calc(16 * var(--flora-grid-step)); block-size: calc(16 * var(--flora-grid-step)); border-radius: var(--flora-sPx-16); overflow: hidden; border: 1px solid rgba(var(--flora-white-template-rgb), 0.06); background: #101011; }
.flora-music-playlist__cover[data-variant="uploaded"] { --playlist-color: var(--cover-color, var(--flora-accent)); }
.flora-music-playlist__cover[data-variant="uploaded-platform"] { --playlist-color: var(--cover-color, #9db4ff); }
.flora-music-playlist__cover[data-variant="liked"] { --playlist-color: var(--cover-color, #ff7eb3); }
.flora-music-playlist__cover-bg { position: absolute; inset: 0; border-radius: inherit; background: linear-gradient(145deg, color-mix(in srgb, var(--playlist-color) 24%, #101011) 0%, #101011 100%); }
.flora-music-playlist__cover-bg::after { content: ""; position: absolute; inset: 0; background: radial-gradient(circle at 84% 18%, color-mix(in srgb, var(--playlist-color) 18%, transparent) 0%, transparent 58%); }
.flora-music-playlist__side { min-inline-size: 0; flex: 1 1 auto; block-size: calc(16 * var(--flora-grid-step)); display: flex; flex-direction: column; justify-content: space-between; box-sizing: border-box; }
.flora-music-playlist__info { display: flex; flex-direction: column; gap: calc(0.5 * var(--flora-grid-step)); margin-top: calc(1 * var(--flora-grid-step)); min-inline-size: 0; }
.flora-music-playlist__kicker { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); line-height: 1.2; }
.flora-music-playlist__title { margin: 0; color: var(--flora-white-template); font-size: max(1px, calc(var(--flora-sPx-24) + var(--flora-sPx-8))); font-weight: 400; line-height: 1.15; overflow-wrap: anywhere; }
.flora-music-playlist__meta { margin: 0; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); line-height: 1.2; }
.flora-music-playlist__actions { display: flex; align-items: center; gap: var(--flora-grid-step); margin-bottom: calc(1 * var(--flora-grid-step)); }
.flora-music-playlist__listen { display: inline-flex; align-items: center; justify-content: center; gap: calc(1 * var(--flora-grid-step-fine)); box-sizing: border-box; block-size: calc(3 * var(--flora-grid-step)); padding: 0 calc(2 * var(--flora-grid-step)); border: 1px solid color-mix(in srgb, var(--flora-accent) 45%, transparent); border-radius: calc(2 * var(--flora-grid-step-fine)); background: transparent; color: var(--flora-accent); font-family: inherit; font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); white-space: nowrap; cursor: pointer; transition: background 0.15s ease; }
.flora-music-playlist__listen:hover:not(:disabled) { background: color-mix(in srgb, var(--flora-accent) 12%, transparent); }
.flora-music-playlist__listen:disabled { opacity: 0.5; cursor: default; }
.flora-music-playlist__action { display: inline-grid; place-items: center; inline-size: calc(3 * var(--flora-grid-step)); block-size: calc(3 * var(--flora-grid-step)); margin: 0; padding: 0; border: none; border-radius: 50%; background: rgba(var(--flora-white-template-rgb), 0.08); color: var(--flora-white-template); cursor: pointer; transition: transform 0.2s var(--flora-ease-out), background 0.2s var(--flora-ease-out); }
.flora-music-playlist__action:hover { transform: translateY(-1px); background: rgba(var(--flora-white-template-rgb), 0.14); }
.flora-music-playlist__action-icon { display: block; inline-size: calc(var(--flora-sPx-17) + var(--flora-sPx-2)); block-size: calc(var(--flora-sPx-17) + var(--flora-sPx-2)); }
.flora-music-playlist__divider { margin: calc(2 * var(--flora-grid-step)) 0 0; border: 0; border-block-start: 1px solid rgba(var(--flora-white-template-rgb), 0.08); }
.flora-music-playlist__tracks { margin-top: calc(2 * var(--flora-grid-step)); }
.flora-music-playlist__empty { margin: 0; padding: calc(2 * var(--flora-grid-step)) 0 0; text-align: center; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; line-height: 1.45; letter-spacing: var(--flora-tracking-15); }
/* Shared artist/playlist track rows (mirror the source MyMusicTracksList). */
.flora-music-artist__list,
.flora-music-playlist__list { display: flex; flex-direction: column; margin: 0; padding: 0; list-style: none; }
.flora-music-artist__track,
.flora-music-playlist__track { position: relative; display: flex; align-items: center; gap: var(--flora-grid-step); min-inline-size: 0; padding-top: calc(2 * var(--flora-grid-step) - 1px); padding-bottom: calc(2 * var(--flora-grid-step) - 1px); }
.flora-music-artist__track:not(:last-child)::after,
.flora-music-playlist__track:not(:last-child)::after { content: ""; position: absolute; inset-inline: 0; bottom: 0; block-size: 1px; background: rgba(var(--flora-white-template-rgb), 0.06); pointer-events: none; }
.flora-music-artist__track-cover,
.flora-music-playlist__track-cover { position: relative; display: block; flex-shrink: 0; inline-size: calc(3 * var(--flora-grid-step)); block-size: calc(3 * var(--flora-grid-step)); margin: 0; padding: 0; border: none; border-radius: var(--flora-sPx-10); overflow: hidden; background: transparent; cursor: pointer; box-shadow: inset 0 0 0 1px rgba(var(--flora-white-template-rgb), 0.08); }
.flora-music-artist__track-cover-art,
.flora-music-artist__track-cover-art,
.flora-music-playlist__track-cover-art { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; border-radius: inherit; background-color: var(--cover-color, var(--flora-accent-dark)); }
.flora-music-artist__track-cover-overlay,
.flora-music-playlist__track-cover-overlay { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; border-radius: inherit; background: color-mix(in srgb, #000 58%, transparent); opacity: 0; transition: opacity 0.15s ease; pointer-events: none; }
.flora-music-artist__track-cover:hover .flora-music-artist__track-cover-overlay,
.flora-music-artist__track-cover:focus-visible .flora-music-artist__track-cover-overlay,
.flora-music-playlist__track-cover:hover .flora-music-playlist__track-cover-overlay,
.flora-music-playlist__track-cover:focus-visible .flora-music-playlist__track-cover-overlay { opacity: 1; }
.flora-music-artist__track-play,
.flora-music-playlist__track-play { position: relative; display: block; inline-size: calc(4 * var(--flora-grid-step-fine)); block-size: calc(4 * var(--flora-grid-step-fine)); border-radius: 50%; background: var(--flora-bg); }
.flora-music-artist__track-play::before,
.flora-music-playlist__track-play::before { content: ""; position: absolute; left: 54%; top: 50%; inline-size: 0; block-size: 0; border-top: calc(2 * var(--flora-grid-step-fine)) solid transparent; border-bottom: calc(2 * var(--flora-grid-step-fine)) solid transparent; border-left: var(--flora-sPx-6) solid var(--flora-white-template); transform: translate(-50%, -50%); }
.flora-music-artist__track-body,
.flora-music-playlist__track-body { min-inline-size: 0; flex: 1; display: flex; flex-direction: column; gap: calc(0.5 * var(--flora-grid-step-fine)); }
.flora-music-artist__track-title,
.flora-music-playlist__track-title { overflow: hidden; color: var(--flora-white-template); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); line-height: 1.2; text-overflow: ellipsis; white-space: nowrap; }
.flora-music-artist__track-artist,
.flora-music-playlist__track-artist { overflow: hidden; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; letter-spacing: var(--flora-tracking-15); line-height: 1.2; text-overflow: ellipsis; white-space: nowrap; }
.flora-music-artist__track-duration,
.flora-music-playlist__track-duration { margin-inline-start: auto; min-inline-size: calc(4 * var(--flora-grid-step)); text-align: right; color: var(--flora-gray); font-size: max(1px, var(--flora-sPx-15)); font-weight: 300; font-variant-numeric: tabular-nums; letter-spacing: var(--flora-tracking-15); white-space: nowrap; }
@media (max-width: 720px) {
  .flora-page.flora-trellis-web-communities,
  .flora-page.flora-trellis-web-community,
  .flora-page.flora-trellis-web-community_settings,
  .flora-page.flora-trellis-web-communities_own,
  .flora-page.flora-trellis-web-music,
  .flora-page.flora-trellis-web-music_genre,
  .flora-page.flora-trellis-web-music_subgenre,
  .flora-page.flora-trellis-web-music_artist,
  .flora-page.flora-trellis-web-music_playlist { inline-size: 100%; }
  .flora-music-genre__hero,
  .flora-music-artist__hero,
  .flora-music-playlist__hero { flex-direction: column; }
  .flora-music-genre__hero-cover,
  .flora-music-artist__cover,
  .flora-music-playlist__cover { flex-basis: calc(10 * var(--flora-grid-step)); inline-size: calc(10 * var(--flora-grid-step)); block-size: calc(10 * var(--flora-grid-step)); }
  .flora-music-artist__side,
  .flora-music-playlist__side { block-size: auto; inline-size: 100%; }
  .flora-trellis-web-community_settings .flora-community-settings__fields { grid-template-columns: 1fr; }
  .flora-music__close { inset-inline-end: 0; top: calc(1.5 * var(--flora-grid-step)); }
}
/* Client trellis: /messages scopes the generated web-messages box classes. The
   page is the source conversation list shell: the search field, the inert sort
   and sender filters, the archive chip and the empty sentence. The thread,
   folders, create menu and composer stay with the front-door owner; every
   declared box always renders. The box rectangles mirror
   design/layout/web/messages.json. */
.flora-page.flora-trellis-web-messages { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-messages-title { grid-column: 49 / span 288; grid-row: 4 / span 9; }
.flora-trellis-web-messages-search { grid-column: 49 / span 288; grid-row: 16 / span 6; }
.flora-trellis-web-messages-sort { grid-column: 49 / span 75; grid-row: 24 / span 9; }
.flora-trellis-web-messages-filter { grid-column: 130 / span 90; grid-row: 24 / span 9; }
.flora-trellis-web-messages-folders { grid-column: 49 / span 288; grid-row: 36 / span 9; }
.flora-trellis-web-messages-empty { grid-column: 49 / span 288; grid-row: 48 / span 12; }
.flora-trellis-web-messages .flora-page__title,
.flora-trellis-web-messages .flora-trellis-web-messages-search,
.flora-trellis-web-messages .flora-trellis-web-messages-sort,
.flora-trellis-web-messages .flora-trellis-web-messages-filter,
.flora-trellis-web-messages .flora-trellis-web-messages-folders,
.flora-trellis-web-messages .flora-trellis-web-messages-empty { margin: 0; overflow: hidden; }
.flora-trellis-web-messages .flora-page__title { line-height: calc(9 * var(--flora-grid-step-fine)); }
.flora-trellis-web-messages .flora-trellis-web-messages-search { display: grid; align-items: center; }
.flora-trellis-web-messages .flora-trellis-web-messages-search-input { box-sizing: border-box; inline-size: 100%; block-size: 100%; margin: 0; padding-inline: calc(2 * var(--flora-grid-step-fine)); border: 1px solid var(--flora-accent-dark); border-radius: 999px; background: var(--flora-accent-dark); color: var(--flora-white-template); font: inherit; font-size: var(--flora-sPx-15); }
.flora-trellis-web-messages .flora-trellis-web-messages-sort,
.flora-trellis-web-messages .flora-trellis-web-messages-filter { display: inline-flex; align-items: center; box-sizing: border-box; inline-size: 100%; block-size: 100%; padding-inline: calc(2 * var(--flora-grid-step-fine)); border: 1px solid var(--flora-accent-dark); border-radius: 999px; background: transparent; color: var(--flora-white-template); font: inherit; font-size: var(--flora-sPx-14); white-space: nowrap; }
.flora-trellis-web-messages .flora-trellis-web-messages-folders { display: flex; align-items: stretch; gap: calc(2 * var(--flora-grid-step-fine)); }
.flora-trellis-web-messages .flora-trellis-web-messages-folder { display: inline-flex; align-items: center; justify-content: center; box-sizing: border-box; block-size: 100%; padding-inline: calc(3 * var(--flora-grid-step-fine)); border: 1px solid var(--flora-accent-dark); border-radius: 999px; background: transparent; color: var(--flora-text-secondary); font: inherit; font-size: var(--flora-sPx-14); white-space: nowrap; }
.flora-trellis-web-messages .flora-trellis-web-messages-empty { color: var(--flora-text-secondary); font-size: var(--flora-sPx-15); }
.flora-people__clear { margin: 0 0 var(--flora-grid-step); }
.flora-account { margin-inline-start: auto; display: flex; align-items: center; }
.flora-account .flora-ui-form { max-width: none; margin: 0; display: flex; }
.flora-account .flora-nav-link {
  height: calc(2 * var(--flora-grid-step));
  margin-inline-end: calc(2 * var(--flora-grid-step));
  padding: 0;
  color: var(--flora-gray);
  font-size: max(1px, var(--flora-sPx-14));
  letter-spacing: calc(0.45px * var(--flora-grid-s));
}
.flora-account .flora-nav-link:hover { color: var(--flora-accent); }
.flora-account .flora-ui-button {
  height: calc(2 * var(--flora-grid-step));
  min-height: 0;
  padding: 0 calc(var(--flora-grid-step) - var(--flora-grid-step-fine));
  border-color: transparent;
  border-radius: 999px;
  background: transparent;
  color: var(--flora-gray);
  font-size: max(1px, var(--flora-sPx-14));
  letter-spacing: calc(0.45px * var(--flora-grid-s));
  white-space: nowrap;
}
.flora-account .flora-ui-button:hover { color: var(--flora-accent); }
.flora-post__title { font-size: 1.25rem; margin-block: 0 var(--flora-grid-step-fine); }
.flora-post__meta, .flora-post__excerpt { margin: 0; }
.flora-post__meta { color: var(--flora-text-secondary); }
.flora-notifications__unread {
  margin-block: 0 var(--flora-grid-step-fine);
  color: var(--flora-signal);
}
.flora-notifications__list {
  display: flex;
  flex-direction: column;
  gap: var(--flora-grid-step);
  margin: 0;
  padding: 0;
  list-style: none;
}
.flora-notifications__item {
  display: flex;
  align-items: center;
  gap: var(--flora-grid-step);
  box-sizing: border-box;
  min-inline-size: 0;
  padding: 0 var(--flora-grid-step);
  border-block-end: 1px solid color-mix(in srgb, var(--flora-white-template) 6%, transparent);
  color: inherit;
  transition: background 0.1s ease;
}
.flora-notifications__item:hover {
  background: color-mix(in srgb, var(--flora-white-template) 2%, transparent);
}
.flora-notifications__item[data-flora-unread="true"] {
  background: color-mix(in srgb, var(--flora-accent) 5%, transparent);
}
.flora-notifications__item[data-flora-unread="true"] .flora-notifications__text {
  font-weight: 500;
}
.flora-notifications__icon {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: none;
  inline-size: calc(6 * var(--flora-grid-step-fine));
  block-size: calc(6 * var(--flora-grid-step-fine));
  border-radius: 50%;
}
.flora-notifications__icon svg {
  inline-size: calc(3 * var(--flora-grid-step-fine));
  block-size: calc(3 * var(--flora-grid-step-fine));
}
.flora-notifications__icon--like {
  background: color-mix(in srgb, var(--flora-signal) 15%, transparent);
  color: var(--flora-signal);
}
.flora-notifications__icon--reply {
  background: color-mix(in srgb, var(--flora-accent) 18%, transparent);
  color: var(--flora-accent);
}
.flora-notifications__icon--developer {
  background: color-mix(in srgb, var(--flora-accent) 12%, transparent);
  color: var(--flora-accent);
}
.flora-notifications__icon--default {
  background: color-mix(in srgb, var(--flora-white-template) 8%, transparent);
  color: var(--flora-text-secondary);
}
.flora-notifications__body {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: var(--flora-grid-step-fine);
  min-inline-size: 0;
}
.flora-notifications__text {
  display: block;
  margin: 0;
  overflow: hidden;
  color: var(--flora-white-template);
  font-size: var(--flora-sPx-15);
  font-weight: 400;
  line-height: 1.25;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.flora-notifications__empty {
  margin-block: 0;
  color: var(--flora-text-secondary);
}
.flora-notifications__list:empty { display: none; }
.flora-pagination {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--flora-grid-step);
  margin-block-start: var(--flora-grid-step);
}
.flora-rules__list { margin: 0; padding-inline-start: var(--flora-grid-step); }
.flora-rules__list li + li { margin-block-start: var(--flora-grid-step-fine); }
/* Shell `/messages` opener: a slim status bar above the framed chat origin. */
body:has(.flora-page--opener) {
  display: flex;
  flex-direction: column;
  block-size: 100vh;
  min-block-size: 0;
  overflow: hidden;
}
body:has(.flora-page--opener) .flora-site-header {
  flex: none;
  gap: var(--flora-sPx-8);
  padding: var(--flora-sPx-8) var(--flora-grid-step);
  border-block-end: 1px solid color-mix(in srgb, var(--flora-white-template) 8%, transparent);
}
body:has(.flora-page--opener) .flora-site-footer { display: none; }
.flora-page--opener {
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  inline-size: 100%;
  max-inline-size: none;
  min-block-size: 0;
  margin: 0;
  padding: 0;
}
.flora-opener__bar {
  display: flex;
  flex: none;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--flora-sPx-6) var(--flora-sPx-8);
  padding: var(--flora-sPx-6) var(--flora-grid-step);
  border-block-end: 1px solid color-mix(in srgb, var(--flora-white-template) 8%, transparent);
}
.flora-opener__title,
.flora-opener__intro {
  position: absolute;
  inline-size: 1px;
  block-size: 1px;
  margin: -1px;
  padding: 0;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
  border: 0;
}
.flora-messaging__status {
  margin: 0;
  color: var(--flora-text-secondary);
  font-size: var(--flora-sPx-13);
  line-height: 1.4;
}
main[data-flora-opener="connected"] .flora-messaging__status {
  position: absolute;
  inline-size: 1px;
  block-size: 1px;
  margin: -1px;
  padding: 0;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
  border: 0;
}
main[data-flora-opener="error"] .flora-messaging__status { color: var(--flora-signal); }
.flora-messaging__popup {
  margin-inline-start: auto;
  padding: var(--flora-sPx-6) var(--flora-sPx-12);
  border: 1px solid var(--flora-accent-dark);
  border-radius: 999px;
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  font-size: var(--flora-sPx-13);
  white-space: nowrap;
  cursor: pointer;
}
.flora-messaging__popup:hover { border-color: var(--flora-white-template); }
.flora-messaging__note {
  margin: 0;
  color: var(--flora-text-secondary);
  font-size: var(--flora-sPx-13);
}
.flora-messaging-frame {
  display: block;
  flex: 1 1 auto;
  inline-size: 100%;
  min-block-size: 0;
  border: 0;
  background: var(--flora-bg);
}
.flora-opener__noscript { margin: 0; padding: var(--flora-grid-step); }
.flora-messaging__popup[hidden],
.flora-messaging__note[hidden],
.flora-messaging-frame[hidden] { display: none; }
.flora-site-footer {
  border-block-start: 1px solid color-mix(in srgb, var(--flora-gray) 14%, var(--flora-bg) 86%);
  color: var(--flora-gray);
  font-size: max(1px, var(--flora-sPx-13));
  letter-spacing: calc(0.45px * var(--flora-grid-s));
}
.flora-site-footer__inner { padding-top: calc(2 * var(--flora-grid-step)); padding-bottom: calc(3 * var(--flora-grid-step)); }
.flora-site-footer p { margin: 0; }
.flora-site-footer > p { padding-block: calc(2 * var(--flora-grid-step)) calc(3 * var(--flora-grid-step)); padding-inline: calc(2 * var(--flora-grid-step)); }
.flora-visually-hidden {
  position: absolute;
  inline-size: 1px;
  block-size: 1px;
  margin: -1px;
  padding: 0;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
  border: 0;
}
/* Messaging-origin chat surface (P6-2f): two-pane parity with the Next `/messages` chat. */
.flora-page--chat {
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  inline-size: 100%;
  max-inline-size: none;
  block-size: 100vh;
  min-block-size: 0;
  margin: 0;
  padding: 0;
  overflow: hidden;
  background: var(--flora-bg);
  color: var(--flora-white-template);
}
.flora-page--chat [hidden] { display: none !important; }
.flora-chat {
  display: grid;
  grid-template-columns: clamp(18rem, 36%, 26rem) minmax(0, 1fr);
  flex: 1 1 auto;
  block-size: 100%;
  min-block-size: 0;
  overflow: hidden;
  background: var(--flora-bg);
}
@media (max-width: 48rem) {
  .flora-chat {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 40%) minmax(0, 60%);
  }
}
.flora-chat__heading {
  margin: 0;
  color: var(--flora-white-template);
  font-size: var(--flora-sPx-15);
  font-weight: 500;
  line-height: 1.3;
}
.flora-chat__sr {
  position: absolute;
  inline-size: 1px;
  block-size: 1px;
  margin: -1px;
  padding: 0;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
  border: 0;
}
.flora-chat__sidebar {
  display: flex;
  flex-direction: column;
  min-inline-size: 0;
  min-block-size: 0;
  border-inline-end: 1px solid color-mix(in srgb, var(--flora-white-template) 8%, transparent);
  background: var(--flora-bg);
}
@media (max-width: 48rem) {
  .flora-chat__sidebar {
    border-inline-end: 0;
    border-block-end: 1px solid color-mix(in srgb, var(--flora-white-template) 8%, transparent);
  }
}
.flora-chat__sidebar-header {
  display: flex;
  flex: none;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--flora-sPx-4) var(--flora-sPx-8);
  min-block-size: 4rem;
  padding: var(--flora-sPx-8) var(--flora-sPx-16);
  border-block-end: 1px solid color-mix(in srgb, var(--flora-white-template) 8%, transparent);
}
.flora-chat__list-title {
  flex: 1 1 auto;
  min-inline-size: 0;
  overflow: hidden;
  font-size: var(--flora-sPx-20);
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.flora-chat__bridge {
  flex-basis: 100%;
  order: 3;
  margin: 0;
  color: var(--flora-gray);
  font-size: var(--flora-sPx-12);
  line-height: 1.4;
}
.flora-page--chat[data-flora-bridge="connected"] .flora-chat__bridge {
  position: absolute;
  inline-size: 1px;
  block-size: 1px;
  margin: -1px;
  padding: 0;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
  border: 0;
}
.flora-page--chat[data-flora-bridge="locked"] .flora-chat__bridge,
.flora-page--chat[data-flora-bridge="error"] .flora-chat__bridge { color: var(--flora-signal); }
.flora-chat__unread {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
  order: 2;
  min-inline-size: var(--flora-sPx-20);
  block-size: var(--flora-sPx-20);
  padding: 0 var(--flora-sPx-6);
  border-radius: 999px;
  background: var(--flora-accent);
  color: var(--flora-on-accent);
  font-size: var(--flora-sPx-12);
  font-variant-numeric: tabular-nums;
  font-weight: 600;
  line-height: 1;
}
.flora-chat__list-scroll {
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  min-block-size: 0;
  overflow-x: hidden;
  overflow-y: auto;
  scrollbar-width: thin;
}
.flora-chat__empty {
  margin: 0;
  padding: var(--flora-sPx-16);
  color: var(--flora-gray);
  font-size: var(--flora-sPx-14);
  line-height: 1.5;
}
.flora-chat__conversations {
  display: flex;
  flex-direction: column;
  margin: 0;
  padding: 0;
  list-style: none;
}
.flora-chat__conversations > li {
  display: block;
  border-block-end: 1px solid color-mix(in srgb, var(--flora-white-template) 6%, transparent);
}
.flora-chat__conversation {
  display: grid;
  grid-template-columns: calc(3 * var(--flora-grid-step)) minmax(0, 1fr);
  align-items: center;
  column-gap: var(--flora-sPx-12);
  row-gap: var(--flora-sPx-2);
  box-sizing: border-box;
  inline-size: 100%;
  margin: 0;
  padding: var(--flora-sPx-10) var(--flora-sPx-16);
  border: 0;
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  text-align: start;
  cursor: pointer;
  transition: background 0.15s ease;
}
.flora-chat__conversation::before {
  content: attr(data-conversation-name);
  grid-column: 1;
  grid-row: 1 / span 2;
  display: flex;
  align-items: center;
  justify-content: flex-start;
  box-sizing: border-box;
  inline-size: calc(3 * var(--flora-grid-step));
  block-size: calc(3 * var(--flora-grid-step));
  padding-inline: var(--flora-sPx-10);
  overflow: hidden;
  border-radius: 50%;
  background: var(--flora-accent-dark);
  color: var(--flora-white-template);
  font-size: var(--flora-sPx-15);
  font-weight: 500;
  line-height: 1;
  white-space: nowrap;
}
.flora-chat__conversation:hover {
  background: color-mix(in srgb, var(--flora-white-template) 5%, transparent);
}
.flora-chat__conversation:focus-visible { outline-offset: -2px; }
.flora-chat__conversation[aria-current="true"] {
  background: color-mix(in srgb, var(--flora-accent-dark) 55%, transparent);
}
.flora-chat__row {
  grid-column: 2;
  display: flex;
  flex-wrap: nowrap;
  align-items: baseline;
  gap: var(--flora-sPx-6);
  min-inline-size: 0;
}
.flora-chat__conversation-name {
  flex: 0 1 auto;
  min-inline-size: 0;
  overflow: hidden;
  color: var(--flora-white-template);
  font-size: var(--flora-sPx-15);
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.flora-chat__conversation-time {
  flex: none;
  margin-inline-start: auto;
  color: var(--flora-gray);
  font-size: var(--flora-sPx-12);
  white-space: nowrap;
}
.flora-chat__conversation-unread {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
  min-inline-size: var(--flora-sPx-18);
  block-size: var(--flora-sPx-18);
  padding: 0 var(--flora-sPx-4);
  border-radius: 999px;
  background: var(--flora-accent);
  color: var(--flora-on-accent);
  font-size: var(--flora-sPx-12);
  font-variant-numeric: tabular-nums;
  font-weight: 600;
  line-height: 1;
}
.flora-chat__conversation-preview {
  grid-column: 2;
  margin: 0;
  overflow: hidden;
  color: var(--flora-gray);
  font-size: var(--flora-sPx-14);
  line-height: 1.35;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.flora-chat__more {
  align-self: center;
  margin: var(--flora-sPx-12) var(--flora-sPx-16);
  padding: var(--flora-sPx-6) var(--flora-sPx-14);
  border: 1px solid var(--flora-accent-dark);
  border-radius: 999px;
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  font-size: var(--flora-sPx-13);
  cursor: pointer;
}
.flora-chat__more:hover { border-color: var(--flora-accent); }
.flora-chat__more[disabled] { opacity: 0.55; cursor: default; }
.flora-chat__devices {
  display: flex;
  flex: none;
  flex-direction: column;
  gap: var(--flora-sPx-6);
  max-block-size: 34%;
  padding: var(--flora-sPx-10) var(--flora-sPx-16) var(--flora-sPx-14);
  overflow-y: auto;
  border-block-start: 1px solid color-mix(in srgb, var(--flora-white-template) 8%, transparent);
  background: var(--flora-bg);
  scrollbar-width: thin;
}
.flora-chat__devices .flora-chat__heading {
  color: var(--flora-text-secondary);
  font-size: var(--flora-sPx-13);
  font-weight: 500;
}
.flora-chat__devices p {
  margin: 0;
  color: var(--flora-gray);
  font-size: var(--flora-sPx-12);
  line-height: 1.4;
}
.flora-chat__devices-list {
  display: grid;
  gap: var(--flora-sPx-6);
  margin: 0;
  padding: 0;
  list-style: none;
}
.flora-chat__device {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: var(--flora-sPx-4) var(--flora-sPx-8);
  padding: var(--flora-sPx-6) var(--flora-sPx-8);
  border: 1px solid var(--flora-accent-dark);
  border-radius: var(--flora-sPx-10);
}
.flora-chat__device-name {
  color: var(--flora-white-template);
  font-size: var(--flora-sPx-13);
  font-weight: 500;
}
.flora-chat__device-status,
.flora-chat__device-current,
.flora-chat__device-fingerprint {
  color: var(--flora-gray);
  font-size: var(--flora-sPx-12);
}
.flora-chat__device-current { color: var(--flora-text-secondary); font-style: italic; }
.flora-chat__device-fingerprint { flex-basis: 100%; overflow-wrap: anywhere; }
.flora-chat__devices button,
.flora-chat__device button {
  align-self: flex-start;
  padding: var(--flora-sPx-4) var(--flora-sPx-10);
  border: 1px solid var(--flora-accent-dark);
  border-radius: 999px;
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  font-size: var(--flora-sPx-12);
  cursor: pointer;
}
.flora-chat__devices button:hover,
.flora-chat__device button:hover { border-color: var(--flora-accent); }
.flora-chat__devices button[disabled],
.flora-chat__device button[disabled] { opacity: 0.55; cursor: default; }
.flora-chat__main {
  position: relative;
  display: flex;
  flex-direction: column;
  min-inline-size: 0;
  min-block-size: 0;
  background: var(--flora-bg);
}
.flora-chat__topbar {
  display: flex;
  flex: none;
  align-items: center;
  gap: var(--flora-sPx-8);
  min-block-size: 4rem;
  padding: var(--flora-sPx-8) var(--flora-sPx-20);
  border-block-end: 1px solid color-mix(in srgb, var(--flora-white-template) 8%, transparent);
}
.flora-chat__thread-title {
  position: absolute;
  inline-size: 1px;
  block-size: 1px;
  margin: -1px;
  padding: 0;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
  border: 0;
}
.flora-chat__peer {
  display: flex;
  align-items: center;
  gap: var(--flora-sPx-12);
  min-inline-size: 0;
  margin: 0;
  overflow: hidden;
  color: var(--flora-white-template);
  font-size: var(--flora-sPx-15);
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.flora-chat__topbar .flora-chat__more {
  flex: none;
  margin: 0 0 0 auto;
}
.flora-chat__thread-empty {
  position: absolute;
  inset: 4rem 0 0 0;
  display: grid;
  place-items: center;
  margin: 0;
  padding: var(--flora-sPx-20);
  color: var(--flora-gray);
  font-size: var(--flora-sPx-15);
  line-height: 1.4;
  text-align: center;
  pointer-events: none;
}
.flora-chat__messages {
  display: flex;
  flex: 1 1 0%;
  flex-direction: column;
  gap: var(--flora-sPx-8);
  min-inline-size: 0;
  min-block-size: 0;
  margin: 0;
  padding: var(--flora-sPx-16) var(--flora-sPx-20);
  overflow-x: hidden;
  overflow-y: auto;
  list-style: none;
  scrollbar-width: thin;
}
.flora-chat__messages:focus-visible { outline-offset: -2px; }
.flora-chat__message {
  display: flex;
  flex-direction: column;
  align-self: flex-start;
  gap: var(--flora-sPx-4);
  box-sizing: border-box;
  max-inline-size: min(78%, calc(60 * var(--flora-grid-step)));
  margin: 0;
  padding: var(--flora-sPx-8) var(--flora-sPx-12) var(--flora-sPx-6);
  border: 0;
  border-radius: var(--flora-sPx-18);
  border-end-start-radius: var(--flora-sPx-6);
  background: color-mix(in srgb, var(--flora-white-template) 8%, var(--flora-bg));
  color: var(--flora-text-on-bubble);
  font-size: var(--flora-sPx-15);
  line-height: 1.45;
  overflow-wrap: anywhere;
}
.flora-chat__message[data-from="me"] {
  align-self: flex-end;
  border-end-start-radius: var(--flora-sPx-18);
  border-end-end-radius: var(--flora-sPx-6);
  background: var(--flora-accent-dark);
}
.flora-chat__message-text {
  margin: 0;
  line-height: 1.45;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}
.flora-chat__message-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: var(--flora-sPx-8);
  margin-block-start: var(--flora-sPx-2);
}
.flora-chat__message-time {
  color: var(--flora-text-secondary);
  font-size: var(--flora-sPx-12);
  line-height: 1.2;
  white-space: nowrap;
}
.flora-chat__share {
  padding: 0 var(--flora-sPx-6);
  border: 1px solid color-mix(in srgb, var(--flora-white-template) 24%, transparent);
  border-radius: 999px;
  background: transparent;
  color: var(--flora-text-secondary);
  font: inherit;
  font-size: var(--flora-sPx-12);
  line-height: 1.5;
  cursor: pointer;
}
.flora-chat__share:hover,
.flora-chat__share:focus-visible {
  border-color: var(--flora-white-template);
  color: var(--flora-white-template);
}
.flora-chat__share-status {
  flex: none;
  margin: 0;
  padding: 0 var(--flora-sPx-20) var(--flora-sPx-6);
  color: var(--flora-text-secondary);
  font-size: var(--flora-sPx-13);
}
.flora-chat__share-status[data-flora-share-state="error"] { color: var(--flora-signal); }
.flora-chat__dock {
  display: flex;
  flex: none;
  flex-direction: column;
  gap: var(--flora-sPx-8);
  padding: var(--flora-sPx-8) var(--flora-sPx-20) var(--flora-sPx-16);
  background: var(--flora-bg);
}
.flora-chat__error {
  margin: 0;
  color: var(--flora-signal);
  font-size: var(--flora-sPx-13);
  line-height: 1.4;
}
.flora-chat__retry {
  align-self: flex-start;
  padding: var(--flora-sPx-6) var(--flora-sPx-14);
  border: 1px solid var(--flora-accent-dark);
  border-radius: 999px;
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  font-size: var(--flora-sPx-13);
  cursor: pointer;
}
.flora-chat__retry:hover { border-color: var(--flora-accent); }
.flora-chat__locked {
  box-sizing: border-box;
  padding: var(--flora-sPx-10) var(--flora-sPx-14);
  border: 1px solid var(--flora-accent-dark);
  border-radius: var(--flora-sPx-12);
  background: color-mix(in srgb, var(--flora-white-template) 3%, transparent);
}
.flora-chat__locked-title { margin-block-end: var(--flora-sPx-2); font-size: var(--flora-sPx-14); }
.flora-chat__locked p {
  margin: 0;
  color: var(--flora-gray);
  font-size: var(--flora-sPx-13);
  line-height: 1.45;
}
.flora-chat__composer {
  display: flex;
  flex-direction: column;
  gap: var(--flora-sPx-8);
  margin: 0;
}
.flora-chat__field {
  display: flex;
  align-items: flex-end;
  gap: var(--flora-sPx-8);
  box-sizing: border-box;
  padding: var(--flora-sPx-8) var(--flora-sPx-10);
  border: 1px solid var(--flora-accent-dark);
  border-radius: var(--flora-sPx-12);
  background: transparent;
  transition: border-color 0.15s ease;
}
.flora-chat__field:focus-within { border-color: var(--flora-accent); }
.flora-chat__input {
  flex: 1 1 auto;
  min-inline-size: 0;
  max-block-size: calc(20 * var(--flora-grid-step-fine));
  margin: 0;
  padding: var(--flora-sPx-4) var(--flora-sPx-2);
  border: 0;
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  font-size: var(--flora-sPx-15);
  line-height: 1.4;
  resize: none;
}
.flora-chat__input::placeholder { color: var(--flora-gray); opacity: 1; }
.flora-chat__composer-actions {
  display: flex;
  flex: none;
  align-items: center;
  gap: var(--flora-sPx-4);
}
.flora-chat__composer-actions button {
  padding: var(--flora-sPx-6) var(--flora-sPx-10);
  border: 0;
  border-radius: 999px;
  background: transparent;
  color: var(--flora-gray-hover);
  font: inherit;
  font-size: var(--flora-sPx-13);
  line-height: 1;
  white-space: nowrap;
  cursor: pointer;
}
.flora-chat__composer-actions button:hover {
  background: color-mix(in srgb, var(--flora-white-template) 8%, transparent);
  color: var(--flora-white-template);
}
.flora-chat__composer-actions button:disabled { opacity: 0.55; cursor: default; }
.flora-chat__composer-actions .flora-chat__send {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-inline-size: calc(2 * var(--flora-grid-step));
  block-size: calc(2 * var(--flora-grid-step));
  padding: 0 var(--flora-sPx-10);
  border: 1px solid color-mix(in srgb, var(--flora-accent) 36%, transparent);
  background: color-mix(in srgb, var(--flora-accent) 14%, transparent);
  color: var(--flora-accent);
  font-weight: 500;
}
.flora-chat__composer-actions .flora-chat__send:hover:not(:disabled) {
  border-color: color-mix(in srgb, var(--flora-accent) 60%, transparent);
  background: color-mix(in srgb, var(--flora-accent) 22%, transparent);
  color: var(--flora-white-template);
}
.flora-chat__photo-stage {
  display: flex;
  flex-direction: column;
  gap: var(--flora-sPx-6);
  padding: var(--flora-sPx-10);
  border: 1px solid var(--flora-accent-dark);
  border-radius: var(--flora-sPx-12);
}
.flora-chat__photo-stage-title { color: var(--flora-text-secondary); font-size: var(--flora-sPx-13); }
.flora-chat__photo-stage-list {
  display: flex;
  flex-wrap: wrap;
  gap: var(--flora-sPx-6);
  margin: 0;
  padding: 0;
  list-style: none;
}
.flora-chat__photo-stage-item {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: var(--flora-sPx-4);
}
.flora-chat__photo-stage-image {
  display: block;
  inline-size: calc(10 * var(--flora-grid-step));
  block-size: calc(10 * var(--flora-grid-step));
  border-radius: var(--flora-sPx-8);
  object-fit: cover;
}
.flora-chat__photo-stage-remove {
  padding: var(--flora-sPx-2) var(--flora-sPx-8);
  border: 1px solid var(--flora-accent-dark);
  border-radius: 999px;
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  font-size: var(--flora-sPx-12);
  cursor: pointer;
}
.flora-chat__photo-stage-actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--flora-sPx-6);
}
.flora-chat__photo-stage-actions button {
  padding: var(--flora-sPx-6) var(--flora-sPx-12);
  border: 1px solid var(--flora-accent-dark);
  border-radius: 999px;
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  font-size: var(--flora-sPx-13);
  cursor: pointer;
}
.flora-chat__photo-stage-actions button:hover { border-color: var(--flora-accent); }
.flora-chat__recorder {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--flora-sPx-8);
  box-sizing: border-box;
  padding: var(--flora-sPx-8) var(--flora-sPx-10);
  border: 1px solid var(--flora-accent-dark);
  border-radius: var(--flora-sPx-12);
}
.flora-chat__recorder-wave {
  flex: 1 1 12rem;
  min-inline-size: 0;
  block-size: calc(3 * var(--flora-grid-step));
}
.flora-chat__recorder-status {
  margin: 0;
  color: var(--flora-text-secondary);
  font-size: var(--flora-sPx-13);
  font-variant-numeric: tabular-nums;
}
.flora-chat__recorder-actions {
  display: flex;
  gap: var(--flora-sPx-6);
  margin-inline-start: auto;
}
.flora-chat__recorder-actions button {
  padding: var(--flora-sPx-6) var(--flora-sPx-12);
  border: 1px solid var(--flora-accent-dark);
  border-radius: 999px;
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  font-size: var(--flora-sPx-13);
  cursor: pointer;
}
.flora-chat__recorder-actions button:hover { border-color: var(--flora-accent); }
.flora-chat__recorder-actions button[disabled] { opacity: 0.55; cursor: default; }
.flora-chat__wave {
  display: flex;
  align-items: center;
  gap: 1px;
}
.flora-chat__wave-bar {
  display: block;
  flex: 1 1 0;
  min-inline-size: 1px;
  max-inline-size: var(--flora-sPx-3);
  block-size: 12%;
  border-radius: 1px;
  background: color-mix(in srgb, var(--flora-white-template) 55%, transparent);
}
.flora-chat__wave-bar[data-level="1"] { block-size: 18%; }
.flora-chat__wave-bar[data-level="2"] { block-size: 26%; }
.flora-chat__wave-bar[data-level="3"] { block-size: 34%; }
.flora-chat__wave-bar[data-level="4"] { block-size: 42%; }
.flora-chat__wave-bar[data-level="5"] { block-size: 50%; }
.flora-chat__wave-bar[data-level="6"] { block-size: 58%; }
.flora-chat__wave-bar[data-level="7"] { block-size: 66%; }
.flora-chat__wave-bar[data-level="8"] { block-size: 74%; }
.flora-chat__wave-bar[data-level="9"] { block-size: 82%; }
.flora-chat__wave-bar[data-level="10"] { block-size: 92%; }
.flora-chat__wave-bar[data-level="11"] { block-size: 100%; }
.flora-chat__recorder-wave .flora-chat__wave-bar { background: var(--flora-accent); }
.flora-chat__voice {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--flora-sPx-8);
  padding: var(--flora-sPx-4) 0;
}
.flora-chat__voice-play {
  flex: none;
  padding: var(--flora-sPx-4) var(--flora-sPx-10);
  border: 0;
  border-radius: 999px;
  background: var(--flora-accent);
  color: var(--flora-on-accent);
  font: inherit;
  font-size: var(--flora-sPx-13);
  font-weight: 500;
  cursor: pointer;
}
.flora-chat__voice-play:hover:not(:disabled) { background: var(--flora-white-template); }
.flora-chat__voice-play:disabled { opacity: 0.6; cursor: default; }
.flora-chat__voice .flora-chat__wave {
  flex: 1 1 calc(12 * var(--flora-grid-step));
  min-inline-size: calc(8 * var(--flora-grid-step));
  block-size: calc(2 * var(--flora-grid-step));
}
.flora-chat__voice-time {
  color: var(--flora-text-secondary);
  font-size: var(--flora-sPx-12);
  font-variant-numeric: tabular-nums;
}
.flora-chat__voice-status {
  flex-basis: 100%;
  margin: 0;
  color: var(--flora-signal);
  font-size: var(--flora-sPx-12);
}
.flora-chat__photos {
  display: flex;
  flex-wrap: wrap;
  gap: var(--flora-sPx-4);
  margin-block-start: var(--flora-sPx-4);
}
.flora-chat__photo {
  position: relative;
  overflow: hidden;
  border: 1px solid var(--flora-accent-dark);
  border-radius: var(--flora-sPx-12);
  background: color-mix(in srgb, var(--flora-white-template) 4%, transparent);
}
.flora-chat__photo[data-state="ready"] { border-color: transparent; }
.flora-chat__photo-load {
  padding: var(--flora-sPx-8) var(--flora-sPx-12);
  border: 0;
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  font-size: var(--flora-sPx-13);
  cursor: pointer;
}
.flora-chat__photo-load:hover { text-decoration: underline; }
.flora-chat__photo-load[disabled] { opacity: 0.6; cursor: progress; }
.flora-chat__photo-image {
  display: block;
  max-inline-size: min(100%, calc(22 * var(--flora-grid-step)));
  block-size: auto;
  border-radius: var(--flora-sPx-12);
}
.flora-chat__photo-status {
  margin: 0;
  padding: var(--flora-sPx-6);
  color: var(--flora-signal);
  font-size: var(--flora-sPx-12);
}
.flora-chat__video {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--flora-sPx-8);
  margin-block-start: var(--flora-sPx-4);
  padding: var(--flora-sPx-6) var(--flora-sPx-10);
  border: 1px solid var(--flora-accent-dark);
  border-radius: var(--flora-sPx-12);
}
.flora-chat__video[data-state="ready"] { padding: 0; border-color: transparent; }
.flora-chat__video-load {
  padding: var(--flora-sPx-4) var(--flora-sPx-10);
  border: 0;
  border-radius: 999px;
  background: color-mix(in srgb, var(--flora-white-template) 10%, transparent);
  color: var(--flora-white-template);
  font: inherit;
  font-size: var(--flora-sPx-13);
  cursor: pointer;
}
.flora-chat__video-load:hover { background: color-mix(in srgb, var(--flora-white-template) 16%, transparent); }
.flora-chat__video-load[disabled] { opacity: 0.6; cursor: progress; }
.flora-chat__video-time {
  color: var(--flora-text-secondary);
  font-size: var(--flora-sPx-12);
  font-variant-numeric: tabular-nums;
}
.flora-chat__video-player {
  display: block;
  max-inline-size: min(100%, calc(24 * var(--flora-grid-step)));
  border-radius: var(--flora-sPx-12);
}
.flora-chat__video-status {
  flex-basis: 100%;
  margin: 0;
  color: var(--flora-signal);
  font-size: var(--flora-sPx-12);
}
/* Unlock overlay: only explicit unlock and trusted-device recovery states cover
   the chat; unavailable keys stay quiet and undecrypted rows say so. */
.flora-chat__unlock {
  display: none;
  position: fixed;
  inset: 0;
  z-index: 30;
  padding: var(--flora-sPx-16);
  overflow-y: auto;
  background: color-mix(in srgb, var(--flora-bg) 78%, transparent);
  place-items: center;
}
html[data-flora-unlock="needs-password"] .flora-chat__unlock,
html[data-flora-unlock="backup-unreadable"] .flora-chat__unlock,
html[data-flora-unlock="recovery"] .flora-chat__unlock,
html[data-flora-unlock="recovering"] .flora-chat__unlock,
html[data-flora-unlock="pending-approval"] .flora-chat__unlock,
html[data-flora-unlock="idle"] .flora-chat__unlock {
  display: grid;
}
.flora-chat__unlock-card {
  display: grid;
  gap: var(--flora-sPx-10);
  box-sizing: border-box;
  inline-size: 100%;
  max-inline-size: 26rem;
  margin: auto;
  padding: var(--flora-sPx-20);
  border: 1px solid var(--flora-accent-dark);
  border-radius: var(--flora-sPx-16);
  background: color-mix(in srgb, var(--flora-white-template) 4%, var(--flora-bg));
  box-shadow: 0 var(--flora-sPx-18) calc(4 * var(--flora-grid-step)) rgba(0, 0, 0, 0.55);
}
.flora-chat__unlock-title { font-size: var(--flora-sPx-16); font-weight: 500; }
.flora-chat__unlock-card > p {
  margin: 0;
  color: var(--flora-gray);
  font-size: var(--flora-sPx-14);
  line-height: 1.45;
}
.flora-chat__unlock-card > .flora-chat__unlock-status { color: var(--flora-white-template); }
.flora-chat__unlock-card > .flora-chat__error { color: var(--flora-signal); }
.flora-chat__unlock-form {
  display: grid;
  gap: var(--flora-sPx-8);
  margin: 0;
}
.flora-chat__unlock-form label {
  color: var(--flora-text-secondary);
  font-size: var(--flora-sPx-13);
}
.flora-chat__unlock-form input {
  box-sizing: border-box;
  inline-size: 100%;
  padding: var(--flora-sPx-10) var(--flora-sPx-12);
  border: 1px solid var(--flora-accent-dark);
  border-radius: var(--flora-sPx-10);
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  font-size: var(--flora-sPx-15);
}
.flora-chat__unlock-form input:focus-visible { border-color: var(--flora-accent); }
.flora-chat__unlock-form button {
  justify-self: start;
  padding: var(--flora-sPx-8) var(--flora-sPx-16);
  border: 0;
  border-radius: var(--flora-sPx-10);
  background: var(--flora-accent);
  color: var(--flora-on-accent);
  font: inherit;
  font-size: var(--flora-sPx-14);
  font-weight: 500;
  cursor: pointer;
}
.flora-chat__unlock-form button:hover { background: var(--flora-white-template); }
.flora-chat__unlock-form button:disabled { opacity: 0.55; cursor: default; }
.flora-chat__recovery {
  display: grid;
  gap: var(--flora-sPx-8);
  padding-block-start: var(--flora-sPx-10);
  border-block-start: 1px dashed var(--flora-accent-dark);
}
.flora-chat__recovery p {
  margin: 0;
  color: var(--flora-gray);
  font-size: var(--flora-sPx-13);
  line-height: 1.45;
}
.flora-chat__recovery > .flora-chat__error { color: var(--flora-signal); }
.flora-chat__recovery button {
  justify-self: start;
  padding: var(--flora-sPx-6) var(--flora-sPx-12);
  border: 1px solid var(--flora-accent-dark);
  border-radius: 999px;
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  font-size: var(--flora-sPx-13);
  cursor: pointer;
}
.flora-chat__recovery button:hover { border-color: var(--flora-accent); }
"#;

#[cfg(test)]
mod tests {
    use render_contracts::{Direction, Element, HeadTag};

    use super::*;

    fn page() -> Page {
        Page::new("Feed <x>", "ru", Direction::Rtl).expect("page")
    }

    #[test]
    fn document_escapes_text_and_embeds_head_and_style() {
        let mut page = page();
        page.push_head(
            HeadTag::meta_name("description", "\"quoted\" </style> & <tag>").expect("meta"),
        );
        page.push_head(
            HeadTag::link("canonical", "https://social.flora-s.net/feed").expect("canonical"),
        );
        page.push(
            Element::new(Tag::Main)
                .attr("id", "flora-main")
                .expect("id")
                .text("</style><script>alert('x')</script>"),
        );
        let mut renderer =
            HtmlRenderer::new("0123456789abcdef", "body { color: red; }").expect("renderer");
        let html = renderer.render(&page).expect("render");

        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<html lang=\"ru\" dir=\"rtl\">"));
        assert!(html.contains("<title>Feed &lt;x&gt;</title>"));
        assert!(html.contains(
            "<meta name=\"description\" content=\"&quot;quoted&quot; &lt;/style&gt; &amp; &lt;tag&gt;\">"
        ));
        assert!(html.contains("<link rel=\"canonical\" href=\"https://social.flora-s.net/feed\">"));
        assert!(html.contains("<style nonce=\"0123456789abcdef\">"));
        assert!(html.contains("&lt;/style&gt;&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt;"));
        assert!(!html.contains("</style><script"));
        assert!(!html.contains("<script>"));
    }

    #[test]
    fn script_head_tag_is_external_deferred_and_data_bearing() {
        let mut page = Page::new("Feed", "en", Direction::Ltr).expect("page");
        let script = HeadTag::script(
            "/flora-assets/0123456789abcdef/flora_entry.js",
            "sha384-abc",
        )
        .expect("script")
        .with_data("data-flora-entry-abi", "1")
        .expect("abi")
        .with_data("data-flora-wasm-sha256", "deadbeef")
        .expect("hash");
        page.push_head(script);
        let mut renderer = HtmlRenderer::new("0123456789abcdef", "body{}").expect("renderer");
        let html = renderer.render(&page).expect("render");
        assert!(html.contains(
            "<script src=\"/flora-assets/0123456789abcdef/flora_entry.js\" integrity=\"sha384-abc\" data-flora-entry-abi=\"1\" data-flora-wasm-sha256=\"deadbeef\" defer></script>"
        ));
        assert!(!html.contains("<script>"));
    }

    #[test]
    fn app_body_is_injected_verbatim_and_rejects_executable_markup() {
        let page = Page::new("Feed", "en", Direction::Ltr).expect("page");
        let renderer = HtmlRenderer::new("0123456789abcdef", "body{}").expect("renderer");
        let html = renderer
            .render_body(&page, "<a href=\"/feed\">Feed</a><!>")
            .expect("html");
        assert!(html.contains("<body><a href=\"/feed\">Feed</a><!></body>"));
        for body in [
            "<script>alert(1)</script>",
            "<style>body{}</style>",
            "<!-- hidden -->",
        ] {
            assert!(
                matches!(
                    renderer.render_body(&page, body),
                    Err(RenderError::UnsafeBody)
                ),
                "{body}"
            );
        }
    }

    #[test]
    fn form_control_tags_serialize_with_closing_tags() {
        let mut page = page();
        page.push(
            Element::new(Tag::Textarea)
                .class("flora-ui-input")
                .expect("class")
                .attr("name", "bio")
                .expect("name")
                .text("Hello"),
        );
        page.push(
            Element::new(Tag::Select)
                .class("flora-ui-input")
                .expect("class")
                .attr("name", "locale")
                .expect("name")
                .child(
                    Element::new(Tag::Option)
                        .attr("value", "ru")
                        .expect("value")
                        .attr("selected", "")
                        .expect("selected")
                        .text("Russian"),
                ),
        );
        let mut renderer = HtmlRenderer::new("0123456789abcdef", "body{}").expect("renderer");
        let html = renderer.render(&page).expect("render");

        assert!(
            html.contains("<textarea class=\"flora-ui-input\" name=\"bio\">Hello</textarea>"),
            "{html}"
        );
        assert!(
            html.contains(
                "<select class=\"flora-ui-input\" name=\"locale\"><option value=\"ru\" selected=\"\">Russian</option></select>"
            ),
            "{html}"
        );
    }

    #[test]
    fn renderer_rejects_unsafe_stylesheets_and_nonces() {
        assert!(matches!(
            HtmlRenderer::new("short", "body{}"),
            Err(RenderError::Csp(_))
        ));
        assert!(matches!(
            HtmlRenderer::new("0123456789abcdef", "body{} </style><script>"),
            Err(RenderError::UnsafeStylesheet)
        ));
        assert!(matches!(
            HtmlRenderer::new("0123456789abcdef", "body{} <!--"),
            Err(RenderError::UnsafeStylesheet)
        ));
    }

    #[tokio::test]
    async fn page_response_carries_security_cache_and_language_headers() {
        let policy = ShellPolicy::social();
        let response = render_response(&page(), &policy).expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers();
        let csp = headers
            .get(CONTENT_SECURITY_POLICY)
            .and_then(|value| value.to_str().ok())
            .expect("csp")
            .to_string();
        assert!(csp.contains("'nonce-"));
        assert!(!csp.contains("unsafe-inline"));
        assert_eq!(
            headers
                .get(HeaderName::from_static("cross-origin-opener-policy"))
                .and_then(|value| value.to_str().ok()),
            Some("same-origin"),
            "only the /messages opener relaxes COOP"
        );
        assert_eq!(
            headers
                .get(CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some(PILOT_CACHE_CONTROL)
        );
        assert_eq!(
            headers.get(VARY).and_then(|value| value.to_str().ok()),
            Some("Accept-Language")
        );
        assert_eq!(
            headers
                .get(CONTENT_LANGUAGE)
                .and_then(|value| value.to_str().ok()),
            Some("ru")
        );
        assert_eq!(
            headers
                .get(X_CONTENT_TYPE_OPTIONS)
                .and_then(|value| value.to_str().ok()),
            Some("nosniff")
        );

        let body = axum::body::to_bytes(response.into_body(), 1_000_000)
            .await
            .expect("body");
        let html = String::from_utf8(body.to_vec()).expect("utf8");
        let nonce = html
            .split("<style nonce=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("nonce");
        assert!(csp.contains(&format!("'nonce-{nonce}'")));
    }

    #[tokio::test]
    async fn framed_pages_name_only_the_allowed_origin() {
        let response = render_response_with_body_cache_and_frames(
            &page(),
            "<main id=\"flora-main\"></main>",
            &ShellPolicy::social(),
            StatusCode::OK,
            PRIVATE_CACHE_CONTROL,
            COOKIE_VARY,
            FramePolicy {
                frame_src: &["https://messaging.flora-s.net"],
                opener: OpenerPolicy::SameOriginAllowPopups,
                permissions_policy: None,
            },
        )
        .expect("response");
        let csp = response
            .headers()
            .get(CONTENT_SECURITY_POLICY)
            .and_then(|value| value.to_str().ok())
            .expect("csp");
        assert!(csp.contains("frame-src https://messaging.flora-s.net"));
        assert!(!csp.contains("frame-src 'none'"));
        assert_eq!(
            response
                .headers()
                .get(HeaderName::from_static("cross-origin-opener-policy"))
                .and_then(|value| value.to_str().ok()),
            Some("same-origin-allow-popups")
        );
        let bad = render_response_with_body_cache_and_frames(
            &page(),
            "<main></main>",
            &ShellPolicy::social(),
            StatusCode::OK,
            PRIVATE_CACHE_CONTROL,
            COOKIE_VARY,
            FramePolicy {
                frame_src: &["'self'"],
                opener: OpenerPolicy::SameOriginAllowPopups,
                permissions_policy: None,
            },
        );
        assert!(matches!(bad, Err(RenderError::Csp(_))));
    }

    #[tokio::test]
    async fn error_pages_are_not_cacheable() {
        let response =
            render_error_response(&page(), &ShellPolicy::social(), StatusCode::NOT_FOUND)
                .expect("response");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response
                .headers()
                .get(CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some(ERROR_CACHE_CONTROL)
        );
    }

    #[test]
    fn stylesheet_uses_only_defined_tokens() {
        let css = stylesheet();
        let mut defined: std::collections::BTreeSet<String> = flora_tokens::TOKENS_CSS
            .lines()
            .chain(flora_tokens::TRELLIS_CSS.lines())
            .chain(css.lines())
            .filter_map(|line| line.trim().strip_prefix("--"))
            .filter_map(|line| line.split_once(':'))
            .map(|(name, _)| name.to_string())
            .collect();
        for chunk in css.split("--").skip(1) {
            let name: String = chunk
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            if !name.is_empty() && chunk[name.len()..].trim_start().starts_with(':') {
                defined.insert(name);
            }
        }
        let mut seen = 0;
        for chunk in css.split("var(--").skip(1) {
            let name = chunk.split([')', ',']).next().expect("closing paren");
            seen += 1;
            assert!(defined.contains(name), "undefined token --{name}");
        }
        assert!(seen > 0);
        assert!(css.contains("/* Generated from design/layout SoT"));
        assert!(css.contains(".flora-trellis-web-feed-title"));
        assert!(css.contains(".flora-page.flora-trellis-web-notifications"));
    }
}
