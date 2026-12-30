//! Shell-owned session registry (`token_lifecycle.md`, `web_upstream_trust.md` §1).
//!
//! The browser cookie carries only an opaque session id; access and refresh
//! tokens stay server-side. `MemorySessions` is the single-node/dev store: it
//! purges expired records on access, caps the registry and never exposes token
//! material through `Debug`. `RedisSessions` is the shared store for restarts
//! and multiple shell instances: keys live under `flora:sessions:*` with the
//! operational TTL and rotation is a server-side compare-and-swap. Both modes
//! implement the same [`crate::epoch_check::SessionStore`] contract.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::service_jwt::unix_now;

/// Operational session lifetime (refresh-cookie `Max-Age`).
///
/// Access-token refresh/rotation is a separate step: until it lands, an expired
/// access token simply fails the epoch-check/session lookups.
pub const SESSION_TTL_SECONDS: i64 = 30 * 24 * 60 * 60;

/// Maximum records kept by the in-memory registry before the oldest is evicted.
pub const MAX_SESSIONS: usize = 100_000;

/// Redis keyspace prefix owned by the shared session registry.
pub const SESSION_REDIS_PREFIX: &str = "flora:sessions";

/// Connect/read/write budget for one Redis session-store call.
const SESSION_REDIS_TIMEOUT: Duration = Duration::from_millis(500);

/// Attempts to pick a non-colliding opaque id for `create_session`.
const CREATE_SESSION_ATTEMPTS: usize = 3;

/// Full expired-record sweeps run at most this often on the read path; expired
/// records are still rejected individually on every lookup.
const PURGE_INTERVAL_SECONDS: i64 = 30;

/// Server-side token pair bound to one opaque session id.
///
/// Also the Redis wire value: the fields serialize as
/// `access_token`/`refresh_token`/`expires_at`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionTokens {
    /// Access token presented to `flora-api`.
    pub access_token: String,
    /// Refresh token; rotated by the auth edge.
    pub refresh_token: String,
    /// Access-token expiry, unix seconds (`0` when the upstream did not say).
    pub expires_at: i64,
}

impl fmt::Debug for SessionTokens {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SessionTokens")
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

struct Record {
    tokens: SessionTokens,
    expires_at: i64,
}

/// In-memory session registry.
pub struct MemorySessions {
    inner: Mutex<Inner>,
    ttl: Duration,
    max: usize,
}

struct Inner {
    records: HashMap<String, Record>,
    order: VecDeque<String>,
    /// Unix seconds of the last full sweep of expired records.
    last_purge: i64,
}

fn lock_inner(inner: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    // The registry holds only session records; recover from a poisoned lock
    // instead of failing every session lookup forever.
    inner
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl MemorySessions {
    /// Registry with the operational TTL and cap.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                records: HashMap::new(),
                order: VecDeque::new(),
                last_purge: unix_now(),
            }),
            ttl: Duration::from_secs(u64::try_from(SESSION_TTL_SECONDS).unwrap_or(2_592_000)),
            max: MAX_SESSIONS,
        }
    }

    /// Registry with an explicit TTL/cap (tests, bounded deployments).
    #[must_use]
    pub fn with_limits(ttl: Duration, max: usize) -> Self {
        Self {
            inner: Mutex::new(Inner {
                records: HashMap::new(),
                order: VecDeque::new(),
                last_purge: unix_now(),
            }),
            ttl,
            max: max.max(1),
        }
    }

    /// Stores tokens under a fresh opaque id and returns the id.
    #[must_use]
    pub fn insert_new(&self, tokens: SessionTokens) -> String {
        let session_id = new_session_id();
        self.insert_with_id(&session_id, tokens);
        session_id
    }

    /// Stores tokens under a caller-chosen id (dev seeding).
    pub fn insert_with_id(&self, session_id: &str, tokens: SessionTokens) {
        let now = unix_now();
        let ttl = i64::try_from(self.ttl.as_secs()).unwrap_or(SESSION_TTL_SECONDS);
        let mut inner = lock_inner(&self.inner);
        purge(&mut inner, now);
        inner.last_purge = now;
        inner.order.retain(|existing| existing != session_id);
        inner.records.insert(
            session_id.to_string(),
            Record {
                tokens,
                expires_at: now.saturating_add(ttl),
            },
        );
        inner.order.push_back(session_id.to_string());
        while inner.records.len() > self.max {
            if let Some(oldest) = inner.order.pop_front() {
                inner.records.remove(&oldest);
            } else {
                break;
            }
        }
    }

    /// Looks up the tokens of a live session.
    #[must_use]
    pub fn tokens(&self, session_id: &str) -> Option<SessionTokens> {
        let now = unix_now();
        let mut inner = lock_inner(&self.inner);
        maybe_purge(&mut inner, now);
        inner
            .records
            .get(session_id)
            .and_then(|record| (record.expires_at > now).then(|| record.tokens.clone()))
    }

    /// Removes a session (logout / rotation).
    pub fn remove(&self, session_id: &str) {
        let mut inner = lock_inner(&self.inner);
        inner.records.remove(session_id);
        inner.order.retain(|existing| existing != session_id);
    }
}

