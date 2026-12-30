//! FCS-2 trusted-device recovery envelope v2 (`fscp_v2.md` §10.4, §8).
//!
//! Byte-only AAD/preimage builders and structural rules: sorted lowercase
//! epoch lists joined by `,`, the single-envelope G1/G2 form (D67), the exact
//! `keyEpochs[].keyEpochId == subsetKeyEpochIds` target check, the 64-epoch cap
//! and the 4 MiB outer / 2 MiB per-epoch caps (D61/D65). The X25519+ML-KEM-768
//! wrap key lives in `fscp_crypto::v2::d2d`; network and target state machines
//! stay in `FCS2-3b-3`.

use serde_json::{Map, Value};
use uuid::Uuid;

use super::aad::AAD_SEPARATOR_V2;
use super::canonical::canonical_json_v2_bytes;
use super::ids::decode_base64url_strict_v2;

/// D2D AAD domain (`fscp_v2.md` §8).
pub const D2D_AAD_DOMAIN_V2: &str = "flora.messaging.device-to-device-recovery.v2";
/// D2D signature domain (`fscp_v2.md` §8).
pub const D2D_SIGNATURE_DOMAIN_V2: &str = "flora.messaging.device-to-device-recovery-signature.v2";
/// The only D2D AEAD name (§10.4).
pub const D2D_AEAD_NAME_V2: &str = "xchacha20-poly1305";
/// Maximum canonical envelope bytes (§10.4, D61).
pub const MAX_D2D_ENVELOPE_BYTES_V2: usize = 4_194_304;
/// Maximum canonical bytes of one epoch plaintext (§10.4, D65).
pub const MAX_D2D_EPOCH_PLAINTEXT_BYTES_V2: usize = 2_097_152;
/// Maximum `transferredKeyEpochIds` (§10.4).
pub const MAX_D2D_TRANSFERRED_EPOCHS_V2: usize = 64;
/// Total staged plaintext cap for the deferred subset form (§10.4, post-G2).
pub const MAX_D2D_STAGED_PLAINTEXT_BYTES_V2: usize = 8 * 1024 * 1024;

const D2D_EPOCH_KEYS: &[&str] = &[
    "accountIdentityEd25519PrivateKeyBase64Url",
    "accountIdentityEd25519PublicKeyBase64Url",
    "accountIdentityMlDsa65PrivateKeyBase64Url",
    "accountIdentityMlDsa65PublicKeyBase64Url",
    "conversationSessions",
    "keyEpochId",
    "rootKeyBase64Url",
];

/// Failure of a §10.4 D2D rule, mapped to the exact server/client code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum D2dErrorV2 {
    /// `messaging.e2e.devices.recover_key_envelope_invalid` (structural).
    EnvelopeInvalid(&'static str),
    /// `messaging.e2e.devices.recover_key_envelope_too_large` (D61/D65).
    EnvelopeTooLarge(&'static str),
    /// Target-local `envelope_rejected` (plaintext epoch set / signature/AAD).
    EnvelopeRejected(&'static str),
}

impl D2dErrorV2 {
    /// Stable spec-facing code (`fscp_v2.md` §10.4/§16).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::EnvelopeInvalid(_) => "messaging.e2e.devices.recover_key_envelope_invalid",
            Self::EnvelopeTooLarge(_) => "messaging.e2e.devices.recover_key_envelope_too_large",
            Self::EnvelopeRejected(_) => "envelope_rejected",
        }
    }
}

impl core::fmt::Display for D2dErrorV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::EnvelopeInvalid(detail) | Self::EnvelopeTooLarge(detail) => {
                write!(f, "d2d: {detail}")
            }
            Self::EnvelopeRejected(detail) => write!(f, "d2d: envelope_rejected ({detail})"),
        }
    }
}

impl std::error::Error for D2dErrorV2 {}

