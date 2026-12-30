//! PostgreSQL-реализация FCS-2 порта (`fscp_v2.md` §3.2–§10; feature `fcs2`).
//!
//! Собственные таблицы Messaging: `user_device_keys_v2`,
//! `user_device_key_bundle_revisions_v2`, `user_device_pre_key_leases_v2`,
//! `user_device_approvals_v2`, `user_e2e_key_epochs_v2`, `user_e2e_key_backups_v2`,
//! `user_e2e_recovery_backups_v2`, `user_message_send_replays_v2` (3a-2a),
//! `user_messages`; D2D-конверт — `user_device_recovery_envelopes` (v1-транспорт,
//! та же replay/TTL-семантика). v1-таблицы `user_e2e_account_states`,
//! `user_e2e_idempotency_records` читаются read-only для FSM/idempotency.
//! Чужих модулей не читает; ciphertext не расшифровывает.
//!
//! Атомарность:
//! * `reserve_lease` — одна транзакция: TTL-sweep, idempotent replay по
//!   `lease_id`, материализация пула `available`, `SELECT … FOR UPDATE SKIP
//!   LOCKED` + `UPDATE` одного OPK;
//! * `persist_accepted_send` — одна транзакция: replay-строка, `reserved →
//!   consumed` с проверкой `expiresAt` внутри, запись сообщения и frank receipt;
//! * `put_key_backup`/`put_recovery_backup`/`unlock_complete`/`create_epoch` —
//!   advisory lock пользователя + CAS по watermark/revision + identity upserts
//!   в одной транзакции;
//! * `put_device_bundle`/`approve_device` — advisory lock устройства, revision
//!   CAS, retained previous revision и approve-запись атомарно.

use flora_messaging_contracts::{
    DeviceKeyStatusV2, FSCP_V2_MAX_ACTIVE_DEVICES_PER_EPOCH, FSCP_V2_MAX_PENDING_DEVICES_PER_EPOCH,
    FSCP_V2_PENDING_DEVICE_TTL_SECONDS, PreKeyStateV2,
};
use sqlx::{PgPool, Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application::fscp_v2::epochs::EPOCHS_V2_IDEMPOTENCY_SCOPE;
use crate::application::fscp_v2::registry::{bundle_signing_keys, parse_epoch_status};
use crate::application::fscp_v2::types::{
    BoxFuture, FscpV2AcceptedSend, FscpV2AccountState, FscpV2ActiveDevice, FscpV2ApproveOutcome,
    FscpV2ApproveWrite, FscpV2D2dEnvelopeWrite, FscpV2D2dStoreError, FscpV2DeviceBundleOutcome,
    FscpV2DeviceBundleWrite, FscpV2DeviceRecord, FscpV2EpochIdentity, FscpV2EpochIdentityWrite,
    FscpV2EpochRecord, FscpV2EpochWrite, FscpV2EpochWriteOutcome, FscpV2HistoryBackupWrite,
    FscpV2HistoryWriteOutcome, FscpV2Idempotency, FscpV2KeyBackupWrite, FscpV2LeaseKey,
    FscpV2LeaseRow, FscpV2PendingDevice, FscpV2PersistOutcome, FscpV2RecoveryBackupWrite,
    FscpV2ReserveLease, FscpV2ReserveOutcome, FscpV2RetainedBundle, FscpV2StateTransition,
    FscpV2Store, FscpV2StoredApproval, FscpV2StoredD2dEnvelope, FscpV2StoredHistoryBackup,
    FscpV2StoredKeyBackup, FscpV2StoredRecoveryBackup, FscpV2StoredSend, FscpV2UnlockWrite,
    FscpV2UnlockWriteOutcome, FscpV2WriteOutcome,
};
use crate::application::fscp_v2::unlock::UNLOCK_V2_IDEMPOTENCY_SCOPE;
use crate::infrastructure::e2e_epochs::E2eEpochRepoError;

/// PostgreSQL store FCS-2.
pub struct FscpV2PgStore {
    pool: PgPool,
}

impl FscpV2PgStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn select_stored_send(
        &self,
        sender_user_uuid: Uuid,
        wire_message_uuid: Uuid,
    ) -> Result<Option<FscpV2StoredSend>, String> {
        let row = sqlx::query(
            r#"
            SELECT wire_sha256, persisted_message_uuid, receiver_user_uuid,
                   created_at, encrypted_for_sender
            FROM flora_core.user_message_send_replays_v2
            WHERE sender_user_uuid = $1 AND wire_message_uuid = $2
            "#,
        )
        .bind(sender_user_uuid)
        .bind(wire_message_uuid)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| e.to_string())?;
        row.map(stored_send_from_row).transpose()
    }
}

/// Исход повторного `idempotencyKey` (тот же `leaseId`): live/owned lease —
/// `AlreadyReserved`, иначе `LeaseIdConflict`; `None` — строки нет.
///
/// `executor` — пул для pre-check и `&mut *tx` внутри reserve-транзакции:
/// чтение под advisory lock обязано идти той же транзакцией (иначе pool-
/// сатурация даёт `PoolTimedOut` вместо `AlreadyReserved`).
async fn lease_id_outcome<'e, E>(
    executor: E,
    lease_id: Uuid,
    request: &FscpV2ReserveLease,
) -> Result<Option<FscpV2ReserveOutcome>, String>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let Some(row) = sqlx::query(
        r#"
        SELECT user_uuid, key_epoch_id, device_uuid, pre_key_id,
               recipient_device_key_id, state, reserved_by_device_uuid, expires_at
        FROM flora_core.user_device_pre_key_leases_v2
        WHERE lease_id = $1
        "#,
    )
    .bind(lease_id)
    .fetch_optional(executor)
    .await
    .map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let pre_key_id: Uuid = row.try_get("pre_key_id").map_err(|e| e.to_string())?;
    let target_user: Uuid = row.try_get("user_uuid").map_err(|e| e.to_string())?;
    let target_epoch: Uuid = row.try_get("key_epoch_id").map_err(|e| e.to_string())?;
    let target_device: Uuid = row.try_get("device_uuid").map_err(|e| e.to_string())?;
    let recipient_device_key_id: Uuid = row
        .try_get("recipient_device_key_id")
        .map_err(|e| e.to_string())?;
    let raw_state: String = row.try_get("state").map_err(|e| e.to_string())?;
    let reserved_by: Option<Uuid> = row
        .try_get("reserved_by_device_uuid")
        .map_err(|e| e.to_string())?;
    let expires_at: Option<OffsetDateTime> =
        row.try_get("expires_at").map_err(|e| e.to_string())?;
    let same_target = recipient_device_key_id == request.recipient_device_key_id
        && target_user == request.target.user_uuid
        && target_epoch == request.target.key_epoch_id
        && target_device == request.target.device_uuid;
    let live = raw_state == "reserved"
        && expires_at.is_some_and(|expires_at| expires_at > request.now)
        && reserved_by == Some(request.requesting_device_uuid);
    let Some(expires_at) = expires_at.filter(|_| same_target && live) else {
        return Ok(Some(FscpV2ReserveOutcome::LeaseIdConflict));
    };
    Ok(Some(FscpV2ReserveOutcome::AlreadyReserved {
        pre_key_id,
        expires_at,
    }))
}

fn stored_send_from_row(row: sqlx::postgres::PgRow) -> Result<FscpV2StoredSend, String> {
    let wire: Vec<u8> = row.try_get("wire_sha256").map_err(|e| e.to_string())?;
    let wire_sha256: [u8; 32] = wire
        .try_into()
        .map_err(|_| "send replay: wire_sha256 не 32 байта".to_string())?;
    Ok(FscpV2StoredSend {
        wire_sha256,
        persisted_message_uuid: row
            .try_get("persisted_message_uuid")
            .map_err(|e| e.to_string())?,
        receiver_user_uuid: row
            .try_get("receiver_user_uuid")
            .map_err(|e| e.to_string())?,
        created_at: row.try_get("created_at").map_err(|e| e.to_string())?,
        encrypted_for_sender: row
            .try_get("encrypted_for_sender")
            .map_err(|e| e.to_string())?,
    })
}

fn parse_status(raw: &str) -> Result<DeviceKeyStatusV2, String> {
    match raw {
        "pending" => Ok(DeviceKeyStatusV2::Pending),
        "active" => Ok(DeviceKeyStatusV2::Active),
        "revoked" => Ok(DeviceKeyStatusV2::Revoked),
        other => Err(format!("device record: неизвестный status {other}")),
    }
}

fn parse_state(raw: &str) -> Result<PreKeyStateV2, String> {
    match raw {
        "available" => Ok(PreKeyStateV2::Available),
        "reserved" => Ok(PreKeyStateV2::Reserved),
        "consumed" => Ok(PreKeyStateV2::Consumed),
        "discarded" => Ok(PreKeyStateV2::Discarded),
        other => Err(format!("pre-key lease: неизвестный state {other}")),
    }
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|db| db.code())
        .is_some_and(|code| code == "23505")
}

impl FscpV2Store for FscpV2PgStore {
    fn stored_send<'a>(
        &'a self,
        sender_user_uuid: Uuid,
        wire_message_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredSend>, String>> {
        Box::pin(self.select_stored_send(sender_user_uuid, wire_message_uuid))
    }

