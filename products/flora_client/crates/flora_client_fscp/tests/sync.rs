//! Deterministic tests for the login-sync server backup (`src/sync.rs`).
//!
//! Server calls go through a scriptable [`E2eApi`] fake with per-call counters and a captured `PUT`
//! body; timers through a no-op sleeper. The ensure never touches local storage, so there is no
//! store fake here. `block_on` is the hand-written executor used across this crate's tests; every
//! fake future completes on its first poll, so each run is deterministic.
//!
//! Backups are real kernel payloads (`create_key_backup`) built from a deterministic `SecureRandom`
//! at the libsodium minimum cost, so the healthy/unreadable/kdf branches exercise the actual
//! Argon2id-internal decrypt (through `classify_key_backup`) rather than a mock.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::{
    Clock, E2eApi, FscpBackupSkipReason, FscpDeadline, FscpE2eState, FscpEnsureError,
    FscpEnsureOptions, FscpEnsureOutcome, FscpEnsurePorts, FscpKnownBackup, FscpLocalMaterial,
    FscpRetryOptions, Rng, Sleeper, TransportError, agreement_public_key_base64_url,
    bootstrap_plaintext_from_local_material, create_fscp_deadline, ensure_key_backup_on_server,
};
use fscp_client::{
    CreateKeyBackupParams, FscpBackupState, KdfOverrides, create_initial_fscp_identity,
    create_key_backup,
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

/// A server fake: scripted outcomes that *repeat* (so a retried read sees the same answer on every
/// attempt), a per-call counter and the captured `PUT key-backup` body.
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
    user_pubkey_plan: RefCell<VecDeque<UserPubKeyResult>>,
    last_put_backup_body: RefCell<Option<Value>>,
}

impl FakeE2eApi {
    fn with_state(self, value: Value) -> Self {
        *self.state.borrow_mut() = Some(Ok(value));
        self
    }

    fn with_backup(self, result: ValueResult) -> Self {
        *self.backup.borrow_mut() = Some(result);
        self
    }

    fn with_put_backup(self, result: ValueResult) -> Self {
        *self.put_backup.borrow_mut() = Some(result);
        self
    }

    fn with_bundle(self, result: UserPubKeyResult) -> Self {
        self.user_pubkey_plan.borrow_mut().push_back(result);
        self
    }

    fn put_backup_calls(&self) -> u32 {
        self.put_backup_calls.get()
    }

    fn last_put_backup_body(&self) -> Value {
        self.last_put_backup_body
            .borrow()
            .clone()
            .expect("a PUT body was captured")
    }

    fn calls(&self) -> u32 {
        self.state_calls.get()
            + self.backup_calls.get()
            + self.put_pubkey_calls.get()
            + self.user_pubkey_calls.get()
            + self.put_backup_calls.get()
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
        self.put_pubkey
            .borrow()
            .clone()
            .unwrap_or_else(|| Ok(json!({ "deviceUuid": "dev-1" })))
    }

    async fn put_key_backup(&self, payload: &Value) -> Result<Value, TransportError> {
        self.put_backup_calls.set(self.put_backup_calls.get() + 1);
        *self.last_put_backup_body.borrow_mut() = Some(payload.clone());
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
// Clock, sleeper, RNG
// ---------------------------------------------------------------------------

/// A frozen wall clock, so the deadline never expires mid-test.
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

/// Counts draws from the injected RNG: entropy (jitter, UUID, backup build) must come from the port.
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

/// A structurally intact payload whose KDF salt will not decode, so Argon2id cannot run:
/// `classify_key_backup` reports `kdf_failed` without spending memory.
fn kdf_failing_backup(revision: u64) -> Value {
    json!({
        "version": 1,
        "backupRevision": revision,
        "backupKeyId": "bk",
        "userUuid": USER_UUID,
        "primaryKeyEpochId": "epoch",
        "epochSetRevision": 1,
        "epochSetHashBase64Url": "AAAA",
        "kdf": {
            "name": "argon2id",
            "memoryKiB": 8,
            "iterations": 1,
            "parallelism": 1,
            "saltBase64Url": "!!!not-base64url!!!",
        },
        "aead": { "name": "xchacha20-poly1305", "nonceBase64Url": "AAAA" },
        "ciphertextBase64Url": "AAAA",
    })
}

fn bundle(material: &FscpLocalMaterial) -> Value {
    json!({ "publicKeyBase64": agreement_public_key_base64_url(material), "deviceUuid": "dev-1" })
}

fn normalised(owner: &str) -> String {
    owner.trim().to_lowercase()
}

fn options<'a>(
    material: &'a FscpLocalMaterial,
    password: &'a str,
    authoritative: bool,
) -> FscpEnsureOptions<'a> {
    FscpEnsureOptions {
        owner_user_uuid: USER_UUID,
        account_password: password,
        material,
        authoritative_overwrite: authoritative,
        known_e2e_state: None,
        known_backup: None,
    }
}

