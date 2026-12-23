//! Active `UserDeviceKey` v2 material for PQXDH (`fscp_v2.md` §3.2, §4 step 0).
//!
//! Signature verification is delegated to the single `fscp_core` hybrid
//! verifier ([`fscp_core::v2::verify_active_device_bundle_v2`]); this module
//! only parses the PQXDH-relevant public fields of the verified bundle and
//! enforces exact user/device/epoch/deviceKeyId equality. A bundle is never
//! trusted because it reached this function: it is trusted only after the
//! verifier returns.

use fscp_core::v2::{
    VerifiedDeviceBundleV2, decode_base64url_strict_v2, verify_active_device_bundle_v2,
};
use fscp_crypto::v2::{
    ML_KEM_768_ENCAPSULATION_KEY_BYTES, MlKem768EncapsulationKey, X25519_PUBLIC_KEY_BYTES,
    X25519PublicKey,
};
use serde_json::Value;
use uuid::Uuid;

use crate::v2::error::PqxdhError;

const ED25519_PUBLIC_KEY_BYTES: usize = 32;

/// One published one-time pre-key (public halves only).
#[derive(Clone)]
pub struct OneTimePreKeyPublicMaterial {
    pub(crate) pre_key_id: String,
    pub(crate) dh_public_key: X25519PublicKey,
    pub(crate) ml_kem_public_key: MlKem768EncapsulationKey,
}

impl OneTimePreKeyPublicMaterial {
    /// `preKeyId` as a lowercase UUID string.
    #[must_use]
    pub fn pre_key_id(&self) -> &str {
        &self.pre_key_id
    }
}

impl core::fmt::Debug for OneTimePreKeyPublicMaterial {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OneTimePreKeyPublicMaterial")
            .field("pre_key_id", &self.pre_key_id)
            .finish_non_exhaustive()
    }
}

/// PQXDH inputs of one recipient: either the signed-pre-key fallback or the
/// signed pre-key plus the selected one-time pre-key.
#[derive(Clone)]
pub struct PqxdhRecipientPublicMaterial {
    pub(crate) identity_dh_public_key: X25519PublicKey,
    pub(crate) signed_pre_key_dh_public_key: X25519PublicKey,
    pub(crate) signed_pre_key_ml_kem_public_key: MlKem768EncapsulationKey,
    pub(crate) signed_pre_key_id: String,
    pub(crate) one_time_pre_key: Option<OneTimePreKeyPublicMaterial>,
}

impl core::fmt::Debug for PqxdhRecipientPublicMaterial {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PqxdhRecipientPublicMaterial")
            .field("signed_pre_key_id", &self.signed_pre_key_id)
            .field("one_time_pre_key", &self.one_time_pre_key)
            .finish_non_exhaustive()
    }
}

/// Expected identity of a published bundle (lease request / sender bundle).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceBundleExpectation {
    /// `userUuid` the caller asked for.
    pub user_uuid: Uuid,
    /// `deviceUuid` the caller asked for.
    pub device_uuid: Uuid,
    /// `deviceKeyId` the caller asked for.
    pub device_key_id: Uuid,
    /// `keyEpochId` the caller asked for.
    pub key_epoch_id: Uuid,
}

/// A verified active `UserDeviceKey` v2 with its PQXDH-relevant public fields.
pub struct ActiveDeviceBundleV2 {
    verified: VerifiedDeviceBundleV2,
    identity_dh_public_key: X25519PublicKey,
    signed_pre_key_id: String,
    signed_pre_key_dh_public_key: X25519PublicKey,
    signed_pre_key_ml_kem_public_key: MlKem768EncapsulationKey,
    signing_ed25519_public_key: [u8; 32],
    signing_ml_dsa_65_public_key: Vec<u8>,
    one_time_pre_keys: Vec<OneTimePreKeyPublicMaterial>,
}

