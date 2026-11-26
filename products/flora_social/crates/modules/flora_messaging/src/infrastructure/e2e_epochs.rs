//! E2E epochs, unlock-complete, device keys — opaque store + Ed25519 signature verification.

use std::collections::{HashMap, HashSet};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use flora_messaging_contracts::{
    AddPendingDeviceRequestDto, CreateEpochRequestDto, DeviceKeyEntryDto, KeyBackupPayloadDto,
    MigrateLegacyDeviceRequestDto, UnlockChallengeResponseDto, UnlockCompleteRequestDto,
};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::e2e::E2eAccountStateRow;
use super::franking::normalize_public_key_32;

const CHALLENGE_TTL_MINUTES: i64 = 15;

#[derive(Debug, Clone)]
pub enum E2eEpochRepoError {
    AccountNotInRequiredState(String),
    NotFound(String),
    RecoveredEpochsEmpty,
    SignatureInvalid(String),
    ChallengeExpiredOrUsed(String),
    EpochSetHashUnchanged,
    Forbidden(String),
    /// Errata-5: предъявленный recoveryUnlockToken / trustedDeviceApprovalToken
    /// не прошёл криптопроверку (HMAC/TTL/binding).
    ProofTokenInvalid(String),
    IdempotencyConflict(String),
    Conflict(String),
    /// Malformed request input (400), e.g. a public key that is not 32 bytes.
    InvalidRequest(String),
    Internal(String),
}

