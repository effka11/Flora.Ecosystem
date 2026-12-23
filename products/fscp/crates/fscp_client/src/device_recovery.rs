//! Device-to-device recovery envelope — byte parity with
//! `products/fscp/ts/src/device_recovery.ts`
//! (`documents/security/e2e_security.md` §DeviceToDeviceRecoveryEnvelope).
//!
//! A trusted (already active) device hands the E2E material of selected key
//! epochs — root key plus epoch account identity keys — to a new device through a
//! dedicated envelope, not through the message envelope. The crypto scheme repeats
//! RKE v1: `ss = X25519(ephemeral, target device agreement public)`,
//! `wrapKey = HKDF-SHA-256(salt, ss, info = AAD line)`,
//! `ciphertext = XChaCha20-Poly1305(wrapKey, nonce, plaintext, aad = AAD line)`.
//! On top, an Ed25519 signature of the source device covers the canonical JSON of
//! the envelope without its signature field, so `recoveryRequestId`, both device
//! ids and the epoch list are bound by the AAD *and* by the signature.
//!
//! Everything ambient in the TS SoT is injected: the ephemeral secret, salt and
//! nonce come from the caller's [`SecureRandom`], and the signing key is a
//! parameter. No clock, no I/O.
//!
//! Deferred to later plan parts: the bootstrap / restore flows that consume this
//! payload belong to P2-F2c3, and login handoff to P2-F2c4.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use fscp_core::{D2D_AAD_DOMAIN, D2D_SIGNATURE_DOMAIN, canonical_json};
use fscp_crypto::aead::{
    AeadKey, AeadNonce, XCHACHA20_POLY1305_NONCE_BYTES, decrypt as aead_decrypt,
    encrypt as aead_encrypt,
};
use fscp_crypto::base64url;
use fscp_crypto::ed25519::{
    ED25519_SECRET_KEY_BYTES, ED25519_SEED_BYTES, Ed25519Keypair, Ed25519PublicKey,
    Ed25519Signature, verify_detached,
};
use fscp_crypto::random::{SecureRandom, random_bytes};
use fscp_crypto::rke::{RKE_SALT_BYTES, derive_wrap_key};
use fscp_crypto::x25519::{X25519_PUBLIC_KEY_BYTES, X25519PublicKey, X25519SecretKey, scalarmult};

use crate::envelope::FscpAead;

/// Deterministic device agreement key id — `UUIDv5(DNS, "{user}|{device}|device-agreement-v1")`,
/// parity with `deviceAgreementPublicKeyId` in the TS SoT.
///
/// Re-exported from `fscp-core` so the client derives the same id without a second
/// copy of the namespace logic.
pub use fscp_core::device_agreement_public_key_id;

// ── Frozen constants ─────────────────────────────────────────────────────────

/// Envelope `version` this build emits and accepts.
pub const DEVICE_RECOVERY_VERSION: u8 = 1;
/// `aead.name` of the recovery body.
pub const DEVICE_RECOVERY_AEAD_NAME: &str = "xchacha20-poly1305";
/// AAD domain, re-exported from the single source of truth in `fscp-core`.
pub const DEVICE_RECOVERY_AAD_DOMAIN: &str = D2D_AAD_DOMAIN;
/// Signature domain, re-exported from the single source of truth in `fscp-core`.
pub const DEVICE_RECOVERY_SIGNATURE_DOMAIN: &str = D2D_SIGNATURE_DOMAIN;
/// `flora.messaging.device-approve.v1` — errata-5 trusted-device approve payload.
pub const DEVICE_APPROVE_CANONICAL_DOMAIN: &str = "flora.messaging.device-approve.v1";
/// Server/client parity: bounds the authority checks and the recovery payload size.
pub const FSCP_MAX_TRANSFERRED_KEY_EPOCHS: usize = 64;

