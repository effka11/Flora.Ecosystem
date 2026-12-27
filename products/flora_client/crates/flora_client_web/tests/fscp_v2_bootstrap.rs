#![cfg(feature = "fcs2")]

//! Web FCS-2 epoch bootstrap (`src/web/fscp_v2_epoch.rs`) over the durable sealed store
//! (`src/web/fscp_v2_store.rs`, `src/web/fscp_v2_persist.rs`) and the `JsTransport` seam.
//!
//! The real `flora-client-fscp` orchestration and hybrid device material drive every case; only
//! the platform AEAD, the envelope slot and the JS callback are replaced. The fake transport can
//! decrypt the vault slot inside `send`, so the tests observe the persisted payload at the exact
//! moment of the POST, which is what proves persist-before-POST.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client::TransportError;
use flora_client_fscp::v2::{
    FscpV2StoredDeviceRecord, FscpV2StoredDeviceStatus, SecureRandom, encode_base64url_v2,
};
use flora_client_fscp::v2_backup::{BackupRevisionPinV2, BackupWatermarkV2};
use flora_client_fscp::v2_bootstrap::{
    FscpV2BootstrapError, FscpV2BootstrapVault, FscpV2PendingBootstrapV2,
};
use flora_client_fscp::v2_material::FscpV2DeviceMaterialSpecV2;
use flora_client_fscp::v2_rotation::{BackupAccountIdentityKeysV2, FscpV2RotationEpochMaterialV2};
use flora_client_state::{
    Aead, AeadAdapter, ClientStateEnvelope, EnvelopeError, EnvelopeHeader, StateError, accept_write,
};
use flora_client_web::web::{
    FSCP_V2_DEK_ID, FSCP_V2_KIND, FscpV2EpochReply, JsTransport, SealedV2Platform, V2StateSealer,
    V2StateVault, WebFscpV2FacadeError, WebFscpV2Store, WebFscpV2StoreError,
    WebV2BootstrapOutcomeV2, WebV2BootstrapRequestV2, WebV2EpochApi, bootstrap_epoch_with,
    discard_pending_bootstrap, parse_epoch_reply,
};
use fscp_client::v2::{EpochRotationRejectV2, canonical_json_v2_bytes};
use fscp_crypto::CryptoError;
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::v2::RootKey;
use serde_json::{Value, json};
use uuid::Uuid;

const PROFILE: &str = "fscp.v2.web.bootstrap.test.v1";
const USER: &str = "11111111-1111-4111-8111-111111111111";
const DEVICE: &str = "22222222-2222-4222-8222-222222222222";
const NEW_EPOCH: &str = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
const RESUMED_EPOCH: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const SIGNED_PRE_KEY: &str = "44444444-4444-4444-8444-444444444444";
const ONE_TIME_PRE_KEY: &str = "55555555-5555-4555-8555-555555555555";
const UX_CONFIRMATION: &str = "77777777-7777-4777-8777-777777777777";
const IDEMPOTENCY: &str = "12345678-1234-4234-8234-123456789abc";
const OTHER_IDEMPOTENCY: &str = "abcdefab-cdef-4def-8def-abcdefabcdef";
const BACKUP_KEY: &str = "88888888-8888-4888-8888-888888888888";
const CREATED_AT: &str = "2026-12-05T09:00:00.000Z";
const SEAL_KEY: [u8; 32] = [0x5a; 32];

// ---------------------------------------------------------------------------
// Deterministic executor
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

// ---------------------------------------------------------------------------
// In-memory platform: deterministic sealer plus one envelope slot
// ---------------------------------------------------------------------------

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

/// A durable slot that always reads empty and refuses every write, like a hostile or full
/// IndexedDB; the counter records the attempts the platform made.
#[derive(Clone, Default)]
struct FailingVault {
    attempts: Rc<Cell<u32>>,
}

impl V2StateVault for FailingVault {
    async fn read(&self) -> Result<Option<ClientStateEnvelope>, WebFscpV2StoreError> {
        Ok(None)
    }

    async fn write(&self, _envelope: ClientStateEnvelope) -> Result<(), WebFscpV2StoreError> {
        self.attempts.set(self.attempts.get().wrapping_add(1));
        Err(WebFscpV2StoreError::NotDurable)
    }
}

/// A durable slot that accepts its very first write and refuses every later one, like a browser
/// losing IndexedDB right after the POST: the saved envelope stays at the pre-POST pending state.
/// The counter records every attempt, the inner slot keeps the accepted envelope for inspection.
#[derive(Clone, Default)]
struct FailAfterFirstWriteVault {
    attempts: Rc<Cell<u32>>,
    slot: MemoryVault,
}

impl V2StateVault for FailAfterFirstWriteVault {
    async fn read(&self) -> Result<Option<ClientStateEnvelope>, WebFscpV2StoreError> {
        self.slot.read().await
    }

    async fn write(&self, envelope: ClientStateEnvelope) -> Result<(), WebFscpV2StoreError> {
        let attempts = self.attempts.get().wrapping_add(1);
        self.attempts.set(attempts);
        if attempts > 1 {
            return Err(WebFscpV2StoreError::NotDurable);
        }
        self.slot.write(envelope).await
    }
}

