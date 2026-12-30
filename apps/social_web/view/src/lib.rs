#![forbid(unsafe_code)]
#![recursion_limit = "256"]
//! Shared `social.*` route model for the P5-1 SSR pilot and the P5-3 hydrated
//! route group (`apps/social_web/view`).
//!
//! The SSR renderer (`social-web-server::view`, `render-contracts`) and the
//! Leptos hydration body ([`leptos_view`]) consume the same [`content::PageContent`]
//! model and the same [`hydration`] ids/attributes. That makes the hydrated DOM
//! an adoption target for the SSR DOM instead of a second view path: a content
//! change renders in both places by construction, and the CI parity test compares
//! the two bodies.
//!
//! This crate is app-view code: it owns route vocabulary, localized content and
//! the browser view, but no HTTP, no storage and no client domain.

pub mod content;
pub mod hydration;
pub mod i18n;
#[cfg(any(feature = "leptos-ssr", feature = "leptos-hydrate"))]
pub mod leptos_view;
#[cfg(feature = "messaging")]
pub mod messaging;
#[cfg(feature = "leptos-ssr")]
pub mod opener;
pub mod pilot;

pub use content::{
    Active, Body, Chrome, ContentError, ErrorContent, ErrorKind, FeedContent, LoginContent,
    LoginErrorKind, LoginRender, NavLink, PageContent, PageData, Pagination, PostCard,
    ProfileContent, ProfilePost, Robots, Route, RulesContent, Theme, resolve,
};
pub use hydration::{
    HydrationAttributes, HydrationDecision, MAIN_ELEMENT_ID, PAYLOAD_ATTR, PayloadError,
    SIGNATURE_ATTR, VIEW_CONTRACT_VERSION, attributes, decide, link_node, link_node_scoped,
    list_node, main_node, parse_payload, payload_json, signature,
};
#[cfg(feature = "messaging")]
pub use messaging::{
    BRIDGE_CONNECTED, BRIDGE_ERROR, BRIDGE_LOCKED, BRIDGE_STATE_ATTR, BRIDGE_STATUS_ID,
    BRIDGE_UNREAD_ID, BRIDGE_WAITING, LABEL_CONNECTED_ATTR, LABEL_ERROR_ATTR, LABEL_LOCKED_ATTR,
    MESSAGING_ROUTE_KEY, MessagingContent, SHELL_ORIGIN_ATTR,
};
#[cfg(feature = "leptos-ssr")]
pub use opener::{
    CSRF_ATTR, CSRF_HEADER_ATTR, MESSAGING_FRAME_ID, MESSAGING_ORIGIN_ATTR, OPENER_CONNECTED,
    OPENER_ERROR, OPENER_ROUTE_KEY, OPENER_STATE_ATTR, OPENER_STATUS_ID, OPENER_WAITING,
    OpenerContent, TICKET_PATH_ATTR,
};
