//! Deterministic tests for the device-side resolve (`src/resolve.rs`).
//!
//! Server calls go through a scriptable [`E2eApi`] fake, storage through an in-memory
//! [`KeyStorage`] fake, and the owner gate through a [`RecordingSerializer`] that counts `run`
//! invocations, records the owner it was called with and counts the bodies it executed. `block_on`
//! is the hand-written executor used across this crate's tests; every fake future completes on its
//! first poll, so each run is deterministic.
//!
//! Backups are real kernel payloads (`create_key_backup`) built from a deterministic
//! `SecureRandom`, so the restore cases exercise the actual Argon2id-internal decrypt instead of a
//! mock.
//!
//! # What the serializer tests do and do not prove
//!
//! [`OwnerSerializer`] is a contract the *host* implements: `run` must not start a body while an
//! earlier body for the same owner is still running. Genuine cross-call mutual exclusion lives in
//! the platform adapter (Web Locks, a `tokio` mutex map, an OS lock) and cannot be proven here — a
//! fake that only ever runs one body at a time would assert a property of the fake. These tests
//! therefore assert the *call contract* only: `run` is invoked exactly once per resolve, with the
//! normalised owner, and the whole critical section executes inside it.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::{
    Clock, E2eApi, FscpBootstrapError, FscpBootstrapStatus, FscpE2eState, FscpKnownBackup,
    FscpLocalMaterial, FscpPendingOperation, FscpProfileRecord, FscpReadSnapshot,
    FscpResolveOptions, FscpResolvePorts, FscpRetryOptions, FscpTransportFailureClass, KeyStorage,
    OwnerSerializer, Rng, Sleeper, TransportError, agreement_public_key_base64_url,
    bootstrap_plaintext_from_local_material, resolve_fscp_material_on_device,
};
use fscp_client::{
    CreateKeyBackupParams, FscpBackupState, KdfOverrides, KeyBackupPlaintext, create_key_backup,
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

type UserPubKeyResult = Result<Option<Value>, TransportError>;
type ValueResult = Result<Value, TransportError>;

/// A server fake: scripted outcomes that *repeat* (so a retried read sees the same answer on every
/// attempt) plus per-call counters.
#[derive(Default)]
struct FakeE2eApi {
    state_calls: Cell<u32>,
    backup_calls: Cell<u32>,
    put_pubkey_calls: Cell<u32>,
    user_pubkey_calls: Cell<u32>,
    /// Scripted `get_e2e_state`; defaults to `Ok({})`, i.e. the `not_initialized` fallback.
    state: RefCell<Option<ValueResult>>,
    /// Scripted `get_key_backup`; defaults to `Ok({"version": 1})`.
    backup: RefCell<Option<ValueResult>>,
    /// Scripted `put_my_e2e_public_key`; defaults to `Ok({"deviceUuid": "dev-1"})`.
    put_pubkey: RefCell<Option<ValueResult>>,
    /// Queue of `try_get_user_e2e_public_key` outcomes, one per call; `Ok(None)` afterwards.
    user_pubkey_plan: RefCell<VecDeque<UserPubKeyResult>>,
    /// Last body handed to `put_my_e2e_public_key`.
    last_put_body: RefCell<Option<Value>>,
}

impl FakeE2eApi {
    fn with_state(self, value: Value) -> Self {
        *self.state.borrow_mut() = Some(Ok(value));
        self
    }

    fn with_state_error(self, error: TransportError) -> Self {
        *self.state.borrow_mut() = Some(Err(error));
        self
    }

    fn with_backup(self, result: ValueResult) -> Self {
        *self.backup.borrow_mut() = Some(result);
        self
    }

    fn with_bundle(self, result: UserPubKeyResult) -> Self {
        self.user_pubkey_plan.borrow_mut().push_back(result);
        self
    }

    fn with_bundle_times(self, result: UserPubKeyResult, times: usize) -> Self {
        for _ in 0..times {
            self.user_pubkey_plan.borrow_mut().push_back(result.clone());
        }
        self
    }

    fn with_put(self, result: ValueResult) -> Self {
        *self.put_pubkey.borrow_mut() = Some(result);
        self
    }

    fn calls(&self) -> u32 {
        self.state_calls.get()
            + self.backup_calls.get()
            + self.put_pubkey_calls.get()
            + self.user_pubkey_calls.get()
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

    async fn put_my_e2e_public_key(&self, payload: &Value) -> Result<Value, TransportError> {
        self.put_pubkey_calls.set(self.put_pubkey_calls.get() + 1);
        *self.last_put_body.borrow_mut() = Some(payload.clone());
        self.put_pubkey
            .borrow()
            .clone()
            .unwrap_or_else(|| Ok(json!({ "deviceUuid": "dev-1" })))
    }

    async fn put_key_backup(&self, _payload: &Value) -> Result<Value, TransportError> {
        Ok(json!({ "revision": 1 }))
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
    reads: Cell<u32>,
    writes: Cell<u32>,
    fail_reads: Cell<bool>,
    fail_writes: Cell<bool>,
}

impl FakeKeyStorage {
    fn seed(&self, owner_norm: &str, material: &FscpLocalMaterial) {
        self.profiles.borrow_mut().insert(
            owner_norm.to_owned(),
            profile_record_from_local_material(material),
        );
    }

    fn reads(&self) -> u32 {
        self.reads.get()
    }

    fn writes(&self) -> u32 {
        self.writes.get()
    }

    fn fetched(&self, owner_norm: &str) -> Option<FscpProfileRecord> {
        self.profiles.borrow().get(owner_norm).cloned()
    }
}

impl KeyStorage for FakeKeyStorage {
    type Error = StorageError;

    async fn get_profile(
        &self,
        owner_norm: &str,
    ) -> Result<Option<FscpProfileRecord>, Self::Error> {
        self.reads.set(self.reads.get() + 1);
        if self.fail_reads.get() {
            return Err(StorageError);
        }
        Ok(self.fetched(owner_norm))
    }

    async fn set_profile(
        &mut self,
        owner_norm: &str,
        record: &FscpProfileRecord,
    ) -> Result<(), Self::Error> {
        self.writes.set(self.writes.get() + 1);
        if self.fail_writes.get() {
            return Err(StorageError);
        }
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
// Owner serializer, clock, sleeper, RNG
// ---------------------------------------------------------------------------

/// Records the `run` contract: how many times the gate was entered, with which owner, and how many
/// bodies it actually executed. It deliberately does not claim mutual exclusion (see the module
/// docs).
#[derive(Default)]
struct RecordingSerializer {
    owners: RefCell<Vec<String>>,
    runs: Cell<u32>,
    bodies: Cell<u32>,
}

impl RecordingSerializer {
    fn runs(&self) -> u32 {
        self.runs.get()
    }

    fn bodies(&self) -> u32 {
        self.bodies.get()
    }

    fn owners(&self) -> Vec<String> {
        self.owners.borrow().clone()
    }
}

impl OwnerSerializer for RecordingSerializer {
    async fn run<'a, T, F, Fut>(&'a self, owner_norm: &'a str, body: F) -> T
    where
        F: FnOnce() -> Fut + 'a,
        Fut: Future<Output = T> + 'a,
        T: 'a,
    {
        self.runs.set(self.runs.get() + 1);
        self.owners.borrow_mut().push(owner_norm.to_owned());
        let outcome = body().await;
        self.bodies.set(self.bodies.get() + 1);
        outcome
    }
}

/// A frozen wall clock, so the default deadline never expires mid-test.
#[derive(Default)]
struct FakeClock {
    now_ms: Cell<u64>,
}

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.now_ms.get()
    }
}

/// A sleeper that returns immediately, so retry backoff never blocks a test.
#[derive(Default)]
struct NoopSleeper;

impl Sleeper for NoopSleeper {
    async fn sleep(&self, _duration_ms: u64) {}
}

/// Counts draws from the injected RNG: the identity branch must be the only consumer when no retry
/// fires, so the count proves entropy came from the port.
struct CountingRng {
    draws: u32,
    state: u64,
}

impl CountingRng {
    fn new() -> Self {
        Self {
            draws: 0,
            state: 0x9E37_79B9_7F4A_7C15,
        }
    }

    fn draws(&self) -> u32 {
        self.draws
    }
}

impl Rng for CountingRng {
    fn next_u64(&mut self) -> u64 {
        self.draws += 1;
        self.state = self
            .state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.state
    }
}

static NOOP_SLEEPER: NoopSleeper = NoopSleeper;
static NOOP_OBSERVER: () = ();

// ---------------------------------------------------------------------------
// Deterministic CSPRNG for building real backups
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// Fixtures and helpers
// ---------------------------------------------------------------------------

const PASSWORD: &str = "correct horse battery staple";
const OTHER_PASSWORD: &str = "an older password";
const USER_UUID: &str = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";

/// What the device already holds.
fn local_material() -> FscpLocalMaterial {
    FscpLocalMaterial::new([0x11; 32], [0x22; 64], None)
}

/// What the account backup restores to.
fn restored_material() -> FscpLocalMaterial {
    FscpLocalMaterial::new([0x33; 32], [0x44; 64], None)
}

/// A third keypair: the server publishes it, so neither local nor restored material matches.
fn foreign_material() -> FscpLocalMaterial {
    FscpLocalMaterial::new([0x55; 32], [0x66; 64], None)
}

fn public_key(material: &FscpLocalMaterial) -> String {
    agreement_public_key_base64_url(material)
}

/// A real kernel key-backup payload for `plaintext`.
///
/// Argon2id runs at the libsodium minimum (`memoryKiB = 8`, `iterations = 1`), as in the kernel's
/// own tests: unit-test parameters, not production ones.
fn backup_value(plaintext: &KeyBackupPlaintext, password: &str) -> Value {
    let mut rng = DeterministicRng { state: 0x5EED };
    let payload = create_key_backup(
        &mut rng,
        &CreateKeyBackupParams {
            user_uuid: USER_UUID,
            password,
            plaintext,
            backup_revision: 1,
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

fn material_backup(material: &FscpLocalMaterial, password: &str) -> Value {
    backup_value(&bootstrap_plaintext_from_local_material(material), password)
}

fn normalised(owner: &str) -> String {
    owner.trim().to_lowercase()
}

fn options(owner: &str) -> FscpResolveOptions<'_> {
    FscpResolveOptions {
        owner_user_uuid: owner,
        account_password: None,
        prefer_backup_over_local: false,
        force_restore_from_backup_on_login: false,
        deadline: None,
    }
}

/// The comparable projection of a material, which is deliberately not `Clone`/`PartialEq`.
type MaterialView = (Vec<u8>, Vec<u8>, Option<String>);

fn material_view(material: &FscpLocalMaterial) -> MaterialView {
    (
        material.agreement_private_key().to_vec(),
        material.signing_private_key().to_vec(),
        material.device_uuid_from_server().map(str::to_owned),
    )
}

fn material_of(outcome: &flora_client_fscp::FscpResolveOutcome) -> Option<MaterialView> {
    outcome.bootstrap.material.as_ref().map(material_view)
}

fn bundle(material: &FscpLocalMaterial, device_uuid: &str) -> Value {
    json!({ "publicKeyBase64": public_key(material), "deviceUuid": device_uuid })
}

type ResolveResult =
    Result<flora_client_fscp::FscpResolveOutcome, FscpBootstrapError<StorageError>>;

/// Run one resolve against the standard fakes.
fn resolve<'a>(
    api: &'a FakeE2eApi,
    storage: &'a mut FakeKeyStorage,
    serializer: &'a RecordingSerializer,
    clock: &'a FakeClock,
    rng: &'a mut CountingRng,
    options: FscpResolveOptions<'a>,
) -> ResolveResult {
    let retry_options = FscpRetryOptions::default();
    block_on(resolve_fscp_material_on_device(
        FscpResolvePorts {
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
// Empty owner
// ---------------------------------------------------------------------------

#[test]
fn an_empty_owner_needs_restore_without_touching_any_port() {
    let api = FakeE2eApi::default();
    let mut storage = FakeKeyStorage::default();
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        FscpResolveOptions {
            owner_user_uuid: "   ",
            account_password: Some(PASSWORD),
            prefer_backup_over_local: true,
            force_restore_from_backup_on_login: true,
            deadline: None,
        },
    )
    .expect("an empty owner is not an error");

    assert_eq!(outcome.bootstrap.status, FscpBootstrapStatus::NeedsRestore);
    assert!(outcome.bootstrap.material.is_none());
    assert!(outcome.bootstrap.local_pub_key.is_none());
    assert!(outcome.bootstrap.server_pub_key.is_none());
    assert_eq!(outcome.bootstrap.pending_operation, None);
    assert_eq!(outcome.reads, FscpReadSnapshot::default());
    assert_eq!(serializer.runs(), 0, "the gate must not be entered");
    assert_eq!(storage.reads(), 0, "storage must not be read");
    assert_eq!(api.calls(), 0, "the server must not be called");
    assert_eq!(rng.draws(), 0);
}

// ---------------------------------------------------------------------------
// Owner gate contract
// ---------------------------------------------------------------------------

#[test]
fn the_gate_runs_once_with_the_normalised_owner_and_the_body_inside_it() {
    let restored = restored_material();
    let backup = material_backup(&restored, PASSWORD);
    let api = FakeE2eApi::default()
        .with_backup(Ok(backup.clone()))
        .with_bundle(Ok(Some(bundle(&restored, "dev-9"))));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local_material());
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let shouted_owner = format!("  {}  ", USER_UUID.to_uppercase());

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        FscpResolveOptions {
            account_password: Some(PASSWORD),
            force_restore_from_backup_on_login: true,
            ..options(&shouted_owner)
        },
    )
    .expect("resolve");

    assert_eq!(outcome.bootstrap.status, FscpBootstrapStatus::Ready);
    assert_eq!(serializer.runs(), 1, "one gate entry per resolve");
    assert_eq!(serializer.bodies(), 1, "the body ran inside the gate");
    assert_eq!(serializer.owners(), vec![normalised(USER_UUID)]);
    assert!(
        storage.reads() >= 1,
        "the body, not the caller, reads storage"
    );
    assert_eq!(
        outcome.reads.backup,
        Some(FscpKnownBackup::Classified {
            raw: backup,
            state: FscpBackupState::Healthy,
        })
    );
    assert_eq!(outcome.reads.e2e_state, None);
}

// ---------------------------------------------------------------------------
// Force restore (mobile login)
// ---------------------------------------------------------------------------

#[test]
fn force_restore_adopts_a_healthy_backup_and_becomes_ready() {
    let restored = restored_material();
    let api = FakeE2eApi::default()
        .with_backup(Ok(material_backup(&restored, PASSWORD)))
        .with_bundle(Ok(Some(bundle(&restored, "dev-9"))));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local_material());
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        FscpResolveOptions {
            owner_user_uuid: USER_UUID,
            account_password: Some(PASSWORD),
            force_restore_from_backup_on_login: true,
            ..options(USER_UUID)
        },
    )
    .expect("resolve");

    assert_eq!(outcome.bootstrap.status, FscpBootstrapStatus::Ready);
    assert_eq!(
        material_of(&outcome),
        Some((
            restored.agreement_private_key().to_vec(),
            restored.signing_private_key().to_vec(),
            Some("dev-9".to_owned()),
        ))
    );
    assert_eq!(
        outcome.bootstrap.server_pub_key,
        Some(public_key(&restored))
    );
    assert_eq!(outcome.bootstrap.pending_operation, None);
    assert_eq!(
        storage.fetched(&normalised(USER_UUID)),
        Some(profile_record_from_local_material(&FscpLocalMaterial::new(
            *restored.agreement_private_key(),
            *restored.signing_private_key(),
            Some("dev-9".to_owned()),
        ))),
        "the restored material was persisted with the server device id"
    );
}

#[test]
fn force_restore_with_a_wrong_password_reports_wrong_password_and_an_unreadable_backup() {
    let api = FakeE2eApi::default()
        .with_backup(Ok(material_backup(&restored_material(), OTHER_PASSWORD)));
    let local = local_material();
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        FscpResolveOptions {
            owner_user_uuid: USER_UUID,
            account_password: Some(PASSWORD),
            force_restore_from_backup_on_login: true,
            ..options(USER_UUID)
        },
    )
    .expect("a wrong password is a soft outcome");

    assert_eq!(outcome.bootstrap.status, FscpBootstrapStatus::WrongPassword);
    assert_eq!(
        outcome.bootstrap.failure,
        Some(FscpTransportFailureClass::WrongPassword)
    );
    assert_eq!(
        material_of(&outcome),
        Some(material_view(&local)),
        "the local material is carried through for continued use"
    );
    assert_eq!(outcome.bootstrap.pending_operation, None);
    let backup = outcome.reads.backup.as_ref().expect("a backup was read");
    assert_eq!(backup.state(), Some(FscpBackupState::Unreadable));
    assert_eq!(
        backup.raw(),
        Some(&material_backup(&restored_material(), OTHER_PASSWORD))
    );
    assert_eq!(
        api.user_pubkey_calls.get(),
        0,
        "no server read after a failure"
    );
}

#[test]
fn force_restore_without_a_server_backup_falls_through_to_the_local_profile() {
    let local = local_material();
    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::status(404)))
        .with_bundle(Ok(Some(bundle(&local, "dev-local"))));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        FscpResolveOptions {
            owner_user_uuid: USER_UUID,
            account_password: Some(PASSWORD),
            force_restore_from_backup_on_login: true,
            ..options(USER_UUID)
        },
    )
    .expect("resolve");

    assert_eq!(outcome.bootstrap.status, FscpBootstrapStatus::Ready);
    assert_eq!(
        material_of(&outcome),
        Some((
            local.agreement_private_key().to_vec(),
            local.signing_private_key().to_vec(),
            Some("dev-local".to_owned()),
        ))
    );
    assert_eq!(outcome.reads.backup, Some(FscpKnownBackup::Missing));
    assert_eq!(api.backup_calls.get(), 1, "a 404 is not retried");
}