pub async fn create_epoch(
    pool: &PgPool,
    user_uuid: Uuid,
    request: &CreateEpochRequestDto,
) -> Result<(), E2eEpochRepoError> {
    let body_hash = compute_body_hash(&format!(
        "{}:{}:{}",
        request.idempotency_key,
        request.new_key_epoch_id,
        request.new_epoch_account_identity_public_key_base64_url
    ));
    match check_idempotency(
        pool,
        request.idempotency_key,
        user_uuid,
        "epochs",
        &body_hash,
    )
    .await?
    {
        IdempotencyCheck::Replay => return Ok(()),
        IdempotencyCheck::Conflict(msg) => {
            return Err(E2eEpochRepoError::IdempotencyConflict(msg));
        }
        IdempotencyCheck::NotSeen => {}
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    let state: Option<E2eAccountStateRow> = sqlx::query_as(
        r#"
        SELECT state, "freeze", updated_at
        FROM flora_core.user_e2e_account_states
        WHERE user_uuid = $1
        FOR UPDATE
        "#,
    )
    .bind(user_uuid)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    let state = state.ok_or_else(|| {
        E2eEpochRepoError::AccountNotInRequiredState(
            "POST epochs is only allowed when account state = locked. Current: not_initialized"
                .to_string(),
        )
    })?;

    if state.state != "Locked" {
        return Err(E2eEpochRepoError::AccountNotInRequiredState(format!(
            "POST epochs is only allowed when account state = locked. Current: {}",
            db_state_to_api(&state.state)
        )));
    }

    let epoch_exists: Option<(Uuid,)> = sqlx::query_as(
        "SELECT key_epoch_id FROM flora_core.key_epoch_public_identities WHERE user_uuid = $1 AND key_epoch_id = $2",
    )
    .bind(user_uuid)
    .bind(request.new_key_epoch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    if epoch_exists.is_some() {
        return Err(E2eEpochRepoError::Conflict(
            "The provided newKeyEpochId already exists as an active epoch for this user.".into(),
        ));
    }

    let now = OffsetDateTime::now_utc();
    let kb = &request.key_backup;

    let existing_backup: Option<KeyBackupRevisionRow> = sqlx::query_as(
        r#"
        SELECT backup_revision, epoch_set_hash_base64url
        FROM flora_core.user_e2e_key_backups
        WHERE user_uuid = $1
        "#,
    )
    .bind(user_uuid)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    if let Some(existing) = &existing_backup
        && kb.backup_revision <= existing.backup_revision
    {
        return Err(E2eEpochRepoError::Conflict(
            "keyBackup.backupRevision must be greater than the current revision.".into(),
        ));
    }

    upsert_key_backup_tx(&mut tx, user_uuid, kb, now).await?;

    sqlx::query(
        r#"
        INSERT INTO flora_core.key_epoch_public_identities
            (user_uuid, key_epoch_id, epoch_account_identity_public_key_base64url, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $4)
        "#,
    )
    .bind(user_uuid)
    .bind(request.new_key_epoch_id)
    .bind(&request.new_epoch_account_identity_public_key_base64_url)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    let device_uuid = Uuid::now_v7();
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_device_keys
            (device_uuid, user_uuid, key_epoch_id, display_name,
             signing_public_key_base64url, agreement_public_key_base64url,
             status, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, 'Active', $7)
        "#,
    )
    .bind(device_uuid)
    .bind(user_uuid)
    .bind(request.new_key_epoch_id)
    .bind(request.new_device_display_name.as_deref().unwrap_or(""))
    .bind(&request.new_device_signing_public_key_base64_url)
    .bind(&request.new_device_agreement_public_key_base64_url)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    sqlx::query(
        r#"
        UPDATE flora_core.user_e2e_account_states
        SET state = 'ActiveNewEpoch', updated_at = $2
        WHERE user_uuid = $1
        "#,
    )
    .bind(user_uuid)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    tx.commit()
        .await
        .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    record_idempotency(
        pool,
        request.idempotency_key,
        user_uuid,
        "epochs",
        &body_hash,
    )
    .await?;
    Ok(())
}

pub async fn request_unlock_challenge(
    pool: &PgPool,
    user_uuid: Uuid,
) -> Result<UnlockChallengeResponseDto, E2eEpochRepoError> {
    let state = sqlx::query_as::<_, E2eAccountStateRow>(
        r#"
        SELECT state, "freeze", updated_at
        FROM flora_core.user_e2e_account_states
        WHERE user_uuid = $1
        "#,
    )
    .bind(user_uuid)
    .fetch_optional(pool)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    if state.as_ref().map(|s| s.state.as_str()) != Some("Recovering") {
        return Err(E2eEpochRepoError::AccountNotInRequiredState(
            "unlock-complete/challenge is only allowed when account state = recovering.".into(),
        ));
    }

    let challenge_id = Uuid::now_v7();
    let reset_request_id = Uuid::now_v7();
    let expires_at = OffsetDateTime::now_utc() + Duration::minutes(CHALLENGE_TTL_MINUTES);
    let preview = format!(
        "flora.messaging.unlock-complete.v1 | {user_uuid} | {reset_request_id} | {challenge_id} | \
         <backupKeyId> | <backupRevision> | <epochSetHashBase64Url> | <recoveredKeyEpochIds_sorted>"
    );

    sqlx::query(
        r#"
        INSERT INTO flora_core.user_e2e_unlock_challenges
            (challenge_id, user_uuid, reset_request_id, canonical_payload_preview,
             expires_at, is_used, created_at)
        VALUES ($1, $2, $3, $4, $5, false, $6)
        "#,
    )
    .bind(challenge_id)
    .bind(user_uuid)
    .bind(reset_request_id)
    .bind(&preview)
    .bind(expires_at)
    .bind(OffsetDateTime::now_utc())
    .execute(pool)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    Ok(UnlockChallengeResponseDto {
        challenge_id,
        reset_request_id,
        expires_at: format_utc(expires_at),
        canonical_payload_preview: preview,
    })
}

pub async fn unlock_complete(
    pool: &PgPool,
    tokens: &super::E2eProofTokens,
    user_uuid: Uuid,
    request: &UnlockCompleteRequestDto,
) -> Result<(), E2eEpochRepoError> {
    if request.recovered_key_epoch_ids.is_empty() {
        return Err(E2eEpochRepoError::RecoveredEpochsEmpty);
    }

    let recovered_set: HashSet<Uuid> = request.recovered_key_epoch_ids.iter().copied().collect();
    let identity_set: HashSet<Uuid> = request
        .epoch_identity_public_keys
        .iter()
        .map(|e| e.key_epoch_id)
        .collect();
    let sig_set: HashSet<Uuid> = request
        .epoch_unlock_signatures
        .iter()
        .map(|e| e.key_epoch_id)
        .collect();

    if recovered_set != identity_set || recovered_set != sig_set {
        return Err(E2eEpochRepoError::Conflict(
            "recoveredKeyEpochIds, epochIdentityPublicKeys, and epochUnlockSignatures must cover exactly the same set of keyEpochIds.".into(),
        ));
    }

    let body_hash = compute_body_hash(&format!(
        "{}:{}:{}",
        request.idempotency_key, request.challenge_id, request.key_backup.epoch_set_hash_base64_url
    ));
    match check_idempotency(
        pool,
        request.idempotency_key,
        user_uuid,
        "unlock-complete",
        &body_hash,
    )
    .await?
    {
        IdempotencyCheck::Replay => return Ok(()),
        IdempotencyCheck::Conflict(msg) => {
            return Err(E2eEpochRepoError::IdempotencyConflict(msg));
        }
        IdempotencyCheck::NotSeen => {}
    }

    // Errata-5: proof-токены проверяются криптографически (HMAC, TTL, binding к user),
    // а не только на непустоту. Достаточно одного валидного токена любого вида.
    let recovery_token = request
        .recovery_unlock_token
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let approval_token = request
        .trusted_device_approval_token
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());

    match (recovery_token, approval_token) {
        (None, None) => {
            return Err(E2eEpochRepoError::Forbidden(
                "One of recoveryUnlockToken or trustedDeviceApprovalToken is required.".into(),
            ));
        }
        (recovery, approval) => {
            let recovery_ok = recovery.map(|t| tokens.verify_recovery_unlock(t, user_uuid));
            let mut approval_error = None;
            let approval_claims =
                approval.and_then(
                    |t| match tokens.verify_device_approval_claims(t, user_uuid) {
                        Ok(claims) => Some(claims),
                        Err(error) => {
                            approval_error = Some(error);
                            None
                        }
                    },
                );
            let any_valid = matches!(recovery_ok, Some(Ok(()))) || approval_claims.is_some();
            if !any_valid {
                let detail = recovery_ok
                    .and_then(Result::err)
                    .or(approval_error)
                    .unwrap_or_else(|| "Proof-токен не прошёл проверку.".into());
                return Err(E2eEpochRepoError::ProofTokenInvalid(detail));
            }
            // Errata-8: an approval token finishes only the recovery of the device row
            // it was issued for, with the same keys the request submits.
            if let Some(claims) = approval_claims {
                if claims.key_epoch_id != request.key_backup.primary_key_epoch_id {
                    return Err(E2eEpochRepoError::Conflict(
                        "Approval token is bound to another key epoch.".into(),
                    ));
                }
                let row: Option<(String, String, String)> = sqlx::query_as(
                    r#"
                    SELECT status, signing_public_key_base64url, agreement_public_key_base64url
                    FROM flora_core.user_device_keys
                    WHERE device_uuid = $1 AND user_uuid = $2 AND key_epoch_id = $3
                    "#,
                )
                .bind(claims.new_device_uuid)
                .bind(user_uuid)
                .bind(claims.key_epoch_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;
                let matches_keys = row.is_some_and(|(status, signing, agreement)| {
                    matches!(status.as_str(), "Pending" | "Active")
                        && signing.trim() == request.new_device_signing_public_key_base64_url.trim()
                        && agreement.trim()
                            == request.new_device_agreement_public_key_base64_url.trim()
                });
                if !matches_keys {
                    return Err(E2eEpochRepoError::Forbidden(
                        "Approval token is not bound to the submitted device keys.".into(),
                    ));
                }
            }
        }
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    let state: Option<E2eAccountStateRow> = sqlx::query_as(
        r#"
        SELECT state, "freeze", updated_at
        FROM flora_core.user_e2e_account_states
        WHERE user_uuid = $1
        FOR UPDATE
        "#,
    )
    .bind(user_uuid)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    if state.as_ref().map(|s| s.state.as_str()) != Some("Recovering") {
        return Err(E2eEpochRepoError::AccountNotInRequiredState(
            "unlock-complete is only allowed when account state = recovering.".into(),
        ));
    }

    let challenge: Option<UnlockChallengeRow> = sqlx::query_as(
        r#"
        SELECT challenge_id, reset_request_id, expires_at, is_used
        FROM flora_core.user_e2e_unlock_challenges
        WHERE challenge_id = $1 AND user_uuid = $2
        FOR UPDATE
        "#,
    )
    .bind(request.challenge_id)
    .bind(user_uuid)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    let challenge = challenge
        .ok_or_else(|| E2eEpochRepoError::ChallengeExpiredOrUsed("Challenge not found.".into()))?;

    if challenge.is_used {
        return Err(E2eEpochRepoError::ChallengeExpiredOrUsed(
            "Challenge has already been used.".into(),
        ));
    }
    if OffsetDateTime::now_utc() > challenge.expires_at {
        return Err(E2eEpochRepoError::ChallengeExpiredOrUsed(
            "Challenge has expired.".into(),
        ));
    }
    if challenge.reset_request_id != request.reset_request_id {
        return Err(E2eEpochRepoError::ChallengeExpiredOrUsed(
            "challengeId does not match resetRequestId.".into(),
        ));
    }

    let existing_identities: Vec<EpochIdentityDbRow> = sqlx::query_as(
        r#"
        SELECT key_epoch_id, epoch_account_identity_public_key_base64url
        FROM flora_core.key_epoch_public_identities
        WHERE user_uuid = $1 AND key_epoch_id = ANY($2)
        "#,
    )
    .bind(user_uuid)
    .bind(&request.recovered_key_epoch_ids)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    let existing_identity_map: HashMap<Uuid, String> = existing_identities
        .into_iter()
        .map(|r| {
            (
                r.key_epoch_id,
                r.epoch_account_identity_public_key_base64url,
            )
        })
        .collect();

    let identity_key_map: HashMap<Uuid, &str> = request
        .epoch_identity_public_keys
        .iter()
        .map(|e| (e.key_epoch_id, e.value_base64_url.as_str()))
        .collect();
    let sig_map: HashMap<Uuid, &str> = request
        .epoch_unlock_signatures
        .iter()
        .map(|e| (e.key_epoch_id, e.value_base64_url.as_str()))
        .collect();

    let kb = &request.key_backup;
    let canonical_payload = build_canonical_unlock_payload(
        user_uuid,
        request.reset_request_id,
        request.challenge_id,
        kb.backup_key_id,
        kb.backup_revision,
        &kb.epoch_set_hash_base64_url,
        &request.recovered_key_epoch_ids,
    );

    for epoch_id in &recovered_set {
        let identity_public_key = identity_key_map
            .get(epoch_id)
            .copied()
            .ok_or_else(|| E2eEpochRepoError::Conflict("Missing epoch identity key.".into()))?;
        let signature = sig_map
            .get(epoch_id)
            .copied()
            .ok_or_else(|| E2eEpochRepoError::Conflict("Missing epoch unlock signature.".into()))?;

        if let Some(stored) = existing_identity_map.get(epoch_id)
            && stored != identity_public_key
        {
            return Err(E2eEpochRepoError::Conflict(format!(
                "Epoch {epoch_id}: submitted epochAccountIdentityPublicKey conflicts with the stored key."
            )));
        }

        if !verify_ed25519_signature(identity_public_key, &canonical_payload, signature) {
            return Err(E2eEpochRepoError::SignatureInvalid(format!(
                "Ed25519 signature verification failed for epoch {epoch_id}."
            )));
        }
    }

    let existing_backup: Option<KeyBackupRevisionRow> = sqlx::query_as(
        r#"
        SELECT backup_revision, epoch_set_hash_base64url
        FROM flora_core.user_e2e_key_backups
        WHERE user_uuid = $1
        "#,
    )
    .bind(user_uuid)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    if let Some(existing) = &existing_backup {
        if kb.backup_revision <= existing.backup_revision {
            return Err(E2eEpochRepoError::Conflict(
                "keyBackup.backupRevision must be greater than the current revision.".into(),
            ));
        }
        if existing.epoch_set_hash_base64url == kb.epoch_set_hash_base64_url {
            return Err(E2eEpochRepoError::EpochSetHashUnchanged);
        }
    }

    let now = OffsetDateTime::now_utc();
    upsert_key_backup_tx(&mut tx, user_uuid, kb, now).await?;

    for epoch_id in &recovered_set {
        if !existing_identity_map.contains_key(epoch_id) {
            let identity_public_key = identity_key_map[epoch_id];
            sqlx::query(
                r#"
                INSERT INTO flora_core.key_epoch_public_identities
                    (user_uuid, key_epoch_id, epoch_account_identity_public_key_base64url,
                     created_at, updated_at)
                VALUES ($1, $2, $3, $4, $4)
                "#,
            )
            .bind(user_uuid)
            .bind(epoch_id)
            .bind(identity_public_key)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;
        } else {
            sqlx::query(
                r#"
                UPDATE flora_core.key_epoch_public_identities
                SET updated_at = $3
                WHERE user_uuid = $1 AND key_epoch_id = $2
                "#,
            )
            .bind(user_uuid)
            .bind(epoch_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;
        }
    }

    let device_uuid = Uuid::now_v7();
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_device_keys
            (device_uuid, user_uuid, key_epoch_id, display_name,
             signing_public_key_base64url, agreement_public_key_base64url,
             status, created_at)
        VALUES ($1, $2, $3, '', $4, $5, 'Active', $6)
        "#,
    )
    .bind(device_uuid)
    .bind(user_uuid)
    .bind(kb.primary_key_epoch_id)
    .bind(&request.new_device_signing_public_key_base64_url)
    .bind(&request.new_device_agreement_public_key_base64_url)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    sqlx::query(
        r#"
        UPDATE flora_core.user_e2e_unlock_challenges
        SET is_used = true
        WHERE challenge_id = $1
        "#,
    )
    .bind(request.challenge_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    sqlx::query(
        r#"
        UPDATE flora_core.user_e2e_account_states
        SET state = 'Active', updated_at = $2
        WHERE user_uuid = $1
        "#,
    )
    .bind(user_uuid)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    tx.commit()
        .await
        .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    record_idempotency(
        pool,
        request.idempotency_key,
        user_uuid,
        "unlock-complete",
        &body_hash,
    )
    .await?;
    Ok(())
}

pub async fn add_pending_device(
    pool: &PgPool,
    user_uuid: Uuid,
    key_epoch_id: Uuid,
    request: &AddPendingDeviceRequestDto,
) -> Result<Uuid, E2eEpochRepoError> {
    let state = sqlx::query_as::<_, E2eAccountStateRow>(
        r#"
        SELECT state, "freeze", updated_at
        FROM flora_core.user_e2e_account_states
        WHERE user_uuid = $1
        "#,
    )
    .bind(user_uuid)
    .fetch_optional(pool)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    // Recovering разрешён (errata-5): в trusted-device flow новое устройство обязано
    // зарегистрировать pending-ключи для старой epoch до approve старым устройством.
    // Права pending-устройство не получает; Active — только через подписанный approve.
    let allowed = matches!(
        state.as_ref().map(|s| s.state.as_str()),
        Some("Active") | Some("ActiveNewEpoch") | Some("Recovering")
    );
    if !allowed {
        return Err(E2eEpochRepoError::AccountNotInRequiredState(
            "Adding a pending device is only allowed when account state = active, active_new_epoch or recovering."
                .into(),
        ));
    }

    let epoch_exists: Option<(Uuid,)> = sqlx::query_as(
        "SELECT key_epoch_id FROM flora_core.key_epoch_public_identities WHERE user_uuid = $1 AND key_epoch_id = $2",
    )
    .bind(user_uuid)
    .bind(key_epoch_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    if epoch_exists.is_none() {
        return Err(E2eEpochRepoError::NotFound(format!(
            "Key epoch {key_epoch_id} not found for this user."
        )));
    }

    let now = OffsetDateTime::now_utc();
    let device_uuid = Uuid::now_v7();
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_device_keys
            (device_uuid, user_uuid, key_epoch_id, display_name,
             signing_public_key_base64url, agreement_public_key_base64url,
             status, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, 'Pending', $7)
        "#,
    )
    .bind(device_uuid)
    .bind(user_uuid)
    .bind(key_epoch_id)
    .bind(request.display_name.as_deref().unwrap_or(""))
    .bind(&request.signing_public_key_base64_url)
    .bind(&request.agreement_public_key_base64_url)
    .bind(now)
    .execute(pool)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    Ok(device_uuid)
}

/// POST .../epochs/{keyEpochId}/devices/migrate-legacy — errata-7.
///
/// Records the account's **existing** legacy binding (`user_e2e_keys`: `(deviceUuid, agreementKey)`)
/// as the epoch's genesis device. This is a migration, not an enrollment: it is allowed only while
/// the epoch has no device rows, it never changes the legacy device id, and it requires the
/// presented agreement key to match the stored binding byte-for-byte. The epoch identity index is
/// written from the same request, exactly as `PUT key-backup` does for companion keys; every later
/// device still needs `pending` + an active device's Ed25519 approve.
///
/// # Errors
///
/// [`E2eEpochRepoError::InvalidRequest`] for a malformed public key,
/// [`E2eEpochRepoError::Forbidden`] when the account has no matching legacy binding,
/// [`E2eEpochRepoError::Conflict`] when the epoch already lists devices or the stored identity
/// differs, and [`E2eEpochRepoError::AccountNotInRequiredState`] for a forbidden FSM state.
pub async fn migrate_legacy_device(
    pool: &PgPool,
    user_uuid: Uuid,
    key_epoch_id: Uuid,
    request: &MigrateLegacyDeviceRequestDto,
) -> Result<Uuid, E2eEpochRepoError> {
    // The legacy binding belongs to the v1 bootstrap epoch; named epochs are created through
    // `POST epochs` / `unlock-complete`, never by migration.
    if key_epoch_id != fscp_core::BOOTSTRAP_KEY_EPOCH_ID {
        return Err(E2eEpochRepoError::InvalidRequest(
            "Legacy migration is only available for the bootstrap key epoch.".into(),
        ));
    }
    let (signing, agreement) = normalize_migrate_legacy_keys(request)?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;
    // Competitive first inserts of one epoch's genesis row are serialized by an advisory lock:
    // `FOR UPDATE` cannot lock a row that does not exist yet.
    let lock_scope = format!("{user_uuid}:{key_epoch_id}:device-migrate");
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(&lock_scope)
        .execute(&mut *tx)
        .await
        .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    let state: Option<E2eAccountStateRow> = sqlx::query_as(
        r#"
        SELECT state, "freeze", updated_at
        FROM flora_core.user_e2e_account_states
        WHERE user_uuid = $1
        "#,
    )
    .bind(user_uuid)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    // NotInitialized is the state of an account whose device created a fresh identity and never
    // uploaded a password backup; the legacy binding still proves the account's E2E identity.
    let allowed = !state.as_ref().is_some_and(|s| s.freeze)
        && matches!(
            state.as_ref().map(|s| s.state.as_str()),
            None | Some("NotInitialized")
                | Some("Active")
                | Some("ActiveNewEpoch")
                | Some("Recovering")
        );
    if !allowed {
        return Err(E2eEpochRepoError::AccountNotInRequiredState(
            "Legacy device migration is only allowed when the account is not locked or frozen."
                .into(),
        ));
    }

    let legacy: Option<(Option<Uuid>, String)> = sqlx::query_as(
        r#"
        SELECT device_uuid, public_key_base64
        FROM flora_core.user_e2e_keys
        WHERE user_uuid = $1
        "#,
    )
    .bind(user_uuid)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    let Some((legacy_device_uuid, legacy_key)) = legacy else {
        return Err(E2eEpochRepoError::Forbidden(
            "This account has no legacy E2E key binding to migrate.".into(),
        ));
    };
    let Some(legacy_device_uuid) = legacy_device_uuid else {
        return Err(E2eEpochRepoError::Forbidden(
            "This account's legacy E2E key binding carries no device id.".into(),
        ));
    };
    if normalize_public_key_32(&legacy_key).as_deref() != Some(agreement.as_str()) {
        return Err(E2eEpochRepoError::Forbidden(
            "The request agreement key does not match the stored legacy E2E key.".into(),
        ));
    }

    let rows: Vec<DeviceKeyDbRow> = sqlx::query_as(
        r#"
        SELECT device_uuid, key_epoch_id, display_name,
               signing_public_key_base64url, agreement_public_key_base64url,
               status, created_at, last_seen_at, revoked_at
        FROM flora_core.user_device_keys
        WHERE user_uuid = $1 AND key_epoch_id = $2
        FOR UPDATE
        "#,
    )
    .bind(user_uuid)
    .bind(key_epoch_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    let now = OffsetDateTime::now_utc();
    if let Some(row) = rows
        .iter()
        .find(|row| row.device_uuid == legacy_device_uuid)
    {
        let stored_signing = normalize_public_key_32(&row.signing_public_key_base64url);
        let stored_agreement = normalize_public_key_32(&row.agreement_public_key_base64url);
        if stored_signing.as_deref() != Some(signing.as_str())
            || stored_agreement.as_deref() != Some(agreement.as_str())
        {
            return Err(E2eEpochRepoError::Conflict(
                "The legacy device registration carries different keys.".into(),
            ));
        }
        if row.status == "Revoked" {
            return Err(E2eEpochRepoError::Conflict(
                "Revoked device cannot be migrated.".into(),
            ));
        }
        ensure_epoch_identity_tx(&mut tx, user_uuid, key_epoch_id, &signing, now).await?;
        if row.status != "Active" {
            sqlx::query(
                r#"
                UPDATE flora_core.user_device_keys
                SET status = 'Active', last_seen_at = $4
                WHERE device_uuid = $1 AND user_uuid = $2 AND key_epoch_id = $3
                "#,
            )
            .bind(legacy_device_uuid)
            .bind(user_uuid)
            .bind(key_epoch_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;
        }
        tx.commit()
            .await
            .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;
        return Ok(legacy_device_uuid);
    }

    if !rows.is_empty() {
        return Err(E2eEpochRepoError::Conflict(
            "The key epoch already has registered devices; register as pending and approve.".into(),
        ));
    }

    ensure_epoch_identity_tx(&mut tx, user_uuid, key_epoch_id, &signing, now).await?;
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_device_keys
            (device_uuid, user_uuid, key_epoch_id, display_name,
             signing_public_key_base64url, agreement_public_key_base64url,
             status, created_at, last_seen_at)
        VALUES ($1, $2, $3, $4, $5, $6, 'Active', $7, $7)
        "#,
    )
    .bind(legacy_device_uuid)
    .bind(user_uuid)
    .bind(key_epoch_id)
    .bind(request.display_name.as_deref().unwrap_or(""))
    .bind(&signing)
    .bind(&agreement)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    tx.commit()
        .await
        .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;
    Ok(legacy_device_uuid)
}

/// Validates and canonicalises the two public keys of a legacy migration request.
fn normalize_migrate_legacy_keys(
    request: &MigrateLegacyDeviceRequestDto,
) -> Result<(String, String), E2eEpochRepoError> {
    let signing =
        normalize_public_key_32(&request.signing_public_key_base64_url).ok_or_else(|| {
            E2eEpochRepoError::InvalidRequest(
                "signingPublicKeyBase64Url must be a 32-byte Ed25519 public key.".into(),
            )
        })?;
    let agreement =
        normalize_public_key_32(&request.agreement_public_key_base64_url).ok_or_else(|| {
            E2eEpochRepoError::InvalidRequest(
                "agreementPublicKeyBase64Url must be a 32-byte X25519 public key.".into(),
            )
        })?;
    Ok((signing, agreement))
}

/// Inserts the epoch identity row or checks that the stored key matches the presented one.
async fn ensure_epoch_identity_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_uuid: Uuid,
    key_epoch_id: Uuid,
    signing_public_key_base64url: &str,
    now: OffsetDateTime,
) -> Result<(), E2eEpochRepoError> {
    let existing: Option<EpochIdentityDbRow> = sqlx::query_as(
        r#"
        SELECT key_epoch_id, epoch_account_identity_public_key_base64url
        FROM flora_core.key_epoch_public_identities
        WHERE user_uuid = $1 AND key_epoch_id = $2
        "#,
    )
    .bind(user_uuid)
    .bind(key_epoch_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    if let Some(existing) = existing {
        if normalize_public_key_32(&existing.epoch_account_identity_public_key_base64url).as_deref()
            != Some(signing_public_key_base64url)
        {
            return Err(E2eEpochRepoError::Conflict(
                "The epoch identity key differs from the stored one.".into(),
            ));
        }
        return Ok(());
    }

    sqlx::query(
        r#"
        INSERT INTO flora_core.key_epoch_public_identities
            (user_uuid, key_epoch_id, epoch_account_identity_public_key_base64url,
             created_at, updated_at)
        VALUES ($1, $2, $3, $4, $4)
        "#,
    )
    .bind(user_uuid)
    .bind(key_epoch_id)
    .bind(signing_public_key_base64url)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;
    Ok(())
}

pub async fn fetch_devices(
    pool: &PgPool,
    user_uuid: Uuid,
    key_epoch_id: Uuid,
) -> Result<Vec<DeviceKeyEntryDto>, String> {
    let rows: Vec<DeviceKeyDbRow> = sqlx::query_as(
        r#"
        SELECT device_uuid, key_epoch_id, display_name,
               signing_public_key_base64url, agreement_public_key_base64url,
               status, created_at, last_seen_at, revoked_at
        FROM flora_core.user_device_keys
        WHERE user_uuid = $1 AND key_epoch_id = $2
        ORDER BY created_at ASC
        "#,
    )
    .bind(user_uuid)
    .bind(key_epoch_id)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(rows.into_iter().map(Into::into).collect())
}

/// Canonical payload approve-подписи (подписывает active-устройство той же epoch).
pub fn build_canonical_device_approve_payload(
    user_uuid: Uuid,
    key_epoch_id: Uuid,
    new_device_uuid: Uuid,
    approving_device_uuid: Uuid,
) -> String {
    format!(
        "flora.messaging.device-approve.v1 | {user_uuid} | {key_epoch_id} | {new_device_uuid} | {approving_device_uuid}"
    )
}

/// POST .../epochs/{keyEpochId}/devices/{deviceUuid}/approve (errata-5).
///
/// Инвариант e2e_security.md: «новое устройство не становится trusted только по JWT» —
/// перевод Pending → Active требует Ed25519-подписи **другого active-устройства той же
/// epoch** над canonical payload. Идемпотентно для уже Active устройства.
pub async fn approve_device(
    pool: &PgPool,
    user_uuid: Uuid,
    key_epoch_id: Uuid,
    device_uuid: Uuid,
    approving_device_uuid: Uuid,
    approval_signature_base64_url: &str,
) -> Result<(), E2eEpochRepoError> {
    let state = sqlx::query_as::<_, E2eAccountStateRow>(
        r#"
        SELECT state, "freeze", updated_at
        FROM flora_core.user_e2e_account_states
        WHERE user_uuid = $1
        "#,
    )
    .bind(user_uuid)
    .fetch_optional(pool)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    let allowed = matches!(
        state.as_ref().map(|s| s.state.as_str()),
        Some("Active") | Some("ActiveNewEpoch") | Some("Recovering")
    );
    if !allowed {
        return Err(E2eEpochRepoError::AccountNotInRequiredState(
            "Device approve is only allowed when account state = active, active_new_epoch or recovering."
                .into(),
        ));
    }

    if approving_device_uuid == device_uuid {
        return Err(E2eEpochRepoError::Conflict(
            "Device cannot approve itself.".into(),
        ));
    }

    let pending: Option<DeviceStatusRow> = sqlx::query_as(
        r#"
        SELECT status
        FROM flora_core.user_device_keys
        WHERE device_uuid = $1 AND user_uuid = $2 AND key_epoch_id = $3
        "#,
    )
    .bind(device_uuid)
    .bind(user_uuid)
    .bind(key_epoch_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    let pending = pending.ok_or_else(|| {
        E2eEpochRepoError::NotFound(format!(
            "Device {device_uuid} not found for epoch {key_epoch_id}."
        ))
    })?;
    if pending.status == "Revoked" {
        return Err(E2eEpochRepoError::Conflict(
            "Revoked device cannot be approved.".into(),
        ));
    }

    let approver: Option<DeviceSigningKeyRow> = sqlx::query_as(
        r#"
        SELECT status, signing_public_key_base64url
        FROM flora_core.user_device_keys
        WHERE device_uuid = $1 AND user_uuid = $2 AND key_epoch_id = $3
        "#,
    )
    .bind(approving_device_uuid)
    .bind(user_uuid)
    .bind(key_epoch_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    let approver = approver.ok_or_else(|| {
        E2eEpochRepoError::NotFound(format!(
            "Approving device {approving_device_uuid} not found for epoch {key_epoch_id}."
        ))
    })?;
    if approver.status != "Active" {
        return Err(E2eEpochRepoError::Forbidden(
            "Approving device must be active in this key epoch.".into(),
        ));
    }

    let payload = build_canonical_device_approve_payload(
        user_uuid,
        key_epoch_id,
        device_uuid,
        approving_device_uuid,
    );
    if !verify_ed25519_signature(
        &approver.signing_public_key_base64url,
        &payload,
        approval_signature_base64_url,
    ) {
        return Err(E2eEpochRepoError::SignatureInvalid(
            "Ed25519 approval signature verification failed.".into(),
        ));
    }

    if pending.status != "Active" {
        sqlx::query(
            r#"
            UPDATE flora_core.user_device_keys
            SET status = 'Active', last_seen_at = $4
            WHERE device_uuid = $1 AND user_uuid = $2 AND key_epoch_id = $3
            "#,
        )
        .bind(device_uuid)
        .bind(user_uuid)
        .bind(key_epoch_id)
        .bind(OffsetDateTime::now_utc())
        .execute(pool)
        .await
        .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;
    }
    Ok(())
}

pub async fn revoke_device(
    pool: &PgPool,
    user_uuid: Uuid,
    key_epoch_id: Uuid,
    device_uuid: Uuid,
) -> Result<(), E2eEpochRepoError> {
    let device: Option<DeviceStatusRow> = sqlx::query_as(
        r#"
        SELECT status
        FROM flora_core.user_device_keys
        WHERE device_uuid = $1 AND user_uuid = $2 AND key_epoch_id = $3
        "#,
    )
    .bind(device_uuid)
    .bind(user_uuid)
    .bind(key_epoch_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    let device = device.ok_or_else(|| {
        E2eEpochRepoError::NotFound(format!(
            "Device {device_uuid} not found for epoch {key_epoch_id}."
        ))
    })?;

    if device.status == "Revoked" {
        return Ok(());
    }

    sqlx::query(
        r#"
        UPDATE flora_core.user_device_keys
        SET status = 'Revoked', revoked_at = $4
        WHERE device_uuid = $1 AND user_uuid = $2 AND key_epoch_id = $3
        "#,
    )
    .bind(device_uuid)
    .bind(user_uuid)
    .bind(key_epoch_id)
    .bind(OffsetDateTime::now_utc())
    .execute(pool)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;
    Ok(())
}

async fn upsert_key_backup_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_uuid: Uuid,
    kb: &KeyBackupPayloadDto,
    now: OffsetDateTime,
) -> Result<(), E2eEpochRepoError> {
    let existing: Option<(Uuid,)> = sqlx::query_as(
        "SELECT user_uuid FROM flora_core.user_e2e_key_backups WHERE user_uuid = $1",
    )
    .bind(user_uuid)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    if existing.is_none() {
        sqlx::query(
            r#"
            INSERT INTO flora_core.user_e2e_key_backups
                (user_uuid, version, backup_revision, backup_key_id, primary_key_epoch_id,
                 epoch_set_revision, epoch_set_hash_base64url,
                 kdf_name, kdf_memory_kib, kdf_iterations, kdf_parallelism, kdf_salt_base64url,
                 aead_name, aead_nonce_base64url, ciphertext_base64url, created_at, updated_at)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$16)
            "#,
        )
        .bind(user_uuid)
        .bind(kb.version)
        .bind(kb.backup_revision)
        .bind(kb.backup_key_id)
        .bind(kb.primary_key_epoch_id)
        .bind(kb.epoch_set_revision)
        .bind(&kb.epoch_set_hash_base64_url)
        .bind(&kb.kdf.name)
        .bind(kb.kdf.memory_ki_b)
        .bind(kb.kdf.iterations)
        .bind(kb.kdf.parallelism)
        .bind(&kb.kdf.salt_base64_url)
        .bind(&kb.aead.name)
        .bind(&kb.aead.nonce_base64_url)
        .bind(&kb.ciphertext_base64_url)
        .bind(now)
        .execute(&mut **tx)
        .await
        .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;
    } else {
        sqlx::query(
            r#"
            UPDATE flora_core.user_e2e_key_backups SET
                version = $2, backup_revision = $3, backup_key_id = $4,
                primary_key_epoch_id = $5, epoch_set_revision = $6,
                epoch_set_hash_base64url = $7,
                kdf_name = $8, kdf_memory_kib = $9, kdf_iterations = $10,
                kdf_parallelism = $11, kdf_salt_base64url = $12,
                aead_name = $13, aead_nonce_base64url = $14,
                ciphertext_base64url = $15, updated_at = $16
            WHERE user_uuid = $1
            "#,
        )
        .bind(user_uuid)
        .bind(kb.version)
        .bind(kb.backup_revision)
        .bind(kb.backup_key_id)
        .bind(kb.primary_key_epoch_id)
        .bind(kb.epoch_set_revision)
        .bind(&kb.epoch_set_hash_base64_url)
        .bind(&kb.kdf.name)
        .bind(kb.kdf.memory_ki_b)
        .bind(kb.kdf.iterations)
        .bind(kb.kdf.parallelism)
        .bind(&kb.kdf.salt_base64_url)
        .bind(&kb.aead.name)
        .bind(&kb.aead.nonce_base64_url)
        .bind(&kb.ciphertext_base64_url)
        .bind(now)
        .execute(&mut **tx)
        .await
        .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;
    }
    Ok(())
}

async fn check_idempotency(
    pool: &PgPool,
    idempotency_key: Uuid,
    user_uuid: Uuid,
    operation: &str,
    body_hash: &str,
) -> Result<IdempotencyCheck, E2eEpochRepoError> {
    let existing: Option<IdempotencyRow> = sqlx::query_as(
        r#"
        SELECT user_uuid, operation, request_body_hash
        FROM flora_core.user_e2e_idempotency_records
        WHERE idempotency_key = $1
        "#,
    )
    .bind(idempotency_key)
    .fetch_optional(pool)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;

    let Some(existing) = existing else {
        return Ok(IdempotencyCheck::NotSeen);
    };

    if existing.user_uuid != user_uuid || existing.operation != operation {
        return Ok(IdempotencyCheck::Conflict(
            "Idempotency key belongs to a different user or operation.".into(),
        ));
    }
    if !existing.request_body_hash.eq_ignore_ascii_case(body_hash) {
        return Ok(IdempotencyCheck::Conflict(
            "Idempotency key was already used with a different request body.".into(),
        ));
    }
    Ok(IdempotencyCheck::Replay)
}

enum IdempotencyCheck {
    NotSeen,
    Replay,
    Conflict(String),
}

async fn record_idempotency(
    pool: &PgPool,
    idempotency_key: Uuid,
    user_uuid: Uuid,
    operation: &str,
    body_hash: &str,
) -> Result<(), E2eEpochRepoError> {
    let now = OffsetDateTime::now_utc();
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_e2e_idempotency_records
            (idempotency_key, user_uuid, operation, request_body_hash, created_at, expires_at)
        VALUES ($1, $2, $3, $4, $5, $6)
        ON CONFLICT (idempotency_key) DO NOTHING
        "#,
    )
    .bind(idempotency_key)
    .bind(user_uuid)
    .bind(operation)
    .bind(body_hash)
    .bind(now)
    .bind(now + Duration::days(7))
    .execute(pool)
    .await
    .map_err(|e| E2eEpochRepoError::Internal(e.to_string()))?;
    Ok(())
}

fn build_canonical_unlock_payload(
    user_uuid: Uuid,
    reset_request_id: Uuid,
    challenge_id: Uuid,
    backup_key_id: Uuid,
    backup_revision: i32,
    epoch_set_hash_base64_url: &str,
    recovered_key_epoch_ids: &[Uuid],
) -> String {
    let mut sorted: Vec<Uuid> = recovered_key_epoch_ids.to_vec();
    sorted.sort();
    let sorted_ids: String = sorted
        .iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "flora.messaging.unlock-complete.v1 | {user_uuid} | {reset_request_id} | {challenge_id} | \
         {backup_key_id} | {backup_revision} | {epoch_set_hash_base64_url} | {sorted_ids}"
    )
}

fn verify_ed25519_signature(
    public_key_base64_url: &str,
    message: &str,
    signature_base64_url: &str,
) -> bool {
    let Ok(pk_bytes) = decode_base64_url(public_key_base64_url) else {
        return false;
    };
    let Ok(sig_bytes) = decode_base64_url(signature_base64_url) else {
        return false;
    };
    let Ok(pk_array): Result<[u8; 32], _> = pk_bytes.try_into() else {
        return false;
    };
    let Ok(sig_array): Result<[u8; 64], _> = sig_bytes.try_into() else {
        return false;
    };
    let Ok(vk) = VerifyingKey::from_bytes(&pk_array) else {
        return false;
    };
    vk.verify(message.as_bytes(), &Signature::from_bytes(&sig_array))
        .is_ok()
}

fn decode_base64_url(s: &str) -> Result<Vec<u8>, base64::DecodeError> {
    URL_SAFE_NO_PAD.decode(s)
}

fn compute_body_hash(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    hex::encode(digest)
}

fn db_state_to_api(state: &str) -> String {
    match state {
        "NotInitialized" => "not_initialized".into(),
        "Active" => "active".into(),
        "Locked" => "locked".into(),
        "ActiveNewEpoch" => "active_new_epoch".into(),
        "Recovering" => "recovering".into(),
        "Rotating" => "rotating".into(),
        "Frozen" => "frozen".into(),
        other => other.to_ascii_lowercase(),
    }
}

fn format_utc(dt: OffsetDateTime) -> String {
    flora_shared::time_fmt::format_utc_millis(dt).unwrap_or_default()
}

#[derive(sqlx::FromRow)]
struct KeyBackupRevisionRow {
    backup_revision: i32,
    epoch_set_hash_base64url: String,
}

#[derive(sqlx::FromRow)]
struct EpochIdentityDbRow {
    key_epoch_id: Uuid,
    epoch_account_identity_public_key_base64url: String,
}

#[derive(sqlx::FromRow)]
struct UnlockChallengeRow {
    reset_request_id: Uuid,
    expires_at: OffsetDateTime,
    is_used: bool,
}

#[derive(sqlx::FromRow)]
struct DeviceKeyDbRow {
    device_uuid: Uuid,
    key_epoch_id: Uuid,
    display_name: String,
    signing_public_key_base64url: String,
    agreement_public_key_base64url: String,
    status: String,
    created_at: OffsetDateTime,
    last_seen_at: Option<OffsetDateTime>,
    revoked_at: Option<OffsetDateTime>,
}

#[derive(sqlx::FromRow)]
struct DeviceStatusRow {
    status: String,
}

#[derive(sqlx::FromRow)]
struct DeviceSigningKeyRow {
    status: String,
    signing_public_key_base64url: String,
}

#[derive(sqlx::FromRow)]
struct IdempotencyRow {
    user_uuid: Uuid,
    operation: String,
    request_body_hash: String,
}

impl From<DeviceKeyDbRow> for DeviceKeyEntryDto {
    fn from(r: DeviceKeyDbRow) -> Self {
        Self {
            device_uuid: r.device_uuid,
            key_epoch_id: r.key_epoch_id,
            display_name: r.display_name,
            signing_public_key_base64_url: r.signing_public_key_base64url,
            agreement_public_key_base64_url: r.agreement_public_key_base64url,
            status: r.status.to_ascii_lowercase(),
            created_at: format_utc(r.created_at),
            last_seen_at: r.last_seen_at.map(format_utc),
            revoked_at: r.revoked_at.map(format_utc),
        }
    }
}

#[cfg(test)]
mod migrate_legacy_tests {
    use super::*;
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};

    fn request(signing: &str, agreement: &str) -> MigrateLegacyDeviceRequestDto {
        MigrateLegacyDeviceRequestDto {
            signing_public_key_base64_url: signing.to_string(),
            agreement_public_key_base64_url: agreement.to_string(),
            display_name: Some("Shell".into()),
        }
    }

    #[test]
    fn std_and_url_safe_keys_normalize_to_one_canonical_form() {
        let key = [7u8; 32];
        let canonical = URL_SAFE_NO_PAD.encode(key);
        let std = STANDARD.encode(key);
        assert!(std.contains('='));
        let (signing, agreement) =
            normalize_migrate_legacy_keys(&request(&std, &std)).expect("normalised");
        assert_eq!(signing, canonical);
        assert_eq!(agreement, canonical);
    }

    #[test]
    fn malformed_or_wrong_length_keys_are_invalid_requests() {
        let short = URL_SAFE_NO_PAD.encode([1u8; 31]);
        let garbage = "not base64!";
        assert!(matches!(
            normalize_migrate_legacy_keys(&request(&short, &URL_SAFE_NO_PAD.encode([2u8; 32]))),
            Err(E2eEpochRepoError::InvalidRequest(_))
        ));
        assert!(matches!(
            normalize_migrate_legacy_keys(&request(&URL_SAFE_NO_PAD.encode([2u8; 32]), garbage)),
            Err(E2eEpochRepoError::InvalidRequest(_))
        ));
    }
}
