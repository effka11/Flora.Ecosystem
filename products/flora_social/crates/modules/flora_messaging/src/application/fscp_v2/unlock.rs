//! `unlock-complete` v2 (`fscp_v2.md` §10.3; D45/S11, first-recovery rule).
//!
//! Валидация: обе половины identity + обе подписи каждой epoch над canonical
//! payload `flora.messaging.unlock-complete.v2` (§10.3), синхронность множеств,
//! `epochIdentityPublicKeysHashBase64Url`/`newDeviceKeyBundleHashBase64Url`
//! пересчитываются из тела, outer `keyBackup` cross-check с набором
//! `recoveredKeyEpochIds` и current primary, watermark/CAS.
//!
//! Сервер не расшифровывает backup. Авторизация v2 — криптографическая (обе
//! половины account identity над §10.3 payload) плюс контракт `e2e_security.md`
//! §Unlock-complete: FSM `recovering`, challenge текущего flow и один из
//! proof-токенов (`recoveryUnlockToken` / `trustedDeviceApprovalToken`).

use std::collections::BTreeSet;
use std::sync::Arc;

use flora_messaging_contracts::{
    FSCP_V2_MAX_BACKUP_BYTES, FscpV2ErrorCode, UnlockCompleteV2RequestDto,
};
use fscp_core::v2::backup::{
    BackupAadInputV2, BackupKdfParamsV2, UnlockCompleteFieldsV2, UnlockIdentityKeyV2,
    backup_aad_v2, new_device_key_bundle_hash_v2, unlock_complete_payload_v2,
    unlock_identity_keys_hash_v2,
};
use fscp_core::v2::bundle::verify_active_device_bundle_v2;
use fscp_core::v2::canonical::canonical_json_v2_bytes;
use fscp_core::v2::hybrid_signature::verify_hybrid_signature_v2;
use fscp_core::v2::ids::decode_base64url_strict_v2;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application::fscp_v2::error::{
    FscpV2LifecycleReject, lifecycle_internal, reject_from_backup,
};
use crate::application::fscp_v2::types::{
    FscpV2EpochIdentityWrite, FscpV2Idempotency, FscpV2KeyBackupWrite, FscpV2StateTransition,
    FscpV2Store, FscpV2UnlockWrite, FscpV2UnlockWriteOutcome,
};
use crate::infrastructure::E2eProofTokens;

/// Идемпотентность `unlock-complete` v2.
pub const UNLOCK_V2_IDEMPOTENCY_SCOPE: &str = "fscp-v2-unlock-complete";

/// `POST .../unlock-complete` v2.
pub struct FscpV2UnlockService {
    store: Arc<dyn FscpV2Store>,
    tokens: Arc<E2eProofTokens>,
}

impl FscpV2UnlockService {
    pub fn new(store: Arc<dyn FscpV2Store>, tokens: Arc<E2eProofTokens>) -> Self {
        Self { store, tokens }
    }

