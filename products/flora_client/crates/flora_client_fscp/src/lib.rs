//! `flora-client-fscp` — the FSCP transport/orchestration surface of the functional product
//! Flora.Client.
//!
//! Owner: `Flora.Client`. Placement, role and dependency rule: `next_architecture.md` §8.1.
//!
//! # Role
//!
//! This crate is the transport half of `products/fscp/ts/src/resilience.ts` and the bootstrap/sync
//! orchestration (`bootstrap.ts`, `sync_on_login.ts`, `keys.ts`) that the I/O-free kernel
//! `fscp-client` deliberately leaves out. Landed so far: the resilience layer
//! (`with_fscp_retry`, `FscpDeadline`, `classify_transport_failure`), the ports the orchestration
//! pulls its side effects through, local-material storage
//! ([`load_fscp_local_material`] / [`persist_fscp_local_material`] /
//! [`clear_fscp_material_for_user`]), the key-backup bootstrap helpers
//! ([`bootstrap_plaintext_from_local_material`] /
//! [`restore_local_material_from_backup_plaintext`]) and the bootstrap orchestration
//! ([`publish_agreement_public_key`] / [`sync_fscp_device_uuid`] /
//! [`restore_from_password_backup`] / [`finalize_with_server_pubkey`] /
//! [`finalize_restored_material`] / [`publish_local_key_confirmed`] /
//! [`retry_pending_fscp_operation`] / [`restore_failure_result`]), the device-side resolve
//! ([`resolve_fscp_material_on_device`] with its ports, options, typed read views and
//! [`OwnerSerializer`] gate), and the login-sync surface: the server backup
//! ([`ensure_key_backup_on_server`] with its ports, options and skip vocabulary) and the orchestrator
//! [`sync_fscp_on_login`] with [`FscpSyncPorts`] / [`FscpSyncOnLoginOptions`] /
//! [`FscpSyncOnLoginResult`]), the epoch check ([`check_fscp_epoch`]), and the device enrollment
//!   kernel ([`ensure_registered_device`] / [`register_pending_device`] / [`list_devices`] /
//!   [`approve_pending_device`] / [`convert_legacy_device_identity`] over [`FscpDeviceApi`], and the
//!   device recovery slice
//!   ([`deliver_recovery_envelope`] / [`open_recovered_material`] /
//!   [`build_unlock_complete_payload`] / [`complete_unlock_recovery`] over [`FscpRecoveryApi`]).
//!   The `fcs2` feature adds the FCS-2 delivery surface ([`v2`]): pending/active
//!   device identity, pre-key lease verification, and the persisted replay and
//!   outbox ports with their orchestration (`FCS2-3b-1`), and the backup /
//!   recovery orchestration ([`v2_backup`]): the §10.3 routes, the sealed
//!   revision pin/watermark and the D44/D62/D66 merge-prune-write flow
//!   (`FCS2-3b-2`), and the approve/D2D recovery orchestration ([`v2_d2d`]): the
//!   device-registry and `recover-key` ports, the two-phase source flow with the
//!   user-confirmed target fingerprint, the sealed envelope store and the
//!   one-transaction apply (`FCS2-3b-3`).
//!
//! # Boundaries
//!
//! - **No I/O.** No network, no filesystem, no `std::time::now`, no ambient RNG, no globals and no
//!   `cfg(target_arch)`. Every side effect is pulled through a port: time from `Clock`, randomness
//!   from `Rng`, timers from [`Sleeper`], the server from [`E2eApi`], profile storage from
//!   [`KeyStorage`], exclusivity from [`OwnerSerializer`] and reporting from `Telemetry`.
//! - **Async without a runtime.** Trait methods that await are declared `-> impl Future` (RPITIT),
//!   the retry driver and the store functions are `async fn`, and there is no `tokio`/`futures`
//!   dependency, so tests drive the code synchronously with a hand-written executor.
//! - **One taxonomy.** Failure classes are `fscp_client::FscpTransportFailureClass` and
//!   `fscp_client::FscpBackupErrorKind`; transport failures reuse `flora_client::TransportError`;
//!   material decoding reuses `fscp_client::FscpLocalMaterialError`. No parallel taxonomy is
//!   introduced.
//! - **No state ownership.** This crate only reads the `fscp.profile` state-kind mapping
//!   ([`FSCP_PROFILE_STATE_KIND`]); persistence stays with the host adapter behind [`KeyStorage`],
//!   and the writer of `fscp.*` state remains `flora-client-fscp-state`.

mod bootstrap;
mod devices;
mod epoch;
mod key_backup_bootstrap;
mod keys;
mod port;
mod recovery;
mod resilience;
mod resolve;
mod sync;
#[cfg(feature = "fcs2")]
pub mod v2;
#[cfg(feature = "fcs2")]
pub mod v2_backup;
#[cfg(feature = "fcs2")]
pub mod v2_bootstrap;
#[cfg(feature = "fcs2")]
pub mod v2_d2d;
#[cfg(feature = "fcs2")]
pub mod v2_material;
#[cfg(feature = "fcs2")]
pub mod v2_rotation;

