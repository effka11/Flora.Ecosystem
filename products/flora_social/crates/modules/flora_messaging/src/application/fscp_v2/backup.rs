//! Key/recovery backup v2 GET/PUT (`fscp_v2.md` §10.1–§10.3; D26/D33/D35/D44/D45/D62).
//!
//! Сервер **не расшифровывает** `ciphertextBase64Url`: проверяются версия, KDF/AEAD
//! metadata, canonical-размер outer-записи, `epochSetManifest`/`epochSetHash`
//! (byte-equality), current primary epoch, watermark/CAS и identity companions.
//! Plaintext-лимиты (8 MiB / 4 MiB epoch / 96 KiB session / 256 sessions) —
//! client-enforced (D56/D62): сервер без decrypt их не видит и не подменяет
//! проверку клиента.
//!
//! Любой отказ — без записи: CAS ревизии, identity upserts и watermark обновляются
//! одной транзакцией store'а, а все проверки идут до неё.

use std::sync::Arc;

use flora_auth_contracts::{DeviceApprovalPolicy, TrustedDeviceVerifier};
use flora_messaging_contracts::{
    AeadParamsDto, EpochSetManifestV2Dto, EpochStatusV2, FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION,
    FSCP_V2_HISTORY_KDF_MAX_ITERATIONS, FSCP_V2_HISTORY_KDF_MAX_MEMORY_KIB,
    FSCP_V2_HISTORY_KDF_MIN_ITERATIONS, FSCP_V2_HISTORY_KDF_MIN_MEMORY_KIB,
    FSCP_V2_HISTORY_KDF_PARALLELISM, FSCP_V2_HISTORY_NONCE_BYTES, FSCP_V2_HISTORY_SALT_BYTES,
    FSCP_V2_MAX_BACKUP_BYTES, FSCP_V2_MAX_HISTORY_BACKUP_BYTES, GetHistoryBackupV2ResponseDto,
    GetKeyBackupV2ResponseDto, GetRecoveryBackupV2ResponseDto, HistoryBackupRecordV2Dto,
    KdfParamsDto, KeyBackupV2Dto, KeyBackupWatermarkV2Dto, PutKeyBackupV2RequestDto,
    RecoveryBackupV2Dto,
};
use flora_shared::time_fmt::format_utc_millis;
use fscp_core::v2::backup::{
    BackupAadInputV2, BackupErrorV2, BackupKdfParamsV2, EpochSetEntryV2, backup_aad_v2,
    epoch_set_hash_v2, recovery_aad_v2,
};
use fscp_core::v2::canonical::canonical_json_v2_bytes;
use fscp_core::v2::ids::decode_base64url_strict_v2;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application::fscp_v2::error::{
    FscpV2LifecycleReject, lifecycle_internal, reject_from_backup,
};
use crate::application::fscp_v2::types::{
    FscpV2EpochIdentityWrite, FscpV2EpochRecord, FscpV2HistoryBackupWrite,
    FscpV2HistoryWriteOutcome, FscpV2KeyBackupWrite, FscpV2RecoveryBackupWrite, FscpV2Store,
    FscpV2WriteOutcome,
};
use crate::infrastructure::E2eProofTokens;

/// Один `keyEpochs[]` manifest-элемент в форме §10.1 commitment.
struct ManifestEntry {
    key_epoch_id: Uuid,
    status: EpochStatusV2,
    ed25519: String,
    ml_dsa65: String,
}

/// v2 backup/recovery GET/PUT.
pub struct FscpV2BackupService {
    store: Arc<dyn FscpV2Store>,
    tokens: Arc<E2eProofTokens>,
    device_approval_policy: Option<Arc<dyn DeviceApprovalPolicy>>,
    trusted_devices: Option<Arc<dyn TrustedDeviceVerifier>>,
}

impl FscpV2BackupService {
    pub fn new(store: Arc<dyn FscpV2Store>, tokens: Arc<E2eProofTokens>) -> Self {
        Self {
            store,
            tokens,
            device_approval_policy: None,
            trusted_devices: None,
        }
    }

    pub fn with_device_protection(
        mut self,
        policy: Option<Arc<dyn DeviceApprovalPolicy>>,
        trusted_devices: Option<Arc<dyn TrustedDeviceVerifier>>,
    ) -> Self {
        self.device_approval_policy = policy;
        self.trusted_devices = trusted_devices;
        self
    }

