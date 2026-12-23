//! Backup revision pin, fresh-install watermark and CAS decisions
//! (`fscp_v2.md` §10.1–§10.3, D22/D26/D35).
//!
//! Three separate memories protect a client from a rolled-back or silently
//! overwritten backup:
//!
//! - the **server watermark** (`lastBackupRevision`/`lastRecoveryRevision` for
//!   the current v2 primary epoch, D26/D35) gates a fresh install;
//! - the **client pin** (D22, sealed vault/native secure storage) stores the
//!   largest revisions this installation ever saw and rejects lower ones;
//! - the **CAS decision** requires `candidate == stored + 1` for every write.
//!
//! Both memories are scoped to the v2 primary epoch: a rotation (§3.7) starts
//! its revisions at `1`, and a watermark/pin recorded under another epoch does
//! not gate the new one. Everything here is pure; persistence is the host's.

use uuid::Uuid;

use crate::v2::backup::BackupRecordV2;
use crate::v2::error::BackupSyncError;
use crate::v2::recovery::RecoveryRecordV2;

/// Client-side revision pin (D22), persisted in sealed storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupRevisionPinV2 {
    /// v2 primary epoch these revisions belong to.
    pub primary_key_epoch_id: Uuid,
    /// Largest accepted `backupRevision`.
    pub backup_revision: u64,
    /// Largest accepted `recoveryRevision`.
    pub recovery_revision: u64,
    /// Largest accepted `epochSetRevision`.
    pub epoch_set_revision: u64,
}

impl BackupRevisionPinV2 {
    /// First-seen record: revision `1`, epoch-set revision as recorded.
    #[must_use]
    pub fn initial(
        primary_key_epoch_id: Uuid,
        backup_revision: u64,
        recovery_revision: u64,
        epoch_set_revision: u64,
    ) -> Self {
        Self {
            primary_key_epoch_id,
            backup_revision,
            recovery_revision,
            epoch_set_revision,
        }
    }

    /// The pin after observing a backup record: maxima move forward only.
    #[must_use]
    pub fn observe_backup(&self, record: &BackupRecordV2) -> Self {
        if record.primary_key_epoch_id != self.primary_key_epoch_id {
            return Self::initial(
                record.primary_key_epoch_id,
                record.backup_revision,
                0,
                record.epoch_set_revision,
            );
        }
        Self {
            backup_revision: self.backup_revision.max(record.backup_revision),
            epoch_set_revision: self.epoch_set_revision.max(record.epoch_set_revision),
            ..*self
        }
    }

    /// The pin after observing a recovery record.
    #[must_use]
    pub fn observe_recovery(&self, record: &RecoveryRecordV2) -> Self {
        if record.primary_key_epoch_id != self.primary_key_epoch_id {
            return Self::initial(
                record.primary_key_epoch_id,
                self.backup_revision,
                record.recovery_revision,
                record.epoch_set_revision,
            );
        }
        Self {
            recovery_revision: self.recovery_revision.max(record.recovery_revision),
            epoch_set_revision: self.epoch_set_revision.max(record.epoch_set_revision),
            ..*self
        }
    }

    /// Reject a backup whose revisions are below the pinned ones (D22).
    ///
    /// # Errors
    ///
    /// [`BackupSyncError::RevisionBelowPin`] for any lower revision.
    pub fn check_backup(&self, record: &BackupRecordV2) -> Result<(), BackupSyncError> {
        if record.primary_key_epoch_id != self.primary_key_epoch_id {
            return Ok(());
        }
        require_not_below(
            "backupRevision",
            self.backup_revision,
            record.backup_revision,
        )?;
        require_not_below(
            "epochSetRevision",
            self.epoch_set_revision,
            record.epoch_set_revision,
        )
    }

    /// Reject a recovery record below the pinned revisions (D22).
    ///
    /// # Errors
    ///
    /// [`BackupSyncError::RevisionBelowPin`] for any lower revision.
    pub fn check_recovery(&self, record: &RecoveryRecordV2) -> Result<(), BackupSyncError> {
        if record.primary_key_epoch_id != self.primary_key_epoch_id {
            return Ok(());
        }
        require_not_below(
            "recoveryRevision",
            self.recovery_revision,
            record.recovery_revision,
        )?;
        require_not_below(
            "epochSetRevision",
            self.epoch_set_revision,
            record.epoch_set_revision,
        )
    }
}

fn require_not_below(field: &'static str, pinned: u64, found: u64) -> Result<(), BackupSyncError> {
    if found < pinned {
        return Err(BackupSyncError::RevisionBelowPin {
            field,
            pinned,
            found,
        });
    }
    Ok(())
}

