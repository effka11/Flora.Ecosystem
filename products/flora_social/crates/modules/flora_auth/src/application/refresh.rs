use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use flora_users_contracts::UserProfileReadQueries;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::application::refresh_binding::{
    RefreshBindingError, RefreshBindingGate, RefreshFamilyRevoker,
};
use crate::application::replay_grant::{ReplayGrantV1, replay_aad};
use crate::domain::refresh_machine::REFRESH_GRACE_SECONDS;
use crate::http::{LoginResponse, format_utc};
use crate::infrastructure::auth_key_ring::AuthKeyRing;
use crate::infrastructure::jwt::{
    AccessTokenClaims, JwtOptions, dpop_token_type, issue_access_token_with_cnf,
};
use crate::infrastructure::repo::{AuthRepo, PreparedGrant, RefreshOutcome};
use crate::infrastructure::tokens::{
    generate_jwt_id, generate_refresh_token, hash_refresh_token, refresh_token_session_id,
};

const REPLAY_GRANT_VERSION: i32 = 1;
const INVALID_REFRESH: &str = "Invalid or expired refresh token.";
/// Привязка refresh-семейства недоступна (переполнение/fail closed) — 503: ротации нет,
/// клиент повторяет запрос.
pub(crate) const REFRESH_BINDING_UNAVAILABLE: &str = "Refresh temporarily unavailable, retry.";
/// Префикс конфигурации replay-кольца.
const REPLAY_KEY_RING_PREFIX: &str = "Auth:ReplayKeyRing";

