//! FCS-2 DM envelope build/open (`fscp_v2.md` §6, §8).
//!
//! Build and open are split from the ratchet by design: the caller advances a
//! directed session per recipient (`FSCP2-2` ratchet), passes the resulting
//! message key here, and receives the exact §6 wire. Signing is a port
//! ([`EnvelopeSignerV2`]) so private signing material stays in the caller's
//! sealed storage; this crate never holds a device signing key.
//!
//! Randomness (body key and AEAD nonces) enters only through
//! [`SecureRandom`], in a fixed order: body key (32), body nonce (24), then one
//! 24-byte key-wrap nonce per recipient in canonical `(userUuid, deviceUuid)`
//! order.

use fscp_core::v2::{
    EnvelopeErrorV2, EnvelopeRecipientPolicyV2, FSCP_V2_MAX_BODY_CIPHER_BYTES,
    FSCP_V2_MAX_TEXT_BYTES, FSCP_V2_ML_DSA_65_PUBLIC_KEY_BYTES, FSCP_V2_ML_DSA_65_SIGNATURE_BYTES,
    FSCP_V2_ML_KEM_768_CIPHERTEXT_BYTES, MessageBodyAadInputV2, MessageEnvelopeV2,
    MessagePlaintextErrorV2, PaddingV2, RecipientKeyEnvelopeAadInputV2, RecipientV2,
    SenderSignatureV2, SenderSigningPublicKeyV2, canonical_json_v2_bytes,
    decode_base64url_strict_v2, encode_base64url_v2, encode_fscp2_wire_v2, envelope_body_aad_v2,
    envelope_signature_preimage_v2, message_body_aad_v2, pad_plaintext_json_v2, padding_v2,
    parse_created_at_v2, parse_fscp2_wire_v2, recipient_key_envelope_aad_for_v2,
    recipient_key_envelope_aad_v2, validate_envelope_policy_v2, validate_message_envelope_v2,
    validate_message_plaintext_v2, validate_padded_plaintext_json_v2, verify_envelope_sender_v2,
};
use fscp_crypto::v2::{
    AEAD_NONCE_BYTES, MessageKey, SecureRandom, X25519PublicKey, aead_decrypt_v2, aead_encrypt_v2,
    random_bytes_v2,
};
use serde_json::{Map, Value, json};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::v2::error::{EnvelopeError, RatchetError};
use crate::v2::ratchet::RatchetHeader;
use crate::v2::session::FscpV2SessionState;

/// Body key length.
pub const FSCP_V2_BODY_KEY_BYTES: usize = 32;
/// Wrapped body key length: 32-byte key + 16-byte tag.
pub const FSCP_V2_WRAPPED_BODY_KEY_BYTES: usize = 48;
/// `sessionId` length.
pub const FSCP_V2_SESSION_ID_BYTES: usize = 32;

/// Random body key; zeroized on drop and redacted in `Debug`.
#[derive(Clone)]
pub struct BodyKeyV2(Zeroizing<[u8; FSCP_V2_BODY_KEY_BYTES]>);

impl BodyKeyV2 {
    /// Raw body key bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; FSCP_V2_BODY_KEY_BYTES] {
        &self.0
    }
}

impl core::fmt::Debug for BodyKeyV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("BodyKeyV2(<redacted>)")
    }
}

/// Hybrid envelope signer port (§6.4). The caller owns the keys.
pub trait EnvelopeSignerV2 {
    /// `senderSigningPublicKey` placed into the envelope.
    fn signing_public_key(&self) -> SenderSigningPublicKeyV2;
    /// Sign the exact preimage with both halves.
    ///
    /// # Errors
    ///
    /// Caller-defined; surfaced as [`EnvelopeError::Signer`].
    fn sign(&self, preimage: &[u8]) -> Result<SenderSignatureV2, String>;
}

/// Handshake block for one recipient (§6.1).
#[derive(Debug, Clone)]
pub struct HandshakeInputV2 {
    /// Must equal the recipient entry `recipientDeviceKeyId`.
    pub recipient_device_key_id: Uuid,
    /// Recipient signed pre-key used in the PQXDH transcript.
    pub recipient_signed_pre_key_id: Uuid,
    /// Recipient one-time pre-key, or `None` for the signed-pre-key fallback.
    pub recipient_one_time_pre_key_id: Option<Uuid>,
    /// Initiator ephemeral X25519 public key.
    pub ephemeral_public_key: X25519PublicKey,
    /// ML-KEM-768 ciphertext (1088 bytes).
    pub ml_kem_ciphertext: Vec<u8>,
}

