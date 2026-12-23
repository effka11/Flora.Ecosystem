//! Cutover / new-account v2 epoch bootstrap (`fscp_v2.md` §3.5/§3.6, D18/D21/D29/D32/D46).
//!
//! An existing v1 account in `active`/`locked`/`active_new_epoch` (D18) and a
//! fresh v2 account in `not_initialized` (D32) create their **first** v2 primary
//! epoch through the same one-time `POST .../epochs`. This module owns the
//! I/O-free half of that flow:
//!
//! - [`build_bootstrap_backup_plaintext_v2`] builds the §10.1 plaintext carrying
//!   exactly one `active` epoch without sessions;
//! - [`validate_bootstrap_plan_v2`] cross-checks the active bundle, the sealed
//!   backup record and the plaintext before anything is sent;
//! - [`build_bootstrap_request_v2`] emits the exact §3.5/§3.6 field set, adding
//!   `accountRecoverySessionId`/`stepUpToken` only when the plan carries them.
//!
//! Bundle assembly and sealing stay with the caller's ports:
//! [`super::epoch_rotation::build_rotation_device_bundle_v2`] builds the same
//! §3.2 active genesis bundle and `seal_backup_v2` seals the plaintext. The §3.7
//! normal rotation keeps its own validator because it must also prove that the
//! previous epoch is gone; a bootstrap has no previous epoch.
//!
//! # Wire shape (D46)
//!
//! There are no request-level signatures: `deviceSignature` and
//! `accountIdentity.signature` inside `newDeviceKeyBundle` are the only ones.
//! An optional field is present with a value or absent — never `null`. Which
//! optional field a given account state requires (`active` step-up) is the
//! caller's FSM and the server's decision; this module only rejects a nil
//! session id or an empty step-up token.

use fscp_core::v2::ids::{device_key_id_v2, encode_base64url_v2};
use fscp_core::v2::{VerifiedDeviceBundleV2, verify_active_device_bundle_v2};
use fscp_crypto::v2::RootKey;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::v2::backup::{
    BackupAccountIdentityKeysV2, BackupEpochInputV2, BackupEpochStatusV2, BackupRecordV2,
    backup_plaintext_epochs_v2, backup_plaintext_primary_key_epoch_id_v2,
    build_backup_plaintext_v2, epoch_set_hash_for_plaintext_v2,
};
use crate::v2::epoch_rotation::{
    FSCP_V2_ROTATION_BACKUP_REVISION, FSCP_V2_ROTATION_EPOCH_SET_REVISION,
};
use crate::v2::error::EpochRotationErrorV2;

const ROOT_KEY_BYTES: usize = 32;

// ---------------------------------------------------------------------------
// First-epoch backup (§10.1)
// ---------------------------------------------------------------------------

/// Input of [`build_bootstrap_backup_plaintext_v2`].
pub struct BootstrapBackupInputV2<'a> {
    /// First v2 primary epoch.
    pub new_key_epoch_id: Uuid,
    /// Epoch root key (§10.1 `rootKeyBase64Url`).
    pub root_key: &'a RootKey,
    /// Account identity private and public halves of the new epoch.
    pub identity: BackupAccountIdentityKeysV2<'a>,
}

/// Build the §10.1 plaintext of the bootstrap backup.
///
/// The plaintext carries exactly one `active` epoch — the new primary — and no
/// sessions: a bootstrap starts a new history, so there is nothing older to
/// carry and a fresh account has no sessions yet.
///
/// # Errors
///
/// [`EpochRotationErrorV2::Malformed`] for a nil epoch and
/// [`EpochRotationErrorV2::Seal`] for a §10.1 limit/shape violation.
pub fn build_bootstrap_backup_plaintext_v2(
    input: &BootstrapBackupInputV2<'_>,
) -> Result<Value, EpochRotationErrorV2> {
    if input.new_key_epoch_id.is_nil() {
        return Err(EpochRotationErrorV2::Malformed("newKeyEpochId"));
    }
    build_backup_plaintext_v2(
        input.new_key_epoch_id,
        &[BackupEpochInputV2 {
            key_epoch_id: input.new_key_epoch_id,
            status: BackupEpochStatusV2::Active,
            root_key: input.root_key,
            identity: BackupAccountIdentityKeysV2 {
                ed25519_private_key: input.identity.ed25519_private_key,
                ml_dsa65_private_key: input.identity.ml_dsa65_private_key,
                ed25519_public_key: input.identity.ed25519_public_key,
                ml_dsa65_public_key: input.identity.ml_dsa65_public_key,
            },
            sessions: Vec::new(),
        }],
    )
    .map_err(EpochRotationErrorV2::Seal)
}