    fn device_records<'a>(
        &'a self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2DeviceRecord>, String>> {
        Box::pin(async move {
            let rows = sqlx::query(
                r#"
                SELECT user_uuid, key_epoch_id, device_uuid, device_key_id, status,
                       bundle_revision, bundle_canonical_json,
                       account_identity_ed25519_public_key_base64_url,
                       account_identity_ml_dsa65_public_key_base64_url
                FROM flora_core.user_device_keys_v2
                WHERE user_uuid = $1 AND device_uuid = $2
                ORDER BY key_epoch_id
                "#,
            )
            .bind(user_uuid)
            .bind(device_uuid)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            rows.into_iter()
                .map(|row| {
                    let raw_status: String = row.try_get("status").map_err(|e| e.to_string())?;
                    let revision: i64 =
                        row.try_get("bundle_revision").map_err(|e| e.to_string())?;
                    Ok(FscpV2DeviceRecord {
                        user_uuid: row.try_get("user_uuid").map_err(|e| e.to_string())?,
                        key_epoch_id: row.try_get("key_epoch_id").map_err(|e| e.to_string())?,
                        device_uuid: row.try_get("device_uuid").map_err(|e| e.to_string())?,
                        device_key_id: row.try_get("device_key_id").map_err(|e| e.to_string())?,
                        status: parse_status(&raw_status)?,
                        bundle_revision: u64::try_from(revision)
                            .map_err(|_| "device record: bundle_revision < 0".to_string())?,
                        bundle_canonical_json: row
                            .try_get("bundle_canonical_json")
                            .map_err(|e| e.to_string())?,
                        account_identity_ed25519_public_key_base64_url: row
                            .try_get("account_identity_ed25519_public_key_base64_url")
                            .map_err(|e| e.to_string())?,
                        account_identity_ml_dsa65_public_key_base64_url: row
                            .try_get("account_identity_ml_dsa65_public_key_base64_url")
                            .map_err(|e| e.to_string())?,
                    })
                })
                .collect()
        })
    }

    fn current_primary_epoch<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<Uuid>, String>> {
        Box::pin(async move {
            sqlx::query_scalar::<_, Uuid>(
                r#"
                SELECT key_epoch_id
                FROM flora_core.user_e2e_key_epochs_v2
                WHERE user_uuid = $1 AND is_primary
                "#,
            )
            .bind(user_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| e.to_string())
        })
    }

    fn active_devices<'a>(
        &'a self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2ActiveDevice>, String>> {
        Box::pin(async move {
            let rows = sqlx::query(
                r#"
                SELECT key_epoch_id, device_uuid, device_key_id
                FROM flora_core.user_device_keys_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND status = 'active'
                ORDER BY device_uuid
                "#,
            )
            .bind(user_uuid)
            .bind(key_epoch_id)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            rows.into_iter()
                .map(|row| {
                    Ok(FscpV2ActiveDevice {
                        user_uuid,
                        key_epoch_id: row.try_get("key_epoch_id").map_err(|e| e.to_string())?,
                        device_uuid: row.try_get("device_uuid").map_err(|e| e.to_string())?,
                        device_key_id: row.try_get("device_key_id").map_err(|e| e.to_string())?,
                    })
                })
                .collect()
        })
    }

    fn active_devices_outside_epoch<'a>(
        &'a self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2ActiveDevice>, String>> {
        Box::pin(async move {
            let rows = sqlx::query(
                r#"
                SELECT key_epoch_id, device_uuid, device_key_id
                FROM flora_core.user_device_keys_v2
                WHERE user_uuid = $1 AND key_epoch_id <> $2 AND status = 'active'
                ORDER BY key_epoch_id, device_uuid
                "#,
            )
            .bind(user_uuid)
            .bind(key_epoch_id)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            rows.into_iter()
                .map(|row| {
                    Ok(FscpV2ActiveDevice {
                        user_uuid,
                        key_epoch_id: row.try_get("key_epoch_id").map_err(|e| e.to_string())?,
                        device_uuid: row.try_get("device_uuid").map_err(|e| e.to_string())?,
                        device_key_id: row.try_get("device_key_id").map_err(|e| e.to_string())?,
                    })
                })
                .collect()
        })
    }

    fn epoch_identity<'a>(
        &'a self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2EpochIdentity>, String>> {
        Box::pin(async move {
            let row = sqlx::query(
                r#"
                SELECT epoch_account_identity_public_key_base64_url,
                       epoch_account_identity_ml_dsa65_public_key_base64_url
                FROM flora_core.user_e2e_key_epochs_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2
                "#,
            )
            .bind(user_uuid)
            .bind(key_epoch_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            row.map(|row| {
                Ok(FscpV2EpochIdentity {
                    ed25519_public_key_base64_url: row
                        .try_get("epoch_account_identity_public_key_base64_url")
                        .map_err(|e: sqlx::Error| e.to_string())?,
                    ml_dsa65_public_key_base64_url: row
                        .try_get("epoch_account_identity_ml_dsa65_public_key_base64_url")
                        .map_err(|e: sqlx::Error| e.to_string())?,
                })
            })
            .transpose()
        })
    }

    fn retained_bundle<'a>(
        &'a self,
        key: FscpV2LeaseKey,
        bundle_revision: u64,
    ) -> BoxFuture<'a, Result<Option<FscpV2RetainedBundle>, String>> {
        Box::pin(async move {
            let revision = i64::try_from(bundle_revision)
                .map_err(|_| "retained bundle: revision вне i64".to_string())?;
            let row = sqlx::query(
                r#"
                SELECT bundle_canonical_json, accepted_at
                FROM flora_core.user_device_key_bundle_revisions_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                  AND bundle_revision = $4
                "#,
            )
            .bind(key.user_uuid)
            .bind(key.key_epoch_id)
            .bind(key.device_uuid)
            .bind(revision)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            row.map(|row| {
                Ok(FscpV2RetainedBundle {
                    bundle_canonical_json: row
                        .try_get("bundle_canonical_json")
                        .map_err(|e: sqlx::Error| e.to_string())?,
                    accepted_at: row
                        .try_get("accepted_at")
                        .map_err(|e: sqlx::Error| e.to_string())?,
                })
            })
            .transpose()
        })
    }

    fn lease<'a>(
        &'a self,
        key: FscpV2LeaseKey,
        pre_key_id: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2LeaseRow>, String>> {
        Box::pin(async move {
            let row = sqlx::query(
                r#"
                SELECT pre_key_id, recipient_device_key_id, state, lease_id,
                       reserved_by_device_uuid, expires_at, consumed_sender_device_uuid,
                       consumed_session_id
                FROM flora_core.user_device_pre_key_leases_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                  AND pre_key_id = $4
                "#,
            )
            .bind(key.user_uuid)
            .bind(key.key_epoch_id)
            .bind(key.device_uuid)
            .bind(pre_key_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            row.map(lease_row_from_row).transpose()
        })
    }

    fn reserve_lease<'a>(
        &'a self,
        request: FscpV2ReserveLease,
    ) -> BoxFuture<'a, Result<FscpV2ReserveOutcome, String>> {
        Box::pin(async move {
            // Idempotent replay: тот же leaseId → тот же OPK, второй не сжигается.
            if let Some(outcome) = lease_id_outcome(&self.pool, request.lease_id, &request).await? {
                return Ok(outcome);
            }
            let mut tx = self.pool.begin().await.map_err(|e| e.to_string())?;

            // TTL: reserved → discarded атомарно, до выдачи нового OPK (D43).
            sqlx::query(
                r#"
                UPDATE flora_core.user_device_pre_key_leases_v2
                SET state = 'discarded', updated_at = $1
                WHERE state = 'reserved' AND expires_at <= $1
                "#,
            )
            .bind(request.now)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;

            // Сериализуем одинаковые `idempotencyKey`: при пуле из одного OPK
            // `SKIP LOCKED` иначе отдал бы второму `Exhausted` вместо его lease.
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
                .bind(request.lease_id.to_string())
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
            if let Some(outcome) = lease_id_outcome(&mut *tx, request.lease_id, &request).await? {
                tx.commit().await.map_err(|e| e.to_string())?;
                return Ok(outcome);
            }

            // Материализуем опубликованный пул: отсутствующая строка = `available`.
            for pre_key_id in &request.candidate_pre_key_ids {
                sqlx::query(
                    r#"
                    INSERT INTO flora_core.user_device_pre_key_leases_v2
                        (user_uuid, key_epoch_id, device_uuid, pre_key_id,
                         recipient_device_key_id, state, created_at, updated_at)
                    VALUES ($1, $2, $3, $4, $5, 'available', $6, $6)
                    ON CONFLICT (user_uuid, key_epoch_id, device_uuid, pre_key_id) DO NOTHING
                    "#,
                )
                .bind(request.target.user_uuid)
                .bind(request.target.key_epoch_id)
                .bind(request.target.device_uuid)
                .bind(pre_key_id)
                .bind(request.recipient_device_key_id)
                .bind(request.now)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
            }

            // Publish-scope: `available` строки вне текущего published pool больше
            // не выдаются (stale B1 после `PUT .../bundle` с пулом B2) — discarded.
            sqlx::query(
                r#"
                UPDATE flora_core.user_device_pre_key_leases_v2
                SET state = 'discarded', updated_at = $5
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                  AND state = 'available' AND NOT (pre_key_id = ANY($4))
                "#,
            )
            .bind(request.target.user_uuid)
            .bind(request.target.key_epoch_id)
            .bind(request.target.device_uuid)
            .bind(&request.candidate_pre_key_ids)
            .bind(request.now)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;

            let candidate: Option<Uuid> = sqlx::query_scalar(
                r#"
                SELECT pre_key_id
                FROM flora_core.user_device_pre_key_leases_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                  AND state = 'available' AND pre_key_id = ANY($4)
                ORDER BY pre_key_id
                LIMIT 1
                FOR UPDATE SKIP LOCKED
                "#,
            )
            .bind(request.target.user_uuid)
            .bind(request.target.key_epoch_id)
            .bind(request.target.device_uuid)
            .bind(&request.candidate_pre_key_ids)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            let Some(pre_key_id) = candidate else {
                tx.commit().await.map_err(|e| e.to_string())?;
                return Ok(FscpV2ReserveOutcome::Exhausted);
            };
            let updated = sqlx::query(
                r#"
                UPDATE flora_core.user_device_pre_key_leases_v2
                SET state = 'reserved', lease_id = $4, reserved_by_device_uuid = $5,
                    expires_at = $6, updated_at = $7
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                  AND pre_key_id = $8 AND state = 'available'
                RETURNING pre_key_id
                "#,
            )
            .bind(request.target.user_uuid)
            .bind(request.target.key_epoch_id)
            .bind(request.target.device_uuid)
            .bind(request.lease_id)
            .bind(request.requesting_device_uuid)
            .bind(request.expires_at)
            .bind(request.now)
            .bind(pre_key_id)
            .fetch_optional(&mut *tx)
            .await;
            let updated = match updated {
                Ok(updated) => updated,
                // Параллельный retry с тем же `idempotencyKey`: второй UPDATE
                // проиграл гонку по `ux_..._lease_id` → тот же lease.
                Err(error) if is_unique_violation(&error) => {
                    tx.rollback().await.map_err(|e| e.to_string())?;
                    return match lease_id_outcome(&self.pool, request.lease_id, &request).await? {
                        Some(outcome) => Ok(outcome),
                        None => {
                            Err("pre-key lease: unique violation без существующего lease"
                                .to_string())
                        }
                    };
                }
                Err(error) => return Err(error.to_string()),
            };
            let Some(updated) = updated else {
                return Err("pre-key lease: OPK исчез во время reserve".to_string());
            };
            let reserved: Uuid = updated.try_get("pre_key_id").map_err(|e| e.to_string())?;
            tx.commit().await.map_err(|e| e.to_string())?;
            Ok(FscpV2ReserveOutcome::Reserved {
                pre_key_id: reserved,
                expires_at: request.expires_at,
            })
        })
    }

    fn persist_accepted_send<'a>(
        &'a self,
        accepted: FscpV2AcceptedSend,
    ) -> BoxFuture<'a, Result<FscpV2PersistOutcome, String>> {
        Box::pin(async move {
            let mut tx = self.pool.begin().await.map_err(|e| e.to_string())?;

            if let Some(row) = sqlx::query(
                r#"
                SELECT wire_sha256, persisted_message_uuid, receiver_user_uuid,
                       created_at, encrypted_for_sender
                FROM flora_core.user_message_send_replays_v2
                WHERE sender_user_uuid = $1 AND wire_message_uuid = $2
                FOR UPDATE
                "#,
            )
            .bind(accepted.sender_user_uuid)
            .bind(accepted.wire_message_uuid)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?
            {
                let stored = stored_send_from_row(row)?;
                tx.rollback().await.map_err(|e| e.to_string())?;
                return Ok(if stored.wire_sha256 == accepted.wire_sha256 {
                    FscpV2PersistOutcome::ExactReplay(stored)
                } else {
                    FscpV2PersistOutcome::MessageUuidConflict
                });
            }

            // §7.16: сначала проверить все OPK и только потом менять состояние —
            // ошибка любого шага не расходует pre-key (частичное потребление
            // недопустимо).
            let mut to_consume: Vec<&crate::application::fscp_v2::types::FscpV2ConsumePreKey> =
                Vec::new();
            let mut expired = false;
            for pre_key in &accepted.pre_keys {
                let row = sqlx::query(
                    r#"
                    SELECT state, reserved_by_device_uuid, expires_at,
                           consumed_sender_device_uuid, consumed_session_id
                    FROM flora_core.user_device_pre_key_leases_v2
                    WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                      AND pre_key_id = $4
                    FOR UPDATE
                    "#,
                )
                .bind(pre_key.key.user_uuid)
                .bind(pre_key.key.key_epoch_id)
                .bind(pre_key.key.device_uuid)
                .bind(pre_key.pre_key_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
                let Some(row) = row else {
                    tx.rollback().await.map_err(|e| e.to_string())?;
                    return Ok(FscpV2PersistOutcome::LeaseConflict);
                };
                let state: String = row.try_get("state").map_err(|e| e.to_string())?;
                match state.as_str() {
                    "reserved" => {
                        let reserved_by: Option<Uuid> = row
                            .try_get("reserved_by_device_uuid")
                            .map_err(|e| e.to_string())?;
                        let expires_at: Option<OffsetDateTime> =
                            row.try_get("expires_at").map_err(|e| e.to_string())?;
                        if reserved_by != Some(pre_key.sender_device_uuid) {
                            tx.rollback().await.map_err(|e| e.to_string())?;
                            return Ok(FscpV2PersistOutcome::LeaseConflict);
                        }
                        if !expires_at.is_some_and(|expires_at| expires_at > accepted.now) {
                            expired = true;
                            continue;
                        }
                        to_consume.push(pre_key);
                    }
                    "consumed" => {
                        let consumed_sender: Option<Uuid> = row
                            .try_get("consumed_sender_device_uuid")
                            .map_err(|e| e.to_string())?;
                        let consumed_session: Option<String> = row
                            .try_get("consumed_session_id")
                            .map_err(|e| e.to_string())?;
                        if consumed_sender != Some(pre_key.sender_device_uuid)
                            || consumed_session.as_deref()
                                != Some(pre_key.session_id_base64_url.as_str())
                        {
                            tx.rollback().await.map_err(|e| e.to_string())?;
                            return Ok(FscpV2PersistOutcome::LeaseConflict);
                        }
                    }
                    _ => {
                        tx.rollback().await.map_err(|e| e.to_string())?;
                        return Ok(FscpV2PersistOutcome::LeaseConflict);
                    }
                }
            }
            if expired {
                tx.rollback().await.map_err(|e| e.to_string())?;
                // `reserved → discarded` атомарно и отдельно от записи сообщения (D43).
                self.discard_expired_reserved(accepted.now).await?;
                return Ok(FscpV2PersistOutcome::LeaseExpired);
            }
            for pre_key in to_consume {
                sqlx::query(
                    r#"
                    UPDATE flora_core.user_device_pre_key_leases_v2
                    SET state = 'consumed', consumed_sender_device_uuid = $5,
                        consumed_session_id = $6, updated_at = $7
                    WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                      AND pre_key_id = $4 AND state = 'reserved'
                    "#,
                )
                .bind(pre_key.key.user_uuid)
                .bind(pre_key.key.key_epoch_id)
                .bind(pre_key.key.device_uuid)
                .bind(pre_key.pre_key_id)
                .bind(pre_key.sender_device_uuid)
                .bind(&pre_key.session_id_base64_url)
                .bind(accepted.now)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
            }

            let persisted_message_uuid = Uuid::now_v7();
            sqlx::query(
                r#"
                INSERT INTO flora_core.user_messages
                    (message_uuid, sender_user_uuid, receiver_user_uuid, content,
                     encrypted_for_receiver, encrypted_for_sender, created_at, is_read)
                VALUES ($1, $2, $3, NULL, $4, $5, $6, false)
                "#,
            )
            .bind(persisted_message_uuid)
            .bind(accepted.sender_user_uuid)
            .bind(accepted.receiver_user_uuid)
            .bind(&accepted.wire)
            .bind(&accepted.encrypted_for_sender)
            .bind(accepted.now)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;

            if let Some(receipt) = accepted.frank_receipt.as_ref() {
                sqlx::query(
                    r#"
                    INSERT INTO flora_core.user_message_frank_receipts
                        (message_uuid, wire_message_uuid, frank_tag, receipt_payload,
                         signature, key_id, server_received_at)
                    VALUES ($1, $2, $3, $4, $5, $6, $7)
                    "#,
                )
                .bind(persisted_message_uuid)
                .bind(receipt.wire_message_uuid)
                .bind(receipt.frank_tag.as_slice())
                .bind(&receipt.receipt_payload)
                .bind(receipt.signature.as_slice())
                .bind(receipt.key_id)
                .bind(receipt.server_received_at)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
            }

            let insert = sqlx::query(
                r#"
                INSERT INTO flora_core.user_message_send_replays_v2
                    (sender_user_uuid, wire_message_uuid, persisted_message_uuid,
                     receiver_user_uuid, wire_sha256, encrypted_for_sender, created_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7)
                "#,
            )
            .bind(accepted.sender_user_uuid)
            .bind(accepted.wire_message_uuid)
            .bind(persisted_message_uuid)
            .bind(accepted.receiver_user_uuid)
            .bind(accepted.wire_sha256.as_slice())
            .bind(&accepted.encrypted_for_sender)
            .bind(accepted.now)
            .execute(&mut *tx)
            .await;
            if let Err(error) = insert {
                let concurrent_duplicate = is_unique_violation(&error);
                tx.rollback().await.map_err(|e| e.to_string())?;
                if !concurrent_duplicate {
                    return Err(error.to_string());
                }
                // Параллельный retry уже записал этот wire: вернуть stored result.
                let Some(stored) = self
                    .select_stored_send(accepted.sender_user_uuid, accepted.wire_message_uuid)
                    .await?
                else {
                    return Err("send replay: unique violation без stored row".to_string());
                };
                return Ok(if stored.wire_sha256 == accepted.wire_sha256 {
                    FscpV2PersistOutcome::ExactReplay(stored)
                } else {
                    FscpV2PersistOutcome::MessageUuidConflict
                });
            }

            tx.commit().await.map_err(|e| e.to_string())?;
            Ok(FscpV2PersistOutcome::Stored {
                persisted_message_uuid,
                created_at: accepted.now,
                encrypted_for_sender: accepted.encrypted_for_sender,
            })
        })
    }

    fn discard_expired_reserved<'a>(
        &'a self,
        now: OffsetDateTime,
    ) -> BoxFuture<'a, Result<u64, String>> {
        Box::pin(async move {
            let result = sqlx::query(
                r#"
                UPDATE flora_core.user_device_pre_key_leases_v2
                SET state = 'discarded', updated_at = $1
                WHERE state = 'reserved' AND expires_at <= $1
                "#,
            )
            .bind(now)
            .execute(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            Ok(result.rows_affected())
        })
    }

    fn account_state<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2AccountState>, String>> {
        Box::pin(async move {
            let row = sqlx::query(
                r#"
                SELECT state, "freeze"
                FROM flora_core.user_e2e_account_states
                WHERE user_uuid = $1
                "#,
            )
            .bind(user_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            row.map(|row| {
                Ok(FscpV2AccountState {
                    state: row.try_get("state").map_err(|e| e.to_string())?,
                    freeze: row.try_get("freeze").map_err(|e| e.to_string())?,
                })
            })
            .transpose()
        })
    }

    fn epoch_records<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2EpochRecord>, String>> {
        Box::pin(async move {
            let rows = sqlx::query(
                r#"
                SELECT key_epoch_id, status, is_primary,
                       epoch_account_identity_public_key_base64_url,
                       epoch_account_identity_ml_dsa65_public_key_base64_url,
                       last_backup_revision, last_recovery_revision, updated_at
                FROM flora_core.user_e2e_key_epochs_v2
                WHERE user_uuid = $1
                ORDER BY is_primary DESC, key_epoch_id
                "#,
            )
            .bind(user_uuid)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            rows.into_iter().map(epoch_record_from_row).collect()
        })
    }

    fn key_backup<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredKeyBackup>, String>> {
        Box::pin(async move {
            let row = sqlx::query(
                r#"
                SELECT b.primary_key_epoch_id, b.backup_key_id, b.backup_revision,
                       b.epoch_set_revision, b.epoch_set_hash_base64_url,
                       b.record_canonical_json
                FROM flora_core.user_e2e_key_backups_v2 b
                JOIN flora_core.user_e2e_key_epochs_v2 e
                  ON e.user_uuid = b.user_uuid
                 AND e.key_epoch_id = b.primary_key_epoch_id
                 AND e.is_primary
                WHERE b.user_uuid = $1
                "#,
            )
            .bind(user_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            row.map(|row| {
                Ok(FscpV2StoredKeyBackup {
                    primary_key_epoch_id: row
                        .try_get("primary_key_epoch_id")
                        .map_err(|e| e.to_string())?,
                    backup_key_id: row.try_get("backup_key_id").map_err(|e| e.to_string())?,
                    backup_revision: to_u64(
                        row.try_get("backup_revision").map_err(|e| e.to_string())?,
                    )?,
                    epoch_set_revision: to_u64(
                        row.try_get("epoch_set_revision")
                            .map_err(|e| e.to_string())?,
                    )?,
                    epoch_set_hash_base64_url: row
                        .try_get("epoch_set_hash_base64_url")
                        .map_err(|e| e.to_string())?,
                    record_canonical_json: row
                        .try_get("record_canonical_json")
                        .map_err(|e| e.to_string())?,
                })
            })
            .transpose()
        })
    }

    fn recovery_backup<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredRecoveryBackup>, String>> {
        Box::pin(async move {
            let row = sqlx::query(
                r#"
                SELECT primary_key_epoch_id, recovery_key_id, recovery_revision,
                       epoch_set_revision, epoch_set_hash_base64_url,
                       record_canonical_json, used_at, updated_at
                FROM flora_core.user_e2e_recovery_backups_v2
                WHERE user_uuid = $1
                "#,
            )
            .bind(user_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            row.map(|row| {
                Ok(FscpV2StoredRecoveryBackup {
                    primary_key_epoch_id: row
                        .try_get("primary_key_epoch_id")
                        .map_err(|e| e.to_string())?,
                    recovery_key_id: row.try_get("recovery_key_id").map_err(|e| e.to_string())?,
                    recovery_revision: to_u64(
                        row.try_get("recovery_revision")
                            .map_err(|e| e.to_string())?,
                    )?,
                    epoch_set_revision: to_u64(
                        row.try_get("epoch_set_revision")
                            .map_err(|e| e.to_string())?,
                    )?,
                    epoch_set_hash_base64_url: row
                        .try_get("epoch_set_hash_base64_url")
                        .map_err(|e| e.to_string())?,
                    record_canonical_json: row
                        .try_get("record_canonical_json")
                        .map_err(|e| e.to_string())?,
                    used_at: row.try_get("used_at").map_err(|e| e.to_string())?,
                    updated_at: row.try_get("updated_at").map_err(|e| e.to_string())?,
                })
            })
            .transpose()
        })
    }

    fn history_backup<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredHistoryBackup>, String>> {
        Box::pin(async move {
            let row = sqlx::query(
                r#"
                SELECT history_revision, record_canonical_json
                FROM flora_core.user_e2e_history_backups_v2
                WHERE user_uuid = $1
                "#,
            )
            .bind(user_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            row.map(|row| {
                Ok(FscpV2StoredHistoryBackup {
                    history_revision: to_u64(
                        row.try_get("history_revision").map_err(|e| e.to_string())?,
                    )?,
                    record_canonical_json: row
                        .try_get("record_canonical_json")
                        .map_err(|e| e.to_string())?,
                })
            })
            .transpose()
        })
    }

    fn put_history_backup<'a>(
        &'a self,
        write: FscpV2HistoryBackupWrite,
    ) -> BoxFuture<'a, Result<FscpV2HistoryWriteOutcome, String>> {
        Box::pin(async move {
            let mut tx = self.pool.begin().await.map_err(|e| e.to_string())?;
            lock_user(&mut tx, write.user_uuid, "history-backup").await?;
            let stored: Option<i64> = sqlx::query_scalar(
                r#"
                SELECT history_revision
                FROM flora_core.user_e2e_history_backups_v2
                WHERE user_uuid = $1
                FOR UPDATE
                "#,
            )
            .bind(write.user_uuid)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            if write.history_revision != to_u64(stored.unwrap_or(0))? + 1 {
                return Ok(FscpV2HistoryWriteOutcome::RevisionConflict);
            }
            sqlx::query(
                r#"
                INSERT INTO flora_core.user_e2e_history_backups_v2
                    (user_uuid, history_revision, history_backup_key_id,
                     primary_key_epoch_id, record_canonical_json, created_at, updated_at)
                VALUES ($1, $2, $3, $4, $5, $6, $6)
                ON CONFLICT (user_uuid) DO UPDATE SET
                    history_revision = EXCLUDED.history_revision,
                    history_backup_key_id = EXCLUDED.history_backup_key_id,
                    primary_key_epoch_id = EXCLUDED.primary_key_epoch_id,
                    record_canonical_json = EXCLUDED.record_canonical_json,
                    updated_at = EXCLUDED.updated_at
                "#,
            )
            .bind(write.user_uuid)
            .bind(to_i64(write.history_revision)?)
            .bind(write.history_backup_key_id)
            .bind(write.primary_key_epoch_id)
            .bind(&write.record_canonical_json)
            .bind(write.now)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            tx.commit().await.map_err(|e| e.to_string())?;
            Ok(FscpV2HistoryWriteOutcome::Written)
        })
    }

    fn put_key_backup<'a>(
        &'a self,
        write: FscpV2KeyBackupWrite,
    ) -> BoxFuture<'a, Result<FscpV2WriteOutcome, String>> {
        Box::pin(async move {
            let mut tx = self.pool.begin().await.map_err(|e| e.to_string())?;
            lock_user(&mut tx, write.user_uuid, "key-backup").await?;

            let primary = sqlx::query(
                r#"
                SELECT last_backup_revision
                FROM flora_core.user_e2e_key_epochs_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND is_primary
                FOR UPDATE
                "#,
            )
            .bind(write.user_uuid)
            .bind(write.primary_key_epoch_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            let Some(primary) = primary else {
                return Ok(FscpV2WriteOutcome::EpochMismatch);
            };
            let watermark = to_u64(
                primary
                    .try_get("last_backup_revision")
                    .map_err(|e| e.to_string())?,
            )?;
            if write.backup_revision < watermark {
                return Ok(FscpV2WriteOutcome::RevisionBelowWatermark);
            }
            let stored =
                stored_key_revision(&mut tx, write.user_uuid, write.primary_key_epoch_id).await?;
            if write.backup_revision != stored + 1 {
                return Ok(FscpV2WriteOutcome::RevisionConflict);
            }
            if !upsert_identities(&mut tx, write.user_uuid, &write.identities, None, write.now)
                .await?
            {
                return Ok(FscpV2WriteOutcome::IdentityConflict);
            }
            upsert_key_backup_row(&mut tx, &write).await?;
            set_backup_watermark(&mut tx, &write).await?;
            tx.commit().await.map_err(|e| e.to_string())?;
            Ok(FscpV2WriteOutcome::Written)
        })
    }

    fn put_recovery_backup<'a>(
        &'a self,
        write: FscpV2RecoveryBackupWrite,
    ) -> BoxFuture<'a, Result<FscpV2WriteOutcome, String>> {
        Box::pin(async move {
            let mut tx = self.pool.begin().await.map_err(|e| e.to_string())?;
            lock_user(&mut tx, write.user_uuid, "recovery-backup").await?;

            let primary = sqlx::query(
                r#"
                SELECT last_recovery_revision
                FROM flora_core.user_e2e_key_epochs_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND is_primary
                FOR UPDATE
                "#,
            )
            .bind(write.user_uuid)
            .bind(write.primary_key_epoch_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            let Some(primary) = primary else {
                return Ok(FscpV2WriteOutcome::EpochMismatch);
            };
            let watermark = to_u64(
                primary
                    .try_get("last_recovery_revision")
                    .map_err(|e| e.to_string())?,
            )?;
            if write.recovery_revision < watermark {
                return Ok(FscpV2WriteOutcome::RevisionBelowWatermark);
            }
            let stored: Option<i64> = sqlx::query_scalar(
                r#"
                SELECT recovery_revision
                FROM flora_core.user_e2e_recovery_backups_v2
                WHERE user_uuid = $1
                FOR UPDATE
                "#,
            )
            .bind(write.user_uuid)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            if write.recovery_revision != to_u64(stored.unwrap_or(0))? + 1 {
                return Ok(FscpV2WriteOutcome::RevisionConflict);
            }

            sqlx::query(
                r#"
                INSERT INTO flora_core.user_e2e_recovery_backups_v2
                    (user_uuid, recovery_key_id, recovery_revision, primary_key_epoch_id,
                     epoch_set_revision, epoch_set_hash_base64_url, record_canonical_json,
                     created_at, updated_at, used_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, NULL)
                ON CONFLICT (user_uuid) DO UPDATE SET
                    recovery_key_id = EXCLUDED.recovery_key_id,
                    recovery_revision = EXCLUDED.recovery_revision,
                    primary_key_epoch_id = EXCLUDED.primary_key_epoch_id,
                    epoch_set_revision = EXCLUDED.epoch_set_revision,
                    epoch_set_hash_base64_url = EXCLUDED.epoch_set_hash_base64_url,
                    record_canonical_json = EXCLUDED.record_canonical_json,
                    updated_at = EXCLUDED.updated_at
                "#,
            )
            .bind(write.user_uuid)
            .bind(write.recovery_key_id)
            .bind(to_i64(write.recovery_revision)?)
            .bind(write.primary_key_epoch_id)
            .bind(to_i64(write.epoch_set_revision)?)
            .bind(&write.epoch_set_hash_base64_url)
            .bind(&write.record_canonical_json)
            .bind(write.now)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;

            sqlx::query(
                r#"
                UPDATE flora_core.user_e2e_key_epochs_v2
                SET last_recovery_revision = $3, updated_at = $4
                WHERE user_uuid = $1 AND key_epoch_id = $2
                "#,
            )
            .bind(write.user_uuid)
            .bind(write.primary_key_epoch_id)
            .bind(to_i64(write.recovery_revision)?)
            .bind(write.now)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;

            tx.commit().await.map_err(|e| e.to_string())?;
            Ok(FscpV2WriteOutcome::Written)
        })
    }

    fn idempotency<'a>(
        &'a self,
        user_uuid: Uuid,
        idempotency_key: Uuid,
        operation: &'a str,
        body_hash: &'a str,
        now: OffsetDateTime,
    ) -> BoxFuture<'a, Result<FscpV2Idempotency, String>> {
        Box::pin(async move {
            let row = sqlx::query(
                r#"
                SELECT user_uuid, operation, request_body_hash
                FROM flora_core.user_e2e_idempotency_records
                WHERE idempotency_key = $1 AND expires_at > $2
                "#,
            )
            .bind(idempotency_key)
            .bind(now)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            let Some(row) = row else {
                return Ok(FscpV2Idempotency::NotSeen);
            };
            let existing_user: Uuid = row.try_get("user_uuid").map_err(|e| e.to_string())?;
            let existing_operation: String = row.try_get("operation").map_err(|e| e.to_string())?;
            let existing_hash: String = row
                .try_get("request_body_hash")
                .map_err(|e| e.to_string())?;
            if existing_user != user_uuid
                || existing_operation != operation
                || !existing_hash.eq_ignore_ascii_case(body_hash)
            {
                return Ok(FscpV2Idempotency::Conflict);
            }
            Ok(FscpV2Idempotency::Replay)
        })
    }

    fn create_epoch<'a>(
        &'a self,
        write: FscpV2EpochWrite,
    ) -> BoxFuture<'a, Result<FscpV2EpochWriteOutcome, String>> {
        Box::pin(async move {
            let mut tx = self.pool.begin().await.map_err(|e| e.to_string())?;
            lock_user(&mut tx, write.user_uuid, "epochs").await?;

            match idempotency_in_tx(
                &mut tx,
                write.user_uuid,
                write.idempotency_key,
                EPOCHS_V2_IDEMPOTENCY_SCOPE,
                &write.idempotency_body_hash,
                write.now,
            )
            .await?
            {
                FscpV2Idempotency::Replay => return Ok(FscpV2EpochWriteOutcome::Idempotent),
                FscpV2Idempotency::Conflict => {
                    return Ok(FscpV2EpochWriteOutcome::NotAllowed);
                }
                FscpV2Idempotency::NotSeen => {}
            }

            let existing_primary: Option<Uuid> = sqlx::query_scalar(
                r#"
                SELECT key_epoch_id
                FROM flora_core.user_e2e_key_epochs_v2
                WHERE user_uuid = $1 AND is_primary
                FOR UPDATE
                "#,
            )
            .bind(write.user_uuid)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            if existing_primary != write.previous_primary {
                return Ok(FscpV2EpochWriteOutcome::NotAllowed);
            }
            let new_exists: Option<Uuid> = sqlx::query_scalar(
                r#"
                SELECT key_epoch_id
                FROM flora_core.user_e2e_key_epochs_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2
                "#,
            )
            .bind(write.user_uuid)
            .bind(write.new_key_epoch_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            if new_exists.is_some() {
                return Ok(FscpV2EpochWriteOutcome::NotAllowed);
            }

            // §3.7: старая primary → locked, её устройства → revoked в той же транзакции.
            if let Some(previous) = write.previous_primary {
                sqlx::query(
                    r#"
                    UPDATE flora_core.user_e2e_key_epochs_v2
                    SET is_primary = false, status = 'locked', updated_at = $3
                    WHERE user_uuid = $1 AND key_epoch_id = $2
                    "#,
                )
                .bind(write.user_uuid)
                .bind(previous)
                .bind(write.now)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
                sqlx::query(
                    r#"
                    UPDATE flora_core.user_device_keys_v2
                    SET status = 'revoked', revoked_at = $3, updated_at = $3
                    WHERE user_uuid = $1 AND key_epoch_id = $2 AND status <> 'revoked'
                    "#,
                )
                .bind(write.user_uuid)
                .bind(previous)
                .bind(write.now)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
            }

            let identity = &write.new_identity;
            if identity.key_epoch_id != write.new_key_epoch_id {
                return Ok(FscpV2EpochWriteOutcome::IdentityConflict);
            }
            sqlx::query(
                r#"
                INSERT INTO flora_core.user_e2e_key_epochs_v2
                    (user_uuid, key_epoch_id, status, is_primary,
                     epoch_account_identity_public_key_base64_url,
                     epoch_account_identity_ml_dsa65_public_key_base64_url,
                     last_backup_revision, last_recovery_revision, created_at, updated_at)
                VALUES ($1, $2, 'active', true, $3, $4, 0, 0, $5, $5)
                "#,
            )
            .bind(write.user_uuid)
            .bind(write.new_key_epoch_id)
            .bind(&identity.ed25519_public_key_base64_url)
            .bind(&identity.ml_dsa65_public_key_base64_url)
            .bind(write.now)
            .execute(&mut *tx)
            .await
            .map_err(|error| {
                if is_unique_violation(&error) {
                    String::from("epoch primary conflict")
                } else {
                    error.to_string()
                }
            })?;

            // Genesis-device: единственное исключение из §3.4 (D21).
            let device = &write.genesis_device;
            let device_result = sqlx::query(
                r#"
                INSERT INTO flora_core.user_device_keys_v2
                    (user_uuid, key_epoch_id, device_uuid, device_key_id, status,
                     bundle_revision, bundle_canonical_json,
                     account_identity_ed25519_public_key_base64_url,
                     account_identity_ml_dsa65_public_key_base64_url,
                     created_at, updated_at, last_seen_at)
                VALUES ($1, $2, $3, $4, 'active', $5, $6, $7, $8, $9, $9, $9)
                ON CONFLICT DO NOTHING
                "#,
            )
            .bind(write.user_uuid)
            .bind(write.new_key_epoch_id)
            .bind(device.device_uuid)
            .bind(device.device_key_id)
            .bind(to_i64(device.bundle_revision)?)
            .bind(&device.bundle_canonical_json)
            .bind(&identity.ed25519_public_key_base64_url)
            .bind(&identity.ml_dsa65_public_key_base64_url)
            .bind(write.now)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            if device_result.rows_affected() == 0 {
                return Ok(FscpV2EpochWriteOutcome::NotAllowed);
            }

            upsert_key_backup_row(&mut tx, &write.backup).await?;
            set_backup_watermark(&mut tx, &write.backup).await?;
            if let Some(transition) = write.state_transition.as_ref()
                && !apply_state_transition(&mut tx, write.user_uuid, transition, write.now).await?
            {
                return Ok(FscpV2EpochWriteOutcome::NotAllowed);
            }
            record_idempotency_in_tx(
                &mut tx,
                write.user_uuid,
                write.idempotency_key,
                EPOCHS_V2_IDEMPOTENCY_SCOPE,
                &write.idempotency_body_hash,
                write.now,
            )
            .await?;
            // The genesis device of the new primary epoch is trusted through
            // the registry; the reset-device marker is no longer needed.
            sqlx::query(
                "DELETE FROM flora_core.user_trusted_reset_devices_v2 WHERE user_uuid = $1",
            )
            .bind(write.user_uuid)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            sqlx::query("DELETE FROM flora_core.user_trusted_devices_v2 WHERE user_uuid = $1")
                .bind(write.user_uuid)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
            touch_trusted_device_in_tx(&mut tx, write.user_uuid, device.device_uuid, write.now)
                .await?;
            tx.commit().await.map_err(|e| e.to_string())?;
            Ok(FscpV2EpochWriteOutcome::Created)
        })
    }

    fn unlock_complete<'a>(
        &'a self,
        write: FscpV2UnlockWrite,
    ) -> BoxFuture<'a, Result<FscpV2UnlockWriteOutcome, String>> {
        Box::pin(async move {
            let mut tx = self.pool.begin().await.map_err(|e| e.to_string())?;
            lock_user(&mut tx, write.user_uuid, "unlock-complete").await?;

            match idempotency_in_tx(
                &mut tx,
                write.user_uuid,
                write.idempotency_key,
                UNLOCK_V2_IDEMPOTENCY_SCOPE,
                &write.idempotency_body_hash,
                write.now,
            )
            .await?
            {
                FscpV2Idempotency::Replay => return Ok(FscpV2UnlockWriteOutcome::Idempotent),
                FscpV2Idempotency::Conflict => {
                    return Ok(FscpV2UnlockWriteOutcome::RevisionConflict);
                }
                FscpV2Idempotency::NotSeen => {}
            }

            // `e2e_security.md` §Unlock-complete: challenge выдан текущему flow,
            // не истёк, не использован и привязан к resetRequestId; потребляется
            // в той же транзакции, что backup/identities/state.
            let challenge: Option<(Uuid, OffsetDateTime, bool)> = sqlx::query_as(
                r#"
                SELECT reset_request_id, expires_at, is_used
                FROM flora_core.user_e2e_unlock_challenges
                WHERE challenge_id = $1 AND user_uuid = $2
                FOR UPDATE
                "#,
            )
            .bind(write.challenge_id)
            .bind(write.user_uuid)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            let Some((reset_request_id, expires_at, is_used)) = challenge else {
                return Ok(FscpV2UnlockWriteOutcome::ChallengeExpiredOrUsed);
            };
            if is_used || write.now > expires_at || reset_request_id != write.reset_request_id {
                return Ok(FscpV2UnlockWriteOutcome::ChallengeExpiredOrUsed);
            }

            let primary = sqlx::query(
                r#"
                SELECT key_epoch_id, last_backup_revision
                FROM flora_core.user_e2e_key_epochs_v2
                WHERE user_uuid = $1 AND is_primary
                FOR UPDATE
                "#,
            )
            .bind(write.user_uuid)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            let watermark = match primary {
                Some(row) => {
                    let key_epoch_id: Uuid =
                        row.try_get("key_epoch_id").map_err(|e| e.to_string())?;
                    if key_epoch_id != write.backup.primary_key_epoch_id {
                        return Ok(FscpV2UnlockWriteOutcome::EpochMismatch);
                    }
                    to_u64(
                        row.try_get("last_backup_revision")
                            .map_err(|e| e.to_string())?,
                    )?
                }
                // First recovery после reset: строки ещё нет (§10.3).
                None => 0,
            };
            if write.backup.backup_revision < watermark {
                return Ok(FscpV2UnlockWriteOutcome::RevisionBelowWatermark);
            }
            let stored =
                stored_key_revision(&mut tx, write.user_uuid, write.backup.primary_key_epoch_id)
                    .await?;
            if write.backup.backup_revision != stored + 1 {
                return Ok(FscpV2UnlockWriteOutcome::RevisionConflict);
            }
            if !upsert_identities(
                &mut tx,
                write.user_uuid,
                &write.identities,
                Some(write.backup.primary_key_epoch_id),
                write.now,
            )
            .await?
            {
                return Ok(FscpV2UnlockWriteOutcome::IdentityConflict);
            }
            upsert_key_backup_row(&mut tx, &write.backup).await?;
            set_backup_watermark(&mut tx, &write.backup).await?;
            if let Some(transition) = write.state_transition.as_ref()
                && !apply_state_transition(&mut tx, write.user_uuid, transition, write.now).await?
            {
                return Ok(FscpV2UnlockWriteOutcome::StateConflict);
            }
            record_idempotency_in_tx(
                &mut tx,
                write.user_uuid,
                write.idempotency_key,
                UNLOCK_V2_IDEMPOTENCY_SCOPE,
                &write.idempotency_body_hash,
                write.now,
            )
            .await?;
            let consumed = sqlx::query(
                r#"
                UPDATE flora_core.user_e2e_unlock_challenges
                SET is_used = true
                WHERE challenge_id = $1 AND user_uuid = $2
                "#,
            )
            .bind(write.challenge_id)
            .bind(write.user_uuid)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?
            .rows_affected();
            if consumed != 1 {
                return Ok(FscpV2UnlockWriteOutcome::ChallengeExpiredOrUsed);
            }
            tx.commit().await.map_err(|e| e.to_string())?;
            Ok(FscpV2UnlockWriteOutcome::Written)
        })
    }

    fn pending_devices<'a>(
        &'a self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2PendingDevice>, String>> {
        Box::pin(async move {
            let rows = sqlx::query(
                r#"
                SELECT device_uuid, created_at
                FROM flora_core.user_device_keys_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND status = 'pending'
                "#,
            )
            .bind(user_uuid)
            .bind(key_epoch_id)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            rows.into_iter()
                .map(|row| {
                    Ok(FscpV2PendingDevice {
                        device_uuid: row.try_get("device_uuid").map_err(|e| e.to_string())?,
                        created_at: row.try_get("created_at").map_err(|e| e.to_string())?,
                    })
                })
                .collect()
        })
    }

    fn put_device_bundle<'a>(
        &'a self,
        write: FscpV2DeviceBundleWrite,
    ) -> BoxFuture<'a, Result<FscpV2DeviceBundleOutcome, String>> {
        Box::pin(async move {
            let mut tx = self.pool.begin().await.map_err(|e| e.to_string())?;
            let scope = format!(
                "fscp-v2:bundle:{}:{}:{}",
                write.user_uuid, write.key_epoch_id, write.device_uuid
            );
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
                .bind(&scope)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;

            // §3.3: истёкшие pending не занимают слот cap'а.
            if !write.reap.is_empty() {
                sqlx::query(
                    r#"
                    DELETE FROM flora_core.user_device_keys_v2
                    WHERE user_uuid = $1 AND key_epoch_id = $2 AND status = 'pending'
                      AND device_uuid = ANY($3)
                      AND created_at <= $4 - make_interval(secs => $5)
                    "#,
                )
                .bind(write.user_uuid)
                .bind(write.key_epoch_id)
                .bind(&write.reap)
                .bind(write.now)
                .bind(FSCP_V2_PENDING_DEVICE_TTL_SECONDS as f64)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
            }

            let existing = sqlx::query(
                r#"
                SELECT status, bundle_revision, bundle_canonical_json, device_key_id
                FROM flora_core.user_device_keys_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                FOR UPDATE
                "#,
            )
            .bind(write.user_uuid)
            .bind(write.key_epoch_id)
            .bind(write.device_uuid)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;

            match (existing, write.active) {
                (None, true) => Ok(FscpV2DeviceBundleOutcome::EnrollmentRequired),
                (None, false) => {
                    if write.bundle_revision != 1 {
                        return Ok(FscpV2DeviceBundleOutcome::RevisionConflict);
                    }
                    let live: i64 = sqlx::query_scalar(
                        r#"
                        SELECT COUNT(*)
                        FROM flora_core.user_device_keys_v2
                        WHERE user_uuid = $1 AND key_epoch_id = $2 AND status = 'pending'
                          AND created_at > $3 - make_interval(secs => $4)
                        "#,
                    )
                    .bind(write.user_uuid)
                    .bind(write.key_epoch_id)
                    .bind(write.now)
                    .bind(FSCP_V2_PENDING_DEVICE_TTL_SECONDS as f64)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|e| e.to_string())?;
                    if live >= FSCP_V2_MAX_PENDING_DEVICES_PER_EPOCH as i64 {
                        return Ok(FscpV2DeviceBundleOutcome::PendingLimitExceeded);
                    }
                    sqlx::query(
                        r#"
                        INSERT INTO flora_core.user_device_keys_v2
                            (user_uuid, key_epoch_id, device_uuid, device_key_id, status,
                             bundle_revision, bundle_canonical_json, created_at, updated_at)
                        VALUES ($1, $2, $3, $4, 'pending', $5, $6, $7, $7)
                        "#,
                    )
                    .bind(write.user_uuid)
                    .bind(write.key_epoch_id)
                    .bind(write.device_uuid)
                    .bind(write.device_key_id)
                    .bind(to_i64(write.bundle_revision)?)
                    .bind(&write.bundle_canonical_json)
                    .bind(write.now)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| e.to_string())?;
                    tx.commit().await.map_err(|e| e.to_string())?;
                    Ok(FscpV2DeviceBundleOutcome::Written)
                }
                (Some(row), false) => {
                    let _ = row;
                    Ok(FscpV2DeviceBundleOutcome::RevisionConflict)
                }
                (Some(row), true) => {
                    let status: String = row.try_get("status").map_err(|e| e.to_string())?;
                    let stored_revision =
                        to_u64(row.try_get("bundle_revision").map_err(|e| e.to_string())?)?;
                    let stored_bundle: String = row
                        .try_get("bundle_canonical_json")
                        .map_err(|e| e.to_string())?;
                    let stored_device_key_id: Uuid =
                        row.try_get("device_key_id").map_err(|e| e.to_string())?;
                    if stored_device_key_id != write.device_key_id || status == "revoked" {
                        return Ok(FscpV2DeviceBundleOutcome::RevisionConflict);
                    }
                    if status == "pending" {
                        // §3.3: активных устройств ≤ 16 на `(userUuid, keyEpochId)`.
                        let active: i64 = sqlx::query_scalar(
                            r#"
                            SELECT COUNT(*)
                            FROM flora_core.user_device_keys_v2
                            WHERE user_uuid = $1 AND key_epoch_id = $2 AND status = 'active'
                            "#,
                        )
                        .bind(write.user_uuid)
                        .bind(write.key_epoch_id)
                        .fetch_one(&mut *tx)
                        .await
                        .map_err(|e| e.to_string())?;
                        if active >= FSCP_V2_MAX_ACTIVE_DEVICES_PER_EPOCH as i64 {
                            return Ok(FscpV2DeviceBundleOutcome::PendingLimitExceeded);
                        }
                        // Active bundle после approve сохраняет revision (D30/§3.2).
                        if write.bundle_revision != stored_revision {
                            return Ok(FscpV2DeviceBundleOutcome::RevisionConflict);
                        }
                        let approval = sqlx::query(
                            r#"
                            SELECT device_key_id,
                                   new_device_signing_ed25519_public_key_base64_url,
                                   new_device_signing_ml_dsa65_public_key_base64_url
                            FROM flora_core.user_device_approvals_v2
                            WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                            "#,
                        )
                        .bind(write.user_uuid)
                        .bind(write.key_epoch_id)
                        .bind(write.device_uuid)
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(|e| e.to_string())?;
                        let approval_ok = match approval {
                            Some(approval) => {
                                let approved_key_id: Uuid = approval
                                    .try_get("device_key_id")
                                    .map_err(|e| e.to_string())?;
                                approved_key_id == write.device_key_id
                                    && match (
                                        &write.account_identity,
                                        approval_signing_keys(&approval)?,
                                    ) {
                                        (Some(identity), Some((approved_ed, approved_ml))) => {
                                            let bundle_value: serde_json::Value =
                                                serde_json::from_str(&write.bundle_canonical_json)
                                                    .map_err(|e| e.to_string())?;
                                            let (bundle_ed, bundle_ml) =
                                                registry_signing_keys(&bundle_value)?;
                                            bundle_ed == approved_ed
                                                && bundle_ml == approved_ml
                                                && !identity
                                                    .ed25519_public_key_base64_url
                                                    .is_empty()
                                        }
                                        _ => false,
                                    }
                            }
                            None => false,
                        };
                        if !approval_ok {
                            let identity_ok = write.account_identity.as_ref().is_some_and(|id| {
                                !id.ed25519_public_key_base64_url.is_empty()
                                    && !id.ml_dsa65_public_key_base64_url.is_empty()
                            });
                            if !(write.allow_unapproved_activation && identity_ok) {
                                return Ok(FscpV2DeviceBundleOutcome::ApprovalMissing);
                            }
                        }
                        sqlx::query(
                            r#"
                            UPDATE flora_core.user_device_keys_v2
                            SET status = 'active', bundle_canonical_json = $4,
                                account_identity_ed25519_public_key_base64_url = $5,
                                account_identity_ml_dsa65_public_key_base64_url = $6,
                                updated_at = $7
                            WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                            "#,
                        )
                        .bind(write.user_uuid)
                        .bind(write.key_epoch_id)
                        .bind(write.device_uuid)
                        .bind(&write.bundle_canonical_json)
                        .bind(identity_ed25519(write.account_identity.as_ref()))
                        .bind(identity_ml_dsa(write.account_identity.as_ref()))
                        .bind(write.now)
                        .execute(&mut *tx)
                        .await
                        .map_err(|e| e.to_string())?;
                        if approval_ok {
                            touch_trusted_device_in_tx(
                                &mut tx,
                                write.user_uuid,
                                write.device_uuid,
                                write.now,
                            )
                            .await?;
                        }
                    } else {
                        if write.bundle_revision != stored_revision + 1 {
                            return Ok(FscpV2DeviceBundleOutcome::RevisionConflict);
                        }
                        // Retained previous active bundle для in-flight wire (D42).
                        sqlx::query(
                            r#"
                            INSERT INTO flora_core.user_device_key_bundle_revisions_v2
                                (user_uuid, key_epoch_id, device_uuid, bundle_revision,
                                 bundle_canonical_json, accepted_at)
                            VALUES ($1, $2, $3, $4, $5, $6)
                            ON CONFLICT DO NOTHING
                            "#,
                        )
                        .bind(write.user_uuid)
                        .bind(write.key_epoch_id)
                        .bind(write.device_uuid)
                        .bind(to_i64(stored_revision)?)
                        .bind(&stored_bundle)
                        .bind(write.now)
                        .execute(&mut *tx)
                        .await
                        .map_err(|e| e.to_string())?;
                        sqlx::query(
                            r#"
                            UPDATE flora_core.user_device_keys_v2
                            SET bundle_revision = $4, bundle_canonical_json = $5,
                                account_identity_ed25519_public_key_base64_url = $6,
                                account_identity_ml_dsa65_public_key_base64_url = $7,
                                updated_at = $8
                            WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                            "#,
                        )
                        .bind(write.user_uuid)
                        .bind(write.key_epoch_id)
                        .bind(write.device_uuid)
                        .bind(to_i64(write.bundle_revision)?)
                        .bind(&write.bundle_canonical_json)
                        .bind(identity_ed25519(write.account_identity.as_ref()))
                        .bind(identity_ml_dsa(write.account_identity.as_ref()))
                        .bind(write.now)
                        .execute(&mut *tx)
                        .await
                        .map_err(|e| e.to_string())?;
                    }
                    tx.commit().await.map_err(|e| e.to_string())?;
                    Ok(FscpV2DeviceBundleOutcome::Written)
                }
            }
        })
    }

    fn approve_device<'a>(
        &'a self,
        write: FscpV2ApproveWrite,
    ) -> BoxFuture<'a, Result<FscpV2ApproveOutcome, String>> {
        Box::pin(async move {
            let mut tx = self.pool.begin().await.map_err(|e| e.to_string())?;
            let scope = format!(
                "fscp-v2:approve:{}:{}:{}",
                write.user_uuid, write.key_epoch_id, write.device_uuid
            );
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
                .bind(&scope)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;

            let target = sqlx::query(
                r#"
                SELECT status, device_key_id
                FROM flora_core.user_device_keys_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                FOR UPDATE
                "#,
            )
            .bind(write.user_uuid)
            .bind(write.key_epoch_id)
            .bind(write.device_uuid)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            let Some(target) = target else {
                return Ok(FscpV2ApproveOutcome::ApprovalConflict);
            };
            let status: String = target.try_get("status").map_err(|e| e.to_string())?;
            let device_key_id: Uuid = target.try_get("device_key_id").map_err(|e| e.to_string())?;
            if status == "revoked" || device_key_id != write.device_key_id {
                return Ok(FscpV2ApproveOutcome::ApprovalConflict);
            }

            let existing = sqlx::query(
                r#"
                SELECT device_key_id, approving_device_uuid,
                       new_device_signing_ed25519_public_key_base64_url,
                       new_device_signing_ml_dsa65_public_key_base64_url
                FROM flora_core.user_device_approvals_v2
                WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
                FOR UPDATE
                "#,
            )
            .bind(write.user_uuid)
            .bind(write.key_epoch_id)
            .bind(write.device_uuid)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            if let Some(existing) = existing {
                let same = existing
                    .try_get::<Uuid, _>("device_key_id")
                    .map_err(|e| e.to_string())?
                    == write.device_key_id
                    && existing
                        .try_get::<Uuid, _>("approving_device_uuid")
                        .map_err(|e| e.to_string())?
                        == write.approving_device_uuid
                    && existing
                        .try_get::<String, _>("new_device_signing_ed25519_public_key_base64_url")
                        .map_err(|e| e.to_string())?
                        == write.new_device_signing_ed25519_public_key_base64_url
                    && existing
                        .try_get::<String, _>("new_device_signing_ml_dsa65_public_key_base64_url")
                        .map_err(|e| e.to_string())?
                        == write.new_device_signing_ml_dsa65_public_key_base64_url;
                if !same {
                    return Ok(FscpV2ApproveOutcome::ApprovalConflict);
                }
                if status == "active" {
                    return Ok(FscpV2ApproveOutcome::AlreadyActive);
                }
            } else {
                sqlx::query(
                    r#"
                    INSERT INTO flora_core.user_device_approvals_v2
                        (user_uuid, key_epoch_id, device_uuid, device_key_id,
                         approving_device_uuid,
                         new_device_signing_ed25519_public_key_base64_url,
                         new_device_signing_ml_dsa65_public_key_base64_url,
                         approval_signature_base64_url,
                         approval_ml_dsa65_signature_base64_url, approved_at)
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                    "#,
                )
                .bind(write.user_uuid)
                .bind(write.key_epoch_id)
                .bind(write.device_uuid)
                .bind(write.device_key_id)
                .bind(write.approving_device_uuid)
                .bind(&write.new_device_signing_ed25519_public_key_base64_url)
                .bind(&write.new_device_signing_ml_dsa65_public_key_base64_url)
                .bind(&write.approval_signature_base64_url)
                .bind(&write.approval_ml_dsa65_signature_base64_url)
                .bind(write.now)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
            }
            touch_trusted_device_in_tx(&mut tx, write.user_uuid, write.device_uuid, write.now)
                .await?;
            tx.commit().await.map_err(|e| e.to_string())?;
            if status == "active" {
                Ok(FscpV2ApproveOutcome::AlreadyActive)
            } else {
                Ok(FscpV2ApproveOutcome::Recorded)
            }
        })
    }

    fn device_approval<'a>(
        &'a self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredApproval>, String>> {
        Box::pin(async move {
            // Owner-scoped: another account's record is invisible (404 without an
            // existence leak). With several epochs per device, the primary epoch
            // wins (§3.7).
            let row = sqlx::query(
                r#"
                SELECT a.key_epoch_id, a.device_key_id, a.approving_device_uuid,
                       a.new_device_signing_ed25519_public_key_base64_url,
                       a.new_device_signing_ml_dsa65_public_key_base64_url,
                       a.approval_signature_base64_url,
                       a.approval_ml_dsa65_signature_base64_url, a.approved_at
                FROM flora_core.user_device_approvals_v2 a
                LEFT JOIN flora_core.user_e2e_key_epochs_v2 e
                  ON e.user_uuid = a.user_uuid AND e.key_epoch_id = a.key_epoch_id
                WHERE a.user_uuid = $1 AND a.device_uuid = $2
                ORDER BY COALESCE(e.is_primary, false) DESC, a.approved_at DESC
                LIMIT 1
                "#,
            )
            .bind(user_uuid)
            .bind(device_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            row.map(|row| {
                Ok(FscpV2StoredApproval {
                    key_epoch_id: row.try_get("key_epoch_id").map_err(|e| e.to_string())?,
                    device_key_id: row.try_get("device_key_id").map_err(|e| e.to_string())?,
                    approving_device_uuid: row
                        .try_get("approving_device_uuid")
                        .map_err(|e| e.to_string())?,
                    new_device_signing_ed25519_public_key_base64_url: row
                        .try_get("new_device_signing_ed25519_public_key_base64_url")
                        .map_err(|e| e.to_string())?,
                    new_device_signing_ml_dsa65_public_key_base64_url: row
                        .try_get("new_device_signing_ml_dsa65_public_key_base64_url")
                        .map_err(|e| e.to_string())?,
                    approval_signature_base64_url: row
                        .try_get("approval_signature_base64_url")
                        .map_err(|e| e.to_string())?,
                    approval_ml_dsa65_signature_base64_url: row
                        .try_get("approval_ml_dsa65_signature_base64_url")
                        .map_err(|e| e.to_string())?,
                    approved_at: row.try_get("approved_at").map_err(|e| e.to_string())?,
                })
            })
            .transpose()
        })
    }

    fn store_recovery_envelope_v2<'a>(
        &'a self,
        write: FscpV2D2dEnvelopeWrite,
    ) -> BoxFuture<'a, Result<OffsetDateTime, FscpV2D2dStoreError>> {
        Box::pin(async move {
            // G1/G2: single envelope, `subsetIndex = 0`; replay-семантика v1-транспорта
            // (`recoveryRequestId` + hash тела) совпадает со §10.4 — таблица та же.
            debug_assert_eq!(write.subset_index, 0);
            crate::infrastructure::store_recovery_envelope(
                &self.pool,
                write.user_uuid,
                write.key_epoch_id,
                write.target_device_uuid,
                write.source_device_uuid,
                write.recovery_request_id,
                &write.transferred_key_epoch_ids,
                &write.envelope_canonical_json,
                write.trusted_device_approval_token.as_deref(),
            )
            .await
            .map_err(|error| match error {
                E2eEpochRepoError::Conflict(_) => FscpV2D2dStoreError::SubsetConflict,
                other => FscpV2D2dStoreError::Internal(other.to_string()),
            })
        })
    }

    fn recovery_envelope_v2<'a>(
        &'a self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
        target_device_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredD2dEnvelope>, String>> {
        Box::pin(async move {
            let stored = crate::infrastructure::fetch_recovery_envelope(
                &self.pool,
                user_uuid,
                key_epoch_id,
                target_device_uuid,
            )
            .await
            .map_err(|e| e.to_string())?;
            Ok(stored.map(|row| FscpV2StoredD2dEnvelope {
                source_device_uuid: row.source_device_uuid,
                recovery_request_id: row.recovery_request_id,
                transferred_key_epoch_ids: row.transferred_key_epoch_ids,
                envelope_canonical_json: row.envelope_canonical_json,
                trusted_device_approval_token: row.trusted_device_approval_token,
                created_at: row.created_at,
                expires_at: row.expires_at,
            }))
        })
    }

    fn consume_device_request_nonce<'a>(
        &'a self,
        user_uuid: Uuid,
        device_uuid: Uuid,
        nonce_base64_url: &'a str,
        expires_at: OffsetDateTime,
        now: OffsetDateTime,
    ) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            sqlx::query(
                r#"
                DELETE FROM flora_core.user_device_request_nonces_v2
                WHERE expires_at <= $1
                "#,
            )
            .bind(now)
            .execute(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            let inserted = sqlx::query(
                r#"
                INSERT INTO flora_core.user_device_request_nonces_v2
                    (user_uuid, device_uuid, nonce_base64_url, expires_at, created_at)
                VALUES ($1, $2, $3, $4, $5)
                ON CONFLICT (user_uuid, device_uuid, nonce_base64_url) DO NOTHING
                "#,
            )
            .bind(user_uuid)
            .bind(device_uuid)
            .bind(nonce_base64_url)
            .bind(expires_at)
            .bind(now)
            .execute(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            Ok(inserted.rows_affected() == 1)
        })
    }
}

