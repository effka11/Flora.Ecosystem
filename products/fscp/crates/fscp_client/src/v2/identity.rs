//! Account identity binding and identity rebind (`fscp_v2.md` §3.2 D54, §6.5).
//!
//! The account identity public halves are security fields of the device bundle:
//! they are covered by both signed preimages and compared against the cached or
//! registry account identity for `(userUuid, keyEpochId)`. A bundle whose
//! device signature is valid but whose account identity keys differ is an
//! **identity rebind**: the envelope is rejected, the UI shows a key-change
//! warning and the verified/safety-number state resets. Nothing is accepted
//! automatically — a self-signed account identity is not a trust anchor.
//!
//! The bundle itself is always verified by the single `fscp_core` verifier
//! first; this module compares only public values.

use fscp_core::v2::decode_base64url_strict_v2;
use fscp_core::v2::verify_active_device_bundle_v2;
use serde_json::Value;
use uuid::Uuid;

use crate::v2::bundle::ActiveDeviceBundleV2;
use crate::v2::device::DeviceIdentityError;

const ED25519_PUBLIC_KEY_BYTES: usize = 32;
const ML_DSA_65_PUBLIC_KEY_BYTES: usize = 1952;

/// The two public halves of an account identity for one `keyEpochId`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountIdentityPublicV2 {
    ed25519_public_key: [u8; ED25519_PUBLIC_KEY_BYTES],
    ml_dsa_65_public_key: Vec<u8>,
}

impl AccountIdentityPublicV2 {
    /// Read the account identity public keys from an already verified active
    /// bundle.
    #[must_use]
    pub fn from_verified_bundle(bundle: &ActiveDeviceBundleV2) -> Self {
        let verified = bundle.verified();
        Self {
            ed25519_public_key: verified.account_identity_ed25519_public_key,
            ml_dsa_65_public_key: verified.account_identity_ml_dsa_65_public_key.clone(),
        }
    }

    /// Parse and verify an active bundle, then extract its account identity.
    ///
    /// # Errors
    ///
    /// [`DeviceIdentityError::SignatureRejected`] when either bundle signature
    /// or the account binding fails; [`DeviceIdentityError::Malformed`] when a
    /// public key half is not canonical.
    pub fn from_active_bundle(bundle: &Value) -> Result<Self, DeviceIdentityError> {
        let active = ActiveDeviceBundleV2::verify(bundle)
            .map_err(|error| DeviceIdentityError::SignatureRejected(error.to_string()))?;
        Ok(Self::from_verified_bundle(&active))
    }

    /// Build from decoded public halves, checking their lengths.
    ///
    /// # Errors
    ///
    /// [`DeviceIdentityError::Malformed`] for a non-standard key length.
    pub fn from_public_keys(
        ed25519_public_key: [u8; ED25519_PUBLIC_KEY_BYTES],
        ml_dsa_65_public_key: Vec<u8>,
    ) -> Result<Self, DeviceIdentityError> {
        if ml_dsa_65_public_key.len() != ML_DSA_65_PUBLIC_KEY_BYTES {
            return Err(DeviceIdentityError::Malformed(
                "accountIdentity.mlDsa65PublicKeyBase64Url",
            ));
        }
        Ok(Self {
            ed25519_public_key,
            ml_dsa_65_public_key,
        })
    }

    /// Ed25519 half.
    #[must_use]
    pub fn ed25519_public_key(&self) -> &[u8; ED25519_PUBLIC_KEY_BYTES] {
        &self.ed25519_public_key
    }

    /// ML-DSA-65 half.
    #[must_use]
    pub fn ml_dsa_65_public_key(&self) -> &[u8] {
        &self.ml_dsa_65_public_key
    }
}

/// Verdict of the `(cached, registry, bundle)` account-identity comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum IdentityBindingVerdictV2 {
    /// Known identity and the bundle carries the same keys.
    Bound,
    /// No cached or registry identity: first contact (TOFU over the
    /// account-identity-signed bundle) with a key-change warning at the caller.
    FirstContact,
    /// A known identity differs from the bundle: identity rebind (D54).
    Rebind,
}

