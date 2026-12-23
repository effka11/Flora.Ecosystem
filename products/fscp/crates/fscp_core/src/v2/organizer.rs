//! FCS-2 chat organizer v2 (`fscporg2:`) structure and validation
//! (`fscp_v2.md` §8, §13).
//!
//! I/O-free and crypto-free beyond the single hybrid signature verifier: this
//! module parses the `fscporg2:` container, enforces the strict canonical shape,
//! the field set, the byte limits, the `(deviceUuid, recipientDeviceKeyId)`
//! canonical order and the `deviceKeyId` derivation, and builds the §13 AAD
//! lines and the §8 signature preimage. It never decrypts the payload and never
//! touches a database or a registry:
//!
//! * the server (§13) derives the owner registry snapshot in
//!   `flora-chat-organizer` through its contracts port;
//! * the client verifies the account-bound owner bundle in
//!   `fscp-client::v2::organizer` before it returns any state.
//!
//! Golden: `tools/fscp_harness/goldens/organizer_v2.json` (vector
//! `fscp_v2_organizer`).

use serde_json::{Map, Value};
use std::collections::BTreeSet;
use uuid::Uuid;

use super::aad::AAD_SEPARATOR_V2;
use super::canonical::canonical_json_v2_bytes;
use super::envelope::{
    FSCP_V2_AEAD_NAME, FSCP_V2_AEAD_NONCE_BYTES, FSCP_V2_CRYPTO_SUITE, FSCP_V2_DH_PUBLIC_BYTES,
    FSCP_V2_ED25519_PUBLIC_KEY_BYTES, FSCP_V2_ED25519_SIGNATURE_BYTES, FSCP_V2_MAX_INNER_BYTES,
    FSCP_V2_MAX_WIRE_CHARS, FSCP_V2_ML_DSA_65_PUBLIC_KEY_BYTES, FSCP_V2_ML_DSA_65_SIGNATURE_BYTES,
    FSCP_V2_ML_KEM_768_CIPHERTEXT_BYTES, SenderSignatureV2, SenderSigningPublicKeyV2,
    check_strict_json_text, parse_created_at_v2,
};
use super::hybrid_signature::verify_hybrid_signature_v2;
use super::ids::{decode_base64url_strict_v2, device_key_id_v2, encode_base64url_v2};

/// `fscporg2:` wire prefix (§13).
pub const ORGANIZER_V2_WIRE_PREFIX: &str = "fscporg2:";
/// Organizer body AAD domain (§8, §13).
pub const ORGANIZER_BODY_AAD_DOMAIN_V2: &str = "flora.messaging.chat-organizer.v2";
/// Organizer key-envelope AAD domain (§8, §13).
pub const ORGANIZER_KEY_ENVELOPE_AAD_DOMAIN_V2: &str =
    "flora.messaging.chat-organizer-key-envelope.v2";
/// Organizer signature domain (§8, §13).
pub const ORGANIZER_SIGNATURE_DOMAIN_V2: &str = "flora.messaging.chat-organizer-signature.v2";
/// Maximum `recipients[]` entries: the §7.8 active-device cap (§13).
pub const ORGANIZER_V2_MAX_RECIPIENTS: usize = 16;
/// `salt` length of one key envelope (§8: organizer HKDF salt 32 B).
pub const ORGANIZER_V2_SALT_BYTES: usize = 32;
/// `stateKey` length: the XChaCha20-Poly1305 key (§13).
pub const ORGANIZER_V2_STATE_KEY_BYTES: usize = 32;
/// `wrappedStateKey` length: 32-byte key + 16-byte tag (§13).
pub const ORGANIZER_V2_WRAPPED_STATE_KEY_BYTES: usize = 48;
/// Minimum body ciphertext bytes (Poly1305 tag only).
pub const ORGANIZER_V2_MIN_BODY_CIPHER_BYTES: usize = 16;
/// Maximum body ciphertext bytes (§7 limits table: body ciphertext 64 KiB).
pub const ORGANIZER_V2_MAX_BODY_CIPHER_BYTES: usize = 65_536;

const ORGANIZER_KEYS: &[&str] = &[
    "aead",
    "ciphertextBase64Url",
    "cryptoSuite",
    "keyEpochId",
    "ownerUserUuid",
    "recipients",
    "revision",
    "senderSignature",
    "senderSigningPublicKey",
    "updatedAt",
    "version",
];
const RECIPIENT_KEYS: &[&str] = &[
    "deviceUuid",
    "ephemeralPublicKeyBase64Url",
    "kemCiphertextBase64Url",
    "keyAead",
    "recipientDeviceKeyId",
    "saltBase64Url",
    "wrappedStateKeyBase64Url",
];
const AEAD_KEYS: &[&str] = &["name", "nonceBase64Url"];
const SIGNATURE_KEYS: &[&str] = &["ed25519Base64Url", "mlDsa65Base64Url"];

