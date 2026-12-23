//! FCS-2 approve v2 and device-to-device recovery orchestration (`FCS2-3b-3`).
//!
//! The I/O-free kernel (`fscp_client::v2::{approve, d2d}`) owns every byte,
//! signature and limit decision. This module owns the side effects those
//! decisions need, as named ports, exactly like [`crate::v2`] and
//! [`crate::v2_backup`]:
//!
//! - [`FscpV2D2dDevicesApi`] — the target's published bundle **and its server
//!   lifecycle status**, plus the `GET .../devices/{deviceId}/approve` record of
//!   a `pending` target (§3.4/§10.4 source-side anchor). A missing record means
//!   "not approved yet" → `ApprovalRequired`; only a missing approver bundle
//!   sends the source to the recovery phrase.
//! - [`FscpV2D2dApi`] — `POST`/`GET .../recover-key` and the short-lived
//!   `trustedDeviceApprovalToken` that travels with the envelope.
//! - [`FscpV2D2dEnvelopeStore`] — the received envelope kept until the user
//!   opens it, in the host's sealed/protected store (the token is a bearer
//!   credential and is redacted from `Debug`).
//! - [`FscpV2D2dRecoveryVault`] — **one atomic apply** of the opened epoch
//!   material. The port takes the whole epoch set: a partial apply is a contract
//!   violation, and the kernel never hands out a partial set.
//!
//! # Two-phase source flow (D30)
//!
//! [`prepare_d2d_target_v2`] resolves the target and yields its fingerprint, the
//! only value the UI shows. Only after the user confirms it does the host call
//! [`send_d2d_recovery_v2`], which re-checks the confirmation before signing.
//! There is no path that builds an envelope without an explicit confirmation.
//!
//! # What this layer does not do
//!
//! It never holds plaintext private keys beyond the caller's borrowed
//! [`D2dEpochInputV2`]; the opened material goes straight to the vault port.
//! Nothing here logs or persists keys.

use std::error::Error;
use std::future::Future;

use flora_client::TransportError;
use fscp_client::v2::{
    ActiveDeviceBundleV2, D2dRecoverySignerV2, D2dTargetPrivateKeysV2,
    DeviceApproveApproverStatusV2, DeviceApproveError, DeviceApproveRecordContextV2,
    DeviceApproveRecordV2, DeviceApproveVerifierV2, encode_base64url_v2, open_d2d_recovery_v2,
};
// The D2D source-side build types and the §10.1 session entry are re-exported so native
// adapters reach them through this orchestration crate without a direct `fscp-client` edge.
pub use fscp_client::v2::{
    BackupAccountIdentityKeysV2, BackupSessionEntryV2, BuiltD2dRecoveryV2, D2dBuildInputV2,
    D2dEpochInputV2, D2dEpochMaterialV2, D2dRecoveryError, D2dRecoveryPhraseReasonV2,
    D2dSealParamsV2, D2dTargetApprovalV2, D2dTargetExpectationV2, D2dTargetFingerprintV2,
    D2dTargetV2, D2dUserConfirmationV2, OpenedD2dRecoveryV2, build_d2d_recovery_v2,
    resolve_d2d_target_v2,
};
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::keys::normalize_owner;
use crate::v2::FscpV2StoredDeviceStatus;
use crate::v2_material::FscpV2DeviceMaterialV2;

/// One published device bundle plus the server lifecycle status beside it (§3.2:
/// `status` is not part of the signed bundle).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2DeviceBundleV2 {
    /// The exact published `UserDeviceKey` v2 (pending or active).
    pub bundle: Value,
    /// Server lifecycle: only `Active` may anchor a D2D target's keys.
    pub status: FscpV2StoredDeviceStatus,
}

/// Receipt of a stored envelope (`POST .../recover-key`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2D2dReceiptV2 {
    /// `recoveryRequestId` the server stored.
    pub recovery_request_id: Uuid,
    /// Server expiry of the envelope (TTL ≤ 15 min, §10.4).
    pub expires_at: String,
}

