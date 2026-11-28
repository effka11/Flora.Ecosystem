#![forbid(unsafe_code)]
//! Gov route table and SSR handlers for the first W8 shell slice.
//!
//! The committed route list is recorded in
//! [`documents/plan/committed_routes.md`](../../../../documents/plan/committed_routes.md)
//! §Gov. [`COMMITTED_ROUTES`] is its machine-checked mirror: a test pins every
//! recorded path, its route group and its slice status, so a mounted or dropped
//! route cannot go unnoticed.
//!
//! This slice mounts `/`, `/overview` and `/constitution` as read-only no-JS
//! civic pages. `/login` and the remaining six civic routes stay on the
//! Next.js front door during dual-run and answer a civic `404` here.

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use flora_shell::ShellState;
use flora_shell::render::{render_error_response, render_response};

use crate::content::{self, CivicPage};
use crate::view;

/// Whether a committed route is served by this shell slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteStatus {
    /// Mounted on `gov.*` by the Rust shell.
    Mounted,
    /// Still served by the Next.js front door during dual-run.
    RemainingNextJs,
}

/// One row of the committed Gov route list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommittedRoute {
    /// Route path, exactly as recorded.
    pub path: &'static str,
    /// App-router group of the source page (`apps/gov/app/**/page.tsx`).
    pub route_group: &'static str,
    /// Slice status.
    pub status: RouteStatus,
}

/// The recorded Gov route list (W8 start, signature waived 2026-11-26).
pub const COMMITTED_ROUTES: &[CommittedRoute] = &[
    CommittedRoute {
        path: content::ENTRY_PATH,
        route_group: "root",
        status: RouteStatus::Mounted,
    },
    CommittedRoute {
        path: content::LOGIN_PATH,
        route_group: "login",
        status: RouteStatus::RemainingNextJs,
    },
    CommittedRoute {
        path: "/circles",
        route_group: "(civic)",
        status: RouteStatus::RemainingNextJs,
    },
    CommittedRoute {
        path: content::CONSTITUTION_PATH,
        route_group: "(civic)",
        status: RouteStatus::Mounted,
    },
    CommittedRoute {
        path: "/journal",
        route_group: "(civic)",
        status: RouteStatus::RemainingNextJs,
    },
    CommittedRoute {
        path: "/moderation",
        route_group: "(civic)",
        status: RouteStatus::RemainingNextJs,
    },
    CommittedRoute {
        path: content::OVERVIEW_PATH,
        route_group: "(civic)",
        status: RouteStatus::Mounted,
    },
    CommittedRoute {
        path: "/proposals",
        route_group: "(civic)",
        status: RouteStatus::RemainingNextJs,
    },
    CommittedRoute {
        path: "/sortition",
        route_group: "(civic)",
        status: RouteStatus::RemainingNextJs,
    },
    CommittedRoute {
        path: "/treasury",
        route_group: "(civic)",
        status: RouteStatus::RemainingNextJs,
    },
];

/// Per-route rollback flags for the Gov dual-run.
///
/// A disabled route is not mounted, so the Next.js front door keeps owning it.
/// This is the per-route sunset mechanism, not a second route table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteFlags {
    /// Mount the `/` entry redirect.
    pub root: bool,
    /// Mount `/overview`.
    pub overview: bool,
    /// Mount `/constitution`.
    pub constitution: bool,
}

impl RouteFlags {
    /// Flags from the deployment environment; routes are enabled by default.
    #[must_use]
    pub fn from_env() -> Self {
        Self {
            root: !disabled("SHELL_ROUTE_ROOT"),
            overview: !disabled("SHELL_ROUTE_OVERVIEW"),
            constitution: !disabled("SHELL_ROUTE_CONSTITUTION"),
        }
    }

    /// Every route of the shell slice mounted (tests/default).
    #[must_use]
    pub const fn all() -> Self {
        Self {
            root: true,
            overview: true,
            constitution: true,
        }
    }
}

fn disabled(variable: &str) -> bool {
    std::env::var(variable).is_ok_and(|value| {
        let value = value.trim().to_ascii_lowercase();
        matches!(value.as_str(), "0" | "off" | "false" | "disabled")
    })
}

/// The Gov shell slice; every other path answers the civic `404`.
pub fn app() -> Router<ShellState> {
    app_with(RouteFlags::from_env())
}

/// Same routes with explicit rollback flags (tests/deployments).
pub fn app_with(flags: RouteFlags) -> Router<ShellState> {
    let mut router = Router::new();
    if flags.root {
        router = router.route(content::ENTRY_PATH, get(entry));
    }
    if flags.overview {
        router = router.route(content::OVERVIEW_PATH, get(overview));
    }
    if flags.constitution {
        router = router.route(content::CONSTITUTION_PATH, get(constitution));
    }
    router.fallback(not_found)
}

/// `/` is the entry, not a screen: it lands on the first civic page while
/// `/login` is still served by Next.js. The redirect is never cached.
async fn entry() -> Response {
    let mut response = StatusCode::SEE_OTHER.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::LOCATION,
        HeaderValue::from_static(content::ENTRY_LOCATION),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::VARY, HeaderValue::from_static("Cookie"));
    response
}

async fn overview(State(state): State<ShellState>) -> Response {
    civic(&state, &content::OVERVIEW)
}

async fn constitution(State(state): State<ShellState>) -> Response {
    civic(&state, &content::CONSTITUTION)
}

/// Renders an unmounted or unknown Gov path as a civic page instead of an empty
/// shell `404`. The front door, when configured, replaces this fallback and owns
/// the remaining Next.js routes.
async fn not_found(State(state): State<ShellState>) -> Response {
    let Ok(page) = view::not_found() else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    match render_error_response(&page, &state.policy, StatusCode::NOT_FOUND) {
        Ok(response) => response,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn civic(state: &ShellState, civic: &CivicPage) -> Response {
    let Ok(page) = view::civic_page(civic, &state.policy.public_origin) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    match render_response(&page, &state.policy) {
        Ok(response) => response,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_flags_default_to_the_mounted_slice() {
        let all = RouteFlags::all();
        assert!(all.root);
        assert!(all.overview);
        assert!(all.constitution);
    }
}
