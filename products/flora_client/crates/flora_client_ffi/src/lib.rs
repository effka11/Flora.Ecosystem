//! `flora-client-ffi` — native core ABI for Mobile (W9a, first slice).
//!
//! Owner: `Flora.Client`. Contract: [`documents/security/ffi_abi.md`]; bridge DTO: `
//! `flora-client-bridge-contracts`; placement: `architecture.md` §8.1; crate rules:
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
//!   caller; async commands are validated by the caller, recorded in flight and executed by
//!   worker threads. `fscp.*`, `fscp.v2.*` and `session.*` run sequentially on one FIFO
//!   `flora-ffi-worker`; `api.request`/`api.upload`/`api.download` run on a dedicated pool of
//!   `FFI_API_WORKER_THREADS` (4) `flora-ffi-api-*` threads sharing a FIFO queue, all under the
//!   common in-flight limit, cancellation and replay rules. Completions arrive as
//!   `command.completed` events correlated by `request_id`; typed results arrive as the
//!   `fscp.bootstrap`/`fscp.epoch`/`session.auth`/`api.response` events immediately before that
//!   completion. A duplicate `request_id` replays the recorded outcome instead of executing twice.
//! - The FCS-2 commands (`fscp.v2.materialEnsure`/`establishOutbound`/`establishInbound`/`sendDm`/
//!   `receiveDm`, `feature = "fcs2"`) run on the same single worker against a per-owner v2 store
//!   and answer with the `fscp.v2.material`/`session`/`sent`/`received` event before their
//!   completion. Without the feature the kinds are [`FFI_UNSUPPORTED_KIND`].
//! - `transport.request`/`transport.response` — the host transport seam: the core names one
//!   operation from a closed table (no URL, no credential), the host performs the HTTP call and
//!   answers with `ffi_command(TRANSPORT_RESPONSE, …)`. The transport request slot stays on the
//!   single worker; API pool threads never touch it.
//! - `session.*`/`api.*` commands answer with the typed `session.auth`/`api.response` event
//!   before their completion. The host installs the host-call boundary (`http_execute`,
//!   `http_transfer`, `dpop_sign`, token store callbacks) with [`flora_ffi_set_host_services`];
//!   tokens, passwords and server verification tokens never cross the bridge (`ffi_abi.md` §2.5).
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
mod api_proxy;
mod async_engine;
#[cfg(feature = "fcs2")]
mod fscp_v2_jobs;
mod host_services;
mod runtime;
mod session;
#[cfg(test)]
mod session_api_tests;
#[cfg(feature = "fcs2")]
mod state_store;

pub use abi::{
    FFI_ABI_VERSION, FFI_ASYNC_INFLIGHT_LIMIT, FFI_BACKPRESSURE, FFI_BUFFER_TOO_SMALL,
    FFI_CRITICAL_QUEUE_LIMIT, FFI_ENVELOPE_SIZE, FFI_ENVELOPE_VERSION, FFI_FSCP_ERROR,
    FFI_FSCP_IDENTITY_REBIND, FFI_HOST_ERROR, FFI_INVALID_ARGUMENT, FFI_MAX_PAYLOAD,
    FFI_MAX_SUBSCRIPTIONS, FFI_NOT_HANDSHAKED, FFI_OK, FFI_PANIC, FFI_PAYLOAD_TOO_LARGE,
    FFI_SUBSCRIPTION_LIMIT, FFI_TRANSPORT_TIMEOUT_MS, FFI_UNKNOWN_REQUEST,
    FFI_UNSUPPORTED_ABI_VERSION, FFI_UNSUPPORTED_KIND, FfiEnvelope, all_events_mask, command_kind,
    event_kind, event_mask,
};
pub use host_services::{FloraFfiHostServices, flora_ffi_set_host_services};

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

