//! Normal v2 epoch rotation after cutover (`fscp_v2.md` §3.7, D18/D21/D29/D41/D46).
//!
//! A v2 account that enters `locked` after fresh account recovery creates **one**
//! new v2 primary epoch through `POST .../epochs`. This module owns the
//! I/O-free half of that flow:
//!
//! - [`build_rotation_device_bundle_v2`] assembles the new epoch's active
//!   genesis `UserDeviceKey` v2 with both hybrid signatures (§3.2, D21/D46);
//! - [`build_rotation_backup_plaintext_v2`] builds the §10.1 plaintext that
//!   carries **only** the new epoch, so the previous history becomes unreadable;
//! - [`validate_rotation_plan_v2`] cross-checks the bundle, the sealed backup
//!   record and the plaintext before anything is sent;
//! - [`build_rotation_request_v2`] emits the exact §3.7 request field set (no
//!   `stepUpToken`, no v1 identity fields);
//! - [`rotation_reset_plan_v2`] states what the host must forget locally so no
//!   old-epoch session or watermark survives the rotation (D22/D26/D35).
//!
//! # Signing is a port
//!
//! [`EpochRotationSignerV2`] mirrors `DeviceApproveSignerV2`/`EnvelopeSignerV2`:
//! the host unseals the new epoch identity and the device signing key and signs
//! the two exact preimages. The assembled bundle is then run through the single
//! `fscp_core` verifier, so a wrong preimage or domain can never be published.
//!
//! # What is deliberately not here
//!
//! No key generation, no sealing, no transport: the host owns randomness and the
//! sealed vault, and the orchestration layer (`flora-client-fscp`) owns the
//! retry and apply. This module never logs or returns private key material.

use fscp_core::v2::bundle::{ACCOUNT_DEVICE_BINDING_DOMAIN, DEVICE_KEY_BUNDLE_DOMAIN};
use fscp_core::v2::canonical::canonical_json_v2_bytes;
use fscp_core::v2::ids::{device_key_id_v2, encode_base64url_v2};
use fscp_core::v2::{VerifiedDeviceBundleV2, verify_active_device_bundle_v2};
use fscp_crypto::v2::{ML_KEM_768_ENCAPSULATION_KEY_BYTES, RootKey};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::v2::backup::{
    BackupAccountIdentityKeysV2, BackupEpochInputV2, BackupEpochStatusV2, BackupRecordV2,
    backup_plaintext_epochs_v2, backup_plaintext_primary_key_epoch_id_v2,
    build_backup_plaintext_v2, epoch_set_hash_for_plaintext_v2,
};
use crate::v2::backup_sync::{BackupRevisionPinV2, BackupWatermarkV2};
use crate::v2::device::FSCP_V2_MAX_ONE_TIME_PREKEYS;
use crate::v2::error::{EpochRotationErrorV2, EpochRotationRejectV2};

const ED25519_PUBLIC_KEY_BYTES: usize = 32;
const ML_DSA_65_PUBLIC_KEY_BYTES: usize = 1952;
const ROOT_KEY_BYTES: usize = 32;

/// `backupRevision` of the first record of a new epoch (§3.7, D41).
pub const FSCP_V2_ROTATION_BACKUP_REVISION: u64 = 1;
/// `epochSetRevision` of the single-epoch set a rotation starts from.
pub const FSCP_V2_ROTATION_EPOCH_SET_REVISION: u64 = 1;

// ---------------------------------------------------------------------------
// Bundle assembly (§3.2)
// ---------------------------------------------------------------------------

/// One one-time pre-key public half of the genesis bundle.
pub struct RotationOneTimePreKeyV2<'a> {
    /// `preKeyId`.
    pub pre_key_id: Uuid,
    /// `dhPublicKeyBase64Url` decoded.
    pub dh_public_key: &'a [u8; ED25519_PUBLIC_KEY_BYTES],
    /// `mlKemPublicKeyBase64Url` decoded.
    pub ml_kem_public_key: &'a [u8],
}

/// Optional preview key public half (`null` for a web device, D28/D39).
pub struct RotationPreviewKeyV2<'a> {
    /// `keyId`.
    pub key_id: Uuid,
    /// `dhPublicKeyBase64Url` decoded.
    pub dh_public_key: &'a [u8; ED25519_PUBLIC_KEY_BYTES],
    /// `mlKemPublicKeyBase64Url` decoded.
    pub ml_kem_public_key: &'a [u8],
}

