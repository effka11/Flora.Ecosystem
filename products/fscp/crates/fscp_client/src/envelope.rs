//! FSCP wire envelope — build/decrypt/sign, byte parity with
//! `products/fscp/ts/src/envelope.ts`.
//!
//! `build_fscp_wire_envelope` reproduces the exact camelCase JSON shape and field
//! order of the TS SoT, including the recipient sort, the body/RKE AAD lines, the
//! canonical signing payload and the `fscp1:` prefix. `decrypt_fscp_wire_envelope`
//! verifies the detached Ed25519 signature, opens the recipient key envelope and
//! the message body AEAD, and classifies every failure into
//! [`FscpDecryptFailureCategory`]. Determinism comes from injected `now`/`rng`;
//! this crate never reads an ambient clock or entropy source.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use fscp_core::{
    BOOTSTRAP_DEVICE_UUID, BOOTSTRAP_KEY_EPOCH_ID, WIRE_PREFIX, agreement_public_key_id,
    canonical_json, dm_conversation_uuid,
};
use fscp_crypto::aad::{
    MessageBodyAadParams, RecipientKeyEnvelopeAadParams, message_body_aad_line,
};
use fscp_crypto::aead::{
    AeadKey, AeadNonce, XCHACHA20_POLY1305_KEY_BYTES, XCHACHA20_POLY1305_NONCE_BYTES, decrypt,
    encrypt,
};
use fscp_crypto::base64url;
use fscp_crypto::ed25519::{
    ED25519_SEED_BYTES, Ed25519Keypair, Ed25519PublicKey, Ed25519Signature, verify_detached,
};
use fscp_crypto::franking::{
    FSCP_FRANKING_KEY_BYTES, FrankCommitContextV1, FrankingKey, frank_commit_input_v1,
};
use fscp_crypto::random::{SecureRandom, random_bytes};
use fscp_crypto::rke::{
    RecipientKeyEnvelope, RecipientKeyEnvelopeContext, build_recipient_key_envelope,
    open_recipient_key_envelope,
};
use fscp_crypto::x25519::{X25519PublicKey, X25519SecretKey};

use crate::canonical::compare_code_units;
use crate::error::{EnvelopeBuildError, FscpDecryptError, FscpDecryptFailureCategory};
use crate::plaintext::{FscpMessagePlaintext, normalize_fscp_message_plaintext};

/// Signing context prefix of the canonical envelope payload.
pub const ENVELOPE_SIGNATURE_CONTEXT_V1: &str = "flora.messaging.envelope-signature.v1";

/// `,"pad":""` — the fixed byte overhead of the padding field around its content.
pub const PAD_FIELD_OVERHEAD_BYTES: usize = 9;

/// `aead.name` of the message body AEAD.
pub const BODY_AEAD_NAME: &str = "xchacha20-poly1305";

/// `recipientKeyEnvelope.algorithm` of the v1 wire.
pub const RKE_ALGORITHM: &str = "x25519-hkdf-xchacha20poly1305";

// ── Wire model (exact camelCase JSON shape and field order) ──────────────────

/// `aead` object (`{ name, nonceBase64Url }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FscpAead {
    pub name: String,
    pub nonce_base64_url: String,
}

/// `recipientKeyEnvelope` wire object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FscpRecipientKeyEnvelopeWire {
    pub version: u8,
    pub algorithm: String,
    pub ephemeral_public_key_base64_url: String,
    pub recipient_agreement_public_key_id: String,
    /// Serialized as `null` (never omitted) to match the TS `preKeyId: null`.
    pub pre_key_id: Option<String>,
    pub salt_base64_url: String,
    pub aead: FscpAead,
    pub ciphertext_base64_url: String,
}

/// One `recipients[]` row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FscpRecipientWire {
    pub user_uuid: String,
    pub device_uuid: String,
    pub recipient_key_envelope: FscpRecipientKeyEnvelopeWire,
}