// ---------------------------------------------------------------------------
// Prefer backup over local (mobile, stale local keys)
// ---------------------------------------------------------------------------

#[test]
fn prefer_backup_adopts_the_restored_material_when_the_server_agrees_with_the_backup() {
    let restored = restored_material();
    let api = FakeE2eApi::default()
        .with_backup(Ok(material_backup(&restored, PASSWORD)))
        .with_bundle(Ok(Some(bundle(&restored, "dev-9"))));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local_material());
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        FscpResolveOptions {
            owner_user_uuid: USER_UUID,
            account_password: Some(PASSWORD),
            prefer_backup_over_local: true,
            ..options(USER_UUID)
        },
    )
    .expect("resolve");

    assert_eq!(outcome.bootstrap.status, FscpBootstrapStatus::Ready);
    assert_eq!(
        material_of(&outcome),
        Some((
            restored.agreement_private_key().to_vec(),
            restored.signing_private_key().to_vec(),
            Some("dev-9".to_owned()),
        ))
    );
    assert_eq!(
        outcome.bootstrap.server_pub_key,
        Some(public_key(&restored))
    );
    assert_eq!(
        outcome.reads.backup,
        Some(FscpKnownBackup::Classified {
            raw: material_backup(&restored, PASSWORD),
            state: FscpBackupState::Healthy,
        })
    );
    assert_eq!(
        api.user_pubkey_calls.get(),
        1,
        "the bundle read happens once and is reused by the finalize"
    );
}

