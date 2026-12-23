//! FSCP local device material — parity with the pure part of
//! `products/fscp/ts/src/keys.ts`.
//!
//! One FSCP identity per user per device: an X25519 agreement scalar (used to
//! receive recipient key envelopes) and an Ed25519 signing secret (used for
//! message signatures), plus the server-assigned device id. Key material lives in
//! zeroizing wrappers and is redacted from `Debug`.
//!
//! The TypeScript SoT also owns a storage side (`FscpKeyStorageAdapter`,
//! `loadFscpLocalMaterial`, `persistFscpLocalMaterial`, `clearFscpMaterialForUser`
//! and `loadOrCreateFscpLocalMaterial`). Those do I/O and call the upload
//! endpoint, so they stay with the host; only their I/O-free half — the
//! [`FscpProfileRecord`] codec, which pins the base64url variant and the empty
//! device-id rule — is mirrored here.
//!
//! Everything ambient is injected: identities are created from a caller-supplied
//! [`SecureRandom`]. The self-check never panics: any inconsistency or decode
//! failure is `false`, so a caller can refuse to overwrite the server backup.

use std::fmt;

use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use fscp_crypto::CryptoError;
use fscp_crypto::base64url;
use fscp_crypto::ed25519::{ED25519_SECRET_KEY_BYTES, Ed25519Keypair, verify_detached};
use fscp_crypto::random::SecureRandom;
use fscp_crypto::x25519::{
    X25519_PUBLIC_KEY_BYTES, X25519_SECRET_KEY_BYTES, X25519Keypair, X25519SecretKey,
};

/// Width of the agreement private key (`crypto_scalarmult_SCALARBYTES`).
pub const AGREEMENT_PRIVATE_KEY_BYTES: usize = X25519_SECRET_KEY_BYTES;
/// Width of the libsodium signing secret key (`seed ‖ public`).
pub const SIGNING_PRIVATE_KEY_BYTES: usize = ED25519_SECRET_KEY_BYTES;
/// Message signed and verified by [`local_material_self_check`].
pub const SELF_CHECK_PROBE: &[u8] = b"flora.fscp.self-check.v1";

/// Private halves of a device identity that differs from the epoch material.
///
/// A legacy (`bootstrap`) client signs and receives with one keypair: the epoch
/// root doubles as the device agreement key and the epoch identity as the device
/// signing key. A device enrolled through trusted-device recovery keeps its own
/// keypair for the registry and the D2D envelope while the epoch keys it recovers
/// stay separate, so the pair travels next to them. Secrets are zeroized on drop
/// and never appear in `Debug`.
pub struct FscpDeviceKeys {
    agreement_private_key: Zeroizing<[u8; AGREEMENT_PRIVATE_KEY_BYTES]>,
    signing_private_key: Zeroizing<[u8; SIGNING_PRIVATE_KEY_BYTES]>,
}

impl FscpDeviceKeys {
    /// Device halves rebuilt from their parts.
    #[must_use]
    pub fn new(
        agreement_private_key: [u8; AGREEMENT_PRIVATE_KEY_BYTES],
        signing_private_key: [u8; SIGNING_PRIVATE_KEY_BYTES],
    ) -> Self {
        Self {
            agreement_private_key: Zeroizing::new(agreement_private_key),
            signing_private_key: Zeroizing::new(signing_private_key),
        }
    }

    /// Copies the epoch halves as device halves (legacy single-key model).
    #[must_use]
    pub fn from_epoch_material(material: &FscpLocalMaterial) -> Self {
        Self::new(
            *material.agreement_private_key(),
            *material.signing_private_key(),
        )
    }

    /// Device agreement (X25519) private scalar.
    #[must_use]
    pub fn agreement_private_key(&self) -> &[u8; AGREEMENT_PRIVATE_KEY_BYTES] {
        &self.agreement_private_key
    }

    /// Device signing (Ed25519) secret key, libsodium layout `seed ‖ public`.
    #[must_use]
    pub fn signing_private_key(&self) -> &[u8; SIGNING_PRIVATE_KEY_BYTES] {
        &self.signing_private_key
    }
}

