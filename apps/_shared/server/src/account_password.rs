//! In-memory handoff of the account password proven at sign-in.
//!
//! The shell login form is a no-JS `POST`, so the browser never holds the
//! account password the messaging origin needs to restore the FSCP key backup
//! on a fresh browser. The shell keeps the proven password in process memory
//! for a short TTL (mirroring Android's `FscpV2AccountPasswordStore`) and hands
//! it to the messaging origin through the bridge-authorized
//! `POST /api/fscp/account-password`. The value is never persisted, logged or
//! exposed to shell pages; every removal zeroizes it.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard};

use zeroize::Zeroizing;

use crate::service_jwt::unix_now;

/// Handoff lifetime after sign-in, seconds (Android `FscpV2AccountPasswordStore`).
pub const ACCOUNT_PASSWORD_TTL_SECONDS: i64 = 300;

/// Maximum live handoff records kept before the oldest is evicted.
pub const MAX_ACCOUNT_PASSWORDS: usize = 1024;

/// Key prefix that keeps pending registration passwords apart from session entries.
const PENDING_REGISTRATION_PREFIX: &str = "registration:";

struct Entry {
    password: Zeroizing<String>,
    expires_at: i64,
}

struct Inner {
    entries: HashMap<String, Entry>,
    order: VecDeque<String>,
}

/// Bounded per-session store of sign-in passwords awaiting the key restore.
pub struct AccountPasswordHandoff {
    inner: Mutex<Inner>,
    ttl_seconds: i64,
}

fn lock_inner(inner: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    // The store holds only password handoffs; recover from a poisoned lock
    // instead of disabling the key restore for every later sign-in.
    inner
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Default for AccountPasswordHandoff {
    fn default() -> Self {
        Self::new()
    }
}

impl AccountPasswordHandoff {
    /// Store with the operational TTL and cap.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                entries: HashMap::new(),
                order: VecDeque::new(),
            }),
            ttl_seconds: ACCOUNT_PASSWORD_TTL_SECONDS,
        }
    }

    /// Store with an explicit TTL (tests, bounded deployments).
    #[must_use]
    pub fn with_ttl(ttl_seconds: i64) -> Self {
        Self {
            inner: Mutex::new(Inner {
                entries: HashMap::new(),
                order: VecDeque::new(),
            }),
            ttl_seconds,
        }
    }

    /// Records the password proven by a fresh sign-in under `session_id`.
    ///
    /// A blank password drops any previous record for the session.
    pub fn remember(&self, session_id: &str, password: &str) {
        if session_id.is_empty() {
            return;
        }
        let now = unix_now();
        let mut inner = lock_inner(&self.inner);
        purge(&mut inner, now);
        if password.trim().is_empty() {
            inner.remove(session_id);
            return;
        }
        inner.order.retain(|existing| existing != session_id);
        inner.entries.insert(
            session_id.to_string(),
            Entry {
                password: Zeroizing::new(password.to_string()),
                expires_at: now.saturating_add(self.ttl_seconds),
            },
        );
        inner.order.push_back(session_id.to_string());
        while inner.entries.len() > MAX_ACCOUNT_PASSWORDS {
            match inner.order.pop_front() {
                Some(oldest) => {
                    inner.entries.remove(&oldest);
                }
                None => break,
            }
        }
    }

    /// Returns the live password of `session_id`, if one is still fresh.
    #[must_use]
    pub fn peek(&self, session_id: &str) -> Option<String> {
        if session_id.is_empty() {
            return None;
        }
        let now = unix_now();
        let mut inner = lock_inner(&self.inner);
        purge(&mut inner, now);
        inner
            .entries
            .get(session_id)
            .map(|entry| entry.password.as_str().to_string())
    }

    /// Drops the session's password (logout, session teardown).
    pub fn forget(&self, session_id: &str) {
        let mut inner = lock_inner(&self.inner);
        inner.remove(session_id);
    }

    /// Records the password proven by the registration form until the email
    /// code signs the account in (Android remembers it at sign-up as well).
    pub fn remember_pending_registration(&self, verification_token: &str, password: &str) {
        if verification_token.is_empty() {
            return;
        }
        let key = format!("{PENDING_REGISTRATION_PREFIX}{verification_token}");
        self.remember(&key, password);
    }

    /// Consumes the pending registration password of `verification_token`.
    #[must_use]
    pub fn take_pending_registration(&self, verification_token: &str) -> Option<Zeroizing<String>> {
        if verification_token.is_empty() {
            return None;
        }
        let key = format!("{PENDING_REGISTRATION_PREFIX}{verification_token}");
        let now = unix_now();
        let mut inner = lock_inner(&self.inner);
        purge(&mut inner, now);
        inner.order.retain(|existing| existing != &key);
        inner.entries.remove(&key).map(|entry| entry.password)
    }
}

impl Inner {
    fn remove(&mut self, session_id: &str) {
        // Dropping the `Zeroizing<String>` wipes the password bytes.
        self.entries.remove(session_id);
        self.order.retain(|existing| existing != session_id);
    }
}

fn purge(inner: &mut Inner, now: i64) {
    if inner.entries.is_empty() {
        return;
    }
    let expired: Vec<String> = inner
        .entries
        .iter()
        .filter(|(_, entry)| entry.expires_at <= now)
        .map(|(session_id, _)| session_id.clone())
        .collect();
    for session_id in expired {
        inner.remove(&session_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remember_and_peek_round_trip() {
        let store = AccountPasswordHandoff::new();
        store.remember("session-1", "  Secret-Pass 1 ");
        assert_eq!(store.peek("session-1").as_deref(), Some("  Secret-Pass 1 "));
        assert_eq!(store.peek("session-2"), None);
        assert_eq!(store.peek(""), None);
    }

    #[test]
    fn forget_drops_the_record() {
        let store = AccountPasswordHandoff::new();
        store.remember("session-1", "Secret-Pass-1");
        store.forget("session-1");
        assert_eq!(store.peek("session-1"), None);
    }

    #[test]
    fn blank_remember_drops_the_previous_record() {
        let store = AccountPasswordHandoff::new();
        store.remember("session-1", "Secret-Pass-1");
        store.remember("session-1", "   ");
        assert_eq!(store.peek("session-1"), None);
    }

    #[test]
    fn expired_records_are_not_returned() {
        let store = AccountPasswordHandoff::with_ttl(0);
        store.remember("session-1", "Secret-Pass-1");
        assert_eq!(store.peek("session-1"), None);
    }

    #[test]
    fn pending_registration_password_is_taken_once() {
        let store = AccountPasswordHandoff::new();
        store.remember_pending_registration("verify-1", "Secret-Pass-1");
        assert_eq!(
            store
                .take_pending_registration("verify-1")
                .as_deref()
                .map(String::as_str),
            Some("Secret-Pass-1")
        );
        assert!(store.take_pending_registration("verify-1").is_none());
        assert!(store.peek("verify-1").is_none());
    }

    #[test]
    fn expired_pending_registration_password_is_dropped() {
        let store = AccountPasswordHandoff::with_ttl(0);
        store.remember_pending_registration("verify-1", "Secret-Pass-1");
        assert!(store.take_pending_registration("verify-1").is_none());
    }

    #[test]
    fn re_remember_moves_the_session_to_the_fresh_end() {
        let store = AccountPasswordHandoff::new();
        store.remember("session-1", "first");
        store.remember("session-2", "second");
        store.remember("session-1", "third");
        assert_eq!(store.peek("session-1").as_deref(), Some("third"));
        assert_eq!(store.peek("session-2").as_deref(), Some("second"));
    }
}
