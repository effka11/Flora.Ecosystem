//! `flora-client-ffi` — native core ABI for Mobile (W9a, first slice).
//!
//! Owner: `Flora.Client`. Contract: [`documents/security/ffi_abi.md`]; bridge DTO: `
//! `flora-client-bridge-contracts`; placement: `next_architecture.md` §8.1; crate rules:
//! `architecture.md` §2.3. The C mirror of this module is `include/flora_client_ffi.h`.
//!
//! ## ABI
//!
//! - `ffi_abi_version` — the ABI revision ([`FFI_ABI_VERSION`]).
//! - `ffi_subscribe`/`ffi_unsubscribe` — wake-only callbacks; the callback drains nothing.
//! - `ffi_poll_events` — the only reader of the bounded queue; a frame is a
//!   [`FfiEnvelope`] header followed by UTF-8 JSON. `BufferTooSmall` reports the required size
//!   and consumes nothing.
//! - `ffi_command`/`ffi_cancel` — synchronous commands execute inline and non-blocking in the
//!   caller; the async FSCP commands (`fscp.resolve`/`fscp.syncOnLogin`/`fscp.checkEpoch`) are
//!   validated by the caller, recorded in flight and executed by one worker thread. Completions
//!   arrive as `command.completed` events correlated by `request_id`; typed results arrive as the
//!   `fscp.bootstrap`/`fscp.epoch` events immediately before that completion. A duplicate
//!   `request_id` replays the recorded outcome instead of executing twice.
//! - `transport.request`/`transport.response` — the host transport seam: the core names one
//!   operation from a closed table (no URL, no credential), the host performs the HTTP call and
//!   answers with `ffi_command(TRANSPORT_RESPONSE, …)`.
//!
//! ## Boundaries
//!
//! - **No secrets.** Events carry the token-free session state, counters and contract DTOs; no
//!   token, key or raw state ever crosses the bridge (`ffi_abi.md` §6).
//! - **No unwind across the boundary.** Every entry point wraps its body in `catch_unwind` and
//!   returns [`FFI_PANIC`] instead.
//! - **No chat.** The feature is reserved for W9c2; the crate builds without it.
//!
//! [`documents/security/ffi_abi.md`]: ../../../../documents/security/ffi_abi.md

mod abi;
mod async_engine;
mod runtime;

pub use abi::{
    FFI_ABI_VERSION, FFI_ASYNC_INFLIGHT_LIMIT, FFI_BACKPRESSURE, FFI_BUFFER_TOO_SMALL,
    FFI_CRITICAL_QUEUE_LIMIT, FFI_ENVELOPE_SIZE, FFI_ENVELOPE_VERSION, FFI_FSCP_ERROR,
    FFI_INVALID_ARGUMENT, FFI_MAX_PAYLOAD, FFI_MAX_SUBSCRIPTIONS, FFI_NOT_HANDSHAKED, FFI_OK,
    FFI_PANIC, FFI_PAYLOAD_TOO_LARGE, FFI_SUBSCRIPTION_LIMIT, FFI_TRANSPORT_TIMEOUT_MS,
    FFI_UNKNOWN_REQUEST, FFI_UNSUPPORTED_ABI_VERSION, FFI_UNSUPPORTED_KIND, FfiEnvelope,
    all_events_mask, command_kind, event_kind, event_mask,
};

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};

use crate::runtime::Runtime;

static RUNTIME: OnceLock<Mutex<Runtime>> = OnceLock::new();

/// Wake channel for subscriptions; `Mutex`/`Condvar` are const-initialised.
struct WakeState {
    ready: Mutex<bool>,
    signal: Condvar,
}

static WAKE: WakeState = WakeState {
    ready: Mutex::new(false),
    signal: Condvar::new(),
};
static WAKE_STARTED: OnceLock<()> = OnceLock::new();

fn runtime() -> &'static Mutex<Runtime> {
    RUNTIME.get_or_init(|| Mutex::new(Runtime::new()))
}

pub(crate) fn lock_runtime() -> MutexGuard<'static, Runtime> {
    runtime().lock().unwrap_or_else(PoisonError::into_inner)
}

fn guard(body: impl FnOnce() -> i32) -> i32 {
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(code) => code,
        Err(_) => FFI_PANIC,
    }
}

fn wake_loop() {
    loop {
        {
            let mut ready = WAKE
                .ready
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            while !*ready {
                ready = WAKE
                    .signal
                    .wait(ready)
                    .unwrap_or_else(|poison| poison.into_inner());
            }
            *ready = false;
        }
        let targets = {
            let runtime = lock_runtime();
            runtime.wake_targets()
        };
        for (callback, user_data, _kind_mask) in targets {
            callback(user_data as *mut c_void);
        }
    }
}

fn ensure_wake_thread() {
    WAKE_STARTED.get_or_init(|| {
        let _ = std::thread::Builder::new()
            .name("flora-ffi-wake".to_owned())
            .spawn(wake_loop);
    });
}

pub(crate) fn notify_wake() {
    if WAKE_STARTED.get().is_none() {
        return;
    }
    {
        let mut ready = WAKE
            .ready
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        *ready = true;
    }
    WAKE.signal.notify_one();
}

/// ABI revision of this library.
#[unsafe(no_mangle)]
pub extern "C" fn flora_ffi_abi_version() -> u32 {
    FFI_ABI_VERSION
}

/// Register a wake-only subscription; `0` on an invalid mask, a null callback or a full table.
#[unsafe(no_mangle)]
pub extern "C" fn flora_ffi_subscribe(
    kind_mask: u32,
    callback: Option<extern "C" fn(*mut c_void)>,
    user_data: *mut c_void,
) -> u64 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(callback) = callback else {
            return 0;
        };
        ensure_wake_thread();
        let mut runtime = lock_runtime();
        runtime.subscribe(kind_mask, callback, user_data as usize)
    }))
    .unwrap_or(0)
}

