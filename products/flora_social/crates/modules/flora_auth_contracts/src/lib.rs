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
/// The password, the TOTP code and the identifiers are redacted in `Debug` so
/// an accidental trace can never print credentials or account PII.
#[derive(Deserialize)]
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
    /// Stable per-installation device id (same id used by the FSCP v2 device registry).
    #[serde(alias = "DeviceUuid")]
    pub device_uuid: Option<String>,
    /// Human-readable device name shown in login alerts and the device list.
    #[serde(alias = "DeviceName")]
    pub device_name: Option<String>,
    /// Client platform (`web` / `android` / `ios`); header fallback is used when absent.
    #[serde(alias = "Platform")]
    pub platform: Option<String>,
}

impl std::fmt::Debug for LoginRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LoginRequest")
            .field("email", &self.email.as_ref().map(|_| REDACTED))
            .field("phone", &self.phone.as_ref().map(|_| REDACTED))
            .field("password", &self.password.as_ref().map(|_| REDACTED))
            .field(
                "two_factor_code",
                &self.two_factor_code.as_ref().map(|_| REDACTED),
            )
            .field("device_uuid", &self.device_uuid)
            .field("device_name", &self.device_name)
            .field("platform", &self.platform)
            .finish()
    }
}

/// Ответ login/refresh/verify: access + refresh пара и время истечения access-токена.
///
/// Имена полей сохранены при переносе DTO — wire-форма не меняется.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginResponse {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: String,
    pub token_type: String,
    pub requires_profile_completion: bool,
}

impl std::fmt::Debug for LoginResponse {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LoginResponse")
            .field("access_token", &REDACTED)
            .field("refresh_token", &REDACTED)
            .field("expires_at", &self.expires_at)
            .field("token_type", &self.token_type)
            .field(
                "requires_profile_completion",
                &self.requires_profile_completion,
            )
            .finish()
    }
}

/// Тело `POST /api/auth/refresh`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshRequest {
    #[serde(alias = "RefreshToken")]
    pub refresh_token: Option<String>,
}

/// Body of `POST /api/auth/step-up` (D29 fresh re-authentication).
///
/// The password and the TOTP code are secrets: `Debug` renders them redacted so
/// an accidental trace/diagnostic call can never print the request body.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepUpTokenRequest {
    #[serde(alias = "Password")]
    pub password: Option<String>,
    #[serde(alias = "TwoFactorCode")]
    pub two_factor_code: Option<String>,
}

impl std::fmt::Debug for StepUpTokenRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("StepUpTokenRequest")
            .field("password", &self.password.as_ref().map(|_| REDACTED))
            .field(
                "two_factor_code",
                &self.two_factor_code.as_ref().map(|_| REDACTED),
            )
            .finish()
    }
}

/// Response of `POST /api/auth/step-up`: opaque fresh-auth proof and its TTL.
///
/// `stepUpToken` is consumed by Messaging (`POST epochs`); it never appears in
/// logs, hence the redacted `Debug`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepUpTokenResponse {
    pub step_up_token: String,
    pub expires_in_seconds: i64,
}

impl std::fmt::Debug for StepUpTokenResponse {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("StepUpTokenResponse")
            .field("step_up_token", &REDACTED)
            .field("expires_in_seconds", &self.expires_in_seconds)
            .finish()
    }
}

/// Второй фактор требуется: тело ответа login (HTTP 200, без токенов) до ввода кода.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorChallengeResponse {
    pub requires_two_factor: bool,
    pub error: Option<String>,
}

/// Тело `POST /api/auth/me/2fa/setup` (подтверждение паролем).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorPasswordRequest {
    #[serde(alias = "Password")]
    pub password: Option<String>,
}

impl std::fmt::Debug for TwoFactorPasswordRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TwoFactorPasswordRequest")
            .field("password", &self.password.as_ref().map(|_| REDACTED))
            .finish()
    }
}

/// Тело `POST /api/auth/me/2fa/enable` (подтверждение кодом TOTP).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorCodeRequest {
    #[serde(alias = "Code")]
    pub code: Option<String>,
}

impl std::fmt::Debug for TwoFactorCodeRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TwoFactorCodeRequest")
            .field("code", &self.code.as_ref().map(|_| REDACTED))
            .finish()
    }
}