/// One recipient entry of a message being built.
#[derive(Debug, Clone)]
pub struct RecipientEnvelopeInputV2 {
    /// Recipient user.
    pub user_uuid: Uuid,
    /// Recipient device.
    pub device_uuid: Uuid,
    /// `deviceKeyId` of the recipient device in its own epoch.
    pub recipient_device_key_id: Uuid,
    /// Ratchet header from the directed session.
    pub ratchet_header: RatchetHeader,
    /// Handshake block while the session is unacknowledged.
    pub handshake: Option<HandshakeInputV2>,
    /// Ratchet message key for this recipient.
    pub message_key: MessageKey,
}

/// Everything needed to build one DM envelope.
#[derive(Debug, Clone)]
pub struct DmEnvelopeInputV2<'a> {
    /// DM `conversationUuid`.
    pub conversation_uuid: Uuid,
    /// Sender's primary epoch.
    pub key_epoch_id: Uuid,
    /// `messageUuid` (UUIDv7).
    pub message_uuid: Uuid,
    /// `messageKeyId` (UUIDv7).
    pub message_key_id: Uuid,
    /// Sender user.
    pub sender_user_uuid: Uuid,
    /// Sender device.
    pub sender_device_uuid: Uuid,
    /// `YYYY-MM-DDTHH:MM:SS.sssZ`.
    pub created_at: &'a str,
    /// Compact plaintext JSON object (§6.2).
    pub plaintext: &'a Value,
    /// Recipient entries; sorted by the builder.
    pub recipients: &'a [RecipientEnvelopeInputV2],
    /// Active-bundle copy; required exactly when a handshake is present.
    pub sender_device_key_bundle: Option<&'a Value>,
    /// Base64url frank tag or `None` (`frank:-`).
    pub frank_tag_base64_url: Option<&'a str>,
}

/// Built envelope plus the local body key.
#[derive(Debug, Clone)]
pub struct BuiltDmEnvelopeV2 {
    /// Full `MessageEnvelopeV2` JSON with `senderSignature`.
    pub envelope: Value,
    /// `fscp2:` wire string.
    pub wire: String,
    /// Validated view of [`Self::envelope`].
    pub parsed: MessageEnvelopeV2,
    /// Random body key; store locally to read the sent message.
    pub body_key: BodyKeyV2,
    /// §6.2 bucket of the plaintext.
    pub padding: PaddingV2,
}