impl Default for MemorySessions {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::epoch_check::SessionStore for MemorySessions {
    fn tokens(&self, session_id: &str) -> Option<SessionTokens> {
        MemorySessions::tokens(self, session_id)
    }

    fn create_session(&self, tokens: SessionTokens) -> Option<String> {
        Some(self.insert_new(tokens))
    }

    fn rotate_if_current(
        &self,
        session_id: &str,
        current_refresh: &str,
        tokens: SessionTokens,
    ) -> bool {
        if current_refresh.is_empty() {
            return false;
        }
        let now = unix_now();
        let mut inner = lock_inner(&self.inner);
        purge(&mut inner, now);
        inner.last_purge = now;
        let Some(record) = inner.records.get_mut(session_id) else {
            return false;
        };
        if record.expires_at <= now || record.tokens.refresh_token != current_refresh {
            return false;
        }
        record.tokens = tokens;
        true
    }

    fn remove_session(&self, session_id: &str) -> bool {
        let mut inner = lock_inner(&self.inner);
        let existed = inner.records.remove(session_id).is_some();
        inner.order.retain(|existing| existing != session_id);
        existed
    }
}

impl fmt::Debug for MemorySessions {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MemorySessions")
            .field("ttl", &self.ttl)
            .field("max", &self.max)
            .finish_non_exhaustive()
    }
}

/// Shared Redis session registry for restarts and multiple shell instances.
///
/// The [`SessionStore`](crate::epoch_check::SessionStore) port is synchronous,
/// so the adapter keeps one short-timeout [`redis::Connection`] behind a mutex
/// and reconnects lazily after an I/O failure. Redis errors fail closed:
/// lookups answer `None`, writes answer `false`, and rotation does not happen.
pub struct RedisSessions {
    client: redis::Client,
    connection: Mutex<Option<redis::Connection>>,
    ttl_seconds: u64,
}

impl RedisSessions {
    /// Connects to `url` (e.g. `redis://127.0.0.1:6379/0`) and verifies the
    /// server answers before returning.
    ///
    /// # Errors
    ///
    /// Returns [`RedisSessionsError::Unavailable`] for a malformed URL, an
    /// unreachable server or a failed handshake. The error carries only the
    /// Redis error category, never the URL (which may hold credentials).
    pub fn connect(url: &str) -> Result<Self, RedisSessionsError> {
        let client = redis::Client::open(url).map_err(map_redis_error)?;
        let sessions = Self::with_client(client);
        let connection = sessions.open_connection().map_err(map_redis_error)?;
        *sessions.lock_connection() = Some(connection);
        Ok(sessions)
    }

    fn with_client(client: redis::Client) -> Self {
        Self {
            client,
            connection: Mutex::new(None),
            // `SESSION_TTL_SECONDS` is a positive constant (30 days).
            ttl_seconds: u64::try_from(SESSION_TTL_SECONDS).unwrap_or(2_592_000),
        }
    }

