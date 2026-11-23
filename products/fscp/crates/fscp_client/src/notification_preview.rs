//! `NotificationPreviewEnvelope` v1 — build, parse and open, parity with
//! `products/fscp/ts/src/notification_preview.ts`.
//!
//! The preview is a separate compact wire (`fscpnp1:`) for native push: one
//! installation-specific X25519 recipient, HKDF-SHA-256 over the shared secret,
//! XChaCha20-Poly1305 over a padded plaintext, and a detached Ed25519 signature by
//! the sender signing key of the main message wire. Everything that would be
//! ambient in the TS SoT (`now`, ids, RNG) is injected by the caller; this module
//! performs no I/O and reads neither a clock nor an entropy source.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use time::format_description::StaticFormatDescription;
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;
use time::{Duration, OffsetDateTime, UtcOffset};
use uuid::Uuid;

use fscp_core::{WIRE_PREFIX, canonical_json};
use fscp_crypto::NotificationPreviewError as CryptoNotificationPreviewError;
use fscp_crypto::aead::{AeadKey, AeadNonce, encrypt};
use fscp_crypto::base64url;
use fscp_crypto::ed25519::{ED25519_SEED_BYTES, Ed25519Keypair};
use fscp_crypto::open_notification_preview;
use fscp_crypto::random::{SecureRandom, random_bytes};
use fscp_crypto::rke::derive_wrap_key;
use fscp_crypto::x25519::{X25519PublicKey, X25519SecretKey, scalarmult};

use crate::envelope::FscpAead;

/// Wire prefix of the notification preview envelope (`fscpnp1:`).
pub const NOTIFICATION_PREVIEW_WIRE_PREFIX: &str = "fscpnp1:";
/// Envelope version this build emits and accepts.
pub const NOTIFICATION_PREVIEW_VERSION: u8 = 1;
/// Maximum preview length in Unicode code points.
pub const NOTIFICATION_PREVIEW_MAX_CHARS: usize = 120;
/// Maximum `fscpnp1:` wire size in bytes.
pub const NOTIFICATION_PREVIEW_MAX_WIRE_BYTES: usize = 2_700;
/// Maximum envelope lifetime in hours.
pub const NOTIFICATION_PREVIEW_TTL_HOURS: i64 = 24;
/// AAD domain of the preview envelope.
pub const NOTIFICATION_PREVIEW_AAD_DOMAIN: &str = "flora.notifications.message-preview.v1";
/// Signature domain of the preview envelope.
pub const NOTIFICATION_PREVIEW_SIGNATURE_DOMAIN: &str =
    "flora.notifications.message-preview-signature.v1";
/// `aead.name` of the preview body.
pub const NOTIFICATION_PREVIEW_AEAD_NAME: &str = "xchacha20-poly1305";
/// Allowed plaintext sizes after padding.
pub const NOTIFICATION_PREVIEW_PADDING_BUCKETS: [usize; 4] = [128, 256, 512, 768];
/// Frozen wire form of `issuedAt`/`expiresAt`: RFC 3339 in UTC with exactly three
/// fractional digits (`YYYY-MM-DDTHH:MM:SS.sssZ`).
pub(crate) const RFC3339_MILLIS_UTC: StaticFormatDescription =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z");
/// Envelope keys of a v1 wire, sorted — the exact set the parser accepts.
const ENVELOPE_KEYS: [&str; 17] = [
    "aead",
    "ciphertextBase64Url",
    "conversationUuid",
    "ephemeralPublicKeyBase64Url",
    "expiresAt",
    "issuedAt",
    "previewId",
    "previewKeyId",
    "recipientInstallationUuid",
    "recipientUserUuid",
    "saltBase64Url",
    "senderSignatureBase64Url",
    "senderSigningPublicKeyBase64Url",
    "senderUserUuid",
    "version",
    "wireMessageUuid",
    "wireSha256Base64Url",
];
/// Envelope string fields (`version` and `aead` are checked separately).
const ENVELOPE_STRING_FIELDS: [&str; 15] = [
    "ciphertextBase64Url",
    "conversationUuid",
    "ephemeralPublicKeyBase64Url",
    "expiresAt",
    "issuedAt",
    "previewId",
    "previewKeyId",
    "recipientInstallationUuid",
    "recipientUserUuid",
    "saltBase64Url",
    "senderSignatureBase64Url",
    "senderSigningPublicKeyBase64Url",
    "senderUserUuid",
    "wireMessageUuid",
    "wireSha256Base64Url",
];