/// What the caller must do after a verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdentityVerdictActionV2 {
    /// Reject the envelope/handshake.
    pub reject: bool,
    /// Show the key-change warning.
    pub key_change_warning: bool,
    /// Reset cached verified state (TOFU flag, manual verification).
    pub reset_verified_state: bool,
    /// Reset the safety-number state.
    pub reset_safety_number: bool,
}

impl IdentityVerdictActionV2 {
    const ACCEPTED: Self = Self {
        reject: false,
        key_change_warning: false,
        reset_verified_state: false,
        reset_safety_number: false,
    };
    const FIRST_CONTACT: Self = Self {
        reject: false,
        key_change_warning: true,
        reset_verified_state: false,
        reset_safety_number: false,
    };
    const REBIND: Self = Self {
        reject: true,
        key_change_warning: true,
        reset_verified_state: true,
        reset_safety_number: true,
    };
}

/// Compare the bundle's account identity with the cached and registry values.
///
/// A known value wins: if either cached or registry carries an identity and the
/// bundle differs, the verdict is [`IdentityBindingVerdictV2::Rebind`] even
/// when the other source is missing.
#[must_use]
pub fn classify_account_identity_binding_v2(
    bundle: &AccountIdentityPublicV2,
    cached: Option<&AccountIdentityPublicV2>,
    registry: Option<&AccountIdentityPublicV2>,
) -> IdentityBindingVerdictV2 {
    let mut known = false;
    for candidate in [cached, registry].into_iter().flatten() {
        known = true;
        if candidate != bundle {
            return IdentityBindingVerdictV2::Rebind;
        }
    }
    if known {
        IdentityBindingVerdictV2::Bound
    } else {
        IdentityBindingVerdictV2::FirstContact
    }
}

/// Action required by a verdict.
#[must_use]
pub fn identity_verdict_action_v2(verdict: IdentityBindingVerdictV2) -> IdentityVerdictActionV2 {
    match verdict {
        IdentityBindingVerdictV2::Bound => IdentityVerdictActionV2::ACCEPTED,
        IdentityBindingVerdictV2::FirstContact => IdentityVerdictActionV2::FIRST_CONTACT,
        IdentityBindingVerdictV2::Rebind => IdentityVerdictActionV2::REBIND,
    }
}

/// Failure of the §6.5 sender-bundle check.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SenderBundleError {
    /// The envelope/bundle failed verification or the §6.5 field equality.
    #[error("sender bundle: {0}")]
    Rejected(String),
    /// The account identity is a rebind (D54).
    #[error("sender bundle: account identity rebind")]
    IdentityRebind,
}

impl SenderBundleError {
    /// Stable reason code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Rejected(_) => "envelope_rejected",
            Self::IdentityRebind => "identity_rebind",
        }
    }
}

/// Result of the §6.5 sender-bundle comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SenderBundleVerdictV2 {
    /// Identity comparison verdict.
    pub identity: IdentityBindingVerdictV2,
    /// Action the caller must apply.
    pub action: IdentityVerdictActionV2,
}

/// Input of [`check_sender_device_bundle_v2`].
pub struct SenderBundleCheckV2<'a> {
    /// `senderDeviceKeyBundle` from the envelope or the registry.
    pub bundle: &'a Value,
    /// `senderUserUuid` of the envelope.
    pub sender_user_uuid: Uuid,
    /// `senderDeviceUuid` of the envelope.
    pub sender_device_uuid: Uuid,
    /// `keyEpochId` of the envelope (the sender's own epoch).
    pub key_epoch_id: Uuid,
    /// `senderSigningPublicKey.ed25519PublicKeyBase64Url` decoded.
    pub signing_ed25519_public_key: &'a [u8; ED25519_PUBLIC_KEY_BYTES],
    /// `senderSigningPublicKey.mlDsa65PublicKeyBase64Url` decoded.
    pub signing_ml_dsa_65_public_key: &'a [u8],
    /// Cached account identity for `(senderUserUuid, keyEpochId)`, if any.
    pub cached_account_identity: Option<&'a AccountIdentityPublicV2>,
    /// Registry account identity for `(senderUserUuid, keyEpochId)`, if any.
    pub registry_account_identity: Option<&'a AccountIdentityPublicV2>,
}

