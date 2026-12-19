//! PostgreSQL integration для TOTP at-rest (`auth-totp-plaintext`, план §4).
//!
//! Env-gated: требует живой `flora_core` со stub-таблицей `user_accounts`
//! (`scripts/sql/ci_auth_refresh_legacy_schema.sql`). Тесты работают на уровне
//! репозитория и сервисов — без HTTP.
//!
//! Запуск (PowerShell):
//! ```powershell
//! $env:FLORA_AUTH_TOTP_PG = "1"
//! # строка подключения (формат Npgsql) — по умолчанию backend/appsettings.
//! # $env:FLORA_AUTH_TOTP_PG_URL = "Host=localhost;Database=flora_core;Username=...;Password=..."
//! cargo test -p flora-auth --test totp_reseal_pg -- --nocapture --test-threads=1
//! ```
//!
//! **Внимание:** цикл воркера запечатывает ВСЕ legacy plaintext-строки в целевой
//! БД — это его штатное поведение. Поэтому тесты рассчитаны на disposable БД
//! (CI-stub) и дополнительно пропускаются, если в базе есть чужие plaintext-строки
//! (иначе прогон на dev-БД сломал бы 2FA живых аккаунтов).
//!
//! Без `FLORA_AUTH_TOTP_PG=1` все тесты выходят как no-op (skip).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use flora_auth::application::login::{LoginError, LoginService, SessionHints};
use flora_auth::application::refresh_binding::RefreshBindingStore;
use flora_auth::application::register::{RegisterService, RegisterVerifyError};
use flora_auth::application::security::{SecurityMutationError, SecurityService};
use flora_auth::application::totp_reseal::{ResealStats, TotpResealConfig, run_cycle};
use flora_auth::infrastructure::auth_key_ring::AuthKeyRing;
use flora_auth::infrastructure::jwt::JwtOptions;
use flora_auth::infrastructure::password::hash_password;
use flora_auth::infrastructure::repo::AuthRepo;
use flora_auth::infrastructure::totp::current_totp_code;
use flora_auth::infrastructure::totp_at_rest::TotpAtRest;
use flora_auth_contracts::TrustedDeviceVerifier;
use flora_shared::config::FloraConfig;
use flora_shared::npgsql::NpgsqlConnectionString;
use flora_users_contracts::{
    BoxFuture as UserBoxFuture, UserProfileProvisioner, UserProfileReadQueries,
};
use flora_verification_contracts::{
    BoxFuture, ChallengeBeginResult, ChallengeValidateResult, ChallengeValidateStatus,
    KIND_CHAT_PROTECTION_DISABLE, KIND_CHAT_PROTECTION_ENABLE, KIND_NEW_DEVICE_APPROVAL_DISABLE,
    KIND_NEW_DEVICE_APPROVAL_ENABLE, VerificationChallengePort,
};
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const KEY_LEN: usize = 32;
const PLAINTEXT_SECRET: &str = "JBSWY3DPEHPK3PXN";
const PASSWORD: &str = "totp-pg-password";

fn enabled() -> bool {
    std::env::var("FLORA_AUTH_TOTP_PG").ok().as_deref() == Some("1")
}

/// Skip-гейт DPoP-выдачи: тот же, что у соседей по файлу (`FLORA_AUTH_TOTP_PG`),
/// плюс имя из ревью (`FLORA_AUTH_REPLAY_PG`).
fn dpop_issuance_pg_enabled() -> bool {
    enabled() || std::env::var("FLORA_AUTH_REPLAY_PG").ok().as_deref() == Some("1")
}

/// Argon2id дорогой (64 MiB × 4): хэш считается один раз на процесс.
fn password_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| hash_password(PASSWORD))
}

fn at_rest(keys: &[(&str, u8)], active: &str) -> TotpAtRest {
    let keys: HashMap<String, [u8; KEY_LEN]> = keys
        .iter()
        .map(|(id, byte)| ((*id).to_string(), [*byte; KEY_LEN]))
        .collect();
    TotpAtRest::Sealed(AuthKeyRing::new(active, keys).unwrap())
}

fn config(batch_limit: i64) -> TotpResealConfig {
    TotpResealConfig {
        interval: std::time::Duration::from_secs(60),
        batch_limit,
        max_batches_per_cycle: 20,
    }
}