    fn lock_connection(&self) -> MutexGuard<'_, Option<redis::Connection>> {
        match self.connection.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn open_connection(&self) -> redis::RedisResult<redis::Connection> {
        let mut connection = self
            .client
            .get_connection_with_timeout(SESSION_REDIS_TIMEOUT)?;
        // `get_connection_with_timeout` clears its timeout after setup; keep
        // every later command bounded so a stalled server cannot pin a worker.
        connection.set_read_timeout(Some(SESSION_REDIS_TIMEOUT))?;
        connection.set_write_timeout(Some(SESSION_REDIS_TIMEOUT))?;
        let _pong: String = redis::cmd("PING").query(&mut connection)?;
        Ok(connection)
    }

    /// Runs one Redis command on the shared connection with a single reconnect
    /// attempt for I/O failures; any other failure fails closed with `None`.
    ///
    /// The command is synchronous and may block up to the connect/read timeout
    /// (500 ms), so on a multi-thread Tokio runtime it runs inside
    /// `block_in_place` to keep the worker's other tasks moving; single-thread
    /// runtimes (tests) call it directly.
    fn execute<T>(
        &self,
        mut operation: impl FnMut(&mut redis::Connection) -> redis::RedisResult<T>,
    ) -> Option<T> {
        let mut run = || {
            let mut guard = self.lock_connection();
            for attempt in 0..2 {
                if guard.is_none() {
                    match self.open_connection() {
                        Ok(connection) => *guard = Some(connection),
                        Err(error) => {
                            eprintln!("session redis connect failed: {:?}", error.kind());
                            return None;
                        }
                    }
                }
                let result = {
                    let connection = (*guard).as_mut()?;
                    operation(connection)
                };
                match result {
                    Ok(value) => return Some(value),
                    Err(error) => {
                        let retryable = error.is_io_error();
                        *guard = None;
                        if !retryable || attempt > 0 {
                            eprintln!("session redis command failed: {:?}", error.kind());
                            return None;
                        }
                    }
                }
            }
            None
        };
        match tokio::runtime::Handle::try_current() {
            Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
                tokio::task::block_in_place(run)
            }
            _ => run(),
        }
    }
}

impl fmt::Debug for RedisSessions {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RedisSessions")
            .field("prefix", &SESSION_REDIS_PREFIX)
            .field("ttl_seconds", &self.ttl_seconds)
            .finish_non_exhaustive()
    }
}

impl crate::epoch_check::SessionStore for RedisSessions {
    fn tokens(&self, session_id: &str) -> Option<SessionTokens> {
        if session_id.is_empty() {
            return None;
        }
        let key = session_key(session_id);
        let raw: Option<Vec<u8>> =
            self.execute(|connection| redis::cmd("GET").arg(&key).query(connection))?;
        decode_tokens(raw?.as_slice())
    }

    fn create_session(&self, tokens: SessionTokens) -> Option<String> {
        let value = encode_tokens(&tokens)?;
        let ttl = self.ttl_seconds;
        for _ in 0..CREATE_SESSION_ATTEMPTS {
            let session_id = new_session_id();
            let key = session_key(&session_id);
            let stored: Option<String> = self.execute(|connection| {
                redis::cmd("SET")
                    .arg(&key)
                    .arg(&value)
                    .arg("NX")
                    .arg("EX")
                    .arg(ttl)
                    .query(connection)
            })?;
            if stored.is_some() {
                return Some(session_id);
            }
        }
        None
    }

    fn rotate_if_current(
        &self,
        session_id: &str,
        current_refresh: &str,
        tokens: SessionTokens,
    ) -> bool {
        if session_id.is_empty() || current_refresh.is_empty() {
            return false;
        }
        let Some(value) = encode_tokens(&tokens) else {
            return false;
        };
        let key = session_key(session_id);
        let ttl = self.ttl_seconds;
        let rotated: Option<i64> = self.execute(|connection| {
            redis::cmd("EVAL")
                .arg(ROTATE_IF_CURRENT_SCRIPT)
                .arg(1)
                .arg(&key)
                .arg(current_refresh)
                .arg(&value)
                .arg(ttl)
                .query(connection)
        });
        matches!(rotated, Some(1))
    }

    fn remove_session(&self, session_id: &str) -> bool {
        if session_id.is_empty() {
            return false;
        }
        let key = session_key(session_id);
        let removed: Option<i64> =
            self.execute(|connection| redis::cmd("DEL").arg(&key).query(connection));
        matches!(removed, Some(count) if count > 0)
    }
}

