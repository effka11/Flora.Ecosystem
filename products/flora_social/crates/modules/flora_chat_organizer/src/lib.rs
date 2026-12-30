//! Chat Organizer module (FSCP-ORG): opaque blob store.
//!
//! HTTP is mounted by the product only when `ChatOrganizer:ServeNative=true`.
//! Under the `fcs2` feature the module also validates `fscporg2:` envelopes
//! (`fscp_v2.md` §13) through the owner device-registry port; the default
//! profile keeps the v1 path unchanged.

pub mod application;
pub mod http;
pub mod infrastructure;

use std::sync::Arc;

use flora_users_contracts::AccountSanctionStatus;
use sqlx::PgPool;

use crate::application::OrganizerService;
use crate::http::OrganizerState;
use crate::infrastructure::OrganizerRepo;

/// Rust migrations of the module (registered in flora-migrate).
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Composed module: router with state (JWT is layered by flora-social).
pub struct ChatOrganizerModule {
    pub router: axum::Router,
}

/// Empty router (ServeNative=false / no pool).
pub fn router() -> axum::Router {
    axum::Router::new()
}

/// Compose with the noop device-registry port: `fscporg2:` writes fail closed
/// (`503`) and `fscporg1:` writes behave exactly as before.
#[cfg(feature = "fcs2")]
pub fn compose(
    pool: PgPool,
    account_status: Arc<dyn AccountSanctionStatus>,
) -> ChatOrganizerModule {
    compose_with_registry(
        pool,
        account_status,
        Arc::new(flora_chat_organizer_contracts::NoopOrganizerDeviceRegistryPort),
    )
}

/// Compose with the owner device-registry port (`fcs2`).
#[cfg(feature = "fcs2")]
pub fn compose_with_registry(
    pool: PgPool,
    account_status: Arc<dyn AccountSanctionStatus>,
    registry: Arc<dyn flora_chat_organizer_contracts::OrganizerDeviceRegistryPort>,
) -> ChatOrganizerModule {
    let repo = Arc::new(OrganizerRepo::new(pool));
    let organizer = Arc::new(OrganizerService::new(repo).with_device_registry(registry));
    ChatOrganizerModule {
        router: http::router(OrganizerState::new(organizer), account_status),
    }
}

/// Compose the v1-only module (default profile).
#[cfg(not(feature = "fcs2"))]
pub fn compose(
    pool: PgPool,
    account_status: Arc<dyn AccountSanctionStatus>,
) -> ChatOrganizerModule {
    let repo = Arc::new(OrganizerRepo::new(pool));
    let organizer = Arc::new(OrganizerService::new(repo));
    ChatOrganizerModule {
        router: http::router(OrganizerState::new(organizer), account_status),
    }
}
