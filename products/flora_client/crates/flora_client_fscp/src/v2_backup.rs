//! FCS-2 backup/recovery orchestration (`FCS2-3b-2`).
//!
//! The I/O-free kernel (`fscp_client::v2::{backup, backup_sync, backup_merge,
//! backup_budget, recovery}`) owns every byte, limit and merge decision. This
//! module owns the side effects those decisions need and exposes them as named
//! ports, exactly like [`crate::v2`] does for delivery:
//!
//! - [`FscpV2BackupApi`] — `GET`/`PUT .../key-backup`, `GET`/`PUT
//!   .../recovery-backup` and `POST .../unlock-complete` (§10.3). The adapter
//!   maps §16 error codes onto [`FscpV2BackupRejectV2`]; it is owned by the
//!   server-endpoint slice (`FCS2-3a-2b`), not by this crate.
//! - [`FscpV2BackupVault`] — the *sealed* revision memory of D22/D26: the
//!   largest accepted `backupRevision`/`recoveryRevision`/`epochSetRevision`
//!   and the last server watermark. Production implementations are the sealed
//!   vault / native secure store; `localStorage` is not one.
//! - [`FscpV2KeyUsage`] — the host's session age and "sent message references
//!   this session" facts that the D66 prune policy needs.
//!
//! # What this layer does and does not do
//!
//! It reads the server record, opens it with the user's passphrase/phrase,
//! merges, prunes, seals and retries on CAS loss; it stores the revision pin and
//! watermark; it assembles `unlock-complete.v2` and posts it. It never applies
//! recovered material to a profile: the returned [`OpenedBackupV2`] /
//! [`OpenedRecoveryV2`] carries the plaintext, and the host hands it straight to
//! its sealed-vault adapter (`put_sealed_account_identity` in [`crate::v2`] and
//! the host's ratchet store). Nothing here logs or persists plaintext keys.
//!
//! # Revision rules
//!
//! - publish: `backupRevision = stored + 1` (first `1`); a `409` CAS loss
//!   re-reads the record and re-merges (the loser never overwrites);
//! - a recovery rotation (new `recoveryKeyId`) writes
//!   `epochSetRevision = stored + 1`: the field is the epoch-set commitment
//!   revision of the v2 primary epoch (§10.1/§10.2), not a property of the
//!   recovery key id, and the D22 pin must not see it move backwards;
//! - restore: D26 admission (`revision >= watermark`, `primaryKeyEpochId ==
//!   current primary`, D35 per-epoch scope) **before** Argon2id, plus the D22
//!   pin;
//! - a record below the watermark or the pin is reported, not applied.

use std::error::Error;
use std::future::Future;

use flora_client::TransportError;
use fscp_client::v2::{
    BackupCasVerdictV2, BackupMergeError, BackupMergeInputV2, BackupOpenError,
    BackupOpenExpectationV2, BackupRecordV2, BackupSealError, BackupSealInputV2,
    BackupSessionKeyV2, BackupSessionUsageV2, BackupWritePlanV2, OpenedBackupV2, OpenedRecoveryV2,
    RecoveryRecordV2, RecoverySealInputV2, UnlockCompleteError, UnlockCompleteSignerV2,
    admit_backup_on_fresh_install_v2, admit_recovery_on_fresh_install_v2,
    backup_plaintext_primary_key_epoch_id_v2, build_unlock_complete_v2, canonical_json_v2_bytes,
    decide_backup_put_v2, epoch_set_manifest_v2, merge_backup_plaintext_v2,
    next_backup_revision_v2, normalize_backup_plaintext_v2, open_backup_v2, open_recovery_v2,
    plan_backup_write_v2, seal_backup_v2, seal_recovery_v2, verify_unlock_complete_payload_v2,
};
use serde_json::{Map, Value, json};
use uuid::Uuid;

// The vault payload types a platform adapter must name to implement
// [`FscpV2BackupVault`]; re-exported so adapters reach the kernel through this
// orchestration crate instead of adding a direct `fscp-client` edge
// (`architecture.md` §8.1), the same way [`crate::v2`] re-exports its port payloads.
pub use fscp_client::v2::{
    BackupRevisionPinV2, BackupSealParamsV2, BackupSyncError, BackupWatermarkV2,
};

use crate::keys::normalize_owner;

/// Default number of read-merge-write attempts before a publish gives up.
pub const FSCP_V2_BACKUP_PUBLISH_ATTEMPTS: u8 = 3;
/// Placeholder for secrets (passphrase, phrase, plaintext keys) in `Debug`.
const REDACTED: &str = "<redacted>";

// ---------------------------------------------------------------------------
// Ports
// ---------------------------------------------------------------------------

/// One stored record plus the watermark the same `GET` reported (§10.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2BackupSnapshotV2 {
    /// Opaque `UserE2EKeyBackup`/`UserE2ERecoveryBackup` exactly as stored.
    pub record: Value,
    /// `lastBackupRevision`/`lastRecoveryRevision` for the current primary
    /// epoch (D26/D35).
    pub watermark: BackupWatermarkV2,
}

/// Why a `PUT` was refused, as mapped from the §16 code by the adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpV2BackupRejectReasonV2 {
    /// `409 key_backup.epoch_mismatch`.
    EpochMismatch,
    /// `409 key_backup.merge_conflict`.
    MergeConflict,
    /// `409 key_backup.manifest_mismatch`.
    ManifestMismatch,
    /// `409 key_backup.identity_conflict`.
    IdentityConflict,
    /// `413 key_backup.too_large` (only after the D62/D66 boundary policy).
    TooLarge,
    /// `400 key_backup.kdf_not_allowed`.
    KdfNotAllowed,
    /// A code this client version does not know.
    Unknown,
}

/// Outcome of one `PUT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FscpV2BackupWriteOutcomeV2 {
    /// The record was stored; the snapshot carries the server watermark.
    Accepted(FscpV2BackupSnapshotV2),
    /// `409 ...revision_conflict`: re-read and merge.
    RevisionConflict {
        /// Stored revision the server reported (`0` when unknown).
        stored_revision: u64,
    },
    /// `409 ...revision_below_watermark`.
    RevisionBelowWatermark {
        /// Server watermark.
        watermark: u64,
    },
    /// The write was rejected for a non-retryable reason.
    Rejected(FscpV2BackupRejectReasonV2),
}

/// The §10.3 backup/recovery routes.
///
/// `GET` returns `Ok(None)` for `404` (no record), never an error. Implementations
/// own auth, CSRF, rate limits and the code→[`FscpV2BackupRejectReasonV2`]
/// mapping; this trait never sees an HTTP detail.
pub trait FscpV2BackupApi {
    /// `GET .../key-backup`.
    ///
    /// # Errors
    ///
    /// Returns [`TransportError`] when the call fails for a reason other than
    /// "no record".
    fn get_key_backup(
        &self,
    ) -> impl Future<Output = Result<Option<FscpV2BackupSnapshotV2>, TransportError>>;

    /// `PUT .../key-backup` with the D45 `epochSetManifest` companion.
    ///
    /// # Errors
    ///
    /// Returns [`TransportError`] when the call fails at the transport layer.
    fn put_key_backup(
        &self,
        key_backup: &Value,
        epoch_set_manifest: &Value,
    ) -> impl Future<Output = Result<FscpV2BackupWriteOutcomeV2, TransportError>>;

