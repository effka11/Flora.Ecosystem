#![forbid(unsafe_code)]
//! Messaging-origin `/messages` view (`origin_bridge.md` §1–§3).
//!
//! The page is SSR-only: it carries no hydration payload, because the chat
//! surface itself (conversations, thread, composer) needs the FSCP unlock and
//! real messaging data that are not part of this slice. The page renders the
//! shell-owned chrome, the localized connection state and the empty state; the
//! `chat` wasm entry installs the origin-bridge handshake and updates the
//! status/count nodes from the closed bridge state.
//!
//! The shell origin the entry must talk to is a render attribute — it never
//! enters a hydration payload, and the page never reads cookies.

use crate::i18n::{self, I18nError, Locale};

/// Route key used in `data-flora-route` and browser evidence.
pub const MESSAGING_ROUTE_KEY: &str = "messages";

/// `<main>` attribute with the shell origin the entry validates messages from.
pub const SHELL_ORIGIN_ATTR: &str = "data-flora-shell-origin";

/// Document attribute carrying the bridge phase for tests/telemetry.
pub const BRIDGE_STATE_ATTR: &str = "data-flora-bridge";

/// Node whose text is the localized connection state.
pub const BRIDGE_STATUS_ID: &str = "flora-bridge-status";

/// Node showing the unread count after the bridge token works.
pub const BRIDGE_UNREAD_ID: &str = "flora-bridge-unread";

/// Bridge phases the entry may publish.
pub const BRIDGE_WAITING: &str = "waiting";
/// Ticket exchanged, proxy reachable.
pub const BRIDGE_CONNECTED: &str = "connected";
/// The shell sent `bridge:lock`/`bridge:logout`.
pub const BRIDGE_LOCKED: &str = "locked";
/// Handshake or proxy failed; the user reopens chat from Flora.
pub const BRIDGE_ERROR: &str = "error";

/// Localized labels the entry repaints the status node with.
pub const LABEL_CONNECTED_ATTR: &str = "data-flora-label-connected";
/// `bridge:lock` / `bridge:logout` label.
pub const LABEL_LOCKED_ATTR: &str = "data-flora-label-locked";
/// Handshake failure label.
pub const LABEL_ERROR_ATTR: &str = "data-flora-label-error";

/// Everything the SSR page needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessagingContent {
    /// Negotiated locale.
    pub locale: Locale,
    /// Page title (`<title>` and H1 share it).
    pub title: String,
    /// Meta description.
    pub description: String,
    /// Skip-link label.
    pub skip_label: String,
    /// Initial connection state.
    pub waiting_label: String,
    /// Connected state label for the entry.
    pub connected_label: String,
    /// Locked state label for the entry.
    pub locked_label: String,
    /// Failure state label for the entry.
    pub error_label: String,
    /// Accessible name of the unread badge.
    pub unread_label: String,
    /// Empty-state heading.
    pub empty_title: String,
    /// Empty-state body.
    pub empty_body: String,
    /// Shell origin the entry posts tickets to and validates `postMessage` from.
    pub shell_origin: String,
}

impl MessagingContent {
    /// Resolves the localized page content.
    ///
    /// # Errors
    ///
    /// Returns [`I18nError`] when a catalog key is missing.
    pub fn resolve(locale: Locale, shell_origin: &str) -> Result<Self, I18nError> {
        let message = |key: &str| i18n::message(locale, key, &[]);
        Ok(Self {
            locale,
            title: message("messaging.title")?,
            description: message("messaging.description")?,
            skip_label: message("messaging.skip")?,
            waiting_label: message("messaging.status.waiting")?,
            connected_label: message("messaging.status.connected")?,
            locked_label: message("messaging.status.locked")?,
            error_label: message("messaging.status.error")?,
            unread_label: message("messaging.unread.label")?,
            empty_title: message("messaging.empty.title")?,
            empty_body: message("messaging.empty.body")?,
            shell_origin: shell_origin.to_string(),
        })
    }
}

