#![cfg(feature = "fcs2")]

//! Owner-scoped sender account-identity anchors of `WebFscpV2Store`.
//!
//! Storage only: the store caches an `AccountIdentityPublicV2` per `(senderUserUuid, keyEpochId)`
//! in its state, and stores its public key halves in the sealed `fscp.v2` document. The durable
//! cases reuse the in-memory sealer/vault harness of `tests/fscp_v2_persist.rs`, so `persist`/`open`
//! run the same platform path the browser runs.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::AccountIdentityPublicV2;
use flora_client_state::{
    Aead, AeadAdapter, ClientStateEnvelope, EnvelopeHeader, StateError, accept_write,
};
use flora_client_web::web::{
    FSCP_V2_DEK_ID, FSCP_V2_KIND, SealedV2Platform, V2StateSealer, V2StateVault, WebFscpV2Store,
    WebFscpV2StoreError,
};
use uuid::Uuid;

const PROFILE: &str = "fscp.v2.web.test.v1";
const OWNER: &str = "11111111-1111-4111-8111-111111111111";
const OTHER_OWNER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const SENDER: &str = "cdcdcdcd-cdcd-4cdc-8cdc-cdcdcdcdcdcd";
const OTHER_SENDER: &str = "cececece-cece-4ece-8ece-cececececece";
const EPOCH: &str = "33333333-3333-4333-8333-333333333333";
const OTHER_EPOCH: &str = "44444444-4444-4444-8444-444444444444";

const SEAL_KEY: [u8; 32] = [0x5a; 32];

// ---------------------------------------------------------------------------
// Deterministic executor and platform (mirrors `tests/fscp_v2_persist.rs`)
// ---------------------------------------------------------------------------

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
struct TestAeadError;

impl std::fmt::Display for TestAeadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("test aead authentication failed")
    }
}

impl std::error::Error for TestAeadError {}

/// XOR with a 32-byte key plus an 8-byte FNV-style tag over `aad || nonce || plaintext`.
struct XorAead;