impl fmt::Debug for FscpDeviceKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FscpDeviceKeys")
            .field("agreement_private_key", &"<redacted>")
            .field("signing_private_key", &"<redacted>")
            .finish()
    }
}

/// Private FSCP material of one device.
///
/// Construct through [`create_initial_fscp_identity`],
/// [`local_material_from_profile_record`] or [`FscpLocalMaterial::new`]; read the
/// halves through the accessors. Secrets are zeroized on drop and never appear in
/// `Debug`.
///
/// The epoch halves keep serving messages and the password backup. When the device
/// was enrolled through trusted-device recovery, `device_keys` carries its own
/// keypair (the one registered in `user_device_keys`), and the accessors prefixed
/// with `device_` return those halves; legacy material returns the epoch halves.
/// `pending_device_epoch` marks a profile that holds only a pending device identity:
/// it must not be reconciled with `user_e2e_keys` until the recovery completed.
pub struct FscpLocalMaterial {
    agreement_private_key: Zeroizing<[u8; AGREEMENT_PRIVATE_KEY_BYTES]>,
    signing_private_key: Zeroizing<[u8; SIGNING_PRIVATE_KEY_BYTES]>,
    device_uuid_from_server: Option<String>,
    device_keys: Option<FscpDeviceKeys>,
    pending_device_epoch: Option<String>,
}

impl FscpLocalMaterial {
    /// Material rebuilt from its parts (restore from a backup or a profile record).
    #[must_use]
    pub fn new(
        agreement_private_key: [u8; AGREEMENT_PRIVATE_KEY_BYTES],
        signing_private_key: [u8; SIGNING_PRIVATE_KEY_BYTES],
        device_uuid_from_server: Option<String>,
    ) -> Self {
        Self {
            agreement_private_key: Zeroizing::new(agreement_private_key),
            signing_private_key: Zeroizing::new(signing_private_key),
            device_uuid_from_server,
            device_keys: None,
            pending_device_epoch: None,
        }
    }

    /// Agreement (X25519) private scalar.
    #[must_use]
    pub fn agreement_private_key(&self) -> &[u8; AGREEMENT_PRIVATE_KEY_BYTES] {
        &self.agreement_private_key
    }

    /// Signing (Ed25519) secret key, libsodium layout `seed ‖ public`.
    #[must_use]
    pub fn signing_private_key(&self) -> &[u8; SIGNING_PRIVATE_KEY_BYTES] {
        &self.signing_private_key
    }

    /// Device id assigned by the server, if the device was already registered.
    #[must_use]
    pub fn device_uuid_from_server(&self) -> Option<&str> {
        self.device_uuid_from_server.as_deref()
    }

    /// Records the device id returned by the server after publishing the
    /// agreement public key (the mutation `loadOrCreate` performs).
    pub fn set_device_uuid_from_server(&mut self, device_uuid: Option<String>) {
        self.device_uuid_from_server = device_uuid;
    }

    /// Device keypair, when it differs from the epoch halves.
    #[must_use]
    pub fn device_keys(&self) -> Option<&FscpDeviceKeys> {
        self.device_keys.as_ref()
    }

    /// Agreement scalar used for the device registry and the D2D envelope.
    #[must_use]
    pub fn device_agreement_private_key(&self) -> &[u8; AGREEMENT_PRIVATE_KEY_BYTES] {
        self.device_keys.as_ref().map_or(
            &self.agreement_private_key,
            FscpDeviceKeys::agreement_private_key,
        )
    }

    /// Signing secret used for the device registry and the D2D envelope.
    #[must_use]
    pub fn device_signing_private_key(&self) -> &[u8; SIGNING_PRIVATE_KEY_BYTES] {
        self.device_keys.as_ref().map_or(
            &self.signing_private_key,
            FscpDeviceKeys::signing_private_key,
        )
    }