// Failure messages are ported verbatim from the TS SoT: consumers there classify
// by text, and the golden vector pins the server-side wording.
const MALFORMED_ENVELOPE_MESSAGE: &str = "Повреждённый или неподдерживаемый D2D recovery конверт.";
const BINDING_MESSAGE: &str =
    "Конверт привязан к другому recovery-запросу/пользователю/устройству.";
const AGREEMENT_ID_MESSAGE: &str = "targetAgreementPublicKeyId не соответствует target-устройству.";
const SIGNATURE_MESSAGE: &str = "Подпись source-устройства не прошла проверку.";
const DECRYPT_MESSAGE: &str = "AEAD D2D recovery конверта не расшифровался (ключ/AAD/повреждение).";
const PAYLOAD_SHAPE_MESSAGE: &str = "Plaintext D2D recovery конверта имеет неверную форму.";
const NO_KEY_EPOCHS_MESSAGE: &str = "Plaintext D2D recovery конверта: нет keyEpochs.";
const EPOCH_NOT_OBJECT_MESSAGE: &str =
    "Plaintext D2D recovery конверта: элемент keyEpochs не объект.";
const INCOMPLETE_EPOCH_MESSAGE: &str = "Plaintext D2D recovery конверта: неполный материал epoch.";
const EPOCH_SET_MESSAGE: &str =
    "keyEpochs в plaintext не совпадают с transferredKeyEpochIds конверта.";

// ── Models (exact camelCase JSON shape and field order) ──────────────────────

/// Material of one epoch inside the encrypted plaintext.
///
/// `conversationKeyBackups` mirrors the TS `unknown[]`: v1 leaves it empty and
/// reserves it for per-conversation keys, so the value is passed through
/// unchanged instead of being narrowed to a shape the wire does not fix yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FscpDeviceRecoveryEpoch {
    pub key_epoch_id: String,
    pub root_key_base64_url: String,
    pub epoch_account_identity_private_key_base64_url: String,
    pub epoch_account_identity_public_key_base64_url: String,
    pub conversation_key_backups: Vec<Value>,
}

/// The `DeviceToDeviceRecoveryEnvelope` plaintext.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FscpDeviceRecoveryPayload {
    pub key_epochs: Vec<FscpDeviceRecoveryEpoch>,
}

/// `DeviceToDeviceRecoveryEnvelope` — travels as the `recover-key` body; the
/// server validates the shape and the signature but never decrypts it.
///
/// Unknown fields are rejected: the server's strict validator does the same, so an
/// envelope carrying extra fields never reaches a target device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FscpDeviceRecoveryEnvelope {
    pub version: u8,
    pub recovery_request_id: String,
    pub user_uuid: String,
    pub source_device_uuid: String,
    pub target_device_uuid: String,
    pub transferred_key_epoch_ids: Vec<String>,
    pub target_agreement_public_key_id: String,
    pub ephemeral_public_key_base64_url: String,
    pub salt_base64_url: String,
    pub aead: FscpAead,
    pub ciphertext_base64_url: String,
    pub source_device_signature_base64_url: String,
}

// ── AAD line ────────────────────────────────────────────────────────────────

/// Fields of the AAD line, in the order the SoT joins them.
#[derive(Debug, Clone, Copy)]
pub struct DeviceRecoveryAadFields<'a> {
    pub recovery_request_id: &'a str,
    pub user_uuid: &'a str,
    pub source_device_uuid: &'a str,
    pub target_device_uuid: &'a str,
    pub target_agreement_public_key_id: &'a str,
    pub transferred_key_epoch_ids: &'a [String],
}

/// `deviceRecoveryAadLine`: domain, lowercased ids, then the sorted and
/// lowercased epoch list joined with `","` — all joined with `" | "`.
#[must_use]
pub fn device_recovery_aad_line(fields: &DeviceRecoveryAadFields<'_>) -> String {
    let mut sorted_epochs: Vec<String> = fields
        .transferred_key_epoch_ids
        .iter()
        .map(|id| id.to_lowercase())
        .collect();
    sorted_epochs.sort_unstable();

    [
        String::from(DEVICE_RECOVERY_AAD_DOMAIN),
        fields.recovery_request_id.to_lowercase(),
        fields.user_uuid.to_lowercase(),
        fields.source_device_uuid.to_lowercase(),
        fields.target_device_uuid.to_lowercase(),
        fields.target_agreement_public_key_id.to_lowercase(),
        sorted_epochs.join(","),
    ]
    .join(" | ")
}