async fn connect() -> PgPool {
    let raw = if let Ok(url) = std::env::var("FLORA_AUTH_TOTP_PG_URL") {
        url
    } else {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        for _ in 0..5 {
            path.pop();
        }
        path.push("backend");
        let cfg = FloraConfig::load("Development", &path).expect("backend/appsettings");
        cfg.get_non_empty("ConnectionStrings:FloraDatabase")
            .expect("ConnectionStrings:FloraDatabase")
            .to_string()
    };
    let parsed = NpgsqlConnectionString::parse(&raw).expect("npgsql");
    let mut options = PgConnectOptions::new()
        .host(parsed.host.as_deref().unwrap_or("localhost"))
        .port(parsed.port.unwrap_or(5432));
    if let Some(database) = &parsed.database {
        options = options.database(database);
    }
    if let Some(username) = &parsed.username {
        options = options.username(username);
    }
    if let Some(password) = &parsed.password {
        options = options.password(password);
    }
    if let Some(search_path) = &parsed.search_path {
        options = options.options([("search_path", search_path.as_str())]);
    }
    PgPoolOptions::new()
        .max_connections(4)
        .connect_with(options)
        .await
        .expect("connect postgres")
}

/// E-mail аккаунта в тестах: `insert_account` и login-кейс пользуются одним правилом.
fn email_for(user_uuid: Uuid) -> String {
    format!("{user_uuid}@totp.test")
}

/// Аккаунт с заданным TOTP-секретом (`None` — без секрета).
/// E-mail и телефон уникальны на аккаунт: в живой схеме на них могут стоять
/// unique-индексы.
async fn insert_account(
    pool: &PgPool,
    two_factor_secret: Option<&str>,
    two_factor_enabled: bool,
) -> Uuid {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);

    let user_uuid = Uuid::now_v7();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_accounts (
            user_uuid, username, updated_at, password_hash, email, phone,
            phone_verified, status, two_factor_enabled, two_factor_secret
        ) VALUES ($1,$2,now(),$3,$4,$5,false,0,$6,$7)
        "#,
    )
    .bind(user_uuid)
    .bind(format!("totp-pg-{user_uuid}"))
    .bind(password_hash())
    .bind(email_for(user_uuid))
    .bind(format!("79{seq:09}"))
    .bind(two_factor_enabled)
    .bind(two_factor_secret)
    .execute(pool)
    .await
    .expect("insert account");
    user_uuid
}

async fn set_secret(pool: &PgPool, user_uuid: Uuid, secret: &str) {
    sqlx::query("UPDATE flora_core.user_accounts SET two_factor_secret = $2 WHERE user_uuid = $1")
        .bind(user_uuid)
        .bind(secret)
        .execute(pool)
        .await
        .expect("update secret");
}

async fn stored_secret(pool: &PgPool, user_uuid: Uuid) -> Option<String> {
    sqlx::query_scalar(
        "SELECT two_factor_secret FROM flora_core.user_accounts WHERE user_uuid = $1",
    )
    .bind(user_uuid)
    .fetch_one(pool)
    .await
    .expect("select secret")
}

async fn two_factor_enabled(pool: &PgPool, user_uuid: Uuid) -> bool {
    sqlx::query_scalar(
        "SELECT two_factor_enabled FROM flora_core.user_accounts WHERE user_uuid = $1",
    )
    .bind(user_uuid)
    .fetch_one(pool)
    .await
    .expect("select flag")
}

/// Строка lockout-счётчика: `None` — строки нет (попыток не было).
async fn login_failures(pool: &PgPool, user_uuid: Uuid) -> Option<i16> {
    sqlx::query_scalar(
        "SELECT login_failures::smallint FROM flora_core.user_security_logs WHERE user_uuid = $1",
    )
    .bind(user_uuid)
    .fetch_optional(pool)
    .await
    .expect("select login failures")
}

async fn seed_security_log(pool: &PgPool, user_uuid: Uuid) {
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_security_logs (
            user_uuid, password_updated_at, login_failures, login_locked_until, created_at, updated_at
        ) VALUES ($1, now(), 0, NULL, now(), now())
        ON CONFLICT (user_uuid) DO NOTHING
        "#,
    )
    .bind(user_uuid)
    .execute(pool)
    .await
    .expect("seed security log");
}

async fn cleanup(pool: &PgPool, users: &[Uuid]) {
    for user_uuid in users {
        let _ = sqlx::query("DELETE FROM flora_core.user_security_logs WHERE user_uuid = $1")
            .bind(user_uuid)
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM flora_core.user_accounts WHERE user_uuid = $1")
            .bind(user_uuid)
            .execute(pool)
            .await;
    }
}

/// Защита dev-БД: цикл запечатывает и ротирует секреты всей таблицы, поэтому при
/// любых чужих TOTP-строках тест не запускается.
async fn has_foreign_totp_rows(pool: &PgPool, own: &[Uuid]) -> bool {
    let count: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM flora_core.user_accounts
        WHERE two_factor_secret IS NOT NULL AND two_factor_secret <> ''
          AND NOT (user_uuid = ANY($1::uuid[]))
        "#,
    )
    .bind(own)
    .fetch_one(pool)
    .await
    .expect("count foreign totp rows");
    count > 0
}