/// Failure of one §13 organizer rule.
///
/// `rule` is a stable test-facing label shared with the harness golden
/// (`negatives[].expectedRule`); it is not a wire error code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrganizerWireErrorV2 {
    rule: &'static str,
    detail: &'static str,
}

impl OrganizerWireErrorV2 {
    fn new(rule: &'static str, detail: &'static str) -> Self {
        Self { rule, detail }
    }

    /// Stable rule label (`prefix`, `field_set`, `recipients_order`, …).
    #[must_use]
    pub fn rule(&self) -> &'static str {
        self.rule
    }

    /// Offending field or invariant.
    #[must_use]
    pub fn detail(&self) -> &'static str {
        self.detail
    }
}

impl core::fmt::Display for OrganizerWireErrorV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "organizer: {}: {}", self.rule, self.detail)
    }
}

impl std::error::Error for OrganizerWireErrorV2 {}

/// One `recipients[]` entry of an organizer envelope (§13).
#[derive(Clone, PartialEq, Eq)]
pub struct OrganizerRecipientV2 {
    /// `deviceUuid` of an active owner device.
    pub device_uuid: Uuid,
    /// `recipientDeviceKeyId` — §4 UUIDv5 derivation of `(owner, device, epoch)`.
    pub recipient_device_key_id: Uuid,
    /// `ephemeralPublicKeyBase64Url` — 32 bytes.
    pub ephemeral_public_key_base64_url: String,
    /// `kemCiphertextBase64Url` — ML-KEM-768 ciphertext, 1088 bytes.
    pub kem_ciphertext_base64_url: String,
    /// `saltBase64Url` — 32 bytes.
    pub salt_base64_url: String,
    /// `keyAead.nonceBase64Url` — 24 bytes.
    pub key_aead_nonce_base64_url: String,
    /// `wrappedStateKeyBase64Url` — 48 bytes.
    pub wrapped_state_key_base64_url: String,
    /// Canonical JSON bytes of the entry as it appears on the wire.
    pub canonical_bytes: usize,
}

impl core::fmt::Debug for OrganizerRecipientV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OrganizerRecipientV2")
            .field("device_uuid", &self.device_uuid)
            .field("recipient_device_key_id", &self.recipient_device_key_id)
            .field("ephemeral_public_key", &"<redacted>")
            .field("kem_ciphertext", &"<redacted>")
            .field("salt", &"<redacted>")
            .field("key_aead_nonce", &"<redacted>")
            .field("wrapped_state_key", &"<redacted>")
            .field("canonical_bytes", &self.canonical_bytes)
            .finish()
    }
}

/// Parsed and structurally valid organizer envelope (§13).
#[derive(Clone, PartialEq, Eq)]
pub struct OrganizerEnvelopeV2 {
    /// `ownerUserUuid` — the authenticated owner on the server side.
    pub owner_user_uuid: Uuid,
    /// `keyEpochId` — the owner's primary v2 epoch.
    pub key_epoch_id: Uuid,
    /// `revision` — monotonic, `stored + 1` on the server.
    pub revision: u64,
    /// `updatedAt`, copied exactly as it appears on the wire.
    pub updated_at: String,
    /// `updatedAt` as Unix milliseconds.
    pub updated_at_unix_millis: i64,
    /// `recipients[]` in wire order (canonical `(deviceUuid, keyId)` order).
    pub recipients: Vec<OrganizerRecipientV2>,
    /// `ciphertextBase64Url` — the padded state plaintext ciphertext.
    pub ciphertext_base64_url: String,
    /// Decoded body ciphertext length.
    pub body_ciphertext_bytes: usize,
    /// `aead.nonceBase64Url` of the state body.
    pub body_aead_nonce_base64_url: String,
    /// `senderSigningPublicKey` — the owner device registry keys.
    pub sender_signing_public_key: SenderSigningPublicKeyV2,
    /// `senderSignature` — hybrid, over `signature_preimage`.
    pub sender_signature: SenderSignatureV2,
    /// §8 preimage: `UTF8(domain + " | " + canonicalJson(envelope w/o signature))`.
    pub signature_preimage: Vec<u8>,
    /// Decoded inner JSON byte length.
    pub inner_json_bytes: usize,
    /// Wire character count.
    pub wire_chars: usize,
}

