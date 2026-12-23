//! Deterministic tests for the client half of the FSCP epoch check (`src/epoch.rs`).
//!
//! The server call goes through a fake [`E2eApi`] that scripts the response and records the exact
//! request body, so the frozen camel-case contract is asserted, not assumed. `block_on` is the
//! hand-written executor used across this crate's tests: every fake future completes on its first
//! poll, so each run is deterministic.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::{
    E2eApi, FscpClientEpoch, FscpEpochError, FscpEpochOutcome, TransportError, check_fscp_epoch,
};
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

#[derive(Default)]
struct FakeE2eApi {
    responses: RefCell<VecDeque<Result<Value, TransportError>>>,
    calls: Cell<usize>,
    last_body: RefCell<Option<Value>>,
}

impl FakeE2eApi {
    fn responding(response: Value) -> Self {
        let api = Self::default();
        api.responses.borrow_mut().push_back(Ok(response));
        api
    }

    fn failing(error: TransportError) -> Self {
        let api = Self::default();
        api.responses.borrow_mut().push_back(Err(error));
        api
    }

    fn body(&self) -> Value {
        self.last_body
            .borrow()
            .clone()
            .expect("the epoch check must reach the port")
    }
}

impl E2eApi for FakeE2eApi {
    async fn get_e2e_state(&self) -> Result<Value, TransportError> {
        Err(TransportError::Protocol)
    }

    async fn get_key_backup(&self) -> Result<Value, TransportError> {
        Err(TransportError::Protocol)
    }

    async fn put_my_e2e_public_key(&self, _payload: &Value) -> Result<Value, TransportError> {
        Err(TransportError::Protocol)
    }

    async fn put_key_backup(&self, _payload: &Value) -> Result<Value, TransportError> {
        Err(TransportError::Protocol)
    }

    async fn try_get_user_e2e_public_key(
        &self,
        _owner_norm: &str,
    ) -> Result<Option<Value>, TransportError> {
        Err(TransportError::Protocol)
    }

    async fn check_fscp_epoch(&self, payload: &Value) -> Result<Value, TransportError> {
        self.calls.set(self.calls.get() + 1);
        *self.last_body.borrow_mut() = Some(payload.clone());
        self.responses
            .borrow_mut()
            .pop_front()
            .unwrap_or(Err(TransportError::Protocol))
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

const APPLIED: FscpClientEpoch = FscpClientEpoch {
    epoch: 7,
    sequence: 42,
};

#[test]
fn an_accepted_check_carries_the_server_watermark() {
    let api = FakeE2eApi::responding(json!({
        "currentEpoch": 8,
        "currentSequence": 3,
        "reUnlockRequired": false,
    }));

    let outcome = block_on(check_fscp_epoch(&api, APPLIED)).expect("accepted");

    assert_eq!(
        outcome,
        FscpEpochOutcome::Accepted {
            epoch: 8,
            sequence: 3,
        }
    );
    assert_eq!(
        api.body(),
        json!({ "lastEpoch": 7, "lastSequence": 42 }),
        "the request is the frozen camel-case contract, nothing more"
    );
    assert_eq!(api.calls.get(), 1);
}

#[test]
fn a_behind_client_gets_re_unlock_as_a_value() {
    let api = FakeE2eApi::responding(json!({
        "currentEpoch": 9,
        "currentSequence": 1,
        "reUnlockRequired": true,
    }));

    let outcome = block_on(check_fscp_epoch(&api, APPLIED)).expect("a verdict, not an error");

    assert_eq!(
        outcome,
        FscpEpochOutcome::ReUnlockRequired {
            current_epoch: 9,
            current_sequence: 1,
        },
        "re-unlock must be actionable, never a retryable failure"
    );
}

#[test]
fn a_transport_failure_surfaces_for_classification() {
    let api = FakeE2eApi::failing(TransportError::status(503));

    let error = block_on(check_fscp_epoch(&api, APPLIED)).expect_err("the call failed");

    assert_eq!(
        error,
        FscpEpochError::Transport(TransportError::status(503))
    );
}

#[test]
fn a_response_without_the_verdict_is_malformed() {
    let api = FakeE2eApi::responding(json!({
        "currentEpoch": 8,
        "currentSequence": 3,
    }));

    assert_eq!(
        block_on(check_fscp_epoch(&api, APPLIED)),
        Err(FscpEpochError::Malformed),
        "reUnlockRequired is required: a missing verdict is not `accepted`"
    );
}

#[test]
fn the_response_is_closed_to_unknown_fields_and_negative_counters() {
    let unknown = FakeE2eApi::responding(json!({
        "currentEpoch": 8,
        "currentSequence": 3,
        "reUnlockRequired": false,
        "deviceId": "01900000-0000-7000-8000-0000000000c3",
    }));
    assert_eq!(
        block_on(check_fscp_epoch(&unknown, APPLIED)),
        Err(FscpEpochError::Malformed)
    );

    let negative = FakeE2eApi::responding(json!({
        "currentEpoch": -1,
        "currentSequence": 3,
        "reUnlockRequired": false,
    }));
    assert_eq!(
        block_on(check_fscp_epoch(&negative, APPLIED)),
        Err(FscpEpochError::Malformed)
    );
}
