//! `StateStore` — the persistence seam of [`ClientStateEnvelope`].
//!
//! The adapter owns the storage engine (IndexedDB plus WebCrypto on web, a file or OS store
//! native); this crate owns the format and the revision discipline. Two rules make the split
//! safe:
//!
//! - [`StateStore::write`] must apply [`accept_write`] itself. A stale writer is rejected by
//!   revision, and the read-check-write has to be atomic on the storage engine — a check in the
//!   caller could lose a race between two tabs.
//! - The store is per profile namespace: `account_id`/`profile_id` are supplied to the AEAD by the
//!   adapter, never read from the envelope, so a swapped envelope cannot authenticate.
//!
//! The writer is a domain crate (`flora-client-fscp-state` for `fscp.*`, `flora-client` for
//! `session.meta`); this trait is the operation set they share.

use std::future::Future;

use crate::StateKind;
use crate::envelope::{ClientStateEnvelope, EnvelopeError};

/// Envelope persistence of one profile namespace.
pub trait StateStore {
    /// Error of the backing engine; must carry [`EnvelopeError`] unchanged so a rejection stays
    /// distinguishable from an I/O failure.
    type Error: std::error::Error + From<EnvelopeError> + 'static;

    /// Read the envelope of `kind`, or `None` when the slot is empty.
    ///
    /// An envelope of an unknown newer format version is returned as-is: only the caller knows
    /// whether it can proceed without that kind, and the format check is [`ClientStateEnvelope::check_version`].
    fn read(
        &self,
        kind: StateKind,
    ) -> impl Future<Output = Result<Option<ClientStateEnvelope>, Self::Error>>;

    /// Store `envelope`.
    ///
    /// # Errors
    ///
    /// [`EnvelopeError`] wrapped in [`StateStore::Error`] when [`accept_write`] refuses the write
    /// (unknown format version, kind mismatch, equal or lower revision), plus the engine error.
    fn write(
        &mut self,
        envelope: ClientStateEnvelope,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Remove the envelope of `kind`; an empty slot is not an error.
    fn remove(&mut self, kind: StateKind) -> impl Future<Output = Result<(), Self::Error>>;
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::future::Future;
    use std::pin::pin;
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};
    use std::thread::{self, Thread};

    use super::*;
    use crate::envelope::{Aead, CURRENT_ENVELOPE_VERSION, accept_write};

    struct ThreadWaker(Thread);

    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
        let mut context = Context::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => thread::park(),
            }
        }
    }

    #[derive(Debug)]
    enum MemoryError {
        Envelope(EnvelopeError),
    }

    impl std::fmt::Display for MemoryError {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Self::Envelope(error) => error.fmt(formatter),
            }
        }
    }

    impl std::error::Error for MemoryError {}

    impl From<EnvelopeError> for MemoryError {
        fn from(error: EnvelopeError) -> Self {
            Self::Envelope(error)
        }
    }

    /// In-memory store that enforces the writer contract exactly as an adapter must.
    #[derive(Default)]
    struct MemoryStore {
        slots: RefCell<HashMap<StateKind, ClientStateEnvelope>>,
    }

    impl StateStore for MemoryStore {
        type Error = MemoryError;

        async fn read(&self, kind: StateKind) -> Result<Option<ClientStateEnvelope>, Self::Error> {
            Ok(self.slots.borrow().get(&kind).cloned())
        }

        async fn write(&mut self, envelope: ClientStateEnvelope) -> Result<(), Self::Error> {
            let stored = self.slots.borrow().get(&envelope.kind).cloned();
            accept_write(stored.as_ref(), &envelope)?;
            self.slots.borrow_mut().insert(envelope.kind, envelope);
            Ok(())
        }

        async fn remove(&mut self, kind: StateKind) -> Result<(), Self::Error> {
            self.slots.borrow_mut().remove(&kind);
            Ok(())
        }
    }

    fn envelope(kind: StateKind, revision: u64) -> ClientStateEnvelope {
        ClientStateEnvelope::sealed(
            CURRENT_ENVELOPE_VERSION,
            kind,
            revision,
            "dek-1".to_owned(),
            Aead::XChaCha20Poly1305,
            vec![0x42; 24],
            vec![0x01],
        )
        .expect("24-byte nonce matches XChaCha20")
    }

    #[test]
    fn a_store_round_trips_and_rejects_a_stale_write() {
        let mut store = MemoryStore::default();
        assert_eq!(block_on(store.read(StateKind::FscpSession)).unwrap(), None);

        block_on(store.write(envelope(StateKind::FscpSession, 1))).expect("first write");
        block_on(store.write(envelope(StateKind::FscpSession, 2))).expect("newer wins");
        assert_eq!(
            block_on(store.read(StateKind::FscpSession))
                .unwrap()
                .expect("stored")
                .revision,
            2
        );

        assert!(
            matches!(
                block_on(store.write(envelope(StateKind::FscpSession, 2))),
                Err(MemoryError::Envelope(EnvelopeError::StaleRevision {
                    stored: 2,
                    found: 2,
                }))
            ),
            "an equal revision is refused by the store, not by the caller"
        );

        block_on(store.remove(StateKind::FscpSession)).expect("removal");
        assert_eq!(block_on(store.read(StateKind::FscpSession)).unwrap(), None);
        block_on(store.remove(StateKind::FscpSession)).expect("an empty slot is not an error");
    }

    #[test]
    fn kinds_are_independent_slots() {
        let mut store = MemoryStore::default();
        block_on(store.write(envelope(StateKind::FscpSession, 4))).expect("session");
        block_on(store.write(envelope(StateKind::FscpProfile, 1))).expect("profile");

        assert_eq!(
            block_on(store.read(StateKind::FscpSession))
                .unwrap()
                .expect("session")
                .revision,
            4
        );
        assert_eq!(
            block_on(store.read(StateKind::FscpProfile))
                .unwrap()
                .expect("profile")
                .revision,
            1
        );
    }
}
