//! Native token-store seam.

use flora_client::{SessionTokens, TokenStore, TokenStoreError};

/// In-process [`TokenStore`] used by the FFI skeleton and tests.
///
/// The pair lives on the Rust heap only: nothing is persisted, so a process restart is a session
/// loss and never a silent plaintext write (`token_lifecycle.md` §1). The OS keystore adapter
/// (Android Keystore/StrongBox, iOS keychain) is host glue and implements the same port at W9a;
/// the core never learns which store backs it.
#[derive(Debug, Default)]
pub struct MemoryTokenStore {
    tokens: Option<SessionTokens>,
}

impl MemoryTokenStore {
    /// An empty store.
    #[must_use]
    pub const fn new() -> Self {
        Self { tokens: None }
    }

    /// Whether the store currently holds a pair.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.tokens.is_none()
    }
}

impl TokenStore for MemoryTokenStore {
    fn load(&self) -> Option<SessionTokens> {
        self.tokens.as_ref().map(|tokens| {
            SessionTokens::new(
                tokens.access().to_owned(),
                tokens.refresh().to_owned(),
                tokens.expires_at_ms(),
            )
        })
    }

    fn store(&mut self, tokens: SessionTokens) -> Result<(), TokenStoreError> {
        self.tokens = Some(tokens);
        Ok(())
    }

    fn clear(&mut self) -> Result<(), TokenStoreError> {
        self.tokens = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens() -> SessionTokens {
        SessionTokens::new("access-1".to_owned(), "refresh-1".to_owned(), 42)
    }

    #[test]
    fn the_memory_store_round_trips_the_pair() {
        let mut store = MemoryTokenStore::new();
        assert!(store.is_empty());
        assert!(store.load().is_none());

        store
            .store(tokens())
            .expect("the memory store accepts a write");
        let loaded = store.load().expect("the pair survives the round trip");
        assert_eq!(loaded.access(), "access-1");
        assert_eq!(loaded.refresh(), "refresh-1");
        assert_eq!(loaded.expires_at_ms(), 42);

        store.clear().expect("the memory store clears");
        assert!(store.is_empty());
    }

    #[test]
    fn clearing_twice_is_idempotent() {
        let mut store = MemoryTokenStore::new();
        store.clear().expect("an empty store clears");
        store.store(tokens()).expect("a write lands");
        store.clear().expect("the first clear lands");
        store.clear().expect("the second clear is a no-op");
        assert!(store.is_empty());
    }
}
