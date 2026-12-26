//! Runtime behind the FFI boundary: session state, event queue, subscriptions.
//!
//! One process-wide instance (`ffi_abi.md` §1–§4): `ffi_poll_events` is the only reader, the
//! queue is bounded, critical state coalesces losslessly and droppable events follow a
//! latest-wins policy with counters. Async FSCP and material lifecycle commands are validated
//! here and executed by the worker in [`crate::async_engine`]; they reuse the same queue.

#[cfg(feature = "fcs2")]
use std::collections::BTreeMap;
use std::collections::{HashMap, HashSet, VecDeque};
#[cfg(feature = "fcs2")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(feature = "fcs2")]
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use flora_client_bridge_contracts::{
    BridgeCommandStatus, BridgeHandshake, BridgeTransportOutcome, BridgeTransportResponseDto,
    CommandResultDto, CommandResultDtoError, DropCountersDto, FscpCheckEpochRequest,
    FscpMaterialRequest, FscpResolveRequest, FscpSyncOnLoginRequest, SessionSignOutRequest,
    StateSnapshotDto, StateSnapshotRequest,
};
#[cfg(feature = "fcs2")]
use flora_client_bridge_contracts::{
    FscpV2ApplyD2dEnvelopeRequest, FscpV2BootstrapEpochRequest,
    FscpV2BootstrapEpochWithPasswordRequest, FscpV2DeviceBundlesRequest,
    FscpV2EstablishInboundRequest, FscpV2EstablishOutboundRequest, FscpV2MaterialEnsureRequest,
    FscpV2PrepareD2dTargetRequest, FscpV2ReceiveDmRequest, FscpV2RestoreKeyBackupRequest,
    FscpV2RotateKeyBackupPassphraseRequest, FscpV2SafetyNumberRequest,
    FscpV2SendD2dRecoveryRequest, FscpV2SendDmRequest, FscpV2SendRetryRequest,
    FscpV2SignDeviceApprovalRequest, FscpV2SignDeviceProofRequest,
};
#[cfg(feature = "fcs2")]
#[cfg(feature = "fcs2")]
use flora_client_native::{FSCP_V2_MAX_ONE_TIME_PREKEYS, NativeV2Stores, normalize_owner};

use crate::abi::{
    FFI_ASYNC_INFLIGHT_LIMIT, FFI_BACKPRESSURE, FFI_COMPLETED_LIMIT, FFI_CRITICAL_QUEUE_LIMIT,
    FFI_ENVELOPE_VERSION, FFI_HOST_ERROR, FFI_INVALID_ARGUMENT, FFI_MAX_PAYLOAD,
    FFI_MAX_SUBSCRIPTIONS, FFI_NOT_HANDSHAKED, FFI_OK, FFI_PANIC, FFI_PAYLOAD_TOO_LARGE,
    FFI_UNKNOWN_REQUEST, FFI_UNSUPPORTED_ABI_VERSION, FFI_UNSUPPORTED_KIND, FfiEnvelope,
    command_kind, event_kind,
};
use crate::async_engine::{self, AsyncJob};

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
    /// An async command: its typed result event(s) and its completion, replayed in that order.
    Async {
        /// Result events (`fscp.*` / `session.state`+`session.auth` / `api.response`).
        events: Vec<(u32, String)>,
        /// `command.completed` payload.
        completion: CommandResultDto,
    },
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
    queue: VecDeque<QueuedEvent>,
    critical_coalesced: u64,
    droppable_dropped: u64,
    subscriptions: HashMap<u64, Subscription>,
    next_subscription: u64,
    completed: HashMap<u64, Completed>,
    completed_order: VecDeque<u64>,
    async_in_flight: HashSet<u64>,
    /// FCS-2 stores keyed by normalized owner, created on the first v2 command of that owner.
    ///
    /// Each store sits behind its own mutex so the worker executes a v2 job without holding the
    /// runtime lock: `ffi_command` stays non-blocking while a session is established. The map is
    /// owned here because `session.sign_out` is what wipes it.
    #[cfg(feature = "fcs2")]
    v2_stores: BTreeMap<String, Arc<V2StoreSlot>>,
}

impl Runtime {
    /// A runtime with no session, no handshake and an empty queue.
    pub(crate) fn new() -> Self {
        Self {
            generation: 0,
            handshaked: false,
            queue: VecDeque::new(),
            critical_coalesced: 0,
            droppable_dropped: 0,
            subscriptions: HashMap::new(),
            next_subscription: 1,
            completed: HashMap::new(),
            completed_order: VecDeque::new(),
            async_in_flight: HashSet::new(),
            #[cfg(feature = "fcs2")]
            v2_stores: BTreeMap::new(),
        }
    }

