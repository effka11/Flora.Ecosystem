//! Device enrollment — legacy migration, pending registration, device listing and trusted-device
//! approve (`documents/security/e2e_security.md` §Devices).
//!
//! The server half of the flow exists in `flora-messaging`; this module is the I/O-free client
//! orchestration the host adapters call. It owns no UI and no storage: the pending device's keys
//! already live in [`FscpLocalMaterial`], the approve signature uses the local device signing key,
//! and every server call travels through [`FscpDeviceApi`].
//!
//! # Why a separate port
//!
//! [`crate::E2eApi`] is the bootstrap/backup surface and is implemented by every existing adapter
//! and fake. Device enrollment is a different concern with its own endpoints, so it gets its own
//! port instead of widening the established trait for all implementors.
//!
//! # Legacy migration
//!
//! The first shell device on an account that was created by the legacy client has no
//! `user_device_keys` row: the legacy flow published one agreement key into `user_e2e_keys` and
//! never enrolled a device. [`ensure_registered_device`] records that existing binding as the
//! epoch's genesis device through the server's migration route, so the account gets a trusted
//! device without inventing a second key and without a JWT-only self-approval of a *new* device.
//! The server only migrates the one binding stored in `user_e2e_keys`, only while the epoch has no
//! device rows, and every later device still needs a pending registration plus an active device's
//! signature.
//!
//! # Security invariants
//!
//! - The approve request is signed with the *stored* device signing key over the server's canonical
//!   `flora.messaging.device-approve.v1 | userUuid | keyEpochId | newDeviceUuid | approvingDeviceUuid`
//!   line; a JWT alone never makes a device trusted.
//! - The approving device must already carry a server-assigned id ([`FscpLocalMaterial::device_uuid_from_server`]);
//!   without one the call fails closed instead of inventing an id.
//! - Public and private halves come from the *device* keypair ([`FscpLocalMaterial::device_signing_private_key`] /
//!   [`FscpLocalMaterial::device_agreement_private_key`]): a browser enrolled through trusted-device
//!   recovery signs with its own keys, while legacy material keeps signing with the epoch halves.
//! - Device-list parsing is strict about the fields the kernel consumes and passes `status`
//!   through by name (`Pending` / `Active` / `Revoked`, anything else kept verbatim as unknown).
//! - An epoch that already lists devices but none with this client's keys is reported as
//!   [`FscpEnrollmentState::Foreign`]; the kernel never registers a duplicate or overwrites a row.
//!
//! # Per-browser identity
//!
//! A legacy account's browsers all present the same `user_e2e_keys` binding, so the registry
//! cannot tell them apart and a revoke hits every browser at once. [`convert_legacy_device_identity`]
//! upgrades one such profile: it keeps the epoch halves (messages and the password backup) and
//! attaches a fresh device keypair, registered `pending` and approved by the epoch's active row —
//! which signs with the same epoch signing key this profile holds. Any later device still needs a
//! pending registration plus an active device's approve; the conversion only gives an already
//! trusted browser its own registry row.

use std::future::Future;

use flora_client::Rng;
use fscp_client::{
    DeviceApproveFields, FscpDeviceKeys, FscpLocalMaterial, device_approve_canonical,
};
use fscp_crypto::base64url;
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::x25519::X25519Keypair;
use serde_json::Value;

use crate::TransportError;
use crate::keys::device_agreement_public_key_base64_url;
use crate::resolve::fill_from_rng;

/// The device-registry calls of `e2e_security.md` §Devices.
///
/// Payloads stay [`Value`]: the server DTOs are generated in `flora-messaging-contracts`, but the
/// client crate does not depend on Social contracts, and the shapes here are flat objects.
pub trait FscpDeviceApi {
    /// `POST /api/messaging/e2e/epochs/{keyEpochId}/devices/migrate-legacy`.
    ///
    /// Records the account's existing `user_e2e_keys` binding as the epoch's genesis device.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the call fails.
    fn migrate_legacy_device(
        &self,
        key_epoch_id: &str,
        payload: &Value,
    ) -> impl Future<Output = Result<Value, TransportError>>;

    /// `POST /api/messaging/e2e/epochs/{keyEpochId}/devices/pending`.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the call fails.
    fn add_pending_device(
        &self,
        key_epoch_id: &str,
        payload: &Value,
    ) -> impl Future<Output = Result<Value, TransportError>>;

