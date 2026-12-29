//! Runtime tests for the `session.*`/`api.*` commands over the host-call boundary.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use flora_client_native::SessionTokens;
use serde_json::{Value, json};

use crate::abi::{command_kind, event_kind};
use crate::host_services::{
    self, HostDpopRequest, HostError, HostHttpRequest, HostHttpResponse, HostServices,
    HostTransferRequest,
};
use crate::tests::{
    command, completion_for, frames_of, handshake, poll_frames, scoped, wait_for_completion,
};
use crate::{
    FFI_BACKPRESSURE, FFI_CRITICAL_QUEUE_LIMIT, FFI_HOST_ERROR, FFI_INVALID_ARGUMENT,
    FFI_NOT_HANDSHAKED, FFI_OK, FFI_PAYLOAD_TOO_LARGE, FFI_UNSUPPORTED_KIND, flora_ffi_cancel,
};

type Frame = (u32, u64, Value);

/// Two-party callback barrier with a bounded wait: a serialized regression fails the test instead
/// of hanging the whole suite.
struct Rendezvous {
    arrived: Mutex<usize>,
    signal: Condvar,
    timed_out: AtomicBool,
}

impl Rendezvous {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            arrived: Mutex::new(0),
            signal: Condvar::new(),
            timed_out: AtomicBool::new(false),
        })
    }

    fn wait(&self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut arrived = self.arrived.lock().unwrap_or_else(PoisonError::into_inner);
        *arrived += 1;
        if *arrived >= 2 {
            self.signal.notify_all();
            return;
        }
        while *arrived < 2 {
            let now = Instant::now();
            if now >= deadline {
                self.timed_out.store(true, Ordering::SeqCst);
                return;
            }
            let (guard, _) = self
                .signal
                .wait_timeout(arrived, deadline.saturating_duration_since(now))
                .unwrap_or_else(PoisonError::into_inner);
            arrived = guard;
        }
    }

    fn timed_out(&self) -> bool {
        self.timed_out.load(Ordering::SeqCst)
    }
}

/// Holds every matching host callback until the test releases it.
struct HoldGate {
    state: Mutex<HoldGateState>,
    signal: Condvar,
}

struct HoldGateState {
    arrived: usize,
    released: bool,
}

impl HoldGate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(HoldGateState {
                arrived: 0,
                released: false,
            }),
            signal: Condvar::new(),
        })
    }

    fn arrive_and_wait(&self) {
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.arrived += 1;
        self.signal.notify_all();
        while !state.released {
            let now = Instant::now();
            if now >= deadline {
                return;
            }
            let (guard, _) = self
                .signal
                .wait_timeout(state, deadline.saturating_duration_since(now))
                .unwrap_or_else(PoisonError::into_inner);
            state = guard;
        }
    }

    fn arrived(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .arrived
    }

    fn release(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.released = true;
        drop(state);
        self.signal.notify_all();
    }
}

#[derive(Clone, Debug)]
struct HostCallObservation {
    thread: String,
    current_request: Option<u64>,
}

const EXPIRES_2000: &str = "2000-01-01T00:00:00.000Z";
const EXPIRES_2030: &str = "2030-01-01T00:00:00.000Z";
const EXPIRES_2030_MS: u64 = 1_893_456_000_000;
const EXPIRES_2031: &str = "2031-01-01T00:00:00.000Z";
const EXPIRES_2031_MS: u64 = 1_924_992_000_000;
const EXPIRES_2100: &str = "2100-01-01T00:00:00.000Z";
const EXPIRES_2100_MS: u64 = 4_102_444_800_000;

struct FakeState {
    responses: VecDeque<Result<HostHttpResponse, HostError>>,
    transfers: VecDeque<Result<HostHttpResponse, HostError>>,
    requests: Vec<HostHttpRequest>,
    transfer_requests: Vec<HostTransferRequest>,
    dpop_requests: Vec<HostDpopRequest>,
    tokens: Option<SessionTokens>,
}

struct FakeHost {
    state: Mutex<FakeState>,
    dpop_enabled: AtomicBool,
    fail_store: AtomicBool,
    fail_load: AtomicBool,
    fail_clear: AtomicBool,
    clears: AtomicUsize,
    http_gate: Mutex<Option<mpsc::Receiver<()>>>,
    execute_observations: Mutex<Vec<HostCallObservation>>,
    transfer_observations: Mutex<Vec<HostCallObservation>>,
    execute_barrier: Mutex<Option<Arc<Rendezvous>>>,
    transfer_barrier: Mutex<Option<Arc<Rendezvous>>>,
    execute_hold: Mutex<Option<(String, Arc<HoldGate>)>>,
}

fn clone_tokens(tokens: &SessionTokens) -> SessionTokens {
    SessionTokens::new(
        tokens.access().to_owned(),
        tokens.refresh().to_owned(),
        tokens.expires_at_ms(),
    )
}

fn header_map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

impl FakeHost {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(FakeState {
                responses: VecDeque::new(),
                transfers: VecDeque::new(),
                requests: Vec::new(),
                transfer_requests: Vec::new(),
                dpop_requests: Vec::new(),
                tokens: None,
            }),
            dpop_enabled: AtomicBool::new(false),
            fail_store: AtomicBool::new(false),
            fail_load: AtomicBool::new(false),
            fail_clear: AtomicBool::new(false),
            clears: AtomicUsize::new(0),
            http_gate: Mutex::new(None),
            execute_observations: Mutex::new(Vec::new()),
            transfer_observations: Mutex::new(Vec::new()),
            execute_barrier: Mutex::new(None),
            transfer_barrier: Mutex::new(None),
            execute_hold: Mutex::new(None),
        })
    }

    fn lock(&self) -> MutexGuard<'_, FakeState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn install(self: &Arc<Self>) {
        let services: Arc<dyn HostServices> = Arc::clone(self) as Arc<dyn HostServices>;
        host_services::install_for_tests(services);
    }

    fn push(&self, status: u16, body: Option<&str>) {
        self.push_headers(status, &[], body);
    }

    fn push_response(&self, response: HostHttpResponse) {
        self.lock().responses.push_back(Ok(response));
    }

    fn push_headers(&self, status: u16, headers: &[(&str, &str)], body: Option<&str>) {
        self.push_response(HostHttpResponse {
            status,
            headers: header_map(headers),
            body: body.map(str::to_owned),
        });
    }

    fn push_error(&self, error: HostError) {
        self.lock().responses.push_back(Err(error));
    }

    fn push_transfer(&self, status: u16, headers: &[(&str, &str)], body: Option<&str>) {
        self.lock().transfers.push_back(Ok(HostHttpResponse {
            status,
            headers: header_map(headers),
            body: body.map(str::to_owned),
        }));
    }

    fn push_transfer_error(&self, error: HostError) {
        self.lock().transfers.push_back(Err(error));
    }

    fn preload_tokens(&self, access: &str, refresh: &str, expires_at_ms: u64) {
        self.lock().tokens = Some(SessionTokens::new(
            access.to_owned(),
            refresh.to_owned(),
            expires_at_ms,
        ));
    }

    fn tokens(&self) -> Option<(String, String, u64)> {
        self.lock().tokens.as_ref().map(|tokens| {
            (
                tokens.access().to_owned(),
                tokens.refresh().to_owned(),
                tokens.expires_at_ms(),
            )
        })
    }

    fn requests(&self) -> Vec<HostHttpRequest> {
        self.lock().requests.clone()
    }

    fn clear_requests(&self) {
        let mut state = self.lock();
        state.requests.clear();
        state.dpop_requests.clear();
        drop(state);
        self.execute_observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        self.transfer_observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    fn transfers(&self) -> Vec<HostTransferRequest> {
        self.lock().transfer_requests.clone()
    }

    fn dpop_requests(&self) -> Vec<HostDpopRequest> {
        self.lock().dpop_requests.clone()
    }

    fn clear_count(&self) -> usize {
        self.clears.load(Ordering::SeqCst)
    }

    fn set_dpop(&self, enabled: bool) {
        self.dpop_enabled.store(enabled, Ordering::SeqCst);
    }

    fn set_fail_store(&self, fail: bool) {
        self.fail_store.store(fail, Ordering::SeqCst);
    }

    fn set_fail_load(&self, fail: bool) {
        self.fail_load.store(fail, Ordering::SeqCst);
    }

    fn set_fail_clear(&self, fail: bool) {
        self.fail_clear.store(fail, Ordering::SeqCst);
    }

    /// Block the next `http_execute` call until the returned sender fires.
    fn gate(&self) -> mpsc::Sender<()> {
        let (sender, receiver) = mpsc::channel();
        *self
            .http_gate
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(receiver);
        sender
    }

    fn set_execute_barrier(&self, barrier: Arc<Rendezvous>) {
        *self
            .execute_barrier
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(barrier);
    }

    fn set_transfer_barrier(&self, barrier: Arc<Rendezvous>) {
        *self
            .transfer_barrier
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(barrier);
    }

    fn hold_execute_path(&self, path: &str, gate: Arc<HoldGate>) {
        *self
            .execute_hold
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some((path.to_owned(), gate));
    }

    fn execute_observations(&self) -> Vec<HostCallObservation> {
        self.execute_observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn transfer_observations(&self) -> Vec<HostCallObservation> {
        self.transfer_observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl HostServices for FakeHost {
    fn http_execute(&self, request: &HostHttpRequest) -> Result<HostHttpResponse, HostError> {
        self.execute_observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(HostCallObservation {
                thread: std::thread::current().name().unwrap_or_default().to_owned(),
                current_request: crate::async_engine::current_request_for_test(),
            });
        let response = {
            let mut state = self.lock();
            state.requests.push(request.clone());
            state
                .responses
                .pop_front()
                .unwrap_or(Err(HostError::Network))
        };
        let hold = self
            .execute_hold
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|(path, _)| *path == request.path_and_query)
            .map(|(_, gate)| Arc::clone(gate));
        if let Some(gate) = hold {
            gate.arrive_and_wait();
        }
        let barrier = self
            .execute_barrier
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(barrier) = barrier {
            barrier.wait();
        }
        let gate = self
            .http_gate
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(receiver) = gate {
            let _ = receiver.recv();
        }
        response
    }

    fn http_transfer(&self, request: &HostTransferRequest) -> Result<HostHttpResponse, HostError> {
        self.transfer_observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(HostCallObservation {
                thread: std::thread::current().name().unwrap_or_default().to_owned(),
                current_request: crate::async_engine::current_request_for_test(),
            });
        let response = {
            let mut state = self.lock();
            state.transfer_requests.push(request.clone());
            state
                .transfers
                .pop_front()
                .unwrap_or(Err(HostError::Network))
        };
        let barrier = self
            .transfer_barrier
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(barrier) = barrier {
            barrier.wait();
        }
        response
    }

    fn dpop_sign(&self, request: &HostDpopRequest) -> Result<Option<String>, HostError> {
        self.lock().dpop_requests.push(request.clone());
        if self.dpop_enabled.load(Ordering::SeqCst) {
            Ok(Some(format!(
                "proof:{}:{}:{}",
                request.method,
                request.path_and_query,
                request.access_token.is_some()
            )))
        } else {
            Ok(None)
        }
    }

    fn token_load(&self) -> Result<Option<SessionTokens>, HostError> {
        if self.fail_load.load(Ordering::SeqCst) {
            return Err(HostError::Storage);
        }
        Ok(self.lock().tokens.as_ref().map(clone_tokens))
    }

    fn token_store(&self, tokens: &SessionTokens) -> Result<(), HostError> {
        if self.fail_store.load(Ordering::SeqCst) {
            return Err(HostError::Storage);
        }
        self.lock().tokens = Some(clone_tokens(tokens));
        Ok(())
    }

    fn token_clear(&self) -> Result<(), HostError> {
        if self.fail_clear.load(Ordering::SeqCst) {
            return Err(HostError::Storage);
        }
        self.lock().tokens = None;
        self.clears.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

fn login_body(
    access: &str,
    refresh: &str,
    expires_at: &str,
    requires_profile_completion: bool,
) -> String {
    json!({
        "accessToken": access,
        "refreshToken": refresh,
        "expiresAt": expires_at,
        "tokenType": "Bearer",
        "requiresProfileCompletion": requires_profile_completion,
    })
    .to_string()
}

fn send(kind: u32, request_id: u64, payload: &Value) -> Vec<Frame> {
    let bytes = serde_json::to_vec(payload).expect("payload JSON");
    assert_eq!(command(kind, request_id, &bytes), FFI_OK);
    wait_for_completion(request_id)
}

fn send_raw(kind: u32, request_id: u64, payload: &[u8]) -> Vec<Frame> {
    assert_eq!(command(kind, request_id, payload), FFI_OK);
    wait_for_completion(request_id)
}

fn ready() {
    assert_eq!(handshake(1), FFI_OK);
    let _ = poll_frames();
}

fn frame_kinds(frames: &[Frame]) -> Vec<u32> {
    frames.iter().map(|(kind, _, _)| *kind).collect()
}

fn auth_result(frames: &[Frame]) -> &Value {
    frames_of(frames, event_kind::SESSION_AUTH)
        .first()
        .copied()
        .expect("session.auth event")
}

fn session_state_json() -> Value {
    serde_json::to_value(crate::session::state_dto()).expect("session state JSON")
}

fn body_json(request: &HostHttpRequest) -> Value {
    serde_json::from_str(request.body.as_deref().expect("request body"))
        .expect("request body is JSON")
}

fn assert_no_secrets(frames: &[Frame], secrets: &[&str]) {
    let payloads = frames
        .iter()
        .map(|(_, _, payload)| payload)
        .collect::<Vec<_>>();
    let text = serde_json::to_string(&payloads).expect("frames JSON");
    for secret in secrets {
        assert!(
            !text.contains(secret),
            "bridge frames leaked {secret}: {text}"
        );
    }
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn submit_payload(kind: u32, request_id: u64, payload: &Value) -> i32 {
    let bytes = serde_json::to_vec(payload).expect("payload JSON");
    command(kind, request_id, &bytes)
}

fn api_request_payload(request_id: u64, path_and_query: &str) -> Value {
    json!({
        "requestId": request_id,
        "method": "GET",
        "pathAndQuery": path_and_query,
        "body": null,
    })
}

fn api_response_for(frames: &[Frame], request_id: u64) -> Option<&Value> {
    frames_of(frames, event_kind::API_RESPONSE)
        .into_iter()
        .find(|payload| payload["requestId"].as_u64() == Some(request_id))
}

fn wait_for_completions(request_ids: &[u64]) -> Vec<Frame> {
    let mut frames = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        frames.extend(poll_frames());
        if request_ids
            .iter()
            .all(|request_id| completion_for(&frames, *request_id).is_some())
        {
            return frames;
        }
        assert!(
            Instant::now() < deadline,
            "commands {request_ids:?} did not complete: {frames:?}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn sign_in_with(host: &FakeHost, request_id: u64, access: &str, refresh: &str, expires_at: &str) {
    host.push(200, Some(&login_body(access, refresh, expires_at, false)));
    let frames = send(
        command_kind::SESSION_SIGN_IN,
        request_id,
        &json!({"identifier": "user@example.com", "password": "pw"}),
    );
    assert_eq!(auth_result(&frames)["status"], "authenticated");
    host.clear_requests();
}

fn assert_api_pool_observations(observations: &[HostCallObservation], expected: usize) {
    assert_eq!(observations.len(), expected);
    for observation in observations {
        assert!(
            observation.thread.starts_with("flora-ffi-api-"),
            "API host callback ran on {}",
            observation.thread
        );
        assert_eq!(
            observation.current_request, None,
            "API pool threads must not read or write CURRENT_REQUEST"
        );
    }
    for (index, observation) in observations.iter().enumerate() {
        for other in observations.iter().skip(index + 1) {
            assert_ne!(
                observation.thread, other.thread,
                "parallel API callbacks must run on distinct pool threads"
            );
        }
    }
}

#[test]
fn sign_in_authenticates_stores_tokens_and_never_echoes_secrets() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2030, true)),
        );
        let frames = send(
            command_kind::SESSION_SIGN_IN,
            20,
            &json!({"identifier": "Ada@Example.com", "password": "super-secret-password"}),
        );
        assert_eq!(
            frame_kinds(&frames),
            vec![
                event_kind::SESSION_STATE,
                event_kind::SESSION_AUTH,
                event_kind::COMMAND_COMPLETED
            ]
        );
        let state = frames_of(&frames, event_kind::SESSION_STATE)[0];
        assert_eq!(state["status"], "authenticated");
        assert_eq!(state["expiresAtMs"].as_u64(), Some(EXPIRES_2030_MS));
        assert_eq!(state["requiresProfileCompletion"], true);
        assert_eq!(state["twoFactorEnabled"], false);
        assert!(state["challengeError"].is_null());
        let result = auth_result(&frames);
        assert_eq!(result["requestId"], 20);
        assert_eq!(result["status"], "authenticated");
        assert!(result["errorCode"].is_null());
        let completion = completion_for(&frames, 20).expect("completion");
        assert_eq!(completion["status"], "ok");
        assert!(completion["errorCode"].is_null());
        assert_eq!(
            host.tokens(),
            Some((
                "access-1".to_owned(),
                "refresh-1".to_owned(),
                EXPIRES_2030_MS
            ))
        );
        let requests = host.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, "POST");
        assert_eq!(requests[0].path_and_query, "/api/auth/login");
        assert_eq!(
            requests[0].headers.get("content-type").map(String::as_str),
            Some("application/json")
        );
        assert!(!requests[0].headers.contains_key("authorization"));
        assert!(!requests[0].headers.contains_key("dpop"));
        let body = body_json(&requests[0]);
        assert_eq!(body["email"], "Ada@Example.com");
        assert_eq!(body["password"], "super-secret-password");
        assert_no_secrets(&frames, &["access-1", "refresh-1", "super-secret-password"]);

        host.clear_requests();
        host.push(
            200,
            Some(&login_body("access-2", "refresh-2", EXPIRES_2031, false)),
        );
        let relogin = send(
            command_kind::SESSION_SIGN_IN,
            21,
            &json!({"identifier": "Ada@Example.com", "password": "second-secret"}),
        );
        assert_eq!(
            frame_kinds(&relogin),
            vec![
                event_kind::SESSION_STATE,
                event_kind::SESSION_AUTH,
                event_kind::COMMAND_COMPLETED
            ]
        );
        let state = frames_of(&relogin, event_kind::SESSION_STATE)[0];
        assert_eq!(state["status"], "authenticated");
        assert_eq!(state["expiresAtMs"].as_u64(), Some(EXPIRES_2031_MS));
        assert_eq!(state["requiresProfileCompletion"], false);
        assert_eq!(auth_result(&relogin)["status"], "authenticated");
        assert_eq!(
            host.tokens(),
            Some((
                "access-2".to_owned(),
                "refresh-2".to_owned(),
                EXPIRES_2031_MS
            ))
        );
        assert_no_secrets(
            &relogin,
            &[
                "access-1",
                "refresh-1",
                "access-2",
                "refresh-2",
                "second-secret",
            ],
        );
    });
}