/// Build and sign one DM envelope.
///
/// # Errors
///
/// [`EnvelopeError`] for a bad plaintext/date, a handshake/bundle mismatch,
/// a size limit, a signer failure or a recipient-policy violation.
pub fn build_dm_envelope_v2<R, S>(
    rng: &mut R,
    signer: &S,
    input: &DmEnvelopeInputV2<'_>,
    policy: &EnvelopeRecipientPolicyV2<'_>,
) -> Result<BuiltDmEnvelopeV2, EnvelopeError>
where
    R: SecureRandom + ?Sized,
    S: EnvelopeSignerV2 + ?Sized,
{
    parse_created_at_v2(input.created_at).map_err(|_| EnvelopeError::InvalidCreatedAt)?;
    validate_message_plaintext_v2(input.plaintext)?;
    let plaintext_json =
        serde_json::to_string(input.plaintext).map_err(|_| EnvelopeError::PlaintextNotObject)?;
    let padding = padding_v2(&plaintext_json)?;
    let padded = pad_plaintext_json_v2(&plaintext_json)?;
    if padded.len() > FSCP_V2_MAX_TEXT_BYTES {
        return Err(EnvelopeError::Core(EnvelopeErrorV2::EnvelopeTooLarge(
            "padded plaintext exceeds 20 KiB",
        )));
    }

    let body_key: [u8; FSCP_V2_BODY_KEY_BYTES] = random_bytes_v2(rng)?;
    let body_nonce: [u8; AEAD_NONCE_BYTES] = random_bytes_v2(rng)?;

    let body_aad_line = message_body_aad_v2(&MessageBodyAadInputV2 {
        conversation_uuid: &input.conversation_uuid.to_string(),
        key_epoch_id: &input.key_epoch_id.to_string(),
        message_uuid: &input.message_uuid.to_string(),
        message_key_id: &input.message_key_id.to_string(),
        sender_user_uuid: &input.sender_user_uuid.to_string(),
        sender_device_uuid: &input.sender_device_uuid.to_string(),
        created_at: input.created_at,
        frank_tag_base64_url: input.frank_tag_base64_url,
    });
    let body_ciphertext = aead_encrypt_v2(
        &body_key,
        &body_nonce,
        body_aad_line.as_bytes(),
        padded.as_bytes(),
    )?;
    if body_ciphertext.len() > FSCP_V2_MAX_BODY_CIPHER_BYTES {
        return Err(EnvelopeError::Core(EnvelopeErrorV2::EnvelopeTooLarge(
            "body ciphertext exceeds 64 KiB",
        )));
    }

    let mut ordered: Vec<&RecipientEnvelopeInputV2> = input.recipients.iter().collect();
    ordered.sort_by_key(|recipient| (recipient.user_uuid, recipient.device_uuid));

    let mut entries = Vec::with_capacity(ordered.len());
    let mut any_handshake = false;
    for recipient in ordered {
        let header = &recipient.ratchet_header;
        if decode_base64url_strict_v2(&header.session_id)
            .map_err(|_| EnvelopeError::Core(EnvelopeErrorV2::Malformed("sessionId")))?
            .len()
            != FSCP_V2_SESSION_ID_BYTES
        {
            return Err(EnvelopeError::Core(EnvelopeErrorV2::Malformed(
                "ratchetHeader.sessionIdBase64Url must be 32 bytes",
            )));
        }
        if let Some(handshake) = &recipient.handshake {
            if handshake.recipient_device_key_id != recipient.recipient_device_key_id {
                return Err(EnvelopeError::HandshakeDeviceKeyMismatch);
            }
            if handshake.ml_kem_ciphertext.len() != FSCP_V2_ML_KEM_768_CIPHERTEXT_BYTES {
                return Err(EnvelopeError::Core(EnvelopeErrorV2::Malformed(
                    "handshake.kemCiphertextBase64Url must be 1088 bytes",
                )));
            }
            any_handshake = true;
        }
        let nonce: [u8; AEAD_NONCE_BYTES] = random_bytes_v2(rng)?;
        let dh_public = encode_base64url_v2(header.dh_public.as_bytes());
        let aad_line = recipient_key_envelope_aad_v2(&RecipientKeyEnvelopeAadInputV2 {
            conversation_uuid: &input.conversation_uuid.to_string(),
            key_epoch_id: &input.key_epoch_id.to_string(),
            message_uuid: &input.message_uuid.to_string(),
            message_key_id: &input.message_key_id.to_string(),
            sender_user_uuid: &input.sender_user_uuid.to_string(),
            sender_device_uuid: &input.sender_device_uuid.to_string(),
            recipient_user_uuid: &recipient.user_uuid.to_string(),
            recipient_device_uuid: &recipient.device_uuid.to_string(),
            recipient_device_key_id: &recipient.recipient_device_key_id.to_string(),
            session_id_base64_url: &header.session_id,
            dh_public_base64_url: &dh_public,
            pn: header.pn,
            n: header.n,
            frank_tag_base64_url: input.frank_tag_base64_url,
        });
        let wrapped = aead_encrypt_v2(
            recipient.message_key.as_bytes(),
            &nonce,
            aad_line.as_bytes(),
            &body_key,
        )?;
        if wrapped.len() != FSCP_V2_WRAPPED_BODY_KEY_BYTES {
            return Err(EnvelopeError::Core(EnvelopeErrorV2::Malformed(
                "wrappedBodyKey must be 48 bytes",
            )));
        }
        let handshake = recipient.handshake.as_ref().map(|handshake| {
            json!({
                "version": 2,
                "sessionIdBase64Url": header.session_id,
                "recipientDeviceKeyId": handshake.recipient_device_key_id.to_string(),
                "recipientSignedPreKeyId": handshake.recipient_signed_pre_key_id.to_string(),
                "recipientOneTimePreKeyId": handshake
                    .recipient_one_time_pre_key_id
                    .map(|id| id.to_string()),
                "ephemeralPublicKeyBase64Url": encode_base64url_v2(
                    handshake.ephemeral_public_key.as_bytes(),
                ),
                "kemCiphertextBase64Url": encode_base64url_v2(&handshake.ml_kem_ciphertext),
            })
        });
        entries.push(json!({
            "userUuid": recipient.user_uuid.to_string(),
            "deviceUuid": recipient.device_uuid.to_string(),
            "recipientDeviceKeyId": recipient.recipient_device_key_id.to_string(),
            "ratchetHeader": {
                "sessionIdBase64Url": header.session_id,
                "dhPublicBase64Url": dh_public,
                "pn": header.pn,
                "n": header.n,
            },
            "handshake": handshake,
            "keyAead": {
                "name": "xchacha20-poly1305",
                "nonceBase64Url": encode_base64url_v2(&nonce),
            },
            "wrappedBodyKeyBase64Url": encode_base64url_v2(&wrapped),
        }));
    }

    match (input.sender_device_key_bundle, any_handshake) {
        (Some(_), false) | (None, true) => return Err(EnvelopeError::HandshakeBundleMismatch),
        _ => {}
    }

    let signing_public_key = signer.signing_public_key();
    if signing_public_key.ml_dsa_65_public_key.len() != FSCP_V2_ML_DSA_65_PUBLIC_KEY_BYTES {
        return Err(EnvelopeError::Signer(
            "ML-DSA-65 signing public key must be 1952 bytes".to_string(),
        ));
    }
    let mut without_signature = Map::new();
    without_signature.insert("version".to_string(), json!(2));
    without_signature.insert("cryptoSuite".to_string(), json!("FCS-2"));
    without_signature.insert(
        "messageUuid".to_string(),
        json!(input.message_uuid.to_string()),
    );
    without_signature.insert(
        "conversationUuid".to_string(),
        json!(input.conversation_uuid.to_string()),
    );
    without_signature.insert(
        "keyEpochId".to_string(),
        json!(input.key_epoch_id.to_string()),
    );
    without_signature.insert(
        "senderUserUuid".to_string(),
        json!(input.sender_user_uuid.to_string()),
    );
    without_signature.insert(
        "senderDeviceUuid".to_string(),
        json!(input.sender_device_uuid.to_string()),
    );
    without_signature.insert(
        "messageKeyId".to_string(),
        json!(input.message_key_id.to_string()),
    );
    without_signature.insert("createdAt".to_string(), json!(input.created_at));
    without_signature.insert("recipients".to_string(), Value::Array(entries));
    without_signature.insert(
        "senderDeviceKeyBundle".to_string(),
        input
            .sender_device_key_bundle
            .cloned()
            .unwrap_or(Value::Null),
    );
    without_signature.insert(
        "ciphertextBase64Url".to_string(),
        json!(encode_base64url_v2(&body_ciphertext)),
    );
    without_signature.insert(
        "aead".to_string(),
        json!({
            "name": "xchacha20-poly1305",
            "nonceBase64Url": encode_base64url_v2(&body_nonce),
        }),
    );
    without_signature.insert(
        "senderSigningPublicKey".to_string(),
        json!({
            "ed25519Base64Url": encode_base64url_v2(&signing_public_key.ed25519_public_key),
            "mlDsa65Base64Url": encode_base64url_v2(&signing_public_key.ml_dsa_65_public_key),
        }),
    );
    without_signature.insert(
        "frankTagBase64Url".to_string(),
        input
            .frank_tag_base64_url
            .map_or(Value::Null, |tag| json!(tag)),
    );

    let without_signature = Value::Object(without_signature);
    let canonical = canonical_json_v2_bytes(&without_signature)
        .map_err(|_| EnvelopeError::Core(EnvelopeErrorV2::Malformed("canonical envelope")))?;
    let preimage = envelope_signature_preimage_v2(&canonical);
    let signature = signer.sign(&preimage).map_err(EnvelopeError::Signer)?;
    if signature.ml_dsa_65_signature.len() != FSCP_V2_ML_DSA_65_SIGNATURE_BYTES {
        return Err(EnvelopeError::Signer(
            "ML-DSA-65 signature must be 3309 bytes".to_string(),
        ));
    }

    let mut envelope = without_signature;
    if let Some(map) = envelope.as_object_mut() {
        map.insert(
            "senderSignature".to_string(),
            json!({
                "ed25519Base64Url": encode_base64url_v2(&signature.ed25519_signature),
                "mlDsa65Base64Url": encode_base64url_v2(&signature.ml_dsa_65_signature),
            }),
        );
    } else {
        return Err(EnvelopeError::Core(EnvelopeErrorV2::Malformed(
            "envelope object",
        )));
    }

    let parsed = validate_message_envelope_v2(&envelope)?;
    validate_envelope_policy_v2(&parsed, policy)?;
    let wire = encode_fscp2_wire_v2(&envelope)?;
    Ok(BuiltDmEnvelopeV2 {
        envelope,
        wire,
        parsed,
        body_key: BodyKeyV2(Zeroizing::new(body_key)),
        padding,
    })
}

