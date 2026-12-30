//! FCS-2 DM envelope structure and validation (`fscp_v2.md` §5.2, §6, §7.8, §8, §18).
//!
//! I/O-free and registry-free: this module parses the `fscp2:` container,
//! enforces the strict canonical shape, the byte limits and the recipient-set
//! policy against a caller-provided active-device snapshot. It never decrypts
//! and never touches a database; the server-side §7 sequence and registry
//! binding live in `flora-messaging`.
//!
//! Signature verification is split out ([`verify_envelope_signature_v2`],
//! [`verify_envelope_sender_v2`]) so callers can enforce the §6.4 order:
//! bundle/account binding first, then both envelope signatures, then unwrap.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};
use uuid::Uuid;

use super::aad::{
    MessageBodyAadInputV2, RecipientKeyEnvelopeAadInputV2, envelope_signature_preimage_v2,
    message_body_aad_v2, recipient_key_envelope_aad_v2,
};
use super::bundle::{VerifiedDeviceBundleV2, verify_active_device_bundle_v2};
use super::canonical::canonical_json_v2_bytes;
use super::hybrid_signature::verify_hybrid_signature_v2;
use super::ids::{
    conversation_uuid_dm_v2, decode_base64url_strict_v2, device_key_id_v2, encode_base64url_v2,
};

/// `fscp2:` wire prefix (`fscp_v2.md` §6).
pub const FSCP_V2_WIRE_PREFIX: &str = "fscp2:";
/// The only FCS-2 crypto suite id.
pub const FSCP_V2_CRYPTO_SUITE: &str = "FCS-2";
/// Envelope AEAD name.
pub const FSCP_V2_AEAD_NAME: &str = "xchacha20-poly1305";

/// Maximum wire characters (§7, §18).
pub const FSCP_V2_MAX_WIRE_CHARS: usize = 300_000;
/// Maximum decoded inner JSON bytes (§7, §18).
pub const FSCP_V2_MAX_INNER_BYTES: usize = 220_000;
/// Maximum recipients in one envelope (§7.8, §18).
pub const FSCP_V2_MAX_RECIPIENTS: usize = 32;
/// Maximum active devices per `(userUuid, keyEpochId)` (§7.8, §18).
pub const FSCP_V2_MAX_ACTIVE_DEVICES_PER_EPOCH: usize = 16;
/// Minimum body ciphertext bytes (Poly1305 tag only).
pub const FSCP_V2_MIN_BODY_CIPHER_BYTES: usize = 16;
/// Maximum body ciphertext bytes (§7.11, §18).
pub const FSCP_V2_MAX_BODY_CIPHER_BYTES: usize = 65_536;
/// Maximum canonical JSON bytes of one recipient entry (§7 limits table).
pub const FSCP_V2_MAX_RECIPIENT_ENTRY_BYTES: usize = 24 * 1024;
/// AEAD nonce length.
pub const FSCP_V2_AEAD_NONCE_BYTES: usize = 24;
/// Wrapped body key length: 32-byte key + 16-byte tag.
pub const FSCP_V2_WRAPPED_BODY_KEY_BYTES: usize = 48;
/// `sessionId` length.
pub const FSCP_V2_SESSION_ID_BYTES: usize = 32;
/// Ratchet DH public key length.
pub const FSCP_V2_DH_PUBLIC_BYTES: usize = 32;
/// ML-KEM-768 ciphertext length.
pub const FSCP_V2_ML_KEM_768_CIPHERTEXT_BYTES: usize = 1088;
/// Ed25519 public key length.
pub const FSCP_V2_ED25519_PUBLIC_KEY_BYTES: usize = 32;
/// Ed25519 signature length.
pub const FSCP_V2_ED25519_SIGNATURE_BYTES: usize = 64;
/// ML-DSA-65 public key length.
pub const FSCP_V2_ML_DSA_65_PUBLIC_KEY_BYTES: usize = 1952;
/// ML-DSA-65 signature length.
pub const FSCP_V2_ML_DSA_65_SIGNATURE_BYTES: usize = 3309;
/// Frank tag length.
pub const FSCP_V2_FRANK_TAG_BYTES: usize = 32;
/// Maximum `pn`/`n` value: `2^31 - 1` (§7.9).
pub const FSCP_V2_MAX_COUNTER: u64 = (1 << 31) - 1;
/// `createdAt` length in bytes: `YYYY-MM-DDTHH:MM:SS.sssZ`.
pub const FSCP_V2_CREATED_AT_BYTES: usize = 24;

const ENVELOPE_KEYS: &[&str] = &[
    "aead",
    "ciphertextBase64Url",
    "conversationUuid",
    "createdAt",
    "cryptoSuite",
    "frankTagBase64Url",
    "keyEpochId",
    "messageKeyId",
    "messageUuid",
    "recipients",
    "senderDeviceKeyBundle",
    "senderDeviceUuid",
    "senderSignature",
    "senderSigningPublicKey",
    "senderUserUuid",
    "version",
];
const RECIPIENT_KEYS: &[&str] = &[
    "deviceUuid",
    "handshake",
    "keyAead",
    "ratchetHeader",
    "recipientDeviceKeyId",
    "userUuid",
    "wrappedBodyKeyBase64Url",
];
const RATCHET_HEADER_KEYS: &[&str] = &["dhPublicBase64Url", "n", "pn", "sessionIdBase64Url"];
const HANDSHAKE_KEYS: &[&str] = &[
    "ephemeralPublicKeyBase64Url",
    "kemCiphertextBase64Url",
    "recipientDeviceKeyId",
    "recipientOneTimePreKeyId",
    "recipientSignedPreKeyId",
    "sessionIdBase64Url",
    "version",
];
const AEAD_KEYS: &[&str] = &["name", "nonceBase64Url"];
const SIGNATURE_KEYS: &[&str] = &["ed25519Base64Url", "mlDsa65Base64Url"];
const BUNDLE_KEYS: &[&str] = &[
    "accountIdentity",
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
const ACCOUNT_IDENTITY_KEYS: &[&str] = &[
    "ed25519PublicKeyBase64Url",
    "mlDsa65PublicKeyBase64Url",
    "signature",
];
const PREVIEW_KEY_KEYS: &[&str] = &["dhPublicKeyBase64Url", "keyId", "mlKemPublicKeyBase64Url"];

/// Structural/limit failure of an FCS-2 envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EnvelopeErrorV2 {
    /// Structural violation (`400 messaging.e2e.wire.malformed_envelope`).
    Malformed(&'static str),
    /// Incomplete/stale recipient set (`409 messaging.e2e.wire.recipients_incomplete`).
    RecipientsIncomplete(&'static str),
    /// Recipient count or device cap (`recipients_limit_exceeded`).
    RecipientsLimitExceeded(&'static str),
    /// Inner JSON, wire or entry over budget (`envelope_too_large`).
    EnvelopeTooLarge(&'static str),
    /// The hybrid envelope signature did not verify (`envelope_rejected`).
    SignatureRejected(String),
    /// The envelope-copy device bundle did not verify (`envelope_rejected`).
    BundleRejected(String),
}

impl core::fmt::Display for EnvelopeErrorV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Malformed(detail) => write!(f, "envelope: malformed_envelope: {detail}"),
            Self::RecipientsIncomplete(detail) => {
                write!(f, "envelope: recipients_incomplete: {detail}")
            }
            Self::RecipientsLimitExceeded(detail) => {
                write!(f, "envelope: recipients_limit_exceeded: {detail}")
            }
            Self::EnvelopeTooLarge(detail) => {
                write!(f, "envelope: envelope_too_large: {detail}")
            }
            Self::SignatureRejected(detail) | Self::BundleRejected(detail) => {
                write!(f, "envelope: envelope_rejected: {detail}")
            }
        }
    }
}

impl std::error::Error for EnvelopeErrorV2 {}

impl EnvelopeErrorV2 {
    /// Stable spec-facing code (`messaging.e2e.wire.*` without the prefix).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Malformed(_) => "malformed_envelope",
            Self::RecipientsIncomplete(_) => "recipients_incomplete",
            Self::RecipientsLimitExceeded(_) => "recipients_limit_exceeded",
            Self::EnvelopeTooLarge(_) => "envelope_too_large",
            Self::SignatureRejected(_) | Self::BundleRejected(_) => "envelope_rejected",
        }
    }
}

