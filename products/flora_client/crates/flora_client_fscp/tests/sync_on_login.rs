//! Deterministic tests for the login orchestrator (`sync_fscp_on_login` in `src/sync.rs`).
//!
//! Every test drives the real `resolve_fscp_material_on_device` + `ensure_key_backup_on_server`
//! through the same scriptable ports as `tests/resolve.rs` and `tests/sync.rs`, so the try/catch
//! boundaries of the TS `syncFscpOnLogin` are exercised end to end rather than mocked:
//!
//! - server calls go through [`FakeE2eApi`] (per-call counters, scripted `get_key_backup` /
//!   `put_my_e2e_public_key` sequences);
//! - storage is an in-memory [`FakeKeyStorage`] that can fail its reads;
//! - the owner gate is a [`RecordingSerializer`] that only runs the body;
//! - timers are a no-op sleeper and the clock is frozen, so the shared deadline never trips;
//! - `block_on` is the hand-written executor used across this crate; every fake future completes on
//!   its first poll, so each run is deterministic.
//!
//! Backups are real kernel payloads (`create_key_backup`) at the libsodium minimum cost, so the
//! healthy/unreadable branches exercise the actual Argon2id-internal decrypt, not a mock.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::{
    Clock, E2eApi, FscpBackupSkipReason, FscpBootstrapError, FscpBootstrapStatus,
    FscpLocalMaterial, FscpProfileRecord, FscpRetryOptions, FscpSyncOnLoginOptions,
    FscpSyncOnLoginResult, FscpSyncPorts, FscpTransportFailureClass, KeyStorage, OwnerSerializer,
    Rng, Sleeper, TransportError, agreement_public_key_base64_url,
    bootstrap_plaintext_from_local_material, sync_fscp_on_login,
};
use fscp_client::{
    CreateKeyBackupParams, KdfOverrides, create_initial_fscp_identity, create_key_backup,
    profile_record_from_local_material,
};
use fscp_crypto::CryptoError;
use fscp_crypto::random::SecureRandom;
use serde_json::{Value, json};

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
// Fake server
// ---------------------------------------------------------------------------

type ValueResult = Result<Value, TransportError>;
type UserPubKeyResult = Result<Option<Value>, TransportError>;

/// A server fake: a repeating default per call plus a per-call scripted queue where a sequence
/// matters (`put_my_e2e_public_key`, `try_get_user_e2e_public_key`).
#[derive(Default)]
struct FakeE2eApi {
    state_calls: Cell<u32>,
    backup_calls: Cell<u32>,
    put_pubkey_calls: Cell<u32>,
    user_pubkey_calls: Cell<u32>,
    put_backup_calls: Cell<u32>,
    state: RefCell<Option<ValueResult>>,
    backup: RefCell<Option<ValueResult>>,
    put_pubkey: RefCell<Option<ValueResult>>,
    put_backup: RefCell<Option<ValueResult>>,
    put_pubkey_plan: RefCell<VecDeque<ValueResult>>,
    user_pubkey_plan: RefCell<VecDeque<UserPubKeyResult>>,
}

impl FakeE2eApi {
    fn with_backup(self, result: ValueResult) -> Self {
        *self.backup.borrow_mut() = Some(result);
        self
    }

    fn with_bundle(self, result: UserPubKeyResult) -> Self {
        self.user_pubkey_plan.borrow_mut().push_back(result);
        self
    }

    fn with_bundle_times(self, result: UserPubKeyResult, times: usize) -> Self {
        {
            let mut plan = self.user_pubkey_plan.borrow_mut();
            for _ in 0..times {
                plan.push_back(result.clone());
            }
        }
        self
    }

    fn with_put_sequence(self, results: impl IntoIterator<Item = ValueResult>) -> Self {
        self.put_pubkey_plan.borrow_mut().extend(results);
        self
    }

    fn put_backup_calls(&self) -> u32 {
        self.put_backup_calls.get()
    }
}

impl E2eApi for FakeE2eApi {
    async fn get_e2e_state(&self) -> Result<Value, TransportError> {
        self.state_calls.set(self.state_calls.get() + 1);
        self.state.borrow().clone().unwrap_or_else(|| Ok(json!({})))
    }

    async fn get_key_backup(&self) -> Result<Value, TransportError> {
        self.backup_calls.set(self.backup_calls.get() + 1);
        self.backup
            .borrow()
            .clone()
            .unwrap_or_else(|| Ok(json!({ "version": 1 })))
    }