/// Public halves of the new genesis device.
pub struct RotationDevicePublicKeysV2<'a> {
    /// `deviceUuid` (the server keeps this id; `deviceKeyId` derives from it).
    pub device_uuid: Uuid,
    /// `identityDhPublicKeyBase64Url` decoded.
    pub identity_dh_public_key: &'a [u8; ED25519_PUBLIC_KEY_BYTES],
    /// `signingEd25519PublicKeyBase64Url` decoded.
    pub signing_ed25519_public_key: &'a [u8; ED25519_PUBLIC_KEY_BYTES],
    /// `signingMlDsa65PublicKeyBase64Url` decoded.
    pub signing_ml_dsa_65_public_key: &'a [u8],
    /// `signedPreKeyId`.
    pub signed_pre_key_id: Uuid,
    /// `signedPreKeyDhPublicKeyBase64Url` decoded.
    pub signed_pre_key_dh_public_key: &'a [u8; ED25519_PUBLIC_KEY_BYTES],
    /// `signedPreKeyMlKemPublicKeyBase64Url` decoded.
    pub signed_pre_key_ml_kem_public_key: &'a [u8],
    /// Signed `oneTimePreKeys` (≤ 48; the pool may be empty).
    pub one_time_pre_keys: &'a [RotationOneTimePreKeyV2<'a>],
    /// `previewKey` object or `None` (`null` on the wire).
    pub preview_key: Option<RotationPreviewKeyV2<'a>>,
}

/// The two signature halves of one §3.2 signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RotationSignatureHalvesV2 {
    /// Ed25519 half (base64url).
    pub ed25519_base64_url: String,
    /// ML-DSA-65 half (base64url).
    pub ml_dsa65_base64_url: String,
}

/// Signer port for the new epoch's active bundle.
///
/// The two preimages are distinct domains over the same canonical bundle:
/// `flora.fscp.v2.device-key-bundle | …` is signed by the device signing key,
/// `flora.fscp.v2.account-device-binding | …` by the new epoch account identity.
pub trait EpochRotationSignerV2 {
    /// Sign the device-bundle preimage with the new device's signing key.
    ///
    /// # Errors
    ///
    /// Caller-defined; surfaced as [`EpochRotationErrorV2::Signer`].
    fn sign_device_bundle(&self, preimage: &[u8]) -> Result<RotationSignatureHalvesV2, String>;

    /// Sign the account-device-binding preimage with the new epoch identity.
    ///
    /// # Errors
    ///
    /// Caller-defined; surfaced as [`EpochRotationErrorV2::Signer`].
    fn sign_account_binding(&self, preimage: &[u8]) -> Result<RotationSignatureHalvesV2, String>;
}