/// `ratchetHeader` of one recipient entry (§5.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RatchetHeaderV2 {
    /// `sessionIdBase64Url` — 32 bytes, same as `handshake.sessionIdBase64Url`.
    pub session_id_base64_url: String,
    /// `dhPublicBase64Url` — 32 bytes.
    pub dh_public_base64_url: String,
    /// Messages in the previous sending chain.
    pub pn: u32,
    /// Message number in the current sending chain.
    pub n: u32,
}

/// `handshake` of one recipient entry (§6.1); `None` after the session ack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandshakeV2 {
    /// Handshake sub-schema version; `2` in FCS-2.
    pub version: u64,
    /// `sessionIdBase64Url`.
    pub session_id_base64_url: String,
    /// Must equal the recipient entry `recipientDeviceKeyId`.
    pub recipient_device_key_id: Uuid,
    /// Recipient signed pre-key used by the PQXDH transcript.
    pub recipient_signed_pre_key_id: Uuid,
    /// Recipient one-time pre-key, or `None` for the signed-pre-key fallback.
    pub recipient_one_time_pre_key_id: Option<Uuid>,
    /// Ephemeral X25519 public key of the initiator.
    pub ephemeral_public_key_base64_url: String,
    /// ML-KEM-768 ciphertext (1088 bytes).
    pub kem_ciphertext_base64_url: String,
}

/// One validated `recipients[]` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipientV2 {
    /// `userUuid`.
    pub user_uuid: Uuid,
    /// `deviceUuid`.
    pub device_uuid: Uuid,
    /// `recipientDeviceKeyId` (`deviceKeyId` of the recipient device).
    pub recipient_device_key_id: Uuid,
    /// Ratchet header carrying `sessionId`, `dhPublic`, `pn`, `n`.
    pub ratchet_header: RatchetHeaderV2,
    /// Handshake block or `None`.
    pub handshake: Option<HandshakeV2>,
    /// `keyAead.name`.
    pub key_aead_name: String,
    /// `keyAead.nonceBase64Url` — 24 bytes.
    pub key_aead_nonce_base64_url: String,
    /// `wrappedBodyKeyBase64Url` — 48 bytes.
    pub wrapped_body_key_base64_url: String,
    /// Canonical JSON bytes of this entry.
    pub canonical_bytes: usize,
}

/// Validated `senderSigningPublicKey`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SenderSigningPublicKeyV2 {
    /// Ed25519 device signing public key.
    pub ed25519_public_key: [u8; FSCP_V2_ED25519_PUBLIC_KEY_BYTES],
    /// ML-DSA-65 device signing public key (1952 bytes).
    pub ml_dsa_65_public_key: Vec<u8>,
}

/// Validated `senderSignature`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SenderSignatureV2 {
    /// Ed25519 signature.
    pub ed25519_signature: [u8; FSCP_V2_ED25519_SIGNATURE_BYTES],
    /// ML-DSA-65 signature (3309 bytes).
    pub ml_dsa_65_signature: Vec<u8>,
}

/// Validated `MessageEnvelopeV2` (§6.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageEnvelopeV2 {
    /// `version` — always 2.
    pub version: u64,
    /// `cryptoSuite` — always `FCS-2`.
    pub crypto_suite: String,
    /// `messageUuid` (UUIDv7).
    pub message_uuid: Uuid,
    /// `conversationUuid` (UUIDv5 DM derivation).
    pub conversation_uuid: Uuid,
    /// `keyEpochId` — the sender's current primary epoch.
    pub key_epoch_id: Uuid,
    /// `senderUserUuid`.
    pub sender_user_uuid: Uuid,
    /// `senderDeviceUuid`.
    pub sender_device_uuid: Uuid,
    /// `messageKeyId` (UUIDv7).
    pub message_key_id: Uuid,
    /// `createdAt` copied verbatim.
    pub created_at: String,
    /// `createdAt` as Unix milliseconds.
    pub created_at_unix_millis: i64,
    /// Validated recipient entries in wire order.
    pub recipients: Vec<RecipientV2>,
    /// Envelope-copy `senderDeviceKeyBundle` (no one-time pre-keys), or `None`.
    pub sender_device_key_bundle: Option<Value>,
    /// `ciphertextBase64Url`.
    pub ciphertext_base64_url: String,
    /// Decoded body ciphertext length.
    pub body_ciphertext_bytes: usize,
    /// Body `aead.nonceBase64Url`.
    pub body_aead_nonce_base64_url: String,
    /// `senderSigningPublicKey`.
    pub sender_signing_public_key: SenderSigningPublicKeyV2,
    /// `senderSignature`.
    pub sender_signature: SenderSignatureV2,
    /// `frankTagBase64Url` or `None`.
    pub frank_tag_base64_url: Option<String>,
    /// `domain + " | " + canonicalJson(envelope without senderSignature)`.
    pub signature_preimage: Vec<u8>,
    /// Decoded inner JSON bytes (set by [`parse_fscp2_wire_v2`]).
    pub inner_json_bytes: usize,
    /// Wire characters (set by [`parse_fscp2_wire_v2`]).
    pub wire_chars: usize,
}

impl MessageEnvelopeV2 {
    /// Decode and validate a `fscp2:` wire string.
    ///
    /// # Errors
    ///
    /// [`EnvelopeErrorV2`] on any structural, limit or canonical violation.
    pub fn from_wire(wire: &str) -> Result<Self, EnvelopeErrorV2> {
        parse_fscp2_wire_v2(wire)
    }
}

/// Active-device identity of one recipient candidate (§7.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceKeyRefV2 {
    /// Owning user.
    pub user_uuid: Uuid,
    /// Device id.
    pub device_uuid: Uuid,
    /// `deviceKeyId` derived for the device's own epoch.
    pub device_key_id: Uuid,
}

/// Caller-provided active-device snapshot used for the §7.8 recipient rules.
///
/// `sender_devices` holds the sender's active devices **in the envelope epoch**
/// (including the sending device); `receiver_devices` holds the receiver's
/// active devices in the receiver's current primary epoch, with the matching
/// `deviceKeyId`. `sender_other_epoch_devices` lists active sender devices
/// outside the envelope epoch: a non-empty list must reject the send
/// (`recipients_incomplete`, §3.7/§7.8).
#[derive(Debug, Clone, Copy)]
pub struct EnvelopeRecipientPolicyV2<'a> {
    /// Envelope `senderUserUuid`.
    pub sender_user_uuid: Uuid,
    /// Sending `senderDeviceUuid`.
    pub sender_device_uuid: Uuid,
    /// Receiver user of the DM.
    pub receiver_user_uuid: Uuid,
    /// Active devices of the sender in the envelope epoch.
    pub sender_devices: &'a [DeviceKeyRefV2],
    /// Active devices of the receiver in their current primary epoch.
    pub receiver_devices: &'a [DeviceKeyRefV2],
    /// Active sender devices in a different epoch (must be empty).
    pub sender_other_epoch_devices: &'a [DeviceKeyRefV2],
}

/// Summary returned by [`verify_envelope_sender_v2`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedEnvelopeSenderV2 {
    /// `None` when the envelope carries no handshake and therefore no bundle.
    pub bundle: Option<VerifiedDeviceBundleV2>,
}

/// Parse and validate the `fscp2:` container (§6, §7.1–§7.4).
///
/// # Errors
///
/// [`EnvelopeErrorV2::EnvelopeTooLarge`] for the wire/inner limits,
/// [`EnvelopeErrorV2::Malformed`] for the prefix, base64url, UTF-8, duplicate
/// keys, non-canonical numbers and every structural field.
pub fn parse_fscp2_wire_v2(wire: &str) -> Result<MessageEnvelopeV2, EnvelopeErrorV2> {
    let wire_chars = wire.chars().count();
    if wire_chars > FSCP_V2_MAX_WIRE_CHARS {
        return Err(EnvelopeErrorV2::EnvelopeTooLarge(
            "wire exceeds 300000 chars",
        ));
    }
    let payload = wire
        .strip_prefix(FSCP_V2_WIRE_PREFIX)
        .ok_or(EnvelopeErrorV2::Malformed("wire must start with fscp2:"))?;
    let inner = decode_base64url_strict_v2(payload)
        .map_err(|_| EnvelopeErrorV2::Malformed("wire payload is not unpadded base64url"))?;
    if inner.len() > FSCP_V2_MAX_INNER_BYTES {
        return Err(EnvelopeErrorV2::EnvelopeTooLarge(
            "inner JSON exceeds 220000 bytes",
        ));
    }
    let text = std::str::from_utf8(&inner)
        .map_err(|_| EnvelopeErrorV2::Malformed("inner JSON is not UTF-8"))?;
    check_strict_json_text(text)?;
    let value: Value = serde_json::from_str(text)
        .map_err(|_| EnvelopeErrorV2::Malformed("inner JSON is malformed"))?;
    if !value.is_object() {
        return Err(EnvelopeErrorV2::Malformed(
            "inner JSON root must be an object",
        ));
    }
    let mut envelope = validate_message_envelope_v2(&value)?;
    envelope.inner_json_bytes = inner.len();
    envelope.wire_chars = wire_chars;
    Ok(envelope)
}