fn assert_skipped(own: &[Uuid]) {
    eprintln!(
        "skip: в БД есть чужие TOTP-секреты (свои: {}), цикл воркера затронул бы их",
        own.len()
    );
}

struct NoProfiles;

impl UserProfileReadQueries for NoProfiles {
    fn requires_profile_completion(
        &self,
        _user_uuid: Uuid,
    ) -> UserBoxFuture<'_, Result<bool, String>> {
        Box::pin(async { Ok(false) })
    }
}

struct NoVerification;

impl VerificationChallengePort for NoVerification {
    fn begin(
        &self,
        _kind: i32,
        _target: &str,
        _subject_user_uuid: Option<Uuid>,
    ) -> BoxFuture<'_, Result<ChallengeBeginResult, String>> {
        Box::pin(async {
            Err("verification не используется в тестах 2FA".into())
        })
    }

    fn validate(
        &self,
        _token: Uuid,
        _code_plain: &str,
    ) -> BoxFuture<'_, Result<ChallengeValidateResult, String>> {
        Box::pin(async {
            Err("verification не используется в тестах 2FA".into())
        })
    }

    fn cancel(&self, _token: Uuid) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn backfill_seals_plaintext_rows_across_keyset_pages() {
    if !enabled() {
        return;
    }
    let pool = connect().await;
    let repo = AuthRepo::new(pool.clone());
    let at_rest = at_rest(&[("k1", 11)], "k1");

    let mut users = Vec::new();
    for _ in 0..5 {
        users.push(insert_account(&pool, Some(PLAINTEXT_SECRET), false).await);
    }
    if has_foreign_totp_rows(&pool, &users).await {
        assert_skipped(&users);
        cleanup(&pool, &users).await;
        return;
    }

    // batch_limit=2 при 5 строках → минимум 3 keyset-страницы.
    let stats = run_cycle(&repo, &at_rest, &config(2)).await;
    assert_eq!(stats.sealed, 5, "все страницы пройдены: {stats:?}");
    for user_uuid in &users {
        let stored = stored_secret(&pool, *user_uuid).await.unwrap_or_default();
        assert!(stored.starts_with("v1:k1:"), "строка {user_uuid}: {stored}");
        assert_eq!(at_rest.open(*user_uuid, &stored).unwrap(), PLAINTEXT_SECRET);
    }
    cleanup(&pool, &users).await;
}

#[tokio::test]
async fn cas_does_not_overwrite_changed_row() {
    if !enabled() {
        return;
    }
    let pool = connect().await;
    let repo = AuthRepo::new(pool.clone());
    let user_uuid = insert_account(&pool, Some("AAAA"), false).await;

    let stale = repo
        .compare_and_swap_two_factor_secret(user_uuid, "BBBB", "CCCC", OffsetDateTime::now_utc())
        .await
        .expect("cas stale");
    assert!(!stale, "CAS по устаревшему значению не проходит");
    assert_eq!(
        stored_secret(&pool, user_uuid).await.as_deref(),
        Some("AAAA")
    );

    let fresh = repo
        .compare_and_swap_two_factor_secret(user_uuid, "AAAA", "CCCC", OffsetDateTime::now_utc())
        .await
        .expect("cas fresh");
    assert!(fresh, "CAS по актуальному значению проходит");
    assert_eq!(
        stored_secret(&pool, user_uuid).await.as_deref(),
        Some("CCCC")
    );

    cleanup(&pool, &[user_uuid]).await;
}

#[tokio::test]
async fn repeated_cycle_is_noop() {
    if !enabled() {
        return;
    }
    let pool = connect().await;
    let repo = AuthRepo::new(pool.clone());
    let at_rest = at_rest(&[("k1", 11)], "k1");

    let mut users = Vec::new();
    for _ in 0..3 {
        users.push(insert_account(&pool, Some(PLAINTEXT_SECRET), false).await);
    }
    if has_foreign_totp_rows(&pool, &users).await {
        assert_skipped(&users);
        cleanup(&pool, &users).await;
        return;
    }

    let first = run_cycle(&repo, &at_rest, &config(2)).await;
    let second = run_cycle(&repo, &at_rest, &config(2)).await;
    cleanup(&pool, &users).await;

    assert_eq!(first.sealed, 3);
    assert_eq!(second, ResealStats::default(), "повторный прогон — no-op");
}

