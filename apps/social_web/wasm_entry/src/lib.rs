#![forbid(unsafe_code)]
// The `chat` entry keeps one `thread_local!` block per surface (token, timers,
// listeners, caches); the default macro recursion limit is too small for it.
#![recursion_limit = "256"]
//! `social.*` web route-group entry (`apps/social_web/wasm_entry`, P5-3).
//!
//! One `cdylib` per route group. The production wasm artifact exports only the
//! entry facade (`entry_abi_version`, `start`, `hydrate`, `on_sw_message`,
//! `on_browser_event`); client-domain crates such as `flora-client-web` are
//! linked into the artifact as libraries and are never re-exported here.
//!
//! The entry adopts the SSR `<main>` root: it reads the closed `PageData`
//! payload and the contract signature from the hydration root, re-resolves the
//! same content model the server rendered, and calls
//! `leptos::mount::hydrate_from` on that root. A signature mismatch fails in
//! dev/CI and falls back to a full render with a telemetry marker in
//! production. The adopted root is tracked per node, so the same entry can
//! hydrate a replaced root again without a second adoption.
//!
//! `ClientCacheSnapshot` stays the only client-side cache. Public/SEO pilot
//! routes carry no snapshot; the reader here is the authenticated-route path
//! (wired in P6-1) and never performs client-side read-through.

pub mod bridge;
#[cfg(feature = "chat")]
pub mod chat;
#[cfg(feature = "chat")]
pub mod chat_api;
#[cfg(feature = "chat")]
pub mod chat_crypto;
#[cfg(all(target_arch = "wasm32", feature = "chat"))]
pub mod chat_devices;
#[cfg(feature = "chat")]
pub mod chat_media;
#[cfg(all(target_arch = "wasm32", feature = "chat"))]
pub mod chat_recovery;
#[cfg(feature = "chat")]
pub mod chat_share;
#[cfg(feature = "chat")]
pub mod chat_v2;
pub mod entry;
#[cfg(feature = "chat")]
pub mod lifecycle;
pub mod snapshot;

#[cfg(all(target_arch = "wasm32", any(feature = "hydrate", feature = "chat")))]
mod web_common;

#[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
mod web;

#[cfg(all(target_arch = "wasm32", feature = "chat"))]
pub(crate) mod web_chat;

#[cfg(all(target_arch = "wasm32", feature = "chat"))]
pub(crate) mod web_share;

#[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
pub use web::{entry_abi_version, hydrate, on_browser_event, on_sw_message, start};

#[cfg(all(target_arch = "wasm32", feature = "chat"))]
pub use web_chat::{entry_abi_version, hydrate, on_browser_event, on_sw_message, start};

#[cfg(all(feature = "hydrate", feature = "chat"))]
compile_error!(
    "the shell (`hydrate`) and chat (`chat`) route groups are separate artifacts; enable one"
);

/// Constant ABI value, available on the host too (tests and tooling).
pub const ENTRY_ABI_VERSION: u32 = entry::ENTRY_ABI_VERSION;