#[test]
fn prefer_backup_keeps_validating_local_when_the_backup_cannot_be_opened() {
    let local = local_material();
    let api = FakeE2eApi::default()
        .with_backup(Ok(material_backup(&restored_material(), OTHER_PASSWORD)))
        .with_bundle(Ok(Some(bundle(&local, "dev-local"))));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        FscpResolveOptions {
            owner_user_uuid: USER_UUID,
            account_password: Some(PASSWORD),
            prefer_backup_over_local: true,
            ..options(USER_UUID)
        },
    )
    .expect("an unreadable backup is not fatal here");

    assert_eq!(outcome.bootstrap.status, FscpBootstrapStatus::Ready);
    assert_eq!(
        material_of(&outcome),
        Some((
            local.agreement_private_key().to_vec(),
            local.signing_private_key().to_vec(),
            Some("dev-local".to_owned()),
        ))
    );
    assert_eq!(
        outcome.reads.backup,
        Some(FscpKnownBackup::Classified {
            raw: material_backup(&restored_material(), OTHER_PASSWORD),
            state: FscpBackupState::Unreadable,
        })
    );
}

#[test]
fn prefer_backup_delegates_a_server_key_mismatch_to_the_finalize_helper() {
    // The server publishes a key that matches neither local nor restored material, so the backup is
    // not preferred and the local profile is reconciled — which reports `key_mismatch`.
    let foreign = foreign_material();
    let api = FakeE2eApi::default()
        .with_backup(Ok(material_backup(&restored_material(), PASSWORD)))
        .with_bundle(Ok(Some(bundle(&foreign, "dev-foreign"))));
    let local = local_material();
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        FscpResolveOptions {
            owner_user_uuid: USER_UUID,
            account_password: Some(PASSWORD),
            prefer_backup_over_local: true,
            ..options(USER_UUID)
        },
    )
    .expect("a mismatch is a soft outcome");

    assert_eq!(outcome.bootstrap.status, FscpBootstrapStatus::KeyMismatch);
    assert_eq!(
        material_of(&outcome),
        Some(material_view(&local)),
        "the local material is the one being reported"
    );
    assert_eq!(outcome.bootstrap.local_pub_key, Some(public_key(&local)));
    assert_eq!(outcome.bootstrap.server_pub_key, Some(public_key(&foreign)));
    assert_eq!(outcome.bootstrap.pending_operation, None);
}

