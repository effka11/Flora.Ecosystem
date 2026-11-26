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
//! - `ffi_command`/`ffi_cancel` — commands are synchronous and non-blocking in this slice;
//!   completions arrive as `command.completed` events correlated by `request_id`, and a
//!   duplicate `request_id` replays the recorded outcome instead of executing twice.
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
mod runtime;

pub use abi::{
    FFI_ABI_VERSION, FFI_BACKPRESSURE, FFI_BUFFER_TOO_SMALL, FFI_CRITICAL_QUEUE_LIMIT,
    FFI_ENVELOPE_SIZE, FFI_ENVELOPE_VERSION, FFI_INVALID_ARGUMENT, FFI_MAX_PAYLOAD,
    FFI_MAX_SUBSCRIPTIONS, FFI_NOT_HANDSHAKED, FFI_OK, FFI_PANIC, FFI_PAYLOAD_TOO_LARGE,
    FFI_SUBSCRIPTION_LIMIT, FFI_UNKNOWN_REQUEST, FFI_UNSUPPORTED_ABI_VERSION, FFI_UNSUPPORTED_KIND,
    FfiEnvelope, all_events_mask, command_kind, event_kind, event_mask,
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

fn lock_runtime() -> MutexGuard<'static, Runtime> {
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

fn notify_wake() {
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

/// Cancel a request; commands are synchronous in this slice, so a completed id is a no-op and
/// an unknown id is `FFI_UNKNOWN_REQUEST`.
#[unsafe(no_mangle)]
pub extern "C" fn flora_ffi_cancel(request_id: u64) -> i32 {
    guard(|| lock_runtime().cancel(request_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::test_command_kind;
    use std::sync::atomic::{AtomicUsize, Ordering};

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
}
