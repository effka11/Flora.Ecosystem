//! Стабильные серверные коды FCS-2 (`fscp_v2.md` §16 + revision 10/11 коды D45).
//!
//! Значения — точные строки §16; клиент их не парсит. HTTP-статус — часть §16,
//! вынесен рядом, чтобы серверный слой (`FCS2-3a-2`) не дублировал таблицу.
//! Вне списка: v1 коды (`messaging.e2e.unlock_complete.*`, `recover_key_signature_invalid`,
//! `key_backup.account_locked`) остаются как есть и здесь не переописываются.

use std::fmt;

/// Серверный код ошибки FCS-2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FscpV2ErrorCode {
    WireUnsupportedSuite,
    WireRecipientsLimitExceeded,
    WireEnvelopeTooLarge,
    WireMalformedEnvelope,
    WireMessageUuidConflict,
    WireRecipientsIncomplete,
    WirePreKeyLeaseExpired,
    DevicesPreKeyLeaseRequestInvalid,
    DevicesPendingLimitExceeded,
    DevicesBundleRevisionConflict,
    DevicesRecoverKeyEnvelopeInvalid,
    DevicesRecoverKeyEnvelopeTooLarge,
    DevicesRecoverKeySubsetConflict,
    EpochsStepUpRequired,
    EpochsNotAllowedInCurrentAccountState,
    KeyBackupUnsupportedVersion,
    KeyBackupKdfNotAllowed,
    KeyBackupRevisionBelowWatermark,
    KeyBackupRevisionConflict,
    KeyBackupEpochMismatch,
    KeyBackupIdentityConflict,
    KeyBackupMergeConflict,
    KeyBackupManifestMismatch,
    KeyBackupTooLarge,
    RecoveryBackupUnsupportedVersion,
    RecoveryBackupKdfNotAllowed,
    RecoveryBackupRevisionBelowWatermark,
    RecoveryBackupRevisionConflict,
    RecoveryBackupEpochMismatch,
    RecoveryBackupNotFound,
}

impl FscpV2ErrorCode {
    /// Полный набор §16 + D45; порядок — как в спецификации.
    pub const ALL: [Self; 30] = [
        Self::WireUnsupportedSuite,
        Self::WireRecipientsLimitExceeded,
        Self::WireEnvelopeTooLarge,
        Self::WireMalformedEnvelope,
        Self::WireMessageUuidConflict,
        Self::WireRecipientsIncomplete,
        Self::WirePreKeyLeaseExpired,
        Self::DevicesPreKeyLeaseRequestInvalid,
        Self::DevicesPendingLimitExceeded,
        Self::DevicesBundleRevisionConflict,
        Self::DevicesRecoverKeyEnvelopeInvalid,
        Self::DevicesRecoverKeyEnvelopeTooLarge,
        Self::DevicesRecoverKeySubsetConflict,
        Self::EpochsStepUpRequired,
        Self::EpochsNotAllowedInCurrentAccountState,
        Self::KeyBackupUnsupportedVersion,
        Self::KeyBackupKdfNotAllowed,
        Self::KeyBackupRevisionBelowWatermark,
        Self::KeyBackupRevisionConflict,
        Self::KeyBackupEpochMismatch,
        Self::KeyBackupIdentityConflict,
        Self::KeyBackupMergeConflict,
        Self::KeyBackupManifestMismatch,
        Self::KeyBackupTooLarge,
        Self::RecoveryBackupUnsupportedVersion,
        Self::RecoveryBackupKdfNotAllowed,
        Self::RecoveryBackupRevisionBelowWatermark,
        Self::RecoveryBackupRevisionConflict,
        Self::RecoveryBackupEpochMismatch,
        Self::RecoveryBackupNotFound,
    ];