/// Validate a JSON `MessageEnvelopeV2` value (§6.1, §8).
///
/// # Errors
///
/// [`EnvelopeErrorV2`] on any structural or limit violation.
pub fn validate_message_envelope_v2(value: &Value) -> Result<MessageEnvelopeV2, EnvelopeErrorV2> {
    let root = object(value, "envelope")?;
    require_exact_keys(root, ENVELOPE_KEYS, "envelope")?;

    let version = integer(root, "version")?;
    if version != 2 {
        return Err(EnvelopeErrorV2::Malformed("version must be 2"));
    }
    let crypto_suite = string_field(root, "cryptoSuite")?;
    if crypto_suite != FSCP_V2_CRYPTO_SUITE {
        return Err(EnvelopeErrorV2::Malformed("cryptoSuite must be FCS-2"));
    }

    let message_uuid = uuid_field(root, "messageUuid", 7)?;
    let message_key_id = uuid_field(root, "messageKeyId", 7)?;
    let conversation_uuid = uuid_field(root, "conversationUuid", 5)?;
    let key_epoch_id = uuid_field(root, "keyEpochId", 4)?;
    // Account and device ids come from the platform identity domain, which issues time-ordered
    // UUIDv7. §8 pins v4 for protocol-minted ids; these are accepted in any canonical version.
    let sender_user_uuid = uuid_field_any(root, "senderUserUuid")?;
    let sender_device_uuid = uuid_field_any(root, "senderDeviceUuid")?;
    let created_at = string_field(root, "createdAt")?.to_string();
    let created_at_unix_millis = parse_created_at_v2(&created_at)?;

    let recipients_value = root
        .get("recipients")
        .and_then(Value::as_array)
        .ok_or(EnvelopeErrorV2::Malformed("recipients must be an array"))?;
    if recipients_value.is_empty() {
        return Err(EnvelopeErrorV2::Malformed("recipients must not be empty"));
    }
    if recipients_value.len() > FSCP_V2_MAX_RECIPIENTS {
        return Err(EnvelopeErrorV2::RecipientsLimitExceeded(
            "recipients exceed 32 entries",
        ));
    }
    let mut recipients = Vec::with_capacity(recipients_value.len());
    for entry in recipients_value {
        recipients.push(parse_recipient(entry)?);
    }

    let body_ciphertext = string_field(root, "ciphertextBase64Url")?;
    let body_ciphertext_bytes = decode_base64url_strict_v2(body_ciphertext)
        .map_err(|_| EnvelopeErrorV2::Malformed("ciphertextBase64Url is not base64url"))?;
    if body_ciphertext_bytes.len() > FSCP_V2_MAX_BODY_CIPHER_BYTES {
        return Err(EnvelopeErrorV2::EnvelopeTooLarge(
            "body ciphertext exceeds 64 KiB",
        ));
    }
    if body_ciphertext_bytes.len() < FSCP_V2_MIN_BODY_CIPHER_BYTES {
        return Err(EnvelopeErrorV2::Malformed(
            "body ciphertext must be at least 16 bytes",
        ));
    }

    let aead = root
        .get("aead")
        .ok_or(EnvelopeErrorV2::Malformed("missing aead"))?;
    let aead = object(aead, "aead")?;
    require_exact_keys(aead, AEAD_KEYS, "aead")?;
    if string_field(aead, "name")? != FSCP_V2_AEAD_NAME {
        return Err(EnvelopeErrorV2::Malformed(
            "aead.name must be xchacha20-poly1305",
        ));
    }
    let body_aead_nonce_base64_url =
        fixed_base64url_string::<FSCP_V2_AEAD_NONCE_BYTES>(aead, "nonceBase64Url")?;

    let sender_signing_public_key = parse_sender_signing_public_key(root)?;
    let sender_signature = parse_sender_signature(root)?;

    let frank_tag_base64_url = match root.get("frankTagBase64Url") {
        Some(Value::Null) => None,
        Some(Value::String(raw)) => {
            let decoded = decode_base64url_strict_v2(raw)
                .map_err(|_| EnvelopeErrorV2::Malformed("frankTagBase64Url is not base64url"))?;
            if decoded.len() != FSCP_V2_FRANK_TAG_BYTES {
                return Err(EnvelopeErrorV2::Malformed(
                    "frankTagBase64Url must be 32 bytes",
                ));
            }
            Some(raw.clone())
        }
        _ => {
            return Err(EnvelopeErrorV2::Malformed(
                "frankTagBase64Url must be null or base64url",
            ));
        }
    };

    let any_handshake = recipients
        .iter()
        .any(|recipient| recipient.handshake.is_some());
    let bundle = root
        .get("senderDeviceKeyBundle")
        .ok_or(EnvelopeErrorV2::Malformed("missing senderDeviceKeyBundle"))?;
    let sender_device_key_bundle = match (bundle, any_handshake) {
        (Value::Null, false) => None,
        (Value::Null, true) => {
            return Err(EnvelopeErrorV2::Malformed(
                "a handshake requires senderDeviceKeyBundle",
            ));
        }
        (Value::Object(_), false) => {
            return Err(EnvelopeErrorV2::Malformed(
                "senderDeviceKeyBundle must be null when every handshake is null",
            ));
        }
        (Value::Object(_), true) => {
            check_bundle_envelope_copy(
                bundle,
                sender_user_uuid,
                sender_device_uuid,
                key_epoch_id,
                &sender_signing_public_key,
            )?;
            Some(bundle.clone())
        }
        _ => {
            return Err(EnvelopeErrorV2::Malformed(
                "senderDeviceKeyBundle must be an object or null",
            ));
        }
    };

    let mut without_signature = value.clone();
    if let Some(map) = without_signature.as_object_mut() {
        map.remove("senderSignature");
    } else {
        return Err(EnvelopeErrorV2::Malformed("envelope must be an object"));
    }
    let canonical = canonical_json_v2_bytes(&without_signature)
        .map_err(|_| EnvelopeErrorV2::Malformed("envelope has no canonical JSON form"))?;
    let signature_preimage = envelope_signature_preimage_v2(&canonical);

    Ok(MessageEnvelopeV2 {
        version,
        crypto_suite: crypto_suite.to_string(),
        message_uuid,
        conversation_uuid,
        key_epoch_id,
        sender_user_uuid,
        sender_device_uuid,
        message_key_id,
        created_at,
        created_at_unix_millis,
        recipients,
        sender_device_key_bundle,
        ciphertext_base64_url: body_ciphertext.to_string(),
        body_ciphertext_bytes: body_ciphertext_bytes.len(),
        body_aead_nonce_base64_url,
        sender_signing_public_key,
        sender_signature,
        frank_tag_base64_url,
        signature_preimage,
        inner_json_bytes: 0,
        wire_chars: 0,
    })
}

/// Canonicalize an envelope value and prefix it with `fscp2:`.
///
/// # Errors
///
/// [`EnvelopeErrorV2::EnvelopeTooLarge`] when the canonical inner JSON or the
/// wire string exceeds the §18 limits;
/// [`EnvelopeErrorV2::Malformed`] when the value has no canonical JSON form.
pub fn encode_fscp2_wire_v2(value: &Value) -> Result<String, EnvelopeErrorV2> {
    let canonical = canonical_json_v2_bytes(value)
        .map_err(|_| EnvelopeErrorV2::Malformed("envelope has no canonical JSON form"))?;
    if canonical.len() > FSCP_V2_MAX_INNER_BYTES {
        return Err(EnvelopeErrorV2::EnvelopeTooLarge(
            "inner JSON exceeds 220000 bytes",
        ));
    }
    let wire = format!("{FSCP_V2_WIRE_PREFIX}{}", encode_base64url_v2(&canonical));
    if wire.chars().count() > FSCP_V2_MAX_WIRE_CHARS {
        return Err(EnvelopeErrorV2::EnvelopeTooLarge(
            "wire exceeds 300000 chars",
        ));
    }
    Ok(wire)
}

