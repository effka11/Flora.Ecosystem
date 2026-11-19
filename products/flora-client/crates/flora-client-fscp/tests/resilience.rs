//! Deterministic tests for the FSCP transport ports and the resilience layer.
//!
//! Every side effect is a fake implementation of an injected port: time comes from a stepping
//! `Clock`, randomness from a `CountingRng`, timers from a `FakeSleeper` that completes at once,
//! the server from a scripted `FakeE2eApi`. `block_on` is a hand-written executor (no async
//! runtime) that parks on `Pending`; every fake future completes on its first poll, so the run is
//! fully deterministic.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::future::{Future, pending};
use std::pin::pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use fscp_client::{
    FscpBackupError, FscpBackupErrorKind, FscpProfileRecord, FscpTransportFailureClass,
};
use serde_json::{Value, json};

use flora_client_fscp::{
    Argon2idParams, Clock, E2eApi, FscpDeadline, FscpOperationError, FscpRetryOptions, Kdf,
    KeyStorage, RetryAttemptObserver, Rng, Sleeper, TransportError, classify_transport_failure,
    create_fscp_deadline, with_fscp_retry,
};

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
// Port fakes
// ---------------------------------------------------------------------------

/// Shared call counter, so a test can prove a port was actually consulted.
#[derive(Clone, Default)]
struct Counter(Rc<Cell<u32>>);

impl Counter {
    fn get(&self) -> u32 {
        self.0.get()
    }

    fn bump(&self) {
        self.0.set(self.0.get() + 1);
    }
}

#[derive(Default)]
struct FakeClock {
    now: Cell<u64>,
}

impl FakeClock {
    fn set(&self, now_ms: u64) {
        self.now.set(now_ms);
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.now.get()
    }
}

/// Deterministic RNG that also counts how often the jitter path consulted it.
struct CountingRng {
    state: u64,
    calls: Counter,
}

impl CountingRng {
    fn new() -> Self {
        Self {
            state: 0x9E37_79B9_7F4A_7C15,
            calls: Counter::default(),
        }
    }
}

impl Rng for CountingRng {
    fn next_u64(&mut self) -> u64 {
        self.calls.bump();
        self.state = self
            .state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.state
    }
}

#[derive(Default)]
struct FakeSleeper {
    sleeps: Rc<RefCell<Vec<u64>>>,
}

impl Sleeper for FakeSleeper {
    async fn sleep(&self, duration_ms: u64) {
        self.sleeps.borrow_mut().push(duration_ms);
    }
}

#[derive(Default)]
struct FakeE2eApi {
    state_calls: Counter,
    backup_calls: Counter,
    put_pubkey_calls: Counter,
    put_backup_calls: Counter,
    user_pubkey_calls: Counter,
    /// Scripted outcomes for `get_key_backup`, consumed one per call; defaults to success.
    backup_plan: RefCell<VecDeque<Result<Value, TransportError>>>,
}

impl E2eApi for FakeE2eApi {
    async fn get_e2e_state(&self) -> Result<Value, TransportError> {
        self.state_calls.bump();
        Ok(json!({ "state": "ready" }))
    }

    async fn get_key_backup(&self) -> Result<Value, TransportError> {
        self.backup_calls.bump();
        match self.backup_plan.borrow_mut().pop_front() {
            Some(result) => result,
            None => Ok(json!({ "version": 1 })),
        }
    }

    async fn put_my_e2e_public_key(&self, _payload: &Value) -> Result<Value, TransportError> {
        self.put_pubkey_calls.bump();
        Ok(json!({ "deviceUuid": "dev-1" }))
    }

    async fn put_key_backup(&self, _payload: &Value) -> Result<Value, TransportError> {
        self.put_backup_calls.bump();
        Ok(json!({ "revision": 2 }))
    }

    async fn try_get_user_e2e_public_key(
        &self,
        _owner_norm: &str,
    ) -> Result<Option<Value>, TransportError> {
        self.user_pubkey_calls.bump();
        Ok(Some(json!({ "publicKeyBase64": "AAAA" })))
    }
}

#[derive(Default)]
struct FakeKdf {
    calls: Counter,
    fail: Cell<bool>,
}

impl Kdf for FakeKdf {
    async fn derive_argon2id(&self, params: &Argon2idParams) -> Result<Vec<u8>, FscpBackupError> {
        self.calls.bump();
        if self.fail.get() {
            return Err(FscpBackupError::new(
                FscpBackupErrorKind::KdfFailed,
                "argon2id unavailable",
            ));
        }
        Ok(vec![0xAB; params.output_length])
    }
}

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
    reads: Counter,
    writes: Counter,
}

impl KeyStorage for FakeKeyStorage {
    type Error = StorageError;

