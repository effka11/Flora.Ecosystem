//! Runtime behind the FFI boundary: session state, event queue, subscriptions.
//!
//! One process-wide instance (`ffi_abi.md` §1–§4): `ffi_poll_events` is the only reader, the
//! queue is bounded, critical state coalesces losslessly and droppable events follow a
//! latest-wins policy with counters. Every command in this slice is synchronous and non-blocking;
//! asynchronous transport commands arrive with a later W9a slice and reuse the same queue.

use std::collections::{HashMap, VecDeque};

use flora_client_bridge_contracts::{
    BridgeCommandStatus, BridgeHandshake, BridgeSessionStatus, CommandResultDto,
    CommandResultDtoError, DropCountersDto, SessionStateDto, SessionStateDtoChallengeError,
    StateSnapshotDto, StateSnapshotRequest,
};
use flora_client_native::{NativeClock, SessionController, SessionState};

use crate::abi::{
    FFI_BACKPRESSURE, FFI_COMPLETED_LIMIT, FFI_CRITICAL_QUEUE_LIMIT, FFI_ENVELOPE_VERSION,
    FFI_INVALID_ARGUMENT, FFI_MAX_PAYLOAD, FFI_MAX_SUBSCRIPTIONS, FFI_NOT_HANDSHAKED, FFI_OK,
    FFI_PANIC, FFI_PAYLOAD_TOO_LARGE, FFI_UNKNOWN_REQUEST, FFI_UNSUPPORTED_ABI_VERSION,
    FFI_UNSUPPORTED_KIND, FfiEnvelope, command_kind, event_kind,
};

/// Payload schema version of every event kind in this ABI revision.
const EVENT_PAYLOAD_VERSION: u32 = 1;

/// One queued frame: the kind, the critical-state generation and the JSON body.
#[derive(Debug, Clone)]
struct QueuedEvent {
    kind: u32,
    generation: u64,
    payload: String,
}

/// What a completed `request_id` replays for an idempotent duplicate.
#[derive(Debug, Clone)]
enum Completed {
    /// A `command.completed` payload to repeat verbatim.
    Result(CommandResultDto),
    /// A snapshot request; the duplicate is served with a fresh snapshot.
    Snapshot,
}

/// One live subscription: a wake-only callback and the mask it asked for.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Subscription {
    pub(crate) kind_mask: u32,
    pub(crate) callback: extern "C" fn(*mut core::ffi::c_void),
    pub(crate) user_data: usize,
}

/// Process-wide FFI state.
pub(crate) struct Runtime {
    generation: u64,
    handshaked: bool,
    session: SessionController<NativeClock>,
    queue: VecDeque<QueuedEvent>,
    critical_coalesced: u64,
    droppable_dropped: u64,
    subscriptions: HashMap<u64, Subscription>,
    next_subscription: u64,
    completed: HashMap<u64, Completed>,
    completed_order: VecDeque<u64>,
}

impl Runtime {
    /// A runtime with no session, no handshake and an empty queue.
    pub(crate) fn new() -> Self {
        Self {
            generation: 0,
            handshaked: false,
            session: SessionController::new(NativeClock),
            queue: VecDeque::new(),
            critical_coalesced: 0,
            droppable_dropped: 0,
            subscriptions: HashMap::new(),
            next_subscription: 1,
            completed: HashMap::new(),
            completed_order: VecDeque::new(),
        }
    }

    /// Register a wake-only subscription; `0` when the mask or the callback is invalid.
    pub(crate) fn subscribe(
        &mut self,
        kind_mask: u32,
        callback: extern "C" fn(*mut core::ffi::c_void),
        user_data: usize,
    ) -> u64 {
        let defined = crate::abi::all_events_mask();
        if kind_mask == 0 || kind_mask & !defined != 0 {
            return 0;
        }
        if self.subscriptions.len() >= FFI_MAX_SUBSCRIPTIONS {
            return 0;
        }
        let id = self.next_subscription;
        self.next_subscription = id.saturating_add(1);
        self.subscriptions.insert(
            id,
            Subscription {
                kind_mask,
                callback,
                user_data,
            },
        );
        id
    }

