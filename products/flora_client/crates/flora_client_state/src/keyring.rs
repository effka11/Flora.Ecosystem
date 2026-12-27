//! Keyring and rotation: the transaction of `client_state_envelope.md` §5.2.
//!
//! [`Keyring`] is the in-memory index `kind -> ClientStateKeyMeta` ("читается целиком при старте;
//! дубликат/неизвестный kind — fail closed"). Persistence lives behind [`KeyMetaStore`], so the
//! same state machine runs over IndexedDB on web and over a file/OS store native.
//!
//! # Rotation transaction
//!
//! [`rotate_kind`] implements the ordered steps of §5.2 and is the only writer of the two meta
//! transitions:
//!
//! 1. read the meta and **verify its MAC** — a tampered record never reaches the envelope;
//! 2. reuse the in-flight transaction when `state == rotating` (crash recovery, §5.3) instead of
//!    starting a second one;
//! 3. otherwise generate the new DEK, wrap it under the KEK and persist `state=rotating`,
//!    `committed=false`, `old_key_id`, `new_key_id`, `rotation_txn_id`;
//! 4. re-encrypt **only this kind's** envelope with the new DEK at `revision + 1`;
//! 5. persist `state=active`, `committed=true`, `key_id = new_key_id`, `writes = 0`.
//!
//! A crash before step 5 leaves a `rotating` meta. If the crash happened before the envelope
//! rewrite, the old DEK still reads the envelope; if it happened after the envelope write, the
//! envelope already carries `new_key_id` at `revision + 1`. The next run resumes with the same
//! transaction, detects which of the two states the store is in, and finishes the commit without
//! re-encrypting twice. A crash after step 5 leaves a committed record; the old DEK is `N-1` read
//! material and the cleanup is a separate, idempotent step.
//!
//! The caller holds the writer lock (`flora-state-writer` on web, §5.2 step 1). The optimistic
//! guard inside this module is [`RotationPlan::expected_key_id`]: a stale caller is rejected with
//! [`RotationError::StaleMeta`] before any key material is created.

use std::collections::BTreeMap;
use std::future::Future;

use crate::StateKind;
use crate::aead::{AeadAdapter, EnvelopeHeader, StateError, open, seal};
use crate::envelope::{Aead, ClientStateEnvelope, EnvelopeError};
use crate::key_meta::{ClientStateKeyMeta, KeyState, MetaError, WrapAead, write_policy};
use crate::mac::{MacAdapter, MetaMacError, sign_meta, verify_meta};
use crate::store::StateStore;
use crate::wrap::{KekAdapter, WrapContext, WrapError, wrap_dek};

/// Persistence of the keyring records; one record per kind.
pub trait KeyMetaStore {
    /// Error of the backing engine.
    type Error: std::error::Error + 'static;

    /// Read the record of `kind`, or `None` when the keyring has none yet.
    fn read(
        &self,
        kind: StateKind,
    ) -> impl Future<Output = Result<Option<ClientStateKeyMeta>, Self::Error>>;

    /// Store `meta`, replacing the previous record of the same kind.
    fn write(&mut self, meta: ClientStateKeyMeta) -> impl Future<Output = Result<(), Self::Error>>;
}

/// In-memory keyring index (`kind -> meta`).
///
/// The index is not secret, but it is loaded as a whole at start-up: a duplicate kind means two
/// writers disagree about the key of one kind, which is a fail-closed condition rather than a
/// last-write-wins merge.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keyring {
    entries: BTreeMap<StateKind, ClientStateKeyMeta>,
}

impl Keyring {
    /// An empty keyring.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Load one record.
    ///
    /// # Errors
    ///
    /// [`KeyringError::Meta`] when the record is invalid, [`KeyringError::DuplicateKind`] when the
    /// kind is already present.
    pub fn insert(&mut self, meta: ClientStateKeyMeta) -> Result<(), KeyringError> {
        meta.check()?;
        if self.entries.contains_key(&meta.kind) {
            return Err(KeyringError::DuplicateKind { kind: meta.kind });
        }
        self.entries.insert(meta.kind, meta);
        Ok(())
    }

    /// The record of `kind`, if loaded.
    #[must_use]
    pub fn get(&self, kind: StateKind) -> Option<&ClientStateKeyMeta> {
        self.entries.get(&kind)
    }

    /// Number of loaded kinds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no record is loaded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Loaded kinds, in wire order.
    pub fn kinds(&self) -> impl Iterator<Item = StateKind> + '_ {
        self.entries.keys().copied()
    }
}

/// Why a record was not loaded into the keyring.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyringError {
    /// The record is structurally invalid.
    #[error(transparent)]
    Meta(#[from] MetaError),
    /// The keyring already has a record for this kind.
    #[error("the keyring already holds a record for `{kind}`")]
    DuplicateKind {
        /// Kind seen twice.
        kind: StateKind,
    },
}

/// One envelope write under the keyring record.
#[derive(Debug, Clone, Copy)]
pub struct WriteContext<'a> {
    /// AEAD of the envelope (fixes the nonce length and the write budget).
    pub envelope_aead: Aead,
    /// Monotonic revision the writer claims.
    pub revision: u64,
    /// Plaintext payload.
    pub plaintext: &'a [u8],
    /// Kill switch: `false` stops every envelope write while keys stay readable.
    pub writes_enabled: bool,
}

/// Seal one envelope under `meta` and return it with the meta the caller must persist **first**.
///
/// The order of §3 is preserved by the return value: `writes` is incremented here, the caller signs
/// and writes the returned meta, and only then writes the envelope. A crash between the two writes
/// loses at most one budget unit, never a revision.
///
/// # Errors
///
/// [`WriteError::Meta`] for a disabled kill switch, an exhausted budget or an invalid record;
/// [`WriteError::Envelope`]/[`WriteError::Aead`] for a header or AEAD failure.
pub async fn seal_for_meta<A, N>(
    adapter: &A,
    key: &A::Key,
    meta: &ClientStateKeyMeta,
    context: &WriteContext<'_>,
    mut nonces: N,
) -> Result<(ClientStateEnvelope, ClientStateKeyMeta), WriteError<A::Error>>
where
    A: AeadAdapter,
    N: FnMut(usize) -> Vec<u8>,
{
    let next = meta.next_write(context.envelope_aead, context.writes_enabled)?;
    let nonce = nonces(context.envelope_aead.nonce_len());
    let envelope = seal(
        adapter,
        key,
        &EnvelopeHeader {
            kind: next.kind,
            revision: context.revision,
            key_id: &next.key_id,
            aead: context.envelope_aead,
            nonce: &nonce,
            account_id: &next.account_id,
            profile_id: &next.profile_id,
        },
        context.plaintext,
    )
    .await?;
    Ok((envelope, next))
}

/// Why a write under a keyring record was rejected.
#[derive(Debug, thiserror::Error)]
pub enum WriteError<E: std::error::Error + 'static> {
    /// The record or the kill switch refused the write.
    #[error(transparent)]
    Meta(#[from] MetaError),
    /// The envelope format rejected the header.
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
    /// The platform AEAD failed.
    #[error("state AEAD failed")]
    Aead(#[source] E),
}

impl<E: std::error::Error + 'static> From<StateError<E>> for WriteError<E> {
    fn from(error: StateError<E>) -> Self {
        match error {
            StateError::Envelope(error) => Self::Envelope(error),
            StateError::Adapter(error) => Self::Aead(error),
        }
    }
}