fn tag(aad: &[u8], nonce: &[u8], body: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in aad.iter().chain(nonce).chain(body) {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

impl AeadAdapter for XorAead {
    type Key = [u8; 32];
    type Error = TestAeadError;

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
            .map(|(index, byte)| byte ^ key[index % key.len()])
            .collect();
        out.extend_from_slice(&tag(aad, nonce, plaintext).to_be_bytes());
        Ok(out)
    }

    async fn open(
        &self,
        key: &Self::Key,
        nonce: &[u8],
        aad: &[u8],
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, Self::Error> {
        let (body, tag_bytes) =
            ciphertext.split_at(ciphertext.len().checked_sub(8).ok_or(TestAeadError)?);
        let plaintext: Vec<u8> = body
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ key[index % key.len()])
            .collect();
        if tag(aad, nonce, &plaintext).to_be_bytes() != tag_bytes {
            return Err(TestAeadError);
        }
        Ok(plaintext)
    }
}

struct TestSealer {
    profile_id: String,
    key: [u8; 32],
    nonce: Cell<u64>,
}

impl TestSealer {
    fn new(profile_id: &str, key: [u8; 32]) -> Self {
        Self {
            profile_id: profile_id.to_owned(),
            key,
            nonce: Cell::new(0),
        }
    }
}

impl V2StateSealer for TestSealer {
    async fn seal(
        &self,
        revision: u64,
        account_id: &str,
        plaintext: &[u8],
    ) -> Result<ClientStateEnvelope, WebFscpV2StoreError> {
        let counter = self.nonce.get();
        self.nonce.set(counter.wrapping_add(1));
        let mut nonce = [0_u8; 12];
        nonce[..8].copy_from_slice(&counter.to_be_bytes());
        let header = EnvelopeHeader {
            kind: FSCP_V2_KIND,
            revision,
            key_id: FSCP_V2_DEK_ID,
            aead: Aead::Aes256Gcm,
            nonce: &nonce,
            account_id,
            profile_id: &self.profile_id,
        };
        flora_client_state::seal(&XorAead, &self.key, &header, plaintext)
            .await
            .map_err(|error| WebFscpV2StoreError::Persistence(Box::new(error)))
    }

    async fn open(
        &self,
        envelope: &ClientStateEnvelope,
        account_id: &str,
    ) -> Result<Vec<u8>, WebFscpV2StoreError> {
        flora_client_state::open(
            &XorAead,
            &self.key,
            FSCP_V2_KIND,
            envelope,
            account_id,
            &self.profile_id,
        )
        .await
        .map_err(|error| match error {
            StateError::Envelope(inner) => WebFscpV2StoreError::Envelope(inner),
            StateError::Adapter(_) => WebFscpV2StoreError::Unreadable,
        })
    }
}

#[derive(Clone, Default)]
struct MemoryVault {
    slot: Rc<RefCell<Option<ClientStateEnvelope>>>,
}

impl MemoryVault {
    fn stored(&self) -> Option<ClientStateEnvelope> {
        self.slot.borrow().clone()
    }
}

impl V2StateVault for MemoryVault {
    async fn read(&self) -> Result<Option<ClientStateEnvelope>, WebFscpV2StoreError> {
        Ok(self.slot.borrow().clone())
    }

    async fn write(&self, envelope: ClientStateEnvelope) -> Result<(), WebFscpV2StoreError> {
        let stored = self.slot.borrow().clone();
        accept_write(stored.as_ref(), &envelope).map_err(WebFscpV2StoreError::Envelope)?;
        *self.slot.borrow_mut() = Some(envelope);
        Ok(())
    }
}

fn platform(vault: &MemoryVault, key: [u8; 32]) -> SealedV2Platform<TestSealer, MemoryVault> {
    SealedV2Platform::new(TestSealer::new(PROFILE, key), vault.clone())
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("fixture uuid")
}

fn identity() -> AccountIdentityPublicV2 {
    AccountIdentityPublicV2::from_public_keys([7_u8; 32], vec![9_u8; 1952])
        .expect("test account identity")
}

fn other_identity() -> AccountIdentityPublicV2 {
    AccountIdentityPublicV2::from_public_keys([8_u8; 32], vec![10_u8; 1952])
        .expect("test account identity")
}

fn third_identity() -> AccountIdentityPublicV2 {
    AccountIdentityPublicV2::from_public_keys([11_u8; 32], vec![12_u8; 1952])
        .expect("test account identity")
}

// ---------------------------------------------------------------------------
// In-memory cache
// ---------------------------------------------------------------------------

#[test]
fn a_recorded_identity_is_returned_as_an_equal_clone() {
    let store = WebFscpV2Store::new(OWNER).expect("store");
    let sender = uuid(SENDER);
    let epoch = uuid(EPOCH);
    assert!(store.cached_sender_identity(sender, epoch).is_none());

    let recorded = identity();
    store.record_sender_identity(sender, epoch, recorded.clone());

    let cached = store
        .cached_sender_identity(sender, epoch)
        .expect("cached identity");
    assert_eq!(cached, recorded);
    assert_eq!(cached.ed25519_public_key(), &[7_u8; 32]);
    assert_eq!(cached.ml_dsa_65_public_key(), &[9_u8; 1952][..]);
}

#[test]
fn anchors_are_isolated_by_sender_and_epoch_and_overwrite_in_place() {
    let store = WebFscpV2Store::new(OWNER).expect("store");
    let sender = uuid(SENDER);
    let other_sender = uuid(OTHER_SENDER);
    let epoch = uuid(EPOCH);
    let other_epoch = uuid(OTHER_EPOCH);

    store.record_sender_identity(sender, epoch, identity());
    store.record_sender_identity(other_sender, epoch, other_identity());
    store.record_sender_identity(sender, other_epoch, third_identity());

    assert_eq!(
        store.cached_sender_identity(sender, epoch),
        Some(identity())
    );
    assert_eq!(
        store.cached_sender_identity(other_sender, epoch),
        Some(other_identity())
    );
    assert_eq!(
        store.cached_sender_identity(sender, other_epoch),
        Some(third_identity())
    );
    assert!(
        store
            .cached_sender_identity(other_sender, other_epoch)
            .is_none(),
        "an unrecorded (sender, epoch) pair stays empty"
    );

    let replacement = AccountIdentityPublicV2::from_public_keys([13_u8; 32], vec![14_u8; 1952])
        .expect("replacement identity");
    store.record_sender_identity(sender, epoch, replacement.clone());
    assert_eq!(
        store.cached_sender_identity(sender, epoch),
        Some(replacement),
        "recording the same key replaces the value"
    );
}

#[test]
fn clear_sender_identities_wipes_every_anchor() {
    let store = WebFscpV2Store::new(OWNER).expect("store");
    let sender = uuid(SENDER);
    let other_sender = uuid(OTHER_SENDER);
    let epoch = uuid(EPOCH);
    let other_epoch = uuid(OTHER_EPOCH);

    store.record_sender_identity(sender, epoch, identity());
    store.record_sender_identity(other_sender, other_epoch, other_identity());
    store.clear_sender_identities();

    assert!(store.cached_sender_identity(sender, epoch).is_none());
    assert!(
        store
            .cached_sender_identity(other_sender, other_epoch)
            .is_none()
    );

    store.record_sender_identity(sender, epoch, identity());
    assert_eq!(
        store.cached_sender_identity(sender, epoch),
        Some(identity()),
        "the cache accepts anchors again after a clear"
    );
}

// ---------------------------------------------------------------------------
// Durable store: anchors round-trip through the sealed document
// ---------------------------------------------------------------------------

#[test]
fn anchors_are_persisted_and_a_reopen_restores_them() {
    block_on(async {
        let vault = MemoryVault::default();
        let store = WebFscpV2Store::open_with_platform(OWNER, platform(&vault, SEAL_KEY))
            .await
            .expect("open empty");
        store.record_sender_identity(uuid(SENDER), uuid(EPOCH), identity());
        store.record_sender_identity(uuid(OTHER_SENDER), uuid(OTHER_EPOCH), other_identity());

        store.persist().await.expect("persist");
        drop(store);

        let reopened = WebFscpV2Store::open_with_platform(OWNER, platform(&vault, SEAL_KEY))
            .await
            .expect("reopen the same owner");
        assert_eq!(
            reopened.cached_sender_identity(uuid(SENDER), uuid(EPOCH)),
            Some(identity()),
            "a durable reopen restores every anchor"
        );
        assert_eq!(
            reopened.cached_sender_identity(uuid(OTHER_SENDER), uuid(OTHER_EPOCH)),
            Some(other_identity())
        );

        reopened
            .persist()
            .await
            .expect("the reopened document is decodable and writable");
        assert_eq!(
            vault.stored().expect("envelope").revision,
            2,
            "the revision is strictly monotonic"
        );
    });
}

#[test]
fn two_stores_of_different_owners_do_not_share_anchors() {
    let store = WebFscpV2Store::new(OWNER).expect("store");
    let other_store = WebFscpV2Store::new(OTHER_OWNER).expect("store");
    let sender = uuid(SENDER);
    let epoch = uuid(EPOCH);

    store.record_sender_identity(sender, epoch, identity());
    assert!(
        other_store.cached_sender_identity(sender, epoch).is_none(),
        "another owner's store sees no anchors"
    );

    other_store.record_sender_identity(sender, epoch, other_identity());
    assert_eq!(
        store.cached_sender_identity(sender, epoch),
        Some(identity())
    );
    assert_eq!(
        other_store.cached_sender_identity(sender, epoch),
        Some(other_identity())
    );
}
