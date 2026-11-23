#![forbid(unsafe_code)]
//! `social.*` SSR pilot (P5-1 / W7b1-ssr) and hydrated route-group view model
//! (P5-3 / W7b1-hydrated).
//!
//! Mounts the P5-1 read-only pilot routes (`/feed`, `/profile/{username}`,
//! `/rules`) and the P6-1 `/login` no-JS auth form on the shared shell
//! listener. Route content, localization and hydration ids live in
//! `social-web-view`; the Leptos body in that crate is the P5-3 `wasm-entry`
//! hydration target, except `/login`, which is SSR-only (single-use form
//! tokens are render state, not payload). The crate stays a thin host: views
//! build `render-contracts` trees, `flora-shell::render` owns HTML/SSR and
//! response headers, and `flora-shell::AuthUpstream` owns the `flora-api` hop.

pub use social_web_view::{i18n, pilot};

pub mod login;
pub mod logout;
pub mod routes;
pub mod view;

pub use routes::{PEOPLE_QUERY_MAX_CHARS, RouteFlags, app, app_with};
