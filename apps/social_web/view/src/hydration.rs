#![forbid(unsafe_code)]
//! Hydration contract shared by the SSR renderer and the P5-3 `wasm-entry`.
//!
//! The SSR page carries two attributes on the hydration root (`<main>`):
//!
//! - `data-flora-payload` — the closed [`PageData`] request (route, locale,
//!   origin, theme). Public routes carry no `ClientCacheSnapshot`; the payload
//!   is route data, not a cache, and the client never reads a cache to render.
//! - `data-flora-view` — the contract signature. The entry recomputes it from
//!   the payload before adoption; a mismatch fails in dev/CI and falls back to
//!   a full render with telemetry in production.
//!
//! Node ids come from `libs/view_id` and are derived from the same domain keys
//! in both renderers, so list reorder cannot change hydration identity.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use view_id::NodeId;

use crate::content::{PageData, Route, Theme};
use crate::i18n::locale_from_code;

/// Contract version of the hydration payload/signature pair. Bump it whenever
/// the payload shape or the signature input changes.
pub const VIEW_CONTRACT_VERSION: u32 = 1;

/// Id of the hydration root element (`<main>`).
pub const MAIN_ELEMENT_ID: &str = "flora-main";

/// Route payload attribute on the hydration root.
pub const PAYLOAD_ATTR: &str = "data-flora-payload";

/// Signature attribute on the hydration root.
pub const SIGNATURE_ATTR: &str = "data-flora-view";

/// `data-flora-theme` attribute value carried on `<html>`.
pub const THEME_ATTR: &str = "data-flora-theme";

/// Payload/signature pair for one render.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HydrationAttributes {
    /// JSON route payload.
    pub payload: String,
    /// Contract signature.
    pub signature: String,
}

impl HydrationAttributes {
    /// Attributes of an SSR-only route: no payload, no signature, no loader.
    ///
    /// Such a page is stateful at render time (single-use form tokens), so the
    /// client router must not adopt its `<main>`: the empty payload is the
    /// signal that the navigation stays native.
    #[must_use]
    pub fn ssr_only() -> Self {
        Self {
            payload: String::new(),
            signature: String::new(),
        }
    }

    /// Whether the root invites hydration (payload and signature present).
    #[must_use]
    pub fn hydratable(&self) -> bool {
        !self.payload.is_empty() && !self.signature.is_empty()
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PagePayload {
    route: Route,
    locale: String,
    origin: String,
    theme: Theme,
}

/// Payload encode/decode failure.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PayloadError {
    /// The payload is not valid JSON or does not match the closed shape.
    #[error("invalid hydration payload")]
    Invalid,
    /// The locale code is outside `en`/`ru`/`ar`.
    #[error("unsupported payload locale {0:?}")]
    Locale(String),
    /// The origin is not an absolute `http(s)` URL without controls.
    #[error("invalid payload origin")]
    Origin,
}

/// Serializes the route payload.
///
/// # Errors
///
/// Returns [`PayloadError::Invalid`] when serialization fails (the closed
/// shape makes that a programming error).
pub fn payload_json(data: &PageData) -> Result<String, PayloadError> {
    serde_json::to_string(&PagePayload {
        route: data.route.clone(),
        locale: data.locale.lang().to_string(),
        origin: data.origin.clone(),
        theme: data.theme,
    })
    .map_err(|_| PayloadError::Invalid)
}

/// Computes the hydration signature for a request.
///
/// # Errors
///
/// Returns the [`payload_json`] error.
pub fn signature(data: &PageData) -> Result<String, PayloadError> {
    let payload = payload_json(data)?;
    Ok(hash_hex(VIEW_CONTRACT_VERSION, &payload))
}

/// Builds both attributes for a request.
///
/// # Errors
///
/// Returns the [`payload_json`] error.
pub fn attributes(data: &PageData) -> Result<HydrationAttributes, PayloadError> {
    let payload = payload_json(data)?;
    let signature = hash_hex(VIEW_CONTRACT_VERSION, &payload);
    Ok(HydrationAttributes { payload, signature })
}

/// Parses the route payload read from the DOM.
///
/// # Errors
///
/// Returns [`PayloadError`] for malformed JSON, an unsupported locale or a
/// non-`http(s)` origin.
pub fn parse_payload(json: &str) -> Result<PageData, PayloadError> {
    let payload: PagePayload = serde_json::from_str(json).map_err(|_| PayloadError::Invalid)?;
    let locale = locale_from_code(&payload.locale).ok_or(PayloadError::Locale(payload.locale))?;
    if !(payload.origin.starts_with("https://") || payload.origin.starts_with("http://"))
        || payload.origin.chars().any(char::is_control)
    {
        return Err(PayloadError::Origin);
    }
    Ok(PageData {
        route: payload.route,
        locale,
        origin: payload.origin,
        theme: payload.theme,
        login: None,
        account: None,
        settings: None,
        compose: None,
        notifications: None,
    })
}

/// What the entry does when the rendered DOM does not match the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HydrationDecision {
    /// Signatures match; adopt the SSR DOM.
    Adopt,
    /// Production fallback: render the body again and report telemetry.
    FullRender,
    /// Dev/CI: fail loudly.
    Fail,
}