type EnsureResult = Result<FscpEnsureOutcome, FscpEnsureError>;

/// Run one ensure against the standard fakes.
fn ensure<'a>(
    api: &'a FakeE2eApi,
    rng: &'a mut CountingRng,
    clock: &'a FakeClock,
    opts: FscpEnsureOptions<'a>,
) -> EnsureResult {
    let retry_options = FscpRetryOptions::default();
    let deadline: FscpDeadline<'_> = create_fscp_deadline(clock);
    block_on(ensure_key_backup_on_server(
        FscpEnsurePorts {
            api,
            sleeper: &NOOP_SLEEPER,
            rng,
            retry_options: &retry_options,
            observer: &NOOP_OBSERVER,
        },
        opts,
        deadline,
    ))
}

fn assert_uuid_v4(value: &str) {
    assert_eq!(value.len(), 36, "uuid must be 36 characters: {value}");
    for (index, byte) in value.as_bytes().iter().enumerate() {
        match index {
            8 | 13 | 18 | 23 => assert_eq!(*byte, b'-', "hyphen at {index}: {value}"),
            14 => assert_eq!(*byte, b'4', "version nibble at {index}: {value}"),
            19 => assert!(
                matches!(*byte, b'8' | b'9' | b'a' | b'b'),
                "variant nibble at {index}: {value}"
            ),
            _ => assert!(
                byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase(),
                "lowercase hex at {index}: {value}"
            ),
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn an_empty_owner_or_blank_password_skips_without_any_read() {
    let api = FakeE2eApi::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let mut blank_owner = options(&material, PASSWORD, true);
    blank_owner.owner_user_uuid = "   ";
    let outcome = ensure(&api, &mut rng, &clock, blank_owner).expect("soft skip");
    assert_eq!(
        outcome,
        FscpEnsureOutcome::Skipped(FscpBackupSkipReason::NoPassword)
    );

    let mut blank_password = options(&material, "   ", true);
    blank_password.account_password = "   ";
    let outcome = ensure(&api, &mut rng, &clock, blank_password).expect("soft skip");
    assert_eq!(
        outcome,
        FscpEnsureOutcome::Skipped(FscpBackupSkipReason::NoPassword)
    );

    assert_eq!(api.calls(), 0, "the guard reads nothing");
}

#[test]
fn a_locked_account_skips_before_the_backup_read() {
    let api = FakeE2eApi::default().with_state(json!({ "state": "locked" }));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let outcome =
        ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true)).expect("soft skip");

    assert_eq!(
        outcome,
        FscpEnsureOutcome::Skipped(FscpBackupSkipReason::LockedOrFrozen)
    );
    assert_eq!(api.backup_calls.get(), 0, "no backup read");
    assert_eq!(api.put_backup_calls(), 0, "no PUT");
}

#[test]
fn a_frozen_account_skips() {
    let api = FakeE2eApi::default().with_state(json!({ "state": "active", "freeze": true }));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let outcome =
        ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true)).expect("soft skip");

    assert_eq!(
        outcome,
        FscpEnsureOutcome::Skipped(FscpBackupSkipReason::LockedOrFrozen)
    );
    assert_eq!(api.put_backup_calls(), 0, "no PUT");
}