#[tokio::test]
async fn rotation_reseals_rows_under_active_key() {
    if !enabled() {
        return;
    }
    let pool = connect().await;
    let repo = AuthRepo::new(pool.clone());
    let old = at_rest(&[("k-old", 3)], "k-old");
    let rotated = at_rest(&[("k-old", 3), ("k-new", 4)], "k-new");

    let mut users = Vec::new();
    for _ in 0..3 {
        let user_uuid = insert_account(&pool, Some("placeholder"), true).await;
        set_secret(&pool, user_uuid, &old.seal(user_uuid, PLAINTEXT_SECRET)).await;
        users.push(user_uuid);
    }
    if has_foreign_totp_rows(&pool, &users).await {
        assert_skipped(&users);
        cleanup(&pool, &users).await;
        return;
    }

    let stats = run_cycle(&repo, &rotated, &config(2)).await;
    assert_eq!(
        stats.resealed, 3,
        "ротация переселила все строки: {stats:?}"
    );
    for user_uuid in &users {
        let stored = stored_secret(&pool, *user_uuid).await.unwrap_or_default();
        assert!(
            stored.starts_with("v1:k-new:"),
            "строка {user_uuid}: {stored}"
        );
        assert_eq!(rotated.open(*user_uuid, &stored).unwrap(), PLAINTEXT_SECRET);
    }
    cleanup(&pool, &users).await;
}

#[tokio::test]
async fn rotation_compares_key_ids_exactly_not_as_like_patterns() {
    if !enabled() {
        return;
    }
    let pool = connect().await;
    let repo = AuthRepo::new(pool.clone());
    // Активный id содержит '_' (в LIKE — wildcard на один символ), выводимый id
    // отличается только этим символом. Точное сравнение обязано их различить.
    let old = at_rest(&[("kx1", 3)], "kx1");
    let rotated = at_rest(&[("kx1", 3), ("k_1", 4)], "k_1");

    let mut users = Vec::new();
    for _ in 0..2 {
        let user_uuid = insert_account(&pool, Some("placeholder"), true).await;
        set_secret(&pool, user_uuid, &old.seal(user_uuid, PLAINTEXT_SECRET)).await;
        users.push(user_uuid);
    }
    if has_foreign_totp_rows(&pool, &users).await {
        assert_skipped(&users);
        cleanup(&pool, &users).await;
        return;
    }

    let stats = run_cycle(&repo, &rotated, &config(10)).await;
    assert_eq!(stats.resealed, 2, "wildcard не спрятал строки: {stats:?}");
    for user_uuid in &users {
        let stored = stored_secret(&pool, *user_uuid).await.unwrap_or_default();
        assert!(
            stored.starts_with("v1:k_1:"),
            "строка {user_uuid} осталась под старым id: {stored}"
        );
    }
    cleanup(&pool, &users).await;
}

#[tokio::test]
async fn setup_then_worker_then_enable_confirms_sealed_secret() {
    if !enabled() {
        return;
    }
    let pool = connect().await;
    let repo = Arc::new(AuthRepo::new(pool.clone()));
    let at_rest = Arc::new(at_rest(&[("k1", 11)], "k1"));
    let security = SecurityService::new(
        repo.clone(),
        Arc::new(NoVerification),
        at_rest.clone(),
        None,
    );
    let user_uuid = insert_account(&pool, None, false).await;
    if has_foreign_totp_rows(&pool, &[user_uuid]).await {
        assert_skipped(&[user_uuid]);
        cleanup(&pool, &[user_uuid]).await;
        return;
    }

    let setup = security
        .begin_two_factor_setup(user_uuid, PASSWORD)
        .await
        .expect("begin two factor setup");
    let stored_after_setup = stored_secret(&pool, user_uuid).await.unwrap_or_default();
    assert!(
        stored_after_setup.starts_with("v1:k1:"),
        "setup пишет sealed-значение: {stored_after_setup}"
    );
    assert!(
        !setup.secret.starts_with("v1:") && setup.secret.len() == 32,
        "клиенту отдаётся base32 из памяти: {}",
        setup.secret
    );

    // Воркер не трогает уже запечатанную строку.
    let stats = run_cycle(&repo, &at_rest, &config(10)).await;
    assert_eq!(stats.sealed, 0);
    assert_eq!(
        stored_secret(&pool, user_uuid).await.as_deref(),
        Some(stored_after_setup.as_str())
    );

    let code = current_totp_code(&setup.secret).expect("totp code from setup secret");
    security
        .enable_two_factor(user_uuid, &code)
        .await
        .expect("enable two factor by sealed secret");
    assert!(two_factor_enabled(&pool, user_uuid).await);

    cleanup(&pool, &[user_uuid]).await;
}

