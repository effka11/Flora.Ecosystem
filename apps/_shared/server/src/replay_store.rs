//! Replay store: the shell-owned atomic TTL registry behind single-use tokens.
//!
//! Port semantics are exactly the Redis primitives needed by the shell
//! (`SET NX PX`, `SET PX`, `GET`, `DEL`), so the in-memory dev adapter and the
//! Redis adapter cannot drift in behaviour. Keys are hashes of the secret the
//! store guards: the raw `bridge_ticket` or `form_token` is never stored.
//!
//! Key kinds are `bridge:` (one-time messaging-origin ticket), `form:`
//! (consumed `form_token` marker and its idempotency record) and `rate:`
//! (anonymous no-JS form counters, P0-D11). The Redis
//! instance is infrastructure-owned; HA provisioning, keyspace eviction
//! policy and SLO evidence are recorded outside this crate. An unavailable
//! store always means *fail closed* — callers must never fall back to
//! accepting the token.

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use data_encoding::HEXLOWER;
use redis::aio::ConnectionManager;
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Keyspace prefix owned by the shell.
pub const DEFAULT_REDIS_PREFIX: &str = "flora:replay";

/// Hash digest length in bytes.
const DIGEST_LEN: usize = 32;

/// Boxed store future (the port is async because the Redis adapter is).
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Which single-use token a key belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReplayKeyRole {
    /// One-time `bridge_ticket`.
    Bridge,
    /// Short-lived messaging-origin `bridge_token`.
    BridgeToken,
    /// Consumed `form_token` marker (lives for the token's lifetime).
    FormConsumed,
    /// `form_token` idempotency record (lives for the replay window).
    FormResult,
    /// Anonymous form rate-limit counter (fixed window, P0-D11).
    Rate,
}

impl ReplayKeyRole {
    /// Keyspace name used in the storage key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bridge => "bridge",
            Self::BridgeToken => "bridge_token",
            Self::FormConsumed => "form",
            Self::FormResult => "form",
            Self::Rate => "rate",
        }
    }

    const fn suffix(self) -> &'static str {
        match self {
            Self::Bridge | Self::BridgeToken => "",
            Self::FormConsumed => ":consumed",
            Self::FormResult => ":result",
            Self::Rate => "",
        }
    }
}

/// Hashed store key. The digest is the only representation that leaves this type.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ReplayKey {
    role: ReplayKeyRole,
    digest: [u8; DIGEST_LEN],
}

impl ReplayKey {
    /// Key of a `bridge_ticket`.
    #[must_use]
    pub fn bridge_ticket(ticket: &str) -> Self {
        Self::hashed(ReplayKeyRole::Bridge, ticket)
    }

    /// Key of a short-lived messaging-origin `bridge_token`.
    #[must_use]
    pub fn bridge_token(token: &str) -> Self {
        Self::hashed(ReplayKeyRole::BridgeToken, token)
    }

    /// Atomically consumed marker of a `form_token`; TTL covers the token's
    /// remaining lifetime, so a token cannot be replayed after the shorter
    /// idempotency window ends.
    #[must_use]
    pub fn form_token_consumed(value: &str) -> Self {
        Self::hashed(ReplayKeyRole::FormConsumed, value)
    }

    /// Idempotency record of a `form_token` submission.
    ///
    /// # Panics
    ///
    /// Debug builds panic when the source key is not a consumed form token.
    #[must_use]
    pub fn form_token_result(&self) -> Self {
        debug_assert_eq!(self.role, ReplayKeyRole::FormConsumed);
        Self {
            role: ReplayKeyRole::FormResult,
            digest: self.digest,
        }
    }

    /// Anonymous form rate-limit counter for one IP, route and window.
    ///
    /// `window` is an opaque window identifier chosen by the limiter (for
    /// example `minute:29300000`); it is hashed with the IP and the route, so
    /// different windows, routes and clients never share a counter.
    #[must_use]
    pub fn rate(ip: &str, route: &str, window: &str) -> Self {
        Self::hashed_parts(ReplayKeyRole::Rate, &[ip, route, window])
    }

    /// Token role.
    #[must_use]
    pub const fn role(&self) -> ReplayKeyRole {
        self.role
    }

    /// Lowercase hex digest; this is the only value suitable for logs.
    #[must_use]
    pub fn digest_hex(&self) -> String {
        HEXLOWER.encode(&self.digest)
    }

