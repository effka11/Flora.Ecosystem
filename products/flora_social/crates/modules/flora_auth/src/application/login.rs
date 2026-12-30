use std::sync::Arc;

use flora_users_contracts::UserProfileReadQueries;
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::application::refresh::REFRESH_BINDING_UNAVAILABLE;
use crate::application::refresh_binding::{RefreshBindingError, RefreshBindingStore};
use crate::application::two_factor::{SecondFactorOutcome, check_second_factor};
use crate::http::{LoginResponse, format_utc};
use crate::infrastructure::jwt::{
    AccessTokenClaims, JwtOptions, dpop_token_type, issue_access_token_with_cnf,
};
use crate::infrastructure::password::verify_password;
use crate::infrastructure::repo::AuthRepo;
use crate::infrastructure::tokens::{
    generate_csrf_token, generate_hmac_key, generate_jwt_id, generate_refresh_token,
};
use crate::infrastructure::totp_at_rest::TotpAtRest;

const MAX_LOGIN_FAILURES: u8 = 5;
const LOCKOUT_MINUTES: i64 = 15;
/// Валидный Argon2id-хеш для выравнивания стоимости входа с неизвестным identifier.
/// Значение публичное и не соответствует реальному аккаунту.
const DUMMY_PASSWORD_HASH: &str =
    "8OHSw7Sllod4aVpLPC0eD0W2OWZGOzFd9mmPwRicJvM8XHz2Y/DIKgTVA6aqL/Hc";

pub struct SessionHints {
    pub ip: String,
    pub agent_hash: String,
    pub device_uuid: Option<Uuid>,
    pub device_name: Option<String>,
    pub platform: Option<String>,
}