/// `NotificationPreviewKind` — lowercase JSON union of the TS SoT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotificationPreviewKind {
    Text,
    Photo,
    Voice,
    Video,
    Mixed,
}

impl NotificationPreviewKind {
    /// Wire string of the kind.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Photo => "photo",
            Self::Voice => "voice",
            Self::Video => "video",
            Self::Mixed => "mixed",
        }
    }

    /// Parse a wire string, rejecting every unknown kind.
    #[must_use]
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "text" => Some(Self::Text),
            "photo" => Some(Self::Photo),
            "voice" => Some(Self::Voice),
            "video" => Some(Self::Video),
            "mixed" => Some(Self::Mixed),
            _ => None,
        }
    }
}

/// `NotificationPreviewEnvelopeV1` — exact camelCase wire shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationPreviewEnvelope {
    pub version: u8,
    pub preview_id: String,
    pub wire_message_uuid: String,
    pub wire_sha256_base64_url: String,
    pub conversation_uuid: String,
    pub sender_user_uuid: String,
    pub recipient_user_uuid: String,
    pub recipient_installation_uuid: String,
    pub preview_key_id: String,
    pub issued_at: String,
    pub expires_at: String,
    pub ephemeral_public_key_base64_url: String,
    pub salt_base64_url: String,
    pub aead: FscpAead,
    pub ciphertext_base64_url: String,
    pub sender_signing_public_key_base64_url: String,
    pub sender_signature_base64_url: String,
}

/// Opened preview plaintext.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationPreviewPlaintext {
    pub preview: String,
    pub kind: NotificationPreviewKind,
}

/// Fields of the AAD line, in the order the SoT joins them.
#[derive(Debug, Clone, Copy)]
pub struct NotificationPreviewAadFields<'a> {
    pub preview_id: &'a str,
    pub wire_message_uuid: &'a str,
    pub wire_sha256_base64_url: &'a str,
    pub conversation_uuid: &'a str,
    pub sender_user_uuid: &'a str,
    pub recipient_user_uuid: &'a str,
    pub recipient_installation_uuid: &'a str,
    pub preview_key_id: &'a str,
    pub issued_at: &'a str,
    pub expires_at: &'a str,
}

/// `notificationPreviewAadLine`: domain, lowercased ids, wire digest and timestamps.
#[must_use]
pub fn notification_preview_aad_line(fields: &NotificationPreviewAadFields<'_>) -> String {
    [
        NOTIFICATION_PREVIEW_AAD_DOMAIN,
        &fields.preview_id.to_lowercase(),
        &fields.wire_message_uuid.to_lowercase(),
        fields.wire_sha256_base64_url,
        &fields.conversation_uuid.to_lowercase(),
        &fields.sender_user_uuid.to_lowercase(),
        &fields.recipient_user_uuid.to_lowercase(),
        &fields.recipient_installation_uuid.to_lowercase(),
        &fields.preview_key_id.to_lowercase(),
        fields.issued_at,
        fields.expires_at,
    ]
    .join(" | ")
}

// ── Errors ────────────────────────────────────────────────────────────────────

/// Failure parsing or opening a `fscpnp1:` envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotificationPreviewError {
    /// Wire does not start with `fscpnp1:`.
    #[error("notification preview: unsupported wire prefix")]
    UnsupportedPrefix,
    /// Wire exceeds [`NOTIFICATION_PREVIEW_MAX_WIRE_BYTES`].
    #[error("notification preview: wire exceeds the size limit")]
    WireTooLarge,
    /// Wire is not base64url of a JSON object, or the AEAD plaintext is malformed.
    #[error("notification preview: malformed envelope")]
    Malformed,
    /// Key set, version or `aead` shape is not the frozen v1 shape.
    #[error("notification preview: unsupported envelope shape")]
    Shape,
    /// A field that must be a JSON string is not one.
    #[error("notification preview: {field} must be a string")]
    FieldNotString {
        /// Offending field name.
        field: &'static str,
    },
    /// Envelope is addressed to another user, installation or preview key.
    #[error("notification preview: recipient binding mismatch")]
    Binding,
    /// Envelope names another sender signing key than the expected one.
    #[error("notification preview: sender signing key mismatch")]
    SenderSigningKeyMismatch,
    /// Envelope is outside its validity window.
    #[error("notification preview: envelope is expired or has invalid timestamps")]
    Expired,
    /// Detached sender signature did not verify.
    #[error("notification preview: invalid sender signature")]
    Signature,
    /// Preview ciphertext did not decrypt.
    #[error("notification preview: preview ciphertext did not decrypt")]
    Decrypt,
}

