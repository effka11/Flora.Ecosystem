//! Модуль Auth. Фаза 2b: JWT с Фазы 0; HTTP — по срезам (`Auth:ServeNative`).

pub mod application;
pub mod domain;
pub mod http;
pub mod infrastructure;

// DPoP (P7-1): реализация порта `flora_auth_contracts::DpopProofVerifier` для
// native public edge. `flora-api` создаёт один экземпляр на процесс и проверяет
// proof в middleware; бизнес-логика остаётся в модуле Auth.
pub use infrastructure::dpop::DpopVerifier;
pub use infrastructure::jwt::JwtAccessTokenBindingResolver;
pub use infrastructure::recovery_session::PgAccountRecoverySessionVerifier;
pub use infrastructure::repo::PgDeviceApprovalPolicy;
pub use infrastructure::step_up::HmacStepUpTokenVerifier;

/// Резолвер `cnf.jkt` для access-токена из `Authorization` (P7-1).
///
/// Единственная точка, где хост получает привязку токена без знания `JwtOptions`:
/// конфигурация `Jwt:*` читается здесь, проверка подписи/срока — существующая
/// JWT-верификация модуля.
#[must_use]
pub fn access_token_binding_resolver(
    cfg: &flora_shared::config::FloraConfig,
) -> Arc<dyn flora_auth_contracts::AccessTokenBindingResolver> {
    Arc::new(JwtAccessTokenBindingResolver::from_config(cfg))
}

/// Порт проверки opaque `stepUpToken` (D29) для bootstrap `POST epochs`.
///
/// `None` — секрет не сконфигурирован; Messaging в этом случае обязан трактовать
/// любой токен как отсутствующий (`step_up_required`), Auth-секрет в Messaging не
/// передаётся.
#[must_use]
pub fn step_up_token_verifier(
    cfg: &flora_shared::config::FloraConfig,
) -> Option<Arc<dyn flora_auth_contracts::StepUpTokenVerifier>> {
    HmacStepUpTokenVerifier::from_config(cfg).map(|verifier| Arc::new(verifier) as Arc<_>)
}

/// Fresh account-recovery session verifier port (§3.7, D41) for the `locked`
/// `POST epochs` recovery paths.
///
/// Auth owns the store (the one-shot password-reset grant promoted to
/// `account_recovery` by the v1 recovery flow); Messaging checks only
/// `(userUuid, sessionId)`.
#[must_use]
pub fn device_approval_policy(pool: PgPool) -> Arc<dyn flora_auth_contracts::DeviceApprovalPolicy> {
    Arc::new(PgDeviceApprovalPolicy::new(pool))
}

pub fn account_recovery_session_verifier(
    pool: PgPool,
) -> Arc<dyn flora_auth_contracts::AccountRecoverySessionVerifier> {
    Arc::new(PgAccountRecoverySessionVerifier::new(Arc::new(
        AuthRepo::new(pool),
    )))
}

/// Issuer for the opaque `stepUpToken` (D29), backed by the same secret source
/// as [`step_up_token_verifier`].
///
/// Auth is the only module that signs step-up tokens; Messaging receives the
/// verifier port and never the secret.
#[must_use]
pub fn step_up_token_issuer(
    cfg: &flora_shared::config::FloraConfig,
) -> Option<Arc<HmacStepUpTokenVerifier>> {
    HmacStepUpTokenVerifier::from_config(cfg).map(Arc::new)
}

use std::sync::Arc;

use flora_auth_contracts::{LoginAlertNotifier, PasswordResetHook};
use flora_users_contracts::{UserProfileProvisioner, UserProfileReadQueries};
use flora_verification_contracts::VerificationChallengePort;
use sqlx::PgPool;

use crate::application::account::AccountService;
use crate::application::device_access::DeviceAccessService;

use crate::application::login::LoginService;
use crate::application::password_reset::PasswordResetService;
use crate::application::refresh::{RefreshService, ReplayConfig};
use crate::application::refresh_binding::{
    REFRESH_BINDING_CAPACITY, RefreshBindingGate, RefreshBindingStore, binding_ttl_seconds,
};
use crate::application::register::RegisterService;
use crate::application::replay_cleanup::{ReplayCleanupConfig, spawn_replay_cleanup};
use crate::application::security::SecurityService;
use crate::application::sessions::SessionService;
use crate::application::step_up::StepUpService;
use crate::application::totp_reseal::{TotpResealConfig, spawn_totp_reseal};
use crate::http::{AuthState, PublicAuthState};
use crate::infrastructure::jwt::JwtOptions;
use crate::infrastructure::repo::AuthRepo;
use crate::infrastructure::totp_at_rest::TotpAtRest;

/// Rust-миграции модуля Auth (регистрируются в flora-migrate, §11.1). Additive
/// replay-grant таблица для retry-safe refresh (plan §2).
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Хэндл фоновой Auth-задачи (abort при shutdown хоста).
pub type WorkerHandle = tokio::task::JoinHandle<()>;

/// Собранный модуль Auth (нативные маршруты при ServeNative).
pub struct AuthModule {
    /// JWT-защищённые маршруты.
    pub protected_router: axum::Router,
    /// Анонимные (login/refresh/register/verify/cancel/password-reset).
    pub public_router: axum::Router,
    /// Порт каталога аккаунтов для Users.
    pub account_directory: Arc<dyn flora_auth_contracts::AccountDirectory>,
    /// Фоновые Auth-задачи: cleanup истёкших replay-строк (только при retry-safe
    /// refresh) и бэкфилл/ротация sealed TOTP-секретов (только в sealed-режиме).
    /// Хост abort-ит их при shutdown.
    pub background: Vec<WorkerHandle>,
}

