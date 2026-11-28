//! v2 device identity: pending bundle, approve transition, active bundle and
//! re-enrollment (`fscp_v2.md` §3.2/§3.4, D30).
//!
//! A device first publishes a **pending** bundle: only `deviceSignature`, no
//! `accountIdentity` key at all (not `null`), `bundleRevision` `1`. It becomes
//! usable for handshake only after an active device of the same epoch approves
//! its signing keys *and* the account identity material has been transferred,
//! at which point it publishes an **active** bundle with both signatures. The
//! active bundle is verified by the single `fscp_core` verifier
//! ([`fscp_core::v2::verify_active_device_bundle_v2`]); the pending bundle is
//! verified here with the same hybrid verifier and domain, because
//! `fscp_core` has no pending variant.
//!
//! Re-enrollment never reuses a `deviceUuid`: a new signing key means a new
//! device id (and therefore a new `deviceKeyId` by UUIDv5), so an old
//! `deviceUuid` can never silently change keys in place.
//!
//! v1 identities are not migrated and not read (ADR-26): a version-1 bundle is
//! rejected as [`DeviceIdentityError::V1IdentityNotReadable`], the wire-level
//! reason behind the user-visible "Не удалось расшифровать" state.

use fscp_core::v2::VerifiedDeviceBundleV2;
use fscp_core::v2::bundle::DEVICE_KEY_BUNDLE_DOMAIN;
use std::collections::BTreeSet;

use fscp_core::v2::canonical_json_v2;
use fscp_core::v2::decode_base64url_strict_v2;
use fscp_core::v2::device_key_id_v2;
use fscp_core::v2::verify_hybrid_signature_v2;
use fscp_crypto::v2::ML_KEM_768_ENCAPSULATION_KEY_BYTES;
use fscp_crypto::v2::X25519_PUBLIC_KEY_BYTES;
use serde_json::Value;
use uuid::Uuid;

use crate::v2::bundle::ActiveDeviceBundleV2;

/// Pending/active bundle field set (§3.2). `accountIdentity` is the only field
/// allowed on an active bundle and forbidden on a pending one.
const PENDING_BUNDLE_KEYS: &[&str] = &[
    "bundleRevision",
    "deviceKeyId",
    "deviceSignature",
    "deviceUuid",
    "identityDhPublicKeyBase64Url",
    "keyEpochId",
    "oneTimePreKeys",
    "previewKey",
    "signedPreKeyDhPublicKeyBase64Url",
    "signedPreKeyId",
    "signedPreKeyMlKemPublicKeyBase64Url",
    "signingEd25519PublicKeyBase64Url",
    "signingMlDsa65PublicKeyBase64Url",
    "userUuid",
    "version",
];
const DEVICE_SIGNATURE_KEYS: &[&str] = &["ed25519Base64Url", "mlDsa65Base64Url"];
const ONE_TIME_PRE_KEY_KEYS: &[&str] = &[
    "preKeyId",
    "dhPublicKeyBase64Url",
    "mlKemPublicKeyBase64Url",
];
const PREVIEW_KEY_KEYS: &[&str] = &["keyId", "dhPublicKeyBase64Url", "mlKemPublicKeyBase64Url"];

/// Maximum one-time pre-keys in one `UserDeviceKey` (`fscp_v2.md` §3.3).
pub const FSCP_V2_MAX_ONE_TIME_PREKEYS: usize = 48;
const ED25519_PUBLIC_KEY_BYTES: usize = 32;
const ML_DSA_65_PUBLIC_KEY_BYTES: usize = 1952;