    /// Storage key, e.g. `flora:replay:form:<hex>:consumed`.
    #[must_use]
    pub fn storage_key(&self) -> String {
        format!(
            "{DEFAULT_REDIS_PREFIX}:{}:{}{}",
            self.role.as_str(),
            self.digest_hex(),
            self.role.suffix()
        )
    }

    fn hashed(role: ReplayKeyRole, value: &str) -> Self {
        Self::hashed_parts(role, &[value])
    }

    fn hashed_parts(role: ReplayKeyRole, parts: &[&str]) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(role.as_str().as_bytes());
        for part in parts {
            hasher.update([0_u8]);
            hasher.update(part.as_bytes());
        }
        Self {
            role,
            digest: hasher.finalize().into(),
        }
    }
}

impl fmt::Debug for ReplayKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ReplayKey")
            .field("role", &self.role)
            .field("digest", &self.digest_hex())
            .finish()
    }
}

/// Replay-store failure. Never carries token material or credentials.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ReplayStoreError {
    /// The store could not serve the request; callers must fail closed.
    #[error("replay store unavailable: {0}")]
    Unavailable(String),
}

/// Atomic TTL registry port.
pub trait ReplayStore: Send + Sync {
    /// `SET key value NX PX ttl`: `true` when this caller inserted the value.
    fn insert_if_absent<'a>(
        &'a self,
        key: &'a ReplayKey,
        value: &'a [u8],
        ttl: Duration,
    ) -> StoreFuture<'a, Result<bool, ReplayStoreError>>;

    /// `GET key`.
    fn get<'a>(
        &'a self,
        key: &'a ReplayKey,
    ) -> StoreFuture<'a, Result<Option<Vec<u8>>, ReplayStoreError>>;

    /// `SET key value PX ttl` (overwrites an owned record).
    fn replace<'a>(
        &'a self,
        key: &'a ReplayKey,
        value: &'a [u8],
        ttl: Duration,
    ) -> StoreFuture<'a, Result<(), ReplayStoreError>>;

    /// `DEL key`: `true` when this caller removed the value.
    fn remove<'a>(&'a self, key: &'a ReplayKey) -> StoreFuture<'a, Result<bool, ReplayStoreError>>;

    /// `INCR key` + `PEXPIRE key ttl` on the first increment: the new counter
    /// value. The TTL is never extended by later increments, so a fixed window
    /// ends on schedule. Redis executes this atomically (Lua); the in-memory
    /// adapter holds the same lock for the whole operation.
    fn increment_with_ttl<'a>(
        &'a self,
        key: &'a ReplayKey,
        ttl: Duration,
    ) -> StoreFuture<'a, Result<u64, ReplayStoreError>>;
}

/// Clock used by the in-memory adapter.
pub trait ReplayClock: Send + Sync {
    /// Monotonic milliseconds.
    fn now_millis(&self) -> u64;
}

/// Monotonic process clock.
#[derive(Debug)]
pub struct MonotonicClock {
    start: Instant,
}