    /// `GET .../recovery-backup` (at most one current v2 record, D33).
    ///
    /// # Errors
    ///
    /// Returns [`TransportError`] when the call fails for a reason other than
    /// "no record".
    fn get_recovery_backup(
        &self,
    ) -> impl Future<Output = Result<Option<FscpV2BackupSnapshotV2>, TransportError>>;

    /// `PUT .../recovery-backup`.
    ///
    /// # Errors
    ///
    /// Returns [`TransportError`] when the call fails at the transport layer.
    fn put_recovery_backup(
        &self,
        recovery_backup: &Value,
    ) -> impl Future<Output = Result<FscpV2BackupWriteOutcomeV2, TransportError>>;

    /// `POST .../unlock-complete` with the v2 body.
    ///
    /// # Errors
    ///
    /// Returns [`TransportError`] when the call fails at the transport layer.
    fn put_unlock_complete(
        &self,
        request: &Value,
    ) -> impl Future<Output = Result<Value, TransportError>>;
}

/// Sealed revision memory (D22/D26).
///
/// The pin and the watermark are not secret, but they are the client's only
/// rollback memory: persist them in the sealed vault/native secure store next
/// to the sealed identity, never in web storage.
pub trait FscpV2BackupVault {
    /// Store failure.
    type Error: Error + 'static;