#[test]
fn sign_in_two_factor_challenge_then_code_authenticates() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&json!({"requiresTwoFactor": true, "error": "Введите код"}).to_string()),
        );
        let challenge = send(
            command_kind::SESSION_SIGN_IN,
            21,
            &json!({"identifier": "user@example.com", "password": "pw-secret"}),
        );
        assert_eq!(
            frame_kinds(&challenge),
            vec![
                event_kind::SESSION_STATE,
                event_kind::SESSION_AUTH,
                event_kind::COMMAND_COMPLETED
            ]
        );
        let state = frames_of(&challenge, event_kind::SESSION_STATE)[0];
        assert_eq!(state["status"], "twoFactorPending");
        assert_eq!(state["challengeError"], "Введите код");
        assert!(state["expiresAtMs"].is_null());
        assert_eq!(auth_result(&challenge)["status"], "twoFactorRequired");
        assert!(auth_result(&challenge)["errorCode"].is_null());
        assert_eq!(host.tokens(), None);

        host.push(
            200,
            Some(&login_body(
                "access-2fa",
                "refresh-2fa",
                EXPIRES_2030,
                false,
            )),
        );
        let completed = send(
            command_kind::SESSION_TWO_FACTOR_CODE,
            22,
            &json!({"code": "123456"}),
        );
        assert_eq!(
            frame_kinds(&completed),
            vec![
                event_kind::SESSION_STATE,
                event_kind::SESSION_AUTH,
                event_kind::COMMAND_COMPLETED
            ]
        );
        let state = frames_of(&completed, event_kind::SESSION_STATE)[0];
        assert_eq!(state["status"], "authenticated");
        assert_eq!(state["twoFactorEnabled"], true);
        assert_eq!(auth_result(&completed)["status"], "authenticated");
        let requests = host.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1].path_and_query, "/api/auth/login");
        let body = body_json(&requests[1]);
        assert_eq!(body["email"], "user@example.com");
        assert_eq!(body["password"], "pw-secret");
        assert_eq!(body["twoFactorCode"], "123456");
        assert_no_secrets(
            &completed,
            &["access-2fa", "refresh-2fa", "pw-secret", "123456"],
        );
    });
}

#[test]
fn two_factor_rejections_keep_the_challenge_and_map_codes() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&json!({"requiresTwoFactor": true, "error": null}).to_string()),
        );
        let challenge = send(
            command_kind::SESSION_SIGN_IN,
            23,
            &json!({"identifier": "user@example.com", "password": "first-pw"}),
        );
        assert_eq!(auth_result(&challenge)["status"], "twoFactorRequired");

        host.push(
            401,
            Some(&json!({"error": "Неверный код", "code": "auth.totp.invalid_code"}).to_string()),
        );
        let rejected = send(
            command_kind::SESSION_TWO_FACTOR_CODE,
            24,
            &json!({"code": "482911"}),
        );
        assert_eq!(
            frame_kinds(&rejected),
            vec![
                event_kind::SESSION_STATE,
                event_kind::SESSION_AUTH,
                event_kind::COMMAND_COMPLETED
            ]
        );
        let result = auth_result(&rejected);
        assert_eq!(result["status"], "rejected");
        assert_eq!(result["errorCode"], "invalidCode");
        let state = frames_of(&rejected, event_kind::SESSION_STATE)[0];
        assert_eq!(state["status"], "twoFactorPending");
        assert_eq!(state["challengeError"], "Неверный код");

        host.push(
            200,
            Some(&login_body(
                "access-2fa",
                "refresh-2fa",
                EXPIRES_2030,
                false,
            )),
        );
        let done = send(
            command_kind::SESSION_TWO_FACTOR_PASSWORD,
            25,
            &json!({"password": "second-pw"}),
        );
        assert_eq!(auth_result(&done)["status"], "authenticated");
        let requests = host.requests();
        assert_eq!(requests.len(), 3);
        let body = body_json(&requests[2]);
        assert_eq!(body["email"], "user@example.com");
        assert_eq!(body["password"], "second-pw");
        assert!(body.get("twoFactorCode").is_none());
        assert_no_secrets(&done, &["access-2fa", "refresh-2fa", "second-pw", "482911"]);
    });
}

#[test]
fn two_factor_setup_and_enable_use_the_authenticated_routes() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2030, false)),
        );
        let _ = send(
            command_kind::SESSION_SIGN_IN,
            26,
            &json!({"identifier": "user@example.com", "password": "pw"}),
        );
        host.clear_requests();

        host.push(200, Some("{}"));
        let setup = send(
            command_kind::SESSION_TWO_FACTOR_PASSWORD,
            27,
            &json!({"password": "pw"}),
        );
        assert_eq!(
            frame_kinds(&setup),
            vec![event_kind::SESSION_AUTH, event_kind::COMMAND_COMPLETED]
        );
        assert_eq!(auth_result(&setup)["status"], "completed");
        let requests = host.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].path_and_query, "/api/auth/me/2fa/setup");
        assert_eq!(
            requests[0].headers.get("authorization").map(String::as_str),
            Some("Bearer access-1")
        );
        assert_eq!(body_json(&requests[0])["password"], "pw");

        host.clear_requests();
        host.push(200, Some("{}"));
        let enable = send(
            command_kind::SESSION_TWO_FACTOR_CODE,
            28,
            &json!({"code": "654321"}),
        );
        assert_eq!(
            frame_kinds(&enable),
            vec![
                event_kind::SESSION_STATE,
                event_kind::SESSION_AUTH,
                event_kind::COMMAND_COMPLETED
            ]
        );
        assert_eq!(auth_result(&enable)["status"], "completed");
        assert_eq!(
            frames_of(&enable, event_kind::SESSION_STATE)[0]["twoFactorEnabled"],
            true
        );
        let requests = host.requests();
        assert_eq!(requests[0].path_and_query, "/api/auth/me/2fa/enable");
        assert_eq!(
            requests[0].headers.get("authorization").map(String::as_str),
            Some("Bearer access-1")
        );

        host.clear_requests();
        host.push(401, Some("{}"));
        let rejected = send(
            command_kind::SESSION_TWO_FACTOR_CODE,
            29,
            &json!({"code": "111222"}),
        );
        assert_eq!(auth_result(&rejected)["status"], "rejected");
        assert_eq!(auth_result(&rejected)["errorCode"], "invalidCode");
        assert_no_secrets(&rejected, &["654321", "111222"]);
    });
}

#[test]
fn sign_in_rejections_map_to_the_closed_error_codes() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        let cases: Vec<(Result<HostHttpResponse, HostError>, &str)> = vec![
            (
                Ok(HostHttpResponse {
                    status: 401,
                    headers: BTreeMap::new(),
                    body: Some("{}".to_owned()),
                }),
                "invalidCredentials",
            ),
            (
                Ok(HostHttpResponse {
                    status: 429,
                    headers: BTreeMap::new(),
                    body: Some("{}".to_owned()),
                }),
                "rateLimited",
            ),
            (
                Ok(HostHttpResponse {
                    status: 403,
                    headers: BTreeMap::new(),
                    body: Some(
                        json!({"error": "blocked", "code": "auth.device.blocked"}).to_string(),
                    ),
                }),
                "accountBlocked",
            ),
            (
                Ok(HostHttpResponse {
                    status: 426,
                    headers: BTreeMap::new(),
                    body: Some("{}".to_owned()),
                }),
                "upgradeRequired",
            ),
            (
                Ok(HostHttpResponse {
                    status: 400,
                    headers: BTreeMap::new(),
                    body: Some("{}".to_owned()),
                }),
                "malformed",
            ),
            (
                Ok(HostHttpResponse {
                    status: 503,
                    headers: BTreeMap::new(),
                    body: Some("{}".to_owned()),
                }),
                "unavailable",
            ),
            (Err(HostError::Timeout), "unavailable"),
            (
                Ok(HostHttpResponse {
                    status: 418,
                    headers: BTreeMap::new(),
                    body: Some("{}".to_owned()),
                }),
                "unknown",
            ),
        ];
        for (index, (scripted, expected)) in cases.into_iter().enumerate() {
            match scripted {
                Ok(response) => host.push_response(response),
                Err(error) => host.push_error(error),
            }
            let request_id = 40 + index as u64;
            let frames = send(
                command_kind::SESSION_SIGN_IN,
                request_id,
                &json!({"identifier": "user@example.com", "password": "pw-secret"}),
            );
            assert_eq!(
                frame_kinds(&frames),
                vec![event_kind::SESSION_AUTH, event_kind::COMMAND_COMPLETED],
                "case {expected}"
            );
            let result = auth_result(&frames);
            assert_eq!(result["status"], "rejected");
            assert_eq!(result["errorCode"], expected, "case {expected}");
            assert_eq!(result["requestId"], request_id);
            let completion = completion_for(&frames, request_id).expect("completion");
            assert_eq!(
                completion["status"], "ok",
                "a rejected auth result is a valid typed outcome"
            );
            assert!(completion["errorCode"].is_null());
        }
        assert_eq!(host.tokens(), None);
    });
}

#[test]
fn registration_verification_and_cancel_keep_server_tokens_in_core() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(
                &json!({
                    "verificationToken": "verif-token-secret",
                    "expiresAt": EXPIRES_2030,
                    "devVerificationCode": "111111",
                })
                .to_string(),
            ),
        );
        let started = send(
            command_kind::SESSION_REGISTER,
            50,
            &json!({"email": "New@Example.com", "password": "reg-password"}),
        );
        assert_eq!(
            frame_kinds(&started),
            vec![event_kind::SESSION_AUTH, event_kind::COMMAND_COMPLETED]
        );
        assert_eq!(auth_result(&started)["status"], "verificationPending");
        let requests = host.requests();
        assert_eq!(requests[0].path_and_query, "/api/auth/register");
        let body = body_json(&requests[0]);
        assert_eq!(body["email"], "New@Example.com");
        assert_eq!(body["password"], "reg-password");
        assert_no_secrets(&started, &["verif-token-secret", "reg-password", "111111"]);

        host.clear_requests();
        host.push(
            200,
            Some(&login_body("access-reg", "refresh-reg", EXPIRES_2030, true)),
        );
        let verified = send(
            command_kind::SESSION_REGISTER_VERIFY,
            51,
            &json!({"email": "new@example.com", "code": "123456"}),
        );
        assert_eq!(
            frame_kinds(&verified),
            vec![
                event_kind::SESSION_STATE,
                event_kind::SESSION_AUTH,
                event_kind::COMMAND_COMPLETED
            ]
        );
        assert_eq!(auth_result(&verified)["status"], "authenticated");
        let requests = host.requests();
        assert_eq!(requests[0].path_and_query, "/api/auth/verify-registration");
        let body = body_json(&requests[0]);
        assert_eq!(body["verificationToken"], "verif-token-secret");
        assert_eq!(body["code"], "123456");
        assert_eq!(
            host.tokens(),
            Some((
                "access-reg".to_owned(),
                "refresh-reg".to_owned(),
                EXPIRES_2030_MS
            ))
        );
        assert_no_secrets(
            &verified,
            &["verif-token-secret", "access-reg", "refresh-reg", "123456"],
        );

        let before = host.requests().len();
        let again = send(
            command_kind::SESSION_REGISTER_VERIFY,
            52,
            &json!({"email": "new@example.com", "code": "123456"}),
        );
        assert_eq!(auth_result(&again)["status"], "rejected");
        assert_eq!(auth_result(&again)["errorCode"], "expiredCode");
        assert_eq!(host.requests().len(), before);

        host.push(
            200,
            Some(
                &json!({
                    "verificationToken": "cancel-token-secret",
                    "expiresAt": EXPIRES_2030,
                })
                .to_string(),
            ),
        );
        let started = send(
            command_kind::SESSION_REGISTER,
            53,
            &json!({"email": "cancel@example.com", "password": "cancel-password"}),
        );
        assert_eq!(auth_result(&started)["status"], "verificationPending");
        host.push(200, None);
        let cancelled = send(
            command_kind::SESSION_REGISTER_CANCEL,
            54,
            &json!({"email": "cancel@example.com"}),
        );
        assert_eq!(auth_result(&cancelled)["status"], "completed");
        let requests = host.requests();
        let last = requests.last().expect("cancel request");
        assert_eq!(last.path_and_query, "/api/auth/cancel-registration");
        let body = body_json(last);
        assert_eq!(body["verificationToken"], "cancel-token-secret");
        assert_no_secrets(&cancelled, &["cancel-token-secret", "cancel-password"]);

        let before = host.requests().len();
        let no_pending = send(
            command_kind::SESSION_REGISTER_CANCEL,
            55,
            &json!({"email": "nobody@example.com"}),
        );
        assert_eq!(auth_result(&no_pending)["status"], "completed");
        assert_eq!(host.requests().len(), before);
    });
}