/// Verify both halves of `senderSignature` over the stored preimage (§6.4).
///
/// # Errors
///
/// [`EnvelopeErrorV2::SignatureRejected`] when either half fails.
pub fn verify_envelope_signature_v2(envelope: &MessageEnvelopeV2) -> Result<(), EnvelopeErrorV2> {
    verify_hybrid_signature_v2(
        &envelope.sender_signing_public_key.ed25519_public_key,
        &envelope.sender_signing_public_key.ml_dsa_65_public_key,
        &envelope.signature_preimage,
        &envelope.sender_signature.ed25519_signature,
        &envelope.sender_signature.ml_dsa_65_signature,
    )
    .map_err(EnvelopeErrorV2::SignatureRejected)
}

/// §6.4 verify order: bundle/account binding first, then both signatures.
///
/// # Errors
///
/// [`EnvelopeErrorV2::BundleRejected`] when the envelope-copy bundle fails the
/// hybrid/account checks; [`EnvelopeErrorV2::Malformed`] when the bundle does
/// not describe the envelope sender; [`EnvelopeErrorV2::SignatureRejected`]
/// when either envelope signature fails.
pub fn verify_envelope_sender_v2(
    envelope: &MessageEnvelopeV2,
) -> Result<VerifiedEnvelopeSenderV2, EnvelopeErrorV2> {
    let bundle = match &envelope.sender_device_key_bundle {
        Some(bundle) => {
            let verified =
                verify_active_device_bundle_v2(bundle).map_err(EnvelopeErrorV2::BundleRejected)?;
            if verified.user_uuid != envelope.sender_user_uuid
                || verified.device_uuid != envelope.sender_device_uuid
                || verified.key_epoch_id != envelope.key_epoch_id
            {
                return Err(EnvelopeErrorV2::Malformed(
                    "senderDeviceKeyBundle identity differs from the envelope",
                ));
            }
            Some(verified)
        }
        None => None,
    };
    verify_envelope_signature_v2(envelope)?;
    Ok(VerifiedEnvelopeSenderV2 { bundle })
}

/// Enforce the §7.8/§7.8a recipient rules against an active-device snapshot.
///
/// # Errors
///
/// [`EnvelopeErrorV2::Malformed`] for empty/duplicate/foreign/unsorted entries,
/// [`EnvelopeErrorV2::RecipientsIncomplete`] for a stale or incomplete set,
/// [`EnvelopeErrorV2::RecipientsLimitExceeded`] for the device/recipient caps.
pub fn check_envelope_recipients_v2(
    policy: &EnvelopeRecipientPolicyV2<'_>,
    recipients: &[DeviceKeyRefV2],
) -> Result<(), EnvelopeErrorV2> {
    let sender_devices = device_map(policy.sender_devices)?;
    let receiver_devices = device_map(policy.receiver_devices)?;
    let other_epoch = device_map(policy.sender_other_epoch_devices)?;
    if sender_devices
        .keys()
        .any(|(user, _)| *user != policy.sender_user_uuid)
    {
        return Err(EnvelopeErrorV2::Malformed(
            "sender device belongs to another user",
        ));
    }
    if receiver_devices
        .keys()
        .any(|(user, _)| *user != policy.receiver_user_uuid)
    {
        return Err(EnvelopeErrorV2::Malformed(
            "receiver device belongs to another user",
        ));
    }

    if recipients.is_empty() {
        return Err(EnvelopeErrorV2::Malformed("recipients must not be empty"));
    }
    if recipients.len() > FSCP_V2_MAX_RECIPIENTS {
        return Err(EnvelopeErrorV2::RecipientsLimitExceeded(
            "recipients exceed 32 entries",
        ));
    }

    let mut seen: BTreeSet<(Uuid, Uuid)> = BTreeSet::new();
    let mut order: Vec<(Uuid, Uuid)> = Vec::with_capacity(recipients.len());
    for recipient in recipients {
        if recipient.user_uuid != policy.sender_user_uuid
            && recipient.user_uuid != policy.receiver_user_uuid
        {
            return Err(EnvelopeErrorV2::Malformed(
                "recipient userUuid is not a participant",
            ));
        }
        let key = (recipient.user_uuid, recipient.device_uuid);
        if !seen.insert(key) {
            return Err(EnvelopeErrorV2::Malformed(
                "duplicate (userUuid, deviceUuid)",
            ));
        }
        order.push(key);
    }
    let mut sorted = order.clone();
    sorted.sort_unstable();
    if order != sorted {
        return Err(EnvelopeErrorV2::Malformed("recipients are not sorted"));
    }

    let sending_key = (policy.sender_user_uuid, policy.sender_device_uuid);
    if !sender_devices.contains_key(&sending_key) {
        return Err(EnvelopeErrorV2::RecipientsIncomplete(
            "sending device is not active in the envelope epoch",
        ));
    }
    if sender_devices.len() > FSCP_V2_MAX_ACTIVE_DEVICES_PER_EPOCH {
        return Err(EnvelopeErrorV2::RecipientsLimitExceeded(
            "sender has more than 16 active devices",
        ));
    }
    if receiver_devices.len() > FSCP_V2_MAX_ACTIVE_DEVICES_PER_EPOCH {
        return Err(EnvelopeErrorV2::RecipientsLimitExceeded(
            "receiver has more than 16 active devices",
        ));
    }
    if (sender_devices.len() - 1) + receiver_devices.len() > FSCP_V2_MAX_RECIPIENTS {
        return Err(EnvelopeErrorV2::RecipientsLimitExceeded(
            "self-copy budget exceeds 32 recipients",
        ));
    }
    if !other_epoch.is_empty() {
        return Err(EnvelopeErrorV2::RecipientsIncomplete(
            "sender keeps an active device in another epoch",
        ));
    }

    for recipient in recipients {
        let key = (recipient.user_uuid, recipient.device_uuid);
        let expected = if recipient.user_uuid == policy.receiver_user_uuid {
            receiver_devices.get(&key)
        } else {
            sender_devices.get(&key)
        };
        match expected {
            Some(device_key_id) if *device_key_id == recipient.device_key_id => {}
            _ => {
                return Err(EnvelopeErrorV2::RecipientsIncomplete(
                    "recipient device is not active for its epoch",
                ));
            }
        }
    }

    let included_sender: BTreeSet<(Uuid, Uuid)> = seen
        .iter()
        .copied()
        .filter(|(user, _)| *user == policy.sender_user_uuid)
        .collect();
    let included_receiver: BTreeSet<(Uuid, Uuid)> = seen
        .iter()
        .copied()
        .filter(|(user, _)| *user == policy.receiver_user_uuid)
        .collect();
    let all_sender: BTreeSet<(Uuid, Uuid)> = sender_devices.keys().copied().collect();
    let all_receiver: BTreeSet<(Uuid, Uuid)> = receiver_devices.keys().copied().collect();

    if policy.sender_user_uuid != policy.receiver_user_uuid && included_receiver.is_empty() {
        return Err(EnvelopeErrorV2::Malformed(
            "receiver user is missing from recipients",
        ));
    }

    if policy.sender_user_uuid == policy.receiver_user_uuid {
        if included_sender != all_sender || included_receiver != all_receiver {
            return Err(EnvelopeErrorV2::RecipientsIncomplete(
                "self-DM recipient set is incomplete",
            ));
        }
        return Ok(());
    }

    if included_receiver != all_receiver {
        return Err(EnvelopeErrorV2::RecipientsIncomplete(
            "receiver recipient set is incomplete",
        ));
    }
    let mut other_sender = all_sender.clone();
    other_sender.remove(&sending_key);
    if !other_sender.is_subset(&included_sender) {
        return Err(EnvelopeErrorV2::RecipientsIncomplete(
            "self-copy set is incomplete",
        ));
    }
    if !included_sender.is_subset(&all_sender) {
        return Err(EnvelopeErrorV2::RecipientsIncomplete(
            "sender recipient is outside the envelope epoch",
        ));
    }
    Ok(())
}