// ---------------------------------------------------------------------------
// Local profile branch
// ---------------------------------------------------------------------------

#[test]
fn a_local_profile_that_matches_the_server_becomes_ready() {
    let local = local_material();
    let api = FakeE2eApi::default().with_bundle(Ok(Some(bundle(&local, "dev-local"))));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        options(USER_UUID),
    )
    .expect("resolve");

    assert_eq!(outcome.bootstrap.status, FscpBootstrapStatus::Ready);
    assert_eq!(
        material_of(&outcome),
        Some((
            local.agreement_private_key().to_vec(),
            local.signing_private_key().to_vec(),
            Some("dev-local".to_owned()),
        ))
    );
    assert_eq!(outcome.bootstrap.server_pub_key, Some(public_key(&local)));
    assert_eq!(rng.draws(), 0, "an existing profile needs no entropy");
    assert_eq!(outcome.reads.e2e_state, None);
    assert_eq!(outcome.reads.backup, None);
}

#[test]
fn a_local_profile_the_server_knows_nothing_about_is_an_orphan() {
    let local = local_material();
    let api = FakeE2eApi::default().with_bundle(Ok(None));
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        options(USER_UUID),
    )
    .expect("resolve");

    assert_eq!(
        outcome.bootstrap.status,
        FscpBootstrapStatus::OrphanLocalProfile
    );
    assert_eq!(material_of(&outcome), Some(material_view(&local)));
    assert_eq!(outcome.bootstrap.local_pub_key, Some(public_key(&local)));
    assert_eq!(outcome.bootstrap.server_pub_key, None);
    assert_eq!(
        api.put_pubkey_calls.get(),
        0,
        "never auto-publish an orphan"
    );
}

