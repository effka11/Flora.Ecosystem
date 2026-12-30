//! Organizer v2 client verification (`fscp_v2.md` §13).
//!
//! A recipient device applies organizer state only after it has checked, in
//! order: the strict `fscporg2:` structure (core parser), the wire owner/epoch
//! against its own expectation, both hybrid signature halves against the
//! account-bound owner bundle, the `(deviceUuid, recipientDeviceKeyId)`
//! recipient binding and the monotonic `revision`. A failure returns an error
//! and no state: the local organizer is left untouched.
//!
//! The module never decrypts. It returns the verified envelope, the caller's own
//! recipient entry and the exact body/key AAD lines the caller must feed to the
//! AEAD/HKDF, so a caller cannot accidentally rebuild them differently.
//!
//! It also owns the pure revoke/approve re-wrap plan: the owner rotates
//! `stateKey` (revoke) or re-wraps the current `stateKey` (approve) only for the
//! remaining active devices, always at `revision + 1`.

use fscp_core::v2::{
    FSCP_V2_AEAD_NONCE_BYTES, FSCP_V2_DH_PUBLIC_BYTES, FSCP_V2_ED25519_PUBLIC_KEY_BYTES,
    FSCP_V2_ML_DSA_65_PUBLIC_KEY_BYTES, FSCP_V2_ML_KEM_768_CIPHERTEXT_BYTES,
    ORGANIZER_V2_MAX_RECIPIENTS, ORGANIZER_V2_SALT_BYTES, ORGANIZER_V2_WRAPPED_STATE_KEY_BYTES,
    OrganizerEnvelopeV2, OrganizerKeyEnvelopeAadInputV2, OrganizerRecipientV2,
    decode_base64url_strict_v2, device_key_id_v2, organizer_envelope_body_aad_v2,
    organizer_envelope_key_aad_v2, organizer_key_envelope_aad_v2, parse_fscporg2_wire_v2,
    verify_active_device_bundle_v2, verify_organizer_signature_v2,
};
use serde_json::Value;
use uuid::Uuid;

/// Why a received organizer envelope was not applied.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum OrganizerVerifyErrorV2 {
    /// §13 structure/limit rule from the core parser.
    Malformed(&'static str),
    /// The account-bound owner bundle did not verify or is not an active bundle.
    BundleRejected,
    /// `ownerUserUuid` differs from the expected owner.
    OwnerMismatch,
    /// `keyEpochId` differs from the expected owner epoch.
    EpochMismatch,
    /// `senderSigningPublicKey` differs from the owner bundle signing keys.
    SenderKeyMismatch,
    /// The local device has no recipient entry (it cannot unwrap the state key).
    NoRecipientEntry,
    /// The envelope revision is not newer than the locally cached one.
    RevisionRollback,
    /// Either hybrid signature half failed.
    SignatureRejected,
    /// The re-wrap plan input is not a valid §13 recipient set.
    InvalidPlan(&'static str),
}

impl OrganizerVerifyErrorV2 {
    /// Stable test-facing rule label (shared with the harness golden).
    #[must_use]
    pub fn rule(&self) -> &'static str {
        match self {
            Self::Malformed(rule) | Self::InvalidPlan(rule) => rule,
            Self::BundleRejected => "bundle_rejected",
            Self::OwnerMismatch => "owner_mismatch",
            Self::EpochMismatch => "epoch_mismatch",
            Self::SenderKeyMismatch => "sender_key_mismatch",
            Self::NoRecipientEntry => "no_recipient_entry",
            Self::RevisionRollback => "revision_rollback",
            Self::SignatureRejected => "signature",
        }
    }
}

impl core::fmt::Display for OrganizerVerifyErrorV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "organizer: {}", self.rule())
    }
}

impl std::error::Error for OrganizerVerifyErrorV2 {}