    /// Remove a subscription; `FFI_UNKNOWN_REQUEST` when the id is unknown.
    pub(crate) fn unsubscribe(&mut self, id: u64) -> i32 {
        if self.subscriptions.remove(&id).is_some() {
            FFI_OK
        } else {
            FFI_UNKNOWN_REQUEST
        }
    }

    /// Live subscriptions, copied for the wake thread so it calls them without the lock.
    pub(crate) fn wake_targets(&self) -> Vec<(extern "C" fn(*mut core::ffi::c_void), usize, u32)> {
        self.subscriptions
            .values()
            .map(|subscription| {
                (
                    subscription.callback,
                    subscription.user_data,
                    subscription.kind_mask,
                )
            })
            .collect()
    }

    /// Bytes the whole queued batch needs in the caller buffer.
    pub(crate) fn required_bytes(&self) -> usize {
        self.queue
            .iter()
            .map(|event| crate::abi::FFI_ENVELOPE_SIZE + event.payload.len())
            .sum()
    }

    /// Execute one command; events are queued and reported by the next poll.
    pub(crate) fn command(&mut self, kind: u32, request_id: u64, payload: &[u8]) -> i32 {
        if payload.len() > FFI_MAX_PAYLOAD {
            return FFI_PAYLOAD_TOO_LARGE;
        }
        if let Some(completed) = self.completed.get(&request_id).cloned() {
            return match completed {
                Completed::Result(result) => {
                    let payload = match serde_json::to_string(&result) {
                        Ok(payload) => payload,
                        Err(_) => return FFI_PANIC,
                    };
                    if self.enqueue(event_kind::COMMAND_COMPLETED, payload) {
                        FFI_OK
                    } else {
                        FFI_BACKPRESSURE
                    }
                }
                Completed::Snapshot => {
                    if self.emit_snapshot(Some(request_id)) {
                        FFI_OK
                    } else {
                        FFI_BACKPRESSURE
                    }
                }
            };
        }
        let text = match std::str::from_utf8(payload) {
            Ok(text) => text,
            Err(_) => return FFI_INVALID_ARGUMENT,
        };
        if kind == command_kind::BRIDGE_HANDSHAKE {
            return self.handshake(request_id, text);
        }
        if !self.handshaked {
            return FFI_NOT_HANDSHAKED;
        }
        match kind {
            command_kind::STATE_SNAPSHOT => self.snapshot(request_id, text),
            command_kind::SESSION_SIGN_OUT => {
                self.session.sign_out();
                self.generation = self.generation.saturating_add(1);
                if !self.emit_session_state() {
                    return FFI_BACKPRESSURE;
                }
                self.complete(request_id, BridgeCommandStatus::Ok, None, None)
            }
            command_kind::BRIDGE_PING => {
                self.complete(request_id, BridgeCommandStatus::Ok, None, None)
            }
            #[cfg(test)]
            crate::abi::test_command_kind::PANIC => panic!("ffi test panic"),
            #[cfg(test)]
            crate::abi::test_command_kind::DROPPABLE => {
                self.emit_droppable();
                self.complete(request_id, BridgeCommandStatus::Ok, None, None)
            }
            _ => FFI_UNSUPPORTED_KIND,
        }
    }

    /// `ffi_cancel`: commands are synchronous in this slice, so only a completed id is a no-op.
    pub(crate) fn cancel(&mut self, request_id: u64) -> i32 {
        if self.completed.contains_key(&request_id) {
            FFI_OK
        } else {
            FFI_UNKNOWN_REQUEST
        }
    }

    fn handshake(&mut self, request_id: u64, payload: &str) -> i32 {
        let handshake: BridgeHandshake = match serde_json::from_str(payload) {
            Ok(handshake) => handshake,
            Err(_) => {
                return self.complete(
                    request_id,
                    BridgeCommandStatus::Rejected,
                    Some(FFI_INVALID_ARGUMENT),
                    Some("bridge.handshake: payload does not match BridgeHandshake".to_owned()),
                );
            }
        };
        if handshake.bridge_abi_version.get() != flora_client_bridge_contracts::BRIDGE_ABI_VERSION {
            return self.complete(
                request_id,
                BridgeCommandStatus::Rejected,
                Some(FFI_UNSUPPORTED_ABI_VERSION),
                Some(format!(
                    "bridge ABI {} is not supported (this core: {})",
                    handshake.bridge_abi_version.get(),
                    flora_client_bridge_contracts::BRIDGE_ABI_VERSION
                )),
            );
        }
        self.handshaked = true;
        let echo = match serde_json::to_string(&handshake) {
            Ok(echo) => echo,
            Err(_) => return FFI_PANIC,
        };
        self.enqueue(event_kind::BRIDGE_READY, echo);
        if !self.emit_session_state() {
            return FFI_BACKPRESSURE;
        }
        self.complete(request_id, BridgeCommandStatus::Ok, None, None)
    }

