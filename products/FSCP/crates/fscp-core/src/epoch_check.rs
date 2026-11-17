//! FSCP epoch check — серверная проверка primitives `last_epoch`/`last_sequence`.
//!
//! Канон: `documents/security/client-state-envelope.md` §6 (FSCP session restore без
//! server epoch/sequence check запрещён; mismatch → re-unlock, не молчаливый reset),
//! ADR-16 rev 20.2 errata (FSCP epoch contract).
//!
//! Модуль чистый: I/O, store и HTTP живут в `flora-messaging`; kernel не зависит
//! от Social-контрактов.

/// Последняя серверная эпоха/sequence, известная клиенту (wire DTO → primitives).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EpochPrimitives {
    pub last_epoch: u64,
    pub last_sequence: u64,
}

/// Монотонный серверный watermark пользователя.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EpochWatermark {
    pub epoch: u64,
    pub sequence: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpochCheckDecision {
    /// Клиент не отстал: `watermark` — новый серверный максимум.
    Accepted { watermark: EpochWatermark },
    /// Клиент видел эпоху/sequence впереди серверной: нужен re-unlock + key-backup restore.
    ReUnlockRequired,
}

/// Сравнивает primitives клиента с сохранённым watermark-ом.
///
/// `None` — первый epoch-check пользователя: primitives становятся baseline.
/// Epoch строго монотонен; внутри одной эпохи сравнивается sequence.
pub fn evaluate(primitives: EpochPrimitives, stored: Option<EpochWatermark>) -> EpochCheckDecision {
    let watermark = EpochWatermark {
        epoch: primitives.last_epoch,
        sequence: primitives.last_sequence,
    };
    let Some(stored) = stored else {
        return EpochCheckDecision::Accepted { watermark };
    };

    if primitives.last_epoch < stored.epoch {
        return EpochCheckDecision::ReUnlockRequired;
    }
    if primitives.last_epoch > stored.epoch {
        return EpochCheckDecision::Accepted { watermark };
    }
    if primitives.last_sequence < stored.sequence {
        return EpochCheckDecision::ReUnlockRequired;
    }
    EpochCheckDecision::Accepted { watermark }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn primitives(last_epoch: u64, last_sequence: u64) -> EpochPrimitives {
        EpochPrimitives {
            last_epoch,
            last_sequence,
        }
    }

    fn watermark(epoch: u64, sequence: u64) -> EpochWatermark {
        EpochWatermark { epoch, sequence }
    }

    #[test]
    fn first_check_accepts_primitives_as_baseline() {
        assert_eq!(
            evaluate(primitives(1, 7), None),
            EpochCheckDecision::Accepted {
                watermark: watermark(1, 7)
            }
        );
    }

    #[test]
    fn older_epoch_requires_re_unlock() {
        assert_eq!(
            evaluate(primitives(2, 100), Some(watermark(3, 1))),
            EpochCheckDecision::ReUnlockRequired
        );
    }

    #[test]
    fn newer_epoch_is_accepted_even_with_lower_sequence() {
        assert_eq!(
            evaluate(primitives(4, 0), Some(watermark(3, 999))),
            EpochCheckDecision::Accepted {
                watermark: watermark(4, 0)
            }
        );
    }

    #[test]
    fn lower_sequence_in_same_epoch_requires_re_unlock() {
        assert_eq!(
            evaluate(primitives(4, 8), Some(watermark(4, 9))),
            EpochCheckDecision::ReUnlockRequired
        );
    }

    #[test]
    fn equal_watermark_is_accepted() {
        assert_eq!(
            evaluate(primitives(4, 9), Some(watermark(4, 9))),
            EpochCheckDecision::Accepted {
                watermark: watermark(4, 9)
            }
        );
    }

    #[test]
    fn higher_sequence_in_same_epoch_is_accepted() {
        assert_eq!(
            evaluate(primitives(4, 10), Some(watermark(4, 9))),
            EpochCheckDecision::Accepted {
                watermark: watermark(4, 10)
            }
        );
    }
}