/// What the receiving device already knows about the organizer state.
#[derive(Debug, Clone, Copy)]
pub struct OrganizerVerificationContextV2<'a> {
    /// Account that owns the organizer (the authenticated peer/self).
    pub owner_user_uuid: Uuid,
    /// Primary v2 epoch the owner state is expected to belong to.
    pub key_epoch_id: Uuid,
    /// This device's `deviceUuid` in the owner's epoch.
    pub local_device_uuid: Uuid,
    /// Locally applied revision, when the device has any state.
    pub cached_revision: Option<u64>,
    /// Published active `UserDeviceKey` v2 bundle of the signing owner device,
    /// in the §3.2 signed form (with `accountIdentity`).
    pub owner_bundle: &'a Value,
}

/// Verified organizer envelope and the material the caller needs next.
#[derive(Clone, PartialEq, Eq)]
pub struct VerifiedOrganizerEnvelopeV2 {
    /// Parsed envelope (structure, order, derivations and signature verified).
    pub envelope: OrganizerEnvelopeV2,
    /// The caller's own `recipients[]` entry.
    pub recipient: OrganizerRecipientV2,
    /// Exact §13 body AAD line.
    pub body_aad: String,
    /// Exact §13 key-envelope AAD line of [`Self::recipient`].
    pub key_aad: String,
    /// Envelope revision (already proven newer than the cached one).
    pub revision: u64,
}

impl core::fmt::Debug for VerifiedOrganizerEnvelopeV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("VerifiedOrganizerEnvelopeV2")
            .field("envelope", &self.envelope)
            .field("recipient", &self.recipient)
            .field("body_aad", &self.body_aad)
            .field("key_aad", &"<redacted>")
            .field("revision", &self.revision)
            .finish()
    }
}

/// Verify a received organizer wire before any state is applied (§13).
///
/// # Errors
///
/// [`OrganizerVerifyErrorV2`] for every structural, binding, signature,
/// recipient or revision failure; the caller must keep its local state.
pub fn verify_organizer_envelope_v2(
    wire: &str,
    context: &OrganizerVerificationContextV2<'_>,
) -> Result<VerifiedOrganizerEnvelopeV2, OrganizerVerifyErrorV2> {
    let envelope = parse_fscporg2_wire_v2(wire)
        .map_err(|error| OrganizerVerifyErrorV2::Malformed(error.rule()))?;

    if envelope.owner_user_uuid != context.owner_user_uuid {
        return Err(OrganizerVerifyErrorV2::OwnerMismatch);
    }
    if envelope.key_epoch_id != context.key_epoch_id {
        return Err(OrganizerVerifyErrorV2::EpochMismatch);
    }

    let bundle = verify_active_device_bundle_v2(context.owner_bundle)
        .map_err(|_| OrganizerVerifyErrorV2::BundleRejected)?;
    if bundle.user_uuid != envelope.owner_user_uuid || bundle.key_epoch_id != envelope.key_epoch_id
    {
        return Err(OrganizerVerifyErrorV2::BundleRejected);
    }
    let bundle_signing = signing_keys_base64url(context.owner_bundle)?;
    if bundle_signing.0 != envelope.sender_signing_public_key.ed25519_public_key
        || bundle_signing.1 != envelope.sender_signing_public_key.ml_dsa_65_public_key
    {
        return Err(OrganizerVerifyErrorV2::SenderKeyMismatch);
    }

    verify_organizer_signature_v2(&envelope)
        .map_err(|_| OrganizerVerifyErrorV2::SignatureRejected)?;

    let recipient = envelope
        .recipients
        .iter()
        .find(|recipient| recipient.device_uuid == context.local_device_uuid)
        .cloned()
        .ok_or(OrganizerVerifyErrorV2::NoRecipientEntry)?;

    if let Some(cached_revision) = context.cached_revision
        && envelope.revision <= cached_revision
    {
        return Err(OrganizerVerifyErrorV2::RevisionRollback);
    }

    Ok(VerifiedOrganizerEnvelopeV2 {
        body_aad: organizer_envelope_body_aad_v2(&envelope),
        key_aad: organizer_envelope_key_aad_v2(&envelope, &recipient),
        revision: envelope.revision,
        envelope,
        recipient,
    })
}