/// Compare-and-swap for session rotation: only a stored record whose current
/// refresh token matches `ARGV[1]` is replaced (with a refreshed TTL).
const ROTATE_IF_CURRENT_SCRIPT: &str = concat!(
    "local raw = redis.call('GET', KEYS[1]) ",
    "if not raw then return 0 end ",
    "local ok, current = pcall(cjson.decode, raw) ",
    "if not ok or type(current) ~= 'table' or current.refresh_token ~= ARGV[1] then return 0 end ",
    "redis.call('SET', KEYS[1], ARGV[2], 'EX', ARGV[3]) ",
    "return 1"
);

/// Redis session-store failure. Never carries token material or credentials.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum RedisSessionsError {
    /// The store could not be opened or did not answer; startup fails closed.
    #[error("session store unavailable: {0}")]
    Unavailable(String),
}

fn map_redis_error(error: redis::RedisError) -> RedisSessionsError {
    // `kind` is a category; the raw error can echo the connection URL.
    RedisSessionsError::Unavailable(format!("{:?}", error.kind()))
}

fn session_key(session_id: &str) -> String {
    format!("{SESSION_REDIS_PREFIX}:{session_id}")
}

fn encode_tokens(tokens: &SessionTokens) -> Option<String> {
    serde_json::to_string(tokens).ok()
}

fn decode_tokens(raw: &[u8]) -> Option<SessionTokens> {
    serde_json::from_slice(raw).ok()
}

fn purge(inner: &mut Inner, now: i64) {
    let expired: std::collections::HashSet<String> = inner
        .records
        .iter()
        .filter(|(_, record)| record.expires_at <= now)
        .map(|(id, _)| id.clone())
        .collect();
    if expired.is_empty() {
        return;
    }
    for id in &expired {
        inner.records.remove(id);
    }
    inner.order.retain(|existing| !expired.contains(existing));
}

fn maybe_purge(inner: &mut Inner, now: i64) {
    if now.saturating_sub(inner.last_purge) >= PURGE_INTERVAL_SECONDS {
        purge(inner, now);
        inner.last_purge = now;
    }
}