    /// `GET /api/messaging/e2e/epochs/{keyEpochId}/devices`.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the call fails.
    fn list_devices(
        &self,
        key_epoch_id: &str,
    ) -> impl Future<Output = Result<Value, TransportError>>;

    /// `POST /api/messaging/e2e/epochs/{keyEpochId}/devices/{deviceUuid}/approve`.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the call fails.
    fn approve_device(
        &self,
        key_epoch_id: &str,
        device_uuid: &str,
        payload: &Value,
    ) -> impl Future<Output = Result<Value, TransportError>>;
}

/// Failure of one enrollment step.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpDeviceError {
    /// The server call failed (network, status, deadline).
    #[error(transparent)]
    Transport(#[from] TransportError),
    /// The server payload lacks a field the kernel consumes.
    #[error("FSCP devices: malformed server payload.")]
    Protocol,
    /// The local material carries no server device id, so it cannot approve another device.
    #[error("FSCP devices: this device has no server device id.")]
    NotRegistered,
    /// The stored signing key is not a valid Ed25519 secret.
    #[error("FSCP devices: signing key is invalid.")]
    Signing,
    /// The host entropy source failed while generating a device keypair.
    #[error("FSCP devices: random source failed.")]
    RandomSource,
}

/// `status` of one `user_device_keys` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FscpDeviceStatus {
    /// Registered, waiting for an active device of the same epoch to approve it.
    Pending,
    /// Trusted in this epoch.
    Active,
    /// Revoked; the server refuses it as an approve source or recovery target.
    Revoked,
    /// A status this client does not know (forward compatibility).
    Unknown(String),
}

impl FscpDeviceStatus {
    /// The server's literal status string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Pending => "Pending",
            Self::Active => "Active",
            Self::Revoked => "Revoked",
            Self::Unknown(value) => value,
        }
    }

    fn from_server(value: &str) -> Self {
        match value {
            "Pending" => Self::Pending,
            "Active" => Self::Active,
            "Revoked" => Self::Revoked,
            other => Self::Unknown(other.to_string()),
        }
    }
}

/// One entry of `GET .../epochs/{keyEpochId}/devices`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpDeviceEntry {
    /// Server device id (UUID).
    pub device_uuid: String,
    /// Epoch the device is bound to.
    pub key_epoch_id: String,
    /// Human-readable label; empty when the client registered none.
    pub display_name: String,
    /// Ed25519 public key used by `device-approve` and D2D signatures.
    pub signing_public_key_base64_url: String,
    /// X25519 public key the D2D recovery envelope is encrypted to.
    pub agreement_public_key_base64_url: String,
    /// Trust status in this epoch.
    pub status: FscpDeviceStatus,
    /// Server `createdAt` string, passed through.
    pub created_at: String,
}

/// Result of a successful pending registration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpPendingDevice {
    /// Server id of the pending device; the target of the later approve.
    pub device_uuid: String,
}

/// Registry state of the local device in one epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FscpEnrollmentState {
    /// Registered and trusted in the epoch; this device may approve others.
    Active,
    /// Registered, waiting for an active device of the same epoch to approve it.
    Pending,
    /// Registered but revoked; the server refuses it.
    Revoked,
    /// A status this client does not know; kept verbatim (forward compatibility).
    Unknown(String),
    /// The epoch lists devices, but none carries this client's keys.
    Foreign,
}

impl FscpEnrollmentState {
    /// The server's literal status string; `Foreign` has no server row.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Active => "Active",
            Self::Pending => "Pending",
            Self::Revoked => "Revoked",
            Self::Unknown(value) => value,
            Self::Foreign => "Foreign",
        }
    }
}

/// What [`ensure_registered_device`] found and wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpDeviceEnrollment {
    /// State of this device's binding in the epoch.
    pub state: FscpEnrollmentState,
    /// Server device id, when a row carries this client's keys.
    pub device_uuid: Option<String>,
    /// Every device row the epoch lists, as the server returned it.
    pub devices: Vec<FscpDeviceEntry>,
}