    /// Epoch a pending device identity is enrolled in; `None` for usable material.
    #[must_use]
    pub fn pending_device_epoch(&self) -> Option<&str> {
        self.pending_device_epoch.as_deref()
    }

    /// Attaches a device keypair that differs from the epoch halves.
    #[must_use]
    pub fn with_device_keys(mut self, device_keys: FscpDeviceKeys) -> Self {
        self.device_keys = Some(device_keys);
        self
    }

    /// Marks (or clears) the profile as a pending device identity of `epoch`.
    pub fn set_pending_device_epoch(&mut self, epoch: Option<String>) {
        self.pending_device_epoch = epoch.filter(|value| !value.trim().is_empty());
    }

    /// Same halves and device state under another server device id.
    ///
    /// The bootstrap flows rebuild material after the server acknowledges a
    /// publish or a sync; a rebuild must not drop a distinct device identity or
    /// the pending marker, so they copy them through this constructor instead of
    /// [`FscpLocalMaterial::new`].
    #[must_use]
    pub fn with_device_uuid_from_server(&self, device_uuid: Option<String>) -> Self {
        Self {
            agreement_private_key: self.agreement_private_key.clone(),
            signing_private_key: self.signing_private_key.clone(),
            device_uuid_from_server: device_uuid,
            device_keys: self.device_keys.as_ref().map(|keys| {
                FscpDeviceKeys::new(*keys.agreement_private_key(), *keys.signing_private_key())
            }),
            pending_device_epoch: self.pending_device_epoch.clone(),
        }
    }
}

impl fmt::Debug for FscpLocalMaterial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FscpLocalMaterial")
            .field("agreement_private_key", &"<redacted>")
            .field("signing_private_key", &"<redacted>")
            .field("device_uuid_from_server", &self.device_uuid_from_server)
            .field("has_device_keys", &self.device_keys.is_some())
            .field("pending_device_epoch", &self.pending_device_epoch)
            .finish()
    }
}

/// Error returned when material cannot be rebuilt from its parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum FscpLocalMaterialError {
    /// The agreement secret was neither 32 bytes (`crypto_scalarmult` scalar) nor
    /// 64 bytes (a `crypto_box` secret key), so no scalar can be taken from it.
    #[error("FSCP: unexpected agreement private key length.")]
    UnexpectedAgreementSecretLength,
    /// The signing secret did not decode to the 64-byte libsodium layout.
    #[error("FSCP: unexpected signing private key length.")]
    UnexpectedSigningSecretLength,
    /// A base64url field of the profile record did not decode.
    #[error("FSCP: local material record is not decodable: {0}")]
    Decode(#[from] CryptoError),
    /// The record carries only one half of the device identity keypair.
    #[error("FSCP: local material record carries a partial device keypair.")]
    PartialDeviceKeys,
    /// The record's pending device epoch is not a canonical UUID.
    #[error("FSCP: local material record carries an invalid pending device epoch.")]
    InvalidPendingDeviceEpoch,
}

/// `agreementScalar32FromBoxSecret`: reduces a box secret key to its scalar.
///
/// A 32-byte input already is the scalar; a 64-byte `crypto_box` secret key
/// carries it in the first 32 bytes. Any other length is
/// [`FscpLocalMaterialError::UnexpectedAgreementSecretLength`].
///
/// # Errors
///
/// [`FscpLocalMaterialError::UnexpectedAgreementSecretLength`] unless `secret` is
/// 32 or 64 bytes long.
pub fn agreement_scalar32_from_box_secret(
    secret: &[u8],
) -> Result<Zeroizing<[u8; AGREEMENT_PRIVATE_KEY_BYTES]>, FscpLocalMaterialError> {
    if secret.len() != AGREEMENT_PRIVATE_KEY_BYTES
        && secret.len() != 2 * AGREEMENT_PRIVATE_KEY_BYTES
    {
        return Err(FscpLocalMaterialError::UnexpectedAgreementSecretLength);
    }
    let mut scalar = [0_u8; AGREEMENT_PRIVATE_KEY_BYTES];
    scalar.copy_from_slice(&secret[..AGREEMENT_PRIVATE_KEY_BYTES]);
    Ok(Zeroizing::new(scalar))
}

