//! Привязка refresh-семейства к DPoP `jkt` (P7-1, choice 40).
//!
//! Refresh-токен несёт id семейства (`session_id`), который не меняется при
//! ротации. `jkt` фиксируется уже **при выпуске** (login/register с проверенным
//! token-endpoint proof), а также на первой proof-bearing ротации; дальнейшие
//! ротации требуют тот же ключ устройства. Связанное семейство без proof
//! (`DPoP`-заголовка нет) — тоже отказ: иначе binding обходится удалением
//! заголовка. Несовпадение — типизированный отказ **и** отзыв семейства
//! (`token_lifecycle.md` §3: «reuse → revoke family»), см. [`RefreshBindingGate`].
//!
//! # Границы и принятая деградация
//!
//! - Хранилище **per-instance in-memory** и ограничено по ёмкости; второй store
//!   (Redis/БД) для native hot path не вводится (`token_lifecycle.md` §3).
//! - TTL **скользящий**: успешное совпадение proof продлевает привязку до
//!   `now + ttl`, как и refresh-токен при ротации, поэтому долгая сессия не теряет
//!   привязку по `RefreshTokenDays` и не откатывается в TOFU.
//! - Рестарт процесса или переезд запроса на другой инстанс теряет привязки:
//!   следующая proof-bearing ротация семейства привязывает `jkt` заново
//!   (однократное TOFU-окно после потери состояния). Семейство при этом остаётся
//!   защищённым после первой же ротации на инстансе.
//! - Переполнение: истёкшие записи удаляются, живые не вытесняются; если места нет,
//!   ротация отклоняется как недоступная (fail closed), а не «привязывается заново».
//!
//! Привязка создаётся при выдаче (login/register с DPoP-proof) и на первой
//! proof-bearing ротации.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use time::OffsetDateTime;
use uuid::Uuid;

use flora_auth_contracts::BoxFuture;

use crate::infrastructure::jwt::JwtOptions;

/// Ёмкость хранилища привязок на инстанс (живых refresh-семейств).
pub const REFRESH_BINDING_CAPACITY: usize = 65_536;

/// TTL по умолчанию для standalone-хранилища: покрывает максимальный срок жизни
/// refresh-токена, который пропускает host-валидация (`Jwt:RefreshTokenDays` ≤ 30).
/// В `RefreshService` TTL выводится из конфигурации — [`binding_ttl_seconds`].
pub const REFRESH_BINDING_TTL_SECONDS: i64 = 30 * 24 * 60 * 60;

/// TTL привязки из конфигурации JWT: не короче срока жизни refresh-токена.
///
/// `Jwt:RefreshTokenDays` ограничен 1..=30 валидацией хоста, поэтому значение
/// детерминировано и не требует отдельного ключа конфигурации.
#[must_use]
pub fn binding_ttl_seconds(jwt: &JwtOptions) -> i64 {
    jwt.refresh_token_days.max(1).saturating_mul(24 * 60 * 60)
}

/// Типизированный отказ привязки refresh-семейства к `jkt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshBindingError {
    /// Семейство связано с другим ключом устройства либо связанное семейство
    /// пришло без proof — ротации нет.
    Mismatch,
    /// Хранилище привязок недоступно/переполнено — ротации нет (fail closed).
    Unavailable,
}

#[derive(Debug, Clone)]
struct Binding {
    jkt: String,
    expires_at: i64,
}

/// `jkt` по id refresh-семейства. Порт не нужен: вызывающий и хранилище живут
/// в одном модуле (`flora-auth`), а `flora-api` привязку не читает.
pub struct RefreshBindingStore {
    capacity: usize,
    ttl_seconds: i64,
    bindings: Mutex<HashMap<Uuid, Binding>>,
}

impl RefreshBindingStore {
    #[must_use]
    pub fn new(capacity: usize, ttl_seconds: i64) -> Self {
        Self {
            capacity,
            ttl_seconds,
            bindings: Mutex::new(HashMap::new()),
        }
    }