    async fn put_my_e2e_public_key(&self, _payload: &Value) -> Result<Value, TransportError> {
        self.put_pubkey_calls.set(self.put_pubkey_calls.get() + 1);
        if let Some(result) = self.put_pubkey_plan.borrow_mut().pop_front() {
            return result;
        }
        self.put_pubkey
            .borrow()
            .clone()
            .unwrap_or_else(|| Ok(json!({ "deviceUuid": "dev-1" })))
    }

    async fn put_key_backup(&self, _payload: &Value) -> Result<Value, TransportError> {
        self.put_backup_calls.set(self.put_backup_calls.get() + 1);
        self.put_backup
            .borrow()
            .clone()
            .unwrap_or_else(|| Ok(json!({ "revision": 1 })))
    }

    async fn try_get_user_e2e_public_key(
        &self,
        _owner_norm: &str,
    ) -> Result<Option<Value>, TransportError> {
        self.user_pubkey_calls.set(self.user_pubkey_calls.get() + 1);
        self.user_pubkey_plan
            .borrow_mut()
            .pop_front()
            .unwrap_or(Ok(None))
    }

    async fn check_fscp_epoch(&self, _payload: &Value) -> Result<Value, TransportError> {
        Err(TransportError::Protocol)
    }
}

// ---------------------------------------------------------------------------
// Fake store
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct StorageError;

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("storage unavailable")
    }
}

impl std::error::Error for StorageError {}

#[derive(Default)]
struct FakeKeyStorage {
    profiles: RefCell<HashMap<String, FscpProfileRecord>>,
    fail_reads: Cell<bool>,
}

impl FakeKeyStorage {
    fn seed(&self, owner_norm: &str, material: &FscpLocalMaterial) {
        self.profiles.borrow_mut().insert(
            owner_norm.to_owned(),
            profile_record_from_local_material(material),
        );
    }
}

impl KeyStorage for FakeKeyStorage {
    type Error = StorageError;

    async fn get_profile(
        &self,
        owner_norm: &str,
    ) -> Result<Option<FscpProfileRecord>, Self::Error> {
        if self.fail_reads.get() {
            return Err(StorageError);
        }
        Ok(self.profiles.borrow().get(owner_norm).cloned())
    }

    async fn set_profile(
        &mut self,
        owner_norm: &str,
        record: &FscpProfileRecord,
    ) -> Result<(), Self::Error> {
        self.profiles
            .borrow_mut()
            .insert(owner_norm.to_owned(), record.clone());
        Ok(())
    }

    async fn clear_profile(&mut self, owner_norm: &str) -> Result<(), Self::Error> {
        self.profiles.borrow_mut().remove(owner_norm);
        Ok(())
    }

    async fn clear_all_profiles(&mut self) -> Result<(), Self::Error> {
        self.profiles.borrow_mut().clear();
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Owner gate, clock, sleeper, RNG
// ---------------------------------------------------------------------------

/// Only runs the body; that is a legal [`OwnerSerializer`] for a single-threaded test.
#[derive(Default)]
struct RecordingSerializer {
    runs: Cell<u32>,
}

impl RecordingSerializer {
    fn runs(&self) -> u32 {
        self.runs.get()
    }
}

impl OwnerSerializer for RecordingSerializer {
    async fn run<'a, T, F, Fut>(&'a self, _owner_norm: &'a str, body: F) -> T
    where
        F: FnOnce() -> Fut + 'a,
        Fut: Future<Output = T> + 'a,
        T: 'a,
    {
        self.runs.set(self.runs.get() + 1);
        body().await
    }
}

/// A frozen wall clock, so the shared deadline never expires mid-test.
#[derive(Default)]
struct FakeClock {
    now_ms: Cell<u64>,
}

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.now_ms.get()
    }
}

#[derive(Default)]
struct NoopSleeper;

impl Sleeper for NoopSleeper {
    async fn sleep(&self, _duration_ms: u64) {}
}

/// Counts draws from the injected RNG (identity creation, jitter, UUID, backup build).
struct CountingRng {
    state: u64,
}

impl CountingRng {
    fn new() -> Self {
        Self {
            state: 0x9E37_79B9_7F4A_7C15,
        }
    }
}

impl Rng for CountingRng {
    fn next_u64(&mut self) -> u64 {
        self.state = self
            .state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.state
    }
}

/// A plain LCG-backed [`SecureRandom`]: deterministic and dependency-free.
struct DeterministicRng {
    state: u64,
}

