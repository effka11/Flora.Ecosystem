//! Native password-based key-backup restore and passphrase rotation (`FCS2-5b`, bridge v12).
//!
//! Owner: `Flora.Client`. The kernel (`flora-client-fscp::v2_backup`) owns every admission,
//! seal and CAS decision. This module supplies the side effects over the host transport seam:
//!
//! - [`NativeV2BackupApi`] maps the §10.3 `GET`/`PUT .../key-backup` routes onto
//!   [`HostTransport`] operations (`keyBackup.get` / `keyBackup.put`), including the frozen
//!   `404`/`409`/`413`/`400` status mapping of the web adapter;
//! - [`restore_key_backup_v2_native`] opens the stored key backup with the user's account
//!   password, applies every recovered epoch to the bound [`NativeV2Stores`] and reports only
//!   the redacted outcome;
//! - [`rotate_key_backup_passphrase_v2_native`] re-seals the stored backup from the old account
//!   password to the new one after a password change.
//!
//! No password, key half or backup plaintext leaves the process: the outcomes carry only
//! closed refusal codes or counters.

use std::future::Future;

use flora_client::TransportError;

use flora_client_fscp::v2_backup::{
    BackupSealParamsV2, BackupSyncError, BackupWatermarkV2, FscpV2BackupApi, FscpV2BackupError,
    FscpV2BackupRejectReasonV2, FscpV2BackupRestoreV2, FscpV2BackupSnapshotV2,
    FscpV2BackupWriteOutcomeV2, FscpV2KeyBackupResealOutcomeV2, FscpV2KeyBackupResealV2,
    FscpV2KeyBackupRestoreOutcomeV2, reseal_key_backup_v2, restore_key_backup_v2,
};
use flora_client_fscp::v2_d2d::{D2dEpochMaterialV2, FscpV2D2dRecoveryVault};
use flora_client_fscp::v2_material::FscpV2DeviceMaterialV2;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::fscp_v2::{NativeV2StoreError, NativeV2Stores};
use crate::fscp_v2_bootstrap::NativeV2SecureRandom;
use crate::rng::NativeCryptoRng;
use crate::transport::{
    FscpTransportFailure, FscpTransportOperation, FscpTransportResponse, HostTransport,
    device_request_proof_for_operation,
};

/// Closed refusal vocabulary of a native backup restore or rotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NativeV2BackupRefusal {
    /// The stored record could not be opened (wrong password, v1 or tampering).
    Unreadable,
    /// The record revision is below the server watermark (D26).
    RevisionBelowWatermark,
    /// The record revision is below the sealed pin (D22).
    RevisionBelowPin,
    /// The record belongs to another primary epoch (D26/D35).
    EpochMismatch,
    /// A CAS/merge conflict could not be resolved within the publish budget.
    RevisionConflict,
    /// The local plan, manifest or backup plaintext was malformed.
    Malformed,
    /// The store holds no matching v2 device material for the restore target.
    DeviceMaterial,
    /// A future/unknown refusal this build cannot classify.
    Unknown,
}

/// Outcome of [`restore_key_backup_v2_native`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum NativeV2BackupRestoreOutcome {
    /// The backup opened and its epochs were applied to the store.
    Restored {
        /// Number of recovered epochs applied.
        epochs_applied: usize,
    },
    /// No key backup record exists for the owner.
    Missing,
    /// The kernel or store refused the restore.
    Rejected(NativeV2BackupRefusal),
}

/// Outcome of [`rotate_key_backup_passphrase_v2_native`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NativeV2BackupRotateOutcome {
    /// The record was re-sealed under the new passphrase.
    Rotated {
        /// New `backupRevision` written.
        backup_revision: u64,
    },
    /// No key backup record exists for the owner.
    Missing,
    /// The kernel or store refused the rotation.
    Rejected(NativeV2BackupRefusal),
}

