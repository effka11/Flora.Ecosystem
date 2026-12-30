#![forbid(unsafe_code)]
//! Shell-origin `/messages` opener (`origin_bridge.md` §1–§3).
//!
//! The opener is the product entry on the shell origin: it owns the sheet, the
//! CSRF-bearing ticket call and the framed messaging origin. It carries no chat
//! state — messages, keys and the FSCP unlock stay on the messaging origin, and
//! the page is SSR-only, so no hydration payload (and no chat artifact) is
//! attached here.
//!
//! The document renders the messaging origin as an attribute; the external,
//! SRI-pinned opener script (`social-web-server`) reads it, keeps the frame
//! source identity check and repaints the status node from the closed bridge
//! messages. CSP `frame-src` names exactly that origin.

use crate::content::{AccountChrome, AccountRender, Active, Chrome};
use crate::i18n::{self, I18nError, Locale};

/// Route key used in `data-flora-route` and browser evidence.
pub const OPENER_ROUTE_KEY: &str = "messages-opener";

/// `<main>` attribute with the messaging origin the page frames.
pub const MESSAGING_ORIGIN_ATTR: &str = "data-flora-messaging-origin";
/// `<main>` attribute with the same-origin ticket path.
pub const TICKET_PATH_ATTR: &str = "data-flora-ticket-path";
/// `<main>` attribute with the CSRF request header name.
pub const CSRF_HEADER_ATTR: &str = "data-flora-csrf-header";
/// `<main>` attribute with the session-bound double-submit CSRF token.
pub const CSRF_ATTR: &str = "data-flora-csrf";
/// `<main>` attribute carrying the opener phase for tests/telemetry.
pub const OPENER_STATE_ATTR: &str = "data-flora-opener";
/// `<main>` attribute with the signed-in account id. It is not a token and not
/// a capability: the messaging origin uses it only as the local E2E key
/// namespace hint, and every request stays authorized by the bridge token.
pub const USER_ATTR: &str = "data-flora-user";

/// Node whose text is the localized opener state.
pub const OPENER_STATUS_ID: &str = "flora-opener-status";
/// The framed messaging-origin document.
pub const MESSAGING_FRAME_ID: &str = "flora-messaging-frame";
/// Action that opens the chat in a separate window (`origin_bridge.md` §2).
pub const POPUP_CONTROL_ID: &str = "flora-messaging-popup";
/// Live note about the separate window (open or blocked).
pub const POPUP_NOTE_ID: &str = "flora-messaging-popup-note";

/// No ticket has been handed to the frame yet.
pub const OPENER_WAITING: &str = "waiting";
/// The chat runs in a separate window; the embedded frame is detached.
pub const OPENER_POPUP: &str = "popup";
/// The chat reported a working bridge token.
pub const OPENER_CONNECTED: &str = "connected";
/// Ticket issuance or the chat handshake failed.
pub const OPENER_ERROR: &str = "error";

/// Connected label the opener script repaints the status node with.
pub const LABEL_CONNECTED_ATTR: &str = "data-flora-label-connected";
/// Failure label the opener script repaints the status node with.
pub const LABEL_ERROR_ATTR: &str = "data-flora-label-error";
/// Note label for an active separate window.
pub const LABEL_POPUP_NOTE_ATTR: &str = "data-flora-label-popup-note";
/// Note label for a popup the browser blocked.
pub const LABEL_POPUP_BLOCKED_ATTR: &str = "data-flora-label-popup-blocked";

/// Everything the SSR opener needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenerContent {
    /// Negotiated locale.
    pub locale: Locale,
    /// Page title (`<title>` and H1 share it).
    pub title: String,
    /// Meta description.
    pub description: String,
    /// Skip-link label.
    pub skip_label: String,
    /// Site name (header brand link and footer).
    pub site_name: String,
    /// Shared dashboard chrome labels (the opener renders the signed-in sidebar).
    pub chrome: Chrome,
    /// Signed-in sidebar block (name, handle, avatar).
    pub account: AccountChrome,
    /// Primary-navigation accessible name.
    pub nav_aria: String,
    /// Feed navigation label.
    pub feed_label: String,
    /// Accessible name of the framed chat document.
    pub frame_title: String,
    /// Initial connection state.
    pub waiting_label: String,
    /// Connected state label for the opener script.
    pub connected_label: String,
    /// Failure state label for the opener script.
    pub error_label: String,
    /// No-JS fallback: chat needs JavaScript.
    pub noscript_label: String,
    /// Action label that opens the chat in a separate window.
    pub popup_label: String,
    /// Note shown while the chat runs in a separate window.
    pub popup_note: String,
    /// Note shown when the browser blocked the separate window.
    pub popup_blocked: String,
    /// Messaging origin the page frames.
    pub messaging_origin: String,
    /// Framed document URL.
    pub frame_src: String,
    /// Session-bound double-submit CSRF token.
    pub csrf_token: String,
    /// Same-origin ticket path.
    pub ticket_path: String,
    /// CSRF request header name.
    pub csrf_header: String,
    /// Signed-in account id, when the auth upstream answered. Along with the
    /// ticket it tells the messaging origin which local E2E key profile the
    /// bridge belongs to.
    pub user_uuid: Option<String>,
}

