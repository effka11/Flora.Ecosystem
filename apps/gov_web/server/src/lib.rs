#![forbid(unsafe_code)]
//! `gov.*` Stage 2B shell (W8 P6-6).
//!
//! The shell mounts the full committed Gov route floor with
//! `ShellPolicy::gov()`: `/` as the entry redirect, `/login` as the shell-owned
//! no-JS auth form, and eight read-only civic pages. Pages are SSR-only and
//! carry no wasm entry: Gov content works without JavaScript by contract. The
//! route list and its mounted/remaining status are recorded in
//! [`routes::COMMITTED_ROUTES`] and
//! [`documents/plan/committed_routes.md`](../../../../documents/plan/committed_routes.md).
//!
//! Boundaries: this crate owns Gov content, the Gov route table and the page
//! documents; `flora-shell` owns HTML escaping, CSP, cache headers, the form
//! contract, `__Host-` cookies, sessions and the listener, and
//! `render-contracts` owns the host-neutral node contract.

pub mod content;
pub mod login;
pub mod routes;
pub mod view;

pub use routes::{COMMITTED_ROUTES, CommittedRoute, RouteFlags, RouteStatus, app, app_with};