/// Failure building a `fscpnp1:` envelope.
#[derive(Debug, thiserror::Error)]
pub enum NotificationPreviewBuildError {
    /// The main wire does not start with `fscp1:`.
    #[error("notification preview: main wire is not FSCP v1")]
    MainWireNotFscpV1,
    /// The main wire is not base64url of a JSON object.
    #[error("notification preview: malformed main wire")]
    MainWireMalformed,
    /// The main wire has no non-empty string under `field`.
    #[error("notification preview: main wire has no {field}")]
    MainWireMissing {
        /// Missing metadata field.
        field: &'static str,
    },
    /// `senderSigningPrivateKey` cannot yield an Ed25519 seed.
    #[error("notification preview: sender signing public key is unavailable")]
    SigningKeyUnavailable,
    /// The provided signing key is not the one bound to the main wire.
    #[error("notification preview: signing key does not match the main message wire")]
    SigningKeyMismatch,
    /// `issuedAt` is not an RFC 3339 timestamp.
    #[error("notification preview: invalid issuedAt")]
    InvalidIssuedAt,
    /// The padded plaintext does not fit the largest bucket.
    #[error("notification preview: plaintext exceeds padding buckets")]
    PlaintextTooLarge,
    /// The encrypted envelope exceeds the wire limit.
    #[error("notification preview: encrypted envelope exceeds the wire limit")]
    WireTooLarge,
    /// No preview id was supplied for a retained target.
    #[error("notification preview bundle: no preview id for target {index}")]
    MissingPreviewId {
        /// Position among the retained targets.
        index: usize,
    },
    /// A crypto primitive refused the input.
    #[error("notification preview: crypto primitive failed: {0}")]
    Crypto(#[from] fscp_crypto::CryptoError),
    /// The HKDF step failed.
    #[error("notification preview: HKDF failed: {0}")]
    Kdf(#[from] fscp_crypto::rke::RkeError),
    /// JSON serialization failed.
    #[error("notification preview: serialization failed: {0}")]
    Serialize(#[from] serde_json::Error),
}

// ── Plaintext helpers ────────────────────────────────────────────────────────

/// ECMAScript `String.prototype.trim` whitespace set (WhiteSpace + LineTerminator).
pub(crate) const fn is_js_trim_whitespace(value: char) -> bool {
    matches!(
        value,
        '\u{0009}'..='\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}' | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    )
}

/// `truncatePreview`: controls to spaces, JS-compatible trim, code-point limit.
#[must_use]
pub fn truncate_notification_preview(value: &str) -> String {
    let normalized: String = value
        .chars()
        .map(|c| {
            if matches!(c, '\u{0000}'..='\u{001F}' | '\u{007F}') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let trimmed = normalized.trim_matches(is_js_trim_whitespace);
    if trimmed.chars().count() <= NOTIFICATION_PREVIEW_MAX_CHARS {
        return trimmed.to_string();
    }
    let mut truncated: String = trimmed
        .chars()
        .take(NOTIFICATION_PREVIEW_MAX_CHARS - 1)
        .collect();
    truncated.push('…');
    truncated
}

/// Padded plaintext JSON: `{ preview, kind, pad }` sized to a padding bucket.
fn padded_plaintext_json(
    preview: &str,
    kind: NotificationPreviewKind,
) -> Result<String, NotificationPreviewBuildError> {
    let preview = truncate_notification_preview(preview);
    let base = serde_json::to_string(&PaddedPlaintext {
        preview: &preview,
        kind,
        pad: String::new(),
    })?;
    let base_len = base.len();
    let bucket = NOTIFICATION_PREVIEW_PADDING_BUCKETS
        .iter()
        .copied()
        .find(|size| *size >= base_len)
        .ok_or(NotificationPreviewBuildError::PlaintextTooLarge)?;
    Ok(serde_json::to_string(&PaddedPlaintext {
        preview: &preview,
        kind,
        pad: " ".repeat(bucket - base_len),
    })?)
}

/// Plaintext wire shape; field order matches `JSON.stringify` of the SoT.
#[derive(Serialize)]
struct PaddedPlaintext<'a> {
    preview: &'a str,
    kind: NotificationPreviewKind,
    pad: String,
}

// ── Main wire metadata ───────────────────────────────────────────────────────

struct MainWireMetadata {
    message_uuid: String,
    conversation_uuid: String,
    sender_user_uuid: String,
    sender_signing_public_key_base64_url: String,
}

fn read_main_wire_metadata(wire: &str) -> Result<MainWireMetadata, NotificationPreviewBuildError> {
    let inner = wire
        .strip_prefix(WIRE_PREFIX)
        .ok_or(NotificationPreviewBuildError::MainWireNotFscpV1)?;
    let json =
        base64url::decode(inner).map_err(|_| NotificationPreviewBuildError::MainWireMalformed)?;
    let value: Value = serde_json::from_slice(&json)
        .map_err(|_| NotificationPreviewBuildError::MainWireMalformed)?;
    let object = value
        .as_object()
        .ok_or(NotificationPreviewBuildError::MainWireMalformed)?;
    Ok(MainWireMetadata {
        message_uuid: read_metadata_field(object, "messageUuid")?,
        conversation_uuid: read_metadata_field(object, "conversationUuid")?,
        sender_user_uuid: read_metadata_field(object, "senderUserUuid")?,
        sender_signing_public_key_base64_url: read_metadata_field(
            object,
            "senderSigningPublicKeyBase64Url",
        )?,
    })
}

fn read_metadata_field(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<String, NotificationPreviewBuildError> {
    object
        .get(field)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or(NotificationPreviewBuildError::MainWireMissing { field })
}

// ── Build ────────────────────────────────────────────────────────────────────

/// Deterministic material reserved for generated golden vectors.
#[derive(Debug, Clone, Copy)]
pub struct NotificationPreviewVectorOverrides {
    pub ephemeral_secret: [u8; 32],
    pub salt: [u8; 32],
    pub nonce: [u8; 24],
}

/// Inputs of [`build_notification_preview_envelope`].
#[derive(Debug, Clone)]
pub struct BuildNotificationPreviewParams<'a> {
    pub message_wire: &'a str,
    pub recipient_user_uuid: Uuid,
    pub recipient_installation_uuid: Uuid,
    pub preview_key_id: Uuid,
    pub recipient_preview_public_key: [u8; 32],
    /// libsodium secret key: first 32 bytes are the Ed25519 seed.
    pub sender_signing_private_key: &'a [u8],
    pub preview: &'a str,
    pub kind: NotificationPreviewKind,
    /// Injected `previewId` (the SoT draws it from `floraNewUuid`).
    pub preview_id: Uuid,
    /// Injected `issuedAt`; `expiresAt` is `issuedAt + 24h`.
    pub issued_at: &'a str,
    pub vector_overrides: Option<NotificationPreviewVectorOverrides>,
}

/// `buildNotificationPreviewEnvelope`: signed, padded, installation-bound preview.
///
/// # Errors
///
/// [`NotificationPreviewBuildError`] for a main wire without the required metadata,
/// a signing key that is not the one bound to the wire, an invalid `issuedAt`, a
/// plaintext that outgrows the buckets, and any failing crypto primitive.
pub fn build_notification_preview_envelope<R>(
    rng: &mut R,
    params: &BuildNotificationPreviewParams<'_>,
) -> Result<String, NotificationPreviewBuildError>
where
    R: SecureRandom + ?Sized,
{
    let metadata = read_main_wire_metadata(params.message_wire)?;

    let seed: [u8; ED25519_SEED_BYTES] = params
        .sender_signing_private_key
        .get(..ED25519_SEED_BYTES)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(NotificationPreviewBuildError::SigningKeyUnavailable)?;
    let signing_keypair = Ed25519Keypair::from_seed(&seed);
    let signing_public_key_base64_url = base64url::encode(signing_keypair.public_key().as_bytes());
    if signing_public_key_base64_url != metadata.sender_signing_public_key_base64_url {
        return Err(NotificationPreviewBuildError::SigningKeyMismatch);
    }

    let issued_at = OffsetDateTime::parse(params.issued_at, &Rfc3339)
        .map_err(|_| NotificationPreviewBuildError::InvalidIssuedAt)?
        .to_offset(UtcOffset::UTC);
    // The formatter only rejects a timestamp that cannot carry the frozen shape;
    // fold that into `InvalidIssuedAt` rather than widen the public error enum.
    let expires_at = (issued_at + Duration::hours(NOTIFICATION_PREVIEW_TTL_HOURS))
        .format(RFC3339_MILLIS_UTC)
        .map_err(|_| NotificationPreviewBuildError::InvalidIssuedAt)?;

    let wire_sha256_base64_url =
        base64url::encode(Sha256::digest(params.message_wire.as_bytes()).as_slice());

    let preview_id = params.preview_id.to_string();
    let wire_message_uuid = metadata.message_uuid.to_lowercase();
    let conversation_uuid = metadata.conversation_uuid.to_lowercase();
    let sender_user_uuid = metadata.sender_user_uuid.to_lowercase();
    let recipient_user_uuid = params.recipient_user_uuid.to_string();
    let recipient_installation_uuid = params.recipient_installation_uuid.to_string();
    let preview_key_id = params.preview_key_id.to_string();

    let aad = notification_preview_aad_line(&NotificationPreviewAadFields {
        preview_id: &preview_id,
        wire_message_uuid: &wire_message_uuid,
        wire_sha256_base64_url: &wire_sha256_base64_url,
        conversation_uuid: &conversation_uuid,
        sender_user_uuid: &sender_user_uuid,
        recipient_user_uuid: &recipient_user_uuid,
        recipient_installation_uuid: &recipient_installation_uuid,
        preview_key_id: &preview_key_id,
        issued_at: params.issued_at,
        expires_at: &expires_at,
    });

    let ephemeral_secret = X25519SecretKey::from_bytes(params.vector_overrides.map_or_else(
        || random_bytes::<32, R>(rng),
        |overrides| Ok(overrides.ephemeral_secret),
    )?);
    let salt = params.vector_overrides.map_or_else(
        || random_bytes::<32, R>(rng),
        |overrides| Ok(overrides.salt),
    )?;
    let shared_secret = scalarmult(
        &ephemeral_secret,
        &X25519PublicKey::from_bytes(params.recipient_preview_public_key),
    )?;
    let wrap_key = derive_wrap_key(&shared_secret, &salt, &aad)?;
    let key = AeadKey::from_bytes(*wrap_key);
    let nonce = AeadNonce::from_bytes(params.vector_overrides.map_or_else(
        || random_bytes::<24, R>(rng),
        |overrides| Ok(overrides.nonce),
    )?);

    let plaintext = padded_plaintext_json(params.preview, params.kind)?;
    let ciphertext = encrypt(&key, &nonce, Some(aad.as_bytes()), plaintext.as_bytes())?;

    let mut envelope = NotificationPreviewEnvelope {
        version: NOTIFICATION_PREVIEW_VERSION,
        preview_id,
        wire_message_uuid,
        wire_sha256_base64_url,
        conversation_uuid,
        sender_user_uuid,
        recipient_user_uuid,
        recipient_installation_uuid,
        preview_key_id,
        issued_at: params.issued_at.to_string(),
        expires_at,
        ephemeral_public_key_base64_url: base64url::encode(
            ephemeral_secret.public_key().as_bytes(),
        ),
        salt_base64_url: base64url::encode(&salt),
        aead: FscpAead {
            name: NOTIFICATION_PREVIEW_AEAD_NAME.to_string(),
            nonce_base64_url: base64url::encode(nonce.as_bytes()),
        },
        ciphertext_base64_url: base64url::encode(&ciphertext),
        sender_signing_public_key_base64_url: signing_public_key_base64_url,
        sender_signature_base64_url: String::new(),
    };

    let signing_payload = signature_payload(&envelope)?;
    let signature = signing_keypair.sign_detached(signing_payload.as_bytes());
    envelope.sender_signature_base64_url = base64url::encode(signature.as_bytes());

    let wire = format!(
        "{NOTIFICATION_PREVIEW_WIRE_PREFIX}{}",
        base64url::encode(serde_json::to_string(&envelope)?.as_bytes())
    );
    if wire.len() > NOTIFICATION_PREVIEW_MAX_WIRE_BYTES {
        return Err(NotificationPreviewBuildError::WireTooLarge);
    }
    Ok(wire)
}

/// `signaturePayload`: domain + canonical JSON of the envelope without its signature.
fn signature_payload(
    envelope: &NotificationPreviewEnvelope,
) -> Result<String, NotificationPreviewBuildError> {
    let mut value = serde_json::to_value(envelope)?;
    if let Value::Object(map) = &mut value {
        map.remove("senderSignatureBase64Url");
    }
    Ok(format!(
        "{NOTIFICATION_PREVIEW_SIGNATURE_DOMAIN} | {}",
        canonical_json(&value)
    ))
}

/// One device that receives a preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationPreviewBundleTarget {
    pub installation_uuid: Uuid,
    pub preview_key_id: Uuid,
    pub public_key_base64_url: String,
    pub protocol_version: u8,
}

/// One built preview of a bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationPreviewBundleEntry {
    pub installation_uuid: Uuid,
    pub preview_key_id: Uuid,
    pub envelope: String,
}

/// Inputs of [`build_notification_preview_bundle`].
#[derive(Debug, Clone)]
pub struct BuildNotificationPreviewBundleParams<'a> {
    pub message_wire: &'a str,
    pub recipient_user_uuid: Uuid,
    pub sender_signing_private_key: &'a [u8],
    pub preview: &'a str,
    pub kind: NotificationPreviewKind,
    pub issued_at: &'a str,
    pub targets: &'a [NotificationPreviewBundleTarget],
    /// One id per retained target, in target order (the SoT draws them from `floraNewUuid`).
    pub preview_ids: &'a [Uuid],
}

/// `buildNotificationPreviewBundle`: v1 targets only, at most eight, one wire each.
///
/// # Errors
///
/// [`NotificationPreviewBuildError::MissingPreviewId`] when `preview_ids` is
/// shorter than the retained targets; otherwise any
/// [`build_notification_preview_envelope`] failure.
pub fn build_notification_preview_bundle<R>(
    rng: &mut R,
    params: &BuildNotificationPreviewBundleParams<'_>,
) -> Result<Vec<NotificationPreviewBundleEntry>, NotificationPreviewBuildError>
where
    R: SecureRandom + ?Sized,
{
    let retained: Vec<&NotificationPreviewBundleTarget> = params
        .targets
        .iter()
        .filter(|target| target.protocol_version == NOTIFICATION_PREVIEW_VERSION)
        .take(8)
        .collect();
    let mut entries = Vec::with_capacity(retained.len());
    for (index, target) in retained.into_iter().enumerate() {
        let preview_id = *params
            .preview_ids
            .get(index)
            .ok_or(NotificationPreviewBuildError::MissingPreviewId { index })?;
        let key_bytes = base64url::decode(&target.public_key_base64_url)?;
        let public_key = X25519PublicKey::from_slice(&key_bytes)?;
        let envelope = build_notification_preview_envelope(
            rng,
            &BuildNotificationPreviewParams {
                message_wire: params.message_wire,
                recipient_user_uuid: params.recipient_user_uuid,
                recipient_installation_uuid: target.installation_uuid,
                preview_key_id: target.preview_key_id,
                recipient_preview_public_key: *public_key.as_bytes(),
                sender_signing_private_key: params.sender_signing_private_key,
                preview: params.preview,
                kind: params.kind,
                preview_id,
                issued_at: params.issued_at,
                vector_overrides: None,
            },
        )?;
        entries.push(NotificationPreviewBundleEntry {
            installation_uuid: target.installation_uuid,
            preview_key_id: target.preview_key_id,
            envelope,
        });
    }
    Ok(entries)
}

// ── Parse ────────────────────────────────────────────────────────────────────

/// `parseNotificationPreviewEnvelope`: strict `fscpnp1:` envelope parser.
///
/// Rejects an unknown wire prefix, an oversized wire, non-base64url/non-object
/// JSON, any key set other than the frozen 17, a `version` other than `1`, an
/// `aead` object that is not exactly `{ name, nonceBase64Url }` with the frozen
/// name, and any field that is not a JSON string. No value is coerced.
///
/// # Errors
///
/// [`NotificationPreviewError::Shape`] for an unknown/missing key, a bad version
/// or a bad `aead` shape; [`NotificationPreviewError::FieldNotString`] for a
/// mistyped field; the prefix/size/malformed variants for wire-level damage.
pub fn parse_notification_preview_envelope(
    wire: &str,
) -> Result<NotificationPreviewEnvelope, NotificationPreviewError> {
    let inner = wire
        .strip_prefix(NOTIFICATION_PREVIEW_WIRE_PREFIX)
        .ok_or(NotificationPreviewError::UnsupportedPrefix)?;
    if wire.len() > NOTIFICATION_PREVIEW_MAX_WIRE_BYTES {
        return Err(NotificationPreviewError::WireTooLarge);
    }
    let json = base64url::decode(inner).map_err(|_| NotificationPreviewError::Malformed)?;
    let value: Value =
        serde_json::from_slice(&json).map_err(|_| NotificationPreviewError::Malformed)?;
    let Some(object) = value.as_object() else {
        return Err(NotificationPreviewError::Malformed);
    };

    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    if keys.as_slice() != ENVELOPE_KEYS.as_slice()
        || object.get("version").and_then(Value::as_u64)
            != Some(u64::from(NOTIFICATION_PREVIEW_VERSION))
    {
        return Err(NotificationPreviewError::Shape);
    }

    let Some(aead) = object.get("aead").and_then(Value::as_object) else {
        return Err(NotificationPreviewError::Shape);
    };
    let mut aead_keys: Vec<&str> = aead.keys().map(String::as_str).collect();
    aead_keys.sort_unstable();
    if aead_keys.as_slice() != ["name", "nonceBase64Url"].as_slice()
        || aead.get("name").and_then(Value::as_str) != Some(NOTIFICATION_PREVIEW_AEAD_NAME)
    {
        return Err(NotificationPreviewError::Shape);
    }
    if aead.get("nonceBase64Url").and_then(Value::as_str).is_none() {
        return Err(NotificationPreviewError::FieldNotString {
            field: "aead.nonceBase64Url",
        });
    }

    for field in ENVELOPE_STRING_FIELDS {
        if object.get(field).and_then(Value::as_str).is_none() {
            return Err(NotificationPreviewError::FieldNotString { field });
        }
    }

    serde_json::from_value(value).map_err(|_| NotificationPreviewError::Malformed)
}

// ── Open ─────────────────────────────────────────────────────────────────────

/// Inputs of [`open_notification_preview_envelope`].
#[derive(Debug, Clone, Copy)]
pub struct OpenNotificationPreviewParams<'a> {
    pub wire: &'a str,
    pub recipient_user_uuid: Uuid,
    pub recipient_installation_uuid: Uuid,
    pub preview_key_id: Uuid,
    pub recipient_preview_private_key: &'a [u8; 32],
    /// When set, the envelope must name exactly this sender signing key.
    pub expected_sender_signing_public_key_base64_url: Option<&'a str>,
    /// Injected wall clock; the caller owns it.
    pub now: OffsetDateTime,
}