/// One freshly wrapped `stateKey` of a revoke/approve plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrganizerStateKeyWrapV2 {
    /// Target active owner device.
    pub device_uuid: Uuid,
    /// `ephemeralPublicKeyBase64Url` — 32 bytes.
    pub ephemeral_public_key_base64_url: String,
    /// `kemCiphertextBase64Url` — 1088 bytes.
    pub kem_ciphertext_base64_url: String,
    /// `saltBase64Url` — 32 bytes.
    pub salt_base64_url: String,
    /// `keyAead.nonceBase64Url` — 24 bytes.
    pub key_aead_nonce_base64_url: String,
    /// `wrappedStateKeyBase64Url` — 48 bytes.
    pub wrapped_state_key_base64_url: String,
}

/// One planned `recipients[]` entry with its key AAD line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedOrganizerRecipientV2 {
    /// Canonical `recipientDeviceKeyId` of `(owner, device, epoch)`.
    pub recipient_device_key_id: Uuid,
    /// Exact §13 key-envelope AAD line to use for the HKDF info and AEAD AAD.
    pub key_aad: String,
    /// The wrap material, already bound to `key_aad`.
    pub wrap: OrganizerStateKeyWrapV2,
}

/// Revoke/approve re-wrap plan (§13): `revision + 1`, canonical order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrganizerRewrapPlanV2 {
    /// New `revision`: always `current_revision + 1`.
    pub revision: u64,
    /// Recipients sorted by `(deviceUuid, recipientDeviceKeyId)`.
    pub recipients: Vec<PlannedOrganizerRecipientV2>,
}