#[test]
fn a_failing_server_read_while_validating_local_is_a_transient_error() {
    let local = local_material();
    let api = FakeE2eApi::default().with_bundle_times(Err(TransportError::Network), 3);
    let mut storage = FakeKeyStorage::default();
    storage.seed(&normalised(USER_UUID), &local);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        options(USER_UUID),
    )
    .expect("a transient failure is a soft outcome");

    assert_eq!(
        outcome.bootstrap.status,
        FscpBootstrapStatus::TransientError
    );
    assert_eq!(
        outcome.bootstrap.failure,
        Some(FscpTransportFailureClass::Transient)
    );
    assert_eq!(material_of(&outcome), Some(material_view(&local)));
    assert_eq!(outcome.bootstrap.server_pub_key, None);
    assert_eq!(
        api.user_pubkey_calls.get(),
        3,
        "a transient read is retried"
    );
}

// ---------------------------------------------------------------------------
// No local material: identity creation
// ---------------------------------------------------------------------------

fn fresh_account_server() -> FakeE2eApi {
    FakeE2eApi::default()
        .with_state(json!({ "state": "not_initialized", "freeze": true }))
        .with_backup(Err(TransportError::status(404)))
        .with_bundle(Ok(None))
}

#[test]
fn a_fresh_account_gets_a_new_identity_published_and_persisted() {
    let api = fresh_account_server().with_put(Ok(json!({ "deviceUuid": "dev-1" })));
    let mut storage = FakeKeyStorage::default();
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        options(USER_UUID),
    )
    .expect("resolve");

    assert_eq!(outcome.bootstrap.status, FscpBootstrapStatus::Ready);
    let material = outcome.bootstrap.material.as_ref().expect("material");
    assert_eq!(
        material.device_uuid_from_server(),
        Some("dev-1"),
        "the server-assigned device id is recorded"
    );
    assert_eq!(outcome.bootstrap.pending_operation, None);
    assert_eq!(
        outcome.bootstrap.server_pub_key, None,
        "this branch does not read the server key after publishing"
    );
    assert_eq!(outcome.bootstrap.local_pub_key, Some(public_key(material)));
    assert_eq!(api.put_pubkey_calls.get(), 1);
    assert_eq!(
        api.user_pubkey_calls.get(),
        1,
        "only the decision read — no post-publish GET"
    );
    assert_eq!(storage.writes(), 2, "persisted, then persisted with the id");
    assert!(
        rng.draws() > 0,
        "identity entropy came from the injected RNG"
    );
    assert_eq!(
        outcome.reads.e2e_state,
        Some(FscpE2eState {
            state: "not_initialized".to_owned(),
            freeze: true,
        })
    );
    assert_eq!(outcome.reads.backup, Some(FscpKnownBackup::Missing));
}