impl Default for MonotonicClock {
    fn default() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

impl ReplayClock for MonotonicClock {
    fn now_millis(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// Deterministic clock for tests.
#[cfg(test)]
#[derive(Debug, Default)]
pub struct ManualClock {
    millis: std::sync::atomic::AtomicU64,
}

#[cfg(test)]
impl ManualClock {
    pub fn new(start_millis: u64) -> Self {
        Self {
            millis: std::sync::atomic::AtomicU64::new(start_millis),
        }
    }

    pub fn advance(&self, millis: u64) {
        self.millis
            .fetch_add(millis, std::sync::atomic::Ordering::SeqCst);
    }
}

#[cfg(test)]
impl ReplayClock for ManualClock {
    fn now_millis(&self) -> u64 {
        self.millis.load(std::sync::atomic::Ordering::SeqCst)
    }
}

struct Entry {
    value: Vec<u8>,
    expires_at_millis: u64,
}

/// Dev/single-node adapter. Two separately constructed stores do **not** share
/// markers; production multi-instance requires the Redis adapter.
pub struct InMemoryReplayStore<C: ReplayClock = MonotonicClock> {
    entries: Mutex<HashMap<String, Entry>>,
    clock: C,
}

impl Default for InMemoryReplayStore<MonotonicClock> {
    fn default() -> Self {
        Self::new()
    }
}

impl InMemoryReplayStore<MonotonicClock> {
    /// Store with a monotonic clock.
    #[must_use]
    pub fn new() -> Self {
        Self::with_clock(MonotonicClock::default())
    }
}

impl<C: ReplayClock> InMemoryReplayStore<C> {
    /// Store with an injected clock.
    #[must_use]
    pub fn with_clock(clock: C) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            clock,
        }
    }

    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, Entry>> {
        self.entries
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }
}

#[cfg(test)]
impl<C: ReplayClock> InMemoryReplayStore<C> {
    /// Clock handle for deterministic expiry tests in sibling modules.
    pub fn clock(&self) -> &C {
        &self.clock
    }
}

impl<C: ReplayClock> ReplayStore for InMemoryReplayStore<C> {
    fn insert_if_absent<'a>(
        &'a self,
        key: &'a ReplayKey,
        value: &'a [u8],
        ttl: Duration,
    ) -> StoreFuture<'a, Result<bool, ReplayStoreError>> {
        Box::pin(async move {
            let now = self.clock.now_millis();
            let mut entries = self.entries();
            entries.retain(|_, entry| entry.expires_at_millis > now);
            let storage_key = key.storage_key();
            if entries.contains_key(&storage_key) {
                return Ok(false);
            }
            entries.insert(
                storage_key,
                Entry {
                    value: value.to_vec(),
                    expires_at_millis: now.saturating_add(ttl_millis(ttl)),
                },
            );
            Ok(true)
        })
    }

    fn get<'a>(
        &'a self,
        key: &'a ReplayKey,
    ) -> StoreFuture<'a, Result<Option<Vec<u8>>, ReplayStoreError>> {
        Box::pin(async move {
            let now = self.clock.now_millis();
            let mut entries = self.entries();
            entries.retain(|_, entry| entry.expires_at_millis > now);
            Ok(entries
                .get(&key.storage_key())
                .map(|entry| entry.value.clone()))
        })
    }

    fn replace<'a>(
        &'a self,
        key: &'a ReplayKey,
        value: &'a [u8],
        ttl: Duration,
    ) -> StoreFuture<'a, Result<(), ReplayStoreError>> {
        Box::pin(async move {
            let now = self.clock.now_millis();
            let mut entries = self.entries();
            entries.retain(|_, entry| entry.expires_at_millis > now);
            entries.insert(
                key.storage_key(),
                Entry {
                    value: value.to_vec(),
                    expires_at_millis: now.saturating_add(ttl_millis(ttl)),
                },
            );
            Ok(())
        })
    }

    fn remove<'a>(&'a self, key: &'a ReplayKey) -> StoreFuture<'a, Result<bool, ReplayStoreError>> {
        Box::pin(async move {
            let now = self.clock.now_millis();
            let mut entries = self.entries();
            entries.retain(|_, entry| entry.expires_at_millis > now);
            Ok(entries.remove(&key.storage_key()).is_some())
        })
    }

    fn increment_with_ttl<'a>(
        &'a self,
        key: &'a ReplayKey,
        ttl: Duration,
    ) -> StoreFuture<'a, Result<u64, ReplayStoreError>> {
        Box::pin(async move {
            let now = self.clock.now_millis();
            let mut entries = self.entries();
            entries.retain(|_, entry| entry.expires_at_millis > now);
            let storage_key = key.storage_key();
            if let Some(entry) = entries.get_mut(&storage_key) {
                let current = std::str::from_utf8(&entry.value)
                    .ok()
                    .and_then(|value| value.parse::<u64>().ok())
                    .ok_or_else(|| {
                        ReplayStoreError::Unavailable(
                            "rate counter holds a non-numeric value".to_string(),
                        )
                    })?;
                let next = current.checked_add(1).ok_or_else(|| {
                    ReplayStoreError::Unavailable("rate counter overflow".to_string())
                })?;
                entry.value = next.to_string().into_bytes();
                return Ok(next);
            }
            entries.insert(
                storage_key,
                Entry {
                    value: b"1".to_vec(),
                    expires_at_millis: now.saturating_add(ttl_millis(ttl)),
                },
            );
            Ok(1)
        })
    }
}

/// Single-node dev Redis adapter. The connection manager reconnects after a
/// restart; a Redis outage surfaces as [`ReplayStoreError::Unavailable`] and
/// callers fail closed.
pub struct RedisReplayStore {
    manager: ConnectionManager,
}

impl fmt::Debug for RedisReplayStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RedisReplayStore")
            .field("prefix", &DEFAULT_REDIS_PREFIX)
            .finish_non_exhaustive()
    }
}