/// Failure of one device-identity operation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum DeviceIdentityError {
    /// A version-1 identity/bundle was presented. v1 material is never read
    /// after cutover (ADR-26); the message layer maps this to the
    /// "Не удалось расшифровать" state.
    #[error("device identity: v1 identity is not readable after cutover")]
    V1IdentityNotReadable,
    /// A bundle version this client does not know.
    #[error("device identity: unsupported bundle version {0}")]
    UnsupportedVersion(u64),
    /// A pending bundle carried `accountIdentity` (the field must be absent).
    #[error("device identity: pending bundle must not carry accountIdentity")]
    PendingCarriesAccountIdentity,
    /// A pending bundle did not carry `bundleRevision == 1` (§3.2).
    #[error("device identity: pending bundle must be bundleRevision 1")]
    PendingRevisionNotOne,
    /// `deviceKeyId` is not the UUIDv5 derivation of user/device/epoch.
    #[error("device identity: deviceKeyId does not match the UUIDv5 derivation")]
    DeviceKeyIdDerivation,
    /// A field is missing, non-canonical or malformed.
    #[error("device identity: malformed field `{0}`")]
    Malformed(&'static str),
    /// The hybrid bundle signature did not verify.
    #[error("device identity: bundle signature rejected: {0}")]
    SignatureRejected(String),
    /// The active bundle does not continue the pending bundle it claims to.
    #[error("device identity: active bundle does not match the pending bundle")]
    PendingActiveMismatch,
    /// Re-enrollment tried to reuse the previous `deviceUuid`.
    #[error("device identity: re-enrollment must use a new deviceUuid")]
    DeviceUuidReuse,
}

impl DeviceIdentityError {
    /// Stable client-facing reason code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::V1IdentityNotReadable => "v1_identity_not_readable",
            Self::UnsupportedVersion(_) | Self::Malformed(_) => "device_bundle_malformed",
            Self::PendingCarriesAccountIdentity
            | Self::PendingRevisionNotOne
            | Self::DeviceKeyIdDerivation
            | Self::SignatureRejected(_) => "device_bundle_rejected",
            Self::PendingActiveMismatch => "device_bundle_activation_mismatch",
            Self::DeviceUuidReuse => "device_re_enrollment_reused_uuid",
        }
    }
}

/// Typed security fields of a pending bundle, verified or shape-validated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingDeviceBundleFactsV2 {
    /// `userUuid`.
    pub user_uuid: Uuid,
    /// `deviceUuid`.
    pub device_uuid: Uuid,
    /// `keyEpochId`.
    pub key_epoch_id: Uuid,
    /// `deviceKeyId` (already checked against UUIDv5).
    pub device_key_id: Uuid,
    /// `bundleRevision` (must be `1`).
    pub bundle_revision: u64,
    /// `identityDhPublicKeyBase64Url` copied verbatim.
    pub identity_dh_public_key_base64_url: String,
    /// `signingEd25519PublicKeyBase64Url` decoded.
    pub signing_ed25519_public_key: [u8; ED25519_PUBLIC_KEY_BYTES],
    /// `signingMlDsa65PublicKeyBase64Url` decoded.
    pub signing_ml_dsa_65_public_key: Vec<u8>,
    /// `signedPreKeyId`.
    pub signed_pre_key_id: Uuid,
    /// `signedPreKeyDhPublicKeyBase64Url` copied verbatim.
    pub signed_pre_key_dh_public_key_base64_url: String,
    /// `signedPreKeyMlKemPublicKeyBase64Url` copied verbatim.
    pub signed_pre_key_ml_kem_public_key_base64_url: String,
    /// Number of published one-time pre-keys.
    pub one_time_pre_key_count: usize,
    /// Whether `previewKey` is an object (`false` for `null`).
    pub preview_key_present: bool,
}

impl PendingDeviceBundleFactsV2 {
    /// Security-field equality used before activating the bundle.
    #[must_use]
    pub fn matches(&self, other: &Self) -> bool {
        self.user_uuid == other.user_uuid
            && self.device_uuid == other.device_uuid
            && self.key_epoch_id == other.key_epoch_id
            && self.device_key_id == other.device_key_id
            && self.bundle_revision == other.bundle_revision
            && self.identity_dh_public_key_base64_url == other.identity_dh_public_key_base64_url
            && self.signing_ed25519_public_key == other.signing_ed25519_public_key
            && self.signing_ml_dsa_65_public_key == other.signing_ml_dsa_65_public_key
            && self.signed_pre_key_id == other.signed_pre_key_id
            && self.signed_pre_key_dh_public_key_base64_url
                == other.signed_pre_key_dh_public_key_base64_url
            && self.signed_pre_key_ml_kem_public_key_base64_url
                == other.signed_pre_key_ml_kem_public_key_base64_url
    }
}

/// A pending `UserDeviceKey` v2 whose `deviceSignature` verified.
///
/// This proves only that the bundle is internally consistent: the signing keys
/// it carries are the keys that signed it. A pending device becomes trusted
/// exclusively through the approve signature of an active device of the same
/// epoch (`FCS2-3b-3`), never through this verification.
pub struct PendingDeviceBundleV2 {
    facts: PendingDeviceBundleFactsV2,
    bundle: Value,
}