/// Result of a successful approve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpDeviceApproval {
    /// The device that became active.
    pub device_uuid: String,
    /// Short-lived token `unlock-complete` needs when the account is `recovering`.
    pub trusted_device_approval_token: Option<String>,
}

/// Registers this device's public keys as pending in `key_epoch_id`.
///
/// The caller supplies the material that will later sign messages; the public halves are derived
/// here so registration cannot publish a key the client does not hold.
///
/// # Errors
///
/// [`FscpDeviceError::Signing`] when the stored signing key is malformed,
/// [`FscpDeviceError::Transport`] when the server call fails, and
/// [`FscpDeviceError::Protocol`] when the response has no `deviceUuid`.
pub async fn register_pending_device<A: FscpDeviceApi>(
    api: &A,
    material: &FscpLocalMaterial,
    key_epoch_id: &str,
    display_name: &str,
) -> Result<FscpPendingDevice, FscpDeviceError> {
    let payload = pending_payload(material, display_name)?;
    let raw = api
        .add_pending_device(key_epoch_id.trim(), &payload)
        .await
        .map_err(FscpDeviceError::Transport)?;
    Ok(FscpPendingDevice {
        device_uuid: required_string(&raw, "deviceUuid")?,
    })
}

/// Lists the devices bound to `key_epoch_id`.
///
/// # Errors
///
/// [`FscpDeviceError::Transport`] when the call fails and [`FscpDeviceError::Protocol`] when the
/// payload is not a device array.
pub async fn list_devices<A: FscpDeviceApi>(
    api: &A,
    key_epoch_id: &str,
) -> Result<Vec<FscpDeviceEntry>, FscpDeviceError> {
    let epoch = key_epoch_id.trim();
    let raw = api
        .list_devices(epoch)
        .await
        .map_err(FscpDeviceError::Transport)?;
    let entries = parse_device_entries(&raw)?;
    // The endpoint is epoch-scoped: a row bound to another epoch is a server bug, and using it
    // could approve a device in the wrong scope.
    if entries
        .iter()
        .any(|entry| !entry.key_epoch_id.eq_ignore_ascii_case(epoch))
    {
        return Err(FscpDeviceError::Protocol);
    }
    Ok(entries)
}

/// Approves `new_device_uuid` with this device's signing key.
///
/// The canonical line follows the server (`flora.messaging.device-approve.v1`, ids lowercased and
/// trimmed) so an uppercase UUID from a UI cannot produce an unverifiable signature.
///
/// # Errors
///
/// [`FscpDeviceError::NotRegistered`] when the local material has no server device id,
/// [`FscpDeviceError::Signing`] when the key is malformed, [`FscpDeviceError::Transport`] when the
/// server call fails, and [`FscpDeviceError::Protocol`] when the response has no `deviceUuid`.
pub async fn approve_pending_device<A: FscpDeviceApi>(
    api: &A,
    material: &FscpLocalMaterial,
    owner_user_uuid: &str,
    key_epoch_id: &str,
    new_device_uuid: &str,
) -> Result<FscpDeviceApproval, FscpDeviceError> {
    let approving_device_uuid = material
        .device_uuid_from_server()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or(FscpDeviceError::NotRegistered)?
        .to_ascii_lowercase();
    approve_with_device(
        api,
        &approving_device_uuid,
        material.device_signing_private_key(),
        owner_user_uuid,
        key_epoch_id,
        new_device_uuid,
    )
    .await
}