/// Failure of a native backup operation before a typed outcome exists.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum NativeV2BackupError {
    /// The bound store refused the operation.
    #[error(transparent)]
    Store(#[from] NativeV2StoreError),
    /// The host transport failed or returned an unexpected status/body.
    #[error(transparent)]
    Transport(#[from] TransportError),
    /// The store owner or seal input was malformed.
    #[error("native FCS-2 backup: {0}")]
    Malformed(&'static str),
    /// The fail-closed OS entropy source failed.
    #[error("native FCS-2 backup: random source failed")]
    Random,
}

/// [`FscpV2BackupApi`] over one [`HostTransport`].
struct NativeV2BackupApi<'a, T: HostTransport + ?Sized> {
    transport: &'a T,
    /// Stored device material that signs the per-request proof, when the device is known.
    material: Option<&'a FscpV2DeviceMaterialV2>,
}

impl<'a, T: HostTransport + ?Sized> NativeV2BackupApi<'a, T> {
    fn new(transport: &'a T, material: Option<&'a FscpV2DeviceMaterialV2>) -> Self {
        Self {
            transport,
            material,
        }
    }

    async fn request(
        &self,
        operation: FscpTransportOperation,
        body: Option<&Value>,
    ) -> Result<FscpTransportResponse, TransportError> {
        let proof = self
            .material
            .and_then(|material| device_request_proof_for_operation(material, operation));
        self.transport
            .request_with_proof(operation, None, body, proof.as_ref())
            .await
            .map_err(map_transport_failure)
    }
}

fn map_transport_failure(failure: FscpTransportFailure) -> TransportError {
    match failure {
        FscpTransportFailure::Network => TransportError::Network,
        FscpTransportFailure::Timeout => TransportError::Deadline,
        FscpTransportFailure::Protocol => TransportError::Protocol,
    }
}

fn parse_backup_snapshot(body: &Value) -> Result<FscpV2BackupSnapshotV2, TransportError> {
    let object = body.as_object().ok_or(TransportError::Protocol)?;
    let record = object
        .get("keyBackup")
        .filter(|value| value.is_object())
        .cloned()
        .ok_or(TransportError::Protocol)?;
    let watermark = object
        .get("watermark")
        .and_then(Value::as_object)
        .ok_or(TransportError::Protocol)?;
    let primary_key_epoch_id = watermark
        .get("primaryKeyEpochId")
        .and_then(Value::as_str)
        .and_then(|raw| Uuid::parse_str(raw).ok())
        .ok_or(TransportError::Protocol)?;
    let last_backup_revision = watermark
        .get("lastBackupRevision")
        .and_then(Value::as_u64)
        .ok_or(TransportError::Protocol)?;
    let last_recovery_revision = watermark
        .get("lastRecoveryRevision")
        .and_then(Value::as_u64)
        .ok_or(TransportError::Protocol)?;
    Ok(FscpV2BackupSnapshotV2 {
        record,
        watermark: BackupWatermarkV2 {
            primary_key_epoch_id,
            last_backup_revision,
            last_recovery_revision,
        },
    })
}

fn parse_put_watermark(key_backup: &Value) -> Result<BackupWatermarkV2, TransportError> {
    let primary_key_epoch_id = key_backup
        .get("primaryKeyEpochId")
        .and_then(Value::as_str)
        .and_then(|raw| Uuid::parse_str(raw).ok())
        .ok_or(TransportError::Protocol)?;
    let last_backup_revision = key_backup
        .get("backupRevision")
        .and_then(Value::as_u64)
        .ok_or(TransportError::Protocol)?;
    Ok(BackupWatermarkV2 {
        primary_key_epoch_id,
        last_backup_revision,
        last_recovery_revision: 0,
    })
}

impl<T: HostTransport + ?Sized> FscpV2BackupApi for NativeV2BackupApi<'_, T> {
    fn get_key_backup(
        &self,
    ) -> impl Future<Output = Result<Option<FscpV2BackupSnapshotV2>, TransportError>> {
        async move {
            let response = self
                .request(FscpTransportOperation::KeyBackupGet, None)
                .await?;
            match response.status {
                404 => Ok(None),
                200..=299 => {
                    let body = response.body.as_deref().unwrap_or("");
                    let value: Value =
                        serde_json::from_str(body).map_err(|_| TransportError::Protocol)?;
                    parse_backup_snapshot(&value).map(Some)
                }
                status => Err(TransportError::status(status)),
            }
        }
    }

    fn put_key_backup(
        &self,
        key_backup: &Value,
        epoch_set_manifest: &Value,
    ) -> impl Future<Output = Result<FscpV2BackupWriteOutcomeV2, TransportError>> {
        let payload = json!({
            "keyBackup": key_backup,
            "epochSetManifest": epoch_set_manifest,
        });
        async move {
            let response = self
                .request(FscpTransportOperation::KeyBackupPut, Some(&payload))
                .await?;
            match response.status {
                200..=299 => {
                    let watermark = parse_put_watermark(key_backup)?;
                    Ok(FscpV2BackupWriteOutcomeV2::Accepted(
                        FscpV2BackupSnapshotV2 {
                            record: key_backup.clone(),
                            watermark,
                        },
                    ))
                }
                409 => Ok(FscpV2BackupWriteOutcomeV2::RevisionConflict { stored_revision: 0 }),
                413 => Ok(FscpV2BackupWriteOutcomeV2::Rejected(
                    FscpV2BackupRejectReasonV2::TooLarge,
                )),
                400 => Ok(FscpV2BackupWriteOutcomeV2::Rejected(
                    FscpV2BackupRejectReasonV2::KdfNotAllowed,
                )),
                status => Err(TransportError::status(status)),
            }
        }
    }

    fn get_recovery_backup(
        &self,
    ) -> impl Future<Output = Result<Option<FscpV2BackupSnapshotV2>, TransportError>> {
        async { Err(TransportError::Protocol) }
    }

    fn put_recovery_backup(
        &self,
        _recovery_backup: &Value,
    ) -> impl Future<Output = Result<FscpV2BackupWriteOutcomeV2, TransportError>> {
        async { Err(TransportError::Protocol) }
    }

    fn put_unlock_complete(
        &self,
        _request: &Value,
    ) -> impl Future<Output = Result<Value, TransportError>> {
        async { Err(TransportError::Protocol) }
    }
}