#[test]
fn a_healthy_backup_is_unchanged_and_writes_nothing() {
    let api = FakeE2eApi::default().with_backup(Ok(material_backup(&identity(1), PASSWORD, 4)));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let outcome =
        ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true)).expect("soft skip");

    assert_eq!(
        outcome,
        FscpEnsureOutcome::Skipped(FscpBackupSkipReason::Unchanged)
    );
    assert_eq!(api.put_backup_calls(), 0, "no PUT");
    assert_eq!(api.user_pubkey_calls.get(), 0, "no server key read");
}

#[test]
fn a_known_healthy_backup_is_not_reclassified() {
    // A deliberately garbage payload: had the ensure re-classified it, it would be `malformed`, not
    // `unchanged`. The `Classified` state must be trusted as-is.
    let api = FakeE2eApi::default();
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);
    let known = FscpKnownBackup::Classified {
        raw: json!({ "not": "a backup" }),
        state: FscpBackupState::Healthy,
    };
    let mut opts = options(&material, PASSWORD, true);
    opts.known_backup = Some(&known);

    let outcome = ensure(&api, &mut rng, &clock, opts).expect("soft skip");

    assert_eq!(
        outcome,
        FscpEnsureOutcome::Skipped(FscpBackupSkipReason::Unchanged)
    );
    assert_eq!(api.backup_calls.get(), 0, "the known read is reused");
    assert_eq!(api.put_backup_calls(), 0, "no PUT");
}

#[test]
fn a_kdf_failure_is_skipped_before_the_authority_check() {
    let api = FakeE2eApi::default().with_backup(Ok(kdf_failing_backup(4)));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let outcome =
        ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true)).expect("soft skip");

    assert_eq!(
        outcome,
        FscpEnsureOutcome::Skipped(FscpBackupSkipReason::KdfFailed)
    );
    assert_eq!(api.user_pubkey_calls.get(), 0, "decided before the read");
    assert_eq!(api.put_backup_calls(), 0, "no PUT");
}

#[test]
fn a_malformed_backup_is_never_overwritten() {
    let api = FakeE2eApi::default().with_backup(Ok(json!({ "backupRevision": 3 })));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let outcome =
        ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true)).expect("soft skip");

    assert_eq!(
        outcome,
        FscpEnsureOutcome::Skipped(FscpBackupSkipReason::Malformed)
    );
    assert_eq!(api.user_pubkey_calls.get(), 0, "decided before the read");
    assert_eq!(api.put_backup_calls(), 0, "no PUT");
}

#[test]
fn an_unreadable_backup_without_authority_is_not_authenticated() {
    let api =
        FakeE2eApi::default().with_backup(Ok(material_backup(&identity(1), OTHER_PASSWORD, 1)));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let outcome =
        ensure(&api, &mut rng, &clock, options(&material, PASSWORD, false)).expect("soft skip");

    assert_eq!(
        outcome,
        FscpEnsureOutcome::Skipped(FscpBackupSkipReason::NotAuthenticated)
    );
    assert_eq!(api.user_pubkey_calls.get(), 0, "refused before the read");
    assert_eq!(api.put_backup_calls(), 0, "no PUT");
}

#[test]
fn a_missing_backup_is_created_once_at_revision_one() {
    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::Status { status: 404 }))
        .with_bundle(Ok(Some(bundle(&identity(1)))));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let outcome =
        ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true)).expect("upload");

    assert_eq!(outcome, FscpEnsureOutcome::Uploaded);
    assert_eq!(api.put_backup_calls(), 1, "exactly one write attempt");
    let body = api.last_put_backup_body();
    assert_eq!(body["keyBackup"]["backupRevision"], json!(1));
    assert_eq!(body["keyBackup"]["epochSetRevision"], json!(1));
    assert_eq!(body["keyBackup"]["userUuid"], json!(normalised(USER_UUID)));
    // The epoch identity list mirrors the uploaded plaintext.
    let keys = body["epochIdentityPublicKeys"]
        .as_array()
        .expect("epoch identity array");
    assert_eq!(keys.len(), 1);
    assert!(keys[0]["keyEpochId"].is_string());
    assert!(keys[0]["epochAccountIdentityPublicKeyBase64Url"].is_string());
}