impl OpenerContent {
    /// Resolves the localized opener content.
    ///
    /// # Errors
    ///
    /// Returns [`I18nError`] when a catalog key is missing.
    pub fn resolve(
        locale: Locale,
        messaging_origin: &str,
        csrf_token: &str,
        ticket_path: &str,
        csrf_header: &str,
        user_uuid: Option<&str>,
    ) -> Result<Self, I18nError> {
        let message = |key: &str| i18n::message(locale, key, &[]);
        let origin = messaging_origin.trim_end_matches('/').to_string();
        let chrome = crate::content::chrome(locale)?;
        let account = crate::content::account_chrome_for(
            locale,
            &AccountRender {
                csrf_token: csrf_token.to_string(),
                ..AccountRender::default()
            },
        );
        Ok(Self {
            locale,
            title: crate::content::flora_document_title(
                &message("site.name")?,
                &message("messaging.opener.title")?,
            ),
            description: message("messaging.opener.description")?,
            skip_label: message("messaging.opener.skip")?,
            site_name: message("site.name")?,
            chrome,
            account,
            nav_aria: message("nav.primary")?,
            feed_label: message("nav.feed")?,
            frame_title: message("messaging.opener.frame_title")?,
            waiting_label: message("messaging.opener.status.waiting")?,
            connected_label: message("messaging.opener.status.connected")?,
            error_label: message("messaging.opener.status.error")?,
            noscript_label: message("messaging.opener.noscript")?,
            popup_label: message("messaging.opener.popup.open")?,
            popup_note: message("messaging.opener.popup.note")?,
            popup_blocked: message("messaging.opener.popup.blocked")?,
            frame_src: format!("{origin}/messages"),
            messaging_origin: origin,
            csrf_token: csrf_token.to_string(),
            ticket_path: ticket_path.to_string(),
            csrf_header: csrf_header.to_string(),
            user_uuid: user_uuid.map(str::to_string),
        })
    }

    /// Replaces the fallback sidebar identity with the signed-in account.
    #[must_use]
    pub fn with_account(mut self, account: &AccountRender) -> Self {
        self.account = crate::content::account_chrome_for(self.locale, account);
        self
    }
}

/// SSR body with the blocked-account wall only (the framed chat is not rendered).
#[cfg(feature = "leptos-ssr")]
#[must_use]
pub fn blocked_wall_html(
    locale: crate::i18n::Locale,
    account: &crate::content::AccountRender,
) -> String {
    let chrome = crate::content::account_chrome_for(locale, account);
    crate::leptos_view::blocked_wall_html(&chrome)
}