    /// History protection (which chat protection implies) denies backup
    /// ciphertext to untrusted devices; without protection the legacy
    /// account-scoped read/write stays unchanged.
    async fn require_protected_device(
        &self,
        user_uuid: Uuid,
        device_uuid: Option<Uuid>,
    ) -> Result<(), FscpV2LifecycleReject> {
        let Some(policy) = &self.device_approval_policy else {
            return Ok(());
        };
        let protected = policy
            .requires_new_device_approval(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        if !protected {
            return Ok(());
        }
        let Some(device_uuid) = device_uuid else {
            return Err(FscpV2LifecycleReject::Forbidden(
                "deviceUuid is required while history protection is enabled.".into(),
            ));
        };
        let trusted = match &self.trusted_devices {
            Some(verifier) => verifier
                .is_trusted_device(user_uuid, device_uuid)
                .await
                .map_err(lifecycle_internal)?,
            None => false,
        };
        if trusted {
            Ok(())
        } else {
            Err(FscpV2LifecycleReject::Forbidden(
                "device is not trusted for history access.".into(),
            ))
        }
    }

    /// `GET .../key-backup` v2: opaque record текущей primary epoch + watermark.
    pub async fn get_key_backup(
        &self,
        user_uuid: Uuid,
    ) -> Result<GetKeyBackupV2ResponseDto, FscpV2LifecycleReject> {
        self.get_key_backup_for_device(user_uuid, None).await
    }

    pub async fn get_key_backup_for_device(
        &self,
        user_uuid: Uuid,
        device_uuid: Option<Uuid>,
    ) -> Result<GetKeyBackupV2ResponseDto, FscpV2LifecycleReject> {
        self.require_protected_device(user_uuid, device_uuid)
            .await?;
        let primary = self.primary_epoch(user_uuid).await?;
        let Some(stored) = self
            .store
            .key_backup(user_uuid)
            .await
            .map_err(lifecycle_internal)?
        else {
            return Err(FscpV2LifecycleReject::NotFound(
                "Key backup v2 not found.".into(),
            ));
        };
        let key_backup: KeyBackupV2Dto = serde_json::from_str(&stored.record_canonical_json)
            .map_err(|error| lifecycle_internal(format!("stored key backup: {error}")))?;
        Ok(GetKeyBackupV2ResponseDto {
            key_backup,
            watermark: watermark_dto(&primary),
        })
    }

    /// `PUT .../key-backup` v2 (`{ keyBackup, epochSetManifest }`, D45).
    ///
    /// Порядок: user/version → KDF/AEAD + AAD-поля → outer 12 MiB → manifest
    /// (`primary`/`epochSetRevision`, sorted/unique, `epochSetHash` byte-equality) →
    /// FSM → current primary → watermark/CAS → identity companions → атомарная запись.
    pub async fn put_key_backup(
        &self,
        user_uuid: Uuid,
        request: PutKeyBackupV2RequestDto,
        now: OffsetDateTime,
    ) -> Result<(), FscpV2LifecycleReject> {
        self.put_key_backup_for_device(user_uuid, request, now, None)
            .await
    }

    pub async fn put_key_backup_for_device(
        &self,
        user_uuid: Uuid,
        request: PutKeyBackupV2RequestDto,
        now: OffsetDateTime,
        device_uuid: Option<Uuid>,
    ) -> Result<(), FscpV2LifecycleReject> {
        self.require_protected_device(user_uuid, device_uuid)
            .await?;
        let key_backup = &request.key_backup;
        if key_backup.user_uuid != user_uuid {
            return Err(FscpV2LifecycleReject::Forbidden(
                "keyBackup.userUuid does not match the authenticated user.".into(),
            ));
        }
        validate_key_backup_header(key_backup)?;

        let canonical = canonical_bytes(key_backup)?;
        if canonical.len() > FSCP_V2_MAX_BACKUP_BYTES {
            return Err(FscpV2LifecycleReject::Code(
                flora_messaging_contracts::FscpV2ErrorCode::KeyBackupTooLarge,
            ));
        }

        let entries = manifest_entries(&request.epoch_set_manifest, key_backup)?;

        let state = self
            .store
            .account_state(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        reject_locked_or_frozen(state.as_ref(), false)?;
        reject_recovering(state.as_ref())?;

        let epochs = self
            .store
            .epoch_records(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let Some(primary) = epochs.iter().find(|epoch| epoch.is_primary) else {
            return Err(FscpV2LifecycleReject::Code(
                flora_messaging_contracts::FscpV2ErrorCode::KeyBackupEpochMismatch,
            ));
        };
        if primary.key_epoch_id != key_backup.primary_key_epoch_id {
            return Err(FscpV2LifecycleReject::Code(
                flora_messaging_contracts::FscpV2ErrorCode::KeyBackupEpochMismatch,
            ));
        }

        let stored = self
            .store
            .key_backup(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        check_key_revision(key_backup, primary, stored.as_ref())?;

        for entry in &entries {
            let Some(existing) = epochs
                .iter()
                .find(|epoch| epoch.key_epoch_id == entry.key_epoch_id)
            else {
                continue;
            };
            if existing.ed25519_public_key_base64_url != entry.ed25519
                || existing.ml_dsa65_public_key_base64_url != entry.ml_dsa65
            {
                // D54: смена любой половины identity для того же epoch — rebind.
                return Err(FscpV2LifecycleReject::Code(
                    flora_messaging_contracts::FscpV2ErrorCode::KeyBackupIdentityConflict,
                ));
            }
        }

        let identities = entries
            .iter()
            .map(|entry| FscpV2EpochIdentityWrite {
                key_epoch_id: entry.key_epoch_id,
                status: entry.status,
                ed25519_public_key_base64_url: entry.ed25519.clone(),
                ml_dsa65_public_key_base64_url: entry.ml_dsa65.clone(),
            })
            .collect();

        let outcome = self
            .store
            .put_key_backup(FscpV2KeyBackupWrite {
                user_uuid,
                primary_key_epoch_id: key_backup.primary_key_epoch_id,
                backup_key_id: key_backup.backup_key_id,
                backup_revision: key_backup.backup_revision,
                epoch_set_revision: key_backup.epoch_set_revision,
                epoch_set_hash_base64_url: key_backup.epoch_set_hash_base64_url.clone(),
                record_canonical_json: String::from_utf8(canonical)
                    .map_err(|error| lifecycle_internal(error.to_string()))?,
                identities,
                now,
            })
            .await
            .map_err(lifecycle_internal)?;
        map_key_write_outcome(outcome)
    }

    /// `GET .../history-backup` v2: one opaque encrypted-history record per account.
    pub async fn get_history_backup(
        &self,
        user_uuid: Uuid,
    ) -> Result<GetHistoryBackupV2ResponseDto, FscpV2LifecycleReject> {
        self.get_history_backup_for_device(user_uuid, None).await
    }

    pub async fn get_history_backup_for_device(
        &self,
        user_uuid: Uuid,
        device_uuid: Option<Uuid>,
    ) -> Result<GetHistoryBackupV2ResponseDto, FscpV2LifecycleReject> {
        self.require_protected_device(user_uuid, device_uuid)
            .await?;
        let Some(stored) = self
            .store
            .history_backup(user_uuid)
            .await
            .map_err(lifecycle_internal)?
        else {
            return Err(history_not_found());
        };
        let history_backup: HistoryBackupRecordV2Dto =
            serde_json::from_str(&stored.record_canonical_json)
                .map_err(|error| lifecycle_internal(format!("stored history backup: {error}")))?;
        Ok(GetHistoryBackupV2ResponseDto { history_backup })
    }

    /// `PUT .../history-backup` v2: validate the opaque record, enforce CAS.
    pub async fn put_history_backup(
        &self,
        user_uuid: Uuid,
        record: HistoryBackupRecordV2Dto,
        now: OffsetDateTime,
    ) -> Result<(), FscpV2LifecycleReject> {
        self.put_history_backup_for_device(user_uuid, record, now, None)
            .await
    }

    pub async fn put_history_backup_for_device(
        &self,
        user_uuid: Uuid,
        record: HistoryBackupRecordV2Dto,
        now: OffsetDateTime,
        device_uuid: Option<Uuid>,
    ) -> Result<(), FscpV2LifecycleReject> {
        self.require_protected_device(user_uuid, device_uuid)
            .await?;
        validate_history_record(&record, user_uuid)?;
        let canonical = canonical_bytes(&record)?;
        if canonical.len() > FSCP_V2_MAX_HISTORY_BACKUP_BYTES {
            return Err(history_too_large());
        }
        let state = self
            .store
            .account_state(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        reject_locked_or_frozen(state.as_ref(), false)?;
        reject_recovering(state.as_ref())?;
        let record_canonical_json =
            String::from_utf8(canonical).map_err(|error| lifecycle_internal(error.to_string()))?;
        let outcome = self
            .store
            .put_history_backup(FscpV2HistoryBackupWrite {
                user_uuid,
                history_revision: record.history_revision,
                history_backup_key_id: record.history_backup_key_id,
                primary_key_epoch_id: record.primary_key_epoch_id,
                record_canonical_json,
                now,
            })
            .await
            .map_err(lifecycle_internal)?;
        match outcome {
            FscpV2HistoryWriteOutcome::Written => Ok(()),
            FscpV2HistoryWriteOutcome::RevisionConflict => Err(history_revision_conflict()),
        }
    }

    /// `GET .../recovery-backup/{recoveryKeyId}` v2: только current record (D33);
    /// ротированный/чужой id — `404 recovery_backup.not_found`.
    ///
    /// First recovery после reset может не иметь ни одной epoch-строки: тогда
    /// watermark строится из сохранённого record'а с нулевыми revisions.
    pub async fn get_recovery_backup(
        &self,
        user_uuid: Uuid,
        recovery_key_id: Uuid,
    ) -> Result<GetRecoveryBackupV2ResponseDto, FscpV2LifecycleReject> {
        let Some(stored) = self
            .store
            .recovery_backup(user_uuid)
            .await
            .map_err(lifecycle_internal)?
        else {
            return Err(not_found_recovery());
        };
        if stored.recovery_key_id != recovery_key_id {
            return Err(not_found_recovery());
        }
        let recovery_backup: RecoveryBackupV2Dto =
            serde_json::from_str(&stored.record_canonical_json)
                .map_err(|error| lifecycle_internal(format!("stored recovery backup: {error}")))?;

        let primary = self
            .store
            .epoch_records(user_uuid)
            .await
            .map_err(lifecycle_internal)?
            .into_iter()
            .find(|epoch| epoch.is_primary);
        let watermark = match primary {
            Some(primary) => watermark_dto(&primary),
            None => KeyBackupWatermarkV2Dto {
                primary_key_epoch_id: stored.primary_key_epoch_id,
                last_backup_revision: 0,
                last_recovery_revision: 0,
                updated_at: format_utc_millis(stored.updated_at).unwrap_or_default(),
            },
        };

        let recovering = self
            .store
            .account_state(user_uuid)
            .await
            .map_err(lifecycle_internal)?
            .is_some_and(|state| state.state == "Recovering");
        let token = if recovering {
            self.tokens
                .issue_recovery_unlock(user_uuid, stored.recovery_key_id)
        } else {
            None
        };

        Ok(GetRecoveryBackupV2ResponseDto {
            recovery_backup,
            watermark,
            recovery_unlock_token: token.as_ref().map(|(token, _)| token.clone()),
            recovery_unlock_token_expires_at: token
                .as_ref()
                .and_then(|(_, expires_at)| format_utc_millis(*expires_at).ok()),
        })
    }

    /// `PUT .../recovery-backup` v2 (один current record, D33/D35/D44).
    pub async fn put_recovery_backup(
        &self,
        user_uuid: Uuid,
        body: RecoveryBackupV2Dto,
        now: OffsetDateTime,
    ) -> Result<(), FscpV2LifecycleReject> {
        if body.user_uuid != user_uuid {
            return Err(FscpV2LifecycleReject::Forbidden(
                "recoveryBackup.userUuid does not match the authenticated user.".into(),
            ));
        }
        if body.version != 2 || body.recovery_format_version != 2 {
            return Err(FscpV2LifecycleReject::Code(
                flora_messaging_contracts::FscpV2ErrorCode::RecoveryBackupUnsupportedVersion,
            ));
        }
        if body.recovery_key_id.is_nil() {
            return Err(FscpV2LifecycleReject::BadRequest(
                "recoveryKeyId must not be nil.".into(),
            ));
        }
        validate_recovery_header(&body)?;

        let canonical = canonical_bytes(&body)?;
        if canonical.len() > FSCP_V2_MAX_BACKUP_BYTES {
            return Err(FscpV2LifecycleReject::Code(
                flora_messaging_contracts::FscpV2ErrorCode::KeyBackupTooLarge,
            ));
        }

        let state = self
            .store
            .account_state(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        reject_locked_or_frozen(state.as_ref(), true)?;
        reject_recovering(state.as_ref())?;

        let epochs = self
            .store
            .epoch_records(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let Some(primary) = epochs.iter().find(|epoch| epoch.is_primary) else {
            return Err(FscpV2LifecycleReject::Code(
                flora_messaging_contracts::FscpV2ErrorCode::RecoveryBackupEpochMismatch,
            ));
        };
        if primary.key_epoch_id != body.primary_key_epoch_id {
            return Err(FscpV2LifecycleReject::Code(
                flora_messaging_contracts::FscpV2ErrorCode::RecoveryBackupEpochMismatch,
            ));
        }

        let stored = self
            .store
            .recovery_backup(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        if body.recovery_revision < primary.last_recovery_revision {
            return Err(FscpV2LifecycleReject::Code(
                flora_messaging_contracts::FscpV2ErrorCode::RecoveryBackupRevisionBelowWatermark,
            ));
        }
        let stored_revision = stored
            .as_ref()
            .map(|stored| stored.recovery_revision)
            .unwrap_or(0);
        if body.recovery_revision != stored_revision + 1 {
            return Err(FscpV2LifecycleReject::Code(
                flora_messaging_contracts::FscpV2ErrorCode::RecoveryBackupRevisionConflict,
            ));
        }

        let outcome = self
            .store
            .put_recovery_backup(FscpV2RecoveryBackupWrite {
                user_uuid,
                primary_key_epoch_id: body.primary_key_epoch_id,
                recovery_key_id: body.recovery_key_id,
                recovery_revision: body.recovery_revision,
                epoch_set_revision: body.epoch_set_revision,
                epoch_set_hash_base64_url: body.epoch_set_hash_base64_url.clone(),
                record_canonical_json: String::from_utf8(canonical)
                    .map_err(|error| lifecycle_internal(error.to_string()))?,
                now,
            })
            .await
            .map_err(lifecycle_internal)?;
        match outcome {
            FscpV2WriteOutcome::Written => Ok(()),
            FscpV2WriteOutcome::RevisionBelowWatermark => Err(FscpV2LifecycleReject::Code(
                flora_messaging_contracts::FscpV2ErrorCode::RecoveryBackupRevisionBelowWatermark,
            )),
            FscpV2WriteOutcome::RevisionConflict => Err(FscpV2LifecycleReject::Code(
                flora_messaging_contracts::FscpV2ErrorCode::RecoveryBackupRevisionConflict,
            )),
            FscpV2WriteOutcome::EpochMismatch => Err(FscpV2LifecycleReject::Code(
                flora_messaging_contracts::FscpV2ErrorCode::RecoveryBackupEpochMismatch,
            )),
            FscpV2WriteOutcome::IdentityConflict => Err(FscpV2LifecycleReject::Code(
                flora_messaging_contracts::FscpV2ErrorCode::RecoveryBackupEpochMismatch,
            )),
        }
    }

    async fn primary_epoch(
        &self,
        user_uuid: Uuid,
    ) -> Result<FscpV2EpochRecord, FscpV2LifecycleReject> {
        self.store
            .epoch_records(user_uuid)
            .await
            .map_err(lifecycle_internal)?
            .into_iter()
            .find(|epoch| epoch.is_primary)
            .ok_or_else(|| FscpV2LifecycleReject::NotFound("v2 primary epoch not found.".into()))
    }
}

fn not_found_recovery() -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::Code(flora_messaging_contracts::FscpV2ErrorCode::RecoveryBackupNotFound)
}

fn history_malformed() -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::LegacyCode {
        code: "messaging.e2e.history_backup.malformed",
        status: 400,
    }
}

fn history_unsupported_version() -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::LegacyCode {
        code: "messaging.e2e.history_backup.unsupported_version",
        status: 400,
    }
}

fn history_kdf_not_allowed() -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::LegacyCode {
        code: "messaging.e2e.history_backup.kdf_not_allowed",
        status: 400,
    }
}

fn history_too_large() -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::LegacyCode {
        code: "messaging.e2e.history_backup.too_large",
        status: 413,
    }
}

fn history_revision_conflict() -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::LegacyCode {
        code: "messaging.e2e.history_backup.revision_conflict",
        status: 409,
    }
}

fn history_not_found() -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::LegacyCode {
        code: "messaging.e2e.history_backup.not_found",
        status: 404,
    }
}

fn validate_history_record(
    record: &HistoryBackupRecordV2Dto,
    user_uuid: Uuid,
) -> Result<(), FscpV2LifecycleReject> {
    if record.version != FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION
        || record.history_format_version != FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION
    {
        return Err(history_unsupported_version());
    }
    if record.user_uuid != user_uuid {
        return Err(FscpV2LifecycleReject::Forbidden(
            "historyBackup.userUuid does not match the authenticated user.".into(),
        ));
    }
    if record.history_revision == 0
        || record.history_backup_key_id.is_nil()
        || record.primary_key_epoch_id.is_nil()
    {
        return Err(history_malformed());
    }
    let kdf = &record.kdf;
    if kdf.name != "argon2id"
        || !(FSCP_V2_HISTORY_KDF_MIN_MEMORY_KIB..=FSCP_V2_HISTORY_KDF_MAX_MEMORY_KIB)
            .contains(&kdf.memory_ki_b)
        || !(FSCP_V2_HISTORY_KDF_MIN_ITERATIONS..=FSCP_V2_HISTORY_KDF_MAX_ITERATIONS)
            .contains(&kdf.iterations)
        || kdf.parallelism != FSCP_V2_HISTORY_KDF_PARALLELISM
    {
        return Err(history_kdf_not_allowed());
    }
    let salt =
        decode_base64url_strict_v2(&kdf.salt_base64_url).map_err(|_| history_kdf_not_allowed())?;
    if salt.len() != FSCP_V2_HISTORY_SALT_BYTES {
        return Err(history_kdf_not_allowed());
    }
    if record.aead.name != "xchacha20-poly1305" {
        return Err(history_malformed());
    }
    let nonce = decode_base64url_strict_v2(&record.aead.nonce_base64_url)
        .map_err(|_| history_malformed())?;
    if nonce.len() != FSCP_V2_HISTORY_NONCE_BYTES {
        return Err(history_malformed());
    }
    let ciphertext = decode_base64url_strict_v2(&record.ciphertext_base64_url)
        .map_err(|_| history_malformed())?;
    if ciphertext.is_empty() || ciphertext.len() > FSCP_V2_MAX_HISTORY_BACKUP_BYTES {
        return Err(history_too_large());
    }
    if record.created_at.trim().is_empty() || record.updated_at.trim().is_empty() {
        return Err(history_malformed());
    }
    Ok(())
}

/// v1-паритетные FSM-отказы `PUT` (в §16 v2 отдельных кодов для них нет).
fn reject_locked_or_frozen(
    state: Option<&crate::application::fscp_v2::types::FscpV2AccountState>,
    recovery: bool,
) -> Result<(), FscpV2LifecycleReject> {
    let Some(state) = state else {
        return Ok(());
    };
    if state.freeze || state.state == "Frozen" {
        return Err(FscpV2LifecycleReject::LegacyCode {
            code: if recovery {
                "messaging.e2e.recovery_backup.account_frozen"
            } else {
                "messaging.e2e.key_backup.account_frozen"
            },
            status: 403,
        });
    }
    if matches!(state.state.as_str(), "Locked") {
        return Err(FscpV2LifecycleReject::LegacyCode {
            code: if recovery {
                "messaging.e2e.recovery_backup.account_locked"
            } else {
                "messaging.e2e.key_backup.account_locked"
            },
            status: 403,
        });
    }
    Ok(())
}

/// FSM `recovering`: разрешены только операции recovery flow; штатные PUT
/// backup-записей (key/recovery/history) в этом состоянии отклоняются
/// (`e2e_security.md` FSM, §Unlock-complete contract).
fn reject_recovering(
    state: Option<&crate::application::fscp_v2::types::FscpV2AccountState>,
) -> Result<(), FscpV2LifecycleReject> {
    if state.is_some_and(|state| state.state == "Recovering") {
        return Err(FscpV2LifecycleReject::Forbidden(
            "backup writes are not allowed while account state is recovering.".into(),
        ));
    }
    Ok(())
}

fn watermark_dto(primary: &FscpV2EpochRecord) -> KeyBackupWatermarkV2Dto {
    KeyBackupWatermarkV2Dto {
        primary_key_epoch_id: primary.key_epoch_id,
        last_backup_revision: primary.last_backup_revision,
        last_recovery_revision: primary.last_recovery_revision,
        updated_at: format_utc_millis(primary.updated_at).unwrap_or_default(),
    }
}

fn canonical_bytes<T: serde::Serialize>(value: &T) -> Result<Vec<u8>, FscpV2LifecycleReject> {
    let value = serde_json::to_value(value)
        .map_err(|error| lifecycle_internal(format!("canonical json: {error}")))?;
    canonical_json_v2_bytes(&value)
        .map_err(|error| lifecycle_internal(format!("canonical json: {error}")))
}

fn kdf_params(kdf: &KdfParamsDto) -> Result<BackupKdfParamsV2<'_>, FscpV2LifecycleReject> {
    let memory_kib = u32::try_from(kdf.memory_ki_b)
        .map_err(|_| reject_from_backup(&BackupErrorV2::KdfNotAllowed("kdf.memoryKiB"), false))?;
    let iterations = u32::try_from(kdf.iterations)
        .map_err(|_| reject_from_backup(&BackupErrorV2::KdfNotAllowed("kdf.iterations"), false))?;
    let parallelism = u32::try_from(kdf.parallelism)
        .map_err(|_| reject_from_backup(&BackupErrorV2::KdfNotAllowed("kdf.parallelism"), false))?;
    Ok(BackupKdfParamsV2 {
        name: &kdf.name,
        memory_kib,
        iterations,
        parallelism,
        salt_base64_url: &kdf.salt_base64_url,
    })
}