/// Compare `senderDeviceKeyBundle` with the cached/registry identity (§6.5).
///
/// Enforces `bundle.userUuid == senderUserUuid`,
/// `bundle.deviceUuid == senderDeviceUuid`, `bundle.keyEpochId == keyEpochId`,
/// `bundle.signing* == senderSigningPublicKey`, and classifies the account
/// identity against the cached/registry value. Rebind rejects; first contact is
/// permitted with the key-change warning (TOFU over the account-identity-signed
/// bundle).
///
/// # Errors
///
/// [`SenderBundleError::Rejected`] on any identity/field mismatch other than
/// the account identity keys, and [`SenderBundleError::IdentityRebind`] for a
/// rebind.
pub fn check_sender_device_bundle_v2(
    check: &SenderBundleCheckV2<'_>,
) -> Result<SenderBundleVerdictV2, SenderBundleError> {
    let verified =
        verify_active_device_bundle_v2(check.bundle).map_err(SenderBundleError::Rejected)?;
    if verified.user_uuid != check.sender_user_uuid
        || verified.device_uuid != check.sender_device_uuid
        || verified.key_epoch_id != check.key_epoch_id
    {
        return Err(SenderBundleError::Rejected(
            "senderDeviceKeyBundle identity differs from the envelope".into(),
        ));
    }

    let bundle_ed25519 =
        decode_array::<ED25519_PUBLIC_KEY_BYTES>(check.bundle, "signingEd25519PublicKeyBase64Url")?;
    let bundle_ml_dsa = decode_vec(check.bundle, "signingMlDsa65PublicKeyBase64Url")?;
    if bundle_ed25519 != *check.signing_ed25519_public_key
        || bundle_ml_dsa.as_slice() != check.signing_ml_dsa_65_public_key
    {
        return Err(SenderBundleError::Rejected(
            "senderDeviceKeyBundle signing keys differ from senderSigningPublicKey".into(),
        ));
    }

    let identity = AccountIdentityPublicV2::from_public_keys(
        verified.account_identity_ed25519_public_key,
        verified.account_identity_ml_dsa_65_public_key.clone(),
    )
    .map_err(|error| SenderBundleError::Rejected(error.to_string()))?;
    let verdict = classify_account_identity_binding_v2(
        &identity,
        check.cached_account_identity,
        check.registry_account_identity,
    );
    if verdict == IdentityBindingVerdictV2::Rebind {
        return Err(SenderBundleError::IdentityRebind);
    }
    Ok(SenderBundleVerdictV2 {
        identity: verdict,
        action: identity_verdict_action_v2(verdict),
    })
}

fn decode_array<const N: usize>(
    bundle: &Value,
    field: &'static str,
) -> Result<[u8; N], SenderBundleError> {
    let raw = bundle
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| SenderBundleError::Rejected(format!("missing {field}")))?;
    decode_base64url_strict_v2(raw)
        .map_err(|_| SenderBundleError::Rejected(format!("malformed {field}")))?
        .try_into()
        .map_err(|_| SenderBundleError::Rejected(format!("malformed {field}")))
}

fn decode_vec(bundle: &Value, field: &'static str) -> Result<Vec<u8>, SenderBundleError> {
    let raw = bundle
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| SenderBundleError::Rejected(format!("missing {field}")))?;
    decode_base64url_strict_v2(raw)
        .map_err(|_| SenderBundleError::Rejected(format!("malformed {field}")))
}
