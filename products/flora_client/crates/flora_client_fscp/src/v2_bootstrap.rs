//! Cutover / new-account v2 epoch bootstrap orchestration (`FCS2-5a`).
//!
//! An existing v1 account in `active`/`locked`/`active_new_epoch` (D18) and a
//! fresh v2 account in `not_initialized` (D32) create their **first** v2 primary
//! epoch through the same one-time `POST .../epochs` (`fscp_v2.md` §3.5/§3.6).
//! The I/O-free kernel (`fscp_client::v2::epoch_bootstrap`) owns every byte: the
//! single-active-epoch backup plaintext, the plan validation and the exact
//! request body. This module owns the side effects those decisions need, as
//! named ports, exactly like [`crate::v2_rotation`]:
//!
//! - [`FscpV2EpochApi`] — `POST .../epochs`, shared with the normal rotation, so
//!   the §16 `code` is mapped onto [`EpochRotationRejectV2`] by the host adapter;
//! - [`FscpV2BootstrapVault`] — the sealed memory between the request and the
//!   apply: the exact body, the genesis device record, the new epoch's private
//!   halves, the initial revision pin and the empty watermark are persisted
//!   **before** the first POST, so a transport failure, a crash, or a lost
//!   response can be retried with the same idempotency key and the same bytes,
//!   and [`FscpV2BootstrapVault::apply_bootstrap`] then atomically starts the
//!   fresh v2 history.
//!
//! # Account states (§3.5/§3.6, D29)
//!
//! The caller names the current FSM state and this module enforces the
//! conditional proof fields the kernel does not: `not_initialized` carries
//! neither a recovery session nor a step-up token; `locked` and
//! `active_new_epoch` require a fresh account-recovery session and no token;
//! `active` requires a fresh step-up token and no recovery session. A missing
//! `active` step-up is an outcome ([`EpochRotationRejectV2::StepUpRequired`]),
//! not an error: the server answers `403` and the host renews the proof.
//!
//! # Retry contract
//!
//! The request is idempotent on `(idempotencyKey, body)`: an exact replay is a
//! stored result. [`bootstrap_epoch_v2`] persists the pending bootstrap before
//! it sends anything; [`retry_pending_epoch_bootstrap_v2`] re-sends those exact
//! bytes after a transport failure and still applies the new history exactly
//! once. A **terminal** refusal (`409 not_allowed`) drops the pending attempt; a
//! retryable one keeps it, and [`discard_pending_epoch_bootstrap_v2`] is the
//! explicit reset when the proof itself must be renewed. A pending record with
//! the same `(newKeyEpochId, idempotencyKey)` is finished without rebuilding the
//! body and without re-running the FSM presence checks, so a rerun after a crash
//! resumes instead of conflicting.

use std::error::Error;
use std::future::Future;

use flora_client::TransportError;
use fscp_client::v2::{
    BackupRevisionPinV2, BackupSealError, BackupSealInputV2, BackupWatermarkV2,
    BootstrapBackupInputV2, BootstrapPlanV2, EpochRotationErrorV2, EpochRotationSignerV2,
    FSCP_V2_ROTATION_BACKUP_REVISION, FSCP_V2_ROTATION_EPOCH_SET_REVISION,
    build_bootstrap_backup_plaintext_v2, build_bootstrap_request_v2,
    build_rotation_device_bundle_v2, device_key_id_v2, seal_backup_v2,
};
use serde_json::Value;
use uuid::Uuid;

// The identity payload a platform adapter must name to rebuild a persisted
// [`FscpV2PendingBootstrapV2`] (the vault port returns it by value); re-exported
// so adapters reach the kernel through this orchestration crate instead of
// adding a direct `fscp-client` edge (`next_architecture.md` §8.1).
pub use fscp_client::v2::BackupAccountIdentityKeysV2;
// The payload types a platform adapter names to drive the bootstrap through this crate: the seal
// parameters, the refusal vocabulary and its classifier, the rotation device public block, the
// one-time pre-key cap, the root key/nonce sizes and the host CSPRNG error. Re-exported so
// adapters (`flora-client-native`) add no direct `fscp-client`/`fscp-crypto` edge.
pub use fscp_client::v2::{
    BackupSealParamsV2, EpochRotationRejectV2, FSCP_V2_MAX_ONE_TIME_PREKEYS,
    RotationDevicePublicKeysV2, RotationOneTimePreKeyV2, classify_epoch_rotation_code_v2,
};
pub use fscp_crypto::CryptoError;
pub use fscp_crypto::v2::{AEAD_NONCE_BYTES, RootKey};