#[test]
fn password_reset_flow_keeps_reset_tokens_in_core() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(
                &json!({
                    "resetToken": "reset-secret",
                    "expiresAt": EXPIRES_2030,
                    "devVerificationCode": "222222",
                })
                .to_string(),
            ),
        );
        let started = send(
            command_kind::SESSION_PASSWORD_RESET_START,
            60,
            &json!({"email": "user@example.com"}),
        );
        assert_eq!(auth_result(&started)["status"], "verificationPending");
        assert_eq!(
            host.requests()[0].path_and_query,
            "/api/auth/password-reset/start"
        );
        assert_no_secrets(&started, &["reset-secret"]);

        host.clear_requests();
        host.push(
            200,
            Some(
                &json!({
                    "completionToken": "completion-secret",
                    "expiresAt": EXPIRES_2030,
                })
                .to_string(),
            ),
        );
        let verified = send(
            command_kind::SESSION_PASSWORD_RESET_VERIFY,
            61,
            &json!({"email": "user@example.com", "code": "333333"}),
        );
        assert_eq!(auth_result(&verified)["status"], "completed");
        let requests = host.requests();
        assert_eq!(
            requests[0].path_and_query,
            "/api/auth/password-reset/verify"
        );
        let body = body_json(&requests[0]);
        assert_eq!(body["resetToken"], "reset-secret");
        assert_eq!(body["code"], "333333");
        assert_no_secrets(&verified, &["reset-secret", "completion-secret"]);

        host.clear_requests();
        host.push(200, Some(r#"{"ok":true}"#));
        let completed = send(
            command_kind::SESSION_PASSWORD_RESET_COMPLETE,
            62,
            &json!({"email": "user@example.com", "newPassword": "new-password-secret"}),
        );
        assert_eq!(auth_result(&completed)["status"], "completed");
        let requests = host.requests();
        assert_eq!(
            requests[0].path_and_query,
            "/api/auth/password-reset/complete"
        );
        let body = body_json(&requests[0]);
        assert_eq!(body["completionToken"], "completion-secret");
        assert_eq!(body["newPassword"], "new-password-secret");
        assert_no_secrets(&completed, &["completion-secret", "new-password-secret"]);

        let before = host.requests().len();
        let again = send(
            command_kind::SESSION_PASSWORD_RESET_COMPLETE,
            63,
            &json!({"email": "user@example.com", "newPassword": "another-secret"}),
        );
        assert_eq!(auth_result(&again)["errorCode"], "expiredCode");
        assert_eq!(host.requests().len(), before);

        host.push(
            200,
            Some(
                &json!({
                    "resetToken": "reset-2",
                    "expiresAt": EXPIRES_2030,
                })
                .to_string(),
            ),
        );
        let _ = send(
            command_kind::SESSION_PASSWORD_RESET_START,
            64,
            &json!({"email": "expired@example.com"}),
        );
        host.push(
            401,
            Some(
                &json!({
                    "error": "Код сброса истёк.",
                    "code": "auth.password_reset.expired",
                })
                .to_string(),
            ),
        );
        let expired = send(
            command_kind::SESSION_PASSWORD_RESET_VERIFY,
            65,
            &json!({"email": "expired@example.com", "code": "482912"}),
        );
        assert_eq!(auth_result(&expired)["status"], "rejected");
        assert_eq!(auth_result(&expired)["errorCode"], "expiredCode");
        let before = host.requests().len();
        let after_expired = send(
            command_kind::SESSION_PASSWORD_RESET_VERIFY,
            66,
            &json!({"email": "expired@example.com", "code": "482912"}),
        );
        assert_eq!(auth_result(&after_expired)["errorCode"], "expiredCode");
        assert_eq!(host.requests().len(), before);

        host.push(
            429,
            Some(
                &json!({
                    "error": "Слишком много запросов.",
                    "code": "auth.password_reset.rate_limited",
                })
                .to_string(),
            ),
        );
        let limited = send(
            command_kind::SESSION_PASSWORD_RESET_START,
            67,
            &json!({"email": "user@example.com"}),
        );
        assert_eq!(auth_result(&limited)["errorCode"], "rateLimited");
    });
}

#[test]
fn complete_profile_patches_the_profile_and_clears_the_flag() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        let anonymous = send(
            command_kind::SESSION_COMPLETE_PROFILE,
            70,
            &json!({"displayName": "Ada", "username": "ada"}),
        );
        assert_eq!(
            frame_kinds(&anonymous),
            vec![event_kind::SESSION_AUTH, event_kind::COMMAND_COMPLETED]
        );
        assert_eq!(auth_result(&anonymous)["status"], "rejected");
        assert_eq!(auth_result(&anonymous)["errorCode"], "invalidCredentials");
        assert!(host.requests().is_empty());

        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2030, true)),
        );
        let _ = send(
            command_kind::SESSION_SIGN_IN,
            71,
            &json!({"identifier": "ada@example.com", "password": "pw"}),
        );
        host.clear_requests();
        host.push(200, Some("{}"));
        let completed = send(
            command_kind::SESSION_COMPLETE_PROFILE,
            72,
            &json!({"displayName": "Ada Lovelace", "username": "ada"}),
        );
        assert_eq!(
            frame_kinds(&completed),
            vec![
                event_kind::SESSION_STATE,
                event_kind::SESSION_AUTH,
                event_kind::COMMAND_COMPLETED
            ]
        );
        assert_eq!(auth_result(&completed)["status"], "completed");
        let state = frames_of(&completed, event_kind::SESSION_STATE)[0];
        assert_eq!(state["status"], "authenticated");
        assert_eq!(state["requiresProfileCompletion"], false);
        let requests = host.requests();
        assert_eq!(requests[0].method, "PATCH");
        assert_eq!(requests[0].path_and_query, "/api/auth/profile");
        assert_eq!(
            requests[0].headers.get("authorization").map(String::as_str),
            Some("Bearer access-1")
        );
        assert_eq!(
            body_json(&requests[0]),
            json!({"displayName": "Ada Lovelace", "username": "ada"})
        );

        host.push(409, Some("{}"));
        let conflict = send(
            command_kind::SESSION_COMPLETE_PROFILE,
            73,
            &json!({"displayName": "Ada", "username": "taken"}),
        );
        assert_eq!(auth_result(&conflict)["errorCode"], "conflict");
    });
}

#[test]
fn refresh_rotates_tokens_and_a_401_clears_the_session() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2030, false)),
        );
        let _ = send(
            command_kind::SESSION_SIGN_IN,
            80,
            &json!({"identifier": "user@example.com", "password": "pw"}),
        );
        host.clear_requests();

        host.push(
            200,
            Some(&login_body("access-2", "refresh-2", EXPIRES_2031, false)),
        );
        let frames = send_raw(command_kind::SESSION_REFRESH, 81, b"");
        assert_eq!(
            frame_kinds(&frames),
            vec![
                event_kind::SESSION_STATE,
                event_kind::SESSION_AUTH,
                event_kind::COMMAND_COMPLETED
            ]
        );
        assert_eq!(auth_result(&frames)["status"], "authenticated");
        assert_eq!(
            frames_of(&frames, event_kind::SESSION_STATE)[0]["expiresAtMs"].as_u64(),
            Some(EXPIRES_2031_MS)
        );
        let requests = host.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].path_and_query, "/api/auth/refresh");
        assert_eq!(body_json(&requests[0])["refreshToken"], "refresh-1");
        assert_eq!(
            host.tokens(),
            Some((
                "access-2".to_owned(),
                "refresh-2".to_owned(),
                EXPIRES_2031_MS
            ))
        );
        assert_no_secrets(&frames, &["access-2", "refresh-2", "access-1", "refresh-1"]);

        host.clear_requests();
        host.push(503, Some("{}"));
        let transient = send_raw(command_kind::SESSION_REFRESH, 82, b"");
        assert_eq!(
            frame_kinds(&transient),
            vec![event_kind::SESSION_AUTH, event_kind::COMMAND_COMPLETED]
        );
        assert_eq!(auth_result(&transient)["status"], "rejected");
        assert_eq!(auth_result(&transient)["errorCode"], "unavailable");
        assert_eq!(
            host.tokens(),
            Some((
                "access-2".to_owned(),
                "refresh-2".to_owned(),
                EXPIRES_2031_MS
            ))
        );

        host.clear_requests();
        host.push(401, Some(r#"{"error":"refresh revoked"}"#));
        let cleared = send_raw(command_kind::SESSION_REFRESH, 83, b"");
        assert_eq!(
            frame_kinds(&cleared),
            vec![
                event_kind::SESSION_STATE,
                event_kind::SESSION_AUTH,
                event_kind::COMMAND_COMPLETED
            ]
        );
        assert_eq!(
            frames_of(&cleared, event_kind::SESSION_STATE)[0]["status"],
            "anonymous"
        );
        assert_eq!(auth_result(&cleared)["status"], "rejected");
        assert_eq!(auth_result(&cleared)["errorCode"], "invalidCredentials");
        assert_eq!(host.tokens(), None);
        assert_eq!(host.clear_count(), 1);

        let before = host.requests().len();
        let anonymous = send_raw(command_kind::SESSION_REFRESH, 84, b"");
        assert_eq!(auth_result(&anonymous)["errorCode"], "invalidCredentials");
        assert_eq!(host.requests().len(), before);

        let invalid = send_raw(command_kind::SESSION_REFRESH, 85, b"{}");
        assert_eq!(frame_kinds(&invalid), vec![event_kind::COMMAND_COMPLETED]);
        let completion = completion_for(&invalid, 85).expect("completion");
        assert_eq!(completion["status"], "rejected");
        assert_eq!(completion["errorCode"], FFI_INVALID_ARGUMENT);
    });
}

#[test]
fn a_401_refresh_with_a_failed_token_clear_blocks_restore_across_handshakes() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        host.preload_tokens("access-stored", "refresh-stored", EXPIRES_2100_MS);
        assert_eq!(handshake(1), FFI_OK);
        let _ = poll_frames();
        assert_eq!(session_state_json()["status"], "authenticated");

        host.set_fail_clear(true);
        host.push(401, Some("{}"));
        let refreshed = send_raw(command_kind::SESSION_REFRESH, 11, b"");
        assert_eq!(
            frame_kinds(&refreshed),
            vec![
                event_kind::SESSION_STATE,
                event_kind::SESSION_AUTH,
                event_kind::COMMAND_COMPLETED
            ]
        );
        assert_eq!(
            frames_of(&refreshed, event_kind::SESSION_STATE)[0]["status"],
            "anonymous"
        );
        assert_eq!(auth_result(&refreshed)["status"], "rejected");
        assert_eq!(auth_result(&refreshed)["errorCode"], "unavailable");
        assert_eq!(
            completion_for(&refreshed, 11).expect("completion")["status"],
            "ok"
        );
        assert_eq!(
            host.tokens(),
            Some((
                "access-stored".to_owned(),
                "refresh-stored".to_owned(),
                EXPIRES_2100_MS
            ))
        );

        // While the host store still holds the leftover pair, a handshake must not restore it.
        assert_eq!(handshake(12), FFI_OK);
        let frames = poll_frames();
        let state = frames
            .iter()
            .find(|(kind, _, _)| *kind == event_kind::SESSION_STATE)
            .expect("state event");
        assert_eq!(state.2["status"], "anonymous");
        assert_eq!(
            host.tokens().map(|tokens| tokens.0),
            Some("access-stored".to_owned())
        );

        // Once the host store is reachable, the handshake retries the clear and stays anonymous.
        host.set_fail_clear(false);
        assert_eq!(handshake(13), FFI_OK);
        let frames = poll_frames();
        let state = frames
            .iter()
            .find(|(kind, _, _)| *kind == event_kind::SESSION_STATE)
            .expect("state event");
        assert_eq!(state.2["status"], "anonymous");
        assert_eq!(host.tokens(), None);
        assert_eq!(host.clear_count(), 1);
    });
}

#[test]
fn concurrent_session_refresh_coalesces_into_one_rotation() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2030, false)),
        );
        let _ = send(
            command_kind::SESSION_SIGN_IN,
            90,
            &json!({"identifier": "user@example.com", "password": "pw"}),
        );
        host.clear_requests();
        host.push(
            200,
            Some(&login_body("access-2", "refresh-2", EXPIRES_2031, false)),
        );
        let release = host.gate();
        assert_eq!(command(command_kind::SESSION_REFRESH, 91, b""), FFI_OK);
        wait_until("the first refresh reaches the host", || {
            host.requests()
                .iter()
                .any(|request| request.path_and_query == "/api/auth/refresh")
        });
        assert_eq!(command(command_kind::SESSION_REFRESH, 92, b""), FFI_OK);
        let _ = release.send(());

        let mut frames: Vec<Frame> = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while completion_for(&frames, 91).is_none() || completion_for(&frames, 92).is_none() {
            frames.extend(poll_frames());
            assert!(
                Instant::now() < deadline,
                "both refreshes did not complete: {frames:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        let auths = frames_of(&frames, event_kind::SESSION_AUTH);
        assert_eq!(auths.len(), 2);
        for auth in &auths {
            assert_eq!(auth["status"], "authenticated");
        }
        assert_eq!(
            frames_of(&frames, event_kind::SESSION_STATE).len(),
            1,
            "the coalesced refresh does not change the state twice"
        );
        let refreshes = host
            .requests()
            .into_iter()
            .filter(|request| request.path_and_query == "/api/auth/refresh")
            .count();
        assert_eq!(refreshes, 1, "the refresh token is rotated once");
        assert_eq!(
            host.tokens(),
            Some((
                "access-2".to_owned(),
                "refresh-2".to_owned(),
                EXPIRES_2031_MS
            ))
        );
    });
}