    fn snapshot(&mut self, request_id: u64, payload: &str) -> i32 {
        let request: StateSnapshotRequest = match serde_json::from_str(payload) {
            Ok(request) => request,
            Err(_) => {
                return self.complete(
                    request_id,
                    BridgeCommandStatus::Rejected,
                    Some(FFI_INVALID_ARGUMENT),
                    Some("state.snapshot: payload does not match StateSnapshotRequest".to_owned()),
                );
            }
        };
        if request.kinds.is_empty() {
            return self.complete(
                request_id,
                BridgeCommandStatus::Rejected,
                Some(FFI_INVALID_ARGUMENT),
                Some("state.snapshot: at least one kind is required".to_owned()),
            );
        }
        self.record(request_id, Completed::Snapshot);
        if self.emit_snapshot(Some(request_id)) {
            FFI_OK
        } else {
            FFI_BACKPRESSURE
        }
    }

    fn complete(
        &mut self,
        request_id: u64,
        status: BridgeCommandStatus,
        error_code: Option<i32>,
        error: Option<String>,
    ) -> i32 {
        let error = match error {
            Some(text) => match CommandResultDtoError::try_from(text) {
                Ok(error) => Some(error),
                Err(_) => return FFI_INVALID_ARGUMENT,
            },
            None => None,
        };
        let result = CommandResultDto {
            request_id,
            status,
            error_code,
            error,
        };
        self.record(request_id, Completed::Result(result.clone()));
        let payload = match serde_json::to_string(&result) {
            Ok(payload) => payload,
            Err(_) => return FFI_PANIC,
        };
        if self.enqueue(event_kind::COMMAND_COMPLETED, payload) {
            FFI_OK
        } else {
            FFI_BACKPRESSURE
        }
    }

    fn record(&mut self, request_id: u64, completed: Completed) {
        if self.completed.insert(request_id, completed).is_none() {
            self.completed_order.push_back(request_id);
            while self.completed_order.len() > FFI_COMPLETED_LIMIT {
                if let Some(oldest) = self.completed_order.pop_front() {
                    self.completed.remove(&oldest);
                }
            }
        }
    }

    fn emit_session_state(&mut self) -> bool {
        let payload = match serde_json::to_string(&self.session_state_dto()) {
            Ok(payload) => payload,
            Err(_) => return false,
        };
        self.enqueue(event_kind::SESSION_STATE, payload)
    }

    fn emit_snapshot(&mut self, request_id: Option<u64>) -> bool {
        let snapshot = StateSnapshotDto {
            request_id,
            generation: self.generation,
            session_state: Some(self.session_state_dto()),
            drop_counters: self.drop_counters(),
        };
        let payload = match serde_json::to_string(&snapshot) {
            Ok(payload) => payload,
            Err(_) => return false,
        };
        self.enqueue(event_kind::STATE_SNAPSHOT, payload)
    }

    #[cfg(test)]
    fn emit_droppable(&mut self) {
        if self
            .queue
            .iter()
            .any(|event| event.kind == event_kind::METRICS_DROPPED)
        {
            self.droppable_dropped = self.droppable_dropped.saturating_add(1);
        }
        let payload = match serde_json::to_string(&self.drop_counters()) {
            Ok(payload) => payload,
            Err(_) => return,
        };
        self.enqueue(event_kind::METRICS_DROPPED, payload);
    }