/// Approves `new_device_uuid` with an explicit approving device id and signing key.
///
/// The conversion path knows the approving row from the server list, so it must not depend on the
/// profile already carrying that id; every other caller goes through [`approve_pending_device`].
async fn approve_with_device<A: FscpDeviceApi>(
    api: &A,
    approving_device_uuid: &str,
    signing_private_key: &[u8; 64],
    owner_user_uuid: &str,
    key_epoch_id: &str,
    new_device_uuid: &str,
) -> Result<FscpDeviceApproval, FscpDeviceError> {
    let approving_device_uuid = approving_device_uuid.trim().to_ascii_lowercase();
    let owner = owner_user_uuid.trim().to_ascii_lowercase();
    let key_epoch_id = key_epoch_id.trim().to_ascii_lowercase();
    let new_device_uuid = new_device_uuid.trim().to_ascii_lowercase();
    let canonical = approve_canonical(
        &owner,
        &key_epoch_id,
        &new_device_uuid,
        &approving_device_uuid,
    );
    let signing = Ed25519Keypair::from_secret_key_bytes(signing_private_key)
        .map_err(|_| FscpDeviceError::Signing)?;
    let signature = signing.sign_detached(canonical.as_bytes());
    let payload = serde_json::json!({
        "approvingDeviceUuid": approving_device_uuid,
        "approvalSignatureBase64Url": base64url::encode(signature.as_bytes()),
    });
    let raw = api
        .approve_device(&key_epoch_id, &new_device_uuid, &payload)
        .await
        .map_err(FscpDeviceError::Transport)?;
    let returned = required_string(&raw, "deviceUuid")?;
    // The server echoes the path id. A mismatch would hand out a registry row other than the one
    // this profile just registered, so it is a protocol fault, never a usable identity.
    if !returned.eq_ignore_ascii_case(&new_device_uuid) {
        return Err(FscpDeviceError::Protocol);
    }
    let trusted_device_approval_token = raw
        .get("trustedDeviceApprovalToken")
        .and_then(Value::as_str)
        .map(str::to_owned);
    Ok(FscpDeviceApproval {
        device_uuid: new_device_uuid,
        trusted_device_approval_token,
    })
}

/// Outcome of [`convert_legacy_device_identity`].
#[derive(Debug)]
pub enum FscpDeviceConversion {
    /// The profile already carries its own device keypair; nothing was read or written.
    AlreadyDeviceIdentity {
        /// Server id the profile already holds, when it is known.
        device_uuid: Option<String>,
    },
    /// A fresh device keypair is now registered and approved for this profile.
    Converted {
        /// Material with the new device halves and the server id of the new row.
        material: Box<FscpLocalMaterial>,
        /// Registry id of the new active row.
        device_uuid: String,
    },
    /// Nothing was written: the epoch has no active row carrying this profile's keys.
    NotEligible {
        /// State the registry reported instead.
        state: FscpEnrollmentState,
    },
}

/// Gives a legacy profile its own registry identity without touching the epoch halves.
///
/// The profile must currently match an **active** row (the migrated genesis device on a legacy
/// account). The conversion generates a fresh device keypair, registers its public halves as
/// `pending`, approves that row with the epoch signing key this profile holds, and returns the
/// material that now carries the device halves and the server id of the new row. A profile that
/// already has a device keypair, or is waiting for recovery, is reported without a write.
///
/// # Errors
///
/// [`FscpDeviceError::Signing`] when the local signing key is malformed,
/// [`FscpDeviceError::RandomSource`] when the host entropy source fails,
/// [`FscpDeviceError::Transport`] when a server call fails, and [`FscpDeviceError::Protocol`] when a
/// response is unusable. A registry that is not convertible is an `Ok(NotEligible)`.
pub async fn convert_legacy_device_identity<A, R>(
    api: &A,
    material: &FscpLocalMaterial,
    owner_user_uuid: &str,
    key_epoch_id: &str,
    display_name: &str,
    rng: &mut R,
) -> Result<FscpDeviceConversion, FscpDeviceError>
where
    A: FscpDeviceApi,
    R: Rng,
{
    if material.device_keys().is_some() {
        return Ok(FscpDeviceConversion::AlreadyDeviceIdentity {
            device_uuid: material.device_uuid_from_server().map(str::to_owned),
        });
    }
    // A pending profile waits for a trusted device; it must not approve itself.
    if material.pending_device_epoch().is_some() {
        return Ok(FscpDeviceConversion::NotEligible {
            state: FscpEnrollmentState::Pending,
        });
    }
    let enrollment = ensure_registered_device(api, material, key_epoch_id, display_name).await?;
    let FscpEnrollmentState::Active = enrollment.state else {
        return Ok(FscpDeviceConversion::NotEligible {
            state: enrollment.state,
        });
    };
    let approving_device_uuid = enrollment
        .device_uuid
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or(FscpDeviceError::NotRegistered)?
        .to_ascii_lowercase();

    let keys = generate_device_keys(rng)?;
    let base = material
        .with_device_uuid_from_server(material.device_uuid_from_server().map(str::to_owned));
    let pending_material = base.with_device_keys(keys);
    let pending =
        register_pending_device(api, &pending_material, key_epoch_id, display_name).await?;
    let new_device_uuid = pending.device_uuid.trim().to_ascii_lowercase();
    if uuid::Uuid::parse_str(&new_device_uuid).is_err() {
        return Err(FscpDeviceError::Protocol);
    }
    approve_with_device(
        api,
        &approving_device_uuid,
        material.device_signing_private_key(),
        owner_user_uuid,
        key_epoch_id,
        &new_device_uuid,
    )
    .await?;
    Ok(FscpDeviceConversion::Converted {
        material: Box::new(
            pending_material.with_device_uuid_from_server(Some(new_device_uuid.clone())),
        ),
        device_uuid: new_device_uuid,
    })
}

