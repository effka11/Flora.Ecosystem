//! Deterministic tests for the bootstrap I/O primitives (`src/bootstrap.rs`).
//!
//! Server calls go through a fake [`E2eApi`] that scripts outcomes and counts every call and
//! records the last `PUT` body; storage goes through a fake [`KeyStorage`] with the same call
//! counters as `tests/keys.rs`. `block_on` is the hand-written executor used across this crate's
//! tests (no async runtime); every fake future completes on its first poll, so each run is
//! deterministic.
//!
//! The restore cases build a real kernel backup (`create_key_backup`) from a deterministic
//! `SecureRandom` and restore it, so the round-trip exercises the actual Argon2id-internal
//! decrypt instead of a mock.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::{
    E2eApi, FscpBootstrapError, FscpBootstrapResult, FscpBootstrapStatus, FscpKeyMaterialError,
    FscpLocalMaterial, FscpOperationError, FscpPendingOperation, FscpProfileRecord,
    FscpPublishFailure, FscpPublishOutcome, FscpRetryContext, FscpRetryOptions, FscpServerBundle,
    FscpSyncError, FscpTransportFailureClass, KeyStorage, Rng, Sleeper, TransportError,
    agreement_public_key_base64_url, bootstrap_plaintext_from_local_material,
    classify_transport_failure, finalize_restored_material, finalize_with_server_pubkey,
    publish_agreement_public_key, publish_local_key_confirmed, restore_failure_result,
    restore_from_password_backup, retry_pending_fscp_operation, sync_fscp_device_uuid,
};
use fscp_client::{
    AgreementPublicKeyError, CreateKeyBackupParams, FscpBackupError, FscpBackupErrorKind,
    FscpDeviceKeys, KdfOverrides, KeyBackupPlaintext, KeyEpochBackupEntry, KeyEpochStatus,
    create_key_backup, local_material_from_profile_record,
};
use fscp_crypto::CryptoError;
use fscp_crypto::base64url;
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
type PutResult = Result<Value, TransportError>;
type BackupResult = Result<Value, TransportError>;

#[derive(Default)]
struct FakeE2eApi {
    state_calls: Cell<u32>,
    backup_calls: Cell<u32>,
    put_pubkey_calls: Cell<u32>,
    put_backup_calls: Cell<u32>,
    user_pubkey_calls: Cell<u32>,
    /// Scripted `try_get_user_e2e_public_key` outcomes, consumed one per call; defaults to
    /// `Ok(None)` when the plan is empty.
    user_pubkey_plan: RefCell<VecDeque<UserPubKeyResult>>,
    /// Scripted `put_my_e2e_public_key` outcome; defaults to `Ok({"deviceUuid":"dev-1"})`.
    put_pubkey: RefCell<Option<PutResult>>,
    /// Scripted `get_key_backup` outcome; defaults to `Ok({"version":1})`.
    backup: RefCell<Option<BackupResult>>,
    /// Last body handed to `put_my_e2e_public_key`.
    last_put_body: RefCell<Option<Value>>,
}

impl FakeE2eApi {
    fn with_user_pubkey(self, result: UserPubKeyResult) -> Self {
        self.user_pubkey_plan.borrow_mut().push_back(result);
        self
    }

    /// Queue the same `try_get_user_e2e_public_key` outcome `times` ahead.
    fn with_user_pubkey_times(self, result: UserPubKeyResult, times: usize) -> Self {
        for _ in 0..times {
            self.user_pubkey_plan.borrow_mut().push_back(result.clone());
        }
        self
    }

    fn with_put(self, result: PutResult) -> Self {
        *self.put_pubkey.borrow_mut() = Some(result);
        self
    }

    fn with_backup(self, result: BackupResult) -> Self {
        *self.backup.borrow_mut() = Some(result);
        self
    }

    fn put_pubkey_calls(&self) -> u32 {
        self.put_pubkey_calls.get()
    }

    fn backup_calls(&self) -> u32 {
        self.backup_calls.get()
    }

    fn user_pubkey_calls(&self) -> u32 {
        self.user_pubkey_calls.get()
    }
}

impl E2eApi for FakeE2eApi {
    async fn get_e2e_state(&self) -> Result<Value, TransportError> {
        self.state_calls.set(self.state_calls.get() + 1);
        Ok(json!({ "state": "ready" }))
    }

    async fn get_key_backup(&self) -> Result<Value, TransportError> {
        self.backup_calls.set(self.backup_calls.get() + 1);
        self.backup
            .borrow_mut()
            .take()
            .unwrap_or(Ok(json!({ "version": 1 })))
    }

    async fn put_my_e2e_public_key(&self, payload: &Value) -> Result<Value, TransportError> {
        self.put_pubkey_calls.set(self.put_pubkey_calls.get() + 1);
        *self.last_put_body.borrow_mut() = Some(payload.clone());
        self.put_pubkey
            .borrow_mut()
            .take()
            .unwrap_or(Ok(json!({ "deviceUuid": "dev-1" })))
    }

