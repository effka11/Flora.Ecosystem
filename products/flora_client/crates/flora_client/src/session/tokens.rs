//! Native token ownership: `TokenStore` and `SessionTransport`.
//!
//! Compiled only with the `native-session` feature. Web never enables it
//! (`token_lifecycle.md` §1: `flora-client` on web is token-free and has no token store), so the
//! wasm profiles cannot even name these types. The native adapter (`flora-client-ffi`, W9a) backs
//! [`TokenStore`] with the OS secure store and reports the session state through
//! [`crate::SessionController`].

use std::fmt;

use zeroize::Zeroizing;

/// The access/refresh pair the native core owns.
///
/// Both strings zero their memory on drop, and `Debug` is redacted so a token cannot reach a log,
/// a panic message or the bridge. Read the values only where the request is built.
pub struct SessionTokens {
    access: Zeroizing<String>,
    refresh: Zeroizing<String>,
    expires_at_ms: u64,
}

impl SessionTokens {
    /// Build the pair the auth response carried.
    #[must_use]
    pub fn new(access: String, refresh: String, expires_at_ms: u64) -> Self {
        Self {
            access: Zeroizing::new(access),
            refresh: Zeroizing::new(refresh),
            expires_at_ms,
        }
    }

    /// Access token value.
    #[must_use]
    pub fn access(&self) -> &str {
        self.access.as_str()
    }

    /// Refresh token value.
    #[must_use]
    pub fn refresh(&self) -> &str {
        self.refresh.as_str()
    }

    /// Access-token expiry, milliseconds since the Unix epoch.
    #[must_use]
    pub const fn expires_at_ms(&self) -> u64 {
        self.expires_at_ms
    }
}

impl fmt::Debug for SessionTokens {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SessionTokens")
            .field("access", &"<redacted>")
            .field("refresh", &"<redacted>")
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

/// Why the secure store refused an operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TokenStoreError {
    /// The platform keystore is unavailable (locked, revoked, unsupported).
    #[error("secure store unavailable")]
    Unavailable,
}

/// Platform token storage.
///
/// The native adapter implements it over Android Keystore/StrongBox or the iOS keychain; the store
/// is the only place the pair survives a process restart. A failed write must surface, because the
/// session would otherwise be lost silently on the next launch.
pub trait TokenStore {
    /// The stored pair, if the store has one.
    fn load(&self) -> Option<SessionTokens>;

    /// Replace the stored pair.
    ///
    /// # Errors
    ///
    /// [`TokenStoreError::Unavailable`] when the platform keystore refuses the write.
    fn store(&mut self, tokens: SessionTokens) -> Result<(), TokenStoreError>;

    /// Remove the pair (sign-out, account switch, reinstall).
    ///
    /// # Errors
    ///
    /// [`TokenStoreError::Unavailable`] when the platform keystore refuses the wipe.
    fn clear(&mut self) -> Result<(), TokenStoreError>;
}

/// How the platform authorizes a request with the tokens it owns.
pub trait SessionTransport {
    /// Header value for the next request (`Authorization`), or `None` when the platform uses a
    /// cookie instead.
    fn authorization(&self, tokens: &SessionTokens) -> Option<String>;
}

/// Bearer transport of the native public listener.
///
/// DPoP proof binding (`token_lifecycle.md` §3) is P7-1: it replaces this header with a proof, and
/// the state machine above does not change.
#[derive(Debug, Default, Clone, Copy)]
pub struct BearerSessionTransport;

impl SessionTransport for BearerSessionTransport {
    fn authorization(&self, tokens: &SessionTokens) -> Option<String> {
        Some(format!("Bearer {}", tokens.access()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In-memory stand-in for the OS secure store, including its failure mode.
    #[derive(Default)]
    struct MockSecureStore {
        pair: Option<SessionTokens>,
        unavailable: bool,
    }

    impl TokenStore for MockSecureStore {
        fn load(&self) -> Option<SessionTokens> {
            self.pair.as_ref().map(|tokens| {
                SessionTokens::new(
                    tokens.access().to_owned(),
                    tokens.refresh().to_owned(),
                    tokens.expires_at_ms(),
                )
            })
        }

        fn store(&mut self, tokens: SessionTokens) -> Result<(), TokenStoreError> {
            if self.unavailable {
                return Err(TokenStoreError::Unavailable);
            }
            self.pair = Some(tokens);
            Ok(())
        }

        fn clear(&mut self) -> Result<(), TokenStoreError> {
            if self.unavailable {
                return Err(TokenStoreError::Unavailable);
            }
            self.pair = None;
            Ok(())
        }
    }

    fn tokens() -> SessionTokens {
        SessionTokens::new("access-1".to_owned(), "refresh-1".to_owned(), 42)
    }

    #[test]
    fn the_mock_secure_store_round_trips_the_pair() {
        let mut store = MockSecureStore::default();
        assert!(store.load().is_none());

        store
            .store(tokens())
            .expect("the mock store accepts a write");
        let loaded = store.load().expect("the pair survives the round trip");
        assert_eq!(loaded.access(), "access-1");
        assert_eq!(loaded.refresh(), "refresh-1");
        assert_eq!(loaded.expires_at_ms(), 42);

        store.clear().expect("the mock store clears");
        assert!(store.load().is_none());
    }

    #[test]
    fn an_unavailable_store_surfaces_instead_of_dropping_the_session() {
        let mut store = MockSecureStore {
            unavailable: true,
            ..MockSecureStore::default()
        };
        assert_eq!(store.store(tokens()), Err(TokenStoreError::Unavailable));
        assert_eq!(store.clear(), Err(TokenStoreError::Unavailable));
    }

    #[test]
    fn debug_never_prints_a_token() {
        let debug = format!("{:?}", tokens());
        assert!(!debug.contains("access-1"), "{debug}");
        assert!(!debug.contains("refresh-1"), "{debug}");
        assert!(debug.contains("<redacted>"));
        assert!(debug.contains("42"), "the expiry is not a secret: {debug}");
    }

    #[test]
    fn the_bearer_transport_wraps_the_access_token() {
        assert_eq!(
            BearerSessionTransport.authorization(&tokens()).as_deref(),
            Some("Bearer access-1")
        );
    }
}
