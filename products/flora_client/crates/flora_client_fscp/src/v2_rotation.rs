//! FCS-2 normal epoch rotation orchestration (`FCS2-3a-3`).
//!
//! The I/O-free kernel (`fscp_client::v2::epoch_rotation`) owns every byte:
//! the new active genesis bundle with both hybrid signatures, the single-epoch
//! backup plaintext, the sealed record check, the exact §3.7 `POST .../epochs`
//! body and the local reset plan. This module owns the side effects those
//! decisions need, as named ports, exactly like [`crate::v2`] and
//! [`crate::v2_backup`]:
//!
//! - [`FscpV2EpochApi`] — `POST .../epochs`, with the §16 `code` mapped onto
//!   [`EpochRotationRejectV2`] by the host adapter;
//! - [`FscpV2RotationVault`] — the sealed memory between the request and the
//!   apply: the exact body and the new epoch's private halves are persisted
//!   **before** the first POST, so a transport failure, a crash, or a lost
//!   response can be retried with the same idempotency key and the same bytes,
//!   and [`FscpV2RotationVault::apply_rotation`] then atomically stores the new
//!   epoch and drops the previous one.
//!
//! # Why the previous epoch must be dropped
//!
//! §3.7 starts its backup and watermark at revision `1` and does **not** copy
//! the previous epoch's root key or identity into the new plaintext: the old
//! history stays encrypted under keys this device no longer has. A vault that
//! keeps the old epoch material would silently contradict that promise, which is
//! why the reset is a single port call that names the previous epoch.
//!
//! # Retry contract
//!
//! The request is idempotent on `(idempotencyKey, body)`: an exact replay is a
//! stored result (`204`). [`rotate_epoch_v2`] persists the pending rotation
//! before it sends anything; [`retry_pending_epoch_rotation_v2`] re-sends those
//! exact bytes after a transport failure or a retryable refusal and still applies
//! the reset exactly once. A **terminal** refusal (`409 not_allowed`) drops the
//! pending attempt; a retryable one keeps it, and
//! [`discard_pending_epoch_rotation_v2`] is the explicit reset when the proof
//! itself must be renewed. No refusal ever touches the local epoch.

use std::error::Error;
use std::future::Future;

use flora_client::TransportError;
use fscp_client::v2::{
    BackupSealError, BackupSealInputV2, BackupSealParamsV2, EpochRotationErrorV2,
    EpochRotationRejectV2, EpochRotationResetV2, EpochRotationSignerV2,
    FSCP_V2_ROTATION_BACKUP_REVISION, FSCP_V2_ROTATION_EPOCH_SET_REVISION, RotationBackupInputV2,
    RotationDevicePublicKeysV2, RotationPlanV2, build_rotation_backup_plaintext_v2,
    build_rotation_device_bundle_v2, build_rotation_request_v2, rotation_reset_plan_v2,
    seal_backup_v2,
};
use fscp_crypto::v2::RootKey;
use serde_json::Value;
use uuid::Uuid;
use zeroize::Zeroizing;

// The identity payload a platform adapter must name to rebuild a persisted
// [`FscpV2PendingRotationV2`] (the vault port returns it by value); re-exported
// so adapters reach the kernel through this orchestration crate instead of
// adding a direct `fscp-client` edge (`next_architecture.md` §8.1).
pub use fscp_client::v2::BackupAccountIdentityKeysV2;

use crate::keys::normalize_owner;
use crate::v2::{FscpV2StoredDeviceRecord, FscpV2StoredDeviceStatus};

const REDACTED: &str = "<redacted>";

// ---------------------------------------------------------------------------
// Ports
// ---------------------------------------------------------------------------

/// Verdict of one `POST .../epochs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpV2EpochPostOutcomeV2 {
    /// `204`: the epoch was created, or the exact replay returned its stored
    /// result. Both mean the same thing to the client.
    Accepted,
    /// A refused rotation, classified from the §16 `code` by the adapter.
    Rejected(EpochRotationRejectV2),
}