/// This device's recipient view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnEnvelopeRecipientV2 {
    /// Own user.
    pub user_uuid: Uuid,
    /// Own device.
    pub device_uuid: Uuid,
    /// Own `deviceKeyId`.
    pub device_key_id: Uuid,
}

/// Opened envelope.
#[derive(Debug, Clone)]
pub struct OpenedDmEnvelopeV2 {
    /// Validated envelope.
    pub envelope: MessageEnvelopeV2,
    /// Recipient entry addressed to this device.
    pub recipient: RecipientV2,
    /// Body key recovered from the recipient wrap.
    pub body_key: BodyKeyV2,
    /// Padded plaintext (validated).
    pub padded_plaintext: String,
    /// Unpadded compact JSON.
    pub plaintext_json: String,
}

/// Envelope whose sender bundle and both signatures verified (§6.4 order).
#[derive(Debug, Clone)]
pub struct VerifiedDmEnvelopeV2 {
    envelope: MessageEnvelopeV2,
    wire: String,
}

impl VerifiedDmEnvelopeV2 {
    /// Validated envelope.
    #[must_use]
    pub fn envelope(&self) -> &MessageEnvelopeV2 {
        &self.envelope
    }

    /// The exact `fscp2:` wire that was verified.
    #[must_use]
    pub fn wire(&self) -> &str {
        &self.wire
    }
}

