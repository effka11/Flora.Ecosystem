//! `POST .../epochs` v2 (`fscp_v2.md` §3.5–§3.7; D18/D21/D29/D32/D41/D46).
//!
//! Один DTO и один эндпоинт на три сценария; их различает серверное состояние:
//! * cutover bootstrap существующего v1-аккаунта без v2 primary epoch — из `Active`
//!   требуется fresh step-up (D29, порт Auth), из `Locked`/`ActiveNewEpoch` —
//!   fresh recovery (`accountRecoverySessionId`);
//! * initial epoch нового v2-аккаунта `not_initialized → active` (D32) — без step-up,
//!   идемпотентность и UX обязательны;
//! * normal rotation `Locked` с существующей v2 primary (D41): старая primary →
//!   `locked`, её устройства → `revoked`, новый genesis-device active.
//!
//! Отдельных signature-полей нет (D46): проверяются `deviceSignature` и
//! `accountIdentity.signature` полного active `newDeviceKeyBundle`. Любой отказ —
//! без записи epoch/backup/device.

use std::sync::Arc;

use flora_messaging_contracts::{
    CreateEpochV2RequestDto, EpochStatusV2, FSCP_V2_MAX_BACKUP_BYTES,
    FSCP_V2_MAX_DEVICE_BUNDLE_BYTES, FSCP_V2_MAX_ONE_TIME_PREKEYS, FscpV2ErrorCode, KeyBackupV2Dto,
};
use fscp_core::v2::backup::{BackupAadInputV2, BackupKdfParamsV2, backup_aad_v2};
use fscp_core::v2::bundle::verify_active_device_bundle_v2;
use fscp_core::v2::canonical::canonical_json_v2_bytes;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application::fscp_v2::error::{
    FscpV2LifecycleReject, epochs_not_allowed, lifecycle_internal, reject_from_backup,
};
use crate::application::fscp_v2::recovery_gate::RecoverySessionGate;
use crate::application::fscp_v2::step_up::StepUpGate;
use crate::application::fscp_v2::types::{
    FscpV2EpochIdentityWrite, FscpV2EpochWrite, FscpV2EpochWriteOutcome, FscpV2GenesisDevice,
    FscpV2Idempotency, FscpV2KeyBackupWrite, FscpV2StateTransition, FscpV2Store,
};

/// Идемпотентность `POST epochs` v2 (§3.6/§3.7).
pub const EPOCHS_V2_IDEMPOTENCY_SCOPE: &str = "fscp-v2-epochs";

/// `POST .../epochs` v2.
pub struct FscpV2EpochService {
    store: Arc<dyn FscpV2Store>,
    step_up: Arc<StepUpGate>,
    recovery: Arc<RecoverySessionGate>,
}

impl FscpV2EpochService {
    pub fn new(
        store: Arc<dyn FscpV2Store>,
        step_up: Arc<StepUpGate>,
        recovery: Arc<RecoverySessionGate>,
    ) -> Self {
        Self {
            store,
            step_up,
            recovery,
        }
    }