#[test]
fn api_request_attaches_bearer_and_dpop_and_allowlists_headers() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2100, false)),
        );
        let _ = send(
            command_kind::SESSION_SIGN_IN,
            100,
            &json!({"identifier": "user@example.com", "password": "pw"}),
        );
        host.clear_requests();
        host.set_dpop(true);
        host.push_headers(
            200,
            &[
                ("content-type", "application/json"),
                ("cache-control", "max-age=5"),
                ("etag", "\"abc\""),
                ("x-request-id", "req-1"),
                ("retry-after", "7"),
                ("set-cookie", "session=secret"),
                ("authorization", "Bearer server-secret"),
            ],
            Some(r#"{"ok":true}"#),
        );
        let frames = send(
            command_kind::API_REQUEST,
            101,
            &json!({
                "requestId": 101,
                "method": "GET",
                "pathAndQuery": "/api/auth/me?x=1",
                "body": null,
            }),
        );
        assert_eq!(
            frame_kinds(&frames),
            vec![event_kind::API_RESPONSE, event_kind::COMMAND_COMPLETED]
        );
        let response = frames_of(&frames, event_kind::API_RESPONSE)[0];
        assert_eq!(response["requestId"], 101);
        assert_eq!(response["status"], 200);
        assert_eq!(response["body"], r#"{"ok":true}"#);
        assert_eq!(
            response["headers"]
                .as_object()
                .expect("headers object")
                .len(),
            5
        );
        assert_eq!(response["headers"]["contentType"], "application/json");
        assert_eq!(response["headers"]["cacheControl"], "max-age=5");
        assert_eq!(response["headers"]["etag"], "\"abc\"");
        assert_eq!(response["headers"]["requestId"], "req-1");
        assert_eq!(response["headers"]["retryAfter"], "7");
        let serialized = serde_json::to_string(response).expect("response JSON");
        assert!(!serialized.contains("set-cookie"));
        assert!(!serialized.contains("server-secret"));
        assert_eq!(
            completion_for(&frames, 101).expect("completion")["status"],
            "ok"
        );
        let requests = host.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, "GET");
        assert_eq!(requests[0].path_and_query, "/api/auth/me?x=1");
        assert_eq!(
            requests[0].headers.get("authorization").map(String::as_str),
            Some("Bearer access-1")
        );
        assert_eq!(
            requests[0].headers.get("dpop").map(String::as_str),
            Some("proof:GET:/api/auth/me?x=1:true")
        );
        assert!(!requests[0].headers.contains_key("content-type"));
        assert_eq!(requests[0].body, None);
        assert_no_secrets(&frames, &["access-1", "refresh-1"]);
        assert_eq!(host.dpop_requests().len(), 1);
        assert_eq!(
            host.dpop_requests()[0].access_token.as_deref(),
            Some("access-1")
        );

        host.clear_requests();
        host.push(200, None);
        let post_payload = json!({
            "requestId": 102,
            "method": "POST",
            "pathAndQuery": "/api/social/posts",
            "body": "{\"text\":\"hi\"}",
        });
        let frames = send(command_kind::API_REQUEST, 102, &post_payload);
        let response = frames_of(&frames, event_kind::API_RESPONSE)[0];
        assert!(response["body"].is_null());
        for key in [
            "cacheControl",
            "contentType",
            "etag",
            "requestId",
            "retryAfter",
        ] {
            assert!(
                response["headers"][key].is_null(),
                "{key} must be explicit null"
            );
        }
        let requests = host.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, "POST");
        assert_eq!(
            requests[0].headers.get("content-type").map(String::as_str),
            Some("application/json")
        );
        assert_eq!(requests[0].body.as_deref(), Some("{\"text\":\"hi\"}"));

        let replay_bytes = serde_json::to_vec(&post_payload).expect("payload JSON");
        assert_eq!(
            command(command_kind::API_REQUEST, 102, &replay_bytes),
            FFI_OK
        );
        let replay = poll_frames();
        assert_eq!(
            frame_kinds(&replay),
            vec![event_kind::API_RESPONSE, event_kind::COMMAND_COMPLETED]
        );
        assert_eq!(
            replay[0].2,
            frames_of(&frames, event_kind::API_RESPONSE)[0].clone()
        );
        assert_eq!(host.requests().len(), 1, "a replay never reaches the host");
    });
}

#[test]
fn api_request_refreshes_proactively_and_retries_once_on_401() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body(
                "access-old",
                "refresh-old",
                EXPIRES_2000,
                false,
            )),
        );
        let _ = send(
            command_kind::SESSION_SIGN_IN,
            110,
            &json!({"identifier": "user@example.com", "password": "pw"}),
        );
        host.clear_requests();

        host.push(
            200,
            Some(&login_body(
                "access-new",
                "refresh-new",
                EXPIRES_2100,
                false,
            )),
        );
        host.push(200, Some(r#"{"me":true}"#));
        let frames = send(
            command_kind::API_REQUEST,
            111,
            &json!({
                "requestId": 111,
                "method": "GET",
                "pathAndQuery": "/api/auth/me",
                "body": null,
            }),
        );
        assert_eq!(
            frame_kinds(&frames),
            vec![
                event_kind::SESSION_STATE,
                event_kind::API_RESPONSE,
                event_kind::COMMAND_COMPLETED
            ]
        );
        assert_eq!(
            frames_of(&frames, event_kind::SESSION_STATE)[0]["expiresAtMs"].as_u64(),
            Some(EXPIRES_2100_MS)
        );
        assert_eq!(
            frames_of(&frames, event_kind::API_RESPONSE)[0]["status"],
            200
        );
        let requests = host.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].path_and_query, "/api/auth/refresh");
        assert_eq!(body_json(&requests[0])["refreshToken"], "refresh-old");
        assert_eq!(requests[1].path_and_query, "/api/auth/me");
        assert_eq!(
            requests[1].headers.get("authorization").map(String::as_str),
            Some("Bearer access-new")
        );
        assert_eq!(
            host.tokens(),
            Some((
                "access-new".to_owned(),
                "refresh-new".to_owned(),
                EXPIRES_2100_MS
            ))
        );
        assert_no_secrets(
            &frames,
            &["access-old", "refresh-old", "access-new", "refresh-new"],
        );

        host.clear_requests();
        host.push(401, Some(r#"{"error":"expired"}"#));
        host.push(
            200,
            Some(&login_body("access-3", "refresh-3", EXPIRES_2031, false)),
        );
        host.push(200, Some(r#"{"ok":1}"#));
        let frames = send(
            command_kind::API_REQUEST,
            112,
            &json!({
                "requestId": 112,
                "method": "GET",
                "pathAndQuery": "/api/auth/me",
                "body": null,
            }),
        );
        assert_eq!(
            frame_kinds(&frames),
            vec![
                event_kind::SESSION_STATE,
                event_kind::API_RESPONSE,
                event_kind::COMMAND_COMPLETED
            ]
        );
        assert_eq!(
            frames_of(&frames, event_kind::API_RESPONSE)[0]["status"],
            200
        );
        let requests = host.requests();
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[0].path_and_query, "/api/auth/me");
        assert_eq!(
            requests[0].headers.get("authorization").map(String::as_str),
            Some("Bearer access-new")
        );
        assert_eq!(requests[1].path_and_query, "/api/auth/refresh");
        assert_eq!(body_json(&requests[1])["refreshToken"], "refresh-new");
        assert_eq!(requests[2].path_and_query, "/api/auth/me");
        assert_eq!(
            requests[2].headers.get("authorization").map(String::as_str),
            Some("Bearer access-3")
        );

        host.clear_requests();
        host.push(401, Some("{}"));
        host.push(401, Some(r#"{"error":"revoked"}"#));
        let frames = send(
            command_kind::API_REQUEST,
            113,
            &json!({
                "requestId": 113,
                "method": "GET",
                "pathAndQuery": "/api/auth/me",
                "body": null,
            }),
        );
        assert_eq!(
            frame_kinds(&frames),
            vec![
                event_kind::SESSION_STATE,
                event_kind::API_RESPONSE,
                event_kind::COMMAND_COMPLETED
            ]
        );
        assert_eq!(
            frames_of(&frames, event_kind::SESSION_STATE)[0]["status"],
            "anonymous"
        );
        assert_eq!(
            frames_of(&frames, event_kind::API_RESPONSE)[0]["status"],
            401
        );
        assert_eq!(host.tokens(), None);
        let requests = host.requests();
        assert_eq!(requests.len(), 2, "no retry after an invalid refresh");
        assert_eq!(requests[1].path_and_query, "/api/auth/refresh");

        host.clear_requests();
        host.push(200, Some("{}"));
        let frames = send(
            command_kind::API_REQUEST,
            114,
            &json!({
                "requestId": 114,
                "method": "GET",
                "pathAndQuery": "/api/auth/me",
                "body": null,
            }),
        );
        assert_eq!(
            frames_of(&frames, event_kind::API_RESPONSE)[0]["status"],
            200
        );
        let requests = host.requests();
        assert_eq!(requests.len(), 1);
        assert!(!requests[0].headers.contains_key("authorization"));
    });
}

#[test]
fn api_upload_and_download_stream_through_host_transfer() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2100, false)),
        );
        let _ = send(
            command_kind::SESSION_SIGN_IN,
            120,
            &json!({"identifier": "user@example.com", "password": "pw"}),
        );
        host.clear_requests();
        host.set_dpop(true);

        host.push_transfer(
            201,
            &[
                ("content-type", "application/json"),
                ("x-request-id", "up-1"),
            ],
            Some("{\"mediaAssetUuid\":\"asset-1\"}"),
        );
        let upload = send(
            command_kind::API_UPLOAD,
            121,
            &json!({
                "requestId": 121,
                "method": "POST",
                "pathAndQuery": "/api/auth/profile/avatar",
                "fileHandle": "sandbox://tmp/avatar-1",
                "metadata": {
                    "contentType": "image/png",
                    "contentLength": 1234,
                    "fileName": "avatar.png",
                },
            }),
        );
        assert_eq!(
            frame_kinds(&upload),
            vec![event_kind::API_RESPONSE, event_kind::COMMAND_COMPLETED]
        );
        let response = frames_of(&upload, event_kind::API_RESPONSE)[0];
        assert_eq!(response["requestId"], 121);
        assert_eq!(response["status"], 201);
        assert_eq!(
            response["body"].as_str(),
            Some("{\"mediaAssetUuid\":\"asset-1\"}")
        );
        assert_eq!(response["headers"]["contentType"], "application/json");
        assert_eq!(response["headers"]["requestId"], "up-1");
        let transfers = host.transfers();
        assert_eq!(transfers.len(), 1);
        let transfer = &transfers[0];
        assert_eq!(
            serde_json::to_value(transfer).expect("transfer JSON")["direction"],
            "upload"
        );
        assert_eq!(transfer.method, "POST");
        assert_eq!(transfer.path_and_query, "/api/auth/profile/avatar");
        assert_eq!(transfer.file_handle, "sandbox://tmp/avatar-1");
        assert_eq!(transfer.metadata.content_type.as_deref(), Some("image/png"));
        assert_eq!(transfer.metadata.content_length, Some(1234));
        assert_eq!(transfer.metadata.file_name.as_deref(), Some("avatar.png"));
        assert_eq!(
            transfer.headers.get("authorization").map(String::as_str),
            Some("Bearer access-1")
        );
        assert_eq!(
            transfer.headers.get("dpop").map(String::as_str),
            Some("proof:POST:/api/auth/profile/avatar:true")
        );
        assert!(
            serde_json::to_value(transfer)
                .expect("transfer JSON")
                .get("body")
                .is_none(),
            "no file bytes in the transfer request"
        );
        assert!(
            host.requests().is_empty(),
            "transfers never use http_execute"
        );

        host.push_transfer(
            200,
            &[
                ("content-type", "application/octet-stream"),
                ("etag", "\"dl\""),
            ],
            Some("downloaded-file-bytes"),
        );
        let download = send(
            command_kind::API_DOWNLOAD,
            122,
            &json!({
                "requestId": 122,
                "method": "GET",
                "pathAndQuery": "/api/files/abc",
                "fileHandle": "sandbox://tmp/file-2",
                "metadata": {
                    "contentType": null,
                    "contentLength": null,
                    "fileName": null,
                },
            }),
        );
        let response = frames_of(&download, event_kind::API_RESPONSE)[0];
        assert_eq!(response["requestId"], 122);
        assert_eq!(response["status"], 200);
        assert!(response["body"].is_null());
        assert_eq!(
            response["headers"]["contentType"],
            "application/octet-stream"
        );
        assert_eq!(response["headers"]["etag"], "\"dl\"");
        let serialized = serde_json::to_string(response).expect("response JSON");
        assert!(!serialized.contains("downloaded-file-bytes"));
        let transfers = host.transfers();
        assert_eq!(transfers.len(), 2);
        let transfer = &transfers[1];
        assert_eq!(
            serde_json::to_value(transfer).expect("transfer JSON")["direction"],
            "download"
        );
        assert_eq!(transfer.method, "GET");
        assert_eq!(transfer.path_and_query, "/api/files/abc");
        assert_eq!(transfer.file_handle, "sandbox://tmp/file-2");
        assert_eq!(transfer.metadata.content_length, None);
        assert_eq!(host.dpop_requests().len(), 2);
        assert_no_secrets(&upload, &["access-1", "refresh-1"]);
        assert_no_secrets(&download, &["access-1", "refresh-1"]);
    });
}

#[test]
fn api_host_protocol_and_oversize_failures_are_closed_codes() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        let api_payload = |request_id: u64| {
            json!({
                "requestId": request_id,
                "method": "GET",
                "pathAndQuery": "/api/auth/me",
                "body": null,
            })
        };

        host.push_headers(999, &[], Some("{}"));
        let frames = send(command_kind::API_REQUEST, 130, &api_payload(130));
        assert_eq!(frame_kinds(&frames), vec![event_kind::COMMAND_COMPLETED]);
        let completion = completion_for(&frames, 130).expect("completion");
        assert_eq!(completion["status"], "rejected");
        assert_eq!(completion["errorCode"], FFI_HOST_ERROR);

        let long_etag = "e".repeat(513);
        host.push_headers(200, &[("etag", long_etag.as_str())], Some("{}"));
        let frames = send(command_kind::API_REQUEST, 131, &api_payload(131));
        assert!(frames_of(&frames, event_kind::API_RESPONSE).is_empty());
        let completion = completion_for(&frames, 131).expect("completion");
        assert_eq!(completion["errorCode"], FFI_HOST_ERROR);

        let huge = "a".repeat(crate::FFI_MAX_PAYLOAD + 1);
        host.push(200, Some(&huge));
        let frames = send(command_kind::API_REQUEST, 132, &api_payload(132));
        assert!(frames_of(&frames, event_kind::API_RESPONSE).is_empty());
        let completion = completion_for(&frames, 132).expect("completion");
        assert_eq!(completion["status"], "rejected");
        assert_eq!(completion["errorCode"], FFI_PAYLOAD_TOO_LARGE);

        host.push_transfer_error(HostError::Timeout);
        let frames = send(
            command_kind::API_UPLOAD,
            133,
            &json!({
                "requestId": 133,
                "method": "POST",
                "pathAndQuery": "/api/files/upload",
                "fileHandle": "sandbox://tmp/file",
                "metadata": {
                    "contentType": "text/plain",
                    "contentLength": 3,
                    "fileName": "a.txt",
                },
            }),
        );
        assert!(frames_of(&frames, event_kind::API_RESPONSE).is_empty());
        let completion = completion_for(&frames, 133).expect("completion");
        assert_eq!(completion["status"], "rejected");
        assert_eq!(completion["errorCode"], FFI_HOST_ERROR);
    });
}