/// `openNotificationPreviewEnvelope`: bind, verify, decrypt, validate plaintext.
///
/// The binding check runs on the parsed envelope (recipient user, installation and
/// preview key), then the optional expected sender key, then the crypto layer
/// checks timestamps, the detached signature, the KDF/AEAD and the plaintext
/// fields (`kind`, `pad`, `preview` — exactly those three, spaces-only padding,
/// at most 120 code points).
///
/// # Errors
///
/// [`NotificationPreviewError::Binding`] for another installation/key,
/// [`NotificationPreviewError::SenderSigningKeyMismatch`] for an unexpected
/// signer, [`NotificationPreviewError::Expired`], [`NotificationPreviewError::Signature`],
/// [`NotificationPreviewError::Decrypt`], or a parse error.
pub fn open_notification_preview_envelope(
    params: &OpenNotificationPreviewParams<'_>,
) -> Result<NotificationPreviewPlaintext, NotificationPreviewError> {
    let envelope = parse_notification_preview_envelope(params.wire)?;
    if envelope.recipient_user_uuid.to_lowercase() != params.recipient_user_uuid.to_string()
        || envelope.recipient_installation_uuid.to_lowercase()
            != params.recipient_installation_uuid.to_string()
        || envelope.preview_key_id.to_lowercase() != params.preview_key_id.to_string()
    {
        return Err(NotificationPreviewError::Binding);
    }
    if let Some(expected) = params.expected_sender_signing_public_key_base64_url
        && envelope.sender_signing_public_key_base64_url != expected
    {
        return Err(NotificationPreviewError::SenderSigningKeyMismatch);
    }

    let opened = open_notification_preview(
        params.wire,
        params.recipient_user_uuid,
        params.recipient_installation_uuid,
        params.preview_key_id,
        params.recipient_preview_private_key,
        params.now,
    )
    .map_err(map_crypto_error)?;

    let kind = NotificationPreviewKind::from_wire(&opened.kind)
        .ok_or(NotificationPreviewError::Malformed)?;
    Ok(NotificationPreviewPlaintext {
        preview: opened.preview,
        kind,
    })
}