    /// Полный §3.5–§3.7 проход. `now` — серверное время (в тестах фиксировано).
    pub async fn create_epoch(
        &self,
        user_uuid: Uuid,
        request: CreateEpochV2RequestDto,
        now: OffsetDateTime,
    ) -> Result<(), FscpV2LifecycleReject> {
        // 1. Обязательные идентификаторы (§3.5/§3.6): nil → 400 без §16-кода.
        if request.idempotency_key.is_nil()
            || request.ux_confirmation_id.is_nil()
            || request.new_key_epoch_id.is_nil()
            || request.new_device_key_id.is_nil()
        {
            return Err(FscpV2LifecycleReject::BadRequest(
                "idempotencyKey, uxConfirmationId, newKeyEpochId and newDeviceKeyId are required."
                    .into(),
            ));
        }

        // 2. Backup v2: версия/user/primary/KDF/AEAD/revision. Остальное — ниже, после
        // idempotency и state (exact replay не должен зависеть от step-up).
        validate_backup_header(&request.key_backup, user_uuid, request.new_key_epoch_id)?;
        let backup_json = serde_json::to_value(&request.key_backup)
            .map_err(|error| lifecycle_internal(format!("keyBackup json: {error}")))?;
        let backup_canonical = canonical_json_v2_bytes(&backup_json)
            .map_err(|error| lifecycle_internal(format!("keyBackup canonical: {error}")))?;
        if backup_canonical.len() > FSCP_V2_MAX_BACKUP_BYTES {
            return Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupTooLarge,
            ));
        }

        // 3. Активный bundle нового genesis-устройства: full v2 active (§3.2, D21/D46).
        let bundle_value = serde_json::to_value(&request.new_device_key_bundle)
            .map_err(|error| lifecycle_internal(format!("newDeviceKeyBundle json: {error}")))?;
        let bundle_canonical = canonical_json_v2_bytes(&bundle_value).map_err(|error| {
            lifecycle_internal(format!("newDeviceKeyBundle canonical: {error}"))
        })?;
        if bundle_canonical.len() > FSCP_V2_MAX_DEVICE_BUNDLE_BYTES {
            return Err(FscpV2LifecycleReject::BadRequest(
                "newDeviceKeyBundle exceeds FSCP_V2_MAX_DEVICE_BUNDLE_BYTES.".into(),
            ));
        }
        let verified = verify_active_device_bundle_v2(&bundle_value).map_err(|error| {
            FscpV2LifecycleReject::BadRequest(format!("newDeviceKeyBundle: {error}"))
        })?;
        validate_new_device(&request, user_uuid, &verified)?;
        if verified.one_time_pre_key_count > FSCP_V2_MAX_ONE_TIME_PREKEYS {
            return Err(FscpV2LifecycleReject::BadRequest(
                "newDeviceKeyBundle.oneTimePreKeys exceeds the pool cap.".into(),
            ));
        }

        let body_hash = epoch_body_hash(&request, &backup_canonical, &bundle_canonical);
        // 4. Exact replay: сохранённый результат возвращается до state/step-up.
        match self
            .store
            .idempotency(
                user_uuid,
                request.idempotency_key,
                EPOCHS_V2_IDEMPOTENCY_SCOPE,
                &body_hash,
                now,
            )
            .await
            .map_err(lifecycle_internal)?
        {
            FscpV2Idempotency::Replay => return Ok(()),
            FscpV2Idempotency::Conflict => return Err(epochs_not_allowed()),
            FscpV2Idempotency::NotSeen => {}
        }

        // 5. Account FSM and the existing v2 primary decide the branch.
        let state = self
            .store
            .account_state(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let state_name = state
            .as_ref()
            .map(|state| state.state.as_str())
            .unwrap_or("NotInitialized");
        if state.as_ref().is_some_and(|state| state.freeze) || state_name == "Frozen" {
            return Err(epochs_not_allowed());
        }
        let epochs = self
            .store
            .epoch_records(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let previous_primary = epochs
            .iter()
            .find(|epoch| epoch.is_primary)
            .map(|epoch| epoch.key_epoch_id);
        if epochs
            .iter()
            .any(|epoch| epoch.key_epoch_id == request.new_key_epoch_id)
        {
            // `newKeyEpochId` уже существует: повтор без того же idempotency key.
            return Err(epochs_not_allowed());
        }

        // 6. Fresh Auth proof for the recovery paths, **before** the FSM branch and
        // before any write (§3.5/§3.7, D29/D41): a non-nil id is not a proof — the
        // Auth-owned verifier decides `Invalid`/`Expired`/`Unavailable`.
        let needs_recovery = matches!(
            (previous_primary.is_some(), state_name),
            (true, "Locked") | (false, "Locked" | "ActiveNewEpoch")
        );
        if needs_recovery {
            let session_id = request
                .account_recovery_session_id
                .filter(|id| !id.is_nil())
                .ok_or_else(|| {
                    FscpV2LifecycleReject::BadRequest(
                        "accountRecoverySessionId is required for the recovery paths.".into(),
                    )
                })?;
            self.recovery.require(user_uuid, session_id).await?;
        }

        match (previous_primary, state_name) {
            // Normal v2 rotation (§3.7, D41): fresh account recovery.
            (Some(_), "Locked") => {}
            (Some(_), "Recovering" | "Frozen" | "Rotating") => {
                return Err(epochs_not_allowed());
            }
            (Some(_), _) => {
                // Повтор/second bootstrap при уже созданной v2 primary epoch.
                return Err(epochs_not_allowed());
            }
            // Cutover bootstrap из `active`: fresh step-up (D29).
            (None, "Active") => {
                self.step_up
                    .require_step_up(user_uuid, request.step_up_token.as_deref())
                    .await
                    .map_err(FscpV2LifecycleReject::Code)?;
            }
            // Cutover bootstrap from `locked`/`active_new_epoch`: fresh recovery
            // (checked above, before the branch).
            (None, "Locked" | "ActiveNewEpoch") => {}
            // New v2 account init (D32): без step-up и recovery session.
            (None, "NotInitialized") => {}
            (None, "Recovering" | "Frozen" | "Rotating") => return Err(epochs_not_allowed()),
            (None, _) => return Err(epochs_not_allowed()),
        }

        // FSM-переход той же транзакции (§3.5–§3.7; `e2e_security.md` FSM):
        // init `not_initialized -> active`; bootstrap/rotation `locked -> active_new_epoch`.
        // `Active`/`ActiveNewEpoch` без смены состояния — переход не пишется.
        let state_transition = match (previous_primary, state_name) {
            (None, "NotInitialized") => Some(FscpV2StateTransition {
                from: state.as_ref().map(|state| state.state.clone()),
                to: "Active",
            }),
            (Some(_), "Locked") | (None, "Locked") => Some(FscpV2StateTransition {
                from: Some("Locked".to_string()),
                to: "ActiveNewEpoch",
            }),
            _ => None,
        };

        let new_identity = FscpV2EpochIdentityWrite {
            key_epoch_id: request.new_key_epoch_id,
            status: EpochStatusV2::Active,
            ed25519_public_key_base64_url: request
                .new_epoch_account_identity_public_key_base64_url
                .clone(),
            ml_dsa65_public_key_base64_url: request
                .new_epoch_account_identity_ml_dsa65_public_key_base64_url
                .clone(),
        };

        let backup = FscpV2KeyBackupWrite {
            user_uuid,
            primary_key_epoch_id: request.new_key_epoch_id,
            backup_key_id: request.key_backup.backup_key_id,
            backup_revision: request.key_backup.backup_revision,
            epoch_set_revision: request.key_backup.epoch_set_revision,
            epoch_set_hash_base64_url: request.key_backup.epoch_set_hash_base64_url.clone(),
            record_canonical_json: String::from_utf8(backup_canonical)
                .map_err(|error| lifecycle_internal(error.to_string()))?,
            identities: Vec::new(),
            now,
        };

        let outcome = self
            .store
            .create_epoch(FscpV2EpochWrite {
                user_uuid,
                new_key_epoch_id: request.new_key_epoch_id,
                new_identity,
                previous_primary,
                backup,
                genesis_device: FscpV2GenesisDevice {
                    device_uuid: verified.device_uuid,
                    device_key_id: verified.device_key_id,
                    bundle_canonical_json: String::from_utf8(bundle_canonical)
                        .map_err(|error| lifecycle_internal(error.to_string()))?,
                    bundle_revision: verified.bundle_revision,
                },
                state_transition,
                idempotency_key: request.idempotency_key,
                idempotency_body_hash: body_hash,
                now,
            })
            .await
            .map_err(lifecycle_internal)?;

        match outcome {
            FscpV2EpochWriteOutcome::Created | FscpV2EpochWriteOutcome::Idempotent => Ok(()),
            FscpV2EpochWriteOutcome::NotAllowed => Err(epochs_not_allowed()),
            FscpV2EpochWriteOutcome::IdentityConflict => Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupIdentityConflict,
            )),
            FscpV2EpochWriteOutcome::RevisionConflict => Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupRevisionConflict,
            )),
        }
    }
}

