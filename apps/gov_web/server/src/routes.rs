#![forbid(unsafe_code)]
//! Gov route table and SSR handlers for the W8 shell.
//!
//! The committed route list is recorded in
//! [`documents/plan/committed_routes.md`](../../../../documents/plan/committed_routes.md)
//! §Gov. [`COMMITTED_ROUTES`] is its machine-checked mirror: a test pins every
//! recorded path, its route group and its slice status, so a mounted or dropped
//! route cannot go unnoticed.
//!
//! This slice mounts the whole floor: `/` as the entry redirect to the auth
//! form, `/login` as the shell-owned no-JS form, and the eight civic routes as
//! read-only no-JS pages. Every mounted civic page is listed in the header nav
//! slice or on the civic `404`; paths outside the floor answer the civic `404`.

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use flora_shell::ShellState;
use flora_shell::render::{render_error_response, render_response};

use crate::content::{self, CivicPage};
use crate::{login, view};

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
        status: RouteStatus::Mounted,
    },
    CommittedRoute {
        path: content::CIRCLES_PATH,
        route_group: "(civic)",
        status: RouteStatus::Mounted,
    },
    CommittedRoute {
        path: content::CONSTITUTION_PATH,
        route_group: "(civic)",
        status: RouteStatus::Mounted,
    },
    CommittedRoute {
        path: content::JOURNAL_PATH,
        route_group: "(civic)",
        status: RouteStatus::Mounted,
    },
    CommittedRoute {
        path: content::MODERATION_PATH,
        route_group: "(civic)",
        status: RouteStatus::Mounted,
    },
    CommittedRoute {
        path: content::OVERVIEW_PATH,
        route_group: "(civic)",
        status: RouteStatus::Mounted,
    },
    CommittedRoute {
        path: content::PROPOSALS_PATH,
        route_group: "(civic)",
        status: RouteStatus::Mounted,
    },
    CommittedRoute {
        path: content::SORTITION_PATH,
        route_group: "(civic)",
        status: RouteStatus::Mounted,
    },
    CommittedRoute {
        path: content::TREASURY_PATH,
        route_group: "(civic)",
        status: RouteStatus::Mounted,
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
    /// Mount `/login`.
    pub login: bool,
    /// Mount `/overview`.
    pub overview: bool,
    /// Mount `/constitution`.
    pub constitution: bool,
    /// Mount `/moderation`.
    pub moderation: bool,
    /// Mount `/journal`.
    pub journal: bool,
    /// Mount `/proposals`.
    pub proposals: bool,
    /// Mount `/sortition`.
    pub sortition: bool,
    /// Mount `/treasury`.
    pub treasury: bool,
    /// Mount `/circles`.
    pub circles: bool,
}

impl RouteFlags {
    /// Flags from the deployment environment; routes are enabled by default.
    #[must_use]
    pub fn from_env() -> Self {
        Self {
            root: !disabled("SHELL_ROUTE_ROOT"),
            login: !disabled("SHELL_ROUTE_LOGIN"),
            overview: !disabled("SHELL_ROUTE_OVERVIEW"),
            constitution: !disabled("SHELL_ROUTE_CONSTITUTION"),
            moderation: !disabled("SHELL_ROUTE_MODERATION"),
            journal: !disabled("SHELL_ROUTE_JOURNAL"),
            proposals: !disabled("SHELL_ROUTE_PROPOSALS"),
            sortition: !disabled("SHELL_ROUTE_SORTITION"),
            treasury: !disabled("SHELL_ROUTE_TREASURY"),
            circles: !disabled("SHELL_ROUTE_CIRCLES"),
        }
    }

    /// Every route of the shell slice mounted (tests/default).
    #[must_use]
    pub const fn all() -> Self {
        Self {
            root: true,
            login: true,
            overview: true,
            constitution: true,
            moderation: true,
            journal: true,
            proposals: true,
            sortition: true,
            treasury: true,
            circles: true,
        }
    }
}

fn disabled(variable: &str) -> bool {
    std::env::var(variable).is_ok_and(|value| {
        let value = value.trim().to_ascii_lowercase();
        matches!(value.as_str(), "0" | "off" | "false" | "disabled")
    })
}

/// The Gov shell; every path outside the floor answers the civic `404`.
pub fn app() -> Router<ShellState> {
    app_with(RouteFlags::from_env())
}

/// Same routes with explicit rollback flags (tests/deployments).
pub fn app_with(flags: RouteFlags) -> Router<ShellState> {
    let mut router = Router::new();
    if flags.root {
        router = router.route(content::ENTRY_PATH, get(entry));
    }
    if flags.login {
        router = router.route(content::LOGIN_PATH, get(login::show).post(login::submit));
    }
    if flags.overview {
        router = router.route(content::OVERVIEW_PATH, get(overview));
    }
    if flags.constitution {
        router = router.route(content::CONSTITUTION_PATH, get(constitution));
    }
    if flags.moderation {
        router = router.route(content::MODERATION_PATH, get(moderation));
    }
    if flags.journal {
        router = router.route(content::JOURNAL_PATH, get(journal));
    }
    if flags.proposals {
        router = router.route(content::PROPOSALS_PATH, get(proposals));
    }
    if flags.sortition {
        router = router.route(content::SORTITION_PATH, get(sortition));
    }
    if flags.treasury {
        router = router.route(content::TREASURY_PATH, get(treasury));
    }
    if flags.circles {
        router = router.route(content::CIRCLES_PATH, get(circles));
    }
    router.fallback(not_found)
}

/// `/` is the entry, not a screen: it points at the auth form, and the form
/// bounces a live session to `/overview`. The redirect is never cached.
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

async fn moderation(State(state): State<ShellState>) -> Response {
    civic(&state, &content::MODERATION)
}

async fn journal(State(state): State<ShellState>) -> Response {
    civic(&state, &content::JOURNAL)
}

async fn proposals(State(state): State<ShellState>) -> Response {
    civic(&state, &content::PROPOSALS)
}

async fn sortition(State(state): State<ShellState>) -> Response {
    civic(&state, &content::SORTITION)
}

async fn treasury(State(state): State<ShellState>) -> Response {
    civic(&state, &content::TREASURY)
}

async fn circles(State(state): State<ShellState>) -> Response {
    civic(&state, &content::CIRCLES)
}

/// Renders an unknown Gov path as a civic page instead of an empty shell `404`.
/// The front door, when configured, replaces this fallback and owns the
/// residual Next.js routes.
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
        assert!(all.login);
        assert!(all.overview);
        assert!(all.constitution);
        assert!(all.moderation);
        assert!(all.journal);
        assert!(all.proposals);
        assert!(all.sortition);
        assert!(all.treasury);
        assert!(all.circles);
    }
}
