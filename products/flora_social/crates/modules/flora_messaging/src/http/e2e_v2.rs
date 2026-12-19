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
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use flora_messaging_contracts::{
    ApproveDeviceV2RequestDto, AutoApproveConsentV2RequestDto, CreateEpochV2RequestDto,
    FscpV2ErrorCode, HistoryBackupRecordV2Dto, PostDeviceRecoveryEnvelopeRequestDto,
    PreKeyLeaseRequestV2Dto, PutKeyBackupV2RequestDto, RecoveryBackupV2Dto,
    UnlockCompleteV2RequestDto, UserDeviceKeyV2Dto,
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application::fscp_v2::{FscpV2LeaseReject, FscpV2LifecycleReject, VerifiedV2Device};
use crate::http::device_proof::DeviceProofContext;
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

// ── Backup / recovery (§10) ──────────────────────────────────────────────

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceUuidQuery {
    #[serde(default, alias = "device_uuid")]
    pub device_uuid: Option<String>,
}

fn optional_device_uuid(raw: Option<&str>) -> Result<Option<Uuid>, Response> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) => Uuid::parse_str(value).map(Some).map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "error": "deviceUuid must be a valid UUID."
                })),
            )
                .into_response()
        }),
    }
}

fn forbidden_proof(message: &'static str) -> Response {
    (
        StatusCode::FORBIDDEN,
        Json(serde_json::json!({ "error": message })),
    )
        .into_response()
}

fn verified_proof(
    proof: Option<&Extension<DeviceProofContext>>,
) -> Result<Option<VerifiedV2Device>, Response> {
    match proof {
        None => Ok(None),
        Some(Extension(context)) if !context.enforced => Ok(None),
        Some(Extension(context)) => context
            .verified
            .map(Some)
            .ok_or_else(|| forbidden_proof("Device proof is required.")),
    }
}

fn require_bound_proof(
    proof: Option<&Extension<DeviceProofContext>>,
    expected_device_uuid: Uuid,
    mismatch_message: &'static str,
) -> Result<Option<VerifiedV2Device>, Response> {
    let Some(verified) = verified_proof(proof)? else {
        return Ok(None);
    };
    if verified.device_uuid != expected_device_uuid {
        return Err(forbidden_proof(mismatch_message));
    }
    Ok(Some(verified))
}

fn resolve_backup_device_uuid(
    raw_query: Option<&str>,
    proof: Option<&Extension<DeviceProofContext>>,
) -> Result<Option<Uuid>, Response> {
    let requested = optional_device_uuid(raw_query)?;
    let Some(verified) = verified_proof(proof)? else {
        return Ok(requested);
    };
    if let Some(requested) = requested {
        if requested != verified.device_uuid {
            return Err(forbidden_proof(
                "deviceUuid does not match the verified device.",
            ));
        }
    }
    Ok(Some(verified.device_uuid))
}