#[test]
fn a_soft_publish_failure_leaves_a_registration_pending_identity() {
    let api = fresh_account_server().with_put(Err(TransportError::Network));
    let mut storage = FakeKeyStorage::default();
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        options(USER_UUID),
    )
    .expect("a failed publish is a soft outcome");

    assert_eq!(
        outcome.bootstrap.status,
        FscpBootstrapStatus::RegistrationPending
    );
    assert_eq!(
        outcome.bootstrap.pending_operation,
        Some(FscpPendingOperation::Publish)
    );
    let material = outcome.bootstrap.material.as_ref().expect("material");
    assert_eq!(
        material.device_uuid_from_server(),
        None,
        "nothing was assigned"
    );
    assert_eq!(storage.writes(), 1, "the identity itself is persisted");
}

// ---------------------------------------------------------------------------
// No local material: restore decisions
// ---------------------------------------------------------------------------

#[test]
fn a_required_restore_without_a_password_asks_for_one_and_carries_the_server_key() {
    let foreign = foreign_material();
    let api = FakeE2eApi::default()
        .with_state(json!({ "state": "active" }))
        .with_backup(Err(TransportError::status(404)))
        .with_bundle(Ok(Some(bundle(&foreign, "dev-foreign"))));
    let mut storage = FakeKeyStorage::default();
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        options(USER_UUID),
    )
    .expect("resolve");

    assert_eq!(outcome.bootstrap.status, FscpBootstrapStatus::NeedsRestore);
    assert!(outcome.bootstrap.material.is_none());
    assert_eq!(outcome.bootstrap.server_pub_key, Some(public_key(&foreign)));
    assert_eq!(outcome.bootstrap.pending_operation, None);
    assert_eq!(
        outcome.reads.e2e_state,
        Some(FscpE2eState {
            state: "active".to_owned(),
            freeze: false,
        })
    );
    assert_eq!(outcome.reads.backup, Some(FscpKnownBackup::Missing));
    assert_eq!(storage.writes(), 0, "nothing is created without a decision");
    assert_eq!(rng.draws(), 0, "no identity means no entropy");
}

