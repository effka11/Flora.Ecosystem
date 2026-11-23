//! Контракты модуля Auth — DTO и trait-порты без бизнес-логики (architecture.md §2.2).

use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone)]
pub struct AccountPublicInfo {
    pub user_uuid: Uuid,
    pub username: String,
    pub phone: String,
    pub email: String,
}

/// Тело `POST /api/auth/login`.
///
/// Wire-форма зафиксирована serde-атрибутами и тестами `flora-auth`; DTO живёт здесь,
/// потому что форма — часть межмодульного контракта (`architecture.md` §2.2, W2a1s).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    #[serde(alias = "Email")]
    pub email: Option<String>,
    #[serde(alias = "Phone")]
    pub phone: Option<String>,
    #[serde(alias = "Password")]
    pub password: Option<String>,
    #[serde(alias = "TwoFactorCode")]
    pub two_factor_code: Option<String>,
}

/// Ответ login/refresh/verify: access + refresh пара и время истечения access-токена.
///
/// Имена полей сохранены при переносе DTO — wire-форма не меняется.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginResponse {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: String,
    pub token_type: String,
    pub requires_profile_completion: bool,
}

/// Тело `POST /api/auth/refresh`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshRequest {
    #[serde(alias = "RefreshToken")]
    pub refresh_token: Option<String>,
}

/// Второй фактор требуется: тело ответа login (HTTP 200, без токенов) до ввода кода.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorChallengeResponse {
    pub requires_two_factor: bool,
    pub error: Option<String>,
}

/// Тело `POST /api/auth/me/2fa/setup` (подтверждение паролем).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorPasswordRequest {
    #[serde(alias = "Password")]
    pub password: Option<String>,
}

/// Тело `POST /api/auth/me/2fa/enable` (подтверждение кодом TOTP).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorCodeRequest {
    #[serde(alias = "Code")]
    pub code: Option<String>,
}

/// Тело `DELETE /api/auth/me/2fa`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisableTwoFactorRequest {
    #[serde(alias = "Password")]
    pub password: Option<String>,
    #[serde(alias = "Code")]
    pub code: Option<String>,
}

/// Ответ `POST /api/auth/me/2fa/setup`: секрет TOTP и `otpauth://`-URI для приложения.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorSetupResponse {
    pub secret: String,
    pub otp_auth_uri: String,
}

/// Порт чтения аккаунта для Users/Content (C# `UserAccounts` AsNoTracking в god-controller).
pub trait AccountDirectory: Send + Sync {
    fn get_public(
        &self,
        user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Option<AccountPublicInfo>, String>>;

    fn find_uuid_by_username(&self, username: &str) -> BoxFuture<'_, Result<Option<Uuid>, String>>;

    /// Пакетное чтение username по uuid (blocklist и т.п.).
    fn usernames_by_uuids(
        &self,
        user_uuids: &[Uuid],
    ) -> BoxFuture<'_, Result<Vec<(Uuid, String)>, String>>;

    fn update_username(&self, user_uuid: Uuid, username: &str)
    -> BoxFuture<'_, Result<(), String>>;

    fn username_taken_by_other(
        &self,
        username: &str,
        user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<bool, String>>;

    /// Reserved-никнеймы Auth (тот же список, что при регистрации).
    fn is_username_reserved(&self, username: &str) -> bool;

    /// Поиск по username (lower contains); исключает `exclude_user_uuid`; ORDER BY username.
    fn search_accounts_by_username_contains(
        &self,
        exclude_user_uuid: Uuid,
        query_lower: &str,
    ) -> BoxFuture<'_, Result<Vec<(Uuid, String)>, String>>;

    /// Активные аккаунты (`status = Active`) — паритет `IAccountReadQueries.ListActiveUserUuidsAsync`.
    fn list_active_user_uuids(&self) -> BoxFuture<'_, Result<Vec<Uuid>, String>>;
}

/// Side-effect после успешного password reset (E2E lock и т.п.).
/// Реализация живёт в product compose (flora-social → Messaging), не в Auth.
pub trait PasswordResetHook: Send + Sync {
    fn after_password_reset(&self, user_uuid: Uuid) -> BoxFuture<'_, Result<(), String>>;
}

/// Порт проверки server-side сессии для JWT middleware продукта.
///
/// Auth владеет таблицей сессий; flora-social знает только контракт и не читает
/// чужую БД напрямую.
///
/// Возвращает стабильный `session_id`, найденный по `jwt_id` (JTI) активной
/// сессии. Middleware кладёт его в `AuthUser`, поэтому logout/revoke-others/
/// password-change оперируют по session id: параллельная ротация JTI (в grace)
/// не может обойти logout и не путает текущую сессию с чужой. `None` — активной
/// сессии с таким JTI нет (401).
pub trait AccessSessionValidator: Send + Sync {
    fn resolve_active_session(
        &self,
        user_uuid: Uuid,
        jwt_id: &str,
    ) -> BoxFuture<'_, Result<Option<Uuid>, String>>;
}