fn aead_name(aead: &AeadParamsDto) -> &str {
    &aead.name
}

fn validate_key_backup_header(key_backup: &KeyBackupV2Dto) -> Result<(), FscpV2LifecycleReject> {
    use flora_messaging_contracts::FscpV2ErrorCode;
    if key_backup.version != 2 || key_backup.backup_format_version != 2 {
        return Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupUnsupportedVersion,
        ));
    }
    if key_backup.backup_key_id.is_nil() || key_backup.primary_key_epoch_id.is_nil() {
        return Err(FscpV2LifecycleReject::BadRequest(
            "backupKeyId/primaryKeyEpochId must not be nil.".into(),
        ));
    }
    let kdf = kdf_params(&key_backup.kdf)?;
    let aad = backup_aad_v2(&BackupAadInputV2 {
        user_uuid: &key_backup.user_uuid.to_string(),
        backup_revision: key_backup.backup_revision,
        backup_key_id: &key_backup.backup_key_id.to_string(),
        primary_key_epoch_id: &key_backup.primary_key_epoch_id.to_string(),
        epoch_set_revision: key_backup.epoch_set_revision,
        epoch_set_hash_base64_url: &key_backup.epoch_set_hash_base64_url,
        kdf,
        aead_name: aead_name(&key_backup.aead),
    })
    .map_err(|error| reject_from_backup(&error, false))?;
    debug_assert!(aad.starts_with("flora.messaging.key-backup.v2 | "));
    Ok(())
}

