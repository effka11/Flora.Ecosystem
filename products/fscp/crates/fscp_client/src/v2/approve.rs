//! Approve v2 (`fscp_v2.md` §3.4; D30): the hybrid approve signature, the
//! server approve record and its binding to a pending target.
//!
//! The canonical line lives in [`super::device::device_approve_preimage_v2`];
//! this module owns everything around it:
//!
//! - **build** — refuse to sign for an approving device that is not `active` in
//!   the target's epoch, refuse self-approval, and hand the exact preimage to
//!   the host signer (the kernel never holds device private keys);
//! - **parse** — `GET /api/messaging/devices/{deviceId}/approve` returns the
//!   approving device, the approved keys and both signature halves plus
//!   `approvedAt`; the account, epoch and target device come from the caller's
//!   context and are bound by the signature, so a record approved in another
//!   epoch fails instead of being accepted;
//! - **verify** — both halves over the rebuilt preimage against the approving
//!   device's *registry* signing keys (`fscp_core` is the single verifier), with
//!   the same active/same-epoch rules applied to the binding the registry
//!   provided;
//! - **bind** — an approve record must cover exactly the pending bundle a
//!   device-to-device source is about to wrap to: `userUuid`, `deviceUuid`,
//!   `keyEpochId`, `deviceKeyId` and both signing keys. `deviceUuid`/
//!   `deviceKeyId` alone are not a trust anchor (§3.4/§10.4).
//!
//! # Why the binding matters
//!
//! A pending bundle proves only that its signing keys signed it: an attacker who
//! swaps in a self-signed pending bundle for the same `deviceUuid` keeps the same
//! `deviceKeyId` (the UUIDv5 derivation is over user/device/epoch). Only the
//! approve signature of an active device of that epoch names the *keys*, so it is
//! the one check that catches the swap.
//!
//! # Signing is a port
//!
//! [`DeviceApproveSignerV2`] mirrors `UnlockCompleteSignerV2` and
//! `EnvelopeSignerV2`: the host unseals the device signing key and returns both
//! halves. An approve record is never produced without an explicit signer call.

use fscp_core::v2::{
    decode_base64url_strict_v2, encode_base64url_v2, parse_created_at_v2,
    verify_hybrid_signature_v2,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::v2::backup::parse_lower_uuid;
use crate::v2::device::{PendingDeviceBundleFactsV2, device_approve_preimage_v2};
use crate::v2::error::DeviceApproveError;

/// Domain of the §3.4 approve payload.
pub const DEVICE_APPROVE_DOMAIN_V2: &str = "flora.messaging.device-approve.v2";

const ED25519_PUBLIC_KEY_BYTES: usize = 32;
const ML_DSA_65_PUBLIC_KEY_BYTES: usize = 1952;
const ED25519_SIGNATURE_BYTES: usize = 64;
const ML_DSA_65_SIGNATURE_BYTES: usize = 3309;

/// Exact key set of the server approve record
/// (`GET /api/messaging/devices/{deviceId}/approve`).
///
/// The record carries the approving device, the approved keys and both
/// signature halves; `userUuid`, `keyEpochId` and `newDeviceUuid` are the
/// caller's context (session + request path), not record fields.
const SERVER_RECORD_KEYS: &[&str] = &[
    "approvalMlDsa65SignatureBase64Url",
    "approvalSignatureBase64Url",
    "approvedAt",
    "approvingDeviceUuid",
    "newDeviceKeyId",
    "newDeviceSigningEd25519PublicKeyBase64Url",
    "newDeviceSigningMlDsa65PublicKeyBase64Url",
];

/// Registry lifecycle used by the approve rules (§3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DeviceApproveApproverStatusV2 {
    /// Trusted in the epoch; the only status allowed to approve.
    Active,
    /// Registered but not approved: may not approve another device.
    Pending,
    /// Revoked: may not approve anything.
    Revoked,
}