    async fn get_profile(
        &self,
        owner_norm: &str,
    ) -> Result<Option<FscpProfileRecord>, Self::Error> {
        self.reads.bump();
        Ok(self.profiles.borrow().get(owner_norm).cloned())
    }

    async fn set_profile(
        &mut self,
        owner_norm: &str,
        record: &FscpProfileRecord,
    ) -> Result<(), Self::Error> {
        self.writes.bump();
        self.profiles
            .borrow_mut()
            .insert(owner_norm.to_owned(), record.clone());
        Ok(())
    }

    async fn clear_profile(&mut self, owner_norm: &str) -> Result<(), Self::Error> {
        self.writes.bump();
        self.profiles.borrow_mut().remove(owner_norm);
        Ok(())
    }

    async fn clear_all_profiles(&mut self) -> Result<(), Self::Error> {
        self.writes.bump();
        self.profiles.borrow_mut().clear();
        Ok(())
    }
}

#[derive(Default)]
struct RecordingObserver {
    started: RefCell<Vec<u32>>,
    failed: RefCell<Vec<(u32, FscpTransportFailureClass)>>,
}

impl RetryAttemptObserver for RecordingObserver {
    fn on_attempt_started(&self, attempt: u32) {
        self.started.borrow_mut().push(attempt);
    }

    fn on_attempt_failed(&self, attempt: u32, failure: FscpTransportFailureClass) {
        self.failed.borrow_mut().push((attempt, failure));
    }
}

// ---------------------------------------------------------------------------
// Retry behaviour
// ---------------------------------------------------------------------------

#[test]
fn retry_succeeds_on_the_second_attempt_after_a_transient_failure() {
    let api = FakeE2eApi::default();
    api.backup_plan
        .borrow_mut()
        .push_back(Err(TransportError::Network));
    api.backup_plan
        .borrow_mut()
        .push_back(Ok(json!({ "version": 7 })));

    let sleeper = FakeSleeper::default();
    let mut rng = CountingRng::new();
    let clock = FakeClock::default();
    let deadline = create_fscp_deadline(&clock);
    let observer = RecordingObserver::default();

    let result = block_on(with_fscp_retry(
        || async { api.get_key_backup().await.map_err(FscpOperationError::from) },
        &sleeper,
        &mut rng,
        Some(&deadline),
        &FscpRetryOptions::default(),
        &observer,
    ));

    assert_eq!(result, Ok(json!({ "version": 7 })));
    assert_eq!(api.backup_calls.get(), 2, "two attempts hit the server");
    assert_eq!(*observer.started.borrow(), vec![1, 2]);
    assert_eq!(
        *observer.failed.borrow(),
        vec![(1, FscpTransportFailureClass::Transient)]
    );
    assert_eq!(
        sleeper.sleeps.borrow().len(),
        1,
        "one backoff between attempts"
    );
    assert_eq!(rng.calls.get(), 1, "jitter consulted the RNG exactly once");
}

#[test]
fn retry_stops_immediately_on_a_permanent_failure() {
    let api = FakeE2eApi::default();
    api.backup_plan
        .borrow_mut()
        .push_back(Err(TransportError::status(400)));

    let sleeper = FakeSleeper::default();
    let mut rng = CountingRng::new();
    let observer = RecordingObserver::default();

    let result = block_on(with_fscp_retry(
        || async { api.get_key_backup().await.map_err(FscpOperationError::from) },
        &sleeper,
        &mut rng,
        None,
        &FscpRetryOptions::default(),
        &observer,
    ));

    assert_eq!(
        result,
        Err(FscpOperationError::Transport(TransportError::status(400)))
    );
    assert_eq!(
        api.backup_calls.get(),
        1,
        "a permanent failure is not retried"
    );
    assert!(
        sleeper.sleeps.borrow().is_empty(),
        "no backoff on a permanent failure"
    );
    assert_eq!(
        *observer.failed.borrow(),
        vec![(1, FscpTransportFailureClass::Permanent)]
    );
}

#[test]
fn retry_respects_the_configured_attempt_cap() {
    let api = FakeE2eApi::default();
    for _ in 0..5 {
        api.backup_plan
            .borrow_mut()
            .push_back(Err(TransportError::Network));
    }

    let sleeper = FakeSleeper::default();
    let mut rng = CountingRng::new();
    let observer = RecordingObserver::default();
    let options = FscpRetryOptions {
        attempts: 3,
        delays_ms: vec![10, 20, 30],
        jitter: false,
    };

    let result = block_on(with_fscp_retry(
        || async { api.get_key_backup().await.map_err(FscpOperationError::from) },
        &sleeper,
        &mut rng,
        None,
        &options,
        &observer,
    ));

    assert_eq!(
        result,
        Err(FscpOperationError::Transport(TransportError::Network))
    );
    assert_eq!(api.backup_calls.get(), 3, "the cap bounds the attempts");
    assert_eq!(
        *sleeper.sleeps.borrow(),
        vec![10, 20],
        "backoff between attempts, none after the last"
    );
    assert_eq!(rng.calls.get(), 0, "jitter disabled means no RNG calls");
    assert_eq!(*observer.started.borrow(), vec![1, 2, 3]);
}