    /// Revision pin for `owner_norm`, if any.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the vault cannot be read.
    fn get_revision_pin(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<BackupRevisionPinV2>, Self::Error>>;

    /// Persist the revision pin.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the vault cannot be written.
    fn put_revision_pin(
        &mut self,
        owner_norm: &str,
        pin: &BackupRevisionPinV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Last observed server watermark for `owner_norm`, if any.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the vault cannot be read.
    fn get_watermark(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<BackupWatermarkV2>, Self::Error>>;

    /// Persist the server watermark.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the vault cannot be written.
    fn put_watermark(
        &mut self,
        owner_norm: &str,
        watermark: &BackupWatermarkV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;
}

/// Host facts for the D66 prune policy; see
/// [`BackupSessionUsageV2`](fscp_client::v2::BackupSessionUsageV2).
///
/// Alias with the crate's naming; implement it for the type that knows the local
/// ratchet sessions and the outbox.
pub use fscp_client::v2::BackupSessionUsageV2 as FscpV2KeyUsage;

// ---------------------------------------------------------------------------
// Errors and outcomes
// ---------------------------------------------------------------------------

/// Failure of a backup/recovery orchestration.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2BackupError<E>
where
    E: Error + 'static,
{
    /// The transport failed; classify it with [`flora_client::classify`].
    #[error(transparent)]
    Transport(#[from] TransportError),
    /// The sealed vault failed.
    #[error(transparent)]
    Vault(E),
    /// The record did not open (v1, wrong secret, tampering).
    #[error(transparent)]
    Open(#[from] BackupOpenError),
    /// The record could not be sealed.
    #[error(transparent)]
    Seal(#[from] BackupSealError),
    /// The merge refused (conflicting epoch material, unauthorized primary).
    #[error(transparent)]
    Merge(#[from] BackupMergeError),
    /// The plaintext is structurally broken for the budget planner.
    #[error(transparent)]
    Budget(#[from] fscp_client::v2::BackupBudgetError),
    /// `unlock-complete.v2` assembly or outer-binding verification failed.
    #[error(transparent)]
    Unlock(#[from] UnlockCompleteError),
    /// The revision/watermark rules refused the record.
    #[error(transparent)]
    Sync(#[from] BackupSyncError),
    /// The owner/user id is empty or not a canonical UUID.
    #[error("FCS-2 backup: {0}")]
    Malformed(&'static str),
    /// Every read-merge-write attempt lost the CAS race.
    #[error("FCS-2 backup: {attempts} read-merge-write attempts were all rejected")]
    Conflicted {
        /// Attempts performed.
        attempts: u8,
    },
}

/// Result of [`publish_key_backup_v2`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpV2KeyBackupPublishOutcomeV2 {
    /// The record was written.
    ///
    /// `backup_revision` carries `backupRevision` for a key backup and
    /// `recoveryRevision` for a recovery backup (both use the same CAS rule).
    Written {
        /// `backupRevision` (or `recoveryRevision`) written.
        backup_revision: u64,
        /// `epochSetRevision` written.
        epoch_set_revision: u64,
        /// Own skipped entries dropped (D62 step 1).
        pruned_skipped_keys: usize,
        /// Fully unused own sessions dropped (D62 step 2).
        pruned_unused_sessions: usize,
        /// User-confirmed sessions dropped.
        pruned_confirmed_sessions: usize,
        /// Whether the server record contributed sessions/epochs.
        merged_with_server: bool,
    },
    /// Over budget; these used own sessions need explicit confirmation.
    ConfirmationRequired {
        /// Sessions whose deletion the user must confirm.
        candidates: Vec<BackupSessionKeyV2>,
    },
    /// Over budget and nothing safe or confirmable is left (`413`, no write).
    TooLarge,
    /// The stored record is a v1 backup: it cannot be merged and is not
    /// overwritten (`Не удалось расшифровать`).
    StoredBackupUnreadable(BackupOpenError),
    /// The stored record is newer than this client's sealed pin (D22 rollback).
    StoredBackupBelowPin {
        /// Pinned revision.
        pinned: u64,
        /// Revision the server returned.
        found: u64,
    },
}

/// Result of [`restore_key_backup_v2`].
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpV2KeyBackupRestoreOutcomeV2 {
    /// The record opened and passed D22/D26; apply its material.
    Restored {
        /// Opened record and plaintext (boxed: the plaintext is large).
        opened: Box<OpenedBackupV2>,
        /// Watermark the server reported.
        watermark: BackupWatermarkV2,
    },
    /// No record exists.
    Missing,
    /// `revision < watermark` (D26).
    RevisionBelowWatermark {
        /// Server watermark.
        watermark: u64,
        /// Record revision.
        found: u64,
    },
    /// `revision < pin` (D22).
    RevisionBelowPin {
        /// Field that is below the pin.
        field: &'static str,
        /// Pinned revision.
        pinned: u64,
        /// Record revision.
        found: u64,
    },
    /// The record is not for the current primary epoch (D26/D35).
    EpochMismatch,
    /// The record cannot be opened (v1, wrong secret, tampering).
    Unreadable(BackupOpenError),
}

/// Result of [`restore_recovery_backup_v2`].
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpV2RecoveryRestoreOutcomeV2 {
    /// The record opened and passed D22/D26.
    Restored {
        /// Opened record and plaintext (boxed: the plaintext is large).
        opened: Box<OpenedRecoveryV2>,
        /// Watermark the server reported.
        watermark: BackupWatermarkV2,
    },
    /// No current record exists.
    Missing,
    /// `revision < watermark` (D26).
    RevisionBelowWatermark {
        /// Server watermark.
        watermark: u64,
        /// Record revision.
        found: u64,
    },
    /// `revision < pin` (D22).
    RevisionBelowPin {
        /// Field that is below the pin.
        field: &'static str,
        /// Pinned revision.
        pinned: u64,
        /// Record revision.
        found: u64,
    },
    /// The record is not for the current primary epoch (D26/D35).
    EpochMismatch,
    /// The record cannot be opened (v1, wrong phrase, tampering).
    Unreadable(BackupOpenError),
}

// ---------------------------------------------------------------------------
// Publish
// ---------------------------------------------------------------------------

/// Input of [`publish_key_backup_v2`].
#[derive(Clone)]
pub struct FscpV2KeyBackupPublishV2<'a> {
    /// Account owner (normalized by the orchestrator).
    pub owner_user_uuid: &'a str,
    /// `userUuid` the record belongs to.
    pub user_uuid: Uuid,
    /// This device; its sessions are the only ones the merge updates.
    pub own_device_uuid: Uuid,
    /// `backupKeyId` to use when no record exists yet.
    pub backup_key_id: Uuid,
    /// Client-only backup passphrase (D40).
    pub passphrase: &'a str,
    /// Locally built and validated plaintext.
    pub plaintext: &'a Value,
    /// Salt/KDF/nonce inputs.
    pub seal: &'a BackupSealParamsV2,
    /// Current primary epoch from the epoch registry (D45).
    pub authorized_primary_key_epoch_id: Uuid,
    /// `createdAt` of a new record (kept verbatim).
    pub created_at: &'a str,
    /// `updatedAt` of this write.
    pub updated_at: &'a str,
    /// Sessions the user explicitly confirmed deleting (D66 step 3).
    pub confirmed_deletions: &'a [BackupSessionKeyV2],
    /// Read-merge-write attempts; `None` uses
    /// [`FSCP_V2_BACKUP_PUBLISH_ATTEMPTS`].
    pub max_attempts: Option<u8>,
}

impl core::fmt::Debug for FscpV2KeyBackupPublishV2<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2KeyBackupPublishV2")
            .field("owner_user_uuid", &self.owner_user_uuid)
            .field("user_uuid", &self.user_uuid)
            .field("own_device_uuid", &self.own_device_uuid)
            .field("backup_key_id", &self.backup_key_id)
            .field("passphrase", &REDACTED)
            .field("plaintext", &REDACTED)
            .field("seal", &self.seal)
            .field(
                "authorized_primary_key_epoch_id",
                &self.authorized_primary_key_epoch_id,
            )
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .field("confirmed_deletions", &self.confirmed_deletions)
            .field("max_attempts", &self.max_attempts)
            .finish()
    }
}

/// Publish (create or update) the user's key backup with CAS + merge.
///
/// The flow is the §10.1/D44 one: read the server record, open it with the same
/// passphrase, merge this device's plaintext into it, apply the D62/D66 budget,
/// seal at `stored + 1` and `PUT`. A `409 revision_conflict`/`merge_conflict`/
/// `manifest_mismatch` re-reads and retries; the loser never overwrites.
///
/// # Errors
///
/// [`FscpV2BackupError`] for a transport/vault failure, an unreadable stored
/// record that cannot be merged, a refused merge/seal or exhausted CAS attempts.
pub async fn publish_key_backup_v2<A, V, U>(
    api: &A,
    vault: &mut V,
    usage: &U,
    params: &FscpV2KeyBackupPublishV2<'_>,
) -> Result<FscpV2KeyBackupPublishOutcomeV2, FscpV2BackupError<V::Error>>
where
    A: FscpV2BackupApi,
    V: FscpV2BackupVault,
    U: BackupSessionUsageV2 + ?Sized,
{
    let owner = normalize_owner(params.owner_user_uuid);
    if owner.is_empty() {
        return Err(FscpV2BackupError::Malformed("owner"));
    }
    let attempts = params
        .max_attempts
        .unwrap_or(FSCP_V2_BACKUP_PUBLISH_ATTEMPTS)
        .max(1);
    let mut pin = vault
        .get_revision_pin(&owner)
        .await
        .map_err(FscpV2BackupError::Vault)?;
    let confirmed: std::collections::BTreeSet<BackupSessionKeyV2> =
        params.confirmed_deletions.iter().cloned().collect();

    for _attempt in 0..attempts {
        let snapshot = api.get_key_backup().await?;
        let mut merged_with_server = false;
        let watermark = snapshot.as_ref().map(|snapshot| snapshot.watermark);
        let (foreign, stored_revision, stored_epoch_set_revision, stored_key_id) = match snapshot {
            None => (None, None, 0, None),
            Some(snapshot) => {
                let record = match BackupRecordV2::from_json_v2(&snapshot.record) {
                    Ok(record) => record,
                    Err(error) => {
                        return Ok(FscpV2KeyBackupPublishOutcomeV2::StoredBackupUnreadable(
                            error,
                        ));
                    }
                };
                if let Some(pin) = &pin
                    && let Err(BackupSyncError::RevisionBelowPin { pinned, found, .. }) =
                        pin.check_backup(&record)
                {
                    return Ok(FscpV2KeyBackupPublishOutcomeV2::StoredBackupBelowPin {
                        pinned,
                        found,
                    });
                }
                let opened = match open_backup_v2(
                    &snapshot.record,
                    params.passphrase,
                    &BackupOpenExpectationV2::any(params.user_uuid),
                ) {
                    Ok(opened) => opened,
                    Err(error) => {
                        return Ok(FscpV2KeyBackupPublishOutcomeV2::StoredBackupUnreadable(
                            error,
                        ));
                    }
                };
                (
                    Some(opened.plaintext().clone()),
                    Some(record.backup_revision),
                    record.epoch_set_revision,
                    Some(record.backup_key_id),
                )
            }
        };

        let own = normalize_backup_plaintext_v2(params.plaintext)?;
        require_authorized_primary_v2(&own, params.authorized_primary_key_epoch_id)?;
        let (candidate, epoch_set_revision) = match &foreign {
            None => (own, 1),
            Some(foreign) => {
                merged_with_server = true;
                let merged = merge_backup_plaintext_v2(&BackupMergeInputV2 {
                    own_device_uuid: params.own_device_uuid,
                    own: &own,
                    foreign,
                    previous_epoch_set_revision: stored_epoch_set_revision,
                    authorized_primary_key_epoch_id: params.authorized_primary_key_epoch_id,
                })?;
                (merged.plaintext, merged.epoch_set_revision)
            }
        };

        let (plaintext, pruned_skipped_keys, pruned_unused_sessions, pruned_confirmed_sessions) =
            match plan_backup_write_v2(&candidate, params.own_device_uuid, &confirmed, usage)? {
                BackupWritePlanV2::Write {
                    plaintext,
                    pruned_skipped_keys,
                    pruned_unused_sessions,
                    pruned_confirmed_sessions,
                } => (
                    plaintext,
                    pruned_skipped_keys,
                    pruned_unused_sessions,
                    pruned_confirmed_sessions,
                ),
                BackupWritePlanV2::ConfirmationRequired { candidates, .. } => {
                    return Ok(FscpV2KeyBackupPublishOutcomeV2::ConfirmationRequired {
                        candidates,
                    });
                }
                BackupWritePlanV2::TooLarge { .. } => {
                    return Ok(FscpV2KeyBackupPublishOutcomeV2::TooLarge);
                }
            };

        // §10.3 lists the watermark code before sequentiality; the candidate is
        // `stored + 1` by construction, so only the watermark can refuse here
        // and a sequentiality conflict stays with the server's own verdict.
        let backup_revision = next_backup_revision_v2(stored_revision);
        let watermark_revision = watermark
            .filter(|watermark| {
                watermark.primary_key_epoch_id == params.authorized_primary_key_epoch_id
            })
            .map(|watermark| watermark.last_backup_revision);
        if let BackupCasVerdictV2::RevisionBelowWatermark {
            watermark: server_watermark,
        } = decide_backup_put_v2(backup_revision, stored_revision, watermark_revision)
        {
            return Err(FscpV2BackupError::Sync(
                BackupSyncError::RevisionBelowWatermark {
                    watermark: server_watermark,
                    found: backup_revision,
                },
            ));
        }

        let record = seal_backup_v2(&BackupSealInputV2 {
            plaintext: &plaintext,
            passphrase: params.passphrase,
            user_uuid: params.user_uuid,
            backup_key_id: stored_key_id.unwrap_or(params.backup_key_id),
            backup_revision,
            epoch_set_revision,
            seal: params.seal,
            created_at: params.created_at,
            updated_at: params.updated_at,
        })?;
        let manifest = epoch_set_manifest_v2(&plaintext, record.epoch_set_revision)
            .map_err(|_| FscpV2BackupError::Malformed("epochSetManifest"))?;

        match api.put_key_backup(&record.to_json_v2(), &manifest).await? {
            FscpV2BackupWriteOutcomeV2::Accepted(snapshot) => {
                let observed = match pin {
                    Some(pin) => pin.observe_backup(&record),
                    None => BackupRevisionPinV2::initial(
                        record.primary_key_epoch_id,
                        record.backup_revision,
                        0,
                        record.epoch_set_revision,
                    ),
                };
                vault
                    .put_revision_pin(&owner, &observed)
                    .await
                    .map_err(FscpV2BackupError::Vault)?;
                vault
                    .put_watermark(&owner, &snapshot.watermark)
                    .await
                    .map_err(FscpV2BackupError::Vault)?;
                return Ok(FscpV2KeyBackupPublishOutcomeV2::Written {
                    backup_revision: record.backup_revision,
                    epoch_set_revision: record.epoch_set_revision,
                    pruned_skipped_keys,
                    pruned_unused_sessions,
                    pruned_confirmed_sessions,
                    merged_with_server,
                });
            }
            FscpV2BackupWriteOutcomeV2::RevisionConflict { .. }
            | FscpV2BackupWriteOutcomeV2::Rejected(
                FscpV2BackupRejectReasonV2::MergeConflict
                | FscpV2BackupRejectReasonV2::ManifestMismatch,
            ) => {
                // The server moved (or holds material we lack): re-read and merge.
                pin = vault
                    .get_revision_pin(&owner)
                    .await
                    .map_err(FscpV2BackupError::Vault)?;
            }
            FscpV2BackupWriteOutcomeV2::RevisionBelowWatermark { watermark } => {
                return Err(FscpV2BackupError::Sync(
                    BackupSyncError::RevisionBelowWatermark {
                        watermark,
                        found: record.backup_revision,
                    },
                ));
            }
            FscpV2BackupWriteOutcomeV2::Rejected(
                reason @ (FscpV2BackupRejectReasonV2::EpochMismatch
                | FscpV2BackupRejectReasonV2::IdentityConflict
                | FscpV2BackupRejectReasonV2::TooLarge
                | FscpV2BackupRejectReasonV2::KdfNotAllowed
                | FscpV2BackupRejectReasonV2::Unknown),
            ) => {
                return Err(match reason {
                    FscpV2BackupRejectReasonV2::EpochMismatch => {
                        FscpV2BackupError::Sync(BackupSyncError::EpochMismatch)
                    }
                    _ => FscpV2BackupError::Malformed("server refused the backup"),
                });
            }
        }
    }
    Err(FscpV2BackupError::Conflicted { attempts })
}

// ---------------------------------------------------------------------------
// Restore
// ---------------------------------------------------------------------------

/// Input of [`restore_key_backup_v2`] / [`restore_recovery_backup_v2`].
#[derive(Clone, Copy)]
pub struct FscpV2BackupRestoreV2<'a> {
    /// Account owner.
    pub owner_user_uuid: &'a str,
    /// `userUuid` the record must belong to.
    pub user_uuid: Uuid,
    /// Client-only backup passphrase or the normalized recovery phrase.
    pub passphrase: &'a str,
    /// Current primary epoch from the epoch registry (D26).
    pub current_primary_key_epoch_id: Uuid,
}

impl core::fmt::Debug for FscpV2BackupRestoreV2<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2BackupRestoreV2")
            .field("owner_user_uuid", &self.owner_user_uuid)
            .field("user_uuid", &self.user_uuid)
            .field("passphrase", &REDACTED)
            .field(
                "current_primary_key_epoch_id",
                &self.current_primary_key_epoch_id,
            )
            .finish()
    }
}

/// Restore the key backup on a fresh installation (D22/D26).
///
/// Admission runs before Argon2id: the record must be version 2, for
/// `current_primary_key_epoch_id`, at or above the server watermark and the
/// sealed pin. The server record is never rewritten.
///
/// # Errors
///
/// [`FscpV2BackupError`] for a transport/vault failure or a malformed input.
pub async fn restore_key_backup_v2<A, V>(
    api: &A,
    vault: &mut V,
    params: &FscpV2BackupRestoreV2<'_>,
) -> Result<FscpV2KeyBackupRestoreOutcomeV2, FscpV2BackupError<V::Error>>
where
    A: FscpV2BackupApi,
    V: FscpV2BackupVault,
{
    let owner = normalize_owner(params.owner_user_uuid);
    if owner.is_empty() {
        return Err(FscpV2BackupError::Malformed("owner"));
    }
    let Some(snapshot) = api.get_key_backup().await? else {
        return Ok(FscpV2KeyBackupRestoreOutcomeV2::Missing);
    };
    let record = match BackupRecordV2::from_json_v2(&snapshot.record) {
        Ok(record) => record,
        Err(error) => return Ok(FscpV2KeyBackupRestoreOutcomeV2::Unreadable(error)),
    };
    let pin = vault
        .get_revision_pin(&owner)
        .await
        .map_err(FscpV2BackupError::Vault)?;
    let stored_watermark = vault
        .get_watermark(&owner)
        .await
        .map_err(FscpV2BackupError::Vault)?;
    if let Err(error) = admit_backup_on_fresh_install_v2(
        &record,
        params.current_primary_key_epoch_id,
        Some(&snapshot.watermark),
        pin.as_ref(),
    ) {
        return Ok(match error {
            BackupSyncError::EpochMismatch => FscpV2KeyBackupRestoreOutcomeV2::EpochMismatch,
            BackupSyncError::RevisionBelowWatermark { watermark, found } => {
                FscpV2KeyBackupRestoreOutcomeV2::RevisionBelowWatermark { watermark, found }
            }
            BackupSyncError::RevisionBelowPin {
                field,
                pinned,
                found,
            } => FscpV2KeyBackupRestoreOutcomeV2::RevisionBelowPin {
                field,
                pinned,
                found,
            },
            // `BackupSyncError` is non-exhaustive; fail closed on an unknown
            // admission refusal instead of applying the record.
            _ => FscpV2KeyBackupRestoreOutcomeV2::EpochMismatch,
        });
    }
    let opened = match open_backup_v2(
        &snapshot.record,
        params.passphrase,
        &BackupOpenExpectationV2::any(params.user_uuid),
    ) {
        Ok(opened) => opened,
        Err(error) => return Ok(FscpV2KeyBackupRestoreOutcomeV2::Unreadable(error)),
    };
    let observed = match pin {
        Some(pin) => pin.observe_backup(&record),
        None => BackupRevisionPinV2::initial(
            record.primary_key_epoch_id,
            record.backup_revision,
            0,
            record.epoch_set_revision,
        ),
    };
    vault
        .put_revision_pin(&owner, &observed)
        .await
        .map_err(FscpV2BackupError::Vault)?;
    let watermark = merge_watermark(stored_watermark, snapshot.watermark);
    vault
        .put_watermark(&owner, &watermark)
        .await
        .map_err(FscpV2BackupError::Vault)?;
    Ok(FscpV2KeyBackupRestoreOutcomeV2::Restored {
        opened: Box::new(opened),
        watermark,
    })
}

// ---------------------------------------------------------------------------
// Passphrase rotation (password-based restore)
// ---------------------------------------------------------------------------

/// Input of [`reseal_key_backup_v2`].
#[derive(Clone)]
pub struct FscpV2KeyBackupResealV2<'a> {
    /// Account owner (normalized by the orchestrator).
    pub owner_user_uuid: &'a str,
    /// `userUuid` the record belongs to.
    pub user_uuid: Uuid,
    /// Current passphrase that opens the stored record.
    pub old_passphrase: &'a str,
    /// New passphrase the record is sealed under.
    pub new_passphrase: &'a str,
    /// Fresh salt/KDF/nonce inputs for the new seal.
    pub seal: &'a BackupSealParamsV2,
    /// `updatedAt` of this write.
    pub updated_at: &'a str,
    /// Read-merge-write attempts; `None` uses the default budget.
    pub max_attempts: Option<u8>,
}

impl core::fmt::Debug for FscpV2KeyBackupResealV2<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2KeyBackupResealV2")
            .field("owner_user_uuid", &self.owner_user_uuid)
            .field("user_uuid", &self.user_uuid)
            .field("old_passphrase", &REDACTED)
            .field("new_passphrase", &REDACTED)
            .field("seal", &self.seal)
            .field("updated_at", &self.updated_at)
            .field("max_attempts", &self.max_attempts)
            .finish()
    }
}

/// Result of [`reseal_key_backup_v2`].
#[derive(Debug)]
#[non_exhaustive]
pub enum FscpV2KeyBackupResealOutcomeV2 {
    /// The same plaintext was re-sealed under the new passphrase.
    Resealed {
        /// New `backupRevision` written.
        backup_revision: u64,
    },
    /// No key backup exists on the server.
    Missing,
    /// The stored record could not be opened with the old passphrase.
    Unreadable(BackupOpenError),
}

/// Re-seal the stored key backup under a new passphrase without changing its
/// plaintext, epoch set or key ids (CAS revision + 1).
///
/// # Errors
///
/// [`FscpV2BackupError`] for transport/vault failures, a refused seal/merge or
/// exhausted CAS attempts.
pub async fn reseal_key_backup_v2<A, V>(
    api: &A,
    vault: &mut V,
    params: &FscpV2KeyBackupResealV2<'_>,
) -> Result<FscpV2KeyBackupResealOutcomeV2, FscpV2BackupError<V::Error>>
where
    A: FscpV2BackupApi,
    V: FscpV2BackupVault,
{
    let owner = normalize_owner(params.owner_user_uuid);
    if owner.is_empty() || params.new_passphrase.trim().is_empty() {
        return Err(FscpV2BackupError::Malformed("owner/passphrase"));
    }
    let attempts = params
        .max_attempts
        .unwrap_or(FSCP_V2_BACKUP_PUBLISH_ATTEMPTS)
        .max(1);
    let mut pin = vault
        .get_revision_pin(&owner)
        .await
        .map_err(FscpV2BackupError::Vault)?;

    for _attempt in 0..attempts {
        let Some(snapshot) = api.get_key_backup().await? else {
            return Ok(FscpV2KeyBackupResealOutcomeV2::Missing);
        };
        let record = match BackupRecordV2::from_json_v2(&snapshot.record) {
            Ok(record) => record,
            Err(error) => return Ok(FscpV2KeyBackupResealOutcomeV2::Unreadable(error)),
        };
        if let Some(pin) = &pin
            && let Err(error) = pin.check_backup(&record)
        {
            return Err(FscpV2BackupError::Sync(error));
        }
        let opened = match open_backup_v2(
            &snapshot.record,
            params.old_passphrase,
            &BackupOpenExpectationV2::any(params.user_uuid),
        ) {
            Ok(opened) => opened,
            Err(error) => return Ok(FscpV2KeyBackupResealOutcomeV2::Unreadable(error)),
        };
        let backup_revision = record
            .backup_revision
            .checked_add(1)
            .ok_or(FscpV2BackupError::Malformed("backupRevision"))?;
        let watermark_revision = (snapshot.watermark.primary_key_epoch_id
            == record.primary_key_epoch_id)
            .then_some(snapshot.watermark.last_backup_revision);
        if let BackupCasVerdictV2::RevisionBelowWatermark {
            watermark: server_watermark,
        } = decide_backup_put_v2(
            backup_revision,
            Some(record.backup_revision),
            watermark_revision,
        ) {
            return Err(FscpV2BackupError::Sync(
                BackupSyncError::RevisionBelowWatermark {
                    watermark: server_watermark,
                    found: backup_revision,
                },
            ));
        }
        let sealed = seal_backup_v2(&BackupSealInputV2 {
            plaintext: opened.plaintext(),
            passphrase: params.new_passphrase,
            user_uuid: params.user_uuid,
            backup_key_id: record.backup_key_id,
            backup_revision,
            epoch_set_revision: record.epoch_set_revision,
            seal: params.seal,
            created_at: &record.created_at,
            updated_at: params.updated_at,
        })?;
        let manifest = epoch_set_manifest_v2(opened.plaintext(), record.epoch_set_revision)
            .map_err(|_| FscpV2BackupError::Malformed("epochSetManifest"))?;
        match api.put_key_backup(&sealed.to_json_v2(), &manifest).await? {
            FscpV2BackupWriteOutcomeV2::Accepted(snapshot) => {
                let observed = match pin {
                    Some(pin) => pin.observe_backup(&sealed),
                    None => BackupRevisionPinV2::initial(
                        sealed.primary_key_epoch_id,
                        sealed.backup_revision,
                        0,
                        sealed.epoch_set_revision,
                    ),
                };
                vault
                    .put_revision_pin(&owner, &observed)
                    .await
                    .map_err(FscpV2BackupError::Vault)?;
                vault
                    .put_watermark(&owner, &snapshot.watermark)
                    .await
                    .map_err(FscpV2BackupError::Vault)?;
                return Ok(FscpV2KeyBackupResealOutcomeV2::Resealed { backup_revision });
            }
            FscpV2BackupWriteOutcomeV2::RevisionConflict { .. }
            | FscpV2BackupWriteOutcomeV2::Rejected(
                FscpV2BackupRejectReasonV2::MergeConflict
                | FscpV2BackupRejectReasonV2::ManifestMismatch,
            ) => {
                pin = vault
                    .get_revision_pin(&owner)
                    .await
                    .map_err(FscpV2BackupError::Vault)?;
            }
            FscpV2BackupWriteOutcomeV2::RevisionBelowWatermark { watermark } => {
                return Err(FscpV2BackupError::Sync(
                    BackupSyncError::RevisionBelowWatermark {
                        watermark,
                        found: sealed.backup_revision,
                    },
                ));
            }
            FscpV2BackupWriteOutcomeV2::Rejected(
                reason @ (FscpV2BackupRejectReasonV2::EpochMismatch
                | FscpV2BackupRejectReasonV2::IdentityConflict
                | FscpV2BackupRejectReasonV2::TooLarge
                | FscpV2BackupRejectReasonV2::KdfNotAllowed
                | FscpV2BackupRejectReasonV2::Unknown),
            ) => {
                return Err(match reason {
                    FscpV2BackupRejectReasonV2::EpochMismatch => {
                        FscpV2BackupError::Sync(BackupSyncError::EpochMismatch)
                    }
                    _ => FscpV2BackupError::Malformed("server refused the backup"),
                });
            }
        }
    }
    Err(FscpV2BackupError::Conflicted { attempts })
}

/// The locally built plaintext must already be on the authorized primary epoch
/// (D45); otherwise the write cannot succeed and the error is raised before any
/// `PUT`.
fn require_authorized_primary_v2<E>(
    plaintext: &Value,
    authorized_primary_key_epoch_id: Uuid,
) -> Result<(), FscpV2BackupError<E>>
where
    E: Error + 'static,
{
    let primary = backup_plaintext_primary_key_epoch_id_v2(plaintext)
        .map_err(|_| FscpV2BackupError::Malformed("primaryKeyEpochId"))?;
    if primary != authorized_primary_key_epoch_id {
        return Err(FscpV2BackupError::Sync(BackupSyncError::EpochMismatch));
    }
    Ok(())
}

/// Keep the larger revisions of two watermark views of the same epoch.
fn merge_watermark(
    stored: Option<BackupWatermarkV2>,
    server: BackupWatermarkV2,
) -> BackupWatermarkV2 {
    match stored {
        Some(stored) if stored.primary_key_epoch_id == server.primary_key_epoch_id => {
            BackupWatermarkV2 {
                primary_key_epoch_id: server.primary_key_epoch_id,
                last_backup_revision: stored.last_backup_revision.max(server.last_backup_revision),
                last_recovery_revision: stored
                    .last_recovery_revision
                    .max(server.last_recovery_revision),
            }
        }
        _ => server,
    }
}

// ---------------------------------------------------------------------------
// Recovery
// ---------------------------------------------------------------------------

/// How [`publish_recovery_backup_v2`] treats the current record (D33).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FscpV2RecoveryPublishModeV2 {
    /// Open the current record with the phrase and merge (multi-device).
    MergeCurrent,
    /// Replace the current record with a new `recoveryKeyId` (re-setup with a
    /// new phrase); the old id stops being served. The epoch set of the new
    /// record is `stored epochSetRevision + 1`: `epochSetRevision` is the
    /// commitment revision of the v2 primary epoch (§10.1/§10.2), not of the
    /// recovery key id, so the D22 pin must never see it go backwards.
    Rotate,
}

/// Input of [`publish_recovery_backup_v2`].
#[derive(Clone)]
pub struct FscpV2RecoveryBackupPublishV2<'a> {
    /// Account owner.
    pub owner_user_uuid: &'a str,
    /// `userUuid`.
    pub user_uuid: Uuid,
    /// This device.
    pub own_device_uuid: Uuid,
    /// `recoveryKeyId` to use for a new/rotated record.
    pub recovery_key_id: Uuid,
    /// User-held recovery phrase (validated by the host before this call).
    pub phrase: &'a str,
    /// Locally built and validated plaintext.
    pub plaintext: &'a Value,
    /// Salt/KDF/nonce inputs (recovery minimums).
    pub seal: &'a BackupSealParamsV2,
    /// Current primary epoch.
    pub authorized_primary_key_epoch_id: Uuid,
    /// `createdAt`.
    pub created_at: &'a str,
    /// `updatedAt`.
    pub updated_at: &'a str,
    /// Confirmed own-session deletions.
    pub confirmed_deletions: &'a [BackupSessionKeyV2],
    /// Rotation vs merge.
    pub mode: FscpV2RecoveryPublishModeV2,
    /// Attempts; `None` uses [`FSCP_V2_BACKUP_PUBLISH_ATTEMPTS`].
    pub max_attempts: Option<u8>,
}