fn wake_matches(kind_mask: u32, queued_mask: u32) -> bool {
    kind_mask & queued_mask != 0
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
        let (targets, queued_mask) = {
            let runtime = lock_runtime();
            (runtime.wake_targets(), runtime.queued_kind_mask())
        };
        for (callback, user_data, kind_mask) in targets {
            if wake_matches(kind_mask, queued_mask) {
                callback(user_data as *mut c_void);
            }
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

    pub(super) fn scoped(body: impl FnOnce()) {
        static TEST_LOCK: Mutex<()> = Mutex::new(());
        let _guard = TEST_LOCK
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        lock_runtime().reset_for_tests();
        body();
    }

    pub(super) fn command(kind: u32, request_id: u64, payload: &[u8]) -> i32 {
        unsafe { flora_ffi_command(kind, request_id, payload.as_ptr(), payload.len()) }
    }

    pub(super) fn handshake(request_id: u64) -> i32 {
        command(
            command_kind::BRIDGE_HANDSHAKE,
            request_id,
            br#"{"bridge_abi_version":1,"ui_build_id":"ui-test+build.1"}"#,
        )
    }

    pub(super) fn poll_frames() -> Vec<(u32, u64, serde_json::Value)> {
        // One frame can carry a whole `fscp2:` wire, so the buffer covers the payload limit plus
        // the envelope of the batch.
        let mut buffer = vec![0_u8; FFI_MAX_PAYLOAD + 64 * 1024];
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
            assert_eq!(frames[0].2["bridge_abi_version"], 1);
            assert_eq!(frames[1].2["status"], "anonymous");
            assert_eq!(frames[2].2["status"], "ok");
            assert_eq!(frames[2].2["requestId"], 1);
        });
    }

    #[test]
    fn a_current_abi_handshake_is_accepted_too() {
        scoped(|| {
            let status = command(
                command_kind::BRIDGE_HANDSHAKE,
                1,
                br#"{"bridge_abi_version":2,"ui_build_id":"ui-test+build.2"}"#,
            );
            assert_eq!(status, FFI_OK);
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
            assert_eq!(frames[0].2["bridge_abi_version"], 2);
            assert_eq!(frames[0].2["ui_build_id"], "ui-test+build.2");
            assert_eq!(frames[2].2["status"], "ok");
        });
    }

    #[test]
    fn an_incompatible_abi_is_refused_not_downgraded() {
        scoped(|| {
            for (request_id, payload, expected_code) in [
                (
                    1,
                    &br#"{"bridge_abi_version":3,"ui_build_id":"ui-newer"}"#[..],
                    FFI_UNSUPPORTED_ABI_VERSION,
                ),
                (
                    2,
                    &br#"{"bridge_abi_version":0,"ui_build_id":"ui-stale"}"#[..],
                    FFI_INVALID_ARGUMENT,
                ),
            ] {
                let status = command(command_kind::BRIDGE_HANDSHAKE, request_id, payload);
                assert_eq!(status, FFI_OK);
                let frames = poll_frames();
                assert_eq!(frames.len(), 1);
                assert_eq!(frames[0].0, event_kind::COMMAND_COMPLETED);
                assert_eq!(frames[0].2["status"], "rejected");
                assert_eq!(frames[0].2["errorCode"], expected_code);
            }
            assert_eq!(
                command(command_kind::BRIDGE_PING, 3, b""),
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
            // The FCS-2 kinds are part of the command table only in a `fcs2` build.
            #[cfg(not(feature = "fcs2"))]
            {
                assert_eq!(
                    command(command_kind::FSCP_V2_MATERIAL_ENSURE, 3, b"{}"),
                    FFI_UNSUPPORTED_KIND
                );
                assert_eq!(
                    command(command_kind::FSCP_V2_APPLY_D2D_ENVELOPE, 4, b"{}"),
                    FFI_UNSUPPORTED_KIND
                );
                assert_eq!(
                    command(command_kind::FSCP_V2_BOOTSTRAP_EPOCH, 5, b"{}"),
                    FFI_UNSUPPORTED_KIND
                );
                assert_eq!(
                    command(command_kind::FSCP_V2_PREPARE_D2D_TARGET, 6, b"{}"),
                    FFI_UNSUPPORTED_KIND
                );
                assert_eq!(
                    command(command_kind::FSCP_V2_SEND_D2D_RECOVERY, 7, b"{}"),
                    FFI_UNSUPPORTED_KIND
                );
            }
        });
    }

    #[test]
    fn the_d2d_envelope_built_event_kind_is_subscribable_and_the_next_kind_is_not() {
        scoped(|| {
            extern "C" fn noop(_user_data: *mut c_void) {}
            let id = flora_ffi_subscribe(
                event_mask(event_kind::FSCP_V2_D2D_ENVELOPE_BUILT),
                Some(noop),
                std::ptr::null_mut(),
            );
            assert_ne!(id, 0, "event kind 22 is a defined subscription bit");
            assert_eq!(flora_ffi_unsubscribe(id), FFI_OK);
            let backup = flora_ffi_subscribe(
                event_mask(event_kind::FSCP_V2_BACKUP_OUTCOME),
                Some(noop),
                std::ptr::null_mut(),
            );
            assert_ne!(backup, 0, "event kind 23 is a defined subscription bit");
            assert_eq!(flora_ffi_unsubscribe(backup), FFI_OK);
            let proof = flora_ffi_subscribe(
                event_mask(event_kind::FSCP_V2_DEVICE_PROOF),
                Some(noop),
                std::ptr::null_mut(),
            );
            assert_ne!(proof, 0, "event kind 24 is a defined subscription bit");
            assert_eq!(flora_ffi_unsubscribe(proof), FFI_OK);
            let previous = flora_ffi_subscribe(
                event_mask(event_kind::FSCP_V2_D2D_TARGET_PREPARED),
                Some(noop),
                std::ptr::null_mut(),
            );
            assert_ne!(previous, 0, "event kind 21 is a defined subscription bit");
            assert_eq!(flora_ffi_unsubscribe(previous), FFI_OK);
            let session_auth = flora_ffi_subscribe(
                event_mask(event_kind::SESSION_AUTH),
                Some(noop),
                std::ptr::null_mut(),
            );
            assert_ne!(
                session_auth, 0,
                "event kind 25 is a defined subscription bit"
            );
            assert_eq!(flora_ffi_unsubscribe(session_auth), FFI_OK);
            let api_response = flora_ffi_subscribe(
                event_mask(event_kind::API_RESPONSE),
                Some(noop),
                std::ptr::null_mut(),
            );
            assert_ne!(
                api_response, 0,
                "event kind 26 is a defined subscription bit"
            );
            assert_eq!(flora_ffi_unsubscribe(api_response), FFI_OK);
            assert_eq!(
                flora_ffi_subscribe(1 << event_kind::COUNT, Some(noop), std::ptr::null_mut()),
                0,
                "event kind 27 is undefined"
            );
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

    #[test]
    fn a_wake_callback_only_matches_its_subscribed_kinds() {
        assert!(!wake_matches(
            event_mask(event_kind::API_RESPONSE),
            event_mask(event_kind::SESSION_STATE) | event_mask(event_kind::COMMAND_COMPLETED)
        ));
        assert!(wake_matches(
            event_mask(event_kind::API_RESPONSE),
            event_mask(event_kind::SESSION_STATE) | event_mask(event_kind::API_RESPONSE)
        ));
    }

    #[test]
    fn the_queued_kind_mask_reflects_queued_events() {
        scoped(|| {
            handshake(1);
            let queued = lock_runtime().queued_kind_mask();
            assert_ne!(queued & event_mask(event_kind::SESSION_STATE), 0);
            assert_eq!(queued & event_mask(event_kind::API_RESPONSE), 0);
            let _ = poll_frames();
            assert_eq!(lock_runtime().queued_kind_mask(), 0);
        });
    }

    const RESOLVE_PAYLOAD: &[u8] = br#"{"ownerUserUuid":"4d0f1e2a-3b4c-4d5e-9f60-718293a4b5c6","accountPassword":null,"preferBackupOverLocal":true,"forceRestoreFromBackupOnLogin":false}"#;
    const SYNC_PAYLOAD: &[u8] = br#"{"ownerUserUuid":"4d0f1e2a-3b4c-4d5e-9f60-718293a4b5c6","accountPassword":null,"autoPublishOnMismatch":true,"preferBackupOverLocal":true,"forceRestoreFromBackupOnLogin":false,"skipKeyBackupUpload":false,"authoritativeOverwrite":false}"#;
    const EPOCH_PAYLOAD: &[u8] = br#"{"lastEpoch":3,"lastSequence":7}"#;

    pub(super) fn frames_of(
        frames: &[(u32, u64, serde_json::Value)],
        kind: u32,
    ) -> Vec<&serde_json::Value> {
        frames
            .iter()
            .filter(|(frame_kind, _, _)| *frame_kind == kind)
            .map(|(_, _, payload)| payload)
            .collect()
    }

    pub(super) fn completion_for(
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
    pub(super) fn wait_for_completion(request_id: u64) -> Vec<(u32, u64, serde_json::Value)> {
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

    /// FCS-2 commands (`feature = "fcs2"`): the bridge payloads, the four result events and the
    /// sign-out wipe of the per-owner v2 store.
    #[cfg(feature = "fcs2")]
    mod v2 {
        use super::*;
        use flora_client_native::{decode_base64url_strict_v2, encode_base64url_v2};
        use std::sync::Arc;

        const A_USER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
        const A_DEVICE: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaab";
        const A_EPOCH: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaac";
        const A_EPOCH_NEXT: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaae";
        const A_SIGNED_PRE_KEY: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaad";
        const APPROVAL_TARGET_DEVICE: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaf";
        const APPROVAL_TARGET_SIGNED_PRE_KEY: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaab0";

        const B_USER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        const B_DEVICE: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbc";
        const B_EPOCH: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbd";
        const B_SIGNED_PRE_KEY: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbe";
        const C_USER: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
        const C_DEVICE: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccd";

        const CREATED_AT: &str = "2026-12-04T09:10:11.012Z";
        const RECEIVED_AT: i64 = 1_765_000_000;
        const MESSAGE_UUID: &str = "0192f3a4-5b6c-7d8e-9f01-0000000006a0";
        /// `conversation_uuid_dm_v2(A_USER, B_USER)`: the kernel re-derives and checks it.
        const CONVERSATION_UUID: &str = "17caed55-ccf4-5fd2-8dc6-286a38ddea14";

        /// What the core generated for one owner, read back from its store in the test.
        struct DeviceFacts {
            bundle: serde_json::Value,
            user_uuid: String,
            device_uuid: String,
            key_epoch_id: String,
            device_key_id: String,
            identity_dh_public_key_base64_url: String,
            account_ed25519_public_key_base64_url: String,
            account_ml_dsa_65_public_key_base64_url: String,
        }

        fn payload(value: &serde_json::Value) -> Vec<u8> {
            serde_json::to_vec(value).expect("payload JSON")
        }

        fn v2_store(owner: &str) -> Option<Arc<Mutex<flora_client_native::NativeV2Stores>>> {
            lock_runtime().v2_store_for_test(owner)
        }

        fn device_facts(owner: &str) -> DeviceFacts {
            let store = v2_store(owner).expect("materialEnsure created the store");
            let store = store.lock().unwrap_or_else(|poison| poison.into_inner());
            let material = store
                .device_material()
                .expect("the store is readable")
                .expect("material exists after materialEnsure");
            let (account_ed25519, account_ml_dsa_65) = material.account_identity_public();
            DeviceFacts {
                bundle: material
                    .active_device_bundle()
                    .expect("the bundle verifies"),
                user_uuid: material.user_uuid().to_string(),
                device_uuid: material.device_uuid().to_string(),
                key_epoch_id: material.key_epoch_id().to_string(),
                device_key_id: material.device_key_id().to_string(),
                identity_dh_public_key_base64_url: encode_base64url_v2(
                    material.identity_dh_public_key().as_bytes(),
                ),
                account_ed25519_public_key_base64_url: encode_base64url_v2(&account_ed25519),
                account_ml_dsa_65_public_key_base64_url: encode_base64url_v2(&account_ml_dsa_65),
            }
        }

        fn material_request(
            owner: &str,
            device: &str,
            epoch: &str,
            signed_pre_key: &str,
        ) -> serde_json::Value {
            serde_json::json!({
                "ownerUserUuid": owner,
                "deviceUuid": device,
                "keyEpochId": epoch,
                "signedPreKeyId": signed_pre_key,
                "oneTimePreKeyIds": [],
            })
        }

        /// Run one `fscp.v2.materialEnsure` and return what the core stored.
        fn ensure(
            request_id: u64,
            owner: &str,
            device: &str,
            epoch: &str,
            signed_pre_key: &str,
        ) -> DeviceFacts {
            let request = material_request(owner, device, epoch, signed_pre_key);
            assert_eq!(
                command(
                    command_kind::FSCP_V2_MATERIAL_ENSURE,
                    request_id,
                    &payload(&request)
                ),
                FFI_OK
            );
            let frames = wait_for_completion(request_id);
            let state = frames_of(&frames, event_kind::FSCP_V2_MATERIAL_STATE);
            assert_eq!(state.len(), 1, "one material event per command");
            assert_eq!(state[0]["requestId"].as_u64(), Some(request_id));
            assert_eq!(state[0]["ownerUserUuid"], owner);
            assert_eq!(state[0]["hasMaterial"], true);
            assert_eq!(
                completion_for(&frames, request_id).expect("completion")["status"],
                "ok"
            );
            device_facts(owner)
        }

        fn establish_outbound(request_id: u64, a: &DeviceFacts, b: &DeviceFacts) -> i32 {
            let request = serde_json::json!({
                "ownerUserUuid": a.user_uuid,
                "recipientDeviceBundleJson": b.bundle.to_string(),
                "recipientOneTimePreKeyId": serde_json::Value::Null,
            });
            command(
                command_kind::FSCP_V2_ESTABLISH_OUTBOUND,
                request_id,
                &payload(&request),
            )
        }

        fn send_request(
            a: &DeviceFacts,
            b: &DeviceFacts,
            session_id: &str,
            handshake: &serde_json::Value,
            key_epoch_id: &str,
        ) -> serde_json::Value {
            serde_json::json!({
                "ownerUserUuid": a.user_uuid,
                "conversationUuid": CONVERSATION_UUID,
                "keyEpochId": key_epoch_id,
                "messageUuid": MESSAGE_UUID,
                "messageKeyId": MESSAGE_UUID,
                "senderUserUuid": a.user_uuid,
                "senderDeviceUuid": a.device_uuid,
                "createdAt": CREATED_AT,
                "plaintext": {
                    "type": "blocks",
                    "version": 2,
                    "blocks": [{"kind": "text", "body": "FCS-2 over the bridge"}],
                    "clientCreatedAt": CREATED_AT,
                    "frankingKeyBase64Url": serde_json::Value::Null,
                },
                "recipients": [{
                    "userUuid": b.user_uuid,
                    "deviceUuid": b.device_uuid,
                    "recipientDeviceKeyId": b.device_key_id,
                    "sessionId": session_id,
                    "handshake": handshake,
                }],
                "senderDeviceKeyBundle": a.bundle,
                "frankTagBase64Url": serde_json::Value::Null,
                "senderDevices": [{
                    "userUuid": a.user_uuid,
                    "deviceUuid": a.device_uuid,
                    "deviceKeyId": a.device_key_id,
                }],
                "receiverDevices": [{
                    "userUuid": b.user_uuid,
                    "deviceUuid": b.device_uuid,
                    "deviceKeyId": b.device_key_id,
                }],
                "senderOtherEpochDevices": [],
            })
        }

        fn receive_request(
            receiver: &DeviceFacts,
            wire: &str,
            sender: &DeviceFacts,
        ) -> serde_json::Value {
            serde_json::json!({
                "ownerUserUuid": receiver.user_uuid,
                "wire": wire,
                "senderUserUuid": sender.user_uuid,
                "senderDeviceUuid": sender.device_uuid,
                "senderDeviceStatus": "active",
                "senderEpochCurrent": true,
                "senderBundleRevisionRetained": true,
                "receivedAtUnixSeconds": RECEIVED_AT,
            })
        }

        /// The handshake block and ratchet key exactly as they appear on the wire.
        fn wire_facts(wire: &str) -> (String, String, serde_json::Value) {
            let body = wire.strip_prefix("fscp2:").expect("the wire prefix");
            let inner = decode_base64url_strict_v2(body).expect("the wire body decodes");
            let envelope: serde_json::Value =
                serde_json::from_slice(&inner).expect("the wire body is JSON");
            let recipient = &envelope["recipients"][0];
            let handshake = &recipient["handshake"];
            (
                handshake["sessionIdBase64Url"]
                    .as_str()
                    .expect("the wire session id")
                    .to_owned(),
                recipient["ratchetHeader"]["dhPublicBase64Url"]
                    .as_str()
                    .expect("the initiator ratchet key")
                    .to_owned(),
                serde_json::json!({
                    "recipientDeviceKeyId": handshake["recipientDeviceKeyId"],
                    "recipientSignedPreKeyId": handshake["recipientSignedPreKeyId"],
                    "recipientOneTimePreKeyId": handshake["recipientOneTimePreKeyId"],
                    "ephemeralPublicKeyBase64Url": handshake["ephemeralPublicKeyBase64Url"],
                    "mlKemCiphertextBase64Url": handshake["kemCiphertextBase64Url"],
                }),
            )
        }

        /// One endpoint identity as the bridge safety-number request carries it.
        fn safety_identity(facts: &DeviceFacts) -> serde_json::Value {
            serde_json::json!({
                "userUuid": facts.user_uuid,
                "keyEpochId": facts.key_epoch_id,
                "ed25519PublicKeyBase64Url": facts.account_ed25519_public_key_base64_url,
                "mlDsa65PublicKeyBase64Url": facts.account_ml_dsa_65_public_key_base64_url,
            })
        }

        fn safety_request(first: &DeviceFacts, second: &DeviceFacts) -> serde_json::Value {
            serde_json::json!({
                "conversationUuid": CONVERSATION_UUID,
                "first": safety_identity(first),
                "second": safety_identity(second),
            })
        }

        fn d2d_request(
            owner: &str,
            recovery_request_id: &str,
            source_device_uuid: &str,
            expires_at_unix_seconds: i64,
        ) -> serde_json::Value {
            serde_json::json!({
                "ownerUserUuid": owner,
                "recoveryRequestId": recovery_request_id,
                "sourceDeviceUuid": source_device_uuid,
                "expiresAtUnixSeconds": expires_at_unix_seconds,
                "envelope": {"envelopeVersion": 1},
                "sourceBundle": {"deviceUuid": source_device_uuid},
            })
        }

        /// Both ends ensured, A's outbound session established and one real DM sent.
        struct SentDm {
            facts_a: DeviceFacts,
            facts_b: DeviceFacts,
            session_id: String,
            handshake: serde_json::Value,
            wire: String,
        }

        fn sent_dm(first_id: u64) -> SentDm {
            let facts_a = ensure(first_id, A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
            let facts_b = ensure(first_id + 1, B_USER, B_DEVICE, B_EPOCH, B_SIGNED_PRE_KEY);
            assert_eq!(establish_outbound(first_id + 2, &facts_a, &facts_b), FFI_OK);
            let frames = wait_for_completion(first_id + 2);
            let session = frames_of(&frames, event_kind::FSCP_V2_SESSION);
            assert_eq!(session.len(), 1);
            let session_id = session[0]["sessionId"]
                .as_str()
                .expect("session id")
                .to_owned();
            let handshake = session[0]["handshake"].clone();
            let send = send_request(
                &facts_a,
                &facts_b,
                &session_id,
                &handshake,
                &facts_a.key_epoch_id,
            );
            assert_eq!(
                command(command_kind::FSCP_V2_SEND_DM, first_id + 3, &payload(&send)),
                FFI_OK
            );
            let frames = wait_for_completion(first_id + 3);
            let sent = frames_of(&frames, event_kind::FSCP_V2_SENT);
            assert_eq!(sent.len(), 1);
            let wire = sent[0]["wire"].as_str().expect("the wire").to_owned();
            SentDm {
                facts_a,
                facts_b,
                session_id,
                handshake,
                wire,
            }
        }

        /// The pending target of an approval: a second material of the same owner and epoch, so
        /// `newDeviceKeyId` is the kernel's UUIDv5 derivation and both public halves are real.
        struct ApprovalTarget {
            device_uuid: String,
            device_key_id: String,
            ed25519_public_key_base64_url: String,
            ml_dsa65_public_key_base64_url: String,
        }

        fn approval_target() -> ApprovalTarget {
            let store = flora_client_native::NativeV2Stores::new(A_USER).expect("target store");
            let material = store
                .ensure_device_material(&flora_client_native::FscpV2DeviceMaterialSpecV2 {
                    user_uuid: uuid::Uuid::parse_str(A_USER).expect("owner uuid"),
                    device_uuid: uuid::Uuid::parse_str(APPROVAL_TARGET_DEVICE)
                        .expect("target uuid"),
                    key_epoch_id: uuid::Uuid::parse_str(A_EPOCH).expect("epoch uuid"),
                    signed_pre_key_id: uuid::Uuid::parse_str(APPROVAL_TARGET_SIGNED_PRE_KEY)
                        .expect("signed pre-key uuid"),
                    one_time_pre_key_ids: Vec::new(),
                })
                .expect("target material");
            ApprovalTarget {
                device_uuid: material.device_uuid().to_string(),
                device_key_id: material.device_key_id().to_string(),
                ed25519_public_key_base64_url: encode_base64url_v2(
                    &material.signing_ed25519_public_key(),
                ),
                ml_dsa65_public_key_base64_url: encode_base64url_v2(
                    &material.signing_ml_dsa_65_public_key(),
                ),
            }
        }

        fn approval_request(
            owner: &str,
            approving_device_uuid: &str,
            approving_device_status: &str,
            key_epoch_id: &str,
            target: &ApprovalTarget,
        ) -> serde_json::Value {
            serde_json::json!({
                "ownerUserUuid": owner,
                "approvingDeviceUuid": approving_device_uuid,
                "approvingDeviceStatus": approving_device_status,
                "keyEpochId": key_epoch_id,
                "newDeviceUuid": target.device_uuid,
                "newDeviceKeyId": target.device_key_id,
                "newDeviceSigningEd25519PublicKeyBase64Url":
                    target.ed25519_public_key_base64_url,
                "newDeviceSigningMlDsa65PublicKeyBase64Url":
                    target.ml_dsa65_public_key_base64_url,
            })
        }

        #[test]
        fn a_directed_session_opens_and_replays_over_the_bridge() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();

                let facts_a = ensure(101, A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                let facts_b = ensure(102, B_USER, B_DEVICE, B_EPOCH, B_SIGNED_PRE_KEY);
                assert_ne!(facts_a.device_key_id, facts_b.device_key_id);

                // A derives the initiator side against B's published active bundle.
                assert_eq!(establish_outbound(103, &facts_a, &facts_b), FFI_OK);
                let frames = wait_for_completion(103);
                let outbound = frames_of(&frames, event_kind::FSCP_V2_SESSION);
                assert_eq!(outbound.len(), 1);
                assert_eq!(outbound[0]["requestId"].as_u64(), Some(103));
                let session_id = outbound[0]["sessionId"]
                    .as_str()
                    .expect("the stored session id")
                    .to_owned();
                let handshake_dto = outbound[0]["handshake"].clone();
                assert!(
                    handshake_dto.is_object(),
                    "an outbound establishment returns its handshake: {outbound:?}"
                );

                // A sends the first DM; the event carries the exact persisted wire.
                let send = send_request(
                    &facts_a,
                    &facts_b,
                    &session_id,
                    &handshake_dto,
                    &facts_a.key_epoch_id,
                );
                assert_eq!(
                    command(command_kind::FSCP_V2_SEND_DM, 104, &payload(&send)),
                    FFI_OK
                );
                let frames = wait_for_completion(104);
                let sent = frames_of(&frames, event_kind::FSCP_V2_SENT);
                assert_eq!(sent.len(), 1);
                assert_eq!(sent[0]["messageUuid"], MESSAGE_UUID);
                let wire = sent[0]["wire"].as_str().expect("the wire").to_owned();
                assert!(wire.starts_with("fscp2:"), "{wire}");

                // B answers the handshake exactly as it appears on the wire.
                let (wire_session, ratchet_dh, wire_handshake) = wire_facts(&wire);
                assert_eq!(wire_session, session_id);
                let inbound = serde_json::json!({
                    "ownerUserUuid": facts_b.user_uuid,
                    "senderUserUuid": facts_a.user_uuid,
                    "senderDeviceUuid": facts_a.device_uuid,
                    "senderKeyEpochId": facts_a.key_epoch_id,
                    "senderIdentityDhPublicKeyBase64Url": facts_a.identity_dh_public_key_base64_url,
                    "handshake": wire_handshake,
                    "receivedSessionId": wire_session,
                    "initiatorRatchetDhPublicKeyBase64Url": ratchet_dh,
                });
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_ESTABLISH_INBOUND,
                        105,
                        &payload(&inbound)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(105);
                let inbound_session = frames_of(&frames, event_kind::FSCP_V2_SESSION);
                assert_eq!(inbound_session.len(), 1);
                assert_eq!(inbound_session[0]["sessionId"], session_id.as_str());
                assert!(
                    inbound_session[0]["handshake"].is_null(),
                    "an inbound session carries no handshake"
                );

                // The first delivery opens the message...
                let receive = receive_request(&facts_b, &wire, &facts_a);
                assert_eq!(
                    command(command_kind::FSCP_V2_RECEIVE_DM, 106, &payload(&receive)),
                    FFI_OK
                );
                let frames = wait_for_completion(106);
                let received = frames_of(&frames, event_kind::FSCP_V2_RECEIVED);
                assert_eq!(received.len(), 1);
                assert_eq!(received[0]["outcome"], "opened");
                let plaintext = received[0]["plaintextJson"]
                    .as_str()
                    .expect("the opened plaintext")
                    .to_owned();
                assert!(plaintext.contains("FCS-2 over the bridge"), "{plaintext}");
                assert!(received[0]["rejection"].is_null());
                // A's first wire carries its bundle, so D54 is a first contact and the
                // verified account identity travels with the event.
                assert_eq!(received[0]["identityVerdict"], "firstContact");
                let sender_identity = &received[0]["senderIdentity"];
                assert_eq!(sender_identity["userUuid"], facts_a.user_uuid.as_str());
                assert_eq!(sender_identity["keyEpochId"], facts_a.key_epoch_id.as_str());
                assert_eq!(
                    sender_identity["ed25519PublicKeyBase64Url"],
                    facts_a.account_ed25519_public_key_base64_url.as_str()
                );
                assert_eq!(
                    sender_identity["mlDsa65PublicKeyBase64Url"],
                    facts_a.account_ml_dsa_65_public_key_base64_url.as_str()
                );

                // ...and an exact redelivery replays the stored result.
                assert_eq!(
                    command(command_kind::FSCP_V2_RECEIVE_DM, 107, &payload(&receive)),
                    FFI_OK
                );
                let frames = wait_for_completion(107);
                let replayed = frames_of(&frames, event_kind::FSCP_V2_RECEIVED);
                assert_eq!(replayed.len(), 1);
                assert_eq!(replayed[0]["outcome"], "stored");
                assert_eq!(replayed[0]["plaintextJson"], plaintext.as_str());
                // A replay is decided before the anchors: it carries no D54 result.
                assert!(replayed[0]["identityVerdict"].is_null());
                assert!(replayed[0]["senderIdentity"].is_null());
                assert_eq!(
                    completion_for(&frames, 107).expect("completion")["status"],
                    "ok"
                );
            });
        }

        /// The first-contact send as the mobile host builds it: no `senderDeviceKeyBundle`,
        /// because the native ABI exposes no bundle getter.
        fn send_request_without_bundle(
            a: &DeviceFacts,
            b: &DeviceFacts,
            session_id: &str,
            handshake: &serde_json::Value,
            key_epoch_id: &str,
        ) -> serde_json::Value {
            let mut request = send_request(a, b, session_id, handshake, key_epoch_id);
            request["senderDeviceKeyBundle"] = serde_json::Value::Null;
            request
        }

        #[test]
        fn a_first_contact_send_without_a_host_bundle_resolves_it_from_the_store() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();

                let facts_a = ensure(201, A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                let facts_b = ensure(202, B_USER, B_DEVICE, B_EPOCH, B_SIGNED_PRE_KEY);

                assert_eq!(establish_outbound(203, &facts_a, &facts_b), FFI_OK);
                let frames = wait_for_completion(203);
                let outbound = frames_of(&frames, event_kind::FSCP_V2_SESSION);
                assert_eq!(outbound.len(), 1);
                let session_id = outbound[0]["sessionId"]
                    .as_str()
                    .expect("the stored session id")
                    .to_owned();
                let handshake_dto = outbound[0]["handshake"].clone();

                // The host sends `senderDeviceKeyBundle: null`; the store's own material
                // must supply the §3.3 envelope copy.
                let send = send_request_without_bundle(
                    &facts_a,
                    &facts_b,
                    &session_id,
                    &handshake_dto,
                    &facts_a.key_epoch_id,
                );
                assert_eq!(
                    command(command_kind::FSCP_V2_SEND_DM, 204, &payload(&send)),
                    FFI_OK
                );
                let frames = wait_for_completion(204);
                let sent = frames_of(&frames, event_kind::FSCP_V2_SENT);
                assert_eq!(sent.len(), 1);
                assert_eq!(sent[0]["messageUuid"], MESSAGE_UUID);
                let wire = sent[0]["wire"].as_str().expect("the wire").to_owned();
                assert!(wire.starts_with("fscp2:"), "{wire}");

                // B answers the handshake exactly as it appears on the wire.
                let (wire_session, ratchet_dh, wire_handshake) = wire_facts(&wire);
                assert_eq!(wire_session, session_id);
                let inbound = serde_json::json!({
                    "ownerUserUuid": facts_b.user_uuid,
                    "senderUserUuid": facts_a.user_uuid,
                    "senderDeviceUuid": facts_a.device_uuid,
                    "senderKeyEpochId": facts_a.key_epoch_id,
                    "senderIdentityDhPublicKeyBase64Url": facts_a.identity_dh_public_key_base64_url,
                    "handshake": wire_handshake,
                    "receivedSessionId": wire_session,
                    "initiatorRatchetDhPublicKeyBase64Url": ratchet_dh,
                });
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_ESTABLISH_INBOUND,
                        205,
                        &payload(&inbound)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(205);
                let inbound_session = frames_of(&frames, event_kind::FSCP_V2_SESSION);
                assert_eq!(inbound_session.len(), 1);
                assert_eq!(inbound_session[0]["sessionId"], session_id.as_str());

                let receive = receive_request(&facts_b, &wire, &facts_a);
                assert_eq!(
                    command(command_kind::FSCP_V2_RECEIVE_DM, 206, &payload(&receive)),
                    FFI_OK
                );
                let frames = wait_for_completion(206);
                let received = frames_of(&frames, event_kind::FSCP_V2_RECEIVED);
                assert_eq!(received.len(), 1);
                assert_eq!(received[0]["outcome"], "opened");
                let plaintext = received[0]["plaintextJson"]
                    .as_str()
                    .expect("the opened plaintext");
                assert!(plaintext.contains("FCS-2 over the bridge"), "{plaintext}");
            });
        }

        /// A second fresh handshake from the same sender epoch binds the recorded anchor.
        #[test]
        fn a_bound_receive_reports_the_recorded_sender_identity() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();

                let sent = sent_dm(301);

                // First contact: B answers the handshake, then opens the wire.
                let (wire_session, ratchet_dh, wire_handshake) = wire_facts(&sent.wire);
                assert_eq!(wire_session, sent.session_id);
                let inbound = serde_json::json!({
                    "ownerUserUuid": sent.facts_b.user_uuid,
                    "senderUserUuid": sent.facts_a.user_uuid,
                    "senderDeviceUuid": sent.facts_a.device_uuid,
                    "senderKeyEpochId": sent.facts_a.key_epoch_id,
                    "senderIdentityDhPublicKeyBase64Url":
                        sent.facts_a.identity_dh_public_key_base64_url,
                    "handshake": wire_handshake,
                    "receivedSessionId": wire_session,
                    "initiatorRatchetDhPublicKeyBase64Url": ratchet_dh,
                });
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_ESTABLISH_INBOUND,
                        305,
                        &payload(&inbound)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(305);
                assert_eq!(frames_of(&frames, event_kind::FSCP_V2_SESSION).len(), 1);
                let receive = receive_request(&sent.facts_b, &sent.wire, &sent.facts_a);
                assert_eq!(
                    command(command_kind::FSCP_V2_RECEIVE_DM, 306, &payload(&receive)),
                    FFI_OK
                );
                let frames = wait_for_completion(306);
                let first = frames_of(&frames, event_kind::FSCP_V2_RECEIVED);
                assert_eq!(first[0]["outcome"], "opened");
                assert_eq!(first[0]["identityVerdict"], "firstContact");

                // A fresh outbound session under a new message uuid: B sees the same sender
                // epoch and records the anchor, so the second fresh wire is Bound.
                assert_eq!(
                    establish_outbound(307, &sent.facts_a, &sent.facts_b),
                    FFI_OK
                );
                let frames = wait_for_completion(307);
                let session = frames_of(&frames, event_kind::FSCP_V2_SESSION);
                let second_session = session[0]["sessionId"]
                    .as_str()
                    .expect("the second session id")
                    .to_owned();
                let second_handshake = session[0]["handshake"].clone();
                let mut send = send_request(
                    &sent.facts_a,
                    &sent.facts_b,
                    &second_session,
                    &second_handshake,
                    &sent.facts_a.key_epoch_id,
                );
                send["messageUuid"] = serde_json::json!("0192f3a4-5b6c-7d8e-9f01-0000000006a1");
                send["messageKeyId"] = serde_json::json!("0192f3a4-5b6c-7d8e-9f01-0000000006a1");
                assert_eq!(
                    command(command_kind::FSCP_V2_SEND_DM, 308, &payload(&send)),
                    FFI_OK
                );
                let frames = wait_for_completion(308);
                let sent_again = frames_of(&frames, event_kind::FSCP_V2_SENT);
                let second_wire = sent_again[0]["wire"]
                    .as_str()
                    .expect("the second wire")
                    .to_owned();
                let (second_wire_session, second_ratchet_dh, second_wire_handshake) =
                    wire_facts(&second_wire);
                assert_eq!(second_wire_session, second_session);
                let inbound = serde_json::json!({
                    "ownerUserUuid": sent.facts_b.user_uuid,
                    "senderUserUuid": sent.facts_a.user_uuid,
                    "senderDeviceUuid": sent.facts_a.device_uuid,
                    "senderKeyEpochId": sent.facts_a.key_epoch_id,
                    "senderIdentityDhPublicKeyBase64Url":
                        sent.facts_a.identity_dh_public_key_base64_url,
                    "handshake": second_wire_handshake,
                    "receivedSessionId": second_wire_session,
                    "initiatorRatchetDhPublicKeyBase64Url": second_ratchet_dh,
                });
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_ESTABLISH_INBOUND,
                        309,
                        &payload(&inbound)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(309);
                assert_eq!(frames_of(&frames, event_kind::FSCP_V2_SESSION).len(), 1);
                let receive = receive_request(&sent.facts_b, &second_wire, &sent.facts_a);
                assert_eq!(
                    command(command_kind::FSCP_V2_RECEIVE_DM, 310, &payload(&receive)),
                    FFI_OK
                );
                let frames = wait_for_completion(310);
                let bound = frames_of(&frames, event_kind::FSCP_V2_RECEIVED);
                assert_eq!(bound[0]["outcome"], "opened");
                assert_eq!(bound[0]["identityVerdict"], "bound");
                let sender_identity = &bound[0]["senderIdentity"];
                assert_eq!(sender_identity["userUuid"], sent.facts_a.user_uuid.as_str());
                assert_eq!(
                    sender_identity["keyEpochId"],
                    sent.facts_a.key_epoch_id.as_str()
                );
                assert_eq!(
                    sender_identity["ed25519PublicKeyBase64Url"],
                    sent.facts_a.account_ed25519_public_key_base64_url.as_str()
                );
            });
        }

        #[test]
        fn a_sender_identity_rebind_is_rejected_with_the_stable_code() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();

                // A1: the first wire records B's anchor.
                let sent = sent_dm(401);
                let receive = receive_request(&sent.facts_b, &sent.wire, &sent.facts_a);
                assert_eq!(
                    command(command_kind::FSCP_V2_RECEIVE_DM, 405, &payload(&receive)),
                    FFI_OK
                );
                let frames = wait_for_completion(405);
                let first = frames_of(&frames, event_kind::FSCP_V2_RECEIVED);
                assert_eq!(first[0]["outcome"], "opened");
                assert_eq!(first[0]["identityVerdict"], "firstContact");

                // A2: fresh material of the same owner, device and epoch, so only the account
                // identity keys differ from the recorded anchor.
                let mut a2_store =
                    flora_client_native::NativeV2Stores::new(A_USER).expect("A2 store");
                let a2_material = a2_store
                    .ensure_device_material(&flora_client_native::FscpV2DeviceMaterialSpecV2 {
                        user_uuid: uuid::Uuid::parse_str(A_USER).expect("A2 owner uuid"),
                        device_uuid: uuid::Uuid::parse_str(A_DEVICE).expect("A2 device uuid"),
                        key_epoch_id: uuid::Uuid::parse_str(A_EPOCH).expect("A2 epoch uuid"),
                        signed_pre_key_id: uuid::Uuid::parse_str(A_SIGNED_PRE_KEY)
                            .expect("A2 signed pre-key uuid"),
                        one_time_pre_key_ids: Vec::new(),
                    })
                    .expect("A2 material");
                let (a2_ed25519, a2_ml_dsa_65) = a2_material.account_identity_public();
                let a2_ed25519 = encode_base64url_v2(&a2_ed25519);
                assert_ne!(
                    a2_ed25519,
                    sent.facts_a.account_ed25519_public_key_base64_url
                );
                let a2_facts = DeviceFacts {
                    bundle: a2_material.active_device_bundle().expect("A2 bundle"),
                    user_uuid: a2_material.user_uuid().to_string(),
                    device_uuid: a2_material.device_uuid().to_string(),
                    key_epoch_id: a2_material.key_epoch_id().to_string(),
                    device_key_id: a2_material.device_key_id().to_string(),
                    identity_dh_public_key_base64_url: encode_base64url_v2(
                        a2_material.identity_dh_public_key().as_bytes(),
                    ),
                    account_ed25519_public_key_base64_url: a2_ed25519,
                    account_ml_dsa_65_public_key_base64_url: encode_base64url_v2(&a2_ml_dsa_65),
                };

                // A2 opens a fresh session to B and announces a fresh handshake.
                let established = crate::async_engine::block_on(
                    a2_store.establish_outbound_session(&sent.facts_b.bundle, None),
                )
                .expect("A2 outbound session");
                let a2_message_uuid = uuid::Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-0000000008a1")
                    .expect("A2 message uuid");
                let a2_send = flora_client_native::NativeV2SendDmRequest {
                    conversation_uuid: uuid::Uuid::parse_str(CONVERSATION_UUID)
                        .expect("the conversation uuid"),
                    key_epoch_id: uuid::Uuid::parse_str(A_EPOCH).expect("A2 epoch"),
                    message_uuid: a2_message_uuid,
                    message_key_id: a2_message_uuid,
                    sender_user_uuid: uuid::Uuid::parse_str(A_USER).expect("A2 sender"),
                    sender_device_uuid: uuid::Uuid::parse_str(A_DEVICE).expect("A2 device"),
                    created_at: CREATED_AT.to_owned(),
                    plaintext: serde_json::json!({
                        "type": "blocks",
                        "version": 2,
                        "blocks": [{"kind": "text", "body": "A2 fresh handshake"}],
                        "clientCreatedAt": CREATED_AT,
                        "frankingKeyBase64Url": serde_json::Value::Null,
                    }),
                    recipients: vec![flora_client_native::NativeV2SendRecipient {
                        user_uuid: uuid::Uuid::parse_str(B_USER).expect("B user"),
                        device_uuid: uuid::Uuid::parse_str(B_DEVICE).expect("B device"),
                        recipient_device_key_id: uuid::Uuid::parse_str(&sent.facts_b.device_key_id)
                            .expect("B device key"),
                        session_id: established.session_id.clone(),
                        handshake: Some(flora_client_native::NativeV2Handshake {
                            recipient_device_key_id: established.handshake.recipient_device_key_id,
                            recipient_signed_pre_key_id: established
                                .handshake
                                .recipient_signed_pre_key_id,
                            recipient_one_time_pre_key_id: established
                                .handshake
                                .recipient_one_time_pre_key_id,
                            ephemeral_public_key_base64_url: encode_base64url_v2(
                                established.handshake.ephemeral_public_key.as_bytes(),
                            ),
                            ml_kem_ciphertext_base64_url: encode_base64url_v2(
                                &established.handshake.ml_kem_ciphertext,
                            ),
                        }),
                    }],
                    sender_device_key_bundle: Some(a2_facts.bundle.clone()),
                    frank_tag_base64_url: None,
                    sender_devices: vec![flora_client_native::NativeV2DeviceRef {
                        user_uuid: uuid::Uuid::parse_str(A_USER).expect("A2 sender"),
                        device_uuid: uuid::Uuid::parse_str(A_DEVICE).expect("A2 device"),
                        device_key_id: uuid::Uuid::parse_str(&a2_facts.device_key_id)
                            .expect("A2 device key"),
                    }],
                    receiver_devices: vec![flora_client_native::NativeV2DeviceRef {
                        user_uuid: uuid::Uuid::parse_str(B_USER).expect("B user"),
                        device_uuid: uuid::Uuid::parse_str(B_DEVICE).expect("B device"),
                        device_key_id: uuid::Uuid::parse_str(&sent.facts_b.device_key_id)
                            .expect("B device key"),
                    }],
                    sender_other_epoch_devices: Vec::new(),
                };
                let a2_wire = crate::async_engine::block_on(a2_store.send_dm(a2_send))
                    .expect("A2 send")
                    .persisted
                    .wire;

                // The fresh wire is valid, but its account identity is not the one B anchored.
                let receive = receive_request(&sent.facts_b, &a2_wire, &a2_facts);
                assert_eq!(
                    command(command_kind::FSCP_V2_RECEIVE_DM, 406, &payload(&receive)),
                    FFI_OK
                );
                let frames = wait_for_completion(406);
                assert!(
                    frames_of(&frames, event_kind::FSCP_V2_RECEIVED).is_empty(),
                    "a rebind must not produce a typed result event: {frames:?}"
                );
                let completion = completion_for(&frames, 406).expect("rejection completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_IDENTITY_REBIND);
                assert!(completion["error"].is_string(), "{completion}");

                // The refusal wrote nothing: the anchor is still A1's verified identity.
                let store_b = v2_store(B_USER).expect("B store");
                let store_b = store_b.lock().unwrap_or_else(|poison| poison.into_inner());
                let anchor = store_b
                    .cached_sender_identity(
                        uuid::Uuid::parse_str(A_USER).expect("A user"),
                        uuid::Uuid::parse_str(A_EPOCH).expect("A epoch"),
                    )
                    .expect("the first receive anchored A1");
                assert_eq!(
                    encode_base64url_v2(anchor.ed25519_public_key()),
                    sent.facts_a.account_ed25519_public_key_base64_url,
                );
            });
        }

        /// A generic receive failure (here a wire that is not an `fscp2:` envelope) keeps −11.
        #[test]
        fn a_generic_receive_failure_keeps_the_fscp_error_code() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();

                let facts = ensure(501, A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                let receive = serde_json::json!({
                    "ownerUserUuid": facts.user_uuid,
                    "wire": "fscp2:not-a-wire",
                    "senderUserUuid": B_USER,
                    "senderDeviceUuid": B_DEVICE,
                    "senderDeviceStatus": "active",
                    "senderEpochCurrent": true,
                    "senderBundleRevisionRetained": true,
                    "receivedAtUnixSeconds": RECEIVED_AT,
                });
                assert_eq!(
                    command(command_kind::FSCP_V2_RECEIVE_DM, 502, &payload(&receive)),
                    FFI_OK
                );
                let frames = wait_for_completion(502);
                assert!(frames_of(&frames, event_kind::FSCP_V2_RECEIVED).is_empty());
                let completion = completion_for(&frames, 502).expect("rejection completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);
            });
        }

        /// The chat-list preview: same DTO and verdict as `receiveDm`, but no replay/session
        /// consumption, so the thread read still opens the wire.
        #[test]
        fn a_receive_preview_matches_the_receive_dto_without_consuming_the_wire() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();

                let sent = sent_dm(601);
                let receive = receive_request(&sent.facts_b, &sent.wire, &sent.facts_a);
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_RECEIVE_DM_PREVIEW,
                        605,
                        &payload(&receive)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(605);
                let preview = frames_of(&frames, event_kind::FSCP_V2_RECEIVED_PREVIEW);
                assert_eq!(preview.len(), 1, "one preview event per command");
                assert_eq!(preview[0]["requestId"].as_u64(), Some(605));
                assert_eq!(preview[0]["outcome"], "opened");
                assert_eq!(preview[0]["identityVerdict"], "firstContact");
                assert!(preview[0]["rejection"].is_null());
                let preview_plaintext = preview[0]["plaintextJson"]
                    .as_str()
                    .expect("the previewed plaintext")
                    .to_owned();
                assert!(
                    preview_plaintext.contains("FCS-2 over the bridge"),
                    "{preview_plaintext}"
                );
                assert_eq!(
                    completion_for(&frames, 605).expect("completion")["status"],
                    "ok"
                );

                // The preview wrote nothing: the thread read opens a fresh first contact with
                // the same result DTO shape and plaintext.
                assert_eq!(
                    command(command_kind::FSCP_V2_RECEIVE_DM, 606, &payload(&receive)),
                    FFI_OK
                );
                let frames = wait_for_completion(606);
                let received = frames_of(&frames, event_kind::FSCP_V2_RECEIVED);
                assert_eq!(received.len(), 1);
                assert_eq!(received[0]["outcome"], "opened");
                assert_eq!(
                    received[0]["identityVerdict"], "firstContact",
                    "the preview must not consume the first contact"
                );
                assert_eq!(received[0]["plaintextJson"], preview_plaintext.as_str());
                assert_eq!(
                    preview[0]
                        .as_object()
                        .expect("preview object")
                        .keys()
                        .collect::<Vec<_>>(),
                    received[0]
                        .as_object()
                        .expect("receive object")
                        .keys()
                        .collect::<Vec<_>>(),
                    "the preview reuses the receive bridge DTO"
                );

                // The command table gained kinds 24–28; 19 stays in it and 44 is outside.
                let retry = serde_json::json!({
                    "ownerUserUuid": sent.facts_a.user_uuid,
                    "messageUuid": MESSAGE_UUID,
                    "outcome": "acked",
                    "regeneratedMessageUuid": "0192f3a4-5b6c-7d8e-9f01-0000000006a5",
                });
                assert_eq!(
                    command(command_kind::FSCP_V2_SEND_RETRY, 607, &payload(&retry)),
                    FFI_OK
                );
                let frames = wait_for_completion(607);
                assert_eq!(frames_of(&frames, event_kind::FSCP_V2_SEND_RETRY).len(), 1);
                assert_eq!(command(44, 608, b"{}"), FFI_UNSUPPORTED_KIND);
            });
        }

        #[test]
        fn a_completed_v2_request_id_replays_its_event() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                let first = ensure(31, A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);

                let request = material_request(A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_MATERIAL_ENSURE,
                        31,
                        &payload(&request)
                    ),
                    FFI_OK
                );
                let frames = poll_frames();
                let kinds = frames.iter().map(|(kind, _, _)| *kind).collect::<Vec<_>>();
                assert_eq!(
                    kinds,
                    vec![
                        event_kind::FSCP_V2_MATERIAL_STATE,
                        event_kind::COMMAND_COMPLETED
                    ],
                    "a duplicate replays the event and its completion"
                );
                assert_eq!(frames[0].2["requestId"].as_u64(), Some(31));
                assert_eq!(frames[1].2["requestId"].as_u64(), Some(31));

                // A fresh request for the same device and epoch keeps the stored material.
                let again = ensure(32, A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                assert_eq!(again.device_key_id, first.device_key_id);
            });
        }

        #[test]
        fn an_establishment_without_material_is_rejected() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                let request = serde_json::json!({
                    "ownerUserUuid": "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
                    "recipientDeviceBundleJson": "{}",
                    "recipientOneTimePreKeyId": serde_json::Value::Null,
                });
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_ESTABLISH_OUTBOUND,
                        41,
                        &payload(&request)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(41);
                assert!(
                    frames_of(&frames, event_kind::FSCP_V2_SESSION).is_empty(),
                    "no session event without material"
                );
                let completion = completion_for(&frames, 41).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);
                assert!(
                    completion["error"]
                        .as_str()
                        .is_some_and(|text| text.contains("device material")),
                    "{completion}"
                );
            });
        }

        #[test]
        fn the_device_bundles_command_returns_both_public_bundles() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                let facts = ensure(91, A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);

                let request = serde_json::json!({"ownerUserUuid": A_USER});
                assert_eq!(
                    command(command_kind::FSCP_V2_DEVICE_BUNDLES, 92, &payload(&request)),
                    FFI_OK
                );
                let frames = wait_for_completion(92);
                let bundles = frames_of(&frames, event_kind::FSCP_V2_BUNDLES);
                assert_eq!(bundles.len(), 1, "one bundle event per command");
                assert_eq!(bundles[0]["requestId"].as_u64(), Some(92));

                let pending = bundles[0]["pendingBundle"]
                    .as_object()
                    .expect("the pending bundle is an object");
                assert!(pending.contains_key("deviceSignature"));
                assert!(
                    !pending.contains_key("accountIdentity"),
                    "the pending bundle carries no account identity"
                );
                let active = bundles[0]["activeBundle"]
                    .as_object()
                    .expect("the active bundle is an object");
                assert!(active.contains_key("accountIdentity"));
                assert!(active.contains_key("deviceSignature"));

                for bundle in [&bundles[0]["pendingBundle"], &bundles[0]["activeBundle"]] {
                    assert_eq!(
                        bundle["deviceUuid"].as_str(),
                        Some(facts.device_uuid.as_str())
                    );
                    assert_eq!(
                        bundle["deviceKeyId"].as_str(),
                        Some(facts.device_key_id.as_str())
                    );
                    assert_eq!(
                        bundle["keyEpochId"].as_str(),
                        Some(facts.key_epoch_id.as_str())
                    );
                }
                assert_eq!(
                    completion_for(&frames, 92).expect("completion")["status"],
                    "ok"
                );
            });
        }

        #[test]
        fn device_bundles_without_material_are_rejected() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();

                let request = serde_json::json!({"ownerUserUuid": B_USER});
                assert_eq!(
                    command(command_kind::FSCP_V2_DEVICE_BUNDLES, 93, &payload(&request)),
                    FFI_OK
                );
                let frames = wait_for_completion(93);
                assert!(
                    frames_of(&frames, event_kind::FSCP_V2_BUNDLES).is_empty(),
                    "no bundle event without material"
                );
                let completion = completion_for(&frames, 93).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);
                assert!(
                    completion["error"]
                        .as_str()
                        .is_some_and(|text| text.contains("device material")),
                    "{completion}"
                );

                let blank = serde_json::json!({"ownerUserUuid": ""});
                assert_eq!(
                    command(command_kind::FSCP_V2_DEVICE_BUNDLES, 94, &payload(&blank)),
                    FFI_OK
                );
                let frames = wait_for_completion(94);
                assert!(frames_of(&frames, event_kind::FSCP_V2_BUNDLES).is_empty());
                let completion = completion_for(&frames, 94).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);
            });
        }

        #[test]
        fn a_send_under_a_foreign_epoch_is_rejected() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                let facts_a = ensure(51, A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                let facts_b = ensure(52, B_USER, B_DEVICE, B_EPOCH, B_SIGNED_PRE_KEY);

                assert_eq!(establish_outbound(53, &facts_a, &facts_b), FFI_OK);
                let frames = wait_for_completion(53);
                let session = frames_of(&frames, event_kind::FSCP_V2_SESSION);
                let session_id = session[0]["sessionId"].as_str().expect("session id");
                let handshake_dto = session[0]["handshake"].clone();

                // The session belongs to A's epoch; B's epoch must not advance it.
                let send = send_request(&facts_a, &facts_b, session_id, &handshake_dto, B_EPOCH);
                assert_eq!(
                    command(command_kind::FSCP_V2_SEND_DM, 54, &payload(&send)),
                    FFI_OK
                );
                let frames = wait_for_completion(54);
                assert!(frames_of(&frames, event_kind::FSCP_V2_SENT).is_empty());
                let completion = completion_for(&frames, 54).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);
                assert!(
                    completion["error"]
                        .as_str()
                        .is_some_and(|text| text.contains("key epoch")),
                    "{completion}"
                );
            });
        }

        #[test]
        fn malformed_v2_payloads_are_rejected_before_any_write() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();

                let blank_owner = material_request("", A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_MATERIAL_ENSURE,
                        61,
                        &payload(&blank_owner)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(61);
                assert!(frames_of(&frames, event_kind::FSCP_V2_MATERIAL_STATE).is_empty());
                assert_eq!(
                    completion_for(&frames, 61).expect("completion")["status"],
                    "rejected"
                );

                let bad_epoch = material_request(A_USER, A_DEVICE, "not-a-uuid", A_SIGNED_PRE_KEY);
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_MATERIAL_ENSURE,
                        62,
                        &payload(&bad_epoch)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(62);
                let completion = completion_for(&frames, 62).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert!(
                    completion["error"]
                        .as_str()
                        .is_some_and(|text| text.contains("keyEpochId")),
                    "{completion}"
                );

                // A reply handshake that is not base64url never reaches the session store.
                let facts_b = ensure(63, B_USER, B_DEVICE, B_EPOCH, B_SIGNED_PRE_KEY);
                let inbound = serde_json::json!({
                    "ownerUserUuid": facts_b.user_uuid,
                    "senderUserUuid": A_USER,
                    "senderDeviceUuid": A_DEVICE,
                    "senderKeyEpochId": A_EPOCH,
                    "senderIdentityDhPublicKeyBase64Url": "%%%",
                    "handshake": {
                        "recipientDeviceKeyId": facts_b.device_key_id,
                        "recipientSignedPreKeyId": B_SIGNED_PRE_KEY,
                        "recipientOneTimePreKeyId": serde_json::Value::Null,
                        "ephemeralPublicKeyBase64Url": "%%%",
                        "mlKemCiphertextBase64Url": "%%%",
                    },
                    "receivedSessionId": "%%%",
                    "initiatorRatchetDhPublicKeyBase64Url": "%%%",
                });
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_ESTABLISH_INBOUND,
                        64,
                        &payload(&inbound)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(64);
                let completion = completion_for(&frames, 64).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);

                assert_eq!(
                    command(command_kind::FSCP_V2_SEND_DM, 65, b"not json"),
                    FFI_OK
                );
                let frames = poll_frames();
                assert_eq!(
                    completion_for(&frames, 65).expect("rejection completion")["status"],
                    "rejected"
                );
            });
        }

        #[test]
        fn the_sign_device_approval_command_returns_both_halves() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                let facts = ensure(501, A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                let target = approval_target();
                let request = approval_request(
                    A_USER,
                    &facts.device_uuid,
                    "active",
                    &facts.key_epoch_id,
                    &target,
                );
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_SIGN_DEVICE_APPROVAL,
                        502,
                        &payload(&request)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(502);
                let events = frames_of(&frames, event_kind::FSCP_V2_DEVICE_APPROVAL);
                assert_eq!(events.len(), 1, "one approval event per command");
                assert_eq!(events[0]["requestId"].as_u64(), Some(502));
                assert_eq!(events[0]["approvingDeviceUuid"], facts.device_uuid);
                let ed25519 = events[0]["approvalSignatureBase64Url"]
                    .as_str()
                    .expect("ed25519 half");
                assert_eq!(
                    decode_base64url_strict_v2(ed25519)
                        .expect("the ed25519 half decodes")
                        .len(),
                    64
                );
                let ml_dsa65 = events[0]["approvalMlDsa65SignatureBase64Url"]
                    .as_str()
                    .expect("ml-dsa-65 half");
                assert_eq!(
                    decode_base64url_strict_v2(ml_dsa65)
                        .expect("the ml-dsa-65 half decodes")
                        .len(),
                    3309
                );
                assert!(
                    events[0].get("signingEd25519PublicKeyBase64Url").is_none(),
                    "no private-key material crosses the bridge"
                );
                assert_eq!(
                    completion_for(&frames, 502).expect("completion")["status"],
                    "ok"
                );
            });
        }

        #[test]
        fn the_sign_device_proof_command_returns_the_signed_proof() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                let facts = ensure(531, A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                let request = serde_json::json!({
                    "ownerUserUuid": A_USER,
                    "method": "POST",
                    "pathAndQuery": "/api/messaging/e2e/history-backup?deviceUuid=abc",
                });
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_SIGN_DEVICE_PROOF,
                        532,
                        &payload(&request)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(532);
                let events = frames_of(&frames, event_kind::FSCP_V2_DEVICE_PROOF);
                assert_eq!(events.len(), 1, "one device-proof event per command");
                assert_eq!(events[0]["requestId"].as_u64(), Some(532));
                assert_eq!(events[0]["deviceUuid"], facts.device_uuid);
                assert!(events[0]["timestampUnixSeconds"].as_u64().is_some());
                let nonce = decode_base64url_strict_v2(
                    events[0]["nonceBase64Url"].as_str().expect("nonce"),
                )
                .expect("the nonce decodes");
                assert_eq!(nonce.len(), 16);
                let ed25519 = decode_base64url_strict_v2(
                    events[0]["ed25519SignatureBase64Url"]
                        .as_str()
                        .expect("ed25519 half"),
                )
                .expect("the ed25519 half decodes");
                assert_eq!(ed25519.len(), 64);
                let ml_dsa65 = decode_base64url_strict_v2(
                    events[0]["mlDsa65SignatureBase64Url"]
                        .as_str()
                        .expect("ml-dsa-65 half"),
                )
                .expect("the ml-dsa-65 half decodes");
                assert_eq!(ml_dsa65.len(), 3309);
                assert!(
                    events[0].get("signingEd25519SecretKeyBase64Url").is_none(),
                    "no private-key material crosses the bridge"
                );
                assert_eq!(
                    completion_for(&frames, 532).expect("completion")["status"],
                    "ok"
                );
            });
        }

        #[test]
        fn signing_a_device_proof_without_material_is_rejected() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                let request = serde_json::json!({
                    "ownerUserUuid": C_USER,
                    "method": "GET",
                    "pathAndQuery": "/api/messaging/e2e/history-backup",
                });
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_SIGN_DEVICE_PROOF,
                        533,
                        &payload(&request)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(533);
                assert!(
                    frames_of(&frames, event_kind::FSCP_V2_DEVICE_PROOF).is_empty(),
                    "a refused proof produces no result event"
                );
                let completion = completion_for(&frames, 533).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);
            });
        }

        #[test]
        fn a_pending_approving_device_is_rejected_without_an_event() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                let facts = ensure(511, A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                let target = approval_target();
                let request = approval_request(
                    A_USER,
                    &facts.device_uuid,
                    "pending",
                    &facts.key_epoch_id,
                    &target,
                );
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_SIGN_DEVICE_APPROVAL,
                        512,
                        &payload(&request)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(512);
                assert!(
                    frames_of(&frames, event_kind::FSCP_V2_DEVICE_APPROVAL).is_empty(),
                    "a refused approval produces no result event"
                );
                let completion = completion_for(&frames, 512).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);
            });
        }

        #[test]
        fn signing_an_approval_without_material_is_rejected() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                let target = approval_target();
                let request = approval_request(C_USER, C_DEVICE, "active", A_EPOCH, &target);
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_SIGN_DEVICE_APPROVAL,
                        521,
                        &payload(&request)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(521);
                assert!(
                    frames_of(&frames, event_kind::FSCP_V2_DEVICE_APPROVAL).is_empty(),
                    "a store without material produces no result event"
                );
                let completion = completion_for(&frames, 521).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);
            });
        }

        #[test]
        fn v2_kinds_outside_the_table_and_oversized_payloads_are_refused() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                assert_eq!(
                    command(44, 71, b"{}"),
                    FFI_UNSUPPORTED_KIND,
                    "the command table ends at api.download (43)"
                );
                assert_eq!(FFI_MAX_PAYLOAD, 256 * 1024);
                let oversized = vec![b'x'; FFI_MAX_PAYLOAD + 1];
                assert_eq!(
                    command(command_kind::FSCP_V2_RECEIVE_DM, 72, &oversized),
                    FFI_PAYLOAD_TOO_LARGE
                );
            });
        }

        #[test]
        fn the_safety_number_command_returns_the_kernel_hex() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                let facts_a = ensure(301, A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                let facts_b = ensure(302, B_USER, B_DEVICE, B_EPOCH, B_SIGNED_PRE_KEY);

                let request = safety_request(&facts_a, &facts_b);
                assert_eq!(
                    command(command_kind::FSCP_V2_SAFETY_NUMBER, 303, &payload(&request)),
                    FFI_OK
                );
                let frames = wait_for_completion(303);
                let events = frames_of(&frames, event_kind::FSCP_V2_SAFETY_NUMBER);
                assert_eq!(events.len(), 1, "one safety event per command");
                assert_eq!(events[0]["requestId"].as_u64(), Some(303));
                let number = events[0]["safetyNumber"]
                    .as_str()
                    .expect("the safety number");
                assert_eq!(number.len(), 128);
                assert!(
                    number
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
                    "{number}"
                );
                assert_eq!(
                    completion_for(&frames, 303).expect("completion")["status"],
                    "ok"
                );

                // Swapping the two identities does not change the kernel number.
                let swapped = safety_request(&facts_b, &facts_a);
                assert_eq!(
                    command(command_kind::FSCP_V2_SAFETY_NUMBER, 304, &payload(&swapped)),
                    FFI_OK
                );
                let frames = wait_for_completion(304);
                let events = frames_of(&frames, event_kind::FSCP_V2_SAFETY_NUMBER);
                assert_eq!(events.len(), 1);
                assert_eq!(events[0]["safetyNumber"], number);
            });
        }

        #[test]
        fn a_malformed_safety_identity_is_rejected() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                let facts_a = ensure(311, A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                let facts_b = ensure(312, B_USER, B_DEVICE, B_EPOCH, B_SIGNED_PRE_KEY);

                let mut short_key = safety_request(&facts_a, &facts_b);
                short_key["first"]["ed25519PublicKeyBase64Url"] =
                    serde_json::Value::String(encode_base64url_v2(&[0_u8; 31]));
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_SAFETY_NUMBER,
                        313,
                        &payload(&short_key)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(313);
                assert!(frames_of(&frames, event_kind::FSCP_V2_SAFETY_NUMBER).is_empty());
                let completion = completion_for(&frames, 313).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);

                let mut bad_uuid = safety_request(&facts_a, &facts_b);
                bad_uuid["second"]["userUuid"] = serde_json::Value::String("not-a-uuid".to_owned());
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_SAFETY_NUMBER,
                        314,
                        &payload(&bad_uuid)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(314);
                assert!(frames_of(&frames, event_kind::FSCP_V2_SAFETY_NUMBER).is_empty());
                let completion = completion_for(&frames, 314).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);
                assert!(
                    completion["error"]
                        .as_str()
                        .is_some_and(|text| text.contains("second.userUuid")),
                    "{completion}"
                );
            });
        }

        #[test]
        fn the_send_retry_command_replays_the_exact_wire_then_clears_it() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                let sent = sent_dm(401);

                let retry = serde_json::json!({
                    "ownerUserUuid": sent.facts_a.user_uuid,
                    "messageUuid": MESSAGE_UUID,
                    "outcome": "transportFailure",
                    "regeneratedMessageUuid": "0192f3a4-5b6c-7d8e-9f01-0000000006a2",
                });
                assert_eq!(
                    command(command_kind::FSCP_V2_SEND_RETRY, 405, &payload(&retry)),
                    FFI_OK
                );
                let frames = wait_for_completion(405);
                let events = frames_of(&frames, event_kind::FSCP_V2_SEND_RETRY);
                assert_eq!(events.len(), 1, "one retry event per command");
                assert_eq!(events[0]["requestId"].as_u64(), Some(405));
                assert_eq!(events[0]["action"], "retryPersistedWire");
                assert_eq!(events[0]["messageUuid"], MESSAGE_UUID);
                assert_eq!(events[0]["wire"].as_str(), Some(sent.wire.as_str()));
                assert!(events[0]["newMessageUuid"].is_null());
                assert!(events[0]["code"].is_null());

                let acked = serde_json::json!({
                    "ownerUserUuid": sent.facts_a.user_uuid,
                    "messageUuid": MESSAGE_UUID,
                    "outcome": "acked",
                    "regeneratedMessageUuid": "0192f3a4-5b6c-7d8e-9f01-0000000006a3",
                });
                assert_eq!(
                    command(command_kind::FSCP_V2_SEND_RETRY, 406, &payload(&acked)),
                    FFI_OK
                );
                let frames = wait_for_completion(406);
                let events = frames_of(&frames, event_kind::FSCP_V2_SEND_RETRY);
                assert_eq!(events.len(), 1);
                assert_eq!(events[0]["action"], "clearStored");
                assert!(events[0]["wire"].is_null());
                assert!(events[0]["newMessageUuid"].is_null());

                // The ack cleared the record: a second retry is a typed rejection.
                assert_eq!(
                    command(command_kind::FSCP_V2_SEND_RETRY, 407, &payload(&acked)),
                    FFI_OK
                );
                let frames = wait_for_completion(407);
                assert!(frames_of(&frames, event_kind::FSCP_V2_SEND_RETRY).is_empty());
                let completion = completion_for(&frames, 407).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);

                // A fresh send resolves an incomplete recipient set to a rebuild: the event
                // carries the new messageUuid and no wire.
                let mut second = send_request_without_bundle(
                    &sent.facts_a,
                    &sent.facts_b,
                    &sent.session_id,
                    &sent.handshake,
                    &sent.facts_a.key_epoch_id,
                );
                second["messageUuid"] = serde_json::json!("0192f3a4-5b6c-7d8e-9f01-0000000006a1");
                second["messageKeyId"] = second["messageUuid"].clone();
                second["recipients"][0]["handshake"] = serde_json::Value::Null;
                assert_eq!(
                    command(command_kind::FSCP_V2_SEND_DM, 408, &payload(&second)),
                    FFI_OK
                );
                let frames = wait_for_completion(408);
                assert_eq!(frames_of(&frames, event_kind::FSCP_V2_SENT).len(), 1);

                let rebuild = serde_json::json!({
                    "ownerUserUuid": sent.facts_a.user_uuid,
                    "messageUuid": "0192f3a4-5b6c-7d8e-9f01-0000000006a1",
                    "outcome": "recipientsIncomplete",
                    "regeneratedMessageUuid": "0192f3a4-5b6c-7d8e-9f01-0000000006a4",
                });
                assert_eq!(
                    command(command_kind::FSCP_V2_SEND_RETRY, 409, &payload(&rebuild)),
                    FFI_OK
                );
                let frames = wait_for_completion(409);
                let events = frames_of(&frames, event_kind::FSCP_V2_SEND_RETRY);
                assert_eq!(events.len(), 1);
                assert_eq!(events[0]["action"], "rebuild");
                assert_eq!(
                    events[0]["newMessageUuid"],
                    "0192f3a4-5b6c-7d8e-9f01-0000000006a4"
                );
                assert!(events[0]["wire"].is_null());
            });
        }

        #[test]
        fn the_d2d_apply_command_without_material_is_rejected() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();

                let request = d2d_request(
                    C_USER,
                    "0192f3a4-5b6c-7d8e-9f01-0000000006b0",
                    A_DEVICE,
                    1_900_000_000,
                );
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_APPLY_D2D_ENVELOPE,
                        701,
                        &payload(&request)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(701);
                assert!(
                    frames_of(&frames, event_kind::FSCP_V2_D2D_APPLIED).is_empty(),
                    "a store without material produces no result event"
                );
                let completion = completion_for(&frames, 701).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);
                assert!(
                    completion["error"]
                        .as_str()
                        .is_some_and(|text| text.contains("device material")),
                    "{completion}"
                );
            });
        }

        #[test]
        fn a_d2d_apply_with_malformed_ids_or_payload_is_rejected_without_a_panic() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();

                let bad_recovery = d2d_request(C_USER, "not-a-uuid", A_DEVICE, 1_900_000_000);
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_APPLY_D2D_ENVELOPE,
                        711,
                        &payload(&bad_recovery)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(711);
                assert!(frames_of(&frames, event_kind::FSCP_V2_D2D_APPLIED).is_empty());
                let completion = completion_for(&frames, 711).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);
                assert!(
                    completion["error"]
                        .as_str()
                        .is_some_and(|text| text.contains("recoveryRequestId")),
                    "{completion}"
                );

                let bad_source = d2d_request(
                    C_USER,
                    "0192f3a4-5b6c-7d8e-9f01-0000000006b1",
                    "not-a-uuid",
                    1_900_000_000,
                );
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_APPLY_D2D_ENVELOPE,
                        712,
                        &payload(&bad_source)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(712);
                let completion = completion_for(&frames, 712).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);
                assert!(
                    completion["error"]
                        .as_str()
                        .is_some_and(|text| text.contains("sourceDeviceUuid")),
                    "{completion}"
                );

                assert_eq!(
                    command(command_kind::FSCP_V2_APPLY_D2D_ENVELOPE, 713, b"{}"),
                    FFI_OK
                );
                let frames = poll_frames();
                let completion = completion_for(&frames, 713).expect("rejection completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_INVALID_ARGUMENT);
            });
        }

        const BOOTSTRAP_IDEMPOTENCY: &str = "1192f3a4-5b6c-7d8e-9f01-0000000007a1";
        const BOOTSTRAP_UX_CONFIRMATION: &str = "1192f3a4-5b6c-7d8e-9f01-0000000007a2";
        const BOOTSTRAP_BACKUP_KEY: &str = "1192f3a4-5b6c-7d8e-9f01-0000000007a3";
        const BOOTSTRAP_PREKEY_1: &str = "1192f3a4-5b6c-7d8e-9f01-0000000007a4";
        const BOOTSTRAP_PREKEY_2: &str = "1192f3a4-5b6c-7d8e-9f01-0000000007a5";

        fn bootstrap_request(
            owner: &str,
            device: &str,
            epoch: &str,
            signed_pre_key_id: &str,
        ) -> serde_json::Value {
            serde_json::json!({
                "ownerUserUuid": owner,
                "deviceUuid": device,
                "newKeyEpochId": epoch,
                "idempotencyKey": BOOTSTRAP_IDEMPOTENCY,
                "uxConfirmationId": BOOTSTRAP_UX_CONFIRMATION,
                "signedPreKeyId": signed_pre_key_id,
                "oneTimePreKeyIds": [BOOTSTRAP_PREKEY_1, BOOTSTRAP_PREKEY_2],
                "backupKeyId": BOOTSTRAP_BACKUP_KEY,
                "createdAt": CREATED_AT,
                "updatedAt": CREATED_AT,
            })
        }

        fn bootstrap_accepted_response(request: &serde_json::Value) -> serde_json::Value {
            ok_response(&request["transportId"], 204, None)
        }

        fn bootstrap_step_up_response(request: &serde_json::Value) -> serde_json::Value {
            ok_response(
                &request["transportId"],
                403,
                Some(r#"{"code":"messaging.e2e.epochs.step_up_required"}"#),
            )
        }

        fn bootstrap_unknown_refusal_response(request: &serde_json::Value) -> serde_json::Value {
            ok_response(
                &request["transportId"],
                409,
                Some(r#"{"code":"messaging.e2e.epochs.future_refusal"}"#),
            )
        }

        #[test]
        fn the_bootstrap_epoch_command_creates_the_first_epoch_through_the_transport() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                let request = bootstrap_request(A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_BOOTSTRAP_EPOCH,
                        901,
                        &payload(&request)
                    ),
                    FFI_OK
                );
                let frames = drive_async(901, bootstrap_accepted_response);

                let transports = frames_of(&frames, event_kind::TRANSPORT_REQUEST);
                assert_eq!(transports.len(), 1);
                assert_eq!(transports[0]["operation"], "postEpochs");
                assert!(transports[0]["subject"].is_null());
                let body: serde_json::Value = serde_json::from_str(
                    transports[0]["body"]
                        .as_str()
                        .expect("the postEpochs request carries JSON text"),
                )
                .expect("the transport body is JSON");
                assert_eq!(body["newKeyEpochId"], A_EPOCH);
                assert_eq!(body["idempotencyKey"], BOOTSTRAP_IDEMPOTENCY);
                assert_eq!(body["uxConfirmationId"], BOOTSTRAP_UX_CONFIRMATION);
                assert_eq!(body["newDeviceKeyBundle"]["deviceUuid"], A_DEVICE);
                assert!(
                    !transports[0].to_string().contains("passphrase"),
                    "the passphrase never crosses the bridge: {}",
                    transports[0]
                );
                assert!(
                    !transports[0].to_string().contains("rootKeyBase64Url"),
                    "the epoch root key never crosses the bridge: {}",
                    transports[0]
                );

                let outcomes = frames_of(&frames, event_kind::FSCP_V2_BOOTSTRAP_OUTCOME);
                assert_eq!(outcomes.len(), 1);
                assert_eq!(outcomes[0]["requestId"], 901);
                assert_eq!(outcomes[0]["ownerUserUuid"], A_USER);
                assert_eq!(outcomes[0]["status"], "bootstrapped");
                assert_eq!(outcomes[0]["newKeyEpochId"], A_EPOCH);
                assert!(outcomes[0]["code"].is_null());
                assert_eq!(
                    completion_for(&frames, 901).expect("completion")["status"],
                    "ok"
                );

                let store = v2_store(A_USER).expect("the bootstrap created the owner store");
                let store = store.lock().unwrap_or_else(|poison| poison.into_inner());
                let material = store
                    .device_material()
                    .expect("the store is readable")
                    .expect("the genesis device material is stored");
                assert_eq!(material.device_uuid().to_string(), A_DEVICE);
                assert_eq!(material.key_epoch_id().to_string(), A_EPOCH);
                let bundles = store.device_bundles().expect("both public bundles verify");
                assert_eq!(bundles.active["deviceUuid"], A_DEVICE);
                assert_eq!(bundles.active["keyEpochId"], A_EPOCH);
                assert_eq!(
                    bundles.active["oneTimePreKeys"].as_array().map(Vec::len),
                    Some(2)
                );
            });
        }

        #[test]
        fn an_unaccepted_bootstrap_material_does_not_block_enrollment_for_the_server_epoch() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                let request = bootstrap_request(A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_BOOTSTRAP_EPOCH,
                        911,
                        &payload(&request)
                    ),
                    FFI_OK
                );
                let frames = drive_async(911, timeout_response);
                let completion = completion_for(&frames, 911).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);

                // The failed bootstrap persisted its genesis material, but that material was
                // never published: deviceBundles must treat the store as holding none.
                let bundles_request = serde_json::json!({"ownerUserUuid": A_USER});
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_DEVICE_BUNDLES,
                        912,
                        &payload(&bundles_request)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(912);
                assert!(frames_of(&frames, event_kind::FSCP_V2_BUNDLES).is_empty());
                let completion = completion_for(&frames, 912).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);

                // Enrollment for the server primary epoch replaces the orphaned bootstrap and
                // lets the fresh bundles be published.
                let facts = ensure(913, A_USER, A_DEVICE, A_EPOCH_NEXT, A_SIGNED_PRE_KEY);
                assert_eq!(facts.key_epoch_id, A_EPOCH_NEXT);
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_DEVICE_BUNDLES,
                        914,
                        &payload(&bundles_request)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(914);
                let bundles = frames_of(&frames, event_kind::FSCP_V2_BUNDLES);
                assert_eq!(bundles.len(), 1);
                assert_eq!(bundles[0]["pendingBundle"]["keyEpochId"], A_EPOCH_NEXT);
                assert_eq!(bundles[0]["activeBundle"]["keyEpochId"], A_EPOCH_NEXT);
                assert_eq!(
                    completion_for(&frames, 914).expect("completion")["status"],
                    "ok"
                );
                let store = v2_store(A_USER).expect("materialEnsure created the store");
                let store = store.lock().unwrap_or_else(|poison| poison.into_inner());
                assert!(
                    !store
                        .has_unaccepted_bootstrap_material()
                        .expect("the store is readable")
                );
            });
        }

        #[test]
        fn the_bootstrap_epoch_command_maps_a_step_up_refusal_to_the_closed_code() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();

                let step_up = bootstrap_request(A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_BOOTSTRAP_EPOCH,
                        902,
                        &payload(&step_up)
                    ),
                    FFI_OK
                );
                let frames = drive_async(902, bootstrap_step_up_response);
                let outcomes = frames_of(&frames, event_kind::FSCP_V2_BOOTSTRAP_OUTCOME);
                assert_eq!(outcomes.len(), 1);
                assert_eq!(outcomes[0]["requestId"], 902);
                assert_eq!(outcomes[0]["ownerUserUuid"], A_USER);
                assert_eq!(outcomes[0]["status"], "rejected");
                assert!(outcomes[0]["newKeyEpochId"].is_null());
                assert_eq!(outcomes[0]["code"], "stepUpRequired");
                assert_eq!(
                    completion_for(&frames, 902).expect("completion")["status"],
                    "ok"
                );
            });
        }

        #[test]
        fn the_bootstrap_epoch_command_maps_an_unknown_refusal_to_unknown() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();

                let unknown = bootstrap_request(C_USER, C_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_BOOTSTRAP_EPOCH,
                        903,
                        &payload(&unknown)
                    ),
                    FFI_OK
                );
                let frames = drive_async(903, bootstrap_unknown_refusal_response);
                let outcomes = frames_of(&frames, event_kind::FSCP_V2_BOOTSTRAP_OUTCOME);
                assert_eq!(outcomes.len(), 1);
                assert_eq!(outcomes[0]["requestId"], 903);
                assert_eq!(outcomes[0]["ownerUserUuid"], C_USER);
                assert_eq!(outcomes[0]["status"], "rejected");
                assert!(outcomes[0]["newKeyEpochId"].is_null());
                assert_eq!(outcomes[0]["code"], "unknown");
                assert_eq!(
                    completion_for(&frames, 903).expect("completion")["status"],
                    "ok"
                );
            });
        }

        #[test]
        fn a_bootstrap_transport_failure_and_a_malformed_request_are_rejected_without_an_outcome_event()
         {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();

                let request = bootstrap_request(A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_BOOTSTRAP_EPOCH,
                        904,
                        &payload(&request)
                    ),
                    FFI_OK
                );
                let frames = drive_async(904, timeout_response);
                assert!(
                    frames_of(&frames, event_kind::FSCP_V2_BOOTSTRAP_OUTCOME).is_empty(),
                    "a transport failure produces no outcome event"
                );
                let completion = completion_for(&frames, 904).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);

                let duplicate = {
                    let mut duplicate =
                        bootstrap_request(B_USER, B_DEVICE, B_EPOCH, B_SIGNED_PRE_KEY);
                    duplicate["oneTimePreKeyIds"] =
                        serde_json::json!([BOOTSTRAP_PREKEY_1, BOOTSTRAP_PREKEY_1]);
                    payload(&duplicate)
                };
                let too_many = {
                    let mut too_many =
                        bootstrap_request(B_USER, B_DEVICE, B_EPOCH, B_SIGNED_PRE_KEY);
                    too_many["oneTimePreKeyIds"] = serde_json::Value::Array(
                        (0..49_u64)
                            .map(|index| {
                                serde_json::json!(format!(
                                    "2192f3a4-5b6c-7d8e-9f01-0000000000{index:02x}"
                                ))
                            })
                            .collect(),
                    );
                    payload(&too_many)
                };
                for (request_id, malformed) in
                    [(905_u64, b"{}".to_vec()), (906, duplicate), (907, too_many)]
                {
                    assert_eq!(
                        command(
                            command_kind::FSCP_V2_BOOTSTRAP_EPOCH,
                            request_id,
                            &malformed
                        ),
                        FFI_OK
                    );
                    let frames = wait_for_completion(request_id);
                    assert!(
                        frames_of(&frames, event_kind::FSCP_V2_BOOTSTRAP_OUTCOME).is_empty(),
                        "a malformed request produces no outcome event"
                    );
                    let completion = completion_for(&frames, request_id).expect("completion");
                    assert_eq!(completion["status"], "rejected");
                    assert_eq!(completion["errorCode"], FFI_INVALID_ARGUMENT);
                }
            });
        }

        #[test]
        fn signing_out_with_wipe_clears_the_v2_store() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                let first = ensure(81, A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);

                let sign_out = serde_json::json!({
                    "wipeLocalMaterial": true,
                    "ownerUserUuid": A_USER,
                });
                assert_eq!(
                    command(command_kind::SESSION_SIGN_OUT, 82, &payload(&sign_out)),
                    FFI_OK
                );
                let frames = wait_for_completion(82);
                assert_eq!(
                    completion_for(&frames, 82).expect("completion")["status"],
                    "ok",
                    "the ack covers the FCS-2 erase"
                );
                assert!(
                    v2_store(A_USER).is_none(),
                    "the wipe drops the FCS-2 store of the owner"
                );

                // Without material no session can be established...
                assert_eq!(establish_outbound(83, &first, &first), FFI_OK);
                let frames = wait_for_completion(83);
                assert!(frames_of(&frames, event_kind::FSCP_V2_SESSION).is_empty());
                assert_eq!(
                    completion_for(&frames, 83).expect("completion")["status"],
                    "rejected"
                );

                // ...and the next epoch generates a different deviceKeyId.
                let second = ensure(84, A_USER, A_DEVICE, A_EPOCH_NEXT, A_SIGNED_PRE_KEY);
                assert_ne!(second.device_key_id, first.device_key_id);
            });
        }

        const D2D_RECOVERY_REQUEST_ID: &str = "0192f3a4-5b6c-7d8e-9f01-000000000b01";

        struct D2dTargetFacts {
            device_uuid: String,
            device_key_id: String,
            bundle: serde_json::Value,
        }

        /// An active target material of the same owner and epoch, built in a throwaway local
        /// store so the runtime store stays untouched.
        fn d2d_target_facts() -> D2dTargetFacts {
            let store = flora_client_native::NativeV2Stores::new(A_USER).expect("target store");
            let material = store
                .ensure_device_material(&flora_client_native::FscpV2DeviceMaterialSpecV2 {
                    user_uuid: uuid::Uuid::parse_str(A_USER).expect("owner uuid"),
                    device_uuid: uuid::Uuid::parse_str(APPROVAL_TARGET_DEVICE)
                        .expect("target uuid"),
                    key_epoch_id: uuid::Uuid::parse_str(A_EPOCH).expect("epoch uuid"),
                    signed_pre_key_id: uuid::Uuid::parse_str(APPROVAL_TARGET_SIGNED_PRE_KEY)
                        .expect("signed pre-key uuid"),
                    one_time_pre_key_ids: Vec::new(),
                })
                .expect("target material");
            D2dTargetFacts {
                device_uuid: material.device_uuid().to_string(),
                device_key_id: material.device_key_id().to_string(),
                bundle: material
                    .active_device_bundle()
                    .expect("target active bundle"),
            }
        }

        fn prepare_d2d_request(target: &D2dTargetFacts, status: &str) -> serde_json::Value {
            serde_json::json!({
                "userUuid": A_USER,
                "keyEpochId": A_EPOCH,
                "targetDeviceUuid": target.device_uuid,
                "targetDeviceKeyId": target.device_key_id,
                "targetBundle": target.bundle.clone(),
                "targetStatus": status,
                "approveRecord": null,
                "approverBundle": null,
                "approverStatus": null,
            })
        }

        fn send_d2d_request(
            target: &D2dTargetFacts,
            status: &str,
            confirmation_hex: &str,
        ) -> serde_json::Value {
            let mut request = prepare_d2d_request(target, status);
            request["ownerUserUuid"] = serde_json::json!(A_USER);
            request["recoveryRequestId"] = serde_json::json!(D2D_RECOVERY_REQUEST_ID);
            request["confirmationHex"] = serde_json::json!(confirmation_hex);
            request
        }

        #[test]
        fn the_prepare_d2d_target_command_returns_a_fingerprint_without_a_store() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                let target = d2d_target_facts();
                assert!(
                    v2_store(A_USER).is_none(),
                    "prepare must not need an owner store"
                );

                let request = prepare_d2d_request(&target, "active");
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_PREPARE_D2D_TARGET,
                        801,
                        &payload(&request)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(801);
                let events = frames_of(&frames, event_kind::FSCP_V2_D2D_TARGET_PREPARED);
                assert_eq!(events.len(), 1);
                assert_eq!(events[0]["requestId"], 801);
                assert_eq!(events[0]["deviceUuid"], target.device_uuid.as_str());
                assert_eq!(events[0]["deviceKeyId"], target.device_key_id.as_str());
                let fingerprint = events[0]["fingerprintHex"]
                    .as_str()
                    .expect("the prepared fingerprint");
                assert_eq!(fingerprint.len(), 64);
                assert!(
                    fingerprint
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
                    "{fingerprint}"
                );
                assert_eq!(
                    completion_for(&frames, 801).expect("completion")["status"],
                    "ok"
                );
                assert!(v2_store(A_USER).is_none(), "prepare created no owner store");

                let mut bad_pair = prepare_d2d_request(&target, "active");
                bad_pair["approverStatus"] = serde_json::json!("active");
                let unknown_status = prepare_d2d_request(&target, "suspended");
                for (request_id, malformed) in [
                    (802_u64, serde_json::json!({})),
                    (803, bad_pair),
                    (804, unknown_status),
                ] {
                    assert_eq!(
                        command(
                            command_kind::FSCP_V2_PREPARE_D2D_TARGET,
                            request_id,
                            &payload(&malformed)
                        ),
                        FFI_OK
                    );
                    let frames = wait_for_completion(request_id);
                    assert!(
                        frames_of(&frames, event_kind::FSCP_V2_D2D_TARGET_PREPARED).is_empty(),
                        "a malformed prepare request produces no result event"
                    );
                    let completion = completion_for(&frames, request_id).expect("completion");
                    assert_eq!(completion["status"], "rejected");
                    assert_eq!(completion["errorCode"], FFI_INVALID_ARGUMENT);
                }

                let revoked = prepare_d2d_request(&target, "revoked");
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_PREPARE_D2D_TARGET,
                        805,
                        &payload(&revoked)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(805);
                assert!(
                    frames_of(&frames, event_kind::FSCP_V2_D2D_TARGET_PREPARED).is_empty(),
                    "a revoked target produces no result event"
                );
                let completion = completion_for(&frames, 805).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);
            });
        }

        #[test]
        fn the_send_d2d_recovery_command_returns_the_public_envelope_only() {
            scoped(|| {
                assert_eq!(handshake(1), FFI_OK);
                poll_frames();
                // Bootstrap the owner's genesis device so the store holds applied epoch
                // material to wrap into the recovery envelope.
                let bootstrap = bootstrap_request(A_USER, A_DEVICE, A_EPOCH, A_SIGNED_PRE_KEY);
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_BOOTSTRAP_EPOCH,
                        811,
                        &payload(&bootstrap)
                    ),
                    FFI_OK
                );
                let frames = drive_async(811, bootstrap_accepted_response);
                assert_eq!(
                    frames_of(&frames, event_kind::FSCP_V2_BOOTSTRAP_OUTCOME).len(),
                    1
                );

                let target = d2d_target_facts();
                let prepare = prepare_d2d_request(&target, "active");
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_PREPARE_D2D_TARGET,
                        812,
                        &payload(&prepare)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(812);
                let prepared = frames_of(&frames, event_kind::FSCP_V2_D2D_TARGET_PREPARED);
                assert_eq!(prepared.len(), 1);
                let fingerprint = prepared[0]["fingerprintHex"]
                    .as_str()
                    .expect("the prepared fingerprint")
                    .to_owned();

                let send = send_d2d_request(&target, "active", &fingerprint);
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_SEND_D2D_RECOVERY,
                        813,
                        &payload(&send)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(813);
                let built = frames_of(&frames, event_kind::FSCP_V2_D2D_ENVELOPE_BUILT);
                assert_eq!(built.len(), 1);
                assert_eq!(built[0]["requestId"], 813);
                assert_eq!(built[0]["recoveryRequestId"], D2D_RECOVERY_REQUEST_ID);
                let envelope = &built[0]["envelope"];
                assert!(envelope.is_object());
                assert_eq!(envelope["version"], 2);
                assert_eq!(envelope["recoveryRequestId"], D2D_RECOVERY_REQUEST_ID);
                assert_eq!(envelope["targetDeviceUuid"], target.device_uuid.as_str());
                assert_eq!(envelope["targetDeviceKeyId"], target.device_key_id.as_str());
                assert_eq!(envelope["sourceDeviceUuid"], A_DEVICE);
                assert_eq!(envelope["userUuid"], A_USER);
                let rendered = built[0].to_string();
                assert!(!rendered.contains("PrivateKey"), "{rendered}");
                assert!(
                    !rendered.contains("trustedDeviceApprovalToken"),
                    "{rendered}"
                );
                assert_eq!(
                    completion_for(&frames, 813).expect("completion")["status"],
                    "ok"
                );

                // A confirmation that is not the target fingerprint is refused by the kernel.
                let wrong = send_d2d_request(&target, "active", &"0".repeat(64));
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_SEND_D2D_RECOVERY,
                        814,
                        &payload(&wrong)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(814);
                assert!(
                    frames_of(&frames, event_kind::FSCP_V2_D2D_ENVELOPE_BUILT).is_empty(),
                    "a wrong confirmation produces no result event"
                );
                let completion = completion_for(&frames, 814).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);

                // A revoked target is refused by the kernel.
                let revoked = send_d2d_request(&target, "revoked", &fingerprint);
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_SEND_D2D_RECOVERY,
                        815,
                        &payload(&revoked)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(815);
                assert!(
                    frames_of(&frames, event_kind::FSCP_V2_D2D_ENVELOPE_BUILT).is_empty(),
                    "a revoked target produces no result event"
                );
                let completion = completion_for(&frames, 815).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_FSCP_ERROR);

                // The approval token is not part of the bridge request and is refused.
                let mut with_token = send.clone();
                with_token["trustedDeviceApprovalToken"] =
                    serde_json::json!("token-must-not-cross");
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_SEND_D2D_RECOVERY,
                        816,
                        &payload(&with_token)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(816);
                assert!(
                    frames_of(&frames, event_kind::FSCP_V2_D2D_ENVELOPE_BUILT).is_empty(),
                    "a payload carrying the approval token produces no result event"
                );
                let completion = completion_for(&frames, 816).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_INVALID_ARGUMENT);

                // The approver pair invariant is refused at the boundary.
                let mut bad_pair = send_d2d_request(&target, "active", &fingerprint);
                bad_pair["approverStatus"] = serde_json::json!("active");
                assert_eq!(
                    command(
                        command_kind::FSCP_V2_SEND_D2D_RECOVERY,
                        817,
                        &payload(&bad_pair)
                    ),
                    FFI_OK
                );
                let frames = wait_for_completion(817);
                assert!(
                    frames_of(&frames, event_kind::FSCP_V2_D2D_ENVELOPE_BUILT).is_empty(),
                    "a bad approver pair produces no result event"
                );
                let completion = completion_for(&frames, 817).expect("completion");
                assert_eq!(completion["status"], "rejected");
                assert_eq!(completion["errorCode"], FFI_INVALID_ARGUMENT);
            });
        }
    }
}