pub async fn get_key_backup(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Query(query): Query<DeviceUuidQuery>,
    proof: Option<Extension<DeviceProofContext>>,
) -> Response {
    let device_uuid = match resolve_backup_device_uuid(query.device_uuid.as_deref(), proof.as_ref())
    {
        Ok(device_uuid) => device_uuid,
        Err(response) => return response,
    };
    match state
        .fscp_v2_backup
        .get_key_backup_for_device(user.0, device_uuid)
        .await
    {
        Ok(dto) => Json(dto).into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

pub async fn put_key_backup(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Query(query): Query<DeviceUuidQuery>,
    proof: Option<Extension<DeviceProofContext>>,
    body: Result<Json<PutKeyBackupV2RequestDto>, JsonRejection>,
) -> Response {
    let device_uuid = match resolve_backup_device_uuid(query.device_uuid.as_deref(), proof.as_ref())
    {
        Ok(device_uuid) => device_uuid,
        Err(response) => return response,
    };
    let request = match body {
        Ok(Json(request)) => request,
        Err(rejection) => return body_rejected("key-backup", rejection),
    };
    match state
        .fscp_v2_backup
        .put_key_backup_for_device(user.0, request, OffsetDateTime::now_utc(), device_uuid)
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

pub async fn get_history_backup(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Query(query): Query<DeviceUuidQuery>,
    proof: Option<Extension<DeviceProofContext>>,
) -> Response {
    let device_uuid = match resolve_backup_device_uuid(query.device_uuid.as_deref(), proof.as_ref())
    {
        Ok(device_uuid) => device_uuid,
        Err(response) => return response,
    };
    match state
        .fscp_v2_backup
        .get_history_backup_for_device(user.0, device_uuid)
        .await
    {
        Ok(dto) => Json(dto).into_response(),
        Err(reject) => lifecycle_reject(reject),
    }
}

pub async fn put_history_backup(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Query(query): Query<DeviceUuidQuery>,
    proof: Option<Extension<DeviceProofContext>>,
    body: Result<Json<HistoryBackupRecordV2Dto>, JsonRejection>,
) -> Response {
    let device_uuid = match resolve_backup_device_uuid(query.device_uuid.as_deref(), proof.as_ref())
    {
        Ok(device_uuid) => device_uuid,
        Err(response) => return response,
    };
    let record = match body {
        Ok(Json(record)) => record,
        Err(rejection) => return body_rejected("history-backup", rejection),
    };
    match state
        .fscp_v2_backup
        .put_history_backup_for_device(user.0, record, OffsetDateTime::now_utc(), device_uuid)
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
    proof: Option<Extension<DeviceProofContext>>,
    body: Result<Json<ApproveDeviceV2RequestDto>, JsonRejection>,
) -> Response {
    let request = match body {
        Ok(Json(request)) => request,
        Err(rejection) => return body_rejected("approve", rejection),
    };
    if let Err(response) = require_bound_proof(
        proof.as_ref(),
        request.approving_device_uuid,
        "Device proof does not match approvingDeviceUuid.",
    ) {
        return response;
    }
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
    proof: Option<Extension<DeviceProofContext>>,
    body: Result<Json<AutoApproveConsentV2RequestDto>, JsonRejection>,
) -> Response {
    let request = match body {
        Ok(Json(request)) => request,
        Err(rejection) => return body_rejected("auto-approve-consent", rejection),
    };
    if let Err(response) = require_bound_proof(
        proof.as_ref(),
        device_uuid,
        "Device proof does not match the deviceUuid in the route.",
    ) {
        return response;
    }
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
    proof: Option<Extension<DeviceProofContext>>,
    body: Result<Json<PostDeviceRecoveryEnvelopeRequestDto>, JsonRejection>,
) -> Response {
    let request = match body {
        Ok(Json(request)) => request,
        Err(rejection) => return body_rejected("recover-key", rejection),
    };
    let verified = match verified_proof(proof.as_ref()) {
        Ok(verified) => verified,
        Err(response) => return response,
    };
    if let Some(verified) = verified {
        if let Some(source) = request
            .envelope
            .get("sourceDeviceUuid")
            .and_then(serde_json::Value::as_str)
        {
            let matches = Uuid::parse_str(source.trim())
                .map(|source_uuid| source_uuid == verified.device_uuid)
                .unwrap_or(false);
            if !matches {
                return forbidden_proof(
                    "Device proof does not match the recovery envelope source.",
                );
            }
        }
        match state
            .fscp_v2_proof
            .is_trusted(user.0, verified.device_uuid)
            .await
        {
            Ok(true) => {}
            Ok(false) => {
                return forbidden_proof("Source device is not trusted for device recovery.");
            }
            Err(reject) => return crate::http::device_proof::rejection_response(reject),
        }
    }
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
    proof: Option<Extension<DeviceProofContext>>,
) -> Response {
    if let Err(response) = require_bound_proof(
        proof.as_ref(),
        device_uuid,
        "Device proof does not match the deviceUuid in the route.",
    ) {
        return response;
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_device_uuid_uses_verified_device_and_rejects_query_mismatch() {
        let user = Uuid::now_v7();
        let verified = Uuid::now_v7();
        let other = Uuid::now_v7();
        let verified_string = verified.to_string();
        let other_string = other.to_string();
        let context = Extension(DeviceProofContext {
            verified: Some(VerifiedV2Device {
                user_uuid: user,
                device_uuid: verified,
            }),
            enforced: true,
        });

        assert_eq!(
            resolve_backup_device_uuid(None, None).expect("legacy"),
            None
        );
        assert_eq!(
            resolve_backup_device_uuid(Some("not-a-uuid"), None)
                .expect_err("invalid")
                .status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            resolve_backup_device_uuid(Some(&other_string), None).expect("legacy query"),
            Some(other)
        );
        assert_eq!(
            resolve_backup_device_uuid(None, Some(&context)).expect("verified"),
            Some(verified)
        );
        assert_eq!(
            resolve_backup_device_uuid(Some(&verified_string), Some(&context)).expect("matching"),
            Some(verified)
        );
        assert_eq!(
            resolve_backup_device_uuid(Some(&other_string), Some(&context))
                .expect_err("mismatch")
                .status(),
            StatusCode::FORBIDDEN
        );

        let missing = Extension(DeviceProofContext {
            verified: None,
            enforced: true,
        });
        assert_eq!(
            resolve_backup_device_uuid(None, Some(&missing))
                .expect_err("missing")
                .status(),
            StatusCode::FORBIDDEN
        );
    }

    #[test]
    fn trust_grant_proof_must_match_the_bound_device() {
        let user = Uuid::now_v7();
        let expected = Uuid::now_v7();
        let other = Uuid::now_v7();
        let matching = Extension(DeviceProofContext {
            verified: Some(VerifiedV2Device {
                user_uuid: user,
                device_uuid: expected,
            }),
            enforced: true,
        });

        assert!(
            require_bound_proof(Some(&matching), expected, "mismatch")
                .expect("matching")
                .is_some()
        );
        assert_eq!(
            require_bound_proof(Some(&matching), other, "mismatch")
                .expect_err("mismatch")
                .status(),
            StatusCode::FORBIDDEN
        );

        let missing = Extension(DeviceProofContext {
            verified: None,
            enforced: true,
        });
        assert_eq!(
            require_bound_proof(Some(&missing), expected, "mismatch")
                .expect_err("missing")
                .status(),
            StatusCode::FORBIDDEN
        );

        assert!(
            require_bound_proof(None, expected, "mismatch")
                .expect("legacy")
                .is_none()
        );
        let not_enforced = Extension(DeviceProofContext {
            verified: None,
            enforced: false,
        });
        assert!(
            require_bound_proof(Some(&not_enforced), expected, "mismatch")
                .expect("legacy")
                .is_none()
        );
    }
}
