//! FSCP-ORG v1 chat organizer state — one self-encrypted `fscporg1:` blob per
//! account, byte parity with `products/fscp/ts/src/chat_organizer.ts`.
//!
//! Folders, archive and mute are private user data: the server (module
//! `flora-chat-organizer`) stores the opaque wire plus its revision and learns
//! neither folder names nor membership nor which chats are archived. The
//! envelope reuses the frozen FSCP v1 primitives under its own domains:
//!
//! - the plaintext state is compact JSON, padded to the length bucket
//!   ([`crate::envelope::pad_plaintext_json_v1`]) and sealed with a random
//!   32-byte `stateKey` under `flora.messaging.chat-organizer.v1`;
//! - `stateKey` is wrapped self-RKE (`x25519-hkdf-xchacha20poly1305`) to the
//!   owner's own agreement public key under
//!   `flora.messaging.chat-organizer-key-envelope.v1` — the same key material
//!   the owner's devices reach through backup/login handoff;
//! - the envelope is signed Ed25519 over
//!   `flora.messaging.chat-organizer-signature.v1 | canonicalJson(envelope)`;
//! - `revision` and `keyEpochId` are bound by both AAD lines, so a ciphertext
//!   of one revision cannot be replayed as another; a full rollback to an older
//!   revision is caught by comparing against the locally cached revision.
//!
//! Determinism comes from injected inputs: this crate never reads an ambient
//! clock or entropy source, so the RNG and the timestamps are parameters.
//! Server-side structural validation lives in `fscp_core::organizer`; this
//! module is the I/O-free client surface.

use std::collections::{BTreeMap, HashSet};

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use uuid::Uuid;

use fscp_core::{
    BOOTSTRAP_KEY_EPOCH_ID, ORGANIZER_WIRE_PREFIX, agreement_public_key_id, canonical_json,
};
use fscp_crypto::aad::AAD_SEPARATOR;
use fscp_crypto::aead::{
    AeadKey, AeadNonce, XCHACHA20_POLY1305_KEY_BYTES, XCHACHA20_POLY1305_NONCE_BYTES, decrypt,
    encrypt,
};
use fscp_crypto::base64url;
use fscp_crypto::ed25519::{
    ED25519_SEED_BYTES, Ed25519Keypair, Ed25519PublicKey, Ed25519Signature, verify_detached,
};
use fscp_crypto::random::{SecureRandom, random_bytes};
use fscp_crypto::rke::{
    RKE_AEAD_NAME, RKE_ALGORITHM, RKE_EPHEMERAL_KEY_BYTES, RKE_SALT_BYTES, RKE_VERSION,
    unwrap_message_key, wrap_message_key,
};
use fscp_crypto::x25519::{X25519PublicKey, X25519SecretKey};

use crate::envelope::{
    BODY_AEAD_NAME, FscpAead, FscpRecipientKeyEnvelopeWire, pad_plaintext_json_v1,
};
use crate::error::{FscpDecryptError, FscpDecryptFailureCategory};

// ── Constants ────────────────────────────────────────────────────────────────

/// Envelope `version` this build emits and accepts.
pub const FSCP_ORGANIZER_WIRE_VERSION: u8 = 1;
/// Signature domain of the canonical organizer payload.
pub const ORGANIZER_SIGNATURE_DOMAIN: &str = "flora.messaging.chat-organizer-signature.v1";
/// AAD domain of the organizer state body (parallel of `flora.messaging.message.v1`).
pub const ORGANIZER_STATE_AAD_DOMAIN_V1: &str = "flora.messaging.chat-organizer.v1";
/// AAD domain of the organizer key envelope (parallel of the DM RKE domain).
pub const ORGANIZER_KEY_ENVELOPE_AAD_DOMAIN_V1: &str =
    "flora.messaging.chat-organizer-key-envelope.v1";
/// Maximum number of plaintext entities (folders/groups) of one state.
pub const FSCP_ORGANIZER_MAX_ENTITIES: usize = 64;
/// Maximum entity label length in UTF-16 code units, as `String.prototype.slice` counts.
pub const FSCP_ORGANIZER_LABEL_MAX: usize = 80;
/// `type` of the plaintext state.
pub const FSCP_ORGANIZER_STATE_TYPE: &str = "chat-organizer";
/// `version` of the plaintext state.
pub const FSCP_ORGANIZER_STATE_VERSION: u8 = 1;

// ── AAD lines ────────────────────────────────────────────────────────────────

/// Fields of [`organizer_state_aad_line`].
#[derive(Debug, Clone, Copy)]
pub struct OrganizerStateAadParams<'a> {
    /// Envelope `ownerUserUuid`.
    pub owner_user_uuid: &'a str,
    /// Envelope `keyEpochId`.
    pub key_epoch_id: &'a str,
    /// Envelope `revision`.
    pub revision: u64,
    /// Envelope `updatedAt`, copied exactly as it appears on the wire.
    pub updated_at: &'a str,
}