/// §3.5/§3.6/§3.7 backup-поля до state-проверок.
fn validate_backup_header(
    key_backup: &KeyBackupV2Dto,
    user_uuid: Uuid,
    new_key_epoch_id: Uuid,
) -> Result<(), FscpV2LifecycleReject> {
    if key_backup.version != 2 || key_backup.backup_format_version != 2 {
        return Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupUnsupportedVersion,
        ));
    }
    if key_backup.user_uuid != user_uuid {
        return Err(FscpV2LifecycleReject::Forbidden(
            "keyBackup.userUuid does not match the authenticated user.".into(),
        ));
    }
    if key_backup.primary_key_epoch_id != new_key_epoch_id {
        return Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupEpochMismatch,
        ));
    }
    if key_backup.backup_key_id.is_nil() {
        return Err(FscpV2LifecycleReject::BadRequest(
            "keyBackup.backupKeyId must not be nil.".into(),
        ));
    }
    // A new v2 primary epoch starts at watermark 0, `backupRevision` 1
    // (D26/D35/D45) and `epochSetRevision` 1 (§3.7/D41).
    if key_backup.backup_revision != 1 || key_backup.epoch_set_revision != 1 {
        return Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupRevisionConflict,
        ));
    }
    let kdf = BackupKdfParamsV2 {
        name: &key_backup.kdf.name,
        memory_kib: u32::try_from(key_backup.kdf.memory_ki_b)
            .map_err(|_| FscpV2LifecycleReject::Code(FscpV2ErrorCode::KeyBackupKdfNotAllowed))?,
        iterations: u32::try_from(key_backup.kdf.iterations)
            .map_err(|_| FscpV2LifecycleReject::Code(FscpV2ErrorCode::KeyBackupKdfNotAllowed))?,
        parallelism: u32::try_from(key_backup.kdf.parallelism)
            .map_err(|_| FscpV2LifecycleReject::Code(FscpV2ErrorCode::KeyBackupKdfNotAllowed))?,
        salt_base64_url: &key_backup.kdf.salt_base64_url,
    };
    backup_aad_v2(&BackupAadInputV2 {
        user_uuid: &key_backup.user_uuid.to_string(),
        backup_revision: key_backup.backup_revision,
        backup_key_id: &key_backup.backup_key_id.to_string(),
        primary_key_epoch_id: &key_backup.primary_key_epoch_id.to_string(),
        epoch_set_revision: key_backup.epoch_set_revision,
        epoch_set_hash_base64_url: &key_backup.epoch_set_hash_base64_url,
        kdf,
        aead_name: &key_backup.aead.name,
    })
    .map_err(|error| reject_from_backup(&error, false))?;
    Ok(())
}