/// `device-approve.v1` canonical fields (errata-5).
///
/// Ids are joined verbatim, exactly like `buildDeviceApproveCanonical`; they must
/// already be in the canonical form the server writes (`Uuid::to_string()`), as
/// `flora-messaging::build_canonical_device_approve_payload` formats them.
#[derive(Debug, Clone, Copy)]
pub struct DeviceApproveFields<'a> {
    pub user_uuid: &'a str,
    pub key_epoch_id: &'a str,
    pub new_device_uuid: &'a str,
    pub approving_device_uuid: &'a str,
}

/// `buildDeviceApproveCanonical`: the bytes the approving device signs so the
/// server can verify the trusted-device approve request.
#[must_use]
pub fn device_approve_canonical(fields: &DeviceApproveFields<'_>) -> String {
    [
        String::from(DEVICE_APPROVE_CANONICAL_DOMAIN),
        fields.user_uuid.to_string(),
        fields.key_epoch_id.to_string(),
        fields.new_device_uuid.to_string(),
        fields.approving_device_uuid.to_string(),
    ]
    .join(" | ")
}

// ── Errors ──────────────────────────────────────────────────────────────────

/// Frozen failure categories of opening a recovery envelope — byte-for-byte
/// parity with `FscpDeviceRecoveryOpenErrorCategory` in the TS SoT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpDeviceRecoveryOpenErrorCategory {
    /// Shape, `version`, `aead`, or an empty/oversized epoch list.
    MalformedEnvelope,
    /// Envelope belongs to another recovery request, user or device.
    BindingMismatch,
    /// The source device signature did not verify.
    SignatureInvalid,
    /// The AEAD body did not open (key, AAD or ciphertext damage).
    DecryptFailed,
    /// The authenticated plaintext is not a recovery payload, or its epoch set
    /// disagrees with the envelope.
    MalformedPayload,
}

impl FscpDeviceRecoveryOpenErrorCategory {
    /// The frozen category string of the TS SoT.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MalformedEnvelope => "malformed_envelope",
            Self::BindingMismatch => "binding_mismatch",
            Self::SignatureInvalid => "signature_invalid",
            Self::DecryptFailed => "decrypt_failed",
            Self::MalformedPayload => "malformed_payload",
        }
    }
}

impl fmt::Display for FscpDeviceRecoveryOpenErrorCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Failure opening a recovery envelope, carrying the frozen category.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct FscpDeviceRecoveryOpenError {
    category: FscpDeviceRecoveryOpenErrorCategory,
    message: String,
}

impl FscpDeviceRecoveryOpenError {
    /// Fail closed with a category and the SoT's message text.
    #[must_use]
    pub fn new(category: FscpDeviceRecoveryOpenErrorCategory, message: impl Into<String>) -> Self {
        Self {
            category,
            message: message.into(),
        }
    }

    /// The frozen failure category.
    #[must_use]
    pub const fn category(&self) -> FscpDeviceRecoveryOpenErrorCategory {
        self.category
    }