impl DeviceApproveApproverStatusV2 {
    /// The server literal.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Pending => "pending",
            Self::Revoked => "revoked",
        }
    }

    /// Parse the server literal (case-insensitive: the v1 registry writes
    /// `Pending`/`Active`/`Revoked`).
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "active" => Some(Self::Active),
            "pending" => Some(Self::Pending),
            "revoked" => Some(Self::Revoked),
            _ => None,
        }
    }
}

/// The two signature halves of one approve record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceApproveHalvesV2 {
    /// Ed25519 half (base64url, 64 bytes).
    pub ed25519_base64_url: String,
    /// ML-DSA-65 half (base64url, 3309 bytes).
    pub ml_dsa65_base64_url: String,
}

/// Signer port for the approve payload (§3.4).
///
/// The kernel never holds device signing private keys: the host unseals them
/// and signs the exact preimage string with both halves.
pub trait DeviceApproveSignerV2 {
    /// Sign `preimage` with the approving device's hybrid signing key.
    ///
    /// # Errors
    ///
    /// Caller-defined; surfaced as [`DeviceApproveError::Signer`].
    fn sign_device_approve(&self, preimage: &str) -> Result<DeviceApproveHalvesV2, String>;
}

/// Target side of one approve: the keys the approve is supposed to cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceApproveTargetV2 {
    /// `newDeviceUuid`.
    pub device_uuid: Uuid,
    /// `newDeviceKeyId` (UUIDv5 of user/device/epoch).
    pub device_key_id: Uuid,
    /// `signingEd25519PublicKeyBase64Url` of the pending bundle.
    pub signing_ed25519_public_key_base64_url: String,
    /// `signingMlDsa65PublicKeyBase64Url` of the pending bundle.
    pub signing_ml_dsa_65_public_key_base64_url: String,
}

impl DeviceApproveTargetV2 {
    /// The keys a *verified* pending bundle carries.
    #[must_use]
    pub fn from_pending_facts(facts: &PendingDeviceBundleFactsV2) -> Self {
        Self {
            device_uuid: facts.device_uuid,
            device_key_id: facts.device_key_id,
            signing_ed25519_public_key_base64_url: encode_base64url_v2(
                &facts.signing_ed25519_public_key,
            ),
            signing_ml_dsa_65_public_key_base64_url: encode_base64url_v2(
                &facts.signing_ml_dsa_65_public_key,
            ),
        }
    }
}

/// The approving device as the caller's registry reports it (build side).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceApproveApproverV2 {
    /// `approvingDeviceUuid`.
    pub device_uuid: Uuid,
    /// Epoch the approving device is registered in.
    pub key_epoch_id: Uuid,
    /// Registry lifecycle of the approving device.
    pub status: DeviceApproveApproverStatusV2,
}

/// The approving device's registry binding with its signing keys (verify side).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceApproveVerifierV2 {
    /// `approvingDeviceUuid`.
    pub device_uuid: Uuid,
    /// Epoch the approving device is registered in.
    pub key_epoch_id: Uuid,
    /// Registry lifecycle of the approving device.
    pub status: DeviceApproveApproverStatusV2,
    /// `signingEd25519PublicKeyBase64Url` from the registry bundle.
    pub signing_ed25519_public_key_base64_url: String,
    /// `signingMlDsa65PublicKeyBase64Url` from the registry bundle.
    pub signing_ml_dsa_65_public_key_base64_url: String,
}

/// The §3.4 payload without the signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceApprovePayloadV2 {
    /// `userUuid`.
    pub user_uuid: Uuid,
    /// `keyEpochId`.
    pub key_epoch_id: Uuid,
    /// `newDeviceUuid`.
    pub new_device_uuid: Uuid,
    /// `approvingDeviceUuid`.
    pub approving_device_uuid: Uuid,
    /// `newDeviceKeyId`.
    pub new_device_key_id: Uuid,
    /// `newDeviceSigningEd25519PublicKey`.
    pub new_device_signing_ed25519_public_key_base64_url: String,
    /// `newDeviceSigningMlDsa65PublicKey`.
    pub new_device_signing_ml_dsa_65_public_key_base64_url: String,
}