/// `organizerStateAadLine`: `flora.messaging.chat-organizer.v1` + lowercased ids.
///
/// Lowercasing mirrors the TS SoT (`toLowerCase()` per identifier); `updatedAt`
/// is copied verbatim because it is not an identifier.
#[must_use]
pub fn organizer_state_aad_line(params: &OrganizerStateAadParams<'_>) -> String {
    let mut line = String::from(ORGANIZER_STATE_AAD_DOMAIN_V1);
    for field in [params.owner_user_uuid, params.key_epoch_id] {
        line.push_str(AAD_SEPARATOR);
        line.push_str(&field.to_lowercase());
    }
    line.push_str(AAD_SEPARATOR);
    line.push_str(&params.revision.to_string());
    line.push_str(AAD_SEPARATOR);
    line.push_str(params.updated_at);
    line
}

/// Fields of [`organizer_key_envelope_aad_line`].
#[derive(Debug, Clone, Copy)]
pub struct OrganizerKeyEnvelopeAadParams<'a> {
    /// Envelope `ownerUserUuid`.
    pub owner_user_uuid: &'a str,
    /// Envelope `keyEpochId`.
    pub key_epoch_id: &'a str,
    /// Envelope `revision`.
    pub revision: u64,
    /// `keyEnvelope.recipientAgreementPublicKeyId`.
    pub recipient_agreement_public_key_id: &'a str,
}

/// `organizerKeyEnvelopeAadLine`: `flora.messaging.chat-organizer-key-envelope.v1`.
///
/// Every component is an identifier, so every component is lowercased.
#[must_use]
pub fn organizer_key_envelope_aad_line(params: &OrganizerKeyEnvelopeAadParams<'_>) -> String {
    let mut line = String::from(ORGANIZER_KEY_ENVELOPE_AAD_DOMAIN_V1);
    for field in [params.owner_user_uuid, params.key_epoch_id] {
        line.push_str(AAD_SEPARATOR);
        line.push_str(&field.to_lowercase());
    }
    line.push_str(AAD_SEPARATOR);
    line.push_str(&params.revision.to_string());
    line.push_str(AAD_SEPARATOR);
    line.push_str(&params.recipient_agreement_public_key_id.to_lowercase());
    line
}

// ── Plaintext model ──────────────────────────────────────────────────────────

/// `FscpOrganizerEntityKind` — the only entity kinds v1 knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FscpOrganizerEntityKind {
    /// A user folder (`memberPeerUuids` / `memberConversationUuids`).
    Folder,
    /// A group label.
    Group,
}

impl FscpOrganizerEntityKind {
    /// Wire spelling of the kind (`"folder"` / `"group"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::Group => "group",
        }
    }

    /// Parse a wire spelling; unknown kinds are dropped by normalisation.
    #[must_use]
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "folder" => Some(Self::Folder),
            "group" => Some(Self::Group),
            _ => None,
        }
    }
}

/// `avatarUri`: the TS model distinguishes an absent field from an explicit `null`.
///
/// `undefined` is not representable in JSON, so the tri-state is modelled
/// explicitly instead of collapsing `null` into "absent".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum FscpOrganizerAvatarUri {
    /// Field absent (`undefined` in TS).
    #[default]
    Absent,
    /// Explicit JSON `null`.
    Null,
    /// Any string, including the empty one (the TS SoT keeps it verbatim).
    Uri(String),
}

impl FscpOrganizerAvatarUri {
    /// Whether the field is absent (and therefore not serialised).
    #[must_use]
    pub const fn is_absent(&self) -> bool {
        matches!(self, Self::Absent)
    }
}

impl Serialize for FscpOrganizerAvatarUri {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            // Unreachable through `FscpOrganizerEntity`: `Absent` is skipped.
            Self::Absent => serializer.serialize_unit(),
            Self::Null => serializer.serialize_none(),
            Self::Uri(uri) => serializer.serialize_str(uri),
        }
    }
}

impl<'de> Deserialize<'de> for FscpOrganizerAvatarUri {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Ok(match Value::deserialize(deserializer)? {
            Value::Null => Self::Null,
            Value::String(uri) => Self::Uri(uri),
            other => {
                return Err(D::Error::custom(format!(
                    "avatarUri must be a string or null, got {other}"
                )));
            }
        })
    }
}

