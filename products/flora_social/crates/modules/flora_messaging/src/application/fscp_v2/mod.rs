//! FCS-2 server path (`fscp_v2.md` §3–§10; feature `fcs2`).
//!
//! v2-поверхность живёт только под build-time feature `fcs2`: default-профиль
//! сохраняет v1 send/read/backup/epoch/devices без изменений (D15 activation
//! позже). Слой держит серверное состояние (registry, lease, replay, epochs,
//! backup watermark, approvals, D2D transport), не расшифровывает payload и не
//! содержит второй реализации wire-валидатора — структурные и крипто-проверки
//! приходят из `fscp_core::v2`.
//!
//! `FCS2-3a-2a` — send + single-OPK lease. `FCS2-3a-2b` — backup/recovery GET/PUT,
//! `POST epochs` (bootstrap/init/rotation + step-up gate), `unlock-complete`,
//! `PUT .../bundle` + approve v2, D2D recovery v2.

pub mod backup;
pub mod d2d;
pub mod devices;
pub mod epochs;
pub mod error;
pub mod lease;
pub mod media;
pub mod proof;
pub mod recovery_gate;
pub mod registry;
pub mod send;
pub mod step_up;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::auto_approve_route_store;
#[cfg(test)]
pub(crate) use tests::lifecycle_tests::{ProofTestFixture, empty_test_store};
pub mod types;
pub mod unlock;
#[cfg(test)]
mod vector_tests;

pub use backup::FscpV2BackupService;
pub use d2d::FscpV2D2dService;
pub use devices::{DEVICE_APPROVE_DOMAIN_V2, DeviceApprovalV2ResponseDto, FscpV2DeviceService};
pub use epochs::{EPOCHS_V2_IDEMPOTENCY_SCOPE, FscpV2EpochService};
pub use error::{
    FscpV2LeaseReject, FscpV2LifecycleReject, FscpV2SendReject, reject_from_backup,
    reject_from_envelope,
};
pub use lease::PreKeyLeaseService;
pub use media::{MediaV2Reject, MediaV2Upload, MediaV2Validated, validate_media_stream_v2};
pub use proof::{DeviceProofReject, FscpV2DeviceProofService, VerifiedV2Device};
pub use recovery_gate::RecoverySessionGate;
pub use send::{FSCP_V2_FRESHNESS_SECONDS, FscpV2Accepted, FscpV2SendService};
pub use step_up::StepUpGate;
pub use types::{
    FscpV2AccountState, FscpV2DeviceRecord, FscpV2EpochIdentity, FscpV2EpochIdentityWrite,
    FscpV2EpochRecord, FscpV2EpochWrite, FscpV2Idempotency, FscpV2Store,
};
pub use unlock::{FscpV2UnlockService, UNLOCK_V2_IDEMPOTENCY_SCOPE};
