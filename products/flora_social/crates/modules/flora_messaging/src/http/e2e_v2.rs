//! FCS-2 v2 HTTP surface (`fscp_v2.md` §3.3–§3.7/§10; feature `fcs2`).
//!
//! В `fcs2`-профиле эти handler'ы заменяют v1-обработчики на тех же путях
//! (`key-backup`, `recovery-backup`, `epochs`, `unlock-complete`, `approve`,
//! `recover-key`) и добавляют `GET .../pre-key` (3a-2a) и `PUT .../bundle` (D42).
//! `default`-профиль не компилирует этот файл и не меняет v1-поведение.
//!
//! Тело ошибки — точная пара `{ code, error }` §16; ветви без §16-кода отдают
//! `{ error }` или только статус, чтобы не выдумывать коды.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use flora_messaging_contracts::{
    ApproveDeviceV2RequestDto, AutoApproveConsentV2RequestDto, CreateEpochV2RequestDto,
    FscpV2ErrorCode, PostDeviceRecoveryEnvelopeRequestDto, PreKeyLeaseRequestV2Dto,
    PutKeyBackupV2RequestDto, RecoveryBackupV2Dto, UnlockCompleteV2RequestDto, UserDeviceKeyV2Dto,
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application::fscp_v2::{FscpV2LeaseReject, FscpV2LifecycleReject};
use crate::http::{CurrentUser, MessagingState};

// ── Pre-key lease (3a-2a) ───────────────────────────────────────────────────

pub async fn get_pre_key_lease(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path((key_epoch_id, device_uuid)): Path<(Uuid, Uuid)>,
    body: Result<Json<PreKeyLeaseRequestV2Dto>, JsonRejection>,
) -> Response {
    let Json(request) = match body {
        Ok(body) => body,
        Err(rejection) => {
            return lease_request_invalid(format!("pre-key lease request: {rejection}"));
        }
    };
    match state
        .pre_key_lease
        .lease(
            user.0,
            key_epoch_id,
            device_uuid,
            request,
            OffsetDateTime::now_utc(),
        )
        .await
    {
        Ok(response) => Json(response).into_response(),
        Err(FscpV2LeaseReject::RequestInvalid | FscpV2LeaseReject::Exhausted) => {
            lease_request_invalid("pre-key lease request: отклонён.".to_string())
        }
        Err(FscpV2LeaseReject::Internal(error)) => crate::http::internal(error),
    }
}

fn lease_request_invalid(error: String) -> Response {
    code_response(FscpV2ErrorCode::DevicesPreKeyLeaseRequestInvalid, error)
}

// ── Backup / recovery (§10) ─────────────────────────────────────────────────