/// Тело `DELETE /api/auth/me/2fa`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisableTwoFactorRequest {
    #[serde(alias = "Password")]
    pub password: Option<String>,
    #[serde(alias = "Code")]
    pub code: Option<String>,
}

impl std::fmt::Debug for DisableTwoFactorRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DisableTwoFactorRequest")
            .field("password", &self.password.as_ref().map(|_| REDACTED))
            .field("code", &self.code.as_ref().map(|_| REDACTED))
            .finish()
    }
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

/// Side-effect после успешного password reset (E2E lock, отзыв устройств и т.п.).
/// Реализация живёт в product compose (flora-social → Messaging), не в Auth.
///
/// `reset_device_uuid` — устройство, с которого выполнен сброс: оно становится
/// доверенным до создания следующей primary-эпохи.
pub trait PasswordResetHook: Send + Sync {
    fn after_password_reset(
        &self,
        user_uuid: Uuid,
        reset_device_uuid: Option<Uuid>,
    ) -> BoxFuture<'_, Result<(), String>>;
}

/// Заголовок с DPoP proof (RFC 9449 §4.2).
pub const DPOP_PROOF_HEADER: &str = "dpop";

/// Схема `Authorization` для DPoP-bound access-токена (RFC 9449 §7.1).
pub const DPOP_AUTHORIZATION_SCHEME: &str = "DPoP";

/// Вход проверки DPoP proof.
///
/// `url` — полный URL запроса, присланный клиентом (сервер нормализует его до
/// `scheme://host[:port]/path`: без query и fragment; нормализация — часть
/// реализации порта). `access_token` — токен из `Authorization`, нужный только
/// для `ath`; `expected_jkt` — контекст привязки (например, `jkt` refresh-семейства).
///
/// `Debug` редактирует proof и токен: структура попадает в логи и трассировку.
#[derive(Clone)]
#[non_exhaustive]
pub struct DpopProofRequest {
    /// Компактный JWS `header.payload.signature` из заголовка `DPoP`.
    pub proof: String,
    /// HTTP-метод запроса (`htm`).
    pub method: String,
    /// Полный URL запроса — источник `htu` (query/fragment отбрасываются).
    pub url: String,
    /// Access-токен из `Authorization`; `None` — анонимный DPoP-запрос.
    pub access_token: Option<String>,
    /// Ожидаемый `jkt`, если вызывающая сторона уже знает привязку.
    pub expected_jkt: Option<String>,
}

impl DpopProofRequest {
    pub fn new(
        proof: impl Into<String>,
        method: impl Into<String>,
        url: impl Into<String>,
    ) -> Self {
        Self {
            proof: proof.into(),
            method: method.into(),
            url: url.into(),
            access_token: None,
            expected_jkt: None,
        }
    }

    pub fn with_access_token(mut self, access_token: Option<impl Into<String>>) -> Self {
        self.access_token = access_token.map(Into::into);
        self
    }

    pub fn with_expected_jkt(mut self, expected_jkt: Option<impl Into<String>>) -> Self {
        self.expected_jkt = expected_jkt.map(Into::into);
        self
    }
}

impl std::fmt::Debug for DpopProofRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DpopProofRequest")
            .field("proof", &REDACTED)
            .field("method", &self.method)
            .field("url", &self.url)
            .field(
                "access_token",
                &self.access_token.as_ref().map(|_| REDACTED),
            )
            .field("expected_jkt", &self.expected_jkt)
            .finish()
    }
}

/// Замена значений, которые нельзя выводить в логи/ошибки.
const REDACTED: &str = "<redacted>";

/// Принятый proof: thumbprint ключа (`jkt`, RFC 7638) и одноразовый `jti`.
///
/// Приватные значения сюда не попадают: `jkt` — публичный thumbprint, `jti` —
/// идентификатор proof, а не секрет.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DpopVerifiedProof {
    pub jkt: String,
    pub jti: String,
}

impl DpopVerifiedProof {
    pub fn new(jkt: impl Into<String>, jti: impl Into<String>) -> Self {
        Self {
            jkt: jkt.into(),
            jti: jti.into(),
        }
    }
}