#[test]
fn an_unreadable_backup_is_healed_at_the_next_revision() {
    let api = FakeE2eApi::default()
        .with_backup(Ok(material_backup(&identity(1), OTHER_PASSWORD, 7)))
        .with_bundle(Ok(Some(bundle(&identity(1)))));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let outcome =
        ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true)).expect("upload");

    assert_eq!(outcome, FscpEnsureOutcome::Uploaded);
    assert_eq!(api.put_backup_calls(), 1);
    let body = api.last_put_backup_body();
    assert_eq!(body["keyBackup"]["backupRevision"], json!(8));
}

#[test]
fn a_known_unreadable_backup_is_healed_without_reclassification() {
    // The garbage payload would classify as `malformed`; trusting the `Classified` state heals it
    // instead, and the revision is read from the raw payload.
    let api = FakeE2eApi::default().with_bundle(Ok(Some(bundle(&identity(1)))));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);
    let known = FscpKnownBackup::Classified {
        raw: json!({ "backupRevision": 5 }),
        state: FscpBackupState::Unreadable,
    };
    let mut opts = options(&material, PASSWORD, true);
    opts.known_backup = Some(&known);

    let outcome = ensure(&api, &mut rng, &clock, opts).expect("upload");

    assert_eq!(outcome, FscpEnsureOutcome::Uploaded);
    assert_eq!(api.backup_calls.get(), 0, "the known read is reused");
    assert_eq!(api.put_backup_calls(), 1);
    assert_eq!(
        api.last_put_backup_body()["keyBackup"]["backupRevision"],
        json!(6)
    );
}

#[test]
fn a_missing_server_key_is_published_then_uploaded() {
    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::Status { status: 404 }))
        .with_bundle(Ok(None))
        .with_bundle(Ok(Some(bundle(&identity(1)))));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let outcome =
        ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true)).expect("upload");

    assert_eq!(outcome, FscpEnsureOutcome::Uploaded);
    assert_eq!(api.put_pubkey_calls.get(), 1, "publish once");
    assert_eq!(api.user_pubkey_calls.get(), 2, "read, publish, re-read");
    assert_eq!(api.put_backup_calls(), 1);
}

#[test]
fn a_server_key_still_missing_after_publishing_is_a_pubkey_mismatch() {
    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::Status { status: 404 }))
        .with_bundle(Ok(None))
        .with_bundle(Ok(None));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let outcome =
        ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true)).expect("soft skip");

    assert_eq!(
        outcome,
        FscpEnsureOutcome::Skipped(FscpBackupSkipReason::PubkeyMismatch)
    );
    assert_eq!(api.put_pubkey_calls.get(), 1);
    assert_eq!(api.put_backup_calls(), 0, "no PUT");
}

#[test]
fn a_server_key_disagreement_is_a_pubkey_mismatch() {
    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::Status { status: 404 }))
        .with_bundle(Ok(Some(bundle(&identity(2)))));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let outcome =
        ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true)).expect("soft skip");

    assert_eq!(
        outcome,
        FscpEnsureOutcome::Skipped(FscpBackupSkipReason::PubkeyMismatch)
    );
    assert_eq!(api.put_backup_calls(), 0, "no PUT");
}

#[test]
fn an_undecodable_server_key_is_a_hard_error() {
    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::Status { status: 404 }))
        .with_bundle(Ok(Some(json!({ "publicKeyBase64": "!!!" }))));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let error = ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true))
        .expect_err("a malformed server key is a throw");

    assert!(
        matches!(error, FscpEnsureError::MalformedServerPublicKey(_)),
        "typed as a malformed server key: {error:?}"
    );
    assert_eq!(api.put_backup_calls(), 0, "no PUT");
}

#[test]
fn a_failing_local_self_check_refuses_the_upload() {
    // The agreement key matches the server, so the mismatch guard passes; the corrupted signing
    // secret is what the self-check rejects.
    let base = identity(1);
    let mut signing = *base.signing_private_key();
    signing[0] ^= 0x01;
    let material = FscpLocalMaterial::new(*base.agreement_private_key(), signing, None);

    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::Status { status: 404 }))
        .with_bundle(Ok(Some(bundle(&base))));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();

    let outcome =
        ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true)).expect("soft skip");

    assert_eq!(
        outcome,
        FscpEnsureOutcome::Skipped(FscpBackupSkipReason::SelfCheckFailed)
    );
    assert_eq!(api.put_backup_calls(), 0, "no PUT");
}

