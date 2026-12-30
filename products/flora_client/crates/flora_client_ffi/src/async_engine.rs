//! Asynchronous command execution behind the FFI boundary.
//!
//! [`crate::runtime`] routes the async command kinds here; this module owns the single worker
//! thread for `session.*`/`fscp.*`/`fscp.v2.*`, the dedicated API pool for
//! `api.request`/`api.upload`/`api.download`, the outbound host transport seam and the completion
//! path back into the event queue (`ffi_abi.md` §2.1–§3).
//!
//! ## Workers
//!
//! A resolve or a login sync performs server calls, so executing it inline in `ffi_command` would
//! block the caller — and `ffi_abi.md` §2 forbids running commands on the UI thread and forbids
//! blocking it. `ffi_command` therefore validates the payload, records the request as in flight and
//! returns; a worker executes the job and reports the outcome as events. `session.*`, `fscp.*` and
//! `fscp.v2.*` stay on one FIFO `flora-ffi-worker` thread and keep their order. `api.*` jobs run on
//! a pool of [`FFI_API_WORKER_THREADS`] threads (`flora-ffi-api-0..3`) over one shared FIFO queue,
//! so screen reads are not queued behind each other or behind FSCP work. Pool threads never touch
//! [`CURRENT_REQUEST`] or the FSCP facade, and host callbacks/network I/O run with no
//! runtime/session/facade lock held.
//!
//! ## Transport seam
//!
//! [`HostTransport`] is a port. Hosts that install the host-call boundary with an HTTP executor
//! (`ffi_abi.md` §2.5) get the call performed in-core through that authenticated boundary: the
//! core maps the closed operation table to its relative route, attaches Bearer/DPoP and refreshes
//! the session single-flight when needed. Hosts without an HTTP executor keep the event seam:
//! `transport.request` is emitted and the host answers with `transport.response`; operations are
//! a closed table, so the payload carries no URL and no credential (`ffi_abi.md` §2.1). A host
//! that never answers is bounded by [`FFI_TRANSPORT_TIMEOUT_MS`].
//!
//! ## Delivery
//!
//! Completion payloads are the bridge result DTOs (`FscpBootstrapEventDto`/`FscpEpochEventDto`)
//! followed by `command.completed`. Both are recorded for an idempotent duplicate `request_id`, and
//! both are emitted with bounded backpressure: if the host stops draining, the queue applies
//! backpressure for a bounded time, after which the outcome stays replayable instead of being
//! lost silently.

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::pin;
use std::str::FromStr;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use flora_client_bridge_contracts::{
    BridgeApiResponseDto, BridgeCommandStatus, BridgeFscpBackupSkipReason,
    BridgeFscpBootstrapStatus, BridgeFscpEpochStatus, BridgeFscpFailureClass,
    BridgeFscpPendingOperation, BridgeTransportOperation, BridgeTransportOutcome,
    BridgeTransportRequestDto, BridgeTransportResponseDto, CommandResultDto, CommandResultDtoError,
    FscpBootstrapEventDto, FscpBootstrapResultDto, FscpCheckEpochRequest, FscpEpochEventDto,
    FscpMaterialEventDto, FscpResolveRequest, FscpSyncOnLoginRequest, SessionAuthResultDto,
    SessionStateDto,
};
#[cfg(feature = "fcs2")]
use flora_client_bridge_contracts::{
    FscpV2ApplyD2dEnvelopeRequest, FscpV2BackupOutcomeDto, FscpV2BootstrapEpochRequest,
    FscpV2BootstrapEpochWithPasswordRequest, FscpV2BootstrapOutcomeDto, FscpV2D2dAppliedDto,
    FscpV2D2dEnvelopeBuiltDto, FscpV2D2dTargetPreparedDto, FscpV2DeviceApprovalDto,
    FscpV2DeviceBundlesDto, FscpV2DeviceBundlesRequest, FscpV2DeviceProofDto,
    FscpV2EstablishInboundRequest, FscpV2EstablishOutboundRequest, FscpV2MaterialEnsureRequest,
    FscpV2MaterialStateDto, FscpV2PrepareD2dTargetRequest, FscpV2ReceiveDmRequest,
    FscpV2ReceivedDto, FscpV2RestoreKeyBackupRequest, FscpV2RotateKeyBackupPassphraseRequest,
    FscpV2SafetyNumberDto, FscpV2SafetyNumberRequest, FscpV2SendD2dRecoveryRequest,
    FscpV2SendDmRequest, FscpV2SendRetryDto, FscpV2SendRetryRequest, FscpV2SentDto,
    FscpV2SessionDto, FscpV2SignDeviceApprovalRequest, FscpV2SignDeviceProofRequest,
};
use flora_client_native::{
    FscpClientEpoch, FscpEpochOutcome, FscpResolveOptions, FscpSyncOnLoginOptions,
    FscpTransportFailure, FscpTransportOperation, FscpTransportResponse, HostRequestProof,
    HostTransport, NativeE2eApi, NativeFscpFacade, NativeProfileSummary, normalize_owner,
};

use crate::abi::{
    FFI_ASYNC_INFLIGHT_LIMIT, FFI_FSCP_ERROR, FFI_HOST_ERROR, FFI_TRANSPORT_TIMEOUT_MS, event_kind,
};
use crate::api_proxy::{self, HostCallError};
use crate::host_services;

/// Dedicated API-proxy worker threads (`api.request`/`api.upload`/`api.download`).
pub(crate) const FFI_API_WORKER_THREADS: usize = 4;

/// One accepted asynchronous command.
pub(crate) enum AsyncJob {
    /// `fscp.resolve`.
    Resolve(FscpResolveRequest),
    /// `fscp.syncOnLogin`.
    SyncOnLogin(FscpSyncOnLoginRequest),
    /// `fscp.checkEpoch`.
    CheckEpoch(FscpCheckEpochRequest),
    /// `fscp.materialStatus`.
    MaterialStatus { owner: String },
    /// `fscp.clearMaterial`.
    ClearMaterial { owner: String },
    /// `fscp.wipeMaterial`, and the erase a `session.sign_out` payload requests.
    WipeMaterial {
        owner: Option<String>,
        /// Clear the host TokenStore as part of the same worker job (`session.sign_out`).
        clear_tokens: bool,
    },
    /// One `session.*` auth command.
    Session(crate::session::SessionJob),
    /// One `api.request`/`api.upload`/`api.download` command.
    Api(crate::api_proxy::ApiJob),
    /// `fscp.v2.materialEnsure` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2MaterialEnsure(FscpV2MaterialEnsureRequest),
    /// `fscp.v2.establishOutbound` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2EstablishOutbound(FscpV2EstablishOutboundRequest),
    /// `fscp.v2.establishInbound` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2EstablishInbound(FscpV2EstablishInboundRequest),
    /// `fscp.v2.sendDm` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2SendDm(FscpV2SendDmRequest),
    /// `fscp.v2.receiveDm` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2ReceiveDm(FscpV2ReceiveDmRequest),
    /// `fscp.v2.receivePreview` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2ReceiveDmPreview(FscpV2ReceiveDmRequest),
    /// `fscp.v2.deviceBundles` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2DeviceBundles(FscpV2DeviceBundlesRequest),
    /// `fscp.v2.safetyNumber` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2SafetyNumber(FscpV2SafetyNumberRequest),
    /// `fscp.v2.sendRetry` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2SendRetry(FscpV2SendRetryRequest),
    /// `fscp.v2.signDeviceApproval` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2SignDeviceApproval(FscpV2SignDeviceApprovalRequest),
    /// `fscp.v2.signDeviceProof` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2SignDeviceProof(FscpV2SignDeviceProofRequest),
    /// `fscp.v2.applyD2dEnvelope` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2ApplyD2dEnvelope(FscpV2ApplyD2dEnvelopeRequest),
    /// `fscp.v2.bootstrapEpoch` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2BootstrapEpoch(FscpV2BootstrapEpochRequest),
    /// `fscp.v2.bootstrapEpochWithPassword` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2BootstrapEpochWithPassword(FscpV2BootstrapEpochWithPasswordRequest),
    /// `fscp.v2.restoreKeyBackup` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2RestoreKeyBackup(FscpV2RestoreKeyBackupRequest),
    /// `fscp.v2.rotateKeyBackupPassphrase` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2RotateKeyBackupPassphrase(FscpV2RotateKeyBackupPassphraseRequest),
    /// `fscp.v2.prepareD2dTarget` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2PrepareD2dTarget(FscpV2PrepareD2dTargetRequest),
    /// `fscp.v2.sendD2dRecovery` (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2SendD2dRecovery(FscpV2SendD2dRecoveryRequest),
}