/// Creates a fresh FSCP identity: an X25519 keypair and an Ed25519 keypair.
///
/// The sole constructor of new material, parity with `createInitialFscpIdentity`.
/// The agreement scalar is the raw 32-byte `crypto_box` secret (clamping happens
/// at scalarmult time), and the signing secret is the libsodium `seed ‖ public`
/// layout. `device_uuid_from_server` starts as `None`: the host sets it once the
/// server acknowledges the agreement public key.
///
/// # Errors
///
/// [`CryptoError::RandomSource`] when `rng` cannot produce bytes.
pub fn create_initial_fscp_identity<R>(rng: &mut R) -> Result<FscpLocalMaterial, CryptoError>
where
    R: SecureRandom + ?Sized,
{
    let agreement = X25519Keypair::generate(rng)?;
    let signing = Ed25519Keypair::generate(rng)?;
    Ok(FscpLocalMaterial {
        agreement_private_key: Zeroizing::new(*agreement.secret_key().as_bytes()),
        signing_private_key: signing.secret_key_bytes(),
        device_uuid_from_server: None,
        device_keys: None,
        pending_device_epoch: None,
    })
}

/// `deriveAgreementPublicKeyBytes`: `crypto_scalarmult_base` over the scalar.
#[must_use]
pub fn derive_agreement_public_key_bytes(
    material: &FscpLocalMaterial,
) -> [u8; X25519_PUBLIC_KEY_BYTES] {
    let secret = X25519SecretKey::from_bytes(*material.agreement_private_key());
    *secret.public_key().as_bytes()
}

/// `agreementPublicKeyBase64Url`: the derived public key as unpadded base64url.
#[must_use]
pub fn agreement_public_key_base64_url(material: &FscpLocalMaterial) -> String {
    base64url::encode(&derive_agreement_public_key_bytes(material))
}

/// `localMaterialSelfCheck`: proves local material still matches the server copy.
///
/// Required before local material may overwrite the server backup. It verifies
/// that (1) the agreement scalar still derives the server-published agreement
/// public key and (2) the signing keypair round-trips a detached signature over
/// [`SELF_CHECK_PROBE`]. Any inconsistency — wrong length, another key, a
/// corrupted seed or public half, a decode failure — yields `false`, never a
/// panic, so a caller refuses the overwrite instead of publishing bad keys.
#[must_use]
pub fn local_material_self_check(
    material: &FscpLocalMaterial,
    server_agreement_public: &[u8],
) -> bool {
    let Ok(server_public) = <&[u8; X25519_PUBLIC_KEY_BYTES]>::try_from(server_agreement_public)
    else {
        return false;
    };

    let local_public = derive_agreement_public_key_bytes(material);
    if !bool::from(local_public.as_slice().ct_eq(server_public.as_slice())) {
        return false;
    }

    // `from_secret_key_bytes` rejects a public half that its seed does not derive,
    // so a corrupted signing key fails here before it can sign anything.
    let Ok(signing) = Ed25519Keypair::from_secret_key_bytes(material.signing_private_key()) else {
        return false;
    };
    let signature = signing.sign_detached(SELF_CHECK_PROBE);
    verify_detached(&signing.public_key(), SELF_CHECK_PROBE, &signature).is_ok()
}

/// Persisted profile shape (`FscpProfileRecord`).
///
/// The record the client key store writes, with the private halves as unpadded
/// base64url and the device id as `null` when unset. Fields serialise with the
/// TypeScript key names so a host adapter can share the on-disk JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FscpProfileRecord {
    /// Agreement private key, unpadded base64url (`agreementPrivateB64`).
    pub agreement_private_b64: String,
    /// Signing private key, unpadded base64url (`signingPrivateB64`).
    pub signing_private_b64: String,
    /// Server device id, or `null` (`deviceUuidFromServer`).
    pub device_uuid_from_server: Option<String>,
    /// Device agreement half, unpadded base64url, when it differs from the epoch
    /// root (`deviceAgreementPrivateB64`). Absent on legacy records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_agreement_private_b64: Option<String>,
    /// Device signing half, unpadded base64url (`deviceSigningPrivateB64`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_signing_private_b64: Option<String>,
    /// Epoch a material-less browser enrolled its pending identity in
    /// (`pendingDeviceEpoch`). Absent on usable profiles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_device_epoch: Option<String>,
}