impl core::fmt::Debug for FscpV2RecoveryBackupPublishV2<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2RecoveryBackupPublishV2")
            .field("owner_user_uuid", &self.owner_user_uuid)
            .field("user_uuid", &self.user_uuid)
            .field("own_device_uuid", &self.own_device_uuid)
            .field("recovery_key_id", &self.recovery_key_id)
            .field("phrase", &REDACTED)
            .field("plaintext", &REDACTED)
            .field("seal", &self.seal)
            .field(
                "authorized_primary_key_epoch_id",
                &self.authorized_primary_key_epoch_id,
            )
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .field("confirmed_deletions", &self.confirmed_deletions)
            .field("mode", &self.mode)
            .field("max_attempts", &self.max_attempts)
            .finish()
    }
}

/// Publish (create, update or rotate) the one current recovery record (D33).
///
/// # Errors
///
/// As [`publish_key_backup_v2`].
pub async fn publish_recovery_backup_v2<A, V, U>(
    api: &A,
    vault: &mut V,
    usage: &U,
    params: &FscpV2RecoveryBackupPublishV2<'_>,
) -> Result<FscpV2KeyBackupPublishOutcomeV2, FscpV2BackupError<V::Error>>
where
    A: FscpV2BackupApi,
    V: FscpV2BackupVault,
    U: BackupSessionUsageV2 + ?Sized,
{
    let owner = normalize_owner(params.owner_user_uuid);
    if owner.is_empty() {
        return Err(FscpV2BackupError::Malformed("owner"));
    }
    let attempts = params
        .max_attempts
        .unwrap_or(FSCP_V2_BACKUP_PUBLISH_ATTEMPTS)
        .max(1);
    let mut pin = vault
        .get_revision_pin(&owner)
        .await
        .map_err(FscpV2BackupError::Vault)?;
    let confirmed: std::collections::BTreeSet<BackupSessionKeyV2> =
        params.confirmed_deletions.iter().cloned().collect();

    for _attempt in 0..attempts {
        let snapshot = api.get_recovery_backup().await?;
        let mut merged_with_server = false;
        let watermark = snapshot.as_ref().map(|snapshot| snapshot.watermark);
        let (foreign, stored_revision, stored_epoch_set_revision, stored_key_id) = match snapshot {
            None => (None, None, 0, None),
            Some(snapshot) => {
                let record = match RecoveryRecordV2::from_json_v2(&snapshot.record) {
                    Ok(record) => record,
                    Err(error) => {
                        return Ok(FscpV2KeyBackupPublishOutcomeV2::StoredBackupUnreadable(
                            error,
                        ));
                    }
                };
                if let Some(pin) = &pin
                    && let Err(BackupSyncError::RevisionBelowPin { pinned, found, .. }) =
                        pin.check_recovery(&record)
                {
                    return Ok(FscpV2KeyBackupPublishOutcomeV2::StoredBackupBelowPin {
                        pinned,
                        found,
                    });
                }
                match params.mode {
                    // The stored epoch set revision is the client's floor: the
                    // rotation seals `stored + 1` (see the enum doc).
                    FscpV2RecoveryPublishModeV2::Rotate => (
                        None,
                        Some(record.recovery_revision),
                        record.epoch_set_revision,
                        Some(params.recovery_key_id),
                    ),
                    FscpV2RecoveryPublishModeV2::MergeCurrent => {
                        let opened = match open_recovery_v2(
                            &snapshot.record,
                            params.phrase,
                            &BackupOpenExpectationV2::any(params.user_uuid),
                        ) {
                            Ok(opened) => opened,
                            Err(error) => {
                                return Ok(
                                    FscpV2KeyBackupPublishOutcomeV2::StoredBackupUnreadable(error),
                                );
                            }
                        };
                        (
                            Some(opened.plaintext().clone()),
                            Some(record.recovery_revision),
                            record.epoch_set_revision,
                            Some(record.recovery_key_id),
                        )
                    }
                }
            }
        };

        let own = normalize_backup_plaintext_v2(params.plaintext)?;
        require_authorized_primary_v2(&own, params.authorized_primary_key_epoch_id)?;
        let (candidate, epoch_set_revision) = match &foreign {
            None => (own, stored_epoch_set_revision.saturating_add(1)),
            Some(foreign) => {
                merged_with_server = true;
                let merged = merge_backup_plaintext_v2(&BackupMergeInputV2 {
                    own_device_uuid: params.own_device_uuid,
                    own: &own,
                    foreign,
                    previous_epoch_set_revision: stored_epoch_set_revision,
                    authorized_primary_key_epoch_id: params.authorized_primary_key_epoch_id,
                })?;
                (merged.plaintext, merged.epoch_set_revision)
            }
        };

        let (plaintext, pruned_skipped_keys, pruned_unused_sessions, pruned_confirmed_sessions) =
            match plan_backup_write_v2(&candidate, params.own_device_uuid, &confirmed, usage)? {
                BackupWritePlanV2::Write {
                    plaintext,
                    pruned_skipped_keys,
                    pruned_unused_sessions,
                    pruned_confirmed_sessions,
                } => (
                    plaintext,
                    pruned_skipped_keys,
                    pruned_unused_sessions,
                    pruned_confirmed_sessions,
                ),
                BackupWritePlanV2::ConfirmationRequired { candidates, .. } => {
                    return Ok(FscpV2KeyBackupPublishOutcomeV2::ConfirmationRequired {
                        candidates,
                    });
                }
                BackupWritePlanV2::TooLarge { .. } => {
                    return Ok(FscpV2KeyBackupPublishOutcomeV2::TooLarge);
                }
            };

        let recovery_key_id = match params.mode {
            FscpV2RecoveryPublishModeV2::Rotate => params.recovery_key_id,
            FscpV2RecoveryPublishModeV2::MergeCurrent => {
                stored_key_id.unwrap_or(params.recovery_key_id)
            }
        };
        // §10.3: the watermark code precedes `revision_conflict`, and a
        // `recoveryRevision` of `stored + 1` cannot conflict by construction.
        let recovery_revision = next_backup_revision_v2(stored_revision);
        let watermark_revision = watermark
            .filter(|watermark| {
                watermark.primary_key_epoch_id == params.authorized_primary_key_epoch_id
            })
            .map(|watermark| watermark.last_recovery_revision);
        if let BackupCasVerdictV2::RevisionBelowWatermark {
            watermark: server_watermark,
        } = decide_backup_put_v2(recovery_revision, stored_revision, watermark_revision)
        {
            return Err(FscpV2BackupError::Sync(
                BackupSyncError::RevisionBelowWatermark {
                    watermark: server_watermark,
                    found: recovery_revision,
                },
            ));
        }
        let record = seal_recovery_v2(&RecoverySealInputV2 {
            plaintext: &plaintext,
            phrase: params.phrase,
            user_uuid: params.user_uuid,
            recovery_key_id,
            recovery_revision,
            epoch_set_revision,
            seal: params.seal,
            created_at: params.created_at,
            updated_at: params.updated_at,
        })?;

        match api.put_recovery_backup(&record.to_json_v2()).await? {
            FscpV2BackupWriteOutcomeV2::Accepted(snapshot) => {
                let observed = match pin {
                    Some(pin) => pin.observe_recovery(&record),
                    None => BackupRevisionPinV2::initial(
                        record.primary_key_epoch_id,
                        0,
                        record.recovery_revision,
                        record.epoch_set_revision,
                    ),
                };
                vault
                    .put_revision_pin(&owner, &observed)
                    .await
                    .map_err(FscpV2BackupError::Vault)?;
                vault
                    .put_watermark(&owner, &snapshot.watermark)
                    .await
                    .map_err(FscpV2BackupError::Vault)?;
                return Ok(FscpV2KeyBackupPublishOutcomeV2::Written {
                    backup_revision: record.recovery_revision,
                    epoch_set_revision: record.epoch_set_revision,
                    pruned_skipped_keys,
                    pruned_unused_sessions,
                    pruned_confirmed_sessions,
                    merged_with_server,
                });
            }
            FscpV2BackupWriteOutcomeV2::RevisionConflict { .. }
            | FscpV2BackupWriteOutcomeV2::Rejected(
                FscpV2BackupRejectReasonV2::MergeConflict
                | FscpV2BackupRejectReasonV2::ManifestMismatch,
            ) => {
                pin = vault
                    .get_revision_pin(&owner)
                    .await
                    .map_err(FscpV2BackupError::Vault)?;
            }
            FscpV2BackupWriteOutcomeV2::RevisionBelowWatermark { watermark } => {
                return Err(FscpV2BackupError::Sync(
                    BackupSyncError::RevisionBelowWatermark {
                        watermark,
                        found: record.recovery_revision,
                    },
                ));
            }
            FscpV2BackupWriteOutcomeV2::Rejected(reason) => {
                return Err(match reason {
                    FscpV2BackupRejectReasonV2::EpochMismatch => {
                        FscpV2BackupError::Sync(BackupSyncError::EpochMismatch)
                    }
                    _ => FscpV2BackupError::Malformed("server refused the recovery backup"),
                });
            }
        }
    }
    Err(FscpV2BackupError::Conflicted { attempts })
}