/// One rotation attempt (`client_state_envelope.md` §5.2).
#[derive(Debug, Clone, Copy)]
pub struct RotationPlan<'a> {
    /// Kind being rotated; other kinds keep their DEKs untouched.
    pub kind: StateKind,
    /// Account id of the record (must match the stored meta).
    pub account_id: &'a str,
    /// Origin namespace of the record (must match the stored meta).
    pub profile_id: &'a str,
    /// Profile MAC key id; rotating it is a separate operation re-MACing every kind.
    pub mac_key_id: &'a str,
    /// AEAD of the envelopes of this kind; an in-place AEAD change is rejected.
    pub envelope_aead: Aead,
    /// AEAD that wraps the new DEK.
    pub wrap_aead: WrapAead,
    /// Fresh wrap nonce (empty for AES-KW).
    pub wrap_nonce: &'a [u8],
    /// Identifier of the new DEK.
    pub next_key_id: &'a str,
    /// Creation time of the new record (Unix seconds).
    pub created_at: u64,
    /// Monotonic transaction id; must exceed the stored one.
    pub txn_id: u64,
    /// The DEK id the caller believes is current — the two-tab guard.
    pub expected_key_id: &'a str,
    /// Hard write limit of the new DEK.
    pub write_limit: u64,
}

/// Platform pieces of one rotation; all key handles are opaque to this crate.
pub struct RotationContext<'a, A, K, M>
where
    A: AeadAdapter<Key = K::Dek, Error = K::Error>,
    K: KekAdapter,
    M: MacAdapter,
{
    /// Envelope AEAD adapter (its key type is the DEK type of the KEK adapter).
    pub aead: &'a A,
    /// KEK adapter.
    pub kek: &'a K,
    /// Meta MAC adapter.
    pub mac: &'a M,
    /// Profile MAC key handle.
    pub mac_key: &'a M::Key,
    /// KEK handle.
    pub kek_key: &'a K::Kek,
    /// DEK handle that currently encrypts the envelopes of the kind.
    pub old_dek: &'a K::Dek,
}

/// How the rotation ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RotationOutcome {
    /// The committed record: `state=active`, `key_id = new_key_id`, `writes = 0`.
    pub meta: ClientStateKeyMeta,
    /// Whether this run re-encrypted an existing envelope at `revision + 1`. A resumed
    /// transaction whose envelope already carries the new DEK does not write again and reports
    /// `false`.
    pub envelope_rewritten: bool,
    /// Whether this run resumed an in-flight transaction instead of starting one.
    pub resumed: bool,
}

/// Run the rotation transaction for one kind.
///
/// # Errors
///
/// - [`RotationError::NoMeta`] when the keyring has no record for the kind;
/// - [`RotationError::MetaMac`] for a record whose MAC does not verify (tamper — nothing is read
///   from or written to the envelope store);
/// - [`RotationError::StaleMeta`]/[`RotationError::StaleTxn`] for a stale tab;
/// - [`RotationError::IdentityMismatch`] for a cross-account/cross-profile record;
/// - [`RotationError::AeadMismatch`] when the stored envelope uses another AEAD;
/// - the store, KEK, MAC or AEAD errors.
pub async fn rotate_kind<A, K, M, S, T, N>(
    context: &RotationContext<'_, A, K, M>,
    envelopes: &mut S,
    metas: &mut T,
    plan: &RotationPlan<'_>,
    mut nonces: N,
) -> Result<RotationOutcome, RotationError<K::Error, M::Error, S::Error, T::Error>>
where
    A: AeadAdapter<Key = K::Dek, Error = K::Error>,
    K: KekAdapter,
    M: MacAdapter,
    S: StateStore,
    T: KeyMetaStore,
    N: FnMut(usize) -> Vec<u8>,
{
    let previous = metas
        .read(plan.kind)
        .await
        .map_err(RotationError::MetaStore)?
        .ok_or(RotationError::NoMeta)?;
    verify_meta(context.mac, context.mac_key, &previous, &previous.mac)
        .await
        .map_err(RotationError::from_mac)?;
    if previous.account_id != plan.account_id || previous.profile_id != plan.profile_id {
        return Err(RotationError::IdentityMismatch);
    }
    if previous.mac_key_id != plan.mac_key_id {
        return Err(RotationError::MacKeyChange);
    }
    if previous.kind != plan.kind {
        return Err(RotationError::IdentityMismatch);
    }
    let policy = write_policy(plan.envelope_aead);
    if plan.write_limit == 0 || plan.write_limit > policy.hard_limit {
        return Err(RotationError::Meta(MetaError::WriteLimitPolicy {
            limit: plan.write_limit,
            hard_limit: policy.hard_limit,
            aead: plan.envelope_aead.as_str(),
        }));
    }

    let (rotating, new_dek, resumed) = if previous.is_rotating() {
        let new_key_id = previous
            .new_key_id
            .clone()
            .ok_or(RotationError::IdentityMismatch)?;
        if previous.key_id != plan.expected_key_id {
            return Err(RotationError::StaleMeta);
        }
        if previous.rotation_txn_id != Some(plan.txn_id) {
            return Err(RotationError::StaleTxn);
        }
        let wrap_context = WrapContext {
            kind: plan.kind,
            account_id: &previous.account_id,
            profile_id: &previous.profile_id,
            key_id: &new_key_id,
            kek_id: &previous.kek_id,
        };
        let new_dek = crate::wrap::unwrap_dek(
            context.kek,
            context.kek_key,
            &previous.wrapped_dek,
            &wrap_context,
            previous.wrap_aead,
            &previous.wrap_nonce,
        )
        .await
        .map_err(RotationError::Wrap)?;
        (previous, new_dek, true)
    } else {
        if previous.state != KeyState::Active {
            return Err(RotationError::NotActive {
                state: previous.state.as_str(),
            });
        }
        if previous.key_id != plan.expected_key_id {
            return Err(RotationError::StaleMeta);
        }
        if let Some(previous_txn) = previous.rotation_txn_id
            && plan.txn_id <= previous_txn
        {
            return Err(RotationError::StaleTxn);
        }
        if plan.next_key_id == previous.key_id
            || plan.next_key_id == previous.kek_id
            || plan.next_key_id == previous.mac_key_id
        {
            return Err(RotationError::NextKeyAlias);
        }

        let new_dek = context
            .kek
            .generate_dek()
            .await
            .map_err(RotationError::Kek)?;
        let wrap_context = WrapContext {
            kind: plan.kind,
            account_id: &previous.account_id,
            profile_id: &previous.profile_id,
            key_id: plan.next_key_id,
            kek_id: &previous.kek_id,
        };
        let wrapped = wrap_dek(
            context.kek,
            context.kek_key,
            &new_dek,
            &wrap_context,
            plan.wrap_aead,
            plan.wrap_nonce,
        )
        .await
        .map_err(RotationError::Wrap)?;

        let mut rotating = previous;
        rotating.state = KeyState::Rotating;
        rotating.committed = false;
        rotating.old_key_id = Some(rotating.key_id.clone());
        rotating.new_key_id = Some(plan.next_key_id.to_owned());
        rotating.rotation_txn_id = Some(plan.txn_id);
        rotating.wrapped_dek = wrapped;
        rotating.wrap_nonce = plan.wrap_nonce.to_vec();
        rotating.wrap_aead = plan.wrap_aead;
        rotating.mac = sign_meta(context.mac, context.mac_key, &rotating)
            .await
            .map_err(RotationError::from_mac)?;
        metas
            .write(rotating.clone())
            .await
            .map_err(RotationError::MetaStore)?;
        (rotating, new_dek, false)
    };

    let new_key_id = rotating
        .new_key_id
        .clone()
        .ok_or(RotationError::IdentityMismatch)?;

    let envelope_rewritten = match envelopes
        .read(plan.kind)
        .await
        .map_err(RotationError::Store)?
    {
        None => false,
        Some(stored) => {
            if stored.aead != plan.envelope_aead {
                return Err(RotationError::AeadMismatch {
                    found: stored.aead.as_str(),
                    expected: plan.envelope_aead.as_str(),
                });
            }
            if resumed && stored.key_id == new_key_id {
                // Crash between the envelope rewrite (step 4) and the commit (step 5): the
                // envelope already carries the new DEK at `revision + 1`. Prove it still
                // authenticates under the unwrapped new DEK and skip the second rewrite.
                open(
                    context.aead,
                    &new_dek,
                    plan.kind,
                    &stored,
                    plan.account_id,
                    plan.profile_id,
                )
                .await?;
                false
            } else {
                let plaintext = open(
                    context.aead,
                    context.old_dek,
                    plan.kind,
                    &stored,
                    plan.account_id,
                    plan.profile_id,
                )
                .await?;
                let nonce = nonces(plan.envelope_aead.nonce_len());
                let envelope = seal(
                    context.aead,
                    &new_dek,
                    &EnvelopeHeader {
                        kind: plan.kind,
                        revision: stored.revision + 1,
                        key_id: &new_key_id,
                        aead: plan.envelope_aead,
                        nonce: &nonce,
                        account_id: plan.account_id,
                        profile_id: plan.profile_id,
                    },
                    &plaintext,
                )
                .await?;
                envelopes
                    .write(envelope)
                    .await
                    .map_err(RotationError::Store)?;
                true
            }
        }
    };

    let mut committed = rotating;
    committed.old_key_id = Some(committed.key_id.clone());
    committed.key_id = new_key_id.clone();
    committed.new_key_id = Some(new_key_id);
    committed.state = KeyState::Active;
    committed.committed = true;
    committed.writes = 0;
    committed.created_at = plan.created_at;
    committed.write_limit = plan.write_limit;
    committed.mac_key_id = plan.mac_key_id.to_owned();
    committed.mac = sign_meta(context.mac, context.mac_key, &committed)
        .await
        .map_err(RotationError::from_mac)?;
    metas
        .write(committed.clone())
        .await
        .map_err(RotationError::MetaStore)?;

    Ok(RotationOutcome {
        meta: committed,
        envelope_rewritten,
        resumed,
    })
}