/// A durable slot that accepts its first `accepted_writes` writes and refuses every later one, like
/// a browser losing IndexedDB at a chosen point of a multi-write sequence: the accepted envelope
/// stays in the slot for inspection. The counter records every attempt.
#[derive(Clone)]
struct FailAfterNWritesVault {
    accepted_writes: u32,
    attempts: Rc<Cell<u32>>,
    slot: MemoryVault,
}

impl FailAfterNWritesVault {
    fn new(accepted_writes: u32) -> Self {
        Self {
            accepted_writes,
            attempts: Rc::new(Cell::new(0)),
            slot: MemoryVault::default(),
        }
    }
}

impl V2StateVault for FailAfterNWritesVault {
    async fn read(&self) -> Result<Option<ClientStateEnvelope>, WebFscpV2StoreError> {
        self.slot.read().await
    }

    async fn write(&self, envelope: ClientStateEnvelope) -> Result<(), WebFscpV2StoreError> {
        let attempts = self.attempts.get().wrapping_add(1);
        self.attempts.set(attempts);
        if attempts > self.accepted_writes {
            return Err(WebFscpV2StoreError::NotDurable);
        }
        self.slot.write(envelope).await
    }
}

/// A durable slot that fails one chosen write and accepts every other one, like a transient
/// IndexedDB failure: the failed attempt leaves the slot untouched and a later retry can still
/// advance it. The counter records every attempt.
#[derive(Clone)]
struct FailOnceVault {
    fail_on_write: u32,
    attempts: Rc<Cell<u32>>,
    slot: MemoryVault,
}

impl FailOnceVault {
    fn new(fail_on_write: u32) -> Self {
        Self {
            fail_on_write,
            attempts: Rc::new(Cell::new(0)),
            slot: MemoryVault::default(),
        }
    }
}

impl V2StateVault for FailOnceVault {
    async fn read(&self) -> Result<Option<ClientStateEnvelope>, WebFscpV2StoreError> {
        self.slot.read().await
    }

    async fn write(&self, envelope: ClientStateEnvelope) -> Result<(), WebFscpV2StoreError> {
        let attempts = self.attempts.get().wrapping_add(1);
        self.attempts.set(attempts);
        if attempts == self.fail_on_write {
            return Err(WebFscpV2StoreError::NotDurable);
        }
        self.slot.write(envelope).await
    }
}

fn platform(vault: &MemoryVault, key: [u8; 32]) -> SealedV2Platform<TestSealer, MemoryVault> {
    SealedV2Platform::new(TestSealer::new(PROFILE, key), vault.clone())
}

fn open_store(vault: &MemoryVault) -> WebFscpV2Store {
    block_on(WebFscpV2Store::open_with_platform(
        USER,
        platform(vault, SEAL_KEY),
    ))
    .expect("durable store")
}

#[test]
fn a_stale_durable_store_cannot_overwrite_a_newer_revision() {
    let vault = MemoryVault::default();
    let first = open_store(&vault);
    let second = open_store(&vault);

    block_on(first.persist()).expect("first writer persists");
    let stored = vault.slot.borrow().clone().expect("stored envelope");
    assert_eq!(stored.revision, 1);

    let stale = block_on(second.persist()).expect_err("stale writer is refused");
    assert!(matches!(
        stale,
        WebFscpV2StoreError::Envelope(EnvelopeError::StaleRevision {
            stored: 1,
            found: 0,
        })
    ));
    let after = vault.slot.borrow().clone().expect("stored envelope");
    assert_eq!(after.revision, 1);
    assert_eq!(after.ciphertext, stored.ciphertext);

    block_on(first.persist()).expect("the winning handle keeps persisting");
    assert_eq!(vault.slot.borrow().clone().expect("stored").revision, 2);

    let reopened = open_store(&vault);
    block_on(reopened.persist()).expect("the reloaded handle persists the next revision");
    assert_eq!(vault.slot.borrow().clone().expect("stored").revision, 3);

    // A cleared slot sits at revision 0, so a handle loaded at revision 3 must not resurrect it.
    *vault.slot.borrow_mut() = None;
    let cleared = block_on(reopened.persist()).expect_err("a cleared slot is not resurrected");
    assert!(matches!(
        cleared,
        WebFscpV2StoreError::Envelope(EnvelopeError::StaleRevision {
            stored: 0,
            found: 3,
        })
    ));
    assert!(vault.slot.borrow().is_none());
}

#[test]
fn a_transient_write_failure_does_not_advance_the_expected_revision() {
    let vault = FailOnceVault::new(2);
    let store = block_on(WebFscpV2Store::open_with_platform(
        USER,
        SealedV2Platform::new(TestSealer::new(PROFILE, SEAL_KEY), vault.clone()),
    ))
    .expect("durable store");

    block_on(store.persist()).expect("the first write is accepted");
    assert_eq!(
        vault.slot.slot.borrow().clone().expect("stored").revision,
        1
    );

    let failed = block_on(store.persist()).expect_err("the transient write failure is surfaced");
    assert!(matches!(failed, WebFscpV2StoreError::NotDurable));
    assert_eq!(
        vault.slot.slot.borrow().clone().expect("stored").revision,
        1
    );

    block_on(store.persist()).expect("the retry advances the stored revision");
    assert_eq!(
        vault.slot.slot.borrow().clone().expect("stored").revision,
        2
    );
}