fn to_u64(value: i64) -> Result<u64, String> {
    u64::try_from(value).map_err(|_| format!("negative revision in store: {value}"))
}

fn to_i64(value: u64) -> Result<i64, String> {
    i64::try_from(value).map_err(|_| format!("revision overflows BIGINT: {value}"))
}

fn epoch_record_from_row(row: sqlx::postgres::PgRow) -> Result<FscpV2EpochRecord, String> {
    let raw_status: String = row.try_get("status").map_err(|e| e.to_string())?;
    Ok(FscpV2EpochRecord {
        key_epoch_id: row.try_get("key_epoch_id").map_err(|e| e.to_string())?,
        status: parse_epoch_status(&raw_status)
            .ok_or_else(|| format!("unknown epoch status in store: {raw_status}"))?,
        is_primary: row.try_get("is_primary").map_err(|e| e.to_string())?,
        ed25519_public_key_base64_url: row
            .try_get("epoch_account_identity_public_key_base64_url")
            .map_err(|e| e.to_string())?,
        ml_dsa65_public_key_base64_url: row
            .try_get("epoch_account_identity_ml_dsa65_public_key_base64_url")
            .map_err(|e| e.to_string())?,
        last_backup_revision: to_u64(
            row.try_get("last_backup_revision")
                .map_err(|e| e.to_string())?,
        )?,
        last_recovery_revision: to_u64(
            row.try_get("last_recovery_revision")
                .map_err(|e| e.to_string())?,
        )?,
        updated_at: row.try_get("updated_at").map_err(|e| e.to_string())?,
    })
}