fn validate_recovery_header(body: &RecoveryBackupV2Dto) -> Result<(), FscpV2LifecycleReject> {
    use flora_messaging_contracts::FscpV2ErrorCode;
    let kdf = BackupKdfParamsV2 {
        name: &body.kdf.name,
        memory_kib: u32::try_from(body.kdf.memory_ki_b).map_err(|_| {
            reject_from_backup(&BackupErrorV2::KdfNotAllowed("kdf.memoryKiB"), true)
        })?,
        iterations: u32::try_from(body.kdf.iterations).map_err(|_| {
            reject_from_backup(&BackupErrorV2::KdfNotAllowed("kdf.iterations"), true)
        })?,
        parallelism: u32::try_from(body.kdf.parallelism).map_err(|_| {
            reject_from_backup(&BackupErrorV2::KdfNotAllowed("kdf.parallelism"), true)
        })?,
        salt_base64_url: &body.kdf.salt_base64_url,
    };
    let words_count = u64::try_from(body.wordlist.words_count).unwrap_or(u64::MAX);
    let aad = recovery_aad_v2(&fscp_core::v2::backup::RecoveryAadInputV2 {
        user_uuid: &body.user_uuid.to_string(),
        recovery_revision: body.recovery_revision,
        recovery_key_id: &body.recovery_key_id.to_string(),
        primary_key_epoch_id: &body.primary_key_epoch_id.to_string(),
        epoch_set_revision: body.epoch_set_revision,
        epoch_set_hash_base64_url: &body.epoch_set_hash_base64_url,
        wordlist_id: &body.wordlist.id,
        wordlist_words_count: words_count,
        kdf,
        aead_name: &body.aead.name,
    })
    .map_err(|error| reject_from_backup(&error, true))?;
    debug_assert!(aad.starts_with("flora.messaging.recovery-backup.v2 | "));
    if body.primary_key_epoch_id.is_nil() {
        return Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::RecoveryBackupEpochMismatch,
        ));
    }
    if body.epoch_set_revision == 0 {
        return Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::RecoveryBackupEpochMismatch,
        ));
    }
    Ok(())
}