/// Restore a recovery backup with the user's phrase (D26/D33).
///
/// # Errors
///
/// [`FscpV2BackupError`] for a transport/vault failure or a malformed input.
pub async fn restore_recovery_backup_v2<A, V>(
    api: &A,
    vault: &mut V,
    params: &FscpV2BackupRestoreV2<'_>,
) -> Result<FscpV2RecoveryRestoreOutcomeV2, FscpV2BackupError<V::Error>>
where
    A: FscpV2BackupApi,
    V: FscpV2BackupVault,
{
    let owner = normalize_owner(params.owner_user_uuid);
    if owner.is_empty() {
        return Err(FscpV2BackupError::Malformed("owner"));
    }
    let Some(snapshot) = api.get_recovery_backup().await? else {
        return Ok(FscpV2RecoveryRestoreOutcomeV2::Missing);
    };
    let record = match RecoveryRecordV2::from_json_v2(&snapshot.record) {
        Ok(record) => record,
        Err(error) => return Ok(FscpV2RecoveryRestoreOutcomeV2::Unreadable(error)),
    };
    let pin = vault
        .get_revision_pin(&owner)
        .await
        .map_err(FscpV2BackupError::Vault)?;
    let stored_watermark = vault
        .get_watermark(&owner)
        .await
        .map_err(FscpV2BackupError::Vault)?;
    if let Err(error) = admit_recovery_on_fresh_install_v2(
        &record,
        params.current_primary_key_epoch_id,
        Some(&snapshot.watermark),
        pin.as_ref(),
    ) {
        return Ok(match error {
            BackupSyncError::EpochMismatch => FscpV2RecoveryRestoreOutcomeV2::EpochMismatch,
            BackupSyncError::RevisionBelowWatermark { watermark, found } => {
                FscpV2RecoveryRestoreOutcomeV2::RevisionBelowWatermark { watermark, found }
            }
            BackupSyncError::RevisionBelowPin {
                field,
                pinned,
                found,
            } => FscpV2RecoveryRestoreOutcomeV2::RevisionBelowPin {
                field,
                pinned,
                found,
            },
            // Fail closed on an unknown admission refusal.
            _ => FscpV2RecoveryRestoreOutcomeV2::EpochMismatch,
        });
    }
    let opened = match open_recovery_v2(
        &snapshot.record,
        params.passphrase,
        &BackupOpenExpectationV2::any(params.user_uuid),
    ) {
        Ok(opened) => opened,
        Err(error) => return Ok(FscpV2RecoveryRestoreOutcomeV2::Unreadable(error)),
    };
    let observed = match pin {
        Some(pin) => pin.observe_recovery(&record),
        None => BackupRevisionPinV2::initial(
            record.primary_key_epoch_id,
            0,
            record.recovery_revision,
            record.epoch_set_revision,
        ),
    };
    vault
        .put_revision_pin(&owner, &observed)
        .await
        .map_err(FscpV2BackupError::Vault)?;
    let watermark = merge_watermark(stored_watermark, snapshot.watermark);
    vault
        .put_watermark(&owner, &watermark)
        .await
        .map_err(FscpV2BackupError::Vault)?;
    Ok(FscpV2RecoveryRestoreOutcomeV2::Restored {
        opened: Box::new(opened),
        watermark,
    })
}