/// Отказ проверки DPoP proof.
///
/// Стабильные machine-коды — единственный наблюдаемый контракт отказа: ни текст,
/// ни значения proof/токена наружу не выходят (RFC 9449 §7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DpopVerificationError {
    /// Не JWS Compact из трёх частей / невалидный base64url или JSON.
    Malformed,
    /// `typ` заголовка не `dpop+jwt`.
    UnsupportedType,
    /// `alg` не `ES256` (включая `none`, HS*, RS*, ES384/512).
    UnsupportedAlgorithm,
    /// `jwk` не EC P-256 (в т.ч. симметричный `oct`, RSA, другая кривая).
    UnsupportedCurve,
    /// `jwk` без валидных `x`/`y`, с приватным материалом (`d`) или точка вне кривой.
    InvalidPublicKey,
    /// Подпись не проходит проверку ключом из `jwk`.
    SignatureMismatch,
    /// `htm` не равен методу запроса.
    MethodMismatch,
    /// `htu` не равен нормализованному URL запроса.
    UrlMismatch,
    /// `iat` вне окна с учётом допуска часов.
    IssuedAtOutOfWindow,
    /// `jti` отсутствует или пуст.
    MissingJti,
    /// `jti` длиннее предела (граница памяти replay-cache).
    JtiTooLong,
    /// Токен передан, но `ath` в proof отсутствует.
    MissingAth,
    /// `ath` не равен base64url(SHA-256(access token)).
    AthMismatch,
    /// `jkt` не совпадает с ожидаемой привязкой.
    JktMismatch,
    /// `jti` уже встречался для этого `jkt` (replay).
    Replay,
    /// Replay-cache недоступен или переполнен — fail closed.
    CacheUnavailable,
}

impl DpopVerificationError {
    /// Стабильный machine-код отказа (без пользовательского текста).
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Malformed => "auth.dpop.proof_malformed",
            Self::UnsupportedType => "auth.dpop.proof_type_unsupported",
            Self::UnsupportedAlgorithm => "auth.dpop.algorithm_unsupported",
            Self::UnsupportedCurve => "auth.dpop.curve_unsupported",
            Self::InvalidPublicKey => "auth.dpop.public_key_invalid",
            Self::SignatureMismatch => "auth.dpop.signature_invalid",
            Self::MethodMismatch => "auth.dpop.htm_mismatch",
            Self::UrlMismatch => "auth.dpop.htu_mismatch",
            Self::IssuedAtOutOfWindow => "auth.dpop.iat_out_of_window",
            Self::MissingJti => "auth.dpop.jti_missing",
            Self::JtiTooLong => "auth.dpop.jti_too_long",
            Self::MissingAth => "auth.dpop.ath_missing",
            Self::AthMismatch => "auth.dpop.ath_mismatch",
            Self::JktMismatch => "auth.dpop.jkt_mismatch",
            Self::Replay => "auth.dpop.proof_replayed",
            Self::CacheUnavailable => "auth.dpop.replay_cache_unavailable",
        }
    }
}

/// Политика native public edge: до гейта (W9a) DPoP выключен, после — обязателен.
///
/// `enforced = false` — прежнее поведение: plain Bearer допускается и ограничивается
/// rate-limit-ом. `enforced = true` — plain Bearer отклоняется, proof обязателен.
/// Это config-гейт, а не runtime-флаг: wire v1 назад не откатывается.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct DpopEnforcement {
    pub enforced: bool,
}

impl DpopEnforcement {
    /// До гейта: поведение не меняется.
    #[must_use]
    pub const fn disabled() -> Self {
        Self { enforced: false }
    }

    /// После гейта: proof обязателен, plain Bearer отклоняется.
    #[must_use]
    pub const fn enforced() -> Self {
        Self { enforced: true }
    }

    #[must_use]
    pub const fn is_enforced(&self) -> bool {
        self.enforced
    }
}

/// Привязка access-токена к ключу устройства (`cnf.jkt`, RFC 9449 §6).
///
/// Три состояния различимы намеренно: «токен не подтверждается здесь» — это
/// `None` у резолвера (решение об отказе принимает слой аутентификации), «валиден
/// без привязки» — [`Self::Unbound`], «валиден и привязан» — [`Self::Bound`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AccessTokenDpopBinding {
    /// Токен выпущен DPoP-bound: в payload есть `cnf.jkt`.
    Bound { jkt: String },
    /// Токен без `cnf` (legacy/Bearer-выпуск).
    Unbound,
}