/// Server-side watermark for the current v2 primary epoch (D26/D35).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupWatermarkV2 {
    /// Epoch the watermark belongs to.
    pub primary_key_epoch_id: Uuid,
    /// `lastBackupRevision`.
    pub last_backup_revision: u64,
    /// `lastRecoveryRevision`.
    pub last_recovery_revision: u64,
}

impl BackupWatermarkV2 {
    /// Empty watermark for a freshly rotated epoch.
    #[must_use]
    pub const fn empty(primary_key_epoch_id: Uuid) -> Self {
        Self {
            primary_key_epoch_id,
            last_backup_revision: 0,
            last_recovery_revision: 0,
        }
    }
}

/// Fresh-install admission of a key backup (D26): the record must belong to the
/// current primary epoch and be at or above the server watermark, and the local
/// pin must not remember a newer revision.
///
/// A watermark recorded for another epoch (post-rotation) does not gate this
/// one (D35).
///
/// # Errors
///
/// [`BackupSyncError::EpochMismatch`] when the record is not for
/// `current_primary_key_epoch_id`,
/// [`BackupSyncError::RevisionBelowWatermark`] below the server watermark and
/// [`BackupSyncError::RevisionBelowPin`] below the sealed pin.
pub fn admit_backup_on_fresh_install_v2(
    record: &BackupRecordV2,
    current_primary_key_epoch_id: Uuid,
    watermark: Option<&BackupWatermarkV2>,
    pin: Option<&BackupRevisionPinV2>,
) -> Result<(), BackupSyncError> {
    admit_common(record.primary_key_epoch_id, current_primary_key_epoch_id)?;
    if let Some(watermark) = watermark
        && watermark.primary_key_epoch_id == current_primary_key_epoch_id
        && record.backup_revision < watermark.last_backup_revision
    {
        return Err(BackupSyncError::RevisionBelowWatermark {
            watermark: watermark.last_backup_revision,
            found: record.backup_revision,
        });
    }
    if let Some(pin) = pin {
        pin.check_backup(record)?;
    }
    Ok(())
}

/// Fresh-install admission of a recovery backup (D26/D33).
///
/// # Errors
///
/// As [`admit_backup_on_fresh_install_v2`], for the recovery revision.
pub fn admit_recovery_on_fresh_install_v2(
    record: &RecoveryRecordV2,
    current_primary_key_epoch_id: Uuid,
    watermark: Option<&BackupWatermarkV2>,
    pin: Option<&BackupRevisionPinV2>,
) -> Result<(), BackupSyncError> {
    admit_common(record.primary_key_epoch_id, current_primary_key_epoch_id)?;
    if let Some(watermark) = watermark
        && watermark.primary_key_epoch_id == current_primary_key_epoch_id
        && record.recovery_revision < watermark.last_recovery_revision
    {
        return Err(BackupSyncError::RevisionBelowWatermark {
            watermark: watermark.last_recovery_revision,
            found: record.recovery_revision,
        });
    }
    if let Some(pin) = pin {
        pin.check_recovery(record)?;
    }
    Ok(())
}

fn admit_common(record_primary: Uuid, current_primary: Uuid) -> Result<(), BackupSyncError> {
    if record_primary != current_primary {
        return Err(BackupSyncError::EpochMismatch);
    }
    Ok(())
}

/// Verdict of one `PUT .../key-backup` or `PUT .../recovery-backup` revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupCasVerdictV2 {
    /// `candidate == stored + 1` (first write: `1`).
    Accept,
    /// Below the server watermark: `409 revision_below_watermark`.
    RevisionBelowWatermark {
        /// Server watermark.
        watermark: u64,
    },
    /// Not sequential: `409 revision_conflict`.
    RevisionConflict {
        /// Stored revision (`0` when none).
        stored: u64,
    },
}

/// The revision a writer must use: `1` for the first record, `stored + 1` after.
#[must_use]
pub fn next_backup_revision_v2(stored_revision: Option<u64>) -> u64 {
    stored_revision.unwrap_or(0).saturating_add(1)
}

/// Decide one CAS write. The watermark is checked first (§10.3 lists the
/// dedicated code), then sequentiality.
#[must_use]
pub fn decide_backup_put_v2(
    candidate_revision: u64,
    stored_revision: Option<u64>,
    watermark_revision: Option<u64>,
) -> BackupCasVerdictV2 {
    if let Some(watermark) = watermark_revision
        && candidate_revision < watermark
    {
        return BackupCasVerdictV2::RevisionBelowWatermark { watermark };
    }
    let stored = stored_revision.unwrap_or(0);
    if candidate_revision == stored.saturating_add(1) {
        BackupCasVerdictV2::Accept
    } else {
        BackupCasVerdictV2::RevisionConflict { stored }
    }
}