    /// The message text, identical to the TS SoT's `Error.message`.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

fn malformed_envelope(message: impl Into<String>) -> FscpDeviceRecoveryOpenError {
    FscpDeviceRecoveryOpenError::new(
        FscpDeviceRecoveryOpenErrorCategory::MalformedEnvelope,
        message,
    )
}

fn binding_mismatch(message: impl Into<String>) -> FscpDeviceRecoveryOpenError {
    FscpDeviceRecoveryOpenError::new(
        FscpDeviceRecoveryOpenErrorCategory::BindingMismatch,
        message,
    )
}

fn signature_invalid(message: impl Into<String>) -> FscpDeviceRecoveryOpenError {
    FscpDeviceRecoveryOpenError::new(
        FscpDeviceRecoveryOpenErrorCategory::SignatureInvalid,
        message,
    )
}

fn decrypt_failed(message: impl Into<String>) -> FscpDeviceRecoveryOpenError {
    FscpDeviceRecoveryOpenError::new(FscpDeviceRecoveryOpenErrorCategory::DecryptFailed, message)
}

fn malformed_payload(message: impl Into<String>) -> FscpDeviceRecoveryOpenError {
    FscpDeviceRecoveryOpenError::new(
        FscpDeviceRecoveryOpenErrorCategory::MalformedPayload,
        message,
    )
}

/// Failure building a recovery envelope (`buildDeviceRecoveryEnvelope` throws
/// plain `Error`s in the SoT, so the messages are ported verbatim).
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DeviceRecoveryBuildError {
    /// `payload.keyEpochs` is empty: a recovery envelope always transfers material.
    #[error("D2D recovery: payload.keyEpochs не может быть пустым.")]
    EmptyPayload,
    /// More epochs than [`FSCP_MAX_TRANSFERRED_KEY_EPOCHS`].
    #[error("D2D recovery: payload.keyEpochs не должен превышать {max} элементов.")]
    TooManyEpochs {
        /// The frozen cap.
        max: usize,
    },
    /// Two epochs share one `keyEpochId` after lowercasing.
    #[error("D2D recovery: дублирующиеся keyEpochId в payload.")]
    DuplicateEpochIds,
    /// A binding id is not a UUID, so the derived agreement id is undefined.
    #[error("D2D recovery: неверный {field}.")]
    InvalidUuid {
        /// Offending envelope field.
        field: &'static str,
    },
    /// `targetDeviceAgreementPublicKey` is not a 32-byte X25519 public key.
    #[error("D2D recovery: неверный agreement public key target-устройства.")]
    InvalidAgreementPublicKey,
    /// `sourceDeviceSigningPrivateKey` is neither a 32-byte seed nor a 64-byte
    /// libsodium secret key.
    #[error("D2D recovery: неверный signing private key source-устройства.")]
    InvalidSigningKey,
    /// A crypto primitive refused the input (entropy source, key material, AEAD).
    #[error("D2D recovery: crypto primitive failed: {0}")]
    Crypto(#[from] fscp_crypto::CryptoError),
    /// HKDF expansion failed for an oversized AAD line.
    #[error("D2D recovery: HKDF expansion failed")]
    Kdf,
    /// The payload could not be serialized.
    #[error("D2D recovery: serialization failed: {0}")]
    Serialize(#[from] serde_json::Error),
}

// ── Build ───────────────────────────────────────────────────────────────────

/// Inputs of [`build_device_recovery_envelope`].
#[derive(Debug, Clone)]
pub struct BuildDeviceRecoveryEnvelopeParams<'a> {
    pub recovery_request_id: &'a str,
    pub user_uuid: &'a str,
    pub source_device_uuid: &'a str,
    pub target_device_uuid: &'a str,
    /// 32-byte X25519 public key of the target device, from its server-attested
    /// `devices` record (`status` pending) of the same epoch.
    pub target_device_agreement_public_key: &'a [u8],
    /// Ed25519 signing key of the source device: a 32-byte seed or the 64-byte
    /// libsodium secret key (`seed ‖ public`); the 64-byte form is validated
    /// against its public half.
    pub source_device_signing_private_key: &'a [u8],
    pub payload: &'a FscpDeviceRecoveryPayload,
}

/// `buildDeviceRecoveryEnvelope`: the signed recovery envelope of the source device.
///
/// Draws the ephemeral secret, the salt and the AEAD nonce from `rng` in the SoT
/// order, so a scripted source reproduces the checked-in vector byte for byte.
///
/// # Errors
///
/// [`DeviceRecoveryBuildError`] for an empty payload, more than
/// [`FSCP_MAX_TRANSFERRED_KEY_EPOCHS`] epochs, duplicate epoch ids, a non-UUID
/// binding id, an out-of-shape key, a failing entropy source, a failing AEAD, or a
/// payload that cannot be serialized.
pub fn build_device_recovery_envelope<R>(
    rng: &mut R,
    params: &BuildDeviceRecoveryEnvelopeParams<'_>,
) -> Result<FscpDeviceRecoveryEnvelope, DeviceRecoveryBuildError>
where
    R: SecureRandom + ?Sized,
{
    if params.payload.key_epochs.is_empty() {
        return Err(DeviceRecoveryBuildError::EmptyPayload);
    }
    if params.payload.key_epochs.len() > FSCP_MAX_TRANSFERRED_KEY_EPOCHS {
        return Err(DeviceRecoveryBuildError::TooManyEpochs {
            max: FSCP_MAX_TRANSFERRED_KEY_EPOCHS,
        });
    }

    let mut transferred_key_epoch_ids: Vec<String> = params
        .payload
        .key_epochs
        .iter()
        .map(|epoch| epoch.key_epoch_id.to_lowercase())
        .collect();
    transferred_key_epoch_ids.sort_unstable();
    if transferred_key_epoch_ids
        .windows(2)
        .any(|pair| pair[0] == pair[1])
    {
        return Err(DeviceRecoveryBuildError::DuplicateEpochIds);
    }

    let user_uuid = parse_binding_uuid(params.user_uuid, "userUuid")?;
    let target_device_uuid = parse_binding_uuid(params.target_device_uuid, "targetDeviceUuid")?;
    let target_agreement_public_key_id =
        device_agreement_public_key_id(&user_uuid, &target_device_uuid).to_string();

    let aad = device_recovery_aad_line(&DeviceRecoveryAadFields {
        recovery_request_id: params.recovery_request_id,
        user_uuid: params.user_uuid,
        source_device_uuid: params.source_device_uuid,
        target_device_uuid: params.target_device_uuid,
        target_agreement_public_key_id: &target_agreement_public_key_id,
        transferred_key_epoch_ids: &transferred_key_epoch_ids,
    });

    let target_agreement_public_key =
        X25519PublicKey::from_slice(params.target_device_agreement_public_key)
            .map_err(|_| DeviceRecoveryBuildError::InvalidAgreementPublicKey)?;

    // Same draw order as the SoT: ephemeral, salt, nonce.
    let ephemeral_secret =
        X25519SecretKey::from_bytes(random_bytes::<X25519_PUBLIC_KEY_BYTES, R>(rng)?);
    let salt = random_bytes::<RKE_SALT_BYTES, R>(rng)?;
    let shared_secret = scalarmult(&ephemeral_secret, &target_agreement_public_key)?;
    let wrap_key =
        derive_wrap_key(&shared_secret, &salt, &aad).map_err(|_| DeviceRecoveryBuildError::Kdf)?;

    let nonce = AeadNonce::from_bytes(random_bytes::<XCHACHA20_POLY1305_NONCE_BYTES, R>(rng)?);
    let plaintext_json = serde_json::to_string(params.payload)?;
    let ciphertext = aead_encrypt(
        &AeadKey::from_bytes(*wrap_key),
        &nonce,
        Some(aad.as_bytes()),
        plaintext_json.as_bytes(),
    )?;

    let mut envelope = FscpDeviceRecoveryEnvelope {
        version: DEVICE_RECOVERY_VERSION,
        recovery_request_id: params.recovery_request_id.to_lowercase(),
        user_uuid: user_uuid.to_string(),
        source_device_uuid: params.source_device_uuid.to_lowercase(),
        target_device_uuid: target_device_uuid.to_string(),
        transferred_key_epoch_ids,
        target_agreement_public_key_id,
        ephemeral_public_key_base64_url: base64url::encode(
            ephemeral_secret.public_key().as_bytes(),
        ),
        salt_base64_url: base64url::encode(&salt),
        aead: FscpAead {
            name: String::from(DEVICE_RECOVERY_AEAD_NAME),
            nonce_base64_url: base64url::encode(nonce.as_bytes()),
        },
        ciphertext_base64_url: base64url::encode(&ciphertext),
        source_device_signature_base64_url: String::new(),
    };

    let signing_keypair = signing_keypair(params.source_device_signing_private_key)?;
    let signing_payload = signature_payload(&envelope)?;
    let signature = signing_keypair.sign_detached(signing_payload.as_bytes());
    envelope.source_device_signature_base64_url = base64url::encode(signature.as_bytes());

    Ok(envelope)
}

fn parse_binding_uuid(value: &str, field: &'static str) -> Result<Uuid, DeviceRecoveryBuildError> {
    Uuid::parse_str(value).map_err(|_| DeviceRecoveryBuildError::InvalidUuid { field })
}

fn signing_keypair(bytes: &[u8]) -> Result<Ed25519Keypair, DeviceRecoveryBuildError> {
    match bytes.len() {
        ED25519_SECRET_KEY_BYTES => Ed25519Keypair::from_secret_key_slice(bytes)
            .map_err(|_| DeviceRecoveryBuildError::InvalidSigningKey),
        ED25519_SEED_BYTES => {
            let seed: [u8; ED25519_SEED_BYTES] = bytes
                .try_into()
                .map_err(|_| DeviceRecoveryBuildError::InvalidSigningKey)?;
            Ok(Ed25519Keypair::from_seed(&seed))
        }
        _ => Err(DeviceRecoveryBuildError::InvalidSigningKey),
    }
}

/// `signaturePayload`: domain + canonical JSON of the envelope without its signature.
pub(crate) fn signature_payload(
    envelope: &FscpDeviceRecoveryEnvelope,
) -> Result<String, serde_json::Error> {
    let mut value = serde_json::to_value(envelope)?;
    if let Value::Object(map) = &mut value {
        map.remove("sourceDeviceSignatureBase64Url");
    }
    Ok(format!(
        "{DEVICE_RECOVERY_SIGNATURE_DOMAIN} | {}",
        canonical_json(&value)
    ))
}

// ── Open ────────────────────────────────────────────────────────────────────

/// What the caller already knows about the recovery request, obtained outside the
/// envelope (server-attested `devices` record and the pending request row).
#[derive(Debug, Clone, Copy)]
pub struct DeviceRecoveryExpectations<'a> {
    pub recovery_request_id: &'a str,
    pub user_uuid: &'a str,
    pub target_device_uuid: &'a str,
    /// When the source device is known in advance, it is matched strictly.
    pub source_device_uuid: Option<&'a str>,
}

/// Inputs of [`open_device_recovery_envelope`].
#[derive(Debug, Clone, Copy)]
pub struct OpenDeviceRecoveryEnvelopeParams<'a> {
    pub envelope: &'a FscpDeviceRecoveryEnvelope,
    pub expected: &'a DeviceRecoveryExpectations<'a>,
    /// Ed25519 public key of the source device from its server-attested `devices`
    /// record — never taken from the envelope.
    pub source_device_signing_public_key: &'a [u8],
    /// X25519 private key of the target device agreement keypair.
    pub target_device_agreement_private_key: &'a [u8],
}