/// Sealed-строка при отсутствующем key ring: вход даёт 5xx и **не** двигает
/// lockout-счётчик. Единственное место, где порядок «unseal до `register_failure`»
/// проверяется на живом login-пути.
#[tokio::test]
async fn login_with_sealed_secret_and_no_key_ring_is_internal_without_lockout() {
    if !enabled() {
        return;
    }
    let pool = connect().await;
    let repo = Arc::new(AuthRepo::new(pool.clone()));
    let key_ring = at_rest(&[("k1", 11)], "k1");
    let user_uuid = insert_account(&pool, None, true).await;
    set_secret(
        &pool,
        user_uuid,
        &key_ring.seal(user_uuid, PLAINTEXT_SECRET),
    )
    .await;
    seed_security_log(&pool, user_uuid).await;

    let login = LoginService::new(
        repo,
        JwtOptions::from_config(&FloraConfig::default()),
        Arc::new(NoProfiles),
        Arc::new(TotpAtRest::plain()),
        // DPoP-привязка к этому тесту отношения не имеет: пустой стор.
        Arc::new(flora_auth::application::refresh_binding::RefreshBindingStore::default()),
    );
    let email = email_for(user_uuid);
    let error = login
        .login(
            Some(&email),
            None,
            PASSWORD,
            Some("123456"),
            SessionHints {
                ip: "127.0.0.1".into(),
                agent_hash: "totp-pg".into(),
            },
        )
        .await
        .expect_err("sealed-секрет без key ring");

    match error {
        // Текст отличает ветку unseal от более ранних SQL-ошибок login-пути.
        LoginError::Internal(reason) => assert!(
            reason.contains("TotpKeyRing"),
            "ожидалась ошибка key ring, получено: {reason}"
        ),
        other => panic!("ожидался LoginError::Internal, получено {other:?}"),
    }
    assert_eq!(
        login_failures(&pool, user_uuid).await,
        Some(0),
        "недоступность ключа не должна инкрементить lockout-счётчик"
    );

    cleanup(&pool, &[user_uuid]).await;
}

// --- DPoP-выдача: сбой привязки refresh-семейства не оставляет refresh-сессии (C4) ---

/// Кодированный код принимается: register-путь должен дойти до привязки.
struct AcceptingVerification;

impl VerificationChallengePort for AcceptingVerification {
    fn begin(
        &self,
        _kind: i32,
        _target: &str,
        _subject_user_uuid: Option<Uuid>,
    ) -> BoxFuture<'_, Result<ChallengeBeginResult, String>> {
        Box::pin(async { Err("begin не используется в C4-тесте".into()) })
    }

    fn validate(
        &self,
        _token: Uuid,
        _code_plain: &str,
    ) -> BoxFuture<'_, Result<ChallengeValidateResult, String>> {
        Box::pin(async {
            Ok(ChallengeValidateResult {
                status: ChallengeValidateStatus::Success,
                kind: None,
                target: None,
                subject_user_uuid: None,
            })
        })
    }

    fn cancel(&self, _token: Uuid) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

/// Профиль в C4-тесте не создаётся: привязка падает раньше `ensure_initial_profile`.
struct NoProvisioner;