// ---------------------------------------------------------------------------
// Plan validation and request body (§3.5/§3.6)
// ---------------------------------------------------------------------------

/// Everything the bootstrap request is built from.
///
/// `new_device_key_bundle`, `key_backup` and `key_backup_plaintext` may come from
/// [`super::epoch_rotation::build_rotation_device_bundle_v2`], `seal_backup_v2`
/// and [`build_bootstrap_backup_plaintext_v2`]; this module re-checks their
/// binding, so a caller that assembled them differently still cannot send a
/// mismatched request.
pub struct BootstrapPlanV2<'a> {
    /// Account the bootstrap belongs to.
    pub user_uuid: Uuid,
    /// Caller-generated idempotency key; retries must reuse it.
    pub idempotency_key: Uuid,
    /// Explicit UI confirmation of the data-loss message (§3.5).
    pub ux_confirmation_id: Uuid,
    /// `None` for `not_initialized`; `Some` for `locked`/`active_new_epoch`
    /// recovery (D29).
    pub account_recovery_session_id: Option<Uuid>,
    /// `Some` for an `active` account step-up (D29); never emitted on the wire
    /// otherwise.
    pub step_up_token: Option<&'a str>,
    /// First v2 primary epoch.
    pub new_key_epoch_id: Uuid,
    /// `newDeviceKeyId` of the genesis device.
    pub new_device_key_id: Uuid,
    /// New epoch root key; it must be the key sealed in the plaintext.
    pub root_key: &'a RootKey,
    /// New epoch account identity Ed25519 public half.
    pub identity_ed25519_public_key: &'a [u8; 32],
    /// New epoch account identity ML-DSA-65 public half.
    pub identity_ml_dsa_65_public_key: &'a [u8],
    /// Signed active bundle of the genesis device.
    pub new_device_key_bundle: &'a Value,
    /// Sealed v2 `UserE2EKeyBackup` (revision 1).
    pub key_backup: &'a Value,
    /// Plaintext the backup seals (single active epoch, no sessions).
    pub key_backup_plaintext: &'a Value,
}

/// Facts a verified bootstrap plan establishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifiedBootstrapV2 {
    /// `deviceUuid` of the genesis device.
    pub new_device_uuid: Uuid,
    /// `deviceKeyId` of the genesis device (UUIDv5 of user/device/epoch).
    pub new_device_key_id: Uuid,
}