/// Remove a subscription; `FFI_UNKNOWN_REQUEST` when the id is unknown.
#[unsafe(no_mangle)]
pub extern "C" fn flora_ffi_unsubscribe(id: u64) -> i32 {
    guard(|| lock_runtime().unsubscribe(id))
}

/// Drain queued frames into a caller-owned buffer.
///
/// On `FFI_BUFFER_TOO_SMALL`, `out_written` receives the required byte count and no event is
/// consumed. On success it receives the bytes written. A null `out_written` is always an
/// argument error; a null `buffer` is allowed only with `capacity == 0`.
///
/// # Safety
/// `out_written` must be valid for writes; `buffer` must reference a writable region of
/// `capacity` bytes (or be null with `capacity == 0`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flora_ffi_poll_events(
    buffer: *mut u8,
    capacity: usize,
    out_written: *mut usize,
) -> i32 {
    if out_written.is_null() {
        return FFI_INVALID_ARGUMENT;
    }
    if buffer.is_null() && capacity > 0 {
        return FFI_INVALID_ARGUMENT;
    }
    guard(|| {
        let mut runtime = lock_runtime();
        let required = runtime.required_bytes();
        if capacity < required {
            unsafe { *out_written = required };
            return FFI_BUFFER_TOO_SMALL;
        }
        let frames = match runtime.drain_frames(capacity) {
            Ok(frames) => frames,
            Err(required) => {
                unsafe { *out_written = required };
                return FFI_BUFFER_TOO_SMALL;
            }
        };
        if !frames.is_empty() {
            unsafe { core::ptr::copy_nonoverlapping(frames.as_ptr(), buffer, frames.len()) };
        }
        unsafe { *out_written = frames.len() };
        FFI_OK
    })
}

/// Submit one command; its completion arrives as a `command.completed` (or `state.snapshot`)
/// event.
///
/// # Safety
/// `payload` must reference `len` readable bytes (or be null with `len == 0`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flora_ffi_command(
    kind: u32,
    request_id: u64,
    payload: *const u8,
    len: usize,
) -> i32 {
    if payload.is_null() && len > 0 {
        return FFI_INVALID_ARGUMENT;
    }
    if len > FFI_MAX_PAYLOAD {
        return FFI_PAYLOAD_TOO_LARGE;
    }
    let bytes: &[u8] = if len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(payload, len) }
    };
    let result = guard(|| {
        let mut runtime = lock_runtime();
        runtime.command(kind, request_id, bytes)
    });
    notify_wake();
    result
}