// ---------------------------------------------------------------------------
// unlock-complete.v2
// ---------------------------------------------------------------------------

/// Input of [`complete_unlock_v2`].
pub struct FscpV2UnlockCompleteV2<'a, S: ?Sized> {
    /// Backup opened on the recovering device; supplies the outer `keyBackup`
    /// and the recovered identity public halves.
    pub opened: &'a OpenedBackupV2,
    /// Reset/recovery session id from the challenge.
    pub reset_request_id: Uuid,
    /// Challenge id.
    pub challenge_id: Uuid,
    /// Epoch ids to recover; `None` recovers the whole record.
    pub recovered_key_epoch_ids: Option<&'a [Uuid]>,
    /// Idempotency key generated by the host.
    pub idempotency_key: Uuid,
    /// This device's server id (the pending recovery target).
    pub new_device_key_id: Uuid,
    /// This device's full active `UserDeviceKey` v2 bundle.
    pub new_device_key_bundle: &'a Value,
    /// Optional `recoveryUnlockToken` proof from `GET .../recovery-backup`.
    pub recovery_unlock_token: Option<&'a str>,
    /// Optional `trustedDeviceApprovalToken` proof from `approve` or the D2D envelope.
    pub trusted_device_approval_token: Option<&'a str>,
    /// Signer over the account identities unsealed by the host.
    pub signer: &'a S,
}