fn require_uuid(value: &str, detail: &'static str) -> Result<(), D2dErrorV2> {
    match Uuid::parse_str(value) {
        Ok(parsed) if parsed.to_string() == value => Ok(()),
        _ => Err(D2dErrorV2::EnvelopeInvalid(detail)),
    }
}

fn validate_epoch_ids(values: &[&str], detail: &'static str) -> Result<(), D2dErrorV2> {
    if values.len() > MAX_D2D_TRANSFERRED_EPOCHS_V2 {
        return Err(D2dErrorV2::EnvelopeInvalid(detail));
    }
    if values.is_empty() {
        return Err(D2dErrorV2::EnvelopeInvalid(detail));
    }
    for value in values {
        require_uuid(value, detail)?;
    }
    if values.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(D2dErrorV2::EnvelopeInvalid(detail));
    }
    Ok(())
}

/// Validate `transferredKeyEpochIds` / `subsetKeyEpochIds` / index / count.
///
/// G1/G2 accept only `subsetCount == 1`, `subsetIndex == 0` and
/// `subsetKeyEpochIds == transferredKeyEpochIds` (D67).
///
/// # Errors
///
/// [`D2dErrorV2::EnvelopeInvalid`] for any deviation.
pub fn validate_d2d_epoch_lists_v2(
    transferred: &[&str],
    subset: &[&str],
    subset_index: u32,
    subset_count: u32,
) -> Result<(), D2dErrorV2> {
    validate_epoch_ids(transferred, "transferredKeyEpochIds")?;
    validate_epoch_ids(subset, "subsetKeyEpochIds")?;
    if !subset.iter().all(|value| transferred.contains(value)) {
        return Err(D2dErrorV2::EnvelopeInvalid(
            "subsetKeyEpochIds must be a subset of transferredKeyEpochIds",
        ));
    }
    if subset_count < 1 || subset_index >= subset_count {
        return Err(D2dErrorV2::EnvelopeInvalid("subsetIndex/subsetCount"));
    }
    if subset_count != 1 || subset_index != 0 || subset != transferred {
        return Err(D2dErrorV2::EnvelopeInvalid(
            "G1/G2 accept only subsetCount = 1, subsetIndex = 0, subset == transferred (D67)",
        ));
    }
    Ok(())
}

/// Fields of the §10.4 D2D AAD line.
#[derive(Debug, Clone, Copy)]
pub struct D2dAadInputV2<'a> {
    /// `recoveryRequestId`.
    pub recovery_request_id: &'a str,
    /// `userUuid`.
    pub user_uuid: &'a str,
    /// `sourceDeviceUuid`.
    pub source_device_uuid: &'a str,
    /// `targetDeviceUuid`.
    pub target_device_uuid: &'a str,
    /// `targetDeviceKeyId`.
    pub target_device_key_id: &'a str,
    /// `transferredKeyEpochIds`, sorted lowercase.
    pub transferred_key_epoch_ids: &'a [&'a str],
    /// `subsetKeyEpochIds`, sorted lowercase.
    pub subset_key_epoch_ids: &'a [&'a str],
    /// `subsetIndex`.
    pub subset_index: u32,
    /// `subsetCount`.
    pub subset_count: u32,
}