#[test]
fn a_conflict_on_put_is_reported_as_a_skip() {
    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::Status { status: 404 }))
        .with_bundle(Ok(Some(bundle(&identity(1)))))
        .with_put_backup(Err(TransportError::Status { status: 409 }));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let outcome =
        ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true)).expect("soft skip");

    assert_eq!(
        outcome,
        FscpEnsureOutcome::Skipped(FscpBackupSkipReason::Conflict)
    );
    assert_eq!(api.put_backup_calls(), 1, "exactly one write attempt");
}

#[test]
fn a_non_conflict_put_failure_is_an_error() {
    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::Status { status: 404 }))
        .with_bundle(Ok(Some(bundle(&identity(1)))))
        .with_put_backup(Err(TransportError::Status { status: 500 }));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let error = ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true))
        .expect_err("a non-409 PUT failure is a throw");

    assert!(
        matches!(error, FscpEnsureError::Operation(_)),
        "a transport failure surfaces as an operation error: {error:?}"
    );
    assert_eq!(api.put_backup_calls(), 1, "the write is not retried");
}

#[test]
fn a_transient_backup_read_retries_then_errors() {
    let api = FakeE2eApi::default().with_backup(Err(TransportError::Network));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let error = ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true))
        .expect_err("an exhausted retried read is a throw");

    assert!(
        matches!(error, FscpEnsureError::Operation(_)),
        "a read failure surfaces as an operation error: {error:?}"
    );
    assert_eq!(
        api.backup_calls.get(),
        FscpRetryOptions::default().attempts,
        "the read is retried to the attempt cap"
    );
    assert_eq!(api.put_backup_calls(), 0, "no PUT");
}

#[test]
fn known_reads_are_reused_instead_of_refetched() {
    // The resolve already read the state and the backup; the ensure must not pay for either again.
    let api = FakeE2eApi::default().with_bundle(Ok(Some(bundle(&identity(1)))));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);
    let known_state = FscpE2eState {
        state: "active".to_owned(),
        freeze: false,
    };
    let known_backup = FscpKnownBackup::Classified {
        raw: json!({ "backupRevision": 2 }),
        state: FscpBackupState::Unreadable,
    };
    let mut opts = options(&material, PASSWORD, true);
    opts.known_e2e_state = Some(&known_state);
    opts.known_backup = Some(&known_backup);

    let outcome = ensure(&api, &mut rng, &clock, opts).expect("upload");

    assert_eq!(outcome, FscpEnsureOutcome::Uploaded);
    assert_eq!(api.state_calls.get(), 0, "the known state is reused");
    assert_eq!(api.backup_calls.get(), 0, "the known backup is reused");
    assert_eq!(
        api.user_pubkey_calls.get(),
        1,
        "the server key is still confirmed"
    );
    assert_eq!(api.put_backup_calls(), 1);
    assert_eq!(
        api.last_put_backup_body()["keyBackup"]["backupRevision"],
        json!(3)
    );
}

#[test]
fn the_uploaded_backup_key_id_is_a_lowercase_uuid_v4() {
    let api = FakeE2eApi::default()
        .with_backup(Err(TransportError::Status { status: 404 }))
        .with_bundle(Ok(Some(bundle(&identity(1)))));
    let clock = FakeClock::default();
    let mut rng = CountingRng::new();
    let material = identity(1);

    let outcome =
        ensure(&api, &mut rng, &clock, options(&material, PASSWORD, true)).expect("upload");

    assert_eq!(outcome, FscpEnsureOutcome::Uploaded);
    let body = api.last_put_backup_body();
    let key_id = body["keyBackup"]["backupKeyId"]
        .as_str()
        .expect("backupKeyId is a string");
    assert_uuid_v4(key_id);
    assert!(
        rng.draws > 0,
        "the UUID and backup build drew from the port"
    );
}
