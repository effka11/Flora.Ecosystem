//! sqlx-доступ к таблицам Messaging (`user_messages`, …).

mod assets;
#[cfg(feature = "fcs2")]
mod auto_approve_consents;
mod chat_list;
mod e2e;
mod e2e_d2d_recovery;
mod e2e_epochs;
mod e2e_tokens;
pub(crate) mod franking;
mod fscp_epoch_watermarks;
#[cfg(feature = "fcs2")]
mod fscp_v2;
#[cfg(feature = "fcs2")]
mod fscp_v2_organizer;
#[cfg(feature = "fcs2")]
mod fscp_v2_preview;
mod groups;
mod repo;

pub use assets::*;
#[cfg(feature = "fcs2")]
pub use auto_approve_consents::{AUTO_APPROVE_CONSENT_TTL_SECONDS, AutoApproveConsents};
pub use chat_list::ChatListRepo;
pub use e2e::*;
pub use e2e_d2d_recovery::*;
pub use e2e_epochs::*;
pub use e2e_tokens::{DeviceApprovalClaims, E2eProofTokens};
pub use franking::{FrankingRepo, InsertFrankReceipt, StoredFrankReceipt};
pub use fscp_epoch_watermarks::{FscpEpochWatermarkError, advance_watermark_tx, load_watermark};
#[cfg(feature = "fcs2")]
pub use fscp_v2::{FscpV2PgStore, FscpV2TrustedDeviceVerifier};
#[cfg(feature = "fcs2")]
pub use fscp_v2_organizer::FscpV2OrganizerDeviceRegistry;
#[cfg(feature = "fcs2")]
pub use fscp_v2_preview::{FscpV2MessageWireDigestPort, FscpV2PreviewKeyRegistry};
pub use groups::{GroupRepo, InsertMessageOutcome};
pub use repo::MessagingRepo;