impl core::fmt::Debug for OrganizerEnvelopeV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OrganizerEnvelopeV2")
            .field("owner_user_uuid", &self.owner_user_uuid)
            .field("key_epoch_id", &self.key_epoch_id)
            .field("revision", &self.revision)
            .field("updated_at", &self.updated_at)
            .field("recipients", &self.recipients.len())
            .field("body_ciphertext_bytes", &self.body_ciphertext_bytes)
            .field("sender_signing_public_key", &"<redacted>")
            .field("sender_signature", &"<redacted>")
            .field("signature_preimage", &"<redacted>")
            .field("inner_json_bytes", &self.inner_json_bytes)
            .field("wire_chars", &self.wire_chars)
            .finish()
    }
}

/// `true` when `wire` claims to be an organizer v2 container.
#[must_use]
pub fn is_organizer_v2_wire(wire: &str) -> bool {
    wire.starts_with(ORGANIZER_V2_WIRE_PREFIX)
}

/// Parse and validate the `fscporg2:` container (§13).
///
/// # Errors
///
/// [`OrganizerWireErrorV2`] for the prefix, base64url, UTF-8, duplicate keys,
/// non-canonical numbers, the exact field set, every structural field, the key
/// lengths, the recipients limit/order/derivation and the wire/inner budgets.
pub fn parse_fscporg2_wire_v2(wire: &str) -> Result<OrganizerEnvelopeV2, OrganizerWireErrorV2> {
    let wire_chars = wire.chars().count();
    if wire_chars > FSCP_V2_MAX_WIRE_CHARS {
        return Err(OrganizerWireErrorV2::new(
            "wire_limit",
            "wire exceeds 300000 chars",
        ));
    }
    let payload = wire
        .strip_prefix(ORGANIZER_V2_WIRE_PREFIX)
        .ok_or(OrganizerWireErrorV2::new(
            "prefix",
            "wire must start with fscporg2:",
        ))?;
    let inner = decode_base64url_strict_v2(payload).map_err(|_| {
        OrganizerWireErrorV2::new("base64url", "wire payload is not unpadded base64url")
    })?;
    if inner.len() > FSCP_V2_MAX_INNER_BYTES {
        return Err(OrganizerWireErrorV2::new(
            "inner_limit",
            "inner JSON exceeds 220000 bytes",
        ));
    }
    let text = std::str::from_utf8(&inner)
        .map_err(|_| OrganizerWireErrorV2::new("json", "inner JSON is not UTF-8"))?;
    check_strict_json_text(text).map_err(|_| {
        OrganizerWireErrorV2::new("json", "inner JSON is not strict canonical JSON")
    })?;
    let value: Value = serde_json::from_str(text)
        .map_err(|_| OrganizerWireErrorV2::new("json", "inner JSON is malformed"))?;
    let mut envelope = validate_organizer_envelope_v2(&value)?;
    envelope.inner_json_bytes = inner.len();
    envelope.wire_chars = wire_chars;
    Ok(envelope)
}