/// Map a kernel backup error onto the closed refusal vocabulary; transport and store failures
/// stay errors so the FFI reports a generic retryable command failure.
fn classify_backup_error(
    error: FscpV2BackupError<NativeV2StoreError>,
) -> Result<NativeV2BackupRefusal, NativeV2BackupError> {
    match error {
        FscpV2BackupError::Transport(error) => Err(NativeV2BackupError::Transport(error)),
        FscpV2BackupError::Vault(error) => Err(NativeV2BackupError::Store(error)),
        FscpV2BackupError::Malformed(_) => Ok(NativeV2BackupRefusal::Malformed),
        FscpV2BackupError::Conflicted { .. } => Ok(NativeV2BackupRefusal::RevisionConflict),
        FscpV2BackupError::Open(_) => Ok(NativeV2BackupRefusal::Unreadable),
        FscpV2BackupError::Sync(error) => Ok(classify_sync_error(error)),
        // `FscpV2BackupError` is non-exhaustive: a future refusal is reported as `unknown`.
        _ => Ok(NativeV2BackupRefusal::Unknown),
    }
}

fn classify_sync_error(error: BackupSyncError) -> NativeV2BackupRefusal {
    match error {
        BackupSyncError::EpochMismatch => NativeV2BackupRefusal::EpochMismatch,
        BackupSyncError::RevisionBelowWatermark { .. } => {
            NativeV2BackupRefusal::RevisionBelowWatermark
        }
        BackupSyncError::RevisionBelowPin { .. } => NativeV2BackupRefusal::RevisionBelowPin,
        BackupSyncError::RevisionConflict { .. } => NativeV2BackupRefusal::RevisionConflict,
        _ => NativeV2BackupRefusal::Unknown,
    }
}

