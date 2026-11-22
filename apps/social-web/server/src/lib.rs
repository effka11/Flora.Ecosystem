#![forbid(unsafe_code)]
//! `social.*` SSR pilot (P5-1 / W7b1-ssr) and hydrated route-group view model
//! (P5-3 / W7b1-hydrated).
//!
//! Mounts exactly three read-only, no-JS routes on the shared shell listener:
//! `/feed`, `/profile/{username}` and `/rules`. Route content, localization and
//! hydration ids live in `social-web-view`; the Leptos body in that crate is the
//! P5-3 `wasm-entry` hydration target. Data is the fixed G1 pilot fixture
//! (`pilot`); production data loading is P6-1. The crate stays a thin host:
//! views build `render-contracts` trees, `flora-shell::render` owns HTML/SSR and
//! response headers.

pub use social_web_view::{i18n, pilot};

pub mod routes;
pub mod view;

pub use routes::app;