/// Plan the §13 revoke/approve re-wrap.
///
/// The caller performs the hybrid wrap itself (X25519 ‖ ML-KEM-768 →
/// HKDF-SHA-256 with `key_aad` as info → XChaCha20-Poly1305 with the same AAD)
/// and passes the results in; this helper only enforces the §13 shape, the
/// `stateKey` rotation revision (`current + 1`), the active-device canonical
/// order and uniqueness, and returns the exact key AAD lines.
///
/// Revoke: wrap a new random `stateKey`. Approve: re-wrap the current
/// `stateKey`. The caller supplies exactly the active devices of the owner epoch;
/// only those may appear in `wraps` (this helper cannot read the registry).
///
/// # Errors
///
/// [`OrganizerVerifyErrorV2::InvalidPlan`] for zero/too many wraps, a duplicate
/// device, a malformed UUID or a wrong key length, and
/// [`OrganizerVerifyErrorV2::RevisionRollback`] when `current_revision` cannot
/// be incremented.
pub fn plan_organizer_state_key_rewrap_v2(
    owner_user_uuid: Uuid,
    key_epoch_id: Uuid,
    current_revision: u64,
    wraps: &[OrganizerStateKeyWrapV2],
) -> Result<OrganizerRewrapPlanV2, OrganizerVerifyErrorV2> {
    if wraps.is_empty() {
        return Err(OrganizerVerifyErrorV2::InvalidPlan("recipients_limit"));
    }
    if wraps.len() > ORGANIZER_V2_MAX_RECIPIENTS {
        return Err(OrganizerVerifyErrorV2::InvalidPlan("recipients_limit"));
    }
    let revision = current_revision
        .checked_add(1)
        .ok_or(OrganizerVerifyErrorV2::RevisionRollback)?;

    let mut planned = Vec::with_capacity(wraps.len());
    for wrap in wraps {
        for (value, length, rule) in [
            (
                wrap.ephemeral_public_key_base64_url.as_str(),
                FSCP_V2_DH_PUBLIC_BYTES,
                "key_length",
            ),
            (
                wrap.kem_ciphertext_base64_url.as_str(),
                FSCP_V2_ML_KEM_768_CIPHERTEXT_BYTES,
                "key_length",
            ),
            (
                wrap.salt_base64_url.as_str(),
                ORGANIZER_V2_SALT_BYTES,
                "key_length",
            ),
            (
                wrap.key_aead_nonce_base64_url.as_str(),
                FSCP_V2_AEAD_NONCE_BYTES,
                "key_length",
            ),
            (
                wrap.wrapped_state_key_base64_url.as_str(),
                ORGANIZER_V2_WRAPPED_STATE_KEY_BYTES,
                "key_length",
            ),
        ] {
            decode_fixed_base64url(value, length)
                .map_err(|()| OrganizerVerifyErrorV2::InvalidPlan(rule))?;
        }
        let recipient_device_key_id =
            device_key_id_v2(&owner_user_uuid, &wrap.device_uuid, &key_epoch_id);
        let key_aad = organizer_key_envelope_aad_v2(&OrganizerKeyEnvelopeAadInputV2 {
            owner_user_uuid: &owner_user_uuid.to_string(),
            key_epoch_id: &key_epoch_id.to_string(),
            revision,
            recipient_device_uuid: &wrap.device_uuid.to_string(),
            recipient_device_key_id: &recipient_device_key_id.to_string(),
        })
        .map_err(|error| OrganizerVerifyErrorV2::InvalidPlan(error.rule()))?;
        planned.push(PlannedOrganizerRecipientV2 {
            recipient_device_key_id,
            key_aad,
            wrap: wrap.clone(),
        });
    }
    planned.sort_by_key(|entry| (entry.wrap.device_uuid, entry.recipient_device_key_id));
    for pair in planned.windows(2) {
        if pair[0].wrap.device_uuid == pair[1].wrap.device_uuid {
            return Err(OrganizerVerifyErrorV2::InvalidPlan("recipients_duplicate"));
        }
    }
    Ok(OrganizerRewrapPlanV2 {
        revision,
        recipients: planned,
    })
}

/// `(ed25519, ml_dsa65)` signing keys of an active bundle copy.
fn signing_keys_base64url(bundle: &Value) -> Result<([u8; 32], Vec<u8>), OrganizerVerifyErrorV2> {
    let object = bundle
        .as_object()
        .ok_or(OrganizerVerifyErrorV2::BundleRejected)?;
    let ed25519 = object
        .get("signingEd25519PublicKeyBase64Url")
        .and_then(Value::as_str)
        .ok_or(OrganizerVerifyErrorV2::BundleRejected)?;
    let ml_dsa = object
        .get("signingMlDsa65PublicKeyBase64Url")
        .and_then(Value::as_str)
        .ok_or(OrganizerVerifyErrorV2::BundleRejected)?;
    let ed25519 = decode_ed25519(ed25519).map_err(|()| OrganizerVerifyErrorV2::BundleRejected)?;
    let ml_dsa = decode_fixed_base64url(ml_dsa, FSCP_V2_ML_DSA_65_PUBLIC_KEY_BYTES)
        .map_err(|()| OrganizerVerifyErrorV2::BundleRejected)?;
    Ok((ed25519, ml_dsa))
}

fn decode_fixed_base64url(value: &str, length: usize) -> Result<Vec<u8>, ()> {
    let bytes = decode_base64url_strict_v2(value).map_err(|_| ())?;
    if bytes.len() != length {
        return Err(());
    }
    Ok(bytes)
}

fn decode_ed25519(value: &str) -> Result<[u8; FSCP_V2_ED25519_PUBLIC_KEY_BYTES], ()> {
    decode_fixed_base64url(value, FSCP_V2_ED25519_PUBLIC_KEY_BYTES)?
        .try_into()
        .map_err(|_| ())
}