/// Recipient references of a validated envelope, in wire order.
#[must_use]
pub fn envelope_recipient_refs_v2(envelope: &MessageEnvelopeV2) -> Vec<DeviceKeyRefV2> {
    envelope
        .recipients
        .iter()
        .map(|recipient| DeviceKeyRefV2 {
            user_uuid: recipient.user_uuid,
            device_uuid: recipient.device_uuid,
            device_key_id: recipient.recipient_device_key_id,
        })
        .collect()
}

/// `senderDeviceUuid` and the other active devices of the sender in the
/// envelope epoch (§6.3 self-copy rule); the sending device is excluded.
#[must_use]
pub fn self_copy_targets_v2<'a>(
    policy: &'a EnvelopeRecipientPolicyV2<'_>,
) -> Vec<&'a DeviceKeyRefV2> {
    policy
        .sender_devices
        .iter()
        .filter(|device| {
            !(device.user_uuid == policy.sender_user_uuid
                && device.device_uuid == policy.sender_device_uuid)
        })
        .collect()
}

/// Validate the DM conversation derivation and the recipient set (§7.6/§7.8).
///
/// # Errors
///
/// [`EnvelopeErrorV2::Malformed`] when the envelope sender/receiver disagree
/// with the policy or `conversationUuid` does not match
/// `UUIDv5(FLORA_NAMESPACE_DNS_SCOPE, "<min>|<max>|fscp-dm-v1")`.
pub fn validate_envelope_policy_v2(
    envelope: &MessageEnvelopeV2,
    policy: &EnvelopeRecipientPolicyV2<'_>,
) -> Result<(), EnvelopeErrorV2> {
    if envelope.sender_user_uuid != policy.sender_user_uuid
        || envelope.sender_device_uuid != policy.sender_device_uuid
    {
        return Err(EnvelopeErrorV2::Malformed(
            "envelope sender differs from the policy snapshot",
        ));
    }
    let expected = conversation_uuid_dm_v2(&policy.sender_user_uuid, &policy.receiver_user_uuid);
    if envelope.conversation_uuid != expected {
        return Err(EnvelopeErrorV2::Malformed("conversationUuid derivation"));
    }
    let sending_device_key = device_key_id_v2(
        &policy.sender_user_uuid,
        &policy.sender_device_uuid,
        &envelope.key_epoch_id,
    );
    let snapshot_sending_key = policy
        .sender_devices
        .iter()
        .find(|device| {
            device.user_uuid == policy.sender_user_uuid
                && device.device_uuid == policy.sender_device_uuid
        })
        .map(|device| device.device_key_id);
    if snapshot_sending_key != Some(sending_device_key) {
        return Err(EnvelopeErrorV2::Malformed(
            "envelope keyEpochId differs from the sender device snapshot",
        ));
    }
    check_envelope_recipients_v2(policy, &envelope_recipient_refs_v2(envelope))
}

/// Body AAD line of a validated envelope (§6.3).
#[must_use]
pub fn envelope_body_aad_v2(envelope: &MessageEnvelopeV2) -> String {
    message_body_aad_v2(&MessageBodyAadInputV2 {
        conversation_uuid: &envelope.conversation_uuid.to_string(),
        key_epoch_id: &envelope.key_epoch_id.to_string(),
        message_uuid: &envelope.message_uuid.to_string(),
        message_key_id: &envelope.message_key_id.to_string(),
        sender_user_uuid: &envelope.sender_user_uuid.to_string(),
        sender_device_uuid: &envelope.sender_device_uuid.to_string(),
        created_at: &envelope.created_at,
        frank_tag_base64_url: envelope.frank_tag_base64_url.as_deref(),
    })
}

/// Recipient key-wrap AAD line of one validated entry (§6.3).
#[must_use]
pub fn recipient_key_envelope_aad_for_v2(
    envelope: &MessageEnvelopeV2,
    recipient: &RecipientV2,
) -> String {
    recipient_key_envelope_aad_v2(&RecipientKeyEnvelopeAadInputV2 {
        conversation_uuid: &envelope.conversation_uuid.to_string(),
        key_epoch_id: &envelope.key_epoch_id.to_string(),
        message_uuid: &envelope.message_uuid.to_string(),
        message_key_id: &envelope.message_key_id.to_string(),
        sender_user_uuid: &envelope.sender_user_uuid.to_string(),
        sender_device_uuid: &envelope.sender_device_uuid.to_string(),
        recipient_user_uuid: &recipient.user_uuid.to_string(),
        recipient_device_uuid: &recipient.device_uuid.to_string(),
        recipient_device_key_id: &recipient.recipient_device_key_id.to_string(),
        session_id_base64_url: &recipient.ratchet_header.session_id_base64_url,
        dh_public_base64_url: &recipient.ratchet_header.dh_public_base64_url,
        pn: recipient.ratchet_header.pn,
        n: recipient.ratchet_header.n,
        frank_tag_base64_url: envelope.frank_tag_base64_url.as_deref(),
    })
}

/// Parse the exact §8 `createdAt` form and return Unix milliseconds.
///
/// # Errors
///
/// [`EnvelopeErrorV2::Malformed`] for any other date form.
pub fn parse_created_at_v2(value: &str) -> Result<i64, EnvelopeErrorV2> {
    let bytes = value.as_bytes();
    if bytes.len() != FSCP_V2_CREATED_AT_BYTES
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || bytes[19] != b'.'
        || bytes[23] != b'Z'
    {
        return Err(EnvelopeErrorV2::Malformed(
            "createdAt must be YYYY-MM-DDTHH:MM:SS.sssZ",
        ));
    }
    let digits = |start: usize, len: usize| -> Option<u32> {
        let slice = &bytes[start..start + len];
        if !slice.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let mut out = 0_u32;
        for byte in slice {
            out = out * 10 + u32::from(byte - b'0');
        }
        Some(out)
    };
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second), Some(millis)) = (
        digits(0, 4),
        digits(5, 2),
        digits(8, 2),
        digits(11, 2),
        digits(14, 2),
        digits(17, 2),
        digits(20, 3),
    ) else {
        return Err(EnvelopeErrorV2::Malformed(
            "createdAt must be YYYY-MM-DDTHH:MM:SS.sssZ",
        ));
    };
    let month = time::Month::try_from(u8::try_from(month).unwrap_or(0))
        .map_err(|_| EnvelopeErrorV2::Malformed("createdAt month"))?;
    let year = i32::try_from(year).map_err(|_| EnvelopeErrorV2::Malformed("createdAt year"))?;
    let date = time::Date::from_calendar_date(year, month, u8::try_from(day).unwrap_or(0))
        .map_err(|_| EnvelopeErrorV2::Malformed("createdAt date"))?;
    let time = time::Time::from_hms_milli(
        u8::try_from(hour).unwrap_or(0),
        u8::try_from(minute).unwrap_or(0),
        u8::try_from(second).unwrap_or(0),
        u16::try_from(millis).unwrap_or(0),
    )
    .map_err(|_| EnvelopeErrorV2::Malformed("createdAt time"))?;
    let datetime = date
        .with_time(time)
        .assume_utc()
        .unix_timestamp()
        .checked_mul(1000)
        .and_then(|seconds| seconds.checked_add(i64::from(millis)))
        .ok_or(EnvelopeErrorV2::Malformed("createdAt overflow"))?;
    Ok(datetime)
}

fn parse_sender_signing_public_key(
    root: &Map<String, Value>,
) -> Result<SenderSigningPublicKeyV2, EnvelopeErrorV2> {
    let value = root
        .get("senderSigningPublicKey")
        .ok_or(EnvelopeErrorV2::Malformed("missing senderSigningPublicKey"))?;
    let object = object(value, "senderSigningPublicKey")?;
    require_exact_keys(object, SIGNATURE_KEYS, "senderSigningPublicKey")?;
    let signing_public_key = SenderSigningPublicKeyV2 {
        ed25519_public_key: fixed_base64url::<FSCP_V2_ED25519_PUBLIC_KEY_BYTES>(
            object,
            "ed25519Base64Url",
        )?,
        ml_dsa_65_public_key: vec_base64url(object, "mlDsa65Base64Url")?,
    };
    if signing_public_key.ml_dsa_65_public_key.len() != FSCP_V2_ML_DSA_65_PUBLIC_KEY_BYTES {
        return Err(EnvelopeErrorV2::Malformed(
            "senderSigningPublicKey.mlDsa65Base64Url must be 1952 bytes",
        ));
    }
    Ok(signing_public_key)
}