impl UserProfileProvisioner for NoProvisioner {
    fn ensure_initial_profile(
        &self,
        _user_uuid: Uuid,
        _display_name: &str,
        _username: &str,
    ) -> UserBoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    fn forget_user(&self, _user_uuid: Uuid) -> UserBoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

async fn count_user_sessions(pool: &PgPool, user_uuid: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM flora_core.user_sessions WHERE user_uuid = $1")
        .bind(user_uuid)
        .fetch_one(pool)
        .await
        .expect("count user_sessions")
}

fn c4_hints() -> SessionHints {
    SessionHints {
        ip: "127.0.0.1".into(),
        agent_hash: "c4-dpop-issuance".into(),
    }
}

/// Invariant C4: если привязка refresh-семейства при DPoP-выдаче не может быть
/// зафиксирована, выдача падает `Unavailable` и **не создаёт** строку
/// `user_sessions` — погасить такой refresh нечем.
#[tokio::test]
async fn dpop_login_without_binding_capacity_leaves_no_refresh_session() {
    if !dpop_issuance_pg_enabled() {
        return;
    }
    let pool = connect().await;
    let repo = Arc::new(AuthRepo::new(pool.clone()));
    let user_uuid = insert_account(&pool, None, false).await;
    seed_security_log(&pool, user_uuid).await;

    let sessions_before = count_user_sessions(&pool, user_uuid).await;
    assert_eq!(sessions_before, 0, "предусловие: у аккаунта нет сессий");

    // Нулевая ёмкость ⇒ `verify_or_bind` всегда `Unavailable`.
    let login = LoginService::new(
        repo,
        JwtOptions::from_config(&FloraConfig::default()),
        Arc::new(NoProfiles),
        Arc::new(TotpAtRest::plain()),
        Arc::new(RefreshBindingStore::new(0, 86_400)),
    );

    let result = login
        .login_with_dpop(
            Some(&email_for(user_uuid)),
            None,
            PASSWORD,
            None,
            c4_hints(),
            Some("jkt-c4-login"),
        )
        .await;
    assert!(
        matches!(result, Err(LoginError::Unavailable(_))),
        "ожидался LoginError::Unavailable, получено {result:?}"
    );

    assert_eq!(
        count_user_sessions(&pool, user_uuid).await,
        sessions_before,
        "SELECT count(*) FROM flora_core.user_sessions WHERE user_uuid = $1 не должен вырасти"
    );

    cleanup(&pool, &[user_uuid]).await;
}

/// Тот же инвариант для подтверждения регистрации. Фиксирует и факт из ревью:
/// аккаунт создаётся **до** привязки, поэтому после сбоя он существует, но без
/// refresh-сессии и без выданных токенов.
#[tokio::test]
async fn dpop_registration_without_binding_capacity_leaves_no_refresh_session() {
    if !dpop_issuance_pg_enabled() {
        return;
    }
    let pool = connect().await;
    let repo = Arc::new(AuthRepo::new(pool.clone()));
    let verification_token = Uuid::now_v7();
    let email = format!("c4-{verification_token}@dpop.test");
    let username = format!("c4{}", &verification_token.simple().to_string()[..20]);
    let now = OffsetDateTime::now_utc();
    // CI-stub схема (`scripts/sql/ci_*.sql`) держит у `pending_registrations` только
    // `expires_at`: register-путь там непроверяем. Пропускаем явно, а не тихо падаем.
    let pending_columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns \
         WHERE table_schema = 'flora_core' AND table_name = 'pending_registrations'",
    )
    .fetch_one(&pool)
    .await
    .expect("pending_registrations columns");
    if pending_columns < 6 {
        eprintln!(
            "skip: flora_core.pending_registrations — CI-stub схема ({pending_columns} колонок), \
             register-путь проверяется только на живой flora_core"
        );
        return;
    }
    repo.insert_pending(
        verification_token,
        &email,
        &username,
        password_hash(),
        now + Duration::hours(1),
        now,
    )
    .await
    .expect("insert pending registration");

    let register = RegisterService::new(
        repo,
        JwtOptions::from_config(&FloraConfig::default()),
        Arc::new(AcceptingVerification),
        Arc::new(NoProfiles),
        Arc::new(NoProvisioner),
        Arc::new(RefreshBindingStore::new(0, 86_400)),
    );

    let result = register
        .verify(
            verification_token,
            "123456",
            c4_hints(),
            Some("jkt-c4-register"),
        )
        .await;
    assert!(
        matches!(result, Err(RegisterVerifyError::Unavailable(_))),
        "ожидался RegisterVerifyError::Unavailable, получено {result:?}"
    );

    let account: Option<Uuid> =
        sqlx::query_scalar("SELECT user_uuid FROM flora_core.user_accounts WHERE email = $1")
            .bind(&email)
            .fetch_optional(&pool)
            .await
            .expect("select account by email");
    let account = account.expect("аккаунт создаётся до привязки (порядок в register.verify)");

    assert_eq!(
        count_user_sessions(&pool, account).await,
        0,
        "SELECT count(*) FROM flora_core.user_sessions WHERE user_uuid = $1 должен остаться нулём"
    );

    cleanup(&pool, &[account]).await;
}

// --- Optional new-device approval setting: email confirmation and trusted device gate ---

struct TrustFlag(AtomicBool);

impl TrustedDeviceVerifier for TrustFlag {
    fn is_trusted_device<'a>(
        &'a self,
        _user_uuid: Uuid,
        _device_uuid: Uuid,
    ) -> flora_auth_contracts::BoxFuture<'a, Result<bool, String>> {
        let trusted = self.0.load(Ordering::SeqCst);
        Box::pin(async move { Ok(trusted) })
    }
}

struct RecordingApprovalVerification {
    token: Uuid,
    kind: i32,
    target: String,
    subject: Uuid,
    begun: Mutex<Vec<(i32, String, Option<Uuid>)>>,
}