impl SecureRandom for DeterministicRng {
    fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), CryptoError> {
        for slot in dst {
            self.state = self
                .state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            *slot = (self.state >> 33) as u8;
        }
        Ok(())
    }
}

static NOOP_SLEEPER: NoopSleeper = NoopSleeper;
static NOOP_OBSERVER: () = ();

// ---------------------------------------------------------------------------
// Fixtures and helpers
// ---------------------------------------------------------------------------

const PASSWORD: &str = "correct horse battery staple";
const OTHER_PASSWORD: &str = "an older password";
const USER_UUID: &str = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";

/// A genuine, self-consistent identity (so `local_material_self_check` passes) from a fixed seed.
fn identity(seed: u64) -> FscpLocalMaterial {
    let mut rng = DeterministicRng { state: seed };
    create_initial_fscp_identity(&mut rng).expect("create initial identity")
}

/// The same identity carrying a server-assigned device id, so a matching server key reconciles to
/// `ready` without a publish round-trip.
fn identity_with_device(seed: u64) -> FscpLocalMaterial {
    let base = identity(seed);
    FscpLocalMaterial::new(
        *base.agreement_private_key(),
        *base.signing_private_key(),
        Some("dev-1".to_owned()),
    )
}

/// A server bundle publishing only the agreement key (no device id), matching `material`.
fn bundle(material: &FscpLocalMaterial) -> Value {
    json!({ "publicKeyBase64": agreement_public_key_base64_url(material) })
}

/// A real kernel backup payload for `material` at the libsodium minimum cost.
fn material_backup(material: &FscpLocalMaterial, password: &str, revision: u64) -> Value {
    let mut rng = DeterministicRng { state: 0x5EED };
    let payload = create_key_backup(
        &mut rng,
        &CreateKeyBackupParams {
            user_uuid: USER_UUID,
            password,
            plaintext: &bootstrap_plaintext_from_local_material(material),
            backup_revision: revision,
            epoch_set_revision: 1,
            backup_key_id: "backup-key-1",
            kdf: Some(KdfOverrides {
                memory_kib: Some(8),
                iterations: Some(1),
            }),
        },
    )
    .expect("build key backup");
    serde_json::to_value(&payload).expect("serialize payload")
}

fn normalised(owner: &str) -> String {
    owner.trim().to_lowercase()
}

/// The default login-sync options: a password, auto-publish on mismatch, no restore preference,
/// uploads allowed and an authoritative password.
fn options<'a>() -> FscpSyncOnLoginOptions<'a> {
    FscpSyncOnLoginOptions {
        owner_user_uuid: USER_UUID,
        account_password: Some(PASSWORD),
        auto_publish_on_mismatch: true,
        prefer_backup_over_local: false,
        force_restore_from_backup_on_login: false,
        skip_key_backup_upload: false,
        authoritative_overwrite: true,
    }
}

type SyncResult = Result<FscpSyncOnLoginResult, FscpBootstrapError<StorageError>>;

/// Run one login sync against the standard fakes.
fn sync<'a>(
    api: &'a FakeE2eApi,
    storage: &'a mut FakeKeyStorage,
    serializer: &'a RecordingSerializer,
    clock: &'a FakeClock,
    rng: &'a mut CountingRng,
    options: FscpSyncOnLoginOptions<'a>,
) -> SyncResult {
    let retry_options = FscpRetryOptions::default();
    block_on(sync_fscp_on_login(
        FscpSyncPorts {
            api,
            storage,
            serializer,
            clock,
            sleeper: &NOOP_SLEEPER,
            rng,
            retry_options: &retry_options,
            observer: &NOOP_OBSERVER,
        },
        options,
    ))
}

// ---------------------------------------------------------------------------
// Caught resolve failure
// ---------------------------------------------------------------------------

#[test]
fn a_failing_resolve_is_a_transient_error_and_never_reaches_ensure() {
    let api = FakeE2eApi::default();
    let mut storage = FakeKeyStorage::default();
    storage.fail_reads.set(true);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let result = sync(&api, &mut storage, &serializer, &clock, &mut rng, options())
        .expect("the resolve failure is caught, not propagated");

    assert_eq!(result.bootstrap.status, FscpBootstrapStatus::TransientError);
    assert!(result.bootstrap.material.is_none());
    assert!(result.bootstrap.local_pub_key.is_none());
    assert!(result.bootstrap.server_pub_key.is_none());
    assert_eq!(result.bootstrap.pending_operation, None);
    assert_eq!(
        result.backup_skipped_reason,
        Some(FscpBackupSkipReason::TransientError)
    );
    // A store fault classifies as permanent, and the TS carries the real class, not the status name.
    assert_eq!(result.failure, Some(FscpTransportFailureClass::Permanent));
    assert_eq!(result.bootstrap.failure, result.failure);
    assert!(!result.backup_uploaded);
    assert_eq!(result.attempts, 0, "no read was attempted");
    assert_eq!(api.state_calls.get(), 0, "ensure must not run");
    assert_eq!(api.backup_calls.get(), 0, "ensure must not run");
    assert_eq!(api.put_backup_calls(), 0, "ensure must not run");
}