/// Validate a JSON organizer envelope value (§8, §13).
///
/// # Errors
///
/// [`OrganizerWireErrorV2`] on any structural or limit violation.
pub fn validate_organizer_envelope_v2(
    value: &Value,
) -> Result<OrganizerEnvelopeV2, OrganizerWireErrorV2> {
    let root = value.as_object().ok_or(OrganizerWireErrorV2::new(
        "json",
        "envelope must be an object",
    ))?;
    require_exact_keys(root, ORGANIZER_KEYS, "envelope")?;

    if integer(root, "version", "version must be a non-negative integer")? != 2 {
        return Err(OrganizerWireErrorV2::new("version", "version must be 2"));
    }
    if string_field(root, "cryptoSuite", "cryptoSuite must be a string")? != FSCP_V2_CRYPTO_SUITE {
        return Err(OrganizerWireErrorV2::new(
            "crypto_suite",
            "cryptoSuite must be FCS-2",
        ));
    }

    let owner_user_uuid = uuid_field(root, "ownerUserUuid", "ownerUserUuid", 4)?;
    let key_epoch_id = uuid_field(root, "keyEpochId", "keyEpochId", 4)?;
    let revision = integer(root, "revision", "revision must be a non-negative integer")?;
    if revision == 0 {
        return Err(OrganizerWireErrorV2::new(
            "revision",
            "revision must be at least 1",
        ));
    }
    let updated_at = string_field(root, "updatedAt", "updatedAt must be a string")?.to_string();
    let updated_at_unix_millis = parse_created_at_v2(&updated_at)
        .map_err(|_| OrganizerWireErrorV2::new("updated_at", "updatedAt must be exact UTC"))?;

    let recipients_value =
        root.get("recipients")
            .and_then(Value::as_array)
            .ok_or(OrganizerWireErrorV2::new(
                "recipients_limit",
                "recipients must be an array",
            ))?;
    if recipients_value.is_empty() {
        return Err(OrganizerWireErrorV2::new(
            "recipients_limit",
            "recipients must not be empty",
        ));
    }
    if recipients_value.len() > ORGANIZER_V2_MAX_RECIPIENTS {
        return Err(OrganizerWireErrorV2::new(
            "recipients_limit",
            "recipients exceed 16 entries",
        ));
    }
    let mut recipients = Vec::with_capacity(recipients_value.len());
    for entry in recipients_value {
        recipients.push(parse_recipient(entry, owner_user_uuid, key_epoch_id)?);
    }
    let mut seen_devices = BTreeSet::new();
    let mut seen_keys = BTreeSet::new();
    for recipient in &recipients {
        if !seen_devices.insert(recipient.device_uuid) {
            return Err(OrganizerWireErrorV2::new(
                "recipients_duplicate",
                "duplicate deviceUuid",
            ));
        }
        if !seen_keys.insert(recipient.recipient_device_key_id) {
            return Err(OrganizerWireErrorV2::new(
                "recipients_duplicate",
                "duplicate recipientDeviceKeyId",
            ));
        }
    }
    let order: Vec<(Uuid, Uuid)> = recipients
        .iter()
        .map(|recipient| (recipient.device_uuid, recipient.recipient_device_key_id))
        .collect();
    let mut sorted = order.clone();
    sorted.sort_unstable();
    if order != sorted {
        return Err(OrganizerWireErrorV2::new(
            "recipients_order",
            "recipients are not sorted by (deviceUuid, recipientDeviceKeyId)",
        ));
    }

    let body_bytes = decode_body_ciphertext(root)?;
    let body_aead_nonce_base64_url = parse_aead(root.get("aead"), "aead", "body aead is missing")?;

    let sender_signing_public_key = parse_signing_public_key(root)?;
    let sender_signature = parse_signature(root)?;

    let mut without_signature = value.clone();
    let map = without_signature
        .as_object_mut()
        .ok_or(OrganizerWireErrorV2::new(
            "json",
            "envelope must be an object",
        ))?;
    map.remove("senderSignature");
    let canonical = canonical_json_v2_bytes(&without_signature)
        .map_err(|_| OrganizerWireErrorV2::new("json", "envelope has no canonical JSON form"))?;
    let signature_preimage = organizer_signature_preimage_v2(&canonical);

    Ok(OrganizerEnvelopeV2 {
        owner_user_uuid,
        key_epoch_id,
        revision,
        updated_at,
        updated_at_unix_millis,
        recipients,
        ciphertext_base64_url: encode_base64url_v2(&body_bytes),
        body_ciphertext_bytes: body_bytes.len(),
        body_aead_nonce_base64_url,
        sender_signing_public_key,
        sender_signature,
        signature_preimage,
        inner_json_bytes: 0,
        wire_chars: 0,
    })
}

/// Canonicalize an organizer value and prefix it with `fscporg2:`.
///
/// # Errors
///
/// [`OrganizerWireErrorV2`] when the value has no canonical JSON form or the
/// canonical inner JSON / wire string exceeds the §7 budgets.
pub fn encode_fscporg2_wire_v2(value: &Value) -> Result<String, OrganizerWireErrorV2> {
    validate_organizer_envelope_v2(value)?;
    let canonical = canonical_json_v2_bytes(value)
        .map_err(|_| OrganizerWireErrorV2::new("json", "envelope has no canonical JSON form"))?;
    if canonical.len() > FSCP_V2_MAX_INNER_BYTES {
        return Err(OrganizerWireErrorV2::new(
            "inner_limit",
            "inner JSON exceeds 220000 bytes",
        ));
    }
    let wire = format!(
        "{ORGANIZER_V2_WIRE_PREFIX}{}",
        encode_base64url_v2(&canonical)
    );
    if wire.chars().count() > FSCP_V2_MAX_WIRE_CHARS {
        return Err(OrganizerWireErrorV2::new(
            "wire_limit",
            "wire exceeds 300000 chars",
        ));
    }
    Ok(wire)
}