/// Build the active genesis `UserDeviceKey` v2 of the new epoch (§3.2/D21/D46).
///
/// The two signatures are produced by [`EpochRotationSignerV2`] and the result
/// is verified with the single `fcp_core` bundle verifier, so the returned value
/// is exactly a bundle the server will accept for `not_initialized`/`locked`
/// genesis creation.
///
/// # Errors
///
/// [`EpochRotationErrorV2::Malformed`] for a bad key length or pool size,
/// [`EpochRotationErrorV2::Signer`] when the host refuses, and
/// [`EpochRotationErrorV2::BundleRejected`] when the assembled bundle does not
/// verify (a wrong domain or preimage).
pub fn build_rotation_device_bundle_v2<S>(
    user_uuid: Uuid,
    key_epoch_id: Uuid,
    identity_ed25519_public_key: &[u8; ED25519_PUBLIC_KEY_BYTES],
    identity_ml_dsa_65_public_key: &[u8],
    device: &RotationDevicePublicKeysV2<'_>,
    signer: &S,
) -> Result<Value, EpochRotationErrorV2>
where
    S: EpochRotationSignerV2 + ?Sized,
{
    if identity_ml_dsa_65_public_key.len() != ML_DSA_65_PUBLIC_KEY_BYTES {
        return Err(EpochRotationErrorV2::Malformed(
            "newEpochAccountIdentityMlDsa65PublicKeyBase64Url",
        ));
    }
    if device.signing_ml_dsa_65_public_key.len() != ML_DSA_65_PUBLIC_KEY_BYTES {
        return Err(EpochRotationErrorV2::Malformed(
            "signingMlDsa65PublicKeyBase64Url",
        ));
    }
    for key in kem_public_keys(device) {
        if key.len() != ML_KEM_768_ENCAPSULATION_KEY_BYTES {
            return Err(EpochRotationErrorV2::Malformed("mlKemPublicKeyBase64Url"));
        }
    }
    if device.one_time_pre_keys.len() > FSCP_V2_MAX_ONE_TIME_PREKEYS {
        return Err(EpochRotationErrorV2::Malformed("oneTimePreKeys"));
    }

    let device_key_id = device_key_id_v2(&user_uuid, &device.device_uuid, &key_epoch_id);
    let one_time_pre_keys: Vec<Value> = device
        .one_time_pre_keys
        .iter()
        .map(|item| {
            json!({
                "preKeyId": item.pre_key_id.to_string(),
                "dhPublicKeyBase64Url": encode_base64url_v2(item.dh_public_key),
                "mlKemPublicKeyBase64Url": encode_base64url_v2(item.ml_kem_public_key),
            })
        })
        .collect();
    let preview_key = match &device.preview_key {
        None => Value::Null,
        Some(preview) => json!({
            "keyId": preview.key_id.to_string(),
            "dhPublicKeyBase64Url": encode_base64url_v2(preview.dh_public_key),
            "mlKemPublicKeyBase64Url": encode_base64url_v2(preview.ml_kem_public_key),
        }),
    };
    let mut bundle = json!({
        "version": 2,
        "bundleRevision": 1,
        "deviceKeyId": device_key_id.to_string(),
        "userUuid": user_uuid.to_string(),
        "deviceUuid": device.device_uuid.to_string(),
        "keyEpochId": key_epoch_id.to_string(),
        "identityDhPublicKeyBase64Url": encode_base64url_v2(device.identity_dh_public_key),
        "signingEd25519PublicKeyBase64Url": encode_base64url_v2(device.signing_ed25519_public_key),
        "signingMlDsa65PublicKeyBase64Url": encode_base64url_v2(device.signing_ml_dsa_65_public_key),
        "signedPreKeyId": device.signed_pre_key_id.to_string(),
        "signedPreKeyDhPublicKeyBase64Url": encode_base64url_v2(device.signed_pre_key_dh_public_key),
        "signedPreKeyMlKemPublicKeyBase64Url": encode_base64url_v2(device.signed_pre_key_ml_kem_public_key),
        "oneTimePreKeys": one_time_pre_keys,
        "previewKey": preview_key,
        "accountIdentity": {
            "ed25519PublicKeyBase64Url": encode_base64url_v2(identity_ed25519_public_key),
            "mlDsa65PublicKeyBase64Url": encode_base64url_v2(identity_ml_dsa_65_public_key),
        },
    });

    let unsigned = canonical_json_v2_bytes(&bundle)
        .map_err(|_| EpochRotationErrorV2::Malformed("newDeviceKeyBundle"))?;
    let device_preimage = signature_preimage(DEVICE_KEY_BUNDLE_DOMAIN, &unsigned);
    let account_preimage = signature_preimage(ACCOUNT_DEVICE_BINDING_DOMAIN, &unsigned);
    let device_signature = signer
        .sign_device_bundle(&device_preimage)
        .map_err(EpochRotationErrorV2::Signer)?;
    let account_signature = signer
        .sign_account_binding(&account_preimage)
        .map_err(EpochRotationErrorV2::Signer)?;
    let object = bundle
        .as_object_mut()
        .ok_or(EpochRotationErrorV2::Malformed("newDeviceKeyBundle"))?;
    object.insert(
        "deviceSignature".to_owned(),
        signature_value(&device_signature, "deviceSignature")?,
    );
    let account = object
        .get_mut("accountIdentity")
        .and_then(Value::as_object_mut)
        .ok_or(EpochRotationErrorV2::Malformed("accountIdentity"))?;
    account.insert(
        "signature".to_owned(),
        signature_value(&account_signature, "accountIdentity.signature")?,
    );

    verify_active_device_bundle_v2(&bundle).map_err(EpochRotationErrorV2::BundleRejected)?;
    Ok(bundle)
}

