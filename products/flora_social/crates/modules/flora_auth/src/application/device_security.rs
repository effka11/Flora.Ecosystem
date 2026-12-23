//! Device-level security actions for the account device list and login alerts.
//!
//! Trust changes, blocking, unblocking and password change-and-revoke-others
//! all require the acting session to belong to a trusted device. Email codes
//! (Verification) confirm trust, unblock and password change; blocking is an
//! immediate kill switch for the target device's sessions.

use std::sync::Arc;

use flora_verification_contracts::{
    ChallengeValidateStatus, KIND_DEVICE_TRUST, KIND_DEVICE_UNBLOCK, KIND_PASSWORD_CHANGE_SESSIONS,
    VerificationChallengePort,
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application::account::validate_new_password;
use crate::application::device_access::{DeviceAccessError, DeviceAccessService};
use crate::application::security::SecurityMutationError;
use crate::http::{DeviceListItem, EmailChangeBeginResponse, format_utc};
use crate::infrastructure::password::hash_password;
use crate::infrastructure::repo::AuthRepo;

pub struct DeviceSecurityService {
    repo: Arc<AuthRepo>,
    verification: Arc<dyn VerificationChallengePort>,
    access: Arc<DeviceAccessService>,
}

impl DeviceSecurityService {
    pub fn new(
        repo: Arc<AuthRepo>,
        verification: Arc<dyn VerificationChallengePort>,
        access: Arc<DeviceAccessService>,
    ) -> Self {
        Self {
            repo,
            verification,
            access,
        }
    }

    fn internal(error: impl ToString) -> SecurityMutationError {
        SecurityMutationError::Internal(error.to_string())
    }

    /// Session-bound device id; legacy sessions created before device binding
    /// have none and cannot perform trusted-device actions.
    pub async fn session_device_uuid(
        &self,
        session_id: Uuid,
    ) -> Result<Option<Uuid>, SecurityMutationError> {
        let row = self
            .repo
            .get_session_device(session_id)
            .await
            .map_err(Self::internal)?;
        Ok(row.and_then(|row| row.device_uuid))
    }

    async fn require_trusted_actor(
        &self,
        user_uuid: Uuid,
        session_id: Uuid,
    ) -> Result<Uuid, SecurityMutationError> {
        let Some(device_uuid) = self.session_device_uuid(session_id).await? else {
            return Err(SecurityMutationError::Forbidden(
                "Действие доступно только с доверенного устройства. Войдите на устройство заново.",
            ));
        };
        let trusted = self
            .access
            .is_trusted(user_uuid, device_uuid)
            .await
            .map_err(|error| match error {
                DeviceAccessError::Blocked => SecurityMutationError::Forbidden(
                    "Действие доступно только с доверенного устройства.",
                ),
                DeviceAccessError::Internal(error) => SecurityMutationError::Internal(error),
            })?;
        if !trusted {
            return Err(SecurityMutationError::Forbidden(
                "Действие доступно только с доверенного устройства.",
            ));
        }
        Ok(device_uuid)
    }

    async fn account_email(&self, user_uuid: Uuid) -> Result<String, SecurityMutationError> {
        let account = self
            .repo
            .get_security_account(user_uuid)
            .await
            .map_err(Self::internal)?
            .ok_or(SecurityMutationError::BadRequest("Аккаунт не найден."))?;
        let email = account.email.unwrap_or_default().trim().to_lowercase();
        if email.is_empty() {
            return Err(SecurityMutationError::BadRequest(
                "Сначала укажите email в настройках аккаунта.",
            ));
        }
        Ok(email)
    }

    async fn begin_email_code(
        &self,
        user_uuid: Uuid,
        kind: i32,
    ) -> Result<EmailChangeBeginResponse, SecurityMutationError> {
        let email = self.account_email(user_uuid).await?;
        let challenge = self
            .verification
            .begin(kind, &email, Some(user_uuid))
            .await
            .map_err(|msg| {
                if msg.starts_with("Не удалось отправить код") {
                    SecurityMutationError::BadRequest(
                        "Не удалось отправить код на email. Сервис почты временно недоступен — попробуйте позже.",
                    )
                } else {
                    SecurityMutationError::Internal(msg)
                }
            })?;
        Ok(EmailChangeBeginResponse {
            change_token: challenge.token.to_string(),
            expires_at: format_utc(challenge.expires_at_utc),
            dev_verification_code: challenge.dev_code,
        })
    }

    async fn validate_email_code(
        &self,
        user_uuid: Uuid,
        expected_kind: i32,
        change_token_raw: &str,
        code: &str,
    ) -> Result<Uuid, SecurityMutationError> {
        let Ok(change_token) = Uuid::parse_str(change_token_raw.trim()) else {
            return Err(SecurityMutationError::BadRequest(
                "Некорректный токен подтверждения.",
            ));
        };
        if code.trim().is_empty() {
            return Err(SecurityMutationError::BadRequest(
                "Укажите код подтверждения.",
            ));
        }
        let validation = self
            .verification
            .validate(change_token, code)
            .await
            .map_err(SecurityMutationError::Internal)?;
        if !validation.success() {
            return Err(
                if validation.status == ChallengeValidateStatus::CodeMismatch {
                    SecurityMutationError::BadRequest("Неверный код подтверждения.")
                } else {
                    SecurityMutationError::BadRequest(
                        "Запрос истёк или уже использован. Начните заново.",
                    )
                },
            );
        }
        if validation.kind != Some(expected_kind) {
            let _ = self.verification.cancel(change_token).await;
            return Err(SecurityMutationError::BadRequest(
                "Запрос истёк или уже использован. Начните заново.",
            ));
        }
        let email = self.account_email(user_uuid).await?;
        let target = validation
            .target
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if validation.subject_user_uuid != Some(user_uuid) || target != email {
            return Err(SecurityMutationError::BadRequest(
                "Запрос истёк или уже использован. Начните заново.",
            ));
        }
        Ok(change_token)
    }

    pub async fn list_devices(
        &self,
        user_uuid: Uuid,
        current_session_id: Uuid,
    ) -> Result<Vec<DeviceListItem>, SecurityMutationError> {
        let now = OffsetDateTime::now_utc();
        let current_device = self.session_device_uuid(current_session_id).await?;
        let sessions = self
            .repo
            .list_active_sessions(user_uuid, now)
            .await
            .map_err(Self::internal)?;
        let devices = self
            .repo
            .list_devices(user_uuid)
            .await
            .map_err(Self::internal)?;

        let mut items = Vec::with_capacity(devices.len());
        for device in devices {
            let active = sessions
                .iter()
                .find(|session| session.device_uuid == Some(device.device_uuid));
            let status = if device.blocked_at.is_some() {
                "blocked"
            } else {
                match self.access.is_trusted(user_uuid, device.device_uuid).await {
                    Ok(true) => "trusted",
                    Ok(false) => "untrusted",
                    Err(DeviceAccessError::Internal(error)) => {
                        return Err(SecurityMutationError::Internal(error));
                    }
                    Err(DeviceAccessError::Blocked) => "blocked",
                }
            };
            items.push(DeviceListItem {
                device_uuid: device.device_uuid,
                device_name: device.device_name,
                platform: device.platform,
                status: status.to_string(),
                is_current: current_device == Some(device.device_uuid),
                last_seen_at: format_utc(device.last_seen_at),
                last_active_at: active.map(|session| format_utc(session.last_activity)),
                has_active_session: active.is_some(),
            });
        }
        Ok(items)
    }

    async fn load_device(
        &self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> Result<crate::infrastructure::repo::DeviceRow, SecurityMutationError> {
        self.repo
            .get_device(user_uuid, device_uuid)
            .await
            .map_err(Self::internal)?
            .ok_or(SecurityMutationError::NotFound("Устройство не найдено."))
    }

    pub async fn begin_trust_device(
        &self,
        user_uuid: Uuid,
        session_id: Uuid,
        target_device_uuid: Uuid,
    ) -> Result<EmailChangeBeginResponse, SecurityMutationError> {
        let actor = self.require_trusted_actor(user_uuid, session_id).await?;
        if actor == target_device_uuid {
            return Err(SecurityMutationError::BadRequest("Это текущее устройство."));
        }
        let target = self.load_device(user_uuid, target_device_uuid).await?;
        if target.blocked_at.is_some() {
            return Err(SecurityMutationError::BadRequest(
                "Устройство заблокировано — сначала разблокируйте его.",
            ));
        }
        if self
            .access
            .is_trusted(user_uuid, target_device_uuid)
            .await
            .map_err(|error| match error {
                DeviceAccessError::Blocked => {
                    SecurityMutationError::BadRequest("Устройство заблокировано.")
                }
                DeviceAccessError::Internal(error) => SecurityMutationError::Internal(error),
            })?
        {
            return Err(SecurityMutationError::BadRequest(
                "Устройство уже доверено.",
            ));
        }
        self.begin_email_code(user_uuid, KIND_DEVICE_TRUST).await
    }

    pub async fn confirm_trust_device(
        &self,
        user_uuid: Uuid,
        session_id: Uuid,
        target_device_uuid: Uuid,
        change_token_raw: &str,
        code: &str,
    ) -> Result<(), SecurityMutationError> {
        let actor = self.require_trusted_actor(user_uuid, session_id).await?;
        if actor == target_device_uuid {
            return Err(SecurityMutationError::BadRequest("Это текущее устройство."));
        }
        let target = self.load_device(user_uuid, target_device_uuid).await?;
        if target.blocked_at.is_some() {
            return Err(SecurityMutationError::BadRequest(
                "Устройство заблокировано — сначала разблокируйте его.",
            ));
        }
        let change_token = self
            .validate_email_code(user_uuid, KIND_DEVICE_TRUST, change_token_raw, code)
            .await?;
        self.access
            .grant_trust(user_uuid, target_device_uuid)
            .await
            .map_err(|error| match error {
                DeviceAccessError::Blocked => {
                    SecurityMutationError::BadRequest("Устройство заблокировано.")
                }
                DeviceAccessError::Internal(error) => SecurityMutationError::Internal(error),
            })?;
        let _ = self.verification.cancel(change_token).await;
        Ok(())
    }

    pub async fn block_device(
        &self,
        user_uuid: Uuid,
        session_id: Uuid,
        target_device_uuid: Uuid,
    ) -> Result<u64, SecurityMutationError> {
        let actor = self.require_trusted_actor(user_uuid, session_id).await?;
        if actor == target_device_uuid {
            return Err(SecurityMutationError::BadRequest(
                "Нельзя заблокировать устройство, с которого выполняется действие.",
            ));
        }
        let _ = self.load_device(user_uuid, target_device_uuid).await?;
        let now = OffsetDateTime::now_utc();
        let blocked = self
            .repo
            .block_device(user_uuid, target_device_uuid, now)
            .await
            .map_err(Self::internal)?;
        if !blocked {
            return Err(SecurityMutationError::NotFound("Устройство не найдено."));
        }
        self.access
            .revoke_trust(user_uuid, target_device_uuid)
            .await
            .map_err(|error| match error {
                DeviceAccessError::Blocked => {
                    SecurityMutationError::Forbidden("Действие недоступно.")
                }
                DeviceAccessError::Internal(error) => SecurityMutationError::Internal(error),
            })?;
        let revoked = self
            .repo
            .revoke_sessions_for_device(user_uuid, target_device_uuid, now)
            .await
            .map_err(Self::internal)?;
        Ok(revoked)
    }

    pub async fn begin_unblock_device(
        &self,
        user_uuid: Uuid,
        session_id: Uuid,
        target_device_uuid: Uuid,
    ) -> Result<EmailChangeBeginResponse, SecurityMutationError> {
        let _ = self.require_trusted_actor(user_uuid, session_id).await?;
        let target = self.load_device(user_uuid, target_device_uuid).await?;
        if target.blocked_at.is_none() {
            return Err(SecurityMutationError::BadRequest(
                "Устройство не заблокировано.",
            ));
        }
        self.begin_email_code(user_uuid, KIND_DEVICE_UNBLOCK).await
    }

    pub async fn confirm_unblock_device(
        &self,
        user_uuid: Uuid,
        session_id: Uuid,
        target_device_uuid: Uuid,
        change_token_raw: &str,
        code: &str,
    ) -> Result<(), SecurityMutationError> {
        let _ = self.require_trusted_actor(user_uuid, session_id).await?;
        let target = self.load_device(user_uuid, target_device_uuid).await?;
        if target.blocked_at.is_none() {
            return Err(SecurityMutationError::BadRequest(
                "Устройство не заблокировано.",
            ));
        }
        let change_token = self
            .validate_email_code(user_uuid, KIND_DEVICE_UNBLOCK, change_token_raw, code)
            .await?;
        let found = self
            .repo
            .unblock_device(user_uuid, target_device_uuid)
            .await
            .map_err(Self::internal)?;
        if !found {
            return Err(SecurityMutationError::NotFound("Устройство не найдено."));
        }
        let _ = self.verification.cancel(change_token).await;
        Ok(())
    }

    pub async fn begin_password_change(
        &self,
        user_uuid: Uuid,
        session_id: Uuid,
    ) -> Result<EmailChangeBeginResponse, SecurityMutationError> {
        let _ = self.require_trusted_actor(user_uuid, session_id).await?;
        self.begin_email_code(user_uuid, KIND_PASSWORD_CHANGE_SESSIONS)
            .await
    }

    pub async fn confirm_password_change(
        &self,
        user_uuid: Uuid,
        session_id: Uuid,
        change_token_raw: &str,
        code: &str,
        new_password: &str,
    ) -> Result<u64, SecurityMutationError> {
        let _ = self.require_trusted_actor(user_uuid, session_id).await?;
        // Check the new password before consuming the email code so a typo
        // does not force the user to request a fresh code.
        validate_new_password(new_password).map_err(SecurityMutationError::BadRequest)?;
        let change_token = self
            .validate_email_code(
                user_uuid,
                KIND_PASSWORD_CHANGE_SESSIONS,
                change_token_raw,
                code,
            )
            .await?;

        let password_owned = new_password.to_string();
        let new_hash = tokio::task::spawn_blocking(move || hash_password(&password_owned))
            .await
            .map_err(Self::internal)?;
        let now = OffsetDateTime::now_utc();
        self.repo
            .update_password_hash(user_uuid, &new_hash, now)
            .await
            .map_err(Self::internal)?;
        let revoked = self
            .repo
            .revoke_other_sessions_for_password_except_id(user_uuid, Some(session_id), now)
            .await
            .map_err(Self::internal)?;
        let _ = self.verification.cancel(change_token).await;
        Ok(revoked)
    }
}