fn open_failing_store(vault: FailingVault) -> WebFscpV2Store {
    block_on(WebFscpV2Store::open_with_platform(
        USER,
        SealedV2Platform::new(TestSealer::new(PROFILE, SEAL_KEY), vault),
    ))
    .expect("durable store")
}

fn open_fail_after_first_write_store(vault: FailAfterFirstWriteVault) -> WebFscpV2Store {
    block_on(WebFscpV2Store::open_with_platform(
        USER,
        SealedV2Platform::new(TestSealer::new(PROFILE, SEAL_KEY), vault),
    ))
    .expect("durable store")
}

/// Open the sealed `fscp.v2` envelope the way `open_with_platform` does and parse its payload.
fn open_payload(vault: &MemoryVault) -> Value {
    let envelope = vault.slot.borrow().clone().expect("persisted envelope");
    let sealer = TestSealer::new(PROFILE, SEAL_KEY);
    let plaintext = block_on(sealer.open(&envelope, USER)).expect("open persisted payload");
    serde_json::from_slice(&plaintext).expect("persisted payload json")
}

// ---------------------------------------------------------------------------
// Deterministic entropy and host double
// ---------------------------------------------------------------------------

/// Deterministic byte source: the tests need distinct keys, not entropy.
struct CountingRng {
    next: u8,
}

impl CountingRng {
    fn new(seed: u8) -> Self {
        Self { next: seed }
    }
}

impl SecureRandom for CountingRng {
    fn fill_bytes(&mut self, destination: &mut [u8]) -> Result<(), CryptoError> {
        for byte in destination {
            *byte = self.next;
            self.next = self.next.wrapping_add(1);
        }
        Ok(())
    }
}

/// Host double: records the request strings, answers canned replies in order and, when a vault is
/// attached, decrypts the sealed payload inside `send`.
#[derive(Clone)]
struct FakeTransport {
    replies: Rc<RefCell<VecDeque<String>>>,
    requests: Rc<RefCell<Vec<String>>>,
    observed: Rc<RefCell<Option<Value>>>,
    vault: Option<MemoryVault>,
}

impl FakeTransport {
    fn new(replies: Vec<String>) -> Self {
        Self {
            replies: Rc::new(RefCell::new(replies.into())),
            requests: Rc::new(RefCell::new(Vec::new())),
            observed: Rc::new(RefCell::new(None)),
            vault: None,
        }
    }

    fn inspecting(replies: Vec<String>, vault: &MemoryVault) -> Self {
        Self {
            vault: Some(vault.clone()),
            ..Self::new(replies)
        }
    }

    fn requests(&self) -> Vec<String> {
        self.requests.borrow().clone()
    }

    fn observed(&self) -> Option<Value> {
        self.observed.borrow().clone()
    }
}

impl JsTransport for FakeTransport {
    async fn send(&self, request_json: String) -> String {
        self.requests.borrow_mut().push(request_json);
        if let Some(vault) = &self.vault {
            *self.observed.borrow_mut() = Some(open_payload(vault));
        }
        self.replies.borrow_mut().pop_front().expect("canned reply")
    }
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("fixture uuid")
}

fn canonical(value: &Value) -> Vec<u8> {
    canonical_json_v2_bytes(value).expect("canonical JSON")
}

/// The closed request object of one account state; `active` and `locked` callers add their proof
/// field where the test needs it.
fn bootstrap_request(account_state: &str) -> Value {
    json!({
        "accountState": account_state,
        "newKeyEpochId": NEW_EPOCH,
        "idempotencyKey": IDEMPOTENCY,
        "uxConfirmationId": UX_CONFIRMATION,
        "deviceUuid": DEVICE,
        "signedPreKeyId": SIGNED_PRE_KEY,
        "oneTimePreKeyIds": [ONE_TIME_PRE_KEY],
        "passphrase": "bootstrap passphrase",
        "saltBase64Url": encode_base64url_v2(&[0x22_u8; 16]),
        "nonceBase64Url": encode_base64url_v2(&[0x23_u8; 24]),
        "backupKeyId": BACKUP_KEY,
        "createdAt": CREATED_AT,
        "updatedAt": CREATED_AT,
    })
}

fn parsed_request(value: &Value) -> WebV2BootstrapRequestV2 {
    WebV2BootstrapRequestV2::from_json(value).expect("bootstrap request")
}

fn material_spec(key_epoch_id: Uuid) -> FscpV2DeviceMaterialSpecV2 {
    FscpV2DeviceMaterialSpecV2 {
        user_uuid: uuid(USER),
        device_uuid: uuid(DEVICE),
        key_epoch_id,
        signed_pre_key_id: uuid(SIGNED_PRE_KEY),
        one_time_pre_key_ids: vec![uuid(ONE_TIME_PRE_KEY)],
    }
}

fn device_record(device_uuid: Uuid, key_epoch_id: Uuid) -> FscpV2StoredDeviceRecord {
    FscpV2StoredDeviceRecord {
        device_uuid,
        key_epoch_id,
        status: FscpV2StoredDeviceStatus::Active,
        bundle: json!({"version": 2, "deviceUuid": device_uuid}),
    }
}