/// SSR body: skip link, minimal chrome, `<main>` with the bridge contract.
///
/// The renderer injects this string into `<body>`; the shell document skeleton
/// owns `<head>`, CSP and the loader script tag.
#[cfg(feature = "leptos-ssr")]
#[must_use]
pub fn body_html(content: MessagingContent) -> String {
    use leptos::prelude::*;

    let title = content.title.clone();
    let description = content.description.clone();
    let skip_label = content.skip_label.clone();
    let waiting_label = content.waiting_label.clone();
    let unread_label = content.unread_label.clone();
    let empty_title = content.empty_title.clone();
    let empty_body = content.empty_body.clone();
    let shell_origin = content.shell_origin.clone();
    let connected_label = content.connected_label.clone();
    let locked_label = content.locked_label.clone();
    let error_label = content.error_label.clone();

    view! {
        <a class="flora-skip-link" href="#flora-main">{skip_label}</a>
        <header class="flora-site-header">
            <span class="flora-brand">{title.clone()}</span>
        </header>
        <main
            id="flora-main"
            class="flora-page"
            tabindex="-1"
            data-flora-route=MESSAGING_ROUTE_KEY
            data-flora-shell-origin=shell_origin
            data-flora-bridge=BRIDGE_WAITING
            data-flora-label-connected=connected_label
            data-flora-label-locked=locked_label
            data-flora-label-error=error_label
        >
            <h1 class="flora-page__title">{title}</h1>
            <p class="flora-page__intro">{description}</p>
            <p id=BRIDGE_STATUS_ID role="status" aria-live="polite">{waiting_label}</p>
            <p id=BRIDGE_UNREAD_ID aria-label=unread_label hidden=true></p>
            <section aria-labelledby="flora-messaging-empty">
                <h2 id="flora-messaging-empty">{empty_title}</h2>
                <p>{empty_body}</p>
            </section>
        </main>
    }
    .into_view()
    .to_html()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_locale_resolves_and_keeps_the_shell_origin() {
        for (locale, title) in [
            (Locale::En, "Messages"),
            (Locale::Ru, "Сообщения"),
            (Locale::Ar, "الرسائل"),
        ] {
            let content = MessagingContent::resolve(locale, "https://social.flora-s.net")
                .unwrap_or_else(|error| panic!("{locale:?}: {error}"));
            assert_eq!(content.title, title);
            assert_eq!(content.shell_origin, "https://social.flora-s.net");
            assert!(!content.waiting_label.is_empty());
            assert!(!content.empty_body.is_empty());
        }
    }

    #[cfg(feature = "leptos-ssr")]
    #[test]
    fn the_body_carries_the_bridge_contract_and_no_executable_markup() {
        let content =
            MessagingContent::resolve(Locale::En, "https://social.flora-s.net").expect("content");
        let body = body_html(content);
        assert!(body.contains("id=\"flora-main\""));
        assert!(body.contains("data-flora-route=\"messages\""));
        assert!(body.contains("data-flora-shell-origin=\"https://social.flora-s.net\""));
        assert!(body.contains("data-flora-bridge=\"waiting\""));
        assert!(body.contains("id=\"flora-bridge-status\""));
        assert!(body.contains("role=\"status\""));
        assert!(body.contains("id=\"flora-bridge-unread\""));
        assert!(body.contains("data-flora-label-connected="));
        assert!(!body.contains("data-flora-payload"));
        assert!(!body.contains("<script"));
        assert!(!body.contains("<style"));
        assert!(!body.contains(" style=\""));
    }

    #[cfg(feature = "leptos-ssr")]
    #[test]
    fn the_shell_origin_is_escaped() {
        let content =
            MessagingContent::resolve(Locale::En, "https://x.test/\"onload=\"a").expect("content");
        let body = body_html(content);
        assert!(!body.contains("\"onload=\""));
        assert!(body.contains("&quot;onload=&quot;"));
    }
}
