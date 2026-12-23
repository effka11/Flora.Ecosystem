//! Shell-owned session registry (`token_lifecycle.md`, `web_upstream_trust.md` §1).
//!
//! The browser cookie carries only an opaque session id; access and refresh
//! tokens stay server-side. `MemorySessions` is the single-node/dev store: it
//! purges expired records on access, caps the registry and never exposes token
//! material through `Debug`. A shared Redis store is the multi-instance
//! deployment prerequisite (P4-2b Redis HA), not a second contract.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::Mutex;
use std::time::Duration;

use crate::service_jwt::unix_now;

/// Operational session lifetime (refresh-cookie `Max-Age`).
///
/// Access-token refresh/rotation is a separate step: until it lands, an expired
/// access token simply fails the epoch-check/session lookups.
pub const SESSION_TTL_SECONDS: i64 = 30 * 24 * 60 * 60;

/// Maximum records kept by the in-memory registry before the oldest is evicted.
pub const MAX_SESSIONS: usize = 100_000;

/// Server-side token pair bound to one opaque session id.
#[derive(Clone, PartialEq, Eq)]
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
}

impl MemorySessions {
    /// Registry with the operational TTL and cap.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                records: HashMap::new(),
                order: VecDeque::new(),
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
            }),
            ttl,
            max: max.max(1),
        }
    }

    /// Stores tokens under a fresh opaque id and returns the id.
    ///
    /// # Panics
    ///
    /// Panics only if the registry lock was poisoned by a panicking holder.
    #[must_use]
    pub fn insert_new(&self, tokens: SessionTokens) -> String {
        let session_id = new_session_id();
        self.insert_with_id(&session_id, tokens);
        session_id
    }

    /// Stores tokens under a caller-chosen id (dev seeding).
    ///
    /// # Panics
    ///
    /// Panics only if the registry lock was poisoned by a panicking holder.
    pub fn insert_with_id(&self, session_id: &str, tokens: SessionTokens) {
        let now = unix_now();
        let ttl = i64::try_from(self.ttl.as_secs()).unwrap_or(SESSION_TTL_SECONDS);
        let mut inner = self.inner.lock().expect("session registry lock");
        purge(&mut inner, now);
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
    ///
    /// # Panics
    ///
    /// Panics only if the registry lock was poisoned by a panicking holder.
    #[must_use]
    pub fn tokens(&self, session_id: &str) -> Option<SessionTokens> {
        let now = unix_now();
        let mut inner = self.inner.lock().expect("session registry lock");
        purge(&mut inner, now);
        inner
            .records
            .get(session_id)
            .map(|record| record.tokens.clone())
    }

    /// Removes a session (logout / rotation).
    pub fn remove(&self, session_id: &str) {
        let mut inner = self.inner.lock().expect("session registry lock");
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
        let mut inner = self.inner.lock().expect("session registry lock");
        purge(&mut inner, now);
        let Some(record) = inner.records.get_mut(session_id) else {
            return false;
        };
        if record.tokens.refresh_token != current_refresh {
            return false;
        }
        record.tokens = tokens;
        true
    }

    fn remove_session(&self, session_id: &str) -> bool {
        let mut inner = self.inner.lock().expect("session registry lock");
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

fn purge(inner: &mut Inner, now: i64) {
    let expired: Vec<String> = inner
        .records
        .iter()
        .filter(|(_, record)| record.expires_at <= now)
        .map(|(id, _)| id.clone())
        .collect();
    for id in expired {
        inner.records.remove(&id);
        inner.order.retain(|existing| existing != &id);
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
}