fn epoch_material(key_epoch_id: Uuid) -> FscpV2RotationEpochMaterialV2 {
    let ed25519_private = [0x31_u8; 32];
    let ed25519_public = *Ed25519Keypair::from_seed(&ed25519_private)
        .public_key()
        .as_bytes();
    FscpV2RotationEpochMaterialV2::new(
        key_epoch_id,
        RootKey::from_bytes([0x32; 32]),
        &BackupAccountIdentityKeysV2 {
            ed25519_private_key: &ed25519_private,
            ml_dsa65_private_key: &[0x33; 32],
            ed25519_public_key: &ed25519_public,
            ml_dsa65_public_key: &[0x34; 1952],
        },
    )
    .expect("epoch material")
}

fn pending_bootstrap(body: Value) -> FscpV2PendingBootstrapV2 {
    FscpV2PendingBootstrapV2 {
        new_key_epoch_id: uuid(RESUMED_EPOCH),
        idempotency_key: uuid(OTHER_IDEMPOTENCY),
        body,
        new_device: device_record(uuid(DEVICE), uuid(RESUMED_EPOCH)),
        epoch_material: epoch_material(uuid(RESUMED_EPOCH)),
        revision_pin: BackupRevisionPinV2::initial(uuid(RESUMED_EPOCH), 1, 0, 1),
        backup_watermark: BackupWatermarkV2::empty(uuid(RESUMED_EPOCH)),
    }
}

fn put_pending(store: &WebFscpV2Store, pending: &FscpV2PendingBootstrapV2) {
    let mut vault: &WebFscpV2Store = store;
    block_on(vault.put_pending_bootstrap(USER, pending)).expect("put pending");
}

fn pending_of(store: &WebFscpV2Store) -> Option<FscpV2PendingBootstrapV2> {
    block_on(store.get_pending_bootstrap(USER)).expect("pending read")
}

// ---------------------------------------------------------------------------
// Fresh bootstrap
// ---------------------------------------------------------------------------

#[test]
fn a_fresh_bootstrap_posts_the_exact_pending_body_and_applies_the_new_epoch() {
    let vault = MemoryVault::default();
    let store = Rc::new(open_store(&vault));
    let transport = FakeTransport::inspecting(vec![json!({"ok": true}).to_string()], &vault);
    let api = WebV2EpochApi::new(Rc::clone(&store), transport.clone());
    let request = parsed_request(&bootstrap_request("notInitialized"));
    let mut rng = CountingRng::new(0x41);

    let outcome =
        block_on(bootstrap_epoch_with(&store, &api, &mut rng, &request)).expect("fresh bootstrap");
    assert_eq!(
        outcome,
        WebV2BootstrapOutcomeV2::Bootstrapped {
            new_key_epoch_id: uuid(NEW_EPOCH)
        }
    );
    assert_eq!(
        outcome.to_json(),
        json!({"status": "bootstrapped", "newKeyEpochId": NEW_EPOCH})
    );

    let requests = transport.requests();
    assert_eq!(requests.len(), 1);
    let envelope: Value = serde_json::from_str(&requests[0]).expect("request envelope");
    assert_eq!(envelope["op"], json!("postEpochs"));
    assert!(envelope.get("ownerUserUuid").is_none());
    let posted = envelope["payload"].clone();
    assert!(
        posted.get("previousPrimaryKeyEpochId").is_none(),
        "a bootstrap body never names a previous epoch"
    );

    // The fake decrypted the slot inside `send`: the pending body was already there, and the POST
    // carries exactly those bytes.
    let observed = transport
        .observed()
        .expect("the store was persisted before the POST");
    let pending = &observed["pendingBootstrap"];
    assert_eq!(pending["newKeyEpochId"], json!(NEW_EPOCH));
    assert_eq!(canonical(&pending["body"]), canonical(&posted));

    let material = store
        .device_material()
        .expect("material read")
        .expect("material of the new epoch");
    assert_eq!(material.key_epoch_id(), uuid(NEW_EPOCH));
    assert_eq!(material.device_uuid(), uuid(DEVICE));

    let payload = open_payload(&vault);
    assert!(payload["pendingBootstrap"].is_null());
    let applied = payload["appliedEpochs"].as_array().expect("applied epochs");
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0]["keyEpochId"], json!(NEW_EPOCH));
    assert_eq!(
        payload["revisionPin"]["primaryKeyEpochId"],
        json!(NEW_EPOCH)
    );
    assert_eq!(payload["watermark"]["primaryKeyEpochId"], json!(NEW_EPOCH));
    assert_eq!(payload["material"]["keyEpochId"], json!(NEW_EPOCH));
    assert!(pending_of(&store).is_none());
}

#[test]
fn the_durable_store_is_persisted_before_the_js_post() {
    let vault = MemoryVault::default();
    let store = Rc::new(open_store(&vault));
    let transport = FakeTransport::inspecting(vec![json!({"ok": true}).to_string()], &vault);
    let api = WebV2EpochApi::new(Rc::clone(&store), transport.clone());
    let request = parsed_request(&bootstrap_request("notInitialized"));

    block_on(bootstrap_epoch_with(
        &store,
        &api,
        &mut CountingRng::new(0x51),
        &request,
    ))
    .expect("bootstrap");

    let observed = transport
        .observed()
        .expect("send saw a persisted pending slot");
    let envelope: Value = serde_json::from_str(&transport.requests()[0]).expect("request envelope");
    let posted = envelope["payload"].clone();
    let pending = &observed["pendingBootstrap"];
    assert_eq!(pending["newKeyEpochId"], json!(NEW_EPOCH));
    assert_eq!(canonical(&pending["body"]), canonical(&posted));
}