/// Encodes material into its persisted [`FscpProfileRecord`].
///
/// The I/O-free half of `persistFscpLocalMaterial`: unpadded base64url for both
/// secrets, the device id passed through as-is.
#[must_use]
pub fn profile_record_from_local_material(material: &FscpLocalMaterial) -> FscpProfileRecord {
    FscpProfileRecord {
        agreement_private_b64: base64url::encode(material.agreement_private_key()),
        signing_private_b64: base64url::encode(material.signing_private_key()),
        device_uuid_from_server: material.device_uuid_from_server().map(str::to_owned),
        device_agreement_private_b64: material
            .device_keys()
            .map(|keys| base64url::encode(keys.agreement_private_key())),
        device_signing_private_b64: material
            .device_keys()
            .map(|keys| base64url::encode(keys.signing_private_key())),
        pending_device_epoch: material.pending_device_epoch().map(str::to_owned),
    }
}

/// Rebuilds material from a persisted [`FscpProfileRecord`].
///
/// The I/O-free half of `loadFscpLocalMaterial`: both secrets decode as canonical
/// unpadded base64url, the agreement secret goes through
/// [`agreement_scalar32_from_box_secret`], and an empty device id becomes `None`
/// (the SoT treats `""` the same as `null`).
///
/// # Errors
///
/// [`FscpLocalMaterialError`] when a field is not canonical base64url, an
/// agreement secret has an unexpected length, or the signing secret is not 64
/// bytes.
pub fn local_material_from_profile_record(
    record: &FscpProfileRecord,
) -> Result<FscpLocalMaterial, FscpLocalMaterialError> {
    let agreement =
        agreement_scalar32_from_box_secret(&base64url::decode(&record.agreement_private_b64)?)?;

    let signing: [u8; SIGNING_PRIVATE_KEY_BYTES] = base64url::decode(&record.signing_private_b64)?
        .try_into()
        .map_err(|_| FscpLocalMaterialError::UnexpectedSigningSecretLength)?;

    let device_uuid_from_server = match record.device_uuid_from_server.as_deref() {
        None | Some("") => None,
        Some(value) => Some(value.to_owned()),
    };

    let device_keys = match (
        record.device_agreement_private_b64.as_deref(),
        record.device_signing_private_b64.as_deref(),
    ) {
        (None, None) => None,
        (Some(agreement_b64), Some(signing_b64)) => {
            let device_agreement =
                agreement_scalar32_from_box_secret(&base64url::decode(agreement_b64)?)?;
            let device_signing: [u8; SIGNING_PRIVATE_KEY_BYTES] = base64url::decode(signing_b64)?
                .try_into()
                .map_err(|_| FscpLocalMaterialError::UnexpectedSigningSecretLength)?;
            Some(FscpDeviceKeys::new(*device_agreement, device_signing))
        }
        _ => return Err(FscpLocalMaterialError::PartialDeviceKeys),
    };

    let pending_device_epoch = match record.pending_device_epoch.as_deref() {
        None | Some("") => None,
        Some(value) => Some(
            uuid::Uuid::parse_str(value.trim())
                .map(|parsed| parsed.to_string())
                .map_err(|_| FscpLocalMaterialError::InvalidPendingDeviceEpoch)?,
        ),
    };

    Ok(FscpLocalMaterial {
        agreement_private_key: agreement,
        signing_private_key: Zeroizing::new(signing),
        device_uuid_from_server,
        device_keys,
        pending_device_epoch,
    })
}