impl ActiveDeviceBundleV2 {
    /// Verify both hybrid signatures and the account binding, then parse the
    /// PQXDH public material.
    ///
    /// # Errors
    ///
    /// [`PqxdhError::BundleRejected`] when the single `fscp_core` verifier
    /// rejects the bundle; [`PqxdhError::BundleField`] when a PQXDH field is
    /// missing, non-canonical or malformed.
    pub fn verify(bundle: &Value) -> Result<Self, PqxdhError> {
        let verified =
            verify_active_device_bundle_v2(bundle).map_err(PqxdhError::BundleRejected)?;

        let identity_dh_public_key =
            X25519PublicKey::from_bytes(field_bytes::<X25519_PUBLIC_KEY_BYTES>(
                bundle,
                "identityDhPublicKeyBase64Url",
            )?);
        let signed_pre_key_id = field_uuid(bundle, "signedPreKeyId")?;
        let signed_pre_key_dh_public_key =
            X25519PublicKey::from_bytes(field_bytes::<X25519_PUBLIC_KEY_BYTES>(
                bundle,
                "signedPreKeyDhPublicKeyBase64Url",
            )?);
        let signed_pre_key_ml_kem_public_key = MlKem768EncapsulationKey::from_bytes(
            &field_bytes::<ML_KEM_768_ENCAPSULATION_KEY_BYTES>(
                bundle,
                "signedPreKeyMlKemPublicKeyBase64Url",
            )?,
        )
        .map_err(|_| PqxdhError::BundleField("signedPreKeyMlKemPublicKeyBase64Url"))?;

        let signing_ed25519_public_key: [u8; ED25519_PUBLIC_KEY_BYTES] =
            field_bytes::<ED25519_PUBLIC_KEY_BYTES>(bundle, "signingEd25519PublicKeyBase64Url")?;
        let signing_ml_dsa_65_public_key =
            field_bytes_vec(bundle, "signingMlDsa65PublicKeyBase64Url")?;
        Ok(Self {
            verified,
            identity_dh_public_key,
            signed_pre_key_id,
            signed_pre_key_dh_public_key,
            signed_pre_key_ml_kem_public_key,
            signing_ed25519_public_key,
            signing_ml_dsa_65_public_key,
            one_time_pre_keys: one_time_pre_keys(bundle)?,
        })
    }

    /// The summary returned by the `fscp_core` verifier.
    #[must_use]
    pub fn verified(&self) -> &VerifiedDeviceBundleV2 {
        &self.verified
    }

    /// `userUuid`.
    #[must_use]
    pub fn user_uuid(&self) -> Uuid {
        self.verified.user_uuid
    }

    /// `deviceUuid`.
    #[must_use]
    pub fn device_uuid(&self) -> Uuid {
        self.verified.device_uuid
    }

    /// `deviceKeyId` (UUIDv5 derivation checked by the verifier).
    #[must_use]
    pub fn device_key_id(&self) -> Uuid {
        self.verified.device_key_id
    }

    /// `keyEpochId`.
    #[must_use]
    pub fn key_epoch_id(&self) -> Uuid {
        self.verified.key_epoch_id
    }

    /// `bundleRevision`.
    #[must_use]
    pub fn bundle_revision(&self) -> u64 {
        self.verified.bundle_revision
    }

    /// `identityDhPublicKeyBase64Url`.
    #[must_use]
    pub fn identity_dh_public_key(&self) -> &X25519PublicKey {
        &self.identity_dh_public_key
    }

    /// `signingEd25519PublicKeyBase64Url` (device signing key, §3.2).
    ///
    /// This is the key that approves other devices (§3.4) and signs the D2D
    /// recovery envelope (§10.4).
    #[must_use]
    pub fn signing_ed25519_public_key(&self) -> &[u8; ED25519_PUBLIC_KEY_BYTES] {
        &self.signing_ed25519_public_key
    }

    /// `signingMlDsa65PublicKeyBase64Url` (device signing key, §3.2).
    #[must_use]
    pub fn signing_ml_dsa_65_public_key(&self) -> &[u8] {
        &self.signing_ml_dsa_65_public_key
    }

    /// `signedPreKeyId`.
    #[must_use]
    pub fn signed_pre_key_id(&self) -> &str {
        &self.signed_pre_key_id
    }

    /// `signedPreKeyDhPublicKeyBase64Url`.
    #[must_use]
    pub fn signed_pre_key_dh_public_key(&self) -> &X25519PublicKey {
        &self.signed_pre_key_dh_public_key
    }

    /// `signedPreKeyMlKemPublicKeyBase64Url`.
    #[must_use]
    pub fn signed_pre_key_ml_kem_public_key(&self) -> &MlKem768EncapsulationKey {
        &self.signed_pre_key_ml_kem_public_key
    }

    /// Published one-time pre-key by id.
    #[must_use]
    pub fn one_time_pre_key(&self, pre_key_id: &str) -> Option<&OneTimePreKeyPublicMaterial> {
        self.one_time_pre_keys
            .iter()
            .find(|key| key.pre_key_id == pre_key_id)
    }