/// `openDeviceRecoveryEnvelope`: bind, verify, decrypt, validate the payload.
///
/// Fail-closed order, identical to the SoT: shape → binding (request, user,
/// target, optional source, derived `targetAgreementPublicKeyId`) → source device
/// signature → AEAD → payload shape and epoch-set agreement.
///
/// # Errors
///
/// [`FscpDeviceRecoveryOpenError`] with the category that names the first failing
/// check; see [`FscpDeviceRecoveryOpenErrorCategory`].
pub fn open_device_recovery_envelope(
    params: &OpenDeviceRecoveryEnvelopeParams<'_>,
) -> Result<FscpDeviceRecoveryPayload, FscpDeviceRecoveryOpenError> {
    let envelope = params.envelope;

    if envelope.version != DEVICE_RECOVERY_VERSION
        || envelope.aead.name != DEVICE_RECOVERY_AEAD_NAME
        || envelope.transferred_key_epoch_ids.is_empty()
        || envelope.transferred_key_epoch_ids.len() > FSCP_MAX_TRANSFERRED_KEY_EPOCHS
    {
        return Err(malformed_envelope(MALFORMED_ENVELOPE_MESSAGE));
    }

    let expected = params.expected;
    let source_matches = expected
        .source_device_uuid
        .is_none_or(|source| envelope.source_device_uuid.to_lowercase() == source.to_lowercase());
    if envelope.recovery_request_id.to_lowercase() != expected.recovery_request_id.to_lowercase()
        || envelope.user_uuid.to_lowercase() != expected.user_uuid.to_lowercase()
        || envelope.target_device_uuid.to_lowercase() != expected.target_device_uuid.to_lowercase()
        || !source_matches
    {
        return Err(binding_mismatch(BINDING_MESSAGE));
    }

    let user_uuid =
        Uuid::parse_str(&envelope.user_uuid).map_err(|_| binding_mismatch(AGREEMENT_ID_MESSAGE))?;
    let target_device_uuid = Uuid::parse_str(&envelope.target_device_uuid)
        .map_err(|_| binding_mismatch(AGREEMENT_ID_MESSAGE))?;
    if envelope.target_agreement_public_key_id.to_lowercase()
        != device_agreement_public_key_id(&user_uuid, &target_device_uuid).to_string()
    {
        return Err(binding_mismatch(AGREEMENT_ID_MESSAGE));
    }

    verify_source_signature(envelope, params.source_device_signing_public_key)?;

    let aad = device_recovery_aad_line(&DeviceRecoveryAadFields {
        recovery_request_id: &envelope.recovery_request_id,
        user_uuid: &envelope.user_uuid,
        source_device_uuid: &envelope.source_device_uuid,
        target_device_uuid: &envelope.target_device_uuid,
        target_agreement_public_key_id: &envelope.target_agreement_public_key_id,
        transferred_key_epoch_ids: &envelope.transferred_key_epoch_ids,
    });

    let plaintext = decrypt_payload(envelope, params.target_device_agreement_private_key, &aad)?;
    let plaintext_json =
        core::str::from_utf8(&plaintext).map_err(|_| malformed_payload(PAYLOAD_SHAPE_MESSAGE))?;
    let parsed: Value = serde_json::from_str(plaintext_json)
        .map_err(|_| malformed_payload(PAYLOAD_SHAPE_MESSAGE))?;
    let payload = normalize_payload(&parsed)?;

    let mut payload_epoch_ids: Vec<String> = payload
        .key_epochs
        .iter()
        .map(|epoch| epoch.key_epoch_id.to_lowercase())
        .collect();
    payload_epoch_ids.sort_unstable();
    let mut declared_epoch_ids: Vec<String> = envelope
        .transferred_key_epoch_ids
        .iter()
        .map(|id| id.to_lowercase())
        .collect();
    declared_epoch_ids.sort_unstable();
    if payload_epoch_ids != declared_epoch_ids {
        return Err(malformed_payload(EPOCH_SET_MESSAGE));
    }

    Ok(payload)
}