#[test]
fn a_required_restore_without_a_server_backup_is_backup_not_found() {
    let foreign = foreign_material();
    let api = FakeE2eApi::default()
        .with_state(json!({ "state": "active" }))
        .with_backup(Err(TransportError::status(404)))
        .with_bundle(Ok(Some(bundle(&foreign, "dev-foreign"))));
    let mut storage = FakeKeyStorage::default();
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        FscpResolveOptions {
            owner_user_uuid: USER_UUID,
            account_password: Some(PASSWORD),
            ..options(USER_UUID)
        },
    )
    .expect("resolve");

    assert_eq!(
        outcome.bootstrap.status,
        FscpBootstrapStatus::BackupNotFound
    );
    assert!(outcome.bootstrap.material.is_none());
    assert_eq!(
        outcome.bootstrap.failure,
        Some(FscpTransportFailureClass::NotFound)
    );
    assert_eq!(outcome.bootstrap.server_pub_key, Some(public_key(&foreign)));
    assert_eq!(outcome.reads.backup, Some(FscpKnownBackup::Missing));
}

#[test]
fn a_required_restore_with_a_good_password_restores_and_becomes_ready() {
    let restored = restored_material();
    let api = FakeE2eApi::default()
        .with_state(json!({ "state": "active" }))
        .with_backup(Ok(material_backup(&restored, PASSWORD)))
        .with_bundle(Ok(Some(bundle(&restored, "dev-9"))));
    let mut storage = FakeKeyStorage::default();
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        FscpResolveOptions {
            owner_user_uuid: USER_UUID,
            account_password: Some(PASSWORD),
            ..options(USER_UUID)
        },
    )
    .expect("resolve");

    assert_eq!(outcome.bootstrap.status, FscpBootstrapStatus::Ready);
    assert_eq!(
        material_of(&outcome),
        Some((
            restored.agreement_private_key().to_vec(),
            restored.signing_private_key().to_vec(),
            Some("dev-9".to_owned()),
        ))
    );
    assert_eq!(
        outcome.bootstrap.server_pub_key,
        Some(public_key(&restored))
    );
    assert_eq!(
        outcome.reads.backup,
        Some(FscpKnownBackup::Classified {
            raw: material_backup(&restored, PASSWORD),
            state: FscpBackupState::Healthy,
        })
    );
    assert_eq!(
        api.user_pubkey_calls.get(),
        1,
        "the decision read's bundle is reused by the finalize"
    );
}