    /// Полный §10.3 проход. `now` — серверное время.
    pub async fn unlock_complete(
        &self,
        user_uuid: Uuid,
        request: UnlockCompleteV2RequestDto,
        now: OffsetDateTime,
    ) -> Result<(), FscpV2LifecycleReject> {
        if request.reset_request_id.is_nil()
            || request.idempotency_key.is_nil()
            || request.challenge_id.is_nil()
            || request.new_device_key_id.is_nil()
        {
            return Err(FscpV2LifecycleReject::BadRequest(
                "resetRequestId, idempotencyKey, challengeId and newDeviceKeyId are required."
                    .into(),
            ));
        }

        // §10.3: только v2 outer record и v2 KDF/AEAD metadata.
        let key_backup = &request.key_backup;
        validate_backup_header(key_backup, user_uuid)?;
        let backup_json = serde_json::to_value(key_backup)
            .map_err(|error| lifecycle_internal(format!("keyBackup json: {error}")))?;
        let backup_canonical = canonical_json_v2_bytes(&backup_json)
            .map_err(|error| lifecycle_internal(format!("keyBackup canonical: {error}")))?;
        if backup_canonical.len() > FSCP_V2_MAX_BACKUP_BYTES {
            return Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupTooLarge,
            ));
        }

        // Синхронность множеств и sorted/unique (§10.3/D46).
        let (recovered, identity_entries, signature_entries) = validate_epoch_sets(&request)?;

        // New device: full v2 active bundle новой epoch (v1 поля не принимаются).
        let bundle_value = serde_json::to_value(&request.new_device_key_bundle)
            .map_err(|error| lifecycle_internal(format!("newDeviceKeyBundle json: {error}")))?;
        let bundle_canonical = canonical_json_v2_bytes(&bundle_value).map_err(|error| {
            lifecycle_internal(format!("newDeviceKeyBundle canonical: {error}"))
        })?;
        let verified = verify_active_device_bundle_v2(&bundle_value).map_err(|error| {
            FscpV2LifecycleReject::BadRequest(format!("newDeviceKeyBundle: {error}"))
        })?;
        if verified.user_uuid != user_uuid {
            return Err(FscpV2LifecycleReject::Forbidden(
                "newDeviceKeyBundle.userUuid does not match the authenticated user.".into(),
            ));
        }
        if verified.device_key_id != request.new_device_key_id {
            return Err(FscpV2LifecycleReject::BadRequest(
                "newDeviceKeyBundle.deviceKeyId != newDeviceKeyId".into(),
            ));
        }
        if verified.key_epoch_id != key_backup.primary_key_epoch_id {
            return Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupEpochMismatch,
            ));
        }
        // Outer `keyBackup.primaryKeyEpochId` обязан быть среди восстанавливаемых.
        if !recovered.contains(&key_backup.primary_key_epoch_id.to_string()) {
            return Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupEpochMismatch,
            ));
        }

        // §10.3: payload строится из outer+companion; оба hash пересчитываются.
        let identity_hashes: Vec<UnlockIdentityKeyV2<'_>> = identity_entries
            .iter()
            .map(|entry| UnlockIdentityKeyV2 {
                key_epoch_id: &entry.id,
                ed25519_public_key_base64_url: &entry.ed25519,
                ml_dsa65_public_key_base64_url: &entry.ml_dsa65,
            })
            .collect();
        let identity_hash = unlock_identity_keys_hash_v2(&identity_hashes)
            .map_err(|error| reject_from_backup(&error, false))?;
        let bundle_hash = new_device_key_bundle_hash_v2(&bundle_canonical);
        let recovered_sorted: Vec<&str> = recovered.iter().map(String::as_str).collect();
        let payload = unlock_complete_payload_v2(&UnlockCompleteFieldsV2 {
            user_uuid: &user_uuid.to_string(),
            reset_request_id: &request.reset_request_id.to_string(),
            challenge_id: &request.challenge_id.to_string(),
            backup_key_id: &key_backup.backup_key_id.to_string(),
            backup_revision: key_backup.backup_revision,
            primary_key_epoch_id: &key_backup.primary_key_epoch_id.to_string(),
            epoch_set_revision: key_backup.epoch_set_revision,
            epoch_set_hash_base64_url: &key_backup.epoch_set_hash_base64_url,
            recovered_key_epoch_ids: &recovered_sorted,
            epoch_identity_public_keys_hash_base64_url: &identity_hash,
            new_device_key_bundle_hash_base64_url: &bundle_hash,
        })
        .map_err(|error| reject_from_backup(&error, false))?;

        // Обе половины account identity нового устройства совпадают с companion
        // новых epoch (D45/S10): иначе index и bundle расходятся.
        let primary_entry = identity_entries
            .iter()
            .find(|entry| entry.id == key_backup.primary_key_epoch_id.to_string())
            .ok_or(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupIdentityConflict,
            ))?;
        let primary_ed = decode_base64url_strict_v2(&primary_entry.ed25519)
            .map_err(|_| FscpV2LifecycleReject::Code(FscpV2ErrorCode::KeyBackupIdentityConflict))?;
        let primary_ml = decode_base64url_strict_v2(&primary_entry.ml_dsa65)
            .map_err(|_| FscpV2LifecycleReject::Code(FscpV2ErrorCode::KeyBackupIdentityConflict))?;
        if verified.account_identity_ed25519_public_key.as_slice() != primary_ed.as_slice()
            || verified.account_identity_ml_dsa_65_public_key != primary_ml
        {
            return Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupIdentityConflict,
            ));
        }

        // §10.3: обе подписи каждой epoch над одним payload.
        for signature in signature_entries {
            let identity = identity_entries
                .iter()
                .find(|entry| entry.id == signature.id)
                .ok_or(FscpV2LifecycleReject::Code(
                    FscpV2ErrorCode::KeyBackupIdentityConflict,
                ))?;
            let ed25519_public =
                decode_base64url_strict_v2(&identity.ed25519).map_err(|_| signature_invalid())?;
            let ml_dsa_public =
                decode_base64url_strict_v2(&identity.ml_dsa65).map_err(|_| signature_invalid())?;
            let ed25519_public: [u8; 32] =
                ed25519_public.try_into().map_err(|_| signature_invalid())?;
            let ed25519_signature =
                decode_base64url_strict_v2(&signature.ed25519).map_err(|_| signature_invalid())?;
            let ml_dsa_signature =
                decode_base64url_strict_v2(&signature.ml_dsa65).map_err(|_| signature_invalid())?;
            let ed25519_signature: [u8; 64] = ed25519_signature
                .try_into()
                .map_err(|_| signature_invalid())?;
            verify_hybrid_signature_v2(
                &ed25519_public,
                &ml_dsa_public,
                payload.as_bytes(),
                &ed25519_signature,
                &ml_dsa_signature,
            )
            .map_err(|_| signature_invalid())?;
        }

        // Exact replay: после успеха state/identity/challenge уже изменены, поэтому
        // идемпотентная запись проверяется до state/challenge/proof-проверок.
        // Hash покрывает и подписанный §10.3 payload, и canonical `keyBackup`: ciphertext,
        // KDF/AEAD metadata и временные метки в signed payload не входят, а exact replay
        // обязан требовать идентичное тело целиком (U3-005).
        let body_hash = unlock_body_hash(payload.as_bytes(), &backup_canonical);
        match self
            .store
            .idempotency(
                user_uuid,
                request.idempotency_key,
                UNLOCK_V2_IDEMPOTENCY_SCOPE,
                &body_hash,
                now,
            )
            .await
            .map_err(lifecycle_internal)?
        {
            FscpV2Idempotency::Replay => return Ok(()),
            FscpV2Idempotency::Conflict => {
                return Err(FscpV2LifecycleReject::Code(
                    FscpV2ErrorCode::KeyBackupRevisionConflict,
                ));
            }
            FscpV2Idempotency::NotSeen => {}
        }

        // §Unlock-complete contract: запрос обязан нести один из proof-токенов;
        // каждый присланный токен проверяется криптографически (HMAC/TTL/binding).
        let recovery_token = non_empty(request.recovery_unlock_token.as_deref());
        let approval_token = non_empty(request.trusted_device_approval_token.as_deref());
        if recovery_token.is_none() && approval_token.is_none() {
            return Err(FscpV2LifecycleReject::LegacyCode {
                code: "messaging.e2e.unlock_complete.proof_token_invalid",
                status: 403,
            }
            .detail("One of recoveryUnlockToken or trustedDeviceApprovalToken is required."));
        }
        if let Some(token) = recovery_token {
            let recovery_key_id = self
                .tokens
                .verify_recovery_unlock_scope(token, user_uuid)
                .map_err(|error| {
                    FscpV2LifecycleReject::LegacyCode {
                        code: "messaging.e2e.unlock_complete.proof_token_invalid",
                        status: 403,
                    }
                    .detail(error)
                })?;
            // The recovery-unlock proof is issued for one stored recovery
            // backup; it may only unlock that same recovery key and primary
            // epoch. A token for another recovery key of the same account (or
            // one issued before a recovery rotation) fails closed.
            let stored = self
                .store
                .recovery_backup(user_uuid)
                .await
                .map_err(lifecycle_internal)?;
            let Some(stored) = stored else {
                return Err(FscpV2LifecycleReject::LegacyCode {
                    code: "messaging.e2e.unlock_complete.proof_token_invalid",
                    status: 403,
                }
                .detail("Recovery unlock token has no matching recovery backup."));
            };
            if stored.recovery_key_id != recovery_key_id
                || stored.primary_key_epoch_id != key_backup.primary_key_epoch_id
            {
                return Err(FscpV2LifecycleReject::Forbidden(
                    "Recovery unlock token is bound to another recovery key or epoch.".into(),
                ));
            }
        }
        if let Some(token) = approval_token {
            let claims = self
                .tokens
                .verify_device_approval_claims(token, user_uuid)
                .map_err(|error| {
                    FscpV2LifecycleReject::LegacyCode {
                        code: "messaging.e2e.unlock_complete.proof_token_invalid",
                        status: 403,
                    }
                    .detail(error)
                })?;
            if claims.key_epoch_id != key_backup.primary_key_epoch_id
                || claims.new_device_uuid != verified.device_uuid
            {
                return Err(FscpV2LifecycleReject::Forbidden(
                    "Approval token is bound to another epoch or device.".into(),
                ));
            }
        }

        let epochs = self
            .store
            .epoch_records(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        // First recovery после reset может не иметь ни одной epoch-строки: тогда
        // новая primary создаётся из `keyBackup.primaryKeyEpochId` (§10.3).
        let primary = epochs.iter().find(|epoch| epoch.is_primary);
        let watermark = primary.map(|epoch| epoch.last_backup_revision).unwrap_or(0);
        if let Some(primary) = primary
            && primary.key_epoch_id != key_backup.primary_key_epoch_id
        {
            return Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupEpochMismatch,
            ));
        }

        let stored = self
            .store
            .key_backup(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        if key_backup.backup_revision < watermark {
            return Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupRevisionBelowWatermark,
            ));
        }
        let stored_revision = stored
            .as_ref()
            .map(|stored| stored.backup_revision)
            .unwrap_or(0);
        if key_backup.backup_revision != stored_revision + 1 {
            return Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupRevisionConflict,
            ));
        }

        // First-recovery rule (§10.3): существующая строка — byte-equality обеих
        // половин; отсутствующая — принимается и создаётся атомарно в store.
        let identities: Vec<FscpV2EpochIdentityWrite> = identity_entries
            .iter()
            .map(|entry| {
                let epoch = Uuid::parse_str(&entry.id).map_err(|_| {
                    FscpV2LifecycleReject::BadRequest("keyEpochId is not a UUID.".into())
                })?;
                let existing = epochs.iter().find(|row| row.key_epoch_id == epoch);
                if let Some(existing) = existing
                    && (existing.ed25519_public_key_base64_url != entry.ed25519
                        || existing.ml_dsa65_public_key_base64_url != entry.ml_dsa65)
                {
                    return Err(FscpV2LifecycleReject::Code(
                        FscpV2ErrorCode::KeyBackupIdentityConflict,
                    ));
                }
                Ok(FscpV2EpochIdentityWrite {
                    key_epoch_id: epoch,
                    status: if epoch == key_backup.primary_key_epoch_id {
                        flora_messaging_contracts::EpochStatusV2::Active
                    } else {
                        existing
                            .map(|row| row.status)
                            .unwrap_or(flora_messaging_contracts::EpochStatusV2::Recovered)
                    },
                    ed25519_public_key_base64_url: entry.ed25519.to_string(),
                    ml_dsa65_public_key_base64_url: entry.ml_dsa65.to_string(),
                })
            })
            .collect::<Result<_, FscpV2LifecycleReject>>()?;

        // §Unlock-complete contract: успешное восстановление обязано менять
        // commitment; cosmetic epochSetRevision bump и его уменьшение запрещены.
        if let Some(stored) = &stored {
            if key_backup.epoch_set_hash_base64_url == stored.epoch_set_hash_base64_url {
                return Err(FscpV2LifecycleReject::LegacyCode {
                    code: "messaging.e2e.unlock_complete.epoch_set_hash_unchanged",
                    status: 409,
                });
            }
            if key_backup.epoch_set_revision < stored.epoch_set_revision {
                return Err(FscpV2LifecycleReject::Code(
                    FscpV2ErrorCode::KeyBackupManifestMismatch,
                ));
            }
        }

        // FSM (`e2e_security.md` §Unlock-complete / FSM): запрос принимается
        // только в `recovering`; успешный rewrap переводит `recovering -> active`.
        let account_state = self
            .store
            .account_state(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let recovering = account_state
            .as_ref()
            .is_some_and(|state| !state.freeze && state.state == "Recovering");
        if !recovering {
            return Err(FscpV2LifecycleReject::Forbidden(
                "unlock-complete is only allowed when account state = recovering.".into(),
            ));
        }
        let state_transition = FscpV2StateTransition {
            from: Some("Recovering".to_string()),
            to: "Active",
        };

        let outcome = self
            .store
            .unlock_complete(FscpV2UnlockWrite {
                user_uuid,
                challenge_id: request.challenge_id,
                reset_request_id: request.reset_request_id,
                backup: FscpV2KeyBackupWrite {
                    user_uuid,
                    primary_key_epoch_id: key_backup.primary_key_epoch_id,
                    backup_key_id: key_backup.backup_key_id,
                    backup_revision: key_backup.backup_revision,
                    epoch_set_revision: key_backup.epoch_set_revision,
                    epoch_set_hash_base64_url: key_backup.epoch_set_hash_base64_url.clone(),
                    record_canonical_json: String::from_utf8(backup_canonical)
                        .map_err(|error| lifecycle_internal(error.to_string()))?,
                    identities: Vec::new(),
                    now,
                },
                identities,
                state_transition: Some(state_transition),
                idempotency_key: request.idempotency_key,
                idempotency_body_hash: body_hash,
                now,
            })
            .await
            .map_err(lifecycle_internal)?;
        match outcome {
            FscpV2UnlockWriteOutcome::Written | FscpV2UnlockWriteOutcome::Idempotent => Ok(()),
            FscpV2UnlockWriteOutcome::IdentityConflict => Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupIdentityConflict,
            )),
            FscpV2UnlockWriteOutcome::RevisionBelowWatermark => Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupRevisionBelowWatermark,
            )),
            FscpV2UnlockWriteOutcome::RevisionConflict => Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupRevisionConflict,
            )),
            FscpV2UnlockWriteOutcome::EpochMismatch => Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupEpochMismatch,
            )),
            FscpV2UnlockWriteOutcome::StateConflict => Err(FscpV2LifecycleReject::Forbidden(
                "unlock-complete is not allowed in the current account state.".into(),
            )),
            FscpV2UnlockWriteOutcome::ChallengeExpiredOrUsed => {
                Err(FscpV2LifecycleReject::LegacyCode {
                    code: "messaging.e2e.unlock_complete.challenge_expired_or_used",
                    status: 400,
                })
            }
        }
    }
}