impl DeviceApprovePayloadV2 {
    /// The exact UTF-8 line both halves sign (§3.4).
    #[must_use]
    pub fn preimage(&self) -> String {
        device_approve_preimage_v2(
            self.user_uuid,
            self.key_epoch_id,
            self.new_device_uuid,
            self.approving_device_uuid,
            self.new_device_key_id,
            &self.new_device_signing_ed25519_public_key_base64_url,
            &self.new_device_signing_ml_dsa_65_public_key_base64_url,
        )
    }
}

/// A verified-or-verifiable approve record: the payload plus both signature
/// halves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceApproveRecordV2 {
    /// Signed payload.
    pub payload: DeviceApprovePayloadV2,
    /// Hybrid signature over [`DeviceApprovePayloadV2::preimage`].
    pub signature: DeviceApproveHalvesV2,
}

/// The caller's context for a server approve record (§3.4).
///
/// The record returned by `GET /api/messaging/devices/{deviceId}/approve` names
/// the approving device and the approved keys only; the request path (the target
/// device) and the session (the account and the epoch under recovery) are the
/// other three preimage fields. A record approved in another epoch therefore
/// fails its signature against this context instead of being accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceApproveRecordContextV2 {
    /// Account the approve belongs to.
    pub user_uuid: Uuid,
    /// Epoch of both devices.
    pub key_epoch_id: Uuid,
    /// Target device (`newDeviceUuid`), the `{deviceId}` of the request path.
    pub new_device_uuid: Uuid,
}