struct Job {
    request_id: u64,
    job: AsyncJob,
}

type Facade = NativeFscpFacade<NativeE2eApi<FfiTransport>>;

/// Shared FIFO of API proxy jobs drained by the `flora-ffi-api-*` pool.
struct ApiPool {
    queue: Mutex<VecDeque<Job>>,
    ready: Condvar,
}

impl ApiPool {
    fn new() -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
            ready: Condvar::new(),
        }
    }

    fn push(&self, job: Job) {
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        queue.push_back(job);
        drop(queue);
        self.ready.notify_one();
    }

    fn pop(&self) -> Job {
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(job) = queue.pop_front() {
                return job;
            }
            queue = self
                .ready
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// Process-wide workers and their state.
struct Engine {
    pending: Arc<PendingTransports>,
    /// The facade slot is owned by the single worker; tests reach it to reset the in-process store.
    #[cfg(test)]
    facade: Arc<Mutex<Option<Facade>>>,
    jobs: SyncSender<Job>,
    api_pool: Arc<ApiPool>,
}

static ENGINE: OnceLock<Engine> = OnceLock::new();

thread_local! {
    /// The command the single worker is executing; the transport adapter reports cancellations
    /// through it. Only `flora-ffi-worker` ever sets it; API pool threads never touch it.
    #[allow(clippy::missing_const_for_thread_local)]
    static CURRENT_REQUEST: Cell<Option<u64>> = const { Cell::new(None) };
}

fn engine() -> &'static Engine {
    ENGINE.get_or_init(Engine::new)
}

impl Engine {
    fn new() -> Self {
        let pending = Arc::new(PendingTransports::default());
        let facade = Arc::new(Mutex::new(Some(NativeFscpFacade::new(NativeE2eApi::new(
            FfiTransport {
                pending: Arc::clone(&pending),
            },
        )))));
        let (jobs, receiver) = sync_channel(FFI_ASYNC_INFLIGHT_LIMIT);
        let worker_pending = Arc::clone(&pending);
        let worker_facade = Arc::clone(&facade);
        let _ = thread::Builder::new()
            .name("flora-ffi-worker".to_owned())
            .spawn(move || worker(receiver, worker_pending, worker_facade));
        let api_pool = Arc::new(ApiPool::new());
        for index in 0..FFI_API_WORKER_THREADS {
            let pool = Arc::clone(&api_pool);
            let pending = Arc::clone(&pending);
            let _ = thread::Builder::new()
                .name(format!("flora-ffi-api-{index}"))
                .spawn(move || api_worker(pool, pending));
        }
        Self {
            pending,
            #[cfg(test)]
            facade,
            jobs,
            api_pool,
        }
    }