/// §10.4 AAD line:
///
/// ```text
/// flora.messaging.device-to-device-recovery.v2 | recoveryRequestId | userUuid |
/// sourceDeviceUuid | targetDeviceUuid | targetDeviceKeyId |
/// transferredKeyEpochIds | subsetKeyEpochIds | subsetIndex | subsetCount
/// ```
///
/// Epoch lists are lowercase, sorted, duplicate-free, joined by `,` without
/// spaces; `aead.name` is not part of the AAD.
///
/// # Errors
///
/// [`D2dErrorV2::EnvelopeInvalid`] for malformed UUIDs or epoch lists.
pub fn d2d_aad_v2(input: &D2dAadInputV2<'_>) -> Result<String, D2dErrorV2> {
    for (value, detail) in [
        (input.recovery_request_id, "recoveryRequestId"),
        (input.user_uuid, "userUuid"),
        (input.source_device_uuid, "sourceDeviceUuid"),
        (input.target_device_uuid, "targetDeviceUuid"),
        (input.target_device_key_id, "targetDeviceKeyId"),
    ] {
        require_uuid(value, detail)?;
    }
    validate_d2d_epoch_lists_v2(
        input.transferred_key_epoch_ids,
        input.subset_key_epoch_ids,
        input.subset_index,
        input.subset_count,
    )?;
    let transferred = input.transferred_key_epoch_ids.join(",");
    let subset = input.subset_key_epoch_ids.join(",");
    let subset_index = input.subset_index.to_string();
    let subset_count = input.subset_count.to_string();
    Ok([
        D2D_AAD_DOMAIN_V2,
        input.recovery_request_id,
        input.user_uuid,
        input.source_device_uuid,
        input.target_device_uuid,
        input.target_device_key_id,
        transferred.as_str(),
        subset.as_str(),
        subset_index.as_str(),
        subset_count.as_str(),
    ]
    .join(AAD_SEPARATOR_V2))
}

/// `UTF8(domain + " | " + canonicalJson(envelope without sourceDeviceSignature))` (§8).
#[must_use]
pub fn d2d_signature_preimage_v2(canonical_envelope_without_signature: &[u8]) -> Vec<u8> {
    let mut preimage = Vec::with_capacity(
        D2D_SIGNATURE_DOMAIN_V2.len()
            + AAD_SEPARATOR_V2.len()
            + canonical_envelope_without_signature.len(),
    );
    preimage.extend_from_slice(D2D_SIGNATURE_DOMAIN_V2.as_bytes());
    preimage.extend_from_slice(AAD_SEPARATOR_V2.as_bytes());
    preimage.extend_from_slice(canonical_envelope_without_signature);
    preimage
}

/// Canonical bytes of a D2D envelope without `sourceDeviceSignature` (§8).
///
/// # Errors
///
/// [`D2dErrorV2::EnvelopeInvalid`] when canonical JSON cannot represent it.
pub fn d2d_canonical_without_signature_v2(
    envelope: &Map<String, Value>,
) -> Result<Vec<u8>, D2dErrorV2> {
    let mut object = envelope.clone();
    object.remove("sourceDeviceSignature");
    canonical_json_v2_bytes(&Value::Object(object))
        .map_err(|_| D2dErrorV2::EnvelopeInvalid("canonical envelope"))
}

fn require_b64_len(value: &str, expected: usize, detail: &'static str) -> Result<(), D2dErrorV2> {
    let decoded =
        decode_base64url_strict_v2(value).map_err(|_| D2dErrorV2::EnvelopeRejected(detail))?;
    if decoded.len() != expected {
        return Err(D2dErrorV2::EnvelopeRejected(detail));
    }
    Ok(())
}

fn exact_epoch_keys(object: &Map<String, Value>) -> Result<(), D2dErrorV2> {
    if object.len() != D2D_EPOCH_KEYS.len()
        || object
            .keys()
            .any(|key| !D2D_EPOCH_KEYS.contains(&key.as_str()))
    {
        return Err(D2dErrorV2::EnvelopeRejected("D2D epoch fields"));
    }
    Ok(())
}