/// Restore the account key backup with the account password and apply every recovered epoch.
///
/// The store must already hold v2 device material for `primary_key_epoch_id` (the new device's
/// own keys). The store's account identity for that epoch is replaced by the recovered one and
/// the revision pin/watermark are persisted by the kernel.
///
/// # Errors
///
/// [`NativeV2BackupError`] for a transport or store failure, or a malformed owner/plaintext.
pub async fn restore_key_backup_v2_native<T>(
    store: &mut NativeV2Stores,
    transport: &T,
    password: &str,
    primary_key_epoch_id: Uuid,
) -> Result<NativeV2BackupRestoreOutcome, NativeV2BackupError>
where
    T: HostTransport + ?Sized,
{
    let owner = store.owner_norm().to_owned();
    let user_uuid = Uuid::parse_str(&owner).map_err(|_| NativeV2BackupError::Malformed("owner"))?;
    let Some(material) = store.device_material()? else {
        return Ok(NativeV2BackupRestoreOutcome::Rejected(
            NativeV2BackupRefusal::DeviceMaterial,
        ));
    };
    if material.key_epoch_id() != primary_key_epoch_id {
        return Ok(NativeV2BackupRestoreOutcome::Rejected(
            NativeV2BackupRefusal::DeviceMaterial,
        ));
    }
    let api = NativeV2BackupApi::new(transport, Some(material.as_ref()));
    let outcome = restore_key_backup_v2(
        &api,
        store,
        &FscpV2BackupRestoreV2 {
            owner_user_uuid: &owner,
            user_uuid,
            passphrase: password,
            current_primary_key_epoch_id: primary_key_epoch_id,
        },
    )
    .await;
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(error) => {
            return classify_backup_error(error).map(NativeV2BackupRestoreOutcome::Rejected);
        }
    };
    match outcome {
        FscpV2KeyBackupRestoreOutcomeV2::Restored { opened, .. } => {
            let epochs = match D2dEpochMaterialV2::from_backup_plaintext_v2(opened.plaintext()) {
                Ok(epochs) => epochs,
                Err(_) => {
                    return Ok(NativeV2BackupRestoreOutcome::Rejected(
                        NativeV2BackupRefusal::Malformed,
                    ));
                }
            };
            let epochs_applied = epochs.len();
            match store.apply_recovered_epochs(&owner, &epochs).await {
                Ok(()) => Ok(NativeV2BackupRestoreOutcome::Restored { epochs_applied }),
                Err(NativeV2StoreError::MalformedRecoveredD2d) => Ok(
                    NativeV2BackupRestoreOutcome::Rejected(NativeV2BackupRefusal::Malformed),
                ),
                Err(NativeV2StoreError::MissingDeviceMaterial) => Ok(
                    NativeV2BackupRestoreOutcome::Rejected(NativeV2BackupRefusal::DeviceMaterial),
                ),
                Err(error) => Err(NativeV2BackupError::Store(error)),
            }
        }
        FscpV2KeyBackupRestoreOutcomeV2::Missing => Ok(NativeV2BackupRestoreOutcome::Missing),
        FscpV2KeyBackupRestoreOutcomeV2::RevisionBelowWatermark { .. } => Ok(
            NativeV2BackupRestoreOutcome::Rejected(NativeV2BackupRefusal::RevisionBelowWatermark),
        ),
        FscpV2KeyBackupRestoreOutcomeV2::RevisionBelowPin { .. } => Ok(
            NativeV2BackupRestoreOutcome::Rejected(NativeV2BackupRefusal::RevisionBelowPin),
        ),
        FscpV2KeyBackupRestoreOutcomeV2::EpochMismatch => Ok(
            NativeV2BackupRestoreOutcome::Rejected(NativeV2BackupRefusal::EpochMismatch),
        ),
        FscpV2KeyBackupRestoreOutcomeV2::Unreadable(_) => Ok(
            NativeV2BackupRestoreOutcome::Rejected(NativeV2BackupRefusal::Unreadable),
        ),
        // `FscpV2KeyBackupRestoreOutcomeV2` is non-exhaustive.
        _ => Ok(NativeV2BackupRestoreOutcome::Rejected(
            NativeV2BackupRefusal::Unknown,
        )),
    }
}

/// Re-seal the stored key backup under a new account password without changing its plaintext.
///
/// # Errors
///
/// [`NativeV2BackupError`] for a transport or store failure, malformed owner/input or a failed
/// random source.
pub async fn rotate_key_backup_passphrase_v2_native<T>(
    store: &mut NativeV2Stores,
    transport: &T,
    old_password: &str,
    new_password: &str,
    updated_at: &str,
) -> Result<NativeV2BackupRotateOutcome, NativeV2BackupError>
where
    T: HostTransport + ?Sized,
{
    let owner = store.owner_norm().to_owned();
    let user_uuid = Uuid::parse_str(&owner).map_err(|_| NativeV2BackupError::Malformed("owner"))?;
    if new_password.trim().is_empty() {
        return Ok(NativeV2BackupRotateOutcome::Rejected(
            NativeV2BackupRefusal::Malformed,
        ));
    }
    let mut rng = NativeV2SecureRandom(NativeCryptoRng);
    let seal =
        BackupSealParamsV2::generate_backup(&mut rng).map_err(|_| NativeV2BackupError::Random)?;
    let material = store.device_material()?;
    let api = NativeV2BackupApi::new(transport, material.as_deref());
    let outcome = reseal_key_backup_v2(
        &api,
        store,
        &FscpV2KeyBackupResealV2 {
            owner_user_uuid: &owner,
            user_uuid,
            old_passphrase: old_password,
            new_passphrase: new_password,
            seal: &seal,
            updated_at,
            max_attempts: None,
        },
    )
    .await;
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(error) => {
            return classify_backup_error(error).map(NativeV2BackupRotateOutcome::Rejected);
        }
    };
    match outcome {
        FscpV2KeyBackupResealOutcomeV2::Resealed { backup_revision } => {
            Ok(NativeV2BackupRotateOutcome::Rotated { backup_revision })
        }
        FscpV2KeyBackupResealOutcomeV2::Missing => Ok(NativeV2BackupRotateOutcome::Missing),
        FscpV2KeyBackupResealOutcomeV2::Unreadable(_) => Ok(NativeV2BackupRotateOutcome::Rejected(
            NativeV2BackupRefusal::Unreadable,
        )),
        // `FscpV2KeyBackupResealOutcomeV2` is non-exhaustive.
        _ => Ok(NativeV2BackupRotateOutcome::Rejected(
            NativeV2BackupRefusal::Unknown,
        )),
    }
}
