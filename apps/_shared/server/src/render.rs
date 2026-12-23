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

/// Stylesheet for shell-owned pages: generated tokens, trellis classes,
/// component CSS, layout.
#[must_use]
pub fn stylesheet() -> String {
    format!(
        "{}\n{}\n{}\n{}",
        flora_tokens::TOKENS_CSS,
        flora_tokens::TRELLIS_CSS,
        flora_ui::COMPONENT_CSS,
        PAGE_CSS
    )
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
        let lowered = stylesheet.to_ascii_lowercase();
        if lowered.contains("</style") || lowered.contains("<!--") {
            return Err(RenderError::UnsafeStylesheet);
        }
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
    let renderer = HtmlRenderer::new(nonce.clone(), stylesheet())?;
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
    let lowered = body_html.to_ascii_lowercase();
    if lowered.contains("<script") || lowered.contains("<style") || lowered.contains("<!--") {
        return Err(RenderError::UnsafeBody);
    }
    Ok(())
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
:root { color-scheme: dark; }
html { background: var(--flora-bg); }
body {
  margin: 0;
  background: var(--flora-bg);
  color: var(--flora-white-template);
  font-family: system-ui, -apple-system, "Segoe UI", sans-serif;
  line-height: 1.5;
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
.flora-site-header {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--flora-grid-step);
  padding: var(--flora-grid-step);
  border-block-end: 1px solid var(--flora-text-secondary);
}
.flora-brand { font-weight: 600; text-decoration: none; }
.flora-nav-list {
  display: flex;
  flex-wrap: wrap;
  gap: var(--flora-grid-step-fine);
  margin: 0;
  padding: 0;
  list-style: none;
}
.flora-nav-link { display: inline-block; padding: var(--flora-grid-step-fine) var(--flora-sPx-8); }
.flora-nav-link[aria-current="page"] { color: var(--flora-white-template); text-decoration-thickness: 2px; }
.flora-page { max-width: calc(96 * var(--flora-grid-step)); margin-inline: auto; padding: var(--flora-grid-step); }
.flora-page__title { font-size: 2rem; margin-block: 0 var(--flora-grid-step); }
.flora-page__intro { margin-block: 0 var(--flora-grid-step); color: var(--flora-text-secondary); }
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
.flora-page.flora-trellis-web-feed { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-feed .flora-page__title,
.flora-trellis-web-feed .flora-page__intro,
.flora-trellis-web-feed .flora-profile__links,
.flora-trellis-web-feed .flora-pagination { margin: 0; overflow: hidden; }
.flora-trellis-web-feed .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-web-feed .flora-feed__list { display: grid; grid-template-columns: minmax(0, 1fr); grid-auto-rows: calc(var(--flora-trellis-repeat-item-h) * var(--flora-grid-step-fine)); row-gap: calc(var(--flora-trellis-repeat-gap) * var(--flora-grid-step-fine)); margin: 0; padding: 0; list-style: none; }
.flora-trellis-web-feed .flora-feed__list > li { overflow: hidden; }
.flora-trellis-web-feed .flora-pagination { display: flex; align-items: center; }
/* Client trellis: /rules scopes the generated web-rules box classes. */
.flora-page.flora-trellis-web-rules { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-rules .flora-page__title,
.flora-trellis-web-rules .flora-page__intro { margin: 0; overflow: hidden; }
.flora-trellis-web-rules .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-web-rules .flora-rules__list { display: grid; grid-template-columns: minmax(0, 1fr); grid-auto-rows: calc(var(--flora-trellis-repeat-item-h) * var(--flora-grid-step-fine)); row-gap: calc(var(--flora-trellis-repeat-gap) * var(--flora-grid-step-fine)); margin: 0; padding: 0; list-style: none; }
.flora-trellis-web-rules .flora-rules__list > li { margin: 0; overflow: hidden; }
/* Client trellis: /profile scopes the generated web-profile box classes. */
.flora-page.flora-trellis-web-profile { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-profile .flora-page__title,
.flora-trellis-web-profile .flora-page__intro,
.flora-trellis-web-profile .flora-profile__bio,
.flora-trellis-web-profile .flora-profile__links,
.flora-trellis-web-profile .flora-profile__back { margin: 0; overflow: hidden; }
.flora-trellis-web-profile .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-web-profile .flora-profile__posts { display: grid; grid-template-columns: minmax(0, 1fr); grid-auto-rows: calc(var(--flora-trellis-repeat-item-h) * var(--flora-grid-step-fine)); row-gap: calc(var(--flora-trellis-repeat-gap) * var(--flora-grid-step-fine)); margin: 0; padding: 0; list-style: none; }
.flora-trellis-web-profile .flora-profile__posts > li { margin: 0; overflow: hidden; }
/* Client trellis: /profile/{username} scopes the generated web-profile_username box classes. */
.flora-page.flora-trellis-web-profile_username { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-profile_username .flora-page__title,
.flora-trellis-web-profile_username .flora-page__intro,
.flora-trellis-web-profile_username .flora-profile__bio,
.flora-trellis-web-profile_username .flora-profile__links,
.flora-trellis-web-profile_username .flora-profile__back { margin: 0; overflow: hidden; }
.flora-trellis-web-profile_username .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-web-profile_username .flora-profile__posts { display: grid; grid-template-columns: minmax(0, 1fr); grid-auto-rows: calc(var(--flora-trellis-repeat-item-h) * var(--flora-grid-step-fine)); row-gap: calc(var(--flora-trellis-repeat-gap) * var(--flora-grid-step-fine)); margin: 0; padding: 0; list-style: none; }
.flora-trellis-web-profile_username .flora-profile__posts > li { margin: 0; overflow: hidden; }
/* Client trellis: /people scopes the generated web-people box classes. */
.flora-page.flora-trellis-web-people { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-people .flora-page__title,
.flora-trellis-web-people .flora-page__intro,
.flora-trellis-web-people .flora-trellis-web-people-summary { margin: 0; overflow: hidden; }
.flora-trellis-web-people .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-web-people .flora-trellis-web-people-search .flora-ui-form { max-width: none; margin: 0; }
.flora-trellis-web-people .flora-trellis-web-people-search .flora-people__clear { margin: 0; }
.flora-trellis-web-people .flora-people__list { display: grid; grid-template-columns: minmax(0, 1fr); grid-auto-rows: calc(var(--flora-trellis-repeat-item-h) * var(--flora-grid-step-fine)); row-gap: calc(var(--flora-trellis-repeat-gap) * var(--flora-grid-step-fine)); margin: 0; padding: 0; list-style: none; }
.flora-trellis-web-people .flora-people__list > li { margin: 0; overflow: hidden; }
.flora-trellis-web-people .flora-people__list > li > .flora-ui-card { padding-block: var(--flora-grid-step-fine); }
.flora-trellis-web-people .flora-people__list > li p { margin: 0; }
/* Client trellis: /login scopes the generated web-login box classes. */
.flora-page.flora-trellis-web-login { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-login .flora-page__title,
.flora-trellis-web-login .flora-page__intro { margin: 0; overflow: hidden; }
.flora-trellis-web-login .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-web-login .flora-trellis-web-login-form { margin: 0; }
.flora-trellis-web-login .flora-trellis-web-login-form .flora-ui-form { max-width: none; margin: 0; }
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
.flora-trellis-web-feed_compose .flora-trellis-web-feed_compose-form { margin: 0; }
.flora-trellis-web-feed_compose .flora-trellis-web-feed_compose-form .flora-ui-form { max-width: none; margin: 0; }
.flora-trellis-web-feed_compose .flora-trellis-web-feed_compose-form .flora-ui-textarea { box-sizing: border-box; inline-size: 100%; }
/* Client trellis: /compose scopes the generated web-compose box classes. The
   alias renders the same composer DOM as /feed/compose. */
.flora-page.flora-trellis-web-compose { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-compose .flora-page__title,
.flora-trellis-web-compose .flora-page__intro,
.flora-trellis-web-compose .flora-profile__links { margin: 0; overflow: hidden; }
.flora-trellis-web-compose .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-web-compose .flora-trellis-web-compose-form { margin: 0; }
.flora-trellis-web-compose .flora-trellis-web-compose-form .flora-ui-form { max-width: none; margin: 0; }
.flora-trellis-web-compose .flora-trellis-web-compose-form .flora-ui-textarea { box-sizing: border-box; inline-size: 100%; }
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
.flora-trellis-web-notifications .flora-notifications__list > li { margin: 0; overflow: hidden; }
.flora-trellis-web-notifications .flora-notifications__list > li .flora-post__title { margin: 0; }
/* The empty sentence and the refresh status stay unboxed: each is visible only
   when the unread badge is hidden, so both borrow the badge's row and span and
   never add an auto-placed grid item to the measured state. */
.flora-trellis-web-notifications .flora-notifications__empty,
.flora-trellis-web-notifications .flora-notifications__status { grid-column: 49 / span 288; grid-row: 21 / span 5; margin: 0; overflow: hidden; }
/* Client trellis: /download scopes the generated web-download box classes.
   The source groups the CTA/meta and the heading/list in sections with an
   accessible name; `display: contents` keeps that semantics while every boxed
   element stays a direct grid item of `<main>`. */
.flora-page.flora-trellis-web-download { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-download .flora-download__primary,
.flora-trellis-web-download .flora-download__versions { display: contents; }
.flora-trellis-web-download .flora-page__title,
.flora-trellis-web-download .flora-page__intro,
.flora-trellis-web-download .flora-download__meta,
.flora-trellis-web-download .flora-download__versions-heading { margin: 0; overflow: hidden; }
.flora-trellis-web-download .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-web-download .flora-download__cta {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: var(--flora-grid-step-fine);
  box-sizing: border-box;
  padding: 0 calc(2 * var(--flora-grid-step));
  border: 1px solid var(--flora-accent-dark);
  border-radius: calc(0.6 * var(--flora-grid-step));
  background: var(--flora-accent-dark);
  color: var(--flora-accent);
  font-size: var(--flora-sPx-15);
  text-decoration: none;
  white-space: nowrap;
  overflow: hidden;
}
.flora-trellis-web-download .flora-download__cta:hover { border-color: var(--flora-accent); color: var(--flora-white-template); }
.flora-trellis-web-download .flora-download__cta-icon { inline-size: calc(1.2 * var(--flora-grid-step)); block-size: calc(1.2 * var(--flora-grid-step)); flex: none; }
.flora-trellis-web-download .flora-download__meta { color: var(--flora-text-secondary); font-size: var(--flora-sPx-14); line-height: 1.5; }
.flora-trellis-web-download .flora-download__versions-heading { color: var(--flora-white-template); font-size: var(--flora-sPx-18); font-weight: 500; line-height: 1.35; }
.flora-trellis-web-download .flora-download__list { display: grid; grid-template-columns: minmax(0, 1fr); grid-auto-rows: calc(var(--flora-trellis-repeat-item-h) * var(--flora-grid-step-fine)); row-gap: calc(var(--flora-trellis-repeat-gap) * var(--flora-grid-step-fine)); margin: 0; padding: 0; list-style: none; overflow: hidden; }
.flora-trellis-web-download .flora-download__row { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: var(--flora-grid-step-fine); align-items: center; margin: 0; padding: 0; border-top: 1px solid var(--flora-accent-dark); overflow: hidden; }
.flora-trellis-web-download .flora-download__row:last-of-type { border-bottom: 1px solid var(--flora-accent-dark); }
.flora-trellis-web-download .flora-download__row-main { display: flex; flex-wrap: wrap; align-items: baseline; gap: var(--flora-grid-step-fine); min-inline-size: 0; }
.flora-trellis-web-download .flora-download__row-version { color: var(--flora-white-template); font-size: var(--flora-sPx-15); }
.flora-trellis-web-download .flora-download__row-meta { color: var(--flora-text-secondary); font-size: var(--flora-sPx-13); }
.flora-trellis-web-download .flora-download__row-link { margin-inline-end: calc(2 * var(--flora-grid-step)); color: var(--flora-accent); font-size: var(--flora-sPx-14); text-decoration: none; white-space: nowrap; }
.flora-trellis-web-download .flora-download__row-link:hover { color: var(--flora-gray-hover); }
/* Client trellis: /communities/own scopes the generated web-communities_own
   box classes. The surface is the source empty state: an H1 and one sentence
   with its link back to the communities list. */
.flora-page.flora-trellis-web-communities_own { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-communities_own .flora-page__title,
.flora-trellis-web-communities_own .flora-page__empty { margin: 0; overflow: hidden; }
.flora-trellis-web-communities_own .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
/* Client trellis: /communities scopes the generated web-communities box
   classes. The list owns the row rhythm; each card is one measured repeat row
   whose avatar, name and member counter are content inside the card box. */
.flora-page.flora-trellis-web-communities { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-communities .flora-page__title,
.flora-trellis-web-communities .flora-communities__own { margin: 0; overflow: hidden; }
.flora-trellis-web-communities .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-web-communities .flora-communities__list { display: grid; grid-template-columns: minmax(0, 1fr); grid-auto-rows: calc(var(--flora-trellis-repeat-item-h) * var(--flora-grid-step-fine)); row-gap: calc(var(--flora-trellis-repeat-gap) * var(--flora-grid-step-fine)); margin: 0; padding: 0; list-style: none; }
.flora-trellis-web-communities .flora-communities__list > li { margin: 0; overflow: hidden; }
.flora-trellis-web-communities .flora-communities__card { display: grid; grid-template-columns: auto minmax(0, 1fr); align-items: center; column-gap: calc(2 * var(--flora-grid-step-fine)); box-sizing: border-box; block-size: 100%; padding-block: var(--flora-grid-step-fine); border-block-end: 1px solid var(--flora-accent-dark); }
.flora-trellis-web-communities .flora-communities__avatar { display: grid; place-items: center; inline-size: calc(6 * var(--flora-grid-step-fine)); block-size: calc(6 * var(--flora-grid-step-fine)); border-radius: 50%; background: var(--flora-accent-dark); color: var(--flora-white-template); font-size: var(--flora-sPx-14); font-weight: 600; }
.flora-trellis-web-communities .flora-communities__body { display: grid; min-inline-size: 0; }
.flora-trellis-web-communities .flora-communities__name { overflow: hidden; font-size: var(--flora-sPx-15); font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-communities .flora-communities__members { color: var(--flora-text-secondary); font-size: var(--flora-sPx-13); }
/* The hint keeps its declared box in the loaded state: visibility, not
   display, so the empty state can never shift the measured rectangles. */
.flora-trellis-web-communities .flora-communities__empty { margin: 0; overflow: hidden; color: var(--flora-text-secondary); }
.flora-trellis-web-communities .flora-communities__empty[hidden] { display: block; visibility: hidden; }
.flora-trellis-web-communities .flora-communities__own .flora-nav-link { padding-block: 0; }
/* Client trellis: /communities/{slug} scopes the generated web-community box
   classes. The page is the source profile-card header: the community name, the
   member counter, the owner-only privacy note and the link back to the list. */
.flora-page.flora-trellis-web-community { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-community .flora-page__title,
.flora-trellis-web-community .flora-community__members,
.flora-trellis-web-community .flora-community__privacy,
.flora-trellis-web-community .flora-profile__back { margin: 0; overflow: hidden; }
.flora-trellis-web-community .flora-page__title { line-height: calc(var(--flora-trellis-size-h) * var(--flora-grid-step-fine)); }
.flora-trellis-web-community .flora-community__members { color: var(--flora-text-secondary); }
.flora-trellis-web-community .flora-community__privacy { color: var(--flora-text-secondary); }
/* The note keeps its declared box in the public state: visibility, not
   display, so the measured rectangles never depend on the privacy flag. */
.flora-trellis-web-community .flora-community__privacy[hidden] { display: block; visibility: hidden; }
/* Client trellis: /communities/{slug}/settings scopes the generated
   web-community_settings box classes. The page is the read-only adaptation of
   the source owner-only settings tabs: all three sections render at once, so
   the tab links are in-page anchors and every box always occupies its declared
   row. The box rectangles mirror
   design/layout/web/community_settings.json. */
.flora-page.flora-trellis-web-community_settings { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-community_settings-title { grid-column: 49 / span 288; grid-row: 4 / span 9; }
.flora-trellis-web-community_settings-tabs { grid-column: 49 / span 288; grid-row: 16 / span 9; }
.flora-trellis-web-community_settings-general_heading { grid-column: 49 / span 288; grid-row: 28 / span 8; }
.flora-trellis-web-community_settings-general_fields { grid-column: 49 / span 288; grid-row: 39 / span 21; }
.flora-trellis-web-community_settings-privacy_heading { grid-column: 49 / span 288; grid-row: 63 / span 8; }
.flora-trellis-web-community_settings-privacy_card { grid-column: 49 / span 288; grid-row: 74 / span 24; }
.flora-trellis-web-community_settings-danger_heading { grid-column: 49 / span 288; grid-row: 101 / span 8; }
.flora-trellis-web-community_settings-danger_hint { grid-column: 49 / span 288; grid-row: 112 / span 10; }
.flora-trellis-web-community_settings-danger_action { grid-column: 49 / span 288; grid-row: 125 / span 9; }
.flora-trellis-web-community_settings-back { grid-column: 49 / span 288; grid-row: 154 / span 7; }
.flora-trellis-web-community_settings .flora-page__title,
.flora-trellis-web-community_settings .flora-community-settings__tabs,
.flora-trellis-web-community_settings .flora-community-settings__heading,
.flora-trellis-web-community_settings .flora-community-settings__fields,
.flora-trellis-web-community_settings .flora-community-settings__card,
.flora-trellis-web-community_settings .flora-community-settings__danger-hint,
.flora-trellis-web-community_settings .flora-community-settings__danger-action,
.flora-trellis-web-community_settings .flora-profile__back { margin: 0; overflow: hidden; }
.flora-trellis-web-community_settings .flora-page__title { line-height: calc(9 * var(--flora-grid-step-fine)); }
.flora-trellis-web-community_settings .flora-community-settings__tabs { display: flex; align-items: stretch; gap: calc(4 * var(--flora-grid-step-fine)); }
.flora-trellis-web-community_settings .flora-community-settings__tab { display: inline-flex; align-items: center; padding-inline: calc(1 * var(--flora-grid-step-fine)); color: var(--flora-text-secondary); font-size: var(--flora-sPx-15); text-decoration: none; white-space: nowrap; }
.flora-trellis-web-community_settings .flora-community-settings__tab:hover { color: var(--flora-white-template); }
.flora-trellis-web-community_settings .flora-community-settings__heading { font-size: 1.25rem; font-weight: 500; line-height: calc(8 * var(--flora-grid-step-fine)); text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-community_settings .flora-community-settings__fields { display: grid; grid-template-rows: calc(6 * var(--flora-grid-step-fine)) calc(6 * var(--flora-grid-step-fine)) calc(5 * var(--flora-grid-step-fine)); row-gap: calc(2 * var(--flora-grid-step-fine)); align-content: start; }
.flora-trellis-web-community_settings .flora-community-settings__field { display: flex; align-items: center; gap: calc(2 * var(--flora-grid-step-fine)); min-inline-size: 0; margin: 0; }
.flora-trellis-web-community_settings .flora-community-settings__label { flex: none; inline-size: calc(24 * var(--flora-grid-step-fine)); color: var(--flora-text-secondary); font-size: var(--flora-sPx-15); }
.flora-trellis-web-community_settings .flora-community-settings__value { overflow: hidden; font-size: var(--flora-sPx-15); text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-community_settings .flora-community-settings__hint { margin: 0; color: var(--flora-text-secondary); font-size: var(--flora-sPx-13); }
.flora-trellis-web-community_settings .flora-community-settings__card { display: flex; align-items: center; justify-content: space-between; gap: calc(4 * var(--flora-grid-step-fine)); box-sizing: border-box; padding-inline: calc(3 * var(--flora-grid-step-fine)); border: 1px solid var(--flora-accent-dark); border-radius: var(--flora-sPx-16); }
.flora-trellis-web-community_settings .flora-community-settings__card-info { display: grid; row-gap: calc(1 * var(--flora-grid-step-fine)); min-inline-size: 0; }
.flora-trellis-web-community_settings .flora-community-settings__card-title { margin: 0; font-size: var(--flora-sPx-15); font-weight: 500; }
.flora-trellis-web-community_settings .flora-community-settings__card-desc { margin: 0; color: var(--flora-text-secondary); font-size: var(--flora-sPx-13); }
.flora-trellis-web-community_settings .flora-community-settings__toggle { display: inline-flex; flex: none; align-items: center; gap: calc(2 * var(--flora-grid-step-fine)); color: var(--flora-text-secondary); font-size: var(--flora-sPx-14); }
.flora-trellis-web-community_settings .flora-community-settings__toggle input { inline-size: calc(3 * var(--flora-grid-step-fine)); block-size: calc(3 * var(--flora-grid-step-fine)); margin: 0; accent-color: var(--flora-accent); }
.flora-trellis-web-community_settings .flora-community-settings__danger-hint { display: grid; align-content: start; row-gap: calc(1 * var(--flora-grid-step-fine)); }
.flora-trellis-web-community_settings .flora-community-settings__danger-action { display: flex; align-items: center; }
.flora-trellis-web-community_settings .flora-community-settings__danger { display: inline-flex; align-items: center; justify-content: center; box-sizing: border-box; block-size: 100%; padding-inline: calc(4 * var(--flora-grid-step-fine)); border: 1px solid var(--flora-signal); border-radius: 999px; background: transparent; color: var(--flora-signal); font: inherit; font-size: var(--flora-sPx-15); white-space: nowrap; }
.flora-trellis-web-community_settings .flora-community-settings__danger:disabled { opacity: 0.5; }
.flora-trellis-web-community_settings .flora-profile__back .flora-nav-link { padding-block: 0; }
/* Client trellis: /music/genre/{genreId} and
   /music/genre/{genreId}/{subgenreId} share the genre view and scope the
   generated web-music_genre / web-music_subgenre box classes. The page is the
   source genre header (kicker, title, inert subgenre chips) above the
   popular/new track collections; the subgenre route only marks one chip
   active, and the two collection boxes keep their declared height with and
   without tracks. */
.flora-page.flora-trellis-web-music_genre,
.flora-page.flora-trellis-web-music_subgenre { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-music_genre .flora-music-genre__heading,
.flora-trellis-web-music_subgenre .flora-music-genre__heading,
.flora-trellis-web-music_genre .flora-music-genre__chips,
.flora-trellis-web-music_subgenre .flora-music-genre__chips,
.flora-trellis-web-music_genre .flora-music-genre__collection,
.flora-trellis-web-music_subgenre .flora-music-genre__collection { margin: 0; overflow: hidden; }
.flora-trellis-web-music_genre .flora-music-genre__heading,
.flora-trellis-web-music_subgenre .flora-music-genre__heading { display: flex; flex-direction: column; justify-content: flex-start; }
.flora-trellis-web-music_genre .flora-music-genre__kicker,
.flora-trellis-web-music_subgenre .flora-music-genre__kicker { margin: 0; color: var(--flora-text-secondary); font-size: var(--flora-sPx-13); line-height: calc(3 * var(--flora-grid-step-fine)); }
.flora-trellis-web-music_genre .flora-music-genre__title,
.flora-trellis-web-music_subgenre .flora-music-genre__title { margin: 0; overflow: hidden; font-size: 1.5rem; font-weight: 500; line-height: calc(6 * var(--flora-grid-step-fine)); text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-music_genre .flora-music-genre__chips,
.flora-trellis-web-music_subgenre .flora-music-genre__chips { display: flex; align-items: stretch; gap: calc(var(--flora-trellis-repeat-gap) * var(--flora-grid-step-fine)); }
.flora-trellis-web-music_genre .flora-music-genre__chip,
.flora-trellis-web-music_subgenre .flora-music-genre__chip { display: inline-flex; align-items: center; justify-content: center; box-sizing: border-box; inline-size: calc(var(--flora-trellis-repeat-item-h) * var(--flora-grid-step-fine)); block-size: 100%; padding-inline: calc(1 * var(--flora-grid-step-fine)); overflow: hidden; border: 1px solid var(--flora-accent-dark); border-radius: 999px; color: var(--flora-text-secondary); font-size: var(--flora-sPx-13); text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-music_genre .flora-music-genre__chip--active,
.flora-trellis-web-music_subgenre .flora-music-genre__chip--active { border-color: var(--flora-accent); background: var(--flora-accent); color: var(--flora-on-accent); }
.flora-trellis-web-music_genre .flora-music-genre__collection,
.flora-trellis-web-music_subgenre .flora-music-genre__collection { display: grid; grid-template-rows: auto auto; align-content: start; row-gap: calc(2 * var(--flora-grid-step-fine)); }
.flora-trellis-web-music_genre .flora-music-genre__collection-title,
.flora-trellis-web-music_subgenre .flora-music-genre__collection-title { margin: 0; overflow: hidden; font-size: 1.25rem; font-weight: 500; line-height: calc(6 * var(--flora-grid-step-fine)); text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-music_genre .flora-music-genre__tracks,
.flora-trellis-web-music_subgenre .flora-music-genre__tracks { display: grid; grid-auto-flow: column; grid-auto-columns: calc(42 * var(--flora-grid-step-fine)); align-items: start; column-gap: calc(4 * var(--flora-grid-step-fine)); margin: 0; padding: 0; list-style: none; }
.flora-trellis-web-music_genre .flora-music-genre__track,
.flora-trellis-web-music_subgenre .flora-music-genre__track { display: grid; row-gap: calc(1 * var(--flora-grid-step-fine)); min-inline-size: 0; }
.flora-trellis-web-music_genre .flora-music-genre__cover,
.flora-trellis-web-music_subgenre .flora-music-genre__cover { display: grid; place-items: center; block-size: calc(33 * var(--flora-grid-step-fine)); border-radius: var(--flora-sPx-18); background: var(--flora-accent-dark); color: var(--flora-white-template); font-size: 2rem; font-weight: 600; }
.flora-trellis-web-music_genre .flora-music-genre__track-body,
.flora-trellis-web-music_subgenre .flora-music-genre__track-body { display: grid; min-inline-size: 0; }
.flora-trellis-web-music_genre .flora-music-genre__track-title,
.flora-trellis-web-music_subgenre .flora-music-genre__track-title { overflow: hidden; font-size: var(--flora-sPx-15); font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-music_genre .flora-music-genre__track-artist,
.flora-trellis-web-music_subgenre .flora-music-genre__track-artist,
.flora-trellis-web-music_genre .flora-music-genre__track-duration,
.flora-trellis-web-music_subgenre .flora-music-genre__track-duration { color: var(--flora-text-secondary); font-size: var(--flora-sPx-13); }
.flora-trellis-web-music_genre .flora-music-genre__empty,
.flora-trellis-web-music_subgenre .flora-music-genre__empty { margin: 0; color: var(--flora-text-secondary); }
/* Client trellis: /music hub. The page is the source music header (title,
   search, browse tabs) above the "Жанры" carousel; every genre card is a
   square token-coloured tile linked to its genre page. The carousel repeats on
   the x axis, so a card is one square `item_h` wide and fills the declared
   container height. */
.flora-page.flora-trellis-web-music { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-music .flora-music__heading,
.flora-trellis-web-music .flora-music__search,
.flora-trellis-web-music .flora-music__tabs,
.flora-trellis-web-music .flora-music__genres-heading,
.flora-trellis-web-music .flora-music__genres { margin: 0; overflow: hidden; }
.flora-trellis-web-music .flora-music__heading { display: flex; flex-direction: column; justify-content: flex-start; }
.flora-trellis-web-music .flora-music__title { margin: 0; overflow: hidden; font-size: 1.5rem; font-weight: 500; line-height: calc(6 * var(--flora-grid-step-fine)); text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-music .flora-music__search { display: grid; align-items: center; }
.flora-trellis-web-music .flora-music__search-input { box-sizing: border-box; inline-size: 100%; block-size: 100%; margin: 0; }
.flora-trellis-web-music .flora-music__tabs { display: flex; align-items: stretch; gap: calc(4 * var(--flora-grid-step-fine)); }
.flora-trellis-web-music .flora-music__tab { display: inline-flex; align-items: center; padding-inline: calc(1 * var(--flora-grid-step-fine)); color: var(--flora-text-secondary); font-size: var(--flora-sPx-15); white-space: nowrap; }
.flora-trellis-web-music .flora-music__tab--active { border-block-end: 2px solid var(--flora-accent); color: var(--flora-white-template); }
.flora-trellis-web-music .flora-music__genres-heading { font-size: 1.25rem; font-weight: 500; line-height: calc(6 * var(--flora-grid-step-fine)); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-music .flora-music__genres { display: flex; align-items: stretch; gap: calc(var(--flora-trellis-repeat-gap) * var(--flora-grid-step-fine)); min-inline-size: 0; }
.flora-trellis-web-music .flora-music__genre { position: relative; display: block; flex: 0 0 calc(var(--flora-trellis-repeat-item-h) * var(--flora-grid-step-fine)); inline-size: calc(var(--flora-trellis-repeat-item-h) * var(--flora-grid-step-fine)); block-size: 100%; overflow: hidden; border-radius: var(--flora-sPx-16); background: #101011; text-decoration: none; }
.flora-trellis-web-music .flora-music__genre-art { position: absolute; inset: 0; background: var(--flora-accent-dark); }
.flora-trellis-web-music .flora-music__genre-title { position: absolute; inset-inline: 0; inset-block-end: 0; padding: calc(2 * var(--flora-grid-step-fine)); overflow: hidden; color: var(--flora-white-template); font-size: var(--flora-sPx-15); font-weight: 500; line-height: calc(4 * var(--flora-grid-step-fine)); text-overflow: ellipsis; white-space: nowrap; }
/* Client trellis: /music/artist/{artistUuid} scopes the generated
   web-music_artist box classes. The page is the source artist header (kicker,
   name, track counter, optional profile link and the inert listen button)
   above the divider and the first page of artist tracks; the track container
   keeps its declared height with and without tracks. The box rectangles mirror
   design/layout/web/music_artist.json. */
.flora-page.flora-trellis-web-music_artist { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-music_artist-kicker { grid-column: 49 / span 288; grid-row: 4 / span 9; }
.flora-trellis-web-music_artist-title { grid-column: 49 / span 288; grid-row: 13 / span 12; }
.flora-trellis-web-music_artist-meta { grid-column: 49 / span 288; grid-row: 28 / span 6; }
.flora-trellis-web-music_artist-actions { grid-column: 49 / span 288; grid-row: 37 / span 9; }
.flora-trellis-web-music_artist-divider { grid-column: 49 / span 288; grid-row: 49 / span 3; }
.flora-trellis-web-music_artist-tracks { grid-column: 49 / span 288; grid-row: 55 / span 60; }
.flora-trellis-web-music_artist .flora-music-artist__kicker,
.flora-trellis-web-music_artist .flora-music-artist__title,
.flora-trellis-web-music_artist .flora-music-artist__meta,
.flora-trellis-web-music_artist .flora-music-artist__actions,
.flora-trellis-web-music_artist .flora-music-artist__tracks { margin: 0; overflow: hidden; }
.flora-trellis-web-music_artist .flora-music-artist__kicker { color: var(--flora-text-secondary); font-size: var(--flora-sPx-13); line-height: calc(9 * var(--flora-grid-step-fine)); }
.flora-trellis-web-music_artist .flora-music-artist__title { font-size: 1.5rem; font-weight: 500; line-height: calc(12 * var(--flora-grid-step-fine)); text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-music_artist .flora-music-artist__meta { display: flex; align-items: center; gap: calc(3 * var(--flora-grid-step-fine)); color: var(--flora-text-secondary); font-size: var(--flora-sPx-15); }
.flora-trellis-web-music_artist .flora-music-artist__profile { color: var(--flora-accent); text-decoration: none; white-space: nowrap; }
.flora-trellis-web-music_artist .flora-music-artist__profile:hover { color: var(--flora-gray-hover); }
.flora-trellis-web-music_artist .flora-music-artist__actions { display: flex; align-items: stretch; }
.flora-trellis-web-music_artist .flora-music-artist__listen { display: inline-flex; align-items: center; justify-content: center; box-sizing: border-box; block-size: 100%; padding-inline: calc(4 * var(--flora-grid-step-fine)); border: 1px solid var(--flora-accent-dark); border-radius: 999px; background: var(--flora-accent-dark); color: var(--flora-accent); font-size: var(--flora-sPx-15); white-space: nowrap; }
.flora-trellis-web-music_artist .flora-music-artist__listen:disabled { opacity: 0.5; }
.flora-trellis-web-music_artist .flora-music-artist__divider { margin: 0; border: 0; border-block-start: 1px solid var(--flora-accent-dark); }
.flora-trellis-web-music_artist .flora-music-artist__list { display: grid; grid-auto-rows: calc(18 * var(--flora-grid-step-fine)); row-gap: calc(3 * var(--flora-grid-step-fine)); margin: 0; padding: 0; list-style: none; }
.flora-trellis-web-music_artist .flora-music-artist__track { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; column-gap: calc(3 * var(--flora-grid-step-fine)); min-inline-size: 0; overflow: hidden; }
.flora-trellis-web-music_artist .flora-music-artist__track-body { display: grid; min-inline-size: 0; }
.flora-trellis-web-music_artist .flora-music-artist__track-title { overflow: hidden; font-size: var(--flora-sPx-15); font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-music_artist .flora-music-artist__track-artist,
.flora-trellis-web-music_artist .flora-music-artist__track-duration { color: var(--flora-text-secondary); font-size: var(--flora-sPx-13); }
.flora-trellis-web-music_artist .flora-music-artist__track-duration { white-space: nowrap; }
.flora-trellis-web-music_artist .flora-music-artist__empty { margin: 0; color: var(--flora-text-secondary); font-size: var(--flora-sPx-15); }
/* Client trellis: /music/playlist/{playlistId} scopes the generated
   web-music_playlist box classes. The page is the source playlist header (a
   plain cover tile, kicker, title, track counter and the inert listen button)
   above the divider and the playlist tracks; the track container keeps its
   declared height with and without tracks. The box rectangles mirror
   design/layout/web/music_playlist.json. */
.flora-page.flora-trellis-web-music_playlist { display: grid; grid-auto-flow: row; grid-auto-columns: var(--flora-grid-step-fine); grid-auto-rows: var(--flora-grid-step-fine); max-inline-size: none; margin: 0; padding: 0; }
.flora-trellis-web-music_playlist-cover { grid-column: 49 / span 24; grid-row: 14 / span 12; }
.flora-trellis-web-music_playlist-kicker { grid-column: 79 / span 258; grid-row: 4 / span 9; }
.flora-trellis-web-music_playlist-title { grid-column: 79 / span 258; grid-row: 13 / span 12; }
.flora-trellis-web-music_playlist-meta { grid-column: 79 / span 258; grid-row: 28 / span 6; }
.flora-trellis-web-music_playlist-actions { grid-column: 79 / span 258; grid-row: 37 / span 9; }
.flora-trellis-web-music_playlist-divider { grid-column: 49 / span 288; grid-row: 49 / span 3; }
.flora-trellis-web-music_playlist-tracks { grid-column: 49 / span 288; grid-row: 55 / span 60; }
.flora-trellis-web-music_playlist .flora-music-playlist__cover,
.flora-trellis-web-music_playlist .flora-music-playlist__kicker,
.flora-trellis-web-music_playlist .flora-music-playlist__title,
.flora-trellis-web-music_playlist .flora-music-playlist__meta,
.flora-trellis-web-music_playlist .flora-music-playlist__actions,
.flora-trellis-web-music_playlist .flora-music-playlist__tracks { margin: 0; overflow: hidden; }
.flora-trellis-web-music_playlist .flora-music-playlist__cover { border: 1px solid var(--flora-accent-dark); border-radius: var(--flora-sPx-16); background: var(--flora-accent-dark); }
.flora-trellis-web-music_playlist .flora-music-playlist__kicker { color: var(--flora-text-secondary); font-size: var(--flora-sPx-13); line-height: calc(9 * var(--flora-grid-step-fine)); }
.flora-trellis-web-music_playlist .flora-music-playlist__title { font-size: 1.5rem; font-weight: 500; line-height: calc(12 * var(--flora-grid-step-fine)); text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-music_playlist .flora-music-playlist__meta { color: var(--flora-text-secondary); font-size: var(--flora-sPx-15); line-height: calc(6 * var(--flora-grid-step-fine)); }
.flora-trellis-web-music_playlist .flora-music-playlist__actions { display: flex; align-items: stretch; }
.flora-trellis-web-music_playlist .flora-music-playlist__listen { display: inline-flex; align-items: center; justify-content: center; box-sizing: border-box; block-size: 100%; padding-inline: calc(4 * var(--flora-grid-step-fine)); border: 1px solid var(--flora-accent-dark); border-radius: 999px; background: var(--flora-accent-dark); color: var(--flora-accent); font-size: var(--flora-sPx-15); white-space: nowrap; }
.flora-trellis-web-music_playlist .flora-music-playlist__listen:disabled { opacity: 0.5; }
.flora-trellis-web-music_playlist .flora-music-playlist__divider { margin: 0; border: 0; border-block-start: 1px solid var(--flora-accent-dark); }
.flora-trellis-web-music_playlist .flora-music-playlist__list { display: grid; grid-auto-rows: calc(18 * var(--flora-grid-step-fine)); row-gap: calc(3 * var(--flora-grid-step-fine)); margin: 0; padding: 0; list-style: none; }
.flora-trellis-web-music_playlist .flora-music-playlist__track { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; column-gap: calc(3 * var(--flora-grid-step-fine)); min-inline-size: 0; overflow: hidden; }
.flora-trellis-web-music_playlist .flora-music-playlist__track-body { display: grid; min-inline-size: 0; }
.flora-trellis-web-music_playlist .flora-music-playlist__track-title { overflow: hidden; font-size: var(--flora-sPx-15); font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
.flora-trellis-web-music_playlist .flora-music-playlist__track-artist,
.flora-trellis-web-music_playlist .flora-music-playlist__track-duration { color: var(--flora-text-secondary); font-size: var(--flora-sPx-13); }
.flora-trellis-web-music_playlist .flora-music-playlist__track-duration { white-space: nowrap; }
.flora-trellis-web-music_playlist .flora-music-playlist__empty { margin: 0; color: var(--flora-text-secondary); font-size: var(--flora-sPx-15); }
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
.flora-account { margin-inline-start: auto; }
.flora-account .flora-ui-form { max-width: none; margin: 0; }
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
  gap: var(--flora-grid-step-fine);
  align-items: baseline;
}
.flora-notifications__item[data-flora-unread="true"] .flora-post__title {
  font-weight: 600;
}
.flora-notifications__item[data-flora-unread="true"]::before {
  content: "";
  flex: none;
  inline-size: var(--flora-sPx-6);
  block-size: var(--flora-sPx-6);
  border-radius: 50%;
  background: var(--flora-signal-solid);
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
.flora-messaging-frame {
  display: block;
  inline-size: 100%;
  min-block-size: calc(48 * var(--flora-grid-step));
  border: 0;
}
.flora-messaging__status { margin-block: 0 var(--flora-grid-step); }
.flora-messaging__popup {
  margin-block: 0 var(--flora-grid-step);
  padding: var(--flora-grid-step-fine) var(--flora-grid-step);
  border: 1px solid var(--flora-text-secondary);
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  cursor: pointer;
}
.flora-messaging__popup:hover { border-color: var(--flora-white-template); }
.flora-messaging__note { margin-block: 0 var(--flora-grid-step); color: var(--flora-text-secondary); }
.flora-messaging__popup[hidden],
.flora-messaging__note[hidden],
.flora-messaging-frame[hidden] { display: none; }
.flora-site-footer {
  padding: var(--flora-grid-step);
  border-block-start: 1px solid var(--flora-text-secondary);
  color: var(--flora-text-secondary);
}
.flora-site-footer p { margin: 0; }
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
/* Messaging-origin chat skeleton (P6-2f); mobile-first single column. */
.flora-chat {
  display: grid;
  gap: var(--flora-grid-step);
  grid-template-columns: minmax(0, 1fr);
  align-items: start;
  margin-block-start: var(--flora-grid-step);
}
@media (min-width: 60rem) {
  .flora-chat { grid-template-columns: minmax(0, 2fr) minmax(0, 3fr); }
}
.flora-chat__panel { min-inline-size: 0; }
.flora-chat__heading { margin-block: 0 var(--flora-grid-step-fine); font-size: 1.125rem; }
.flora-chat__empty,
.flora-chat__peer { margin-block: 0 var(--flora-grid-step-fine); color: var(--flora-text-secondary); }
.flora-chat__peer { color: var(--flora-white-template); font-weight: 600; }
.flora-chat__conversations,
.flora-chat__messages {
  display: flex;
  flex-direction: column;
  gap: var(--flora-grid-step-fine);
  max-block-size: calc(40 * var(--flora-grid-step));
  margin: 0;
  padding: 0;
  list-style: none;
  overflow-y: auto;
}
.flora-chat__conversation {
  display: block;
  inline-size: 100%;
  padding: var(--flora-grid-step-fine) var(--flora-grid-step);
  border: 1px solid var(--flora-text-secondary);
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  text-align: start;
  cursor: pointer;
}
.flora-chat__conversation:hover,
.flora-chat__conversation:focus-visible { border-color: var(--flora-white-template); }
.flora-chat__conversation[aria-current="true"] { border-color: var(--flora-accent); }
.flora-chat__row { display: flex; flex-wrap: wrap; align-items: baseline; gap: var(--flora-grid-step-fine); }
.flora-chat__conversation-name { font-weight: 600; }
.flora-chat__conversation-time,
.flora-chat__conversation-preview { color: var(--flora-text-secondary); }
.flora-chat__conversation-preview { margin: 0; overflow-wrap: anywhere; }
.flora-chat__conversation-unread {
  margin-inline-start: auto;
  padding: 0 var(--flora-grid-step-fine);
  border: 1px solid var(--flora-accent);
  color: var(--flora-white-template);
}
.flora-chat__message {
  max-inline-size: calc(48 * var(--flora-grid-step));
  margin-block: 0;
  padding: var(--flora-grid-step-fine) var(--flora-grid-step);
  border: 1px solid var(--flora-text-secondary);
  overflow-wrap: anywhere;
}
.flora-chat__message[data-from="me"] {
  margin-inline-start: auto;
  border-color: var(--flora-accent);
}
.flora-chat__message-text { margin: 0; }
.flora-chat__message-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: var(--flora-grid-step-fine);
  margin-block-start: var(--flora-grid-step-fine);
}
.flora-chat__message-time { color: var(--flora-text-secondary); }
.flora-chat__share {
  margin-inline-start: auto;
  padding: 0 var(--flora-grid-step-fine);
  border: 1px solid var(--flora-text-secondary);
  background: transparent;
  color: var(--flora-text-secondary);
  font: inherit;
  font-size: 0.875rem;
  cursor: pointer;
}
.flora-chat__share:hover,
.flora-chat__share:focus-visible {
  border-color: var(--flora-white-template);
  color: var(--flora-white-template);
}
.flora-chat__share-status { margin-block: 0 var(--flora-grid-step-fine); color: var(--flora-text-secondary); }
.flora-chat__share-status[data-flora-share-state="error"] { color: var(--flora-signal); }
.flora-chat__error { margin-block: 0 var(--flora-grid-step-fine); color: var(--flora-signal); }
.flora-chat__retry,
.flora-chat__more {
  margin-block-end: var(--flora-grid-step);
  padding: var(--flora-grid-step-fine) var(--flora-grid-step);
  border: 1px solid var(--flora-text-secondary);
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  cursor: pointer;
}
.flora-chat__retry:hover,
.flora-chat__more:hover { border-color: var(--flora-white-template); }
.flora-chat__more[disabled] { opacity: 0.6; cursor: default; }
.flora-chat__locked {
  margin-block-start: var(--flora-grid-step);
  padding: var(--flora-grid-step);
  border: 1px solid var(--flora-text-secondary);
}
.flora-chat__locked p { margin: 0; color: var(--flora-text-secondary); }
.flora-chat__unlock {
  margin-block: var(--flora-grid-step);
  padding: var(--flora-grid-step);
  border: 1px solid var(--flora-text-secondary);
}
.flora-chat__unlock p { margin: 0 0 var(--flora-grid-step-fine); color: var(--flora-text-secondary); }
.flora-chat__unlock form,
.flora-chat__composer {
  display: grid;
  gap: var(--flora-grid-step-fine);
  margin-block-start: var(--flora-grid-step-fine);
}
.flora-chat__unlock label,
.flora-chat__composer label { font-weight: 600; }
.flora-chat__unlock form[hidden],
.flora-chat__composer[hidden] { display: none; }
.flora-chat__unlock input,
.flora-chat__composer textarea {
  inline-size: 100%;
  padding: var(--flora-grid-step-fine);
  border: 1px solid var(--flora-text-secondary);
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
}
.flora-chat__unlock input:focus-visible,
.flora-chat__composer textarea:focus-visible { border-color: var(--flora-white-template); }
.flora-chat__unlock button,
.flora-chat__composer button {
  justify-self: start;
  padding: var(--flora-grid-step-fine) var(--flora-grid-step);
  border: 1px solid var(--flora-accent);
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  cursor: pointer;
}
.flora-chat__unlock button:hover,
.flora-chat__composer button:hover { border-color: var(--flora-white-template); }
.flora-chat__recovery {
  margin-block-start: var(--flora-grid-step);
  padding-block-start: var(--flora-grid-step-fine);
  border-block-start: 1px dashed var(--flora-text-secondary);
}
.flora-chat__recovery[hidden] { display: none; }
.flora-chat__recovery p { margin: 0 0 var(--flora-grid-step-fine); color: var(--flora-text-secondary); }
.flora-chat__recovery button[hidden] { display: none; }
.flora-chat__recovery p#flora-chat-recovery-error:not([hidden]) { color: var(--flora-signal); }
.flora-chat__devices {
  margin-block: var(--flora-grid-step);
  padding: var(--flora-grid-step);
  border: 1px solid var(--flora-text-secondary);
}
.flora-chat__devices p { margin: 0 0 var(--flora-grid-step-fine); color: var(--flora-text-secondary); }
.flora-chat__devices-list {
  display: grid;
  gap: var(--flora-grid-step-fine);
  margin: 0;
  padding: 0;
  list-style: none;
}
.flora-chat__device {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--flora-grid-step-fine);
  padding: var(--flora-grid-step-fine);
  border: 1px solid var(--flora-text-secondary);
}
.flora-chat__device-name { font-weight: 600; }
.flora-chat__device-status { color: var(--flora-text-secondary); }
.flora-chat__device-current { color: var(--flora-text-secondary); font-style: italic; }
.flora-chat__device button {
  padding: var(--flora-grid-step-fine) var(--flora-grid-step);
  border: 1px solid var(--flora-accent);
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  cursor: pointer;
}
.flora-chat__device button:hover { border-color: var(--flora-white-template); }
.flora-chat__devices-refresh {
  margin-block-start: var(--flora-grid-step-fine);
  padding: var(--flora-grid-step-fine) var(--flora-grid-step);
  border: 1px solid var(--flora-accent);
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  cursor: pointer;
}
.flora-chat__devices-refresh:hover { border-color: var(--flora-white-template); }
.flora-chat__devices-hint[hidden],
.flora-chat__devices-convert[hidden] { display: none; }
.flora-chat__devices-convert {
  margin-block-start: var(--flora-grid-step-fine);
  margin-inline-end: var(--flora-grid-step-fine);
  padding: var(--flora-grid-step-fine) var(--flora-grid-step);
  border: 1px solid var(--flora-accent);
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  cursor: pointer;
}
.flora-chat__devices-convert:hover { border-color: var(--flora-white-template); }
.flora-chat__devices-convert:disabled { cursor: default; opacity: 0.6; }
.flora-chat__composer {
  margin-block-start: var(--flora-grid-step);
  padding: var(--flora-grid-step);
  border: 1px solid var(--flora-text-secondary);
}
.flora-chat__composer-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--flora-grid-step-fine);
}
.flora-chat__composer-actions button { justify-self: auto; }
.flora-chat__voice-record { border-color: var(--flora-text-secondary); }
.flora-chat__recorder {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--flora-grid-step-fine);
  padding: var(--flora-grid-step-fine);
  border: 1px dashed var(--flora-text-secondary);
}
.flora-chat__recorder[hidden] { display: none; }
.flora-chat__recorder .flora-chat__recorder-wave {
  flex-basis: 100%;
  inline-size: 100%;
  block-size: calc(3 * var(--flora-grid-step));
}
.flora-chat__recorder-wave[hidden] { display: none; }
.flora-chat__recorder-wave .flora-chat__wave-bar { background: var(--flora-accent); }
.flora-chat__recorder-status { margin: 0; color: var(--flora-text-secondary); }
.flora-chat__recorder-actions { display: flex; gap: var(--flora-grid-step-fine); }
.flora-chat__voice {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--flora-grid-step-fine);
  margin-block-start: var(--flora-grid-step-fine);
}
.flora-chat__voice-play {
  padding: 0 var(--flora-grid-step-fine);
  border: 1px solid var(--flora-accent);
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  cursor: pointer;
}
.flora-chat__voice-play:hover { border-color: var(--flora-white-template); }
.flora-chat__voice-play[disabled] { opacity: 0.6; cursor: progress; }
.flora-chat__wave {
  display: flex;
  align-items: flex-end;
  gap: 1px;
  block-size: calc(3 * var(--flora-grid-step));
  inline-size: calc(12 * var(--flora-grid-step));
}
.flora-chat__wave-bar { display: block; inline-size: 2px; background: var(--flora-accent); block-size: 8%; }
.flora-chat__wave-bar[data-level="1"] { block-size: 16%; }
.flora-chat__wave-bar[data-level="2"] { block-size: 24%; }
.flora-chat__wave-bar[data-level="3"] { block-size: 32%; }
.flora-chat__wave-bar[data-level="4"] { block-size: 40%; }
.flora-chat__wave-bar[data-level="5"] { block-size: 48%; }
.flora-chat__wave-bar[data-level="6"] { block-size: 56%; }
.flora-chat__wave-bar[data-level="7"] { block-size: 64%; }
.flora-chat__wave-bar[data-level="8"] { block-size: 72%; }
.flora-chat__wave-bar[data-level="9"] { block-size: 80%; }
.flora-chat__wave-bar[data-level="10"] { block-size: 90%; }
.flora-chat__wave-bar[data-level="11"] { block-size: 100%; }
.flora-chat__voice-time { color: var(--flora-text-secondary); font-variant-numeric: tabular-nums; }
.flora-chat__voice-status { flex-basis: 100%; margin: 0; color: var(--flora-signal); }
.flora-chat__voice[data-state="error"] .flora-chat__wave { opacity: 0.5; }
.flora-chat__photo-pick { border-color: var(--flora-text-secondary); }
.flora-chat__photo-stage {
  display: flex;
  flex-direction: column;
  gap: var(--flora-grid-step-fine);
  margin-block-end: var(--flora-grid-step-fine);
  padding: var(--flora-grid-step-fine);
  border: 1px solid var(--flora-text-secondary);
}
.flora-chat__photo-stage-list {
  display: flex;
  flex-wrap: wrap;
  gap: var(--flora-grid-step-fine);
  margin: 0;
  padding: 0;
  list-style: none;
}
.flora-chat__photo-stage-item {
  display: flex;
  flex-direction: column;
  gap: var(--flora-grid-step-fine);
  align-items: flex-start;
}
.flora-chat__photo-stage-image {
  display: block;
  inline-size: calc(12 * var(--flora-grid-step));
  block-size: calc(12 * var(--flora-grid-step));
  object-fit: cover;
}
.flora-chat__photo-stage-remove {
  font: inherit;
  cursor: pointer;
}
.flora-chat__photo-stage-actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--flora-grid-step-fine);
}
.flora-chat__photos {
  display: flex;
  flex-wrap: wrap;
  gap: var(--flora-grid-step-fine);
  margin-block-start: var(--flora-grid-step-fine);
}
.flora-chat__photo {
  border: 1px solid var(--flora-text-secondary);
  background: transparent;
}
.flora-chat__photo[data-state="ready"] { border-color: var(--flora-accent); }
.flora-chat__photo-load {
  padding: var(--flora-grid-step-fine) var(--flora-grid-step);
  border: 0;
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  cursor: pointer;
}
.flora-chat__photo-load:hover { text-decoration: underline; }
.flora-chat__photo-load[disabled] { opacity: 0.6; cursor: progress; }
.flora-chat__photo-image {
  display: block;
  max-inline-size: calc(36 * var(--flora-grid-step));
  block-size: auto;
}
.flora-chat__photo-status { flex-basis: 100%; margin: 0; color: var(--flora-signal); }
.flora-chat__video-pick { border-color: var(--flora-text-secondary); }
.flora-chat__video {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--flora-grid-step-fine);
  margin-block-start: var(--flora-grid-step-fine);
  padding: var(--flora-grid-step-fine);
  border: 1px solid var(--flora-text-secondary);
}
.flora-chat__video[data-state="ready"] { border-color: var(--flora-accent); }
.flora-chat__video-load {
  padding: var(--flora-grid-step-fine) var(--flora-grid-step);
  border: 0;
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  cursor: pointer;
}
.flora-chat__video-load:hover { text-decoration: underline; }
.flora-chat__video-load[disabled] { opacity: 0.6; cursor: progress; }
.flora-chat__video-player {
  display: block;
  max-inline-size: calc(36 * var(--flora-grid-step));
}
.flora-chat__video-player[hidden] { display: none; }
.flora-chat__video-time { color: var(--flora-text-secondary); font-variant-numeric: tabular-nums; }
.flora-chat__video-status { flex-basis: 100%; margin: 0; color: var(--flora-signal); }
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
        let defined: std::collections::BTreeSet<&str> = flora_tokens::TOKENS_CSS
            .lines()
            .chain(flora_tokens::TRELLIS_CSS.lines())
            .filter_map(|line| line.trim().strip_prefix("--"))
            .filter_map(|line| line.split_once(':'))
            .map(|(name, _)| name)
            .collect();
        let css = stylesheet();
        let mut seen = 0;
        for chunk in css.split("var(--").skip(1) {
            let name = chunk.split(')').next().expect("closing paren");
            seen += 1;
            assert!(defined.contains(name), "undefined token --{name}");
        }
        assert!(seen > 0);
        assert!(css.contains("/* Generated from design/layout SoT"));
        assert!(css.contains(".flora-trellis-web-feed-title"));
        assert!(css.contains(".flora-page.flora-trellis-web-notifications"));
    }
}