/// Verify both halves of `senderSignature` over the stored preimage (§8).
///
/// # Errors
///
/// [`OrganizerWireErrorV2`] with rule `signature` when either half fails.
pub fn verify_organizer_signature_v2(
    envelope: &OrganizerEnvelopeV2,
) -> Result<(), OrganizerWireErrorV2> {
    verify_hybrid_signature_v2(
        &envelope.sender_signing_public_key.ed25519_public_key,
        &envelope.sender_signing_public_key.ml_dsa_65_public_key,
        &envelope.signature_preimage,
        &envelope.sender_signature.ed25519_signature,
        &envelope.sender_signature.ml_dsa_65_signature,
    )
    .map_err(|_| OrganizerWireErrorV2::new("signature", "organizer hybrid signature failed"))
}

/// Fields of the §13 body AAD line.
#[derive(Debug, Clone, Copy)]
pub struct OrganizerBodyAadInputV2<'a> {
    /// `ownerUserUuid`.
    pub owner_user_uuid: &'a str,
    /// `keyEpochId`.
    pub key_epoch_id: &'a str,
    /// `revision`.
    pub revision: u64,
    /// `updatedAt`.
    pub updated_at: &'a str,
}

/// §13 body AAD line:
///
/// ```text
/// flora.messaging.chat-organizer.v2 | ownerUserUuid | keyEpochId | revision | updatedAt
/// ```
///
/// # Errors
///
/// [`OrganizerWireErrorV2`] for a malformed UUID, a zero revision or a
/// non-canonical `updatedAt`.
pub fn organizer_body_aad_v2(
    input: &OrganizerBodyAadInputV2<'_>,
) -> Result<String, OrganizerWireErrorV2> {
    require_lower_uuid(input.owner_user_uuid, "ownerUserUuid")?;
    require_lower_uuid(input.key_epoch_id, "keyEpochId")?;
    if input.revision == 0 {
        return Err(OrganizerWireErrorV2::new(
            "revision",
            "revision must be at least 1",
        ));
    }
    parse_created_at_v2(input.updated_at)
        .map_err(|_| OrganizerWireErrorV2::new("updated_at", "updatedAt must be exact UTC"))?;
    Ok([
        ORGANIZER_BODY_AAD_DOMAIN_V2,
        input.owner_user_uuid,
        input.key_epoch_id,
        &input.revision.to_string(),
        input.updated_at,
    ]
    .join(AAD_SEPARATOR_V2))
}

/// Fields of the §13 key-envelope AAD line.
#[derive(Debug, Clone, Copy)]
pub struct OrganizerKeyEnvelopeAadInputV2<'a> {
    /// `ownerUserUuid`.
    pub owner_user_uuid: &'a str,
    /// `keyEpochId`.
    pub key_epoch_id: &'a str,
    /// `revision`.
    pub revision: u64,
    /// `recipients[].deviceUuid`.
    pub recipient_device_uuid: &'a str,
    /// `recipients[].recipientDeviceKeyId`.
    pub recipient_device_key_id: &'a str,
}

/// §13 key-envelope AAD line:
///
/// ```text
/// flora.messaging.chat-organizer-key-envelope.v2 | ownerUserUuid | keyEpochId |
/// revision | recipientDeviceUuid | recipientDeviceKeyId
/// ```
///
/// # Errors
///
/// [`OrganizerWireErrorV2`] for a malformed UUID or a zero revision.
pub fn organizer_key_envelope_aad_v2(
    input: &OrganizerKeyEnvelopeAadInputV2<'_>,
) -> Result<String, OrganizerWireErrorV2> {
    for (value, field) in [
        (input.owner_user_uuid, "ownerUserUuid"),
        (input.key_epoch_id, "keyEpochId"),
        (input.recipient_device_uuid, "recipientDeviceUuid"),
        (input.recipient_device_key_id, "recipientDeviceKeyId"),
    ] {
        require_lower_uuid(value, field)?;
    }
    if input.revision == 0 {
        return Err(OrganizerWireErrorV2::new(
            "revision",
            "revision must be at least 1",
        ));
    }
    Ok([
        ORGANIZER_KEY_ENVELOPE_AAD_DOMAIN_V2,
        input.owner_user_uuid,
        input.key_epoch_id,
        &input.revision.to_string(),
        input.recipient_device_uuid,
        input.recipient_device_key_id,
    ]
    .join(AAD_SEPARATOR_V2))
}