/// A stored envelope as `GET .../recover-key` returns it.
///
/// `Debug` redacts `trusted_device_approval_token`: the token is a bearer proof
/// for `unlock-complete`, so it must never reach a log line or a crash report.
#[derive(Clone, PartialEq, Eq)]
pub struct FscpV2D2dStoredEnvelopeV2 {
    /// Opaque `DeviceToDeviceRecoveryEnvelopeV2`.
    pub envelope: Value,
    /// Source device the server bound to the envelope.
    pub source_device_uuid: Uuid,
    /// `recoveryRequestId` the server bound to the envelope.
    pub recovery_request_id: Uuid,
    /// Server expiry.
    pub expires_at: String,
    /// The approve-issued token the source sent with the envelope; the target
    /// presents it in `unlock-complete` (§10.3).
    pub trusted_device_approval_token: Option<String>,
}

impl core::fmt::Debug for FscpV2D2dStoredEnvelopeV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpV2D2dStoredEnvelopeV2")
            .field("envelope", &self.envelope)
            .field("source_device_uuid", &self.source_device_uuid)
            .field("recovery_request_id", &self.recovery_request_id)
            .field("expires_at", &self.expires_at)
            .field(
                "trusted_device_approval_token",
                &self
                    .trusted_device_approval_token
                    .as_ref()
                    .map(|_| "<redacted>"),
            )
            .finish()
    }
}