#[test]
fn commands_without_host_services_fail_with_the_host_error_code() {
    scoped(|| {
        ready();
        let frames = send(
            command_kind::SESSION_SIGN_IN,
            140,
            &json!({"identifier": "user@example.com", "password": "pw"}),
        );
        assert_eq!(frame_kinds(&frames), vec![event_kind::COMMAND_COMPLETED]);
        let completion = completion_for(&frames, 140).expect("completion");
        assert_eq!(completion["status"], "rejected");
        assert_eq!(completion["errorCode"], FFI_HOST_ERROR);

        let frames = send(
            command_kind::API_REQUEST,
            141,
            &json!({
                "requestId": 141,
                "method": "GET",
                "pathAndQuery": "/api/auth/me",
                "body": null,
            }),
        );
        assert_eq!(frame_kinds(&frames), vec![event_kind::COMMAND_COMPLETED]);
        let completion = completion_for(&frames, 141).expect("completion");
        assert_eq!(completion["status"], "rejected");
        assert_eq!(completion["errorCode"], FFI_HOST_ERROR);
    });
}

#[test]
fn session_host_storage_and_protocol_failures_are_closed() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        let sign_in = |request_id: u64| {
            send(
                command_kind::SESSION_SIGN_IN,
                request_id,
                &json!({"identifier": "user@example.com", "password": "pw"}),
            )
        };

        host.push_error(HostError::Timeout);
        let timeout = sign_in(150);
        assert_eq!(
            frame_kinds(&timeout),
            vec![event_kind::SESSION_AUTH, event_kind::COMMAND_COMPLETED]
        );
        assert_eq!(auth_result(&timeout)["status"], "rejected");
        assert_eq!(auth_result(&timeout)["errorCode"], "unavailable");

        host.push_headers(999, &[], Some("{}"));
        let protocol = sign_in(151);
        assert_eq!(frame_kinds(&protocol), vec![event_kind::COMMAND_COMPLETED]);
        let completion = completion_for(&protocol, 151).expect("completion");
        assert_eq!(completion["errorCode"], FFI_HOST_ERROR);

        host.push(200, Some("not-json"));
        let malformed = sign_in(152);
        assert_eq!(frame_kinds(&malformed), vec![event_kind::COMMAND_COMPLETED]);
        assert_eq!(
            completion_for(&malformed, 152).expect("completion")["errorCode"],
            FFI_HOST_ERROR
        );

        host.set_fail_store(true);
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2030, false)),
        );
        let store_failed = sign_in(153);
        assert_eq!(
            frame_kinds(&store_failed),
            vec![event_kind::SESSION_AUTH, event_kind::COMMAND_COMPLETED]
        );
        assert_eq!(auth_result(&store_failed)["status"], "rejected");
        assert_eq!(auth_result(&store_failed)["errorCode"], "unavailable");
        assert_eq!(host.tokens(), None);
    });
}

#[test]
fn session_and_api_commands_validate_their_payloads() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        assert_eq!(
            command(
                command_kind::SESSION_SIGN_IN,
                160,
                br#"{"identifier":"a@b.c","password":"pw"}"#
            ),
            FFI_NOT_HANDSHAKED
        );
        ready();
        let cases: &[(u32, u64, &[u8])] = &[
            (command_kind::SESSION_SIGN_IN, 161, b"not json"),
            (
                command_kind::SESSION_SIGN_IN,
                162,
                br#"{"identifier":"a@b.c"}"#,
            ),
            (
                command_kind::SESSION_SIGN_IN,
                163,
                br#"{"identifier":"a@b.c","password":"pw","extra":true}"#,
            ),
            (
                command_kind::SESSION_TWO_FACTOR_PASSWORD,
                164,
                br#"{"password":""}"#,
            ),
            (
                command_kind::SESSION_REGISTER,
                165,
                br#"{"email":"a@b.c"}"#,
            ),
            (
                command_kind::SESSION_COMPLETE_PROFILE,
                166,
                br#"{"displayName":"Ada"}"#,
            ),
            (
                command_kind::API_REQUEST,
                167,
                br#"{"requestId":999,"method":"GET","pathAndQuery":"/api/auth/me","body":null}"#,
            ),
            (
                command_kind::API_REQUEST,
                168,
                br#"{"requestId":168,"method":"TRACE","pathAndQuery":"/api/auth/me","body":null}"#,
            ),
            (
                command_kind::API_REQUEST,
                169,
                br#"{"requestId":169,"method":"GET","pathAndQuery":"https://evil.example/api/auth/me","body":null}"#,
            ),
            (
                command_kind::API_UPLOAD,
                170,
                br#"{"requestId":170,"method":"POST","pathAndQuery":"/api/x","fileHandle":"","metadata":{"contentType":null,"contentLength":null,"fileName":null}}"#,
            ),
            (
                command_kind::API_UPLOAD,
                171,
                br#"{"requestId":171,"method":"POST","pathAndQuery":"/api/x","fileHandle":"h","metadata":{"contentLength":-1,"contentType":null,"fileName":null}}"#,
            ),
            (
                command_kind::API_DOWNLOAD,
                172,
                br#"{"requestId":172,"method":"GET","pathAndQuery":"/api/x","fileHandle":"h","metadata":{"contentType":null,"contentLength":null,"fileName":null},"extra":1}"#,
            ),
        ];
        for (kind, request_id, payload) in cases {
            assert_eq!(
                command(*kind, *request_id, payload),
                FFI_OK,
                "kind {kind} id {request_id}"
            );
            let frames = wait_for_completion(*request_id);
            assert_eq!(
                frame_kinds(&frames),
                vec![event_kind::COMMAND_COMPLETED],
                "kind {kind} id {request_id}"
            );
            let completion = completion_for(&frames, *request_id).expect("completion");
            assert_eq!(completion["status"], "rejected");
            assert_eq!(
                completion["errorCode"], FFI_INVALID_ARGUMENT,
                "kind {kind} id {request_id}"
            );
        }
        assert!(host.requests().is_empty());
        assert!(host.transfers().is_empty());
    });
}

#[test]
fn a_cancelled_session_command_completes_cancelled_without_typed_result() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body(
                "access-cancel",
                "refresh-cancel",
                EXPIRES_2030,
                false,
            )),
        );
        let release = host.gate();
        let payload =
            serde_json::to_vec(&json!({"identifier": "user@example.com", "password": "pw-secret"}))
                .expect("payload JSON");
        assert_eq!(
            command(command_kind::SESSION_SIGN_IN, 180, &payload),
            FFI_OK
        );
        wait_until("sign_in to reach the host", || !host.requests().is_empty());
        assert_eq!(flora_ffi_cancel(180), FFI_OK);
        let _ = release.send(());
        let frames = wait_for_completion(180);
        assert!(frames_of(&frames, event_kind::SESSION_AUTH).is_empty());
        assert!(frames_of(&frames, event_kind::SESSION_STATE).is_empty());
        let completion = completion_for(&frames, 180).expect("completion");
        assert_eq!(completion["status"], "cancelled");
        assert!(completion["errorCode"].is_null());
        assert_eq!(host.tokens(), None);
    });
}

#[test]
fn session_commands_share_the_inflight_limit_and_cancel_drains_it() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2030, false)),
        );
        let release = host.gate();
        let payload =
            serde_json::to_vec(&json!({"identifier": "user@example.com", "password": "pw"}))
                .expect("payload JSON");
        for request_id in 190..198 {
            assert_eq!(
                command(command_kind::SESSION_SIGN_IN, request_id, &payload),
                FFI_OK
            );
        }
        assert_eq!(
            command(command_kind::SESSION_SIGN_IN, 198, &payload),
            FFI_BACKPRESSURE
        );
        wait_until("the first sign_in to reach the host", || {
            !host.requests().is_empty()
        });
        for request_id in 190..198 {
            assert_eq!(flora_ffi_cancel(request_id), FFI_OK);
        }
        let _ = release.send(());
        let mut frames: Vec<Frame> = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            frames.extend(poll_frames());
            let completed = (190..198)
                .filter(|request_id| completion_for(&frames, *request_id).is_some())
                .count();
            if completed == 8 {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "only {completed} cancelled completions: {frames:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        for request_id in 190..198 {
            let completion = completion_for(&frames, request_id).expect("completion");
            assert_eq!(completion["status"], "cancelled");
        }
        assert!(frames_of(&frames, event_kind::SESSION_AUTH).is_empty());
        assert!(frames_of(&frames, event_kind::SESSION_STATE).is_empty());
        assert_eq!(host.tokens(), None);
    });
}

#[test]
fn a_completed_session_request_id_replays_typed_events_and_completion() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2030, false)),
        );
        let payload =
            serde_json::to_vec(&json!({"identifier": "user@example.com", "password": "pw-secret"}))
                .expect("payload JSON");
        assert_eq!(
            command(command_kind::SESSION_SIGN_IN, 200, &payload),
            FFI_OK
        );
        let first = wait_for_completion(200);
        assert_eq!(
            frame_kinds(&first),
            vec![
                event_kind::SESSION_STATE,
                event_kind::SESSION_AUTH,
                event_kind::COMMAND_COMPLETED
            ]
        );
        assert_eq!(host.requests().len(), 1);

        assert_eq!(
            command(
                command_kind::SESSION_SIGN_IN,
                200,
                br#"{"identifier":"other@example.com","password":"other"}"#
            ),
            FFI_OK
        );
        let replay = poll_frames();
        assert_eq!(
            frame_kinds(&replay),
            vec![
                event_kind::SESSION_STATE,
                event_kind::SESSION_AUTH,
                event_kind::COMMAND_COMPLETED
            ]
        );
        assert_eq!(replay[0].2, first[0].2);
        assert_eq!(replay[1].2, first[1].2);
        assert_eq!(replay[2].2, first[2].2);
        assert_eq!(host.requests().len(), 1, "a replay never reaches the host");
    });
}

#[test]
fn a_handshake_restores_the_host_token_pair_and_sign_out_clears_it() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        host.preload_tokens("access-stored", "refresh-stored", EXPIRES_2100_MS);
        assert_eq!(handshake(1), FFI_OK);
        let ready_frames = poll_frames();
        let state = ready_frames
            .iter()
            .find(|(kind, _, _)| *kind == event_kind::SESSION_STATE)
            .expect("state event");
        assert_eq!(state.2["status"], "authenticated");
        assert_eq!(state.2["expiresAtMs"].as_u64(), Some(EXPIRES_2100_MS));
        assert_eq!(state.2["requiresProfileCompletion"], false);
        assert_eq!(state.2["twoFactorEnabled"], false);

        host.clear_requests();
        host.push(200, Some("{}"));
        let frames = send(
            command_kind::API_REQUEST,
            210,
            &json!({
                "requestId": 210,
                "method": "GET",
                "pathAndQuery": "/api/auth/me",
                "body": null,
            }),
        );
        assert_eq!(
            host.requests()[0]
                .headers
                .get("authorization")
                .map(String::as_str),
            Some("Bearer access-stored")
        );
        assert_no_secrets(&frames, &["access-stored", "refresh-stored"]);

        let signed_out = send_raw(command_kind::SESSION_SIGN_OUT, 211, b"");
        assert_eq!(
            frame_kinds(&signed_out),
            vec![event_kind::SESSION_STATE, event_kind::COMMAND_COMPLETED]
        );
        assert_eq!(
            frames_of(&signed_out, event_kind::SESSION_STATE)[0]["status"],
            "anonymous"
        );
        assert_eq!(
            completion_for(&signed_out, 211).expect("completion")["status"],
            "ok"
        );
        assert_eq!(host.tokens(), None);
        assert_eq!(host.clear_count(), 1);

        host.clear_requests();
        host.push(200, Some("{}"));
        let frames = send(
            command_kind::API_REQUEST,
            212,
            &json!({
                "requestId": 212,
                "method": "GET",
                "pathAndQuery": "/api/auth/me",
                "body": null,
            }),
        );
        assert_eq!(
            frames_of(&frames, event_kind::API_RESPONSE)[0]["status"],
            200
        );
        assert!(!host.requests()[0].headers.contains_key("authorization"));

        host.set_fail_clear(true);
        let failed = send_raw(command_kind::SESSION_SIGN_OUT, 213, b"");
        assert_eq!(
            frame_kinds(&failed),
            vec![event_kind::SESSION_STATE, event_kind::COMMAND_COMPLETED]
        );
        let completion = completion_for(&failed, 213).expect("completion");
        assert_eq!(completion["status"], "rejected");
        assert_eq!(completion["errorCode"], FFI_HOST_ERROR);
    });
}

#[test]
fn a_host_token_load_failure_leaves_the_session_anonymous() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        host.set_fail_load(true);
        host.preload_tokens("access-stored", "refresh-stored", EXPIRES_2100_MS);
        assert_eq!(handshake(1), FFI_OK);
        let frames = poll_frames();
        let state = frames
            .iter()
            .find(|(kind, _, _)| *kind == event_kind::SESSION_STATE)
            .expect("state event");
        assert_eq!(state.2["status"], "anonymous");

        host.clear_requests();
        host.push(200, Some("{}"));
        let frames = send(
            command_kind::API_REQUEST,
            220,
            &json!({
                "requestId": 220,
                "method": "GET",
                "pathAndQuery": "/api/auth/me",
                "body": null,
            }),
        );
        assert_eq!(
            frames_of(&frames, event_kind::API_RESPONSE)[0]["status"],
            200
        );
        assert!(!host.requests()[0].headers.contains_key("authorization"));
    });
}