/// Fresh device keypair from the injected entropy source.
fn generate_device_keys<R: Rng>(rng: &mut R) -> Result<FscpDeviceKeys, FscpDeviceError> {
    let mut fill = |dst: &mut [u8]| {
        fill_from_rng(rng, dst);
        Ok(())
    };
    let agreement =
        X25519Keypair::generate(&mut fill).map_err(|_| FscpDeviceError::RandomSource)?;
    let signing = Ed25519Keypair::generate(&mut fill).map_err(|_| FscpDeviceError::RandomSource)?;
    Ok(FscpDeviceKeys::new(
        *agreement.secret_key().as_bytes(),
        *signing.secret_key_bytes(),
    ))
}

/// Ensures the local device has a registry row in `key_epoch_id`.
///
/// The three outcomes that do not need a write are reported as they are: an active match, a
/// pending match (this device cannot approve itself) and a revoked match. If the epoch lists no
/// devices at all, the account's legacy `user_e2e_keys` binding is migrated into the registry (the
/// server gates that on the stored agreement key), and the fresh list is returned. An epoch that
/// lists other devices is reported as [`FscpEnrollmentState::Foreign`] and no write is attempted.
///
/// # Errors
///
/// [`FscpDeviceError::Signing`] when the stored signing key is malformed,
/// [`FscpDeviceError::Transport`] when a call fails, and [`FscpDeviceError::Protocol`] when the
/// server accepts a migration but the row does not appear or carries other keys.
pub async fn ensure_registered_device<A: FscpDeviceApi>(
    api: &A,
    material: &FscpLocalMaterial,
    key_epoch_id: &str,
    display_name: &str,
) -> Result<FscpDeviceEnrollment, FscpDeviceError> {
    let epoch = key_epoch_id.trim();
    let signing = signing_public_key_base64url(material)?;
    let agreement = device_agreement_public_key_base64_url(material);
    let mut devices = list_devices(api, epoch).await?;

    if let Some(index) = matching_index(&devices, &signing, &agreement) {
        let state = enrollment_state(&devices[index].status);
        let device_uuid = Some(devices[index].device_uuid.clone());
        return Ok(FscpDeviceEnrollment {
            state,
            device_uuid,
            devices,
        });
    }
    if !devices.is_empty() {
        return Ok(FscpDeviceEnrollment {
            state: FscpEnrollmentState::Foreign,
            device_uuid: None,
            devices,
        });
    }

    let payload = pending_payload(material, display_name)?;
    api.migrate_legacy_device(epoch, &payload)
        .await
        .map_err(FscpDeviceError::Transport)?;
    devices = list_devices(api, epoch).await?;
    let index = matching_index(&devices, &signing, &agreement).ok_or(FscpDeviceError::Protocol)?;
    let state = enrollment_state(&devices[index].status);
    let device_uuid = Some(devices[index].device_uuid.clone());
    Ok(FscpDeviceEnrollment {
        state,
        device_uuid,
        devices,
    })
}

/// Strict parse of `GET .../devices`: a JSON array of complete entries.
///
/// # Errors
///
/// [`FscpDeviceError::Protocol`] when the value is not an array or an entry lacks a consumed field.
pub fn parse_device_entries(value: &Value) -> Result<Vec<FscpDeviceEntry>, FscpDeviceError> {
    let entries = value.as_array().ok_or(FscpDeviceError::Protocol)?;
    entries.iter().map(parse_device_entry).collect()
}