/// Parse and verify the sender before any unwrap (§6.4/§6.5).
///
/// The bundle/account binding, `senderSigningPublicKey` and both envelope
/// signatures are checked; registry or cached-bundle anchoring stays with the
/// caller, which can compare [`VerifiedDmEnvelopeV2::envelope`].
///
/// # Errors
///
/// [`EnvelopeError`] for a structural/size failure, a failed bundle or a failed
/// hybrid signature.
pub fn verify_dm_envelope_v2(wire: &str) -> Result<VerifiedDmEnvelopeV2, EnvelopeError> {
    let envelope = parse_fscp2_wire_v2(wire)?;
    verify_envelope_sender_v2(&envelope)?;
    Ok(VerifiedDmEnvelopeV2 {
        envelope,
        wire: wire.to_string(),
    })
}

/// Locate this device's single recipient entry without decrypting.
///
/// Returns [`EnvelopeError::RecipientNotFound`] when no entry names this
/// device, [`EnvelopeError::RecipientAmbiguous`] when several do, and
/// [`EnvelopeError::HandshakeDeviceKeyMismatch`] when the handshake names
/// another `deviceKeyId`. The replay probe uses it to read
/// `(sessionId, dhPublic, n)` before any unwrap.
pub fn recipient_entry_for_device_v2<'a>(
    envelope: &'a MessageEnvelopeV2,
    own: &OwnEnvelopeRecipientV2,
) -> Result<&'a RecipientV2, EnvelopeError> {
    let mut matches = envelope.recipients.iter().filter(|recipient| {
        recipient.user_uuid == own.user_uuid
            && recipient.device_uuid == own.device_uuid
            && recipient.recipient_device_key_id == own.device_key_id
    });
    let recipient = matches.next().ok_or(EnvelopeError::RecipientNotFound)?;
    if matches.next().is_some() {
        return Err(EnvelopeError::RecipientAmbiguous);
    }
    if let Some(handshake) = &recipient.handshake
        && handshake.recipient_device_key_id != own.device_key_id
    {
        return Err(EnvelopeError::HandshakeDeviceKeyMismatch);
    }
    Ok(recipient)
}