/// Body AAD of a validated envelope (§13).
#[must_use]
pub fn organizer_envelope_body_aad_v2(envelope: &OrganizerEnvelopeV2) -> String {
    [
        ORGANIZER_BODY_AAD_DOMAIN_V2,
        &envelope.owner_user_uuid.to_string(),
        &envelope.key_epoch_id.to_string(),
        &envelope.revision.to_string(),
        &envelope.updated_at,
    ]
    .join(AAD_SEPARATOR_V2)
}

/// Key-envelope AAD of one validated recipient entry (§13).
#[must_use]
pub fn organizer_envelope_key_aad_v2(
    envelope: &OrganizerEnvelopeV2,
    recipient: &OrganizerRecipientV2,
) -> String {
    [
        ORGANIZER_KEY_ENVELOPE_AAD_DOMAIN_V2,
        &envelope.owner_user_uuid.to_string(),
        &envelope.key_epoch_id.to_string(),
        &envelope.revision.to_string(),
        &recipient.device_uuid.to_string(),
        &recipient.recipient_device_key_id.to_string(),
    ]
    .join(AAD_SEPARATOR_V2)
}

/// `UTF8(domain + " | " + canonicalJson(envelope without senderSignature))` (§8).
#[must_use]
pub fn organizer_signature_preimage_v2(canonical_envelope_without_signature: &[u8]) -> Vec<u8> {
    let mut preimage = Vec::with_capacity(
        ORGANIZER_SIGNATURE_DOMAIN_V2.len()
            + AAD_SEPARATOR_V2.len()
            + canonical_envelope_without_signature.len(),
    );
    preimage.extend_from_slice(ORGANIZER_SIGNATURE_DOMAIN_V2.as_bytes());
    preimage.extend_from_slice(AAD_SEPARATOR_V2.as_bytes());
    preimage.extend_from_slice(canonical_envelope_without_signature);
    preimage
}

/// Canonical bytes of an organizer envelope without `senderSignature` (§8).
///
/// # Errors
///
/// [`OrganizerWireErrorV2`] when canonical JSON cannot represent the object.
pub fn organizer_canonical_without_signature_v2(
    envelope: &Map<String, Value>,
) -> Result<Vec<u8>, OrganizerWireErrorV2> {
    let mut object = envelope.clone();
    object.remove("senderSignature");
    canonical_json_v2_bytes(&Value::Object(object))
        .map_err(|_| OrganizerWireErrorV2::new("json", "envelope has no canonical JSON form"))
}

fn parse_recipient(
    value: &Value,
    owner_user_uuid: Uuid,
    key_epoch_id: Uuid,
) -> Result<OrganizerRecipientV2, OrganizerWireErrorV2> {
    let entry = value.as_object().ok_or(OrganizerWireErrorV2::new(
        "json",
        "recipient must be an object",
    ))?;
    require_exact_keys(entry, RECIPIENT_KEYS, "recipient")?;
    let device_uuid = uuid_field(entry, "deviceUuid", "deviceUuid", 4)?;
    let recipient_device_key_id =
        uuid_field(entry, "recipientDeviceKeyId", "recipientDeviceKeyId", 5)?;
    if recipient_device_key_id != device_key_id_v2(&owner_user_uuid, &device_uuid, &key_epoch_id) {
        return Err(OrganizerWireErrorV2::new(
            "recipient_device_key_id",
            "recipientDeviceKeyId is not derived from device/epoch",
        ));
    }

    let ephemeral_public_key_base64_url =
        fixed_base64url_string::<FSCP_V2_DH_PUBLIC_BYTES>(entry, "ephemeralPublicKeyBase64Url")?;
    let kem_ciphertext_base64_url = fixed_base64url_string::<FSCP_V2_ML_KEM_768_CIPHERTEXT_BYTES>(
        entry,
        "kemCiphertextBase64Url",
    )?;
    let salt_base64_url =
        fixed_base64url_string::<ORGANIZER_V2_SALT_BYTES>(entry, "saltBase64Url")?;
    let key_aead_nonce_base64_url = parse_aead(
        entry.get("keyAead"),
        "keyAead",
        "recipient keyAead is missing",
    )?;
    let wrapped_state_key_base64_url = fixed_base64url_string::<
        ORGANIZER_V2_WRAPPED_STATE_KEY_BYTES,
    >(entry, "wrappedStateKeyBase64Url")?;

    let canonical_bytes = canonical_json_v2_bytes(value)
        .map_err(|_| OrganizerWireErrorV2::new("json", "recipient has no canonical JSON form"))?
        .len();

    Ok(OrganizerRecipientV2 {
        device_uuid,
        recipient_device_key_id,
        ephemeral_public_key_base64_url,
        kem_ciphertext_base64_url,
        salt_base64_url,
        key_aead_nonce_base64_url,
        wrapped_state_key_base64_url,
        canonical_bytes,
    })
}