/// `POST .../epochs` (§3.7).
///
/// The host owns auth, the fresh recovery session binding, CSRF, rate limits
/// and the code→[`EpochRotationRejectV2`] mapping; this trait never sees an HTTP
/// detail. A transport failure must be returned as [`TransportError`] so the
/// caller can retry the persisted body.
pub trait FscpV2EpochApi {
    /// Post the exact §3.7 body.
    ///
    /// # Errors
    ///
    /// Returns [`TransportError`] when the call fails at the transport layer.
    fn post_epochs(
        &self,
        body: &Value,
    ) -> impl Future<Output = Result<FscpV2EpochPostOutcomeV2, TransportError>>;
}

/// The new epoch's private material, sealed by the host on persist.
///
/// The halves are plaintext in memory only (the caller already borrows them to
/// build and seal the backup); the vault seals them before the first POST and
/// never persists them as-is (D38).
pub struct FscpV2RotationEpochMaterialV2 {
    /// New primary epoch.
    pub key_epoch_id: Uuid,
    /// New epoch root key.
    pub root_key: RootKey,
    /// Account identity Ed25519 public half.
    pub ed25519_public_key: [u8; 32],
    /// Account identity ML-DSA-65 public half.
    pub ml_dsa_65_public_key: Vec<u8>,
    ed25519_private_key: Zeroizing<Vec<u8>>,
    ml_dsa_65_private_key: Zeroizing<Vec<u8>>,
}

impl FscpV2RotationEpochMaterialV2 {
    /// Copy the caller's borrowed material into the pending record.
    ///
    /// # Errors
    ///
    /// [`EpochRotationErrorV2::Malformed`] when the Ed25519 public half is not
    /// 32 bytes.
    pub fn new(
        key_epoch_id: Uuid,
        root_key: RootKey,
        identity: &BackupAccountIdentityKeysV2<'_>,
    ) -> Result<Self, EpochRotationErrorV2> {
        let ed25519_public_key: [u8; 32] = identity
            .ed25519_public_key
            .try_into()
            .map_err(|_| EpochRotationErrorV2::Malformed("identity.ed25519"))?;
        Ok(Self {
            key_epoch_id,
            root_key,
            ed25519_public_key,
            ml_dsa_65_public_key: identity.ml_dsa65_public_key.to_vec(),
            ed25519_private_key: Zeroizing::new(identity.ed25519_private_key.to_vec()),
            ml_dsa_65_private_key: Zeroizing::new(identity.ml_dsa65_private_key.to_vec()),
        })
    }

    /// Account identity Ed25519 private half.
    #[must_use]
    pub fn ed25519_private_key(&self) -> &[u8] {
        &self.ed25519_private_key
    }

    /// Account identity ML-DSA-65 private half.
    #[must_use]
    pub fn ml_dsa_65_private_key(&self) -> &[u8] {
        &self.ml_dsa_65_private_key
    }
}

impl core::fmt::Debug for FscpV2RotationEpochMaterialV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2RotationEpochMaterialV2")
            .field("key_epoch_id", &self.key_epoch_id)
            .field("root_key", &REDACTED)
            .field("ed25519_public_key", &REDACTED)
            .field("ml_dsa_65_public_key", &REDACTED)
            .field("ed25519_private_key", &REDACTED)
            .field("ml_dsa_65_private_key", &REDACTED)
            .finish()
    }
}

/// One rotation persisted before the first POST.
///
/// Everything needed to finish the rotation after a restart lives here: the
/// exact body, the reset plan, the new device bundle and the encrypted-at-rest
/// epoch material. A different `(newKeyEpochId, idempotencyKey)` while this
/// record exists is refused, so two rotations never race on one account.
pub struct FscpV2PendingRotationV2 {
    /// New primary epoch.
    pub new_key_epoch_id: Uuid,
    /// Idempotency key of the persisted body.
    pub idempotency_key: Uuid,
    /// Exact §3.7 body to re-send unchanged.
    pub body: Value,
    /// Local reset to apply on success.
    pub reset: EpochRotationResetV2,
    /// New genesis device record (`active`).
    pub new_device: FscpV2StoredDeviceRecord,
    /// New epoch material, sealed by the vault on persist.
    pub epoch_material: FscpV2RotationEpochMaterialV2,
}