#[test]
fn shared_deadline_aborts_a_hung_operation() {
    let sleeper = FakeSleeper::default();
    let mut rng = CountingRng::new();
    let clock = FakeClock::default();
    let deadline = FscpDeadline::new(&clock, 5_000);
    let observer = RecordingObserver::default();
    let options = FscpRetryOptions {
        attempts: 1,
        delays_ms: Vec::new(),
        jitter: false,
    };

    let result: Result<Value, FscpOperationError> = block_on(with_fscp_retry(
        || async { pending::<Result<Value, FscpOperationError>>().await },
        &sleeper,
        &mut rng,
        Some(&deadline),
        &options,
        &observer,
    ));

    assert_eq!(result, Err(FscpOperationError::DeadlineExceeded));
    assert!(
        result
            .as_ref()
            .is_err_and(FscpOperationError::is_deadline_exceeded),
        "the abort is the shared-deadline variant"
    );
    assert_eq!(
        sleeper.sleeps.borrow().as_slice(),
        &[5_000],
        "the attempt raced the remaining budget"
    );
}

#[test]
fn an_expired_deadline_skips_the_attempt() {
    let clock = FakeClock::default();
    clock.set(10_000);
    let deadline = FscpDeadline::new(&clock, 1_000);
    clock.set(11_000);

    let api = FakeE2eApi::default();
    let sleeper = FakeSleeper::default();
    let mut rng = CountingRng::new();
    let observer = RecordingObserver::default();

    let result = block_on(with_fscp_retry(
        || async { api.get_key_backup().await.map_err(FscpOperationError::from) },
        &sleeper,
        &mut rng,
        Some(&deadline),
        &FscpRetryOptions::default(),
        &observer,
    ));

    assert_eq!(result, Err(FscpOperationError::DeadlineExceeded));
    assert_eq!(
        api.backup_calls.get(),
        0,
        "no attempt starts past the deadline"
    );
    assert!(observer.started.borrow().is_empty());
}

#[test]
fn jitter_stays_within_a_quarter_and_consults_the_rng() {
    let api = FakeE2eApi::default();
    api.backup_plan
        .borrow_mut()
        .push_back(Err(TransportError::Network));
    api.backup_plan
        .borrow_mut()
        .push_back(Ok(json!({ "version": 1 })));

    let sleeper = FakeSleeper::default();
    let mut rng = CountingRng::new();
    let observer = RecordingObserver::default();
    let options = FscpRetryOptions {
        attempts: 2,
        delays_ms: vec![1_000],
        jitter: true,
    };

    let result = block_on(with_fscp_retry(
        || async { api.get_key_backup().await.map_err(FscpOperationError::from) },
        &sleeper,
        &mut rng,
        None,
        &options,
        &observer,
    ));

    assert!(result.is_ok());
    let sleeps = sleeper.sleeps.borrow();
    assert_eq!(sleeps.len(), 1);
    assert!(
        (750..1250).contains(&sleeps[0]),
        "delay {} must stay within ±25% of 1000",
        sleeps[0]
    );
    assert_eq!(rng.calls.get(), 1);
}

// ---------------------------------------------------------------------------
// Classification (parity with the TS `classifyTransportFailure`)
// ---------------------------------------------------------------------------