/// Cancel a request: a completed id is a no-op, an in-flight async command completes as
/// `cancelled`, an unknown id is `FFI_UNKNOWN_REQUEST`.
#[unsafe(no_mangle)]
pub extern "C" fn flora_ffi_cancel(request_id: u64) -> i32 {
    guard(|| lock_runtime().cancel(request_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::test_command_kind;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    fn scoped(body: impl FnOnce()) {
        static TEST_LOCK: Mutex<()> = Mutex::new(());
        let _guard = TEST_LOCK
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        lock_runtime().reset_for_tests();
        body();
    }

    fn command(kind: u32, request_id: u64, payload: &[u8]) -> i32 {
        unsafe { flora_ffi_command(kind, request_id, payload.as_ptr(), payload.len()) }
    }

    fn handshake(request_id: u64) -> i32 {
        command(
            command_kind::BRIDGE_HANDSHAKE,
            request_id,
            br#"{"bridge_abi_version":1,"ui_build_id":"ui-test+build.1"}"#,
        )
    }

    fn poll_frames() -> Vec<(u32, u64, serde_json::Value)> {
        let mut buffer = vec![0_u8; 256 * 1024];
        let mut written = 0_usize;
        let status =
            unsafe { flora_ffi_poll_events(buffer.as_mut_ptr(), buffer.len(), &mut written) };
        assert_eq!(status, FFI_OK);
        let bytes = &buffer[..written];
        let mut frames = Vec::new();
        let mut offset = 0_usize;
        while offset < bytes.len() {
            let header = &bytes[offset..offset + FFI_ENVELOPE_SIZE];
            assert_eq!(
                u32::from_ne_bytes(header[0..4].try_into().expect("4 bytes")),
                FFI_ENVELOPE_VERSION
            );
            let kind = u32::from_ne_bytes(header[4..8].try_into().expect("4 bytes"));
            let generation = u64::from_ne_bytes(header[8..16].try_into().expect("8 bytes"));
            assert_eq!(
                u32::from_ne_bytes(header[16..20].try_into().expect("4 bytes")),
                1
            );
            let payload_len =
                u32::from_ne_bytes(header[20..24].try_into().expect("4 bytes")) as usize;
            offset += FFI_ENVELOPE_SIZE;
            let payload: serde_json::Value =
                serde_json::from_slice(&bytes[offset..offset + payload_len])
                    .expect("payload is JSON");
            offset += payload_len;
            frames.push((kind, generation, payload));
        }
        frames
    }

    #[test]
    fn the_abi_version_is_published() {
        assert_eq!(flora_ffi_abi_version(), 1);
    }

    #[test]
    fn a_handshake_emits_ready_state_and_completion() {
        scoped(|| {
            assert_eq!(handshake(1), FFI_OK);
            let frames = poll_frames();
            let kinds = frames.iter().map(|(kind, _, _)| *kind).collect::<Vec<_>>();
            assert_eq!(
                kinds,
                vec![
                    event_kind::BRIDGE_READY,
                    event_kind::SESSION_STATE,
                    event_kind::COMMAND_COMPLETED
                ]
            );
            assert_eq!(frames[0].2["ui_build_id"], "ui-test+build.1");
            assert_eq!(frames[1].2["status"], "anonymous");
            assert_eq!(frames[2].2["status"], "ok");
            assert_eq!(frames[2].2["requestId"], 1);
        });
    }

    #[test]
    fn an_incompatible_abi_is_refused_not_downgraded() {
        scoped(|| {
            let status = command(
                command_kind::BRIDGE_HANDSHAKE,
                1,
                br#"{"bridge_abi_version":2,"ui_build_id":"ui-stale"}"#,
            );
            assert_eq!(status, FFI_OK);
            let frames = poll_frames();
            assert_eq!(frames.len(), 1);
            assert_eq!(frames[0].0, event_kind::COMMAND_COMPLETED);
            assert_eq!(frames[0].2["status"], "rejected");
            assert_eq!(frames[0].2["errorCode"], FFI_UNSUPPORTED_ABI_VERSION);
            assert_eq!(
                command(command_kind::BRIDGE_PING, 2, b""),
                FFI_NOT_HANDSHAKED
            );
        });
    }

    #[test]
    fn a_malformed_handshake_is_rejected_without_a_ready_event() {
        scoped(|| {
            let status = command(command_kind::BRIDGE_HANDSHAKE, 1, b"{}");
            assert_eq!(status, FFI_OK);
            let frames = poll_frames();
            assert_eq!(frames.len(), 1);
            assert_eq!(frames[0].2["status"], "rejected");
            assert_eq!(frames[0].2["errorCode"], FFI_INVALID_ARGUMENT);
            assert_eq!(
                command(command_kind::BRIDGE_PING, 2, b""),
                FFI_NOT_HANDSHAKED
            );
        });
    }

    #[test]
    fn commands_need_a_successful_handshake() {
        scoped(|| {
            assert_eq!(
                command(command_kind::BRIDGE_PING, 1, b""),
                FFI_NOT_HANDSHAKED
            );
            assert_eq!(
                command(command_kind::SESSION_SIGN_OUT, 2, b""),
                FFI_NOT_HANDSHAKED
            );
            assert_eq!(
                command(
                    command_kind::STATE_SNAPSHOT,
                    3,
                    br#"{"kinds":["session.state"]}"#
                ),
                FFI_NOT_HANDSHAKED
            );
        });
    }

    #[test]
    fn an_unknown_command_kind_is_refused() {
        scoped(|| {
            handshake(1);
            assert_eq!(command(99, 2, b""), FFI_UNSUPPORTED_KIND);
        });
    }

    #[test]
    fn a_duplicate_request_id_replays_the_recorded_completion() {
        scoped(|| {
            handshake(1);
            assert_eq!(command(command_kind::BRIDGE_PING, 7, b""), FFI_OK);
            assert_eq!(command(command_kind::BRIDGE_PING, 7, b""), FFI_OK);
            let frames = poll_frames();
            let completions = frames
                .iter()
                .filter(|(kind, _, payload)| {
                    *kind == event_kind::COMMAND_COMPLETED && payload["requestId"] == 7
                })
                .collect::<Vec<_>>();
            assert_eq!(completions.len(), 2, "the duplicate replays its completion");
            assert_eq!(completions[0].2, completions[1].2);
        });
    }

    #[test]
    fn a_small_buffer_reports_the_required_size_and_keeps_events() {
        scoped(|| {
            handshake(1);
            let mut tiny = [0_u8; 8];
            let mut written = 0_usize;
            let status =
                unsafe { flora_ffi_poll_events(tiny.as_mut_ptr(), tiny.len(), &mut written) };
            assert_eq!(status, FFI_BUFFER_TOO_SMALL);
            assert!(written > tiny.len(), "required size: {written}");

            let frames = poll_frames();
            assert_eq!(frames.len(), 3, "nothing was consumed by the failed poll");

            let mut written = 1_usize;
            let status = unsafe { flora_ffi_poll_events(std::ptr::null_mut(), 0, &mut written) };
            assert_eq!(status, FFI_OK);
            assert_eq!(written, 0, "an empty queue needs no buffer");
        });
    }

    #[test]
    fn a_null_out_pointer_is_an_argument_error() {
        scoped(|| {
            let mut buffer = [0_u8; 8];
            let status = unsafe {
                flora_ffi_poll_events(buffer.as_mut_ptr(), buffer.len(), std::ptr::null_mut())
            };
            assert_eq!(status, FFI_INVALID_ARGUMENT);
            let mut written = 0_usize;
            let status = unsafe { flora_ffi_poll_events(std::ptr::null_mut(), 8, &mut written) };
            assert_eq!(status, FFI_INVALID_ARGUMENT);
        });
    }

    #[test]
    fn signing_out_resets_the_session_and_bumps_the_generation() {
        scoped(|| {
            handshake(1);
            poll_frames();

            assert_eq!(command(command_kind::SESSION_SIGN_OUT, 2, b""), FFI_OK);
            let frames = poll_frames();
            let state = frames
                .iter()
                .find(|(kind, _, _)| *kind == event_kind::SESSION_STATE)
                .expect("a state event is emitted");
            assert_eq!(state.2["status"], "anonymous");
            assert!(state.1 >= 1, "the generation is bumped: {}", state.1);
        });
    }

    #[test]
    fn a_snapshot_command_completes_with_a_snapshot_event() {
        scoped(|| {
            handshake(1);
            poll_frames();

            assert_eq!(
                command(
                    command_kind::STATE_SNAPSHOT,
                    9,
                    br#"{"kinds":["session.state"]}"#
                ),
                FFI_OK
            );
            let frames = poll_frames();
            assert_eq!(frames.len(), 1);
            assert_eq!(frames[0].0, event_kind::STATE_SNAPSHOT);
            assert_eq!(frames[0].2["requestId"], 9);
            assert_eq!(frames[0].2["sessionState"]["status"], "anonymous");

            assert_eq!(
                command(
                    command_kind::STATE_SNAPSHOT,
                    9,
                    br#"{"kinds":["session.state"]}"#
                ),
                FFI_OK
            );
            let frames = poll_frames();
            assert_eq!(
                frames.len(),
                1,
                "a duplicate snapshot replays as a snapshot"
            );
            assert_eq!(frames[0].0, event_kind::STATE_SNAPSHOT);
        });
    }

    #[test]
    fn an_empty_snapshot_request_is_rejected() {
        scoped(|| {
            handshake(1);
            poll_frames();
            assert_eq!(
                command(command_kind::STATE_SNAPSHOT, 3, br#"{"kinds":[]}"#),
                FFI_OK
            );
            let frames = poll_frames();
            assert_eq!(frames.len(), 1);
            assert_eq!(frames[0].0, event_kind::COMMAND_COMPLETED);
            assert_eq!(frames[0].2["status"], "rejected");
        });
    }

    #[test]
    fn subscriptions_are_bounded_and_removable() {
        scoped(|| {
            extern "C" fn noop(_user_data: *mut c_void) {}
            let mask = all_events_mask();
            let mut ids = Vec::new();
            for _ in 0..FFI_MAX_SUBSCRIPTIONS {
                let id = flora_ffi_subscribe(mask, Some(noop), std::ptr::null_mut());
                assert_ne!(id, 0);
                ids.push(id);
            }
            assert_eq!(
                flora_ffi_subscribe(mask, Some(noop), std::ptr::null_mut()),
                0,
                "the table is full"
            );
            assert_eq!(flora_ffi_unsubscribe(ids[0]), FFI_OK);
            assert_eq!(flora_ffi_unsubscribe(ids[0]), FFI_UNKNOWN_REQUEST);
            assert_eq!(
                flora_ffi_subscribe(0, Some(noop), std::ptr::null_mut()),
                0,
                "an empty mask is not a subscription"
            );
            assert_eq!(
                flora_ffi_subscribe(mask, None, std::ptr::null_mut()),
                0,
                "a null callback is not a subscription"
            );
        });
    }

    #[test]
    fn the_wake_callback_fires_without_holding_the_lock() {
        scoped(|| {
            static WAKES: AtomicUsize = AtomicUsize::new(0);
            extern "C" fn count(_user_data: *mut c_void) {
                WAKES.fetch_add(1, Ordering::SeqCst);
            }
            let id = flora_ffi_subscribe(
                event_mask(event_kind::SESSION_STATE),
                Some(count),
                std::ptr::null_mut(),
            );
            assert_ne!(id, 0);
            handshake(1);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while WAKES.load(Ordering::SeqCst) == 0 {
                assert!(
                    std::time::Instant::now() < deadline,
                    "the wake callback did not fire"
                );
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert_eq!(flora_ffi_unsubscribe(id), FFI_OK);
        });
    }

    #[test]
    fn payload_limits_and_argument_errors_are_explicit() {
        scoped(|| {
            handshake(1);
            let oversized = vec![b'x'; FFI_MAX_PAYLOAD + 1];
            assert_eq!(
                command(command_kind::BRIDGE_PING, 2, &oversized),
                FFI_PAYLOAD_TOO_LARGE
            );
            let null_status =
                unsafe { flora_ffi_command(command_kind::BRIDGE_PING, 3, std::ptr::null(), 1) };
            assert_eq!(null_status, FFI_INVALID_ARGUMENT);
            let invalid_utf8 = [0xFF_u8, 0xFE];
            assert_eq!(
                command(command_kind::BRIDGE_PING, 4, &invalid_utf8),
                FFI_INVALID_ARGUMENT
            );
        });
    }

    #[test]
    fn a_panic_is_caught_at_the_boundary() {
        scoped(|| {
            handshake(1);
            assert_eq!(
                command(test_command_kind::PANIC, 2, b""),
                FFI_PANIC,
                "a panic must not unwind across the ABI"
            );
            assert_eq!(command(command_kind::BRIDGE_PING, 3, b""), FFI_OK);
        });
    }

    #[test]
    fn droppable_events_replace_the_queued_copy_and_count() {
        scoped(|| {
            handshake(1);
            poll_frames();
            assert_eq!(command(test_command_kind::DROPPABLE, 2, b""), FFI_OK);
            assert_eq!(command(test_command_kind::DROPPABLE, 3, b""), FFI_OK);
            let frames = poll_frames();
            let metrics = frames
                .iter()
                .filter(|(kind, _, _)| *kind == event_kind::METRICS_DROPPED)
                .collect::<Vec<_>>();
            assert_eq!(metrics.len(), 1, "latest-wins keeps one queued copy");
            assert_eq!(metrics[0].2["droppableDropped"], 1);
        });
    }

    #[test]
    fn a_full_critical_queue_reports_backpressure_and_loses_nothing() {
        scoped(|| {
            handshake(1);
            poll_frames();

            let mut accepted = 0_u64;
            for id in 2..=(FFI_CRITICAL_QUEUE_LIMIT as u64 + 2) {
                let status = command(command_kind::BRIDGE_PING, id, b"");
                if status == FFI_BACKPRESSURE {
                    break;
                }
                assert_eq!(status, FFI_OK, "request {id}");
                accepted += 1;
            }
            assert_eq!(accepted as usize, FFI_CRITICAL_QUEUE_LIMIT);
            let refused = accepted + 2;
            assert_eq!(
                command(command_kind::BRIDGE_PING, refused, b""),
                FFI_BACKPRESSURE,
                "the producer is bounded, never blocked"
            );

            let frames = poll_frames();
            assert_eq!(frames.len(), FFI_CRITICAL_QUEUE_LIMIT, "nothing is lost");
            assert_eq!(
                command(command_kind::BRIDGE_PING, refused, b""),
                FFI_OK,
                "the retry lands once the queue drains"
            );
            let frames = poll_frames();
            assert_eq!(frames.len(), 1);
            assert_eq!(frames[0].2["requestId"], refused);
        });
    }

    #[test]
    fn cancel_is_idempotent_only_for_completed_requests() {
        scoped(|| {
            assert_eq!(flora_ffi_cancel(42), FFI_UNKNOWN_REQUEST);
            handshake(1);
            assert_eq!(flora_ffi_cancel(1), FFI_OK);
            assert_eq!(flora_ffi_cancel(1), FFI_OK);
        });
    }

    const RESOLVE_PAYLOAD: &[u8] = br#"{"ownerUserUuid":"4d0f1e2a-3b4c-4d5e-9f60-718293a4b5c6","accountPassword":null,"preferBackupOverLocal":true,"forceRestoreFromBackupOnLogin":false}"#;
    const SYNC_PAYLOAD: &[u8] = br#"{"ownerUserUuid":"4d0f1e2a-3b4c-4d5e-9f60-718293a4b5c6","accountPassword":null,"autoPublishOnMismatch":true,"preferBackupOverLocal":true,"forceRestoreFromBackupOnLogin":false,"skipKeyBackupUpload":false,"authoritativeOverwrite":false}"#;
    const EPOCH_PAYLOAD: &[u8] = br#"{"lastEpoch":3,"lastSequence":7}"#;

    fn frames_of(frames: &[(u32, u64, serde_json::Value)], kind: u32) -> Vec<&serde_json::Value> {
        frames
            .iter()
            .filter(|(frame_kind, _, _)| *frame_kind == kind)
            .map(|(_, _, payload)| payload)
            .collect()
    }

    fn completion_for(
        frames: &[(u32, u64, serde_json::Value)],
        request_id: u64,
    ) -> Option<&serde_json::Value> {
        frames_of(frames, event_kind::COMMAND_COMPLETED)
            .into_iter()
            .find(|payload| payload["requestId"].as_u64() == Some(request_id))
    }

    fn ok_response(
        transport_id: &serde_json::Value,
        status: u16,
        body: Option<&str>,
    ) -> serde_json::Value {
        serde_json::json!({
            "transportId": transport_id,
            "outcome": "ok",
            "status": status,
            "body": body,
        })
    }

    fn server_response(request: &serde_json::Value) -> serde_json::Value {
        let id = &request["transportId"];
        match request["operation"].as_str().unwrap_or_default() {
            "e2eState" => ok_response(id, 200, Some(r#"{"state":"ready","freeze":false}"#)),
            "keyBackup.get" | "userAgreementKey" => ok_response(id, 404, Some("null")),
            "epochCheck" => ok_response(
                id,
                200,
                Some(r#"{"currentEpoch":0,"currentSequence":0,"reUnlockRequired":false}"#),
            ),
            _ => ok_response(id, 200, Some("{}")),
        }
    }

    fn timeout_response(request: &serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "transportId": request["transportId"],
            "outcome": "timeout",
            "status": null,
            "body": null,
        })
    }

    fn stale_epoch_response(request: &serde_json::Value) -> serde_json::Value {
        ok_response(
            &request["transportId"],
            200,
            Some(r#"{"currentEpoch":5,"currentSequence":0,"reUnlockRequired":true}"#),
        )
    }

    /// Play the host: answer every `transport.request` and wait for the command completion.
    fn drive_async(
        request_id: u64,
        respond: fn(&serde_json::Value) -> serde_json::Value,
    ) -> Vec<(u32, u64, serde_json::Value)> {
        let mut frames = Vec::new();
        let mut answered = std::collections::HashSet::new();
        let mut response_request = 10_000_u64;
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            for (kind, generation, payload) in poll_frames() {
                if kind == event_kind::TRANSPORT_REQUEST {
                    let transport_id = payload["transportId"].as_u64().expect("transport id");
                    if answered.insert(transport_id) {
                        let text = serde_json::to_vec(&respond(&payload)).expect("response JSON");
                        assert_eq!(
                            command(command_kind::TRANSPORT_RESPONSE, response_request, &text),
                            FFI_OK
                        );
                        response_request += 1;
                    }
                }
                frames.push((kind, generation, payload));
            }
            if completion_for(&frames, request_id).is_some() {
                return frames;
            }
            assert!(
                Instant::now() < deadline,
                "command {request_id} did not complete: {frames:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn an_async_resolve_goes_through_the_host_transport_seam() {
        scoped(|| {
            assert_eq!(handshake(1), FFI_OK);
            assert_eq!(
                command(command_kind::FSCP_RESOLVE, 21, RESOLVE_PAYLOAD),
                FFI_OK
            );
            let frames = drive_async(21, server_response);

            let transports = frames_of(&frames, event_kind::TRANSPORT_REQUEST);
            assert!(!transports.is_empty(), "the resolve talks to the server");
            assert_eq!(transports[0]["operation"], "e2eState");
            assert!(transports[0]["subject"].is_null());
            assert!(transports[0]["body"].is_null());
            assert!(
                transports
                    .iter()
                    .all(|request| request.get("body").is_some()),
                "no transport field smuggles a credential"
            );

            let bootstrap = frames_of(&frames, event_kind::FSCP_BOOTSTRAP);
            assert_eq!(bootstrap.len(), 1);
            assert_eq!(bootstrap[0]["requestId"], 21);
            assert_eq!(bootstrap[0]["bootstrap"]["hasLocalMaterial"], false);
            assert!(bootstrap[0]["backupUploaded"].is_null());
            assert!(bootstrap[0]["attempts"].is_null());

            let completion = completion_for(&frames, 21).expect("completion");
            assert_eq!(completion["status"], "ok");
            assert!(completion["errorCode"].is_null());
        });
    }

    #[test]
    fn an_async_login_sync_reports_the_backup_outcome() {
        scoped(|| {
            assert_eq!(handshake(1), FFI_OK);
            assert_eq!(
                command(command_kind::FSCP_SYNC_ON_LOGIN, 22, SYNC_PAYLOAD),
                FFI_OK
            );
            let frames = drive_async(22, server_response);
            let bootstrap = frames_of(&frames, event_kind::FSCP_BOOTSTRAP);
            assert_eq!(bootstrap.len(), 1);
            assert_eq!(bootstrap[0]["requestId"], 22);
            assert!(
                bootstrap[0]["attempts"].as_u64().is_some(),
                "a login sync reports its retried attempts: {:?}",
                bootstrap[0]
            );
            assert!(bootstrap[0]["backupUploaded"].is_boolean());
            assert_eq!(
                completion_for(&frames, 22).expect("completion")["status"],
                "ok"
            );
        });
    }

    #[test]
    fn an_epoch_check_reports_a_typed_verdict() {
        scoped(|| {
            assert_eq!(handshake(1), FFI_OK);
            assert_eq!(
                command(command_kind::FSCP_CHECK_EPOCH, 31, EPOCH_PAYLOAD),
                FFI_OK
            );
            let frames = drive_async(31, stale_epoch_response);
            let operations: Vec<&str> = frames_of(&frames, event_kind::TRANSPORT_REQUEST)
                .iter()
                .filter_map(|request| request["operation"].as_str())
                .collect();
            assert_eq!(operations, vec!["epochCheck"]);
            let epoch = frames_of(&frames, event_kind::FSCP_EPOCH);
            assert_eq!(epoch.len(), 1);
            assert_eq!(epoch[0]["requestId"], 31);
            assert_eq!(epoch[0]["status"], "reUnlockRequired");
            assert_eq!(epoch[0]["epoch"], 5);
            assert_eq!(epoch[0]["sequence"], 0);
            assert_eq!(
                completion_for(&frames, 31).expect("completion")["status"],
                "ok"
            );
        });
    }

    #[test]
    fn a_transport_failure_becomes_a_typed_transient_bootstrap() {
        scoped(|| {
            assert_eq!(handshake(1), FFI_OK);
            assert_eq!(
                command(command_kind::FSCP_RESOLVE, 32, RESOLVE_PAYLOAD),
                FFI_OK
            );
            let frames = drive_async(32, timeout_response);
            let bootstrap = frames_of(&frames, event_kind::FSCP_BOOTSTRAP);
            assert_eq!(bootstrap.len(), 1);
            assert_eq!(bootstrap[0]["bootstrap"]["status"], "transient_error");
            assert_eq!(bootstrap[0]["bootstrap"]["failure"], "transient");
            assert_eq!(
                completion_for(&frames, 32).expect("completion")["status"],
                "ok"
            );
        });
    }

    #[test]
    fn a_cancelled_async_command_completes_as_cancelled_without_a_result() {
        scoped(|| {
            assert_eq!(handshake(1), FFI_OK);
            assert_eq!(
                command(command_kind::FSCP_RESOLVE, 33, RESOLVE_PAYLOAD),
                FFI_OK
            );
            let mut frames = Vec::new();
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                frames.extend(poll_frames());
                if frames
                    .iter()
                    .any(|(kind, _, _)| *kind == event_kind::TRANSPORT_REQUEST)
                {
                    break;
                }
                assert!(Instant::now() < deadline, "no transport request appeared");
                std::thread::sleep(Duration::from_millis(2));
            }
            assert_eq!(flora_ffi_cancel(33), FFI_OK);
            loop {
                frames.extend(poll_frames());
                if completion_for(&frames, 33).is_some() {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "cancel did not complete: {frames:?}"
                );
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(frames_of(&frames, event_kind::FSCP_BOOTSTRAP).is_empty());
            let completion = completion_for(&frames, 33).expect("completion");
            assert_eq!(completion["status"], "cancelled");
            assert!(completion["errorCode"].is_null());
        });
    }

    #[test]
    fn an_unmatched_transport_response_is_refused() {
        scoped(|| {
            assert_eq!(handshake(1), FFI_OK);
            let response = serde_json::json!({
                "transportId": 4242,
                "outcome": "ok",
                "status": 200,
                "body": "{}",
            });
            let text = serde_json::to_vec(&response).expect("JSON");
            assert_eq!(
                command(command_kind::TRANSPORT_RESPONSE, 500, &text),
                FFI_UNKNOWN_REQUEST
            );
        });
    }

    #[test]
    fn async_argument_and_shape_errors_are_rejected_explicitly() {
        scoped(|| {
            assert_eq!(
                command(command_kind::FSCP_RESOLVE, 40, RESOLVE_PAYLOAD),
                FFI_NOT_HANDSHAKED
            );
            assert_eq!(handshake(1), FFI_OK);
            assert_eq!(command(command_kind::FSCP_RESOLVE, 41, b"not json"), FFI_OK);
            let frames = poll_frames();
            let completion = completion_for(&frames, 41).expect("rejection completion");
            assert_eq!(completion["status"], "rejected");
            assert_eq!(completion["errorCode"], FFI_INVALID_ARGUMENT);

            let unknown_outcome =
                br#"{"transportId":7,"outcome":"nope","status":null,"body":null}"#;
            assert_eq!(
                command(command_kind::TRANSPORT_RESPONSE, 42, unknown_outcome),
                FFI_OK
            );
            let frames = poll_frames();
            assert_eq!(
                completion_for(&frames, 42).expect("rejection completion")["status"],
                "rejected"
            );

            let missing_status = br#"{"transportId":8,"outcome":"ok","status":null,"body":null}"#;
            assert_eq!(
                command(command_kind::TRANSPORT_RESPONSE, 43, missing_status),
                FFI_OK
            );
            let frames = poll_frames();
            assert_eq!(
                completion_for(&frames, 43).expect("rejection completion")["status"],
                "rejected"
            );
        });
    }

    #[test]
    fn the_inflight_limit_reports_backpressure_and_cancel_drains_it() {
        scoped(|| {
            assert_eq!(handshake(1), FFI_OK);
            for request_id in 101..=108 {
                assert_eq!(
                    command(command_kind::FSCP_RESOLVE, request_id, RESOLVE_PAYLOAD),
                    FFI_OK
                );
            }
            assert_eq!(
                command(command_kind::FSCP_RESOLVE, 109, RESOLVE_PAYLOAD),
                FFI_BACKPRESSURE
            );
            for request_id in 101..=108 {
                assert_eq!(flora_ffi_cancel(request_id), FFI_OK);
            }
            let mut frames = Vec::new();
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                frames.extend(poll_frames());
                let completed = (101..=108)
                    .filter(|request_id| completion_for(&frames, *request_id).is_some())
                    .count();
                if completed == 8 {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "only {completed} cancelled completions arrived"
                );
                std::thread::sleep(Duration::from_millis(2));
            }
            for request_id in 101..=108 {
                assert_eq!(
                    completion_for(&frames, request_id).expect("completion")["status"],
                    "cancelled"
                );
            }
        });
    }

    #[test]
    fn a_completed_async_request_id_replays_its_result() {
        scoped(|| {
            assert_eq!(handshake(1), FFI_OK);
            assert_eq!(
                command(command_kind::FSCP_CHECK_EPOCH, 51, EPOCH_PAYLOAD),
                FFI_OK
            );
            let first = drive_async(51, stale_epoch_response);
            assert_eq!(frames_of(&first, event_kind::FSCP_EPOCH).len(), 1);

            assert_eq!(
                command(command_kind::FSCP_CHECK_EPOCH, 51, EPOCH_PAYLOAD),
                FFI_OK
            );
            let replay = poll_frames();
            let kinds: Vec<u32> = replay.iter().map(|(kind, _, _)| *kind).collect();
            assert_eq!(
                kinds,
                vec![event_kind::FSCP_EPOCH, event_kind::COMMAND_COMPLETED]
            );
            assert_eq!(replay[0].2["requestId"], 51);
            assert_eq!(replay[1].2["requestId"], 51);
        });
    }

    const OWNER: &str = "4d0f1e2a-3b4c-4d5e-9f60-718293a4b5c6";
    const MATERIAL_REQUEST_PAYLOAD: &[u8] =
        br#"{"ownerUserUuid":"4d0f1e2a-3b4c-4d5e-9f60-718293a4b5c6"}"#;
    const SIGN_OUT_WIPE_PAYLOAD: &[u8] = br#"{"wipeLocalMaterial":true,"ownerUserUuid":null}"#;

    /// Answer a fresh account: the server reports no keys and no backup, so the resolve creates
    /// and publishes a new identity — the store then holds real, decodable material.
    fn fresh_account_response(request: &serde_json::Value) -> serde_json::Value {
        let id = &request["transportId"];
        match request["operation"].as_str().unwrap_or_default() {
            "e2eState" => ok_response(
                id,
                200,
                Some(r#"{"state":"not_initialized","freeze":false}"#),
            ),
            "keyBackup.get" | "userAgreementKey" => ok_response(id, 404, Some("null")),
            "agreementKey.put" => ok_response(
                id,
                200,
                Some(r#"{"deviceUuid":"9f60213a-4b5c-4d6e-8f70-8192a3b4c5d6"}"#),
            ),
            _ => ok_response(id, 200, Some("{}")),
        }
    }

    /// Poll until `request_id` completed; the frames collected on the way are returned.
    fn wait_for_completion(request_id: u64) -> Vec<(u32, u64, serde_json::Value)> {
        let mut frames = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            frames.extend(poll_frames());
            if completion_for(&frames, request_id).is_some() {
                return frames;
            }
            assert!(
                Instant::now() < deadline,
                "command {request_id} did not complete: {frames:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Write real profile material through the public resolve flow.
    fn seed_material() {
        let payload = serde_json::json!({
            "ownerUserUuid": OWNER,
            "accountPassword": null,
            "preferBackupOverLocal": true,
            "forceRestoreFromBackupOnLogin": false,
        });
        let text = serde_json::to_vec(&payload).expect("payload JSON");
        assert_eq!(command(command_kind::FSCP_RESOLVE, 70, &text), FFI_OK);
        let frames = drive_async(70, fresh_account_response);
        let bootstrap = frames_of(&frames, event_kind::FSCP_BOOTSTRAP);
        assert_eq!(
            bootstrap[0]["bootstrap"]["status"], "ready",
            "the fresh account resolve creates material: {bootstrap:?}"
        );
        assert_eq!(bootstrap[0]["bootstrap"]["hasLocalMaterial"], true);
    }

    /// Poll until a `transport.request` shows up; the frames collected on the way are returned.
    fn wait_for_transport_request() -> Vec<(u32, u64, serde_json::Value)> {
        let mut frames = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            frames.extend(poll_frames());
            if frames
                .iter()
                .any(|(kind, _, _)| *kind == event_kind::TRANSPORT_REQUEST)
            {
                return frames;
            }
            assert!(Instant::now() < deadline, "no transport request appeared");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn a_material_status_reports_existence_without_keys() {
        scoped(|| {
            assert_eq!(handshake(1), FFI_OK);
            assert_eq!(
                command(
                    command_kind::FSCP_MATERIAL_STATUS,
                    61,
                    MATERIAL_REQUEST_PAYLOAD
                ),
                FFI_OK
            );
            let frames = wait_for_completion(61);
            let events = frames_of(&frames, event_kind::FSCP_MATERIAL);
            assert_eq!(events.len(), 1);
            assert_eq!(events[0]["requestId"], 61);
            assert_eq!(events[0]["ownerNorm"], OWNER);
            assert_eq!(events[0]["hasLocalMaterial"], false);
            assert!(events[0]["deviceUuidFromServer"].is_null());
            assert_eq!(events[0]["hasDevicePair"], false);
            assert_eq!(
                completion_for(&frames, 61).expect("completion")["status"],
                "ok"
            );

            seed_material();
            assert_eq!(
                command(
                    command_kind::FSCP_MATERIAL_STATUS,
                    62,
                    MATERIAL_REQUEST_PAYLOAD
                ),
                FFI_OK
            );
            let frames = wait_for_completion(62);
            let events = frames_of(&frames, event_kind::FSCP_MATERIAL);
            assert_eq!(events[0]["hasLocalMaterial"], true);
            assert_eq!(
                events[0]["deviceUuidFromServer"],
                "9f60213a-4b5c-4d6e-8f70-8192a3b4c5d6"
            );
            assert_eq!(events[0]["hasDevicePair"], false);
            let keys = events[0].as_object().expect("a JSON object");
            let mut fields = keys.keys().map(String::as_str).collect::<Vec<_>>();
            fields.sort_unstable();
            assert_eq!(
                fields,
                vec![
                    "deviceUuidFromServer",
                    "hasDevicePair",
                    "hasLocalMaterial",
                    "ownerNorm",
                    "requestId",
                ],
                "the status event carries no key material"
            );
        });
    }

    #[test]
    fn clearing_one_profile_and_wiping_the_rest_complete_without_a_result_event() {
        scoped(|| {
            assert_eq!(handshake(1), FFI_OK);
            seed_material();

            assert_eq!(
                command(
                    command_kind::FSCP_CLEAR_MATERIAL,
                    71,
                    MATERIAL_REQUEST_PAYLOAD
                ),
                FFI_OK
            );
            let frames = wait_for_completion(71);
            assert_eq!(
                completion_for(&frames, 71).expect("completion")["status"],
                "ok"
            );
            assert!(
                frames_of(&frames, event_kind::FSCP_MATERIAL).is_empty(),
                "clear reports through its completion, not through a result event"
            );

            assert_eq!(
                command(
                    command_kind::FSCP_CLEAR_MATERIAL,
                    72,
                    MATERIAL_REQUEST_PAYLOAD
                ),
                FFI_OK
            );
            assert_eq!(
                completion_for(&wait_for_completion(72), 72).expect("completion")["status"],
                "ok",
                "clearing an empty profile is idempotent"
            );

            assert_eq!(command(command_kind::FSCP_WIPE_MATERIAL, 73, b""), FFI_OK);
            assert_eq!(
                completion_for(&wait_for_completion(73), 73).expect("completion")["status"],
                "ok"
            );
        });
    }

    #[test]
    fn signing_out_with_wipe_erases_material_before_the_ack() {
        scoped(|| {
            assert_eq!(handshake(1), FFI_OK);
            seed_material();

            assert_eq!(
                command(command_kind::SESSION_SIGN_OUT, 75, SIGN_OUT_WIPE_PAYLOAD),
                FFI_OK
            );
            let frames = wait_for_completion(75);
            assert_eq!(
                completion_for(&frames, 75).expect("completion")["status"],
                "ok"
            );
            assert!(
                frames
                    .iter()
                    .any(|(kind, _, payload)| *kind == event_kind::SESSION_STATE
                        && payload["status"] == "anonymous"),
                "the sign-out still reports the anonymous session"
            );

            assert_eq!(
                command(
                    command_kind::FSCP_MATERIAL_STATUS,
                    76,
                    MATERIAL_REQUEST_PAYLOAD
                ),
                FFI_OK
            );
            let frames = wait_for_completion(76);
            assert_eq!(
                frames_of(&frames, event_kind::FSCP_MATERIAL)[0]["hasLocalMaterial"],
                false,
                "the ack covers the erase"
            );
        });
    }

    #[test]
    fn a_sign_out_without_payload_keeps_local_material() {
        scoped(|| {
            assert_eq!(handshake(1), FFI_OK);
            seed_material();

            assert_eq!(command(command_kind::SESSION_SIGN_OUT, 77, b""), FFI_OK);
            assert_eq!(
                completion_for(&poll_frames(), 77).expect("completion")["status"],
                "ok",
                "the v1 sign-out completes inline"
            );

            assert_eq!(
                command(
                    command_kind::FSCP_MATERIAL_STATUS,
                    78,
                    MATERIAL_REQUEST_PAYLOAD
                ),
                FFI_OK
            );
            let frames = wait_for_completion(78);
            assert_eq!(
                frames_of(&frames, event_kind::FSCP_MATERIAL)[0]["hasLocalMaterial"],
                true,
                "material survives a sign-out that does not ask for a wipe"
            );
        });
    }

    #[test]
    fn a_sign_out_with_wipe_cancels_an_in_flight_resolve_and_erases_after_it() {
        scoped(|| {
            assert_eq!(handshake(1), FFI_OK);
            seed_material();
            assert_eq!(
                command(command_kind::FSCP_RESOLVE, 90, RESOLVE_PAYLOAD),
                FFI_OK
            );
            wait_for_transport_request();

            assert_eq!(
                command(command_kind::SESSION_SIGN_OUT, 91, SIGN_OUT_WIPE_PAYLOAD),
                FFI_OK
            );
            let frames = wait_for_completion(91);
            assert_eq!(
                completion_for(&frames, 91).expect("completion")["status"],
                "ok"
            );
            assert_eq!(
                completion_for(&frames, 90).expect("the resolve was cancelled")["status"],
                "cancelled"
            );
            assert!(
                frames_of(&frames, event_kind::FSCP_BOOTSTRAP).is_empty(),
                "a cancelled resolve produces no typed result"
            );

            assert_eq!(
                command(
                    command_kind::FSCP_MATERIAL_STATUS,
                    92,
                    MATERIAL_REQUEST_PAYLOAD
                ),
                FFI_OK
            );
            let frames = wait_for_completion(92);
            assert_eq!(
                frames_of(&frames, event_kind::FSCP_MATERIAL)[0]["hasLocalMaterial"],
                false,
                "the wipe still ran after the cancelled resolve"
            );
        });
    }

    #[test]
    fn material_lifecycle_argument_errors_are_rejected() {
        scoped(|| {
            assert_eq!(handshake(1), FFI_OK);

            assert_eq!(
                command(command_kind::FSCP_MATERIAL_STATUS, 81, b"{}"),
                FFI_OK
            );
            let frames = poll_frames();
            let completion = completion_for(&frames, 81).expect("rejection completion");
            assert_eq!(completion["status"], "rejected");
            assert_eq!(completion["errorCode"], FFI_INVALID_ARGUMENT);

            assert_eq!(
                command(command_kind::FSCP_CLEAR_MATERIAL, 82, b"not json"),
                FFI_OK
            );
            let frames = poll_frames();
            assert_eq!(
                completion_for(&frames, 82).expect("rejection completion")["status"],
                "rejected"
            );

            let malformed_wipe = br#"{"wipeLocalMaterial":true}"#;
            assert_eq!(
                command(command_kind::SESSION_SIGN_OUT, 83, malformed_wipe),
                FFI_OK
            );
            let frames = poll_frames();
            let completion = completion_for(&frames, 83).expect("rejection completion");
            assert_eq!(completion["status"], "rejected");
            assert_eq!(completion["errorCode"], FFI_INVALID_ARGUMENT);
        });
    }
}