fn verify_source_signature(
    envelope: &FscpDeviceRecoveryEnvelope,
    source_device_signing_public_key: &[u8],
) -> Result<(), FscpDeviceRecoveryOpenError> {
    let public_key = Ed25519PublicKey::from_slice(source_device_signing_public_key)
        .map_err(|_| signature_invalid(SIGNATURE_MESSAGE))?;
    let signature = base64url::decode(&envelope.source_device_signature_base64_url)
        .ok()
        .and_then(|bytes| Ed25519Signature::from_slice(&bytes).ok())
        .ok_or_else(|| signature_invalid(SIGNATURE_MESSAGE))?;
    let payload =
        signature_payload(envelope).map_err(|_| malformed_envelope(MALFORMED_ENVELOPE_MESSAGE))?;
    verify_detached(&public_key, payload.as_bytes(), &signature)
        .map_err(|_| signature_invalid(SIGNATURE_MESSAGE))
}

fn decrypt_payload(
    envelope: &FscpDeviceRecoveryEnvelope,
    target_device_agreement_private_key: &[u8],
    aad: &str,
) -> Result<Vec<u8>, FscpDeviceRecoveryOpenError> {
    let fail = || decrypt_failed(DECRYPT_MESSAGE);

    let ephemeral_public_key = base64url::decode(&envelope.ephemeral_public_key_base64_url)
        .ok()
        .and_then(|bytes| X25519PublicKey::from_slice(&bytes).ok())
        .ok_or_else(fail)?;
    let salt: [u8; RKE_SALT_BYTES] = base64url::decode(&envelope.salt_base64_url)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(fail)?;
    let nonce = base64url::decode(&envelope.aead.nonce_base64_url)
        .ok()
        .and_then(|bytes| AeadNonce::from_slice(&bytes).ok())
        .ok_or_else(fail)?;
    let ciphertext = base64url::decode(&envelope.ciphertext_base64_url).map_err(|_| fail())?;
    let agreement_private_key =
        X25519SecretKey::from_slice(target_device_agreement_private_key).map_err(|_| fail())?;

    let shared_secret =
        scalarmult(&agreement_private_key, &ephemeral_public_key).map_err(|_| fail())?;
    let wrap_key = derive_wrap_key(&shared_secret, &salt, aad).map_err(|_| fail())?;
    let plaintext = aead_decrypt(
        &AeadKey::from_bytes(*wrap_key),
        &nonce,
        Some(aad.as_bytes()),
        &ciphertext,
    )
    .map_err(|_| fail())?;
    Ok(plaintext.to_vec())
}