    #[cfg(test)]
    fn take_facade(&self) -> Option<Facade> {
        self.facade
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    #[cfg(test)]
    fn put_facade(&self, facade: Facade) {
        *self.facade.lock().unwrap_or_else(PoisonError::into_inner) = Some(facade);
    }
}

/// Queue one async command; API jobs go to the API pool, the rest to the single worker queue.
/// `Err(())` when the worker channel is full.
pub(crate) fn submit(request_id: u64, job: AsyncJob) -> Result<(), ()> {
    let job = Job { request_id, job };
    if matches!(&job.job, AsyncJob::Api(_)) {
        engine().api_pool.push(job);
        return Ok(());
    }
    match engine().jobs.try_send(job) {
        Ok(()) => Ok(()),
        Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => Err(()),
    }
}

/// Hand one host transport answer to the waiting command; `false` when nobody waits for it.
pub(crate) fn deliver(response: BridgeTransportResponseDto) -> bool {
    engine().pending.deliver(response)
}

/// Mark an in-flight command cancelled; the transport wait aborts and the outcome is discarded.
pub(crate) fn cancel(request_id: u64) {
    engine().pending.cancel(request_id);
}

/// Whether `ffi_cancel` already marked this in-flight request cancelled.
pub(crate) fn is_cancelled(request_id: u64) -> bool {
    engine().pending.is_cancelled(request_id)
}

/// The request id the current thread's single-worker slot holds, for tests.
#[cfg(test)]
pub(crate) fn current_request_for_test() -> Option<u64> {
    CURRENT_REQUEST.with(Cell::get)
}

/// Clear the test-only state: pending waits, cancellation marks and the in-process profile store.
#[cfg(test)]
pub(crate) fn reset_for_tests() {
    let Some(engine) = ENGINE.get() else {
        return;
    };
    engine.pending.reset();
    let Some(mut facade) = engine.take_facade() else {
        return;
    };
    let _ = block_on(facade.clear_all_local_material());
    engine.put_facade(facade);
}

fn worker(
    receiver: Receiver<Job>,
    pending: Arc<PendingTransports>,
    facade: Arc<Mutex<Option<Facade>>>,
) {
    while let Ok(job) = receiver.recv() {
        let request_id = job.request_id;
        if pending.is_cancelled(request_id) {
            finish(request_id, Completion::Cancelled);
            pending.forget(request_id);
            continue;
        }
        CURRENT_REQUEST.with(|current| current.set(Some(request_id)));
        let outcome = catch_unwind(AssertUnwindSafe(|| run_job(request_id, &facade, job.job)))
            .unwrap_or_else(|_| JobOutcome::Failed("panic in an async command handler".to_owned()));
        CURRENT_REQUEST.with(|current| current.set(None));
        let completion = if pending.is_cancelled(request_id) {
            Completion::Cancelled
        } else {
            build_completion(request_id, outcome)
        };
        finish(request_id, completion);
        pending.forget(request_id);
    }
}

fn api_worker(pool: Arc<ApiPool>, pending: Arc<PendingTransports>) {
    loop {
        run_api_worker_job(pool.pop(), &pending);
    }
}

/// Execute one queued API job without touching [`CURRENT_REQUEST`] or the FSCP facade.
fn run_api_worker_job(job: Job, pending: &PendingTransports) {
    let request_id = job.request_id;
    if pending.is_cancelled(request_id) {
        finish(request_id, Completion::Cancelled);
        pending.forget(request_id);
        return;
    }
    let outcome = catch_unwind(AssertUnwindSafe(|| match job.job {
        AsyncJob::Api(api_job) => crate::api_proxy::run_api_job(request_id, api_job),
        _ => JobOutcome::Failed("a non-API job reached the API worker".to_owned()),
    }))
    .unwrap_or_else(|_| JobOutcome::Failed("panic in an async command handler".to_owned()));
    let completion = if pending.is_cancelled(request_id) {
        Completion::Cancelled
    } else {
        build_completion(request_id, outcome)
    };
    finish(request_id, completion);
    pending.forget(request_id);
}

/// What the worker reports back to the event queue.
enum Completion {
    /// Typed result event(s) plus an `ok` completion, emitted in order.
    Events { events: Vec<(u32, String)> },
    /// `ok` without a typed result event.
    Done,
    /// The command failed before any typed outcome existed.
    Failed(String),
    /// The command failed with a stable non-generic code and no typed result event.
    FailedCode { code: i32, detail: String },
    /// `ffi_cancel` won over the result.
    Cancelled,
}

pub(crate) enum JobOutcome {
    Resolved(flora_client_native::FscpBootstrapResult),
    Synced(flora_client_native::FscpSyncOnLoginResult),
    Epoch(FscpEpochOutcome),
    Material {
        owner: String,
        summary: Option<NativeProfileSummary>,
        has_local_material: bool,
    },
    /// The bridge result event of an FCS-2 command (`feature = "fcs2"`).
    #[cfg(feature = "fcs2")]
    V2MaterialState(FscpV2MaterialStateDto),
    /// The stored directed session of a v2 establishment.
    #[cfg(feature = "fcs2")]
    V2Session(FscpV2SessionDto),
    /// The persisted DM wire of a v2 send.
    #[cfg(feature = "fcs2")]
    V2Sent(FscpV2SentDto),
    /// The verdict of a v2 receive.
    #[cfg(feature = "fcs2")]
    V2Received(FscpV2ReceivedDto),
    /// The verdict of a non-persisting v2 receive preview.
    #[cfg(feature = "fcs2")]
    V2ReceivedPreview(FscpV2ReceivedDto),
    /// The two public §3.2 device bundles of a v2 read.
    #[cfg(feature = "fcs2")]
    V2DeviceBundles(FscpV2DeviceBundlesDto),
    /// The §9 safety number of a v2 derivation.
    #[cfg(feature = "fcs2")]
    V2SafetyNumber(FscpV2SafetyNumberDto),
    /// The retry decision of a v2 persisted send.
    #[cfg(feature = "fcs2")]
    V2SendRetry(FscpV2SendRetryDto),
    /// Both hybrid halves of one v2 device approval.
    #[cfg(feature = "fcs2")]
    V2DeviceApproval(FscpV2DeviceApprovalDto),
    /// One signed per-request v2 device proof.
    #[cfg(feature = "fcs2")]
    V2DeviceProof(FscpV2DeviceProofDto),
    /// The redacted outcome of one v2 D2D envelope apply.
    #[cfg(feature = "fcs2")]
    V2D2dApplied(FscpV2D2dAppliedDto),
    /// The closed outcome of one v2 first-epoch bootstrap.
    #[cfg(feature = "fcs2")]
    V2BootstrapOutcome(FscpV2BootstrapOutcomeDto),
    /// The redacted outcome of one v2 key-backup restore or passphrase rotation.
    #[cfg(feature = "fcs2")]
    V2BackupOutcome(FscpV2BackupOutcomeDto),
    /// The verified target ids and fingerprint of one v2 D2D prepare.
    #[cfg(feature = "fcs2")]
    V2D2dTargetPrepared(FscpV2D2dTargetPreparedDto),
    /// The public D2D recovery envelope of one v2 send.
    #[cfg(feature = "fcs2")]
    V2D2dEnvelopeBuilt(FscpV2D2dEnvelopeBuiltDto),
    /// Typed result of one `session.*` command plus the changed session state, if any.
    Session {
        result: SessionAuthResultDto,
        state_changed: Option<SessionStateDto>,
    },
    /// Allowlisted API response plus the changed session state (auto-refresh), if any.
    Api {
        response: BridgeApiResponseDto,
        state_changed: Option<SessionStateDto>,
    },
    /// A local operation with nothing to report beyond the `ok` completion.
    Done,
    Failed(String),
    /// A typed rejection carrying a stable ABI code instead of the generic `FFI_FSCP_ERROR`.
    /// Only the `fcs2` commands construct it today.
    #[cfg_attr(not(feature = "fcs2"), allow(dead_code))]
    FailedCode {
        code: i32,
        detail: String,
    },
}

#[cfg_attr(not(feature = "fcs2"), allow(unused_variables))]
fn run_job(request_id: u64, slot: &Mutex<Option<Facade>>, job: AsyncJob) -> JobOutcome {
    // Session and API proxy commands have their own host-call path and never touch the FSCP
    // facade slot.
    let job = match job {
        AsyncJob::Session(job) => return crate::session::run_session_job(request_id, job),
        AsyncJob::Api(job) => return crate::api_proxy::run_api_job(request_id, job),
        other => other,
    };
    // The FCS-2 commands own their per-owner store and never touch the v1 facade, so they leave
    // before the facade slot is taken.
    #[cfg(feature = "fcs2")]
    let job = match job {
        AsyncJob::V2MaterialEnsure(request) => {
            let owner = request.owner_user_uuid.clone();
            return crate::fscp_v2_jobs::persist_after(&owner, || {
                crate::fscp_v2_jobs::material_ensure(request_id, request)
            });
        }
        AsyncJob::V2EstablishOutbound(request) => {
            let owner = request.owner_user_uuid.clone();
            return crate::fscp_v2_jobs::persist_after(&owner, || {
                crate::fscp_v2_jobs::establish_outbound(request_id, request)
            });
        }
        AsyncJob::V2EstablishInbound(request) => {
            let owner = request.owner_user_uuid.clone();
            return crate::fscp_v2_jobs::persist_after(&owner, || {
                crate::fscp_v2_jobs::establish_inbound(request_id, request)
            });
        }
        AsyncJob::V2SendDm(request) => {
            let owner = request.owner_user_uuid.clone();
            return crate::fscp_v2_jobs::persist_after(&owner, || {
                crate::fscp_v2_jobs::send_dm(request_id, request)
            });
        }
        AsyncJob::V2ReceiveDm(request) => {
            let owner = request.owner_user_uuid.clone();
            return crate::fscp_v2_jobs::persist_after_receive_dm(&owner, || {
                crate::fscp_v2_jobs::receive_dm(request_id, request)
            });
        }
        AsyncJob::V2ReceiveDmPreview(request) => {
            return crate::fscp_v2_jobs::receive_dm_preview(request_id, request);
        }
        AsyncJob::V2DeviceBundles(request) => {
            return crate::fscp_v2_jobs::device_bundles(request_id, request);
        }
        AsyncJob::V2SafetyNumber(request) => {
            return crate::fscp_v2_jobs::safety_number(request_id, request);
        }
        AsyncJob::V2SendRetry(request) => {
            let owner = request.owner_user_uuid.clone();
            return crate::fscp_v2_jobs::persist_after(&owner, || {
                crate::fscp_v2_jobs::send_retry(request_id, request)
            });
        }
        AsyncJob::V2SignDeviceApproval(request) => {
            return crate::fscp_v2_jobs::sign_device_approval(request_id, request);
        }
        AsyncJob::V2SignDeviceProof(request) => {
            return crate::fscp_v2_jobs::sign_device_proof(request_id, request);
        }
        AsyncJob::V2ApplyD2dEnvelope(request) => {
            let owner = request.owner_user_uuid.clone();
            return crate::fscp_v2_jobs::persist_after(&owner, || {
                crate::fscp_v2_jobs::apply_d2d_envelope(request_id, request)
            });
        }
        AsyncJob::V2BootstrapEpoch(request) => {
            let owner = request.owner_user_uuid.clone();
            return crate::fscp_v2_jobs::persist_after(&owner, || {
                crate::fscp_v2_jobs::bootstrap_epoch(request_id, request)
            });
        }
        AsyncJob::V2BootstrapEpochWithPassword(request) => {
            let owner = request.owner_user_uuid.clone();
            return crate::fscp_v2_jobs::persist_after(&owner, || {
                crate::fscp_v2_jobs::bootstrap_epoch_with_password(request_id, request)
            });
        }
        AsyncJob::V2RestoreKeyBackup(request) => {
            let owner = request.owner_user_uuid.clone();
            return crate::fscp_v2_jobs::persist_after(&owner, || {
                crate::fscp_v2_jobs::restore_key_backup(request_id, request)
            });
        }
        AsyncJob::V2RotateKeyBackupPassphrase(request) => {
            let owner = request.owner_user_uuid.clone();
            return crate::fscp_v2_jobs::persist_after(&owner, || {
                crate::fscp_v2_jobs::rotate_key_backup_passphrase(request_id, request)
            });
        }
        AsyncJob::V2PrepareD2dTarget(request) => {
            return crate::fscp_v2_jobs::prepare_d2d_target(request_id, request);
        }
        AsyncJob::V2SendD2dRecovery(request) => {
            return crate::fscp_v2_jobs::send_d2d_recovery(request_id, request);
        }
        other => other,
    };
    let Some(mut facade) = slot.lock().unwrap_or_else(PoisonError::into_inner).take() else {
        return JobOutcome::Failed(
            "native FSCP facade is unavailable after a failed command".to_owned(),
        );
    };
    let outcome = match job {
        AsyncJob::Resolve(request) => {
            let options = FscpResolveOptions {
                owner_user_uuid: request.owner_user_uuid.as_str(),
                account_password: request.account_password.as_deref().map(String::as_str),
                prefer_backup_over_local: request.prefer_backup_over_local,
                force_restore_from_backup_on_login: request.force_restore_from_backup_on_login,
                deadline: None,
            };
            match block_on(facade.resolve(options)) {
                Ok(outcome) => JobOutcome::Resolved(outcome.bootstrap),
                Err(error) => JobOutcome::Failed(format!("fscp.resolve: {error}")),
            }
        }
        AsyncJob::SyncOnLogin(request) => {
            let options = FscpSyncOnLoginOptions {
                owner_user_uuid: request.owner_user_uuid.as_str(),
                account_password: request.account_password.as_deref().map(String::as_str),
                auto_publish_on_mismatch: request.auto_publish_on_mismatch,
                prefer_backup_over_local: request.prefer_backup_over_local,
                force_restore_from_backup_on_login: request.force_restore_from_backup_on_login,
                skip_key_backup_upload: request.skip_key_backup_upload,
                authoritative_overwrite: request.authoritative_overwrite,
            };
            match block_on(facade.sync_on_login(options)) {
                Ok(result) => JobOutcome::Synced(result),
                Err(error) => JobOutcome::Failed(format!("fscp.syncOnLogin: {error}")),
            }
        }
        AsyncJob::CheckEpoch(request) => {
            let applied = FscpClientEpoch {
                epoch: request.last_epoch,
                sequence: request.last_sequence,
            };
            match block_on(facade.check_epoch(applied)) {
                Ok(verdict) => JobOutcome::Epoch(verdict),
                Err(error) => JobOutcome::Failed(format!("fscp.checkEpoch: {error}")),
            }
        }
        AsyncJob::MaterialStatus { owner } => match block_on(facade.has_local_material(&owner)) {
            Ok(has_local_material) => match facade.storage().summary(&owner) {
                Ok(summary) => JobOutcome::Material {
                    owner,
                    summary,
                    has_local_material,
                },
                Err(error) => JobOutcome::Failed(format!("fscp.materialStatus: {error}")),
            },
            Err(error) => JobOutcome::Failed(format!("fscp.materialStatus: {error}")),
        },
        AsyncJob::ClearMaterial { owner } => match block_on(facade.clear_local_material(&owner)) {
            Ok(()) => JobOutcome::Done,
            Err(error) => JobOutcome::Failed(format!("fscp.clearMaterial: {error}")),
        },
        AsyncJob::WipeMaterial {
            owner,
            clear_tokens,
        } => {
            let cleared = match owner.as_deref() {
                Some(owner) => block_on(facade.clear_local_material(owner)),
                None => block_on(facade.clear_all_local_material()).map_err(Into::into),
            };
            let tokens = if clear_tokens {
                match crate::host_services::tokens_clear() {
                    Ok(()) => {
                        crate::session::clear_restore_blocked();
                        Ok(())
                    }
                    Err(error) => {
                        crate::session::mark_restore_blocked();
                        Err(error)
                    }
                }
            } else {
                Ok(())
            };
            match (cleared, tokens) {
                (Ok(()), Ok(())) => JobOutcome::Done,
                (Err(error), _) => JobOutcome::Failed(format!("material wipe: {error}")),
                (Ok(()), Err(_)) => JobOutcome::FailedCode {
                    code: FFI_HOST_ERROR,
                    detail: "session.signOut: token store clear failed".to_owned(),
                },
            }
        }
        // Every FCS-2 job was returned before the facade slot was taken; the arm keeps the match
        // exhaustive without a panic.
        #[cfg(feature = "fcs2")]
        AsyncJob::V2MaterialEnsure(_)
        | AsyncJob::V2EstablishOutbound(_)
        | AsyncJob::V2EstablishInbound(_)
        | AsyncJob::V2SendDm(_)
        | AsyncJob::V2ReceiveDm(_)
        | AsyncJob::V2ReceiveDmPreview(_)
        | AsyncJob::V2DeviceBundles(_)
        | AsyncJob::V2SafetyNumber(_)
        | AsyncJob::V2SendRetry(_)
        | AsyncJob::V2SignDeviceApproval(_)
        | AsyncJob::V2SignDeviceProof(_)
        | AsyncJob::V2ApplyD2dEnvelope(_)
        | AsyncJob::V2BootstrapEpoch(_)
        | AsyncJob::V2BootstrapEpochWithPassword(_)
        | AsyncJob::V2RestoreKeyBackup(_)
        | AsyncJob::V2RotateKeyBackupPassphrase(_)
        | AsyncJob::V2PrepareD2dTarget(_)
        | AsyncJob::V2SendD2dRecovery(_) => {
            JobOutcome::Failed("an FCS-2 job reached the v1 facade".to_owned())
        }
        AsyncJob::Session(_) | AsyncJob::Api(_) => {
            JobOutcome::Failed("a session job reached the v1 facade".to_owned())
        }
    };
    *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(facade);
    outcome
}

fn build_completion(request_id: u64, outcome: JobOutcome) -> Completion {
    match outcome {
        JobOutcome::Resolved(bootstrap) => match bootstrap_event(request_id, &bootstrap, None) {
            Ok(event) => event_completion(event_kind::FSCP_BOOTSTRAP, &event),
            Err(error) => Completion::Failed(error),
        },
        JobOutcome::Synced(result) => {
            match bootstrap_event(request_id, &result.bootstrap, Some(&result)) {
                Ok(event) => event_completion(event_kind::FSCP_BOOTSTRAP, &event),
                Err(error) => Completion::Failed(error),
            }
        }
        JobOutcome::Epoch(verdict) => match epoch_event(request_id, verdict) {
            Ok(event) => event_completion(event_kind::FSCP_EPOCH, &event),
            Err(error) => Completion::Failed(error),
        },
        JobOutcome::Material {
            owner,
            summary,
            has_local_material,
        } => match material_event(request_id, &owner, summary.as_ref(), has_local_material) {
            Ok(event) => event_completion(event_kind::FSCP_MATERIAL, &event),
            Err(error) => Completion::Failed(error),
        },
        #[cfg(feature = "fcs2")]
        JobOutcome::V2MaterialState(event) => {
            event_completion(event_kind::FSCP_V2_MATERIAL_STATE, &event)
        }
        #[cfg(feature = "fcs2")]
        JobOutcome::V2Session(event) => event_completion(event_kind::FSCP_V2_SESSION, &event),
        #[cfg(feature = "fcs2")]
        JobOutcome::V2Sent(event) => event_completion(event_kind::FSCP_V2_SENT, &event),
        #[cfg(feature = "fcs2")]
        JobOutcome::V2Received(event) => event_completion(event_kind::FSCP_V2_RECEIVED, &event),
        #[cfg(feature = "fcs2")]
        JobOutcome::V2ReceivedPreview(event) => {
            event_completion(event_kind::FSCP_V2_RECEIVED_PREVIEW, &event)
        }
        #[cfg(feature = "fcs2")]
        JobOutcome::V2DeviceBundles(event) => event_completion(event_kind::FSCP_V2_BUNDLES, &event),
        #[cfg(feature = "fcs2")]
        JobOutcome::V2SafetyNumber(event) => {
            event_completion(event_kind::FSCP_V2_SAFETY_NUMBER, &event)
        }
        #[cfg(feature = "fcs2")]
        JobOutcome::V2SendRetry(event) => event_completion(event_kind::FSCP_V2_SEND_RETRY, &event),
        #[cfg(feature = "fcs2")]
        JobOutcome::V2DeviceApproval(event) => {
            event_completion(event_kind::FSCP_V2_DEVICE_APPROVAL, &event)
        }
        #[cfg(feature = "fcs2")]
        JobOutcome::V2DeviceProof(event) => {
            event_completion(event_kind::FSCP_V2_DEVICE_PROOF, &event)
        }
        #[cfg(feature = "fcs2")]
        JobOutcome::V2D2dApplied(event) => {
            event_completion(event_kind::FSCP_V2_D2D_APPLIED, &event)
        }
        #[cfg(feature = "fcs2")]
        JobOutcome::V2BootstrapOutcome(event) => {
            event_completion(event_kind::FSCP_V2_BOOTSTRAP_OUTCOME, &event)
        }
        #[cfg(feature = "fcs2")]
        JobOutcome::V2BackupOutcome(event) => {
            event_completion(event_kind::FSCP_V2_BACKUP_OUTCOME, &event)
        }
        #[cfg(feature = "fcs2")]
        JobOutcome::V2D2dTargetPrepared(event) => {
            event_completion(event_kind::FSCP_V2_D2D_TARGET_PREPARED, &event)
        }
        #[cfg(feature = "fcs2")]
        JobOutcome::V2D2dEnvelopeBuilt(event) => {
            event_completion(event_kind::FSCP_V2_D2D_ENVELOPE_BUILT, &event)
        }
        JobOutcome::Session {
            result,
            state_changed,
        } => events_completion(
            state_changed
                .as_ref()
                .map(|state| (event_kind::SESSION_STATE, state)),
            Some((event_kind::SESSION_AUTH, &result)),
        ),
        JobOutcome::Api {
            response,
            state_changed,
        } => events_completion(
            state_changed
                .as_ref()
                .map(|state| (event_kind::SESSION_STATE, state)),
            Some((event_kind::API_RESPONSE, &response)),
        ),
        JobOutcome::Done => Completion::Done,
        JobOutcome::Failed(error) => Completion::Failed(error),
        JobOutcome::FailedCode { code, detail } => Completion::FailedCode { code, detail },
    }
}

fn events_completion<A: serde::Serialize, B: serde::Serialize>(
    first: Option<(u32, &A)>,
    second: Option<(u32, &B)>,
) -> Completion {
    let mut events = Vec::new();
    if let Some((kind, payload)) = first {
        match serde_json::to_string(payload) {
            Ok(payload) => events.push((kind, payload)),
            Err(error) => {
                return Completion::Failed(format!("result serialization failed: {error}"));
            }
        }
    }
    if let Some((kind, payload)) = second {
        match serde_json::to_string(payload) {
            Ok(payload) => events.push((kind, payload)),
            Err(error) => {
                return Completion::Failed(format!("result serialization failed: {error}"));
            }
        }
    }
    Completion::Events { events }
}

fn event_completion<T: serde::Serialize>(kind: u32, payload: &T) -> Completion {
    match serde_json::to_string(payload) {
        Ok(payload) => Completion::Events {
            events: vec![(kind, payload)],
        },
        Err(error) => Completion::Failed(format!("result serialization failed: {error}")),
    }
}

fn bootstrap_event(
    request_id: u64,
    bootstrap: &flora_client_native::FscpBootstrapResult,
    sync: Option<&flora_client_native::FscpSyncOnLoginResult>,
) -> Result<FscpBootstrapEventDto, String> {
    let (backup_uploaded, backup_skipped_reason, attempts) = match sync {
        Some(result) => (
            Some(result.backup_uploaded),
            match result.backup_skipped_reason {
                Some(reason) => Some(parse_skip_reason(reason)?),
                None => None,
            },
            Some(u64::from(result.attempts)),
        ),
        None => (None, None, None),
    };
    Ok(FscpBootstrapEventDto {
        attempts,
        backup_skipped_reason,
        backup_uploaded,
        bootstrap: bootstrap_dto(bootstrap)?,
        request_id,
    })
}

fn bootstrap_dto(
    bootstrap: &flora_client_native::FscpBootstrapResult,
) -> Result<FscpBootstrapResultDto, String> {
    Ok(FscpBootstrapResultDto {
        failure: bootstrap
            .failure
            .map(|failure| {
                BridgeFscpFailureClass::from_str(failure.as_str())
                    .map_err(|_| format!("unknown failure class {failure}"))
            })
            .transpose()?,
        has_local_material: bootstrap.material.is_some(),
        local_pub_key: bootstrap
            .local_pub_key
            .as_deref()
            .map(|key| {
                key.try_into()
                    .map_err(|_| "local key is off-contract".to_owned())
            })
            .transpose()?,
        pending_operation: bootstrap
            .pending_operation
            .map(|operation| {
                BridgeFscpPendingOperation::from_str(operation.as_str())
                    .map_err(|_| format!("unknown pending operation {operation}"))
            })
            .transpose()?,
        server_pub_key: bootstrap
            .server_pub_key
            .as_deref()
            .map(|key| {
                key.try_into()
                    .map_err(|_| "server key is off-contract".to_owned())
            })
            .transpose()?,
        status: BridgeFscpBootstrapStatus::from_str(bootstrap.status.as_str())
            .map_err(|_| format!("unknown bootstrap status {}", bootstrap.status))?,
    })
}

fn parse_skip_reason(
    reason: flora_client_native::FscpBackupSkipReason,
) -> Result<BridgeFscpBackupSkipReason, String> {
    BridgeFscpBackupSkipReason::from_str(reason.as_str())
        .map_err(|_| format!("unknown backup skip reason {}", reason.as_str()))
}

fn epoch_event(request_id: u64, verdict: FscpEpochOutcome) -> Result<FscpEpochEventDto, String> {
    let (status, epoch, sequence) = match verdict {
        FscpEpochOutcome::Accepted { epoch, sequence } => {
            (BridgeFscpEpochStatus::Accepted, epoch, sequence)
        }
        FscpEpochOutcome::ReUnlockRequired {
            current_epoch,
            current_sequence,
        } => (
            BridgeFscpEpochStatus::ReUnlockRequired,
            current_epoch,
            current_sequence,
        ),
    };
    Ok(FscpEpochEventDto {
        epoch,
        request_id,
        sequence,
        status,
    })
}

/// Token-free profile status of one owner: existence and the server-assigned device id only.
fn material_event(
    request_id: u64,
    owner: &str,
    summary: Option<&NativeProfileSummary>,
    has_local_material: bool,
) -> Result<FscpMaterialEventDto, String> {
    let owner_norm = summary
        .map(|summary| summary.owner_norm.clone())
        .unwrap_or_else(|| normalize_owner(owner));
    Ok(FscpMaterialEventDto {
        device_uuid_from_server: summary
            .and_then(|summary| summary.device_uuid_from_server.as_deref())
            .map(|uuid| {
                uuid.try_into()
                    .map_err(|_| "device uuid is off-contract".to_owned())
            })
            .transpose()?,
        has_device_pair: summary.is_some_and(|summary| summary.has_device_pair),
        has_local_material,
        owner_norm: owner_norm
            .try_into()
            .map_err(|_| "owner is off-contract".to_owned())?,
        request_id,
    })
}

fn finish(request_id: u64, outcome: Completion) {
    let events = completion_events(&outcome);
    let completion = result_dto(request_id, &outcome);
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let done = {
            let mut runtime = crate::lock_runtime();
            // `session.sign_out` may have cancelled this command after the worker's own check;
            // the runtime lock serialises this re-check with the logout reset.
            if is_cancelled(request_id) {
                runtime.try_finish_async(
                    request_id,
                    Vec::new(),
                    result_dto(request_id, &Completion::Cancelled),
                )
            } else {
                runtime.try_finish_async(request_id, events.clone(), completion.clone())
            }
        };
        if done {
            crate::notify_wake();
            return;
        }
        if Instant::now() >= deadline {
            let mut runtime = crate::lock_runtime();
            if is_cancelled(request_id) {
                runtime.record_async_only(
                    request_id,
                    Vec::new(),
                    result_dto(request_id, &Completion::Cancelled),
                );
            } else {
                runtime.record_async_only(request_id, events, completion);
            }
            return;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

/// The typed result event(s) of a completion; only [`Completion::Events`] carries any.
fn completion_events(outcome: &Completion) -> Vec<(u32, String)> {
    match outcome {
        Completion::Events { events } => events.clone(),
        _ => Vec::new(),
    }
}

/// The `command.completed` payload of a completion.
fn result_dto(request_id: u64, outcome: &Completion) -> CommandResultDto {
    let rejected = |error_code: i32, detail: &str| CommandResultDto {
        request_id,
        status: BridgeCommandStatus::Rejected,
        error_code: Some(error_code),
        error: CommandResultDtoError::try_from(truncate(detail, 256)).ok(),
    };
    match outcome {
        Completion::Events { .. } | Completion::Done => CommandResultDto {
            request_id,
            status: BridgeCommandStatus::Ok,
            error_code: None,
            error: None,
        },
        Completion::Failed(detail) => rejected(FFI_FSCP_ERROR, detail),
        Completion::FailedCode { code, detail } => rejected(*code, detail),
        Completion::Cancelled => CommandResultDto {
            request_id,
            status: BridgeCommandStatus::Cancelled,
            error_code: None,
            error: None,
        },
    }
}

fn truncate(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

/// Emit one critical event with bounded backpressure (2 s), then give up.
///
/// The caller keeps the outcome replayable through the completed-request window, so an
/// undrained queue delays delivery instead of losing it silently (`ffi_abi.md` §3).
fn emit_blocking(kind: u32, payload: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let queued = {
            let mut runtime = crate::lock_runtime();
            runtime.enqueue_worker_event(kind, payload.to_owned())
        };
        if queued {
            crate::notify_wake();
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

/// One queued transport call.
enum PendingEntry {
    Waiting,
    Answered(BridgeTransportResponseDto),
}

#[derive(Default)]
struct PendingState {
    next_id: u64,
    entries: HashMap<u64, PendingEntry>,
    cancelled: HashSet<u64>,
}

/// State shared by the worker and the host-facing `transport.response` path.
#[derive(Default)]
struct PendingTransports {
    state: Mutex<PendingState>,
    ready: Condvar,
}

impl PendingTransports {
    fn lock(&self) -> MutexGuard<'_, PendingState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn deliver(&self, response: BridgeTransportResponseDto) -> bool {
        let mut state = self.lock();
        let Some(entry) = state.entries.get_mut(&response.transport_id) else {
            return false;
        };
        if matches!(entry, PendingEntry::Answered(_)) {
            return false;
        }
        *entry = PendingEntry::Answered(response);
        drop(state);
        self.ready.notify_all();
        true
    }

    fn cancel(&self, request_id: u64) {
        let mut state = self.lock();
        state.cancelled.insert(request_id);
        drop(state);
        self.ready.notify_all();
    }

    fn is_cancelled(&self, request_id: u64) -> bool {
        self.lock().cancelled.contains(&request_id)
    }

    /// Drop the cancellation mark once the command completed; the completed window owns replay.
    fn forget(&self, request_id: u64) {
        self.lock().cancelled.remove(&request_id);
    }

    #[cfg(test)]
    fn reset(&self) {
        let mut state = self.lock();
        state.entries.clear();
        state.cancelled.clear();
        drop(state);
        self.ready.notify_all();
    }

    /// Ask the host to perform one call and wait for its answer.
    fn call(
        &self,
        operation: FscpTransportOperation,
        subject: Option<&str>,
        body: Option<&serde_json::Value>,
        proof: Option<&HostRequestProof>,
    ) -> Result<FscpTransportResponse, FscpTransportFailure> {
        let request_id = CURRENT_REQUEST
            .with(Cell::get)
            .ok_or(FscpTransportFailure::Protocol)?;
        if host_services::current().is_some()
            && let Some(response) =
                host_transport_via_services(self, request_id, operation, subject, body, proof)?
        {
            return Ok(response);
        }
        let body = body
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| FscpTransportFailure::Protocol)?
            .map(|text| text.try_into().map_err(|_| FscpTransportFailure::Protocol))
            .transpose()?;
        let subject = subject
            .map(|owner| owner.try_into().map_err(|_| FscpTransportFailure::Protocol))
            .transpose()?;
        let transport_id = {
            let mut state = self.lock();
            let transport_id = state.next_id;
            state.next_id = state.next_id.saturating_add(1);
            state.entries.insert(transport_id, PendingEntry::Waiting);
            transport_id
        };
        let request = BridgeTransportRequestDto {
            body,
            device_proof: proof.map(|proof| proof.header_value.clone()),
            method: proof.map(|proof| proof.method.clone()),
            operation: bridge_operation(operation),
            path_and_query: proof.map(|proof| proof.path_and_query.clone()),
            subject,
            transport_id,
        };
        let payload =
            serde_json::to_string(&request).map_err(|_| FscpTransportFailure::Protocol)?;
        if !emit_blocking(event_kind::TRANSPORT_REQUEST, &payload) {
            self.lock().entries.remove(&transport_id);
            return Err(FscpTransportFailure::Timeout);
        }
        let deadline = Instant::now() + Duration::from_millis(FFI_TRANSPORT_TIMEOUT_MS);
        let mut state = self.lock();
        loop {
            if state.cancelled.contains(&request_id) {
                state.entries.remove(&transport_id);
                return Err(FscpTransportFailure::Timeout);
            }
            let answered = match state.entries.get(&transport_id) {
                Some(PendingEntry::Answered(response)) => Some(response.clone()),
                Some(PendingEntry::Waiting) => None,
                None => return Err(FscpTransportFailure::Protocol),
            };
            if let Some(response) = answered {
                state.entries.remove(&transport_id);
                return map_response(response);
            }
            if Instant::now() >= deadline {
                state.entries.remove(&transport_id);
                return Err(FscpTransportFailure::Timeout);
            }
            let (guard, _) = self
                .ready
                .wait_timeout(state, Duration::from_millis(200))
                .unwrap_or_else(PoisonError::into_inner);
            state = guard;
        }
    }
}

/// Exact relative request built for one host-call transport operation.
#[derive(Debug, Clone, PartialEq, Eq)]
struct HostTransportRoute {
    method: String,
    path_and_query: String,
    device_proof: Option<String>,
}

const EPOCH_CHECK_PATH: &str = "/api/fscp/epoch-check";
const EPOCH_CHECK_FALLBACK_PATH: &str = "/fscp/epoch-check";

fn encode_path_segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Map the closed operation table to its relative route; a supplied proof is honored verbatim.
fn host_transport_route(
    operation: FscpTransportOperation,
    subject: Option<&str>,
    proof: Option<&HostRequestProof>,
) -> Result<HostTransportRoute, FscpTransportFailure> {
    if let Some(proof) = proof {
        return Ok(HostTransportRoute {
            method: proof.method.clone(),
            path_and_query: proof.path_and_query.clone(),
            device_proof: Some(proof.header_value.clone()),
        });
    }
    let (method, path_and_query) = match operation {
        FscpTransportOperation::E2eState => ("GET", "/api/messaging/e2e/state".to_owned()),
        FscpTransportOperation::KeyBackupGet => ("GET", "/api/messaging/e2e/key-backup".to_owned()),
        // Production CDN answers 405 for PUT on API routes; the server accepts POST for both.
        FscpTransportOperation::KeyBackupPut => {
            ("POST", "/api/messaging/e2e/key-backup".to_owned())
        }
        FscpTransportOperation::AgreementKeyPut => {
            ("POST", "/api/auth/me/e2e-public-key".to_owned())
        }
        FscpTransportOperation::UserAgreementKey => {
            let subject = subject
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or(FscpTransportFailure::Protocol)?;
            (
                "GET",
                format!(
                    "/api/auth/users/{}/e2e-public-key",
                    encode_path_segment(subject)
                ),
            )
        }
        FscpTransportOperation::EpochCheck => ("POST", EPOCH_CHECK_PATH.to_owned()),
        FscpTransportOperation::EpochsPost => ("POST", "/api/messaging/e2e/epochs".to_owned()),
    };
    Ok(HostTransportRoute {
        method: method.to_owned(),
        path_and_query,
        device_proof: None,
    })
}

fn host_call_failure(error: HostCallError) -> FscpTransportFailure {
    match error {
        HostCallError::Unavailable => FscpTransportFailure::Protocol,
        HostCallError::Network => FscpTransportFailure::Network,
        HostCallError::Timeout => FscpTransportFailure::Timeout,
        HostCallError::Protocol => FscpTransportFailure::Protocol,
    }
}

/// Perform one transport operation through the installed host-call boundary.
///
/// `Ok(None)` means the host has no HTTP executor, so the caller keeps the event seam.
fn host_transport_via_services(
    pending: &PendingTransports,
    request_id: u64,
    operation: FscpTransportOperation,
    subject: Option<&str>,
    body: Option<&serde_json::Value>,
    proof: Option<&HostRequestProof>,
) -> Result<Option<FscpTransportResponse>, FscpTransportFailure> {
    if pending.is_cancelled(request_id) {
        return Err(FscpTransportFailure::Timeout);
    }
    let route = host_transport_route(operation, subject, proof)?;
    let body = body
        .map(serde_json::to_string)
        .transpose()
        .map_err(|_| FscpTransportFailure::Protocol)?;
    let extra_headers: Vec<(&str, &str)> = route
        .device_proof
        .as_deref()
        .map(|value| vec![("X-Flora-Device-Proof", value)])
        .unwrap_or_default();
    let call = |path_and_query: &str, body: Option<String>| {
        api_proxy::host_http_call(
            request_id,
            &route.method,
            path_and_query,
            body,
            &extra_headers,
        )
    };
    let mut response = match call(&route.path_and_query, body.clone()) {
        Ok(response) => response,
        Err(HostCallError::Unavailable) => return Ok(None),
        Err(error) => return Err(host_call_failure(error)),
    };
    // The raw flora-api debug origin mounts the epoch check without the shell prefix.
    if response.status == 404
        && operation == FscpTransportOperation::EpochCheck
        && proof.is_none()
        && route.path_and_query == EPOCH_CHECK_PATH
    {
        response = match call(EPOCH_CHECK_FALLBACK_PATH, body) {
            Ok(response) => response,
            Err(HostCallError::Unavailable) => return Ok(None),
            Err(error) => return Err(host_call_failure(error)),
        };
    }
    if pending.is_cancelled(request_id) {
        return Err(FscpTransportFailure::Timeout);
    }
    Ok(Some(FscpTransportResponse {
        status: response.status,
        body: response.body,
    }))
}

fn map_response(
    response: BridgeTransportResponseDto,
) -> Result<FscpTransportResponse, FscpTransportFailure> {
    match response.outcome {
        BridgeTransportOutcome::Ok => {
            let Some(status) = response.status else {
                return Err(FscpTransportFailure::Protocol);
            };
            Ok(FscpTransportResponse {
                status,
                body: response.body.map(String::from),
            })
        }
        BridgeTransportOutcome::Network => Err(FscpTransportFailure::Network),
        BridgeTransportOutcome::Timeout => Err(FscpTransportFailure::Timeout),
        BridgeTransportOutcome::Protocol => Err(FscpTransportFailure::Protocol),
    }
}

fn bridge_operation(operation: FscpTransportOperation) -> BridgeTransportOperation {
    match operation {
        FscpTransportOperation::E2eState => BridgeTransportOperation::E2eState,
        FscpTransportOperation::KeyBackupGet => BridgeTransportOperation::KeyBackupGet,
        FscpTransportOperation::KeyBackupPut => BridgeTransportOperation::KeyBackupPut,
        FscpTransportOperation::AgreementKeyPut => BridgeTransportOperation::AgreementKeyPut,
        FscpTransportOperation::UserAgreementKey => BridgeTransportOperation::UserAgreementKey,
        FscpTransportOperation::EpochCheck => BridgeTransportOperation::EpochCheck,
        FscpTransportOperation::EpochsPost => BridgeTransportOperation::PostEpochs,
    }
}

/// A [`HostTransport`] over this process's pending-transport table.
///
/// FCS-2 jobs that run on the single worker call it directly: the worker thread's
/// `CURRENT_REQUEST` names the in-flight command, so cancellation and the 30 s deadline apply
/// exactly as they do for the v1 facade. API pool threads never use this seam.
#[cfg(feature = "fcs2")]
pub(crate) fn ffi_transport() -> impl HostTransport {
    FfiTransport {
        pending: Arc::clone(&engine().pending),
    }
}

/// The [`HostTransport`] the facade drives: emit a request event, wait for the host answer.
struct FfiTransport {
    pending: Arc<PendingTransports>,
}

impl HostTransport for FfiTransport {
    async fn request(
        &self,
        operation: FscpTransportOperation,
        subject: Option<&str>,
        body: Option<&serde_json::Value>,
    ) -> Result<FscpTransportResponse, FscpTransportFailure> {
        self.pending.call(operation, subject, body, None)
    }

    async fn request_with_proof(
        &self,
        operation: FscpTransportOperation,
        subject: Option<&str>,
        body: Option<&serde_json::Value>,
        proof: Option<&HostRequestProof>,
    ) -> Result<FscpTransportResponse, FscpTransportFailure> {
        self.pending.call(operation, subject, body, proof)
    }
}

/// A waker that unparks the worker thread.
///
/// The composed futures never yield in practice — every side effect either completes or blocks
/// inside `poll` — but a correct waker keeps the loop honest if a future starts returning
/// `Pending`.
struct ThreadWaker(Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => return output,
            Poll::Pending => thread::park(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::{FFI_FSCP_ERROR, FFI_FSCP_IDENTITY_REBIND, FFI_HOST_ERROR};

    #[test]
    fn an_api_job_never_touches_the_worker_request_slot() {
        crate::tests::scoped(|| {
            CURRENT_REQUEST.with(|current| current.set(Some(4242)));
            let request: flora_client_bridge_contracts::BridgeApiRequestDto =
                serde_json::from_value(serde_json::json!({
                    "requestId": 7,
                    "method": "GET",
                    "pathAndQuery": "/api/auth/me",
                    "body": null
                }))
                .expect("api request DTO");
            let outcome =
                crate::api_proxy::run_api_job(7, crate::api_proxy::ApiJob::Request(request));
            let observed = CURRENT_REQUEST.with(Cell::get);
            CURRENT_REQUEST.with(|current| current.set(None));
            assert_eq!(
                observed,
                Some(4242),
                "run_api_job must not read or write CURRENT_REQUEST"
            );
            assert!(matches!(
                outcome,
                JobOutcome::FailedCode { code, .. } if code == FFI_HOST_ERROR
            ));
        });
    }

    #[test]
    fn a_failed_code_outcome_is_rejected_with_its_code_and_no_result_event() {
        let completion = build_completion(
            7,
            JobOutcome::FailedCode {
                code: FFI_FSCP_IDENTITY_REBIND,
                detail: "fscp.v2.receiveDm: identity rebind".to_owned(),
            },
        );
        assert!(
            completion_events(&completion).is_empty(),
            "a coded failure must not emit a typed result event"
        );

        let dto = result_dto(7, &completion);
        assert_eq!(dto.request_id, 7);
        assert_eq!(dto.status, BridgeCommandStatus::Rejected);
        assert_eq!(dto.error_code, Some(FFI_FSCP_IDENTITY_REBIND));
        assert!(
            dto.error
                .as_ref()
                .is_some_and(|error| error.contains("identity rebind")),
            "{dto:?}"
        );
    }

    #[test]
    fn the_operation_table_maps_to_relative_routes() {
        let route =
            |operation, subject| host_transport_route(operation, subject, None).expect("route");
        let state = route(FscpTransportOperation::E2eState, None);
        assert_eq!(state.method, "GET");
        assert_eq!(state.path_and_query, "/api/messaging/e2e/state");
        assert!(state.device_proof.is_none());

        let backup_get = route(FscpTransportOperation::KeyBackupGet, None);
        assert_eq!(backup_get.method, "GET");
        assert_eq!(backup_get.path_and_query, "/api/messaging/e2e/key-backup");

        let backup_put = route(FscpTransportOperation::KeyBackupPut, None);
        assert_eq!(backup_put.method, "POST");
        assert_eq!(backup_put.path_and_query, "/api/messaging/e2e/key-backup");

        let agreement = route(FscpTransportOperation::AgreementKeyPut, None);
        assert_eq!(agreement.method, "POST");
        assert_eq!(agreement.path_and_query, "/api/auth/me/e2e-public-key");

        let user = route(FscpTransportOperation::UserAgreementKey, Some("user-1"));
        assert_eq!(user.method, "GET");
        assert_eq!(user.path_and_query, "/api/auth/users/user-1/e2e-public-key");
        assert_eq!(
            host_transport_route(FscpTransportOperation::UserAgreementKey, None, None).unwrap_err(),
            FscpTransportFailure::Protocol
        );
        let escaped = route(FscpTransportOperation::UserAgreementKey, Some("../me"));
        assert_eq!(
            escaped.path_and_query,
            "/api/auth/users/..%2Fme/e2e-public-key"
        );

        let epoch = route(FscpTransportOperation::EpochCheck, None);
        assert_eq!(epoch.method, "POST");
        assert_eq!(epoch.path_and_query, "/api/fscp/epoch-check");

        let epochs = route(FscpTransportOperation::EpochsPost, None);
        assert_eq!(epochs.method, "POST");
        assert_eq!(epochs.path_and_query, "/api/messaging/e2e/epochs");
    }

    #[test]
    fn a_supplied_device_proof_is_used_verbatim() {
        let proof = HostRequestProof {
            method: "POST".to_owned(),
            path_and_query: "/api/messaging/e2e/epochs".to_owned(),
            header_value: r#"{"deviceUuid":"d"}"#.to_owned(),
        };
        let route = host_transport_route(FscpTransportOperation::EpochsPost, None, Some(&proof))
            .expect("route");
        assert_eq!(route.method, "POST");
        assert_eq!(route.path_and_query, "/api/messaging/e2e/epochs");
        assert_eq!(route.device_proof.as_deref(), Some(r#"{"deviceUuid":"d"}"#));
    }

    #[test]
    fn a_plain_failure_stays_on_the_generic_fscp_error_code() {
        let completion = build_completion(
            8,
            JobOutcome::Failed("fscp.v2.receiveDm: bad envelope".to_owned()),
        );
        assert!(completion_events(&completion).is_empty());

        let dto = result_dto(8, &completion);
        assert_eq!(dto.status, BridgeCommandStatus::Rejected);
        assert_eq!(dto.error_code, Some(FFI_FSCP_ERROR));
    }
}