/// `newDeviceKeyBundle` = genesis-device новой epoch: обе подписи (проверены выше),
/// identity = identity новой epoch, ids совпадают с запросом (D21/D46).
fn validate_new_device(
    request: &CreateEpochV2RequestDto,
    user_uuid: Uuid,
    verified: &fscp_core::v2::bundle::VerifiedDeviceBundleV2,
) -> Result<(), FscpV2LifecycleReject> {
    let bad = |detail: &str| FscpV2LifecycleReject::BadRequest(detail.to_string());
    if verified.user_uuid != user_uuid {
        return Err(FscpV2LifecycleReject::Forbidden(
            "newDeviceKeyBundle.userUuid does not match the authenticated user.".into(),
        ));
    }
    if verified.key_epoch_id != request.new_key_epoch_id {
        return Err(bad("newDeviceKeyBundle.keyEpochId != newKeyEpochId"));
    }
    if verified.device_key_id != request.new_device_key_id {
        return Err(bad("newDeviceKeyBundle.deviceKeyId != newDeviceKeyId"));
    }
    if verified.bundle_revision != 1 {
        return Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupRevisionConflict,
        ));
    }
    let expected_ed25519 = fscp_core::v2::ids::decode_base64url_strict_v2(
        &request.new_epoch_account_identity_public_key_base64_url,
    )
    .map_err(|_| bad("newEpochAccountIdentityPublicKeyBase64Url is not base64url"))?;
    let expected_ml_dsa = fscp_core::v2::ids::decode_base64url_strict_v2(
        &request.new_epoch_account_identity_ml_dsa65_public_key_base64_url,
    )
    .map_err(|_| bad("newEpochAccountIdentityMlDsa65PublicKeyBase64Url is not base64url"))?;
    if verified.account_identity_ed25519_public_key.as_slice() != expected_ed25519.as_slice()
        || verified.account_identity_ml_dsa_65_public_key != expected_ml_dsa
    {
        return Err(bad(
            "newDeviceKeyBundle.accountIdentity does not match the new epoch identity",
        ));
    }
    Ok(())
}

/// Стабильный hash значимых полей запроса (step-up token исключён: retry может
/// прийти с новым токеном; `accountRecoverySessionId` входит — он часть операции).
fn epoch_body_hash(
    request: &CreateEpochV2RequestDto,
    backup_canonical: &[u8],
    bundle_canonical: &[u8],
) -> String {
    let value = serde_json::json!({
        "newKeyEpochId": request.new_key_epoch_id.to_string(),
        "newEpochAccountIdentityPublicKeyBase64Url": request.new_epoch_account_identity_public_key_base64_url,
        "newEpochAccountIdentityMlDsa65PublicKeyBase64Url": request.new_epoch_account_identity_ml_dsa65_public_key_base64_url,
        "newDeviceKeyId": request.new_device_key_id.to_string(),
        "uxConfirmationId": request.ux_confirmation_id.to_string(),
        "accountRecoverySessionId": request.account_recovery_session_id.map(|id| id.to_string()),
        "newDeviceKeyBundleHashBase64Url": fscp_core::v2::backup::new_device_key_bundle_hash_v2(bundle_canonical),
        "keyBackupHashBase64Url": fscp_core::v2::backup::new_device_key_bundle_hash_v2(backup_canonical),
    });
    let canonical = canonical_json_v2_bytes(&value).unwrap_or_default();
    hex::encode(Sha256::digest(canonical))
}
