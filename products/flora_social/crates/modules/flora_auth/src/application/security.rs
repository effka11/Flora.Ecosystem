//! Смена email/phone и 2FA — паритет `AuthAccountSecurityService.cs`.

use std::sync::Arc;

use flora_auth_contracts::TrustedDeviceVerifier;
use flora_verification_contracts::{
    ChallengeValidateStatus, KIND_CHAT_PROTECTION_DISABLE, KIND_CHAT_PROTECTION_ENABLE,
    KIND_EMAIL_CHANGE, KIND_NEW_DEVICE_APPROVAL_DISABLE, KIND_NEW_DEVICE_APPROVAL_ENABLE,
    VerificationChallengePort,
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::http::{EmailChangeBeginResponse, TwoFactorSetupResponse, format_utc};
use crate::infrastructure::password::verify_password;
use crate::infrastructure::repo::AuthRepo;
use crate::infrastructure::totp::{generate_totp_secret, otp_auth_uri, verify_totp};
use crate::infrastructure::totp_at_rest::TotpAtRest;

#[derive(Debug)]
pub enum SecurityMutationError {
    BadRequest(&'static str),
    Conflict(&'static str),
    Forbidden(&'static str),
    NotFound(&'static str),
    Internal(String),
}

pub struct SecurityService {
    repo: Arc<AuthRepo>,
    verification: Arc<dyn VerificationChallengePort>,
    totp: Arc<TotpAtRest>,
    device_trust: Option<Arc<dyn TrustedDeviceVerifier>>,
}

impl SecurityService {
    pub fn new(
        repo: Arc<AuthRepo>,
        verification: Arc<dyn VerificationChallengePort>,
        totp: Arc<TotpAtRest>,
        device_trust: Option<Arc<dyn TrustedDeviceVerifier>>,
    ) -> Self {
        Self {
            repo,
            verification,
            totp,
            device_trust,
        }
    }

    async fn require_trusted_device(
        &self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> Result<(), SecurityMutationError> {
        let Some(verifier) = &self.device_trust else {
            return Err(SecurityMutationError::Internal(
                "trusted device verifier unavailable".to_owned(),
            ));
        };
        match verifier.is_trusted_device(user_uuid, device_uuid).await {
            Ok(true) => Ok(()),
            Ok(false) => Err(SecurityMutationError::Forbidden(
                "Изменение настройки доступно только с доверенного устройства. Если это новое устройство и подтверждение включено, восстановите доступ через email: история сообщений будет потеряна.",
            )),
            Err(error) => Err(SecurityMutationError::Internal(error)),
        }
    }

    pub async fn status(
        &self,
        user_uuid: Uuid,
    ) -> Result<crate::http::SecurityStatusResponse, sqlx::Error> {
        Ok(match self.repo.get_security_status(user_uuid).await? {
            Some(row) => crate::http::SecurityStatusResponse {
                // Two-factor authentication is disabled until the feature is reworked;
                // a stale stored flag must not advertise it.
                two_factor_enabled: false,
                email_verified: row.email_verified,
                phone_verified: row.phone_verified,
                // History/chat protection against untrusted devices is disabled until
                // the feature is reworked; stale stored flags must not advertise it.
                require_new_device_approval: false,
                require_chat_protection_from_untrusted_devices: false,
            },
            None => crate::http::SecurityStatusResponse {
                two_factor_enabled: false,
                email_verified: false,
                phone_verified: false,
                require_new_device_approval: false,
                require_chat_protection_from_untrusted_devices: false,
            },
        })
    }

    async fn chat_protection_enabled(
        &self,
        user_uuid: Uuid,
    ) -> Result<bool, SecurityMutationError> {
        self.repo
            .get_require_chat_protection_from_untrusted_devices(user_uuid)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))
            .map(|value| value.unwrap_or(false))
    }

    pub async fn begin_email_change(
        &self,
        user_uuid: Uuid,
        password: &str,
        new_email: &str,
    ) -> Result<EmailChangeBeginResponse, SecurityMutationError> {
        let email = new_email.trim().to_lowercase();
        if email.is_empty() || !email.contains('@') {
            return Err(SecurityMutationError::BadRequest(
                "Укажите корректный email.",
            ));
        }
        if password.trim().is_empty() {
            return Err(SecurityMutationError::BadRequest("Укажите пароль."));
        }

        let Some(account) = self
            .repo
            .get_security_account(user_uuid)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?
        else {
            return Err(SecurityMutationError::BadRequest("Аккаунт не найден."));
        };

        let password_owned = password.to_string();
        let hash = account.password_hash.clone();
        let ok = tokio::task::spawn_blocking(move || verify_password(&password_owned, &hash))
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?;
        if !ok {
            return Err(SecurityMutationError::BadRequest("Неверный пароль."));
        }

        let current = account.email.as_deref().unwrap_or("").trim().to_lowercase();
        if current == email {
            return Err(SecurityMutationError::BadRequest(
                "Новый email совпадает с текущим.",
            ));
        }

        if self
            .repo
            .email_taken_by_other(&email, user_uuid)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?
        {
            return Err(SecurityMutationError::Conflict(
                "Этот email уже используется.",
            ));
        }

        let challenge = self
            .verification
            .begin(KIND_EMAIL_CHANGE, &email, Some(user_uuid))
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

    pub async fn confirm_email_change(
        &self,
        user_uuid: Uuid,
        change_token_raw: &str,
        code: &str,
    ) -> Result<String, SecurityMutationError> {
        let Ok(change_token) = Uuid::parse_str(change_token_raw.trim()) else {
            return Err(SecurityMutationError::BadRequest(
                "Некорректный токен смены email.",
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
                        "Запрос на смену email истёк. Начните заново.",
                    )
                },
            );
        }

        // The token must belong to the email-change flow: another challenge kind
        // carrying the same subject must not be redeemable here.
        if validation.kind != Some(KIND_EMAIL_CHANGE) {
            let _ = self.verification.cancel(change_token).await;
            return Err(SecurityMutationError::BadRequest(
                "Запрос на смену email истёк. Начните заново.",
            ));
        }

        let Some(target) = validation.target.filter(|t| !t.trim().is_empty()) else {
            return Err(SecurityMutationError::BadRequest(
                "Запрос на смену email истёк. Начните заново.",
            ));
        };
        if validation.subject_user_uuid != Some(user_uuid) {
            return Err(SecurityMutationError::BadRequest(
                "Запрос на смену email истёк. Начните заново.",
            ));
        }

        if self
            .repo
            .get_security_account(user_uuid)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?
            .is_none()
        {
            return Err(SecurityMutationError::BadRequest("Аккаунт не найден."));
        }

        if self
            .repo
            .email_taken_by_other(&target, user_uuid)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?
        {
            return Err(SecurityMutationError::BadRequest(
                "Этот email уже используется.",
            ));
        }

        let now = OffsetDateTime::now_utc();
        self.repo
            .update_account_email(user_uuid, &target, now)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?;

        let _ = self.verification.cancel(change_token).await;
        Ok(target)
    }

    /// Send an email confirmation code for switching new-device approval.
    pub async fn begin_new_device_approval_change(
        &self,
        user_uuid: Uuid,
        device_uuid: Uuid,
        enabled: bool,
    ) -> Result<EmailChangeBeginResponse, SecurityMutationError> {
        let Some(account) = self
            .repo
            .get_security_account(user_uuid)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?
        else {
            return Err(SecurityMutationError::BadRequest("Аккаунт не найден."));
        };
        self.require_trusted_device(user_uuid, device_uuid).await?;
        let email = account.email.as_deref().unwrap_or("").trim().to_lowercase();
        if email.is_empty() {
            return Err(SecurityMutationError::BadRequest(
                "Сначала укажите email в настройках аккаунта.",
            ));
        }
        if self.chat_protection_enabled(user_uuid).await? {
            return Err(SecurityMutationError::BadRequest(
                "Защита чатов от недоверенных устройств включена — настройка защиты истории заблокирована.",
            ));
        }
        let stored = self
            .repo
            .get_require_new_device_approval(user_uuid)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?
            .unwrap_or(false);
        if stored == enabled {
            return Err(SecurityMutationError::BadRequest(
                "Настройка уже в этом состоянии.",
            ));
        }

        let kind = if enabled {
            KIND_NEW_DEVICE_APPROVAL_ENABLE
        } else {
            KIND_NEW_DEVICE_APPROVAL_DISABLE
        };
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

    /// Confirm switching new-device approval after the email code check.
    pub async fn confirm_new_device_approval_change(
        &self,
        user_uuid: Uuid,
        device_uuid: Uuid,
        change_token_raw: &str,
        code: &str,
    ) -> Result<bool, SecurityMutationError> {
        self.require_trusted_device(user_uuid, device_uuid).await?;
        if self.chat_protection_enabled(user_uuid).await? {
            return Err(SecurityMutationError::BadRequest(
                "Защита чатов от недоверенных устройств включена — настройка защиты истории заблокирована.",
            ));
        }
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
                        "Запрос на изменение настройки истёк. Начните заново.",
                    )
                },
            );
        }
        let enabled = match validation.kind {
            Some(KIND_NEW_DEVICE_APPROVAL_ENABLE) => true,
            Some(KIND_NEW_DEVICE_APPROVAL_DISABLE) => false,
            _ => {
                return Err(SecurityMutationError::BadRequest(
                    "Запрос на изменение настройки истёк. Начните заново.",
                ));
            }
        };
        let Some(account) = self
            .repo
            .get_security_account(user_uuid)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?
        else {
            return Err(SecurityMutationError::BadRequest("Аккаунт не найден."));
        };
        let current_email = account.email.as_deref().unwrap_or("").trim().to_lowercase();
        let target = validation
            .target
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if validation.subject_user_uuid != Some(user_uuid)
            || current_email.is_empty()
            || target != current_email
        {
            return Err(SecurityMutationError::BadRequest(
                "Запрос на изменение настройки истёк. Начните заново.",
            ));
        }

        let now = OffsetDateTime::now_utc();
        self.repo
            .set_require_new_device_approval(user_uuid, enabled, now)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?;
        let _ = self.verification.cancel(change_token).await;
        Ok(enabled)
    }

    /// Send an email confirmation code for switching chat protection from untrusted devices.
    pub async fn begin_chat_protection_change(
        &self,
        user_uuid: Uuid,
        device_uuid: Uuid,
        enabled: bool,
    ) -> Result<EmailChangeBeginResponse, SecurityMutationError> {
        let Some(account) = self
            .repo
            .get_security_account(user_uuid)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?
        else {
            return Err(SecurityMutationError::BadRequest("Аккаунт не найден."));
        };
        self.require_trusted_device(user_uuid, device_uuid).await?;
        let email = account.email.as_deref().unwrap_or("").trim().to_lowercase();
        if email.is_empty() {
            return Err(SecurityMutationError::BadRequest(
                "Сначала укажите email в настройках аккаунта.",
            ));
        }
        if self.chat_protection_enabled(user_uuid).await? == enabled {
            return Err(SecurityMutationError::BadRequest(
                "Настройка уже в этом состоянии.",
            ));
        }

        let kind = if enabled {
            KIND_CHAT_PROTECTION_ENABLE
        } else {
            KIND_CHAT_PROTECTION_DISABLE
        };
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

    /// Confirm switching chat protection from untrusted devices after the email code check.
    pub async fn confirm_chat_protection_change(
        &self,
        user_uuid: Uuid,
        device_uuid: Uuid,
        change_token_raw: &str,
        code: &str,
    ) -> Result<bool, SecurityMutationError> {
        self.require_trusted_device(user_uuid, device_uuid).await?;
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
                        "Запрос на изменение настройки истёк. Начните заново.",
                    )
                },
            );
        }
        let enabled = match validation.kind {
            Some(KIND_CHAT_PROTECTION_ENABLE) => true,
            Some(KIND_CHAT_PROTECTION_DISABLE) => false,
            _ => {
                return Err(SecurityMutationError::BadRequest(
                    "Запрос на изменение настройки истёк. Начните заново.",
                ));
            }
        };
        let Some(account) = self
            .repo
            .get_security_account(user_uuid)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?
        else {
            return Err(SecurityMutationError::BadRequest("Аккаунт не найден."));
        };
        let current_email = account.email.as_deref().unwrap_or("").trim().to_lowercase();
        let target = validation
            .target
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if validation.subject_user_uuid != Some(user_uuid)
            || current_email.is_empty()
            || target != current_email
        {
            return Err(SecurityMutationError::BadRequest(
                "Запрос на изменение настройки истёк. Начните заново.",
            ));
        }

        let now = OffsetDateTime::now_utc();
        self.repo
            .set_require_chat_protection_from_untrusted_devices(user_uuid, enabled, now)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?;
        let _ = self.verification.cancel(change_token).await;
        Ok(enabled)
    }

    pub async fn change_phone(
        &self,
        user_uuid: Uuid,
        password: &str,
        phone: &str,
    ) -> Result<(), SecurityMutationError> {
        let normalized = normalize_phone(phone);
        if normalized.is_empty() {
            return Err(SecurityMutationError::BadRequest("Укажите номер телефона."));
        }
        if password.trim().is_empty() {
            return Err(SecurityMutationError::BadRequest("Укажите пароль."));
        }

        let Some(account) = self
            .repo
            .get_security_account(user_uuid)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?
        else {
            return Err(SecurityMutationError::BadRequest("Аккаунт не найден."));
        };

        let password_owned = password.to_string();
        let hash = account.password_hash.clone();
        let ok = tokio::task::spawn_blocking(move || verify_password(&password_owned, &hash))
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?;
        if !ok {
            return Err(SecurityMutationError::BadRequest("Неверный пароль."));
        }

        if account.phone == normalized && account.phone_verified {
            return Err(SecurityMutationError::BadRequest(
                "Новый номер совпадает с текущим.",
            ));
        }

        if self
            .repo
            .phone_taken_by_other(&normalized, user_uuid)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?
        {
            return Err(SecurityMutationError::BadRequest(
                "Этот номер уже используется.",
            ));
        }

        let now = OffsetDateTime::now_utc();
        self.repo
            .update_account_phone(user_uuid, &normalized, now)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?;
        Ok(())
    }

    pub async fn begin_two_factor_setup(
        &self,
        user_uuid: Uuid,
        password: &str,
    ) -> Result<TwoFactorSetupResponse, SecurityMutationError> {
        if password.trim().is_empty() {
            return Err(SecurityMutationError::BadRequest("Укажите пароль."));
        }

        let Some(account) = self
            .repo
            .get_security_account(user_uuid)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?
        else {
            return Err(SecurityMutationError::BadRequest("Аккаунт не найден."));
        };

        let password_owned = password.to_string();
        let hash = account.password_hash.clone();
        let ok = tokio::task::spawn_blocking(move || verify_password(&password_owned, &hash))
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?;
        if !ok {
            return Err(SecurityMutationError::BadRequest("Неверный пароль."));
        }
        if account.two_factor_enabled {
            return Err(SecurityMutationError::BadRequest(
                "2FA уже включена. Сначала отключите её.",
            ));
        }

        let secret = generate_totp_secret();
        let now = OffsetDateTime::now_utc();
        self.repo
            .set_two_factor_secret(user_uuid, &self.totp.seal(user_uuid, &secret), now)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?;

        let account_label = account
            .email
            .filter(|s| !s.is_empty())
            .unwrap_or(account.username);
        Ok(TwoFactorSetupResponse {
            secret: secret.clone(),
            otp_auth_uri: otp_auth_uri(&secret, &account_label),
        })
    }

    pub async fn enable_two_factor(
        &self,
        user_uuid: Uuid,
        code: &str,
    ) -> Result<(), SecurityMutationError> {
        if code.trim().is_empty() {
            return Err(SecurityMutationError::BadRequest(
                "Укажите код из приложения.",
            ));
        }

        let Some(account) = self
            .repo
            .get_security_account(user_uuid)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?
        else {
            return Err(SecurityMutationError::BadRequest("Аккаунт не найден."));
        };

        let Some(secret) = account.two_factor_secret.filter(|s| !s.trim().is_empty()) else {
            return Err(SecurityMutationError::BadRequest(
                "Сначала начните настройку 2FA.",
            ));
        };
        if account.two_factor_enabled {
            return Err(SecurityMutationError::BadRequest("2FA уже включена."));
        }

        // Ошибка unseal — 5xx, не «Неверный код»: ключ недоступен, а не код.
        let secret = self
            .totp
            .open(user_uuid, &secret)
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?;
        let code_owned = code.to_string();
        let ok = tokio::task::spawn_blocking(move || verify_totp(Some(&secret), &code_owned))
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?;
        if !ok {
            return Err(SecurityMutationError::BadRequest(
                "Неверный код из приложения.",
            ));
        }

        let now = OffsetDateTime::now_utc();
        self.repo
            .enable_two_factor(user_uuid, now)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?;
        Ok(())
    }

    pub async fn disable_two_factor(
        &self,
        user_uuid: Uuid,
        password: &str,
        code: &str,
    ) -> Result<(), SecurityMutationError> {
        if password.trim().is_empty() {
            return Err(SecurityMutationError::BadRequest("Укажите пароль."));
        }
        if code.trim().is_empty() {
            return Err(SecurityMutationError::BadRequest(
                "Укажите код из приложения.",
            ));
        }

        let Some(account) = self
            .repo
            .get_security_account(user_uuid)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?
        else {
            return Err(SecurityMutationError::BadRequest("Аккаунт не найден."));
        };

        let Some(secret) = account.two_factor_secret.filter(|s| !s.trim().is_empty()) else {
            return Err(SecurityMutationError::BadRequest("2FA не включена."));
        };
        if !account.two_factor_enabled {
            return Err(SecurityMutationError::BadRequest("2FA не включена."));
        }

        let password_owned = password.to_string();
        let hash = account.password_hash.clone();
        let ok = tokio::task::spawn_blocking(move || verify_password(&password_owned, &hash))
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?;
        if !ok {
            return Err(SecurityMutationError::BadRequest("Неверный пароль."));
        }

        let code_owned = code.to_string();
        let secret = self
            .totp
            .open(user_uuid, &secret)
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?;
        let ok = tokio::task::spawn_blocking(move || verify_totp(Some(&secret), &code_owned))
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?;
        if !ok {
            return Err(SecurityMutationError::BadRequest(
                "Неверный код из приложения.",
            ));
        }

        let now = OffsetDateTime::now_utc();
        self.repo
            .disable_two_factor(user_uuid, now)
            .await
            .map_err(|e| SecurityMutationError::Internal(e.to_string()))?;
        Ok(())
    }
}