#[derive(Debug)]
pub enum LoginError {
    BadRequest(&'static str),
    Unauthorized(String),
    Internal(String),
    /// DPoP-привязка не может быть зафиксирована (fail closed) — 503, retryable.
    Unavailable(&'static str),
    /// The device was blocked from another trusted device.
    DeviceBlocked,
    /// The password matched but the account needs a TOTP code before tokens
    /// are issued; the HTTP layer answers with the two-factor challenge.
    TwoFactorRequired,
    /// The supplied TOTP code did not match an enabled account.
    InvalidTwoFactorCode,
}

pub struct LoginService {
    repo: Arc<AuthRepo>,
    jwt: JwtOptions,
    profiles: Arc<dyn UserProfileReadQueries>,
    /// Привязка refresh-семейства к `jkt` (P7-1): общий стор с refresh-сервисом.
    binding: Arc<RefreshBindingStore>,
    device_access: Option<Arc<crate::application::device_access::DeviceAccessService>>,
    /// Key ring used to unseal stored TOTP secrets for enabled accounts.
    totp: Arc<TotpAtRest>,
}

impl LoginService {
    pub fn new(
        repo: Arc<AuthRepo>,
        jwt: JwtOptions,
        profiles: Arc<dyn UserProfileReadQueries>,
        binding: Arc<RefreshBindingStore>,
        totp: Arc<TotpAtRest>,
    ) -> Self {
        Self {
            repo,
            jwt,
            profiles,
            binding,
            device_access: None,
            totp,
        }
    }

    #[must_use]
    pub fn with_device_access(
        mut self,
        device_access: Option<Arc<crate::application::device_access::DeviceAccessService>>,
    ) -> Self {
        self.device_access = device_access;
        self
    }

    /// Зафиксировать привязку семейства при DPoP-выдаче.
    ///
    /// Без этого украденный refresh можно было бы погасить без proof до первой
    /// proof-bearing ротации (`token_lifecycle.md` §3/§4).
    fn bind_family(
        &self,
        session_id: Uuid,
        dpop_jkt: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<(), LoginError> {
        let Some(jkt) = dpop_jkt else {
            return Ok(());
        };
        self.binding
            .verify_or_bind(session_id, Some(jkt), now.unix_timestamp())
            .map_err(|error| match error {
                // Свежий `session_id` не может быть уже связан: это внутренняя ошибка.
                RefreshBindingError::Mismatch => {
                    LoginError::Internal("refresh binding rejected for a fresh session".into())
                }
                RefreshBindingError::Unavailable => {
                    LoginError::Unavailable(REFRESH_BINDING_UNAVAILABLE)
                }
            })
    }

    /// Вход без DPoP-привязки (прежнее поведение web/shell-пути).
    pub async fn login(
        &self,
        email: Option<&str>,
        phone: Option<&str>,
        password: &str,
        two_factor_code: Option<&str>,
        hints: SessionHints,
    ) -> Result<LoginResponse, LoginError> {
        self.login_with_dpop(email, phone, password, two_factor_code, hints, None)
            .await
    }

    /// Вход. `dpop_jkt` — `Some` только когда native listener уже проверил
    /// token-endpoint proof (RFC 9449 §5): тогда access-токен получает `cnf.jkt`
    /// и ответ возвращает `token_type: "DPoP"`.
    ///
    /// Accounts with two-factor authentication enabled must present a valid
    /// TOTP code (the shell and native clients send it in `twoFactorCode`); a
    /// missing or wrong code never issues tokens.
    pub async fn login_with_dpop(
        &self,
        email: Option<&str>,
        phone: Option<&str>,
        password: &str,
        two_factor_code: Option<&str>,
        hints: SessionHints,
        dpop_jkt: Option<&str>,
    ) -> Result<LoginResponse, LoginError> {
        if password.trim().is_empty() {
            return Err(LoginError::BadRequest("Пароль обязателен."));
        }
        let identifier = resolve_identifier(email, phone);
        if identifier.is_empty() {
            return Err(LoginError::BadRequest("Укажите email."));
        }

        let now = OffsetDateTime::now_utc();
        let _ = self
            .repo
            .cleanup_expired_pending(now)
            .await
            .map_err(|e| LoginError::Internal(e.to_string()))?;

        let user = self
            .repo
            .find_active_account_by_identifier(&identifier)
            .await
            .map_err(|e| LoginError::Internal(e.to_string()))?;

        let Some(user) = user else {
            let password_owned = password.to_string();
            tokio::task::spawn_blocking(move || {
                verify_password(&password_owned, DUMMY_PASSWORD_HASH)
            })
            .await
            .map_err(|e| LoginError::Internal(e.to_string()))?;
            return Err(LoginError::Unauthorized(
                "Неверный email или пароль.".into(),
            ));
        };

        let security = self
            .repo
            .get_security_log(user.user_uuid)
            .await
            .map_err(|e| LoginError::Internal(e.to_string()))?;

        if let Some(ref sec) = security
            && let Some(locked) = sec.login_locked_until
            && locked > now
        {
            return Err(LoginError::Unauthorized(
                "Слишком много неудачных попыток входа. Повторите попытку позже.".into(),
            ));
        }

        let password_hash = user.password_hash.clone();
        let password_owned = password.to_string();
        let ok =
            tokio::task::spawn_blocking(move || verify_password(&password_owned, &password_hash))
                .await
                .map_err(|e| LoginError::Internal(e.to_string()))?;

        if !ok {
            self.register_failure(user.user_uuid, now).await?;
            return Err(LoginError::Unauthorized(
                "Неверный email или пароль.".into(),
            ));
        }

        match check_second_factor(
            &self.totp,
            user.user_uuid,
            user.two_factor_enabled,
            user.two_factor_secret.as_deref(),
            two_factor_code,
        ) {
            SecondFactorOutcome::NotEnabled | SecondFactorOutcome::Verified => {}
            SecondFactorOutcome::Required => return Err(LoginError::TwoFactorRequired),
            SecondFactorOutcome::Invalid => {
                self.register_failure(user.user_uuid, now).await?;
                return Err(LoginError::InvalidTwoFactorCode);
            }
            SecondFactorOutcome::Misconfigured => {
                return Err(LoginError::Internal(
                    "two-factor secret is unavailable for an enabled account".into(),
                ));
            }
        }

        let jwt_id = generate_jwt_id();
        let session_id = Uuid::now_v7();
        let registered_device = match &self.device_access {
            Some(access) => match access
                .register_login_device(user.user_uuid, &hints, now)
                .await
            {
                Ok(device) => device,
                Err(crate::application::device_access::DeviceAccessError::Blocked) => {
                    return Err(LoginError::DeviceBlocked);
                }
                Err(crate::application::device_access::DeviceAccessError::Internal(error)) => {
                    return Err(LoginError::Internal(error));
                }
            },
            None => None,
        };
        // Привязка создаётся до записи сессии: неудача не оставляет сессию,
        // чей refresh можно погасить без proof.
        self.bind_family(session_id, dpop_jkt, now)?;
        let refresh_token = generate_refresh_token(session_id, self.jwt.secret.as_bytes());
        let access_expires = now + Duration::minutes(self.jwt.access_token_minutes);
        let refresh_expires = now + Duration::days(self.jwt.refresh_token_days);
        let csrf = generate_csrf_token();
        let hmac_key = generate_hmac_key();

        self.repo
            .insert_session_with_device(
                session_id,
                user.user_uuid,
                &hints.agent_hash,
                &hints.ip,
                refresh_expires,
                now,
                &jwt_id,
                &refresh_token,
                &csrf,
                &hmac_key,
                registered_device.as_ref().map(|device| device.device_uuid),
                registered_device
                    .as_ref()
                    .map(|device| device.device_name.as_str()),
                registered_device
                    .as_ref()
                    .and_then(|device| device.platform.as_deref()),
            )
            .await
            .map_err(|e| LoginError::Internal(e.to_string()))?;

        self.repo
            .touch_account_last_login(user.user_uuid, now)
            .await
            .map_err(|e| LoginError::Internal(e.to_string()))?;

        if security.is_some() {
            self.repo
                .clear_login_failures_on_success(user.user_uuid, now)
                .await
                .map_err(|e| LoginError::Internal(e.to_string()))?;
        }

        let token_identifier = user
            .email
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| user.phone.clone());

        let access_token = issue_access_token_with_cnf(
            &self.jwt,
            &AccessTokenClaims {
                sub: user.user_uuid.to_string(),
                email: token_identifier,
                jti: jwt_id,
                expires_at: access_expires.unix_timestamp(),
            },
            dpop_jkt,
        );

        let requires_profile = self
            .profiles
            .requires_profile_completion(user.user_uuid)
            .await
            .map_err(LoginError::Internal)?;

        Ok(LoginResponse {
            access_token,
            refresh_token,
            expires_at: format_utc(access_expires),
            token_type: dpop_token_type(dpop_jkt.is_some()).into(),
            requires_profile_completion: requires_profile,
        })
    }

    async fn register_failure(
        &self,
        user_uuid: Uuid,
        now: OffsetDateTime,
    ) -> Result<(), LoginError> {
        self.repo
            .record_login_failure(
                user_uuid,
                now,
                i16::from(MAX_LOGIN_FAILURES),
                now + Duration::minutes(LOCKOUT_MINUTES),
            )
            .await
            .map_err(|e| LoginError::Internal(e.to_string()))
    }
}

/// Паритет `ResolveIdentifier`: email trimmed+lower, иначе phone trimmed.
pub fn resolve_identifier(email: Option<&str>, phone: Option<&str>) -> String {
    let normalized_email = email.unwrap_or("").trim().to_lowercase();
    if !normalized_email.is_empty() {
        return normalized_email;
    }
    phone.unwrap_or("").trim().to_string()
}

/// Паритет `GetRequestContext` agent hash: Base64(SHA256(User-Agent)), ≤64.
pub fn agent_hash_from_user_agent(user_agent: &str) -> String {
    let digest = Sha256::digest(user_agent.as_bytes());
    let mut hash = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, digest);
    if hash.len() > 64 {
        hash.truncate(64);
    }
    hash
}

pub fn clamp_ip(ip: &str) -> String {
    let mut s = if ip.is_empty() {
        "unknown".into()
    } else {
        ip.to_string()
    };
    if s.len() > 45 {
        s.truncate(45);
    }
    s
}