    async fn put_key_backup(&self, _payload: &Value) -> Result<Value, TransportError> {
        self.put_backup_calls.set(self.put_backup_calls.get() + 1);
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

/// A store that keeps the profile per owner and counts every call.
#[derive(Default)]
struct FakeKeyStorage {
    profiles: RefCell<HashMap<String, FscpProfileRecord>>,
    reads: Cell<u32>,
    writes: Cell<u32>,
    clears: Cell<u32>,
    fail_writes: Cell<bool>,
}

impl FakeKeyStorage {
    fn stored(&self, owner_norm: &str) -> Option<FscpProfileRecord> {
        self.profiles.borrow().get(owner_norm).cloned()
    }

    fn writes(&self) -> u32 {
        self.writes.get()
    }
}

impl KeyStorage for FakeKeyStorage {
    type Error = StorageError;

    async fn get_profile(
        &self,
        owner_norm: &str,
    ) -> Result<Option<FscpProfileRecord>, Self::Error> {
        self.reads.set(self.reads.get() + 1);
        Ok(self.stored(owner_norm))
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
        self.clears.set(self.clears.get() + 1);
        self.profiles.borrow_mut().remove(owner_norm);
        Ok(())
    }

    async fn clear_all_profiles(&mut self) -> Result<(), Self::Error> {
        self.clears.set(self.clears.get() + 1);
        self.profiles.borrow_mut().clear();
        Ok(())
    }
}

// -------------------------------------------------------------------------
// Retry ports (sleeper / RNG) for the finalize/retry layer
// -------------------------------------------------------------------------

/// A sleeper that returns immediately, so retry backoff never blocks a test.
#[derive(Default)]
struct NoopSleeper;

impl Sleeper for NoopSleeper {
    async fn sleep(&self, _duration_ms: u64) {}
}

/// Deterministic RNG for the retry jitter path.
struct SeededRng {
    state: u64,
}

impl SeededRng {
    fn new() -> Self {
        Self {
            state: 0x9E37_79B9_7F4A_7C15,
        }
    }
}

impl Rng for SeededRng {
    fn next_u64(&mut self) -> u64 {
        self.state = self
            .state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.state
    }
}

/// Zero-sized hosts for the no-op retry ports, so a test can borrow them with a `'static` lifetime.
static NOOP_SLEEPER: NoopSleeper = NoopSleeper;
static NOOP_OBSERVER: () = ();

/// A retry context with the no-op sleeper/observer, no deadline and the given tuning.
fn retry_context<'a, 'clock, R>(
    rng: &'a mut R,
    options: &'a FscpRetryOptions,
) -> FscpRetryContext<'a, 'clock, NoopSleeper, R, ()> {
    FscpRetryContext {
        sleeper: &NOOP_SLEEPER,
        rng,
        deadline: None,
        options,
        observer: &NOOP_OBSERVER,
    }
}

// -------------------------------------------------------------------------
// Deterministic CSPRNG for building real backups
// ---------------------------------------------------------------------------

/// A plain LCG-backed [`SecureRandom`]: deterministic and dependency-free.
struct DeterministicRng {
    state: u64,
}

impl DeterministicRng {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }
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
// Fixtures
// ---------------------------------------------------------------------------

const PASSWORD: &str = "correct horse battery staple";
const USER_UUID: &str = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";

fn material() -> FscpLocalMaterial {
    FscpLocalMaterial::new([0x11; 32], [0x22; 64], Some("old-dev".to_owned()))
}

/// A real kernel key-backup payload (serialised) for `plaintext`.
///
/// Argon2id runs at the libsodium minimum (`memoryKiB = 8`, `iterations = 1`), as in the kernel's
/// own tests: these are unit-test parameters, not production ones.
fn backup_value(plaintext: &KeyBackupPlaintext, password: &str) -> Value {
    let mut rng = DeterministicRng::new(0x5EED);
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

fn material_backup(password: &str) -> Value {
    backup_value(
        &bootstrap_plaintext_from_local_material(&material()),
        password,
    )
}

// ---------------------------------------------------------------------------
// publish_agreement_public_key
// ---------------------------------------------------------------------------

#[test]
fn publish_sends_only_public_key_and_reads_the_device_id_from_the_response() {
    let api = FakeE2eApi::default().with_put(Ok(json!({ "deviceUuid": "dev-42" })));
    let material = material();

    let outcome = block_on(publish_agreement_public_key(&api, &material));

    assert_eq!(
        outcome,
        FscpPublishOutcome::Published {
            device_uuid: "dev-42".to_owned()
        }
    );
    assert_eq!(api.put_pubkey_calls(), 1);

    let body = api.last_put_body.borrow().clone().expect("captured body");
    let expected = agreement_public_key_base64_url(&material);
    assert_eq!(
        body.get("publicKeyBase64").and_then(Value::as_str),
        Some(expected.as_str())
    );
    assert!(
        body.get("deviceUuid").is_none(),
        "a null device id must not appear in the request body"
    );
}

#[test]
fn publish_transport_failure_is_a_soft_outcome_not_an_error() {
    let api = FakeE2eApi::default().with_put(Err(TransportError::Network));

    let outcome = block_on(publish_agreement_public_key(&api, &material()));

    assert_eq!(
        outcome,
        FscpPublishOutcome::Failed(FscpPublishFailure::Transport(TransportError::Network))
    );
}

// ---------------------------------------------------------------------------
// sync_fscp_device_uuid
// ---------------------------------------------------------------------------

#[test]
fn sync_with_a_missing_server_key_fails_softly_without_publishing() {
    // `try_get_user_e2e_public_key` defaults to `Ok(None)` and the key was not supplied.
    let api = FakeE2eApi::default();
    let mut storage = FakeKeyStorage::default();

    let outcome = block_on(sync_fscp_device_uuid(
        &api,
        &mut storage,
        "owner-1",
        &material(),
        None,
    ))
    .expect("a missing server key is soft, not Err");

    assert_eq!(
        outcome,
        FscpPublishOutcome::Failed(FscpPublishFailure::ServerPublicKeyMissing)
    );
    assert_eq!(api.user_pubkey_calls(), 1);
    assert_eq!(api.put_pubkey_calls(), 0);
    assert_eq!(storage.writes(), 0);
}

#[test]
fn sync_with_a_mismatched_server_key_fails_softly_without_publishing() {
    let api = FakeE2eApi::default();
    let mut storage = FakeKeyStorage::default();
    // A well-formed 32-byte key that the local scalar does not derive.
    let other_key = base64url::encode(&[0x99_u8; 32]);

    let outcome = block_on(sync_fscp_device_uuid(
        &api,
        &mut storage,
        "owner-1",
        &material(),
        Some(&other_key),
    ))
    .expect("a key mismatch is soft, not Err");

    assert_eq!(
        outcome,
        FscpPublishOutcome::Failed(FscpPublishFailure::PublicKeyMismatch)
    );
    // The key was supplied, so the server was never read.
    assert_eq!(api.user_pubkey_calls(), 0);
    assert_eq!(api.put_pubkey_calls(), 0);
    assert_eq!(storage.writes(), 0);
}

#[test]
fn sync_with_a_malformed_server_key_is_a_typed_error_without_publishing() {
    let api = FakeE2eApi::default();
    let mut storage = FakeKeyStorage::default();

    let outcome = block_on(sync_fscp_device_uuid(
        &api,
        &mut storage,
        "owner-1",
        &material(),
        Some("not base64 !!"),
    ));

    assert!(matches!(
        outcome,
        Err(FscpSyncError::MalformedServerPublicKey(_))
    ));
    assert_eq!(api.put_pubkey_calls(), 0);
    assert_eq!(storage.writes(), 0);
}

#[test]
fn sync_reads_the_server_key_when_none_is_supplied() {
    let material = material();
    let server_key = agreement_public_key_base64_url(&material);
    let api = FakeE2eApi::default()
        .with_user_pubkey(Ok(Some(json!({ "publicKeyBase64": server_key }))))
        .with_put(Ok(json!({ "deviceUuid": "dev-7" })));
    let mut storage = FakeKeyStorage::default();

    let outcome = block_on(sync_fscp_device_uuid(
        &api,
        &mut storage,
        "owner-1",
        &material,
        None,
    ))
    .expect("published");

    assert_eq!(
        outcome,
        FscpPublishOutcome::Published {
            device_uuid: "dev-7".to_owned()
        }
    );
    assert_eq!(api.user_pubkey_calls(), 1);
    assert_eq!(api.put_pubkey_calls(), 1);
}

#[test]
fn sync_publishes_once_and_persists_the_new_device_id() {
    let material = material();
    let server_key = agreement_public_key_base64_url(&material);
    let api = FakeE2eApi::default().with_put(Ok(json!({ "deviceUuid": "dev-9" })));
    let mut storage = FakeKeyStorage::default();

    let outcome = block_on(sync_fscp_device_uuid(
        &api,
        &mut storage,
        "  Owner-1  ",
        &material,
        Some(&server_key),
    ))
    .expect("published");

    assert_eq!(
        outcome,
        FscpPublishOutcome::Published {
            device_uuid: "dev-9".to_owned()
        }
    );
    assert_eq!(api.put_pubkey_calls(), 1);
    assert_eq!(storage.writes(), 1);

    // Persisted under the normalised owner, carrying the freshly assigned device id.
    let record = storage
        .stored("owner-1")
        .expect("profile persisted under the normalised owner");
    assert_eq!(record.device_uuid_from_server.as_deref(), Some("dev-9"));

    // The keys themselves are unchanged.
    let restored = local_material_from_profile_record(&record).expect("decode persisted material");
    assert_eq!(
        restored.agreement_private_key(),
        material.agreement_private_key()
    );
    assert_eq!(
        restored.signing_private_key(),
        material.signing_private_key()
    );
}

#[test]
fn sync_surfaces_a_server_key_read_failure_as_a_typed_error() {
    let api = FakeE2eApi::default().with_user_pubkey(Err(TransportError::status(503)));
    let mut storage = FakeKeyStorage::default();

    let outcome = block_on(sync_fscp_device_uuid(
        &api,
        &mut storage,
        "owner-1",
        &material(),
        None,
    ));

    assert!(matches!(
        outcome,
        Err(FscpSyncError::Transport(TransportError::Status {
            status: 503
        }))
    ));
    assert_eq!(api.put_pubkey_calls(), 0);
}

#[test]
fn sync_surfaces_a_store_failure_as_a_typed_error() {
    let material = material();
    let server_key = agreement_public_key_base64_url(&material);
    let api = FakeE2eApi::default().with_put(Ok(json!({ "deviceUuid": "dev-9" })));
    let mut storage = FakeKeyStorage::default();
    storage.fail_writes.set(true);

    let outcome = block_on(sync_fscp_device_uuid(
        &api,
        &mut storage,
        "owner-1",
        &material,
        Some(&server_key),
    ));

    assert!(matches!(
        outcome,
        Err(FscpSyncError::Storage(FscpKeyMaterialError::Storage(_)))
    ));
    // The `PUT` still ran; only the store failed.
    assert_eq!(api.put_pubkey_calls(), 1);
}

// ---------------------------------------------------------------------------
// restore_from_password_backup
// ---------------------------------------------------------------------------

#[test]
fn restore_round_trips_a_real_backup_without_reading_the_server() {
    let original = material();
    let payload = material_backup(PASSWORD);
    let api = FakeE2eApi::default();

    let restored = block_on(restore_from_password_backup(
        &api,
        USER_UUID,
        PASSWORD,
        Some(&payload),
    ))
    .expect("restored");

    assert_eq!(
        restored.agreement_private_key(),
        original.agreement_private_key()
    );
    assert_eq!(
        restored.signing_private_key(),
        original.signing_private_key()
    );
    assert_eq!(restored.device_uuid_from_server(), None);
    // `known_backup` short-circuits the fetch.
    assert_eq!(api.backup_calls(), 0);
}

#[test]
fn restore_maps_a_missing_backup_to_a_transport_failure() {
    let api = FakeE2eApi::default().with_backup(Err(TransportError::status(404)));

    let error = block_on(restore_from_password_backup(
        &api, USER_UUID, PASSWORD, None,
    ))
    .expect_err("404");

    assert_eq!(
        error,
        FscpOperationError::Transport(TransportError::status(404))
    );
    // The shared classifier sees a `404` as `not_found`, never as a backup problem.
    assert_eq!(
        classify_transport_failure(&error),
        FscpTransportFailureClass::NotFound
    );
    assert_eq!(api.backup_calls(), 1);
}

#[test]
fn restore_with_a_wrong_password_is_an_aead_backup_failure() {
    let payload = material_backup(PASSWORD);
    let api = FakeE2eApi::default();

    let error = block_on(restore_from_password_backup(
        &api,
        USER_UUID,
        "wrong password",
        Some(&payload),
    ))
    .expect_err("wrong password");

    match error {
        FscpOperationError::Backup(backup) => {
            assert_eq!(backup.kind(), FscpBackupErrorKind::AeadAuthFailed);
        }
        other => panic!("expected a backup error, got {other:?}"),
    }
}

#[test]
fn restore_of_a_malformed_payload_is_a_malformed_backup_failure() {
    let api = FakeE2eApi::default();

    let error = block_on(restore_from_password_backup(
        &api,
        USER_UUID,
        PASSWORD,
        Some(&json!({ "version": 1 })),
    ))
    .expect_err("malformed payload");

    match error {
        FscpOperationError::Backup(backup) => {
            assert_eq!(backup.kind(), FscpBackupErrorKind::Malformed);
        }
        other => panic!("expected a backup error, got {other:?}"),
    }
}

#[test]
fn restore_of_a_backup_without_its_primary_epoch_is_malformed() {
    // A backup that parses and authenticates but names a primary epoch absent from `keyEpochs`:
    // the restore step fails, and that failure must surface as a `malformed` backup error.
    let plaintext = KeyBackupPlaintext {
        primary_key_epoch_id: "primary-not-present".to_owned(),
        key_epochs: vec![KeyEpochBackupEntry {
            key_epoch_id: "some-other-epoch".to_owned(),
            status: KeyEpochStatus::Active,
            root_key_base64_url: base64url::encode(&[0x11_u8; 32]),
            epoch_account_identity_private_key_base64_url: base64url::encode(&[0x22_u8; 64]),
            epoch_account_identity_public_key_base64_url: base64url::encode(&[0x22_u8; 32]),
            conversation_key_backups: Vec::new(),
        }],
    };
    let payload = backup_value(&plaintext, PASSWORD);
    let api = FakeE2eApi::default();

    let error = block_on(restore_from_password_backup(
        &api,
        USER_UUID,
        PASSWORD,
        Some(&payload),
    ))
    .expect_err("restore step fails");

    match error {
        FscpOperationError::Backup(backup) => {
            assert_eq!(backup.kind(), FscpBackupErrorKind::Malformed);
        }
        other => panic!("expected a backup error, got {other:?}"),
    }
}

// -------------------------------------------------------------------------
// finalize_with_server_pubkey / finalize_restored_material / retry / restore-failure
// -------------------------------------------------------------------------

fn material_without_device() -> FscpLocalMaterial {
    FscpLocalMaterial::new([0x11; 32], [0x22; 64], None)
}

/// Comparable projection of a [`FscpBootstrapResult`], which is deliberately not `PartialEq`
/// (its material owns zeroizing keys).
type Snapshot = (
    FscpBootstrapStatus,
    Option<String>,
    Option<String>,
    Option<FscpPendingOperation>,
    Option<FscpTransportFailureClass>,
    Option<(Vec<u8>, Vec<u8>, Option<String>)>,
);

fn snapshot(result: &FscpBootstrapResult) -> Snapshot {
    let material = result.material.as_ref().map(|material| {
        (
            material.agreement_private_key().to_vec(),
            material.signing_private_key().to_vec(),
            material.device_uuid_from_server().map(str::to_owned),
        )
    });
    (
        result.status,
        result.local_pub_key.clone(),
        result.server_pub_key.clone(),
        result.pending_operation,
        result.failure,
        material,
    )
}

#[test]
fn finalize_takes_the_device_id_from_the_server_bundle_and_persists() {
    let material = material();
    let local_key = agreement_public_key_base64_url(&material);
    let server = json!({ "publicKeyBase64": &local_key, "deviceUuid": "dev-server" });
    let api = FakeE2eApi::default();
    let mut storage = FakeKeyStorage::default();

    let result = block_on(finalize_with_server_pubkey(
        &api,
        &mut storage,
        "  Owner-1  ",
        material,
        &server,
    ))
    .expect("finalize");

    assert_eq!(result.status, FscpBootstrapStatus::Ready);
    assert_eq!(result.pending_operation, None);
    assert_eq!(result.local_pub_key.as_deref(), Some(local_key.as_str()));
    assert_eq!(result.server_pub_key.as_deref(), Some(local_key.as_str()));
    let stored = result.material.as_ref().expect("material");
    assert_eq!(stored.device_uuid_from_server(), Some("dev-server"));

    assert_eq!(api.put_pubkey_calls(), 0, "a known device id needs no sync");
    let record = storage
        .stored("owner-1")
        .expect("persisted under the normalised owner");
    assert_eq!(
        record.device_uuid_from_server.as_deref(),
        Some("dev-server")
    );
    assert_eq!(storage.writes(), 1);
}

#[test]
fn a_profile_with_device_keys_keeps_its_own_registry_id() {
    // The bundle carries the account's shared legacy binding; this profile already has its own
    // registry row, so the bundle must not overwrite it.
    let material = FscpLocalMaterial::new([0x11; 32], [0x22; 64], Some("dev-own".into()))
        .with_device_keys(FscpDeviceKeys::new([0x33; 32], [0x44; 64]));
    let local_key = agreement_public_key_base64_url(&material);
    let server = json!({ "publicKeyBase64": &local_key, "deviceUuid": "dev-legacy" });
    let api = FakeE2eApi::default();
    let mut storage = FakeKeyStorage::default();

    let result = block_on(finalize_with_server_pubkey(
        &api,
        &mut storage,
        "owner-1",
        material,
        &server,
    ))
    .expect("finalize");

    assert_eq!(result.status, FscpBootstrapStatus::Ready);
    let stored = result.material.as_ref().expect("material");
    assert_eq!(stored.device_uuid_from_server(), Some("dev-own"));
    assert!(stored.device_keys().is_some());
    assert_eq!(api.put_pubkey_calls(), 0);
    let record = storage.stored("owner-1").expect("persisted");
    assert_eq!(record.device_uuid_from_server.as_deref(), Some("dev-own"));
    assert!(record.device_signing_private_b64.is_some());
}

#[test]
fn finalize_reports_a_key_mismatch_and_persists_nothing() {
    let material = material();
    let local_key = agreement_public_key_base64_url(&material);
    let other_key = base64url::encode(&[0x99_u8; 32]);
    let server = json!({ "publicKeyBase64": &other_key, "deviceUuid": "dev-server" });
    let api = FakeE2eApi::default();
    let mut storage = FakeKeyStorage::default();

    let result = block_on(finalize_with_server_pubkey(
        &api,
        &mut storage,
        "owner-1",
        material,
        &server,
    ))
    .expect("a mismatch is a result, not an error");

    assert_eq!(result.status, FscpBootstrapStatus::KeyMismatch);
    assert_eq!(result.local_pub_key.as_deref(), Some(local_key.as_str()));
    assert_eq!(result.server_pub_key.as_deref(), Some(other_key.as_str()));
    assert_eq!(result.pending_operation, None);
    assert_eq!(result.failure, None);
    assert_eq!(storage.writes(), 0, "a mismatch never persists");
    assert_eq!(api.put_pubkey_calls(), 0);
}

#[test]
fn finalize_without_a_device_id_syncs_and_a_soft_sync_failure_is_registration_pending() {
    let material = material_without_device();
    let local_key = agreement_public_key_base64_url(&material);
    let server = json!({ "publicKeyBase64": &local_key });
    let api = FakeE2eApi::default().with_put(Err(TransportError::Network));
    let mut storage = FakeKeyStorage::default();

    let result = block_on(finalize_with_server_pubkey(
        &api,
        &mut storage,
        "owner-1",
        material,
        &server,
    ))
    .expect("a soft sync failure is not an error");

    assert_eq!(result.status, FscpBootstrapStatus::RegistrationPending);
    assert_eq!(
        result.pending_operation,
        Some(FscpPendingOperation::SyncDeviceUuid)
    );
    assert_eq!(result.server_pub_key.as_deref(), Some(local_key.as_str()));
    assert_eq!(api.put_pubkey_calls(), 1, "sync ran and PUT once");
    assert_eq!(storage.writes(), 1, "only the pre-sync persist");
}

#[test]
fn finalize_without_a_device_id_syncs_and_becomes_ready_with_the_new_id() {
    let material = material_without_device();
    let local_key = agreement_public_key_base64_url(&material);
    let server = json!({ "publicKeyBase64": &local_key });
    let api = FakeE2eApi::default().with_put(Ok(json!({ "deviceUuid": "dev-sync" })));
    let mut storage = FakeKeyStorage::default();

    let result = block_on(finalize_with_server_pubkey(
        &api,
        &mut storage,
        "owner-1",
        material,
        &server,
    ))
    .expect("finalize");

    assert_eq!(result.status, FscpBootstrapStatus::Ready);
    assert_eq!(result.pending_operation, None);
    let stored = result.material.as_ref().expect("material");
    assert_eq!(stored.device_uuid_from_server(), Some("dev-sync"));
    assert_eq!(api.put_pubkey_calls(), 1);
    assert_eq!(storage.writes(), 2, "pre-sync persist + sync persist");
    let record = storage.stored("owner-1").expect("persisted");
    assert_eq!(record.device_uuid_from_server.as_deref(), Some("dev-sync"));
}

#[test]
fn finalize_with_a_malformed_server_key_is_an_error() {
    let server = json!({ "publicKeyBase64": "not base64 !!" });
    let api = FakeE2eApi::default();
    let mut storage = FakeKeyStorage::default();

    let error = block_on(finalize_with_server_pubkey(
        &api,
        &mut storage,
        "owner-1",
        material(),
        &server,
    ))
    .expect_err("a malformed key is not a soft outcome");

    assert!(matches!(
        error,
        FscpBootstrapError::MalformedServerPublicKey(_)
    ));
    assert_eq!(storage.writes(), 0);
}

#[test]
fn finalize_restored_without_a_server_key_is_an_orphan_profile() {
    let material = material();
    let local_key = agreement_public_key_base64_url(&material);
    let api = FakeE2eApi::default();
    let mut storage = FakeKeyStorage::default();

    let options = FscpRetryOptions::default();
    let mut rng = SeededRng::new();
    let result = block_on(finalize_restored_material(
        &api,
        &mut storage,
        "owner-1",
        material,
        FscpServerBundle::Supplied(None),
        retry_context(&mut rng, &options),
    ))
    .expect("orphan profile");

    assert_eq!(result.status, FscpBootstrapStatus::OrphanLocalProfile);
    assert_eq!(result.local_pub_key.as_deref(), Some(local_key.as_str()));
    assert_eq!(result.server_pub_key, None);
    assert_eq!(result.pending_operation, None);
    assert_eq!(storage.writes(), 1, "the initial persist only");
}

#[test]
fn finalize_restored_with_a_supplied_bundle_delegates_to_finalize() {
    let server_key = agreement_public_key_base64_url(&material());
    let server = json!({
        "publicKeyBase64": &server_key,
        "deviceUuid": "dev-server",
    });

    let api_a = FakeE2eApi::default();
    let mut storage_a = FakeKeyStorage::default();
    let options = FscpRetryOptions::default();
    let mut rng = SeededRng::new();
    let delegated = block_on(finalize_restored_material(
        &api_a,
        &mut storage_a,
        "owner-1",
        material(),
        FscpServerBundle::Supplied(Some(&server)),
        retry_context(&mut rng, &options),
    ))
    .expect("delegated");

    let api_b = FakeE2eApi::default();
    let mut storage_b = FakeKeyStorage::default();
    let direct = block_on(finalize_with_server_pubkey(
        &api_b,
        &mut storage_b,
        "owner-1",
        material(),
        &server,
    ))
    .expect("direct");

    assert_eq!(snapshot(&delegated), snapshot(&direct));
    assert_eq!(delegated.status, FscpBootstrapStatus::Ready);
    assert_eq!(
        api_a.user_pubkey_calls(),
        0,
        "a supplied bundle is not read"
    );
    assert_eq!(storage_a.writes(), 2, "initial persist + delegated persist");
}

#[test]
fn finalize_restored_reads_the_server_when_no_bundle_is_supplied() {
    let material = material();
    let server = json!({
        "publicKeyBase64": agreement_public_key_base64_url(&material),
        "deviceUuid": "dev-read",
    });
    let api = FakeE2eApi::default().with_user_pubkey(Ok(Some(server)));
    let mut storage = FakeKeyStorage::default();

    let options = FscpRetryOptions::default();
    let mut rng = SeededRng::new();
    let result = block_on(finalize_restored_material(
        &api,
        &mut storage,
        "owner-1",
        material,
        FscpServerBundle::Read,
        retry_context(&mut rng, &options),
    ))
    .expect("finalize");

    assert_eq!(result.status, FscpBootstrapStatus::Ready);
    let stored = result.material.as_ref().expect("material");
    assert_eq!(stored.device_uuid_from_server(), Some("dev-read"));
    assert_eq!(api.user_pubkey_calls(), 1);
}

#[test]
fn finalize_restored_surfaces_a_failed_read_as_an_error() {
    let api = FakeE2eApi::default().with_user_pubkey(Err(TransportError::status(503)));
    let mut storage = FakeKeyStorage::default();
    let options = FscpRetryOptions {
        attempts: 1,
        delays_ms: Vec::new(),
        jitter: false,
    };

    let mut rng = SeededRng::new();
    let error = block_on(finalize_restored_material(
        &api,
        &mut storage,
        "owner-1",
        material(),
        FscpServerBundle::Read,
        retry_context(&mut rng, &options),
    ))
    .expect_err("a failed read is not a soft outcome");

    assert!(matches!(
        error,
        FscpBootstrapError::Operation(FscpOperationError::Transport(TransportError::Status {
            status: 503
        }))
    ));
}

#[test]
fn publish_confirmed_reports_registration_pending_when_the_server_refuses() {
    let material = material();
    let local_key = agreement_public_key_base64_url(&material);
    let api = FakeE2eApi::default().with_put(Err(TransportError::Network));
    let mut storage = FakeKeyStorage::default();

    let result = block_on(publish_local_key_confirmed(
        &api,
        &mut storage,
        "owner-1",
        material,
    ))
    .expect("a soft publish failure is a result");

    assert_eq!(result.status, FscpBootstrapStatus::RegistrationPending);
    assert_eq!(
        result.pending_operation,
        Some(FscpPendingOperation::Publish)
    );
    assert_eq!(result.local_pub_key.as_deref(), Some(local_key.as_str()));
    assert_eq!(result.server_pub_key, None);
    assert_eq!(api.put_pubkey_calls(), 1);
    assert_eq!(api.user_pubkey_calls(), 0);
    assert_eq!(storage.writes(), 0);
}

#[test]
fn publish_confirmed_becomes_ready_and_persists_the_assigned_device_id() {
    let api = FakeE2eApi::default()
        .with_put(Ok(json!({ "deviceUuid": "dev-42" })))
        .with_user_pubkey(Ok(Some(json!({ "publicKeyBase64": "AAAA" }))));
    let mut storage = FakeKeyStorage::default();

    let result = block_on(publish_local_key_confirmed(
        &api,
        &mut storage,
        "owner-1",
        material(),
    ))
    .expect("published");

    assert_eq!(result.status, FscpBootstrapStatus::Ready);
    assert_eq!(result.server_pub_key.as_deref(), Some("AAAA"));
    let stored = result.material.as_ref().expect("material");
    assert_eq!(stored.device_uuid_from_server(), Some("dev-42"));
    assert_eq!(api.put_pubkey_calls(), 1);
    assert_eq!(api.user_pubkey_calls(), 1);
    assert_eq!(storage.writes(), 1);
}

#[test]
fn retry_publish_branch_and_confirmed_publish_agree_on_success() {
    let confirmed = {
        let api = FakeE2eApi::default()
            .with_put(Ok(json!({ "deviceUuid": "dev-7" })))
            .with_user_pubkey(Ok(Some(json!({ "publicKeyBase64": "AAAA" }))));
        let mut storage = FakeKeyStorage::default();
        block_on(publish_local_key_confirmed(
            &api,
            &mut storage,
            "owner-1",
            material(),
        ))
        .expect("confirmed")
    };
    let retried = {
        let api = FakeE2eApi::default()
            .with_put(Ok(json!({ "deviceUuid": "dev-7" })))
            .with_user_pubkey(Ok(Some(json!({ "publicKeyBase64": "AAAA" }))));
        let mut storage = FakeKeyStorage::default();
        block_on(retry_pending_fscp_operation(
            &api,
            &mut storage,
            "owner-1",
            material(),
            FscpPendingOperation::Publish,
        ))
        .expect("retried")
    };

    assert_eq!(confirmed.status, FscpBootstrapStatus::Ready);
    assert_eq!(snapshot(&confirmed), snapshot(&retried));
}

#[test]
fn retry_publish_branch_and_confirmed_publish_agree_on_a_soft_failure() {
    let confirmed = {
        let api = FakeE2eApi::default().with_put(Err(TransportError::Network));
        let mut storage = FakeKeyStorage::default();
        block_on(publish_local_key_confirmed(
            &api,
            &mut storage,
            "owner-1",
            material(),
        ))
        .expect("confirmed")
    };
    let retried = {
        let api = FakeE2eApi::default().with_put(Err(TransportError::Network));
        let mut storage = FakeKeyStorage::default();
        block_on(retry_pending_fscp_operation(
            &api,
            &mut storage,
            "owner-1",
            material(),
            FscpPendingOperation::Publish,
        ))
        .expect("retried")
    };

    assert_eq!(confirmed.status, FscpBootstrapStatus::RegistrationPending);
    assert_eq!(snapshot(&confirmed), snapshot(&retried));
}

#[test]
fn retry_sync_soft_failure_reports_registration_pending_with_the_server_key() {
    let material = material_without_device();
    let local_key = agreement_public_key_base64_url(&material);
    let api = FakeE2eApi::default()
        .with_user_pubkey_times(Ok(Some(json!({ "publicKeyBase64": &local_key }))), 2)
        .with_put(Err(TransportError::Network));
    let mut storage = FakeKeyStorage::default();

    let result = block_on(retry_pending_fscp_operation(
        &api,
        &mut storage,
        "owner-1",
        material,
        FscpPendingOperation::SyncDeviceUuid,
    ))
    .expect("a soft sync failure is a result");

    assert_eq!(result.status, FscpBootstrapStatus::RegistrationPending);
    assert_eq!(
        result.pending_operation,
        Some(FscpPendingOperation::SyncDeviceUuid)
    );
    assert_eq!(result.server_pub_key.as_deref(), Some(local_key.as_str()));
    assert_eq!(api.user_pubkey_calls(), 2, "sync read + server-key read");
    assert_eq!(api.put_pubkey_calls(), 1);
}

#[test]
fn retry_sync_success_becomes_ready_with_the_new_id() {
    let material = material_without_device();
    let local_key = agreement_public_key_base64_url(&material);
    let api = FakeE2eApi::default()
        .with_user_pubkey_times(Ok(Some(json!({ "publicKeyBase64": &local_key }))), 2)
        .with_put(Ok(json!({ "deviceUuid": "dev-9" })));
    let mut storage = FakeKeyStorage::default();

    let result = block_on(retry_pending_fscp_operation(
        &api,
        &mut storage,
        "owner-1",
        material,
        FscpPendingOperation::SyncDeviceUuid,
    ))
    .expect("retried");

    assert_eq!(result.status, FscpBootstrapStatus::Ready);
    assert_eq!(result.server_pub_key.as_deref(), Some(local_key.as_str()));
    let stored = result.material.as_ref().expect("material");
    assert_eq!(stored.device_uuid_from_server(), Some("dev-9"));
    assert_eq!(storage.writes(), 1, "sync persisted the new id");
    assert_eq!(api.put_pubkey_calls(), 1);
}

#[test]
fn restore_failure_result_maps_each_class_and_preserves_inputs() {
    let aead = FscpBootstrapError::<StorageError>::Operation(FscpOperationError::Backup(
        FscpBackupError::new(FscpBackupErrorKind::AeadAuthFailed, "tag mismatch"),
    ));
    let wrong = restore_failure_result(&aead, Some(material()), Some("srv".to_owned()));
    assert_eq!(wrong.status, FscpBootstrapStatus::WrongPassword);
    assert_eq!(
        wrong.failure,
        Some(FscpTransportFailureClass::WrongPassword)
    );
    assert_preserved(&wrong);

    let missing = FscpBootstrapError::<StorageError>::Operation(FscpOperationError::Transport(
        TransportError::status(404),
    ));
    let not_found = restore_failure_result(&missing, Some(material()), Some("srv".to_owned()));
    assert_eq!(not_found.status, FscpBootstrapStatus::BackupNotFound);
    assert_eq!(not_found.failure, Some(FscpTransportFailureClass::NotFound));
    assert_preserved(&not_found);

    let other = FscpBootstrapError::<StorageError>::Operation(FscpOperationError::Transport(
        TransportError::status(500),
    ));
    let transient = restore_failure_result(&other, Some(material()), Some("srv".to_owned()));
    assert_eq!(transient.status, FscpBootstrapStatus::TransientError);
    assert_eq!(
        transient.failure,
        Some(FscpTransportFailureClass::Transient)
    );
    assert_preserved(&transient);
}

/// Every `restore_failure_result` outcome clears `pending_operation` and `local_pub_key`, and
/// carries the passed material and server key through unchanged.
fn assert_preserved(result: &FscpBootstrapResult) {
    assert_eq!(result.pending_operation, None);
    assert_eq!(result.local_pub_key, None);
    assert_eq!(result.server_pub_key.as_deref(), Some("srv"));
    let kept = result.material.as_ref().expect("material carried through");
    assert_eq!(kept.device_uuid_from_server(), Some("old-dev"));
}

#[test]
fn typed_bootstrap_errors_classify_without_string_matching() {
    let malformed = FscpBootstrapError::<StorageError>::MalformedServerPublicKey(
        AgreementPublicKeyError::WrongLength,
    );
    assert_eq!(
        malformed.failure_class(),
        FscpTransportFailureClass::Permanent
    );
    assert!(!malformed.is_aead_auth_failed());

    let persist = FscpBootstrapError::<StorageError>::Storage(FscpKeyMaterialError::EmptyOwner);
    assert_eq!(
        persist.failure_class(),
        FscpTransportFailureClass::Permanent
    );

    let aead = FscpBootstrapError::<StorageError>::Operation(FscpOperationError::Backup(
        FscpBackupError::new(FscpBackupErrorKind::AeadAuthFailed, "tag"),
    ));
    assert!(aead.is_aead_auth_failed());
    assert_eq!(
        aead.failure_class(),
        FscpTransportFailureClass::WrongPassword
    );
}

#[test]
fn restore_refuses_a_backup_of_another_owner_before_decrypting() {
    let payload = material_backup(PASSWORD);
    let api = FakeE2eApi::default();
    let error = block_on(restore_from_password_backup(
        &api,
        "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
        PASSWORD,
        Some(&payload),
    ))
    .expect_err("foreign owner");
    match error {
        FscpOperationError::Backup(backup) => {
            assert_eq!(backup.kind(), FscpBackupErrorKind::Malformed);
        }
        other => panic!("expected a backup error, got {other:?}"),
    }
    assert_eq!(api.backup_calls(), 0);
}