/// `normalizePayload`: the exact open-side rules of the SoT.
///
/// `keyEpochs` must be an array of objects carrying the four required strings;
/// `conversationKeyBackups` defaults to `[]` for anything that is not an array.
pub(crate) fn normalize_payload(
    parsed: &Value,
) -> Result<FscpDeviceRecoveryPayload, FscpDeviceRecoveryOpenError> {
    let object = parsed
        .as_object()
        .ok_or_else(|| malformed_payload(NO_KEY_EPOCHS_MESSAGE))?;
    let raw_epochs = object
        .get("keyEpochs")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed_payload(NO_KEY_EPOCHS_MESSAGE))?;

    let mut key_epochs = Vec::with_capacity(raw_epochs.len());
    for raw in raw_epochs {
        let entry = raw
            .as_object()
            .ok_or_else(|| malformed_payload(EPOCH_NOT_OBJECT_MESSAGE))?;
        let read_str = |field: &str| -> Result<String, FscpDeviceRecoveryOpenError> {
            entry
                .get(field)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| malformed_payload(INCOMPLETE_EPOCH_MESSAGE))
        };
        key_epochs.push(FscpDeviceRecoveryEpoch {
            key_epoch_id: read_str("keyEpochId")?,
            root_key_base64_url: read_str("rootKeyBase64Url")?,
            epoch_account_identity_private_key_base64_url: read_str(
                "epochAccountIdentityPrivateKeyBase64Url",
            )?,
            epoch_account_identity_public_key_base64_url: read_str(
                "epochAccountIdentityPublicKeyBase64Url",
            )?,
            conversation_key_backups: entry
                .get("conversationKeyBackups")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        });
    }

    Ok(FscpDeviceRecoveryPayload { key_epochs })
}
