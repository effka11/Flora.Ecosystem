//! FSCP epoch check: wire DTO → `fscp-core` primitives → persisted watermark.

use flora_messaging_contracts::{FscpEpochCheckRequest, FscpEpochCheckResponse};
use fscp_core::epoch_check::{EpochCheckDecision, EpochPrimitives, EpochWatermark, evaluate};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::infrastructure::{FscpEpochWatermarkError, advance_watermark_tx, load_watermark};

#[derive(Debug, thiserror::Error)]
pub enum FscpEpochCheckError {
    #[error(transparent)]
    Repository(#[from] FscpEpochWatermarkError),
    /// `evaluate` вернул re-unlock при отсутствующем watermark — нарушение контракта kernel.
    #[error("FSCP epoch check: re-unlock без сохранённого watermark")]
    MissingStoredWatermark,
}

pub struct FscpEpochCheckService {
    pool: PgPool,
}

impl FscpEpochCheckService {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Принимает primitives клиента, возвращает серверный watermark.
    ///
    /// `Accepted` — watermark продвигается в одной транзакции; проигранный
    /// конкурентный апдейт возвращает фактический серверный watermark и
    /// `re_unlock_required = true` (клиент отстал, молчаливый reset запрещён).
    /// `ReUnlockRequired` — возвращается сохранённый watermark без записи.
    pub async fn check(
        &self,
        user_uuid: Uuid,
        request: FscpEpochCheckRequest,
    ) -> Result<FscpEpochCheckResponse, FscpEpochCheckError> {
        let primitives = primitives_from_request(&request);
        let stored = load_watermark(&self.pool, user_uuid).await?;

        match evaluate(primitives, stored) {
            EpochCheckDecision::ReUnlockRequired => {
                let stored = stored.ok_or(FscpEpochCheckError::MissingStoredWatermark)?;
                Ok(response(stored, true))
            }
            EpochCheckDecision::Accepted { watermark } => {
                let mut tx = self
                    .pool
                    .begin()
                    .await
                    .map_err(FscpEpochWatermarkError::from)?;
                let persisted =
                    advance_watermark_tx(&mut tx, user_uuid, watermark, OffsetDateTime::now_utc())
                        .await?;
                tx.commit().await.map_err(FscpEpochWatermarkError::from)?;
                Ok(response(persisted, persisted != watermark))
            }
        }
    }
}

fn primitives_from_request(request: &FscpEpochCheckRequest) -> EpochPrimitives {
    EpochPrimitives {
        last_epoch: request.last_epoch,
        last_sequence: request.last_sequence,
    }
}

fn response(watermark: EpochWatermark, re_unlock_required: bool) -> FscpEpochCheckResponse {
    FscpEpochCheckResponse {
        current_epoch: watermark.epoch,
        current_sequence: watermark.sequence,
        re_unlock_required,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_maps_to_primitives_without_loss() {
        let request = FscpEpochCheckRequest {
            last_epoch: u64::MAX,
            last_sequence: 7,
        };
        let primitives = primitives_from_request(&request);
        assert_eq!(primitives.last_epoch, u64::MAX);
        assert_eq!(primitives.last_sequence, 7);
    }

    #[test]
    fn response_carries_stored_watermark_on_re_unlock() {
        let dto = response(
            EpochWatermark {
                epoch: 5,
                sequence: 90,
            },
            true,
        );
        assert_eq!(dto.current_epoch, 5);
        assert_eq!(dto.current_sequence, 90);
        assert!(dto.re_unlock_required);
    }

    #[test]
    fn response_accepts_advanced_watermark() {
        let dto = response(
            EpochWatermark {
                epoch: 6,
                sequence: 1,
            },
            false,
        );
        assert!(!dto.re_unlock_required);
    }
}