fn kem_public_keys<'a>(device: &'a RotationDevicePublicKeysV2<'a>) -> Vec<&'a [u8]> {
    let mut keys = Vec::with_capacity(2 + device.one_time_pre_keys.len());
    keys.push(device.signed_pre_key_ml_kem_public_key);
    keys.extend(
        device
            .one_time_pre_keys
            .iter()
            .map(|item| item.ml_kem_public_key),
    );
    if let Some(preview) = &device.preview_key {
        keys.push(preview.ml_kem_public_key);
    }
    keys
}

fn signature_preimage(domain: &str, canonical: &[u8]) -> Vec<u8> {
    let mut preimage = Vec::with_capacity(domain.len() + 3 + canonical.len());
    preimage.extend_from_slice(domain.as_bytes());
    preimage.extend_from_slice(b" | ");
    preimage.extend_from_slice(canonical);
    preimage
}

fn signature_value(
    halves: &RotationSignatureHalvesV2,
    field: &'static str,
) -> Result<Value, EpochRotationErrorV2> {
    // A half that is not base64url would fail the verifier; checking it here
    // keeps the signer bug attributable to the signer.
    let ed25519 = fscp_core::v2::decode_base64url_strict_v2(&halves.ed25519_base64_url)
        .map_err(|_| EpochRotationErrorV2::Signer(format!("{field}.ed25519Base64Url")))?;
    if ed25519.len() != 64 {
        return Err(EpochRotationErrorV2::Signer(format!(
            "{field}.ed25519Base64Url"
        )));
    }
    fscp_core::v2::decode_base64url_strict_v2(&halves.ml_dsa65_base64_url)
        .map_err(|_| EpochRotationErrorV2::Signer(format!("{field}.mlDsa65Base64Url")))?;
    Ok(json!({
        "ed25519Base64Url": halves.ed25519_base64_url,
        "mlDsa65Base64Url": halves.ml_dsa65_base64_url,
    }))
}

// ---------------------------------------------------------------------------
// New-epoch backup (§10.1)
// ---------------------------------------------------------------------------

/// Input of [`build_rotation_backup_plaintext_v2`].
pub struct RotationBackupInputV2<'a> {
    /// New primary epoch.
    pub new_key_epoch_id: Uuid,
    /// Previous primary epoch; it must not appear in the new plaintext.
    pub previous_primary_key_epoch_id: Uuid,
    /// New epoch root key (§10.1 `rootKeyBase64Url`).
    pub root_key: &'a RootKey,
    /// New epoch account identity private and public halves.
    pub identity: BackupAccountIdentityKeysV2<'a>,
}