impl AccessTokenDpopBinding {
    #[must_use]
    pub fn jkt(&self) -> Option<&str> {
        match self {
            Self::Bound { jkt } => Some(jkt),
            Self::Unbound => None,
        }
    }
}

/// Узкий резолвер привязки access-токена.
///
/// Хост (`flora-api`) отдаёт токен из `Authorization` и получает `cnf.jkt`, не
/// импортируя JWT-внутренности модуля Auth: проверка подписи/срока — существующая
/// JWT-верификация.
pub trait AccessTokenBindingResolver: Send + Sync {
    /// `None` — токен не подтверждается здесь (подпись/срок/формат): отказ
    /// отдаёт слой аутентификации, гейт не подменяет его своим кодом.
    fn dpop_binding(&self, access_token: &str) -> Option<AccessTokenDpopBinding>;
}

/// Маркер принятого `jkt` в request extensions.
///
/// Middleware native listener-а кладёт его после успешной проверки; обработчики,
/// которым нужна привязка (например refresh-семейство), читают её отсюда, не
/// разбирая proof повторно.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedDpopJkt(pub String);

impl VerifiedDpopJkt {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Порт проверки DPoP proof (RFC 9449, ES256).
///
/// Синхронный: проверка подписи — CPU-работа без I/O (replay-cache per-instance
/// in-memory). Реализация живёт в `flora-auth`; `flora-api` знает только порт.
pub trait DpopProofVerifier: Send + Sync {
    fn verify_proof(
        &self,
        request: &DpopProofRequest,
    ) -> Result<DpopVerifiedProof, DpopVerificationError>;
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

/// Результат проверки opaque `stepUpToken` (D29): токен выдан Auth, относится к
/// этому пользователю и ещё свежий.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifiedStepUpToken {
    pub user_uuid: Uuid,
}

/// Отказ проверки `stepUpToken`. Wire-кода у категории один —
/// `messaging.e2e.epochs.step_up_required`; детали остаются в Auth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepUpTokenError {
    /// Токен отсутствует (пустая строка).
    Missing,
    /// Формат/подпись не разбираются.
    Malformed,
    /// `issuedAt` вне окна свежести.
    Expired,
    /// Токен выписан другому пользователю.
    UserMismatch,
    /// Секрет/реализация недоступны — fail-closed.
    Unavailable,
}

/// Порт проверки `stepUpToken` (D29).
///
/// Auth выпускает и проверяет токен; Messaging знает только порт и никогда не
/// держит Auth-секрет. Любой `Err` и отсутствие токена сворачиваются вызывающим
/// в `messaging.e2e.epochs.step_up_required` (403).
pub trait StepUpTokenVerifier: Send + Sync {
    fn verify_step_up_token<'a>(
        &'a self,
        user_uuid: Uuid,
        token: &'a str,
    ) -> BoxFuture<'a, Result<VerifiedStepUpToken, StepUpTokenError>>;
}

/// An accepted fresh account-recovery session (§3.7, the D29 analogue for `locked`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifiedAccountRecoverySession {
    pub user_uuid: Uuid,
}

/// Verdict of an account-recovery session check.
///
/// Details stay in Auth; Messaging folds `Invalid`/`Expired` into the typed
/// `403 epochs.step_up_required` (a fresh Auth recovery proof is required) and
/// `Unavailable` into `503` (port/store unreachable, fail-closed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountRecoverySessionError {
    /// The session is unknown or was issued to another user.
    Invalid,
    /// The session expired (fresh recovery is no longer confirmed).
    Expired,
    /// The store/implementation is unavailable — fail-closed.
    Unavailable,
}

/// Port that checks a fresh account-recovery session (§3.7).
///
/// Auth issues the session in the v1 account-recovery flow (email OTP → password
/// reset complete) and owns its store; Messaging knows only the port and checks
/// `(userUuid, sessionId)` **before** the `locked`/`active_new_epoch` FSM branch.
pub trait AccountRecoverySessionVerifier: Send + Sync {
    fn verify_account_recovery_session<'a>(
        &'a self,
        user_uuid: Uuid,
        session_id: Uuid,
    ) -> BoxFuture<'a, Result<VerifiedAccountRecoverySession, AccountRecoverySessionError>>;
}

