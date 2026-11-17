//! FSCP-G v1 group envelope — build/decrypt/sign, byte parity with
//! `products/FSCP/ts/src/group.ts`.
//!
//! The frozen DM wire (`fscp1:`) is untouched: the group envelope is a separate
//! specification (`fscpg1:`, `documents/security/groups-and-organizer.md` §1) that
//! reuses the same primitives (random 32-byte `messageKey`, one per-recipient RKE
//! `x25519-hkdf-xchacha20poly1305`, Ed25519 over canonical JSON, padded plaintext)
//! under its own AAD and signature domains:
//!
//! - `recipients[]` carries one RKE per active member — the sender self-copy
//!   included — `1..=GROUP_MAX_MEMBERS` rows, sorted by `(userUuid, deviceUuid)`;
//! - `conversationUuid` is the server-issued group id, not a pair derivation;
//! - `flora.messaging.group-message.v1`, `flora.messaging.group-recipient-key-envelope.v1`
//!   and `flora.messaging.group-envelope-signature.v1` keep the two domains apart:
//!   a DM ciphertext replayed as a group envelope (or the reverse) breaks the
//!   AEAD tag;
//! - an unsigned group envelope is rejected unconditionally — no group legacy
//!   archive exists.
//!
//! Determinism comes from the injected `now`/`rng`: this crate never reads an
//! ambient clock or entropy source. Server-side structural validation lives in
//! `fscp-core::group`; this module is the I/O-free client surface.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use fscp_core::{
    BOOTSTRAP_DEVICE_UUID, BOOTSTRAP_KEY_EPOCH_ID, GROUP_MAX_MEMBERS, GROUP_WIRE_PREFIX,
    agreement_public_key_id, canonical_json,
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
    RKE_AEAD_NAME, RKE_ALGORITHM, RKE_EPHEMERAL_KEY_BYTES, RKE_SALT_BYTES, RKE_VERSION, RkeError,
    unwrap_message_key, wrap_message_key,
};
use fscp_crypto::x25519::{X25519PublicKey, X25519SecretKey};

use crate::envelope::{
    BODY_AEAD_NAME, FscpAead, FscpRecipientKeyEnvelopeWire, FscpRecipientWire, FscpWireClock,
    pad_plaintext_json_v1, sort_recipients,
};
use crate::error::{FscpDecryptError, FscpDecryptFailureCategory};
use crate::plaintext::{FscpMessagePlaintext, normalize_fscp_message_plaintext};

// ── Constants ─────────────────────────────────────────────────────────────────

/// Signature context of the canonical group payload.
pub const GROUP_ENVELOPE_SIGNATURE_CONTEXT_V1: &str = "flora.messaging.group-envelope-signature.v1";
/// AAD domain of the group message body (parallel of `flora.messaging.message.v1`).
pub const GROUP_MESSAGE_BODY_AAD_DOMAIN_V1: &str = "flora.messaging.group-message.v1";
/// AAD domain of one group RKE (parallel of `flora.messaging.recipient-key-envelope.v1`).
pub const GROUP_RECIPIENT_KEY_ENVELOPE_AAD_DOMAIN_V1: &str =
    "flora.messaging.group-recipient-key-envelope.v1";
/// Envelope version this build emits and accepts.
pub const GROUP_ENVELOPE_VERSION: u8 = 1;

// ── AAD lines ────────────────────────────────────────────────────────────────

/// Fields of [`group_message_body_aad_line`].
#[derive(Debug, Clone, Copy)]
pub struct GroupMessageBodyAadParams<'a> {
    /// Envelope `conversationUuid`.
    pub conversation_uuid: &'a str,
    /// Envelope `keyEpochId`.
    pub key_epoch_id: &'a str,
    /// Envelope `messageUuid`.
    pub message_uuid: &'a str,
    /// Envelope `messageKeyId`.
    pub message_key_id: &'a str,
    /// Envelope `senderUserUuid`.
    pub sender_user_uuid: &'a str,
    /// Envelope `senderDeviceUuid`.
    pub sender_device_uuid: &'a str,
    /// Envelope `createdAt`, copied exactly as it appears on the wire.
    pub created_at: &'a str,
}