impl DeviceApproveRecordV2 {
    /// Parse the server approve record and rebuild the signed payload with the
    /// caller's context.
    ///
    /// The object must carry exactly the seven server fields, both signature
    /// halves of full length, canonical lowercase UUIDs and a valid
    /// `approvedAt` timestamp. `approvedAt` is server metadata and is not part of
    /// the §3.4 payload, so it is validated and **not** retained: the record this
    /// returns is the signed approve, not the server row.
    ///
    /// # Errors
    ///
    /// [`DeviceApproveError::Malformed`] for any structural problem, including a
    /// missing/extra field, a non-canonical UUID, a key/signature of the wrong
    /// length and a malformed `approvedAt`.
    pub fn from_server_json_v2(
        value: &Value,
        context: &DeviceApproveRecordContextV2,
    ) -> Result<Self, DeviceApproveError> {
        let object = value
            .as_object()
            .ok_or(DeviceApproveError::Malformed("approve record"))?;
        if object.len() != SERVER_RECORD_KEYS.len()
            || object
                .keys()
                .any(|key| !SERVER_RECORD_KEYS.contains(&key.as_str()))
        {
            return Err(DeviceApproveError::Malformed("approve record fields"));
        }
        let uuid = |field: &'static str| -> Result<Uuid, DeviceApproveError> {
            let raw = object
                .get(field)
                .and_then(Value::as_str)
                .ok_or(DeviceApproveError::Malformed(field))?;
            parse_lower_uuid(raw).ok_or(DeviceApproveError::Malformed(field))
        };
        let b64 = |field: &'static str, expected: usize| -> Result<String, DeviceApproveError> {
            let raw = object
                .get(field)
                .and_then(Value::as_str)
                .ok_or(DeviceApproveError::Malformed(field))?;
            let decoded = decode_base64url_strict_v2(raw)
                .map_err(|_| DeviceApproveError::Malformed(field))?;
            if decoded.len() != expected {
                return Err(DeviceApproveError::Malformed(field));
            }
            Ok(raw.to_owned())
        };
        let approved_at = object
            .get("approvedAt")
            .and_then(Value::as_str)
            .ok_or(DeviceApproveError::Malformed("approvedAt"))?;
        parse_created_at_v2(approved_at)
            .map_err(|_| DeviceApproveError::Malformed("approvedAt"))?;
        Ok(Self {
            payload: DeviceApprovePayloadV2 {
                user_uuid: context.user_uuid,
                key_epoch_id: context.key_epoch_id,
                new_device_uuid: context.new_device_uuid,
                approving_device_uuid: uuid("approvingDeviceUuid")?,
                new_device_key_id: uuid("newDeviceKeyId")?,
                new_device_signing_ed25519_public_key_base64_url: b64(
                    "newDeviceSigningEd25519PublicKeyBase64Url",
                    ED25519_PUBLIC_KEY_BYTES,
                )?,
                new_device_signing_ml_dsa_65_public_key_base64_url: b64(
                    "newDeviceSigningMlDsa65PublicKeyBase64Url",
                    ML_DSA_65_PUBLIC_KEY_BYTES,
                )?,
            },
            signature: DeviceApproveHalvesV2 {
                ed25519_base64_url: b64("approvalSignatureBase64Url", ED25519_SIGNATURE_BYTES)?,
                ml_dsa65_base64_url: b64(
                    "approvalMlDsa65SignatureBase64Url",
                    ML_DSA_65_SIGNATURE_BYTES,
                )?,
            },
        })
    }

    /// `POST .../devices/{deviceUuid}/approve` body: exactly the
    /// `ApproveDeviceV2RequestDto` field set (`userUuid`, `keyEpochId` and
    /// `newDeviceUuid` travel in the request context, not in the body).
    ///
    /// Sending more fields would be a protocol drift: the server takes both
    /// signatures and the approved keys only.
    #[must_use]
    pub fn to_request_json_v2(&self) -> Value {
        json!({
            "approvingDeviceUuid": self.payload.approving_device_uuid.to_string(),
            "newDeviceKeyId": self.payload.new_device_key_id.to_string(),
            "newDeviceSigningEd25519PublicKeyBase64Url":
                self.payload.new_device_signing_ed25519_public_key_base64_url,
            "newDeviceSigningMlDsa65PublicKeyBase64Url":
                self.payload.new_device_signing_ml_dsa_65_public_key_base64_url,
            "approvalSignatureBase64Url": self.signature.ed25519_base64_url,
            "approvalMlDsa65SignatureBase64Url": self.signature.ml_dsa65_base64_url,
        })
    }

    /// Verify both signature halves against the approving device's registry
    /// binding and the §3.4 activity rules.
    ///
    /// The record's own `userUuid`/`keyEpochId`/`newDeviceUuid` are covered by
    /// the signature; comparing them with the caller's expectation is the
    /// caller's job (`check_approve_covers_pending_target_v2` for a pending
    /// target, the account check for a standalone approve).
    ///
    /// # Errors
    ///
    /// [`DeviceApproveError::ApproverNotActive`] when the binding is not
    /// `active`, [`DeviceApproveError::ApproverEpochMismatch`] when it belongs
    /// to another epoch, [`DeviceApproveError::ApproverIsTarget`] for
    /// self-approval, [`DeviceApproveError::ApproverMismatch`] when the record
    /// names another device, and [`DeviceApproveError::SignatureRejected`] when
    /// either half fails.
    pub fn verify(&self, approver: &DeviceApproveVerifierV2) -> Result<(), DeviceApproveError> {
        if approver.device_uuid != self.payload.approving_device_uuid {
            return Err(DeviceApproveError::ApproverMismatch);
        }
        if self.payload.approving_device_uuid == self.payload.new_device_uuid {
            return Err(DeviceApproveError::ApproverIsTarget);
        }
        if approver.status != DeviceApproveApproverStatusV2::Active {
            return Err(DeviceApproveError::ApproverNotActive);
        }
        if approver.key_epoch_id != self.payload.key_epoch_id {
            return Err(DeviceApproveError::ApproverEpochMismatch);
        }
        let ed25519_public_key: [u8; ED25519_PUBLIC_KEY_BYTES] =
            decode_base64url_strict_v2(&approver.signing_ed25519_public_key_base64_url)
                .map_err(|_| DeviceApproveError::Malformed("approver ed25519 key"))?
                .try_into()
                .map_err(|_| DeviceApproveError::Malformed("approver ed25519 key"))?;
        let ml_dsa_65_public_key =
            decode_base64url_strict_v2(&approver.signing_ml_dsa_65_public_key_base64_url)
                .map_err(|_| DeviceApproveError::Malformed("approver ml-dsa-65 key"))?;
        let ed25519_signature: [u8; ED25519_SIGNATURE_BYTES] =
            decode_base64url_strict_v2(&self.signature.ed25519_base64_url)
                .map_err(|_| DeviceApproveError::Malformed("approvalSignatureBase64Url"))?
                .try_into()
                .map_err(|_| DeviceApproveError::Malformed("approvalSignatureBase64Url"))?;
        let ml_dsa_65_signature =
            decode_base64url_strict_v2(&self.signature.ml_dsa65_base64_url)
                .map_err(|_| DeviceApproveError::Malformed("approvalMlDsa65SignatureBase64Url"))?;
        verify_hybrid_signature_v2(
            &ed25519_public_key,
            &ml_dsa_65_public_key,
            self.payload.preimage().as_bytes(),
            &ed25519_signature,
            &ml_dsa_65_signature,
        )
        .map_err(DeviceApproveError::SignatureRejected)
    }
}