/// Validate the plan against §3.5/§3.6 before any request is sent.
///
/// Checks the new active bundle (§3.2, both signatures, identity/epoch/device
/// binding, `bundleRevision = 1`), the backup outer record (v2 metadata,
/// `primaryKeyEpochId`, `backupRevision = 1`, `epochSetRevision = 1`) and the
/// plaintext (exactly the new `active` epoch without sessions, the planned root
/// key, `epochSetHash` commitment). There is no previous epoch to exclude.
///
/// # Errors
///
/// [`EpochRotationErrorV2`] with the first broken invariant.
pub fn validate_bootstrap_plan_v2(
    plan: &BootstrapPlanV2<'_>,
) -> Result<VerifiedBootstrapV2, EpochRotationErrorV2> {
    if plan.idempotency_key.is_nil()
        || plan.ux_confirmation_id.is_nil()
        || plan.new_key_epoch_id.is_nil()
        || plan.new_device_key_id.is_nil()
    {
        return Err(EpochRotationErrorV2::Malformed("ids"));
    }
    if plan
        .account_recovery_session_id
        .is_some_and(|session| session.is_nil())
    {
        return Err(EpochRotationErrorV2::Malformed("accountRecoverySessionId"));
    }
    if plan.step_up_token.is_some_and(str::is_empty) {
        return Err(EpochRotationErrorV2::Malformed("stepUpToken"));
    }

    let verified: VerifiedDeviceBundleV2 =
        verify_active_device_bundle_v2(plan.new_device_key_bundle)
            .map_err(EpochRotationErrorV2::BundleRejected)?;
    if verified.user_uuid != plan.user_uuid {
        return Err(EpochRotationErrorV2::Binding("newDeviceKeyBundle.userUuid"));
    }
    if verified.key_epoch_id != plan.new_key_epoch_id {
        return Err(EpochRotationErrorV2::Binding(
            "newDeviceKeyBundle.keyEpochId",
        ));
    }
    if verified.device_key_id != plan.new_device_key_id
        || verified.device_key_id
            != device_key_id_v2(
                &plan.user_uuid,
                &verified.device_uuid,
                &plan.new_key_epoch_id,
            )
    {
        return Err(EpochRotationErrorV2::Binding("newDeviceKeyId"));
    }
    if verified.bundle_revision != 1 {
        return Err(EpochRotationErrorV2::Binding(
            "newDeviceKeyBundle.bundleRevision",
        ));
    }
    if verified.account_identity_ed25519_public_key != *plan.identity_ed25519_public_key
        || verified.account_identity_ml_dsa_65_public_key != plan.identity_ml_dsa_65_public_key
    {
        return Err(EpochRotationErrorV2::Binding("newEpochAccountIdentity"));
    }

    let record = BackupRecordV2::from_json_v2(plan.key_backup)?;
    if record.user_uuid != plan.user_uuid {
        return Err(EpochRotationErrorV2::Binding("keyBackup.userUuid"));
    }
    if record.primary_key_epoch_id != plan.new_key_epoch_id {
        return Err(EpochRotationErrorV2::Binding("keyBackup.primaryKeyEpochId"));
    }
    if record.backup_revision != FSCP_V2_ROTATION_BACKUP_REVISION {
        return Err(EpochRotationErrorV2::BackupRevisionNotInitial(
            record.backup_revision,
        ));
    }
    if record.epoch_set_revision != FSCP_V2_ROTATION_EPOCH_SET_REVISION {
        return Err(EpochRotationErrorV2::EpochSetRevisionNotInitial(
            record.epoch_set_revision,
        ));
    }

    fscp_core::v2::validate_backup_plaintext_v2(plan.key_backup_plaintext)?;
    if backup_plaintext_primary_key_epoch_id_v2(plan.key_backup_plaintext)? != plan.new_key_epoch_id
    {
        return Err(EpochRotationErrorV2::Binding("plaintext.primaryKeyEpochId"));
    }
    let epochs = backup_plaintext_epochs_v2(plan.key_backup_plaintext)?;
    if epochs.len() != 1 {
        return Err(EpochRotationErrorV2::BackupEpochSet);
    }
    let epoch = &epochs[0];
    if epoch_uuid(epoch) != Some(plan.new_key_epoch_id) {
        return Err(EpochRotationErrorV2::BackupEpochSet);
    }
    if epoch.get("status").and_then(Value::as_str) != Some(BackupEpochStatusV2::Active.as_str()) {
        return Err(EpochRotationErrorV2::BackupEpochSet);
    }
    if epoch
        .get("conversationSessions")
        .and_then(Value::as_array)
        .is_none_or(|sessions| !sessions.is_empty())
    {
        return Err(EpochRotationErrorV2::BackupEpochSet);
    }
    if epoch
        .get("accountIdentityEd25519PublicKeyBase64Url")
        .and_then(Value::as_str)
        != Some(encode_base64url_v2(plan.identity_ed25519_public_key).as_str())
        || epoch
            .get("accountIdentityMlDsa65PublicKeyBase64Url")
            .and_then(Value::as_str)
            != Some(encode_base64url_v2(plan.identity_ml_dsa_65_public_key).as_str())
    {
        return Err(EpochRotationErrorV2::Binding("plaintext.accountIdentity"));
    }
    let raw_root = epoch
        .get("rootKeyBase64Url")
        .and_then(Value::as_str)
        .ok_or(EpochRotationErrorV2::Binding("plaintext.rootKeyBase64Url"))?;
    let root = fscp_core::v2::decode_base64url_strict_v2(raw_root)
        .map_err(|_| EpochRotationErrorV2::Binding("plaintext.rootKeyBase64Url"))?;
    if root.len() != ROOT_KEY_BYTES || root.as_slice() != plan.root_key.as_bytes() {
        return Err(EpochRotationErrorV2::Binding("plaintext.rootKeyBase64Url"));
    }
    if epoch_set_hash_for_plaintext_v2(plan.key_backup_plaintext)?
        != record.epoch_set_hash_base64_url
    {
        return Err(EpochRotationErrorV2::EpochSetHashMismatch);
    }

    Ok(VerifiedBootstrapV2 {
        new_device_uuid: verified.device_uuid,
        new_device_key_id: verified.device_key_id,
    })
}