fn open_with_key(
    envelope: MessageEnvelopeV2,
    recipient: RecipientV2,
    message_key: &MessageKey,
) -> Result<OpenedDmEnvelopeV2, EnvelopeError> {
    let key_aead_nonce: [u8; AEAD_NONCE_BYTES] =
        decode_base64url_strict_v2(&recipient.key_aead_nonce_base64_url)
            .map_err(|_| EnvelopeError::Core(EnvelopeErrorV2::Malformed("keyAead nonce")))?
            .try_into()
            .map_err(|_| EnvelopeError::Core(EnvelopeErrorV2::Malformed("keyAead nonce length")))?;
    let key_aad = recipient_key_envelope_aad_for_v2(&envelope, &recipient);
    let wrapped_body_key = decode_base64url_strict_v2(&recipient.wrapped_body_key_base64_url)
        .map_err(|_| EnvelopeError::Core(EnvelopeErrorV2::Malformed("wrappedBodyKey")))?;
    let body_key = aead_decrypt_v2(
        message_key.as_bytes(),
        &key_aead_nonce,
        key_aad.as_bytes(),
        &wrapped_body_key,
    )?;
    let body_key: [u8; FSCP_V2_BODY_KEY_BYTES] = body_key
        .try_into()
        .map_err(|_| EnvelopeError::BodyKeyLength)?;

    let body_nonce: [u8; AEAD_NONCE_BYTES] =
        decode_base64url_strict_v2(&envelope.body_aead_nonce_base64_url)
            .map_err(|_| EnvelopeError::Core(EnvelopeErrorV2::Malformed("body nonce")))?
            .try_into()
            .map_err(|_| EnvelopeError::Core(EnvelopeErrorV2::Malformed("body nonce length")))?;
    let body_aad = envelope_body_aad_v2(&envelope);
    let ciphertext = decode_base64url_strict_v2(&envelope.ciphertext_base64_url)
        .map_err(|_| EnvelopeError::Core(EnvelopeErrorV2::Malformed("ciphertext")))?;
    let padded_bytes = aead_decrypt_v2(&body_key, &body_nonce, body_aad.as_bytes(), &ciphertext)?;
    if padded_bytes.len() > FSCP_V2_MAX_TEXT_BYTES {
        return Err(EnvelopeError::Core(EnvelopeErrorV2::EnvelopeTooLarge(
            "padded plaintext exceeds 20 KiB",
        )));
    }
    let padded_plaintext = String::from_utf8(padded_bytes)
        .map_err(|_| EnvelopeError::Core(EnvelopeErrorV2::Malformed("plaintext is not UTF-8")))?;
    let plaintext_json = validate_padded_plaintext_json_v2(&padded_plaintext)?;
    let plaintext: Value = serde_json::from_str(&plaintext_json).map_err(|_| {
        EnvelopeError::Plaintext(MessagePlaintextErrorV2::Malformed("plaintext is not JSON"))
    })?;
    validate_message_plaintext_v2(&plaintext)?;
    Ok(OpenedDmEnvelopeV2 {
        envelope,
        recipient,
        body_key: BodyKeyV2(Zeroizing::new(body_key)),
        padded_plaintext,
        plaintext_json,
    })
}

/// Open one recipient entry with an explicitly supplied ratchet message key.
///
/// Low-level: call [`verify_dm_envelope_v2`] (or
/// [`open_verified_dm_envelope_with_message_key_v2`]) before unwrapping in
/// production paths.
///
/// # Errors
///
/// [`EnvelopeError`] when the entry is absent/duplicated, the AAD or tag does
/// not verify, or the padding is not canonical.
pub fn open_dm_envelope_with_message_key_v2(
    wire: &str,
    own: &OwnEnvelopeRecipientV2,
    message_key: &MessageKey,
) -> Result<OpenedDmEnvelopeV2, EnvelopeError> {
    let envelope = parse_fscp2_wire_v2(wire)?;
    let recipient = recipient_entry_for_device_v2(&envelope, own)?.clone();
    open_with_key(envelope, recipient, message_key)
}