impl VerificationChallengePort for RecordingApprovalVerification {
    fn begin(
        &self,
        kind: i32,
        target: &str,
        subject_user_uuid: Option<Uuid>,
    ) -> BoxFuture<'_, Result<ChallengeBeginResult, String>> {
        let recorded = (kind, target.to_owned(), subject_user_uuid);
        let token = self.token;
        Box::pin(async move {
            self.begun
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .push(recorded);
            Ok(ChallengeBeginResult {
                token,
                expires_at_utc: OffsetDateTime::now_utc() + Duration::minutes(15),
                dev_code: None,
            })
        })
    }

    fn validate(
        &self,
        token: Uuid,
        _code_plain: &str,
    ) -> BoxFuture<'_, Result<ChallengeValidateResult, String>> {
        let (expected_token, kind, target, subject) =
            (self.token, self.kind, self.target.clone(), self.subject);
        Box::pin(async move {
            if token != expected_token {
                return Ok(ChallengeValidateResult {
                    status: ChallengeValidateStatus::NotFound,
                    kind: None,
                    target: None,
                    subject_user_uuid: None,
                });
            }
            Ok(ChallengeValidateResult {
                status: ChallengeValidateStatus::Success,
                kind: Some(kind),
                target: Some(target),
                subject_user_uuid: Some(subject),
            })
        })
    }

    fn cancel(&self, _token: Uuid) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn new_device_approval_toggle_requires_trusted_device_and_email_code() {
    if !enabled() {
        return;
    }
    let pool = connect().await;
    let user_uuid = insert_account(&pool, None, false).await;
    let repo = Arc::new(AuthRepo::new(pool.clone()));
    let trust = Arc::new(TrustFlag(AtomicBool::new(true)));
    let token = Uuid::now_v7();
    let verification = Arc::new(RecordingApprovalVerification {
        token,
        kind: KIND_NEW_DEVICE_APPROVAL_ENABLE,
        target: email_for(user_uuid),
        subject: user_uuid,
        begun: Mutex::new(Vec::new()),
    });
    let security = SecurityService::new(
        Arc::clone(&repo),
        Arc::clone(&verification) as Arc<dyn VerificationChallengePort>,
        at_rest(&[("k1", 11)], "k1").into(),
        Some(Arc::clone(&trust) as Arc<dyn TrustedDeviceVerifier>),
    );
    let device_uuid = Uuid::now_v7();

    let begun = security
        .begin_new_device_approval_change(user_uuid, device_uuid, true)
        .await
        .expect("trusted device can request the email code");
    assert_eq!(begun.change_token, token.to_string());
    assert_eq!(
        verification
            .begun
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .as_slice(),
        &[(
            KIND_NEW_DEVICE_APPROVAL_ENABLE,
            email_for(user_uuid),
            Some(user_uuid)
        )]
    );

    let enabled = security
        .confirm_new_device_approval_change(user_uuid, device_uuid, &token.to_string(), "123456")
        .await
        .expect("confirm toggles the setting");
    assert!(enabled);
    let stored: bool = sqlx::query_scalar(
        "SELECT require_new_device_approval FROM flora_core.user_accounts WHERE user_uuid = $1",
    )
    .bind(user_uuid)
    .fetch_one(&pool)
    .await
    .expect("stored setting");
    assert!(stored);
    assert!(
        security
            .status(user_uuid)
            .await
            .expect("status")
            .require_new_device_approval
    );

    trust.0.store(false, Ordering::SeqCst);
    let refused = security
        .begin_new_device_approval_change(user_uuid, Uuid::now_v7(), false)
        .await
        .expect_err("an untrusted device cannot change the setting");
    assert!(matches!(refused, SecurityMutationError::Forbidden(_)));
    let refused_confirm = security
        .confirm_new_device_approval_change(user_uuid, Uuid::now_v7(), &token.to_string(), "123456")
        .await
        .expect_err("an untrusted device cannot confirm the setting");
    assert!(matches!(
        refused_confirm,
        SecurityMutationError::Forbidden(_)
    ));

    trust.0.store(true, Ordering::SeqCst);
    let disabled_check = SecurityService::new(
        repo,
        Arc::new(RecordingApprovalVerification {
            token,
            kind: KIND_NEW_DEVICE_APPROVAL_DISABLE,
            target: email_for(user_uuid),
            subject: user_uuid,
            begun: Mutex::new(Vec::new()),
        }) as Arc<dyn VerificationChallengePort>,
        at_rest(&[("k1", 11)], "k1").into(),
        Some(trust as Arc<dyn TrustedDeviceVerifier>),
    );
    assert!(
        !disabled_check
            .confirm_new_device_approval_change(
                user_uuid,
                device_uuid,
                &token.to_string(),
                "123456",
            )
            .await
            .expect("disable confirm")
    );
    let stored: bool = sqlx::query_scalar(
        "SELECT require_new_device_approval FROM flora_core.user_accounts WHERE user_uuid = $1",
    )
    .bind(user_uuid)
    .fetch_one(&pool)
    .await
    .expect("stored setting");
    assert!(!stored);

    cleanup(&pool, &[user_uuid]).await;
}