// ---------------------------------------------------------------------------
// No password
// ---------------------------------------------------------------------------

#[test]
fn no_password_reports_no_password() {
    let material = identity_with_device(1);
    let api = FakeE2eApi::default().with_bundle(Ok(Some(bundle(&material))));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &material);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let mut opts = options();
    opts.account_password = None;
    let result = sync(&api, &mut storage, &serializer, &clock, &mut rng, opts).expect("sync");

    assert_eq!(result.bootstrap.status, FscpBootstrapStatus::Ready);
    assert_eq!(
        result.backup_skipped_reason,
        Some(FscpBackupSkipReason::NoPassword)
    );
    assert!(!result.backup_uploaded);
    assert_eq!(api.state_calls.get(), 0, "ensure must not run");
    assert_eq!(api.put_backup_calls(), 0, "ensure must not run");
}

#[test]
fn no_password_with_a_transient_bootstrap_reports_transient_error() {
    let material = identity_with_device(1);
    let api = FakeE2eApi::default().with_bundle_times(
        Err(TransportError::Network),
        FscpRetryOptions::default().attempts as usize,
    );
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &material);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let mut opts = options();
    opts.account_password = None;
    let result = sync(&api, &mut storage, &serializer, &clock, &mut rng, opts).expect("sync");

    assert_eq!(result.bootstrap.status, FscpBootstrapStatus::TransientError);
    assert_eq!(
        result.backup_skipped_reason,
        Some(FscpBackupSkipReason::TransientError)
    );
    assert_eq!(result.failure, Some(FscpTransportFailureClass::Transient));
    assert!(
        result.bootstrap.material.is_some(),
        "the local material survives a transient server failure"
    );
}

// ---------------------------------------------------------------------------
// Key mismatch auto-publish
// ---------------------------------------------------------------------------

#[test]
fn a_key_mismatch_is_published_then_reaches_ensure() {
    let local = identity(1);
    let foreign = identity(2);
    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::Status { status: 404 }))
        .with_bundle(Ok(Some(bundle(&foreign))))
        .with_bundle(Ok(Some(bundle(&local))))
        .with_bundle(Ok(Some(bundle(&local))));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let result = sync(&api, &mut storage, &serializer, &clock, &mut rng, options()).expect("sync");

    assert_eq!(result.bootstrap.status, FscpBootstrapStatus::Ready);
    assert!(result.backup_uploaded);
    assert_eq!(
        api.put_pubkey_calls.get(),
        1,
        "one publish after the mismatch"
    );
    assert_eq!(api.put_backup_calls(), 1, "the backup is created");
}

// ---------------------------------------------------------------------------
// Registration pending retry
// ---------------------------------------------------------------------------

#[test]
fn a_registration_pending_retries_the_pending_operation_then_ensures() {
    // The profile has no device id and the server publishes the key without one, so the resolve
    // publishes the key but its `PUT` fails — leaving `registration_pending{sync_device_uuid}`.
    let local = identity(1);
    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::Status { status: 404 }))
        .with_bundle_times(Ok(Some(bundle(&local))), 4)
        .with_put_sequence([
            Err(TransportError::Status { status: 500 }),
            Ok(json!({ "deviceUuid": "dev-1" })),
        ]);
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let result = sync(&api, &mut storage, &serializer, &clock, &mut rng, options()).expect("sync");

    assert_eq!(result.bootstrap.status, FscpBootstrapStatus::Ready);
    assert!(result.backup_uploaded);
    assert_eq!(api.put_pubkey_calls.get(), 2, "failed publish, then retry");
    assert_eq!(api.put_backup_calls(), 1, "the backup is created");
}

// ---------------------------------------------------------------------------
// Orphan local profile
// ---------------------------------------------------------------------------