impl PendingDeviceBundleV2 {
    /// Verify the pending bundle's hybrid `deviceSignature` and shape.
    ///
    /// The preimage is the canonical JSON of the bundle without
    /// `deviceSignature` (there is no `accountIdentity` to reduce), prefixed by
    /// [`DEVICE_KEY_BUNDLE_DOMAIN`] and `" | "` (§3.2/§8).
    ///
    /// # Errors
    ///
    /// [`DeviceIdentityError::V1IdentityNotReadable`] for version 1;
    /// [`DeviceIdentityError::PendingCarriesAccountIdentity`] when the field is
    /// present; [`DeviceIdentityError::SignatureRejected`] when either half
    /// fails.
    pub fn verify(bundle: &Value) -> Result<Self, DeviceIdentityError> {
        let facts = validate_pending_device_bundle_shape_v2(bundle)?;
        let mut preimage = bundle.clone();
        preimage
            .as_object_mut()
            .ok_or(DeviceIdentityError::Malformed("bundle"))?
            .remove("deviceSignature");
        let canonical =
            canonical_json_v2(&preimage).map_err(|_| DeviceIdentityError::Malformed("bundle"))?;
        let signed = format!("{DEVICE_KEY_BUNDLE_DOMAIN} | {canonical}");
        let signature = bundle
            .get("deviceSignature")
            .ok_or(DeviceIdentityError::Malformed("deviceSignature"))?;
        let ed25519_signature: [u8; 64] =
            decode_strict_signature::<64>(signature, "ed25519Base64Url")?;
        let ml_dsa_signature: Vec<u8> = decode_strict_signature_vec(signature, "mlDsa65Base64Url")?;
        verify_hybrid_signature_v2(
            &facts.signing_ed25519_public_key,
            &facts.signing_ml_dsa_65_public_key,
            signed.as_bytes(),
            &ed25519_signature,
            &ml_dsa_signature,
        )
        .map_err(DeviceIdentityError::SignatureRejected)?;
        Ok(Self {
            facts,
            bundle: bundle.clone(),
        })
    }

    /// Verified security fields.
    #[must_use]
    pub fn facts(&self) -> &PendingDeviceBundleFactsV2 {
        &self.facts
    }

    /// The exact bundle that was verified.
    #[must_use]
    pub fn bundle(&self) -> &Value {
        &self.bundle
    }

    /// Activate this pending device once account identity material has been
    /// transferred and the active bundle was published.
    ///
    /// # Errors
    ///
    /// [`DeviceIdentityError`] when the active bundle fails its own
    /// verification or does not continue this pending bundle.
    pub fn activate(
        &self,
        active_bundle: &Value,
    ) -> Result<ActiveDeviceBundleV2, DeviceIdentityError> {
        check_active_device_activation_v2(&self.facts, active_bundle)
    }
}