    /// Проверить привязку семейства и, если её ещё нет, зафиксировать `jkt`.
    ///
    /// `Ok(())` — семейство не связано (proof не требуется) либо связано именно с
    /// `jkt` (в том числе только что).
    /// `Err(Mismatch)` — связанное семейство пришло без proof или с другим ключом
    /// устройства.
    /// `Err(Unavailable)` — хранилище не может принять запись (fail closed).
    pub fn verify_or_bind(
        &self,
        family: Uuid,
        dpop_jkt: Option<&str>,
        now_unix: i64,
    ) -> Result<(), RefreshBindingError> {
        let mut bindings = self.lock()?;

        let expired = matches!(
            bindings.get(&family),
            Some(binding) if binding.expires_at <= now_unix
        );
        if expired {
            bindings.remove(&family);
        }

        let expires_at = now_unix.saturating_add(self.ttl_seconds);

        if let Some(bound_jkt) = bindings.get(&family).map(|binding| binding.jkt.clone()) {
            let Some(jkt) = dpop_jkt else {
                // Связанное семейство без proof — downgrade-попытка.
                return Err(RefreshBindingError::Mismatch);
            };
            if bound_jkt != jkt {
                return Err(RefreshBindingError::Mismatch);
            }
            // Скользящее окно: привязка живёт столько же, сколько refresh-токен.
            if let Some(binding) = bindings.get_mut(&family) {
                binding.expires_at = expires_at;
            }
            return Ok(());
        }

        // Несвязанное семейство без proof — web/shell-путь, поведение прежнее.
        let Some(jkt) = dpop_jkt else {
            return Ok(());
        };
        if jkt.trim().is_empty() {
            return Err(RefreshBindingError::Mismatch);
        }

        if bindings.len() >= self.capacity {
            bindings.retain(|_, binding| binding.expires_at > now_unix);
            if bindings.len() >= self.capacity {
                return Err(RefreshBindingError::Unavailable);
            }
        }

        bindings.insert(
            family,
            Binding {
                jkt: jkt.to_string(),
                expires_at,
            },
        );
        Ok(())
    }

    /// Текущая привязка семейства (для диагностики и тестов).
    #[must_use]
    pub fn bound_jkt(&self, family: Uuid, now_unix: i64) -> Option<String> {
        let bindings = self.bindings.lock().ok()?;
        bindings
            .get(&family)
            .filter(|binding| binding.expires_at > now_unix)
            .map(|binding| binding.jkt.clone())
    }

    /// Удалить истёкшие привязки; уборка не обязательна для корректности.
    pub fn prune_expired(&self, now_unix: i64) {
        if let Ok(mut bindings) = self.bindings.lock() {
            bindings.retain(|_, binding| binding.expires_at > now_unix);
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.bindings.lock().map(|guard| guard.len()).unwrap_or(0)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn lock(&self) -> Result<MutexGuard<'_, HashMap<Uuid, Binding>>, RefreshBindingError> {
        // Отравленный mutex — неизвестное состояние привязок: принять новую
        // привязку значило бы разрешить подмену ключа, поэтому отказ.
        self.bindings
            .lock()
            .map_err(|_| RefreshBindingError::Unavailable)
    }
}

impl Default for RefreshBindingStore {
    fn default() -> Self {
        Self::new(REFRESH_BINDING_CAPACITY, REFRESH_BINDING_TTL_SECONDS)
    }
}

/// Узкий порт отзыва семейства: хранилище привязок не владеет БД, а отзыв —
/// операция БД модуля Auth.
pub trait RefreshFamilyRevoker: Send + Sync {
    fn revoke_family(&self, family: Uuid) -> BoxFuture<'_, Result<(), String>>;
}

/// Сервисный шаг ротации: проверка привязки семейства и отзыв при несовпадении.
///
/// Живёт отдельно от [`crate::application::refresh::RefreshService`], чтобы
/// security-критичная ветка (mismatch → revoke, недоступное хранилище → 503)
/// проверялась без БД: хранилище — in-memory, отзыв — узкий порт.
pub struct RefreshBindingGate {
    store: Arc<RefreshBindingStore>,
    revoker: Arc<dyn RefreshFamilyRevoker>,
}

impl RefreshBindingGate {
    #[must_use]
    pub fn new(store: Arc<RefreshBindingStore>, revoker: Arc<dyn RefreshFamilyRevoker>) -> Self {
        Self { store, revoker }
    }