#[test]
fn an_orphan_profile_is_published_when_the_password_is_authoritative() {
    let local = identity(1);
    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::Status { status: 404 }))
        .with_bundle(Ok(None))
        .with_bundle(Ok(Some(bundle(&local))))
        .with_bundle(Ok(Some(bundle(&local))));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let result = sync(&api, &mut storage, &serializer, &clock, &mut rng, options()).expect("sync");

    assert_eq!(result.bootstrap.status, FscpBootstrapStatus::Ready);
    assert!(result.backup_uploaded);
    assert_eq!(api.put_pubkey_calls.get(), 1, "the orphan key is published");
    assert_eq!(api.put_backup_calls(), 1, "the backup is created");
}

#[test]
fn an_orphan_profile_without_authority_is_not_ready() {
    let local = identity(1);
    let api = FakeE2eApi::default().with_bundle(Ok(None));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let mut opts = options();
    opts.authoritative_overwrite = false;
    let result = sync(&api, &mut storage, &serializer, &clock, &mut rng, opts).expect("sync");

    assert_eq!(
        result.bootstrap.status,
        FscpBootstrapStatus::OrphanLocalProfile
    );
    assert_eq!(
        result.backup_skipped_reason,
        Some(FscpBackupSkipReason::NotReady)
    );
    assert_eq!(
        api.put_pubkey_calls.get(),
        0,
        "no publish without authority"
    );
    assert_eq!(api.put_backup_calls(), 0, "no backup without authority");
}

// ---------------------------------------------------------------------------
// Not ready
// ---------------------------------------------------------------------------

#[test]
fn a_not_ready_bootstrap_is_not_ready_and_never_reaches_ensure() {
    // A forced restore against an old-password backup proves the password wrong: `wrong_password`.
    let local = identity(1);
    let api = FakeE2eApi::default().with_backup(Ok(material_backup(&local, OTHER_PASSWORD, 1)));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let mut opts = options();
    opts.force_restore_from_backup_on_login = true;
    let result = sync(&api, &mut storage, &serializer, &clock, &mut rng, opts).expect("sync");

    assert_eq!(result.bootstrap.status, FscpBootstrapStatus::WrongPassword);
    assert_eq!(
        result.backup_skipped_reason,
        Some(FscpBackupSkipReason::NotReady)
    );
    assert_eq!(api.state_calls.get(), 0, "ensure must not run");
    assert_eq!(api.put_backup_calls(), 0, "ensure must not run");
}

// ---------------------------------------------------------------------------
// Skip the upload
// ---------------------------------------------------------------------------

#[test]
fn skipping_the_upload_leaves_no_reason() {
    let material = identity_with_device(1);
    let api = FakeE2eApi::default().with_bundle(Ok(Some(bundle(&material))));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &material);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let mut opts = options();
    opts.skip_key_backup_upload = true;
    let result = sync(&api, &mut storage, &serializer, &clock, &mut rng, opts).expect("sync");

    assert_eq!(result.bootstrap.status, FscpBootstrapStatus::Ready);
    assert!(!result.backup_uploaded);
    assert_eq!(result.backup_skipped_reason, None);
    assert_eq!(api.state_calls.get(), 0, "ensure must not run");
    assert_eq!(api.put_backup_calls(), 0, "ensure must not run");
}

// ---------------------------------------------------------------------------
// Ensure outcomes
// ---------------------------------------------------------------------------

#[test]
fn a_ready_bootstrap_uploads_the_backup() {
    let material = identity_with_device(1);
    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::Status { status: 404 }))
        .with_bundle(Ok(Some(bundle(&material))))
        .with_bundle(Ok(Some(bundle(&material))));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &material);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let result = sync(&api, &mut storage, &serializer, &clock, &mut rng, options()).expect("sync");

    assert_eq!(result.bootstrap.status, FscpBootstrapStatus::Ready);
    assert!(result.backup_uploaded);
    assert_eq!(result.backup_skipped_reason, None);
    assert_eq!(api.put_backup_calls(), 1);
    assert_eq!(
        serializer.runs(),
        1,
        "the resolve enters the owner gate once"
    );
}

#[test]
fn a_healthy_backup_is_unchanged() {
    let material = identity_with_device(1);
    let api = FakeE2eApi::default()
        .with_backup(Ok(material_backup(&material, PASSWORD, 4)))
        .with_bundle(Ok(Some(bundle(&material))));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &material);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let result = sync(&api, &mut storage, &serializer, &clock, &mut rng, options()).expect("sync");

    assert_eq!(
        result.backup_skipped_reason,
        Some(FscpBackupSkipReason::Unchanged)
    );
    assert!(!result.backup_uploaded);
    assert_eq!(
        api.put_backup_calls(),
        0,
        "a healthy backup is not rewritten"
    );
}

