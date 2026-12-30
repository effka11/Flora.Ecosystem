#![forbid(unsafe_code)]
//! Messaging-origin shell for the Stage 2B chat route group (`P6-2`, `origin_bridge.md`).
//!
//! This origin is deliberately not an auth edge: it serves one SSR-only page,
//! the route-group asset directory and health. It has no session cookie, no
//! CSRF endpoint, no `/api/bridge/*` issuance and no `/api/messaging/*` proxy —
//! the server-side proxy lives on the shell origin. The page receives a ticket
//! from the shell via `postMessage` and exchanges it at the shell (CORS).
//!
//! Isolation headers are owned here: CSP `connect-src` names the shell (and
//! optional media origin), `frame-ancestors` names the shell for the iframe
//! topology, `Referrer-Policy: no-referrer` keeps the ticket exchange URL and
//! document URL out of the `Referer`, and `COOP: unsafe-none` keeps the
//! separate-window topology working: the popup's own COOP decides whether it
//! keeps `window.opener`, and any non-`unsafe-none` value severs it (checked in
//! Chromium, Firefox and WebKit). The shell opener carries
//! `same-origin-allow-popups` instead.

use std::sync::Arc;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Router, serve};
use render_contracts::{HeadTag, Page};
use serde_json::json;
use social_web_view::i18n::Locale;
use social_web_view::messaging::MessagingContent;

/// Default messaging origin.
pub const DEFAULT_PUBLIC_ORIGIN: &str = "https://messaging.flora-s.net";
/// Default shell origin the page talks to.
pub const DEFAULT_SHELL_ORIGIN: &str = "https://social.flora-s.net";
/// Default listener.
pub const DEFAULT_LISTEN: &str = "127.0.0.1:8083";
/// Asset URL prefix; same shape the shell serves.
pub const ASSET_PREFIX: &str = "/flora-assets/";
/// CSP report group default.
pub const CSP_REPORT_GROUP: &str = "flora-csp";

/// Messaging-origin configuration.
#[derive(Debug, Clone)]
pub struct MessagingConfig {
    /// Browser-facing origin of this deployment.
    pub public_origin: String,
    /// Shell origin that issues tickets and hosts the `/api/messaging/*` proxy.
    pub shell_origin: String,
    /// Optional media origin allowed in `img-src`/`media-src`/`connect-src`.
    pub media_origin: Option<String>,
    /// Verified route-group assets; `None` serves the page without wasm.
    pub assets: Option<Arc<flora_shell::WasmAssets>>,
    /// Dev-only Next static tree (`SHELL_DEV_WEB_DIR`): hashed fonts. `None`
    /// when unset; production nginx owns `/_next/static/*`.
    pub dev_web: Option<Arc<flora_shell::dev_assets::DevWebAssets>>,
    /// `/messages` rollback flag.
    pub route_messages: bool,
    /// CSP report group; `None` keeps the header report-free.
    pub csp_report_to: Option<String>,
}

/// Invalid configuration.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// An origin is not an absolute `http(s)` origin.
    #[error("invalid origin {0:?}")]
    InvalidOrigin(String),
    /// The CSP report group contains unsafe characters.
    #[error("invalid CSP report group {0:?}")]
    InvalidReportGroup(String),
}