use crate::keys::normalize_owner;
use crate::v2::{FscpV2StoredDeviceRecord, FscpV2StoredDeviceStatus};
use crate::v2_rotation::{FscpV2EpochApi, FscpV2EpochPostOutcomeV2, FscpV2RotationEpochMaterialV2};

const REDACTED: &str = "<redacted>";

// ---------------------------------------------------------------------------
// Ports
// ---------------------------------------------------------------------------

/// FSM state of the account that creates its first v2 primary epoch
/// (`fscp_v2.md` §3.5/§3.6, D18/D32/D29).
///
/// The state decides which conditional proof field the request carries; it is
/// never sent on the wire and never stored in the pending record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FscpV2BootstrapAccountStateV2 {
    /// Fresh v2 account without any epoch (§3.6, D32).
    NotInitialized,
    /// v1 account after a fresh account recovery (§3.5, D18).
    Locked,
    /// v1 account on the new epoch after a recovery (§3.5, D18).
    ActiveNewEpoch,
    /// v1 account that needs a fresh step-up (§3.5, D18).
    Active,
}

impl FscpV2BootstrapAccountStateV2 {
    /// Check the conditional proof presence for this account state.
    ///
    /// Returns the refusal to surface as an outcome, or `None` when the plan
    /// may be built. [`Self::Active`] checks the step-up token first: a missing
    /// or empty token is [`EpochRotationRejectV2::StepUpRequired`], and a
    /// recovery session is refused only after a token is present.
    ///
    /// # Errors
    ///
    /// [`EpochRotationErrorV2::RecoverySessionRequired`] for a `locked` or
    /// `active_new_epoch` state without a non-nil recovery session, and
    /// [`EpochRotationErrorV2::Malformed`] when the state carries a field it
    /// must not: `accountRecoverySessionId` for `not_initialized`/`active`,
    /// `stepUpToken` for the other states.
    pub fn check_proof_presence(
        self,
        account_recovery_session_id: Option<Uuid>,
        step_up_token: Option<&str>,
    ) -> Result<Option<EpochRotationRejectV2>, EpochRotationErrorV2> {
        match self {
            Self::NotInitialized => {
                if account_recovery_session_id.is_some() {
                    return Err(EpochRotationErrorV2::Malformed("accountRecoverySessionId"));
                }
                if step_up_token.is_some() {
                    return Err(EpochRotationErrorV2::Malformed("stepUpToken"));
                }
            }
            Self::Locked | Self::ActiveNewEpoch => {
                if account_recovery_session_id.is_none_or(|session| session.is_nil()) {
                    return Err(EpochRotationErrorV2::RecoverySessionRequired);
                }
                if step_up_token.is_some() {
                    return Err(EpochRotationErrorV2::Malformed("stepUpToken"));
                }
            }
            Self::Active => {
                if step_up_token.is_none_or(str::is_empty) {
                    return Ok(Some(EpochRotationRejectV2::StepUpRequired));
                }
                if account_recovery_session_id.is_some() {
                    return Err(EpochRotationErrorV2::Malformed("accountRecoverySessionId"));
                }
            }
        }
        Ok(None)
    }
}