#[test]
fn a_failed_durable_persist_is_a_protocol_error_and_keeps_the_pending_bootstrap() {
    let vault = FailingVault::default();
    let writes = Rc::clone(&vault.attempts);
    let store = Rc::new(open_failing_store(vault));
    let transport = FakeTransport::new(vec![json!({"ok": true}).to_string()]);
    let api = WebV2EpochApi::new(Rc::clone(&store), transport.clone());
    let request = parsed_request(&bootstrap_request("notInitialized"));

    let error = block_on(bootstrap_epoch_with(
        &store,
        &api,
        &mut CountingRng::new(0x91),
        &request,
    ))
    .expect_err("a durable write failure is not an outcome");
    assert!(matches!(
        error,
        WebFscpV2FacadeError::Bootstrap(FscpV2BootstrapError::Transport(TransportError::Protocol))
    ));

    assert!(
        transport.requests().is_empty(),
        "the JS POST must not run when the durable write failed"
    );
    assert!(
        pending_of(&store).is_some(),
        "the in-memory pending bootstrap stays for the next attempt"
    );
    assert_eq!(writes.get(), 1, "exactly one durable write attempt");
}

/// The pre-POST persist succeeded and the POST was accepted, so the epoch is applied in memory;
/// only the final durable write fails. That is a store error, not a protocol error, and the saved
/// envelope still holds the pre-POST pending bootstrap.
#[test]
fn a_failed_final_durable_persist_is_a_store_error_and_keeps_the_saved_pending() {
    let vault = FailAfterFirstWriteVault::default();
    let attempts = Rc::clone(&vault.attempts);
    let store = Rc::new(open_fail_after_first_write_store(vault.clone()));
    let transport = FakeTransport::new(vec![json!({"ok": true}).to_string()]);
    let api = WebV2EpochApi::new(Rc::clone(&store), transport.clone());
    let request = parsed_request(&bootstrap_request("notInitialized"));

    let error = block_on(bootstrap_epoch_with(
        &store,
        &api,
        &mut CountingRng::new(0x95),
        &request,
    ))
    .expect_err("a final durable write failure is not an outcome");
    assert!(matches!(
        error,
        WebFscpV2FacadeError::Store(WebFscpV2StoreError::NotDurable)
    ));

    assert_eq!(
        attempts.get(),
        2,
        "the pre-POST persist and the final persist"
    );
    assert_eq!(
        transport.requests().len(),
        1,
        "the JS POST already ran before the failing write"
    );
    assert!(
        pending_of(&store).is_none(),
        "the accepted epoch is applied in memory and the pending bootstrap is gone"
    );
    let payload = open_payload(&vault.slot);
    assert_eq!(
        payload["pendingBootstrap"]["newKeyEpochId"],
        json!(NEW_EPOCH),
        "the saved durable copy still lags at the pre-POST pending bootstrap"
    );
}

// ---------------------------------------------------------------------------
// Resume
// ---------------------------------------------------------------------------

#[test]
fn a_pending_bootstrap_resumes_with_the_same_bytes_and_material() {
    let vault = MemoryVault::default();
    let store = Rc::new(open_store(&vault));
    let mut rng = CountingRng::new(0x61);
    let material = store
        .ensure_device_material_with_rng(&mut rng, &material_spec(uuid(RESUMED_EPOCH)))
        .expect("material");
    let device_key_id = material.device_key_id();
    drop(material);

    let body = json!({
        "idempotencyKey": OTHER_IDEMPOTENCY,
        "newKeyEpochId": RESUMED_EPOCH,
        "resumeMarker": true,
    });
    put_pending(&store, &pending_bootstrap(body.clone()));

    let transport = FakeTransport::new(vec![json!({"ok": true}).to_string()]);
    let api = WebV2EpochApi::new(Rc::clone(&store), transport.clone());

    // The request names another epoch and `active` without a step-up token: a resume must ignore
    // both and re-send the persisted body.
    let request = parsed_request(&bootstrap_request("active"));
    let outcome = block_on(bootstrap_epoch_with(&store, &api, &mut rng, &request)).expect("resume");
    assert_eq!(
        outcome,
        WebV2BootstrapOutcomeV2::Bootstrapped {
            new_key_epoch_id: uuid(RESUMED_EPOCH)
        }
    );

    let requests = transport.requests();
    assert_eq!(requests.len(), 1);
    let envelope: Value = serde_json::from_str(&requests[0]).expect("request envelope");
    assert_eq!(envelope["op"], json!("postEpochs"));
    assert_eq!(canonical(&envelope["payload"]), canonical(&body));
    assert_eq!(
        serde_json::to_string(&envelope["payload"]).expect("serialized posted body"),
        serde_json::to_string(&body).expect("serialized pending body"),
        "a resume re-sends the exact persisted bytes"
    );

    let after = store
        .device_material()
        .expect("material read")
        .expect("material");
    assert_eq!(after.device_key_id(), device_key_id);
    assert_eq!(after.key_epoch_id(), uuid(RESUMED_EPOCH));
    assert!(pending_of(&store).is_none());
}