/// Input of one approve build.
#[derive(Debug, Clone, Copy)]
pub struct DeviceApproveInputV2<'a> {
    /// Account the approve belongs to.
    pub user_uuid: Uuid,
    /// Epoch of both devices.
    pub key_epoch_id: Uuid,
    /// Pending device's keys.
    pub new_device: &'a DeviceApproveTargetV2,
    /// Approving device as the registry reports it.
    pub approving_device: &'a DeviceApproveApproverV2,
}

/// Build and sign one approve record (§3.4).
///
/// # Errors
///
/// [`DeviceApproveError::ApproverNotActive`] /
/// [`DeviceApproveError::ApproverEpochMismatch`] /
/// [`DeviceApproveError::ApproverIsTarget`] when the approving device may not
/// sign this approve, [`DeviceApproveError::Malformed`] for a key that is not a
/// 32-byte Ed25519 / 1952-byte ML-DSA-65 public key,
/// [`DeviceApproveError::KeyIdDerivation`] when `newDeviceKeyId` is not the
/// UUIDv5 derivation, and [`DeviceApproveError::Signer`] when the host signer
/// fails or returns a half of the wrong length.
pub fn build_device_approve_v2<S>(
    input: &DeviceApproveInputV2<'_>,
    signer: &S,
) -> Result<DeviceApproveRecordV2, DeviceApproveError>
where
    S: DeviceApproveSignerV2 + ?Sized,
{
    let approver = input.approving_device;
    if approver.status != DeviceApproveApproverStatusV2::Active {
        return Err(DeviceApproveError::ApproverNotActive);
    }
    if approver.key_epoch_id != input.key_epoch_id {
        return Err(DeviceApproveError::ApproverEpochMismatch);
    }
    if approver.device_uuid == input.new_device.device_uuid {
        return Err(DeviceApproveError::ApproverIsTarget);
    }
    if input.new_device.device_key_id
        != fscp_core::v2::device_key_id_v2(
            &input.user_uuid,
            &input.new_device.device_uuid,
            &input.key_epoch_id,
        )
    {
        return Err(DeviceApproveError::KeyIdDerivation);
    }
    require_public_key(
        &input.new_device.signing_ed25519_public_key_base64_url,
        ED25519_PUBLIC_KEY_BYTES,
        "newDeviceSigningEd25519PublicKeyBase64Url",
    )?;
    require_public_key(
        &input.new_device.signing_ml_dsa_65_public_key_base64_url,
        ML_DSA_65_PUBLIC_KEY_BYTES,
        "newDeviceSigningMlDsa65PublicKeyBase64Url",
    )?;

    let payload = DeviceApprovePayloadV2 {
        user_uuid: input.user_uuid,
        key_epoch_id: input.key_epoch_id,
        new_device_uuid: input.new_device.device_uuid,
        approving_device_uuid: approver.device_uuid,
        new_device_key_id: input.new_device.device_key_id,
        new_device_signing_ed25519_public_key_base64_url: input
            .new_device
            .signing_ed25519_public_key_base64_url
            .clone(),
        new_device_signing_ml_dsa_65_public_key_base64_url: input
            .new_device
            .signing_ml_dsa_65_public_key_base64_url
            .clone(),
    };
    let signature = signer
        .sign_device_approve(&payload.preimage())
        .map_err(DeviceApproveError::Signer)?;
    require_public_key(
        &signature.ed25519_base64_url,
        ED25519_SIGNATURE_BYTES,
        "approvalSignatureBase64Url",
    )?;
    require_public_key(
        &signature.ml_dsa65_base64_url,
        ML_DSA_65_SIGNATURE_BYTES,
        "approvalMlDsa65SignatureBase64Url",
    )?;
    Ok(DeviceApproveRecordV2 { payload, signature })
}