/// One chat-list entity (folder or group label) inside the encrypted state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FscpOrganizerEntity {
    /// Client-issued id (`fld_…`).
    pub id: String,
    /// Entity kind.
    pub kind: FscpOrganizerEntityKind,
    /// Display label, at most [`FSCP_ORGANIZER_LABEL_MAX`] UTF-16 code units.
    pub label: String,
    /// Optional icon name; an empty string normalises to absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Optional avatar; `null` and "absent" are distinct on the wire.
    #[serde(default, skip_serializing_if = "FscpOrganizerAvatarUri::is_absent")]
    pub avatar_uri: FscpOrganizerAvatarUri,
    /// DM peers in the folder.
    pub member_peer_uuids: Vec<String>,
    /// Group conversations in the folder (`conversationUuid`).
    pub member_conversation_uuids: Vec<String>,
    /// Client creation timestamp in milliseconds.
    pub created_at_ms: i64,
}

/// Plaintext schema of the organizer state (inside the AEAD, invisible to the server).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FscpOrganizerStatePlaintext {
    /// `chat-organizer`.
    #[serde(rename = "type")]
    pub state_type: String,
    /// `1`.
    pub version: u8,
    /// Folders and group labels.
    pub entities: Vec<FscpOrganizerEntity>,
    /// Archived DM chats by peer uuid.
    pub archived_by_peer: BTreeMap<String, bool>,
    /// Muted DM chats by peer uuid.
    pub muted_by_peer: BTreeMap<String, bool>,
    /// Archived group conversations by conversation uuid.
    pub archived_by_conversation: BTreeMap<String, bool>,
    /// Muted group conversations by conversation uuid.
    pub muted_by_conversation: BTreeMap<String, bool>,
    /// Client timestamp of the last local change (ISO-8601).
    pub client_updated_at: String,
}

/// Deterministic inputs of [`normalize_fscp_organizer_state`].
///
/// The TS SoT falls back to `Date.now()` / `new Date().toISOString()` for a
/// malformed state; this crate reads no ambient clock, so the caller injects the
/// instant it wants those defaults to denote.
#[derive(Debug, Clone, Copy)]
pub struct FscpOrganizerNormalizeFallback<'a> {
    /// `createdAtMs` default.
    pub created_at_ms: i64,
    /// `clientUpdatedAt` default.
    pub client_updated_at: &'a str,
}

/// Failure normalising a state that is not `{ type: "chat-organizer", version: 1 }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Неверный plaintext состояния организатора.")]
pub struct OrganizerStateError;

/// `emptyFscpOrganizerState`: an empty state stamped with the injected timestamp.
#[must_use]
pub fn empty_fscp_organizer_state(
    client_updated_at: impl Into<String>,
) -> FscpOrganizerStatePlaintext {
    FscpOrganizerStatePlaintext {
        state_type: FSCP_ORGANIZER_STATE_TYPE.to_string(),
        version: FSCP_ORGANIZER_STATE_VERSION,
        entities: Vec::new(),
        archived_by_peer: BTreeMap::new(),
        muted_by_peer: BTreeMap::new(),
        archived_by_conversation: BTreeMap::new(),
        muted_by_conversation: BTreeMap::new(),
        client_updated_at: client_updated_at.into(),
    }
}

/// `flagMap`: keep only the `true` flags whose key is non-blank.
fn flag_map(raw: Option<&Value>) -> BTreeMap<String, bool> {
    let mut out = BTreeMap::new();
    let Some(Value::Object(map)) = raw else {
        return out;
    };
    for (key, value) in map {
        if value.as_bool() == Some(true) && !key.trim().is_empty() {
            out.insert(key.clone(), true);
        }
    }
    out
}

/// `uniqueIds`: string members only, trimmed, first occurrence wins.
fn unique_ids(raw: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(items)) = raw else {
        return Vec::new();
    };
    let mut seen: HashSet<&str> = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let Some(value) = item.as_str() else {
            continue;
        };
        let id = value.trim();
        if id.is_empty() || !seen.insert(id) {
            continue;
        }
        out.push(id.to_string());
    }
    out
}

/// `String.prototype.slice(0, FSCP_ORGANIZER_LABEL_MAX)` in UTF-16 code units.
///
/// A character straddling the limit is dropped instead of being split into a
/// lone surrogate, which Rust strings cannot hold.
fn truncate_label(label: &str) -> String {
    let mut out = String::new();
    let mut units = 0;
    for character in label.chars() {
        let width = character.len_utf16();
        if units + width > FSCP_ORGANIZER_LABEL_MAX {
            break;
        }
        units += width;
        out.push(character);
    }
    out
}