/// SSR body: skip link, chrome, status node and the framed messaging origin.
///
/// The renderer injects this string into `<body>`; the shell document skeleton
/// owns `<head>`, CSP and the SRI-pinned opener script tag.
#[cfg(feature = "leptos-ssr")]
#[must_use]
pub fn body_html(content: OpenerContent) -> String {
    use leptos::prelude::*;

    let title = content.title.clone();
    let description = content.description.clone();
    let chrome = content.chrome.clone();
    let account = content.account.clone();
    let header =
        crate::leptos_view::dashboard_header_ssr(&chrome, Active::None, &account, "messages");
    let frame_title = content.frame_title.clone();
    let waiting_label = content.waiting_label.clone();
    let connected_label = content.connected_label.clone();
    let error_label = content.error_label.clone();
    let noscript_label = content.noscript_label.clone();
    let popup_label = content.popup_label.clone();
    let popup_note = content.popup_note.clone();
    let popup_blocked = content.popup_blocked.clone();
    let messaging_origin = content.messaging_origin.clone();
    let frame_src = content.frame_src.clone();
    let csrf_token = content.csrf_token.clone();
    let ticket_path = content.ticket_path.clone();
    let csrf_header = content.csrf_header.clone();
    let user_uuid = content.user_uuid.clone();

    view! {
        {header}
        <main
            id="flora-main"
            class="flora-page flora-page--opener"
            tabindex="-1"
            data-flora-theme="dark"
            data-flora-shell="dashboard"
            data-flora-route=OPENER_ROUTE_KEY
            data-flora-messaging-origin=messaging_origin
            data-flora-ticket-path=ticket_path
            data-flora-csrf-header=csrf_header
            data-flora-csrf=csrf_token
            data-flora-opener=OPENER_WAITING
            data-flora-user=user_uuid
            data-flora-label-connected=connected_label
            data-flora-label-error=error_label
        >
            <div class="flora-opener__bar">
                <h1 class="flora-opener__title">{title}</h1>
                <p class="flora-opener__intro">{description}</p>
                <p
                    id=OPENER_STATUS_ID
                    class="flora-messaging__status"
                    role="status"
                    aria-live="polite"
                >
                    {waiting_label}
                </p>
                <button
                    id=POPUP_CONTROL_ID
                    class="flora-messaging__popup"
                    type="button"
                    hidden=true
                >
                    {popup_label}
                </button>
                <p
                    id=POPUP_NOTE_ID
                    class="flora-messaging__note"
                    role="status"
                    aria-live="polite"
                    data-flora-label-popup-note=popup_note
                    data-flora-label-popup-blocked=popup_blocked
                    hidden=true
                ></p>
            </div>
            <iframe
                id=MESSAGING_FRAME_ID
                class="flora-messaging-frame"
                src=frame_src
                title=frame_title
                allow="microphone"
                referrerpolicy="no-referrer"
                sandbox="allow-scripts allow-same-origin allow-forms allow-downloads"
            ></iframe>
            <noscript>
                <p class="flora-opener__noscript">{noscript_label}</p>
            </noscript>
        </main>
        <div class="flora-flow-mini-dock" aria-hidden="true"></div>
    }
    .into_view()
    .to_html()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MESSAGING: &str = "https://messaging.flora-s.net";

    fn content(locale: Locale) -> OpenerContent {
        OpenerContent::resolve(
            locale,
            MESSAGING,
            "csrf-token-1",
            "/api/bridge/ticket",
            "x-flora-csrf",
            Some("7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d"),
        )
        .expect("content")
    }

    #[test]
    fn every_locale_resolves_with_the_messaging_origin() {
        for (locale, title) in [
            (Locale::En, "Flora\u{00A0}\u{00A0}–\u{00A0}\u{00A0}Messages"),
            (
                Locale::Ru,
                "Flora\u{00A0}\u{00A0}–\u{00A0}\u{00A0}Сообщения",
            ),
            (Locale::Ar, "Flora\u{00A0}\u{00A0}–\u{00A0}\u{00A0}الرسائل"),
        ] {
            let content = content(locale);
            assert_eq!(content.title, title);
            assert_eq!(content.messaging_origin, MESSAGING);
            assert_eq!(content.frame_src, "https://messaging.flora-s.net/messages");
            assert!(!content.error_label.is_empty());
            assert!(!content.noscript_label.is_empty());
            assert!(!content.popup_label.is_empty());
            assert!(!content.popup_note.is_empty());
            assert!(!content.popup_blocked.is_empty());
            assert_eq!(content.site_name, "Flora");
            assert!(!content.nav_aria.is_empty());
            assert!(!content.feed_label.is_empty());
        }
    }

    #[cfg(feature = "leptos-ssr")]
    #[test]
    fn the_body_carries_the_opener_contract_and_no_executable_markup() {
        let body = body_html(content(Locale::En));
        assert!(body.contains("id=\"flora-main\""));
        assert!(body.contains("class=\"flora-page flora-page--opener\""));
        assert!(body.contains("class=\"flora-opener__bar\""));
        assert!(body.contains("data-flora-route=\"messages-opener\""));
        assert!(body.contains("data-flora-messaging-origin=\"https://messaging.flora-s.net\""));
        assert!(body.contains("data-flora-ticket-path=\"/api/bridge/ticket\""));
        assert!(body.contains("data-flora-csrf-header=\"x-flora-csrf\""));
        assert!(body.contains("data-flora-csrf=\"csrf-token-1\""));
        assert!(body.contains("data-flora-opener=\"waiting\""));
        assert!(body.contains("data-flora-user=\"7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d\""));
        assert!(body.contains("id=\"flora-opener-status\""));
        assert!(body.contains("role=\"status\""));
        assert!(body.contains("id=\"flora-messaging-popup\""));
        assert!(body.contains("type=\"button\""));
        assert!(body.contains("hidden"));
        assert!(body.contains("id=\"flora-messaging-popup-note\""));
        assert!(
            body.contains("data-flora-label-popup-note=\"Chat is open in a separate window.\"")
        );
        assert!(body.contains("data-flora-label-popup-blocked="));
        assert!(body.contains("id=\"flora-messaging-frame\""));
        assert!(body.contains("allow=\"microphone\""));
        assert!(body.contains("src=\"https://messaging.flora-s.net/messages\""));
        assert!(
            body.contains(
                "sandbox=\"allow-scripts allow-same-origin allow-forms allow-downloads\""
            )
        );
        assert!(body.contains("<noscript>"));
        assert!(
            body.contains("<header data-flora-shell=\"dashboard\" class=\"flora-site-header\">")
        );
        assert!(body.contains("flora-dash-nav"));
        assert!(body.contains("<nav aria-label="));
        assert!(body.contains("href=\"/feed\""));
        assert!(!body.contains("flora-site-footer"));
        assert!(!body.contains("data-flora-payload"));
        assert!(!body.contains("<script"));
        assert!(!body.contains("<style"));
        assert!(!body.contains(" style=\""));
    }

    #[cfg(feature = "leptos-ssr")]
    #[test]
    fn every_rendered_value_is_escaped() {
        let content = OpenerContent::resolve(
            Locale::En,
            "https://x.test/\"onload=\"a",
            "\"><script>",
            "/api/bridge/ticket",
            "x-flora-csrf",
            None,
        )
        .expect("content");
        let body = body_html(content);
        assert!(!body.contains("\"onload=\""));
        assert!(!body.contains("<script"));
        assert!(!body.contains("data-flora-user"));
        assert!(body.contains("&quot;onload=&quot;"));
    }
}
