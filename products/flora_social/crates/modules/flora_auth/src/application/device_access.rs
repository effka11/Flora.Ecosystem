//! Device registration on login and login-alert dispatch.
//!
//! `DeviceAccessService` owns the login-side device lifecycle: it upserts the
//! Auth device registry row, applies block/first-device rules, resolves trust
//! through the Messaging-owned `TrustedDeviceVerifier` port, and emits the
//! developer `login_alert` notification for untrusted logins.

use std::sync::Arc;

use flora_auth_contracts::{LoginAlert, LoginAlertNotifier, TrustedDeviceVerifier};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application::login::SessionHints;
use crate::infrastructure::repo::AuthRepo;

pub const MAX_DEVICE_NAME_CHARS: usize = 120;
pub const FALLBACK_DEVICE_NAME: &str = "Неизвестное устройство";

/// Trim/control-case and bound a client-supplied device name; blank becomes a
/// neutral fallback so a row and notification always carry readable text.
pub fn normalize_device_name(raw: Option<&str>) -> String {
    let cleaned: String = raw
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(MAX_DEVICE_NAME_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        FALLBACK_DEVICE_NAME.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Keep only the known client platforms; unknown/blank values are dropped.
pub fn normalize_platform(raw: Option<&str>) -> Option<String> {
    let platform = raw?.trim().to_ascii_lowercase();
    matches!(platform.as_str(), "web" | "android" | "ios").then_some(platform)
}

#[derive(Debug)]
pub enum DeviceAccessError {
    Blocked,
    Internal(String),
}

#[derive(Debug, Clone)]
pub struct RegisteredLoginDevice {
    pub device_uuid: Uuid,
    pub device_name: String,
    pub platform: Option<String>,
    pub trusted: bool,
}

#[derive(Clone)]
pub struct DeviceAccessService {
    repo: Arc<AuthRepo>,
    device_trust: Option<Arc<dyn TrustedDeviceVerifier>>,
    login_alerts: Option<Arc<dyn LoginAlertNotifier>>,
}

impl DeviceAccessService {
    pub fn new(
        repo: Arc<AuthRepo>,
        device_trust: Option<Arc<dyn TrustedDeviceVerifier>>,
        login_alerts: Option<Arc<dyn LoginAlertNotifier>>,
    ) -> Self {
        Self {
            repo,
            device_trust,
            login_alerts,
        }
    }

    /// Register the device of a fresh session. Returns `None` for legacy
    /// clients that did not send a device id. The first device of an account
    /// is trusted as the bootstrap device; every later new device stays
    /// untrusted until an explicit email-confirmed trust action.
    pub async fn register_login_device(
        &self,
        user_uuid: Uuid,
        hints: &SessionHints,
        now: OffsetDateTime,
    ) -> Result<Option<RegisteredLoginDevice>, DeviceAccessError> {
        let Some(device_uuid) = hints.device_uuid else {
            return Ok(None);
        };
        let device_name = normalize_device_name(hints.device_name.as_deref());
        let platform = normalize_platform(hints.platform.as_deref());

        let registration = self
            .repo
            .register_device_login(
                user_uuid,
                device_uuid,
                &device_name,
                platform.as_deref(),
                &hints.ip,
                now,
            )
            .await
            .map_err(|error| DeviceAccessError::Internal(error.to_string()))?;
        // Device blocking is part of the removed untrusted-device settings feature.
        // Keep the row for audit, but never lock the login path until it is reworked.
        let _ = registration.blocked;

        let bootstrap = if registration.first_device {
            match &self.device_trust {
                Some(verifier) => !verifier
                    .has_trusted_devices(user_uuid)
                    .await
                    .map_err(DeviceAccessError::Internal)?,
                None => true,
            }
        } else {
            false
        };
        let trusted = if bootstrap {
            self.grant_trust(user_uuid, device_uuid).await?;
            true
        } else {
            self.is_trusted(user_uuid, device_uuid).await?
        };

        Ok(Some(RegisteredLoginDevice {
            device_uuid,
            device_name,
            platform,
            trusted,
        }))
    }

    /// Notify the account inbox about an untrusted login. Best-effort: a
    /// notification failure never blocks the already-created session.
    pub async fn notify_untrusted_login(
        &self,
        user_uuid: Uuid,
        session_id: Uuid,
        device: &RegisteredLoginDevice,
    ) {
        if device.trusted {
            return;
        }
        let Some(notifier) = &self.login_alerts else {
            return;
        };
        let alert = LoginAlert {
            user_uuid,
            device_uuid: device.device_uuid,
            device_name: device.device_name.clone(),
            platform: device.platform.clone(),
            session_id,
        };
        if let Err(error) = notifier.notify_login(alert).await {
            tracing::warn!(
                %user_uuid,
                %error,
                "login alert notification failed"
            );
        }
    }

    pub async fn is_trusted(
        &self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> Result<bool, DeviceAccessError> {
        let Some(verifier) = &self.device_trust else {
            // Profile without the device trust registry (non-fcs2) cannot
            // distinguish trust; keep the historical open behavior there.
            return Ok(true);
        };
        verifier
            .is_trusted_device(user_uuid, device_uuid)
            .await
            .map_err(DeviceAccessError::Internal)
    }

    pub async fn grant_trust(
        &self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> Result<(), DeviceAccessError> {
        let Some(verifier) = &self.device_trust else {
            return Ok(());
        };
        verifier
            .grant_trust(user_uuid, device_uuid)
            .await
            .map_err(DeviceAccessError::Internal)
    }

    pub async fn revoke_trust(
        &self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> Result<(), DeviceAccessError> {
        let Some(verifier) = &self.device_trust else {
            return Ok(());
        };
        verifier
            .revoke_trust(user_uuid, device_uuid)
            .await
            .map_err(DeviceAccessError::Internal)
    }
}

#[cfg(test)]
mod tests {
    use super::{FALLBACK_DEVICE_NAME, normalize_device_name, normalize_platform};

    #[test]
    fn device_name_is_normalized_and_bounded() {
        assert_eq!(
            normalize_device_name(Some("  Samsung Galaxy S25  ")),
            "Samsung Galaxy S25"
        );
        assert_eq!(normalize_device_name(Some("   ")), FALLBACK_DEVICE_NAME);
        assert_eq!(normalize_device_name(None), FALLBACK_DEVICE_NAME);
        assert_eq!(normalize_device_name(Some("MS-7EO2\u{0007}")), "MS-7EO2");
        assert_eq!(
            normalize_device_name(Some(&"x".repeat(200)))
                .chars()
                .count(),
            120
        );
    }

    #[test]
    fn platform_keeps_only_known_values() {
        assert_eq!(normalize_platform(Some(" WEB ")).as_deref(), Some("web"));
        assert_eq!(
            normalize_platform(Some("Android")).as_deref(),
            Some("android")
        );
        assert_eq!(normalize_platform(Some("ios")).as_deref(), Some("ios"));
        assert_eq!(normalize_platform(Some("desktop")), None);
        assert_eq!(normalize_platform(None), None);
    }
}