#[tokio::test]
async fn chat_protection_implies_and_locks_history_protection_and_restores_true() {
    if !enabled() {
        return;
    }
    let pool = connect().await;
    let user_uuid = insert_account(&pool, None, false).await;
    let repo = Arc::new(AuthRepo::new(pool.clone()));
    let trust = Arc::new(TrustFlag(AtomicBool::new(true)));
    let device_uuid = Uuid::now_v7();
    let email = email_for(user_uuid);

    let history_token = Uuid::now_v7();
    let history_verification = Arc::new(RecordingApprovalVerification {
        token: history_token,
        kind: KIND_NEW_DEVICE_APPROVAL_ENABLE,
        target: email.clone(),
        subject: user_uuid,
        begun: Mutex::new(Vec::new()),
    });
    let history_security = SecurityService::new(
        Arc::clone(&repo),
        Arc::clone(&history_verification) as Arc<dyn VerificationChallengePort>,
        at_rest(&[("k1", 11)], "k1").into(),
        Some(Arc::clone(&trust) as Arc<dyn TrustedDeviceVerifier>),
    );
    history_security
        .begin_new_device_approval_change(user_uuid, device_uuid, true)
        .await
        .expect("enable history protection");
    assert!(
        history_security
            .confirm_new_device_approval_change(
                user_uuid,
                device_uuid,
                &history_token.to_string(),
                "123456"
            )
            .await
            .expect("confirm history protection")
    );

    let chat_enable_token = Uuid::now_v7();
    let chat_enable = SecurityService::new(
        Arc::clone(&repo),
        Arc::new(RecordingApprovalVerification {
            token: chat_enable_token,
            kind: KIND_CHAT_PROTECTION_ENABLE,
            target: email.clone(),
            subject: user_uuid,
            begun: Mutex::new(Vec::new()),
        }) as Arc<dyn VerificationChallengePort>,
        at_rest(&[("k1", 11)], "k1").into(),
        Some(Arc::clone(&trust) as Arc<dyn TrustedDeviceVerifier>),
    );
    chat_enable
        .begin_chat_protection_change(user_uuid, device_uuid, true)
        .await
        .expect("enable chat protection");
    assert!(
        chat_enable
            .confirm_chat_protection_change(
                user_uuid,
                device_uuid,
                &chat_enable_token.to_string(),
                "123456"
            )
            .await
            .expect("confirm chat protection")
    );
    let status = chat_enable.status(user_uuid).await.expect("status");
    assert!(status.require_chat_protection_from_untrusted_devices);
    assert!(status.require_new_device_approval);
    let stored_history: bool = sqlx::query_scalar(
        "SELECT require_new_device_approval FROM flora_core.user_accounts WHERE user_uuid = $1",
    )
    .bind(user_uuid)
    .fetch_one(&pool)
    .await
    .expect("stored history");
    assert!(
        stored_history,
        "stored history protection keeps its own value"
    );

    let blocked = chat_enable
        .begin_new_device_approval_change(user_uuid, device_uuid, false)
        .await
        .expect_err("history protection is locked while chat protection is on");
    assert!(matches!(blocked, SecurityMutationError::BadRequest(_)));
    assert!(matches!(
        chat_enable
            .confirm_new_device_approval_change(
                user_uuid,
                device_uuid,
                &history_token.to_string(),
                "123456"
            )
            .await,
        Err(SecurityMutationError::BadRequest(_))
    ));

    let chat_disable_token = Uuid::now_v7();
    let chat_disable = SecurityService::new(
        Arc::clone(&repo),
        Arc::new(RecordingApprovalVerification {
            token: chat_disable_token,
            kind: KIND_CHAT_PROTECTION_DISABLE,
            target: email,
            subject: user_uuid,
            begun: Mutex::new(Vec::new()),
        }) as Arc<dyn VerificationChallengePort>,
        at_rest(&[("k1", 11)], "k1").into(),
        Some(trust as Arc<dyn TrustedDeviceVerifier>),
    );
    chat_disable
        .begin_chat_protection_change(user_uuid, device_uuid, false)
        .await
        .expect("disable chat protection");
    assert!(
        !chat_disable
            .confirm_chat_protection_change(
                user_uuid,
                device_uuid,
                &chat_disable_token.to_string(),
                "123456"
            )
            .await
            .expect("confirm chat disable")
    );
    let status = chat_disable.status(user_uuid).await.expect("status");
    assert!(!status.require_chat_protection_from_untrusted_devices);
    assert!(
        status.require_new_device_approval,
        "history protection restores the state it had before chat protection"
    );

    cleanup(&pool, &[user_uuid]).await;
}