/// The device-registry reads the source needs before wrapping (§3.4/§10.4).
///
/// `None` means "the registry has no such row", which is different from a
/// transport failure: no approve record means the source cannot anchor a
/// `pending` target and must fall back to the recovery phrase.
pub trait FscpV2D2dDevicesApi {
    /// `GET .../epochs/{keyEpochId}/devices/{deviceUuid}`: bundle + status.
    ///
    /// # Errors
    ///
    /// Returns [`TransportError`] when the call fails for a reason other than
    /// "no such device".
    fn get_device_bundle(
        &self,
        key_epoch_id: &Uuid,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<FscpV2DeviceBundleV2>, TransportError>>;

    /// The approve v2 record of `device_uuid`, exactly as
    /// `GET /api/messaging/devices/{deviceId}/approve` returns it:
    ///
    /// ```json
    /// {
    ///   "approvingDeviceUuid": "uuid",
    ///   "newDeviceKeyId": "uuid",
    ///   "newDeviceSigningEd25519PublicKeyBase64Url": "...",
    ///   "newDeviceSigningMlDsa65PublicKeyBase64Url": "...",
    ///   "approvalSignatureBase64Url": "...",
    ///   "approvalMlDsa65SignatureBase64Url": "...",
    ///   "approvedAt": "YYYY-MM-DDTHH:MM:SS.sssZ"
    /// }
    /// ```
    ///
    /// `None` means the target has not been approved yet: the source must approve
    /// it first and D2D stays unavailable until then
    /// ([`fscp_client::v2::D2dRecoveryError::ApprovalRequired`]), never an
    /// unverified wrap. The record carries no account/epoch/target ids; they come
    /// from the caller's context and are bound by the signature
    /// (`from_server_json_v2`), so a record approved in another epoch fails
    /// verification.
    ///
    /// # Errors
    ///
    /// Returns [`TransportError`] when the call fails for a reason other than
    /// "no approve record".
    fn get_approve_record(
        &self,
        key_epoch_id: &Uuid,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<Value>, TransportError>>;
}

/// `POST`/`GET .../recover-key` (§10.4).
pub trait FscpV2D2dApi {
    /// Store an opaque envelope for `target_device_uuid`.
    ///
    /// `trusted_device_approval_token` is the approve token of that target; it
    /// may be sent only after the user confirmed the envelope (§3.4/D30).
    ///
    /// # Errors
    ///
    /// Returns [`TransportError`] when the call fails (`413` oversize, `400`
    /// invalid, `409` subset conflict).
    fn post_recovery_envelope(
        &self,
        key_epoch_id: &Uuid,
        target_device_uuid: &Uuid,
        envelope: &Value,
        trusted_device_approval_token: Option<&str>,
    ) -> impl Future<Output = Result<FscpV2D2dReceiptV2, TransportError>>;

    /// Fetch the envelope stored for this device.
    ///
    /// # Errors
    ///
    /// Returns [`TransportError`] when the call fails for a reason other than
    /// "no envelope".
    fn get_recovery_envelope(
        &self,
        key_epoch_id: &Uuid,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<FscpV2D2dStoredEnvelopeV2>, TransportError>>;
}

/// The received envelope kept until the user opens it.
///
/// Implementations use the host's sealed vault / native secure store: the
/// envelope is ciphertext, but the `trustedDeviceApprovalToken` beside it is a
/// bearer credential and must not sit in web storage.
pub trait FscpV2D2dEnvelopeStore {
    /// Store failure.
    type Error: Error + 'static;

    /// Pending envelope for `owner_norm`, if any.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be read.
    fn get_pending_envelope(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<FscpV2D2dStoredEnvelopeV2>, Self::Error>>;

    /// Persist the envelope before the user is asked to open it.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn put_pending_envelope(
        &mut self,
        owner_norm: &str,
        envelope: &FscpV2D2dStoredEnvelopeV2,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Drop the envelope after a successful apply.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the store cannot be written.
    fn clear_pending_envelope(
        &mut self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<(), Self::Error>>;
}

/// Atomic apply of opened D2D material.
///
/// **Contract:** all epochs are applied in one transaction. A failure must leave
/// the profile exactly as before — no epoch, root key, identity half or session
/// from the set may be persisted. Implementations seal private halves with the
/// platform keystore (D38) and never write them in plaintext.
pub trait FscpV2D2dRecoveryVault {
    /// Store failure.
    type Error: Error + 'static;

    /// Apply the whole epoch set.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the transaction fails; nothing is applied.
    fn apply_recovered_epochs(
        &mut self,
        owner_norm: &str,
        epochs: &[D2dEpochMaterialV2],
    ) -> impl Future<Output = Result<(), Self::Error>>;
}

// ---------------------------------------------------------------------------
// Errors and outcomes
// ---------------------------------------------------------------------------

/// Failure of a D2D orchestration.
///
/// `E` is the host store/vault error: production adapters implement both ports
/// on one sealed-vault type, so one error type covers both.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpV2D2dError<E>
where
    E: Error + 'static,
{
    /// The transport failed; classify it with [`flora_client::classify`].
    #[error(transparent)]
    Transport(#[from] TransportError),
    /// The envelope/target rules rejected the operation.
    #[error(transparent)]
    D2d(#[from] D2dRecoveryError),
    /// The target's approve record did not parse or did not verify.
    #[error(transparent)]
    Approve(#[from] DeviceApproveError),
    /// The registry returned no bundle for the device.
    #[error("FSCP v2 D2D: device {device_uuid} has no published bundle")]
    MissingTarget {
        /// Device looked up.
        device_uuid: Uuid,
    },
    /// The owner key is empty.
    #[error("FSCP v2 D2D: owner is empty")]
    Owner,
    /// The host store/vault failed.
    #[error(transparent)]
    Storage(E),
}

/// What [`apply_d2d_recovery_v2`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpV2D2dApplyOutcomeV2 {
    /// The material was applied (or there was nothing to apply).
    Applied {
        /// `recoveryRequestId` that was applied.
        recovery_request_id: Uuid,
        /// Number of epochs written in the one transaction.
        epochs_applied: usize,
        /// Whether the stored envelope was dropped afterwards. `false` means the
        /// apply succeeded but the store refused the delete; the host may retry
        /// the delete and must not re-apply the same envelope.
        envelope_cleared: bool,
    },
    /// There is no envelope to open.
    NoEnvelope,
}

// ---------------------------------------------------------------------------
// Source side
// ---------------------------------------------------------------------------

/// What the source looks up before wrapping (§10.4).
#[derive(Debug, Clone, Copy)]
pub struct FscpV2D2dTargetLookupV2<'a> {
    /// Owner key for storage naming (the source's profile).
    pub owner_user_uuid: &'a str,
    /// Account both devices belong to.
    pub user_uuid: Uuid,
    /// Epoch of the recovery.
    pub key_epoch_id: Uuid,
    /// Target device.
    pub target_device_uuid: Uuid,
    /// `deviceKeyId` of the target the caller already knows (the approximate
    /// value is re-derived from the verified bundle: the kernel compares, it does
    /// not trust).
    pub target_device_key_id: Uuid,
}

/// Resolve and verify the target, returning the fingerprint to show the user.
///
/// A `pending` target needs its approve v2 record and the approving device's
/// active bundle. The fallbacks are distinct:
///
/// - **no approve record** — the target has not been approved yet: the source
///   must approve it first (`ApprovalRequired`), and D2D stays unavailable until
///   then;
/// - **no approving-device bundle** — the record exists but the registry cannot
///   anchor its approver: `RecoveryPhraseOnly(TargetApprovalUnavailable)`;
/// - **a present record that does not parse, verify or cover the pending keys** —
///   abort (`Approve(..)`), never a fallback.
///
/// # Errors
///
/// [`FscpV2D2dError`] for a transport failure, a missing/revoked target bundle
/// or a rejected approve/envelope rule.
pub async fn prepare_d2d_target_v2<A, E>(
    api: &A,
    lookup: &FscpV2D2dTargetLookupV2<'_>,
) -> Result<D2dTargetV2, FscpV2D2dError<E>>
where
    A: FscpV2D2dDevicesApi,
    E: Error + 'static,
{
    if normalize_owner(lookup.owner_user_uuid).is_empty() {
        return Err(FscpV2D2dError::Owner);
    }
    let bundle = api
        .get_device_bundle(&lookup.key_epoch_id, &lookup.target_device_uuid)
        .await?
        .ok_or(FscpV2D2dError::MissingTarget {
            device_uuid: lookup.target_device_uuid,
        })?;
    if bundle.status == FscpV2StoredDeviceStatus::Revoked {
        return Err(D2dRecoveryError::EnvelopeRejected("target device is revoked").into());
    }
    if bundle.status == FscpV2StoredDeviceStatus::Active {
        return resolve_d2d_target_v2(
            lookup.user_uuid,
            lookup.target_device_uuid,
            lookup.target_device_key_id,
            &bundle.bundle,
            None,
            None,
        )
        .map_err(FscpV2D2dError::D2d);
    }

    let record = api
        .get_approve_record(&lookup.key_epoch_id, &lookup.target_device_uuid)
        .await?;
    let Some(record_value) = record else {
        // Not approved yet: the target needs an approve before D2D.
        return resolve_d2d_target_v2(
            lookup.user_uuid,
            lookup.target_device_uuid,
            lookup.target_device_key_id,
            &bundle.bundle,
            None,
            None,
        )
        .map_err(FscpV2D2dError::D2d);
    };
    let record = DeviceApproveRecordV2::from_server_json_v2(
        &record_value,
        &DeviceApproveRecordContextV2 {
            user_uuid: lookup.user_uuid,
            key_epoch_id: lookup.key_epoch_id,
            new_device_uuid: lookup.target_device_uuid,
        },
    )
    .map_err(FscpV2D2dError::Approve)?;
    let verifier = approver_binding(
        api,
        lookup.key_epoch_id,
        record.payload.approving_device_uuid,
    )
    .await?;
    resolve_d2d_target_v2(
        lookup.user_uuid,
        lookup.target_device_uuid,
        lookup.target_device_key_id,
        &bundle.bundle,
        Some(&record),
        verifier.as_ref(),
    )
    .map_err(FscpV2D2dError::D2d)
}

/// Build the approving device's registry binding for the approve check.
///
/// Returns `None` when the approver has no published bundle: the caller then
/// treats the target as unapprovable (recovery phrase), never as approved.
async fn approver_binding<A, E>(
    api: &A,
    key_epoch_id: Uuid,
    approving_device_uuid: Uuid,
) -> Result<Option<DeviceApproveVerifierV2>, FscpV2D2dError<E>>
where
    A: FscpV2D2dDevicesApi,
    E: Error + 'static,
{
    let Some(approver) = api
        .get_device_bundle(&key_epoch_id, &approving_device_uuid)
        .await?
    else {
        return Ok(None);
    };
    let active = ActiveDeviceBundleV2::verify(&approver.bundle).map_err(|error| {
        D2dRecoveryError::EnvelopeRejectedOwned(format!("approver bundle: {error}"))
    })?;
    if active.device_uuid() != approving_device_uuid || active.key_epoch_id() != key_epoch_id {
        return Err(D2dRecoveryError::EnvelopeRejected("approver bundle ids").into());
    }
    let status = match approver.status {
        FscpV2StoredDeviceStatus::Active => DeviceApproveApproverStatusV2::Active,
        FscpV2StoredDeviceStatus::Pending => DeviceApproveApproverStatusV2::Pending,
        FscpV2StoredDeviceStatus::Revoked => DeviceApproveApproverStatusV2::Revoked,
    };
    Ok(Some(DeviceApproveVerifierV2 {
        device_uuid: active.device_uuid(),
        key_epoch_id: active.key_epoch_id(),
        status,
        signing_ed25519_public_key_base64_url: encode_base64url_v2(
            active.signing_ed25519_public_key(),
        ),
        signing_ml_dsa_65_public_key_base64_url: encode_base64url_v2(
            active.signing_ml_dsa_65_public_key(),
        ),
    }))
}

/// What the source sends.
pub struct FscpV2D2dSendV2<'a> {
    /// Owner key for storage naming.
    pub owner_user_uuid: &'a str,
    /// Account both devices belong to.
    pub user_uuid: Uuid,
    /// Epoch of the recovery.
    pub key_epoch_id: Uuid,
    /// Sending device.
    pub source_device_uuid: Uuid,
    /// `recoveryRequestId`.
    pub recovery_request_id: Uuid,
    /// Target from [`prepare_d2d_target_v2`].
    pub target: &'a D2dTargetV2,
    /// The user's confirmation of the shown fingerprint; `None` is an automatic
    /// approve and is rejected before anything is signed (D30).
    pub confirmation: Option<&'a D2dUserConfirmationV2>,
    /// Transferred epochs (root keys, identity halves, 1:1 sessions).
    pub epochs: &'a [D2dEpochInputV2<'a>],
    /// Salt and nonce of this envelope.
    pub seal: &'a D2dSealParamsV2,
    /// Approve token of the target, sent beside the envelope (§10.3).
    pub trusted_device_approval_token: Option<&'a str>,
}

/// Build and post one envelope. The confirmation is re-checked here, so a caller
/// cannot skip it by building the envelope itself.
///
/// # Errors
///
/// [`FscpV2D2dError::D2d`] for the build rules (confirmation, caps, signing) and
/// the §16 codes, [`FscpV2D2dError::Transport`] for the upload.
pub async fn send_d2d_recovery_v2<A, S, R, E>(
    api: &A,
    input: &FscpV2D2dSendV2<'_>,
    signer: &S,
    random: &mut R,
) -> Result<FscpV2D2dReceiptV2, FscpV2D2dError<E>>
where
    A: FscpV2D2dApi,
    S: D2dRecoverySignerV2 + ?Sized,
    R: fscp_crypto::v2::SecureRandom + ?Sized,
    E: Error + 'static,
{
    let owner_norm = normalize_owner(input.owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpV2D2dError::Owner);
    }
    let built = build_d2d_recovery_v2(
        &D2dBuildInputV2 {
            recovery_request_id: input.recovery_request_id,
            user_uuid: input.user_uuid,
            source_device_uuid: input.source_device_uuid,
            target: input.target,
            confirmation: input.confirmation,
            epochs: input.epochs,
            seal: input.seal,
        },
        signer,
        random,
    )
    .map_err(FscpV2D2dError::D2d)?;
    api.post_recovery_envelope(
        &input.key_epoch_id,
        &input.target.device_uuid(),
        built.envelope(),
        input.trusted_device_approval_token,
    )
    .await
    .map_err(FscpV2D2dError::Transport)
}

// ---------------------------------------------------------------------------
// Target side
// ---------------------------------------------------------------------------

/// Fetch the envelope stored for this device and keep it in the sealed store.
///
/// # Errors
///
/// [`FscpV2D2dError::Transport`] on the fetch and
/// [`FscpV2D2dError::Storage`] when the store cannot keep or drop the envelope.
pub async fn fetch_d2d_recovery_envelope_v2<A, S>(
    api: &A,
    store: &mut S,
    owner_user_uuid: &str,
    key_epoch_id: &Uuid,
    own_device_uuid: &Uuid,
) -> Result<Option<FscpV2D2dStoredEnvelopeV2>, FscpV2D2dError<S::Error>>
where
    A: FscpV2D2dApi,
    S: FscpV2D2dEnvelopeStore,
{
    let owner_norm = normalize_owner(owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpV2D2dError::Owner);
    }
    let Some(stored) = api
        .get_recovery_envelope(key_epoch_id, own_device_uuid)
        .await
        .map_err(FscpV2D2dError::Transport)?
    else {
        store
            .clear_pending_envelope(&owner_norm)
            .await
            .map_err(FscpV2D2dError::Storage)?;
        return Ok(None);
    };
    store
        .put_pending_envelope(&owner_norm, &stored)
        .await
        .map_err(FscpV2D2dError::Storage)?;
    Ok(Some(stored))
}

/// Open the stored envelope and apply its material in one transaction.
///
/// The server's RFC 3339 `expires_at` is compared with `now_unix_seconds`
/// before the envelope is opened: at or past the TTL the call fails with
/// [`D2dRecoveryError::Expired`] and nothing is written. Nothing is written
/// until every §10.4 target check passed; the envelope is dropped only after
/// the apply succeeded.
///
/// # Errors
///
/// [`FscpV2D2dError::D2d`] for a rejected envelope (expired TTL, malformed
/// `expiresAt`, ids, source signature, epoch set, caps),
/// [`FscpV2D2dError::Storage`] for the store/vault.
pub async fn apply_d2d_recovery_v2<S, V>(
    store: &mut S,
    vault: &mut V,
    owner_user_uuid: &str,
    source_bundle: &ActiveDeviceBundleV2,
    expectation: &D2dTargetExpectationV2,
    now_unix_seconds: i64,
    keys: &D2dTargetPrivateKeysV2<'_>,
) -> Result<FscpV2D2dApplyOutcomeV2, FscpV2D2dError<S::Error>>
where
    S: FscpV2D2dEnvelopeStore,
    V: FscpV2D2dRecoveryVault<Error = S::Error>,
{
    let owner_norm = normalize_owner(owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpV2D2dError::Owner);
    }
    let Some(stored) = store
        .get_pending_envelope(&owner_norm)
        .await
        .map_err(FscpV2D2dError::Storage)?
    else {
        return Ok(FscpV2D2dApplyOutcomeV2::NoEnvelope);
    };
    let expires_at = OffsetDateTime::parse(&stored.expires_at, &Rfc3339)
        .map_err(|_| D2dRecoveryError::Malformed("expiresAt"))?;
    let expectation = D2dTargetExpectationV2 {
        expires_at_unix_seconds: expires_at.unix_timestamp(),
        now_unix_seconds,
        ..*expectation
    };
    let opened = open_d2d_recovery_v2(&stored.envelope, &expectation, source_bundle, keys)
        .map_err(FscpV2D2dError::D2d)?;
    let epochs_applied = opened.epochs().len();
    let recovery_request_id = opened.recovery_request_id();
    let epochs = opened.into_epochs();
    vault
        .apply_recovered_epochs(&owner_norm, &epochs)
        .await
        .map_err(FscpV2D2dError::Storage)?;
    let envelope_cleared = store.clear_pending_envelope(&owner_norm).await.is_ok();
    Ok(FscpV2D2dApplyOutcomeV2::Applied {
        recovery_request_id,
        epochs_applied,
        envelope_cleared,
    })
}

/// Verify a source active bundle and open a D2D envelope with this device's
/// stored material.
///
/// The source bundle is verified with [`ActiveDeviceBundleV2::verify`] before
/// the opener runs, so the envelope's own `sourceSigningPublicKey` is compared
/// with a verified account-bound bundle. The target unwrap keys stay borrowed
/// from `material`; no private half is copied into a result or a log line.
///
/// The TTL boundary is checked before the source bundle or envelope is touched,
/// matching the kernel opener's own first check: at or past
/// `expires_at_unix_seconds` the call fails with [`D2dRecoveryError::Expired`].
///
/// # Errors
///
/// [`D2dRecoveryError::Expired`] at or past the TTL,
/// [`D2dRecoveryError::EnvelopeRejectedOwned`] when the source bundle does not
/// verify, and every error of [`open_d2d_recovery_v2`].
pub fn open_d2d_recovery_for_device_v2(
    envelope: &Value,
    expectation: &D2dTargetExpectationV2,
    source_bundle: &Value,
    material: &FscpV2DeviceMaterialV2,
) -> Result<OpenedD2dRecoveryV2, D2dRecoveryError> {
    if expectation.now_unix_seconds >= expectation.expires_at_unix_seconds {
        return Err(D2dRecoveryError::Expired);
    }
    let source_bundle = ActiveDeviceBundleV2::verify(source_bundle).map_err(|error| {
        D2dRecoveryError::EnvelopeRejectedOwned(format!("source bundle: {error}"))
    })?;
    let keys = material.d2d_target_private_keys_v2();
    open_d2d_recovery_v2(envelope, expectation, &source_bundle, &keys)
}