#[test]
fn a_transient_ensure_failure_becomes_transient_error() {
    let material = identity_with_device(1);
    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::Network))
        .with_bundle(Ok(Some(bundle(&material))));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &material);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let result = sync(&api, &mut storage, &serializer, &clock, &mut rng, options())
        .expect("an ensure failure is caught, never propagated");

    assert_eq!(
        result.backup_skipped_reason,
        Some(FscpBackupSkipReason::TransientError)
    );
    assert_eq!(result.failure, Some(FscpTransportFailureClass::Transient));
    assert!(!result.backup_uploaded);
    assert_eq!(
        api.backup_calls.get(),
        FscpRetryOptions::default().attempts,
        "the read is retried to the attempt cap"
    );
    assert_eq!(api.put_backup_calls(), 0, "no write after a failed read");
}

#[test]
fn a_permanent_ensure_failure_becomes_upload_error() {
    let material = identity_with_device(1);
    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::Status { status: 404 }))
        .with_bundle(Ok(Some(bundle(&material))))
        .with_bundle(Ok(Some(json!({ "publicKeyBase64": "!!!" }))));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &material);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let result = sync(&api, &mut storage, &serializer, &clock, &mut rng, options())
        .expect("an ensure failure is caught, never propagated");

    assert_eq!(
        result.backup_skipped_reason,
        Some(FscpBackupSkipReason::UploadError)
    );
    assert_eq!(result.failure, Some(FscpTransportFailureClass::Permanent));
    assert!(!result.backup_uploaded);
    assert_eq!(
        api.put_backup_calls(),
        0,
        "no write with an undecodable key"
    );
}

// ---------------------------------------------------------------------------
// Attempts
// ---------------------------------------------------------------------------

#[test]
fn attempts_count_the_retried_reads() {
    let material = identity_with_device(1);
    let api = FakeE2eApi::default().with_bundle_times(
        Err(TransportError::Network),
        FscpRetryOptions::default().attempts as usize,
    );
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &material);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let mut opts = options();
    opts.account_password = None;
    let result = sync(&api, &mut storage, &serializer, &clock, &mut rng, opts).expect("sync");

    assert_eq!(result.bootstrap.status, FscpBootstrapStatus::TransientError);
    assert_eq!(
        result.attempts,
        FscpRetryOptions::default().attempts,
        "every retried attempt of the resolve is counted"
    );
}

// ---------------------------------------------------------------------------
// Propagated publish / retry failures
// ---------------------------------------------------------------------------

#[test]
fn a_throwing_publish_surfaces_as_an_error() {
    let local = identity(1);
    let foreign = identity(2);
    // Resolve sees a mismatch, the publish succeeds, but the post-publish key read exhausts its retries.
    let api = FakeE2eApi::default()
        .with_bundle(Ok(Some(bundle(&foreign))))
        .with_bundle_times(
            Err(TransportError::Network),
            FscpRetryOptions::default().attempts as usize,
        );
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let error = sync(&api, &mut storage, &serializer, &clock, &mut rng, options())
        .expect_err("the publish is awaited outside a try, so it propagates");

    assert!(
        matches!(error, FscpBootstrapError::Operation(_)),
        "a failed post-publish read is an operation error: {error:?}"
    );
    assert_eq!(api.put_pubkey_calls.get(), 1, "the publish itself ran");
    assert_eq!(api.put_backup_calls(), 0, "ensure was never reached");
}

#[test]
fn a_throwing_retry_pending_operation_surfaces_as_an_error() {
    let local = identity(1);
    // The resolve leaves `registration_pending`; the retry's key read then fails hard.
    let api = FakeE2eApi::default()
        .with_bundle(Ok(Some(bundle(&local))))
        .with_bundle(Err(TransportError::Network))
        .with_put_sequence([Err(TransportError::Status { status: 500 })]);
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let error = sync(&api, &mut storage, &serializer, &clock, &mut rng, options())
        .expect_err("the retry is awaited outside a try, so it propagates");

    assert!(
        matches!(error, FscpBootstrapError::Operation(_)),
        "a failed retry read is an operation error: {error:?}"
    );
    assert_eq!(api.put_backup_calls(), 0, "ensure was never reached");
}