impl RedisReplayStore {
    /// Connects to `url` (e.g. `redis://127.0.0.1:6379/0`).
    ///
    /// # Errors
    ///
    /// Returns [`ReplayStoreError::Unavailable`] for a malformed URL or an
    /// unreachable server.
    pub async fn connect(url: &str) -> Result<Self, ReplayStoreError> {
        let client = redis::Client::open(url).map_err(map_redis_error)?;
        let manager = client
            .get_connection_manager()
            .await
            .map_err(map_redis_error)?;
        Ok(Self { manager })
    }
}

impl ReplayStore for RedisReplayStore {
    fn insert_if_absent<'a>(
        &'a self,
        key: &'a ReplayKey,
        value: &'a [u8],
        ttl: Duration,
    ) -> StoreFuture<'a, Result<bool, ReplayStoreError>> {
        Box::pin(async move {
            let mut connection = self.manager.clone();
            let inserted: Option<String> = redis::cmd("SET")
                .arg(key.storage_key())
                .arg(value)
                .arg("NX")
                .arg("PX")
                .arg(ttl_millis(ttl))
                .query_async(&mut connection)
                .await
                .map_err(map_redis_error)?;
            Ok(inserted.is_some())
        })
    }

    fn get<'a>(
        &'a self,
        key: &'a ReplayKey,
    ) -> StoreFuture<'a, Result<Option<Vec<u8>>, ReplayStoreError>> {
        Box::pin(async move {
            let mut connection = self.manager.clone();
            redis::cmd("GET")
                .arg(key.storage_key())
                .query_async(&mut connection)
                .await
                .map_err(map_redis_error)
        })
    }

    fn replace<'a>(
        &'a self,
        key: &'a ReplayKey,
        value: &'a [u8],
        ttl: Duration,
    ) -> StoreFuture<'a, Result<(), ReplayStoreError>> {
        Box::pin(async move {
            let mut connection = self.manager.clone();
            let stored: String = redis::cmd("SET")
                .arg(key.storage_key())
                .arg(value)
                .arg("PX")
                .arg(ttl_millis(ttl))
                .query_async(&mut connection)
                .await
                .map_err(map_redis_error)?;
            debug_assert_eq!(stored, "OK");
            Ok(())
        })
    }

    fn remove<'a>(&'a self, key: &'a ReplayKey) -> StoreFuture<'a, Result<bool, ReplayStoreError>> {
        Box::pin(async move {
            let mut connection = self.manager.clone();
            let removed: i64 = redis::cmd("DEL")
                .arg(key.storage_key())
                .query_async(&mut connection)
                .await
                .map_err(map_redis_error)?;
            Ok(removed > 0)
        })
    }

    fn increment_with_ttl<'a>(
        &'a self,
        key: &'a ReplayKey,
        ttl: Duration,
    ) -> StoreFuture<'a, Result<u64, ReplayStoreError>> {
        Box::pin(async move {
            let mut connection = self.manager.clone();
            let counter: i64 = redis::cmd("EVAL")
                .arg(INCREMENT_WITH_TTL_SCRIPT)
                .arg(1)
                .arg(key.storage_key())
                .arg(ttl_millis(ttl))
                .query_async(&mut connection)
                .await
                .map_err(map_redis_error)?;
            u64::try_from(counter).map_err(|_| {
                ReplayStoreError::Unavailable("rate counter returned a negative value".to_string())
            })
        })
    }
}

/// `INCR` and `PEXPIRE` on the first increment, atomically. Keeping the script
/// server-side avoids a race where a crash between `INCR` and `PEXPIRE` would
/// leave a counter without a window.
const INCREMENT_WITH_TTL_SCRIPT: &str = concat!(
    "local current = redis.call('INCR', KEYS[1]) ",
    "if current == 1 then redis.call('PEXPIRE', KEYS[1], ARGV[1]) end ",
    "return current"
);

fn ttl_millis(ttl: Duration) -> u64 {
    u64::try_from(ttl.as_millis()).unwrap_or(u64::MAX).max(1)
}