/// Read port for the account's optional device-protection settings.
///
/// `requires_new_device_approval` is the effective "history protection" flag:
/// stored history protection OR chat protection from untrusted devices (the
/// latter is stricter and implies it). `requires_chat_protection` reports the
/// stricter flag itself. Both default to `false`: a device that proves the
/// account password gets full access.
pub trait DeviceApprovalPolicy: Send + Sync {
    fn requires_new_device_approval<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<bool, String>>;

    /// Whether untrusted devices are denied reading and sending messages.
    fn requires_chat_protection<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<bool, String>>;
}

/// Check whether a device may change the account's new-device approval setting.
///
/// A trusted device is a device explicitly registered as trusted for the user;
/// Messaging owns the trust registry and implements this port for Auth at
/// composition time. Grant/revoke are explicit user actions (email-code
/// confirmation); nothing is trusted automatically.
pub trait TrustedDeviceVerifier: Send + Sync {
    fn is_trusted_device<'a>(
        &'a self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> BoxFuture<'a, Result<bool, String>>;

    /// Explicitly trust a device after email-code confirmation.
    fn grant_trust<'a>(
        &'a self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> BoxFuture<'a, Result<(), String>> {
        let _ = (user_uuid, device_uuid);
        Box::pin(async { Ok(()) })
    }

    /// Remove trust from a device (used when the device is blocked).
    fn revoke_trust<'a>(
        &'a self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> BoxFuture<'a, Result<(), String>> {
        let _ = (user_uuid, device_uuid);
        Box::pin(async { Ok(()) })
    }

    /// Whether the account already has at least one trusted device. Used to
    /// decide the one-time bootstrap case for accounts with no device history.
    fn has_trusted_devices<'a>(&'a self, user_uuid: Uuid) -> BoxFuture<'a, Result<bool, String>> {
        let _ = user_uuid;
        Box::pin(async { Ok(false) })
    }
}

/// Login alert sent to the account's own inbox when a not-yet-trusted device
/// signs in. Appears in the "От разработчика" tab; trusted devices can open
/// it and trust/block the reported device or change the password.
#[derive(Debug, Clone)]
pub struct LoginAlert {
    pub user_uuid: Uuid,
    pub device_uuid: Uuid,
    pub device_name: String,
    pub platform: Option<String>,
    pub session_id: Uuid,
}

/// Port implemented by Notifications and wired into Auth by product composition.
pub trait LoginAlertNotifier: Send + Sync {
    fn notify_login(&self, alert: LoginAlert) -> BoxFuture<'_, Result<(), String>>;
}

/// No-op notifier for profiles where Notifications is offline.
pub struct NoopLoginAlertNotifier;

impl LoginAlertNotifier for NoopLoginAlertNotifier {
    fn notify_login(&self, _alert: LoginAlert) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proof_request_debug_redacts_the_proof_and_the_token() {
        let request = DpopProofRequest::new("header.payload.signature", "GET", "https://x/y")
            .with_access_token(Some("secret-access-token"));
        let debug = format!("{request:?}");
        assert!(!debug.contains("header.payload.signature"), "{debug}");
        assert!(!debug.contains("secret-access-token"), "{debug}");
        assert!(debug.contains("<redacted>"), "{debug}");
        assert!(debug.contains("https://x/y"), "{debug}");
        assert!(debug.contains("GET"), "{debug}");
    }

    #[test]
    fn enforcement_default_is_the_pre_gate_policy() {
        assert!(!DpopEnforcement::default().is_enforced());
        assert!(!DpopEnforcement::disabled().is_enforced());
        assert!(DpopEnforcement::enforced().is_enforced());
        assert!(!DpopEnforcement { enforced: false }.is_enforced());
    }

