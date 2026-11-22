#![forbid(unsafe_code)]
//! `social.*` SSR pilot (P5-1 / W7b1-ssr).
//!
//! Mounts exactly three read-only, no-JS routes on the shared shell listener:
//! `/feed`, `/profile/{username}` and `/rules`. Data is the fixed G1 pilot
//! fixture (`pilot`); production data loading is P4-1b/P6-1. The crate stays a
//! thin host: views build `render-contracts` trees, `flora-shell::render` owns
//! HTML/SSR and response headers.

pub mod i18n;
pub mod pilot;
pub mod routes;
pub mod view;

pub use routes::app;