/// Пустой роутер — gateway-fallback на .NET.
pub fn router() -> axum::Router {
    axum::Router::new()
}

/// Композиция с legacy refresh (replay-протокол выключен).
#[allow(clippy::too_many_arguments)]
pub fn compose(
    pool: PgPool,
    jwt: JwtOptions,
    totp_at_rest: TotpAtRest,
    profiles: Arc<dyn UserProfileReadQueries>,
    provisioner: Arc<dyn UserProfileProvisioner>,
    verification: Arc<dyn VerificationChallengePort>,
    password_reset_hook: Option<Arc<dyn PasswordResetHook>>,
    step_up_issuer: Option<Arc<HmacStepUpTokenVerifier>>,
) -> AuthModule {
    compose_with_replay(
        pool,
        jwt,
        totp_at_rest,
        profiles,
        provisioner,
        verification,
        None,
        password_reset_hook,
        step_up_issuer,
        None,
        None,
    )
}

/// Композиция с опциональным retry-safe replay-протоколом.
// Точка сборки модуля: параметры — порты и конфигурация, которые раздаются внутрь
// сервисов как есть; сокрытие их в структуру не даёт выигрыша в безопасности границ.
#[allow(clippy::too_many_arguments)]
pub fn compose_with_replay(
    pool: PgPool,
    jwt: JwtOptions,
    totp_at_rest: TotpAtRest,
    profiles: Arc<dyn UserProfileReadQueries>,
    provisioner: Arc<dyn UserProfileProvisioner>,
    verification: Arc<dyn VerificationChallengePort>,
    replay: Option<ReplayConfig>,
    password_reset_hook: Option<Arc<dyn PasswordResetHook>>,
    step_up_issuer: Option<Arc<HmacStepUpTokenVerifier>>,
    device_trust: Option<Arc<dyn flora_auth_contracts::TrustedDeviceVerifier>>,
    login_alerts: Option<Arc<dyn LoginAlertNotifier>>,
) -> AuthModule {
    let repo = Arc::new(AuthRepo::new(pool));
    let totp_at_rest = Arc::new(totp_at_rest);
    let sessions = Arc::new(SessionService::new(repo.clone()));
    let security = Arc::new(SecurityService::new(
        repo.clone(),
        verification.clone(),
        totp_at_rest.clone(),
        device_trust.clone(),
    ));
    let device_access = Arc::new(DeviceAccessService::new(
        repo.clone(),
        device_trust,
        login_alerts,
    ));

    let account = Arc::new(AccountService::new(repo.clone(), provisioner.clone()));
    let mut background = Vec::new();
    if replay.is_some() {
        background.push(spawn_replay_cleanup(
            repo.clone(),
            ReplayCleanupConfig::default(),
        ));
    }
    if totp_at_rest.is_sealed() {
        background.push(spawn_totp_reseal(
            repo.clone(),
            totp_at_rest.clone(),
            TotpResealConfig::default(),
        ));
    }
    // Один стор привязок на модуль: привязка, поставленная при выдаче
    // (login/register с DPoP-proof), должна действовать на ротациях.
    let binding_store = Arc::new(RefreshBindingStore::new(
        REFRESH_BINDING_CAPACITY,
        binding_ttl_seconds(&jwt),
    ));
    let binding_gate = Arc::new(RefreshBindingGate::new(binding_store.clone(), repo.clone()));
    let refresh = Arc::new(RefreshService::with_replay(
        repo.clone(),
        jwt.clone(),
        profiles.clone(),
        replay,
        binding_gate,
    ));
    let login = Arc::new(
        LoginService::new(
            repo.clone(),
            jwt.clone(),
            profiles.clone(),
            binding_store.clone(),
            totp_at_rest.clone(),
        )
        .with_device_access(Some(device_access.clone())),
    );
    let password_reset = Arc::new(PasswordResetService::new(
        repo.clone(),
        verification.clone(),
        password_reset_hook,
    ));
    let register = Arc::new(
        RegisterService::new(
            repo.clone(),
            jwt,
            verification,
            profiles,
            provisioner,
            binding_store,
        )
        .with_device_access(Some(device_access)),
    );
    // Step-up issuance shares the Auth-owned secret source with the verifier
    // Messaging consumes; when unconfigured the route fails closed (503).
    let step_up = step_up_issuer.map(|issuer| {
        Arc::new(StepUpService::new(
            repo.clone(),
            issuer,
            totp_at_rest.clone(),
        ))
    });
    let account_directory = infrastructure::account_directory::as_directory(repo);
    AuthModule {
        protected_router: http::protected_router(AuthState {
            sessions,
            security,
            account,
            step_up,
        }),
        public_router: http::public_router(PublicAuthState {
            refresh,
            login,
            register,
            password_reset,
        }),
        account_directory,
        background,
    }
}

/// Каталог аккаунтов без полного Auth compose (Users/Content ServeNative).
pub fn account_directory(pool: PgPool) -> Arc<dyn flora_auth_contracts::AccountDirectory> {
    let repo = Arc::new(AuthRepo::new(pool));
    infrastructure::account_directory::as_directory(repo)
}

/// Проверка активной сессии без полного Auth compose.
pub fn access_session_validator(
    pool: PgPool,
) -> Arc<dyn flora_auth_contracts::AccessSessionValidator> {
    let repo = Arc::new(AuthRepo::new(pool));
    infrastructure::session_validator::as_validator(repo)
}