fn normalize_entity(
    raw: &Value,
    fallback: &FscpOrganizerNormalizeFallback<'_>,
) -> Option<FscpOrganizerEntity> {
    let entity = raw.as_object()?;
    let id = entity.get("id")?.as_str()?.trim();
    if id.is_empty() {
        return None;
    }
    let kind = FscpOrganizerEntityKind::parse(entity.get("kind")?.as_str()?)?;
    let label = entity.get("label")?.as_str()?.trim();
    if label.is_empty() {
        return None;
    }
    let avatar_uri = match entity.get("avatarUri") {
        None => FscpOrganizerAvatarUri::Absent,
        Some(Value::Null) => FscpOrganizerAvatarUri::Null,
        Some(Value::String(uri)) => FscpOrganizerAvatarUri::Uri(uri.clone()),
        Some(_) => FscpOrganizerAvatarUri::Absent,
    };
    Some(FscpOrganizerEntity {
        id: id.to_string(),
        kind,
        label: truncate_label(label),
        icon: entity
            .get("icon")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|icon| !icon.is_empty())
            .map(str::to_string),
        avatar_uri,
        member_peer_uuids: unique_ids(entity.get("memberPeerUuids")),
        member_conversation_uuids: unique_ids(entity.get("memberConversationUuids")),
        created_at_ms: entity
            .get("createdAtMs")
            .and_then(Value::as_i64)
            .unwrap_or(fallback.created_at_ms),
    })
}

/// `normalizeFscpOrganizerState`: lenient forward-compatible parser of the state.
///
/// Unknown top-level fields (including `pad`) are ignored, unknown entity kinds
/// are dropped, ids are deduplicated, labels are capped and only `true` flags
/// survive. A state whose `type`/`version` is not the v1 pair fails closed.
///
/// # Errors
///
/// [`OrganizerStateError`] when `raw` is not a `chat-organizer` v1 object.
pub fn normalize_fscp_organizer_state(
    raw: &Value,
    fallback: &FscpOrganizerNormalizeFallback<'_>,
) -> Result<FscpOrganizerStatePlaintext, OrganizerStateError> {
    let object = raw.as_object().ok_or(OrganizerStateError)?;
    if object.get("type").and_then(Value::as_str) != Some(FSCP_ORGANIZER_STATE_TYPE)
        || object.get("version").and_then(Value::as_u64)
            != Some(u64::from(FSCP_ORGANIZER_STATE_VERSION))
    {
        return Err(OrganizerStateError);
    }

    let mut entities = Vec::new();
    if let Some(Value::Array(items)) = object.get("entities") {
        for item in items {
            if entities.len() >= FSCP_ORGANIZER_MAX_ENTITIES {
                break;
            }
            if let Some(entity) = normalize_entity(item, fallback) {
                entities.push(entity);
            }
        }
    }

    let client_updated_at = object
        .get("clientUpdatedAt")
        .and_then(Value::as_str)
        .map_or_else(|| fallback.client_updated_at.to_string(), str::to_string);

    Ok(FscpOrganizerStatePlaintext {
        state_type: FSCP_ORGANIZER_STATE_TYPE.to_string(),
        version: FSCP_ORGANIZER_STATE_VERSION,
        entities,
        archived_by_peer: flag_map(object.get("archivedByPeer")),
        muted_by_peer: flag_map(object.get("mutedByPeer")),
        archived_by_conversation: flag_map(object.get("archivedByConversation")),
        muted_by_conversation: flag_map(object.get("mutedByConversation")),
        client_updated_at,
    })
}

// ── Wire model (exact camelCase JSON shape and field order of `chat_organizer.ts`) ──

/// The FSCP-ORG v1 wire envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FscpOrganizerEnvelopeWire {
    /// `1`.
    pub version: u8,
    /// Owner user id (lowercased UUID).
    pub owner_user_uuid: String,
    /// Key epoch the agreement key belongs to.
    pub key_epoch_id: String,
    /// Monotonic revision, `>= 1`.
    pub revision: u64,
    /// `updatedAt` covered by the body AAD and the signature.
    pub updated_at: String,
    /// `ciphertext ‖ tag` of the padded state, base64url.
    pub ciphertext_base64_url: String,
    /// Body AEAD parameters.
    pub aead: FscpAead,
    /// Self-RKE row wrapping the state key.
    pub key_envelope: FscpRecipientKeyEnvelopeWire,
    /// Owner Ed25519 public key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_signing_public_key_base64_url: Option<String>,
    /// Owner Ed25519 signature over the canonical envelope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_signature_base64_url: Option<String>,
}

/// Metadata of a successfully opened organizer state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpOrganizerDecrypted {
    /// Normalised plaintext state.
    pub state: FscpOrganizerStatePlaintext,
    /// Revision carried (and bound) by the envelope.
    pub revision: u64,
    /// `updatedAt` carried (and bound) by the envelope.
    pub updated_at: String,
}

// ── Build ────────────────────────────────────────────────────────────────────