/// The FSCP v1 wire envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FscpEnvelopeWire {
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
    pub frank_tag_base64_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_signature_base64_url: Option<String>,
}

/// The result of a full wire decryption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpDecryptedWire {
    pub plaintext: FscpMessagePlaintext,
    /// The exact AEAD body bytes, padding included.
    pub plaintext_utf8: Vec<u8>,
    pub envelope: FscpEnvelopeWire,
    pub franking_key_base64_url: Option<String>,
}

// ── Padding (length hiding, FSCP.md errata-5) ────────────────────────────────

/// `fscpPlaintextBucketBytes`: bucket size for a raw UTF-8 plaintext length.
#[must_use]
pub fn fscp_plaintext_bucket_bytes(raw_utf8_length: usize) -> usize {
    let with_overhead = raw_utf8_length + PAD_FIELD_OVERHEAD_BYTES;
    let step = if with_overhead <= 4096 { 256 } else { 1024 };
    with_overhead.div_ceil(step) * step
}

/// `padPlaintextJsonV1`: pad a compact JSON object with a `pad` field to its bucket.
#[must_use]
pub fn pad_plaintext_json_v1(compact_json: &str) -> String {
    if !compact_json.ends_with('}') {
        return compact_json.to_string();
    }
    let raw_len = compact_json.len();
    let pad_len = fscp_plaintext_bucket_bytes(raw_len) - raw_len - PAD_FIELD_OVERHEAD_BYTES;
    format!(
        "{},\"pad\":\"{}\"}}",
        &compact_json[..compact_json.len() - 1],
        "0".repeat(pad_len)
    )
}

// ── Signing ───────────────────────────────────────────────────────────────────

/// `envelopeWireForSigning`: the envelope object without `senderSignatureBase64Url`.
///
/// # Errors
///
/// [`serde_json::Error`] if the (already deserialised) envelope cannot be
/// re-serialised — structurally impossible for this model, but propagated
/// instead of panicking.
pub fn envelope_wire_for_signing(env: &FscpEnvelopeWire) -> Result<Value, serde_json::Error> {
    let mut value = serde_json::to_value(env)?;
    if let Value::Object(map) = &mut value {
        map.remove("senderSignatureBase64Url");
    }
    Ok(value)
}

fn envelope_signing_payload(env: &FscpEnvelopeWire) -> Result<String, serde_json::Error> {
    Ok(format!(
        "{ENVELOPE_SIGNATURE_CONTEXT_V1} | {}",
        canonical_json(&envelope_wire_for_signing(env)?)
    ))
}

fn verify_detached_envelope_signature(
    env: &FscpEnvelopeWire,
    allow_unsigned_legacy: bool,
) -> Result<(), FscpDecryptError> {
    let pk_b64 = env
        .sender_signing_public_key_base64_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let Some(pk_b64) = pk_b64 else {
        if allow_unsigned_legacy {
            return Ok(());
        }
        return Err(FscpDecryptError::new(
            FscpDecryptFailureCategory::SignatureMissing,
            "Конверт без подписи отклонён (downgrade-защита). Для архивных сообщений используйте allowUnsignedLegacy.",
        ));
    };

    let invalid = FscpDecryptError::new(
        FscpDecryptFailureCategory::SignatureInvalid,
        "Подпись конверта не прошла проверку.",
    );
    let sign_payload = envelope_signing_payload(env).map_err(|_| invalid.clone())?;
    let signature_bytes =
        base64url::decode(env.sender_signature_base64_url.as_deref().unwrap_or(""))
            .map_err(|_| invalid.clone())?;
    let public_key_bytes = base64url::decode(pk_b64).map_err(|_| invalid.clone())?;
    let signature = Ed25519Signature::from_slice(&signature_bytes).map_err(|_| invalid.clone())?;
    let public_key =
        Ed25519PublicKey::from_slice(&public_key_bytes).map_err(|_| invalid.clone())?;

    verify_detached(&public_key, sign_payload.as_bytes(), &signature).map_err(|_| invalid)
}