/// Open a verified envelope with an explicitly supplied message key.
///
/// # Errors
///
/// [`EnvelopeError`] when the entry is absent/duplicated, the AAD or tag does
/// not verify, or the padding is not canonical.
pub fn open_verified_dm_envelope_with_message_key_v2(
    verified: &VerifiedDmEnvelopeV2,
    own: &OwnEnvelopeRecipientV2,
    message_key: &MessageKey,
) -> Result<OpenedDmEnvelopeV2, EnvelopeError> {
    let recipient = recipient_entry_for_device_v2(&verified.envelope, own)?.clone();
    open_with_key(verified.envelope.clone(), recipient, message_key)
}

/// Open one recipient entry through the directed ratchet session.
///
/// Low-level: call [`verify_dm_envelope_v2`] first in production paths.
/// Duplicates are returned as [`EnvelopeError::Duplicate`] without touching the
/// session or the mismatch counter (D37); a successful open resets that counter.
///
/// # Errors
///
/// [`EnvelopeError`] as in [`open_dm_envelope_with_message_key_v2`], plus
/// [`EnvelopeError::Duplicate`]/[`EnvelopeError::UnknownSession`] and the
/// ratchet's own limit errors.
pub fn open_dm_envelope_v2<R>(
    wire: &str,
    own: &OwnEnvelopeRecipientV2,
    session: &mut FscpV2SessionState,
    rng: &mut R,
) -> Result<OpenedDmEnvelopeV2, EnvelopeError>
where
    R: SecureRandom + ?Sized,
{
    let envelope = parse_fscp2_wire_v2(wire)?;
    open_parsed_dm_envelope_v2(envelope, own, session, rng)
}

/// Open a verified envelope through the directed ratchet session.
///
/// # Errors
///
/// [`EnvelopeError`] as in [`open_dm_envelope_v2`].
pub fn open_verified_dm_envelope_v2<R>(
    verified: &VerifiedDmEnvelopeV2,
    own: &OwnEnvelopeRecipientV2,
    session: &mut FscpV2SessionState,
    rng: &mut R,
) -> Result<OpenedDmEnvelopeV2, EnvelopeError>
where
    R: SecureRandom + ?Sized,
{
    open_parsed_dm_envelope_v2(verified.envelope.clone(), own, session, rng)
}

fn open_parsed_dm_envelope_v2<R>(
    envelope: MessageEnvelopeV2,
    own: &OwnEnvelopeRecipientV2,
    session: &mut FscpV2SessionState,
    rng: &mut R,
) -> Result<OpenedDmEnvelopeV2, EnvelopeError>
where
    R: SecureRandom + ?Sized,
{
    let recipient = recipient_entry_for_device_v2(&envelope, own)?.clone();
    let header = RatchetHeader {
        session_id: recipient.ratchet_header.session_id_base64_url.clone(),
        dh_public: X25519PublicKey::from_bytes(
            decode_base64url_strict_v2(&recipient.ratchet_header.dh_public_base64_url)
                .map_err(|_| EnvelopeError::Core(EnvelopeErrorV2::Malformed("dhPublic")))?
                .try_into()
                .map_err(|_| EnvelopeError::Core(EnvelopeErrorV2::Malformed("dhPublic length")))?,
        ),
        pn: recipient.ratchet_header.pn,
        n: recipient.ratchet_header.n,
    };
    let message_key = session
        .receive_message_key(&header, rng)
        .map_err(|error| match error {
            RatchetError::Duplicate => EnvelopeError::Duplicate,
            RatchetError::SessionIdMismatch => EnvelopeError::UnknownSession,
            other => EnvelopeError::Ratchet(other),
        })?;
    let opened = open_with_key(envelope, recipient, &message_key)?;
    session.note_decrypted();
    Ok(opened)
}