/// `groupMessageBodyAadLine`: `flora.messaging.group-message.v1` + lowercased ids.
///
/// Lowercasing mirrors the TS SoT (`toLowerCase()` per component); `createdAt` is
/// copied verbatim because it is not an identifier.
#[must_use]
pub fn group_message_body_aad_line(params: &GroupMessageBodyAadParams<'_>) -> String {
    let mut line = String::from(GROUP_MESSAGE_BODY_AAD_DOMAIN_V1);
    for field in [
        params.conversation_uuid,
        params.key_epoch_id,
        params.message_uuid,
        params.message_key_id,
        params.sender_user_uuid,
        params.sender_device_uuid,
    ] {
        line.push_str(AAD_SEPARATOR);
        line.push_str(&field.to_lowercase());
    }
    line.push_str(AAD_SEPARATOR);
    line.push_str(params.created_at);
    line
}

/// Fields of [`group_recipient_key_envelope_aad_line`].
#[derive(Debug, Clone, Copy)]
pub struct GroupRecipientKeyEnvelopeAadParams<'a> {
    /// Envelope `conversationUuid`.
    pub conversation_uuid: &'a str,
    /// Envelope `keyEpochId`.
    pub key_epoch_id: &'a str,
    /// Envelope `messageUuid`.
    pub message_uuid: &'a str,
    /// Envelope `messageKeyId`.
    pub message_key_id: &'a str,
    /// Envelope `senderUserUuid`.
    pub sender_user_uuid: &'a str,
    /// Envelope `senderDeviceUuid`.
    pub sender_device_uuid: &'a str,
    /// Recipient row `userUuid`.
    pub recipient_user_uuid: &'a str,
    /// Recipient row `deviceUuid`.
    pub recipient_device_uuid: &'a str,
    /// Recipient row `recipientAgreementPublicKeyId`.
    pub recipient_agreement_public_key_id: &'a str,
}

/// `groupRecipientKeyEnvelopeAadLine`: `flora.messaging.group-recipient-key-envelope.v1`.
///
/// Every component is an identifier, so every component is lowercased.
#[must_use]
pub fn group_recipient_key_envelope_aad_line(
    params: &GroupRecipientKeyEnvelopeAadParams<'_>,
) -> String {
    let mut line = String::from(GROUP_RECIPIENT_KEY_ENVELOPE_AAD_DOMAIN_V1);
    for field in [
        params.conversation_uuid,
        params.key_epoch_id,
        params.message_uuid,
        params.message_key_id,
        params.sender_user_uuid,
        params.sender_device_uuid,
        params.recipient_user_uuid,
        params.recipient_device_uuid,
        params.recipient_agreement_public_key_id,
    ] {
        line.push_str(AAD_SEPARATOR);
        line.push_str(&field.to_lowercase());
    }
    line
}

// ── Wire model (exact camelCase JSON shape and field order of `group.ts`) ─────

/// The FSCP-G v1 envelope: the DM v1 shape plus a group roster in `recipients[]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FscpGroupEnvelopeWire {
    pub version: u8,
    pub message_uuid: String,
    pub conversation_uuid: String,
    pub key_epoch_id: String,
    pub sender_user_uuid: String,
    pub sender_device_uuid: String,
    pub message_key_id: String,
    pub created_at: String,
    pub ciphertext_base64_url: String,
    pub aead: FscpAead,
    pub recipients: Vec<FscpRecipientWire>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_signing_public_key_base64_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_signature_base64_url: Option<String>,
}

/// Metadata of a successfully decrypted group message (from the signed envelope).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpGroupDecryptedMessage {
    /// Normalised plaintext blocks.
    pub plaintext: FscpMessagePlaintext,
    /// Group conversation the envelope was addressed to.
    pub conversation_uuid: String,
    /// Client `messageUuid` covered by the signature.
    pub message_uuid: String,
    /// Sender whose signing key produced the signature.
    pub sender_user_uuid: String,
    /// `createdAt` covered by the signature.
    pub created_at: String,
}

/// One group member's agreement public key at build time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FscpGroupRecipientInput {
    /// Member user id.
    pub user_uuid: Uuid,
    /// Member agreement (X25519) public key.
    pub agreement_public_key: [u8; 32],
}