fn parse_aead(
    value: Option<&Value>,
    field: &'static str,
    missing: &'static str,
) -> Result<String, OrganizerWireErrorV2> {
    let value = value.ok_or(OrganizerWireErrorV2::new("aead", missing))?;
    let aead = value
        .as_object()
        .ok_or(OrganizerWireErrorV2::new("aead", "aead must be an object"))?;
    require_exact_keys(aead, AEAD_KEYS, field)?;
    if string_field(aead, "name", "aead name must be a string")? != FSCP_V2_AEAD_NAME {
        return Err(OrganizerWireErrorV2::new(
            "aead",
            "aead.name must be xchacha20-poly1305",
        ));
    }
    fixed_base64url_string::<FSCP_V2_AEAD_NONCE_BYTES>(aead, "nonceBase64Url")
}

fn decode_body_ciphertext(root: &Map<String, Value>) -> Result<Vec<u8>, OrganizerWireErrorV2> {
    let raw = string_field(
        root,
        "ciphertextBase64Url",
        "ciphertextBase64Url must be a string",
    )?;
    let decoded = decode_base64url_strict_v2(raw).map_err(|_| {
        OrganizerWireErrorV2::new("base64url", "ciphertextBase64Url is not base64url")
    })?;
    if decoded.len() < ORGANIZER_V2_MIN_BODY_CIPHER_BYTES {
        return Err(OrganizerWireErrorV2::new(
            "wire_limit",
            "body ciphertext must be at least 16 bytes",
        ));
    }
    if decoded.len() > ORGANIZER_V2_MAX_BODY_CIPHER_BYTES {
        return Err(OrganizerWireErrorV2::new(
            "wire_limit",
            "body ciphertext exceeds 64 KiB",
        ));
    }
    Ok(decoded)
}

fn parse_signing_public_key(
    root: &Map<String, Value>,
) -> Result<SenderSigningPublicKeyV2, OrganizerWireErrorV2> {
    let value = root
        .get("senderSigningPublicKey")
        .ok_or(OrganizerWireErrorV2::new(
            "signature",
            "missing senderSigningPublicKey",
        ))?;
    let object = value.as_object().ok_or(OrganizerWireErrorV2::new(
        "signature",
        "senderSigningPublicKey must be an object",
    ))?;
    require_exact_keys(object, SIGNATURE_KEYS, "senderSigningPublicKey")?;
    let ed25519_public_key =
        fixed_base64url::<FSCP_V2_ED25519_PUBLIC_KEY_BYTES>(object, "ed25519Base64Url")?;
    let ml_dsa_65_public_key = vec_base64url(object, "mlDsa65Base64Url")?;
    if ml_dsa_65_public_key.len() != FSCP_V2_ML_DSA_65_PUBLIC_KEY_BYTES {
        return Err(OrganizerWireErrorV2::new(
            "signature",
            "senderSigningPublicKey.mlDsa65Base64Url must be 1952 bytes",
        ));
    }
    Ok(SenderSigningPublicKeyV2 {
        ed25519_public_key,
        ml_dsa_65_public_key,
    })
}

fn parse_signature(root: &Map<String, Value>) -> Result<SenderSignatureV2, OrganizerWireErrorV2> {
    let value = root
        .get("senderSignature")
        .ok_or(OrganizerWireErrorV2::new(
            "signature",
            "missing senderSignature",
        ))?;
    let object = value.as_object().ok_or(OrganizerWireErrorV2::new(
        "signature",
        "senderSignature must be an object",
    ))?;
    require_exact_keys(object, SIGNATURE_KEYS, "senderSignature")?;
    let ed25519_signature =
        fixed_base64url::<FSCP_V2_ED25519_SIGNATURE_BYTES>(object, "ed25519Base64Url")?;
    let ml_dsa_65_signature = vec_base64url(object, "mlDsa65Base64Url")?;
    if ml_dsa_65_signature.len() != FSCP_V2_ML_DSA_65_SIGNATURE_BYTES {
        return Err(OrganizerWireErrorV2::new(
            "signature",
            "senderSignature.mlDsa65Base64Url must be 3309 bytes",
        ));
    }
    Ok(SenderSignatureV2 {
        ed25519_signature,
        ml_dsa_65_signature,
    })
}