pub use bootstrap::{
    FscpBootstrapError, FscpPublishFailure, FscpPublishOutcome, FscpServerBundle, FscpSyncError,
    finalize_restored_material, finalize_with_server_pubkey, publish_agreement_public_key,
    publish_local_key_confirmed, restore_failure_result, restore_from_password_backup,
    retry_pending_fscp_operation, sync_fscp_device_uuid,
};
pub use devices::{
    FscpDeviceApi, FscpDeviceApproval, FscpDeviceConversion, FscpDeviceEnrollment, FscpDeviceEntry,
    FscpDeviceError, FscpDeviceStatus, FscpEnrollmentState, FscpPendingDevice,
    approve_pending_device, convert_legacy_device_identity, device_signing_public_key_base64_url,
    ensure_registered_device, list_devices, parse_device_entries, register_pending_device,
};
pub use epoch::{FscpClientEpoch, FscpEpochError, FscpEpochOutcome, check_fscp_epoch};
pub use key_backup_bootstrap::{
    ConversationKeyBackup, FscpKeyBackupBootstrapError, KeyBackupPlaintext, KeyEpochBackupEntry,
    KeyEpochStatus, bootstrap_plaintext_from_local_material,
    restore_local_material_from_backup_plaintext,
};
pub use keys::{
    FscpDeviceKeys, FscpKeyMaterialError, FscpLocalMaterial, FscpLocalMaterialError,
    FscpProfileRecord, agreement_public_key_base64_url, clear_fscp_material_for_user,
    derive_agreement_public_key_bytes, device_agreement_public_key_base64_url,
    load_fscp_local_material, local_material_self_check, normalize_owner,
    persist_fscp_local_material,
};
pub use port::{E2eApi, FSCP_PROFILE_STATE_KIND, KeyStorage, OwnerSerializer, Sleeper};
pub use recovery::{
    BuildUnlockCompleteParams, DeliverRecoveryParams, FscpPendingEnrollment, FscpRecoveredEpoch,
    FscpRecoveredMaterial, FscpRecoveryApi, FscpRecoveryCompleted, FscpRecoveryDelivery,
    FscpRecoveryEnvelopeResponse, FscpRecoveryError, FscpUnlockChallenge, FscpUnlockProof,
    FscpUnlockRecoveryOptions, OpenRecoveredMaterialParams, UNLOCK_COMPLETE_CANONICAL_DOMAIN,
    UnlockCompleteCanonical, adopt_recovered_material, begin_pending_enrollment,
    build_unlock_complete_canonical, build_unlock_complete_payload, complete_pending_recovery,
    complete_unlock_recovery, create_pending_device_material, deliver_recovery_envelope,
    open_recovered_material, parse_recovery_envelope_response, parse_unlock_challenge,
    pending_enrollment_state, primary_key_epoch_id_from_backup,
    recovery_payload_from_local_material,
};
pub use resilience::{
    FSCP_RESOLVE_DEADLINE_MS, FSCP_RETRY_ATTEMPTS, FSCP_RETRY_DELAYS_MS, FscpDeadline,
    FscpOperationError, FscpRetryContext, FscpRetryOptions, RetryAttemptObserver,
    classify_transport_failure, create_fscp_deadline, with_fscp_retry,
};
pub use resolve::{
    FscpE2eState, FscpKnownBackup, FscpReadSnapshot, FscpResolveOptions, FscpResolveOutcome,
    FscpResolvePorts, resolve_fscp_material_on_device,
};
pub use sync::{
    FscpBackupSkipReason, FscpEnsureError, FscpEnsureOptions, FscpEnsureOutcome, FscpEnsurePorts,
    FscpSyncOnLoginOptions, FscpSyncOnLoginResult, FscpSyncPorts, ensure_key_backup_on_server,
    sync_fscp_on_login,
};

// Reused unchanged from `flora-client` (`next_architecture.md` §8.1): the core defines these
// ports and this crate pulls its side effects through them, so it re-exports rather than redefines.
pub use flora_client::{Clock, Rng, Telemetry, TransportError};

// Reused unchanged from the kernel (`fscp-client::bootstrap_policy`): the bootstrap result
// vocabulary is the kernel's, so the orchestration returns it rather than a parallel shape.
pub use fscp_client::{
    FscpBootstrapResult, FscpBootstrapStatus, FscpPendingOperation, FscpTransportFailureClass,
};
// The legacy bootstrap epoch is the epoch of a v1 account: the shell device's signing key is the
// epoch identity key, and the registry migration names that same epoch.
pub use fscp_crypto::BOOTSTRAP_KEY_EPOCH_ID;