impl<S: ?Sized> core::fmt::Debug for FscpV2UnlockCompleteV2<'_, S> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2UnlockCompleteV2")
            .field("opened", &self.opened)
            .field("reset_request_id", &self.reset_request_id)
            .field("challenge_id", &self.challenge_id)
            .field("recovered_key_epoch_ids", &self.recovered_key_epoch_ids)
            .field("idempotency_key", &self.idempotency_key)
            .field("new_device_key_id", &self.new_device_key_id)
            .field("new_device_key_bundle", &self.new_device_key_bundle)
            .field(
                "recovery_unlock_token",
                &self.recovery_unlock_token.map(|_| "<redacted>"),
            )
            .field(
                "trusted_device_approval_token",
                &self.trusted_device_approval_token.map(|_| "<redacted>"),
            )
            .finish_non_exhaustive()
    }
}

/// A `POST .../unlock-complete` request body plus the values it was built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2UnlockCompleteRequestV2 {
    /// §10.3 body (`resetRequestId` … `newDeviceKeyBundle`).
    pub body: Value,
    /// Exact signed payload (already verified to bind `keyBackup`).
    pub payload: String,
    /// Recovered epoch ids, sorted.
    pub recovered_key_epoch_ids: Vec<String>,
}

/// Assemble and post `unlock-complete.v2`.
///
/// The signed payload is rebuilt from the outer `keyBackup` and the opened
/// plaintext and compared with what the signer signed before the request is
/// sent, so the outer-binding rule of §10.3 is enforced on the client too.
///
/// # Errors
///
/// [`FscpV2BackupError`] for a transport failure, a broken bundle (not
/// canonical JSON) or a payload that does not bind the record.
pub async fn complete_unlock_v2<A, S>(
    api: &A,
    params: &FscpV2UnlockCompleteV2<'_, S>,
) -> Result<Value, FscpV2BackupError<std::convert::Infallible>>
where
    A: FscpV2BackupApi,
    S: UnlockCompleteSignerV2 + ?Sized,
{
    let bundle_canonical = canonical_json_v2_bytes(params.new_device_key_bundle)
        .map_err(|_| FscpV2BackupError::Malformed("newDeviceKeyBundle"))?;
    let request = build_unlock_complete_v2(
        params.opened.record_json(),
        params.opened.plaintext(),
        params.reset_request_id,
        params.challenge_id,
        params.recovered_key_epoch_ids,
        &bundle_canonical,
        params.signer,
    )?;
    verify_unlock_complete_payload_v2(
        &request.assembly.payload,
        params.opened.record_json(),
        params.opened.plaintext(),
        params.reset_request_id,
        params.challenge_id,
        params.recovered_key_epoch_ids,
        &bundle_canonical,
    )?;

    let mut body = Map::new();
    body.insert(
        "resetRequestId".to_owned(),
        Value::String(params.reset_request_id.to_string()),
    );
    body.insert(
        "idempotencyKey".to_owned(),
        Value::String(params.idempotency_key.to_string()),
    );
    body.insert(
        "challengeId".to_owned(),
        Value::String(params.challenge_id.to_string()),
    );
    body.insert(
        "recoveredKeyEpochIds".to_owned(),
        Value::Array(
            request
                .assembly
                .recovered_key_epoch_ids
                .iter()
                .map(|id| Value::String(id.clone()))
                .collect(),
        ),
    );
    body.insert(
        "epochIdentityPublicKeys".to_owned(),
        Value::Array(request.assembly.epoch_identity_public_keys.clone()),
    );
    body.insert(
        "epochUnlockSignatures".to_owned(),
        Value::Array(request.epoch_unlock_signatures.clone()),
    );
    body.insert("keyBackup".to_owned(), request.key_backup.clone());
    body.insert(
        "newDeviceKeyId".to_owned(),
        Value::String(params.new_device_key_id.to_string()),
    );
    body.insert(
        "newDeviceKeyBundle".to_owned(),
        params.new_device_key_bundle.clone(),
    );
    if let Some(token) = params
        .recovery_unlock_token
        .map(str::trim)
        .filter(|token| !token.is_empty())
    {
        body.insert(
            "recoveryUnlockToken".to_owned(),
            Value::String(token.to_owned()),
        );
    }
    if let Some(token) = params
        .trusted_device_approval_token
        .map(str::trim)
        .filter(|token| !token.is_empty())
    {
        body.insert(
            "trustedDeviceApprovalToken".to_owned(),
            Value::String(token.to_owned()),
        );
    }
    let body = Value::Object(body);
    let response = api.put_unlock_complete(&body).await?;
    Ok(json!({
        "request": body,
        "response": response,
    }))
}