fn require_exact_keys(
    object: &Map<String, Value>,
    allowed: &[&str],
    what: &'static str,
) -> Result<(), OrganizerWireErrorV2> {
    if object.len() != allowed.len() || !object.keys().all(|key| allowed.contains(&key.as_str())) {
        return Err(OrganizerWireErrorV2::new(
            "field_set",
            match what {
                "envelope" => "envelope has unknown or missing fields",
                "recipient" => "recipient has unknown or missing fields",
                "senderSigningPublicKey" => "senderSigningPublicKey has unknown or missing fields",
                "senderSignature" => "senderSignature has unknown or missing fields",
                _ => "object has unknown or missing fields",
            },
        ));
    }
    Ok(())
}

fn string_field<'a>(
    object: &'a Map<String, Value>,
    field: &'static str,
    detail: &'static str,
) -> Result<&'a str, OrganizerWireErrorV2> {
    object
        .get(field)
        .and_then(Value::as_str)
        .ok_or(OrganizerWireErrorV2::new("json", detail))
}

fn integer(
    object: &Map<String, Value>,
    field: &'static str,
    detail: &'static str,
) -> Result<u64, OrganizerWireErrorV2> {
    object
        .get(field)
        .and_then(Value::as_u64)
        .ok_or(OrganizerWireErrorV2::new("json", detail))
}

fn require_lower_uuid(value: &str, field: &'static str) -> Result<(), OrganizerWireErrorV2> {
    match Uuid::parse_str(value) {
        Ok(parsed) if parsed.to_string() == value => Ok(()),
        _ => Err(OrganizerWireErrorV2::new(
            "uuid",
            match field {
                "ownerUserUuid" => "ownerUserUuid must be a lowercase canonical UUID",
                "keyEpochId" => "keyEpochId must be a lowercase canonical UUID",
                "recipientDeviceUuid" => "recipientDeviceUuid must be a lowercase canonical UUID",
                "recipientDeviceKeyId" => "recipientDeviceKeyId must be a lowercase canonical UUID",
                _ => "field must be a lowercase canonical UUID",
            },
        )),
    }
}

fn uuid_field(
    object: &Map<String, Value>,
    field: &'static str,
    what: &'static str,
    version: u8,
) -> Result<Uuid, OrganizerWireErrorV2> {
    let raw = string_field(object, field, "field must be a UUID string")?;
    let parsed = Uuid::parse_str(raw)
        .map_err(|_| OrganizerWireErrorV2::new("uuid", "field is not a UUID"))?;
    if parsed.to_string() != raw {
        return Err(OrganizerWireErrorV2::new(
            "uuid",
            match what {
                "ownerUserUuid" => "ownerUserUuid must be lowercase canonical",
                "keyEpochId" => "keyEpochId must be lowercase canonical",
                "deviceUuid" => "deviceUuid must be lowercase canonical",
                "recipientDeviceKeyId" => "recipientDeviceKeyId must be lowercase canonical",
                _ => "UUID must be lowercase canonical",
            },
        ));
    }
    if parsed.get_version_num() != usize::from(version) {
        return Err(OrganizerWireErrorV2::new(
            "uuid",
            "UUID has the wrong version",
        ));
    }
    Ok(parsed)
}

fn fixed_base64url_string<const N: usize>(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<String, OrganizerWireErrorV2> {
    let raw = string_field(object, field, "base64url field must be a string")?;
    let decoded = decode_base64url_strict_v2(raw)
        .map_err(|_| OrganizerWireErrorV2::new("base64url", "invalid base64url"))?;
    if decoded.len() != N {
        return Err(OrganizerWireErrorV2::new(
            "key_length",
            "base64url field has the wrong decoded length",
        ));
    }
    Ok(raw.to_string())
}

fn fixed_base64url<const N: usize>(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<[u8; N], OrganizerWireErrorV2> {
    let raw = string_field(object, field, "base64url field must be a string")?;
    let decoded = decode_base64url_strict_v2(raw)
        .map_err(|_| OrganizerWireErrorV2::new("base64url", "invalid base64url"))?;
    decoded.try_into().map_err(|_| {
        OrganizerWireErrorV2::new("key_length", "base64url field has the wrong decoded length")
    })
}

fn vec_base64url(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Vec<u8>, OrganizerWireErrorV2> {
    let raw = string_field(object, field, "base64url field must be a string")?;
    decode_base64url_strict_v2(raw)
        .map_err(|_| OrganizerWireErrorV2::new("base64url", "invalid base64url"))
}