/// Паритет `NormalizePhone` в AuthAccountSecurityService.
pub fn normalize_phone(raw: &str) -> String {
    if raw.trim().is_empty() {
        return String::new();
    }
    let mut digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return String::new();
    }
    if digits.starts_with('8') && digits.len() == 11 {
        digits = format!("7{}", &digits[1..]);
    }
    if digits.len() == 10 {
        digits = format!("7{digits}");
    }
    if digits.len() > 20 {
        digits.truncate(20);
    }
    digits
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    use flora_verification_contracts::{
        BoxFuture, ChallengeBeginResult, ChallengeValidateResult, ChallengeValidateStatus,
        KIND_EMAIL_PASSWORD_RESET,
    };
    use sqlx::PgPool;

    struct StubVerification {
        validation: ChallengeValidateResult,
        cancelled: Arc<AtomicBool>,
    }

    impl VerificationChallengePort for StubVerification {
        fn begin(
            &self,
            _kind: i32,
            _target: &str,
            _subject_user_uuid: Option<Uuid>,
        ) -> BoxFuture<'_, Result<ChallengeBeginResult, String>> {
            Box::pin(async { Err("begin is not used in this test".into()) })
        }

        fn validate(
            &self,
            _token: Uuid,
            _code_plain: &str,
        ) -> BoxFuture<'_, Result<ChallengeValidateResult, String>> {
            let validation = self.validation.clone();
            Box::pin(async move { Ok(validation) })
        }

        fn cancel(&self, _token: Uuid) -> BoxFuture<'_, Result<(), String>> {
            self.cancelled.store(true, Ordering::SeqCst);
            Box::pin(async { Ok(()) })
        }
    }

    fn service_with_validation(
        validation: ChallengeValidateResult,
        cancelled: Arc<AtomicBool>,
    ) -> SecurityService {
        // The kind check runs before any repository call, so a lazy
        // unreachable pool is enough and the test needs no database.
        let pool = PgPool::connect_lazy("postgres://unused@127.0.0.1:1/unused")
            .expect("valid lazy PostgreSQL URL");
        SecurityService::new(
            Arc::new(AuthRepo::new(pool)),
            Arc::new(StubVerification {
                validation,
                cancelled,
            }),
            Arc::new(TotpAtRest::plain()),
            None,
        )
    }

    #[tokio::test]
    async fn confirm_email_change_rejects_a_foreign_challenge_kind() {
        let user_uuid = Uuid::from_u128(0x1234);
        let change_token = Uuid::from_u128(0x5678);
        let cancelled = Arc::new(AtomicBool::new(false));
        let service = service_with_validation(
            ChallengeValidateResult {
                status: ChallengeValidateStatus::Success,
                kind: Some(KIND_EMAIL_PASSWORD_RESET),
                target: Some("new@example.com".into()),
                subject_user_uuid: Some(user_uuid),
            },
            Arc::clone(&cancelled),
        );

        let error = service
            .confirm_email_change(user_uuid, &change_token.to_string(), "123456")
            .await
            .expect_err("foreign kind must be rejected");
        assert!(matches!(
            error,
            SecurityMutationError::BadRequest("Запрос на смену email истёк. Начните заново.")
        ));
        assert!(
            cancelled.load(Ordering::SeqCst),
            "foreign challenge must be cancelled"
        );
    }

    #[test]
    fn normalize_phone_ru_mobile() {
        assert_eq!(normalize_phone("+7 (900) 123-45-67"), "79001234567");
        assert_eq!(normalize_phone("89001234567"), "79001234567");
        assert_eq!(normalize_phone("9001234567"), "79001234567");
    }
}