struct IdentityEntry {
    id: String,
    ed25519: String,
    ml_dsa65: String,
}

struct SignatureEntry {
    id: String,
    ed25519: String,
    ml_dsa65: String,
}

fn signature_invalid() -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::LegacyCode {
        code: "messaging.e2e.unlock_complete.signature_invalid",
        status: 400,
    }
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// Idempotency body hash of `unlock-complete` v2: the signed §10.3 payload plus the
/// canonical `keyBackup` record. The signed payload covers only identity/commitment
/// fields, while the ciphertext and KDF/AEAD metadata live in the outer record; hashing
/// the canonical bytes makes exact replay require the identical body end to end (U3-005).
/// Length-prefixed framing keeps the two parts unambiguous; the domain string separates
/// this digest from other SHA-256 uses.
fn unlock_body_hash(payload: &[u8], backup_canonical: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"flora.messaging.unlock-complete.v2.idempotency");
    hasher.update((payload.len() as u64).to_be_bytes());
    hasher.update(payload);
    hasher.update((backup_canonical.len() as u64).to_be_bytes());
    hasher.update(backup_canonical);
    hex::encode(hasher.finalize())
}

fn validate_backup_header(
    key_backup: &flora_messaging_contracts::KeyBackupV2Dto,
    user_uuid: Uuid,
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
    if key_backup.backup_key_id.is_nil() || key_backup.primary_key_epoch_id.is_nil() {
        return Err(FscpV2LifecycleReject::BadRequest(
            "backupKeyId/primaryKeyEpochId must not be nil.".into(),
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
    if key_backup.epoch_set_revision == 0 || key_backup.backup_revision == 0 {
        return Err(FscpV2LifecycleReject::Code(
            FscpV2ErrorCode::KeyBackupManifestMismatch,
        ));
    }
    Ok(())
}

/// Разобранные наборы `unlock-complete` (§10.3).
type EpochSets = (BTreeSet<String>, Vec<IdentityEntry>, Vec<SignatureEntry>);

/// §10.3/D46: `recoveredKeyEpochIds` = `epochIdentityPublicKeys` =
/// `epochUnlockSignatures`, lowercase/sorted, без дублей; обе половины обязательны.
fn validate_epoch_sets(
    request: &UnlockCompleteV2RequestDto,
) -> Result<EpochSets, FscpV2LifecycleReject> {
    let mismatch = || FscpV2LifecycleReject::Code(FscpV2ErrorCode::KeyBackupManifestMismatch);
    if request.recovered_key_epoch_ids.is_empty() {
        return Err(mismatch());
    }
    let mut recovered = BTreeSet::new();
    for epoch in &request.recovered_key_epoch_ids {
        if !recovered.insert(epoch.to_string()) {
            return Err(mismatch());
        }
    }

    let mut identity_ids = BTreeSet::new();
    let mut identities = Vec::with_capacity(request.epoch_identity_public_keys.len());
    for entry in &request.epoch_identity_public_keys {
        if entry
            .epoch_account_identity_public_key_base64_url
            .is_empty()
            || entry
                .epoch_account_identity_ml_dsa65_public_key_base64_url
                .is_empty()
            || !identity_ids.insert(entry.key_epoch_id.to_string())
        {
            return Err(mismatch());
        }
        identities.push(IdentityEntry {
            id: entry.key_epoch_id.to_string(),
            ed25519: entry.epoch_account_identity_public_key_base64_url.clone(),
            ml_dsa65: entry
                .epoch_account_identity_ml_dsa65_public_key_base64_url
                .clone(),
        });
    }

    let mut signature_ids = BTreeSet::new();
    let mut signatures = Vec::with_capacity(request.epoch_unlock_signatures.len());
    for signature in &request.epoch_unlock_signatures {
        if signature.ed25519_base64_url.is_empty()
            || signature.ml_dsa65_base64_url.is_empty()
            || !signature_ids.insert(signature.key_epoch_id.to_string())
        {
            return Err(mismatch());
        }
        signatures.push(SignatureEntry {
            id: signature.key_epoch_id.to_string(),
            ed25519: signature.ed25519_base64_url.clone(),
            ml_dsa65: signature.ml_dsa65_base64_url.clone(),
        });
    }

    if recovered != identity_ids || recovered != signature_ids {
        return Err(mismatch());
    }
    Ok((recovered, identities, signatures))
}