    /// Queue one event. `session.state`, `state.snapshot` and `bridge.ready` keep at most one
    /// queued copy (the newest) and count the replacement; `metrics.dropped` follows the same
    /// latest-wins policy; `command.completed` is never dropped and reports backpressure when the
    /// bounded queue is full.
    fn enqueue(&mut self, kind: u32, payload: String) -> bool {
        let generation = self.generation;
        match kind {
            event_kind::SESSION_STATE | event_kind::STATE_SNAPSHOT | event_kind::BRIDGE_READY => {
                if let Some(position) = self.queue.iter().position(|event| event.kind == kind) {
                    self.critical_coalesced = self.critical_coalesced.saturating_add(1);
                    self.queue[position] = QueuedEvent {
                        kind,
                        generation,
                        payload,
                    };
                    return true;
                }
                if self.queue.len() >= FFI_CRITICAL_QUEUE_LIMIT {
                    return false;
                }
                self.queue.push_back(QueuedEvent {
                    kind,
                    generation,
                    payload,
                });
                true
            }
            event_kind::METRICS_DROPPED => {
                if let Some(position) = self.queue.iter().position(|event| event.kind == kind) {
                    self.queue[position] = QueuedEvent {
                        kind,
                        generation,
                        payload,
                    };
                    return true;
                }
                if self.queue.len() >= FFI_CRITICAL_QUEUE_LIMIT {
                    self.droppable_dropped = self.droppable_dropped.saturating_add(1);
                    return false;
                }
                self.queue.push_back(QueuedEvent {
                    kind,
                    generation,
                    payload,
                });
                true
            }
            _ => {
                if self.queue.len() >= FFI_CRITICAL_QUEUE_LIMIT {
                    return false;
                }
                self.queue.push_back(QueuedEvent {
                    kind,
                    generation,
                    payload,
                });
                true
            }
        }
    }

    /// Serialize every queued frame; `Err(required)` when the buffer is too small (nothing is
    /// consumed, so no event is lost).
    pub(crate) fn drain_frames(&mut self, capacity: usize) -> Result<Vec<u8>, usize> {
        let required = self.required_bytes();
        if required > capacity {
            return Err(required);
        }
        let mut frames = Vec::with_capacity(required);
        while let Some(event) = self.queue.pop_front() {
            let payload = event.payload.as_bytes();
            let envelope = FfiEnvelope {
                version: FFI_ENVELOPE_VERSION,
                kind: event.kind,
                generation: event.generation,
                payload_version: EVENT_PAYLOAD_VERSION,
                payload_len: u32::try_from(payload.len()).unwrap_or(u32::MAX),
            };
            frames.extend_from_slice(&envelope.to_bytes());
            frames.extend_from_slice(payload);
        }
        Ok(frames)
    }

    fn session_state_dto(&self) -> SessionStateDto {
        match self.session.state() {
            SessionState::Authenticated(meta) => SessionStateDto {
                status: BridgeSessionStatus::Authenticated,
                expires_at_ms: Some(meta.expires_at_ms),
                requires_profile_completion: Some(meta.requires_profile_completion),
                two_factor_enabled: Some(meta.two_factor_enabled),
                challenge_error: None,
            },
            SessionState::TwoFactorPending { error } => SessionStateDto {
                status: BridgeSessionStatus::TwoFactorPending,
                expires_at_ms: None,
                requires_profile_completion: None,
                two_factor_enabled: None,
                challenge_error: error
                    .as_deref()
                    .and_then(|text| SessionStateDtoChallengeError::try_from(text.to_owned()).ok()),
            },
            SessionState::Anonymous => SessionStateDto {
                status: BridgeSessionStatus::Anonymous,
                expires_at_ms: None,
                requires_profile_completion: None,
                two_factor_enabled: None,
                challenge_error: None,
            },
            _ => SessionStateDto {
                status: BridgeSessionStatus::Anonymous,
                expires_at_ms: None,
                requires_profile_completion: None,
                two_factor_enabled: None,
                challenge_error: None,
            },
        }
    }

    fn drop_counters(&self) -> DropCountersDto {
        DropCountersDto {
            critical_coalesced: self.critical_coalesced,
            droppable_dropped: self.droppable_dropped,
        }
    }

    /// Reset for one isolated test; the wake thread and its static state are untouched.
    #[cfg(test)]
    pub(crate) fn reset_for_tests(&mut self) {
        *self = Self::new();
    }
}