fn parse_sender_signature(root: &Map<String, Value>) -> Result<SenderSignatureV2, EnvelopeErrorV2> {
    let value = root
        .get("senderSignature")
        .ok_or(EnvelopeErrorV2::Malformed("missing senderSignature"))?;
    let object = object(value, "senderSignature")?;
    require_exact_keys(object, SIGNATURE_KEYS, "senderSignature")?;
    let ml_dsa_65_signature = vec_base64url(object, "mlDsa65Base64Url")?;
    if ml_dsa_65_signature.len() != FSCP_V2_ML_DSA_65_SIGNATURE_BYTES {
        return Err(EnvelopeErrorV2::Malformed(
            "senderSignature.mlDsa65Base64Url must be 3309 bytes",
        ));
    }
    Ok(SenderSignatureV2 {
        ed25519_signature: fixed_base64url::<FSCP_V2_ED25519_SIGNATURE_BYTES>(
            object,
            "ed25519Base64Url",
        )?,
        ml_dsa_65_signature,
    })
}

fn parse_recipient(value: &Value) -> Result<RecipientV2, EnvelopeErrorV2> {
    let entry = object(value, "recipient")?;
    require_exact_keys(entry, RECIPIENT_KEYS, "recipient")?;
    let user_uuid = uuid_field_any(entry, "userUuid")?;
    let device_uuid = uuid_field_any(entry, "deviceUuid")?;
    let recipient_device_key_id = uuid_field(entry, "recipientDeviceKeyId", 5)?;

    let header_value = entry
        .get("ratchetHeader")
        .ok_or(EnvelopeErrorV2::Malformed("missing ratchetHeader"))?;
    let header = object(header_value, "ratchetHeader")?;
    require_exact_keys(header, RATCHET_HEADER_KEYS, "ratchetHeader")?;
    let session_id_base64_url =
        fixed_base64url_string::<FSCP_V2_SESSION_ID_BYTES>(header, "sessionIdBase64Url")?;
    let dh_public_base64_url =
        fixed_base64url_string::<FSCP_V2_DH_PUBLIC_BYTES>(header, "dhPublicBase64Url")?;
    let pn = counter(header, "pn")?;
    let n = counter(header, "n")?;

    let handshake = match entry.get("handshake") {
        Some(Value::Null) => None,
        Some(Value::Object(_)) => Some(parse_handshake(entry.get("handshake"))?),
        _ => {
            return Err(EnvelopeErrorV2::Malformed(
                "handshake must be an object or null",
            ));
        }
    };
    if let Some(handshake) = &handshake {
        if handshake.session_id_base64_url != session_id_base64_url {
            return Err(EnvelopeErrorV2::Malformed(
                "handshake.sessionIdBase64Url differs from ratchetHeader",
            ));
        }
        if handshake.recipient_device_key_id != recipient_device_key_id {
            return Err(EnvelopeErrorV2::Malformed(
                "handshake.recipientDeviceKeyId differs from the recipient entry",
            ));
        }
    }

    let key_aead_value = entry
        .get("keyAead")
        .ok_or(EnvelopeErrorV2::Malformed("missing keyAead"))?;
    let key_aead = object(key_aead_value, "keyAead")?;
    require_exact_keys(key_aead, AEAD_KEYS, "keyAead")?;
    let key_aead_name = string_field(key_aead, "name")?.to_string();
    if key_aead_name != FSCP_V2_AEAD_NAME {
        return Err(EnvelopeErrorV2::Malformed(
            "keyAead.name must be xchacha20-poly1305",
        ));
    }
    let key_aead_nonce_base64_url =
        fixed_base64url_string::<FSCP_V2_AEAD_NONCE_BYTES>(key_aead, "nonceBase64Url")?;
    let wrapped_body_key_base64_url =
        fixed_base64url_string::<FSCP_V2_WRAPPED_BODY_KEY_BYTES>(entry, "wrappedBodyKeyBase64Url")?;

    let canonical_bytes = canonical_json_v2_bytes(value)
        .map_err(|_| EnvelopeErrorV2::Malformed("recipient has no canonical JSON form"))?
        .len();
    if canonical_bytes > FSCP_V2_MAX_RECIPIENT_ENTRY_BYTES {
        return Err(EnvelopeErrorV2::EnvelopeTooLarge(
            "recipient entry exceeds 24 KiB",
        ));
    }

    Ok(RecipientV2 {
        user_uuid,
        device_uuid,
        recipient_device_key_id,
        ratchet_header: RatchetHeaderV2 {
            session_id_base64_url,
            dh_public_base64_url,
            pn,
            n,
        },
        handshake,
        key_aead_name,
        key_aead_nonce_base64_url,
        wrapped_body_key_base64_url,
        canonical_bytes,
    })
}

fn parse_handshake(value: Option<&Value>) -> Result<HandshakeV2, EnvelopeErrorV2> {
    let value = value.ok_or(EnvelopeErrorV2::Malformed("missing handshake"))?;
    let object = object(value, "handshake")?;
    require_exact_keys(object, HANDSHAKE_KEYS, "handshake")?;
    if integer(object, "version")? != 2 {
        return Err(EnvelopeErrorV2::Malformed("handshake.version must be 2"));
    }
    let session_id_base64_url = encode_base64url_v2(&fixed_base64url::<FSCP_V2_SESSION_ID_BYTES>(
        object,
        "sessionIdBase64Url",
    )?);
    let recipient_device_key_id = uuid_field(object, "recipientDeviceKeyId", 5)?;
    let recipient_signed_pre_key_id = uuid_field(object, "recipientSignedPreKeyId", 4)?;
    let recipient_one_time_pre_key_id = optional_uuid_field(object, "recipientOneTimePreKeyId")?;
    let ephemeral_public_key_base64_url =
        fixed_base64url_string::<FSCP_V2_DH_PUBLIC_BYTES>(object, "ephemeralPublicKeyBase64Url")?;
    let kem_ciphertext_base64_url = fixed_base64url_string::<FSCP_V2_ML_KEM_768_CIPHERTEXT_BYTES>(
        object,
        "kemCiphertextBase64Url",
    )?;
    Ok(HandshakeV2 {
        version: 2,
        session_id_base64_url,
        recipient_device_key_id,
        recipient_signed_pre_key_id,
        recipient_one_time_pre_key_id,
        ephemeral_public_key_base64_url,
        kem_ciphertext_base64_url,
    })
}