/// `epochSetManifest` §10.3: self-consistency с `keyBackup`, sorted/unique
/// `keyEpochId`, обе половины identity и byte-equality `epochSetHashBase64Url`.
fn manifest_entries(
    manifest: &EpochSetManifestV2Dto,
    key_backup: &KeyBackupV2Dto,
) -> Result<Vec<ManifestEntry>, FscpV2LifecycleReject> {
    use flora_messaging_contracts::FscpV2ErrorCode;
    if manifest.primary_key_epoch_id != key_backup.primary_key_epoch_id
        || manifest.epoch_set_revision != key_backup.epoch_set_revision
    {
        return Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupManifestMismatch,
        ));
    }
    // Primary epoch обязательно входит в plaintext, значит — и в manifest.
    if !manifest
        .key_epochs
        .iter()
        .any(|entry| entry.key_epoch_id == key_backup.primary_key_epoch_id)
    {
        return Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupManifestMismatch,
        ));
    }
    // Первый epoch-set revision — 1 (§10.1); 0 не проходит DB CHECK и не имеет смысла.
    if key_backup.epoch_set_revision == 0 {
        return Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupManifestMismatch,
        ));
    }
    let mut entries = Vec::with_capacity(manifest.key_epochs.len());
    for entry in &manifest.key_epochs {
        if entry.key_epoch_id.is_nil() {
            return Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupManifestMismatch,
            ));
        }
        entries.push(ManifestEntry {
            key_epoch_id: entry.key_epoch_id,
            status: entry.status,
            ed25519: entry.account_identity_ed25519_public_key_base64_url.clone(),
            ml_dsa65: entry
                .account_identity_ml_dsa65_public_key_base64_url
                .clone(),
        });
    }
    // Merge conflict (§10.1/D44) в серверно-видимой форме: один `keyEpochId` дважды
    // с разными identity halves. Одинаковые дубли — нарушение unique → manifest_mismatch.
    let mut sorted = entries;
    sorted.sort_by_key(|entry| entry.key_epoch_id);
    for pair in sorted.windows(2) {
        if pair[0].key_epoch_id != pair[1].key_epoch_id {
            continue;
        }
        if pair[0].ed25519 != pair[1].ed25519 || pair[0].ml_dsa65 != pair[1].ml_dsa65 {
            return Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupMergeConflict,
            ));
        }
        return Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupManifestMismatch,
        ));
    }

    let commitment_ids: Vec<String> = sorted
        .iter()
        .map(|entry| entry.key_epoch_id.to_string())
        .collect();
    let commitment: Vec<EpochSetEntryV2<'_>> = sorted
        .iter()
        .zip(commitment_ids.iter())
        .map(|(entry, key_epoch_id)| EpochSetEntryV2 {
            key_epoch_id,
            status: crate::application::fscp_v2::registry::epoch_status_str(entry.status),
            ed25519_public_key_base64_url: &entry.ed25519,
            ml_dsa65_public_key_base64_url: &entry.ml_dsa65,
        })
        .collect();
    let primary = key_backup.primary_key_epoch_id.to_string();
    let recomputed = epoch_set_hash_v2(&primary, &commitment)
        .map_err(|error| reject_from_backup(&error, false))?;
    if recomputed != key_backup.epoch_set_hash_base64_url {
        return Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupManifestMismatch,
        ));
    }
    Ok(sorted)
}