/// Inputs of [`build_fscp_organizer_wire_envelope`].
#[derive(Debug, Clone, Copy)]
pub struct BuildFscpOrganizerWireEnvelopeParams<'a> {
    /// Owner user id.
    pub owner_user_uuid: Uuid,
    /// Owner agreement (X25519) private key.
    pub owner_agreement_private_key: [u8; 32],
    /// libsodium secret key: the first 32 bytes are the Ed25519 seed.
    pub owner_signing_private_key: &'a [u8],
    /// Revision assigned by the caller (normally `current + 1`).
    pub revision: u64,
    /// Raw state; normalised before it is sealed.
    pub state: &'a Value,
    /// Injected `updatedAt`, covered by the body AAD and the signature.
    pub updated_at: &'a str,
    /// Injected instant in milliseconds for the normalisation fallback.
    pub now_ms: i64,
}

/// Failure building an organizer envelope.
#[derive(Debug, thiserror::Error)]
pub enum OrganizerEnvelopeBuildError {
    /// `revision` is `0`; the specification numbers revisions from `1`.
    #[error("FSCP-ORG: revision должен быть целым числом ≥ 1.")]
    RevisionMustBePositive,
    /// The state carries more than [`FSCP_ORGANIZER_MAX_ENTITIES`] entities.
    #[error("FSCP-ORG: больше {max} сущностей не поддерживается (запрошено {requested}).")]
    TooManyEntities {
        /// Entities found in the raw state.
        requested: usize,
        /// Hard limit of the specification.
        max: usize,
    },
    /// The state is not a `chat-organizer` v1 object.
    #[error("FSCP-ORG: неверное plaintext-состояние: {0}")]
    State(#[from] OrganizerStateError),
    /// `ownerSigningPrivateKey` is too short to yield an Ed25519 seed.
    #[error("fscp: ownerSigningPrivateKey must be at least 32 bytes")]
    SigningKeyTooShort,
    /// A portable crypto primitive refused the input.
    #[error("fscp: crypto primitive failed: {0}")]
    Crypto(#[from] fscp_crypto::CryptoError),
    /// A recipient key envelope operation failed.
    #[error("fscp: RKE failed: {0}")]
    Rke(#[from] fscp_crypto::rke::RkeError),
    /// Plaintext/envelope JSON serialization failed.
    #[error("fscp: serialization failed: {0}")]
    Serialize(#[from] serde_json::Error),
}

/// `envelopeWireForSigning`: the envelope object without `ownerSignatureBase64Url`.
///
/// # Errors
///
/// [`serde_json::Error`] if the (already constructed) envelope cannot be
/// re-serialised — structurally impossible for this model, but propagated
/// instead of panicking.
fn organizer_envelope_wire_for_signing(
    envelope: &FscpOrganizerEnvelopeWire,
) -> Result<Value, serde_json::Error> {
    let mut value = serde_json::to_value(envelope)?;
    if let Value::Object(map) = &mut value {
        map.remove("ownerSignatureBase64Url");
    }
    Ok(value)
}

fn organizer_envelope_signing_payload(
    envelope: &FscpOrganizerEnvelopeWire,
) -> Result<String, serde_json::Error> {
    Ok(format!(
        "{ORGANIZER_SIGNATURE_DOMAIN} | {}",
        canonical_json(&organizer_envelope_wire_for_signing(envelope)?)
    ))
}

/// `buildFscpOrganizerWireEnvelope`: normalise, seal and sign the state.
///
/// The state key, body nonce, ephemeral secret, salt and RKE nonce are drawn
/// from `rng` in the same order as the TS SoT, so a deterministic source
/// reproduces the same envelope. The revision is not assigned here: the caller
/// passes `current + 1`, matching the server's optimistic-concurrency rule.
///
/// # Errors
///
/// [`OrganizerEnvelopeBuildError::RevisionMustBePositive`] for revision `0`,
/// [`OrganizerEnvelopeBuildError::TooManyEntities`] above
/// [`FSCP_ORGANIZER_MAX_ENTITIES`], [`OrganizerEnvelopeBuildError::SigningKeyTooShort`]
/// when the signing key is shorter than 32 bytes, otherwise any failing crypto
/// primitive, RKE operation or JSON serialization.
pub fn build_fscp_organizer_wire_envelope<R>(
    rng: &mut R,
    params: &BuildFscpOrganizerWireEnvelopeParams<'_>,
) -> Result<String, OrganizerEnvelopeBuildError>
where
    R: SecureRandom + ?Sized,
{
    if params.revision == 0 {
        return Err(OrganizerEnvelopeBuildError::RevisionMustBePositive);
    }
    let raw_entity_count = params
        .state
        .get("entities")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    if raw_entity_count > FSCP_ORGANIZER_MAX_ENTITIES {
        return Err(OrganizerEnvelopeBuildError::TooManyEntities {
            requested: raw_entity_count,
            max: FSCP_ORGANIZER_MAX_ENTITIES,
        });
    }

    let normalize_fallback = FscpOrganizerNormalizeFallback {
        created_at_ms: params.now_ms,
        client_updated_at: params.updated_at,
    };
    let state = normalize_fscp_organizer_state(params.state, &normalize_fallback)?;

    let owner_user_uuid = params.owner_user_uuid.to_string();
    let key_epoch_id = BOOTSTRAP_KEY_EPOCH_ID.to_string();
    let owner_agreement_id =
        agreement_public_key_id(&params.owner_user_uuid, &BOOTSTRAP_KEY_EPOCH_ID).to_string();
    let owner_agreement_public =
        X25519SecretKey::from_bytes(params.owner_agreement_private_key).public_key();

    // RNG draw order mirrors `chat_organizer.ts`: state key, body nonce, then the
    // RKE ephemeral secret, salt and nonce.
    let state_key = AeadKey::from_bytes(random_bytes::<XCHACHA20_POLY1305_KEY_BYTES, R>(rng)?);
    let plaintext_json = serde_json::to_string(&state)?;
    let plaintext_utf8 = pad_plaintext_json_v1(&plaintext_json);

    let body_aad = organizer_state_aad_line(&OrganizerStateAadParams {
        owner_user_uuid: &owner_user_uuid,
        key_epoch_id: &key_epoch_id,
        revision: params.revision,
        updated_at: params.updated_at,
    });
    let body_nonce = AeadNonce::from_bytes(random_bytes::<XCHACHA20_POLY1305_NONCE_BYTES, R>(rng)?);
    let body_cipher = encrypt(
        &state_key,
        &body_nonce,
        Some(body_aad.as_bytes()),
        plaintext_utf8.as_bytes(),
    )?;

    let ephemeral_secret =
        X25519SecretKey::from_bytes(random_bytes::<RKE_EPHEMERAL_KEY_BYTES, R>(rng)?);
    let salt = random_bytes::<RKE_SALT_BYTES, R>(rng)?;
    let key_aad = organizer_key_envelope_aad_line(&OrganizerKeyEnvelopeAadParams {
        owner_user_uuid: &owner_user_uuid,
        key_epoch_id: &key_epoch_id,
        revision: params.revision,
        recipient_agreement_public_key_id: &owner_agreement_id,
    });
    let wrapped = wrap_message_key(
        rng,
        &ephemeral_secret,
        &owner_agreement_public,
        &salt,
        &key_aad,
        &state_key,
    )?;

    let sign_seed: [u8; ED25519_SEED_BYTES] = params
        .owner_signing_private_key
        .get(..ED25519_SEED_BYTES)
        .and_then(|seed| seed.try_into().ok())
        .ok_or(OrganizerEnvelopeBuildError::SigningKeyTooShort)?;
    let signing_keypair = Ed25519Keypair::from_seed(&sign_seed);

    let mut envelope = FscpOrganizerEnvelopeWire {
        version: FSCP_ORGANIZER_WIRE_VERSION,
        owner_user_uuid,
        key_epoch_id,
        revision: params.revision,
        updated_at: params.updated_at.to_string(),
        ciphertext_base64_url: base64url::encode(&body_cipher),
        aead: FscpAead {
            name: BODY_AEAD_NAME.to_string(),
            nonce_base64_url: base64url::encode(body_nonce.as_bytes()),
        },
        key_envelope: FscpRecipientKeyEnvelopeWire {
            version: RKE_VERSION,
            algorithm: RKE_ALGORITHM.to_string(),
            ephemeral_public_key_base64_url: base64url::encode(
                wrapped.ephemeral_public_key.as_bytes(),
            ),
            recipient_agreement_public_key_id: owner_agreement_id,
            pre_key_id: None,
            salt_base64_url: base64url::encode(&salt),
            aead: FscpAead {
                name: RKE_AEAD_NAME.to_string(),
                nonce_base64_url: base64url::encode(wrapped.nonce.as_bytes()),
            },
            ciphertext_base64_url: base64url::encode(&wrapped.ciphertext),
        },
        owner_signing_public_key_base64_url: Some(base64url::encode(
            signing_keypair.public_key().as_bytes(),
        )),
        owner_signature_base64_url: None,
    };

    let sign_payload = organizer_envelope_signing_payload(&envelope)?;
    let signature = signing_keypair.sign_detached(sign_payload.as_bytes());
    envelope.owner_signature_base64_url = Some(base64url::encode(signature.as_bytes()));

    let json = serde_json::to_string(&envelope)?;
    Ok(format!(
        "{ORGANIZER_WIRE_PREFIX}{}",
        base64url::encode(json.as_bytes())
    ))
}

/// `isFscpOrganizerWirePayload`. An organizer wire is never a DM or group wire.
#[must_use]
pub fn is_fscp_organizer_wire_payload(s: Option<&str>) -> bool {
    matches!(s, Some(s) if s.starts_with(ORGANIZER_WIRE_PREFIX))
}

// ── Decrypt ──────────────────────────────────────────────────────────────────

fn malformed_envelope(message: &'static str) -> FscpDecryptError {
    FscpDecryptError::new(FscpDecryptFailureCategory::MalformedEnvelope, message)
}

fn rke_failure() -> FscpDecryptError {
    FscpDecryptError::new(
        FscpDecryptFailureCategory::RkeUnwrapFailed,
        "Не удалось развернуть ключ состояния организатора.",
    )
}

fn body_failure() -> FscpDecryptError {
    FscpDecryptError::new(
        FscpDecryptFailureCategory::BodyDecryptFailed,
        "AEAD состояния организатора не расшифровался.",
    )
}

fn plaintext_failure() -> FscpDecryptError {
    FscpDecryptError::new(
        FscpDecryptFailureCategory::MalformedPlaintext,
        "Расшифрованное состояние организатора имеет неверную форму.",
    )
}

/// `verifyOrganizerEnvelopeSignature`, computed over the parsed wire object.
///
/// Canonicalising the *parsed* object (not the typed model) keeps the payload
/// byte-identical to the TS SoT, which signs `JSON.parse` output and therefore
/// keeps any field this build does not model.
fn verify_organizer_signature(envelope: &Value) -> Result<(), FscpDecryptError> {
    let signing_public_key = envelope
        .get("ownerSigningPublicKeyBase64Url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());

    let Some(signing_public_key) = signing_public_key else {
        return Err(FscpDecryptError::new(
            FscpDecryptFailureCategory::SignatureMissing,
            "Конверт организатора без подписи отклонён.",
        ));
    };

    let invalid = || {
        FscpDecryptError::new(
            FscpDecryptFailureCategory::SignatureInvalid,
            "Подпись конверта организатора не прошла проверку.",
        )
    };

    let mut unsigned = envelope.clone();
    if let Value::Object(map) = &mut unsigned {
        map.remove("ownerSignatureBase64Url");
    }
    let payload = format!(
        "{ORGANIZER_SIGNATURE_DOMAIN} | {}",
        canonical_json(&unsigned)
    );

    let signature_b64 = envelope
        .get("ownerSignatureBase64Url")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let signature_bytes = base64url::decode(signature_b64).map_err(|_| invalid())?;
    let public_key_bytes = base64url::decode(signing_public_key).map_err(|_| invalid())?;
    let signature = Ed25519Signature::from_slice(&signature_bytes).map_err(|_| invalid())?;
    let public_key = Ed25519PublicKey::from_slice(&public_key_bytes).map_err(|_| invalid())?;

    verify_detached(&public_key, payload.as_bytes(), &signature).map_err(|_| invalid())
}

/// Inputs of [`decrypt_fscp_organizer_wire_envelope`].
#[derive(Debug, Clone, Copy)]
pub struct DecryptFscpOrganizerWireEnvelopeParams<'a> {
    /// `fscporg1:` wire.
    pub wire: &'a str,
    /// Authenticated owner (the viewer must be the owner of the blob).
    pub owner_user_uuid: &'a str,
    /// Owner agreement (X25519) private key.
    pub agreement_private_key: &'a [u8],
    /// Deterministic defaults for a state that omits `createdAtMs`/`clientUpdatedAt`.
    pub normalize_fallback: FscpOrganizerNormalizeFallback<'a>,
}

/// `decryptFscpOrganizerWireEnvelope`: verify the owner and the signature, then
/// unwrap the state key and open the body.
///
/// # Errors
///
/// [`FscpDecryptError`] with the matching [`FscpDecryptFailureCategory`]:
/// `not_fscp_wire`, `malformed_envelope`, `no_recipient_entry`,
/// `signature_missing`, `signature_invalid`, `rke_unwrap_failed`,
/// `body_decrypt_failed` or `malformed_plaintext`.
pub fn decrypt_fscp_organizer_wire_envelope(
    params: &DecryptFscpOrganizerWireEnvelopeParams<'_>,
) -> Result<FscpOrganizerDecrypted, FscpDecryptError> {
    let inner = params
        .wire
        .strip_prefix(ORGANIZER_WIRE_PREFIX)
        .ok_or_else(|| {
            FscpDecryptError::new(FscpDecryptFailureCategory::NotFscpWire, "Не FSCP-ORG wire.")
        })?;
    let json_bytes = base64url::decode(inner).map_err(|_| {
        malformed_envelope("Повреждённый конверт организатора (base64/JSON/форма).")
    })?;
    let value: Value = serde_json::from_slice(&json_bytes).map_err(|_| {
        malformed_envelope("Повреждённый конверт организатора (base64/JSON/форма).")
    })?;
    let Some(object) = value.as_object() else {
        return Err(malformed_envelope(
            "Повреждённый конверт организатора (base64/JSON/форма).",
        ));
    };
    if !matches!(object.get("keyEnvelope"), Some(Value::Object(_))) {
        return Err(malformed_envelope(
            "Повреждённый конверт организатора (base64/JSON/форма).",
        ));
    }
    if object.get("version").and_then(Value::as_u64) != Some(u64::from(FSCP_ORGANIZER_WIRE_VERSION))
    {
        return Err(malformed_envelope(
            "Неподдерживаемая версия конверта организатора.",
        ));
    }
    if object.get("revision").and_then(Value::as_u64).unwrap_or(0) < 1 {
        return Err(malformed_envelope(
            "Неподдерживаемая ревизия конверта организатора.",
        ));
    }

    let Some(wire_owner) = object.get("ownerUserUuid").and_then(Value::as_str) else {
        return Err(malformed_envelope(
            "Конверт организатора без ownerUserUuid.",
        ));
    };
    let owner_norm = params.owner_user_uuid.trim().to_lowercase();
    if wire_owner.trim().to_lowercase() != owner_norm {
        return Err(FscpDecryptError::new(
            FscpDecryptFailureCategory::NoRecipientEntry,
            "Конверт организатора принадлежит другому пользователю.",
        ));
    }

    verify_organizer_signature(&value)?;

    let envelope: FscpOrganizerEnvelopeWire = serde_json::from_value(value)
        .map_err(|_| malformed_envelope("Повреждённый конверт организатора (форма)."))?;

    // Structural parity with `fscp_core::organizer`: the server rejects a foreign
    // algorithm/AEAD, so the client refuses to open one even when it is signed.
    if envelope.key_envelope.version != RKE_VERSION
        || envelope.key_envelope.algorithm != RKE_ALGORITHM
        || envelope.key_envelope.aead.name != RKE_AEAD_NAME
        || envelope.key_envelope.pre_key_id.is_some()
        || envelope.aead.name != BODY_AEAD_NAME
    {
        return Err(malformed_envelope(
            "Неподдерживаемый keyEnvelope/aead конверта организатора.",
        ));
    }

    let key_aad = organizer_key_envelope_aad_line(&OrganizerKeyEnvelopeAadParams {
        owner_user_uuid: &envelope.owner_user_uuid,
        key_epoch_id: &envelope.key_epoch_id,
        revision: envelope.revision,
        recipient_agreement_public_key_id: &envelope.key_envelope.recipient_agreement_public_key_id,
    });
    let rke = &envelope.key_envelope;
    let agreement_private =
        X25519SecretKey::from_slice(params.agreement_private_key).map_err(|_| rke_failure())?;
    let ephemeral_public = X25519PublicKey::from_slice(
        &base64url::decode(&rke.ephemeral_public_key_base64_url).map_err(|_| rke_failure())?,
    )
    .map_err(|_| rke_failure())?;
    let salt_bytes = base64url::decode(&rke.salt_base64_url).map_err(|_| rke_failure())?;
    let salt: [u8; RKE_SALT_BYTES] = salt_bytes.try_into().map_err(|_| rke_failure())?;
    let rke_nonce = AeadNonce::from_slice(
        &base64url::decode(&rke.aead.nonce_base64_url).map_err(|_| rke_failure())?,
    )
    .map_err(|_| rke_failure())?;
    let rke_ciphertext =
        base64url::decode(&rke.ciphertext_base64_url).map_err(|_| rke_failure())?;
    let state_key = unwrap_message_key(
        &agreement_private,
        &ephemeral_public,
        &salt,
        &key_aad,
        &rke_nonce,
        &rke_ciphertext,
    )
    .map_err(|_| rke_failure())?;

    let body_aad = organizer_state_aad_line(&OrganizerStateAadParams {
        owner_user_uuid: &envelope.owner_user_uuid,
        key_epoch_id: &envelope.key_epoch_id,
        revision: envelope.revision,
        updated_at: &envelope.updated_at,
    });
    let body_nonce = AeadNonce::from_slice(
        &base64url::decode(&envelope.aead.nonce_base64_url).map_err(|_| body_failure())?,
    )
    .map_err(|_| body_failure())?;
    let body_ciphertext =
        base64url::decode(&envelope.ciphertext_base64_url).map_err(|_| body_failure())?;
    let plain = decrypt(
        &state_key,
        &body_nonce,
        Some(body_aad.as_bytes()),
        &body_ciphertext,
    )
    .map_err(|_| body_failure())?;

    let parsed: Value =
        serde_json::from_slice(plain.as_slice()).map_err(|_| plaintext_failure())?;
    let state = normalize_fscp_organizer_state(&parsed, &params.normalize_fallback)
        .map_err(|_| plaintext_failure())?;

    Ok(FscpOrganizerDecrypted {
        state,
        revision: envelope.revision,
        updated_at: envelope.updated_at,
    })
}
