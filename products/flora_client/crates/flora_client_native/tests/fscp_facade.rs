//! Facade-level tests for [`NativeFscpFacade`] (`src/fscp.rs`).
//!
//! These are the native-adapter parity fixtures of `P7-1a`: every scenario runs the real
//! `flora-client-fscp` orchestration through the native composition (in-process profile store,
//! owner gate, OS clock, fail-closed entropy, blocking sleeper), with only the host transport
//! faked. Expected outcomes are the ones the TS `syncFscpOnLogin`/`resolveFscpMaterialOnDevice`
//! produce and the ones the pure-crate tests already pin, so a wiring mistake at the native seam
//! shows up here even though the orchestration itself is unchanged.
//!
//! Backups are real kernel payloads (`create_key_backup`) at the libsodium minimum cost, so the
//! restore branch exercises the actual Argon2id decrypt. `block_on` is the hand-written executor
//! used across the client crates; every fake future completes on its first poll.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::{
    E2eApi, FscpBackupSkipReason, FscpBootstrapStatus, FscpClientEpoch, FscpEpochOutcome,
    FscpLocalMaterial, FscpResolveOptions, FscpRetryOptions, FscpSyncOnLoginOptions,
    FscpTransportFailureClass, TransportError, agreement_public_key_base64_url,
    bootstrap_plaintext_from_local_material,
};
use flora_client_native::NativeFscpFacade;
use fscp_client::{
    CreateKeyBackupParams, KdfOverrides, create_initial_fscp_identity, create_key_backup,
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
// Fake host transport
// ---------------------------------------------------------------------------

type ValueResult = Result<Value, TransportError>;
type UserPubKeyResult = Result<Option<Value>, TransportError>;

/// The host half of [`E2eApi`]: scripted answers plus per-call counters.
#[derive(Default)]
struct FakeHostTransport {
    state: RefCell<Option<ValueResult>>,
    backup: RefCell<Option<ValueResult>>,
    bundles: RefCell<VecDeque<UserPubKeyResult>>,
    epoch: RefCell<Option<ValueResult>>,
    put_backup_calls: Cell<u32>,
    put_pubkey_calls: Cell<u32>,
}

impl FakeHostTransport {
    fn with_backup(self, result: ValueResult) -> Self {
        *self.backup.borrow_mut() = Some(result);
        self
    }

    fn with_bundle(self, result: UserPubKeyResult) -> Self {
        self.bundles.borrow_mut().push_back(result);
        self
    }

    fn with_epoch(self, result: ValueResult) -> Self {
        *self.epoch.borrow_mut() = Some(result);
        self
    }

    fn put_backup_calls(&self) -> u32 {
        self.put_backup_calls.get()
    }

    fn put_pubkey_calls(&self) -> u32 {
        self.put_pubkey_calls.get()
    }
}

impl E2eApi for FakeHostTransport {
    async fn get_e2e_state(&self) -> Result<Value, TransportError> {
        self.state.borrow().clone().unwrap_or_else(|| Ok(json!({})))
    }

    async fn get_key_backup(&self) -> Result<Value, TransportError> {
        self.backup
            .borrow()
            .clone()
            .unwrap_or_else(|| Ok(json!({ "version": 1 })))
    }

    async fn put_my_e2e_public_key(&self, _payload: &Value) -> Result<Value, TransportError> {
        self.put_pubkey_calls.set(self.put_pubkey_calls.get() + 1);
        Ok(json!({ "deviceUuid": "dev-1" }))
    }

    async fn put_key_backup(&self, _payload: &Value) -> Result<Value, TransportError> {
        self.put_backup_calls.set(self.put_backup_calls.get() + 1);
        Ok(json!({ "revision": 1 }))
    }

    async fn try_get_user_e2e_public_key(
        &self,
        _owner_norm: &str,
    ) -> Result<Option<Value>, TransportError> {
        self.bundles.borrow_mut().pop_front().unwrap_or(Ok(None))
    }

    async fn check_fscp_epoch(&self, _payload: &Value) -> Result<Value, TransportError> {
        self.epoch
            .borrow()
            .clone()
            .unwrap_or_else(|| Err(TransportError::Protocol))
    }
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

const PASSWORD: &str = "correct horse battery staple";
const OTHER_PASSWORD: &str = "an older password";
const USER_UUID: &str = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
const OTHER_USER_UUID: &str = "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb";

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

/// A genuine, self-consistent identity from a fixed seed.
fn identity(seed: u64) -> FscpLocalMaterial {
    let mut rng = DeterministicRng { state: seed };
    create_initial_fscp_identity(&mut rng).expect("create initial identity")
}

/// The same identity carrying a server-assigned device id.
fn identity_with_device(seed: u64, device_uuid: &str) -> FscpLocalMaterial {
    let base = identity(seed);
    FscpLocalMaterial::new(
        *base.agreement_private_key(),
        *base.signing_private_key(),
        Some(device_uuid.to_owned()),
    )
}

/// A server bundle publishing `material`'s agreement key and the given device id.
fn bundle(material: &FscpLocalMaterial, device_uuid: &str) -> Value {
    json!({
        "publicKeyBase64": agreement_public_key_base64_url(material),
        "deviceUuid": device_uuid,
    })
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

fn resolve_options(owner: &str) -> FscpResolveOptions<'_> {
    FscpResolveOptions {
        owner_user_uuid: owner,
        account_password: None,
        prefer_backup_over_local: false,
        force_restore_from_backup_on_login: false,
        deadline: None,
    }
}

fn sync_options(owner: &str) -> FscpSyncOnLoginOptions<'_> {
    FscpSyncOnLoginOptions {
        owner_user_uuid: owner,
        account_password: Some(PASSWORD),
        auto_publish_on_mismatch: true,
        prefer_backup_over_local: false,
        force_restore_from_backup_on_login: false,
        skip_key_backup_upload: false,
        authoritative_overwrite: true,
    }
}

// ---------------------------------------------------------------------------
// Resolve through the native composition
// ---------------------------------------------------------------------------

#[test]
fn a_matching_local_profile_becomes_ready_and_stays_stored() {
    let material = identity_with_device(1, "dev-1");
    let api = FakeHostTransport::default().with_bundle(Ok(Some(bundle(&material, "dev-1"))));
    let mut facade = NativeFscpFacade::new(api);

    block_on(facade.persist_local_material(USER_UUID, &material)).expect("seed store");

    let outcome = block_on(facade.resolve(resolve_options(USER_UUID))).expect("resolve");

    assert_eq!(outcome.bootstrap.status, FscpBootstrapStatus::Ready);
    let stored = facade
        .storage()
        .summary(USER_UUID)
        .expect("summary")
        .expect("the native store still holds the profile");
    assert_eq!(stored.device_uuid_from_server.as_deref(), Some("dev-1"));
    assert!(!stored.has_device_pair, "the legacy pair is shared");
    assert!(block_on(facade.has_local_material(USER_UUID)).expect("presence"));
    assert_eq!(
        facade.api().put_pubkey_calls(),
        0,
        "a matching key is not republished"
    );
}

#[test]
fn a_forced_restore_adopts_the_backup_and_persists_it() {
    let restored = identity(7);
    let api = FakeHostTransport::default()
        .with_backup(Ok(material_backup(&restored, PASSWORD, 1)))
        .with_bundle(Ok(Some(bundle(&restored, "dev-9"))));
    let mut facade = NativeFscpFacade::new(api);

    let mut options = resolve_options(USER_UUID);
    options.account_password = Some(PASSWORD);
    options.force_restore_from_backup_on_login = true;
    let outcome = block_on(facade.resolve(options)).expect("resolve");

    assert_eq!(outcome.bootstrap.status, FscpBootstrapStatus::Ready);
    let material = block_on(facade.load_local_material(USER_UUID))
        .expect("load")
        .expect("restored material persisted");
    assert_eq!(
        material.agreement_private_key(),
        restored.agreement_private_key()
    );
    assert_eq!(material.device_uuid_from_server(), Some("dev-9"));
    assert_eq!(
        facade
            .storage()
            .summary(USER_UUID)
            .expect("summary")
            .expect("summary present")
            .device_uuid_from_server
            .as_deref(),
        Some("dev-9")
    );
}

#[test]
fn a_wrong_password_reports_wrong_password_and_leaves_the_store_empty() {
    let api = FakeHostTransport::default().with_backup(Ok(material_backup(
        &identity(7),
        OTHER_PASSWORD,
        1,
    )));
    let mut facade = NativeFscpFacade::new(api);

    let mut options = resolve_options(USER_UUID);
    options.account_password = Some(PASSWORD);
    options.force_restore_from_backup_on_login = true;
    let outcome = block_on(facade.resolve(options)).expect("a wrong password is a soft outcome");

    assert_eq!(outcome.bootstrap.status, FscpBootstrapStatus::WrongPassword);
    assert_eq!(
        outcome.bootstrap.failure,
        Some(FscpTransportFailureClass::WrongPassword)
    );
    assert!(
        facade.storage().owners().expect("owners").is_empty(),
        "nothing was written"
    );
    assert!(
        !block_on(facade.has_local_material(USER_UUID)).expect("presence"),
        "no material exists after a failed restore"
    );
}

#[test]
fn a_single_attempt_transient_failure_is_reported_without_a_retry() {
    let material = identity_with_device(1, "dev-1");
    let api = FakeHostTransport::default().with_bundle(Err(TransportError::Network));
    let mut facade = NativeFscpFacade::with_retry_policy(
        api,
        FscpRetryOptions {
            attempts: 1,
            delays_ms: Vec::new(),
            jitter: false,
        },
    );
    block_on(facade.persist_local_material(USER_UUID, &material)).expect("seed store");

    let outcome = block_on(facade.resolve(resolve_options(USER_UUID))).expect("soft outcome");

    assert_eq!(
        outcome.bootstrap.status,
        FscpBootstrapStatus::TransientError
    );
    assert_eq!(
        outcome.bootstrap.failure,
        Some(FscpTransportFailureClass::Transient)
    );
    assert!(
        block_on(facade.has_local_material(USER_UUID)).expect("presence"),
        "a transient read never drops local material"
    );
}

// ---------------------------------------------------------------------------
// Login sync through the native composition
// ---------------------------------------------------------------------------

#[test]
fn sync_on_login_uploads_a_missing_backup() {
    let material = identity_with_device(1, "dev-1");
    let api = FakeHostTransport::default()
        .with_backup(Err(TransportError::status(404)))
        .with_bundle(Ok(Some(bundle(&material, "dev-1"))))
        .with_bundle(Ok(Some(bundle(&material, "dev-1"))));
    let mut facade = NativeFscpFacade::new(api);
    block_on(facade.persist_local_material(USER_UUID, &material)).expect("seed store");

    let result = block_on(facade.sync_on_login(sync_options(USER_UUID))).expect("sync");

    assert_eq!(result.bootstrap.status, FscpBootstrapStatus::Ready);
    assert!(result.backup_uploaded);
    assert_eq!(result.backup_skipped_reason, None);
    assert_eq!(facade.api().put_backup_calls(), 1, "one backup write");
    assert_eq!(
        facade.api().put_pubkey_calls(),
        0,
        "the key already matched"
    );
}

#[test]
fn sync_on_login_skips_a_healthy_backup() {
    let material = identity_with_device(1, "dev-1");
    let api = FakeHostTransport::default()
        .with_backup(Ok(material_backup(&material, PASSWORD, 4)))
        .with_bundle(Ok(Some(bundle(&material, "dev-1"))));
    let mut facade = NativeFscpFacade::new(api);
    block_on(facade.persist_local_material(USER_UUID, &material)).expect("seed store");

    let result = block_on(facade.sync_on_login(sync_options(USER_UUID))).expect("sync");

    assert_eq!(
        result.backup_skipped_reason,
        Some(FscpBackupSkipReason::Unchanged)
    );
    assert!(!result.backup_uploaded);
    assert_eq!(
        facade.api().put_backup_calls(),
        0,
        "a healthy backup is kept"
    );
}

#[test]
fn sync_on_login_without_a_password_reports_no_password() {
    let material = identity_with_device(1, "dev-1");
    let api = FakeHostTransport::default().with_bundle(Ok(Some(bundle(&material, "dev-1"))));
    let mut facade = NativeFscpFacade::new(api);
    block_on(facade.persist_local_material(USER_UUID, &material)).expect("seed store");

    let mut options = sync_options(USER_UUID);
    options.account_password = None;
    let result = block_on(facade.sync_on_login(options)).expect("sync");

    assert_eq!(result.bootstrap.status, FscpBootstrapStatus::Ready);
    assert_eq!(
        result.backup_skipped_reason,
        Some(FscpBackupSkipReason::NoPassword)
    );
    assert_eq!(facade.api().put_backup_calls(), 0, "no password, no upload");
}

// ---------------------------------------------------------------------------
// Epoch check and lifecycle
// ---------------------------------------------------------------------------

#[test]
fn the_epoch_check_surfaces_re_unlock_required() {
    let api = FakeHostTransport::default().with_epoch(Ok(json!({
        "currentEpoch": 3,
        "currentSequence": 9,
        "reUnlockRequired": true,
    })));
    let facade = NativeFscpFacade::new(api);

    let outcome = block_on(facade.check_epoch(FscpClientEpoch {
        epoch: 1,
        sequence: 4,
    }))
    .expect("epoch check");

    assert_eq!(
        outcome,
        FscpEpochOutcome::ReUnlockRequired {
            current_epoch: 3,
            current_sequence: 9,
        }
    );
}

#[test]
fn clearing_material_removes_the_profile_and_its_summary() {
    let first = identity_with_device(1, "dev-1");
    let second = identity_with_device(2, "dev-2");
    let mut facade = NativeFscpFacade::new(FakeHostTransport::default());
    block_on(facade.persist_local_material(USER_UUID, &first)).expect("seed first");
    block_on(facade.persist_local_material(OTHER_USER_UUID, &second)).expect("seed second");

    assert_eq!(
        facade.storage().owners().expect("owners"),
        [USER_UUID.to_owned(), OTHER_USER_UUID.to_owned()]
    );

    block_on(facade.clear_local_material(USER_UUID)).expect("clear one");
    assert_eq!(
        facade.storage().owners().expect("owners"),
        [OTHER_USER_UUID.to_owned()]
    );
    assert!(
        facade
            .storage()
            .summary(USER_UUID)
            .expect("summary")
            .is_none()
    );

    block_on(facade.clear_all_local_material()).expect("clear all");
    assert!(facade.storage().owners().expect("owners").is_empty());
    assert!(
        !block_on(facade.has_local_material(OTHER_USER_UUID)).expect("presence"),
        "no profile survives the clear"
    );
}