fn pending_payload(
    material: &FscpLocalMaterial,
    display_name: &str,
) -> Result<Value, FscpDeviceError> {
    Ok(serde_json::json!({
        "signingPublicKeyBase64Url": signing_public_key_base64url(material)?,
        "agreementPublicKeyBase64Url": device_agreement_public_key_base64_url(material),
        "displayName": display_name,
    }))
}

/// Public signing half of the *device* keypair (epoch identity for legacy material).
///
/// The registry registers and approves a device by this half, and the target-side
/// recovery panel shows its fingerprint before the user waits for the approve.
///
/// # Errors
///
/// [`FscpDeviceError::Signing`] when the stored signing key is malformed.
pub fn device_signing_public_key_base64_url(
    material: &FscpLocalMaterial,
) -> Result<String, FscpDeviceError> {
    signing_public_key_base64url(material)
}

/// Public signing half of the *device* keypair (epoch identity for legacy material).
fn signing_public_key_base64url(material: &FscpLocalMaterial) -> Result<String, FscpDeviceError> {
    let signing = Ed25519Keypair::from_secret_key_bytes(material.device_signing_private_key())
        .map_err(|_| FscpDeviceError::Signing)?;
    Ok(base64url::encode(signing.public_key().as_bytes()))
}

fn matching_index(devices: &[FscpDeviceEntry], signing: &str, agreement: &str) -> Option<usize> {
    devices.iter().position(|entry| {
        entry.signing_public_key_base64_url == signing
            && entry.agreement_public_key_base64_url == agreement
    })
}

pub(crate) fn enrollment_state(status: &FscpDeviceStatus) -> FscpEnrollmentState {
    match status {
        FscpDeviceStatus::Active => FscpEnrollmentState::Active,
        FscpDeviceStatus::Pending => FscpEnrollmentState::Pending,
        FscpDeviceStatus::Revoked => FscpEnrollmentState::Revoked,
        FscpDeviceStatus::Unknown(value) => FscpEnrollmentState::Unknown(value.clone()),
    }
}

fn approve_canonical(
    owner_user_uuid: &str,
    key_epoch_id: &str,
    new_device_uuid: &str,
    approving_device_uuid: &str,
) -> String {
    let owner = owner_user_uuid.trim().to_ascii_lowercase();
    let epoch = key_epoch_id.trim().to_ascii_lowercase();
    let new_device = new_device_uuid.trim().to_ascii_lowercase();
    let approving = approving_device_uuid.trim().to_ascii_lowercase();
    device_approve_canonical(&DeviceApproveFields {
        user_uuid: &owner,
        key_epoch_id: &epoch,
        new_device_uuid: &new_device,
        approving_device_uuid: &approving,
    })
}

fn parse_device_entry(value: &Value) -> Result<FscpDeviceEntry, FscpDeviceError> {
    let object = value.as_object().ok_or(FscpDeviceError::Protocol)?;
    Ok(FscpDeviceEntry {
        device_uuid: required_object_string(object, "deviceUuid")?,
        key_epoch_id: required_object_string(object, "keyEpochId")?,
        display_name: object
            .get("displayName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        signing_public_key_base64_url: required_object_string(object, "signingPublicKeyBase64Url")?,
        agreement_public_key_base64_url: required_object_string(
            object,
            "agreementPublicKeyBase64Url",
        )?,
        status: FscpDeviceStatus::from_server(&required_object_string(object, "status")?),
        created_at: required_object_string(object, "createdAt")?,
    })
}

fn required_string(value: &Value, key: &str) -> Result<String, FscpDeviceError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .ok_or(FscpDeviceError::Protocol)
}