/// The resume re-sent the exact pending body and the server accepted it, so the epoch is applied in
/// memory; only the final durable write fails. The saved envelope still holds the pre-POST pending
/// bootstrap, while the in-memory store has already moved to the resumed epoch.
#[test]
fn a_failed_final_durable_persist_after_a_resume_is_a_store_error() {
    let vault = FailAfterNWritesVault::new(2);
    let attempts = Rc::clone(&vault.attempts);
    let store = Rc::new(
        block_on(WebFscpV2Store::open_with_platform(
            USER,
            SealedV2Platform::new(TestSealer::new(PROFILE, SEAL_KEY), vault.clone()),
        ))
        .expect("durable store"),
    );

    let mut rng = CountingRng::new(0x62);
    let material = store
        .ensure_device_material_with_rng(&mut rng, &material_spec(uuid(RESUMED_EPOCH)))
        .expect("material");
    drop(material);

    let body = json!({
        "idempotencyKey": OTHER_IDEMPOTENCY,
        "newKeyEpochId": RESUMED_EPOCH,
        "resumeMarker": true,
    });
    put_pending(&store, &pending_bootstrap(body));
    block_on(store.persist()).expect("seed the durable pending bootstrap");

    let transport = FakeTransport::new(vec![json!({"ok": true}).to_string()]);
    let api = WebV2EpochApi::new(Rc::clone(&store), transport.clone());
    // The resume branch ignores the request and re-sends the persisted body.
    let request = parsed_request(&bootstrap_request("active"));

    let error = block_on(bootstrap_epoch_with(&store, &api, &mut rng, &request))
        .expect_err("a final durable write failure is not an outcome");
    assert!(matches!(
        error,
        WebFscpV2FacadeError::Store(WebFscpV2StoreError::NotDurable)
    ));

    assert_eq!(
        transport.requests().len(),
        1,
        "the resume POST already ran before the failing write"
    );
    assert_eq!(
        attempts.get(),
        3,
        "the seed persist, the pre-POST persist and the final persist"
    );
    assert!(
        pending_of(&store).is_none(),
        "the accepted epoch is applied in memory and the pending bootstrap is gone"
    );
    let payload = open_payload(&vault.slot);
    assert_eq!(
        payload["pendingBootstrap"]["newKeyEpochId"],
        json!(RESUMED_EPOCH),
        "the saved durable copy still lags at the pre-POST pending bootstrap"
    );
    let after = store
        .device_material()
        .expect("material read")
        .expect("material");
    assert_eq!(after.key_epoch_id(), uuid(RESUMED_EPOCH));
}

// ---------------------------------------------------------------------------
// FSM proof presence
// ---------------------------------------------------------------------------

#[test]
fn an_active_account_without_a_step_up_token_is_refused_before_any_change() {
    let vault = MemoryVault::default();
    let store = Rc::new(open_store(&vault));
    let mut rng = CountingRng::new(0x71);
    let material = store
        .ensure_device_material_with_rng(&mut rng, &material_spec(uuid(NEW_EPOCH)))
        .expect("material");
    let before = material.device_key_id();
    drop(material);

    let transport = FakeTransport::new(Vec::new());
    let api = WebV2EpochApi::new(Rc::clone(&store), transport.clone());
    let request = parsed_request(&bootstrap_request("active"));

    let outcome =
        block_on(bootstrap_epoch_with(&store, &api, &mut rng, &request)).expect("outcome");
    assert_eq!(
        outcome,
        WebV2BootstrapOutcomeV2::Rejected(EpochRotationRejectV2::StepUpRequired)
    );
    assert_eq!(
        outcome.to_json(),
        json!({"status": "rejected", "code": "stepUpRequired"})
    );
    assert!(transport.requests().is_empty());
    let after = store
        .device_material()
        .expect("material read")
        .expect("material");
    assert_eq!(after.device_key_id(), before);
    assert!(pending_of(&store).is_none());
    assert!(
        vault.slot.borrow().is_none(),
        "the store is not persisted for a refused proof"
    );
}

#[test]
fn an_active_account_with_a_step_up_token_posts_the_bootstrap() {
    let vault = MemoryVault::default();
    let store = Rc::new(open_store(&vault));
    let transport = FakeTransport::new(vec![json!({"ok": true}).to_string()]);
    let api = WebV2EpochApi::new(Rc::clone(&store), transport.clone());
    let mut value = bootstrap_request("active");
    value["stepUpToken"] = json!("fresh-step-up-token");
    let request = parsed_request(&value);

    let outcome = block_on(bootstrap_epoch_with(
        &store,
        &api,
        &mut CountingRng::new(0x72),
        &request,
    ))
    .expect("bootstrap");
    assert_eq!(
        outcome,
        WebV2BootstrapOutcomeV2::Bootstrapped {
            new_key_epoch_id: uuid(NEW_EPOCH)
        }
    );
    let requests = transport.requests();
    assert_eq!(requests.len(), 1);
    let envelope: Value = serde_json::from_str(&requests[0]).expect("request envelope");
    assert_eq!(envelope["op"], json!("postEpochs"));
    assert_eq!(
        envelope["payload"]["stepUpToken"],
        json!("fresh-step-up-token")
    );
}

// ---------------------------------------------------------------------------
// Server refusals and transport failures
// ---------------------------------------------------------------------------