const fn map_crypto_error(error: CryptoNotificationPreviewError) -> NotificationPreviewError {
    match error {
        CryptoNotificationPreviewError::Malformed => NotificationPreviewError::Malformed,
        CryptoNotificationPreviewError::Binding => NotificationPreviewError::Binding,
        CryptoNotificationPreviewError::Expired => NotificationPreviewError::Expired,
        CryptoNotificationPreviewError::Signature => NotificationPreviewError::Signature,
        CryptoNotificationPreviewError::Decrypt => NotificationPreviewError::Decrypt,
    }
}

#[cfg(test)]
mod padding_tests {
    use super::*;

    #[test]
    fn padding_fills_the_first_bucket_exactly() {
        let cases = [
            ("test".to_string(), NotificationPreviewKind::Text, 128_usize),
            (
                "a".repeat(NOTIFICATION_PREVIEW_MAX_CHARS),
                NotificationPreviewKind::Text,
                256,
            ),
            (
                "字".repeat(NOTIFICATION_PREVIEW_MAX_CHARS),
                NotificationPreviewKind::Photo,
                512,
            ),
            (
                "😀".repeat(NOTIFICATION_PREVIEW_MAX_CHARS),
                NotificationPreviewKind::Mixed,
                768,
            ),
        ];
        for (preview, kind, bucket) in cases {
            let json = padded_plaintext_json(&preview, kind).expect("preview fits a bucket");
            assert_eq!(
                json.len(),
                bucket,
                "{} bytes of preview must fill the {bucket}-byte bucket",
                preview.len()
            );
            let value: Value = serde_json::from_str(&json).expect("padded plaintext is json");
            assert_eq!(
                value
                    .as_object()
                    .expect("plaintext is an object")
                    .keys()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
                ["preview", "kind", "pad"],
                "field order matches JSON.stringify of the SoT"
            );
            assert_eq!(
                value["preview"].as_str().expect("preview"),
                truncate_notification_preview(&preview)
            );
            assert_eq!(value["kind"].as_str().expect("kind"), kind.as_str());
            let pad = value["pad"].as_str().expect("pad");
            assert!(
                pad.bytes().all(|byte| byte == b' '),
                "pad must be spaces only"
            );
            assert!(
                !pad.is_empty(),
                "every bucket has room for at least one padding byte"
            );
        }
    }

    #[test]
    fn the_smallest_preview_still_takes_the_smallest_bucket() {
        let json =
            padded_plaintext_json("", NotificationPreviewKind::Voice).expect("empty preview");
        assert_eq!(json.len(), 128);
        let value: Value = serde_json::from_str(&json).expect("padded plaintext is json");
        assert_eq!(value["preview"].as_str().expect("preview"), "");
    }
}