impl core::fmt::Debug for FscpV2PendingRotationV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2PendingRotationV2")
            .field("new_key_epoch_id", &self.new_key_epoch_id)
            .field("idempotency_key", &self.idempotency_key)
            .field("reset", &self.reset)
            .field("new_device", &self.new_device)
            .field("epoch_material", &self.epoch_material)
            .finish()
    }
}

/// One accepted rotation, ready for the atomic local apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2AppliedRotationV2 {
    /// Reset plan returned by the kernel.
    pub reset: EpochRotationResetV2,
    /// New genesis device record (`active`).
    pub new_device: FscpV2StoredDeviceRecord,
}

/// Sealed-vault side of the rotation.
///
/// [`apply_rotation`](Self::apply_rotation) is one transaction: store the epoch
/// material persisted with [`put_pending_rotation`](Self::put_pending_rotation),
/// write the new device record, write the revision pin and the watermark, and
/// drop every identity/session/replay/outbox/backup memory scoped to the
/// previous epoch. After it returns `Ok`, no message of the previous epoch can
/// be decrypted with local material.
pub trait FscpV2RotationVault {
    /// Store failure.
    type Error: Error + 'static;

    /// Persisted rotation for `owner_norm`, if any.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the vault cannot be read.
    fn get_pending_rotation(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<FscpV2PendingRotationV2>, Self::Error>>;

    /// Persist the rotation (with sealed epoch material) before the first POST.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the vault cannot be written; nothing may be
    /// sent in that case.
    fn put_pending_rotation(
        &mut self,
        owner_norm: &str,
        pending: &FscpV2PendingRotationV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Drop the pending record after success or a terminal refusal.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the vault cannot be written.
    fn clear_pending_rotation(
        &mut self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Apply the accepted rotation atomically (see the trait docs).
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the transaction fails; nothing is applied.
    fn apply_rotation(
        &mut self,
        owner_norm: &str,
        applied: &FscpV2AppliedRotationV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;
}

// ---------------------------------------------------------------------------
// Errors and outcome
// ---------------------------------------------------------------------------

/// Failure of the rotation orchestration.
///
/// `E` is the host vault error: production adapters implement the vault on one
/// sealed store, so one error type covers it.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2RotationError<E>
where
    E: Error + 'static,
{
    /// The transport failed; the pending body may be retried as-is.
    #[error(transparent)]
    Transport(#[from] TransportError),
    /// The sealed vault failed.
    #[error(transparent)]
    Vault(E),
    /// The local plan or the new bundle/backup failed §3.7 validation.
    #[error(transparent)]
    Rotation(#[from] EpochRotationErrorV2),
    /// The new epoch backup could not be sealed.
    #[error(transparent)]
    Backup(#[from] BackupSealError),
    /// The owner id is empty or a required id is missing.
    #[error("FCS-2 rotation: {0}")]
    Malformed(&'static str),
    /// A different rotation is already persisted for this owner.
    #[error("FCS-2 rotation: another rotation is already pending")]
    PendingRotationConflict,
    /// There is no persisted rotation to retry.
    #[error("FCS-2 rotation: no pending rotation")]
    NoPendingRotation,
}

/// Result of a successful (or idempotently replayed) request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpV2EpochRotationOutcomeV2 {
    /// The server created the epoch; the local reset was applied.
    Rotated {
        /// New primary epoch.
        new_key_epoch_id: Uuid,
    },
    /// The server refused the rotation; nothing local changed.
    Rejected(EpochRotationRejectV2),
}

// ---------------------------------------------------------------------------
// Plan and orchestration
// ---------------------------------------------------------------------------

/// Everything one rotation needs from the host.
pub struct FscpV2EpochRotationV2<'a, S: ?Sized> {
    /// Account owner (normalized by the orchestrator).
    pub owner_user_uuid: &'a str,
    /// `userUuid` the epoch belongs to.
    pub user_uuid: Uuid,
    /// Current v2 primary epoch that becomes `locked`.
    pub previous_primary_key_epoch_id: Uuid,
    /// New primary epoch.
    pub new_key_epoch_id: Uuid,
    /// Caller-generated idempotency key; retries must reuse it.
    pub idempotency_key: Uuid,
    /// Explicit UI confirmation of the data-loss message (§3.7).
    pub ux_confirmation_id: Uuid,
    /// Fresh account-recovery session (D29).
    pub account_recovery_session_id: Uuid,
    /// New epoch account identity private and public halves.
    pub identity: BackupAccountIdentityKeysV2<'a>,
    /// New epoch root key.
    pub root_key: &'a RootKey,
    /// Public halves of the new genesis device.
    pub device: &'a RotationDevicePublicKeysV2<'a>,
    /// Host signer over the two §3.2 preimages.
    pub signer: &'a S,
    /// Client-only backup passphrase (D40).
    pub passphrase: &'a str,
    /// Salt/KDF/nonce of the rotation backup.
    pub seal: &'a BackupSealParamsV2,
    /// `backupKeyId` of a new record.
    pub backup_key_id: Uuid,
    /// `createdAt` of the new record.
    pub created_at: &'a str,
    /// `updatedAt` of this write.
    pub updated_at: &'a str,
}

impl<S: ?Sized> core::fmt::Debug for FscpV2EpochRotationV2<'_, S> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2EpochRotationV2")
            .field("owner_user_uuid", &self.owner_user_uuid)
            .field("user_uuid", &self.user_uuid)
            .field(
                "previous_primary_key_epoch_id",
                &self.previous_primary_key_epoch_id,
            )
            .field("new_key_epoch_id", &self.new_key_epoch_id)
            .field("idempotency_key", &self.idempotency_key)
            .field("ux_confirmation_id", &self.ux_confirmation_id)
            .field("account_recovery_session_id", &REDACTED)
            .field("identity", &REDACTED)
            .field("root_key", &REDACTED)
            .field("device_uuid", &self.device.device_uuid)
            .field("passphrase", &REDACTED)
            .field("seal", &self.seal)
            .field("backup_key_id", &self.backup_key_id)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .finish_non_exhaustive()
    }
}

/// Create the new epoch: build, seal, persist, POST and apply.
///
/// The pending rotation is persisted before the first request, so an exact
/// retry after [`FscpV2RotationError::Transport`] goes through
/// [`retry_pending_epoch_rotation_v2`]. If a pending rotation with the same
/// `(newKeyEpochId, idempotencyKey)` already exists, this call finishes that one
/// instead of rebuilding (useful when the caller reruns after a crash).
///
/// # Errors
///
/// [`FscpV2RotationError`] for a malformed plan, a build/seal failure, a vault
/// failure, a different pending rotation, or a transport failure (the pending
/// body is kept for the retry).
pub async fn rotate_epoch_v2<A, V, S>(
    api: &A,
    vault: &mut V,
    params: &FscpV2EpochRotationV2<'_, S>,
) -> Result<FscpV2EpochRotationOutcomeV2, FscpV2RotationError<V::Error>>
where
    A: FscpV2EpochApi,
    V: FscpV2RotationVault,
    S: EpochRotationSignerV2 + ?Sized,
{
    let owner = normalize_owner(params.owner_user_uuid);
    if owner.is_empty() {
        return Err(FscpV2RotationError::Malformed("owner"));
    }
    if params.idempotency_key.is_nil()
        || params.new_key_epoch_id.is_nil()
        || params.previous_primary_key_epoch_id.is_nil()
        || params.ux_confirmation_id.is_nil()
    {
        return Err(FscpV2RotationError::Malformed("ids"));
    }
    if params.account_recovery_session_id.is_nil() {
        return Err(EpochRotationErrorV2::RecoverySessionRequired.into());
    }

    let pending = match vault
        .get_pending_rotation(&owner)
        .await
        .map_err(FscpV2RotationError::Vault)?
    {
        Some(pending) => {
            if pending.new_key_epoch_id != params.new_key_epoch_id
                || pending.idempotency_key != params.idempotency_key
            {
                return Err(FscpV2RotationError::PendingRotationConflict);
            }
            pending
        }
        None => {
            let identity_ed25519_public_key: [u8; 32] = params
                .identity
                .ed25519_public_key
                .try_into()
                .map_err(|_| FscpV2RotationError::Malformed("identity.ed25519"))?;
            let new_device_key_bundle = build_rotation_device_bundle_v2(
                params.user_uuid,
                params.new_key_epoch_id,
                &identity_ed25519_public_key,
                params.identity.ml_dsa65_public_key,
                params.device,
                params.signer,
            )?;
            let plaintext = build_rotation_backup_plaintext_v2(&RotationBackupInputV2 {
                new_key_epoch_id: params.new_key_epoch_id,
                previous_primary_key_epoch_id: params.previous_primary_key_epoch_id,
                root_key: params.root_key,
                identity: BackupAccountIdentityKeysV2 {
                    ed25519_private_key: params.identity.ed25519_private_key,
                    ml_dsa65_private_key: params.identity.ml_dsa65_private_key,
                    ed25519_public_key: params.identity.ed25519_public_key,
                    ml_dsa65_public_key: params.identity.ml_dsa65_public_key,
                },
            })?;
            let record = seal_backup_v2(&BackupSealInputV2 {
                plaintext: &plaintext,
                passphrase: params.passphrase,
                user_uuid: params.user_uuid,
                backup_key_id: params.backup_key_id,
                backup_revision: FSCP_V2_ROTATION_BACKUP_REVISION,
                epoch_set_revision: FSCP_V2_ROTATION_EPOCH_SET_REVISION,
                seal: params.seal,
                created_at: params.created_at,
                updated_at: params.updated_at,
            })?;
            let body = build_rotation_request_v2(&RotationPlanV2 {
                user_uuid: params.user_uuid,
                previous_primary_key_epoch_id: params.previous_primary_key_epoch_id,
                idempotency_key: params.idempotency_key,
                ux_confirmation_id: params.ux_confirmation_id,
                account_recovery_session_id: params.account_recovery_session_id,
                new_key_epoch_id: params.new_key_epoch_id,
                new_device_key_id: device_key_id(
                    &params.device.device_uuid,
                    &params.user_uuid,
                    &params.new_key_epoch_id,
                ),
                root_key: params.root_key,
                identity_ed25519_public_key: &identity_ed25519_public_key,
                identity_ml_dsa_65_public_key: params.identity.ml_dsa65_public_key,
                new_device_key_bundle: &new_device_key_bundle,
                key_backup: &record.to_json_v2(),
                key_backup_plaintext: &plaintext,
            })?;
            let pending = FscpV2PendingRotationV2 {
                new_key_epoch_id: params.new_key_epoch_id,
                idempotency_key: params.idempotency_key,
                body,
                reset: rotation_reset_plan_v2(
                    params.previous_primary_key_epoch_id,
                    params.new_key_epoch_id,
                )?,
                new_device: FscpV2StoredDeviceRecord {
                    device_uuid: params.device.device_uuid,
                    key_epoch_id: params.new_key_epoch_id,
                    status: FscpV2StoredDeviceStatus::Active,
                    bundle: new_device_key_bundle,
                },
                epoch_material: FscpV2RotationEpochMaterialV2::new(
                    params.new_key_epoch_id,
                    params.root_key.clone(),
                    &params.identity,
                )?,
            };
            vault
                .put_pending_rotation(&owner, &pending)
                .await
                .map_err(FscpV2RotationError::Vault)?;
            pending
        }
    };

    finish_rotation(api, vault, &owner, pending).await
}

/// Re-send the persisted rotation after a transport failure.
///
/// # Errors
///
/// [`FscpV2RotationError::NoPendingRotation`] when there is nothing to retry,
/// and the same failures as [`rotate_epoch_v2`].
pub async fn retry_pending_epoch_rotation_v2<A, V>(
    api: &A,
    vault: &mut V,
    owner_user_uuid: &str,
) -> Result<FscpV2EpochRotationOutcomeV2, FscpV2RotationError<V::Error>>
where
    A: FscpV2EpochApi,
    V: FscpV2RotationVault,
{
    let owner = normalize_owner(owner_user_uuid);
    if owner.is_empty() {
        return Err(FscpV2RotationError::Malformed("owner"));
    }
    let pending = vault
        .get_pending_rotation(&owner)
        .await
        .map_err(FscpV2RotationError::Vault)?
        .ok_or(FscpV2RotationError::NoPendingRotation)?;
    finish_rotation(api, vault, &owner, pending).await
}

async fn finish_rotation<A, V>(
    api: &A,
    vault: &mut V,
    owner: &str,
    pending: FscpV2PendingRotationV2,
) -> Result<FscpV2EpochRotationOutcomeV2, FscpV2RotationError<V::Error>>
where
    A: FscpV2EpochApi,
    V: FscpV2RotationVault,
{
    let outcome = api.post_epochs(&pending.body).await?;
    match outcome {
        FscpV2EpochPostOutcomeV2::Accepted => {
            let new_key_epoch_id = pending.reset.new_key_epoch_id;
            let applied = FscpV2AppliedRotationV2 {
                reset: pending.reset,
                new_device: pending.new_device,
            };
            // Apply before clearing: a crash between the two leaves a pending
            // record whose replay is a `204`, so the apply is simply repeated.
            vault
                .apply_rotation(owner, &applied)
                .await
                .map_err(FscpV2RotationError::Vault)?;
            vault
                .clear_pending_rotation(owner)
                .await
                .map_err(FscpV2RotationError::Vault)?;
            Ok(FscpV2EpochRotationOutcomeV2::Rotated { new_key_epoch_id })
        }
        FscpV2EpochPostOutcomeV2::Rejected(reject) => {
            // A terminal refusal (`409 not_allowed`) means this exact body can
            // never be accepted; the local epoch stays as it was and the
            // attempt is dropped. A retryable refusal keeps the pending body so
            // the host can re-send the exact bytes
            // (`retry_pending_epoch_rotation_v2`).
            if reject.is_terminal() {
                vault
                    .clear_pending_rotation(owner)
                    .await
                    .map_err(FscpV2RotationError::Vault)?;
            }
            Ok(FscpV2EpochRotationOutcomeV2::Rejected(reject))
        }
    }
}

/// Drop a persisted rotation without touching the local epoch set.
///
/// Use it when the retryable cause cannot be resolved with the same body — in
/// practice when the fresh account-recovery session must be renewed: a new
/// recovery yields a new `accountRecoverySessionId`, hence a new request body
/// and a new idempotency key. Without this step a pending rotation blocks every
/// later attempt with [`FscpV2RotationError::PendingRotationConflict`].
///
/// # Errors
///
/// [`FscpV2RotationError::Malformed`] for an empty owner and
/// [`FscpV2RotationError::Vault`] when the vault cannot be written.
pub async fn discard_pending_epoch_rotation_v2<V>(
    vault: &mut V,
    owner_user_uuid: &str,
) -> Result<(), FscpV2RotationError<V::Error>>
where
    V: FscpV2RotationVault,
{
    let owner = normalize_owner(owner_user_uuid);
    if owner.is_empty() {
        return Err(FscpV2RotationError::Malformed("owner"));
    }
    vault
        .clear_pending_rotation(&owner)
        .await
        .map_err(FscpV2RotationError::Vault)
}

/// The §3.2 `deviceKeyId` of the new genesis device.
///
/// Re-derived locally so the request's `newDeviceKeyId` never depends on a
/// caller-supplied value.
fn device_key_id(device_uuid: &Uuid, user_uuid: &Uuid, key_epoch_id: &Uuid) -> Uuid {
    fscp_client::v2::device_key_id_v2(user_uuid, device_uuid, key_epoch_id)
}
