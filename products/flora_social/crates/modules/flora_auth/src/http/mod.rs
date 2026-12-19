//! Auth HTTP — Фаза 2b: sessions, logout, me/security, refresh, login, register.

pub(crate) mod rate_limit;

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{Extension, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use flora_auth_contracts::VerifiedDpopJkt;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application::account::{AccountService, ChangePasswordError, DeleteAccountError};
use crate::application::login::{
    LoginError, LoginService, SessionHints, agent_hash_from_user_agent, clamp_ip,
    resolve_identifier,
};
use crate::application::password_reset::{
    PasswordResetCompleteError, PasswordResetService, PasswordResetStartError,
    PasswordResetVerifyError,
};
use crate::application::refresh::{RefreshError, RefreshService};
use crate::application::register::{RegisterBeginError, RegisterService, RegisterVerifyError};
use crate::application::security::{SecurityMutationError, SecurityService};
use crate::application::sessions::SessionService;
use crate::application::step_up::{StepUpError, StepUpService};
use crate::http::rate_limit::{
    AnonymousAuthLimiters, account_sensitive_limiter, account_sensitive_rate_limit,
    anonymous_auth_rate_limit,
};

// HTTP wire DTOs перенесены в `flora-auth-contracts` (W2a1s, ADR-16 rev 20): форма
// запроса/ответа — межмодульный контракт, а не деталь модуля. Реэкспорт сохраняет
// `flora_auth::http::*`, на который ссылаются handlers, application-слой и тесты.
pub use flora_auth_contracts::{
    DisableTwoFactorRequest, LoginRequest, LoginResponse, RefreshRequest, StepUpTokenRequest,
    StepUpTokenResponse, TwoFactorChallengeResponse, TwoFactorCodeRequest,
    TwoFactorPasswordRequest, TwoFactorSetupResponse,
};

/// Пользователь из access-токена (внедряет flora-social JWT middleware).
///
/// `session_id` — стабильный id сессии, разрешённый по JTI на этапе валидации.
/// logout/revoke-others/password оперируют по нему, поэтому параллельная ротация
/// JTI (в grace) не может обойти logout и не путает сессию с чужой. `jti`
/// оставлен для совместимости и диагностики.
#[derive(Clone, Debug)]
pub struct AuthUser {
    pub user_uuid: Uuid,
    pub jti: String,
    pub session_id: Uuid,
}

#[derive(Clone)]
pub struct AuthState {
    pub sessions: Arc<SessionService>,
    pub security: Arc<SecurityService>,
    pub account: Arc<AccountService>,
    /// `None` — step-up issuer is not configured; the route answers 503.
    pub step_up: Option<Arc<StepUpService>>,
}

#[derive(Clone)]
pub struct PublicAuthState {
    pub refresh: Arc<RefreshService>,
    pub login: Arc<LoginService>,
    pub register: Arc<RegisterService>,
    pub password_reset: Arc<PasswordResetService>,
}

/// Маршруты с JWT (flora-social вешает Bearer middleware).
pub fn protected_router(state: AuthState) -> Router {
    let sensitive = account_sensitive_limiter();
    Router::new()
        .route("/api/auth/me/sessions", get(list_my_sessions))
        .route(
            "/api/auth/me/sessions/others",
            delete(revoke_other_sessions),
        )
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/me/security", get(get_my_security))
        .route("/api/auth/me/password", patch(change_password))
        .route("/api/auth/delete-account", post(delete_account))
        .route("/api/auth/me/email/change", post(begin_email_change))
        .route("/api/auth/me/email/confirm", post(confirm_email_change))
        .route(
            "/api/auth/me/new-device-approval/begin",
            post(begin_new_device_approval_change),
        )
        .route(
            "/api/auth/me/new-device-approval/confirm",
            post(confirm_new_device_approval_change),
        )
        .route(
            "/api/auth/me/chat-protection/begin",
            post(begin_chat_protection_change),
        )
        .route(
            "/api/auth/me/chat-protection/confirm",
            post(confirm_chat_protection_change),
        )
        .route("/api/auth/me/phone", patch(change_phone))
        .route("/api/auth/me/2fa/setup", post(begin_two_factor_setup))
        .route("/api/auth/me/2fa/enable", post(enable_two_factor))
        .route("/api/auth/me/2fa", delete(disable_two_factor))
        .route("/api/auth/step-up", post(issue_step_up_token))
        .with_state(state)
        .layer(axum::middleware::from_fn_with_state(
            sensitive,
            account_sensitive_rate_limit,
        ))
}

/// Анонимные маршруты (без JWT). Rate-limit: login/refresh/register/verify/password-reset.
pub fn public_router(state: PublicAuthState) -> Router {
    let limiters = AnonymousAuthLimiters::social_defaults();
    Router::new()
        .route("/api/auth/refresh", post(refresh))
        .route("/api/auth/login", post(login))
        .route("/api/auth/register", post(register))
        .route("/api/auth/verify-registration", post(verify_registration))
        .route("/api/auth/cancel-registration", post(cancel_registration))
        .route("/api/auth/password-reset/start", post(password_reset_start))
        .route(
            "/api/auth/password-reset/verify",
            post(password_reset_verify),
        )
        .route(
            "/api/auth/password-reset/complete",
            post(password_reset_complete),
        )
        .with_state(state)
        .layer(axum::middleware::from_fn_with_state(
            limiters,
            anonymous_auth_rate_limit,
        ))
}

async fn list_my_sessions(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
) -> Response {
    match state
        .sessions
        .list_active(user.user_uuid, user.session_id)
        .await
    {
        Ok(items) => Json(items).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "list sessions failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
    }
}

async fn revoke_other_sessions(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
) -> Response {
    match state
        .sessions
        .revoke_others(user.user_uuid, user.session_id)
        .await
    {
        Ok(revoked) => Json(RevokeOthersResponse { revoked }).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "revoke other sessions failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
    }
}

async fn logout(State(state): State<AuthState>, Extension(user): Extension<AuthUser>) -> Response {
    match state.sessions.logout_current(user.session_id).await {
        Ok(()) => StatusCode::OK.into_response(),
        Err(e) => {
            tracing::error!(error = %e, "logout failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
    }
}

async fn get_my_security(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
) -> Response {
    match state.security.status(user.user_uuid).await {
        Ok(status) => Json(status).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "get security status failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangePasswordRequest {
    #[serde(alias = "CurrentPassword")]
    pub current_password: Option<String>,
    #[serde(alias = "NewPassword")]
    pub new_password: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteAccountRequest {
    #[serde(alias = "Password")]
    pub password: Option<String>,
}

async fn change_password(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<ChangePasswordRequest>,
) -> Response {
    match state
        .account
        .change_password(
            user.user_uuid,
            user.session_id,
            body.current_password.as_deref().unwrap_or(""),
            body.new_password.as_deref().unwrap_or(""),
        )
        .await
    {
        Ok(()) => Json(serde_json::json!({ "message": "Пароль изменён." })).into_response(),
        Err(ChangePasswordError::BadRequest(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(ChangePasswordError::NotFound(msg)) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(ChangePasswordError::Internal(e)) => {
            tracing::error!(error = %e, "change password failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
    }
}

async fn delete_account(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<DeleteAccountRequest>,
) -> Response {
    match state
        .account
        .delete_account(user.user_uuid, body.password.as_deref().unwrap_or(""))
        .await
    {
        Ok(()) => Json(serde_json::json!({ "message": "Аккаунт удалён." })).into_response(),
        Err(DeleteAccountError::BadRequest(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(DeleteAccountError::NotFound(msg)) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(DeleteAccountError::Internal(e)) => {
            tracing::error!(error = %e, "delete account failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BeginEmailChangeRequest {
    #[serde(alias = "Password")]
    pub password: Option<String>,
    #[serde(alias = "NewEmail")]
    pub new_email: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmEmailChangeRequest {
    #[serde(alias = "ChangeToken")]
    pub change_token: Option<String>,
    #[serde(alias = "Code")]
    pub code: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangePhoneRequest {
    #[serde(alias = "Password")]
    pub password: Option<String>,
    #[serde(alias = "Phone")]
    pub phone: Option<String>,
}

fn security_mutation_response(err: SecurityMutationError) -> Response {
    match err {
        SecurityMutationError::BadRequest(msg) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        SecurityMutationError::Conflict(msg) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        SecurityMutationError::Forbidden(msg) => (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        SecurityMutationError::Internal(e) => {
            tracing::error!(error = %e, "account security mutation failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
    }
}

async fn begin_email_change(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<BeginEmailChangeRequest>,
) -> Response {
    match state
        .security
        .begin_email_change(
            user.user_uuid,
            body.password.as_deref().unwrap_or(""),
            body.new_email.as_deref().unwrap_or(""),
        )
        .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => security_mutation_response(e),
    }
}

async fn confirm_email_change(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<ConfirmEmailChangeRequest>,
) -> Response {
    match state
        .security
        .confirm_email_change(
            user.user_uuid,
            body.change_token.as_deref().unwrap_or(""),
            body.code.as_deref().unwrap_or(""),
        )
        .await
    {
        Ok(email) => Json(serde_json::json!({
            "email": email,
            "message": "Email обновлён."
        }))
        .into_response(),
        Err(e) => security_mutation_response(e),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewDeviceApprovalChangeRequest {
    #[serde(alias = "Enabled")]
    pub enabled: Option<bool>,
    #[serde(alias = "DeviceUuid")]
    pub device_uuid: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmNewDeviceApprovalRequest {
    #[serde(alias = "ChangeToken")]
    pub change_token: Option<String>,
    #[serde(alias = "Code")]
    pub code: Option<String>,
    #[serde(alias = "DeviceUuid")]
    pub device_uuid: Option<String>,
}

fn parse_device_uuid(raw: Option<&str>) -> Result<Uuid, SecurityMutationError> {
    Uuid::parse_str(raw.unwrap_or("").trim()).map_err(|_| {
        SecurityMutationError::BadRequest("Укажите корректный идентификатор устройства.")
    })
}

async fn begin_new_device_approval_change(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<NewDeviceApprovalChangeRequest>,
) -> Response {
    let Some(enabled) = body.enabled else {
        return security_mutation_response(SecurityMutationError::BadRequest(
            "Укажите новое значение настройки.",
        ));
    };
    let device_uuid = match parse_device_uuid(body.device_uuid.as_deref()) {
        Ok(uuid) => uuid,
        Err(error) => return security_mutation_response(error),
    };
    match state
        .security
        .begin_new_device_approval_change(user.user_uuid, device_uuid, enabled)
        .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => security_mutation_response(e),
    }
}

async fn confirm_new_device_approval_change(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<ConfirmNewDeviceApprovalRequest>,
) -> Response {
    let device_uuid = match parse_device_uuid(body.device_uuid.as_deref()) {
        Ok(uuid) => uuid,
        Err(error) => return security_mutation_response(error),
    };
    match state
        .security
        .confirm_new_device_approval_change(
            user.user_uuid,
            device_uuid,
            body.change_token.as_deref().unwrap_or(""),
            body.code.as_deref().unwrap_or(""),
        )
        .await
    {
        Ok(enabled) => {
            let chat_protection = state
                .security
                .status(user.user_uuid)
                .await
                .map(|status| status.require_chat_protection_from_untrusted_devices)
                .unwrap_or(false);
            Json(serde_json::json!({
                "requireNewDeviceApproval": enabled || chat_protection,
                "requireChatProtectionFromUntrustedDevices": chat_protection,
                "message": if enabled {
                    "Защита истории чатов включена."
                } else {
                    "Защита истории чатов отключена."
                }
            }))
            .into_response()
        }
        Err(e) => security_mutation_response(e),
    }
}

async fn begin_chat_protection_change(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<NewDeviceApprovalChangeRequest>,
) -> Response {
    let Some(enabled) = body.enabled else {
        return security_mutation_response(SecurityMutationError::BadRequest(
            "Укажите новое значение настройки.",
        ));
    };
    let device_uuid = match parse_device_uuid(body.device_uuid.as_deref()) {
        Ok(uuid) => uuid,
        Err(error) => return security_mutation_response(error),
    };
    match state
        .security
        .begin_chat_protection_change(user.user_uuid, device_uuid, enabled)
        .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => security_mutation_response(e),
    }
}

async fn confirm_chat_protection_change(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<ConfirmNewDeviceApprovalRequest>,
) -> Response {
    let device_uuid = match parse_device_uuid(body.device_uuid.as_deref()) {
        Ok(uuid) => uuid,
        Err(error) => return security_mutation_response(error),
    };
    match state
        .security
        .confirm_chat_protection_change(
            user.user_uuid,
            device_uuid,
            body.change_token.as_deref().unwrap_or(""),
            body.code.as_deref().unwrap_or(""),
        )
        .await
    {
        Ok(enabled) => {
            let history_protection = state
                .security
                .status(user.user_uuid)
                .await
                .map(|status| status.require_new_device_approval)
                .unwrap_or(enabled);
            Json(serde_json::json!({
                "requireNewDeviceApproval": history_protection,
                "requireChatProtectionFromUntrustedDevices": enabled,
                "message": if enabled {
                    "Защита чатов от недоверенных устройств включена."
                } else {
                    "Защита чатов от недоверенных устройств отключена."
                }
            }))
            .into_response()
        }
        Err(e) => security_mutation_response(e),
    }
}

async fn change_phone(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<ChangePhoneRequest>,
) -> Response {
    match state
        .security
        .change_phone(
            user.user_uuid,
            body.password.as_deref().unwrap_or(""),
            body.phone.as_deref().unwrap_or(""),
        )
        .await
    {
        Ok(()) => Json(serde_json::json!({
            "message": "Номер телефона обновлён. Подтверждение по SMS будет доступно позже."
        }))
        .into_response(),
        Err(e) => security_mutation_response(e),
    }
}

async fn begin_two_factor_setup(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<TwoFactorPasswordRequest>,
) -> Response {
    match state
        .security
        .begin_two_factor_setup(user.user_uuid, body.password.as_deref().unwrap_or(""))
        .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => security_mutation_response(e),
    }
}

async fn enable_two_factor(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<TwoFactorCodeRequest>,
) -> Response {
    match state
        .security
        .enable_two_factor(user.user_uuid, body.code.as_deref().unwrap_or(""))
        .await
    {
        Ok(()) => Json(serde_json::json!({
            "message": "Двухфакторная аутентификация включена."
        }))
        .into_response(),
        Err(e) => security_mutation_response(e),
    }
}

async fn disable_two_factor(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<DisableTwoFactorRequest>,
) -> Response {
    match state
        .security
        .disable_two_factor(
            user.user_uuid,
            body.password.as_deref().unwrap_or(""),
            body.code.as_deref().unwrap_or(""),
        )
        .await
    {
        Ok(()) => Json(serde_json::json!({
            "message": "Двухфакторная аутентификация отключена."
        }))
        .into_response(),
        Err(e) => security_mutation_response(e),
    }
}

async fn issue_step_up_token(
    State(state): State<AuthState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<StepUpTokenRequest>,
) -> Response {
    let Some(service) = state.step_up.as_ref() else {
        return step_up_error_response(StepUpError::Unavailable);
    };
    match service
        .issue(
            user.user_uuid,
            body.password.as_deref().unwrap_or(""),
            body.two_factor_code.as_deref(),
        )
        .await
    {
        Ok(issued) => Json(StepUpTokenResponse {
            step_up_token: issued.token,
            expires_in_seconds: issued.expires_in_seconds,
        })
        .into_response(),
        Err(error) => step_up_error_response(error),
    }
}

/// Maps a step-up issuance failure to the frozen wire response.
///
/// Kept pure so every status/code pair is unit-tested; internal details are
/// logged but never echoed (no password, code or token in the body).
fn step_up_error_response(error: StepUpError) -> Response {
    match error {
        StepUpError::InvalidRequest => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": "Пароль обязателен.",
                "code": "auth.step_up.invalid_request"
            })),
        )
            .into_response(),
        StepUpError::InvalidCredentials => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({
                "error": "Неверный пароль.",
                "code": "auth.step_up.invalid_credentials"
            })),
        )
            .into_response(),
        StepUpError::TwoFactorRequired => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({
                "error": "Требуется код двухфакторной аутентификации.",
                "code": "auth.step_up.two_factor_required",
                "requiresTwoFactor": true
            })),
        )
            .into_response(),
        StepUpError::InvalidTwoFactorCode => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({
                "error": "Неверный код двухфакторной аутентификации.",
                "code": "auth.step_up.invalid_two_factor_code",
                "requiresTwoFactor": true
            })),
        )
            .into_response(),
        StepUpError::Unavailable => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({
                "error": "Повторная аутентификация временно недоступна. Повторите попытку позже.",
                "code": "auth.step_up.unavailable"
            })),
        )
            .into_response(),
        StepUpError::Internal(detail) => {
            tracing::error!(error = %detail, "step-up token issuance failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterRequest {
    #[serde(alias = "Email")]
    pub email: Option<String>,
    #[serde(alias = "Phone")]
    pub phone: Option<String>,
    #[serde(alias = "Password")]
    pub password: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyRegistrationRequest {
    #[serde(alias = "VerificationToken")]
    pub verification_token: Option<String>,
    #[serde(alias = "Code")]
    pub code: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelRegistrationRequest {
    #[serde(alias = "VerificationToken")]
    pub verification_token: Option<String>,
}

async fn refresh(
    State(state): State<PublicAuthState>,
    dpop: Option<Extension<VerifiedDpopJkt>>,
    Json(body): Json<RefreshRequest>,
) -> Response {
    let token = body.refresh_token.unwrap_or_default();
    let dpop_jkt = dpop.as_ref().map(|Extension(jkt)| jkt.as_str());
    match state.refresh.refresh_with_dpop(&token, dpop_jkt).await {
        Ok(resp) => Json(resp).into_response(),
        Err(error) => refresh_error_response(error),
    }
}

/// Отображение отказа refresh-сервиса в HTTP-ответ.
///
/// DPoP-отказы несут только стабильный machine-код (без пользовательского
/// текста); `ServiceUnavailable` — 503 (retryable), `DpopBindingMismatch` — 401.
fn refresh_error_response(error: RefreshError) -> Response {
    match error {
        RefreshError::BadRequest(msg) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        RefreshError::Unauthorized(msg) => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        RefreshError::DpopBindingMismatch => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "auth.dpop.refresh_binding_mismatch" })),
        )
            .into_response(),
        RefreshError::ServiceUnavailable(msg) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        RefreshError::Internal(e) => {
            tracing::error!(
                target: "flora_auth::refresh_outcome",
                metric = "refresh_error",
                outcome = "internal",
                status = 500_u16,
                counter_delta = 1_u64,
                error = %e,
                "refresh failed"
            );
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
    }
}

async fn login(
    State(state): State<PublicAuthState>,
    dpop: Option<Extension<VerifiedDpopJkt>>,
    headers: HeaderMap,
    Json(body): Json<LoginRequest>,
) -> Response {
    let hints = session_hints_from_headers(&headers);
    let dpop_jkt = dpop.as_ref().map(|Extension(jkt)| jkt.as_str());
    match state
        .login
        .login_with_dpop(
            body.email.as_deref(),
            body.phone.as_deref(),
            body.password.as_deref().unwrap_or(""),
            body.two_factor_code.as_deref(),
            hints,
            dpop_jkt,
        )
        .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(LoginError::BadRequest(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(LoginError::Unauthorized(msg)) => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(LoginError::TwoFactor(challenge)) => Json(challenge).into_response(),
        Err(LoginError::Unavailable(msg)) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(LoginError::Internal(e)) => {
            tracing::error!(error = %e, "login failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
    }
}

async fn register(
    State(state): State<PublicAuthState>,
    Json(body): Json<RegisterRequest>,
) -> Response {
    let email = resolve_identifier(body.email.as_deref(), body.phone.as_deref());
    match state
        .register
        .begin(&email, body.password.as_deref().unwrap_or(""))
        .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(RegisterBeginError::BadRequest(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(RegisterBeginError::Conflict(msg)) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(RegisterBeginError::Internal(e)) => {
            tracing::error!(error = %e, "register begin failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
    }
}

async fn verify_registration(
    State(state): State<PublicAuthState>,
    dpop: Option<Extension<VerifiedDpopJkt>>,
    headers: HeaderMap,
    Json(body): Json<VerifyRegistrationRequest>,
) -> Response {
    let Some(token) = body
        .verification_token
        .as_deref()
        .and_then(|s| Uuid::parse_str(s.trim()).ok())
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Некорректный токен верификации." })),
        )
            .into_response();
    };
    let hints = session_hints_from_headers(&headers);
    let dpop_jkt = dpop.as_ref().map(|Extension(jkt)| jkt.as_str());
    match state
        .register
        .verify(token, body.code.as_deref().unwrap_or(""), hints, dpop_jkt)
        .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(RegisterVerifyError::BadRequest(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(RegisterVerifyError::Conflict(msg)) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(RegisterVerifyError::Unauthorized(msg)) => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(RegisterVerifyError::Unavailable(msg)) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(RegisterVerifyError::Internal(e)) => {
            tracing::error!(error = %e, "verify registration failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
    }
}

async fn cancel_registration(
    State(state): State<PublicAuthState>,
    Json(body): Json<CancelRegistrationRequest>,
) -> Response {
    let Some(token) = body
        .verification_token
        .as_deref()
        .and_then(|s| Uuid::parse_str(s.trim()).ok())
    else {
        return StatusCode::OK.into_response();
    };
    if let Err(e) = state.register.cancel(token).await {
        tracing::warn!(error = %e, "cancel registration best-effort failed");
    }
    StatusCode::OK.into_response()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasswordResetStartRequest {
    #[serde(alias = "Email")]
    pub email: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasswordResetVerifyRequest {
    #[serde(alias = "ResetToken")]
    pub reset_token: Option<String>,
    #[serde(alias = "Code")]
    pub code: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasswordResetCompleteRequest {
    #[serde(alias = "CompletionToken")]
    pub completion_token: Option<String>,
    #[serde(alias = "NewPassword")]
    pub new_password: Option<String>,
    #[serde(alias = "DeviceUuid")]
    pub device_uuid: Option<String>,
}

async fn password_reset_start(
    State(state): State<PublicAuthState>,
    Json(body): Json<PasswordResetStartRequest>,
) -> Response {
    match state
        .password_reset
        .start(body.email.as_deref().unwrap_or(""))
        .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(PasswordResetStartError::BadRequest(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": msg,
                "code": "auth.password_reset.bad_request"
            })),
        )
            .into_response(),
        Err(PasswordResetStartError::RateLimited) => (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({
                "error": "Слишком много запросов. Попробуйте позже.",
                "code": "auth.password_reset.rate_limited"
            })),
        )
            .into_response(),
        Err(PasswordResetStartError::Internal(e)) => {
            tracing::error!(error = %e, "password reset start failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
    }
}

async fn password_reset_verify(
    State(state): State<PublicAuthState>,
    Json(body): Json<PasswordResetVerifyRequest>,
) -> Response {
    let Some(token) = body
        .reset_token
        .as_deref()
        .and_then(|s| Uuid::parse_str(s.trim()).ok())
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": "Некорректный токен сброса.",
                "code": "auth.password_reset.invalid_token"
            })),
        )
            .into_response();
    };
    match state
        .password_reset
        .verify(token, body.code.as_deref().unwrap_or(""))
        .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(PasswordResetVerifyError::BadRequest(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": msg,
                "code": "auth.password_reset.bad_request"
            })),
        )
            .into_response(),
        Err(PasswordResetVerifyError::Unauthorized { message, code }) => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": message, "code": code })),
        )
            .into_response(),
        Err(PasswordResetVerifyError::Internal(e)) => {
            tracing::error!(error = %e, "password reset verify failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
    }
}

async fn password_reset_complete(
    State(state): State<PublicAuthState>,
    Json(body): Json<PasswordResetCompleteRequest>,
) -> Response {
    let Some(token) = body
        .completion_token
        .as_deref()
        .and_then(|s| Uuid::parse_str(s.trim()).ok())
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": "Некорректный токен сброса.",
                "code": "auth.password_reset.invalid_token"
            })),
        )
            .into_response();
    };
    let reset_device_uuid = match body
        .device_uuid
        .as_deref()
        .map(str::trim)
        .filter(|raw| !raw.is_empty())
    {
        Some(raw) => match Uuid::parse_str(raw) {
            Ok(uuid) => Some(uuid),
            Err(_) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({
                        "error": "Некорректный идентификатор устройства.",
                        "code": "auth.password_reset.bad_request"
                    })),
                )
                    .into_response();
            }
        },
        None => None,
    };
    match state
        .password_reset
        .complete(
            token,
            body.new_password.as_deref().unwrap_or(""),
            reset_device_uuid,
        )
        .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(PasswordResetCompleteError::BadRequest { message, code }) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": message, "code": code })),
        )
            .into_response(),
        Err(PasswordResetCompleteError::Unauthorized { message, code }) => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": message, "code": code })),
        )
            .into_response(),
        Err(PasswordResetCompleteError::Internal(e)) => {
            tracing::error!(error = %e, "password reset complete failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
    }
}