fn check_key_revision(
    key_backup: &KeyBackupV2Dto,
    primary: &FscpV2EpochRecord,
    stored: Option<&crate::application::fscp_v2::types::FscpV2StoredKeyBackup>,
) -> Result<(), FscpV2LifecycleReject> {
    use flora_messaging_contracts::FscpV2ErrorCode;
    if key_backup.backup_revision < primary.last_backup_revision {
        return Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupRevisionBelowWatermark,
        ));
    }
    let stored_revision = stored.map(|stored| stored.backup_revision).unwrap_or(0);
    if key_backup.backup_revision != stored_revision + 1 {
        return Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupRevisionConflict,
        ));
    }
    if let Some(stored) = stored {
        if key_backup.epoch_set_revision < stored.epoch_set_revision {
            return Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupManifestMismatch,
            ));
        }
        // Revision epoch-set вырос, hash не изменился — cosmetic bump (§10.3).
        if key_backup.epoch_set_revision > stored.epoch_set_revision
            && key_backup.epoch_set_hash_base64_url == stored.epoch_set_hash_base64_url
        {
            return Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupManifestMismatch,
            ));
        }
        // Session-only merge сохраняет epoch set: при неизменном revision hash тоже
        // неизменен (иначе epoch set изменился без bump'а revision).
        if key_backup.epoch_set_revision == stored.epoch_set_revision
            && key_backup.epoch_set_hash_base64_url != stored.epoch_set_hash_base64_url
        {
            return Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupManifestMismatch,
            ));
        }
    }
    Ok(())
}

fn map_key_write_outcome(outcome: FscpV2WriteOutcome) -> Result<(), FscpV2LifecycleReject> {
    use flora_messaging_contracts::FscpV2ErrorCode;
    match outcome {
        FscpV2WriteOutcome::Written => Ok(()),
        FscpV2WriteOutcome::RevisionBelowWatermark => Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupRevisionBelowWatermark,
        )),
        FscpV2WriteOutcome::RevisionConflict => Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupRevisionConflict,
        )),
        FscpV2WriteOutcome::IdentityConflict => Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupIdentityConflict,
        )),
        FscpV2WriteOutcome::EpochMismatch => Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupEpochMismatch,
        )),
    }
}