#[test]
fn a_failed_decision_read_is_a_transient_error_without_material() {
    let api = FakeE2eApi::default().with_state_error(TransportError::Network);
    let mut storage = FakeKeyStorage::default();
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        FscpResolveOptions {
            owner_user_uuid: USER_UUID,
            account_password: Some(PASSWORD),
            ..options(USER_UUID)
        },
    )
    .expect("a transient failure is a soft outcome");

    assert_eq!(
        outcome.bootstrap.status,
        FscpBootstrapStatus::TransientError
    );
    assert_eq!(
        outcome.bootstrap.failure,
        Some(FscpTransportFailureClass::Transient)
    );
    assert!(
        outcome.bootstrap.material.is_none(),
        "nothing is derived from an unread account"
    );
    assert_eq!(api.state_calls.get(), 3, "the decision read is retried");
    assert_eq!(
        api.put_pubkey_calls.get(),
        0,
        "an unknown account never gets a new identity"
    );
    assert_eq!(storage.writes(), 0);
    // The injected RNG is also the retry-jitter source, so the two backoffs are the only draws —
    // the identity branch, the other consumer, never ran.
    assert_eq!(rng.draws(), 2);
}

// ---------------------------------------------------------------------------
// Storage faults
// ---------------------------------------------------------------------------

#[test]
fn a_failing_local_read_surfaces_as_an_error() {
    let api = FakeE2eApi::default();
    let mut storage = FakeKeyStorage::default();
    storage.fail_reads.set(true);
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let error = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        options(USER_UUID),
    )
    .expect_err("a store fault is a throw");

    assert!(
        matches!(error, FscpBootstrapError::Storage(_)),
        "the load failure reuses the store-fault channel: {error:?}"
    );
    assert_eq!(
        serializer.bodies(),
        1,
        "the failure happens inside the gate"
    );
    assert_eq!(api.calls(), 0, "no server call before local state is known");
}

// ---------------------------------------------------------------------------
// Pending device identity
// ---------------------------------------------------------------------------

#[test]
fn a_pending_device_identity_is_reported_without_reading_the_server() {
    let api = FakeE2eApi::default();
    let mut storage = FakeKeyStorage::default();
    let serializer = RecordingSerializer::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let epoch = "11111111-1111-4111-8111-111111111111";
    let mut material = local_material();
    material.set_pending_device_epoch(Some(epoch.to_owned()));
    storage.seed("owner-1", &material);

    let outcome = resolve(
        &api,
        &mut storage,
        &serializer,
        &clock,
        &mut rng,
        FscpResolveOptions {
            owner_user_uuid: "owner-1",
            account_password: Some(PASSWORD),
            prefer_backup_over_local: true,
            force_restore_from_backup_on_login: true,
            deadline: None,
        },
    )
    .expect("a pending identity is a soft result");

    assert_eq!(
        outcome.bootstrap.status,
        FscpBootstrapStatus::RegistrationPending
    );
    assert_eq!(api.calls(), 0, "a pending identity never reads the server");
    assert_eq!(storage.reads(), 1);
    assert_eq!(storage.writes(), 0, "the identity is not rewritten");
    let material = outcome.bootstrap.material.expect("material carried");
    assert_eq!(material.pending_device_epoch(), Some(epoch));
    assert_eq!(material.device_uuid_from_server(), None);
}
