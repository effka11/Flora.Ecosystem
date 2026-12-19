//! `flora-client-native` — native adapters of the functional product Flora.Client.
//!
//! Owner: `Flora.Client`. Role and dependency rule: `next_architecture.md` §8.1; crate rules:
//! `architecture.md` §2.3; mobile security: `documents/security/ffi_abi.md`,
//! `documents/security/token_lifecycle.md`.
//!
//! This crate is the native compositor the FFI consumes: it re-exports the core surface the
//! native host is allowed to see (session controller, ports, token seam), composes the FSCP
//! orchestration over native adapters ([`NativeFscpFacade`]), and supplies the platform adapters
//! the core requires — a wall clock, an OS randomness source for jitter, a fail-closed CSPRNG for
//! key material — plus a telemetry sink. The host transport seam ([`HostTransport`]) is the one
//! I/O port the FFI host implements over HTTP. Kernel adapters (`economy`, `personhood`, `frc`)
//! are feature-gated modules and are deliberately absent from the base build. The `fcs2` feature
//! adds the process-local FCS-2 storage seam ([`NativeV2Stores`]) the v2 orchestration pulls its
//! replay/outbox/device side effects through.
//!
//! ## Boundaries
//!
//! - **No network client here.** [`HostTransport`] is a port, not an implementation: the FFI host
//!   owns URLs, credentials and timeouts (`ffi_abi.md` §2.1).
//! - **No secrets in the UI path.** [`MemoryTokenStore`] keeps the pair in process memory only;
//!   the OS keystore adapter is host glue and lands with W9a (`ffi_abi.md` §6).
//! - **Only `flora-client` and the FSCP orchestration internally.** No Social, no apps
//!   (`architecture.md` §2.3); the FSCP facade is composed here, not in the FFI crate.

mod clock;
mod fscp;
#[cfg(feature = "fcs2")]
mod fscp_v2;
#[cfg(feature = "fcs2")]
mod fscp_v2_backup;
#[cfg(feature = "fcs2")]
mod fscp_v2_bootstrap;
mod rng;
mod telemetry;
mod token_store;
mod transport;

pub use clock::NativeClock;
pub use fscp::{
    NativeFscpFacade, NativeOwnerGate, NativeProfileStore, NativeProfileStoreError,
    NativeProfileSummary, NativeSleeper,
};
#[cfg(feature = "fcs2")]
pub use fscp_v2::{
    NativeV2D2dApplySummary, NativeV2D2dError, NativeV2D2dPreparedTarget,
    NativeV2D2dRecoveryEnvelope, NativeV2D2dSendRequest, NativeV2D2dTargetRequest,
    NativeV2DeviceApproval, NativeV2DeviceBundles, NativeV2DeviceRef, NativeV2DeviceRequestProof,
    NativeV2Handshake, NativeV2InboundSessionRequest, NativeV2ReceiveDmRequest,
    NativeV2ReceiveDmV2, NativeV2SafetyIdentity, NativeV2SafetyNumberError,
    NativeV2SendAttemptOutcome, NativeV2SendDmRequest, NativeV2SendRecipient,
    NativeV2SendRetryAction, NativeV2SendRetryDecision, NativeV2SenderDeviceStatus,
    NativeV2SessionError, NativeV2SignDeviceApproval, NativeV2StoreError, NativeV2Stores,
    prepare_d2d_target_v2_native, safety_number_v2_hex,
};
#[cfg(feature = "fcs2")]
pub use fscp_v2_backup::{
    NativeV2BackupError, NativeV2BackupRefusal, NativeV2BackupRestoreOutcome,
    NativeV2BackupRotateOutcome, restore_key_backup_v2_native,
    rotate_key_backup_passphrase_v2_native,
};
#[cfg(feature = "fcs2")]
pub use fscp_v2_bootstrap::{
    EpochRotationRejectV2, FscpV2BootstrapAccountStateV2, NativeV2BootstrapError,
    NativeV2BootstrapOutcome, NativeV2BootstrapRequest, bootstrap_epoch_v2_native,
};
// The §3.3 one-time pre-key cap the bridge runtime validates before a bootstrap is enqueued.
#[cfg(feature = "fcs2")]
pub use flora_client_fscp::v2_bootstrap::FSCP_V2_MAX_ONE_TIME_PREKEYS;
// The FCS-2 values the FFI names when it validates a bridge payload and builds a result event:
// the material spec, the replay verdict, the kernel handshake block and the two base64url
// helpers. Types stay owned by `flora-client-fscp`; this is a re-export, not a new contract.
#[cfg(feature = "fcs2")]
pub use flora_client_fscp::v2::FscpV2StoredDeviceStatus;
#[cfg(feature = "fcs2")]
pub use flora_client_fscp::v2::{
    AccountIdentityPublicV2, FscpV2ReceiveOutcomeV2, HandshakeInputV2, IdentityBindingVerdictV2,
    decode_base64url_strict_v2, encode_base64url_v2,
};
#[cfg(feature = "fcs2")]
pub use flora_client_fscp::v2_material::FscpV2DeviceMaterialSpecV2;
pub use rng::{NativeCryptoRng, NativeRng};
pub use telemetry::{NativeTelemetry, NativeTelemetryCounters};
pub use token_store::MemoryTokenStore;
pub use transport::{
    FscpTransportFailure, FscpTransportOperation, FscpTransportResponse, HostRequestProof,
    HostTransport, NativeE2eApi,
};

// The FSCP outcome vocabulary the FFI host surface reports (bridge DTOs are built from these
// strings). Types stay owned by `flora-client-fscp`; this is a re-export, not a new contract.
pub use flora_client_fscp::{
    FscpBackupSkipReason, FscpBootstrapResult, FscpBootstrapStatus, FscpClientEpoch,
    FscpEpochOutcome, FscpPendingOperation, FscpResolveOptions, FscpSyncOnLoginOptions,
    FscpSyncOnLoginResult, FscpTransportFailureClass, normalize_owner,
};

// The core surface the FFI is allowed to reach through this crate (no direct `flora-client`
// dependency exists in `flora-client-ffi`, `tools/architecture.toml` adjacency).
pub use flora_client::{
    BearerSessionTransport, Clock, DisconnectReason, RefreshRefusal, RefreshResult, Rng,
    SessionController, SessionMeta, SessionState, SessionTokens, SessionTransport, Telemetry,
    TelemetryEvent, TokenStore, TokenStoreError, TransportError, TransportFailureClass,
};