/// One bootstrap persisted before the first POST.
///
/// Everything needed to finish the bootstrap after a restart lives here: the
/// exact body, the genesis device record, the sealed-at-rest epoch material, and
/// the initial pin/watermark the new history starts from. A different
/// `(newKeyEpochId, idempotencyKey)` while this record exists is refused, so two
/// bootstraps never race on one account.
pub struct FscpV2PendingBootstrapV2 {
    /// New primary epoch.
    pub new_key_epoch_id: Uuid,
    /// Idempotency key of the persisted body.
    pub idempotency_key: Uuid,
    /// Exact §3.5/§3.6 body to re-send unchanged.
    pub body: Value,
    /// New genesis device record (`active`).
    pub new_device: FscpV2StoredDeviceRecord,
    /// New epoch material, sealed by the vault on persist.
    pub epoch_material: FscpV2RotationEpochMaterialV2,
    /// Client revision pin of the first backup revision.
    pub revision_pin: BackupRevisionPinV2,
    /// Empty revision watermark of the new history.
    pub backup_watermark: BackupWatermarkV2,
}

impl core::fmt::Debug for FscpV2PendingBootstrapV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2PendingBootstrapV2")
            .field("new_key_epoch_id", &self.new_key_epoch_id)
            .field("idempotency_key", &self.idempotency_key)
            .field("new_device", &self.new_device)
            .field("epoch_material", &self.epoch_material)
            .field("revision_pin", &self.revision_pin)
            .field("backup_watermark", &self.backup_watermark)
            .finish()
    }
}

/// One accepted bootstrap, ready for the atomic local apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2AppliedBootstrapV2 {
    /// New genesis device record (`active`).
    pub new_device: FscpV2StoredDeviceRecord,
    /// Client revision pin of the first backup revision.
    pub revision_pin: BackupRevisionPinV2,
    /// Empty revision watermark of the new history.
    pub backup_watermark: BackupWatermarkV2,
}

/// Sealed-vault side of the bootstrap.
///
/// [`apply_bootstrap`](Self::apply_bootstrap) is one transaction: store the
/// epoch material persisted with
/// [`put_pending_bootstrap`](Self::put_pending_bootstrap), write the genesis
/// device record, the initial revision pin and the empty watermark, and drop
/// every other local v2 memory — sealed identities, sessions, replay records,
/// outbox entries, backup state, other applied epochs and device records — so
/// that after it returns `Ok` the store matches a fresh v2 history. Replacing
/// the live `device_material` is the host adapter's job, exactly as for
/// [`crate::v2_rotation`].
pub trait FscpV2BootstrapVault {
    /// Store failure.
    type Error: Error + 'static;

