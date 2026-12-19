//! PasswordResetHook → Messaging E2E lock and v2 device revocation after Auth password reset.

use std::sync::Arc;

use flora_auth_contracts::{BoxFuture, PasswordResetHook};
use sqlx::PgPool;
use uuid::Uuid;

use crate::infrastructure::apply_password_reset;

/// Product-facing hook: Active/ActiveNewEpoch → Locked; other states no-op
/// (including Frozen — see `apply_password_reset` / `should_set_locked_after_password_reset`).
/// Every v2 device is revoked and the resetting device becomes trusted until the
/// next primary epoch is created.
pub fn password_reset_hook(pool: PgPool) -> Arc<dyn PasswordResetHook> {
    Arc::new(PasswordResetLockHook { pool })
}

struct PasswordResetLockHook {
    pool: PgPool,
}

impl PasswordResetHook for PasswordResetLockHook {
    fn after_password_reset(
        &self,
        user_uuid: Uuid,
        reset_device_uuid: Option<Uuid>,
    ) -> BoxFuture<'_, Result<(), String>> {
        let pool = self.pool.clone();
        Box::pin(async move { apply_password_reset(&pool, user_uuid, reset_device_uuid).await })
    }
}