// ── Recipient / body helpers ──────────────────────────────────────────────────

fn to_wire_rke(rke: &RecipientKeyEnvelope) -> FscpRecipientKeyEnvelopeWire {
    FscpRecipientKeyEnvelopeWire {
        version: rke.version,
        algorithm: rke.algorithm.clone(),
        ephemeral_public_key_base64_url: rke.ephemeral_public_key_base64_url.clone(),
        recipient_agreement_public_key_id: rke.recipient_agreement_public_key_id.clone(),
        pre_key_id: rke.pre_key_id.clone(),
        salt_base64_url: rke.salt_base64_url.clone(),
        aead: FscpAead {
            name: rke.aead.name.clone(),
            nonce_base64_url: rke.aead.nonce_base64_url.clone(),
        },
        ciphertext_base64_url: rke.ciphertext_base64_url.clone(),
    }
}

fn to_crypto_rke(wire: &FscpRecipientKeyEnvelopeWire) -> RecipientKeyEnvelope {
    RecipientKeyEnvelope {
        version: wire.version,
        algorithm: wire.algorithm.clone(),
        ephemeral_public_key_base64_url: wire.ephemeral_public_key_base64_url.clone(),
        recipient_agreement_public_key_id: wire.recipient_agreement_public_key_id.clone(),
        pre_key_id: wire.pre_key_id.clone(),
        salt_base64_url: wire.salt_base64_url.clone(),
        aead: fscp_crypto::rke::RecipientKeyEnvelopeAead {
            name: wire.aead.name.clone(),
            nonce_base64_url: wire.aead.nonce_base64_url.clone(),
        },
        ciphertext_base64_url: wire.ciphertext_base64_url.clone(),
    }
}

/// `sortRecipients`: `(userUuid, deviceUuid)` by code units, lowercased.
pub(crate) fn sort_recipients(mut recipients: Vec<FscpRecipientWire>) -> Vec<FscpRecipientWire> {
    recipients.sort_by(|a, b| {
        compare_code_units(&a.user_uuid.to_lowercase(), &b.user_uuid.to_lowercase()).then_with(
            || compare_code_units(&a.device_uuid.to_lowercase(), &b.device_uuid.to_lowercase()),
        )
    });
    recipients
}

fn plaintext_json(
    plaintext: &Value,
    franking_key: Option<&FrankingKey>,
) -> Result<Value, serde_json::Error> {
    let mut value = plaintext.clone();
    if let Some(key) = franking_key
        && let Value::Object(map) = &mut value
    {
        map.insert(
            "frankingKeyBase64Url".to_string(),
            Value::String(base64url::encode(key.as_bytes())),
        );
    }
    Ok(value)
}