impl MessagingConfig {
    /// Reads the deployment environment.
    ///
    /// # Errors
    ///
    /// Returns an error for an unreadable asset directory or a malformed
    /// environment value.
    pub fn from_env() -> anyhow::Result<Self> {
        let public_origin = std::env::var("MESSAGING_PUBLIC_ORIGIN")
            .unwrap_or_else(|_| DEFAULT_PUBLIC_ORIGIN.to_string());
        let shell_origin = std::env::var("SHELL_PUBLIC_ORIGIN")
            .unwrap_or_else(|_| DEFAULT_SHELL_ORIGIN.to_string());
        let media_origin = std::env::var("MESSAGING_MEDIA_ORIGIN")
            .ok()
            .filter(|value| !value.is_empty());
        let assets = match std::env::var("MESSAGING_WASM_ASSETS_DIR") {
            Ok(dir) if !dir.is_empty() => Some(Arc::new(
                flora_shell::WasmAssets::from_dir_with_route_group(
                    std::path::Path::new(&dir),
                    flora_shell::MESSAGING_ROUTE_GROUP,
                )?,
            )),
            _ => None,
        };
        let dev_web = flora_shell::dev_assets::DevWebAssets::from_env().map(Arc::new);
        let route_messages = !std::env::var("MESSAGING_ROUTE_MESSAGES").is_ok_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "0" | "off" | "false" | "disabled"
            )
        });
        let csp_report_to = std::env::var("MESSAGING_CSP_REPORT_TO")
            .ok()
            .filter(|value| !value.is_empty());
        let config = Self {
            public_origin,
            shell_origin,
            media_origin,
            assets,
            dev_web,
            route_messages,
            csp_report_to,
        };
        config.validate()?;
        Ok(config)
    }

    /// Validates every origin before a listener starts.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] for a malformed origin or report group.
    pub fn validate(&self) -> Result<(), ConfigError> {
        origin_only(&self.public_origin)
            .ok_or_else(|| ConfigError::InvalidOrigin(self.public_origin.clone()))?;
        origin_only(&self.shell_origin)
            .ok_or_else(|| ConfigError::InvalidOrigin(self.shell_origin.clone()))?;
        if let Some(media) = &self.media_origin {
            origin_only(media).ok_or_else(|| ConfigError::InvalidOrigin(media.clone()))?;
        }
        if let Some(group) = &self.csp_report_to
            && (group.is_empty()
                || !group
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_')))
        {
            return Err(ConfigError::InvalidReportGroup(group.clone()));
        }
        Ok(())
    }

    /// `--check` summary (no secrets).
    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "messaging ok: origin={} shell={} media={} route_messages={} assets={}",
            self.public_origin,
            self.shell_origin,
            self.media_origin.as_deref().unwrap_or("off"),
            if self.route_messages { "on" } else { "off" },
            self.assets.as_ref().map_or("off", |assets| assets.build()),
        )
    }
}

/// Builds the browser-facing router.
pub fn app(config: Arc<MessagingConfig>) -> Router {
    let mut router = Router::new().route("/health", get(health));
    if config.route_messages {
        router = router.route("/messages", get(messages));
    }
    if config.assets.is_some() {
        router = router.route("/flora-assets/{*path}", get(assets));
    }
    if config.dev_web.is_some() {
        router = router.route("/_next/static/{*path}", get(next_static));
    }
    router.fallback(not_found).with_state(config)
}

/// Runs the messaging-origin listener; `--check` prints the summary and exits.
///
/// # Errors
///
/// Returns an error for malformed configuration or a listener failure.
pub async fn serve_from_env() -> anyhow::Result<()> {
    let config = MessagingConfig::from_env()?;
    if std::env::args().any(|arg| arg == "--check") {
        println!("{}", config.summary());
        return Ok(());
    }
    let listen = std::env::var("MESSAGING_LISTEN").unwrap_or_else(|_| DEFAULT_LISTEN.to_string());
    let addr: std::net::SocketAddr = listen.parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!(
        "messaging origin: public http://{addr} shell={} assets={} route_messages={}",
        config.shell_origin,
        config
            .assets
            .as_ref()
            .map_or("off", |assets| assets.build()),
        if config.route_messages { "on" } else { "off" },
    );
    serve(listener, app(Arc::new(config))).await?;
    Ok(())
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "app": "messaging",
        "mode": "stage2b-chat-scaffold",
    }))
}