/// The frozen rejection envelope of `POST .../epochs`.
fn rejection(status: u16, code: &str) -> String {
    json!({"ok": false, "error": {"status": status, "code": code}}).to_string()
}

#[test]
fn a_terminal_refusal_drops_the_pending_bootstrap() {
    let vault = MemoryVault::default();
    let store = Rc::new(open_store(&vault));
    let transport = FakeTransport::new(vec![rejection(
        409,
        "messaging.e2e.epochs.not_allowed_in_current_account_state",
    )]);
    let api = WebV2EpochApi::new(Rc::clone(&store), transport);
    let request = parsed_request(&bootstrap_request("notInitialized"));

    let outcome = block_on(bootstrap_epoch_with(
        &store,
        &api,
        &mut CountingRng::new(0x81),
        &request,
    ))
    .expect("refusal is an outcome");
    assert_eq!(
        outcome,
        WebV2BootstrapOutcomeV2::Rejected(EpochRotationRejectV2::NotAllowed)
    );
    assert_eq!(
        outcome.to_json(),
        json!({"status": "rejected", "code": "notAllowed"})
    );
    assert!(pending_of(&store).is_none());

    let payload = open_payload(&vault);
    assert!(payload["pendingBootstrap"].is_null());
    assert!(
        payload["appliedEpochs"]
            .as_array()
            .expect("applied epochs")
            .is_empty()
    );
    assert!(payload["revisionPin"].is_null());
    assert!(payload["watermark"].is_null());
}

#[test]
fn a_retryable_refusal_keeps_the_pending_bootstrap() {
    let vault = MemoryVault::default();
    let store = Rc::new(open_store(&vault));
    let transport = FakeTransport::new(vec![rejection(
        409,
        "messaging.e2e.key_backup.revision_conflict",
    )]);
    let api = WebV2EpochApi::new(Rc::clone(&store), transport);
    let request = parsed_request(&bootstrap_request("notInitialized"));

    let outcome = block_on(bootstrap_epoch_with(
        &store,
        &api,
        &mut CountingRng::new(0x82),
        &request,
    ))
    .expect("refusal is an outcome");
    assert_eq!(
        outcome,
        WebV2BootstrapOutcomeV2::Rejected(EpochRotationRejectV2::RevisionConflict)
    );
    assert_eq!(
        outcome.to_json(),
        json!({"status": "rejected", "code": "revisionConflict"})
    );

    let pending = pending_of(&store).expect("a retryable refusal keeps the exact body");
    assert_eq!(pending.new_key_epoch_id, uuid(NEW_EPOCH));
    let payload = open_payload(&vault);
    assert_eq!(
        payload["pendingBootstrap"]["newKeyEpochId"],
        json!(NEW_EPOCH)
    );
    assert_eq!(payload["pendingBootstrap"]["body"], json!(pending.body));
}

#[test]
fn an_unknown_refusal_code_is_reported_as_unknown() {
    let vault = MemoryVault::default();
    let store = Rc::new(open_store(&vault));
    let transport = FakeTransport::new(vec![rejection(409, "messaging.e2e.epochs.future_reason")]);
    let api = WebV2EpochApi::new(Rc::clone(&store), transport);
    let request = parsed_request(&bootstrap_request("notInitialized"));

    let outcome = block_on(bootstrap_epoch_with(
        &store,
        &api,
        &mut CountingRng::new(0x83),
        &request,
    ))
    .expect("refusal is an outcome");
    assert_eq!(
        outcome,
        WebV2BootstrapOutcomeV2::Rejected(EpochRotationRejectV2::Unknown)
    );
    assert_eq!(
        outcome.to_json(),
        json!({"status": "rejected", "code": "unknown"})
    );
    assert!(
        pending_of(&store).is_some(),
        "an unclassified refusal is retryable"
    );
}

#[test]
fn a_transport_failure_keeps_the_pending_bootstrap() {
    let vault = MemoryVault::default();
    let store = Rc::new(open_store(&vault));
    let transport = FakeTransport::new(vec![json!({"ok": false, "error": "network"}).to_string()]);
    let api = WebV2EpochApi::new(Rc::clone(&store), transport);
    let request = parsed_request(&bootstrap_request("notInitialized"));

    let error = block_on(bootstrap_epoch_with(
        &store,
        &api,
        &mut CountingRng::new(0x84),
        &request,
    ))
    .expect_err("transport failure");
    assert!(matches!(
        error,
        WebFscpV2FacadeError::Bootstrap(FscpV2BootstrapError::Transport(TransportError::Network))
    ));

    assert!(pending_of(&store).is_some());
    let payload = open_payload(&vault);
    assert_eq!(
        payload["pendingBootstrap"]["newKeyEpochId"],
        json!(NEW_EPOCH)
    );
}

// ---------------------------------------------------------------------------
// Malformed requests
// ---------------------------------------------------------------------------