fn read_optional_franking_key_base64_url(parsed: &Value) -> Option<String> {
    let value = parsed.get("frankingKeyBase64Url")?.as_str()?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn read_optional_frank_tag_base64_url_value(parsed: &Value) -> Option<String> {
    let value = parsed.get("frankTagBase64Url")?.as_str()?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn decrypt_body(
    message_key: &AeadKey,
    body_aad: &str,
    env: &FscpEnvelopeWire,
) -> Result<Vec<u8>, ()> {
    let nonce_bytes = base64url::decode(&env.aead.nonce_base64_url).map_err(|_| ())?;
    let nonce = AeadNonce::from_slice(&nonce_bytes).map_err(|_| ())?;
    let ciphertext = base64url::decode(&env.ciphertext_base64_url).map_err(|_| ())?;
    let plain =
        decrypt(message_key, &nonce, Some(body_aad.as_bytes()), &ciphertext).map_err(|_| ())?;
    Ok(plain.to_vec())
}

// ── Build ─────────────────────────────────────────────────────────────────────

/// Deterministic inputs that would otherwise come from the ambient clock / UUID
/// generator in the TS SoT (`floraNewUuid` / `floraCreatedAtIso`).
#[derive(Debug, Clone)]
pub struct FscpWireClock {
    pub message_uuid: Uuid,
    pub message_key_id: Uuid,
    /// RFC3339 UTC, byte-for-byte (no normalisation).
    pub created_at: String,
}

/// Inputs of [`build_fscp_wire_envelope`].
#[derive(Debug, Clone)]
pub struct BuildFscpWireEnvelopeParams {
    pub sender_user_uuid: Uuid,
    pub receiver_user_uuid: Uuid,
    pub sender_agreement_private_key: [u8; 32],
    pub sender_signing_private_key: Vec<u8>,
    pub receiver_agreement_public_key: [u8; 32],
    pub message_body: Option<String>,
    /// Raw plaintext JSON object, serialized as-is (plus optional franking key).
    /// When `None`, a text plaintext is built from `message_body`.
    pub message_payload: Option<Value>,
    pub emit_frank_tag: bool,
}

/// `buildFscpWireEnvelope`: build a signed, padded `fscp1:` wire for two recipients.
///
/// # Errors
///
/// [`EnvelopeBuildError::SigningKeyTooShort`] when `sender_signing_private_key`
/// is shorter than 32 bytes; [`EnvelopeBuildError::Crypto`] for a failing entropy
/// source or invalid key material; [`EnvelopeBuildError::Rke`] for a low-order
/// recipient point; [`EnvelopeBuildError::Serialize`] for an unserialisable
/// plaintext.
pub fn build_fscp_wire_envelope<R>(
    rng: &mut R,
    clock: &FscpWireClock,
    params: &BuildFscpWireEnvelopeParams,
) -> Result<String, EnvelopeBuildError>
where
    R: SecureRandom + ?Sized,
{
    let key_epoch_id = BOOTSTRAP_KEY_EPOCH_ID;
    let conversation_uuid =
        dm_conversation_uuid(&params.sender_user_uuid, &params.receiver_user_uuid);
    let sender_device_uuid = BOOTSTRAP_DEVICE_UUID;
    let receiver_device_uuid = BOOTSTRAP_DEVICE_UUID;

    let sender_agreement_secret = X25519SecretKey::from_bytes(params.sender_agreement_private_key);
    let sender_agreement_public = sender_agreement_secret.public_key();
    let receiver_agreement_public =
        X25519PublicKey::from_bytes(params.receiver_agreement_public_key);

    let sender_agreement_public_key_id =
        agreement_public_key_id(&params.sender_user_uuid, &key_epoch_id);
    let receiver_agreement_public_key_id =
        agreement_public_key_id(&params.receiver_user_uuid, &key_epoch_id);

    let conversation_s = conversation_uuid.to_string();
    let key_epoch_s = key_epoch_id.to_string();
    let message_uuid_s = clock.message_uuid.to_string();
    let message_key_id_s = clock.message_key_id.to_string();
    let sender_user_s = params.sender_user_uuid.to_string();
    let sender_device_s = sender_device_uuid.to_string();
    let receiver_user_s = params.receiver_user_uuid.to_string();
    let receiver_device_s = receiver_device_uuid.to_string();
    let sender_agreement_id_s = sender_agreement_public_key_id.to_string();
    let receiver_agreement_id_s = receiver_agreement_public_key_id.to_string();

    // RNG draw order mirrors `envelope.ts`: message key, franking key, body nonce,
    // then each recipient's ephemeral secret + salt + nonce.
    let message_key = AeadKey::from_bytes(random_bytes::<XCHACHA20_POLY1305_KEY_BYTES, R>(rng)?);
    let franking_key = if params.emit_frank_tag {
        Some(FrankingKey::from_bytes(random_bytes::<
            FSCP_FRANKING_KEY_BYTES,
            R,
        >(rng)?))
    } else {
        None
    };

    let plaintext_obj = params.message_payload.clone().unwrap_or_else(|| {
        serde_json::json!({
            "type": "blocks",
            "version": 1,
            "blocks": [{ "kind": "text", "body": params.message_body.clone().unwrap_or_default() }],
            "clientCreatedAt": clock.created_at.clone(),
        })
    });
    let plaintext_value = plaintext_json(&plaintext_obj, franking_key.as_ref())?;
    let plaintext_json = serde_json::to_string(&plaintext_value)?;
    let plaintext_utf8 = pad_plaintext_json_v1(&plaintext_json);

    let frank_tag_base64_url = franking_key.as_ref().map(|key| {
        let ctx = FrankCommitContextV1 {
            conversation_uuid,
            message_uuid: clock.message_uuid,
            sender_user_uuid: params.sender_user_uuid,
            sender_device_uuid,
            receiver_user_uuid: params.receiver_user_uuid,
            created_at: clock.created_at.clone(),
        };
        let commit = frank_commit_input_v1(&ctx, plaintext_utf8.as_bytes());
        base64url::encode(key.commit_tag(&commit).as_bytes())
    });

    let body_aad = message_body_aad_line(&MessageBodyAadParams {
        conversation_uuid: &conversation_s,
        key_epoch_id: &key_epoch_s,
        message_uuid: &message_uuid_s,
        message_key_id: &message_key_id_s,
        sender_user_uuid: &sender_user_s,
        sender_device_uuid: &sender_device_s,
        created_at: &clock.created_at,
        frank_tag_base64_url: frank_tag_base64_url.as_deref(),
    });
    let body_nonce = AeadNonce::from_bytes(random_bytes::<XCHACHA20_POLY1305_NONCE_BYTES, R>(rng)?);
    let body_cipher = encrypt(
        &message_key,
        &body_nonce,
        Some(body_aad.as_bytes()),
        plaintext_utf8.as_bytes(),
    )?;

    let rec_a = build_recipient_key_envelope(
        rng,
        &RecipientKeyEnvelopeAadParams {
            conversation_uuid: &conversation_s,
            key_epoch_id: &key_epoch_s,
            message_uuid: &message_uuid_s,
            message_key_id: &message_key_id_s,
            sender_user_uuid: &sender_user_s,
            sender_device_uuid: &sender_device_s,
            recipient_user_uuid: &receiver_user_s,
            recipient_device_uuid: &receiver_device_s,
            recipient_agreement_public_key_id: &receiver_agreement_id_s,
        },
        &receiver_agreement_public,
        &message_key,
    )?;
    let rec_b = build_recipient_key_envelope(
        rng,
        &RecipientKeyEnvelopeAadParams {
            conversation_uuid: &conversation_s,
            key_epoch_id: &key_epoch_s,
            message_uuid: &message_uuid_s,
            message_key_id: &message_key_id_s,
            sender_user_uuid: &sender_user_s,
            sender_device_uuid: &sender_device_s,
            recipient_user_uuid: &sender_user_s,
            recipient_device_uuid: &sender_device_s,
            recipient_agreement_public_key_id: &sender_agreement_id_s,
        },
        &sender_agreement_public,
        &message_key,
    )?;

    let recipient_a = FscpRecipientWire {
        user_uuid: receiver_user_s.clone(),
        device_uuid: receiver_device_s.clone(),
        recipient_key_envelope: to_wire_rke(&rec_a),
    };
    let recipient_b = FscpRecipientWire {
        user_uuid: sender_user_s.clone(),
        device_uuid: sender_device_s.clone(),
        recipient_key_envelope: to_wire_rke(&rec_b),
    };
    let recipients = sort_recipients(vec![recipient_a, recipient_b]);

    let sign_seed: [u8; ED25519_SEED_BYTES] = params
        .sender_signing_private_key
        .get(..ED25519_SEED_BYTES)
        .and_then(|s| s.try_into().ok())
        .ok_or(EnvelopeBuildError::SigningKeyTooShort)?;
    let sign_keypair = Ed25519Keypair::from_seed(&sign_seed);
    let signing_public_key = sign_keypair.public_key();

    let mut envelope = FscpEnvelopeWire {
        version: 1,
        message_uuid: message_uuid_s,
        conversation_uuid: conversation_s,
        key_epoch_id: key_epoch_s,
        sender_user_uuid: sender_user_s,
        sender_device_uuid: sender_device_s,
        message_key_id: message_key_id_s,
        created_at: clock.created_at.clone(),
        ciphertext_base64_url: base64url::encode(&body_cipher),
        aead: FscpAead {
            name: BODY_AEAD_NAME.to_string(),
            nonce_base64_url: base64url::encode(body_nonce.as_bytes()),
        },
        recipients,
        sender_signing_public_key_base64_url: Some(base64url::encode(
            signing_public_key.as_bytes(),
        )),
        frank_tag_base64_url,
        sender_signature_base64_url: None,
    };

    let sign_payload = envelope_signing_payload(&envelope)?;
    let signature = sign_keypair.sign_detached(sign_payload.as_bytes());
    envelope.sender_signature_base64_url = Some(base64url::encode(signature.as_bytes()));

    let json = serde_json::to_string(&envelope)?;
    Ok(format!(
        "{WIRE_PREFIX}{}",
        base64url::encode(json.as_bytes())
    ))
}

// ── Decrypt ───────────────────────────────────────────────────────────────────

/// Inputs of [`decrypt_fscp_wire_envelope_detailed`] and
/// [`decrypt_fscp_wire_envelope`].
#[derive(Debug, Clone, Copy)]
pub struct DecryptFscpWireEnvelopeParams<'a> {
    pub wire: &'a str,
    pub viewer_user_uuid: &'a str,
    pub agreement_private_key: &'a [u8],
    /// Read envelopes without a signature (pre-signing archives). Default false.
    pub allow_unsigned_legacy: bool,
}

/// `decryptFscpWireEnvelopeDetailed`: decrypt and return plaintext, AEAD bytes and envelope.
///
/// # Errors
///
/// [`FscpDecryptError`] with the matching [`FscpDecryptFailureCategory`].
pub fn decrypt_fscp_wire_envelope_detailed(
    params: &DecryptFscpWireEnvelopeParams<'_>,
) -> Result<FscpDecryptedWire, FscpDecryptError> {
    let inner = params.wire.strip_prefix(WIRE_PREFIX).ok_or_else(|| {
        FscpDecryptError::new(FscpDecryptFailureCategory::NotFscpWire, "Не FSCP wire.")
    })?;
    let json_bytes = base64url::decode(inner).map_err(|_| {
        FscpDecryptError::new(
            FscpDecryptFailureCategory::MalformedEnvelope,
            "Повреждённый конверт FSCP (base64/JSON/форма).",
        )
    })?;
    let env: FscpEnvelopeWire = serde_json::from_slice(&json_bytes).map_err(|_| {
        FscpDecryptError::new(
            FscpDecryptFailureCategory::MalformedEnvelope,
            "Повреждённый конверт FSCP (base64/JSON/форма).",
        )
    })?;

    verify_detached_envelope_signature(&env, params.allow_unsigned_legacy)?;

    let agreement_private = X25519SecretKey::from_slice(params.agreement_private_key).map_err(|_| {
        FscpDecryptError::new(
            FscpDecryptFailureCategory::RkeUnwrapFailed,
            "Не удалось развернуть ключ сообщения (RKE): вероятно, ключ согласования устройства не совпадает.",
        )
    })?;

    let me_norm = params.viewer_user_uuid.trim().to_lowercase();
    let row = env
        .recipients
        .iter()
        .find(|r| r.user_uuid.trim().to_lowercase() == me_norm)
        .ok_or_else(|| {
            FscpDecryptError::new(
                FscpDecryptFailureCategory::NoRecipientEntry,
                "Нет RKE для этого пользователя.",
            )
        })?;

    let rke_wire = to_crypto_rke(&row.recipient_key_envelope);
    let rke_context = RecipientKeyEnvelopeContext {
        conversation_uuid: &env.conversation_uuid,
        key_epoch_id: &env.key_epoch_id,
        message_uuid: &env.message_uuid,
        message_key_id: &env.message_key_id,
        sender_user_uuid: &env.sender_user_uuid,
        sender_device_uuid: &env.sender_device_uuid,
        recipient_user_uuid: &row.user_uuid,
        recipient_device_uuid: &row.device_uuid,
    };
    let message_key = open_recipient_key_envelope(&rke_wire, &rke_context, &agreement_private)
        .map_err(|_| {
            FscpDecryptError::new(
                FscpDecryptFailureCategory::RkeUnwrapFailed,
                "Не удалось развернуть ключ сообщения (RKE): вероятно, ключ согласования устройства не совпадает.",
            )
        })?;

    let body_aad = message_body_aad_line(&MessageBodyAadParams {
        conversation_uuid: &env.conversation_uuid,
        key_epoch_id: &env.key_epoch_id,
        message_uuid: &env.message_uuid,
        message_key_id: &env.message_key_id,
        sender_user_uuid: &env.sender_user_uuid,
        sender_device_uuid: &env.sender_device_uuid,
        created_at: &env.created_at,
        frank_tag_base64_url: env.frank_tag_base64_url.as_deref(),
    });

    let plain = decrypt_body(&message_key, &body_aad, &env).map_err(|_| {
        FscpDecryptError::new(
            FscpDecryptFailureCategory::BodyDecryptFailed,
            "AEAD тела сообщения не расшифровался (ключ/AAD не совпали).",
        )
    })?;

    let parsed: Value = serde_json::from_slice(&plain).map_err(|_| {
        FscpDecryptError::new(
            FscpDecryptFailureCategory::MalformedPlaintext,
            "Расшифрованный plaintext сообщения имеет неверную форму.",
        )
    })?;
    let plaintext = normalize_fscp_message_plaintext(&parsed).map_err(|_| {
        FscpDecryptError::new(
            FscpDecryptFailureCategory::MalformedPlaintext,
            "Расшифрованный plaintext сообщения имеет неверную форму.",
        )
    })?;
    let franking_key_base64_url = read_optional_franking_key_base64_url(&parsed);

    Ok(FscpDecryptedWire {
        plaintext,
        plaintext_utf8: plain,
        envelope: env,
        franking_key_base64_url,
    })
}

/// `decryptFscpWireEnvelope`: decrypt and return only the plaintext.
///
/// # Errors
///
/// [`FscpDecryptError`] with the matching [`FscpDecryptFailureCategory`].
pub fn decrypt_fscp_wire_envelope(
    params: &DecryptFscpWireEnvelopeParams<'_>,
) -> Result<FscpMessagePlaintext, FscpDecryptError> {
    Ok(decrypt_fscp_wire_envelope_detailed(params)?.plaintext)
}

/// `isFscpWirePayload`.
#[must_use]
pub fn is_fscp_wire_payload(s: Option<&str>) -> bool {
    matches!(s, Some(s) if s.starts_with(WIRE_PREFIX))
}

/// `peekFscpWireFrankTagBase64Url`: the frank tag without decrypting; `None` on
/// a missing/malformed field or a non-`fscp1:`/malformed wire.
#[must_use]
pub fn peek_fscp_wire_frank_tag_base64_url(wire: Option<&str>) -> Option<String> {
    let inner = wire?.strip_prefix(WIRE_PREFIX)?;
    let json_bytes = base64url::decode(inner).ok()?;
    let value: Value = serde_json::from_slice(&json_bytes).ok()?;
    read_optional_frank_tag_base64_url_value(&value)
}
