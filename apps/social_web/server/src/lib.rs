#![forbid(unsafe_code)]
//! `social.*` SSR pilot (P5-1 / W7b1-ssr) and hydrated route-group view model
//! (P5-3 / W7b1-hydrated).
//!
//! Mounts the P5-1 pilot routes (`/feed`, `/profile/{username}`, `/rules`),
//! the P6-1 Tier 1 routes (`/login`, `/people`, `/profile`, `/notifications`)
//! and the `/` entry redirect on the shared shell listener. Route content,
//! localization and hydration ids live in `social-web-view`; the Leptos body in
//! that crate is the P5-3 `wasm-entry` hydration target, except `/login`, which
//! is SSR-only (single-use form tokens are render state, not payload). The
//! crate stays a thin host: views build `render-contracts` trees,
//! `flora-shell::render` owns HTML/SSR and response headers, and
//! `flora-shell::AuthUpstream` owns the `flora-api` hop.

pub use social_web_view::{i18n, pilot};

pub mod avatar_actions;
pub mod comment_actions;
pub mod communities;
pub mod compose;
pub mod feed_page;
pub mod feed_settings_actions;
pub mod login;
pub mod logout;
pub mod messages;
pub mod music;
pub mod notifications;
pub mod opener;
pub mod people_actions;
pub mod people_page;
pub mod post_actions;
pub mod profile_page;
pub mod routes;
pub mod settings;
pub mod settings_actions;
pub mod unread;
pub mod video_status;
pub mod view;

pub use routes::{PEOPLE_QUERY_MAX_CHARS, RouteFlags, app, app_with};