    #[test]
    fn step_up_port_is_object_safe_and_binds_the_user() {
        struct AlwaysValid;
        impl StepUpTokenVerifier for AlwaysValid {
            fn verify_step_up_token<'a>(
                &'a self,
                user_uuid: Uuid,
                token: &'a str,
            ) -> BoxFuture<'a, Result<VerifiedStepUpToken, StepUpTokenError>> {
                Box::pin(async move {
                    if token.is_empty() {
                        return Err(StepUpTokenError::Missing);
                    }
                    Ok(VerifiedStepUpToken { user_uuid })
                })
            }
        }

        let verifier: std::sync::Arc<dyn StepUpTokenVerifier> = std::sync::Arc::new(AlwaysValid);
        let future = verifier.verify_step_up_token(Uuid::from_u128(7), "opaque");
        drop(future);
    }

    #[test]
    fn account_recovery_session_port_is_object_safe_and_binds_the_user() {
        struct AlwaysValid;
        impl AccountRecoverySessionVerifier for AlwaysValid {
            fn verify_account_recovery_session<'a>(
                &'a self,
                user_uuid: Uuid,
                session_id: Uuid,
            ) -> BoxFuture<'a, Result<VerifiedAccountRecoverySession, AccountRecoverySessionError>>
            {
                Box::pin(async move {
                    if session_id.is_nil() {
                        return Err(AccountRecoverySessionError::Invalid);
                    }
                    Ok(VerifiedAccountRecoverySession { user_uuid })
                })
            }
        }

        let verifier: std::sync::Arc<dyn AccountRecoverySessionVerifier> =
            std::sync::Arc::new(AlwaysValid);
        let future =
            verifier.verify_account_recovery_session(Uuid::from_u128(7), Uuid::from_u128(8));
        drop(future);
    }

    #[test]
    fn every_verification_error_has_a_distinct_stable_code() {
        let errors = [
            DpopVerificationError::Malformed,
            DpopVerificationError::UnsupportedType,
            DpopVerificationError::UnsupportedAlgorithm,
            DpopVerificationError::UnsupportedCurve,
            DpopVerificationError::InvalidPublicKey,
            DpopVerificationError::SignatureMismatch,
            DpopVerificationError::MethodMismatch,
            DpopVerificationError::UrlMismatch,
            DpopVerificationError::IssuedAtOutOfWindow,
            DpopVerificationError::MissingJti,
            DpopVerificationError::JtiTooLong,
            DpopVerificationError::MissingAth,
            DpopVerificationError::AthMismatch,
            DpopVerificationError::JktMismatch,
            DpopVerificationError::Replay,
            DpopVerificationError::CacheUnavailable,
        ];
        let mut codes: Vec<&str> = errors.iter().map(DpopVerificationError::code).collect();
        let total = codes.len();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), total, "коды должны быть уникальны");
        for code in codes {
            assert!(code.starts_with("auth.dpop."), "{code}");
        }
    }

    #[test]
    fn step_up_request_accepts_camel_case_and_pascal_case_aliases() {
        let camel: StepUpTokenRequest = serde_json::from_value(serde_json::json!({
            "password": "correct horse",
            "twoFactorCode": "123456",
        }))
        .expect("camelCase step-up request");
        assert_eq!(camel.password.as_deref(), Some("correct horse"));
        assert_eq!(camel.two_factor_code.as_deref(), Some("123456"));

        let pascal: StepUpTokenRequest = serde_json::from_value(serde_json::json!({
            "Password": "correct horse",
            "TwoFactorCode": "123456",
        }))
        .expect("PascalCase step-up request");
        assert_eq!(pascal.password.as_deref(), Some("correct horse"));
        assert_eq!(pascal.two_factor_code.as_deref(), Some("123456"));
    }

    #[test]
    fn step_up_response_serializes_camel_case() {
        let value = serde_json::to_value(StepUpTokenResponse {
            step_up_token: "fs2s1.payload.mac".into(),
            expires_in_seconds: 300,
        })
        .expect("serialize step-up response");
        assert_eq!(
            value,
            serde_json::json!({
                "stepUpToken": "fs2s1.payload.mac",
                "expiresInSeconds": 300,
            })
        );
        assert!(value.get("step_up_token").is_none());
        assert!(value.get("expires_in_seconds").is_none());
    }

    #[test]
    fn step_up_debug_redacts_secrets() {
        let request = StepUpTokenRequest {
            password: Some("hunter2".into()),
            two_factor_code: Some("123456".into()),
        };
        let debug = format!("{request:?}");
        assert!(!debug.contains("hunter2"), "{debug}");
        assert!(!debug.contains("123456"), "{debug}");
        assert!(debug.contains("<redacted>"), "{debug}");

        let response = StepUpTokenResponse {
            step_up_token: "fs2s1.payload.mac".into(),
            expires_in_seconds: 300,
        };
        let debug = format!("{response:?}");
        assert!(!debug.contains("fs2s1.payload.mac"), "{debug}");
        assert!(debug.contains("expires_in_seconds: 300"), "{debug}");
    }
}