#[test]
fn malformed_requests_are_refused_without_touching_the_store() {
    let vault = MemoryVault::default();
    let store = open_store(&vault);

    let valid = bootstrap_request("notInitialized");
    let mut unknown_field = valid.clone();
    unknown_field["extra"] = json!(1);
    let mut wrong_type_session = valid.clone();
    wrong_type_session["accountRecoverySessionId"] = json!(7);
    let mut short_salt = valid.clone();
    short_salt["saltBase64Url"] = json!(encode_base64url_v2(&[0x22_u8; 15]));
    let mut short_nonce = valid.clone();
    short_nonce["nonceBase64Url"] = json!(encode_base64url_v2(&[0x23_u8; 23]));
    let mut duplicate_pre_keys = valid.clone();
    duplicate_pre_keys["oneTimePreKeyIds"] = json!([ONE_TIME_PRE_KEY, ONE_TIME_PRE_KEY]);
    let overflow_pre_keys: Vec<String> = (0..=48)
        .map(|index| format!("00000000-0000-4000-8000-{index:012x}"))
        .collect();
    let mut too_many_pre_keys = valid.clone();
    too_many_pre_keys["oneTimePreKeyIds"] = json!(overflow_pre_keys);
    let mut bad_base64 = valid.clone();
    bad_base64["saltBase64Url"] = json!("***");
    let mut bad_uuid = valid.clone();
    bad_uuid["newKeyEpochId"] = json!("not-a-uuid");

    for case in [
        json!(null),
        json!([]),
        json!({"accountState": "notInitialized"}),
        unknown_field,
        wrong_type_session,
        short_salt,
        short_nonce,
        duplicate_pre_keys,
        too_many_pre_keys,
        bad_base64,
        bad_uuid,
        json!({ "accountState": "future", "newKeyEpochId": NEW_EPOCH }),
        json!({ "accountState": 1 }),
    ] {
        assert!(
            matches!(
                WebV2BootstrapRequestV2::from_json(&case),
                Err(WebFscpV2FacadeError::Malformed(_))
            ),
            "{case}"
        );
    }

    assert!(!store.has_device_material().expect("material read"));
    assert!(pending_of(&store).is_none());
    assert!(vault.slot.borrow().is_none());
}

// ---------------------------------------------------------------------------
// Discard and reply parser
// ---------------------------------------------------------------------------

#[test]
fn discard_removes_and_persists_the_pending_bootstrap() {
    let vault = MemoryVault::default();
    let store = Rc::new(open_store(&vault));
    put_pending(
        &store,
        &pending_bootstrap(json!({"resumeMarker": true, "newKeyEpochId": RESUMED_EPOCH})),
    );
    block_on(store.persist()).expect("persist pending");
    assert_eq!(
        open_payload(&vault)["pendingBootstrap"]["newKeyEpochId"],
        json!(RESUMED_EPOCH)
    );

    block_on(discard_pending_bootstrap(&store)).expect("discard");
    assert!(pending_of(&store).is_none());
    assert!(open_payload(&vault)["pendingBootstrap"].is_null());
}

/// The in-memory clear removes the pending bootstrap, but the durable write that would make the
/// discard survive a reload fails: the saved envelope keeps the pending bootstrap.
#[test]
fn a_failed_durable_persist_after_discard_is_a_store_error_and_keeps_the_saved_pending() {
    let vault = FailAfterFirstWriteVault::default();
    let attempts = Rc::clone(&vault.attempts);
    let store = Rc::new(open_fail_after_first_write_store(vault.clone()));
    put_pending(
        &store,
        &pending_bootstrap(json!({"resumeMarker": true, "newKeyEpochId": RESUMED_EPOCH})),
    );
    block_on(store.persist()).expect("seed the durable pending bootstrap");

    let error = block_on(discard_pending_bootstrap(&store))
        .expect_err("a durable write failure is not a success");
    assert!(matches!(
        error,
        WebFscpV2FacadeError::Store(WebFscpV2StoreError::NotDurable)
    ));

    assert_eq!(
        attempts.get(),
        2,
        "the seed persist and the discard persist"
    );
    assert!(
        pending_of(&store).is_none(),
        "the discard is applied in memory"
    );
    assert_eq!(
        open_payload(&vault.slot)["pendingBootstrap"]["newKeyEpochId"],
        json!(RESUMED_EPOCH),
        "the saved durable copy still holds the pending bootstrap"
    );
}

#[test]
fn parse_epoch_reply_reads_the_two_epoch_shapes() {
    assert_eq!(
        parse_epoch_reply("{\"ok\":true}"),
        Some(FscpV2EpochReply::Accepted)
    );
    assert_eq!(
        parse_epoch_reply("{\"ok\":true,\"body\":{\"accepted\":true}}"),
        Some(FscpV2EpochReply::Accepted)
    );
    assert_eq!(
        parse_epoch_reply(&rejection(
            409,
            "messaging.e2e.epochs.not_allowed_in_current_account_state"
        )),
        Some(FscpV2EpochReply::Rejected {
            code: "messaging.e2e.epochs.not_allowed_in_current_account_state".to_owned(),
        })
    );

    for raw in [
        "",
        "not json",
        "[]",
        "null",
        "{}",
        "{\"ok\":false,\"error\":{\"status\":409}}",
        "{\"ok\":false,\"error\":\"network\"}",
        "{\"ok\":false,\"error\":{\"status\":70000,\"code\":\"x\"}}",
        "{\"ok\":false,\"error\":{\"status\":409,\"code\":1}}",
        "{\"ok\":false,\"error\":{\"status\":-1,\"code\":\"x\"}}",
    ] {
        assert!(parse_epoch_reply(raw).is_none(), "{raw}");
    }
}