fn new_session_id() -> String {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).expect("os rng");
    data_encoding::BASE64URL_NOPAD.encode(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(access: &str) -> SessionTokens {
        SessionTokens {
            access_token: access.to_string(),
            refresh_token: format!("refresh-{access}"),
            expires_at: unix_now() + 600,
        }
    }

    #[test]
    fn fresh_sessions_resolve_and_are_unique() {
        let sessions = MemorySessions::new();
        let first = sessions.insert_new(tokens("a"));
        let second = sessions.insert_new(tokens("b"));
        assert_ne!(first, second);
        assert_eq!(
            sessions.tokens(&first).map(|tokens| tokens.access_token),
            Some("a".to_string())
        );
        assert_eq!(
            sessions.tokens(&second).map(|tokens| tokens.access_token),
            Some("b".to_string())
        );
    }

    #[test]
    fn unknown_and_removed_sessions_do_not_resolve() {
        let sessions = MemorySessions::new();
        let id = sessions.insert_new(tokens("a"));
        sessions.remove(&id);
        assert!(sessions.tokens(&id).is_none());
        assert!(sessions.tokens("missing").is_none());
    }

    #[test]
    fn expired_sessions_are_purged_on_access() {
        let sessions = MemorySessions::with_limits(Duration::ZERO, 8);
        let id = sessions.insert_new(tokens("a"));
        assert!(sessions.tokens(&id).is_none());
    }

    #[test]
    fn poisoned_registry_lock_recovers_instead_of_failing_every_lookup() {
        let sessions = std::sync::Arc::new(MemorySessions::new());
        let poisoner = std::sync::Arc::clone(&sessions);
        let _ = std::thread::spawn(move || {
            let _guard = poisoner.inner.lock().expect("first lock is healthy");
            panic!("poison the registry lock");
        })
        .join();
        let id = sessions.insert_new(tokens("a"));
        assert_eq!(
            sessions.tokens(&id).map(|tokens| tokens.access_token),
            Some("a".to_string())
        );
    }

    #[test]
    fn the_registry_is_capped_and_evicts_the_oldest() {
        let sessions = MemorySessions::with_limits(Duration::from_secs(60), 2);
        let first = sessions.insert_new(tokens("a"));
        let second = sessions.insert_new(tokens("b"));
        let third = sessions.insert_new(tokens("c"));
        assert!(sessions.tokens(&first).is_none());
        assert!(sessions.tokens(&second).is_some());
        assert!(sessions.tokens(&third).is_some());
    }

    #[test]
    fn debug_never_prints_token_material() {
        let sessions = MemorySessions::new();
        let rendered = format!("{sessions:?}");
        assert!(!rendered.contains("refresh"));
        let tokens = tokens("secret-access");
        let rendered = format!("{tokens:?}");
        assert!(!rendered.contains("secret-access"));
    }

    #[test]
    fn rotation_replaces_the_pair_only_for_the_current_refresh_token() {
        use crate::epoch_check::SessionStore;

        let sessions = MemorySessions::new();
        let id = sessions.insert_new(tokens("a"));

        assert!(!sessions.rotate_if_current(&id, "stale-refresh", tokens("b")));
        assert_eq!(
            sessions.tokens(&id).map(|tokens| tokens.access_token),
            Some("a".to_string())
        );

        assert!(sessions.rotate_if_current(&id, "refresh-a", tokens("b")));
        assert_eq!(
            sessions.tokens(&id).map(|tokens| tokens.access_token),
            Some("b".to_string())
        );

        // The rotated family admits exactly one winner: the old token is gone.
        assert!(!sessions.rotate_if_current(&id, "refresh-a", tokens("c")));
        assert!(sessions.rotate_if_current(&id, "refresh-b", tokens("c")));
        assert!(!sessions.rotate_if_current("missing", "refresh-c", tokens("d")));
        assert!(!sessions.rotate_if_current(&id, "", tokens("d")));
    }

    #[test]
    fn session_removal_reports_what_it_removed() {
        use crate::epoch_check::SessionStore;

        let sessions = MemorySessions::new();
        let id = sessions.insert_new(tokens("a"));
        assert!(sessions.remove_session(&id));
        assert!(!sessions.remove_session(&id));
        assert!(sessions.tokens(&id).is_none());

        let id = sessions.insert_new(tokens("b"));
        assert!(sessions.remove_session(&id));
        assert!(sessions.tokens(&id).is_none());
    }

    #[test]
    fn an_expired_session_cannot_be_rotated_back_to_life() {
        use crate::epoch_check::SessionStore;

        let sessions = MemorySessions::with_limits(Duration::ZERO, 8);
        let id = sessions.insert_new(tokens("a"));
        assert!(!sessions.rotate_if_current(&id, "refresh-a", tokens("b")));
        assert!(sessions.tokens(&id).is_none());
    }

    #[test]
    fn redis_wire_format_round_trips_session_tokens() {
        let pair = SessionTokens {
            access_token: "access-secret".to_string(),
            refresh_token: "refresh-secret".to_string(),
            expires_at: 1_700_000_000,
        };
        let encoded = encode_tokens(&pair).expect("encode");
        let fields: serde_json::Value = serde_json::from_str(&encoded).expect("json");
        assert_eq!(fields["access_token"], "access-secret");
        assert_eq!(fields["refresh_token"], "refresh-secret");
        assert_eq!(fields["expires_at"], 1_700_000_000);
        assert_eq!(decode_tokens(encoded.as_bytes()), Some(pair));
    }

    #[test]
    fn malformed_redis_values_are_classified_as_absent() {
        assert!(decode_tokens(b"").is_none());
        assert!(decode_tokens(b"not-json").is_none());
        assert!(decode_tokens(b"{}").is_none());
        assert!(
            decode_tokens(br#"{"access_token":"a","refresh_token":"r","expires_at":"soon"}"#)
                .is_none()
        );
        assert!(
            decode_tokens(
                br#"{"access_token":"a","refresh_token":"r","expires_at":1,"extra":true}"#
            )
            .is_none()
        );
        assert!(
            decode_tokens(br#"{"access_token":"a","refresh_token":"r","expires_at":1}"#).is_some()
        );
    }

    #[test]
    fn redis_keys_are_namespaced_under_the_shared_prefix() {
        let sessions = RedisSessions::with_client(
            redis::Client::open("redis://127.0.0.1:6379/0").expect("client"),
        );
        assert_eq!(
            sessions.ttl_seconds,
            u64::try_from(SESSION_TTL_SECONDS).expect("positive ttl")
        );
        assert_eq!(session_key("opaque-id"), "flora:sessions:opaque-id");
        let rendered = format!("{sessions:?}");
        assert!(rendered.contains(SESSION_REDIS_PREFIX));
    }

    #[test]
    fn redis_debug_never_prints_url_or_token_material() {
        let sessions = RedisSessions::with_client(
            redis::Client::open("redis://user:super-secret-password@127.0.0.1:6379/0")
                .expect("client"),
        );
        let rendered = format!("{sessions:?}");
        assert!(!rendered.contains("super-secret-password"));
        assert!(!rendered.contains("user:"));
        assert!(!rendered.contains("127.0.0.1"));
    }

    #[test]
    fn malformed_redis_urls_map_to_unavailable_without_echoing_the_url() {
        let error =
            RedisSessions::connect("definitely-not-a-redis-url").expect_err("malformed url");
        assert!(matches!(error, RedisSessionsError::Unavailable(_)));
        let rendered = format!("{error:?}");
        assert!(!rendered.contains("definitely-not-a-redis-url"));
    }

    #[test]
    fn redis_guards_empty_ids_and_refresh_tokens_before_touching_redis() {
        use crate::epoch_check::SessionStore;

        let sessions = RedisSessions::with_client(
            redis::Client::open("redis://127.0.0.1:6379/0").expect("client"),
        );
        assert!(sessions.tokens("").is_none());
        assert!(!sessions.remove_session(""));
        assert!(!sessions.rotate_if_current("", "refresh-a", tokens("b")));
        assert!(!sessions.rotate_if_current("id", "", tokens("b")));
    }

    #[test]
    fn redis_adapter_is_shared_and_atomic_when_configured() {
        use crate::epoch_check::SessionStore;

        let Ok(url) = std::env::var("FLORA_SESSION_REDIS_URL") else {
            eprintln!(
                "FLORA_SESSION_REDIS_URL not set: Redis session store test skipped (dev/human residual)"
            );
            return;
        };
        let first = RedisSessions::connect(&url).expect("first");
        let second = RedisSessions::connect(&url).expect("second");

        let initial = SessionTokens {
            access_token: "access-a".to_string(),
            refresh_token: "refresh-a".to_string(),
            expires_at: unix_now() + 600,
        };
        let id = first.create_session(initial.clone()).expect("create");
        assert!(!id.is_empty());
        assert_eq!(second.tokens(&id), Some(initial.clone()));

        let extra_id = second
            .create_session(tokens("second-session"))
            .expect("create second");
        assert_ne!(id, extra_id);
        assert_eq!(
            first.tokens(&extra_id).map(|pair| pair.access_token),
            Some("second-session".to_string())
        );
        assert!(first.remove_session(&extra_id));

        // The record carries the operational TTL.
        let client = redis::Client::open(url.as_str()).expect("client");
        let mut raw = client
            .get_connection_with_timeout(SESSION_REDIS_TIMEOUT)
            .expect("raw connection");
        let ttl: i64 = redis::cmd("TTL")
            .arg(session_key(&id))
            .query(&mut raw)
            .expect("ttl");
        assert!(ttl > 0 && ttl <= SESSION_TTL_SECONDS, "ttl={ttl}");

        let rotated = SessionTokens {
            access_token: "access-b".to_string(),
            refresh_token: "refresh-b".to_string(),
            expires_at: unix_now() + 600,
        };
        assert!(!second.rotate_if_current(&id, "stale-refresh", rotated.clone()));
        assert!(second.rotate_if_current(&id, "refresh-a", rotated.clone()));
        assert_eq!(first.tokens(&id), Some(rotated.clone()));
        // One winner per rotated family: the old refresh token is gone.
        assert!(!first.rotate_if_current(&id, "refresh-a", initial.clone()));
        assert_eq!(first.tokens(&id), Some(rotated));

        assert!(second.remove_session(&id));
        assert!(!first.remove_session(&id));
        assert!(first.tokens(&id).is_none());
    }
}