/// Require that an approve record covers exactly the pending bundle the caller
/// verified (`fscp_v2.md` §3.4/§10.4).
///
/// `deviceUuid`/`deviceKeyId` are *not* sufficient: a swapped pending bundle for
/// the same device keeps both and changes only the signing keys.
///
/// # Errors
///
/// [`DeviceApproveError::TargetMismatch`] naming the first field that differs.
pub fn check_approve_covers_pending_target_v2(
    record: &DeviceApproveRecordV2,
    pending: &PendingDeviceBundleFactsV2,
) -> Result<(), DeviceApproveError> {
    let payload = &record.payload;
    if payload.user_uuid != pending.user_uuid {
        return Err(DeviceApproveError::TargetMismatch("userUuid"));
    }
    if payload.new_device_uuid != pending.device_uuid {
        return Err(DeviceApproveError::TargetMismatch("newDeviceUuid"));
    }
    if payload.key_epoch_id != pending.key_epoch_id {
        return Err(DeviceApproveError::TargetMismatch("keyEpochId"));
    }
    if payload.new_device_key_id != pending.device_key_id {
        return Err(DeviceApproveError::TargetMismatch("newDeviceKeyId"));
    }
    if payload.approving_device_uuid == pending.device_uuid {
        return Err(DeviceApproveError::ApproverIsTarget);
    }
    let ed25519 =
        decode_base64url_strict_v2(&payload.new_device_signing_ed25519_public_key_base64_url)
            .map_err(|_| {
                DeviceApproveError::Malformed("newDeviceSigningEd25519PublicKeyBase64Url")
            })?;
    if ed25519 != pending.signing_ed25519_public_key {
        return Err(DeviceApproveError::TargetMismatch(
            "newDeviceSigningEd25519PublicKey",
        ));
    }
    let ml_dsa_65 =
        decode_base64url_strict_v2(&payload.new_device_signing_ml_dsa_65_public_key_base64_url)
            .map_err(|_| {
                DeviceApproveError::Malformed("newDeviceSigningMlDsa65PublicKeyBase64Url")
            })?;
    if ml_dsa_65 != pending.signing_ml_dsa_65_public_key {
        return Err(DeviceApproveError::TargetMismatch(
            "newDeviceSigningMlDsa65PublicKey",
        ));
    }
    Ok(())
}

fn require_public_key(
    value: &str,
    expected: usize,
    field: &'static str,
) -> Result<(), DeviceApproveError> {
    let decoded =
        decode_base64url_strict_v2(value).map_err(|_| DeviceApproveError::Malformed(field))?;
    if decoded.len() != expected {
        return Err(DeviceApproveError::Malformed(field));
    }
    Ok(())
}