/// Why a rotation was rejected.
#[derive(Debug, thiserror::Error)]
pub enum RotationError<
    KekError: std::error::Error + 'static,
    MacError: std::error::Error + 'static,
    StoreError: std::error::Error + 'static,
    MetaStoreError: std::error::Error + 'static,
> {
    /// The record is structurally invalid.
    #[error(transparent)]
    Meta(#[from] MetaError),
    /// The envelope format rejected the header.
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
    /// The keyring has no record for this kind.
    #[error("the keyring has no record for the kind; create it before rotating")]
    NoMeta,
    /// The stored MAC does not authenticate the record.
    #[error("key meta MAC does not match the record")]
    MetaMac,
    /// Only an `active` record can start a rotation.
    #[error("key meta state `{state}` cannot start a rotation")]
    NotActive {
        /// Wire name of the state.
        state: &'static str,
    },
    /// Another tab rotated the kind first.
    #[error("the stored key id is not the expected one; re-read the keyring")]
    StaleMeta,
    /// The transaction id is not newer than the stored one.
    #[error("rotation transaction id is stale")]
    StaleTxn,
    /// The record belongs to another account or origin namespace.
    #[error("key meta identity does not match the plan")]
    IdentityMismatch,
    /// Rotating the MAC key is a separate operation that re-MACs every kind.
    #[error("rotating one kind cannot change the profile MAC key")]
    MacKeyChange,
    /// The new key id collides with an identifier it must differ from.
    #[error("new key id aliases the old DEK, the KEK or the MAC key")]
    NextKeyAlias,
    /// The stored envelope uses another AEAD; changing it requires a migration.
    #[error("stored envelope uses `{found}`, the plan says `{expected}`")]
    AeadMismatch {
        /// AEAD of the stored envelope.
        found: &'static str,
        /// AEAD of the plan.
        expected: &'static str,
    },
    /// The platform AEAD failed while re-encrypting the envelope.
    #[error("state AEAD failed")]
    Aead(#[source] KekError),
    /// The KEK adapter failed.
    #[error("DEK wrap adapter failed")]
    Kek(#[source] KekError),
    /// The wrap policy rejected the KEK operation.
    #[error(transparent)]
    Wrap(WrapError<KekError>),
    /// The MAC adapter failed.
    #[error("key meta MAC adapter failed")]
    Mac(#[source] MacError),
    /// The envelope store failed.
    #[error("state store failed")]
    Store(#[source] StoreError),
    /// The key-meta store failed.
    #[error("key meta store failed")]
    MetaStore(#[source] MetaStoreError),
}

impl<KekError, MacError, StoreError, MetaStoreError>
    RotationError<KekError, MacError, StoreError, MetaStoreError>
where
    KekError: std::error::Error + 'static,
    MacError: std::error::Error + 'static,
    StoreError: std::error::Error + 'static,
    MetaStoreError: std::error::Error + 'static,
{
    /// Fold a meta-MAC failure into the rotation error: a mismatch is a tamper, an adapter failure
    /// keeps its source.
    fn from_mac(error: MetaMacError<MacError>) -> Self {
        match error {
            MetaMacError::Meta(error) => Self::Meta(error),
            MetaMacError::Mismatch => Self::MetaMac,
            MetaMacError::Adapter(error) => Self::Mac(error),
        }
    }
}

impl<KekError, MacError, StoreError, MetaStoreError> From<StateError<KekError>>
    for RotationError<KekError, MacError, StoreError, MetaStoreError>
where
    KekError: std::error::Error + 'static,
    MacError: std::error::Error + 'static,
    StoreError: std::error::Error + 'static,
    MetaStoreError: std::error::Error + 'static,
{
    fn from(error: StateError<KekError>) -> Self {
        match error {
            StateError::Envelope(error) => Self::Envelope(error),
            StateError::Adapter(error) => Self::Aead(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::{HashMap, HashSet};
    use std::future::Future;
    use std::pin::pin;
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};
    use std::thread::{self, Thread};

    use super::*;
    use crate::envelope::{CURRENT_ENVELOPE_VERSION, accept_write};
    use crate::key_meta::{CURRENT_META_VERSION, WRAP_NONCE_BYTES, write_policy};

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
    struct TestCryptoError;

    impl std::fmt::Display for TestCryptoError {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("test crypto failed")
        }
    }

    impl std::error::Error for TestCryptoError {}

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct TestDek(Vec<u8>);

    struct TestKekKey(Vec<u8>);

    struct TestMacKey(Vec<u8>);

    fn fnv(parts: &[&[u8]]) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for part in parts {
            for byte in *part {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        hash
    }

    /// Reversible stand-in for AES-GCM: XOR with the DEK, 8-byte tag over `aad || nonce || body`.
    struct EnvelopeCrypto;

    impl AeadAdapter for EnvelopeCrypto {
        type Key = TestDek;
        type Error = TestCryptoError;

        async fn seal(
            &self,
            key: &Self::Key,
            nonce: &[u8],
            aad: &[u8],
            plaintext: &[u8],
        ) -> Result<Vec<u8>, Self::Error> {
            let mut out: Vec<u8> = plaintext
                .iter()
                .enumerate()
                .map(|(index, byte)| byte ^ key.0[index % key.0.len()])
                .collect();
            out.extend_from_slice(&fnv(&[aad, nonce, plaintext]).to_be_bytes());
            Ok(out)
        }

        async fn open(
            &self,
            key: &Self::Key,
            nonce: &[u8],
            aad: &[u8],
            ciphertext: &[u8],
        ) -> Result<Vec<u8>, Self::Error> {
            let (body, tag) =
                ciphertext.split_at(ciphertext.len().checked_sub(8).ok_or(TestCryptoError)?);
            let plaintext: Vec<u8> = body
                .iter()
                .enumerate()
                .map(|(index, byte)| byte ^ key.0[index % key.0.len()])
                .collect();
            if fnv(&[aad, nonce, &plaintext]).to_be_bytes() != tag {
                return Err(TestCryptoError);
            }
            Ok(plaintext)
        }
    }

    /// Reversible stand-in for the KEK: XOR with the KEK, 8-byte tag over `aad || nonce || dek`.
    #[derive(Default)]
    struct WrapCrypto {
        generated: Cell<u32>,
        last_aad: RefCell<Vec<u8>>,
    }

    impl KekAdapter for WrapCrypto {
        type Kek = TestKekKey;
        type Dek = TestDek;
        type Error = TestCryptoError;

        async fn generate_dek(&self) -> Result<Self::Dek, Self::Error> {
            let next = self.generated.get() + 1;
            self.generated.set(next);
            Ok(TestDek(vec![next as u8; 4]))
        }

        async fn wrap(
            &self,
            kek: &Self::Kek,
            dek: &Self::Dek,
            _aead: WrapAead,
            nonce: &[u8],
            aad: &[u8],
        ) -> Result<Vec<u8>, Self::Error> {
            *self.last_aad.borrow_mut() = aad.to_vec();
            let mut out: Vec<u8> = dek
                .0
                .iter()
                .enumerate()
                .map(|(index, byte)| byte ^ kek.0[index % kek.0.len()])
                .collect();
            out.extend_from_slice(&fnv(&[aad, nonce, &dek.0]).to_be_bytes());
            Ok(out)
        }

        async fn unwrap(
            &self,
            kek: &Self::Kek,
            wrapped: &[u8],
            _aead: WrapAead,
            nonce: &[u8],
            aad: &[u8],
        ) -> Result<Self::Dek, Self::Error> {
            let (body, tag) =
                wrapped.split_at(wrapped.len().checked_sub(8).ok_or(TestCryptoError)?);
            let dek: Vec<u8> = body
                .iter()
                .enumerate()
                .map(|(index, byte)| byte ^ kek.0[index % kek.0.len()])
                .collect();
            if fnv(&[aad, nonce, &dek]).to_be_bytes() != tag {
                return Err(TestCryptoError);
            }
            Ok(TestDek(dek))
        }
    }

    struct MetaMac;

    impl MacAdapter for MetaMac {
        type Key = TestMacKey;
        type Error = TestCryptoError;

        async fn sign(&self, key: &Self::Key, message: &[u8]) -> Result<Vec<u8>, Self::Error> {
            Ok(fnv(&[&key.0, message]).to_be_bytes().to_vec())
        }

        async fn verify(
            &self,
            key: &Self::Key,
            message: &[u8],
            tag: &[u8],
        ) -> Result<bool, Self::Error> {
            Ok(fnv(&[&key.0, message]).to_be_bytes() == tag)
        }
    }

    #[derive(Debug)]
    struct TestStoreError;

    impl std::fmt::Display for TestStoreError {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("test store failed")
        }
    }

    impl std::error::Error for TestStoreError {}

    impl From<crate::envelope::EnvelopeError> for TestStoreError {
        fn from(_: crate::envelope::EnvelopeError) -> Self {
            Self
        }
    }

    #[derive(Default)]
    struct MemoryEnvelopes {
        slots: RefCell<HashMap<StateKind, ClientStateEnvelope>>,
        writes: Cell<usize>,
    }

    impl StateStore for MemoryEnvelopes {
        type Error = TestStoreError;

        async fn read(&self, kind: StateKind) -> Result<Option<ClientStateEnvelope>, Self::Error> {
            Ok(self.slots.borrow().get(&kind).cloned())
        }

        async fn write(&mut self, envelope: ClientStateEnvelope) -> Result<(), Self::Error> {
            let stored = self.slots.borrow().get(&envelope.kind).cloned();
            accept_write(stored.as_ref(), &envelope).expect("the tests write a fresh revision");
            self.writes.set(self.writes.get() + 1);
            self.slots.borrow_mut().insert(envelope.kind, envelope);
            Ok(())
        }

        async fn remove(&mut self, kind: StateKind) -> Result<(), Self::Error> {
            self.slots.borrow_mut().remove(&kind);
            Ok(())
        }
    }

    #[derive(Default)]
    struct MemoryMetas {
        slots: RefCell<HashMap<StateKind, ClientStateKeyMeta>>,
        writes: Cell<usize>,
        history: RefCell<Vec<ClientStateKeyMeta>>,
    }

    impl KeyMetaStore for MemoryMetas {
        type Error = TestStoreError;

        async fn read(&self, kind: StateKind) -> Result<Option<ClientStateKeyMeta>, Self::Error> {
            Ok(self.slots.borrow().get(&kind).cloned())
        }

        async fn write(&mut self, meta: ClientStateKeyMeta) -> Result<(), Self::Error> {
            self.writes.set(self.writes.get() + 1);
            self.history.borrow_mut().push(meta.clone());
            self.slots.borrow_mut().insert(meta.kind, meta);
            Ok(())
        }
    }

    const ACCOUNT: &str = "account-1";
    const PROFILE: &str = "social.web.v1";
    const MAC_KEY_ID: &str = "mac-1";

    fn nonce() -> Vec<u8> {
        vec![0x44; WRAP_NONCE_BYTES]
    }

    fn meta(key_id: &str) -> ClientStateKeyMeta {
        let mut record = ClientStateKeyMeta {
            meta_version: CURRENT_META_VERSION,
            kind: StateKind::FscpSession,
            account_id: ACCOUNT.to_owned(),
            profile_id: PROFILE.to_owned(),
            key_id: key_id.to_owned(),
            kek_id: "kek-1".to_owned(),
            mac_key_id: MAC_KEY_ID.to_owned(),
            wrapped_dek: vec![0x0f; 8],
            wrap_nonce: nonce(),
            wrap_aead: WrapAead::Aes256Gcm,
            created_at: 10,
            writes: 0,
            write_limit: write_policy(Aead::Aes256Gcm).hard_limit,
            state: KeyState::Active,
            old_key_id: None,
            new_key_id: None,
            rotation_txn_id: None,
            committed: true,
            mac: Vec::new(),
        };
        record.mac = block_on(sign_meta(
            &MetaMac,
            &TestMacKey(b"mac-key".to_vec()),
            &record,
        ))
        .expect("sign");
        record
    }

    fn plan<'a>(expected: &'a str, next: &'a str, nonce: &'a [u8]) -> RotationPlan<'a> {
        RotationPlan {
            kind: StateKind::FscpSession,
            account_id: ACCOUNT,
            profile_id: PROFILE,
            mac_key_id: MAC_KEY_ID,
            envelope_aead: Aead::Aes256Gcm,
            wrap_aead: WrapAead::Aes256Gcm,
            wrap_nonce: nonce,
            next_key_id: next,
            created_at: 20,
            txn_id: 7,
            expected_key_id: expected,
            write_limit: write_policy(Aead::Aes256Gcm).hard_limit,
        }
    }

    fn context<'a>(
        aead: &'a EnvelopeCrypto,
        kek: &'a WrapCrypto,
        mac: &'a MetaMac,
        mac_key: &'a TestMacKey,
        kek_key: &'a TestKekKey,
        old_dek: &'a TestDek,
    ) -> RotationContext<'a, EnvelopeCrypto, WrapCrypto, MetaMac> {
        RotationContext {
            aead,
            kek,
            mac,
            mac_key,
            kek_key,
            old_dek,
        }
    }

    fn stored_envelope(
        key_id: &str,
        dek: &TestDek,
        aead: Aead,
        nonce: &[u8],
    ) -> ClientStateEnvelope {
        block_on(seal(
            &EnvelopeCrypto,
            dek,
            &EnvelopeHeader {
                kind: StateKind::FscpSession,
                revision: 1,
                key_id,
                aead,
                nonce,
                account_id: ACCOUNT,
                profile_id: PROFILE,
            },
            b"payload",
        ))
        .expect("seed envelope")
    }

    #[test]
    fn the_keyring_holds_one_record_per_kind() {
        let mut keyring = Keyring::new();
        assert!(keyring.is_empty());
        keyring.insert(meta("dek-1")).expect("first record");
        assert_eq!(keyring.len(), 1);
        assert_eq!(
            keyring.kinds().collect::<Vec<_>>(),
            vec![StateKind::FscpSession]
        );

        assert_eq!(
            keyring.insert(meta("dek-2")),
            Err(KeyringError::DuplicateKind {
                kind: StateKind::FscpSession
            })
        );

        let mut broken = meta("dek-3");
        broken.wrapped_dek.clear();
        assert!(matches!(
            keyring.insert(broken),
            Err(KeyringError::Meta(MetaError::EmptyWrappedDek))
        ));
    }

    #[test]
    fn a_tampered_meta_is_rejected_before_any_write() {
        let aead = EnvelopeCrypto;
        let kek = WrapCrypto::default();
        let mac = MetaMac;
        let mac_key = TestMacKey(b"mac-key".to_vec());
        let kek_key = TestKekKey(vec![1; 8]);
        let old_dek = TestDek(vec![2; 4]);

        let mut tampered = meta("dek-1");
        tampered.writes = 999;
        let mut envelopes = MemoryEnvelopes::default();
        let mut metas = MemoryMetas::default();
        metas.slots.borrow_mut().insert(tampered.kind, tampered);

        let nonce = nonce();
        let result = block_on(rotate_kind(
            &context(&aead, &kek, &mac, &mac_key, &kek_key, &old_dek),
            &mut envelopes,
            &mut metas,
            &plan("dek-1", "dek-2", &nonce),
            |len| vec![0x55; len],
        ));

        assert!(matches!(result, Err(RotationError::MetaMac)));
        assert_eq!(
            metas.writes.get(),
            0,
            "a tampered record is never re-signed"
        );
        assert_eq!(envelopes.writes.get(), 0, "the envelope is never touched");
    }

    #[test]
    fn rotation_commits_rewraps_and_bumps_the_envelope_revision() {
        let aead = EnvelopeCrypto;
        let kek = WrapCrypto::default();
        let mac = MetaMac;
        let mac_key = TestMacKey(b"mac-key".to_vec());
        let kek_key = TestKekKey(vec![0x11; 8]);
        let old_dek = TestDek(vec![0x22; 4]);

        let mut envelopes = MemoryEnvelopes::default();
        envelopes.slots.borrow_mut().insert(
            StateKind::FscpSession,
            stored_envelope("dek-1", &old_dek, Aead::Aes256Gcm, &[0x01; 12]),
        );
        let mut metas = MemoryMetas::default();
        metas
            .slots
            .borrow_mut()
            .insert(StateKind::FscpSession, meta("dek-1"));

        let nonce = nonce();
        let outcome = block_on(rotate_kind(
            &context(&aead, &kek, &mac, &mac_key, &kek_key, &old_dek),
            &mut envelopes,
            &mut metas,
            &plan("dek-1", "dek-2", &nonce),
            |len| vec![0x66; len],
        ))
        .expect("rotation");

        assert!(!outcome.resumed);
        assert!(outcome.envelope_rewritten);
        assert_eq!(outcome.meta.key_id, "dek-2");
        assert_eq!(outcome.meta.old_key_id.as_deref(), Some("dek-1"));
        assert_eq!(outcome.meta.state, KeyState::Active);
        assert!(outcome.meta.committed);
        assert_eq!(outcome.meta.writes, 0);
        assert_eq!(outcome.meta.created_at, 20);
        assert_eq!(outcome.meta.wrap_nonce, nonce);
        block_on(verify_meta(
            &MetaMac,
            &mac_key,
            &outcome.meta,
            &outcome.meta.mac,
        ))
        .expect("the committed record is signed");

        let history = metas.history.borrow();
        assert_eq!(history.len(), 2, "rotating then committed");
        assert_eq!(history[0].state, KeyState::Rotating);
        assert!(!history[0].committed);
        assert_eq!(history[1].state, KeyState::Active);

        let stored = envelopes
            .slots
            .borrow()
            .get(&StateKind::FscpSession)
            .cloned()
            .expect("rewritten envelope");
        assert_eq!(stored.revision, 2);
        assert_eq!(stored.key_id, "dek-2");
        assert_eq!(stored.aead, Aead::Aes256Gcm);

        let new_dek = TestDek(vec![1; 4]);
        let plaintext = block_on(open(
            &EnvelopeCrypto,
            &new_dek,
            StateKind::FscpSession,
            &stored,
            ACCOUNT,
            PROFILE,
        ))
        .expect("the new DEK reads the rewritten envelope");
        assert_eq!(plaintext, b"payload");
        assert!(
            block_on(open(
                &EnvelopeCrypto,
                &old_dek,
                StateKind::FscpSession,
                &stored,
                ACCOUNT,
                PROFILE,
            ))
            .is_err(),
            "the old DEK no longer authenticates the envelope"
        );
    }

    #[test]
    fn rotation_resumes_an_in_flight_transaction() {
        let aead = EnvelopeCrypto;
        let kek = WrapCrypto::default();
        let mac = MetaMac;
        let mac_key = TestMacKey(b"mac-key".to_vec());
        let kek_key = TestKekKey(vec![0x33; 8]);
        let old_dek = TestDek(vec![0x44; 4]);

        // The record a crashed run leaves behind: rotating, new DEK already wrapped.
        let new_dek = TestDek(vec![0x99; 4]);
        let wrap_nonce = nonce();
        let wrap_context = WrapContext {
            kind: StateKind::FscpSession,
            account_id: ACCOUNT,
            profile_id: PROFILE,
            key_id: "dek-2",
            kek_id: "kek-1",
        };
        let wrapped = block_on(wrap_dek(
            &kek,
            &kek_key,
            &new_dek,
            &wrap_context,
            WrapAead::Aes256Gcm,
            &wrap_nonce,
        ))
        .expect("wrap");

        let mut rotating = meta("dek-1");
        rotating.state = KeyState::Rotating;
        rotating.committed = false;
        rotating.old_key_id = Some("dek-1".to_owned());
        rotating.new_key_id = Some("dek-2".to_owned());
        rotating.rotation_txn_id = Some(7);
        rotating.wrapped_dek = wrapped;
        rotating.wrap_nonce = wrap_nonce.clone();
        rotating.mac = block_on(sign_meta(&MetaMac, &mac_key, &rotating)).expect("sign");

        let mut envelopes = MemoryEnvelopes::default();
        envelopes.slots.borrow_mut().insert(
            StateKind::FscpSession,
            stored_envelope("dek-1", &old_dek, Aead::Aes256Gcm, &[0x02; 12]),
        );
        let mut metas = MemoryMetas::default();
        metas
            .slots
            .borrow_mut()
            .insert(StateKind::FscpSession, rotating);

        let outcome = block_on(rotate_kind(
            &context(&aead, &kek, &mac, &mac_key, &kek_key, &old_dek),
            &mut envelopes,
            &mut metas,
            &plan("dek-1", "dek-2", &wrap_nonce),
            |len| vec![0x77; len],
        ))
        .expect("resume");

        assert!(outcome.resumed);
        assert!(outcome.envelope_rewritten);
        assert_eq!(outcome.meta.key_id, "dek-2");
        assert_eq!(
            kek.generated.get(),
            0,
            "a resumed transaction does not create a second DEK"
        );
        let stored = envelopes
            .slots
            .borrow()
            .get(&StateKind::FscpSession)
            .cloned()
            .expect("rewritten envelope");
        assert_eq!(stored.revision, 2);
        assert_eq!(stored.key_id, "dek-2");
    }

    fn crashed_after_envelope_rewrite(
        new_dek: &TestDek,
        stored: ClientStateEnvelope,
    ) -> (MemoryEnvelopes, MemoryMetas) {
        let mac_key = TestMacKey(b"mac-key".to_vec());
        let kek = WrapCrypto::default();
        let kek_key = TestKekKey(vec![0x33; 8]);
        let wrap_nonce = nonce();
        let wrap_context = WrapContext {
            kind: StateKind::FscpSession,
            account_id: ACCOUNT,
            profile_id: PROFILE,
            key_id: "dek-2",
            kek_id: "kek-1",
        };
        let wrapped = block_on(wrap_dek(
            &kek,
            &kek_key,
            new_dek,
            &wrap_context,
            WrapAead::Aes256Gcm,
            &wrap_nonce,
        ))
        .expect("wrap");
        let mut rotating = meta("dek-1");
        rotating.state = KeyState::Rotating;
        rotating.committed = false;
        rotating.old_key_id = Some("dek-1".to_owned());
        rotating.new_key_id = Some("dek-2".to_owned());
        rotating.rotation_txn_id = Some(7);
        rotating.wrapped_dek = wrapped;
        rotating.wrap_nonce = wrap_nonce;
        rotating.wrap_aead = WrapAead::Aes256Gcm;
        rotating.mac = block_on(sign_meta(&MetaMac, &mac_key, &rotating)).expect("sign");
        let envelopes = MemoryEnvelopes::default();
        envelopes
            .slots
            .borrow_mut()
            .insert(StateKind::FscpSession, stored);
        let metas = MemoryMetas::default();
        metas
            .slots
            .borrow_mut()
            .insert(StateKind::FscpSession, rotating);
        (envelopes, metas)
    }

    #[test]
    fn rotation_resumes_when_the_envelope_already_carries_the_new_dek() {
        let aead = EnvelopeCrypto;
        let kek = WrapCrypto::default();
        let mac = MetaMac;
        let mac_key = TestMacKey(b"mac-key".to_vec());
        let kek_key = TestKekKey(vec![0x33; 8]);
        let old_dek = TestDek(vec![0x44; 4]);
        let new_dek = TestDek(vec![0x99; 4]);

        // Crash after step 4: the envelope is already sealed by `dek-2` at revision 2,
        // while the meta still says `rotating`.
        let rewritten = block_on(seal(
            &EnvelopeCrypto,
            &new_dek,
            &EnvelopeHeader {
                kind: StateKind::FscpSession,
                revision: 2,
                key_id: "dek-2",
                aead: Aead::Aes256Gcm,
                nonce: &[0x03; WRAP_NONCE_BYTES],
                account_id: ACCOUNT,
                profile_id: PROFILE,
            },
            b"payload",
        ))
        .expect("seed rewritten envelope");
        let (mut envelopes, mut metas) = crashed_after_envelope_rewrite(&new_dek, rewritten);

        let outcome = block_on(rotate_kind(
            &context(&aead, &kek, &mac, &mac_key, &kek_key, &old_dek),
            &mut envelopes,
            &mut metas,
            &plan("dek-1", "dek-2", &nonce()),
            |len| vec![0x77; len],
        ))
        .expect("resume after the envelope rewrite");

        assert!(outcome.resumed);
        assert!(
            !outcome.envelope_rewritten,
            "the envelope already carries the new DEK; this run does not rewrite it"
        );
        assert_eq!(outcome.meta.key_id, "dek-2");
        assert_eq!(outcome.meta.state, KeyState::Active);
        assert_eq!(outcome.meta.writes, 0);
        let stored = envelopes
            .slots
            .borrow()
            .get(&StateKind::FscpSession)
            .cloned()
            .expect("envelope");
        assert_eq!(
            stored.revision, 2,
            "no extra revision bump on idempotent resume"
        );
        assert_eq!(stored.key_id, "dek-2");
        assert_eq!(
            envelopes.writes.get(),
            0,
            "nothing was written to the envelope store"
        );
        let plaintext = block_on(open(
            &EnvelopeCrypto,
            &new_dek,
            StateKind::FscpSession,
            &stored,
            ACCOUNT,
            PROFILE,
        ))
        .expect("new DEK opens the stored envelope");
        assert_eq!(plaintext, b"payload");
    }

    #[test]
    fn rotation_resume_rejects_an_envelope_that_does_not_open_with_the_new_dek() {
        let aead = EnvelopeCrypto;
        let kek = WrapCrypto::default();
        let mac = MetaMac;
        let mac_key = TestMacKey(b"mac-key".to_vec());
        let kek_key = TestKekKey(vec![0x33; 8]);
        let old_dek = TestDek(vec![0x44; 4]);
        let new_dek = TestDek(vec![0x99; 4]);

        // The envelope claims the new key id but is sealed with the old DEK: fail closed.
        let impostor = block_on(seal(
            &EnvelopeCrypto,
            &old_dek,
            &EnvelopeHeader {
                kind: StateKind::FscpSession,
                revision: 2,
                key_id: "dek-2",
                aead: Aead::Aes256Gcm,
                nonce: &[0x04; WRAP_NONCE_BYTES],
                account_id: ACCOUNT,
                profile_id: PROFILE,
            },
            b"payload",
        ))
        .expect("seed impostor envelope");
        let (mut envelopes, mut metas) = crashed_after_envelope_rewrite(&new_dek, impostor);

        let result = block_on(rotate_kind(
            &context(&aead, &kek, &mac, &mac_key, &kek_key, &old_dek),
            &mut envelopes,
            &mut metas,
            &plan("dek-1", "dek-2", &nonce()),
            |len| vec![0x77; len],
        ));
        assert!(
            matches!(result, Err(RotationError::Aead(_))),
            "a new-key envelope that does not authenticate must fail closed"
        );
        assert_eq!(
            metas
                .slots
                .borrow()
                .get(&StateKind::FscpSession)
                .map(|m| m.state),
            Some(KeyState::Rotating),
            "the record stays rotating and is not committed"
        );
    }

    #[test]
    fn a_rotation_plan_cannot_exceed_the_aead_write_limit() {
        let aead = EnvelopeCrypto;
        let kek = WrapCrypto::default();
        let mac = MetaMac;
        let mac_key = TestMacKey(b"mac-key".to_vec());
        let kek_key = TestKekKey(vec![0x33; 8]);
        let old_dek = TestDek(vec![0x44; 4]);
        let mut envelopes = MemoryEnvelopes::default();
        let mut metas = MemoryMetas::default();
        metas
            .slots
            .borrow_mut()
            .insert(StateKind::FscpSession, meta("dek-1"));

        let plan_nonce = nonce();
        let mut over_limit = plan("dek-1", "dek-2", &plan_nonce);
        over_limit.write_limit = write_policy(Aead::Aes256Gcm).hard_limit + 1;
        let result = block_on(rotate_kind(
            &context(&aead, &kek, &mac, &mac_key, &kek_key, &old_dek),
            &mut envelopes,
            &mut metas,
            &over_limit,
            |len| vec![0x77; len],
        ));
        assert!(
            matches!(
                result,
                Err(RotationError::Meta(MetaError::WriteLimitPolicy { .. }))
            ),
            "the new write limit must stay within the envelope AEAD policy"
        );
        assert_eq!(metas.writes.get(), 0, "no meta write on an invalid plan");
        assert_eq!(
            kek.generated.get(),
            0,
            "no key material created on an invalid plan"
        );
    }

    #[test]
    fn a_stale_tab_is_rejected_without_writing() {
        let aead = EnvelopeCrypto;
        let kek = WrapCrypto::default();
        let mac = MetaMac;
        let mac_key = TestMacKey(b"mac-key".to_vec());
        let kek_key = TestKekKey(vec![1; 8]);
        let old_dek = TestDek(vec![2; 4]);

        let mut envelopes = MemoryEnvelopes::default();
        let mut metas = MemoryMetas::default();
        metas
            .slots
            .borrow_mut()
            .insert(StateKind::FscpSession, meta("dek-2"));

        let nonce = nonce();
        let result = block_on(rotate_kind(
            &context(&aead, &kek, &mac, &mac_key, &kek_key, &old_dek),
            &mut envelopes,
            &mut metas,
            &plan("dek-1", "dek-3", &nonce),
            |len| vec![0x55; len],
        ));

        assert!(matches!(result, Err(RotationError::StaleMeta)));
        assert_eq!(metas.writes.get(), 0);
        assert_eq!(
            kek.generated.get(),
            0,
            "no key is created for a stale caller"
        );
    }

    #[test]
    fn a_cross_account_or_cross_profile_record_is_rejected() {
        for mutate in [
            (|m: &mut ClientStateKeyMeta| m.account_id = "account-2".to_owned()) as fn(&mut _),
            |m: &mut ClientStateKeyMeta| m.profile_id = "social.shell.v1".to_owned(),
        ] {
            let aead = EnvelopeCrypto;
            let kek = WrapCrypto::default();
            let mac = MetaMac;
            let mac_key = TestMacKey(b"mac-key".to_vec());
            let kek_key = TestKekKey(vec![1; 8]);
            let old_dek = TestDek(vec![2; 4]);

            let mut foreign = meta("dek-1");
            mutate(&mut foreign);
            foreign.mac = block_on(sign_meta(&MetaMac, &mac_key, &foreign)).expect("sign");

            let mut envelopes = MemoryEnvelopes::default();
            let mut metas = MemoryMetas::default();
            metas
                .slots
                .borrow_mut()
                .insert(StateKind::FscpSession, foreign);

            let nonce = nonce();
            let result = block_on(rotate_kind(
                &context(&aead, &kek, &mac, &mac_key, &kek_key, &old_dek),
                &mut envelopes,
                &mut metas,
                &plan("dek-1", "dek-2", &nonce),
                |len| vec![0x55; len],
            ));
            assert!(matches!(result, Err(RotationError::IdentityMismatch)));
            assert_eq!(metas.writes.get(), 0);
        }
    }

    #[test]
    fn an_in_place_aead_change_is_rejected() {
        let aead = EnvelopeCrypto;
        let kek = WrapCrypto::default();
        let mac = MetaMac;
        let mac_key = TestMacKey(b"mac-key".to_vec());
        let kek_key = TestKekKey(vec![1; 8]);
        let old_dek = TestDek(vec![2; 4]);

        let mut envelopes = MemoryEnvelopes::default();
        envelopes.slots.borrow_mut().insert(
            StateKind::FscpSession,
            stored_envelope("dek-1", &old_dek, Aead::XChaCha20Poly1305, &[0x01; 24]),
        );
        let mut metas = MemoryMetas::default();
        metas
            .slots
            .borrow_mut()
            .insert(StateKind::FscpSession, meta("dek-1"));

        let nonce = nonce();
        let result = block_on(rotate_kind(
            &context(&aead, &kek, &mac, &mac_key, &kek_key, &old_dek),
            &mut envelopes,
            &mut metas,
            &plan("dek-1", "dek-2", &nonce),
            |len| vec![0x55; len],
        ));

        assert!(matches!(
            result,
            Err(RotationError::AeadMismatch {
                found: "xchacha20-poly1305",
                expected: "aes256-gcm"
            })
        ));
    }

    #[test]
    fn the_kill_switch_stops_writes_and_keeps_the_record() {
        let record = meta("dek-1");
        let dek = TestDek(vec![1; 4]);

        let blocked = block_on(seal_for_meta(
            &EnvelopeCrypto,
            &dek,
            &record,
            &WriteContext {
                envelope_aead: Aead::Aes256Gcm,
                revision: 1,
                plaintext: b"payload",
                writes_enabled: false,
            },
            |len| vec![0x01; len],
        ));
        assert!(matches!(
            blocked,
            Err(WriteError::Meta(MetaError::WritesDisabled))
        ));
        record.check().expect("the record stays readable");

        let (envelope, next) = block_on(seal_for_meta(
            &EnvelopeCrypto,
            &dek,
            &record,
            &WriteContext {
                envelope_aead: Aead::Aes256Gcm,
                revision: 1,
                plaintext: b"payload",
                writes_enabled: true,
            },
            |len| vec![0x01; len],
        ))
        .expect("a write is allowed again");
        assert_eq!(envelope.revision, 1);
        assert_eq!(next.writes, 1);
        assert_eq!(
            block_on(open(
                &EnvelopeCrypto,
                &dek,
                StateKind::FscpSession,
                &envelope,
                ACCOUNT,
                PROFILE
            ))
            .expect("read back"),
            b"payload"
        );
    }

    #[test]
    fn rotation_resets_the_budget_and_allows_writes_again() {
        let aead = EnvelopeCrypto;
        let kek = WrapCrypto::default();
        let mac = MetaMac;
        let mac_key = TestMacKey(b"mac-key".to_vec());
        let kek_key = TestKekKey(vec![0x11; 8]);
        let old_dek = TestDek(vec![0x22; 4]);

        let mut exhausted = meta("dek-1");
        exhausted.writes = exhausted.write_limit;
        exhausted.mac = block_on(sign_meta(&MetaMac, &mac_key, &exhausted)).expect("sign");
        assert!(matches!(
            exhausted.next_write(Aead::Aes256Gcm, true),
            Err(MetaError::WriteLimitReached { .. })
        ));

        let mut envelopes = MemoryEnvelopes::default();
        let mut metas = MemoryMetas::default();
        metas
            .slots
            .borrow_mut()
            .insert(StateKind::FscpSession, exhausted);

        let nonce = nonce();
        let outcome = block_on(rotate_kind(
            &context(&aead, &kek, &mac, &mac_key, &kek_key, &old_dek),
            &mut envelopes,
            &mut metas,
            &plan("dek-1", "dek-2", &nonce),
            |len| vec![0x66; len],
        ))
        .expect("rotation of an exhausted record");
        assert_eq!(outcome.meta.writes, 0);

        let new_dek = TestDek(vec![1; 4]);
        let written = block_on(seal_for_meta(
            &EnvelopeCrypto,
            &new_dek,
            &outcome.meta,
            &WriteContext {
                envelope_aead: Aead::Aes256Gcm,
                revision: 2,
                plaintext: b"after rotation",
                writes_enabled: true,
            },
            |len| vec![0x03; len],
        ));
        assert!(written.is_ok(), "the rotated DEK has a fresh budget");
    }

    #[test]
    fn one_million_nonces_are_unique_per_key_and_length() {
        for aead in [Aead::Aes256Gcm, Aead::XChaCha20Poly1305] {
            let record = meta("dek-1");
            let dek = TestDek(vec![0x5a; 16]);
            let mut state = 0x243f_6a88_85a3_08d3_u64;
            let mut current = record;
            // The source is a deterministic stand-in for the platform CSPRNG: the property under
            // test is that 1M writes reach the envelope with the nonce they drew, not that a
            // particular generator is random.
            let mut seen: HashSet<[u8; 25]> = HashSet::with_capacity(1_000_000);
            for index in 0..1_000_000_u64 {
                let (envelope, next) = block_on(seal_for_meta(
                    &EnvelopeCrypto,
                    &dek,
                    &current,
                    &WriteContext {
                        envelope_aead: aead,
                        revision: index + 1,
                        plaintext: b"x",
                        writes_enabled: true,
                    },
                    |len| nonce_source(&mut state, len),
                ))
                .expect("seal");
                assert_eq!(envelope.nonce.len(), aead.nonce_len());
                let mut key = [0_u8; 25];
                key[0] = envelope.nonce.len() as u8;
                key[1..=envelope.nonce.len()].copy_from_slice(&envelope.nonce);
                assert!(seen.insert(key), "nonce reused at write {index} ({aead:?})");
                current = next;
            }
            assert_eq!(current.writes, 1_000_000);
        }
    }

    /// Deterministic 8-byte counter source used by the 1M-writes property test.
    fn nonce_source(state: &mut u64, len: usize) -> Vec<u8> {
        let mut out = vec![0_u8; len];
        for chunk in out.chunks_mut(8) {
            *state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let bytes = state.to_be_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
        out
    }

    #[test]
    fn a_fresh_meta_round_trips_through_json_and_the_keyring() {
        let record = meta("dek-1");
        let json = serde_json::to_string(&record).expect("serialize");
        let back: ClientStateKeyMeta = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, record);

        let mut keyring = Keyring::new();
        keyring.insert(back.clone()).expect("load");
        assert_eq!(keyring.get(StateKind::FscpSession), Some(&back));
        assert_eq!(keyring.get(StateKind::FscpProfile), None);
    }

    #[test]
    fn a_record_that_never_existed_cannot_be_rotated() {
        let aead = EnvelopeCrypto;
        let kek = WrapCrypto::default();
        let mac = MetaMac;
        let mac_key = TestMacKey(b"mac-key".to_vec());
        let kek_key = TestKekKey(vec![1; 8]);
        let old_dek = TestDek(vec![2; 4]);
        let mut envelopes = MemoryEnvelopes::default();
        let mut metas = MemoryMetas::default();
        let nonce = nonce();
        let result = block_on(rotate_kind(
            &context(&aead, &kek, &mac, &mac_key, &kek_key, &old_dek),
            &mut envelopes,
            &mut metas,
            &plan("dek-1", "dek-2", &nonce),
            |len| vec![0x55; len],
        ));
        assert!(matches!(result, Err(RotationError::NoMeta)));
    }

    #[test]
    fn the_seed_envelope_uses_the_current_format_version() {
        let envelope = stored_envelope("dek-1", &TestDek(vec![1]), Aead::Aes256Gcm, &[0; 12]);
        assert_eq!(envelope.version, CURRENT_ENVELOPE_VERSION);
    }
}