/// Inputs of [`build_fscp_group_wire_envelope`].
#[derive(Debug, Clone)]
pub struct BuildFscpGroupWireEnvelopeParams {
    /// Server-issued group id.
    pub conversation_uuid: Uuid,
    /// Sender user id (always receives a self-copy RKE).
    pub sender_user_uuid: Uuid,
    /// Sender agreement (X25519) private key.
    pub sender_agreement_private_key: [u8; 32],
    /// libsodium secret key: the first 32 bytes are the Ed25519 seed.
    pub sender_signing_private_key: Vec<u8>,
    /// Other active members; the sender and duplicates are dropped.
    pub recipients: Vec<FscpGroupRecipientInput>,
    /// Text body, used only when `message_payload` is `None`.
    pub message_body: Option<String>,
    /// Raw plaintext JSON object, serialized as-is.
    pub message_payload: Option<Value>,
}

/// Failure building a group envelope.
#[derive(Debug, thiserror::Error)]
pub enum GroupEnvelopeBuildError {
    /// Sender plus recipients exceed [`GROUP_MAX_MEMBERS`].
    #[error("FSCP-G: больше {max} участников не поддерживается (запрошено {requested}).")]
    TooManyMembers {
        /// Distinct members after deduplication, sender included.
        requested: usize,
        /// Hard limit of the specification.
        max: usize,
    },
    /// `senderSigningPrivateKey` is too short to yield an Ed25519 seed.
    #[error("fscp: senderSigningPrivateKey must be at least 32 bytes")]
    SigningKeyTooShort,
    /// A portable crypto primitive refused the input.
    #[error("fscp: crypto primitive failed: {0}")]
    Crypto(#[from] fscp_crypto::CryptoError),
    /// A recipient key envelope operation failed.
    #[error("fscp: RKE failed: {0}")]
    Rke(#[from] RkeError),
    /// Plaintext/envelope JSON serialization failed.
    #[error("fscp: serialization failed: {0}")]
    Serialize(#[from] serde_json::Error),
}

/// `envelopeWireForSigning`: the envelope object without `senderSignatureBase64Url`.
///
/// # Errors
///
/// [`serde_json::Error`] if the (already constructed) envelope cannot be
/// re-serialised — structurally impossible for this model, but propagated
/// instead of panicking.
pub fn group_envelope_wire_for_signing(
    envelope: &FscpGroupEnvelopeWire,
) -> Result<Value, serde_json::Error> {
    let mut value = serde_json::to_value(envelope)?;
    if let Value::Object(map) = &mut value {
        map.remove("senderSignatureBase64Url");
    }
    Ok(value)
}

fn group_envelope_signing_payload(
    envelope: &FscpGroupEnvelopeWire,
) -> Result<String, serde_json::Error> {
    Ok(format!(
        "{GROUP_ENVELOPE_SIGNATURE_CONTEXT_V1} | {}",
        canonical_json(&group_envelope_wire_for_signing(envelope)?)
    ))
}

/// Envelope fields shared by every RKE of one message.
struct GroupRkeContext<'a> {
    conversation_uuid: &'a str,
    key_epoch_id: &'a str,
    message_uuid: &'a str,
    message_key_id: &'a str,
    sender_user_uuid: &'a str,
    sender_device_uuid: &'a str,
}

/// One `recipients[]` row: fresh ephemeral, fresh salt, fresh nonce.
fn build_group_recipient_row<R>(
    rng: &mut R,
    context: &GroupRkeContext<'_>,
    recipient_user_uuid: Uuid,
    recipient_agreement_public_key: X25519PublicKey,
    message_key: &AeadKey,
) -> Result<FscpRecipientWire, RkeError>
where
    R: SecureRandom + ?Sized,
{
    let recipient_user_uuid_s = recipient_user_uuid.to_string();
    let recipient_device_uuid = BOOTSTRAP_DEVICE_UUID.to_string();
    let recipient_agreement_public_key_id =
        agreement_public_key_id(&recipient_user_uuid, &BOOTSTRAP_KEY_EPOCH_ID).to_string();

    let aad_line = group_recipient_key_envelope_aad_line(&GroupRecipientKeyEnvelopeAadParams {
        conversation_uuid: context.conversation_uuid,
        key_epoch_id: context.key_epoch_id,
        message_uuid: context.message_uuid,
        message_key_id: context.message_key_id,
        sender_user_uuid: context.sender_user_uuid,
        sender_device_uuid: context.sender_device_uuid,
        recipient_user_uuid: &recipient_user_uuid_s,
        recipient_device_uuid: &recipient_device_uuid,
        recipient_agreement_public_key_id: &recipient_agreement_public_key_id,
    });

    let ephemeral_secret =
        X25519SecretKey::from_bytes(random_bytes::<RKE_EPHEMERAL_KEY_BYTES, R>(rng)?);
    let salt = random_bytes::<RKE_SALT_BYTES, R>(rng)?;
    let wrapped = wrap_message_key(
        rng,
        &ephemeral_secret,
        &recipient_agreement_public_key,
        &salt,
        &aad_line,
        message_key,
    )?;

    Ok(FscpRecipientWire {
        user_uuid: recipient_user_uuid_s,
        device_uuid: recipient_device_uuid,
        recipient_key_envelope: FscpRecipientKeyEnvelopeWire {
            version: RKE_VERSION,
            algorithm: RKE_ALGORITHM.to_string(),
            ephemeral_public_key_base64_url: base64url::encode(
                wrapped.ephemeral_public_key.as_bytes(),
            ),
            recipient_agreement_public_key_id,
            pre_key_id: None,
            salt_base64_url: base64url::encode(&salt),
            aead: FscpAead {
                name: RKE_AEAD_NAME.to_string(),
                nonce_base64_url: base64url::encode(wrapped.nonce.as_bytes()),
            },
            ciphertext_base64_url: base64url::encode(&wrapped.ciphertext),
        },
    })
}

/// `buildFscpGroupWireEnvelope`: one body AEAD over a fresh message key, one RKE
/// per member, one Ed25519 signature over the canonical envelope.
///
/// The sender always receives a self-copy row (own history). Duplicate recipient
/// user ids and a recipient that names the sender are dropped before the size
/// check, exactly like the TS SoT.
///
/// # Errors
///
/// [`GroupEnvelopeBuildError::TooManyMembers`] when the deduplicated roster exceeds
/// [`GROUP_MAX_MEMBERS`]; [`GroupEnvelopeBuildError::SigningKeyTooShort`] when
/// `sender_signing_private_key` is shorter than 32 bytes; otherwise any failing
/// crypto primitive, RKE operation or JSON serialization.
pub fn build_fscp_group_wire_envelope<R>(
    rng: &mut R,
    clock: &FscpWireClock,
    params: &BuildFscpGroupWireEnvelopeParams,
) -> Result<String, GroupEnvelopeBuildError>
where
    R: SecureRandom + ?Sized,
{
    let key_epoch_id = BOOTSTRAP_KEY_EPOCH_ID;
    let sender_device_uuid = BOOTSTRAP_DEVICE_UUID;

    let conversation_uuid = params.conversation_uuid.to_string();
    let key_epoch_s = key_epoch_id.to_string();
    let message_uuid = clock.message_uuid.to_string();
    let message_key_id = clock.message_key_id.to_string();
    let sender_user_uuid = params.sender_user_uuid.to_string();
    let sender_device_s = sender_device_uuid.to_string();

    let mut seen: Vec<Uuid> = Vec::with_capacity(params.recipients.len() + 1);
    seen.push(params.sender_user_uuid);
    let mut others: Vec<FscpGroupRecipientInput> = Vec::new();
    for recipient in &params.recipients {
        if seen.contains(&recipient.user_uuid) {
            continue;
        }
        seen.push(recipient.user_uuid);
        others.push(*recipient);
    }
    let member_count = 1 + others.len();
    if member_count > GROUP_MAX_MEMBERS {
        return Err(GroupEnvelopeBuildError::TooManyMembers {
            requested: member_count,
            max: GROUP_MAX_MEMBERS,
        });
    }

    // RNG draw order mirrors `group.ts`: message key, body nonce, then each
    // recipient's ephemeral secret, salt and nonce.
    let message_key = AeadKey::from_bytes(random_bytes::<XCHACHA20_POLY1305_KEY_BYTES, R>(rng)?);

    let plaintext_obj = params.message_payload.clone().unwrap_or_else(|| {
        serde_json::json!({
            "type": "blocks",
            "version": 1,
            "blocks": [{ "kind": "text", "body": params.message_body.clone().unwrap_or_default() }],
            "clientCreatedAt": clock.created_at.clone(),
        })
    });
    let plaintext_json = serde_json::to_string(&plaintext_obj)?;
    let plaintext_utf8 = pad_plaintext_json_v1(&plaintext_json);

    let body_aad = group_message_body_aad_line(&GroupMessageBodyAadParams {
        conversation_uuid: &conversation_uuid,
        key_epoch_id: &key_epoch_s,
        message_uuid: &message_uuid,
        message_key_id: &message_key_id,
        sender_user_uuid: &sender_user_uuid,
        sender_device_uuid: &sender_device_s,
        created_at: &clock.created_at,
    });
    let body_nonce = AeadNonce::from_bytes(random_bytes::<XCHACHA20_POLY1305_NONCE_BYTES, R>(rng)?);
    let body_cipher = encrypt(
        &message_key,
        &body_nonce,
        Some(body_aad.as_bytes()),
        plaintext_utf8.as_bytes(),
    )?;

    let context = GroupRkeContext {
        conversation_uuid: &conversation_uuid,
        key_epoch_id: &key_epoch_s,
        message_uuid: &message_uuid,
        message_key_id: &message_key_id,
        sender_user_uuid: &sender_user_uuid,
        sender_device_uuid: &sender_device_s,
    };

    let sender_agreement_public =
        X25519SecretKey::from_bytes(params.sender_agreement_private_key).public_key();
    let mut rows: Vec<FscpRecipientWire> = Vec::with_capacity(member_count);
    rows.push(build_group_recipient_row(
        rng,
        &context,
        params.sender_user_uuid,
        sender_agreement_public,
        &message_key,
    )?);
    for recipient in &others {
        rows.push(build_group_recipient_row(
            rng,
            &context,
            recipient.user_uuid,
            X25519PublicKey::from_bytes(recipient.agreement_public_key),
            &message_key,
        )?);
    }
    let recipients = sort_recipients(rows);

    let sign_seed: [u8; ED25519_SEED_BYTES] = params
        .sender_signing_private_key
        .get(..ED25519_SEED_BYTES)
        .and_then(|seed| seed.try_into().ok())
        .ok_or(GroupEnvelopeBuildError::SigningKeyTooShort)?;
    let signing_keypair = Ed25519Keypair::from_seed(&sign_seed);

    let mut envelope = FscpGroupEnvelopeWire {
        version: GROUP_ENVELOPE_VERSION,
        message_uuid,
        conversation_uuid,
        key_epoch_id: key_epoch_s,
        sender_user_uuid,
        sender_device_uuid: sender_device_s,
        message_key_id,
        created_at: clock.created_at.clone(),
        ciphertext_base64_url: base64url::encode(&body_cipher),
        aead: FscpAead {
            name: BODY_AEAD_NAME.to_string(),
            nonce_base64_url: base64url::encode(body_nonce.as_bytes()),
        },
        recipients,
        sender_signing_public_key_base64_url: Some(base64url::encode(
            signing_keypair.public_key().as_bytes(),
        )),
        sender_signature_base64_url: None,
    };

    let sign_payload = group_envelope_signing_payload(&envelope)?;
    let signature = signing_keypair.sign_detached(sign_payload.as_bytes());
    envelope.sender_signature_base64_url = Some(base64url::encode(signature.as_bytes()));

    let json = serde_json::to_string(&envelope)?;
    Ok(format!(
        "{GROUP_WIRE_PREFIX}{}",
        base64url::encode(json.as_bytes())
    ))
}

// ── Decrypt ───────────────────────────────────────────────────────────────────

fn malformed_envelope(message: &'static str) -> FscpDecryptError {
    FscpDecryptError::new(FscpDecryptFailureCategory::MalformedEnvelope, message)
}

fn rke_failure() -> FscpDecryptError {
    FscpDecryptError::new(
        FscpDecryptFailureCategory::RkeUnwrapFailed,
        "Не удалось развернуть ключ группового сообщения (RKE).",
    )
}

fn body_failure() -> FscpDecryptError {
    FscpDecryptError::new(
        FscpDecryptFailureCategory::BodyDecryptFailed,
        "AEAD тела группового сообщения не расшифровался (ключ/AAD не совпали).",
    )
}

fn plaintext_failure() -> FscpDecryptError {
    FscpDecryptError::new(
        FscpDecryptFailureCategory::MalformedPlaintext,
        "Расшифрованный plaintext группового сообщения имеет неверную форму.",
    )
}

/// `verifyGroupEnvelopeSignature`, computed over the parsed wire object.
///
/// Canonicalising the *parsed* object (not the typed model) keeps the payload
/// byte-identical to the TS SoT, which signs `JSON.parse` output and therefore
/// keeps any field this build does not model.
fn verify_group_envelope_signature(envelope: &Value) -> Result<(), FscpDecryptError> {
    let signing_public_key = envelope
        .get("senderSigningPublicKeyBase64Url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());

    // No group legacy archive exists: an unsigned envelope is always rejected.
    let Some(signing_public_key) = signing_public_key else {
        return Err(FscpDecryptError::new(
            FscpDecryptFailureCategory::SignatureMissing,
            "Групповой конверт без подписи отклонён.",
        ));
    };

    let invalid = || {
        FscpDecryptError::new(
            FscpDecryptFailureCategory::SignatureInvalid,
            "Подпись группового конверта не прошла проверку.",
        )
    };

    let mut unsigned = envelope.clone();
    if let Value::Object(map) = &mut unsigned {
        map.remove("senderSignatureBase64Url");
    }
    let payload = format!(
        "{GROUP_ENVELOPE_SIGNATURE_CONTEXT_V1} | {}",
        canonical_json(&unsigned)
    );

    let signature_b64 = envelope
        .get("senderSignatureBase64Url")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let signature_bytes = base64url::decode(signature_b64).map_err(|_| invalid())?;
    let public_key_bytes = base64url::decode(signing_public_key).map_err(|_| invalid())?;
    let signature = Ed25519Signature::from_slice(&signature_bytes).map_err(|_| invalid())?;
    let public_key = Ed25519PublicKey::from_slice(&public_key_bytes).map_err(|_| invalid())?;

    verify_detached(&public_key, payload.as_bytes(), &signature).map_err(|_| invalid())
}

/// `isFscpGroupWirePayload`. A group wire is never a DM wire and vice versa.
#[must_use]
pub fn is_fscp_group_wire_payload(s: Option<&str>) -> bool {
    matches!(s, Some(s) if s.starts_with(GROUP_WIRE_PREFIX))
}

/// Inputs of [`decrypt_fscp_group_wire_envelope`].
#[derive(Debug, Clone, Copy)]
pub struct DecryptFscpGroupWireEnvelopeParams<'a> {
    pub wire: &'a str,
    pub viewer_user_uuid: &'a str,
    pub agreement_private_key: &'a [u8],
}

/// `decryptFscpGroupWireEnvelope`: `Algorithm B` with the group AAD labels.
///
/// The row is matched by `userUuid` (the TS SoT's lookup); its `deviceUuid` still
/// binds the RKE AAD line, so a row moved to another device fails to unwrap.
///
/// # Errors
///
/// [`FscpDecryptError`] with the matching [`FscpDecryptFailureCategory`]:
/// `not_fscp_wire`, `malformed_envelope`, `signature_missing`, `signature_invalid`,
/// `no_recipient_entry`, `rke_unwrap_failed`, `body_decrypt_failed` or
/// `malformed_plaintext`.
pub fn decrypt_fscp_group_wire_envelope(
    params: &DecryptFscpGroupWireEnvelopeParams<'_>,
) -> Result<FscpGroupDecryptedMessage, FscpDecryptError> {
    let inner = params.wire.strip_prefix(GROUP_WIRE_PREFIX).ok_or_else(|| {
        FscpDecryptError::new(FscpDecryptFailureCategory::NotFscpWire, "Не FSCP-G wire.")
    })?;
    let json_bytes = base64url::decode(inner)
        .map_err(|_| malformed_envelope("Повреждённый групповой конверт (base64/JSON/форма)."))?;
    let value: Value = serde_json::from_slice(&json_bytes)
        .map_err(|_| malformed_envelope("Повреждённый групповой конверт (base64/JSON/форма)."))?;
    let Some(object) = value.as_object() else {
        return Err(malformed_envelope(
            "Повреждённый групповой конверт (base64/JSON/форма).",
        ));
    };
    if !matches!(object.get("recipients"), Some(Value::Array(_))) {
        return Err(malformed_envelope(
            "Повреждённый групповой конверт (base64/JSON/форма).",
        ));
    }
    if object.get("version").and_then(Value::as_u64) != Some(u64::from(GROUP_ENVELOPE_VERSION)) {
        return Err(malformed_envelope(
            "Неподдерживаемая версия группового конверта.",
        ));
    }

    verify_group_envelope_signature(&value)?;

    let envelope: FscpGroupEnvelopeWire = serde_json::from_value(value)
        .map_err(|_| malformed_envelope("Повреждённый групповой конверт (форма)."))?;

    let me = params.viewer_user_uuid.trim().to_lowercase();
    let row = envelope
        .recipients
        .iter()
        .find(|row| row.user_uuid.trim().to_lowercase() == me)
        .ok_or_else(|| {
            FscpDecryptError::new(
                FscpDecryptFailureCategory::NoRecipientEntry,
                "Нет RKE для этого участника группы.",
            )
        })?;

    let rke = &row.recipient_key_envelope;
    let rke_aad = group_recipient_key_envelope_aad_line(&GroupRecipientKeyEnvelopeAadParams {
        conversation_uuid: &envelope.conversation_uuid,
        key_epoch_id: &envelope.key_epoch_id,
        message_uuid: &envelope.message_uuid,
        message_key_id: &envelope.message_key_id,
        sender_user_uuid: &envelope.sender_user_uuid,
        sender_device_uuid: &envelope.sender_device_uuid,
        recipient_user_uuid: &row.user_uuid,
        recipient_device_uuid: &row.device_uuid,
        recipient_agreement_public_key_id: &rke.recipient_agreement_public_key_id,
    });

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
    let message_key = unwrap_message_key(
        &agreement_private,
        &ephemeral_public,
        &salt,
        &rke_aad,
        &rke_nonce,
        &rke_ciphertext,
    )
    .map_err(|_| rke_failure())?;

    let body_aad = group_message_body_aad_line(&GroupMessageBodyAadParams {
        conversation_uuid: &envelope.conversation_uuid,
        key_epoch_id: &envelope.key_epoch_id,
        message_uuid: &envelope.message_uuid,
        message_key_id: &envelope.message_key_id,
        sender_user_uuid: &envelope.sender_user_uuid,
        sender_device_uuid: &envelope.sender_device_uuid,
        created_at: &envelope.created_at,
    });
    let body_nonce = AeadNonce::from_slice(
        &base64url::decode(&envelope.aead.nonce_base64_url).map_err(|_| body_failure())?,
    )
    .map_err(|_| body_failure())?;
    let body_ciphertext =
        base64url::decode(&envelope.ciphertext_base64_url).map_err(|_| body_failure())?;
    let plain = decrypt(
        &message_key,
        &body_nonce,
        Some(body_aad.as_bytes()),
        &body_ciphertext,
    )
    .map_err(|_| body_failure())?;

    let parsed: Value =
        serde_json::from_slice(plain.as_slice()).map_err(|_| plaintext_failure())?;
    let plaintext = normalize_fscp_message_plaintext(&parsed).map_err(|_| plaintext_failure())?;

    Ok(FscpGroupDecryptedMessage {
        plaintext,
        conversation_uuid: envelope.conversation_uuid,
        message_uuid: envelope.message_uuid,
        sender_user_uuid: envelope.sender_user_uuid,
        created_at: envelope.created_at,
    })
}