/// Decides between adoption, full render and a hard failure.
///
/// `dev` is `true` under `debug_assertions` and in CI contract tests.
#[must_use]
pub fn decide(expected: Option<&str>, actual: Option<&str>, dev: bool) -> HydrationDecision {
    match (expected, actual) {
        (Some(expected), Some(actual)) if !expected.is_empty() && expected == actual => {
            HydrationDecision::Adopt
        }
        _ if dev => HydrationDecision::Fail,
        _ => HydrationDecision::FullRender,
    }
}

/// Stable id for the hydration root of a route.
#[must_use]
pub fn main_node(route_key: &str) -> NodeId {
    NodeId::from_domain_key("route", route_key, 0)
}

/// Stable id for one interactive link.
#[must_use]
pub fn link_node(context: &str, href: &str) -> NodeId {
    NodeId::from_domain_key("link", &format!("{context}\u{1f}{href}"), 0)
}

/// Stable id for one link whose href repeats on the page (list-item links).
///
/// `scope` is the domain key of the containing item, so two posts by the same
/// author never share a hydration id.
#[must_use]
pub fn link_node_scoped(context: &str, href: &str, scope: &str) -> NodeId {
    NodeId::from_domain_key("link", &format!("{context}\u{1f}{href}\u{1f}{scope}"), 0)
}

/// Stable id for one list root.
#[must_use]
pub fn list_node(route_key: &str, kind: &str) -> NodeId {
    NodeId::from_domain_key("list", &format!("{kind}\u{1f}{route_key}"), 0)
}

/// Stable id for one list item; `key` is the domain key, so reorder keeps it.
#[must_use]
pub fn item_node(kind: &str, key: &str) -> NodeId {
    NodeId::from_domain_key(kind, key, 0)
}