fn check_bundle_envelope_copy(
    bundle: &Value,
    sender_user_uuid: Uuid,
    sender_device_uuid: Uuid,
    key_epoch_id: Uuid,
    signing_public_key: &SenderSigningPublicKeyV2,
) -> Result<(), EnvelopeErrorV2> {
    let bundle_object = object(bundle, "senderDeviceKeyBundle")?;
    require_exact_keys(bundle_object, BUNDLE_KEYS, "senderDeviceKeyBundle")?;
    if integer(bundle_object, "version")? != 2 {
        return Err(EnvelopeErrorV2::Malformed(
            "senderDeviceKeyBundle.version must be 2",
        ));
    }
    let _ = integer(bundle_object, "bundleRevision")?;
    if uuid_field_any(bundle_object, "userUuid")? != sender_user_uuid
        || uuid_field_any(bundle_object, "deviceUuid")? != sender_device_uuid
        || uuid_field(bundle_object, "keyEpochId", 4)? != key_epoch_id
    {
        return Err(EnvelopeErrorV2::Malformed(
            "senderDeviceKeyBundle identity differs from the envelope",
        ));
    }
    let bundle_ed25519 = fixed_base64url::<FSCP_V2_ED25519_PUBLIC_KEY_BYTES>(
        bundle_object,
        "signingEd25519PublicKeyBase64Url",
    )?;
    let bundle_ml_dsa = vec_base64url(bundle_object, "signingMlDsa65PublicKeyBase64Url")?;
    if bundle_ed25519 != signing_public_key.ed25519_public_key
        || bundle_ml_dsa != signing_public_key.ml_dsa_65_public_key
    {
        return Err(EnvelopeErrorV2::Malformed(
            "senderDeviceKeyBundle signing keys differ from senderSigningPublicKey",
        ));
    }
    let one_time_pre_keys = bundle_object
        .get("oneTimePreKeys")
        .and_then(Value::as_array)
        .ok_or(EnvelopeErrorV2::Malformed(
            "senderDeviceKeyBundle.oneTimePreKeys must be an array",
        ))?;
    if !one_time_pre_keys.is_empty() {
        return Err(EnvelopeErrorV2::Malformed(
            "senderDeviceKeyBundle.oneTimePreKeys must be empty",
        ));
    }
    let account_identity =
        bundle_object
            .get("accountIdentity")
            .ok_or(EnvelopeErrorV2::Malformed(
                "senderDeviceKeyBundle.accountIdentity is required",
            ))?;
    let account_identity = object(account_identity, "accountIdentity")?;
    require_exact_keys(account_identity, ACCOUNT_IDENTITY_KEYS, "accountIdentity")?;
    for field in ["ed25519PublicKeyBase64Url", "mlDsa65PublicKeyBase64Url"] {
        let _ = string_field(account_identity, field)?;
    }
    let signature = account_identity
        .get("signature")
        .ok_or(EnvelopeErrorV2::Malformed("accountIdentity.signature"))?;
    let signature = object(signature, "accountIdentity.signature")?;
    require_exact_keys(signature, SIGNATURE_KEYS, "accountIdentity.signature")?;
    let device_signature =
        bundle_object
            .get("deviceSignature")
            .ok_or(EnvelopeErrorV2::Malformed(
                "senderDeviceKeyBundle.deviceSignature",
            ))?;
    let device_signature = object(device_signature, "deviceSignature")?;
    require_exact_keys(device_signature, SIGNATURE_KEYS, "deviceSignature")?;
    match bundle_object.get("previewKey") {
        Some(Value::Null) => {}
        Some(preview_value @ Value::Object(_)) => {
            let preview = object(preview_value, "previewKey")?;
            require_exact_keys(preview, PREVIEW_KEY_KEYS, "previewKey")?;
        }
        _ => {
            return Err(EnvelopeErrorV2::Malformed(
                "senderDeviceKeyBundle.previewKey must be null or an object",
            ));
        }
    }
    Ok(())
}

fn device_map(devices: &[DeviceKeyRefV2]) -> Result<BTreeMap<(Uuid, Uuid), Uuid>, EnvelopeErrorV2> {
    let mut map = BTreeMap::new();
    for device in devices {
        if map
            .insert((device.user_uuid, device.device_uuid), device.device_key_id)
            .is_some()
        {
            return Err(EnvelopeErrorV2::Malformed(
                "duplicate device in the active-device snapshot",
            ));
        }
    }
    Ok(map)
}

fn object<'a>(
    value: &'a Value,
    what: &'static str,
) -> Result<&'a Map<String, Value>, EnvelopeErrorV2> {
    value
        .as_object()
        .ok_or(EnvelopeErrorV2::Malformed(match what {
            "envelope" => "envelope must be an object",
            "recipient" => "recipient must be an object",
            "ratchetHeader" => "ratchetHeader must be an object",
            "handshake" => "handshake must be an object",
            "aead" => "aead must be an object",
            "keyAead" => "keyAead must be an object",
            "senderSigningPublicKey" => "senderSigningPublicKey must be an object",
            "senderSignature" => "senderSignature must be an object",
            "senderDeviceKeyBundle" => "senderDeviceKeyBundle must be an object",
            "accountIdentity" => "accountIdentity must be an object",
            "accountIdentity.signature" => "accountIdentity.signature must be an object",
            "deviceSignature" => "deviceSignature must be an object",
            "previewKey" => "previewKey must be an object",
            _ => "value must be an object",
        }))
}

fn require_exact_keys(
    object: &Map<String, Value>,
    allowed: &[&str],
    what: &'static str,
) -> Result<(), EnvelopeErrorV2> {
    if object.len() != allowed.len() || !object.keys().all(|key| allowed.contains(&key.as_str())) {
        return Err(EnvelopeErrorV2::Malformed(match what {
            "envelope" => "envelope has unknown or missing fields",
            "recipient" => "recipient has unknown or missing fields",
            "ratchetHeader" => "ratchetHeader has unknown or missing fields",
            "handshake" => "handshake has unknown or missing fields",
            "aead" => "aead has unknown or missing fields",
            "keyAead" => "keyAead has unknown or missing fields",
            "senderSigningPublicKey" => "senderSigningPublicKey has unknown or missing fields",
            "senderSignature" => "senderSignature has unknown or missing fields",
            "senderDeviceKeyBundle" => "senderDeviceKeyBundle has unknown or missing fields",
            "accountIdentity" => "accountIdentity has unknown or missing fields",
            "accountIdentity.signature" => {
                "accountIdentity.signature has unknown or missing fields"
            }
            "deviceSignature" => "deviceSignature has unknown or missing fields",
            "previewKey" => "previewKey has unknown or missing fields",
            _ => "object has unknown or missing fields",
        }));
    }
    Ok(())
}

fn string_field<'a>(
    object: &'a Map<String, Value>,
    field: &'static str,
) -> Result<&'a str, EnvelopeErrorV2> {
    object
        .get(field)
        .and_then(Value::as_str)
        .ok_or(EnvelopeErrorV2::Malformed(match field {
            "cryptoSuite" => "cryptoSuite must be a string",
            "createdAt" => "createdAt must be a string",
            "ciphertextBase64Url" => "ciphertextBase64Url must be a string",
            "name" => "aead name must be a string",
            "nonceBase64Url" => "nonceBase64Url must be a string",
            "ed25519PublicKeyBase64Url" => "ed25519PublicKeyBase64Url must be a string",
            "mlDsa65PublicKeyBase64Url" => "mlDsa65PublicKeyBase64Url must be a string",
            "ed25519Base64Url" => "ed25519Base64Url must be a string",
            "mlDsa65Base64Url" => "mlDsa65Base64Url must be a string",
            "wrappedBodyKeyBase64Url" => "wrappedBodyKeyBase64Url must be a string",
            "sessionIdBase64Url" => "sessionIdBase64Url must be a string",
            "dhPublicBase64Url" => "dhPublicBase64Url must be a string",
            "ephemeralPublicKeyBase64Url" => "ephemeralPublicKeyBase64Url must be a string",
            "kemCiphertextBase64Url" => "kemCiphertextBase64Url must be a string",
            "signingEd25519PublicKeyBase64Url" => {
                "signingEd25519PublicKeyBase64Url must be a string"
            }
            "signingMlDsa65PublicKeyBase64Url" => {
                "signingMlDsa65PublicKeyBase64Url must be a string"
            }
            _ => "field must be a string",
        }))
}

fn integer(object: &Map<String, Value>, field: &'static str) -> Result<u64, EnvelopeErrorV2> {
    object
        .get(field)
        .and_then(Value::as_u64)
        .ok_or(EnvelopeErrorV2::Malformed(match field {
            "version" => "version must be a non-negative integer",
            "bundleRevision" => "bundleRevision must be a non-negative integer",
            _ => "field must be a non-negative integer",
        }))
}

fn counter(object: &Map<String, Value>, field: &'static str) -> Result<u32, EnvelopeErrorV2> {
    let value = integer(object, field)?;
    if value > FSCP_V2_MAX_COUNTER {
        return Err(EnvelopeErrorV2::Malformed("pn/n must be at most 2^31-1"));
    }
    u32::try_from(value).map_err(|_| EnvelopeErrorV2::Malformed("pn/n out of range"))
}

fn uuid_field(
    object: &Map<String, Value>,
    field: &'static str,
    version: u8,
) -> Result<Uuid, EnvelopeErrorV2> {
    let parsed = uuid_field_any(object, field)?;
    if parsed.get_version_num() != usize::from(version) {
        return Err(EnvelopeErrorV2::Malformed("UUID has the wrong version"));
    }
    Ok(parsed)
}