    /// `Ok(())` — привязка подтверждена (или семейство не связано и proof не требуется).
    /// `Err(Mismatch)` — предъявлен другой/отсутствующий proof: семейство отозвано,
    /// ротации нет (`token_lifecycle.md` §3: «reuse → revoke family»).
    /// `Err(Unavailable)` — хранилище привязок недоступно: fail closed, без отзыва.
    pub async fn check(
        &self,
        family: Uuid,
        dpop_jkt: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<(), RefreshBindingError> {
        match self
            .store
            .verify_or_bind(family, dpop_jkt, now.unix_timestamp())
        {
            Ok(()) => Ok(()),
            Err(RefreshBindingError::Mismatch) => {
                tracing::warn!(
                    target: "flora_auth::refresh_outcome",
                    metric = "refresh_dpop_binding_mismatch",
                    outcome = "dpop_binding_mismatch",
                    status = 401_u16,
                    counter_delta = 1_u64,
                    "auth refresh outcome"
                );
                match self.revoker.revoke_family(family).await {
                    Ok(()) => tracing::warn!(
                        target: "flora_auth::refresh_outcome",
                        metric = "refresh_family_revoked",
                        outcome = "dpop_binding_mismatch",
                        status = 401_u16,
                        counter_delta = 1_u64,
                        "auth refresh outcome"
                    ),
                    Err(error) => tracing::error!(
                        target: "flora_auth::refresh_outcome",
                        metric = "refresh_family_revoke_failed",
                        "revoke failed: {error}"
                    ),
                }
                Err(RefreshBindingError::Mismatch)
            }
            Err(RefreshBindingError::Unavailable) => {
                tracing::warn!(
                    target: "flora_auth::refresh_outcome",
                    metric = "refresh_dpop_binding_unavailable",
                    outcome = "dpop_binding_unavailable",
                    status = 503_u16,
                    counter_delta = 1_u64,
                    "auth refresh outcome"
                );
                Err(RefreshBindingError::Unavailable)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;
    const JKT_A: &str = "dibnthRjK92LVF9ALI7pjjahH2Xf-jkQ0SWk-N79vRA";
    const JKT_B: &str = "cn-I_WNMClehiVp51i_0VpOENW1upEerA8sEam5hn-s";

    fn options_with_refresh_days(days: i64) -> JwtOptions {
        JwtOptions {
            issuer: "Flora.Auth".into(),
            audience: "Flora.Ecosystem".into(),
            secret: "unit-test-secret-0123456789-0123456789".into(),
            access_token_minutes: 15,
            refresh_token_days: days,
        }
    }

    #[test]
    fn first_proof_binds_and_the_same_key_keeps_rotating() {
        let store = RefreshBindingStore::default();
        let family = Uuid::now_v7();
        assert_eq!(store.verify_or_bind(family, Some(JKT_A), NOW), Ok(()));
        assert_eq!(store.bound_jkt(family, NOW).as_deref(), Some(JKT_A));
        assert_eq!(store.verify_or_bind(family, Some(JKT_A), NOW + 60), Ok(()));
    }

    #[test]
    fn unbound_family_without_proof_keeps_the_web_path() {
        let store = RefreshBindingStore::default();
        let family = Uuid::now_v7();
        assert_eq!(store.verify_or_bind(family, None, NOW), Ok(()));
        assert_eq!(store.bound_jkt(family, NOW), None);
        assert!(store.is_empty());
    }

    #[test]
    fn bound_family_without_proof_is_rejected() {
        let store = RefreshBindingStore::default();
        let family = Uuid::now_v7();
        assert_eq!(store.verify_or_bind(family, Some(JKT_A), NOW), Ok(()));
        assert_eq!(
            store.verify_or_bind(family, None, NOW + 1),
            Err(RefreshBindingError::Mismatch),
            "связанное семейство нельзя развязать отсутствием proof"
        );
        assert_eq!(store.bound_jkt(family, NOW + 1).as_deref(), Some(JKT_A));
    }

    #[test]
    fn another_device_key_is_rejected_without_rebinding() {
        let store = RefreshBindingStore::default();
        let family = Uuid::now_v7();
        assert_eq!(store.verify_or_bind(family, Some(JKT_A), NOW), Ok(()));
        assert_eq!(
            store.verify_or_bind(family, Some(JKT_B), NOW + 1),
            Err(RefreshBindingError::Mismatch)
        );
        // Привязка не переписывается отказом.
        assert_eq!(store.bound_jkt(family, NOW + 1).as_deref(), Some(JKT_A));
    }

    #[test]
    fn families_are_isolated() {
        let store = RefreshBindingStore::default();
        let first = Uuid::now_v7();
        let second = Uuid::now_v7();
        assert_eq!(store.verify_or_bind(first, Some(JKT_A), NOW), Ok(()));
        assert_eq!(store.verify_or_bind(second, Some(JKT_B), NOW), Ok(()));
        assert_eq!(store.bound_jkt(first, NOW).as_deref(), Some(JKT_A));
        assert_eq!(store.bound_jkt(second, NOW).as_deref(), Some(JKT_B));
    }

    #[test]
    fn matching_proof_slides_the_expiry() {
        let store = RefreshBindingStore::new(8, 60);
        let family = Uuid::now_v7();
        assert_eq!(store.verify_or_bind(family, Some(JKT_A), NOW), Ok(()));

        // Совпадение прямо перед истечением продлевает привязку.
        let sliding = NOW + 59;
        assert_eq!(store.verify_or_bind(family, Some(JKT_A), sliding), Ok(()));

        // Исходный срок вышел, но продлённый — нет: ключ подмены всё ещё отвергается.
        let after_original = NOW + 61;
        assert_eq!(
            store.verify_or_bind(family, Some(JKT_B), after_original),
            Err(RefreshBindingError::Mismatch),
            "скользящее окно не должно терять привязку в середине долгой сессии"
        );
        assert_eq!(
            store.verify_or_bind(family, Some(JKT_A), sliding + 59),
            Ok(())
        );
    }

    #[test]
    fn expired_binding_allows_a_fresh_bind_for_an_inactive_family() {
        let store = RefreshBindingStore::new(8, 60);
        let family = Uuid::now_v7();
        assert_eq!(store.verify_or_bind(family, Some(JKT_A), NOW), Ok(()));
        // Без ротаций привязка истекает вместе с TTL — семейство связывается заново.
        let later = NOW + 61;
        assert_eq!(store.verify_or_bind(family, Some(JKT_B), later), Ok(()));
        assert_eq!(store.bound_jkt(family, later).as_deref(), Some(JKT_B));
    }

    #[test]
    fn blank_jkt_is_rejected() {
        let store = RefreshBindingStore::default();
        assert_eq!(
            store.verify_or_bind(Uuid::now_v7(), Some("  "), NOW),
            Err(RefreshBindingError::Mismatch)
        );
        assert!(store.is_empty());
    }

    #[test]
    fn full_store_of_live_bindings_fails_closed() {
        let store = RefreshBindingStore::new(1, 60);
        assert_eq!(
            store.verify_or_bind(Uuid::now_v7(), Some(JKT_A), NOW),
            Ok(())
        );
        assert_eq!(
            store.verify_or_bind(Uuid::now_v7(), Some(JKT_B), NOW),
            Err(RefreshBindingError::Unavailable)
        );
    }

    #[test]
    fn expired_bindings_are_reclaimed_before_failing_closed() {
        let store = RefreshBindingStore::new(1, 60);
        assert_eq!(
            store.verify_or_bind(Uuid::now_v7(), Some(JKT_A), NOW),
            Ok(())
        );
        assert_eq!(
            store.verify_or_bind(Uuid::now_v7(), Some(JKT_B), NOW + 61),
            Ok(())
        );
    }

    #[test]
    fn prune_removes_only_expired_bindings() {
        let store = RefreshBindingStore::new(8, 60);
        let family = Uuid::now_v7();
        assert_eq!(store.verify_or_bind(family, Some(JKT_A), NOW), Ok(()));
        store.prune_expired(NOW + 61);
        assert!(store.is_empty());
    }

    #[test]
    fn ttl_follows_the_configured_refresh_lifetime() {
        assert_eq!(
            binding_ttl_seconds(&options_with_refresh_days(7)),
            7 * 24 * 60 * 60
        );
        assert_eq!(
            binding_ttl_seconds(&options_with_refresh_days(30)),
            30 * 24 * 60 * 60
        );
        // Нижняя граница: нулевой/отрицательный срок не делает привязку мгновенной.
        assert_eq!(
            binding_ttl_seconds(&options_with_refresh_days(0)),
            24 * 60 * 60
        );
    }
}