async fn messages(State(config): State<Arc<MessagingConfig>>, headers: HeaderMap) -> Response {
    let locale = Locale::negotiate(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    );
    let content = match MessagingContent::resolve(locale, &config.shell_origin) {
        Ok(content) => content,
        Err(_) => return failure().await,
    };
    let page = match page(&content, &config) {
        Ok(page) => page,
        Err(_) => return failure().await,
    };
    let nonce = match flora_shell::csp::nonce() {
        Ok(nonce) => nonce,
        Err(_) => return failure().await,
    };
    let body = social_web_view::messaging::body_html(content);
    let stylesheet = flora_shell::render::stylesheet();
    let html =
        match flora_shell::render::render_document_with_body(&page, &body, &nonce, &stylesheet) {
            Ok(html) => html,
            Err(_) => return failure().await,
        };

    let mut response = Response::new(Body::from(html));
    let out = response.headers_mut();
    insert(out, header::CONTENT_TYPE, "text/html; charset=utf-8");
    insert(
        out,
        header::CONTENT_SECURITY_POLICY,
        &content_security_policy(&nonce, &config),
    );
    insert(out, header::CACHE_CONTROL, "no-store");
    insert(out, header::VARY, "Accept-Language");
    insert(out, header::CONTENT_LANGUAGE, locale.lang());
    insert(
        out,
        HeaderName::from_static("permissions-policy"),
        flora_shell::csp::MESSAGING_PERMISSIONS_POLICY,
    );
    insert(out, header::REFERRER_POLICY, "no-referrer");
    insert(out, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    insert(
        out,
        HeaderName::from_static("cross-origin-opener-policy"),
        "unsafe-none",
    );
    insert(
        out,
        HeaderName::from_static("cross-origin-resource-policy"),
        "same-origin",
    );
    response
}

fn page(
    content: &MessagingContent,
    config: &MessagingConfig,
) -> Result<Page, render_contracts::RenderError> {
    let mut page = Page::new(&content.title, content.locale.lang(), content.locale.dir())?;
    page.push_head(HeadTag::meta_name("description", &content.description)?);
    page.push_head(HeadTag::meta_name("robots", "noindex,nofollow")?);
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
    if let Some(assets) = &config.assets {
        page.push_head(assets.head_tag().clone());
    }
    Ok(page)
}

fn content_security_policy(nonce: &str, config: &MessagingConfig) -> String {
    let media = config
        .media_origin
        .as_deref()
        .map(|origin| format!(" {origin}"))
        .unwrap_or_default();
    let mut directives = vec![
        "default-src 'self'".to_string(),
        format!("script-src 'self' 'nonce-{nonce}' 'wasm-unsafe-eval'"),
        format!("style-src 'self' 'nonce-{nonce}'"),
        "style-src-attr 'none'".to_string(),
        format!("img-src 'self' blob:{media} {}", config.shell_origin),
        format!("media-src 'self' blob:{media}"),
        "font-src 'self'".to_string(),
        format!("connect-src 'self' {}{media}", config.shell_origin),
        "worker-src 'self'".to_string(),
        "manifest-src 'self'".to_string(),
        // Firefox routes a `download` anchor through the frame-src check; the
        // share export hands the card over as a same-origin blob download.
        "frame-src blob:".to_string(),
        format!("frame-ancestors {}", config.shell_origin),
        "form-action 'self'".to_string(),
        "base-uri 'none'".to_string(),
        "object-src 'none'".to_string(),
        "require-trusted-types-for 'script'".to_string(),
        "trusted-types flora-router".to_string(),
    ];
    if let Some(group) = &config.csp_report_to {
        directives.push(format!("report-to {group}"));
    }
    directives.join("; ")
}

async fn assets(
    State(config): State<Arc<MessagingConfig>>,
    Path(path): Path<String>,
    headers: HeaderMap,
) -> Response {
    match &config.assets {
        Some(assets) => flora_shell::serve_from(assets, &path, &headers),
        None => not_found().await,
    }
}

async fn next_static(
    State(config): State<Arc<MessagingConfig>>,
    Path(path): Path<String>,
) -> Response {
    match config.dev_web.as_deref() {
        Some(dev) => dev.next_static(&path),
        None => not_found().await,
    }
}

async fn failure() -> Response {
    let mut response = (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": "messages page is unavailable" })),
    )
        .into_response();
    insert(response.headers_mut(), header::CACHE_CONTROL, "no-store");
    response
}

async fn not_found() -> Response {
    let mut response =
        (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response();
    insert(response.headers_mut(), header::CACHE_CONTROL, "no-store");
    response
}

fn insert(headers: &mut HeaderMap, name: HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        headers.insert(name, value);
    }
}

/// Absolute `http(s)` origin with no path, query, fragment, userinfo or
/// backslash.
fn origin_only(value: &str) -> Option<String> {
    let trimmed = value.trim().trim_end_matches('/');
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))?;
    if rest.is_empty() {
        return None;
    }
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (rest, None),
    };
    if let Some(port) = port
        && (port.is_empty() || !port.chars().all(|ch| ch.is_ascii_digit()))
    {
        return None;
    }
    if host.is_empty()
        || !host
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | '[' | ']'))
    {
        return None;
    }
    Some(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn config() -> MessagingConfig {
        MessagingConfig {
            public_origin: DEFAULT_PUBLIC_ORIGIN.to_string(),
            shell_origin: DEFAULT_SHELL_ORIGIN.to_string(),
            media_origin: None,
            assets: None,
            dev_web: None,
            route_messages: true,
            csp_report_to: Some(CSP_REPORT_GROUP.to_string()),
        }
    }

    async fn body(response: Response) -> (StatusCode, HeaderMap, String) {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        (
            status,
            headers,
            String::from_utf8(bytes.to_vec()).expect("utf-8"),
        )
    }

    #[tokio::test]
    async fn the_messages_page_carries_origin_isolation_and_the_shell_origin() {
        let response = app(Arc::new(config()))
            .oneshot(
                axum::http::Request::builder()
                    .uri("/messages")
                    .header("accept-language", "ru")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        let (status, headers, html) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        let csp = headers
            .get(header::CONTENT_SECURITY_POLICY)
            .and_then(|value| value.to_str().ok())
            .expect("csp");
        assert!(csp.contains("connect-src 'self' https://social.flora-s.net"));
        assert!(csp.contains("frame-ancestors https://social.flora-s.net"));
        assert!(csp.contains("'wasm-unsafe-eval'"));
        assert!(csp.contains("font-src 'self'"));
        assert!(
            csp.contains("img-src 'self' blob:"),
            "a decrypted photo paints from a same-origin blob URL"
        );
        assert_eq!(
            headers
                .get(header::CONTENT_LANGUAGE)
                .and_then(|value| value.to_str().ok()),
            Some("ru")
        );
        assert_eq!(
            headers
                .get(header::REFERRER_POLICY)
                .and_then(|value| value.to_str().ok()),
            Some("no-referrer")
        );
        assert_eq!(
            headers
                .get("cross-origin-opener-policy")
                .and_then(|value| value.to_str().ok()),
            Some("unsafe-none"),
            "a popup with its own COOP would lose window.opener"
        );
        assert_eq!(
            headers
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store")
        );
        assert!(html.contains("data-flora-shell-origin=\"https://social.flora-s.net\""));
        assert!(html.contains("data-flora-bridge=\"waiting\""));
        assert!(!html.contains("data-flora-payload"));
        assert!(html.contains("Сообщения"));
        assert!(
            html.contains("--flora-bg:#0a0a0a") || html.contains("--flora-bg: #0a0a0a"),
            "the page must carry design tokens, not only page CSS"
        );
    }

    #[tokio::test]
    async fn this_origin_has_no_auth_bridge_or_proxy_surface() {
        let router = app(Arc::new(config()));
        for uri in [
            "/",
            "/api/bridge/ticket",
            "/api/bridge/exchange",
            "/api/messaging/conversations",
            "/api/auth/me",
            "/flora-assets/0123456789abcdef/flora_entry.js",
        ] {
            let response = router
                .clone()
                .oneshot(
                    axum::http::Request::builder()
                        .uri(uri)
                        .body(Body::empty())
                        .expect("request"),
                )
                .await
                .expect("response");
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
        }
    }

    #[tokio::test]
    async fn the_dev_static_route_serves_hashed_fonts_from_the_web_tree() {
        let root =
            std::env::temp_dir().join(format!("flora-messaging-fonts-{}", std::process::id()));
        let media = root.join(".next").join("static").join("media");
        std::fs::create_dir_all(&media).expect("media dir");
        std::fs::write(media.join("d199036473b62475-s.p.woff2"), b"wOF2-test-font")
            .expect("font file");
        let mut with_dev = config();
        with_dev.dev_web = Some(Arc::new(flora_shell::dev_assets::DevWebAssets::new(&root)));
        let response = app(Arc::new(with_dev))
            .oneshot(
                axum::http::Request::builder()
                    .uri("/_next/static/media/d199036473b62475-s.p.woff2")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("font/woff2")
        );
        let _ = std::fs::remove_dir_all(&root);

        let missing = app(Arc::new(config()))
            .oneshot(
                axum::http::Request::builder()
                    .uri("/_next/static/media/d199036473b62475-s.p.woff2")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn the_route_and_assets_mounts_follow_configuration() {
        let mut off = config();
        off.route_messages = false;
        let response = app(Arc::new(off))
            .oneshot(
                axum::http::Request::builder()
                    .uri("/messages")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        let response = app(Arc::new(config()))
            .oneshot(
                axum::http::Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        let (status, _, body) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("\"app\":\"messaging\""));
    }

    #[test]
    fn configuration_requires_origins_and_a_safe_report_group() {
        config().validate().expect("valid");
        let mut bad = config();
        bad.shell_origin = "https://social.flora-s.net/api".to_string();
        assert_eq!(
            bad.validate(),
            Err(ConfigError::InvalidOrigin(bad.shell_origin.clone()))
        );
        let mut bad = config();
        bad.media_origin = Some("media.flora-s.net".to_string());
        assert_eq!(
            bad.validate(),
            Err(ConfigError::InvalidOrigin("media.flora-s.net".to_string()))
        );
        let mut bad = config();
        bad.csp_report_to = Some("bad group".to_string());
        assert_eq!(
            bad.validate(),
            Err(ConfigError::InvalidReportGroup("bad group".to_string()))
        );
        let summary = config().summary();
        assert!(summary.contains("origin=https://messaging.flora-s.net"));
        assert!(summary.contains("shell=https://social.flora-s.net"));
    }

    #[test]
    fn media_origin_widens_only_media_and_connect_sources() {
        let mut media = config();
        media.media_origin = Some("https://media.flora-s.net".to_string());
        let csp = content_security_policy("0123456789abcdef", &media);
        assert!(csp.contains("img-src 'self' blob: https://media.flora-s.net"));
        assert!(csp.contains("media-src 'self' blob: https://media.flora-s.net"));
        assert!(
            csp.contains("connect-src 'self' https://social.flora-s.net https://media.flora-s.net")
        );
        assert!(csp.contains("script-src 'self' 'nonce-0123456789abcdef'"));
        assert!(!csp.contains("unsafe-inline"));
    }

    #[test]
    fn the_chat_origin_may_use_the_microphone_only() {
        let policy = flora_shell::csp::MESSAGING_PERMISSIONS_POLICY;
        assert!(policy.contains("microphone=(self)"));
        assert!(policy.contains("camera=()"));
        assert!(!policy.contains("microphone=()"));
    }
}