/// Advisory lock пользователя: конкурентные первые INSERT (epoch/backup) не
/// сериализуются `FOR UPDATE`, когда строки ещё нет.
async fn lock_user(
    tx: &mut Transaction<'_, Postgres>,
    user_uuid: Uuid,
    scope: &'static str,
) -> Result<(), String> {
    let key = format!("fscp-v2:{scope}:{user_uuid}");
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(key)
        .execute(&mut **tx)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

async fn stored_key_revision(
    tx: &mut Transaction<'_, Postgres>,
    user_uuid: Uuid,
    primary_key_epoch_id: Uuid,
) -> Result<u64, String> {
    let stored: Option<i64> = sqlx::query_scalar(
        r#"
        SELECT backup_revision
        FROM flora_core.user_e2e_key_backups_v2
        WHERE user_uuid = $1 AND primary_key_epoch_id = $2
        FOR UPDATE
        "#,
    )
    .bind(user_uuid)
    .bind(primary_key_epoch_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| e.to_string())?;
    to_u64(stored.unwrap_or(0))
}

/// Upsert `KeyEpochPublicIdentity` v2 (обе половины). Возвращает `false` при
/// конфликте любой половины (D45/D54) — запись не выполняется.
async fn upsert_identities(
    tx: &mut Transaction<'_, Postgres>,
    user_uuid: Uuid,
    identities: &[FscpV2EpochIdentityWrite],
    primary_epoch_id: Option<Uuid>,
    now: OffsetDateTime,
) -> Result<bool, String> {
    for identity in identities {
        let status = crate::application::fscp_v2::registry::epoch_status_str(identity.status);
        let is_primary = primary_epoch_id == Some(identity.key_epoch_id);
        let result = sqlx::query(
            r#"
            INSERT INTO flora_core.user_e2e_key_epochs_v2
                (user_uuid, key_epoch_id, status, is_primary,
                 epoch_account_identity_public_key_base64_url,
                 epoch_account_identity_ml_dsa65_public_key_base64_url,
                 last_backup_revision, last_recovery_revision, created_at, updated_at)
            VALUES ($1, $2, $3, $6, $4, $5, 0, 0, $7, $7)
            ON CONFLICT (user_uuid, key_epoch_id) DO UPDATE
            SET updated_at = EXCLUDED.updated_at,
                status = EXCLUDED.status,
                is_primary = flora_core.user_e2e_key_epochs_v2.is_primary OR EXCLUDED.is_primary
            WHERE flora_core.user_e2e_key_epochs_v2
                      .epoch_account_identity_public_key_base64_url
                  = EXCLUDED.epoch_account_identity_public_key_base64_url
              AND flora_core.user_e2e_key_epochs_v2
                      .epoch_account_identity_ml_dsa65_public_key_base64_url
                  = EXCLUDED.epoch_account_identity_ml_dsa65_public_key_base64_url
            "#,
        )
        .bind(user_uuid)
        .bind(identity.key_epoch_id)
        .bind(status)
        .bind(&identity.ed25519_public_key_base64_url)
        .bind(&identity.ml_dsa65_public_key_base64_url)
        .bind(is_primary)
        .bind(now)
        .execute(&mut **tx)
        .await
        .map_err(|e| e.to_string())?;
        if result.rows_affected() == 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// FSM-переход в той же транзакции (`e2e_security.md` FSM-таблица).
/// `false` — ожидаемое исходное состояние не совпало: запись не применяется.
async fn apply_state_transition(
    tx: &mut Transaction<'_, Postgres>,
    user_uuid: Uuid,
    transition: &FscpV2StateTransition,
    now: OffsetDateTime,
) -> Result<bool, String> {
    let affected = match &transition.from {
        None => sqlx::query(
            r#"
                INSERT INTO flora_core.user_e2e_account_states
                    (user_uuid, state, "freeze", created_at, updated_at)
                VALUES ($1, $2, false, $3, $3)
                ON CONFLICT (user_uuid) DO NOTHING
                "#,
        )
        .bind(user_uuid)
        .bind(transition.to)
        .bind(now)
        .execute(&mut **tx)
        .await
        .map_err(|e| e.to_string())?
        .rows_affected(),
        Some(from) => sqlx::query(
            r#"
                UPDATE flora_core.user_e2e_account_states
                SET state = $3, updated_at = $4
                WHERE user_uuid = $1 AND state = $2
                "#,
        )
        .bind(user_uuid)
        .bind(from)
        .bind(transition.to)
        .bind(now)
        .execute(&mut **tx)
        .await
        .map_err(|e| e.to_string())?
        .rows_affected(),
    };
    Ok(affected == 1)
}

async fn upsert_key_backup_row(
    tx: &mut Transaction<'_, Postgres>,
    write: &FscpV2KeyBackupWrite,
) -> Result<(), String> {
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_e2e_key_backups_v2
            (user_uuid, primary_key_epoch_id, backup_key_id, backup_revision,
             epoch_set_revision, epoch_set_hash_base64_url, record_canonical_json,
             created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8)
        ON CONFLICT (user_uuid, primary_key_epoch_id) DO UPDATE SET
            backup_key_id = EXCLUDED.backup_key_id,
            backup_revision = EXCLUDED.backup_revision,
            epoch_set_revision = EXCLUDED.epoch_set_revision,
            epoch_set_hash_base64_url = EXCLUDED.epoch_set_hash_base64_url,
            record_canonical_json = EXCLUDED.record_canonical_json,
            updated_at = EXCLUDED.updated_at
        "#,
    )
    .bind(write.user_uuid)
    .bind(write.primary_key_epoch_id)
    .bind(write.backup_key_id)
    .bind(to_i64(write.backup_revision)?)
    .bind(to_i64(write.epoch_set_revision)?)
    .bind(&write.epoch_set_hash_base64_url)
    .bind(&write.record_canonical_json)
    .bind(write.now)
    .execute(&mut **tx)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

async fn set_backup_watermark(
    tx: &mut Transaction<'_, Postgres>,
    write: &FscpV2KeyBackupWrite,
) -> Result<(), String> {
    sqlx::query(
        r#"
        UPDATE flora_core.user_e2e_key_epochs_v2
        SET last_backup_revision = $3, updated_at = $4
        WHERE user_uuid = $1 AND key_epoch_id = $2
        "#,
    )
    .bind(write.user_uuid)
    .bind(write.primary_key_epoch_id)
    .bind(to_i64(write.backup_revision)?)
    .bind(write.now)
    .execute(&mut **tx)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

async fn idempotency_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    user_uuid: Uuid,
    idempotency_key: Uuid,
    operation: &'static str,
    body_hash: &str,
    now: OffsetDateTime,
) -> Result<FscpV2Idempotency, String> {
    let row = sqlx::query(
        r#"
        SELECT user_uuid, operation, request_body_hash
        FROM flora_core.user_e2e_idempotency_records
        WHERE idempotency_key = $1 AND expires_at > $2
        "#,
    )
    .bind(idempotency_key)
    .bind(now)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| e.to_string())?;
    let Some(row) = row else {
        return Ok(FscpV2Idempotency::NotSeen);
    };
    let existing_user: Uuid = row.try_get("user_uuid").map_err(|e| e.to_string())?;
    let existing_operation: String = row.try_get("operation").map_err(|e| e.to_string())?;
    let existing_hash: String = row
        .try_get("request_body_hash")
        .map_err(|e| e.to_string())?;
    if existing_user != user_uuid
        || existing_operation != operation
        || !existing_hash.eq_ignore_ascii_case(body_hash)
    {
        return Ok(FscpV2Idempotency::Conflict);
    }
    Ok(FscpV2Idempotency::Replay)
}

async fn record_idempotency_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    user_uuid: Uuid,
    idempotency_key: Uuid,
    operation: &'static str,
    body_hash: &str,
    now: OffsetDateTime,
) -> Result<(), String> {
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_e2e_idempotency_records
            (idempotency_key, user_uuid, operation, request_body_hash, created_at, expires_at)
        VALUES ($1, $2, $3, $4, $5, $6)
        ON CONFLICT (idempotency_key) DO UPDATE
            SET user_uuid = EXCLUDED.user_uuid,
                operation = EXCLUDED.operation,
                request_body_hash = EXCLUDED.request_body_hash,
                created_at = EXCLUDED.created_at,
                expires_at = EXCLUDED.expires_at
            WHERE flora_core.user_e2e_idempotency_records.expires_at <= $5
        "#,
    )
    .bind(idempotency_key)
    .bind(user_uuid)
    .bind(operation)
    .bind(body_hash)
    .bind(now)
    .bind(now + time::Duration::hours(24))
    .execute(&mut **tx)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Пара декодированных signing keys устройства (Ed25519, ML-DSA-65).
type SigningKeys = (Vec<u8>, Vec<u8>);

fn approval_signing_keys(row: &sqlx::postgres::PgRow) -> Result<Option<SigningKeys>, String> {
    let ed25519: String = row
        .try_get("new_device_signing_ed25519_public_key_base64_url")
        .map_err(|e| e.to_string())?;
    let ml_dsa65: String = row
        .try_get("new_device_signing_ml_dsa65_public_key_base64_url")
        .map_err(|e| e.to_string())?;
    let ed25519 =
        fscp_core::v2::ids::decode_base64url_strict_v2(&ed25519).map_err(|e| e.to_string())?;
    let ml_dsa65 =
        fscp_core::v2::ids::decode_base64url_strict_v2(&ml_dsa65).map_err(|e| e.to_string())?;
    Ok(Some((ed25519, ml_dsa65)))
}

fn registry_signing_keys(bundle: &serde_json::Value) -> Result<(Vec<u8>, Vec<u8>), String> {
    bundle_signing_keys(bundle)
}

fn identity_ed25519(identity: Option<&FscpV2EpochIdentity>) -> Option<&str> {
    identity.map(|identity| identity.ed25519_public_key_base64_url.as_str())
}

fn identity_ml_dsa(identity: Option<&FscpV2EpochIdentity>) -> Option<&str> {
    identity.map(|identity| identity.ml_dsa65_public_key_base64_url.as_str())
}

fn lease_row_from_row(row: sqlx::postgres::PgRow) -> Result<FscpV2LeaseRow, String> {
    let raw_state: String = row.try_get("state").map_err(|e| e.to_string())?;
    Ok(FscpV2LeaseRow {
        pre_key_id: row.try_get("pre_key_id").map_err(|e| e.to_string())?,
        recipient_device_key_id: row
            .try_get("recipient_device_key_id")
            .map_err(|e| e.to_string())?,
        state: parse_state(&raw_state)?,
        lease_id: row.try_get("lease_id").map_err(|e| e.to_string())?,
        reserved_by_device_uuid: row
            .try_get("reserved_by_device_uuid")
            .map_err(|e| e.to_string())?,
        expires_at: row.try_get("expires_at").map_err(|e| e.to_string())?,
        consumed_sender_device_uuid: row
            .try_get("consumed_sender_device_uuid")
            .map_err(|e| e.to_string())?,
        consumed_session_id: row
            .try_get("consumed_session_id")
            .map_err(|e| e.to_string())?,
    })
}

/// Trusted-device check for Auth's optional new-device approval toggle.
///
/// A device is trusted only when it is listed in
/// `user_trusted_devices_v2` (explicit approval or first-device bootstrap)
/// or in `user_trusted_reset_devices_v2` (the device that completed the
/// latest email password reset, until the next primary epoch). An account
/// without a primary v2 epoch has no implicit trust; bootstrap trust is
/// granted explicitly by Auth's login device registration.
pub struct FscpV2TrustedDeviceVerifier {
    pool: PgPool,
}

impl FscpV2TrustedDeviceVerifier {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn touch_trusted_device_in_tx<'a>(
    tx: &'a mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_uuid: Uuid,
    device_uuid: Uuid,
    now: OffsetDateTime,
) -> BoxFuture<'a, Result<(), String>> {
    Box::pin(async move {
        sqlx::query(
            r#"
            INSERT INTO flora_core.user_trusted_devices_v2 (user_uuid, device_uuid, trusted_at)
            VALUES ($1, $2, $3)
            ON CONFLICT (user_uuid, device_uuid) DO NOTHING
            "#,
        )
        .bind(user_uuid)
        .bind(device_uuid)
        .bind(now)
        .execute(&mut **tx)
        .await
        .map_err(|e| e.to_string())?;
        Ok(())
    })
}