    /// The FCS-2 store of `owner_user_uuid`, created on first use; `None` for a blank owner.
    ///
    /// The worker clones the `Arc` and releases the runtime lock before running the job, so a
    /// long establishment never blocks `ffi_command` or `ffi_poll_events`.
    #[cfg(feature = "fcs2")]
    pub(crate) fn v2_store(&mut self, owner_user_uuid: &str) -> Option<Arc<V2StoreSlot>> {
        let owner_norm = normalize_owner(owner_user_uuid);
        if owner_norm.is_empty() {
            return None;
        }
        if let Some(store) = self.v2_stores.get(&owner_norm) {
            return Some(Arc::clone(store));
        }
        let store = NativeV2Stores::new(&owner_norm).ok()?;
        let slot = Arc::new(V2StoreSlot::new(owner_norm.clone(), store));
        self.v2_stores.insert(owner_norm, Arc::clone(&slot));
        Some(slot)
    }

    /// The already-created FCS-2 store slot of `owner_user_uuid`, without creating one.
    #[cfg(feature = "fcs2")]
    pub(crate) fn v2_store_existing(&self, owner_user_uuid: &str) -> Option<Arc<V2StoreSlot>> {
        self.v2_stores
            .get(&normalize_owner(owner_user_uuid))
            .cloned()
    }