    /// Точное значение `code` в теле ошибки (§16).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WireUnsupportedSuite => "messaging.e2e.wire.unsupported_suite",
            Self::WireRecipientsLimitExceeded => "messaging.e2e.wire.recipients_limit_exceeded",
            Self::WireEnvelopeTooLarge => "messaging.e2e.wire.envelope_too_large",
            Self::WireMalformedEnvelope => "messaging.e2e.wire.malformed_envelope",
            Self::WireMessageUuidConflict => "messaging.e2e.wire.message_uuid_conflict",
            Self::WireRecipientsIncomplete => "messaging.e2e.wire.recipients_incomplete",
            Self::WirePreKeyLeaseExpired => "messaging.e2e.wire.prekey_lease_expired",
            Self::DevicesPreKeyLeaseRequestInvalid => {
                "messaging.e2e.devices.prekey_lease_request_invalid"
            }
            Self::DevicesPendingLimitExceeded => "messaging.e2e.devices.pending_limit_exceeded",
            Self::DevicesBundleRevisionConflict => "messaging.e2e.devices.bundle_revision_conflict",
            Self::DevicesRecoverKeyEnvelopeInvalid => {
                "messaging.e2e.devices.recover_key_envelope_invalid"
            }
            Self::DevicesRecoverKeyEnvelopeTooLarge => {
                "messaging.e2e.devices.recover_key_envelope_too_large"
            }
            Self::DevicesRecoverKeySubsetConflict => {
                "messaging.e2e.devices.recover_key_subset_conflict"
            }
            Self::EpochsStepUpRequired => "messaging.e2e.epochs.step_up_required",
            Self::EpochsNotAllowedInCurrentAccountState => {
                "messaging.e2e.epochs.not_allowed_in_current_account_state"
            }
            Self::KeyBackupUnsupportedVersion => "messaging.e2e.key_backup.unsupported_version",
            Self::KeyBackupKdfNotAllowed => "messaging.e2e.key_backup.kdf_not_allowed",
            Self::KeyBackupRevisionBelowWatermark => {
                "messaging.e2e.key_backup.revision_below_watermark"
            }
            Self::KeyBackupRevisionConflict => "messaging.e2e.key_backup.revision_conflict",
            Self::KeyBackupEpochMismatch => "messaging.e2e.key_backup.epoch_mismatch",
            Self::KeyBackupIdentityConflict => "messaging.e2e.key_backup.identity_conflict",
            Self::KeyBackupMergeConflict => "messaging.e2e.key_backup.merge_conflict",
            Self::KeyBackupManifestMismatch => "messaging.e2e.key_backup.manifest_mismatch",
            Self::KeyBackupTooLarge => "messaging.e2e.key_backup.too_large",
            Self::RecoveryBackupUnsupportedVersion => {
                "messaging.e2e.recovery_backup.unsupported_version"
            }
            Self::RecoveryBackupKdfNotAllowed => "messaging.e2e.recovery_backup.kdf_not_allowed",
            Self::RecoveryBackupRevisionBelowWatermark => {
                "messaging.e2e.recovery_backup.revision_below_watermark"
            }
            Self::RecoveryBackupRevisionConflict => {
                "messaging.e2e.recovery_backup.revision_conflict"
            }
            Self::RecoveryBackupEpochMismatch => "messaging.e2e.recovery_backup.epoch_mismatch",
            Self::RecoveryBackupNotFound => "messaging.e2e.recovery_backup.not_found",
        }
    }

    /// HTTP-статус по §16.
    pub const fn http_status(self) -> u16 {
        match self {
            Self::WireUnsupportedSuite
            | Self::WireRecipientsLimitExceeded
            | Self::WireEnvelopeTooLarge
            | Self::WireMalformedEnvelope
            | Self::WirePreKeyLeaseExpired
            | Self::DevicesPreKeyLeaseRequestInvalid
            | Self::DevicesRecoverKeyEnvelopeInvalid
            | Self::KeyBackupUnsupportedVersion
            | Self::KeyBackupKdfNotAllowed
            | Self::RecoveryBackupUnsupportedVersion
            | Self::RecoveryBackupKdfNotAllowed => 400,
            Self::EpochsStepUpRequired => 403,
            Self::WireMessageUuidConflict
            | Self::WireRecipientsIncomplete
            | Self::DevicesPendingLimitExceeded
            | Self::DevicesBundleRevisionConflict
            | Self::DevicesRecoverKeySubsetConflict
            | Self::EpochsNotAllowedInCurrentAccountState
            | Self::KeyBackupRevisionBelowWatermark
            | Self::KeyBackupRevisionConflict
            | Self::KeyBackupEpochMismatch
            | Self::KeyBackupIdentityConflict
            | Self::KeyBackupMergeConflict
            | Self::KeyBackupManifestMismatch
            | Self::RecoveryBackupRevisionBelowWatermark
            | Self::RecoveryBackupRevisionConflict
            | Self::RecoveryBackupEpochMismatch => 409,
            Self::DevicesRecoverKeyEnvelopeTooLarge | Self::KeyBackupTooLarge => 413,
            Self::RecoveryBackupNotFound => 404,
        }
    }
}

impl fmt::Display for FscpV2ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