#[test]
fn epoch_check_uses_the_installed_host_http_boundary_and_falls_back_to_the_raw_route() {
    scoped(|| {
        let host = FakeHost::new();
        host.set_dpop(true);
        host.preload_tokens("access-1", "refresh-1", EXPIRES_2100_MS);
        host.install();
        ready();
        host.push(404, None);
        host.push(
            200,
            Some(r#"{"currentEpoch":5,"currentSequence":0,"reUnlockRequired":true}"#),
        );
        let frames = send_raw(
            command_kind::FSCP_CHECK_EPOCH,
            31,
            br#"{"lastEpoch":3,"lastSequence":7}"#,
        );
        assert!(
            frames_of(&frames, event_kind::TRANSPORT_REQUEST).is_empty(),
            "the installed host HTTP executor answers the FSCP seam in-core"
        );
        let requests = host.requests();
        let routes: Vec<(&str, &str)> = requests
            .iter()
            .map(|request| (request.method.as_str(), request.path_and_query.as_str()))
            .collect();
        assert_eq!(
            routes,
            vec![
                ("POST", "/api/fscp/epoch-check"),
                ("POST", "/fscp/epoch-check"),
            ]
        );
        for request in &requests {
            assert_eq!(
                request.headers.get("authorization").map(String::as_str),
                Some("Bearer access-1")
            );
            assert_eq!(
                request.headers.get("content-type").map(String::as_str),
                Some("application/json")
            );
            assert_eq!(
                request.headers.get("dpop").map(String::as_str),
                Some(format!("proof:{}:{}:true", request.method, request.path_and_query).as_str())
            );
            let body: Value =
                serde_json::from_str(request.body.as_deref().expect("epoch-check body"))
                    .expect("JSON body");
            assert_eq!(body, json!({"lastEpoch": 3, "lastSequence": 7}));
        }
        let epoch = frames_of(&frames, event_kind::FSCP_EPOCH);
        assert_eq!(epoch.len(), 1);
        assert_eq!(epoch[0]["status"], "reUnlockRequired");
        assert_eq!(epoch[0]["epoch"], 5);
        assert_eq!(
            completion_for(&frames, 31).expect("completion")["status"],
            "ok"
        );
    });
}

#[test]
fn resolve_uses_the_installed_host_http_boundary_without_transport_events() {
    scoped(|| {
        let host = FakeHost::new();
        host.set_dpop(true);
        host.preload_tokens("access-1", "refresh-1", EXPIRES_2100_MS);
        host.install();
        ready();
        host.push(200, Some(r#"{"state":"ready","freeze":false}"#));
        host.push(404, Some("null"));
        let frames = send_raw(
            command_kind::FSCP_RESOLVE,
            21,
            br#"{"ownerUserUuid":"4d0f1e2a-3b4c-4d5e-9f60-718293a4b5c6","accountPassword":null,"preferBackupOverLocal":true,"forceRestoreFromBackupOnLogin":false}"#,
        );
        assert!(
            frames_of(&frames, event_kind::TRANSPORT_REQUEST).is_empty(),
            "the installed host HTTP executor answers the FSCP seam in-core"
        );
        let requests = host.requests();
        assert!(!requests.is_empty());
        assert_eq!(requests[0].method, "GET");
        assert_eq!(requests[0].path_and_query, "/api/messaging/e2e/state");
        assert!(requests[0].body.is_none());
        assert!(!requests[0].headers.contains_key("content-type"));
        assert_eq!(
            requests[0].headers.get("authorization").map(String::as_str),
            Some("Bearer access-1")
        );
        assert_eq!(
            requests[0].headers.get("dpop").map(String::as_str),
            Some("proof:GET:/api/messaging/e2e/state:true")
        );
        let bootstrap = frames_of(&frames, event_kind::FSCP_BOOTSTRAP);
        assert_eq!(bootstrap.len(), 1);
        assert_eq!(
            completion_for(&frames, 21).expect("completion")["status"],
            "ok"
        );
    });
}

#[test]
fn sign_out_with_wipe_clears_host_tokens_on_the_worker() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2100, false)),
        );
        let _ = send(
            command_kind::SESSION_SIGN_IN,
            230,
            &json!({"identifier": "user@example.com", "password": "pw"}),
        );
        assert_eq!(
            host.tokens().map(|tokens| tokens.0),
            Some("access-1".to_owned())
        );
        let wipe = serde_json::to_vec(&json!({"wipeLocalMaterial": true, "ownerUserUuid": null}))
            .expect("wipe JSON");
        assert_eq!(command(command_kind::SESSION_SIGN_OUT, 231, &wipe), FFI_OK);
        let frames = wait_for_completion(231);
        assert_eq!(
            frame_kinds(&frames),
            vec![event_kind::SESSION_STATE, event_kind::COMMAND_COMPLETED]
        );
        assert_eq!(
            frames_of(&frames, event_kind::SESSION_STATE)[0]["status"],
            "anonymous"
        );
        assert_eq!(
            completion_for(&frames, 231).expect("completion")["status"],
            "ok"
        );
        assert_eq!(host.tokens(), None);
        assert_eq!(host.clear_count(), 1);
    });
}

#[test]
fn a_duplicate_in_flight_wipe_sign_out_coalesces_without_new_events() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2100, false)),
        );
        let release = host.gate();
        let sign_in =
            serde_json::to_vec(&json!({"identifier": "user@example.com", "password": "pw"}))
                .expect("sign-in JSON");
        assert_eq!(
            command(command_kind::SESSION_SIGN_IN, 500, &sign_in),
            FFI_OK
        );
        wait_until("the sign_in to reach the host", || {
            !host.requests().is_empty()
        });

        let wipe = serde_json::to_vec(&json!({"wipeLocalMaterial": true, "ownerUserUuid": null}))
            .expect("wipe JSON");
        assert_eq!(command(command_kind::SESSION_SIGN_OUT, 501, &wipe), FFI_OK);
        let signed_out = poll_frames();
        assert_eq!(frame_kinds(&signed_out), vec![event_kind::SESSION_STATE]);
        assert_eq!(signed_out[0].2["status"], "anonymous");

        // The worker is still gated on the cancelled sign-in, so the wipe logout is in flight:
        // a duplicate id coalesces and emits nothing.
        assert_eq!(command(command_kind::SESSION_SIGN_OUT, 501, &wipe), FFI_OK);
        assert!(
            poll_frames().is_empty(),
            "a duplicate in-flight sign-out emits no state or completion"
        );

        let _ = release.send(());
        let completed = wait_for_completion(501);
        assert_eq!(
            completion_for(&completed, 501).expect("completion")["status"],
            "ok"
        );
        assert_eq!(host.clear_count(), 1);
        assert_eq!(host.tokens(), None);
    });
}

#[test]
fn a_sign_out_drops_replay_state_and_queued_events_of_the_ended_session() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2100, false)),
        );
        let _ = send(
            command_kind::SESSION_SIGN_IN,
            100,
            &json!({"identifier": "user@example.com", "password": "pw"}),
        );
        host.push(200, Some(r#"{"secret":"session-secret"}"#));
        let frames = send(
            command_kind::API_REQUEST,
            101,
            &json!({
                "requestId": 101,
                "method": "GET",
                "pathAndQuery": "/api/auth/me",
                "body": null,
            }),
        );
        assert_eq!(frames_of(&frames, event_kind::API_RESPONSE).len(), 1);
        assert_eq!(command(command_kind::BRIDGE_PING, 102, b""), FFI_OK);

        // sign_out must also drop the unpolled ping completion of the ended session.
        let signed_out = send_raw(command_kind::SESSION_SIGN_OUT, 103, b"");
        assert_eq!(
            frame_kinds(&signed_out),
            vec![event_kind::SESSION_STATE, event_kind::COMMAND_COMPLETED]
        );
        assert_no_secrets(&signed_out, &["session-secret", "access-1", "refresh-1"]);

        // The old request id replays nothing after logout, whatever kind is used.
        assert_eq!(command(999, 101, b""), FFI_UNSUPPORTED_KIND);
        assert!(poll_frames().is_empty());
        assert_eq!(command(command_kind::API_REQUEST, 101, b""), FFI_OK);
        let replay = poll_frames();
        assert!(frames_of(&replay, event_kind::API_RESPONSE).is_empty());
        assert_no_secrets(&replay, &["session-secret"]);
    });
}

#[test]
fn a_failed_logout_clear_keeps_the_session_anonymous_across_handshakes() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        host.preload_tokens("access-stored", "refresh-stored", EXPIRES_2100_MS);
        assert_eq!(handshake(1), FFI_OK);
        let _ = poll_frames();
        assert_eq!(session_state_json()["status"], "authenticated");

        host.set_fail_clear(true);
        let failed = send_raw(command_kind::SESSION_SIGN_OUT, 2, b"");
        assert_eq!(
            frames_of(&failed, event_kind::SESSION_STATE)[0]["status"],
            "anonymous"
        );
        assert_eq!(
            completion_for(&failed, 2).expect("completion")["errorCode"],
            FFI_HOST_ERROR
        );
        assert_eq!(
            host.tokens().map(|tokens| tokens.0),
            Some("access-stored".to_owned())
        );

        // While the clear still fails, a handshake must not restore the leftover pair.
        assert_eq!(handshake(3), FFI_OK);
        let frames = poll_frames();
        let state = frames
            .iter()
            .find(|(kind, _, _)| *kind == event_kind::SESSION_STATE)
            .expect("state event");
        assert_eq!(state.2["status"], "anonymous");
        assert_eq!(
            host.tokens().map(|tokens| tokens.0),
            Some("access-stored".to_owned())
        );

        // Once the host store is reachable, the handshake retries the clear and stays anonymous.
        host.set_fail_clear(false);
        assert_eq!(handshake(4), FFI_OK);
        let frames = poll_frames();
        let state = frames
            .iter()
            .find(|(kind, _, _)| *kind == event_kind::SESSION_STATE)
            .expect("state event");
        assert_eq!(state.2["status"], "anonymous");
        assert_eq!(host.tokens(), None);
        assert_eq!(host.clear_count(), 1);

        assert_eq!(handshake(5), FFI_OK);
        let frames = poll_frames();
        let state = frames
            .iter()
            .find(|(kind, _, _)| *kind == event_kind::SESSION_STATE)
            .expect("state event");
        assert_eq!(state.2["status"], "anonymous");
        assert_eq!(host.clear_count(), 1);
    });
}

#[test]
fn a_failed_wipe_logout_clear_keeps_the_session_anonymous() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2100, false)),
        );
        let _ = send(
            command_kind::SESSION_SIGN_IN,
            230,
            &json!({"identifier": "user@example.com", "password": "pw"}),
        );
        host.set_fail_clear(true);
        let wipe = serde_json::to_vec(&json!({"wipeLocalMaterial": true, "ownerUserUuid": null}))
            .expect("wipe JSON");
        assert_eq!(command(command_kind::SESSION_SIGN_OUT, 231, &wipe), FFI_OK);
        let frames = wait_for_completion(231);
        assert_eq!(
            completion_for(&frames, 231).expect("completion")["errorCode"],
            FFI_HOST_ERROR
        );
        assert_eq!(
            host.tokens().map(|tokens| tokens.0),
            Some("access-1".to_owned())
        );

        assert_eq!(handshake(232), FFI_OK);
        let frames = poll_frames();
        let state = frames
            .iter()
            .find(|(kind, _, _)| *kind == event_kind::SESSION_STATE)
            .expect("state event");
        assert_eq!(state.2["status"], "anonymous");

        host.set_fail_clear(false);
        assert_eq!(handshake(233), FFI_OK);
        let _ = poll_frames();
        assert_eq!(host.tokens(), None);
    });
}

#[test]
fn a_sign_out_with_a_busy_request_id_does_not_silently_succeed() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2100, false)),
        );
        let release = host.gate();
        let payload =
            serde_json::to_vec(&json!({"identifier": "user@example.com", "password": "pw"}))
                .expect("payload JSON");
        assert_eq!(
            command(command_kind::SESSION_SIGN_IN, 300, &payload),
            FFI_OK
        );
        wait_until("the sign_in to reach the host", || {
            !host.requests().is_empty()
        });
        assert_eq!(
            command(command_kind::SESSION_SIGN_OUT, 300, b""),
            FFI_INVALID_ARGUMENT,
            "a busy id must not swallow the logout"
        );
        assert_eq!(host.clear_count(), 0);
        let _ = release.send(());
        let frames = wait_for_completion(300);
        assert_eq!(
            completion_for(&frames, 300).expect("completion")["status"],
            "ok"
        );
        assert_eq!(session_state_json()["status"], "authenticated");
    });
}

#[test]
fn a_cancelled_in_flight_id_stays_reserved_until_the_worker_finishes() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2100, false)),
        );
        let release = host.gate();
        let payload =
            serde_json::to_vec(&json!({"identifier": "user@example.com", "password": "pw"}))
                .expect("payload JSON");
        assert_eq!(
            command(command_kind::SESSION_SIGN_IN, 310, &payload),
            FFI_OK
        );
        wait_until("the sign_in to reach the host", || {
            !host.requests().is_empty()
        });
        assert_eq!(command(command_kind::SESSION_SIGN_OUT, 311, b""), FFI_OK);
        let signed_out = wait_for_completion(311);
        assert_eq!(
            completion_for(&signed_out, 311).expect("completion")["status"],
            "ok"
        );
        // The cancelled id is still held by the worker: the retry is a duplicate, not a new job.
        assert_eq!(
            command(command_kind::SESSION_SIGN_IN, 310, &payload),
            FFI_OK
        );
        let _ = release.send(());
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut frames: Vec<Frame> = Vec::new();
        loop {
            frames.extend(poll_frames());
            if let Some(completion) = completion_for(&frames, 310) {
                assert_eq!(completion["status"], "cancelled");
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the cancelled command did not finish"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(
            host.requests().len(),
            1,
            "the duplicate did not start a second request"
        );
    });
}

#[test]
fn a_full_queue_sign_out_resets_the_session_instead_of_mutating_under_backpressure() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        host.preload_tokens("access-stored", "refresh-stored", EXPIRES_2100_MS);
        assert_eq!(handshake(1), FFI_OK);
        let _ = poll_frames();
        for id in 2..=(FFI_CRITICAL_QUEUE_LIMIT as u64 + 1) {
            assert_eq!(command(command_kind::BRIDGE_PING, id, b""), FFI_OK);
        }
        assert_eq!(
            command(command_kind::BRIDGE_PING, 999, b""),
            FFI_BACKPRESSURE
        );
        assert_eq!(command(command_kind::SESSION_SIGN_OUT, 1000, b""), FFI_OK);
        let frames = poll_frames();
        assert_eq!(
            frame_kinds(&frames),
            vec![event_kind::SESSION_STATE, event_kind::COMMAND_COMPLETED]
        );
        assert_eq!(frames[0].2["status"], "anonymous");
        assert_eq!(
            completion_for(&frames, 1000).expect("completion")["status"],
            "ok"
        );
        assert_eq!(host.tokens(), None);
        assert_eq!(host.clear_count(), 1);
    });
}

#[test]
fn a_wipe_sign_out_under_inflight_backpressure_changes_nothing() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        host.push(
            200,
            Some(&login_body("access-1", "refresh-1", EXPIRES_2100, false)),
        );
        let _ = send(
            command_kind::SESSION_SIGN_IN,
            400,
            &json!({"identifier": "user@example.com", "password": "pw"}),
        );
        assert_eq!(
            host.tokens().map(|tokens| tokens.0),
            Some("access-1".to_owned())
        );
        let release = host.gate();
        let payload = json!({"identifier": "user@example.com", "password": "pw"}).to_string();
        for request_id in 401..409 {
            assert_eq!(
                command(
                    command_kind::SESSION_SIGN_IN,
                    request_id,
                    payload.as_bytes()
                ),
                FFI_OK
            );
        }
        wait_until("the first gated sign_in to reach the host", || {
            !host.requests().is_empty()
        });
        let wipe = serde_json::to_vec(&json!({"wipeLocalMaterial": true, "ownerUserUuid": null}))
            .expect("wipe JSON");
        assert_eq!(
            command(command_kind::SESSION_SIGN_OUT, 409, &wipe),
            FFI_BACKPRESSURE
        );
        assert_eq!(
            host.tokens().map(|tokens| tokens.0),
            Some("access-1".to_owned())
        );
        assert_eq!(host.clear_count(), 0);
        assert_eq!(session_state_json()["status"], "authenticated");

        for request_id in 401..409 {
            assert_eq!(flora_ffi_cancel(request_id), FFI_OK);
        }
        let _ = release.send(());
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut frames: Vec<Frame> = Vec::new();
        loop {
            frames.extend(poll_frames());
            if (401..409).all(|request_id| completion_for(&frames, request_id).is_some()) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "cancelled sign_in completions did not arrive"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(frames_of(&frames, event_kind::SESSION_STATE).len(), 0);
        assert_eq!(host.clear_count(), 0);
        assert_eq!(
            host.tokens().map(|tokens| tokens.0),
            Some("access-1".to_owned())
        );
    });
}