/// Build the §10.1 plaintext of the rotation backup.
///
/// The plaintext carries exactly one `active` epoch (the new one) and no
/// sessions: the previous epoch's root key and identity are not copied, so after
/// the rotation the old history is unreadable (the decrypt-failure surface) even on
/// a device that completed the recovery.
///
/// # Errors
///
/// [`EpochRotationErrorV2::Malformed`] when the epochs collide and
/// [`EpochRotationErrorV2::Seal`] for a §10.1 limit/shape violation.
pub fn build_rotation_backup_plaintext_v2(
    input: &RotationBackupInputV2<'_>,
) -> Result<Value, EpochRotationErrorV2> {
    if input.previous_primary_key_epoch_id.is_nil() || input.new_key_epoch_id.is_nil() {
        return Err(EpochRotationErrorV2::Malformed("newKeyEpochId"));
    }
    if input.previous_primary_key_epoch_id == input.new_key_epoch_id {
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
// Plan validation and request body (§3.7)
// ---------------------------------------------------------------------------

/// Everything the rotation request is built from.
///
/// `new_device_key_bundle`, `key_backup` and `key_backup_plaintext` may come from
/// [`build_rotation_device_bundle_v2`], `seal_backup_v2` and
/// [`build_rotation_backup_plaintext_v2`]; this module re-checks their binding,
/// so a caller that assembled them differently still cannot send a mismatched
/// request.
pub struct RotationPlanV2<'a> {
    /// Account the rotation belongs to.
    pub user_uuid: Uuid,
    /// Current v2 primary epoch (the one that becomes `locked`).
    pub previous_primary_key_epoch_id: Uuid,
    /// Caller-generated idempotency key; retries must reuse it.
    pub idempotency_key: Uuid,
    /// Explicit UI confirmation of the data-loss message (§3.7).
    pub ux_confirmation_id: Uuid,
    /// Fresh account-recovery session (D29).
    pub account_recovery_session_id: Uuid,
    /// New primary epoch.
    pub new_key_epoch_id: Uuid,
    /// `newDeviceKeyId` of the genesis device.
    pub new_device_key_id: Uuid,
    /// New epoch root key; it must be the key sealed in the plaintext.
    pub root_key: &'a RootKey,
    /// New epoch account identity Ed25519 public half.
    pub identity_ed25519_public_key: &'a [u8; ED25519_PUBLIC_KEY_BYTES],
    /// New epoch account identity ML-DSA-65 public half.
    pub identity_ml_dsa_65_public_key: &'a [u8],
    /// Signed active bundle of the genesis device.
    pub new_device_key_bundle: &'a Value,
    /// Sealed v2 `UserE2EKeyBackup` (revision 1).
    pub key_backup: &'a Value,
    /// Plaintext the backup seals (single new epoch, no sessions).
    pub key_backup_plaintext: &'a Value,
}

/// Facts a verified rotation plan establishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifiedRotationV2 {
    /// `deviceUuid` of the genesis device.
    pub new_device_uuid: Uuid,
    /// `deviceKeyId` of the genesis device (UUIDv5 of user/device/epoch).
    pub new_device_key_id: Uuid,
}