fn map_redis_error(error: redis::RedisError) -> ReplayStoreError {
    // `kind` is a category; the raw error can echo the connection URL.
    ReplayStoreError::Unavailable(format!("{:?}", error.kind()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form_key(value: &str) -> ReplayKey {
        ReplayKey::form_token_consumed(value)
    }

    #[test]
    fn keys_are_hashed_and_namespaced() {
        let bridge = ReplayKey::bridge_ticket("0123456789abcdef0123456789abcdef");
        assert_eq!(bridge.role(), ReplayKeyRole::Bridge);
        assert!(bridge.storage_key().starts_with("flora:replay:bridge:"));
        assert!(!bridge.storage_key().contains("0123456789abcdef"));
        assert_eq!(bridge.digest_hex().len(), 64);

        let consumed = form_key("token-value");
        assert!(consumed.storage_key().starts_with("flora:replay:form:"));
        assert!(consumed.storage_key().ends_with(":consumed"));
        let result = consumed.form_token_result();
        assert!(result.storage_key().ends_with(":result"));
        assert_eq!(result.digest_hex(), consumed.digest_hex());

        let debug = format!("{consumed:?}");
        assert!(!debug.contains("token-value"));

        let minute = ReplayKey::rate("203.0.113.9", "gov/forms/statement", "minute:1");
        assert_eq!(minute.role(), ReplayKeyRole::Rate);
        assert!(minute.storage_key().starts_with("flora:replay:rate:"));
        assert!(!minute.storage_key().contains("203.0.113.9"));
        assert!(!minute.storage_key().contains("statement"));
        assert_eq!(minute.digest_hex().len(), 64);
        assert_ne!(
            minute.digest_hex(),
            ReplayKey::rate("203.0.113.10", "gov/forms/statement", "minute:1").digest_hex()
        );
        assert_ne!(
            minute.digest_hex(),
            ReplayKey::rate("203.0.113.9", "gov/forms/feedback", "minute:1").digest_hex()
        );
        assert_ne!(
            minute.digest_hex(),
            ReplayKey::rate("203.0.113.9", "gov/forms/statement", "minute:2").digest_hex()
        );
    }

    #[tokio::test]
    async fn increments_keep_the_first_ttl_and_reset_after_expiry() {
        let store = InMemoryReplayStore::with_clock(ManualClock::new(1_000));
        let key = ReplayKey::rate("203.0.113.9", "gov/forms/statement", "minute:1");
        assert_eq!(
            store
                .increment_with_ttl(&key, Duration::from_secs(60))
                .await
                .expect("first"),
            1
        );
        store.clock.advance(30_000);
        assert_eq!(
            store
                .increment_with_ttl(&key, Duration::from_secs(60))
                .await
                .expect("second"),
            2,
            "the first increment owns the TTL and later increments must not extend it"
        );
        store.clock.advance(29_999);
        assert_eq!(
            store
                .increment_with_ttl(&key, Duration::from_secs(60))
                .await
                .expect("third"),
            3
        );
        store.clock.advance(1);
        assert_eq!(
            store
                .increment_with_ttl(&key, Duration::from_secs(60))
                .await
                .expect("after expiry"),
            1,
            "the counter resets when the window TTL ends"
        );
    }

    #[tokio::test]
    async fn rate_counters_are_isolated_per_key_and_store() {
        let first = InMemoryReplayStore::new();
        let second = InMemoryReplayStore::new();
        let minute = ReplayKey::rate("203.0.113.9", "gov/forms/statement", "minute:1");
        let day = ReplayKey::rate("203.0.113.9", "gov/forms/statement", "day:1");
        for expected in 1..=2 {
            assert_eq!(
                first
                    .increment_with_ttl(&minute, Duration::from_secs(60))
                    .await
                    .expect("minute"),
                expected
            );
        }
        assert_eq!(
            first
                .increment_with_ttl(&day, Duration::from_secs(86_400))
                .await
                .expect("day"),
            1,
            "minute and day windows must not share a counter"
        );
        assert_eq!(
            second
                .increment_with_ttl(&minute, Duration::from_secs(60))
                .await
                .expect("second store"),
            1,
            "separate in-memory stores do not share rate counters"
        );
    }

    #[tokio::test]
    async fn a_corrupt_rate_counter_fails_closed() {
        let store = InMemoryReplayStore::with_clock(ManualClock::new(0));
        let key = ReplayKey::rate("203.0.113.9", "gov/forms/statement", "minute:1");
        store
            .replace(&key, b"not-a-counter", Duration::from_secs(60))
            .await
            .expect("replace");
        let error = store
            .increment_with_ttl(&key, Duration::from_secs(60))
            .await
            .expect_err("corrupt counter");
        assert!(matches!(error, ReplayStoreError::Unavailable(_)));
    }

    #[tokio::test]
    async fn insert_if_absent_is_atomic_and_ttl_bound() {
        let store = InMemoryReplayStore::with_clock(ManualClock::new(1_000));
        let key = form_key("a");
        assert!(
            store
                .insert_if_absent(&key, b"1", Duration::from_secs(60))
                .await
                .expect("first")
        );
        assert!(
            !store
                .insert_if_absent(&key, b"1", Duration::from_secs(60))
                .await
                .expect("second")
        );
        assert_eq!(store.get(&key).await.expect("get"), Some(b"1".to_vec()));
        store.clock.advance(59_999);
        assert!(store.get(&key).await.expect("get").is_some());
        store.clock.advance(1);
        assert!(store.get(&key).await.expect("get").is_none());
        assert!(
            store
                .insert_if_absent(&key, b"2", Duration::from_secs(60))
                .await
                .expect("after expiry")
        );
    }

    #[tokio::test]
    async fn replace_and_remove_are_explicit() {
        let store = InMemoryReplayStore::with_clock(ManualClock::new(0));
        let key = form_key("b");
        assert!(
            store
                .insert_if_absent(&key, b"in-flight", Duration::from_secs(30))
                .await
                .expect("insert")
        );
        store
            .replace(&key, b"done", Duration::from_secs(600))
            .await
            .expect("replace");
        assert_eq!(store.get(&key).await.expect("get"), Some(b"done".to_vec()));
        assert!(store.remove(&key).await.expect("remove"));
        assert!(!store.remove(&key).await.expect("remove twice"));
        assert!(store.get(&key).await.expect("get").is_none());
    }

    #[tokio::test]
    async fn separate_in_memory_stores_do_not_share_state() {
        let first = InMemoryReplayStore::new();
        let second = InMemoryReplayStore::new();
        let key = form_key("c");
        assert!(
            first
                .insert_if_absent(&key, b"1", Duration::from_secs(60))
                .await
                .expect("first")
        );
        assert!(
            second
                .insert_if_absent(&key, b"1", Duration::from_secs(60))
                .await
                .expect("second"),
            "two single-node stores cannot enforce single use across instances"
        );
    }

    #[tokio::test]
    async fn a_restart_drops_in_memory_markers() {
        let before_restart = InMemoryReplayStore::new();
        let key = form_key("restart");
        assert!(
            before_restart
                .insert_if_absent(&key, b"1", Duration::from_secs(60))
                .await
                .expect("claim")
        );
        let after_restart = InMemoryReplayStore::new();
        assert!(
            after_restart
                .insert_if_absent(&key, b"1", Duration::from_secs(60))
                .await
                .expect("after restart"),
            "in-memory markers do not survive a process restart: dev only"
        );
    }

    #[tokio::test]
    async fn redis_adapter_is_shared_and_atomic_when_configured() {
        let Ok(url) = std::env::var("FLORA_REPLAY_REDIS_URL") else {
            eprintln!(
                "FLORA_REPLAY_REDIS_URL not set: Redis adapter test skipped (dev/human residual)"
            );
            return;
        };
        let first = RedisReplayStore::connect(&url).await.expect("first");
        let second = RedisReplayStore::connect(&url).await.expect("second");
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let key = form_key(&format!("redis-{nanos}"));
        assert!(
            first
                .insert_if_absent(&key, b"1", Duration::from_secs(30))
                .await
                .expect("first")
        );
        assert!(
            !second
                .insert_if_absent(&key, b"1", Duration::from_secs(30))
                .await
                .expect("second")
        );
        assert_eq!(second.get(&key).await.expect("get"), Some(b"1".to_vec()));
        assert!(second.remove(&key).await.expect("remove"));
        assert!(!first.remove(&key).await.expect("remove twice"));

        let rate = ReplayKey::rate("203.0.113.9", &format!("redis-route-{nanos}"), "minute:1");
        assert_eq!(
            first
                .increment_with_ttl(&rate, Duration::from_millis(200))
                .await
                .expect("first increment"),
            1
        );
        assert_eq!(
            second
                .increment_with_ttl(&rate, Duration::from_millis(200))
                .await
                .expect("shared increment"),
            2,
            "both adapters must see the same Redis counter"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(
            first
                .increment_with_ttl(&rate, Duration::from_millis(200))
                .await
                .expect("after expiry"),
            1,
            "the Redis TTL resets the fixed window"
        );
        assert!(first.remove(&rate).await.expect("cleanup"));
    }
}