#[test]
fn parallel_api_requests_run_on_the_api_pool() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 500, "access-1", "refresh-1", EXPIRES_2100);
        host.push(200, Some(r#"{"first":true}"#));
        host.push(200, Some(r#"{"second":true}"#));
        let barrier = Rendezvous::new();
        host.set_execute_barrier(Arc::clone(&barrier));
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                501,
                &api_request_payload(501, "/api/first")
            ),
            FFI_OK
        );
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                502,
                &api_request_payload(502, "/api/second")
            ),
            FFI_OK
        );
        let frames = wait_for_completions(&[501, 502]);
        assert!(
            !barrier.timed_out(),
            "API requests must overlap in the host callbacks"
        );
        for request_id in [501_u64, 502] {
            let response = api_response_for(&frames, request_id).expect("api.response");
            assert_eq!(response["status"], 200);
            assert_eq!(response["requestId"].as_u64(), Some(request_id));
            assert_eq!(
                completion_for(&frames, request_id).expect("completion")["status"],
                "ok"
            );
        }
        assert_api_pool_observations(&host.execute_observations(), 2);
        assert!(host.transfers().is_empty());
    });
}

#[test]
fn parallel_api_uploads_run_on_the_api_pool() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 510, "access-1", "refresh-1", EXPIRES_2100);
        host.push_transfer(201, &[], Some(r#"{"id":"a"}"#));
        host.push_transfer(201, &[], Some(r#"{"id":"b"}"#));
        let barrier = Rendezvous::new();
        host.set_transfer_barrier(Arc::clone(&barrier));
        let upload = |request_id: u64| {
            json!({
                "requestId": request_id,
                "method": "POST",
                "pathAndQuery": "/api/upload",
                "fileHandle": format!("sandbox://tmp/upload-{request_id}"),
                "metadata": {
                    "contentType": "image/png",
                    "contentLength": 10,
                    "fileName": "upload.png",
                },
            })
        };
        assert_eq!(
            submit_payload(command_kind::API_UPLOAD, 511, &upload(511)),
            FFI_OK
        );
        assert_eq!(
            submit_payload(command_kind::API_UPLOAD, 512, &upload(512)),
            FFI_OK
        );
        let frames = wait_for_completions(&[511, 512]);
        assert!(
            !barrier.timed_out(),
            "API uploads must overlap in the host callbacks"
        );
        for request_id in [511_u64, 512] {
            let response = api_response_for(&frames, request_id).expect("api.response");
            assert_eq!(response["status"], 201);
            assert_eq!(response["requestId"].as_u64(), Some(request_id));
            assert_eq!(
                completion_for(&frames, request_id).expect("completion")["status"],
                "ok"
            );
        }
        assert_api_pool_observations(&host.transfer_observations(), 2);
        assert!(host.requests().is_empty());
    });
}

#[test]
fn parallel_api_downloads_run_on_the_api_pool() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 520, "access-1", "refresh-1", EXPIRES_2100);
        host.push_transfer(200, &[], Some("downloaded-a"));
        host.push_transfer(200, &[], Some("downloaded-b"));
        let barrier = Rendezvous::new();
        host.set_transfer_barrier(Arc::clone(&barrier));
        let download = |request_id: u64| {
            json!({
                "requestId": request_id,
                "method": "GET",
                "pathAndQuery": "/api/file",
                "fileHandle": format!("sandbox://tmp/download-{request_id}"),
                "metadata": {
                    "contentType": null,
                    "contentLength": null,
                    "fileName": null,
                },
            })
        };
        assert_eq!(
            submit_payload(command_kind::API_DOWNLOAD, 521, &download(521)),
            FFI_OK
        );
        assert_eq!(
            submit_payload(command_kind::API_DOWNLOAD, 522, &download(522)),
            FFI_OK
        );
        let frames = wait_for_completions(&[521, 522]);
        assert!(
            !barrier.timed_out(),
            "API downloads must overlap in the host callbacks"
        );
        for request_id in [521_u64, 522] {
            let response = api_response_for(&frames, request_id).expect("api.response");
            assert_eq!(response["status"], 200);
            assert!(response["body"].is_null());
            assert_eq!(response["requestId"].as_u64(), Some(request_id));
            assert_eq!(
                completion_for(&frames, request_id).expect("completion")["status"],
                "ok"
            );
        }
        assert_api_pool_observations(&host.transfer_observations(), 2);
        assert!(host.requests().is_empty());
    });
}

#[test]
fn parallel_api_calls_at_expiry_boundary_share_one_refresh() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 530, "access-old", "refresh-old", EXPIRES_2000);
        host.push(
            200,
            Some(&login_body(
                "access-new",
                "refresh-new",
                EXPIRES_2031,
                false,
            )),
        );
        host.push(200, Some(r#"{"ok":1}"#));
        host.push(200, Some(r#"{"ok":2}"#));
        let refresh_hold = HoldGate::new();
        host.hold_execute_path("/api/auth/refresh", Arc::clone(&refresh_hold));
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                531,
                &api_request_payload(531, "/api/first")
            ),
            FFI_OK
        );
        wait_until("the refresh request reaches the host", || {
            refresh_hold.arrived() == 1
        });
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                532,
                &api_request_payload(532, "/api/second")
            ),
            FFI_OK
        );
        wait_until("the second API call waits on the refresh", || {
            crate::session::refresh_waiters_for_tests() == 1
        });
        refresh_hold.release();
        let frames = wait_for_completions(&[531, 532]);
        for request_id in [531_u64, 532] {
            let response = api_response_for(&frames, request_id).expect("api.response");
            assert_eq!(response["status"], 200);
            assert_eq!(
                completion_for(&frames, request_id).expect("completion")["status"],
                "ok"
            );
        }
        let requests = host.requests();
        assert_eq!(
            requests
                .iter()
                .filter(|request| request.path_and_query == "/api/auth/refresh")
                .count(),
            1,
            "parallel calls share one refresh"
        );
        let api_requests: Vec<_> = requests
            .iter()
            .filter(|request| request.path_and_query != "/api/auth/refresh")
            .collect();
        assert_eq!(api_requests.len(), 2);
        for request in api_requests {
            assert_eq!(
                request.headers.get("authorization").map(String::as_str),
                Some("Bearer access-new")
            );
        }
        assert_eq!(
            host.tokens(),
            Some((
                "access-new".to_owned(),
                "refresh-new".to_owned(),
                EXPIRES_2031_MS
            ))
        );
    });
}

#[test]
fn parallel_api_calls_after_401_share_one_refresh() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 540, "access-old", "refresh-old", EXPIRES_2100);
        host.push(401, Some(r#"{"error":"expired"}"#));
        host.push(401, Some(r#"{"error":"expired"}"#));
        host.push(
            200,
            Some(&login_body(
                "access-new",
                "refresh-new",
                EXPIRES_2031,
                false,
            )),
        );
        host.push(200, Some(r#"{"ok":1}"#));
        host.push(200, Some(r#"{"ok":2}"#));
        let initial_hold = HoldGate::new();
        let refresh_hold = HoldGate::new();
        host.hold_execute_path("/api/work", Arc::clone(&initial_hold));
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                541,
                &api_request_payload(541, "/api/work")
            ),
            FFI_OK
        );
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                542,
                &api_request_payload(542, "/api/work")
            ),
            FFI_OK
        );
        wait_until("both initial API calls reach the host", || {
            initial_hold.arrived() == 2
        });
        host.hold_execute_path("/api/auth/refresh", Arc::clone(&refresh_hold));
        initial_hold.release();
        wait_until("the refresh reaches the host", || {
            refresh_hold.arrived() == 1
        });
        wait_until("the other API call waits on the refresh", || {
            crate::session::refresh_waiters_for_tests() == 1
        });
        refresh_hold.release();
        let frames = wait_for_completions(&[541, 542]);
        for request_id in [541_u64, 542] {
            let response = api_response_for(&frames, request_id).expect("api.response");
            assert_eq!(response["status"], 200);
            assert_eq!(
                completion_for(&frames, request_id).expect("completion")["status"],
                "ok"
            );
        }
        let requests = host.requests();
        assert_eq!(
            requests
                .iter()
                .filter(|request| request.path_and_query == "/api/auth/refresh")
                .count(),
            1
        );
        let retries: Vec<_> = requests
            .iter()
            .filter(|request| {
                request.path_and_query == "/api/work"
                    && request.headers.get("authorization").map(String::as_str)
                        == Some("Bearer access-new")
            })
            .collect();
        assert_eq!(retries.len(), 2, "both callers retry with the new token");
        assert_eq!(
            host.tokens(),
            Some((
                "access-new".to_owned(),
                "refresh-new".to_owned(),
                EXPIRES_2031_MS
            ))
        );
    });
}

#[test]
fn refresh_leader_401_failure_is_shared_by_waiters() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 550, "access-old", "refresh-old", EXPIRES_2100);
        host.push(401, Some(r#"{"error":"expired"}"#));
        host.push(401, Some(r#"{"error":"expired"}"#));
        host.push(401, Some(r#"{"error":"refresh revoked"}"#));
        let initial_hold = HoldGate::new();
        let refresh_hold = HoldGate::new();
        host.hold_execute_path("/api/work", Arc::clone(&initial_hold));
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                551,
                &api_request_payload(551, "/api/work")
            ),
            FFI_OK
        );
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                552,
                &api_request_payload(552, "/api/work")
            ),
            FFI_OK
        );
        wait_until("both initial API calls reach the host", || {
            initial_hold.arrived() == 2
        });
        host.hold_execute_path("/api/auth/refresh", Arc::clone(&refresh_hold));
        initial_hold.release();
        wait_until("the refresh reaches the host", || {
            refresh_hold.arrived() == 1
        });
        wait_until("the other API call waits on the refresh", || {
            crate::session::refresh_waiters_for_tests() == 1
        });
        refresh_hold.release();
        let frames = wait_for_completions(&[551, 552]);
        for request_id in [551_u64, 552] {
            let response = api_response_for(&frames, request_id).expect("api.response");
            assert_eq!(response["status"], 401);
            assert_eq!(
                completion_for(&frames, request_id).expect("completion")["status"],
                "ok"
            );
        }
        let requests = host.requests();
        assert_eq!(
            requests
                .iter()
                .filter(|request| request.path_and_query == "/api/auth/refresh")
                .count(),
            1
        );
        assert_eq!(
            requests.len(),
            3,
            "no second refresh and no retry after a 401 refresh"
        );
        assert_eq!(host.tokens(), None);
        assert_eq!(session_state_json()["status"], "anonymous");
        assert!(!frames_of(&frames, event_kind::SESSION_STATE).is_empty());
    });
}

#[test]
fn refresh_leader_network_failure_is_shared_by_waiters() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 560, "access-old", "refresh-old", EXPIRES_2100);
        host.push(401, Some(r#"{"error":"expired"}"#));
        host.push(401, Some(r#"{"error":"expired"}"#));
        host.push_error(HostError::Network);
        let initial_hold = HoldGate::new();
        let refresh_hold = HoldGate::new();
        host.hold_execute_path("/api/work", Arc::clone(&initial_hold));
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                561,
                &api_request_payload(561, "/api/work")
            ),
            FFI_OK
        );
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                562,
                &api_request_payload(562, "/api/work")
            ),
            FFI_OK
        );
        wait_until("both initial API calls reach the host", || {
            initial_hold.arrived() == 2
        });
        host.hold_execute_path("/api/auth/refresh", Arc::clone(&refresh_hold));
        initial_hold.release();
        wait_until("the refresh reaches the host", || {
            refresh_hold.arrived() == 1
        });
        wait_until("the other API call waits on the refresh", || {
            crate::session::refresh_waiters_for_tests() == 1
        });
        refresh_hold.release();
        let frames = wait_for_completions(&[561, 562]);
        for request_id in [561_u64, 562] {
            let response = api_response_for(&frames, request_id).expect("api.response");
            assert_eq!(response["status"], 401);
            assert_eq!(
                completion_for(&frames, request_id).expect("completion")["status"],
                "ok"
            );
        }
        let requests = host.requests();
        assert_eq!(
            requests
                .iter()
                .filter(|request| request.path_and_query == "/api/auth/refresh")
                .count(),
            1,
            "a failed leader does not fan out a refresh per waiter"
        );
        assert_eq!(requests.len(), 3, "no retry after a failed refresh");
        assert_eq!(
            host.tokens(),
            Some((
                "access-old".to_owned(),
                "refresh-old".to_owned(),
                EXPIRES_2100_MS
            ))
        );
        assert_eq!(session_state_json()["status"], "authenticated");
    });
}

#[test]
fn a_refresh_waiter_times_out_without_starting_a_second_refresh() {
    scoped(|| {
        crate::session::set_refresh_wait_bound_for_tests(50);
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 570, "access-old", "refresh-old", EXPIRES_2000);
        host.push(
            200,
            Some(&login_body(
                "access-new",
                "refresh-new",
                EXPIRES_2031,
                false,
            )),
        );
        host.push(200, Some(r#"{"ok":true}"#));
        let refresh_hold = HoldGate::new();
        host.hold_execute_path("/api/auth/refresh", Arc::clone(&refresh_hold));
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                571,
                &api_request_payload(571, "/api/leader")
            ),
            FFI_OK
        );
        wait_until("the leader refresh reaches the host", || {
            refresh_hold.arrived() == 1
        });
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                572,
                &api_request_payload(572, "/api/waiter")
            ),
            FFI_OK
        );
        let waiter_frames = wait_for_completion(572);
        assert!(
            api_response_for(&waiter_frames, 572).is_none(),
            "a timed-out waiter must not send an API request"
        );
        let completion = completion_for(&waiter_frames, 572).expect("completion");
        assert_eq!(completion["status"], "rejected");
        assert_eq!(completion["errorCode"], FFI_HOST_ERROR);
        assert_eq!(completion["error"], "host timeout");
        assert!(
            crate::session::refresh_busy_for_tests(),
            "the leader keeps the refresh slot"
        );
        assert_eq!(
            host.requests()
                .iter()
                .filter(|request| request.path_and_query == "/api/auth/refresh")
                .count(),
            1,
            "the timed-out waiter does not start a second refresh"
        );
        refresh_hold.release();
        let leader_frames = wait_for_completion(571);
        let response = api_response_for(&leader_frames, 571).expect("leader api.response");
        assert_eq!(response["status"], 200);
        assert_eq!(
            host.requests()
                .iter()
                .filter(|request| request.path_and_query == "/api/auth/refresh")
                .count(),
            1
        );
        assert_eq!(
            host.tokens(),
            Some((
                "access-new".to_owned(),
                "refresh-new".to_owned(),
                EXPIRES_2031_MS
            ))
        );
    });
}