fn epoch_uuid(epoch: &Value) -> Option<Uuid> {
    epoch.get("keyEpochId")?.as_str()?.parse().ok()
}

/// Build the exact §3.5/§3.6 `POST .../epochs` body.
///
/// The field set is fixed: `idempotencyKey`, `uxConfirmationId`, `newKeyEpochId`,
/// `newEpochAccountIdentityPublicKeyBase64Url`,
/// `newEpochAccountIdentityMlDsa65PublicKeyBase64Url`, `newDeviceKeyId`,
/// `newDeviceKeyBundle`, `keyBackup`. `accountRecoverySessionId` (recovery) and
/// `stepUpToken` (`active` step-up) are added only when the plan carries them —
/// never as `null`, and never as v1 identity fields (D46).
///
/// # Errors
///
/// [`EpochRotationErrorV2`] as [`validate_bootstrap_plan_v2`].
pub fn build_bootstrap_request_v2(
    plan: &BootstrapPlanV2<'_>,
) -> Result<Value, EpochRotationErrorV2> {
    validate_bootstrap_plan_v2(plan)?;
    let mut body = Map::new();
    body.insert(
        "idempotencyKey".to_owned(),
        Value::String(plan.idempotency_key.to_string()),
    );
    body.insert(
        "uxConfirmationId".to_owned(),
        Value::String(plan.ux_confirmation_id.to_string()),
    );
    if let Some(session) = plan.account_recovery_session_id {
        body.insert(
            "accountRecoverySessionId".to_owned(),
            Value::String(session.to_string()),
        );
    }
    if let Some(token) = plan.step_up_token {
        body.insert("stepUpToken".to_owned(), Value::String(token.to_owned()));
    }
    body.insert(
        "newKeyEpochId".to_owned(),
        Value::String(plan.new_key_epoch_id.to_string()),
    );
    body.insert(
        "newEpochAccountIdentityPublicKeyBase64Url".to_owned(),
        Value::String(encode_base64url_v2(plan.identity_ed25519_public_key)),
    );
    body.insert(
        "newEpochAccountIdentityMlDsa65PublicKeyBase64Url".to_owned(),
        Value::String(encode_base64url_v2(plan.identity_ml_dsa_65_public_key)),
    );
    body.insert(
        "newDeviceKeyId".to_owned(),
        Value::String(plan.new_device_key_id.to_string()),
    );
    body.insert(
        "newDeviceKeyBundle".to_owned(),
        plan.new_device_key_bundle.clone(),
    );
    body.insert("keyBackup".to_owned(), plan.key_backup.clone());
    Ok(Value::Object(body))
}