fn required_object_string(
    object: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<String, FscpDeviceError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .ok_or(FscpDeviceError::Protocol)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fscp_client::FscpDeviceKeys;
    use serde_json::json;

    use crate::keys::agreement_public_key_base64_url;

    fn identity(seed: u8) -> FscpLocalMaterial {
        let signing = Ed25519Keypair::from_seed(&[seed; 32]);
        FscpLocalMaterial::new([seed; 32], *signing.secret_key_bytes(), None)
    }

    #[test]
    fn statuses_round_trip_and_unknown_is_kept() {
        assert_eq!(FscpDeviceStatus::from_server("Pending").as_str(), "Pending");
        assert_eq!(FscpDeviceStatus::from_server("Active").as_str(), "Active");
        assert_eq!(FscpDeviceStatus::from_server("Revoked").as_str(), "Revoked");
        assert_eq!(
            FscpDeviceStatus::from_server("Rotating").as_str(),
            "Rotating"
        );
    }

    #[test]
    fn the_device_signing_half_follows_the_device_keypair() {
        let epoch = identity(1);
        let device = FscpDeviceKeys::new(
            [2; 32],
            *Ed25519Keypair::from_seed(&[3; 32]).secret_key_bytes(),
        );
        let material = epoch.with_device_keys(device);
        let device_public = Ed25519Keypair::from_seed(&[3; 32]);
        assert_eq!(
            device_signing_public_key_base64_url(&material).expect("device signing half"),
            base64url::encode(device_public.public_key().as_bytes())
        );
        let legacy = identity(4);
        let legacy_public = Ed25519Keypair::from_seed(&[4; 32]);
        assert_eq!(
            device_signing_public_key_base64_url(&legacy).expect("legacy signing half"),
            base64url::encode(legacy_public.public_key().as_bytes())
        );
    }

    #[test]
    fn devices_parse_only_complete_entries() {
        let value = json!([{
            "deviceUuid": "11111111-1111-4111-8111-111111111111",
            "keyEpochId": "22222222-2222-4222-8222-222222222222",
            "signingPublicKeyBase64Url": "sss",
            "agreementPublicKeyBase64Url": "aaa",
            "status": "Pending",
            "createdAt": "2026-11-26T10:00:00Z"
        }]);
        let entry = parse_device_entries(&value).expect("one device");
        assert_eq!(entry.len(), 1);
        assert_eq!(entry[0].display_name, "");
        assert_eq!(entry[0].status, FscpDeviceStatus::Pending);

        assert!(matches!(
            parse_device_entries(&json!({})),
            Err(FscpDeviceError::Protocol)
        ));
        assert!(matches!(
            parse_device_entries(&json!([{ "deviceUuid": "1" }])),
            Err(FscpDeviceError::Protocol)
        ));
    }

    #[test]
    fn the_pending_payload_publishes_the_local_halves() {
        let material = identity(7);
        let payload = pending_payload(&material, "Phone").expect("payload");
        let signing = Ed25519Keypair::from_secret_key_bytes(material.signing_private_key())
            .expect("signing key");
        assert_eq!(
            payload["signingPublicKeyBase64Url"],
            base64url::encode(signing.public_key().as_bytes())
        );
        assert_eq!(
            payload["agreementPublicKeyBase64Url"],
            agreement_public_key_base64_url(&material)
        );
        assert_eq!(payload["displayName"], "Phone");
    }

    #[test]
    fn a_distinct_device_keypair_is_the_one_published() {
        let epoch = identity(1);
        let material = identity(2).with_device_keys(FscpDeviceKeys::from_epoch_material(&epoch));
        let payload = pending_payload(&material, "Browser").expect("payload");

        let device_signing =
            Ed25519Keypair::from_secret_key_bytes(material.device_signing_private_key())
                .expect("device signing key");
        assert_eq!(
            payload["signingPublicKeyBase64Url"],
            base64url::encode(device_signing.public_key().as_bytes())
        );
        assert_eq!(
            payload["agreementPublicKeyBase64Url"],
            device_agreement_public_key_base64_url(&material)
        );
        assert_ne!(
            payload["agreementPublicKeyBase64Url"],
            agreement_public_key_base64_url(&material)
        );
    }

    #[test]
    fn the_approve_canonical_lowercases_and_trims() {
        let canonical = approve_canonical(
            " AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA ",
            " BBBBBBBB-BBBB-4BBB-8BBB-BBBBBBBBBBBB ",
            " CCCCCCCC-CCCC-4CCC-8CCC-CCCCCCCCCCCC ",
            " DDDDDDDD-DDDD-4DDD-8DDD-DDDDDDDDDDDD ",
        );
        assert_eq!(
            canonical,
            "flora.messaging.device-approve.v1 | aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa | bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb | cccccccc-cccc-4ccc-8ccc-cccccccccccc | dddddddd-dddd-4ddd-8ddd-dddddddddddd"
        );
    }
}