#[test]
fn concurrent_api_completions_keep_per_request_event_order() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 580, "access-1", "refresh-1", EXPIRES_2030);
        host.push(200, Some(r#"{"held":true}"#));
        host.push(200, Some(r#"{"held":true}"#));
        host.push(
            200,
            Some(&login_body("access-2", "refresh-2", EXPIRES_2031, false)),
        );
        let api_hold = HoldGate::new();
        host.hold_execute_path("/api/order", Arc::clone(&api_hold));
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                581,
                &api_request_payload(581, "/api/order")
            ),
            FFI_OK
        );
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                582,
                &api_request_payload(582, "/api/order")
            ),
            FFI_OK
        );
        wait_until("both API callbacks are held", || api_hold.arrived() == 2);
        let refresh_frames = send_raw(command_kind::SESSION_REFRESH, 583, b"");
        assert_eq!(
            completion_for(&refresh_frames, 583).expect("refresh completion")["status"],
            "ok"
        );
        api_hold.release();
        let frames = wait_for_completions(&[581, 582]);
        let state_positions: Vec<usize> = frames
            .iter()
            .enumerate()
            .filter(|(_, (kind, _, _))| *kind == event_kind::SESSION_STATE)
            .map(|(index, _)| index)
            .collect();
        assert!(
            !state_positions.is_empty(),
            "both completions publish session.state: {frames:?}"
        );
        for request_id in [581_u64, 582] {
            let response_index = frames
                .iter()
                .position(|(kind, _, payload)| {
                    *kind == event_kind::API_RESPONSE
                        && payload["requestId"].as_u64() == Some(request_id)
                })
                .expect("api.response");
            let completion_index = frames
                .iter()
                .position(|(kind, _, payload)| {
                    *kind == event_kind::COMMAND_COMPLETED
                        && payload["requestId"].as_u64() == Some(request_id)
                })
                .expect("completion");
            assert_eq!(
                frames[response_index].2["requestId"].as_u64(),
                Some(request_id)
            );
            assert_eq!(
                frames[completion_index].2["requestId"].as_u64(),
                Some(request_id)
            );
            assert_eq!(frames[completion_index].2["status"], "ok");
            assert!(
                response_index < completion_index,
                "api.response before command.completed for {request_id}: {frames:?}"
            );
            assert!(
                state_positions
                    .iter()
                    .any(|position| *position < response_index),
                "session.state before api.response for {request_id}: {frames:?}"
            );
        }
        assert_eq!(frames_of(&frames, event_kind::API_RESPONSE).len(), 2);
        assert_eq!(frames_of(&frames, event_kind::COMMAND_COMPLETED).len(), 2);
    });
}

#[test]
fn a_queued_api_job_cancelled_before_start_completes_without_a_host_call() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 590, "access-1", "refresh-1", EXPIRES_2100);
        for _ in 0..4 {
            host.push(200, Some(r#"{"held":true}"#));
        }
        let hold = HoldGate::new();
        host.hold_execute_path("/api/held", Arc::clone(&hold));
        for request_id in 591..=594 {
            assert_eq!(
                submit_payload(
                    command_kind::API_REQUEST,
                    request_id,
                    &api_request_payload(request_id, "/api/held")
                ),
                FFI_OK
            );
        }
        wait_until("all four API pool workers are held", || hold.arrived() == 4);
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                595,
                &api_request_payload(595, "/api/queued")
            ),
            FFI_OK
        );
        assert_eq!(flora_ffi_cancel(595), FFI_OK);
        hold.release();
        let frames = wait_for_completions(&[591, 592, 593, 594, 595]);
        for request_id in 591..=594 {
            assert_eq!(
                completion_for(&frames, request_id).expect("completion")["status"],
                "ok"
            );
        }
        let cancelled = completion_for(&frames, 595).expect("completion");
        assert_eq!(cancelled["status"], "cancelled");
        assert!(cancelled["errorCode"].is_null());
        assert!(api_response_for(&frames, 595).is_none());
        assert!(
            host.requests()
                .iter()
                .all(|request| request.path_and_query != "/api/queued"),
            "a job cancelled before start must not call the host"
        );
        assert_eq!(host.requests().len(), 4);
    });
}

#[test]
fn a_cancelled_api_command_completes_cancelled_without_a_typed_result() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 600, "access-1", "refresh-1", EXPIRES_2100);
        host.push(200, Some(r#"{"ok":true}"#));
        let release = host.gate();
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                601,
                &api_request_payload(601, "/api/slow")
            ),
            FFI_OK
        );
        wait_until("the API request reaches the host", || {
            host.requests()
                .iter()
                .any(|request| request.path_and_query == "/api/slow")
        });
        assert_eq!(flora_ffi_cancel(601), FFI_OK);
        let _ = release.send(());
        let frames = wait_for_completion(601);
        assert!(api_response_for(&frames, 601).is_none());
        assert!(frames_of(&frames, event_kind::SESSION_STATE).is_empty());
        let completion = completion_for(&frames, 601).expect("completion");
        assert_eq!(completion["status"], "cancelled");
        assert!(completion["errorCode"].is_null());
    });
}

#[test]
fn explicit_session_refresh_reports_conflict_while_an_api_refresh_holds_the_slot() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 605, "access-old", "refresh-old", EXPIRES_2000);
        host.push(
            200,
            Some(&login_body(
                "access-new",
                "refresh-new",
                EXPIRES_2031,
                false,
            )),
        );
        host.push(200, Some(r#"{"ok":true}"#));
        let refresh_hold = HoldGate::new();
        host.hold_execute_path("/api/auth/refresh", Arc::clone(&refresh_hold));
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                606,
                &api_request_payload(606, "/api/held")
            ),
            FFI_OK
        );
        wait_until("the API refresh holds the slot", || {
            refresh_hold.arrived() == 1
        });
        let frames = send_raw(command_kind::SESSION_REFRESH, 607, b"");
        let auth = auth_result(&frames);
        assert_eq!(auth["status"], "rejected");
        assert_eq!(auth["errorCode"], "conflict");
        assert_eq!(
            completion_for(&frames, 607).expect("completion")["status"],
            "ok"
        );
        refresh_hold.release();
        let leader_frames = wait_for_completion(606);
        assert_eq!(
            api_response_for(&leader_frames, 606).expect("api.response")["status"],
            200
        );
    });
}

#[test]
fn sign_in_while_a_refresh_is_held_keeps_the_new_login() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 610, "access-old", "refresh-old", EXPIRES_2000);
        host.push(
            200,
            Some(&login_body(
                "access-stale",
                "refresh-stale",
                EXPIRES_2031,
                false,
            )),
        );
        host.push(
            200,
            Some(&login_body(
                "access-new",
                "refresh-new",
                EXPIRES_2100,
                false,
            )),
        );
        host.push(200, Some(r#"{"ok":true}"#));
        let refresh_hold = HoldGate::new();
        host.hold_execute_path("/api/auth/refresh", Arc::clone(&refresh_hold));
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                611,
                &api_request_payload(611, "/api/work")
            ),
            FFI_OK
        );
        wait_until("the refresh reaches the host", || {
            refresh_hold.arrived() == 1
        });
        let login_frames = send(
            command_kind::SESSION_SIGN_IN,
            612,
            &json!({"identifier": "other@example.com", "password": "pw"}),
        );
        assert_eq!(auth_result(&login_frames)["status"], "authenticated");
        assert_eq!(
            frames_of(&login_frames, event_kind::SESSION_STATE)[0]["expiresAtMs"].as_u64(),
            Some(EXPIRES_2100_MS)
        );
        assert_eq!(
            host.tokens(),
            Some((
                "access-new".to_owned(),
                "refresh-new".to_owned(),
                EXPIRES_2100_MS
            ))
        );
        refresh_hold.release();
        let frames = wait_for_completion(611);
        assert_eq!(
            api_response_for(&frames, 611).expect("api.response")["status"],
            200
        );
        assert_eq!(
            completion_for(&frames, 611).expect("completion")["status"],
            "ok"
        );
        let requests = host.requests();
        assert_eq!(
            requests
                .iter()
                .filter(|request| request.path_and_query == "/api/auth/refresh")
                .count(),
            1
        );
        let work: Vec<_> = requests
            .iter()
            .filter(|request| request.path_and_query == "/api/work")
            .collect();
        assert_eq!(work.len(), 1);
        assert_eq!(
            work[0].headers.get("authorization").map(String::as_str),
            Some("Bearer access-new")
        );
        assert_eq!(
            host.tokens(),
            Some((
                "access-new".to_owned(),
                "refresh-new".to_owned(),
                EXPIRES_2100_MS
            ))
        );
        assert_eq!(
            host.clear_count(),
            0,
            "the stale refresh must not clear the fresh login tokens"
        );
        assert_eq!(session_state_json()["status"], "authenticated");
    });
}

#[test]
fn a_401_retry_reuses_a_refresh_completed_by_another_call() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 620, "access-old", "refresh-old", EXPIRES_2100);
        host.push(401, Some(r#"{"error":"expired"}"#));
        host.push(401, Some(r#"{"error":"expired"}"#));
        host.push(
            200,
            Some(&login_body(
                "access-new",
                "refresh-new",
                EXPIRES_2031,
                false,
            )),
        );
        host.push(200, Some(r#"{"ok":true}"#));
        host.push(200, Some(r#"{"ok":true}"#));
        let held = HoldGate::new();
        host.hold_execute_path("/api/held", Arc::clone(&held));
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                621,
                &api_request_payload(621, "/api/held")
            ),
            FFI_OK
        );
        wait_until(
            "the first API call is held after registering its epoch",
            || held.arrived() == 1,
        );
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                622,
                &api_request_payload(622, "/api/work")
            ),
            FFI_OK
        );
        let other_frames = wait_for_completion(622);
        assert_eq!(
            api_response_for(&other_frames, 622).expect("api.response")["status"],
            200
        );
        assert_eq!(
            host.requests()
                .iter()
                .filter(|request| request.path_and_query == "/api/auth/refresh")
                .count(),
            1
        );
        held.release();
        let frames = wait_for_completion(621);
        assert_eq!(
            api_response_for(&frames, 621).expect("api.response")["status"],
            200
        );
        assert_eq!(
            completion_for(&frames, 621).expect("completion")["status"],
            "ok"
        );
        let requests = host.requests();
        assert_eq!(
            requests
                .iter()
                .filter(|request| request.path_and_query == "/api/auth/refresh")
                .count(),
            1,
            "the 401 retry coalesces with the refresh another call completed"
        );
        assert_eq!(requests.len(), 5, "no second refresh and no extra retry");
        let retried: Vec<_> = requests
            .iter()
            .filter(|request| {
                request.path_and_query == "/api/held"
                    && request.headers.get("authorization").map(String::as_str)
                        == Some("Bearer access-new")
            })
            .collect();
        assert_eq!(retried.len(), 1);
        assert_eq!(
            host.tokens(),
            Some((
                "access-new".to_owned(),
                "refresh-new".to_owned(),
                EXPIRES_2031_MS
            ))
        );
    });
}

#[test]
fn refresh_committed_while_sign_in_is_held_keeps_login_and_host_in_sync() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 630, "access-old", "refresh-old", EXPIRES_2000);
        host.push(
            200,
            Some(&login_body(
                "access-login",
                "refresh-login",
                EXPIRES_2031,
                false,
            )),
        );
        host.push(
            200,
            Some(&login_body(
                "access-refreshed",
                "refresh-refreshed",
                EXPIRES_2100,
                false,
            )),
        );
        host.push(200, Some(r#"{"ok":true}"#));
        let login_hold = HoldGate::new();
        host.hold_execute_path("/api/auth/login", Arc::clone(&login_hold));
        assert_eq!(
            submit_payload(
                command_kind::SESSION_SIGN_IN,
                631,
                &json!({"identifier": "other@example.com", "password": "pw"}),
            ),
            FFI_OK
        );
        wait_until("the sign-in login call is held", || {
            login_hold.arrived() == 1
        });
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                632,
                &api_request_payload(632, "/api/work")
            ),
            FFI_OK
        );
        let api_frames = wait_for_completion(632);
        assert_eq!(
            api_response_for(&api_frames, 632).expect("api.response")["status"],
            200
        );
        assert_eq!(
            host.tokens(),
            Some((
                "access-refreshed".to_owned(),
                "refresh-refreshed".to_owned(),
                EXPIRES_2100_MS
            ))
        );
        login_hold.release();
        let login_frames = wait_for_completion(631);
        let auth = auth_result(&login_frames);
        assert_eq!(auth["status"], "authenticated");
        assert_eq!(
            host.tokens(),
            Some((
                "access-login".to_owned(),
                "refresh-login".to_owned(),
                EXPIRES_2031_MS
            ))
        );
        assert_eq!(host.clear_count(), 0);
        assert_eq!(session_state_json()["status"], "authenticated");
        assert_eq!(
            session_state_json()["expiresAtMs"].as_u64(),
            Some(EXPIRES_2031_MS)
        );
    });
}

#[test]
fn a_refresh_clear_while_sign_in_is_held_does_not_write_the_host_store() {
    scoped(|| {
        let host = FakeHost::new();
        host.install();
        ready();
        sign_in_with(&host, 640, "access-old", "refresh-old", EXPIRES_2000);
        host.push(
            200,
            Some(&login_body(
                "access-stale",
                "refresh-stale",
                EXPIRES_2031,
                false,
            )),
        );
        host.push(401, Some(r#"{"error":"refresh revoked"}"#));
        host.push(200, Some(r#"{"ok":true}"#));
        let login_hold = HoldGate::new();
        host.hold_execute_path("/api/auth/login", Arc::clone(&login_hold));
        assert_eq!(
            submit_payload(
                command_kind::SESSION_SIGN_IN,
                641,
                &json!({"identifier": "other@example.com", "password": "pw"}),
            ),
            FFI_OK
        );
        wait_until("the sign-in login call is held", || {
            login_hold.arrived() == 1
        });
        assert_eq!(
            submit_payload(
                command_kind::API_REQUEST,
                642,
                &api_request_payload(642, "/api/work")
            ),
            FFI_OK
        );
        let api_frames = wait_for_completion(642);
        assert_eq!(
            api_response_for(&api_frames, 642).expect("api.response")["status"],
            200
        );
        assert_eq!(host.tokens(), None);
        assert_eq!(session_state_json()["status"], "anonymous");
        login_hold.release();
        let login_frames = wait_for_completion(641);
        let auth = auth_result(&login_frames);
        assert_eq!(auth["status"], "rejected");
        assert_eq!(auth["errorCode"], "unavailable");
        assert_eq!(
            completion_for(&login_frames, 641).expect("completion")["status"],
            "ok"
        );
        assert_eq!(host.tokens(), None);
        assert_eq!(
            host.clear_count(),
            1,
            "a stale login must not write and roll back the host token pair"
        );
        assert_eq!(session_state_json()["status"], "anonymous");
    });
}