/// Validate the pending-bundle shape without checking the signature.
///
/// This is a *diagnostic / pre-sign build* helper: a bundle that passes it is
/// not trusted and must go through [`PendingDeviceBundleV2::verify`] before
/// any use.
///
/// # Errors
///
/// [`DeviceIdentityError`] for a v1 bundle, a present `accountIdentity`, a
/// revision other than `1`, an unknown field, a bad `deviceKeyId` derivation or
/// a malformed field.
pub fn validate_pending_device_bundle_shape_v2(
    bundle: &Value,
) -> Result<PendingDeviceBundleFactsV2, DeviceIdentityError> {
    let root = bundle
        .as_object()
        .ok_or(DeviceIdentityError::Malformed("bundle"))?;
    let version = root
        .get("version")
        .and_then(Value::as_u64)
        .ok_or(DeviceIdentityError::Malformed("version"))?;
    match version {
        1 => return Err(DeviceIdentityError::V1IdentityNotReadable),
        2 => {}
        other => return Err(DeviceIdentityError::UnsupportedVersion(other)),
    }

    if root.contains_key("accountIdentity") {
        return Err(DeviceIdentityError::PendingCarriesAccountIdentity);
    }
    for key in root.keys() {
        if !PENDING_BUNDLE_KEYS.contains(&key.as_str()) {
            return Err(DeviceIdentityError::Malformed("unknown bundle field"));
        }
    }

    let bundle_revision = root
        .get("bundleRevision")
        .and_then(Value::as_u64)
        .ok_or(DeviceIdentityError::Malformed("bundleRevision"))?;
    if bundle_revision != 1 {
        return Err(DeviceIdentityError::PendingRevisionNotOne);
    }

    let user_uuid = uuid_field(root.get("userUuid"), "userUuid")?;
    let device_uuid = uuid_field(root.get("deviceUuid"), "deviceUuid")?;
    let key_epoch_id = uuid_field(root.get("keyEpochId"), "keyEpochId")?;
    let device_key_id = uuid_field(root.get("deviceKeyId"), "deviceKeyId")?;
    if device_key_id != device_key_id_v2(&user_uuid, &device_uuid, &key_epoch_id) {
        return Err(DeviceIdentityError::DeviceKeyIdDerivation);
    }

    let identity_dh_public_key_base64_url = string_field(
        root.get("identityDhPublicKeyBase64Url"),
        "identityDhPublicKeyBase64Url",
    )?
    .to_string();
    let identity_dh = decode_base64url_strict_v2(&identity_dh_public_key_base64_url)
        .map_err(|_| DeviceIdentityError::Malformed("identityDhPublicKeyBase64Url"))?;
    if identity_dh.len() != X25519_PUBLIC_KEY_BYTES {
        return Err(DeviceIdentityError::Malformed(
            "identityDhPublicKeyBase64Url",
        ));
    }

    let signing_ed25519_public_key = decode_array::<ED25519_PUBLIC_KEY_BYTES>(
        string_field(
            root.get("signingEd25519PublicKeyBase64Url"),
            "signingEd25519PublicKeyBase64Url",
        )?,
        "signingEd25519PublicKeyBase64Url",
    )?;
    let signing_ml_dsa_65_public_key = decode_vec(
        string_field(
            root.get("signingMlDsa65PublicKeyBase64Url"),
            "signingMlDsa65PublicKeyBase64Url",
        )?,
        "signingMlDsa65PublicKeyBase64Url",
    )?;
    if signing_ml_dsa_65_public_key.len() != ML_DSA_65_PUBLIC_KEY_BYTES {
        return Err(DeviceIdentityError::Malformed(
            "signingMlDsa65PublicKeyBase64Url",
        ));
    }

    let signed_pre_key_id = uuid_field(root.get("signedPreKeyId"), "signedPreKeyId")?;
    let signed_pre_key_dh_public_key_base64_url = string_field(
        root.get("signedPreKeyDhPublicKeyBase64Url"),
        "signedPreKeyDhPublicKeyBase64Url",
    )?
    .to_string();
    if decode_base64url_strict_v2(&signed_pre_key_dh_public_key_base64_url)
        .map_err(|_| DeviceIdentityError::Malformed("signedPreKeyDhPublicKeyBase64Url"))?
        .len()
        != X25519_PUBLIC_KEY_BYTES
    {
        return Err(DeviceIdentityError::Malformed(
            "signedPreKeyDhPublicKeyBase64Url",
        ));
    }
    let signed_pre_key_ml_kem_public_key_base64_url = string_field(
        root.get("signedPreKeyMlKemPublicKeyBase64Url"),
        "signedPreKeyMlKemPublicKeyBase64Url",
    )?
    .to_string();
    if decode_base64url_strict_v2(&signed_pre_key_ml_kem_public_key_base64_url)
        .map_err(|_| DeviceIdentityError::Malformed("signedPreKeyMlKemPublicKeyBase64Url"))?
        .len()
        != ML_KEM_768_ENCAPSULATION_KEY_BYTES
    {
        return Err(DeviceIdentityError::Malformed(
            "signedPreKeyMlKemPublicKeyBase64Url",
        ));
    }

    let one_time_pre_keys = root
        .get("oneTimePreKeys")
        .and_then(Value::as_array)
        .ok_or(DeviceIdentityError::Malformed("oneTimePreKeys"))?;
    if one_time_pre_keys.len() > FSCP_V2_MAX_ONE_TIME_PREKEYS {
        return Err(DeviceIdentityError::Malformed("oneTimePreKeys"));
    }
    let mut pre_key_ids = BTreeSet::new();
    for entry in one_time_pre_keys {
        let pre_key_id = validate_one_time_pre_key(entry)?;
        if !pre_key_ids.insert(pre_key_id) {
            return Err(DeviceIdentityError::Malformed("oneTimePreKeys"));
        }
    }
    let preview_key = root
        .get("previewKey")
        .ok_or(DeviceIdentityError::Malformed("previewKey"))?;
    let preview_key_present = validate_preview_key(preview_key)?;

    let signature = root
        .get("deviceSignature")
        .ok_or(DeviceIdentityError::Malformed("deviceSignature"))?;
    for key in signature
        .as_object()
        .ok_or(DeviceIdentityError::Malformed("deviceSignature"))?
        .keys()
    {
        if !DEVICE_SIGNATURE_KEYS.contains(&key.as_str()) {
            return Err(DeviceIdentityError::Malformed("deviceSignature"));
        }
    }
    decode_strict_signature::<64>(signature, "ed25519Base64Url")?;
    decode_strict_signature_vec(signature, "mlDsa65Base64Url")?;

    Ok(PendingDeviceBundleFactsV2 {
        user_uuid,
        device_uuid,
        key_epoch_id,
        device_key_id,
        bundle_revision,
        identity_dh_public_key_base64_url,
        signing_ed25519_public_key,
        signing_ml_dsa_65_public_key,
        signed_pre_key_id,
        signed_pre_key_dh_public_key_base64_url,
        signed_pre_key_ml_kem_public_key_base64_url,
        one_time_pre_key_count: one_time_pre_keys.len(),
        preview_key_present,
    })
}

