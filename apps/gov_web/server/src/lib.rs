#![forbid(unsafe_code)]
//! `gov.*` Stage 2B shell (W8 P6-6).
//!
//! The first slice mounts three read-only civic pages (`/`, `/overview`,
//! `/constitution`) on the shared shell with `ShellPolicy::gov()`; the rest of
//! the committed Gov route list stays on the Next.js front door during dual-run
//! and is recorded in [`routes::COMMITTED_ROUTES`]. Pages are SSR-only and carry
//! no wasm entry: Gov content works without JavaScript by contract.
//!
//! Boundaries: this crate owns Gov content, the Gov route table and the page
//! documents; `flora-shell` owns HTML escaping, CSP, cache headers and the
//! listener, and `render-contracts` owns the host-neutral node contract.

pub mod content;
pub mod routes;
pub mod view;

pub use routes::{COMMITTED_ROUTES, CommittedRoute, RouteFlags, RouteStatus, app, app_with};