/// Validate the plan against §3.7 before any request is sent.
///
/// Checks the new active bundle (§3.2, both signatures, identity/epoch/device
/// binding, `bundleRevision = 1`), the backup outer record (v2 metadata,
/// `primaryKeyEpochId`, `backupRevision = 1`, `epochSetRevision = 1`) and the
/// plaintext (exactly the new `active` epoch without sessions, no previous
/// epoch, the planned root key, `epochSetHash` commitment).
///
/// # Errors
///
/// [`EpochRotationErrorV2`] with the first broken invariant.
pub fn validate_rotation_plan_v2(
    plan: &RotationPlanV2<'_>,
) -> Result<VerifiedRotationV2, EpochRotationErrorV2> {
    if plan.idempotency_key.is_nil()
        || plan.ux_confirmation_id.is_nil()
        || plan.new_key_epoch_id.is_nil()
        || plan.new_device_key_id.is_nil()
        || plan.previous_primary_key_epoch_id.is_nil()
    {
        return Err(EpochRotationErrorV2::Malformed("ids"));
    }
    if plan.account_recovery_session_id.is_nil() {
        return Err(EpochRotationErrorV2::RecoverySessionRequired);
    }
    if plan.previous_primary_key_epoch_id == plan.new_key_epoch_id {
        return Err(EpochRotationErrorV2::Binding("newKeyEpochId"));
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
        for epoch in epochs {
            if epoch_uuid(epoch) == Some(plan.previous_primary_key_epoch_id) {
                return Err(EpochRotationErrorV2::PreviousEpochInBackup(
                    plan.previous_primary_key_epoch_id,
                ));
            }
        }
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

    Ok(VerifiedRotationV2 {
        new_device_uuid: verified.device_uuid,
        new_device_key_id: verified.device_key_id,
    })
}

fn epoch_uuid(epoch: &Value) -> Option<Uuid> {
    epoch.get("keyEpochId")?.as_str()?.parse().ok()
}

/// Build the exact §3.7 `POST .../epochs` body.
///
/// The field set is fixed: `idempotencyKey`, `uxConfirmationId`,
/// `accountRecoverySessionId`, `newKeyEpochId`,
/// `newEpochAccountIdentityPublicKeyBase64Url`,
/// `newEpochAccountIdentityMlDsa65PublicKeyBase64Url`, `newDeviceKeyId`,
/// `newDeviceKeyBundle`, `keyBackup`. A `stepUpToken` is never sent on the
/// `locked` rotation path, and the v1 identity fields do not exist in v2 (D46).
///
/// # Errors
///
/// [`EpochRotationErrorV2`] as [`validate_rotation_plan_v2`].
pub fn build_rotation_request_v2(plan: &RotationPlanV2<'_>) -> Result<Value, EpochRotationErrorV2> {
    validate_rotation_plan_v2(plan)?;
    let mut body = Map::new();
    body.insert(
        "idempotencyKey".to_owned(),
        Value::String(plan.idempotency_key.to_string()),
    );
    body.insert(
        "uxConfirmationId".to_owned(),
        Value::String(plan.ux_confirmation_id.to_string()),
    );
    body.insert(
        "accountRecoverySessionId".to_owned(),
        Value::String(plan.account_recovery_session_id.to_string()),
    );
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

// ---------------------------------------------------------------------------
// Local reset plan (§3.7, D22/D26/D35)
// ---------------------------------------------------------------------------

/// What the host must forget and start after a successful rotation.
///
/// The previous epoch's sessions, pre-key halves and identity must be dropped
/// (the new backup does not carry their keys, so their messages are unreadable);
/// the backup memories restart at the new epoch's first revisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EpochRotationResetV2 {
    /// Epoch whose local state is dropped.
    pub previous_primary_key_epoch_id: Uuid,
    /// New primary epoch.
    pub new_key_epoch_id: Uuid,
    /// Empty server watermark scoped to the new epoch.
    pub backup_watermark: BackupWatermarkV2,
    /// Revision pin of the new epoch's first records.
    pub revision_pin: BackupRevisionPinV2,
}

/// The local reset of a successful rotation (D22/D26/D35).
///
/// # Errors
///
/// [`EpochRotationErrorV2::Malformed`] for a nil or identical epoch pair.
pub fn rotation_reset_plan_v2(
    previous_primary_key_epoch_id: Uuid,
    new_key_epoch_id: Uuid,
) -> Result<EpochRotationResetV2, EpochRotationErrorV2> {
    if previous_primary_key_epoch_id.is_nil() || new_key_epoch_id.is_nil() {
        return Err(EpochRotationErrorV2::Malformed("ids"));
    }
    if previous_primary_key_epoch_id == new_key_epoch_id {
        return Err(EpochRotationErrorV2::Malformed("newKeyEpochId"));
    }
    Ok(EpochRotationResetV2 {
        previous_primary_key_epoch_id,
        new_key_epoch_id,
        backup_watermark: BackupWatermarkV2::empty(new_key_epoch_id),
        revision_pin: BackupRevisionPinV2::initial(
            new_key_epoch_id,
            FSCP_V2_ROTATION_BACKUP_REVISION,
            0,
            FSCP_V2_ROTATION_EPOCH_SET_REVISION,
        ),
    })
}

// ---------------------------------------------------------------------------
// Server refusal classification (§16)
// ---------------------------------------------------------------------------

/// Classify a §16 `code` returned by `POST .../epochs`.
///
/// `None` means the code is not a rotation refusal (success or transport-level
/// failure), so the caller must not treat the rotation as refused.
#[must_use]
pub fn classify_epoch_rotation_code_v2(code: &str) -> Option<EpochRotationRejectV2> {
    match code {
        "messaging.e2e.epochs.not_allowed_in_current_account_state" => {
            Some(EpochRotationRejectV2::NotAllowed)
        }
        "messaging.e2e.epochs.step_up_required" => Some(EpochRotationRejectV2::StepUpRequired),
        "messaging.e2e.key_backup.revision_conflict" => {
            Some(EpochRotationRejectV2::RevisionConflict)
        }
        "messaging.e2e.key_backup.epoch_mismatch" => Some(EpochRotationRejectV2::EpochMismatch),
        "messaging.e2e.key_backup.identity_conflict" => {
            Some(EpochRotationRejectV2::IdentityConflict)
        }
        "messaging.e2e.key_backup.unsupported_version" => {
            Some(EpochRotationRejectV2::UnsupportedVersion)
        }
        "messaging.e2e.key_backup.kdf_not_allowed" => Some(EpochRotationRejectV2::KdfNotAllowed),
        _ => None,
    }
}