/// Check that an active bundle continues a pending bundle, and return the
/// verified active bundle (§3.4).
///
/// The active bundle keeps `bundleRevision` `1` after approve; the signing
/// keys, identity DH key, device/pre-key ids and `deviceKeyId` must be exactly
/// those of the pending bundle. The account identity keys and the two
/// signatures are the transfer's payload and are only verified, not compared.
///
/// # Errors
///
/// [`DeviceIdentityError::SignatureRejected`] /
/// [`DeviceIdentityError::Malformed`] when the active bundle fails its own
/// verification, and [`DeviceIdentityError::PendingActiveMismatch`] on any
/// security-field difference.
pub fn check_active_device_activation_v2(
    pending: &PendingDeviceBundleFactsV2,
    active_bundle: &Value,
) -> Result<ActiveDeviceBundleV2, DeviceIdentityError> {
    let active = ActiveDeviceBundleV2::verify(active_bundle)
        .map_err(|error| DeviceIdentityError::SignatureRejected(error.to_string()))?;
    let active_facts = active_bundle_facts(active_bundle, active.verified())?;
    if !pending.matches(&active_facts) {
        return Err(DeviceIdentityError::PendingActiveMismatch);
    }
    Ok(active)
}

/// A re-enrollment always allocates a new `deviceUuid` and derives its
/// `deviceKeyId` for the same epoch (§3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReEnrollmentPlanV2 {
    /// Fresh device id.
    pub device_uuid: Uuid,
    /// UUIDv5-derived `deviceKeyId` of the new device.
    pub device_key_id: Uuid,
    /// Epoch the new device will enroll in.
    pub key_epoch_id: Uuid,
}

/// Plan a re-enrollment with a fresh `deviceUuid` (§3.4).
///
/// # Errors
///
/// [`DeviceIdentityError::DeviceUuidReuse`] when `new_device_uuid` equals
/// `previous_device_uuid`.
pub fn plan_re_enrollment_v2(
    user_uuid: Uuid,
    key_epoch_id: Uuid,
    previous_device_uuid: Uuid,
    new_device_uuid: Uuid,
) -> Result<ReEnrollmentPlanV2, DeviceIdentityError> {
    if new_device_uuid == previous_device_uuid {
        return Err(DeviceIdentityError::DeviceUuidReuse);
    }
    Ok(ReEnrollmentPlanV2 {
        device_uuid: new_device_uuid,
        device_key_id: device_key_id_v2(&user_uuid, &new_device_uuid, &key_epoch_id),
        key_epoch_id,
    })
}