impl flora_auth_contracts::TrustedDeviceVerifier for FscpV2TrustedDeviceVerifier {
    fn is_trusted_device<'a>(
        &'a self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> flora_auth_contracts::BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            sqlx::query_scalar::<_, bool>(
                r#"
                SELECT EXISTS(
                    SELECT 1
                    FROM flora_core.user_trusted_devices_v2 t
                    WHERE t.user_uuid = $1
                      AND t.device_uuid = $2
                )
                OR EXISTS(
                    SELECT 1
                    FROM flora_core.user_trusted_reset_devices_v2 r
                    WHERE r.user_uuid = $1
                      AND r.device_uuid = $2
                )
                "#,
            )
            .bind(user_uuid)
            .bind(device_uuid)
            .fetch_one(&self.pool)
            .await
            .map_err(|error| error.to_string())
        })
    }

    fn grant_trust<'a>(
        &'a self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> flora_auth_contracts::BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            sqlx::query(
                r#"
                INSERT INTO flora_core.user_trusted_devices_v2 (user_uuid, device_uuid, trusted_at)
                VALUES ($1, $2, NOW())
                ON CONFLICT (user_uuid, device_uuid) DO NOTHING
                "#,
            )
            .bind(user_uuid)
            .bind(device_uuid)
            .execute(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
            Ok(())
        })
    }

    fn revoke_trust<'a>(
        &'a self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> flora_auth_contracts::BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            sqlx::query(
                r#"
                DELETE FROM flora_core.user_trusted_devices_v2
                WHERE user_uuid = $1 AND device_uuid = $2
                "#,
            )
            .bind(user_uuid)
            .bind(device_uuid)
            .execute(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
            sqlx::query(
                r#"
                DELETE FROM flora_core.user_trusted_reset_devices_v2
                WHERE user_uuid = $1 AND device_uuid = $2
                "#,
            )
            .bind(user_uuid)
            .bind(device_uuid)
            .execute(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
            Ok(())
        })
    }

    fn has_trusted_devices<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> flora_auth_contracts::BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            sqlx::query_scalar::<_, bool>(
                r#"
                SELECT EXISTS(
                    SELECT 1 FROM flora_core.user_trusted_devices_v2 WHERE user_uuid = $1
                ) OR EXISTS(
                    SELECT 1 FROM flora_core.user_trusted_reset_devices_v2 WHERE user_uuid = $1
                )
                "#,
            )
            .bind(user_uuid)
            .fetch_one(&self.pool)
            .await
            .map_err(|error| error.to_string())
        })
    }
}