    /// Enforce exact `(userUuid, deviceUuid, deviceKeyId, keyEpochId)` equality
    /// with the earlier lease request (§3.3/§4 step 0).
    ///
    /// # Errors
    ///
    /// [`PqxdhError::BundleExpectationMismatch`] on any difference.
    pub fn check_expectation(
        &self,
        expectation: &DeviceBundleExpectation,
    ) -> Result<(), PqxdhError> {
        if self.user_uuid() != expectation.user_uuid
            || self.device_uuid() != expectation.device_uuid
            || self.device_key_id() != expectation.device_key_id
            || self.key_epoch_id() != expectation.key_epoch_id
        {
            return Err(PqxdhError::BundleExpectationMismatch);
        }
        Ok(())
    }

    /// Select the PQXDH material for one handshake.
    ///
    /// `one_time_pre_key_id = None` selects the signed-pre-key fallback. A
    /// selected id must be present in the signed `oneTimePreKeys` array.
    ///
    /// # Errors
    ///
    /// [`PqxdhError::OneTimePreKeyUnavailable`] when the id is absent.
    pub fn pqxdh_public_material(
        &self,
        one_time_pre_key_id: Option<&str>,
    ) -> Result<PqxdhRecipientPublicMaterial, PqxdhError> {
        let one_time_pre_key = match one_time_pre_key_id {
            None => None,
            Some(pre_key_id) => Some(
                self.one_time_pre_key(pre_key_id)
                    .cloned()
                    .ok_or(PqxdhError::OneTimePreKeyUnavailable)?,
            ),
        };
        Ok(PqxdhRecipientPublicMaterial {
            identity_dh_public_key: self.identity_dh_public_key,
            signed_pre_key_dh_public_key: self.signed_pre_key_dh_public_key,
            signed_pre_key_ml_kem_public_key: self.signed_pre_key_ml_kem_public_key.clone(),
            signed_pre_key_id: self.signed_pre_key_id.clone(),
            one_time_pre_key,
        })
    }
}

impl core::fmt::Debug for ActiveDeviceBundleV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ActiveDeviceBundleV2")
            .field("verified", &self.verified)
            .field("signed_pre_key_id", &self.signed_pre_key_id)
            .field("one_time_pre_key_count", &self.one_time_pre_keys.len())
            .finish_non_exhaustive()
    }
}

fn field_str<'a>(value: &'a Value, field: &'static str) -> Result<&'a str, PqxdhError> {
    value
        .get(field)
        .and_then(Value::as_str)
        .ok_or(PqxdhError::BundleField(field))
}

fn field_bytes<const N: usize>(value: &Value, field: &'static str) -> Result<[u8; N], PqxdhError> {
    let raw = field_str(value, field)?;
    let bytes = decode_base64url_strict_v2(raw).map_err(|_| PqxdhError::BundleField(field))?;
    bytes.try_into().map_err(|_| PqxdhError::BundleField(field))
}

fn field_bytes_vec(value: &Value, field: &'static str) -> Result<Vec<u8>, PqxdhError> {
    let raw = field_str(value, field)?;
    decode_base64url_strict_v2(raw).map_err(|_| PqxdhError::BundleField(field))
}

fn field_uuid(value: &Value, field: &'static str) -> Result<String, PqxdhError> {
    let raw = field_str(value, field)?;
    let parsed = Uuid::parse_str(raw).map_err(|_| PqxdhError::BundleField(field))?;
    if parsed.to_string() != raw {
        return Err(PqxdhError::BundleField(field));
    }
    Ok(parsed.to_string())
}

fn one_time_pre_keys(bundle: &Value) -> Result<Vec<OneTimePreKeyPublicMaterial>, PqxdhError> {
    let entries = bundle
        .get("oneTimePreKeys")
        .and_then(Value::as_array)
        .ok_or(PqxdhError::BundleField("oneTimePreKeys"))?;
    let mut keys: Vec<OneTimePreKeyPublicMaterial> = Vec::with_capacity(entries.len());
    for entry in entries {
        let pre_key_id = field_uuid(entry, "preKeyId")?;
        if keys.iter().any(|key| key.pre_key_id == pre_key_id) {
            return Err(PqxdhError::BundleField("oneTimePreKeys"));
        }
        let dh_public_key = X25519PublicKey::from_bytes(field_bytes::<X25519_PUBLIC_KEY_BYTES>(
            entry,
            "dhPublicKeyBase64Url",
        )?);
        let ml_kem_public_key = MlKem768EncapsulationKey::from_bytes(&field_bytes::<
            ML_KEM_768_ENCAPSULATION_KEY_BYTES,
        >(
            entry,
            "mlKemPublicKeyBase64Url",
        )?)
        .map_err(|_| PqxdhError::BundleField("oneTimePreKeys.mlKemPublicKeyBase64Url"))?;
        keys.push(OneTimePreKeyPublicMaterial {
            pre_key_id,
            dh_public_key,
            ml_kem_public_key,
        });
    }
    Ok(keys)
}