/// Target check: plaintext `keyEpochs[].keyEpochId` is exactly
/// `subsetKeyEpochIds` (sorted, unique), and each epoch is ≤ 2 MiB.
///
/// # Errors
///
/// [`D2dErrorV2::EnvelopeRejected`] for an incomplete/extra epoch set or
/// malformed epoch material; [`D2dErrorV2::EnvelopeTooLarge`] when one epoch
/// exceeds the D2D plaintext cap.
pub fn validate_d2d_plaintext_v2(
    plaintext: &Value,
    subset_key_epoch_ids: &[&str],
) -> Result<(), D2dErrorV2> {
    validate_epoch_ids(subset_key_epoch_ids, "subsetKeyEpochIds")
        .map_err(|_| D2dErrorV2::EnvelopeRejected("subsetKeyEpochIds"))?;
    let object = plaintext
        .as_object()
        .ok_or(D2dErrorV2::EnvelopeRejected("plaintext must be an object"))?;
    if object.len() != 1 || !object.contains_key("keyEpochs") {
        return Err(D2dErrorV2::EnvelopeRejected(
            "D2D plaintext must contain only keyEpochs",
        ));
    }
    let epochs = object["keyEpochs"]
        .as_array()
        .ok_or(D2dErrorV2::EnvelopeRejected("keyEpochs must be an array"))?;
    let mut identifiers = Vec::with_capacity(epochs.len());
    for epoch in epochs {
        let epoch = epoch
            .as_object()
            .ok_or(D2dErrorV2::EnvelopeRejected("keyEpoch"))?;
        exact_epoch_keys(epoch)?;
        let key_epoch_id = epoch["keyEpochId"]
            .as_str()
            .ok_or(D2dErrorV2::EnvelopeRejected("keyEpochId"))?;
        require_uuid(key_epoch_id, "keyEpochId")
            .map_err(|_| D2dErrorV2::EnvelopeRejected("keyEpochId"))?;
        for (field, length) in [
            ("rootKeyBase64Url", 32),
            ("accountIdentityEd25519PublicKeyBase64Url", 32),
            ("accountIdentityMlDsa65PublicKeyBase64Url", 1952),
        ] {
            let value = epoch[field]
                .as_str()
                .ok_or(D2dErrorV2::EnvelopeRejected(field))?;
            require_b64_len(value, length, field)?;
        }
        for field in [
            "accountIdentityEd25519PrivateKeyBase64Url",
            "accountIdentityMlDsa65PrivateKeyBase64Url",
        ] {
            let value = epoch[field]
                .as_str()
                .ok_or(D2dErrorV2::EnvelopeRejected(field))?;
            let decoded = decode_base64url_strict_v2(value)
                .map_err(|_| D2dErrorV2::EnvelopeRejected(field))?;
            if decoded.is_empty() {
                return Err(D2dErrorV2::EnvelopeRejected(field));
            }
        }
        let sessions = epoch["conversationSessions"]
            .as_array()
            .ok_or(D2dErrorV2::EnvelopeRejected("conversationSessions"))?;
        super::backup::validate_sessions_v2(sessions)
            .map_err(|_| D2dErrorV2::EnvelopeRejected("conversationSessions"))?;
        if canonical_json_v2_bytes(&Value::Object(epoch.clone()))
            .map_err(|_| D2dErrorV2::EnvelopeRejected("keyEpoch canonical JSON"))?
            .len()
            > MAX_D2D_EPOCH_PLAINTEXT_BYTES_V2
        {
            return Err(D2dErrorV2::EnvelopeTooLarge("D2D epoch plaintext"));
        }
        identifiers.push(key_epoch_id);
    }
    if identifiers.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(D2dErrorV2::EnvelopeRejected(
            "keyEpochs must be sorted and unique",
        ));
    }
    if identifiers != subset_key_epoch_ids {
        return Err(D2dErrorV2::EnvelopeRejected(
            "keyEpochs do not equal subsetKeyEpochIds",
        ));
    }
    Ok(())
}

/// Canonical envelope size cap (4 MiB) and the 64-epoch cap (§10.4).
///
/// # Errors
///
/// [`D2dErrorV2::EnvelopeTooLarge`] or [`D2dErrorV2::EnvelopeInvalid`].
pub fn validate_d2d_envelope_limits_v2(
    canonical_envelope: &[u8],
    transferred_key_epoch_ids: &[&str],
) -> Result<(), D2dErrorV2> {
    validate_epoch_ids(transferred_key_epoch_ids, "transferredKeyEpochIds")?;
    if canonical_envelope.len() > MAX_D2D_ENVELOPE_BYTES_V2 {
        return Err(D2dErrorV2::EnvelopeTooLarge("D2D envelope"));
    }
    Ok(())
}