#[test]
fn classify_maps_every_transport_failure_like_the_ts_sot() {
    let cases = [
        (
            FscpOperationError::Transport(TransportError::Network),
            FscpTransportFailureClass::Transient,
        ),
        (
            FscpOperationError::Transport(TransportError::Deadline),
            FscpTransportFailureClass::Transient,
        ),
        (
            FscpOperationError::Transport(TransportError::status(408)),
            FscpTransportFailureClass::Transient,
        ),
        (
            FscpOperationError::Transport(TransportError::status(425)),
            FscpTransportFailureClass::Transient,
        ),
        (
            FscpOperationError::Transport(TransportError::status(429)),
            FscpTransportFailureClass::Transient,
        ),
        (
            FscpOperationError::Transport(TransportError::status(500)),
            FscpTransportFailureClass::Transient,
        ),
        (
            FscpOperationError::Transport(TransportError::status(503)),
            FscpTransportFailureClass::Transient,
        ),
        (
            FscpOperationError::Transport(TransportError::status(404)),
            FscpTransportFailureClass::NotFound,
        ),
        (
            FscpOperationError::Transport(TransportError::status(400)),
            FscpTransportFailureClass::Permanent,
        ),
        (
            FscpOperationError::Transport(TransportError::status(409)),
            FscpTransportFailureClass::Permanent,
        ),
        (
            FscpOperationError::Transport(TransportError::Protocol),
            FscpTransportFailureClass::Permanent,
        ),
        (
            FscpOperationError::DeadlineExceeded,
            FscpTransportFailureClass::Transient,
        ),
        (
            FscpOperationError::Backup(FscpBackupError::new(
                FscpBackupErrorKind::AeadAuthFailed,
                "tag mismatch",
            )),
            FscpTransportFailureClass::WrongPassword,
        ),
        (
            FscpOperationError::Backup(FscpBackupError::new(FscpBackupErrorKind::KdfFailed, "kdf")),
            FscpTransportFailureClass::Permanent,
        ),
        (
            FscpOperationError::Backup(FscpBackupError::new(
                FscpBackupErrorKind::Malformed,
                "malformed",
            )),
            FscpTransportFailureClass::Permanent,
        ),
    ];

    for (error, expected) in cases {
        assert_eq!(
            classify_transport_failure(&error),
            expected,
            "classification of {error:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Ports are real seams (fake counters prove each is consulted)
// ---------------------------------------------------------------------------

#[test]
fn every_port_is_consulted() {
    let api = FakeE2eApi::default();
    let mut storage = FakeKeyStorage::default();
    let kdf = FakeKdf::default();
    let sleeper = FakeSleeper::default();
    let clock = FakeClock::default();

    assert_eq!(
        block_on(api.get_e2e_state()).expect("e2e state"),
        json!({ "state": "ready" })
    );
    assert_eq!(
        block_on(api.get_key_backup()).expect("key backup"),
        json!({ "version": 1 })
    );
    assert_eq!(
        block_on(api.put_my_e2e_public_key(&json!({ "publicKeyBase64": "AAAA" })))
            .expect("publish"),
        json!({ "deviceUuid": "dev-1" })
    );
    assert_eq!(
        block_on(api.put_key_backup(&json!({ "revision": 2 }))).expect("upload"),
        json!({ "revision": 2 })
    );
    assert_eq!(
        block_on(api.try_get_user_e2e_public_key("owner")).expect("peer key"),
        Some(json!({ "publicKeyBase64": "AAAA" }))
    );
    assert_eq!(api.state_calls.get(), 1);
    assert_eq!(api.backup_calls.get(), 1);
    assert_eq!(api.put_pubkey_calls.get(), 1);
    assert_eq!(api.put_backup_calls.get(), 1);
    assert_eq!(api.user_pubkey_calls.get(), 1);

    let record = FscpProfileRecord {
        agreement_private_b64: "agreement".to_owned(),
        signing_private_b64: "signing".to_owned(),
        device_uuid_from_server: Some("device".to_owned()),
    };
    block_on(storage.set_profile("owner", &record)).expect("persist");
    assert_eq!(
        block_on(storage.get_profile("owner")).expect("load"),
        Some(record.clone())
    );
    block_on(storage.clear_profile("owner")).expect("clear one");
    assert_eq!(block_on(storage.get_profile("owner")).expect("load"), None);
    block_on(storage.clear_all_profiles()).expect("clear all");
    assert_eq!(storage.reads.get(), 2);
    assert_eq!(storage.writes.get(), 3);

    let params = Argon2idParams {
        password_bytes: vec![1, 2, 3],
        salt: vec![4, 5, 6],
        memory_kib: 19_456,
        iterations: 2,
        parallelism: 1,
        output_length: 32,
    };
    assert_eq!(
        block_on(kdf.derive_argon2id(&params))
            .expect("derive")
            .len(),
        32
    );
    assert_eq!(kdf.calls.get(), 1);

    block_on(sleeper.sleep(250));
    assert_eq!(sleeper.sleeps.borrow().as_slice(), &[250]);

    clock.set(1_000);
    assert_eq!(clock.now_ms(), 1_000);
}

#[test]
fn kdf_failure_is_a_permanent_backup_error() {
    let kdf = FakeKdf::default();
    kdf.fail.set(true);
    let params = Argon2idParams {
        password_bytes: vec![1],
        salt: vec![2],
        memory_kib: 19_456,
        iterations: 2,
        parallelism: 1,
        output_length: 32,
    };

    let error = block_on(kdf.derive_argon2id(&params)).expect_err("kdf must fail");
    assert_eq!(error.kind(), FscpBackupErrorKind::KdfFailed);
    assert_eq!(
        classify_transport_failure(&FscpOperationError::Backup(error)),
        FscpTransportFailureClass::Permanent,
        "a broken KDF never justifies asking for a password"
    );
}