pub async fn get_key_backup(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
) -> Response {
    match state.fscp_v2_backup.get_key_backup(user.0).await {
        Ok(dto) => Json(dto).into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

pub async fn put_key_backup(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    body: Result<Json<PutKeyBackupV2RequestDto>, JsonRejection>,
) -> Response {
    let request = match body {
        Ok(Json(request)) => request,
        Err(rejection) => return body_rejected("key-backup", rejection),
    };
    match state
        .fscp_v2_backup
        .put_key_backup(user.0, request, OffsetDateTime::now_utc())
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

pub async fn get_recovery_backup(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(recovery_key_id): Path<Uuid>,
) -> Response {
    match state
        .fscp_v2_backup
        .get_recovery_backup(user.0, recovery_key_id)
        .await
    {
        Ok(dto) => Json(dto).into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

pub async fn put_recovery_backup(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    body: Result<Json<RecoveryBackupV2Dto>, JsonRejection>,
) -> Response {
    let body = match body {
        Ok(Json(body)) => body,
        Err(rejection) => return body_rejected("recovery-backup", rejection),
    };
    match state
        .fscp_v2_backup
        .put_recovery_backup(user.0, body, OffsetDateTime::now_utc())
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

// ── Epochs / unlock (§3.5–§3.7, §10.3) ─────────────────────────────────────

pub async fn create_epoch(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    body: Result<Json<CreateEpochV2RequestDto>, JsonRejection>,
) -> Response {
    let request = match body {
        Ok(Json(request)) => request,
        Err(rejection) => return body_rejected("epochs", rejection),
    };
    match state
        .fscp_v2_epochs
        .create_epoch(user.0, request, OffsetDateTime::now_utc())
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

pub async fn unlock_complete(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    body: Result<Json<UnlockCompleteV2RequestDto>, JsonRejection>,
) -> Response {
    let request = match body {
        Ok(Json(request)) => request,
        Err(rejection) => return body_rejected("unlock-complete", rejection),
    };
    match state
        .fscp_v2_unlock
        .unlock_complete(user.0, request, OffsetDateTime::now_utc())
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

// ── Devices: bundle update + approve v2 (§3.2–§3.4) ────────────────────────

pub async fn put_device_bundle(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path((key_epoch_id, device_uuid)): Path<(Uuid, Uuid)>,
    body: Result<Json<UserDeviceKeyV2Dto>, JsonRejection>,
) -> Response {
    let bundle = match body {
        Ok(Json(bundle)) => bundle,
        Err(rejection) => return body_rejected("device bundle", rejection),
    };
    match state
        .fscp_v2_devices
        .put_bundle(
            user.0,
            key_epoch_id,
            device_uuid,
            bundle,
            OffsetDateTime::now_utc(),
        )
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

/// `GET .../epochs/{keyEpochId}/devices/{deviceUuid}`: owner-scoped read of
/// one stored bundle plus its lifecycle status for the D2D source flow. A
/// foreign or unknown row yields `404` without an existence leak.
pub async fn get_device_bundle(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path((key_epoch_id, device_uuid)): Path<(Uuid, Uuid)>,
) -> Response {
    match state
        .fscp_v2_devices
        .get_device_bundle(user.0, key_epoch_id, device_uuid)
        .await
    {
        Ok(dto) => Json(dto).into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

pub async fn approve_device(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path((key_epoch_id, device_uuid)): Path<(Uuid, Uuid)>,
    body: Result<Json<ApproveDeviceV2RequestDto>, JsonRejection>,
) -> Response {
    let request = match body {
        Ok(Json(request)) => request,
        Err(rejection) => return body_rejected("approve", rejection),
    };
    match state
        .fscp_v2_devices
        .approve(
            user.0,
            key_epoch_id,
            device_uuid,
            request,
            OffsetDateTime::now_utc(),
        )
        .await
    {
        Ok(dto) => Json(dto).into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

/// `POST .../epochs/{keyEpochId}/devices/{deviceUuid}/auto-approve-consent`
/// (fcs2): records a short-lived consent that lets the pending device appear in
/// `pending-devices.autoApproveDeviceUuids` after a fresh step-up.
pub async fn register_auto_approve_consent(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path((key_epoch_id, device_uuid)): Path<(Uuid, Uuid)>,
    body: Result<Json<AutoApproveConsentV2RequestDto>, JsonRejection>,
) -> Response {
    let request = match body {
        Ok(Json(request)) => request,
        Err(rejection) => return body_rejected("auto-approve-consent", rejection),
    };
    match state
        .fscp_v2_devices
        .register_auto_approve_consent(
            user.0,
            key_epoch_id,
            device_uuid,
            request,
            OffsetDateTime::now_utc(),
        )
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

/// `GET .../devices/{deviceId}/approve` (G1): the approve record for the
/// pending-target D2D. Owner-scoped read; another account gets `404` without an
/// existence leak.
pub async fn get_device_approval(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(device_uuid): Path<Uuid>,
) -> Response {
    match state
        .fscp_v2_devices
        .get_approval(user.0, device_uuid)
        .await
    {
        Ok(dto) => Json(dto).into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

// ── Recipient device list (FCS2-5a) ─────────────────────────────────────────

/// `GET .../e2e/users/{userId}/devices` (fcs2): active devices of the
/// recipient's current v2 primary epoch. A foreign or unknown account has no v2
/// epoch and yields an empty list, never `404`.
pub async fn get_user_devices_v2(
    State(state): State<MessagingState>,
    Path(user_uuid): Path<Uuid>,
) -> Response {
    match state.fscp_v2_devices.list_devices(user_uuid).await {
        Ok(dto) => Json(dto).into_response(),
        Err(error) => crate::http::internal(error),
    }
}

// ── Pending device list (D2D source) ───────────────────────────────────────

/// `GET .../e2e/epochs/{keyEpochId}/pending-devices` (fcs2): pending devices of
/// the caller's own account in one epoch. Owner-scoped strictly by
/// `CurrentUser`; an account/epoch without rows yields an empty list, never
/// `404`.
pub async fn list_pending_devices(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path(key_epoch_id): Path<Uuid>,
) -> Response {
    match state
        .fscp_v2_devices
        .list_pending_devices(user.0, key_epoch_id, OffsetDateTime::now_utc())
        .await
    {
        Ok(dto) => Json(dto).into_response(),
        Err(error) => crate::http::internal(error),
    }
}

// ── D2D recovery v2 (§10.4) ─────────────────────────────────────────────────

pub async fn post_recovery_envelope(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path((key_epoch_id, device_uuid)): Path<(Uuid, Uuid)>,
    body: Result<Json<PostDeviceRecoveryEnvelopeRequestDto>, JsonRejection>,
) -> Response {
    let request = match body {
        Ok(Json(request)) => request,
        Err(rejection) => return body_rejected("recover-key", rejection),
    };
    match state
        .fscp_v2_d2d
        .post_envelope(user.0, key_epoch_id, device_uuid, request)
        .await
    {
        Ok(dto) => Json(dto).into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

pub async fn get_recovery_envelope(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Path((key_epoch_id, device_uuid)): Path<(Uuid, Uuid)>,
) -> Response {
    match state
        .fscp_v2_d2d
        .get_envelope(user.0, key_epoch_id, device_uuid)
        .await
    {
        Ok(dto) => Json(dto).into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

// ── Mapping ─────────────────────────────────────────────────────────────────

fn lifecycle_reject(reject: FscpV2LifecycleReject) -> Response {
    let status = StatusCode::from_u16(reject.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let Some(code) = reject.code_str() else {
        return match reject.error() {
            Some(error) => (status, Json(serde_json::json!({ "error": error }))).into_response(),
            None => status.into_response(),
        };
    };
    let mut body = serde_json::json!({ "code": code });
    if let Some(error) = reject.error() {
        body["error"] = serde_json::Value::String(error);
    }
    (status, Json(body)).into_response()
}

fn code_response(code: FscpV2ErrorCode, error: String) -> Response {
    let status = StatusCode::from_u16(code.http_status()).unwrap_or(StatusCode::BAD_REQUEST);
    (
        status,
        Json(serde_json::json!({ "code": code.as_str(), "error": error })),
    )
        .into_response()
}

/// Невалидное тело: §16 не задаёт код для нечитаемого JSON, поэтому отдаём 400
/// без `code` (деталь — в `error`), сохраняя контракт «без записи».
fn body_rejected(scope: &str, rejection: JsonRejection) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(serde_json::json!({ "error": format!("{scope}: {rejection}") })),
    )
        .into_response()
}