    /// Drop the FCS-2 store(s) of a wiped profile: one owner, or every owner when `owner` is
    /// `None`.
    ///
    /// Removing the store drops the device material and every session it holds; the sealed blob
    /// on disk is removed as well, and a running job holding a clone marks the slot wiped so its
    /// completion cannot write the erased state back. A later command starts from empty material
    /// instead of half-erased state.
    #[cfg(feature = "fcs2")]
    fn wipe_v2_stores(&mut self, owner: Option<&str>) {
        match owner {
            Some(owner) => {
                let key = normalize_owner(owner);
                if let Some(slot) = self.v2_stores.remove(&key) {
                    slot.mark_wiped();
                }
                crate::state_store::delete_owner(&key);
            }
            None => {
                for slot in self.v2_stores.values() {
                    slot.mark_wiped();
                }
                self.v2_stores.clear();
                crate::state_store::delete_all();
            }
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
                Completed::Async { events, completion } => {
                    let mut queued = true;
                    for (event_kind, event_payload) in events {
                        if !self.enqueue_worker_event(event_kind, event_payload) {
                            queued = false;
                            break;
                        }
                    }
                    let payload = match serde_json::to_string(&completion) {
                        Ok(payload) => payload,
                        Err(_) => return FFI_PANIC,
                    };
                    let completion_queued = self.enqueue(event_kind::COMMAND_COMPLETED, payload);
                    if queued && completion_queued {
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
            command_kind::SESSION_SIGN_OUT => self.sign_out(request_id, text),
            command_kind::BRIDGE_PING => {
                self.complete(request_id, BridgeCommandStatus::Ok, None, None)
            }
            command_kind::FSCP_RESOLVE => self.submit_async(request_id, payload, parse_resolve),
            command_kind::FSCP_SYNC_ON_LOGIN => {
                self.submit_async(request_id, payload, parse_sync_on_login)
            }
            command_kind::FSCP_CHECK_EPOCH => {
                self.submit_async(request_id, payload, parse_check_epoch)
            }
            command_kind::FSCP_MATERIAL_STATUS => {
                self.submit_async(request_id, payload, parse_material_status)
            }
            command_kind::FSCP_CLEAR_MATERIAL => {
                self.submit_async(request_id, payload, parse_clear_material)
            }
            command_kind::FSCP_WIPE_MATERIAL => self.submit_job(
                request_id,
                AsyncJob::WipeMaterial {
                    owner: None,
                    clear_tokens: false,
                },
            ),
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_MATERIAL_ENSURE => {
                self.submit_async(request_id, payload, parse_v2_material_ensure)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_ESTABLISH_OUTBOUND => {
                self.submit_async(request_id, payload, parse_v2_establish_outbound)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_ESTABLISH_INBOUND => {
                self.submit_async(request_id, payload, parse_v2_establish_inbound)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_SEND_DM => {
                self.submit_async(request_id, payload, parse_v2_send_dm)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_RECEIVE_DM => {
                self.submit_async(request_id, payload, parse_v2_receive_dm)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_RECEIVE_DM_PREVIEW => {
                self.submit_async(request_id, payload, parse_v2_receive_dm_preview)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_DEVICE_BUNDLES => {
                self.submit_async(request_id, payload, parse_v2_device_bundles)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_SAFETY_NUMBER => {
                self.submit_async(request_id, payload, parse_v2_safety_number)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_SEND_RETRY => {
                self.submit_async(request_id, payload, parse_v2_send_retry)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_SIGN_DEVICE_APPROVAL => {
                self.submit_async(request_id, payload, parse_v2_sign_device_approval)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_APPLY_D2D_ENVELOPE => {
                self.submit_async(request_id, payload, parse_v2_apply_d2d_envelope)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_BOOTSTRAP_EPOCH => {
                self.submit_async(request_id, payload, parse_v2_bootstrap_epoch)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD => {
                self.submit_async(request_id, payload, parse_v2_bootstrap_epoch_with_password)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_RESTORE_KEY_BACKUP => {
                self.submit_async(request_id, payload, parse_v2_restore_key_backup)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE => {
                self.submit_async(request_id, payload, parse_v2_rotate_key_backup_passphrase)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_PREPARE_D2D_TARGET => {
                self.submit_async(request_id, payload, parse_v2_prepare_d2d_target)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_SEND_D2D_RECOVERY => {
                self.submit_async(request_id, payload, parse_v2_send_d2d_recovery)
            }
            #[cfg(feature = "fcs2")]
            command_kind::FSCP_V2_SIGN_DEVICE_PROOF => {
                self.submit_async(request_id, payload, parse_v2_sign_device_proof)
            }
            command_kind::SESSION_SIGN_IN => {
                self.submit_async(request_id, payload, parse_session_sign_in)
            }
            command_kind::SESSION_TWO_FACTOR_PASSWORD => {
                self.submit_async(request_id, payload, parse_session_two_factor_password)
            }
            command_kind::SESSION_TWO_FACTOR_CODE => {
                self.submit_async(request_id, payload, parse_session_two_factor_code)
            }
            command_kind::SESSION_REGISTER => {
                self.submit_async(request_id, payload, parse_session_register)
            }
            command_kind::SESSION_REGISTER_VERIFY => {
                self.submit_async(request_id, payload, parse_session_register_verify)
            }
            command_kind::SESSION_REGISTER_CANCEL => {
                self.submit_async(request_id, payload, parse_session_register_cancel)
            }
            command_kind::SESSION_PASSWORD_RESET_START => {
                self.submit_async(request_id, payload, parse_session_password_reset_start)
            }
            command_kind::SESSION_PASSWORD_RESET_VERIFY => {
                self.submit_async(request_id, payload, parse_session_password_reset_verify)
            }
            command_kind::SESSION_PASSWORD_RESET_COMPLETE => {
                self.submit_async(request_id, payload, parse_session_password_reset_complete)
            }
            command_kind::SESSION_COMPLETE_PROFILE => {
                self.submit_async(request_id, payload, parse_session_complete_profile)
            }
            command_kind::SESSION_REFRESH => self.submit_session_refresh(request_id, payload),
            command_kind::API_REQUEST => self.submit_api_request(request_id, payload),
            command_kind::API_UPLOAD => self.submit_api_upload(request_id, payload),
            command_kind::API_DOWNLOAD => self.submit_api_download(request_id, payload),
            command_kind::TRANSPORT_RESPONSE => self.transport_response(request_id, payload),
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

    /// `session.sign_out`: cancel in-flight work, clear the session and tokens and, when the
    /// optional payload asks for it, erase local material on the worker before the completion.
    fn sign_out(&mut self, request_id: u64, text: &str) -> i32 {
        if self.async_in_flight.contains(&request_id) {
            return FFI_OK;
        }
        let request = if text.trim().is_empty() {
            None
        } else {
            match serde_json::from_str::<SessionSignOutRequest>(text) {
                Ok(request) => Some(request),
                Err(_) => {
                    return self.complete(
                        request_id,
                        BridgeCommandStatus::Rejected,
                        Some(FFI_INVALID_ARGUMENT),
                        Some(
                            "session.sign_out: payload does not match SessionSignOutRequest"
                                .to_owned(),
                        ),
                    );
                }
            }
        };
        let wipe = request.and_then(|request| {
            request
                .wipe_local_material
                .then(|| request.owner_user_uuid.map(String::from))
        });
        let has_wipe = wipe.is_some();
        // The FCS-2 stores are erased on this side, so the copy is taken before the v1 job moves
        // the owner into the worker queue.
        #[cfg(feature = "fcs2")]
        let v2_wipe = wipe.clone();
        // Queue the wipe before touching anything else: a full worker channel then reports plain
        // backpressure instead of a half-done sign-out. The worker is serial, so the wipe runs
        // after every job queued before it.
        if let Some(owner) = wipe {
            let status = self.submit_job(
                request_id,
                AsyncJob::WipeMaterial {
                    owner,
                    clear_tokens: true,
                },
            );
            if status != FFI_OK {
                return status;
            }
        }
        // The FCS-2 stores are erased here, before the completion: nothing else queues them and the
        // ack must cover the erase.
        #[cfg(feature = "fcs2")]
        if let Some(owner) = v2_wipe.as_ref() {
            self.wipe_v2_stores(owner.as_deref());
        }
        // Cancel the other in-flight commands: a running resolve must not persist material after
        // the wipe, and the wipe itself keeps its own request id.
        let cancelled = self
            .async_in_flight
            .iter()
            .copied()
            .filter(|in_flight| *in_flight != request_id)
            .collect::<Vec<_>>();
        for in_flight in cancelled {
            self.async_in_flight.remove(&in_flight);
            async_engine::cancel(in_flight);
        }
        crate::session::sign_out_local();
        self.generation = self.generation.saturating_add(1);
        let token_clear = if has_wipe {
            Ok(())
        } else {
            crate::host_services::tokens_clear()
        };
        if !self.emit_session_state() {
            return FFI_BACKPRESSURE;
        }
        if has_wipe {
            FFI_OK
        } else {
            match token_clear {
                Ok(()) => self.complete(request_id, BridgeCommandStatus::Ok, None, None),
                Err(_) => self.complete(
                    request_id,
                    BridgeCommandStatus::Rejected,
                    Some(FFI_HOST_ERROR),
                    Some("session.signOut: token store clear failed".to_owned()),
                ),
            }
        }
    }

    /// `session.refresh`: no payload; the job coalesces with another refresh that finished since
    /// command submission.
    fn submit_session_refresh(&mut self, request_id: u64, payload: &[u8]) -> i32 {
        if payload.iter().any(|byte| !byte.is_ascii_whitespace()) {
            return self.complete(
                request_id,
                BridgeCommandStatus::Rejected,
                Some(FFI_INVALID_ARGUMENT),
                Some("session.refresh: payload must be empty".to_owned()),
            );
        }
        self.submit_job(
            request_id,
            AsyncJob::Session(crate::session::SessionJob::Refresh {
                observed_refresh_epoch: crate::session::refresh_epoch(),
            }),
        )
    }

    fn submit_api_request(&mut self, request_id: u64, payload: &[u8]) -> i32 {
        match serde_json::from_slice::<flora_client_bridge_contracts::BridgeApiRequestDto>(payload)
        {
            Ok(request) if request.request_id == request_id => self.submit_job(
                request_id,
                AsyncJob::Api(crate::api_proxy::ApiJob::Request(request)),
            ),
            Ok(_) => self.reject_api_payload(request_id, "api.request: requestId mismatch"),
            Err(_) => self.reject_api_payload(request_id, "api.request: payload mismatch"),
        }
    }

    fn submit_api_upload(&mut self, request_id: u64, payload: &[u8]) -> i32 {
        match serde_json::from_slice::<flora_client_bridge_contracts::BridgeApiUploadRequestDto>(
            payload,
        ) {
            Ok(request) if request.request_id == request_id => self.submit_job(
                request_id,
                AsyncJob::Api(crate::api_proxy::ApiJob::Upload(request)),
            ),
            Ok(_) => self.reject_api_payload(request_id, "api.upload: requestId mismatch"),
            Err(_) => self.reject_api_payload(request_id, "api.upload: payload mismatch"),
        }
    }

    fn submit_api_download(&mut self, request_id: u64, payload: &[u8]) -> i32 {
        match serde_json::from_slice::<flora_client_bridge_contracts::BridgeApiDownloadRequestDto>(
            payload,
        ) {
            Ok(request) if request.request_id == request_id => self.submit_job(
                request_id,
                AsyncJob::Api(crate::api_proxy::ApiJob::Download(request)),
            ),
            Ok(_) => self.reject_api_payload(request_id, "api.download: requestId mismatch"),
            Err(_) => self.reject_api_payload(request_id, "api.download: payload mismatch"),
        }
    }

    fn reject_api_payload(&mut self, request_id: u64, detail: &str) -> i32 {
        self.complete(
            request_id,
            BridgeCommandStatus::Rejected,
            Some(FFI_INVALID_ARGUMENT),
            Some(detail.to_owned()),
        )
    }

    /// Validate an async payload, record it in flight and hand it to the worker.
    fn submit_async(
        &mut self,
        request_id: u64,
        payload: &[u8],
        parse: fn(&[u8]) -> Option<AsyncJob>,
    ) -> i32 {
        let Some(job) = parse(payload) else {
            return self.complete(
                request_id,
                BridgeCommandStatus::Rejected,
                Some(FFI_INVALID_ARGUMENT),
                Some("payload does not match its async contract DTO".to_owned()),
            );
        };
        self.submit_job(request_id, job)
    }

    /// Record one already validated job in flight and hand it to the worker.
    fn submit_job(&mut self, request_id: u64, job: AsyncJob) -> i32 {
        if self.async_in_flight.contains(&request_id) {
            return FFI_OK;
        }
        if self.async_in_flight.len() >= FFI_ASYNC_INFLIGHT_LIMIT {
            return FFI_BACKPRESSURE;
        }
        match async_engine::submit(request_id, job) {
            Ok(()) => {
                self.async_in_flight.insert(request_id);
                FFI_OK
            }
            Err(()) => FFI_BACKPRESSURE,
        }
    }

    /// Route one host transport answer to the waiting async command.
    fn transport_response(&mut self, request_id: u64, payload: &[u8]) -> i32 {
        let response: BridgeTransportResponseDto = match serde_json::from_slice(payload) {
            Ok(response) => response,
            Err(_) => {
                return self.complete(
                    request_id,
                    BridgeCommandStatus::Rejected,
                    Some(FFI_INVALID_ARGUMENT),
                    Some(
                        "transport.response: payload does not match BridgeTransportResponseDto"
                            .to_owned(),
                    ),
                );
            }
        };
        let shaped = match response.outcome {
            BridgeTransportOutcome::Ok => response.status.is_some(),
            _ => response.status.is_none() && response.body.is_none(),
        };
        if !shaped {
            return self.complete(
                request_id,
                BridgeCommandStatus::Rejected,
                Some(FFI_INVALID_ARGUMENT),
                Some("transport.response: status/body do not match the outcome".to_owned()),
            );
        }
        if async_engine::deliver(response) {
            self.complete(request_id, BridgeCommandStatus::Ok, None, None)
        } else {
            FFI_UNKNOWN_REQUEST
        }
    }

    /// Record the outcome of one async command for replay; the worker emits the events.
    pub(crate) fn complete_async(
        &mut self,
        request_id: u64,
        events: Vec<(u32, String)>,
        completion: CommandResultDto,
    ) {
        self.async_in_flight.remove(&request_id);
        if events.is_empty() {
            self.record(request_id, Completed::Result(completion));
        } else {
            self.record(request_id, Completed::Async { events, completion });
        }
    }

    /// Queue one critical event from the worker; a session state change bumps the generation.
    pub(crate) fn enqueue_worker_event(&mut self, kind: u32, payload: String) -> bool {
        if kind == event_kind::SESSION_STATE {
            let next_generation = self.generation.saturating_add(1);
            if self.enqueue_at(kind, payload, next_generation) {
                self.generation = next_generation;
                true
            } else {
                false
            }
        } else {
            self.enqueue(kind, payload)
        }
    }

    /// `ffi_cancel`: a completed id is a no-op, an in-flight async command gets a cancelled
    /// completion, anything else is unknown.
    pub(crate) fn cancel(&mut self, request_id: u64) -> i32 {
        if self.completed.contains_key(&request_id) {
            return FFI_OK;
        }
        if self.async_in_flight.contains(&request_id) {
            async_engine::cancel(request_id);
            return FFI_OK;
        }
        FFI_UNKNOWN_REQUEST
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
        let published = flora_client_bridge_contracts::BRIDGE_ABI_VERSION;
        let previous = published.saturating_sub(1);
        let requested = handshake.bridge_abi_version.get();
        if requested != published && requested != previous {
            return self.complete(
                request_id,
                BridgeCommandStatus::Rejected,
                Some(FFI_UNSUPPORTED_ABI_VERSION),
                Some(format!(
                    "bridge ABI {requested} is not supported (this core: {published} and {previous})"
                )),
            );
        }
        self.handshaked = true;
        let _restored = crate::session::restore_session();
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
        let payload = match serde_json::to_string(&crate::session::state_dto()) {
            Ok(payload) => payload,
            Err(_) => return false,
        };
        self.enqueue(event_kind::SESSION_STATE, payload)
    }

    fn emit_snapshot(&mut self, request_id: Option<u64>) -> bool {
        let snapshot = StateSnapshotDto {
            request_id,
            generation: self.generation,
            session_state: Some(crate::session::state_dto()),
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
        self.enqueue_at(kind, payload, generation)
    }

    fn enqueue_at(&mut self, kind: u32, payload: String, generation: u64) -> bool {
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

    fn drop_counters(&self) -> DropCountersDto {
        DropCountersDto {
            critical_coalesced: self.critical_coalesced,
            droppable_dropped: self.droppable_dropped,
        }
    }

    /// Reset for one isolated test; the wake thread and its static state are untouched.
    #[cfg(test)]
    pub(crate) fn reset_for_tests(&mut self) {
        for in_flight in self.async_in_flight.drain() {
            async_engine::cancel(in_flight);
        }
        async_engine::reset_for_tests();
        crate::host_services::reset_for_tests();
        crate::session::reset_for_tests();
        *self = Self::new();
    }

    /// The FCS-2 store of one owner, as the bridge stored it.
    ///
    /// Test-only seam: the directed-session tests read the material the core generated (for
    /// example the active bundle a second endpoint establishes against) directly from the store.
    #[cfg(all(test, feature = "fcs2"))]
    pub(crate) fn v2_store_for_test(
        &self,
        owner_user_uuid: &str,
    ) -> Option<Arc<Mutex<NativeV2Stores>>> {
        self.v2_stores
            .get(&normalize_owner(owner_user_uuid))
            .map(|slot| slot.store_arc())
    }
}

/// One owner's FCS-2 store plus its durable sealed-state lifecycle.
///
/// The slot adds hydration from the host sealed storage before the first v2 command of this
/// process and a flush after every mutating command. The worker is single-threaded, so the
/// `hydrate_lock` only guards direct callers and tests; the store itself keeps its own mutex so
/// v2 jobs never hold the runtime lock.
#[cfg(feature = "fcs2")]
pub(crate) struct V2StoreSlot {
    owner_norm: String,
    store: Arc<Mutex<NativeV2Stores>>,
    hydrated: AtomicBool,
    hydrate_lock: Mutex<()>,
    wiped: AtomicBool,
}

#[cfg(feature = "fcs2")]
impl V2StoreSlot {
    fn new(owner_norm: String, store: NativeV2Stores) -> Self {
        Self {
            owner_norm,
            store: Arc::new(Mutex::new(store)),
            hydrated: AtomicBool::new(false),
            hydrate_lock: Mutex::new(()),
            wiped: AtomicBool::new(false),
        }
    }

    pub(crate) fn lock_store(&self) -> MutexGuard<'_, NativeV2Stores> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[cfg(test)]
    fn store_arc(&self) -> Arc<Mutex<NativeV2Stores>> {
        Arc::clone(&self.store)
    }

    pub(crate) fn mark_wiped(&self) {
        self.wiped.store(true, Ordering::Release);
    }

    fn is_wiped(&self) -> bool {
        self.wiped.load(Ordering::Acquire)
    }

    fn is_hydrated(&self) -> bool {
        self.hydrated.load(Ordering::Acquire)
    }

    /// Restore the sealed state of this owner once per process before the first v2 job.
    ///
    /// Without configured host storage the store stays process-local. A present but unreadable
    /// or foreign blob fails closed and leaves `hydrated` false so no empty state overwrites it.
    pub(crate) fn ensure_hydrated(&self) -> Result<(), String> {
        if self.is_hydrated() {
            return Ok(());
        }
        let _guard = self
            .hydrate_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if self.is_hydrated() {
            return Ok(());
        }
        if self.is_wiped() || !crate::state_store::is_enabled() {
            self.hydrated.store(true, Ordering::Release);
            return Ok(());
        }
        if let Some(plaintext) = crate::state_store::load(&self.owner_norm).map_err(String::from)? {
            let restored =
                NativeV2Stores::from_persisted_json(&self.owner_norm, plaintext.as_slice())
                    .map_err(|error| format!("sealed v2 state could not be restored: {error}"))?;
            *self.lock_store() = restored;
        }
        self.hydrated.store(true, Ordering::Release);
        Ok(())
    }

    /// Seal and write this owner's current store after a v2 job.
    ///
    /// A no-op when host storage is not configured, the store was never hydrated, or logout
    /// already wiped the slot; export and file I/O run without the runtime lock. A logout that
    /// lands while the seal is in flight removes the file it just wrote.
    pub(crate) fn persist_if_loaded(&self) -> Result<(), String> {
        if !crate::state_store::is_enabled() || self.is_wiped() || !self.is_hydrated() {
            return Ok(());
        }
        let document = {
            let store = self.lock_store();
            store
                .export_persisted_json()
                .map_err(|error| format!("v2 state could not be serialized: {error}"))?
        };
        if self.is_wiped() {
            return Ok(());
        }
        crate::state_store::save(&self.owner_norm, document.as_bytes()).map_err(String::from)?;
        if self.is_wiped() {
            crate::state_store::delete_owner(&self.owner_norm);
        }
        Ok(())
    }
}

fn parse_resolve(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpResolveRequest>(payload)
        .ok()
        .map(AsyncJob::Resolve)
}

fn parse_session_sign_in(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<flora_client_bridge_contracts::SessionSignInRequest>(payload)
        .ok()
        .map(|request| AsyncJob::Session(crate::session::SessionJob::SignIn(request)))
}

fn parse_session_two_factor_password(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<flora_client_bridge_contracts::SessionTwoFactorPasswordRequest>(
        payload,
    )
    .ok()
    .map(|request| AsyncJob::Session(crate::session::SessionJob::TwoFactorPassword(request)))
}

fn parse_session_two_factor_code(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<flora_client_bridge_contracts::SessionTwoFactorCodeRequest>(payload)
        .ok()
        .map(|request| AsyncJob::Session(crate::session::SessionJob::TwoFactorCode(request)))
}

fn parse_session_register(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<flora_client_bridge_contracts::SessionRegisterRequest>(payload)
        .ok()
        .map(|request| AsyncJob::Session(crate::session::SessionJob::Register(request)))
}

fn parse_session_register_verify(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<flora_client_bridge_contracts::SessionRegisterVerifyRequest>(payload)
        .ok()
        .map(|request| AsyncJob::Session(crate::session::SessionJob::RegisterVerify(request)))
}

fn parse_session_register_cancel(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<flora_client_bridge_contracts::SessionRegisterCancelRequest>(payload)
        .ok()
        .map(|request| AsyncJob::Session(crate::session::SessionJob::RegisterCancel(request)))
}

fn parse_session_password_reset_start(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<flora_client_bridge_contracts::SessionPasswordResetStartRequest>(
        payload,
    )
    .ok()
    .map(|request| AsyncJob::Session(crate::session::SessionJob::PasswordResetStart(request)))
}

fn parse_session_password_reset_verify(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<flora_client_bridge_contracts::SessionPasswordResetVerifyRequest>(
        payload,
    )
    .ok()
    .map(|request| AsyncJob::Session(crate::session::SessionJob::PasswordResetVerify(request)))
}

fn parse_session_password_reset_complete(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<flora_client_bridge_contracts::SessionPasswordResetCompleteRequest>(
        payload,
    )
    .ok()
    .map(|request| AsyncJob::Session(crate::session::SessionJob::PasswordResetComplete(request)))
}

fn parse_session_complete_profile(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<flora_client_bridge_contracts::SessionCompleteProfileRequest>(payload)
        .ok()
        .map(|request| AsyncJob::Session(crate::session::SessionJob::CompleteProfile(request)))
}

fn parse_sync_on_login(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpSyncOnLoginRequest>(payload)
        .ok()
        .map(AsyncJob::SyncOnLogin)
}

fn parse_check_epoch(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpCheckEpochRequest>(payload)
        .ok()
        .map(AsyncJob::CheckEpoch)
}

fn parse_material_status(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpMaterialRequest>(payload)
        .ok()
        .map(|request| AsyncJob::MaterialStatus {
            owner: String::from(request.owner_user_uuid),
        })
}

fn parse_clear_material(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpMaterialRequest>(payload)
        .ok()
        .map(|request| AsyncJob::ClearMaterial {
            owner: String::from(request.owner_user_uuid),
        })
}

#[cfg(feature = "fcs2")]
fn parse_v2_material_ensure(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpV2MaterialEnsureRequest>(payload)
        .ok()
        .map(AsyncJob::V2MaterialEnsure)
}

#[cfg(feature = "fcs2")]
fn parse_v2_establish_outbound(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpV2EstablishOutboundRequest>(payload)
        .ok()
        .map(AsyncJob::V2EstablishOutbound)
}

#[cfg(feature = "fcs2")]
fn parse_v2_establish_inbound(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpV2EstablishInboundRequest>(payload)
        .ok()
        .map(AsyncJob::V2EstablishInbound)
}

#[cfg(feature = "fcs2")]
fn parse_v2_send_dm(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpV2SendDmRequest>(payload)
        .ok()
        .map(AsyncJob::V2SendDm)
}

#[cfg(feature = "fcs2")]
fn parse_v2_receive_dm(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpV2ReceiveDmRequest>(payload)
        .ok()
        .map(AsyncJob::V2ReceiveDm)
}

#[cfg(feature = "fcs2")]
fn parse_v2_receive_dm_preview(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpV2ReceiveDmRequest>(payload)
        .ok()
        .map(AsyncJob::V2ReceiveDmPreview)
}

#[cfg(feature = "fcs2")]
fn parse_v2_device_bundles(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpV2DeviceBundlesRequest>(payload)
        .ok()
        .map(AsyncJob::V2DeviceBundles)
}

#[cfg(feature = "fcs2")]
fn parse_v2_safety_number(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpV2SafetyNumberRequest>(payload)
        .ok()
        .map(AsyncJob::V2SafetyNumber)
}

#[cfg(feature = "fcs2")]
fn parse_v2_send_retry(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpV2SendRetryRequest>(payload)
        .ok()
        .map(AsyncJob::V2SendRetry)
}

#[cfg(feature = "fcs2")]
fn parse_v2_sign_device_approval(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpV2SignDeviceApprovalRequest>(payload)
        .ok()
        .map(AsyncJob::V2SignDeviceApproval)
}

#[cfg(feature = "fcs2")]
fn parse_v2_sign_device_proof(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpV2SignDeviceProofRequest>(payload)
        .ok()
        .map(AsyncJob::V2SignDeviceProof)
}

#[cfg(feature = "fcs2")]
fn parse_v2_apply_d2d_envelope(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpV2ApplyD2dEnvelopeRequest>(payload)
        .ok()
        .map(AsyncJob::V2ApplyD2dEnvelope)
}

/// Parse the closed bootstrap request; its one-time pre-key pool keeps the §3.3 cap and
/// uniqueness the generated `Vec` does not express (the schema enforces both).
#[cfg(feature = "fcs2")]
fn parse_v2_bootstrap_epoch(payload: &[u8]) -> Option<AsyncJob> {
    let request = serde_json::from_slice::<FscpV2BootstrapEpochRequest>(payload).ok()?;
    let pool = &request.one_time_pre_key_ids;
    if pool.len() > FSCP_V2_MAX_ONE_TIME_PREKEYS {
        return None;
    }
    let mut seen = HashSet::with_capacity(pool.len());
    if !pool.iter().all(|id| seen.insert(id.as_str())) {
        return None;
    }
    Some(AsyncJob::V2BootstrapEpoch(request))
}

/// Parse the password-bound bootstrap request; its one-time pre-key pool keeps the §3.3 cap
/// and uniqueness the generated `Vec` does not express (the schema enforces both).
#[cfg(feature = "fcs2")]
fn parse_v2_bootstrap_epoch_with_password(payload: &[u8]) -> Option<AsyncJob> {
    let request =
        serde_json::from_slice::<FscpV2BootstrapEpochWithPasswordRequest>(payload).ok()?;
    let pool = &request.one_time_pre_key_ids;
    if pool.len() > FSCP_V2_MAX_ONE_TIME_PREKEYS {
        return None;
    }
    let mut seen = HashSet::with_capacity(pool.len());
    if !pool.iter().all(|id| seen.insert(id.as_str())) {
        return None;
    }
    Some(AsyncJob::V2BootstrapEpochWithPassword(request))
}

/// Parse the closed password-based key-backup restore request.
#[cfg(feature = "fcs2")]
fn parse_v2_restore_key_backup(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpV2RestoreKeyBackupRequest>(payload)
        .ok()
        .map(AsyncJob::V2RestoreKeyBackup)
}

/// Parse the closed key-backup passphrase rotation request.
#[cfg(feature = "fcs2")]
fn parse_v2_rotate_key_backup_passphrase(payload: &[u8]) -> Option<AsyncJob> {
    serde_json::from_slice::<FscpV2RotateKeyBackupPassphraseRequest>(payload)
        .ok()
        .map(AsyncJob::V2RotateKeyBackupPassphrase)
}

/// Parse the closed D2D target prepare request; the approver pair invariant is validated here so
/// a malformed payload is refused at the boundary before the kernel sees it (bridge v11).
#[cfg(feature = "fcs2")]
fn parse_v2_prepare_d2d_target(payload: &[u8]) -> Option<AsyncJob> {
    let request = serde_json::from_slice::<FscpV2PrepareD2dTargetRequest>(payload).ok()?;
    if request.approver_bundle.is_some() != request.approver_status.is_some() {
        return None;
    }
    Some(AsyncJob::V2PrepareD2dTarget(request))
}

/// Parse the closed D2D send request; the approver pair invariant is validated here so a
/// malformed payload is refused at the boundary before the kernel sees it (bridge v11).
#[cfg(feature = "fcs2")]
fn parse_v2_send_d2d_recovery(payload: &[u8]) -> Option<AsyncJob> {
    let request = serde_json::from_slice::<FscpV2SendD2dRecoveryRequest>(payload).ok()?;
    if request.approver_bundle.is_some() != request.approver_status.is_some() {
        return None;
    }
    Some(AsyncJob::V2SendD2dRecovery(request))
}