/// A canonical lowercase UUID of any version (platform account/device ids are UUIDv7).
fn uuid_field_any(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Uuid, EnvelopeErrorV2> {
    let raw = string_field(object, field)?;
    let parsed =
        Uuid::parse_str(raw).map_err(|_| EnvelopeErrorV2::Malformed("field is not a UUID"))?;
    if parsed.to_string() != raw {
        return Err(EnvelopeErrorV2::Malformed(
            "UUID must be lowercase canonical",
        ));
    }
    Ok(parsed)
}

fn optional_uuid_field(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<Uuid>, EnvelopeErrorV2> {
    match object.get(field) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(_)) => Ok(Some(uuid_field(object, field, 4)?)),
        _ => Err(EnvelopeErrorV2::Malformed("field must be a UUID or null")),
    }
}

fn fixed_base64url_string<const N: usize>(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<String, EnvelopeErrorV2> {
    let raw = string_field(object, field)?;
    let decoded = decode_base64url_strict_v2(raw)
        .map_err(|_| EnvelopeErrorV2::Malformed("invalid base64url"))?;
    if decoded.len() != N {
        return Err(EnvelopeErrorV2::Malformed(
            "base64url field has the wrong decoded length",
        ));
    }
    Ok(raw.to_string())
}

fn fixed_base64url<const N: usize>(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<[u8; N], EnvelopeErrorV2> {
    let raw = string_field(object, field)?;
    let decoded = decode_base64url_strict_v2(raw)
        .map_err(|_| EnvelopeErrorV2::Malformed("invalid base64url"))?;
    decoded
        .try_into()
        .map_err(|_| EnvelopeErrorV2::Malformed("base64url field has the wrong decoded length"))
}

fn vec_base64url(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Vec<u8>, EnvelopeErrorV2> {
    let raw = string_field(object, field)?;
    decode_base64url_strict_v2(raw).map_err(|_| EnvelopeErrorV2::Malformed("invalid base64url"))
}

/// Reject duplicate object keys and non-canonical numbers before serde parses.
pub(super) fn check_strict_json_text(text: &str) -> Result<(), EnvelopeErrorV2> {
    let mut scanner = StrictJsonScanner::new(text);
    scanner.skip_whitespace();
    scanner.parse_value()?;
    scanner.skip_whitespace();
    if scanner.index != scanner.bytes.len() {
        return Err(EnvelopeErrorV2::Malformed(
            "trailing data after the inner JSON",
        ));
    }
    Ok(())
}

/// Глубина вложенности контейнеров: та же граница, что у `serde_json` (128),
/// иначе 220 КБ вложенных `[` дают стековое переполнение до serde-парсера.
const STRICT_JSON_MAX_DEPTH: usize = 128;

struct StrictJsonScanner<'a> {
    bytes: &'a [u8],
    index: usize,
    depth: usize,
}

impl<'a> StrictJsonScanner<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            bytes: text.as_bytes(),
            index: 0,
            depth: 0,
        }
    }

    fn skip_whitespace(&mut self) {
        while matches!(
            self.bytes.get(self.index),
            Some(b' ' | b'\t' | b'\n' | b'\r')
        ) {
            self.index += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.index).copied()
    }

    fn parse_value(&mut self) -> Result<(), EnvelopeErrorV2> {
        self.skip_whitespace();
        match self.peek() {
            Some(open @ (b'{' | b'[')) => {
                if self.depth >= STRICT_JSON_MAX_DEPTH {
                    return Err(EnvelopeErrorV2::Malformed("JSON nesting is too deep"));
                }
                self.depth += 1;
                let result = if open == b'{' {
                    self.parse_object()
                } else {
                    self.parse_array()
                };
                self.depth -= 1;
                result
            }
            Some(b'"') => {
                self.parse_string()?;
                Ok(())
            }
            Some(b't') => self.parse_literal("true"),
            Some(b'f') => self.parse_literal("false"),
            Some(b'n') => self.parse_literal("null"),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            _ => Err(EnvelopeErrorV2::Malformed("invalid JSON value")),
        }
    }

    fn parse_literal(&mut self, literal: &str) -> Result<(), EnvelopeErrorV2> {
        if self.bytes[self.index..].starts_with(literal.as_bytes()) {
            self.index += literal.len();
            Ok(())
        } else {
            Err(EnvelopeErrorV2::Malformed("invalid JSON literal"))
        }
    }

    fn parse_object(&mut self) -> Result<(), EnvelopeErrorV2> {
        self.index += 1;
        let mut keys: BTreeSet<String> = BTreeSet::new();
        self.skip_whitespace();
        if self.peek() == Some(b'}') {
            self.index += 1;
            return Ok(());
        }
        loop {
            self.skip_whitespace();
            if self.peek() != Some(b'"') {
                return Err(EnvelopeErrorV2::Malformed("object key must be a string"));
            }
            let raw_key = self.parse_string()?;
            let key: String = serde_json::from_str(raw_key)
                .map_err(|_| EnvelopeErrorV2::Malformed("invalid object key"))?;
            if !keys.insert(key) {
                return Err(EnvelopeErrorV2::Malformed("duplicate object key"));
            }
            self.skip_whitespace();
            if self.peek() != Some(b':') {
                return Err(EnvelopeErrorV2::Malformed("missing ':' after object key"));
            }
            self.index += 1;
            self.parse_value()?;
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => {
                    self.index += 1;
                }
                Some(b'}') => {
                    self.index += 1;
                    return Ok(());
                }
                _ => return Err(EnvelopeErrorV2::Malformed("missing ',' or '}' in object")),
            }
        }
    }

    fn parse_array(&mut self) -> Result<(), EnvelopeErrorV2> {
        self.index += 1;
        self.skip_whitespace();
        if self.peek() == Some(b']') {
            self.index += 1;
            return Ok(());
        }
        loop {
            self.parse_value()?;
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => {
                    self.index += 1;
                }
                Some(b']') => {
                    self.index += 1;
                    return Ok(());
                }
                _ => return Err(EnvelopeErrorV2::Malformed("missing ',' or ']' in array")),
            }
        }
    }

    fn parse_string(&mut self) -> Result<&'a str, EnvelopeErrorV2> {
        let start = self.index;
        self.index += 1;
        loop {
            match self.peek() {
                Some(b'\\') => {
                    self.index += 2;
                }
                Some(b'"') => {
                    self.index += 1;
                    let raw = std::str::from_utf8(&self.bytes[start..self.index])
                        .map_err(|_| EnvelopeErrorV2::Malformed("invalid UTF-8 in JSON"))?;
                    return Ok(raw);
                }
                Some(byte) if byte < 0x20 => {
                    return Err(EnvelopeErrorV2::Malformed(
                        "unescaped control character in JSON string",
                    ));
                }
                Some(_) => {
                    self.index += 1;
                }
                None => return Err(EnvelopeErrorV2::Malformed("unterminated JSON string")),
            }
        }
    }

    fn parse_number(&mut self) -> Result<(), EnvelopeErrorV2> {
        let start = self.index;
        if self.peek() == Some(b'-') {
            self.index += 1;
        }
        while matches!(
            self.peek(),
            Some(b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
        ) {
            self.index += 1;
        }
        let raw = std::str::from_utf8(&self.bytes[start..self.index])
            .map_err(|_| EnvelopeErrorV2::Malformed("invalid JSON number"))?;
        let (negative, digits) = match raw.strip_prefix('-') {
            Some(digits) => (true, digits),
            None => (false, raw),
        };
        let canonical_integer = !digits.is_empty()
            && digits.bytes().all(|byte| byte.is_ascii_digit())
            && (digits == "0" || !digits.starts_with('0'))
            && !(negative && digits == "0");
        if !canonical_integer {
            return Err(EnvelopeErrorV2::Malformed(
                "numbers must be canonical non-negative integers",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod strict_json_scanner_tests {
    use super::*;

    #[test]
    fn deep_nesting_is_rejected_before_recursion_overflows() {
        let too_many_open = "[".repeat(200_000);
        assert!(check_strict_json_text(&too_many_open).is_err());

        let at_limit = format!(
            "{}{}",
            "[".repeat(STRICT_JSON_MAX_DEPTH),
            "]".repeat(STRICT_JSON_MAX_DEPTH)
        );
        assert!(check_strict_json_text(&at_limit).is_ok());

        let over_limit = format!(
            "{}0{}",
            "[".repeat(STRICT_JSON_MAX_DEPTH + 1),
            "]".repeat(STRICT_JSON_MAX_DEPTH + 1)
        );
        assert!(check_strict_json_text(&over_limit).is_err());
    }
}