fn hash_hex(version: u32, payload: &str) -> String {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = FNV_OFFSET;
    for byte in format!("v{version}|{payload}").bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{ErrorKind, Theme};
    use crate::i18n::Locale;

    fn feed() -> PageData {
        PageData {
            route: Route::Feed { page: 1 },
            locale: Locale::En,
            origin: "https://social.flora-s.net".to_string(),
            theme: Theme::Dark,
            login: None,
            account: None,
            settings: None,
            compose: None,
            notifications: None,
        }
    }

    #[test]
    fn payload_round_trips_every_route_locale_and_theme() {
        let routes = [
            Route::Feed { page: 2 },
            Route::Profile {
                username: "alice".to_string(),
            },
            Route::ProfileOwn,
            Route::Settings,
            Route::People { query: None },
            Route::People {
                query: Some("ali".to_string()),
            },
            Route::Notifications,
            Route::Rules,
            Route::Login,
            Route::Error {
                kind: ErrorKind::InvalidPage,
            },
        ];
        for locale in [Locale::En, Locale::Ru, Locale::Ar] {
            for route in &routes {
                let data = PageData {
                    route: route.clone(),
                    locale,
                    origin: "https://social.flora-s.net".to_string(),
                    theme: Theme::Dark,
                    login: None,
                    account: None,
                    settings: None,
                    compose: None,
                    notifications: None,
                };
                let json = payload_json(&data).expect("payload");
                assert!(!json.contains(char::is_control));
                assert_eq!(parse_payload(&json).expect("parse"), data);
            }
        }
    }

    #[test]
    fn signature_is_stable_and_route_sensitive() {
        let data = feed();
        let contract = signature(&data).expect("signature");
        assert_eq!(contract.len(), 16);
        assert_eq!(contract, super::signature(&data).expect("signature"));

        let mut other = data.clone();
        other.route = Route::Feed { page: 2 };
        assert_ne!(contract, super::signature(&other).expect("signature"));

        let mut rtl = data.clone();
        rtl.locale = Locale::Ar;
        assert_ne!(contract, super::signature(&rtl).expect("signature"));

        let mut origin = data;
        origin.origin = "https://www.flora-s.net".to_string();
        assert_ne!(contract, super::signature(&origin).expect("signature"));
    }

    #[test]
    fn payload_rejects_unknown_locale_and_origin() {
        let json = payload_json(&feed()).expect("payload");
        assert!(matches!(
            parse_payload(&json.replace("\"en\"", "\"de\"")),
            Err(PayloadError::Locale(_))
        ));
        assert_eq!(
            parse_payload(&json.replace("https://", "javascript:")),
            Err(PayloadError::Origin)
        );
        assert_eq!(parse_payload("not json"), Err(PayloadError::Invalid));
        assert_eq!(parse_payload("{}"), Err(PayloadError::Invalid));
        let with_extra = json.replace("\"theme\":\"dark\"", "\"theme\":\"dark\",\"tokens\":[]");
        assert_eq!(parse_payload(&with_extra), Err(PayloadError::Invalid));
    }

    #[test]
    fn ssr_only_attributes_invite_no_hydration() {
        let ssr_only = HydrationAttributes::ssr_only();
        assert!(!ssr_only.hydratable());
        assert_eq!(
            ssr_only,
            HydrationAttributes {
                payload: String::new(),
                signature: String::new()
            }
        );

        let data = feed();
        let attributes = attributes(&data).expect("attributes");
        assert!(attributes.hydratable());
        assert!(!attributes.payload.is_empty() && !attributes.signature.is_empty());
    }

    #[test]
    fn ids_are_stable_and_context_separated() {
        assert_eq!(main_node("feed:1"), main_node("feed:1"));
        assert_ne!(main_node("feed:1"), main_node("feed:2"));
        assert_ne!(
            link_node("nav", "/feed"),
            link_node("brand", "/feed"),
            "the same href in different chrome contexts is a different node"
        );
        assert_eq!(link_node("nav", "/feed"), link_node("nav", "/feed"));
        assert_ne!(
            link_node_scoped("post-author", "/profile/alice", "post-a"),
            link_node_scoped("post-author", "/profile/alice", "post-b"),
            "the same author link in two posts must not share an id"
        );
        assert_eq!(
            link_node_scoped("post-author", "/profile/alice", "post-a"),
            link_node_scoped("post-author", "/profile/alice", "post-a")
        );
        assert_ne!(item_node("feed-post", "a"), item_node("feed-post", "b"));
        assert_ne!(
            list_node("feed:1", "feed"),
            list_node("profile:alice", "profile")
        );
    }

    #[test]
    fn mismatch_policy_fails_in_dev_and_falls_back_in_production() {
        let expected = signature(&feed()).expect("signature");
        assert_eq!(
            decide(Some(&expected), Some(&expected), false),
            HydrationDecision::Adopt
        );
        assert_eq!(
            decide(Some(&expected), Some("deadbeefdeadbeef"), true),
            HydrationDecision::Fail
        );
        assert_eq!(
            decide(Some(&expected), Some("deadbeefdeadbeef"), false),
            HydrationDecision::FullRender
        );
        assert_eq!(decide(None, Some(&expected), true), HydrationDecision::Fail);
        assert_eq!(decide(None, None, false), HydrationDecision::FullRender);
    }
}