    /// Persisted bootstrap for `owner_norm`, if any.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the vault cannot be read.
    fn get_pending_bootstrap(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<FscpV2PendingBootstrapV2>, Self::Error>>;

    /// Persist the bootstrap (with sealed epoch material) before the first POST.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the vault cannot be written; nothing may be
    /// sent in that case.
    fn put_pending_bootstrap(
        &mut self,
        owner_norm: &str,
        pending: &FscpV2PendingBootstrapV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Drop the pending record after success or a terminal refusal.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the vault cannot be written.
    fn clear_pending_bootstrap(
        &mut self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Apply the accepted bootstrap atomically (see the trait docs).
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the transaction fails; nothing is applied.
    fn apply_bootstrap(
        &mut self,
        owner_norm: &str,
        applied: &FscpV2AppliedBootstrapV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;
}

// ---------------------------------------------------------------------------
// Errors and outcome
// ---------------------------------------------------------------------------

/// Failure of the bootstrap orchestration.
///
/// `E` is the host vault error: production adapters implement the vault on one
/// sealed store, so one error type covers it.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2BootstrapError<E>
where
    E: Error + 'static,
{
    /// The transport failed; the pending body may be retried as-is.
    #[error(transparent)]
    Transport(#[from] TransportError),
    /// The sealed vault failed.
    #[error(transparent)]
    Vault(E),
    /// The local plan or the new bundle/backup failed §3.5/§3.6 validation.
    #[error(transparent)]
    Bootstrap(#[from] EpochRotationErrorV2),
    /// The first-epoch backup could not be sealed.
    #[error(transparent)]
    Backup(#[from] BackupSealError),
    /// The owner id is empty or a required id is missing.
    #[error("FCS-2 bootstrap: {0}")]
    Malformed(&'static str),
    /// A different bootstrap is already persisted for this owner.
    #[error("FCS-2 bootstrap: another bootstrap is already pending")]
    PendingBootstrapConflict,
    /// There is no persisted bootstrap to retry.
    #[error("FCS-2 bootstrap: no pending bootstrap")]
    NoPendingBootstrap,
}

/// Result of a successful (or idempotently replayed) request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpV2EpochBootstrapOutcomeV2 {
    /// The server created the first v2 primary epoch; the local history was
    /// started.
    Bootstrapped {
        /// New primary epoch.
        new_key_epoch_id: Uuid,
    },
    /// The server refused the bootstrap; nothing local changed.
    Rejected(EpochRotationRejectV2),
}

// ---------------------------------------------------------------------------
// Plan and orchestration
// ---------------------------------------------------------------------------

/// Everything one bootstrap needs from the host.
pub struct FscpV2EpochBootstrapV2<'a, S: ?Sized> {
    /// Account owner (normalized by the orchestrator).
    pub owner_user_uuid: &'a str,
    /// `userUuid` the epoch belongs to.
    pub user_uuid: Uuid,
    /// Current account FSM state (D18/D32).
    pub account_state: FscpV2BootstrapAccountStateV2,
    /// New primary epoch.
    pub new_key_epoch_id: Uuid,
    /// Caller-generated idempotency key; retries must reuse it.
    pub idempotency_key: Uuid,
    /// Explicit UI confirmation of the data-loss message (§3.5).
    pub ux_confirmation_id: Uuid,
    /// Fresh account-recovery session for `locked`/`active_new_epoch` (D29).
    pub account_recovery_session_id: Option<Uuid>,
    /// Fresh step-up token for `active` (D29).
    pub step_up_token: Option<&'a str>,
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
    /// Salt/KDF/nonce of the first-epoch backup.
    pub seal: &'a BackupSealParamsV2,
    /// `backupKeyId` of the new record.
    pub backup_key_id: Uuid,
    /// `createdAt` of the new record.
    pub created_at: &'a str,
    /// `updatedAt` of this write.
    pub updated_at: &'a str,
}

impl<S: ?Sized> core::fmt::Debug for FscpV2EpochBootstrapV2<'_, S> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2EpochBootstrapV2")
            .field("owner_user_uuid", &self.owner_user_uuid)
            .field("user_uuid", &self.user_uuid)
            .field("account_state", &self.account_state)
            .field("new_key_epoch_id", &self.new_key_epoch_id)
            .field("idempotency_key", &self.idempotency_key)
            .field("ux_confirmation_id", &self.ux_confirmation_id)
            .field("account_recovery_session_id", &REDACTED)
            .field("step_up_token", &REDACTED)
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

/// Create the first v2 primary epoch: build, seal, persist, POST and apply.
///
/// The pending bootstrap is persisted before the first request, so an exact
/// retry after [`FscpV2BootstrapError::Transport`] goes through
/// [`retry_pending_epoch_bootstrap_v2`]. If a pending bootstrap with the same
/// `(newKeyEpochId, idempotencyKey)` already exists, this call finishes that one
/// instead of rebuilding, and the FSM presence checks are not repeated: a rerun
/// after a crash resumes the persisted attempt.
///
/// # Errors
///
/// [`FscpV2BootstrapError`] for a malformed plan, a build/seal failure, a vault
/// failure, a different pending bootstrap, or a transport failure (the pending
/// body is kept for the retry).
pub async fn bootstrap_epoch_v2<A, V, S>(
    api: &A,
    vault: &mut V,
    params: &FscpV2EpochBootstrapV2<'_, S>,
) -> Result<FscpV2EpochBootstrapOutcomeV2, FscpV2BootstrapError<V::Error>>
where
    A: FscpV2EpochApi,
    V: FscpV2BootstrapVault,
    S: EpochRotationSignerV2 + ?Sized,
{
    let owner = normalize_owner(params.owner_user_uuid);
    if owner.is_empty() {
        return Err(FscpV2BootstrapError::Malformed("owner"));
    }
    if params.idempotency_key.is_nil()
        || params.new_key_epoch_id.is_nil()
        || params.ux_confirmation_id.is_nil()
    {
        return Err(FscpV2BootstrapError::Malformed("ids"));
    }

    let pending = match vault
        .get_pending_bootstrap(&owner)
        .await
        .map_err(FscpV2BootstrapError::Vault)?
    {
        Some(pending) => {
            if pending.new_key_epoch_id != params.new_key_epoch_id
                || pending.idempotency_key != params.idempotency_key
            {
                return Err(FscpV2BootstrapError::PendingBootstrapConflict);
            }
            pending
        }
        None => {
            if let Some(reject) = check_account_state(params)? {
                return Ok(FscpV2EpochBootstrapOutcomeV2::Rejected(reject));
            }
            let pending = build_pending_bootstrap(params)?;
            vault
                .put_pending_bootstrap(&owner, &pending)
                .await
                .map_err(FscpV2BootstrapError::Vault)?;
            pending
        }
    };

    finish_bootstrap(api, vault, &owner, pending).await
}

/// Re-send the persisted bootstrap after a transport failure.
///
/// # Errors
///
/// [`FscpV2BootstrapError::NoPendingBootstrap`] when there is nothing to retry,
/// and the same failures as [`bootstrap_epoch_v2`].
pub async fn retry_pending_epoch_bootstrap_v2<A, V>(
    api: &A,
    vault: &mut V,
    owner_user_uuid: &str,
) -> Result<FscpV2EpochBootstrapOutcomeV2, FscpV2BootstrapError<V::Error>>
where
    A: FscpV2EpochApi,
    V: FscpV2BootstrapVault,
{
    let owner = normalize_owner(owner_user_uuid);
    if owner.is_empty() {
        return Err(FscpV2BootstrapError::Malformed("owner"));
    }
    let pending = vault
        .get_pending_bootstrap(&owner)
        .await
        .map_err(FscpV2BootstrapError::Vault)?
        .ok_or(FscpV2BootstrapError::NoPendingBootstrap)?;
    finish_bootstrap(api, vault, &owner, pending).await
}

/// Drop a persisted bootstrap without touching the local history.
///
/// Use it when the retryable cause cannot be resolved with the same body — in
/// practice when the fresh account-recovery session or step-up proof must be
/// renewed: a new proof yields a new request body and a new idempotency key.
/// Without this step a pending bootstrap blocks every later attempt with
/// [`FscpV2BootstrapError::PendingBootstrapConflict`].
///
/// # Errors
///
/// [`FscpV2BootstrapError::Malformed`] for an empty owner and
/// [`FscpV2BootstrapError::Vault`] when the vault cannot be written.
pub async fn discard_pending_epoch_bootstrap_v2<V>(
    vault: &mut V,
    owner_user_uuid: &str,
) -> Result<(), FscpV2BootstrapError<V::Error>>
where
    V: FscpV2BootstrapVault,
{
    let owner = normalize_owner(owner_user_uuid);
    if owner.is_empty() {
        return Err(FscpV2BootstrapError::Malformed("owner"));
    }
    vault
        .clear_pending_bootstrap(&owner)
        .await
        .map_err(FscpV2BootstrapError::Vault)
}

/// Check the FSM presence rules before a pending record is built.
///
/// Returns the refusal the caller surfaces as an outcome, or `None` when the
/// plan may be built. A resumed pending bootstrap never reaches this check: its
/// body was validated under the state that built it.
fn check_account_state<S: EpochRotationSignerV2 + ?Sized>(
    params: &FscpV2EpochBootstrapV2<'_, S>,
) -> Result<Option<EpochRotationRejectV2>, EpochRotationErrorV2> {
    params
        .account_state
        .check_proof_presence(params.account_recovery_session_id, params.step_up_token)
}

/// Build the pending record: device bundle, first-epoch plaintext, sealed
/// record, exact body and the initial local memories.
fn build_pending_bootstrap<E, S>(
    params: &FscpV2EpochBootstrapV2<'_, S>,
) -> Result<FscpV2PendingBootstrapV2, FscpV2BootstrapError<E>>
where
    E: Error + 'static,
    S: EpochRotationSignerV2 + ?Sized,
{
    let identity_ed25519_public_key: [u8; 32] = params
        .identity
        .ed25519_public_key
        .try_into()
        .map_err(|_| FscpV2BootstrapError::Malformed("identity.ed25519"))?;
    let new_device_key_bundle = build_rotation_device_bundle_v2(
        params.user_uuid,
        params.new_key_epoch_id,
        &identity_ed25519_public_key,
        params.identity.ml_dsa65_public_key,
        params.device,
        params.signer,
    )?;
    let plaintext = build_bootstrap_backup_plaintext_v2(&BootstrapBackupInputV2 {
        new_key_epoch_id: params.new_key_epoch_id,
        root_key: params.root_key,
        identity: params.identity,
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
    let body = build_bootstrap_request_v2(&BootstrapPlanV2 {
        user_uuid: params.user_uuid,
        idempotency_key: params.idempotency_key,
        ux_confirmation_id: params.ux_confirmation_id,
        account_recovery_session_id: params.account_recovery_session_id,
        step_up_token: params.step_up_token,
        new_key_epoch_id: params.new_key_epoch_id,
        new_device_key_id: device_key_id_v2(
            &params.user_uuid,
            &params.device.device_uuid,
            &params.new_key_epoch_id,
        ),
        root_key: params.root_key,
        identity_ed25519_public_key: &identity_ed25519_public_key,
        identity_ml_dsa_65_public_key: params.identity.ml_dsa65_public_key,
        new_device_key_bundle: &new_device_key_bundle,
        key_backup: &record.to_json_v2(),
        key_backup_plaintext: &plaintext,
    })?;
    Ok(FscpV2PendingBootstrapV2 {
        new_key_epoch_id: params.new_key_epoch_id,
        idempotency_key: params.idempotency_key,
        body,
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
        revision_pin: BackupRevisionPinV2::initial(
            params.new_key_epoch_id,
            FSCP_V2_ROTATION_BACKUP_REVISION,
            0,
            FSCP_V2_ROTATION_EPOCH_SET_REVISION,
        ),
        backup_watermark: BackupWatermarkV2::empty(params.new_key_epoch_id),
    })
}

async fn finish_bootstrap<A, V>(
    api: &A,
    vault: &mut V,
    owner: &str,
    pending: FscpV2PendingBootstrapV2,
) -> Result<FscpV2EpochBootstrapOutcomeV2, FscpV2BootstrapError<V::Error>>
where
    A: FscpV2EpochApi,
    V: FscpV2BootstrapVault,
{
    let outcome = api.post_epochs(&pending.body).await?;
    match outcome {
        FscpV2EpochPostOutcomeV2::Accepted => {
            let new_key_epoch_id = pending.new_key_epoch_id;
            let applied = FscpV2AppliedBootstrapV2 {
                new_device: pending.new_device,
                revision_pin: pending.revision_pin,
                backup_watermark: pending.backup_watermark,
            };
            // Apply before clearing: a crash between the two leaves a pending
            // record whose replay is an accepted exact-body retry, so the apply
            // is simply repeated.
            vault
                .apply_bootstrap(owner, &applied)
                .await
                .map_err(FscpV2BootstrapError::Vault)?;
            vault
                .clear_pending_bootstrap(owner)
                .await
                .map_err(FscpV2BootstrapError::Vault)?;
            Ok(FscpV2EpochBootstrapOutcomeV2::Bootstrapped { new_key_epoch_id })
        }
        FscpV2EpochPostOutcomeV2::Rejected(reject) => {
            // A terminal refusal (`409 not_allowed`) means this exact body can
            // never be accepted; the local history stays as it was and the
            // attempt is dropped. A retryable refusal keeps the pending body so
            // the host can re-send the exact bytes with
            // `retry_pending_epoch_bootstrap_v2`.
            if reject.is_terminal() {
                vault
                    .clear_pending_bootstrap(owner)
                    .await
                    .map_err(FscpV2BootstrapError::Vault)?;
            }
            Ok(FscpV2EpochBootstrapOutcomeV2::Rejected(reject))
        }
    }
}