#[derive(Debug)]
pub enum RefreshError {
    BadRequest(&'static str),
    Unauthorized(&'static str),
    Internal(String),
    /// Инстанс в drain-режиме (rollback): новая ротация недоступна, повторите
    /// запрос. Маппится в HTTP 503 (retryable). Replay в grace сюда не попадает.
    ServiceUnavailable(&'static str),
    /// Предъявленный DPoP `jkt` не совпадает с привязкой refresh-семейства
    /// (P7-1). Ротации нет; маппится в 401 со стабильным machine-кодом.
    DpopBindingMismatch,
}

/// Отображение отказа привязки в ошибку refresh-сервиса.
///
/// `Mismatch` → 401 (`auth.dpop.refresh_binding_mismatch`); `Unavailable` → 503
/// (retryable, отзыва нет). Семейство при `Mismatch` уже отозвано гейтом.
fn binding_failure(error: RefreshBindingError) -> RefreshError {
    match error {
        RefreshBindingError::Mismatch => RefreshError::DpopBindingMismatch,
        RefreshBindingError::Unavailable => {
            RefreshError::ServiceUnavailable(REFRESH_BINDING_UNAVAILABLE)
        }
    }
}

/// Отзыв refresh-семейства силами модуля Auth (порт [`RefreshFamilyRevoker`]).
impl RefreshFamilyRevoker for AuthRepo {
    fn revoke_family(
        &self,
        family: Uuid,
    ) -> flora_auth_contracts::BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            self.revoke_session_by_id(family)
                .await
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
    }
}

/// Конфигурация retry-safe replay-протокола (plan §2). `None` в сервисе →
/// legacy-ротация (revoke on reuse). Grace фиксирован (`G=60s`).
#[derive(Clone)]
pub struct ReplayConfig {
    key_ring: Arc<AuthKeyRing>,
    grace_seconds: i64,
    /// Drain-переключатель (rollback, plan §3). Общий на инстанс: в drain новые
    /// ротации отдают 503, replay в grace продолжает обслуживаться.
    drain: Arc<AtomicBool>,
}

impl ReplayConfig {
    pub fn new(key_ring: Arc<AuthKeyRing>) -> Self {
        Self {
            key_ring,
            grace_seconds: REFRESH_GRACE_SECONDS,
            drain: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Собрать из конфигурации. `Ok(None)` — протокол выключен (feature off и
    /// `Auth:RetrySafeRefresh` не true). `Err` — включён, но key ring не задан/битый
    /// (startup fail-fast). `Jwt:Secret` для этого не используется.
    ///
    /// `Auth:RefreshDrain=true` поднимает инстанс сразу в drain-режиме (rollback):
    /// retry-safe binary остаётся, но новые ротации возвращают 503.
    pub fn from_config(cfg: &flora_shared::config::FloraConfig) -> Result<Option<Self>, String> {
        let default_on = cfg!(feature = "retry-safe-refresh");
        let enabled = cfg.get_bool("Auth:RetrySafeRefresh").unwrap_or(default_on);
        if !enabled {
            return Ok(None);
        }
        let ring = AuthKeyRing::from_config(cfg, REPLAY_KEY_RING_PREFIX)
            .map_err(|e| e.with_prefix(REPLAY_KEY_RING_PREFIX))?
            .ok_or_else(|| {
                "retry-safe refresh включён, но Auth:ReplayKeyRing не задан (startup fail-fast)"
                    .to_string()
            })?;
        let config = Self::new(Arc::new(ring));
        if cfg.get_bool("Auth:RefreshDrain") == Some(true) {
            config.set_drain(true);
        }
        Ok(Some(config))
    }

    /// Переключить drain-режим (config-driven на старте или админ-сигнал в рантайме).
    pub fn set_drain(&self, draining: bool) {
        self.drain.store(draining, Ordering::SeqCst);
    }

    /// Дренируется ли инстанс сейчас.
    pub fn is_draining(&self) -> bool {
        self.drain.load(Ordering::SeqCst)
    }
}

pub struct RefreshService {
    repo: Arc<AuthRepo>,
    jwt: JwtOptions,
    profiles: Arc<dyn UserProfileReadQueries>,
    replay: Option<ReplayConfig>,
    /// Привязка refresh-семейства к `jkt` (P7-1): проверка + отзыв при несовпадении.
    binding: Arc<RefreshBindingGate>,
}

impl RefreshService {
    /// Конструктор с retry-safe replay-протоколом (feature-gated на уровне compose).
    ///
    /// `binding` — общий с выдачей (login/register) гейт привязки: стор создаётся
    /// один раз в композиции, чтобы привязка, поставленная при выпуске, действовала
    /// на ротации.
    pub fn with_replay(
        repo: Arc<AuthRepo>,
        jwt: JwtOptions,
        profiles: Arc<dyn UserProfileReadQueries>,
        replay: Option<ReplayConfig>,
        binding: Arc<RefreshBindingGate>,
    ) -> Self {
        Self {
            repo,
            jwt,
            profiles,
            replay,
            binding,
        }
    }

    /// Ротация с проверкой привязки refresh-семейства к `jkt` — единственный
    /// вход refresh-сервиса (HTTP-слой вызывает только его).
    ///
    /// `dpop_jkt` — `Some` только когда native listener уже проверил proof и положил
    /// `VerifiedDpopJkt` в extensions. `None` — shell/web-путь и pre-gate native:
    /// связанное семейство получит отказ, несвязанное — прежнее поведение.
    pub async fn refresh_with_dpop(
        &self,
        refresh_token: &str,
        dpop_jkt: Option<&str>,
    ) -> Result<LoginResponse, RefreshError> {
        match &self.replay {
            Some(config) => {
                self.refresh_replay_safe(refresh_token, dpop_jkt, config)
                    .await
            }
            None => self.refresh_legacy(refresh_token, dpop_jkt).await,
        }
    }

    /// Проверить привязку семейства до любой ротации; mismatch отзывает семейство.
    async fn verify_refresh_binding(
        &self,
        family: Uuid,
        dpop_jkt: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<(), RefreshError> {
        self.binding
            .check(family, dpop_jkt, now)
            .await
            .map_err(binding_failure)
    }

    /// Прежняя одноразовая ротация: повтор потраченного токена отзывает сессию.
    async fn refresh_legacy(
        &self,
        refresh_token: &str,
        dpop_jkt: Option<&str>,
    ) -> Result<LoginResponse, RefreshError> {
        let token = refresh_token.trim();
        if token.is_empty() {
            return Err(RefreshError::BadRequest("Refresh token is required."));
        }

        let now = OffsetDateTime::now_utc();
        let session = self
            .repo
            .find_active_session_by_refresh(token, now)
            .await
            .map_err(|e| RefreshError::Internal(e.to_string()))?;
        let Some(session) = session else {
            if let Some(session_id) = refresh_token_session_id(token, self.jwt.secret.as_bytes()) {
                self.repo
                    .revoke_session_by_id(session_id)
                    .await
                    .map_err(|e| RefreshError::Internal(e.to_string()))?;
                tracing::warn!(
                    target: "flora_auth::refresh_outcome",
                    metric = "refresh_reuse_revoked",
                    outcome = "reused",
                    protocol = "legacy",
                    status = 401_u16,
                    counter_delta = 1_u64,
                    "auth refresh outcome"
                );
            } else {
                tracing::info!(
                    target: "flora_auth::refresh_outcome",
                    metric = "refresh_error",
                    outcome = "invalid",
                    protocol = "legacy",
                    status = 401_u16,
                    counter_delta = 1_u64,
                    "auth refresh outcome"
                );
            }
            return Err(RefreshError::Unauthorized(INVALID_REFRESH));
        };

        // Привязка семейства к ключу устройства проверяется до выпуска новой пары
        // и до чтения профильных данных: отказ не тратит ни работу, ни ротацию.
        self.verify_refresh_binding(session.session_id, dpop_jkt, now)
            .await?;

        let identity = self
            .repo
            .get_account_identity(session.user_uuid)
            .await
            .map_err(|e| RefreshError::Internal(e.to_string()))?;

        // Паритет C#: Phone ?? Email ?? Username ?? ""
        let identifier = identity
            .phone
            .filter(|s| !s.is_empty())
            .or(identity.email.filter(|s| !s.is_empty()))
            .or(identity.username.filter(|s| !s.is_empty()))
            .unwrap_or_default();

        let new_jwt_id = generate_jwt_id();
        let new_refresh = generate_refresh_token(session.session_id, self.jwt.secret.as_bytes());
        let refresh_expires = now + Duration::days(self.jwt.refresh_token_days);
        let access_expires = now + Duration::minutes(self.jwt.access_token_minutes);
        let new_rotation = session.rotation_id.saturating_add(1);

        let rotated = self
            .repo
            .rotate_session(
                session.session_id,
                token,
                session.rotation_id,
                &new_jwt_id,
                &new_refresh,
                refresh_expires,
                now,
                new_rotation,
            )
            .await
            .map_err(|e| RefreshError::Internal(e.to_string()))?;
        if !rotated {
            self.repo
                .revoke_session_by_id(session.session_id)
                .await
                .map_err(|e| RefreshError::Internal(e.to_string()))?;
            tracing::warn!(
                target: "flora_auth::refresh_outcome",
                metric = "refresh_reuse_revoked",
                outcome = "rotation_conflict",
                protocol = "legacy",
                status = 401_u16,
                counter_delta = 1_u64,
                "auth refresh outcome"
            );
            return Err(RefreshError::Unauthorized(INVALID_REFRESH));
        }

        let access_token = issue_access_token_with_cnf(
            &self.jwt,
            &AccessTokenClaims {
                sub: session.user_uuid.to_string(),
                email: identifier,
                jti: new_jwt_id,
                expires_at: access_expires.unix_timestamp(),
            },
            dpop_jkt,
        );

        let requires_profile = self
            .profiles
            .requires_profile_completion(session.user_uuid)
            .await
            .map_err(RefreshError::Internal)?;

        let response = LoginResponse {
            access_token,
            refresh_token: new_refresh,
            expires_at: format_utc(access_expires),
            token_type: dpop_token_type(dpop_jkt.is_some()).into(),
            requires_profile_completion: requires_profile,
        };
        tracing::info!(
            target: "flora_auth::refresh_outcome",
            metric = "refresh_rotated",
            outcome = "rotated",
            protocol = "legacy",
            counter_delta = 1_u64,
            "auth refresh outcome"
        );
        Ok(response)
    }

    /// Retry-safe транзакционная ротация с grace-барьером (plan §2). Внешний
    /// profile-порт вызывается ДО транзакции; сам row lock держит только Auth DB.
    async fn refresh_replay_safe(
        &self,
        refresh_token: &str,
        dpop_jkt: Option<&str>,
        config: &ReplayConfig,
    ) -> Result<LoginResponse, RefreshError> {
        let token = refresh_token.trim();
        if token.is_empty() {
            return Err(RefreshError::BadRequest("Refresh token is required."));
        }

        let now = OffsetDateTime::now_utc();

        // 1. Разрешить session_id. Крипто-привязанный (HMAC family) токен даёт
        //    session_id напрямую; иначе legacy-fallback по hash активной сессии.
        let (session_id, bound) = match refresh_token_session_id(token, self.jwt.secret.as_bytes())
        {
            Some(session_id) => (session_id, true),
            None => {
                match self
                    .repo
                    .find_session_id_by_refresh(token, now)
                    .await
                    .map_err(|e| RefreshError::Internal(e.to_string()))?
                {
                    Some(session_id) => (session_id, false),
                    None => {
                        tracing::info!(
                            target: "flora_auth::refresh_outcome",
                            metric = "refresh_error",
                            outcome = "invalid",
                            protocol = "retry_safe",
                            status = 401_u16,
                            counter_delta = 1_u64,
                            "auth refresh outcome"
                        );
                        return Err(RefreshError::Unauthorized(INVALID_REFRESH));
                    }
                }
            }
        };

        // 2. Prefetch (без row lock): ядро сессии + профильные данные для payload.
        let Some(core) = self
            .repo
            .find_refresh_session_by_id(session_id)
            .await
            .map_err(|e| RefreshError::Internal(e.to_string()))?
        else {
            tracing::info!(
                target: "flora_auth::refresh_outcome",
                metric = "refresh_error",
                outcome = "invalid",
                protocol = "retry_safe",
                status = 401_u16,
                counter_delta = 1_u64,
                "auth refresh outcome"
            );
            return Err(RefreshError::Unauthorized(INVALID_REFRESH));
        };
        let user_uuid = core.user_uuid;

        // Привязка семейства к ключу устройства проверяется до сборки новой пары и
        // до транзакции: отказ не оставляет потраченной ротации.
        self.verify_refresh_binding(session_id, dpop_jkt, now)
            .await?;

        let identity = self
            .repo
            .get_account_identity(user_uuid)
            .await
            .map_err(|e| RefreshError::Internal(e.to_string()))?;
        let identifier = identity
            .phone
            .filter(|s| !s.is_empty())
            .or(identity.email.filter(|s| !s.is_empty()))
            .or(identity.username.filter(|s| !s.is_empty()))
            .unwrap_or_default();

        // Внешний порт под row lock не вызывается: profile failure → 5xx до транзакции.
        let requires_profile = self
            .profiles
            .requires_profile_completion(user_uuid)
            .await
            .map_err(RefreshError::Internal)?;

        // 3. Собрать прогнозный R2 (используется только при Rotate).
        let new_jwt_id = generate_jwt_id();
        let new_refresh = generate_refresh_token(session_id, self.jwt.secret.as_bytes());
        let refresh_expires = now + Duration::days(self.jwt.refresh_token_days);
        let access_expires = now + Duration::minutes(self.jwt.access_token_minutes);
        let new_rotation = core.rotation_id.saturating_add(1);
        let access_token = issue_access_token_with_cnf(
            &self.jwt,
            &AccessTokenClaims {
                sub: user_uuid.to_string(),
                email: identifier,
                jti: new_jwt_id.clone(),
                expires_at: access_expires.unix_timestamp(),
            },
            dpop_jkt,
        );
        let response = LoginResponse {
            access_token,
            refresh_token: new_refresh.clone(),
            expires_at: format_utc(access_expires),
            token_type: dpop_token_type(dpop_jkt.is_some()).into(),
            requires_profile_completion: requires_profile,
        };

        // 4. Зашифровать grant новым Auth key ring'ом (не Jwt:Secret).
        let presented_hash = hash_refresh_token(token);
        let new_refresh_hash = hash_refresh_token(&new_refresh);
        let aad = replay_aad(
            session_id,
            new_rotation,
            &presented_hash,
            &new_refresh_hash,
            refresh_expires,
        );
        let sealed = config
            .key_ring
            .seal(&aad, &ReplayGrantV1::from_response(&response).encode());
        let prepared = PreparedGrant {
            expected_rotation_id: core.rotation_id,
            new_rotation_id: new_rotation,
            new_jwt_id,
            new_refresh_hash,
            refresh_expires_at: refresh_expires,
            spent_hash: presented_hash.clone(),
            key_id: sealed.key_id,
            nonce: sealed.nonce,
            ciphertext: sealed.ciphertext,
            version: REPLAY_GRANT_VERSION,
        };

        // 5. Одна Auth DB транзакция. Commit ambiguity → Internal (transient 5xx),
        //    retry R1 восстановит R2 через replay-строку.
        let outcome = self
            .repo
            .rotate_or_replay(
                session_id,
                token,
                &presented_hash,
                bound,
                &prepared,
                config.grace_seconds,
                config.is_draining(),
            )
            .await
            .map_err(|e| RefreshError::Internal(e.to_string()))?;

        match outcome {
            RefreshOutcome::Rotated { .. } => {
                tracing::info!(
                    target: "flora_auth::refresh_outcome",
                    metric = "refresh_rotated",
                    outcome = "rotated",
                    protocol = "retry_safe",
                    counter_delta = 1_u64,
                    "auth refresh outcome"
                );
                Ok(response)
            }
            RefreshOutcome::Replayed(stored) => {
                // Recover AAD из полей строки и расшифровать. Любая ошибка —
                // transient 5xx (corruption/decrypt), никогда ложный revoke.
                let aad = replay_aad(
                    stored.session_id,
                    stored.replacement_rotation_id,
                    &stored.spent_hash,
                    &stored.replacement_hash,
                    stored.refresh_expires_at,
                );
                let plaintext = config
                    .key_ring
                    .open(&stored.key_id, &stored.nonce, &aad, &stored.ciphertext)
                    .map_err(|e| RefreshError::Internal(e.to_string()))?;
                let grant = ReplayGrantV1::decode(&plaintext)
                    .map_err(|_| RefreshError::Internal("replay grant decode failed".into()))?;
                tracing::info!(
                    target: "flora_auth::refresh_outcome",
                    metric = "refresh_replayed",
                    outcome = "replayed",
                    protocol = "retry_safe",
                    counter_delta = 1_u64,
                    "auth refresh outcome"
                );
                Ok(grant.into_response())
            }
            RefreshOutcome::ReusedOutsideGrace => {
                tracing::warn!(
                    target: "flora_auth::refresh_outcome",
                    metric = "refresh_reuse_revoked",
                    outcome = "reused_outside_grace",
                    protocol = "retry_safe",
                    status = 401_u16,
                    counter_delta = 1_u64,
                    "auth refresh outcome"
                );
                Err(RefreshError::Unauthorized(INVALID_REFRESH))
            }
            RefreshOutcome::Invalid => {
                tracing::info!(
                    target: "flora_auth::refresh_outcome",
                    metric = "refresh_error",
                    outcome = "invalid",
                    protocol = "retry_safe",
                    status = 401_u16,
                    counter_delta = 1_u64,
                    "auth refresh outcome"
                );
                Err(RefreshError::Unauthorized(INVALID_REFRESH))
            }
            RefreshOutcome::Draining => {
                tracing::info!(
                    target: "flora_auth::refresh_outcome",
                    metric = "refresh_draining",
                    outcome = "draining",
                    protocol = "retry_safe",
                    status = 503_u16,
                    counter_delta = 1_u64,
                    "auth refresh outcome"
                );
                Err(RefreshError::ServiceUnavailable(
                    "Refresh temporarily unavailable, retry.",
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use flora_shared::config::FloraConfig;

    use crate::application::refresh_binding::{
        RefreshBindingGate, RefreshBindingStore, RefreshFamilyRevoker,
    };

    const JKT_A: &str = "dibnthRjK92LVF9ALI7pjjahH2Xf-jkQ0SWk-N79vRA";
    const JKT_B: &str = "cn-I_WNMClehiVp51i_0VpOENW1upEerA8sEam5hn-s";

    /// Записывает отозванные семейства вместо чтения БД.
    #[derive(Default)]
    struct RecordingRevoker {
        revoked: std::sync::Mutex<Vec<Uuid>>,
    }

    impl RecordingRevoker {
        fn revoked(&self) -> Vec<Uuid> {
            self.revoked.lock().expect("revoked").clone()
        }
    }

    impl RefreshFamilyRevoker for RecordingRevoker {
        fn revoke_family(
            &self,
            family: Uuid,
        ) -> flora_auth_contracts::BoxFuture<'_, Result<(), String>> {
            Box::pin(async move {
                self.revoked.lock().expect("revoked").push(family);
                Ok(())
            })
        }
    }

    fn gate(store: RefreshBindingStore, revoker: Arc<RecordingRevoker>) -> RefreshBindingGate {
        RefreshBindingGate::new(Arc::new(store), revoker)
    }

    /// Связанное семейство + refresh без proof: жёсткий отказ и отзыв семейства
    /// (`token_lifecycle.md` §3: «reuse → revoke family»).
    #[tokio::test]
    async fn bound_family_without_proof_is_rejected_and_revoked() {
        let store = RefreshBindingStore::new(8, 60);
        let family = Uuid::now_v7();
        assert_eq!(store.verify_or_bind(family, Some(JKT_A), 0), Ok(()));

        let revoker = Arc::new(RecordingRevoker::default());
        let gate = gate(store, revoker.clone());
        let now = OffsetDateTime::from_unix_timestamp(1).expect("time");
        assert_eq!(
            gate.check(family, None, now).await,
            Err(RefreshBindingError::Mismatch)
        );
        assert_eq!(revoker.revoked(), vec![family]);
        assert!(matches!(
            binding_failure(RefreshBindingError::Mismatch),
            RefreshError::DpopBindingMismatch
        ));
    }

    #[tokio::test]
    async fn bound_family_with_a_foreign_key_is_rejected_and_revoked() {
        let store = RefreshBindingStore::new(8, 60);
        let family = Uuid::now_v7();
        assert_eq!(store.verify_or_bind(family, Some(JKT_A), 0), Ok(()));

        let revoker = Arc::new(RecordingRevoker::default());
        let gate = gate(store, revoker.clone());
        let now = OffsetDateTime::from_unix_timestamp(1).expect("time");
        assert_eq!(
            gate.check(family, Some(JKT_B), now).await,
            Err(RefreshBindingError::Mismatch)
        );
        assert_eq!(revoker.revoked(), vec![family]);
    }

    #[tokio::test]
    async fn matching_proof_keeps_the_family_and_does_not_revoke() {
        let store = RefreshBindingStore::new(8, 60);
        let family = Uuid::now_v7();
        assert_eq!(store.verify_or_bind(family, Some(JKT_A), 0), Ok(()));

        let revoker = Arc::new(RecordingRevoker::default());
        let gate = gate(store, revoker.clone());
        let now = OffsetDateTime::from_unix_timestamp(1).expect("time");
        assert_eq!(gate.check(family, Some(JKT_A), now).await, Ok(()));
        assert!(revoker.revoked().is_empty());
    }

    #[tokio::test]
    async fn unavailable_binding_store_maps_to_503_without_revoking() {
        // Нулевая ёмкость — непригодное хранилище: fail closed, отзыва нет.
        let revoker = Arc::new(RecordingRevoker::default());
        let gate = gate(RefreshBindingStore::new(0, 60), revoker.clone());
        let now = OffsetDateTime::from_unix_timestamp(1).expect("time");
        assert_eq!(
            gate.check(Uuid::now_v7(), Some(JKT_A), now).await,
            Err(RefreshBindingError::Unavailable)
        );
        assert!(revoker.revoked().is_empty());
        assert!(matches!(
            binding_failure(RefreshBindingError::Unavailable),
            RefreshError::ServiceUnavailable(_)
        ));
    }

    fn key_b64() -> String {
        STANDARD.encode([5_u8; 32])
    }

    /// Выключено по умолчанию (feature off, флаг не задан) ⇒ None ⇒ legacy.
    #[cfg(not(feature = "retry-safe-refresh"))]
    #[test]
    fn from_config_disabled_selects_legacy() {
        let cfg = FloraConfig::from_layers("Production", &[], &[]);
        assert!(ReplayConfig::from_config(&cfg).unwrap().is_none());
    }

    /// Явный `Auth:RetrySafeRefresh=false` всегда даёт legacy, даже с feature on.
    #[test]
    fn from_config_explicit_false_selects_legacy() {
        let cfg = FloraConfig::from_layers(
            "Production",
            &[serde_json::json!({ "Auth": { "RetrySafeRefresh": false } })],
            &[],
        );
        assert!(ReplayConfig::from_config(&cfg).unwrap().is_none());
    }

    /// Включён, но key ring не задан ⇒ startup fail-fast (Err), не тихий legacy.
    #[test]
    fn from_config_enabled_without_keys_fails_fast() {
        let cfg = FloraConfig::from_layers(
            "Production",
            &[serde_json::json!({ "Auth": { "RetrySafeRefresh": true } })],
            &[],
        );
        assert!(ReplayConfig::from_config(&cfg).is_err());
    }

    /// Включён + валидный key ring ⇒ Some ⇒ retry-safe (drain выключен).
    #[test]
    fn from_config_enabled_with_keys_selects_replay() {
        let cfg = FloraConfig::from_layers(
            "Production",
            &[serde_json::json!({
                "Auth": {
                    "RetrySafeRefresh": true,
                    "ReplayKeyRing": {
                        "ActiveKeyId": "k1",
                        "KeyIds": ["k1"],
                        "Key": { "k1": key_b64() }
                    }
                }
            })],
            &[],
        );
        let config = ReplayConfig::from_config(&cfg).unwrap().expect("Some");
        assert!(!config.is_draining(), "по умолчанию не дренируется");
    }

    /// `Auth:RefreshDrain=true` поднимает инстанс сразу в drain-режиме.
    #[test]
    fn from_config_drain_flag_starts_draining() {
        let cfg = FloraConfig::from_layers(
            "Production",
            &[serde_json::json!({
                "Auth": {
                    "RetrySafeRefresh": true,
                    "RefreshDrain": true,
                    "ReplayKeyRing": {
                        "ActiveKeyId": "k1",
                        "KeyIds": ["k1"],
                        "Key": { "k1": key_b64() }
                    }
                }
            })],
            &[],
        );
        let config = ReplayConfig::from_config(&cfg).unwrap().expect("Some");
        assert!(config.is_draining(), "config-driven drain на старте");
    }

    /// Runtime-переключатель drain (админ-сигнал).
    #[test]
    fn set_drain_toggles_at_runtime() {
        let mut keys = std::collections::HashMap::new();
        keys.insert("k1".to_string(), [1_u8; 32]);
        let config = ReplayConfig::new(Arc::new(AuthKeyRing::new("k1", keys).unwrap()));
        assert!(!config.is_draining());
        config.set_drain(true);
        assert!(config.is_draining());
        config.set_drain(false);
        assert!(!config.is_draining());
    }
}
