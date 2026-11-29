//! Application: диалоги, unread, assets, E2E state (срез ServeNative).

mod assets;
mod chat_list;
mod conversations;
mod cursor;
mod e2e;
mod e2e_epochs;
mod franking;
mod fscp_epoch_check;
#[cfg(feature = "fcs2")]
pub mod fscp_v2;
mod groups;
mod media_signing;
#[cfg(test)]
pub(crate) mod test_ports;

#[cfg(feature = "fcs2")]
pub(crate) use assets::empty_media_message;
pub use assets::{AssetBlob, AssetError, AssetService};
pub use chat_list::{ChatListError, ChatListService};
pub use conversations::{
    ConversationListItemWithBlockDto, ConversationService, ConversationsPageWithBlocksDto,
    SendMessageError,
};
pub use cursor::{decode_cursor, encode_cursor};
pub use e2e::{
    E2eKeyBackupService, GetE2ePublicKeyError, PutKeyBackupError, PutRecoveryBackupError,
    SetE2ePublicKeyError,
};
pub use e2e_epochs::{
    AddPendingDeviceError, ApproveDeviceError, CreateEpochError, E2eEpochService,
    MigrateLegacyDeviceError, RecoverKeyError, RevokeDeviceError, UnlockChallengeError,
    UnlockCompleteError,
};
pub use franking::{
    FrankingError, FrankingService, FrankingSigner, MAX_ACCOUNT_BLOCK_DAYS, MIN_ACCOUNT_BLOCK_DAYS,
    SIGNING_UNAVAILABLE_CODE, TaggedIngest, parse_franking_seed, parse_reviewer_uuids,
    signing_unavailable_body, tagged_ingest_action,
};
pub use fscp_epoch_check::{FscpEpochCheckError, FscpEpochCheckService};
#[cfg(feature = "fcs2")]
pub use fscp_v2::{
    FscpV2BackupService, FscpV2D2dService, FscpV2DeviceService, FscpV2EpochService,
    FscpV2LeaseReject, FscpV2LifecycleReject, FscpV2SendReject, FscpV2SendService,
    FscpV2UnlockService, MediaV2Reject, MediaV2Upload, MediaV2Validated, PreKeyLeaseService,
    StepUpGate, validate_media_stream_v2,
};
pub use groups::{GroupDetailWithBlocksDto, GroupMemberWithBlockDto, GroupSendError, GroupService};
pub use media_signing::{MessagingMediaSigning, MessagingMediaSigningRepository};