fn session_hints_from_headers(headers: &HeaderMap) -> SessionHints {
    let ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').map(str::trim).find(|p| !p.is_empty()))
        .unwrap_or("unknown");
    let ua = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    SessionHints {
        ip: clamp_ip(ip),
        agent_hash: agent_hash_from_user_agent(ua),
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionListItem {
    pub session_id: Uuid,
    pub created_at: String,
    pub last_activity: String,
    pub ip_address: String,
    pub city: Option<String>,
    pub country_code: Option<String>,
    pub is_current: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RevokeOthersResponse {
    pub revoked: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityStatusResponse {
    pub two_factor_enabled: bool,
    pub email_verified: bool,
    pub phone_verified: bool,
    pub require_new_device_approval: bool,
    pub require_chat_protection_from_untrusted_devices: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterInitResponse {
    pub verification_token: String,
    pub expires_at: String,
    pub dev_verification_code: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PasswordResetStartResponse {
    pub reset_token: String,
    pub expires_at: String,
    pub dev_verification_code: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PasswordResetVerifyResponse {
    pub completion_token: String,
    pub expires_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PasswordResetCompleteResponse {
    pub ok: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmailChangeBeginResponse {
    pub change_token: String,
    pub expires_at: String,
    pub dev_verification_code: Option<String>,
}

/// RFC3339 с миллисекундами UTC — wire-формат Auth (ADR-24).
///
/// `[year]-…` с миллисекундами и литеральным `Z` не может не отформатировать
/// `time::OffsetDateTime` (без `large-dates` год всегда в пределах ±9999), поэтому
/// сбой форматирования — нарушение инварианта, а не ожидаемая ошибка: паника
/// громко ловит его вместо тихой порчи `expiresAt` на wire.
pub fn format_utc(dt: OffsetDateTime) -> String {
    flora_shared::time_fmt::format_utc_millis(dt)
        .expect("RFC3339 millis formatting of a stored timestamp")
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::format_description::well_known::Rfc3339;

    /// DPoP-отказы ротации: 401 для mismatch (семейство уже отозвано гейтом),
    /// 503 для недоступного хранилища привязок (retryable).
    #[test]
    fn refresh_error_mapping_preserves_dpop_statuses() {
        assert_eq!(
            refresh_error_response(RefreshError::DpopBindingMismatch).status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            refresh_error_response(RefreshError::ServiceUnavailable(
                "Refresh temporarily unavailable, retry."
            ))
            .status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            refresh_error_response(RefreshError::BadRequest("x")).status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            refresh_error_response(RefreshError::Unauthorized("x")).status(),
            StatusCode::UNAUTHORIZED
        );
    }

    #[test]
    fn session_list_item_json_shape() {
        let item = SessionListItem {
            session_id: Uuid::parse_str("01900000-0000-7000-8000-000000000001").unwrap(),
            created_at: "2026-07-14T12:00:00.000Z".into(),
            last_activity: "2026-07-14T12:30:00.000Z".into(),
            ip_address: "127.0.0.1".into(),
            city: None,
            country_code: Some("RU".into()),
            is_current: true,
        };
        let v = serde_json::to_value(&item).unwrap();
        assert_eq!(v["sessionId"], "01900000-0000-7000-8000-000000000001");
        assert_eq!(v["ipAddress"], "127.0.0.1");
        assert_eq!(v["countryCode"], "RU");
        assert!(v["city"].is_null());
        assert_eq!(v["isCurrent"], true);
        assert_eq!(
            format_utc(
                OffsetDateTime::parse("2026-07-14T12:00:00Z", &Rfc3339).expect("rfc3339 timestamp")
            ),
            "2026-07-14T12:00:00.000Z"
        );
    }

    #[test]
    fn revoke_others_response_json_shape() {
        let v = serde_json::to_value(RevokeOthersResponse { revoked: 3 }).unwrap();
        assert_eq!(v, serde_json::json!({ "revoked": 3 }));
    }

    #[test]
    fn security_status_json_shape() {
        let v = serde_json::to_value(SecurityStatusResponse {
            two_factor_enabled: true,
            email_verified: false,
            phone_verified: true,
            require_new_device_approval: false,
            require_chat_protection_from_untrusted_devices: false,
        })
        .unwrap();
        assert_eq!(
            v,
            serde_json::json!({
                "twoFactorEnabled": true,
                "emailVerified": false,
                "phoneVerified": true,
                "requireNewDeviceApproval": false,
                "requireChatProtectionFromUntrustedDevices": false,
            })
        );
    }

    #[test]
    fn login_response_json_shape() {
        let v = serde_json::to_value(LoginResponse {
            access_token: "a".into(),
            refresh_token: "r".into(),
            expires_at: "2026-07-14T12:00:00.000Z".into(),
            token_type: "Bearer".into(),
            requires_profile_completion: true,
        })
        .unwrap();
        assert_eq!(v["accessToken"], "a");
        assert_eq!(v["refreshToken"], "r");
        assert_eq!(v["expiresAt"], "2026-07-14T12:00:00.000Z");
        assert_eq!(v["tokenType"], "Bearer");
        assert_eq!(v["requiresProfileCompletion"], true);
    }

    #[test]
    fn register_init_response_json_shape() {
        let v = serde_json::to_value(RegisterInitResponse {
            verification_token: "01900000-0000-7000-8000-000000000099".into(),
            expires_at: "2026-07-14T12:15:00.000Z".into(),
            dev_verification_code: Some("123456".into()),
        })
        .unwrap();
        assert_eq!(
            v["verificationToken"],
            "01900000-0000-7000-8000-000000000099"
        );
        assert_eq!(v["expiresAt"], "2026-07-14T12:15:00.000Z");
        assert_eq!(v["devVerificationCode"], "123456");
    }

    #[test]
    fn password_reset_start_response_json_shape() {
        let v = serde_json::to_value(PasswordResetStartResponse {
            reset_token: "01900000-0000-7000-8000-0000000000aa".into(),
            expires_at: "2026-07-14T12:15:00.000Z".into(),
            dev_verification_code: None,
        })
        .unwrap();
        assert_eq!(v["resetToken"], "01900000-0000-7000-8000-0000000000aa");
        assert_eq!(v["expiresAt"], "2026-07-14T12:15:00.000Z");
        assert!(v.get("devVerificationCode").is_none() || v["devVerificationCode"].is_null());
    }

    #[test]
    fn password_reset_verify_complete_json_shape() {
        let v = serde_json::to_value(PasswordResetVerifyResponse {
            completion_token: "01900000-0000-7000-8000-0000000000bb".into(),
            expires_at: "2026-07-14T12:10:00.000Z".into(),
        })
        .unwrap();
        assert_eq!(v["completionToken"], "01900000-0000-7000-8000-0000000000bb");
        let done = serde_json::to_value(PasswordResetCompleteResponse { ok: true }).unwrap();
        assert_eq!(done["ok"], true);
    }

    #[tokio::test]
    async fn step_up_error_mapping_is_frozen() {
        let cases = [
            (
                StepUpError::InvalidRequest,
                StatusCode::BAD_REQUEST,
                "auth.step_up.invalid_request",
                false,
            ),
            (
                StepUpError::InvalidCredentials,
                StatusCode::UNAUTHORIZED,
                "auth.step_up.invalid_credentials",
                false,
            ),
            (
                StepUpError::TwoFactorRequired,
                StatusCode::UNAUTHORIZED,
                "auth.step_up.two_factor_required",
                true,
            ),
            (
                StepUpError::InvalidTwoFactorCode,
                StatusCode::UNAUTHORIZED,
                "auth.step_up.invalid_two_factor_code",
                true,
            ),
            (
                StepUpError::Unavailable,
                StatusCode::SERVICE_UNAVAILABLE,
                "auth.step_up.unavailable",
                false,
            ),
        ];
        for (error, status, code, requires_two_factor) in cases {
            let response = step_up_error_response(error);
            assert_eq!(response.status(), status);
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(value["code"], code, "{value}");
            assert!(value["error"].is_string(), "{value}");
            assert_eq!(
                value["requiresTwoFactor"].is_boolean(),
                requires_two_factor,
                "{value}"
            );
            if requires_two_factor {
                assert_eq!(value["requiresTwoFactor"], true, "{value}");
            }
        }
    }

    #[tokio::test]
    async fn step_up_internal_error_is_generic_and_does_not_echo_details() {
        let response = step_up_error_response(StepUpError::Internal(
            "database detail that must stay internal".into(),
        ));
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            value,
            serde_json::json!({ "error": "Внутренняя ошибка сервера." })
        );
        assert!(!String::from_utf8_lossy(&body).contains("database detail"));
    }

    #[test]
    fn step_up_token_response_json_shape() {
        let v = serde_json::to_value(StepUpTokenResponse {
            step_up_token: "fs2s1.payload.mac".into(),
            expires_in_seconds: 300,
        })
        .unwrap();
        assert_eq!(v["stepUpToken"], "fs2s1.payload.mac");
        assert_eq!(v["expiresInSeconds"], 300);
        assert!(v.get("step_up_token").is_none());
        assert!(v.get("expires_in_seconds").is_none());
    }
}
