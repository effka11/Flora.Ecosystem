//! FSCP epoch watermark store — владелец `flora-messaging`.
//!
//! Монотонность держит SQL-guard (`WHERE (EXCLUDED…) > (…current…)`), а не
//! read-then-write в приложении: конкурентный epoch-check не откатывает watermark
//! и не теряет апдейт.

use chrono::{DateTime, Utc};
use fscp_core::EpochWatermark;
use sqlx::PgPool;
use uuid::Uuid;

/// Ошибки store: конверсия wire-`u64` ↔ `BIGINT` и sqlx.
#[derive(Debug, thiserror::Error)]
pub enum FscpEpochWatermarkError {
    #[error("FSCP epoch watermark: {field}={value} не представимо как u64")]
    ValueOutOfRange { field: &'static str, value: i64 },
    #[error("FSCP epoch watermark: {field}={value} не представимо как i64")]
    CandidateOutOfRange { field: &'static str, value: u64 },
    #[error("FSCP epoch watermark: {0}")]
    Database(#[from] sqlx::Error),
}

/// Читает watermark пользователя; `None` — epoch-check ещё не проходил.
pub async fn load_watermark(
    pool: &PgPool,
    user_uuid: Uuid,
) -> Result<Option<EpochWatermark>, FscpEpochWatermarkError> {
    let row: Option<(i64, i64)> = sqlx::query_as(
        r#"
        SELECT last_epoch, last_sequence
        FROM flora_core.user_fscp_epoch_watermarks
        WHERE user_uuid = $1
        "#,
    )
    .bind(user_uuid)
    .fetch_optional(pool)
    .await?;

    row.map(|(epoch, sequence)| {
        Ok(EpochWatermark {
            epoch: to_u64("last_epoch", epoch)?,
            sequence: to_u64("last_sequence", sequence)?,
        })
    })
    .transpose()
}

/// Продвигает watermark в транзакции epoch-check.
///
/// Возвращает актуальный watermark из БД: `candidate`, если он прошёл guard,
/// иначе конкурентно продвинутый (re-select в той же транзакции).
pub async fn advance_watermark_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_uuid: Uuid,
    candidate: EpochWatermark,
    now: DateTime<Utc>,
) -> Result<EpochWatermark, FscpEpochWatermarkError> {
    let epoch = to_i64("last_epoch", candidate.epoch)?;
    let sequence = to_i64("last_sequence", candidate.sequence)?;

    let advanced: Option<(i64, i64)> = sqlx::query_as(
        r#"
        INSERT INTO flora_core.user_fscp_epoch_watermarks
            (user_uuid, last_epoch, last_sequence, updated_at)
        VALUES ($1, $2, $3, $4)
        ON CONFLICT (user_uuid) DO UPDATE SET
            last_epoch = EXCLUDED.last_epoch,
            last_sequence = EXCLUDED.last_sequence,
            updated_at = EXCLUDED.updated_at
        WHERE (EXCLUDED.last_epoch, EXCLUDED.last_sequence)
            > (user_fscp_epoch_watermarks.last_epoch, user_fscp_epoch_watermarks.last_sequence)
        RETURNING last_epoch, last_sequence
        "#,
    )
    .bind(user_uuid)
    .bind(epoch)
    .bind(sequence)
    .bind(now)
    .fetch_optional(&mut **tx)
    .await?;

    let (stored_epoch, stored_sequence) = match advanced {
        Some(row) => row,
        None => {
            // Guard отклонил запись: параллельный epoch-check уже ушёл вперёд.
            sqlx::query_as::<_, (i64, i64)>(
                r#"
                SELECT last_epoch, last_sequence
                FROM flora_core.user_fscp_epoch_watermarks
                WHERE user_uuid = $1
                "#,
            )
            .bind(user_uuid)
            .fetch_one(&mut **tx)
            .await?
        }
    };

    Ok(EpochWatermark {
        epoch: to_u64("last_epoch", stored_epoch)?,
        sequence: to_u64("last_sequence", stored_sequence)?,
    })
}

fn to_i64(field: &'static str, value: u64) -> Result<i64, FscpEpochWatermarkError> {
    i64::try_from(value).map_err(|_| FscpEpochWatermarkError::CandidateOutOfRange { field, value })
}

fn to_u64(field: &'static str, value: i64) -> Result<u64, FscpEpochWatermarkError> {
    u64::try_from(value).map_err(|_| FscpEpochWatermarkError::ValueOutOfRange { field, value })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watermarks_round_trip_through_bigint() {
        let candidate = EpochWatermark {
            epoch: 7,
            sequence: 42,
        };
        let epoch = to_i64("last_epoch", candidate.epoch).expect("epoch fits");
        let sequence = to_i64("last_sequence", candidate.sequence).expect("sequence fits");
        assert_eq!(
            EpochWatermark {
                epoch: to_u64("last_epoch", epoch).expect("epoch fits"),
                sequence: to_u64("last_sequence", sequence).expect("sequence fits"),
            },
            candidate
        );
    }

    #[test]
    fn values_above_i64_are_rejected() {
        assert!(matches!(
            to_i64("last_epoch", i64::MAX as u64 + 1),
            Err(FscpEpochWatermarkError::CandidateOutOfRange {
                field: "last_epoch",
                ..
            })
        ));
    }

    #[test]
    fn negative_bigint_is_rejected() {
        assert!(matches!(
            to_u64("last_sequence", -1),
            Err(FscpEpochWatermarkError::ValueOutOfRange {
                field: "last_sequence",
                ..
            })
        ));
    }

    #[test]
    fn migrator_registers_epoch_watermarks_table() {
        let migration = crate::MIGRATOR
            .iter()
            .find(|migration| migration.description.contains("user fscp epoch watermarks"))
            .expect("миграция user_fscp_epoch_watermarks");
        let sql = migration.sql.as_ref();
        assert!(sql.contains("CREATE TABLE flora_core.user_fscp_epoch_watermarks"));
        assert!(sql.contains("last_epoch BIGINT NOT NULL"));
        assert!(sql.contains("last_sequence BIGINT NOT NULL"));
        assert!(sql.contains("CHECK (last_epoch >= 0)"));
        assert!(sql.contains("CHECK (last_sequence >= 0)"));
        assert!(sql.contains("PRIMARY KEY (user_uuid)"));
        // flora-migrate up-only: операторский rollback обязан быть в комментарии.
        assert!(sql.contains("DROP TABLE IF EXISTS flora_core.user_fscp_epoch_watermarks"));
    }
}