fn active_bundle_facts(
    bundle: &Value,
    verified: &VerifiedDeviceBundleV2,
) -> Result<PendingDeviceBundleFactsV2, DeviceIdentityError> {
    let root = bundle
        .as_object()
        .ok_or(DeviceIdentityError::Malformed("bundle"))?;
    // The active bundle cannot describe a pending-device revision other than 1
    // at activation; later updates are revisions > 1 and never re-activate.
    let facts = PendingDeviceBundleFactsV2 {
        user_uuid: verified.user_uuid,
        device_uuid: verified.device_uuid,
        key_epoch_id: verified.key_epoch_id,
        device_key_id: verified.device_key_id,
        bundle_revision: verified.bundle_revision,
        identity_dh_public_key_base64_url: string_field(
            root.get("identityDhPublicKeyBase64Url"),
            "identityDhPublicKeyBase64Url",
        )?
        .to_string(),
        signing_ed25519_public_key: decode_array::<ED25519_PUBLIC_KEY_BYTES>(
            string_field(
                root.get("signingEd25519PublicKeyBase64Url"),
                "signingEd25519PublicKeyBase64Url",
            )?,
            "signingEd25519PublicKeyBase64Url",
        )?,
        signing_ml_dsa_65_public_key: decode_vec(
            string_field(
                root.get("signingMlDsa65PublicKeyBase64Url"),
                "signingMlDsa65PublicKeyBase64Url",
            )?,
            "signingMlDsa65PublicKeyBase64Url",
        )?,
        signed_pre_key_id: uuid_field(root.get("signedPreKeyId"), "signedPreKeyId")?,
        signed_pre_key_dh_public_key_base64_url: string_field(
            root.get("signedPreKeyDhPublicKeyBase64Url"),
            "signedPreKeyDhPublicKeyBase64Url",
        )?
        .to_string(),
        signed_pre_key_ml_kem_public_key_base64_url: string_field(
            root.get("signedPreKeyMlKemPublicKeyBase64Url"),
            "signedPreKeyMlKemPublicKeyBase64Url",
        )?
        .to_string(),
        one_time_pre_key_count: verified.one_time_pre_key_count,
        preview_key_present: verified.preview_key_present,
    };
    Ok(facts)
}

fn string_field<'a>(
    value: Option<&'a Value>,
    field: &'static str,
) -> Result<&'a str, DeviceIdentityError> {
    value
        .and_then(Value::as_str)
        .ok_or(DeviceIdentityError::Malformed(field))
}

fn uuid_field(value: Option<&Value>, field: &'static str) -> Result<Uuid, DeviceIdentityError> {
    let raw = string_field(value, field)?;
    let parsed = Uuid::parse_str(raw).map_err(|_| DeviceIdentityError::Malformed(field))?;
    if parsed.to_string() != raw {
        return Err(DeviceIdentityError::Malformed(field));
    }
    Ok(parsed)
}

fn decode_array<const N: usize>(
    raw: &str,
    field: &'static str,
) -> Result<[u8; N], DeviceIdentityError> {
    decode_base64url_strict_v2(raw)
        .map_err(|_| DeviceIdentityError::Malformed(field))?
        .try_into()
        .map_err(|_| DeviceIdentityError::Malformed(field))
}

fn decode_vec(raw: &str, field: &'static str) -> Result<Vec<u8>, DeviceIdentityError> {
    decode_base64url_strict_v2(raw).map_err(|_| DeviceIdentityError::Malformed(field))
}

fn decode_strict_signature<const N: usize>(
    signature: &Value,
    field: &'static str,
) -> Result<[u8; N], DeviceIdentityError> {
    let raw = signature
        .get(field)
        .and_then(Value::as_str)
        .ok_or(DeviceIdentityError::Malformed("deviceSignature"))?;
    decode_base64url_strict_v2(raw)
        .map_err(|_| DeviceIdentityError::Malformed("deviceSignature"))?
        .try_into()
        .map_err(|_| DeviceIdentityError::Malformed("deviceSignature"))
}

fn decode_strict_signature_vec(
    signature: &Value,
    field: &'static str,
) -> Result<Vec<u8>, DeviceIdentityError> {
    let raw = signature
        .get(field)
        .and_then(Value::as_str)
        .ok_or(DeviceIdentityError::Malformed("deviceSignature"))?;
    decode_base64url_strict_v2(raw).map_err(|_| DeviceIdentityError::Malformed("deviceSignature"))
}

fn validate_one_time_pre_key(entry: &Value) -> Result<Uuid, DeviceIdentityError> {
    let object = entry
        .as_object()
        .ok_or(DeviceIdentityError::Malformed("oneTimePreKeys"))?;
    for key in object.keys() {
        if !ONE_TIME_PRE_KEY_KEYS.contains(&key.as_str()) {
            return Err(DeviceIdentityError::Malformed("oneTimePreKeys"));
        }
    }
    let pre_key_id = uuid_field(entry.get("preKeyId"), "oneTimePreKeys.preKeyId")?;
    validate_x25519_public_key(
        entry,
        "dhPublicKeyBase64Url",
        "oneTimePreKeys.dhPublicKeyBase64Url",
    )?;
    validate_ml_kem_public_key(
        entry,
        "mlKemPublicKeyBase64Url",
        "oneTimePreKeys.mlKemPublicKeyBase64Url",
    )?;
    Ok(pre_key_id)
}

fn validate_preview_key(preview_key: &Value) -> Result<bool, DeviceIdentityError> {
    if preview_key.is_null() {
        return Ok(false);
    }
    let object = preview_key
        .as_object()
        .ok_or(DeviceIdentityError::Malformed("previewKey"))?;
    for key in object.keys() {
        if !PREVIEW_KEY_KEYS.contains(&key.as_str()) {
            return Err(DeviceIdentityError::Malformed("previewKey"));
        }
    }
    uuid_field(preview_key.get("keyId"), "previewKey.keyId")?;
    validate_x25519_public_key(
        preview_key,
        "dhPublicKeyBase64Url",
        "previewKey.dhPublicKeyBase64Url",
    )?;
    validate_ml_kem_public_key(
        preview_key,
        "mlKemPublicKeyBase64Url",
        "previewKey.mlKemPublicKeyBase64Url",
    )?;
    Ok(true)
}

fn validate_x25519_public_key(
    value: &Value,
    field: &str,
    label: &'static str,
) -> Result<(), DeviceIdentityError> {
    let raw = value
        .get(field)
        .and_then(Value::as_str)
        .ok_or(DeviceIdentityError::Malformed(label))?;
    if decode_base64url_strict_v2(raw)
        .map_err(|_| DeviceIdentityError::Malformed(label))?
        .len()
        != X25519_PUBLIC_KEY_BYTES
    {
        return Err(DeviceIdentityError::Malformed(label));
    }
    Ok(())
}

fn validate_ml_kem_public_key(
    value: &Value,
    field: &str,
    label: &'static str,
) -> Result<(), DeviceIdentityError> {
    let raw = value
        .get(field)
        .and_then(Value::as_str)
        .ok_or(DeviceIdentityError::Malformed(label))?;
    if decode_base64url_strict_v2(raw)
        .map_err(|_| DeviceIdentityError::Malformed(label))?
        .len()
        != ML_KEM_768_ENCAPSULATION_KEY_BYTES
    {
        return Err(DeviceIdentityError::Malformed(label));
    }
    Ok(())
}

/// Approve v2 payload builder (`e2e_security.md` §Devices; §3.4).
///
/// `flora.messaging.device-approve.v2 | userUuid | keyEpochId | newDeviceUuid |
/// approvingDeviceUuid | newDeviceKeyId | newDeviceSigningEd25519PublicKey |
/// newDeviceSigningMlDsa65PublicKey`, fields separated by the literal `" | "`.
/// Signing is owned by the caller (`FCS2-3b-3`); this function pins the bytes.
#[must_use]
pub fn device_approve_preimage_v2(
    user_uuid: Uuid,
    key_epoch_id: Uuid,
    new_device_uuid: Uuid,
    approving_device_uuid: Uuid,
    new_device_key_id: Uuid,
    new_device_signing_ed25519_public_key_base64_url: &str,
    new_device_signing_ml_dsa_65_public_key_base64_url: &str,
) -> String {
    format!(
        "flora.messaging.device-approve.v2 | {user_uuid} | {key_epoch_id} | {new_device_uuid} | \
         {approving_device_uuid} | {new_device_key_id} | \
         {new_device_signing_ed25519_public_key_base64_url} | \
         {new_device_signing_ml_dsa_65_public_key_base64_url}"
    )
}
