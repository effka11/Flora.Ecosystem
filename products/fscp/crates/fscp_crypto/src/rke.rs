//! FSCP recipient key envelope (RKE) — byte parity with
//! `products/fscp/ts/src/rke.ts` and `documents/security/fscp.md` §Key agreement v1.
//!
//! Every recipient device gets its own X25519 ephemeral:
//! `ss = X25519(ephemeral_private, recipient_agreement_public)`,
//! `wrapKey = HKDF-SHA-256(salt, ss, info = AAD line)` and
//! `ciphertext = XChaCha20-Poly1305(wrapKey, nonce, messageKey, aad = AAD line)`.
//! The AAD line is [`crate::aad::recipient_key_envelope_aad_line`] — the only
//! binding between the wrapped key and the envelope metadata, so a substituted
//! conversation/message/device id breaks the tag instead of decrypting elsewhere.
//!
//! The ephemeral secret, salt and nonce are fresh per envelope; the wrap key and
//! the unwrapped message key stay in zeroizing wrappers, and every malformed
//! length, low-order peer point or failed tag becomes a typed [`RkeError`]
//! instead of a panic.

use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::aad::{RecipientKeyEnvelopeAadParams, recipient_key_envelope_aad_line};
use crate::aead::{AeadKey, AeadNonce, XCHACHA20_POLY1305_NONCE_BYTES, decrypt, encrypt};
use crate::base64url;
use crate::error::CryptoError;
use crate::random::{SecureRandom, random_bytes};
use crate::x25519::{
    X25519_SECRET_KEY_BYTES, X25519PublicKey, X25519SecretKey, X25519SharedSecret, scalarmult,
    scalarmult_base,
};

/// `recipientKeyEnvelope.version` of the frozen v1 wire.
pub const RKE_VERSION: u8 = 1;
/// `recipientKeyEnvelope.algorithm` (`FSCP.md` §Key agreement v1).
pub const RKE_ALGORITHM: &str = "x25519-hkdf-xchacha20poly1305";
/// `recipientKeyEnvelope.aead.name`.
pub const RKE_AEAD_NAME: &str = "xchacha20-poly1305";
/// AEAD plaintext of one RKE — exactly the message key.
pub const RKE_MESSAGE_KEY_BYTES: usize = crate::aead::XCHACHA20_POLY1305_KEY_BYTES;
/// `ephemeralPublicKeyBase64Url` — one X25519 public key.
pub const RKE_EPHEMERAL_KEY_BYTES: usize = X25519_SECRET_KEY_BYTES;
/// HKDF salt: 32 random bytes, unique per envelope.
pub const RKE_SALT_BYTES: usize = 32;
/// RKE nonce length (`crypto_aead_xchacha20poly1305_ietf_NPUBBYTES`).
pub const RKE_NONCE_BYTES: usize = XCHACHA20_POLY1305_NONCE_BYTES;

/// Failure of one RKE operation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RkeError {
    /// A primitive refused the input (length, low-order point, AEAD tag, RNG).
    #[error(transparent)]
    Crypto(#[from] CryptoError),
    /// HKDF expansion failed: the AAD line exceeds the RFC 5869 `info` limit.
    #[error("rke: HKDF expansion failed (AAD line exceeds the RFC 5869 limit)")]
    KdfExpand,
    /// `recipientKeyEnvelope.version` is not [`RKE_VERSION`].
    #[error("rke: unsupported recipientKeyEnvelope version {0}; expected 1")]
    UnsupportedVersion(u8),
    /// `recipientKeyEnvelope.algorithm` is not [`RKE_ALGORITHM`].
    #[error(
        "rke: unsupported recipientKeyEnvelope algorithm; expected x25519-hkdf-xchacha20poly1305"
    )]
    UnsupportedAlgorithm,
    /// `recipientKeyEnvelope.aead.name` is not [`RKE_AEAD_NAME`].
    #[error("rke: unsupported recipientKeyEnvelope aead; expected xchacha20-poly1305")]
    UnsupportedAead,
    /// v1 forbids pre-keys: `preKeyId` must be `null`.
    #[error("rke: preKeyId is not supported in v1")]
    PreKeyNotSupported,
    /// The AEAD plaintext was not a 32-byte message key.
    #[error("rke: wrapped message key is {actual} bytes, expected 32")]
    MessageKeyLength {
        /// Decrypted plaintext length.
        actual: usize,
    },
}

/// `recipientKeyEnvelope.aead` — name plus the public nonce.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipientKeyEnvelopeAead {
    /// `xchacha20-poly1305`.
    pub name: String,
    /// 24-byte nonce, base64url.
    pub nonce_base64_url: String,
}

/// Wire form of one `recipients[].recipientKeyEnvelope` (v1 layout).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipientKeyEnvelope {
    /// `1`.
    pub version: u8,
    /// [`RKE_ALGORITHM`].
    pub algorithm: String,
    /// 32-byte ephemeral X25519 public key, base64url.
    pub ephemeral_public_key_base64_url: String,
    /// `recipientAgreementPublicKeyId` — UUIDv5 of the published agreement key.
    pub recipient_agreement_public_key_id: String,
    /// `preKeyId` — always `None` for v1.
    pub pre_key_id: Option<String>,
    /// 32-byte HKDF salt, base64url.
    pub salt_base64_url: String,
    /// AEAD parameters.
    pub aead: RecipientKeyEnvelopeAead,
    /// `ciphertext ‖ tag` of the wrapped message key, base64url.
    pub ciphertext_base64_url: String,
}

/// Envelope fields that feed the AAD line besides
/// `recipientAgreementPublicKeyId` (which is carried by the envelope itself).
#[derive(Debug, Clone, Copy)]
pub struct RecipientKeyEnvelopeContext<'a> {
    pub conversation_uuid: &'a str,
    pub key_epoch_id: &'a str,
    pub message_uuid: &'a str,
    pub message_key_id: &'a str,
    pub sender_user_uuid: &'a str,
    pub sender_device_uuid: &'a str,
    pub recipient_user_uuid: &'a str,
    pub recipient_device_uuid: &'a str,
}

/// One wrapped message key before it is laid out on the wire.
///
/// `wrap_key` of `rke.ts` is intentionally not returned: it is derivable from
/// the same inputs and has no consumer besides the AEAD call above.
#[derive(Debug, Clone)]
pub struct WrappedMessageKey {
    /// `crypto_scalarmult_base(ephemeral_secret)`.
    pub ephemeral_public_key: X25519PublicKey,
    /// Fresh 24-byte AEAD nonce.
    pub nonce: AeadNonce,
    /// `ciphertext ‖ tag` of the 32-byte message key.
    pub ciphertext: Vec<u8>,
}

/// `HKDF-SHA-256(salt, ss) → expand(info = AAD line, 32 bytes)`.
///
/// # Errors
///
/// [`RkeError::KdfExpand`] when the AAD line exceeds the RFC 5869 `info` limit
/// (255 × 32 bytes); every practical FSCP line is far below it.
pub fn derive_wrap_key(
    shared_secret: &X25519SharedSecret,
    salt: &[u8; RKE_SALT_BYTES],
    aad_utf8_line: &str,
) -> Result<Zeroizing<[u8; RKE_MESSAGE_KEY_BYTES]>, RkeError> {
    let hkdf = Hkdf::<Sha256>::new(Some(&salt[..]), shared_secret.as_bytes());
    let mut wrap_key = Zeroizing::new([0_u8; RKE_MESSAGE_KEY_BYTES]);
    hkdf.expand(aad_utf8_line.as_bytes(), &mut wrap_key[..])
        .map_err(|_| RkeError::KdfExpand)?;
    Ok(wrap_key)
}

/// Sender side of one RKE: wrap `message_key` for one recipient device.
///
/// `ephemeral_secret` must be fresh per envelope (the caller draws it from the
/// host CSPRNG, as `envelope.ts` does); the nonce comes from `random`.
///
/// # Errors
///
/// [`RkeError::Crypto`] for a low-order recipient point, a failing entropy
/// source or an AEAD failure; see [`derive_wrap_key`] for the KDF.
pub fn wrap_message_key<R>(
    random: &mut R,
    ephemeral_secret: &X25519SecretKey,
    recipient_agreement_public_key: &X25519PublicKey,
    salt: &[u8; RKE_SALT_BYTES],
    aad_utf8_line: &str,
    message_key: &AeadKey,
) -> Result<WrappedMessageKey, RkeError>
where
    R: SecureRandom + ?Sized,
{
    let ephemeral_public_key = scalarmult_base(ephemeral_secret);
    let shared_secret = scalarmult(ephemeral_secret, recipient_agreement_public_key)?;
    let wrap_key = derive_wrap_key(&shared_secret, salt, aad_utf8_line)?;
    let nonce = AeadNonce::from_bytes(random_bytes::<RKE_NONCE_BYTES, R>(random)?);
    let ciphertext = encrypt(
        &AeadKey::from_bytes(*wrap_key),
        &nonce,
        Some(aad_utf8_line.as_bytes()),
        message_key.as_bytes(),
    )?;
    Ok(WrappedMessageKey {
        ephemeral_public_key,
        nonce,
        ciphertext,
    })
}

/// Recipient side of one RKE: recover the 32-byte message key.
///
/// # Errors
///
/// [`RkeError::Crypto`] with [`CryptoError::AeadAuthentication`] for a wrong
/// private key, a tampered ciphertext or a different AAD line,
/// [`CryptoError::X25519WeakPublicKey`] for a low-order ephemeral point, and
/// [`RkeError::MessageKeyLength`] when the plaintext is not 32 bytes.
pub fn unwrap_message_key(
    agreement_private_key: &X25519SecretKey,
    ephemeral_public_key: &X25519PublicKey,
    salt: &[u8; RKE_SALT_BYTES],
    aad_utf8_line: &str,
    nonce: &AeadNonce,
    ciphertext: &[u8],
) -> Result<AeadKey, RkeError> {
    let shared_secret = scalarmult(agreement_private_key, ephemeral_public_key)?;
    let wrap_key = derive_wrap_key(&shared_secret, salt, aad_utf8_line)?;
    let message_key = decrypt(
        &AeadKey::from_bytes(*wrap_key),
        nonce,
        Some(aad_utf8_line.as_bytes()),
        ciphertext,
    )?;
    if message_key.len() != RKE_MESSAGE_KEY_BYTES {
        return Err(RkeError::MessageKeyLength {
            actual: message_key.len(),
        });
    }
    AeadKey::from_slice(&message_key).map_err(RkeError::from)
}

/// Build one `recipientKeyEnvelope` for the AAD line in `params`.
///
/// Draws the ephemeral secret, the salt and the AEAD nonce from `random` in the
/// same order as `oneRke` in `envelope.ts`, so a deterministic source reproduces
/// the checked-in vectors. `params.recipient_agreement_public_key_id` is copied
/// into the envelope, keeping the wire field and the AAD line one value.
///
/// # Errors
///
/// [`RkeError::Crypto`] when the entropy source fails or the recipient key is
/// low-order, and [`RkeError::KdfExpand`] for an oversized AAD line.
pub fn build_recipient_key_envelope<R>(
    random: &mut R,
    params: &RecipientKeyEnvelopeAadParams<'_>,
    recipient_agreement_public_key: &X25519PublicKey,
    message_key: &AeadKey,
) -> Result<RecipientKeyEnvelope, RkeError>
where
    R: SecureRandom + ?Sized,
{
    let ephemeral_secret =
        X25519SecretKey::from_bytes(random_bytes::<RKE_EPHEMERAL_KEY_BYTES, R>(random)?);
    let salt = random_bytes::<RKE_SALT_BYTES, R>(random)?;
    let aad_utf8_line = recipient_key_envelope_aad_line(params);
    let wrapped = wrap_message_key(
        random,
        &ephemeral_secret,
        recipient_agreement_public_key,
        &salt,
        &aad_utf8_line,
        message_key,
    )?;
    Ok(RecipientKeyEnvelope {
        version: RKE_VERSION,
        algorithm: String::from(RKE_ALGORITHM),
        ephemeral_public_key_base64_url: base64url::encode(wrapped.ephemeral_public_key.as_bytes()),
        recipient_agreement_public_key_id: String::from(params.recipient_agreement_public_key_id),
        pre_key_id: None,
        salt_base64_url: base64url::encode(&salt),
        aead: RecipientKeyEnvelopeAead {
            name: String::from(RKE_AEAD_NAME),
            nonce_base64_url: base64url::encode(wrapped.nonce.as_bytes()),
        },
        ciphertext_base64_url: base64url::encode(&wrapped.ciphertext),
    })
}

/// Open one `recipientKeyEnvelope` addressed to this device.
///
/// The AAD line is rebuilt from `context` plus the envelope's own
/// `recipientAgreementPublicKeyId`, exactly like `decryptFscpWireEnvelopeDetailed`.
///
/// # Errors
///
/// [`RkeError::UnsupportedVersion`], [`RkeError::UnsupportedAlgorithm`],
/// [`RkeError::UnsupportedAead`] or [`RkeError::PreKeyNotSupported`] for a
/// foreign envelope shape, and [`RkeError::Crypto`] for malformed base64url,
/// wrong lengths, a low-order ephemeral point or a failed AEAD tag.
pub fn open_recipient_key_envelope(
    envelope: &RecipientKeyEnvelope,
    context: &RecipientKeyEnvelopeContext<'_>,
    agreement_private_key: &X25519SecretKey,
) -> Result<AeadKey, RkeError> {
    if envelope.version != RKE_VERSION {
        return Err(RkeError::UnsupportedVersion(envelope.version));
    }
    if envelope.algorithm != RKE_ALGORITHM {
        return Err(RkeError::UnsupportedAlgorithm);
    }
    if envelope.aead.name != RKE_AEAD_NAME {
        return Err(RkeError::UnsupportedAead);
    }
    if envelope.pre_key_id.is_some() {
        return Err(RkeError::PreKeyNotSupported);
    }

    let ephemeral_public_key = X25519PublicKey::from_slice(&base64url::decode(
        &envelope.ephemeral_public_key_base64_url,
    )?)?;
    let salt =
        fixed_bytes::<RKE_SALT_BYTES>(&base64url::decode(&envelope.salt_base64_url)?, "rke salt")?;
    let nonce = AeadNonce::from_slice(&base64url::decode(&envelope.aead.nonce_base64_url)?)?;
    let ciphertext = base64url::decode(&envelope.ciphertext_base64_url)?;
    let aad_utf8_line = recipient_key_envelope_aad_line(&RecipientKeyEnvelopeAadParams {
        conversation_uuid: context.conversation_uuid,
        key_epoch_id: context.key_epoch_id,
        message_uuid: context.message_uuid,
        message_key_id: context.message_key_id,
        sender_user_uuid: context.sender_user_uuid,
        sender_device_uuid: context.sender_device_uuid,
        recipient_user_uuid: context.recipient_user_uuid,
        recipient_device_uuid: context.recipient_device_uuid,
        recipient_agreement_public_key_id: &envelope.recipient_agreement_public_key_id,
    });

    unwrap_message_key(
        agreement_private_key,
        &ephemeral_public_key,
        &salt,
        &aad_utf8_line,
        &nonce,
        &ciphertext,
    )
}

/// Copy `bytes` into a fixed-size array, reporting the observed length.
pub(crate) fn fixed_bytes<const N: usize>(
    bytes: &[u8],
    context: &'static str,
) -> Result<[u8; N], CryptoError> {
    let actual = bytes.len();
    bytes.try_into().map_err(|_| CryptoError::Length {
        context,
        expected: N,
        actual,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const RKE_VECTOR: &str =
        include_str!("../../../../../documents/test-vectors/fscp-rke-wrap-key-v1.json");

    fn vector() -> Value {
        serde_json::from_str(RKE_VECTOR).expect("checked-in vector is valid JSON")
    }

    fn s<'a>(value: &'a Value, key: &str) -> &'a str {
        value[key]
            .as_str()
            .unwrap_or_else(|| panic!("no string field {key}"))
    }

    fn bytes(value: &str) -> Vec<u8> {
        base64url::decode(value).expect("vector value is canonical base64url")
    }

    fn array<const N: usize>(value: &str) -> [u8; N] {
        bytes(value)
            .try_into()
            .unwrap_or_else(|_| panic!("vector value has length {N}"))
    }

    /// Deterministic CSPRNG that hands out a fixed byte pattern and fails the
    /// test on a length mismatch.
    fn fixed_random(
        expected_len: usize,
        value: Vec<u8>,
    ) -> impl FnMut(&mut [u8]) -> Result<(), CryptoError> {
        let mut used = false;
        move |dst: &mut [u8]| {
            assert!(!used, "source drawn twice");
            assert_eq!(dst.len(), expected_len, "unexpected draw length");
            dst.copy_from_slice(&value);
            used = true;
            Ok(())
        }
    }

    fn sequence_random(items: Vec<Vec<u8>>) -> impl FnMut(&mut [u8]) -> Result<(), CryptoError> {
        let mut index = 0;
        move |dst: &mut [u8]| {
            let Some(next) = items.get(index) else {
                return Err(CryptoError::RandomSource);
            };
            assert_eq!(next.len(), dst.len(), "unexpected draw length");
            dst.copy_from_slice(next);
            index += 1;
            Ok(())
        }
    }

    fn vector_params(vector: &Value) -> crate::aad::RecipientKeyEnvelopeAadParams<'_> {
        let uuids = &vector["uuids"];
        crate::aad::RecipientKeyEnvelopeAadParams {
            conversation_uuid: s(uuids, "conversationUuid"),
            key_epoch_id: s(uuids, "keyEpochId"),
            message_uuid: s(uuids, "messageUuid"),
            message_key_id: s(uuids, "messageKeyId"),
            sender_user_uuid: s(uuids, "senderUserUuid"),
            sender_device_uuid: s(uuids, "senderDeviceUuid"),
            recipient_user_uuid: s(uuids, "recipientUserUuid"),
            recipient_device_uuid: s(uuids, "recipientDeviceUuid"),
            recipient_agreement_public_key_id: s(uuids, "recipientAgreementPublicKeyId"),
        }
    }

    #[test]
    fn shared_secret_and_wrap_key_match_the_typescript_vector() {
        let v = vector();
        let alice_secret =
            X25519SecretKey::from_bytes(array::<32>(s(&v, "aliceEphemeralPrivateKeyBase64Url")));
        let bob_public =
            X25519PublicKey::from_bytes(array::<32>(s(&v, "bobAgreementPublicKeyBase64Url")));

        assert_eq!(
            base64url::encode(scalarmult_base(&alice_secret).as_bytes()),
            s(&v, "aliceEphemeralPublicKeyBase64Url")
        );
        let shared = scalarmult(&alice_secret, &bob_public).expect("vector point is valid");
        assert_eq!(
            base64url::encode(shared.as_bytes()),
            s(&v, "x25519SharedSecretBase64Url")
        );

        let salt = array::<32>(s(&v, "hkdfSaltBase64Url"));
        let wrap_key = derive_wrap_key(&shared, &salt, s(&v, "aadUtf8"))
            .expect("AAD line fits the HKDF limit");
        assert_eq!(
            base64url::encode(&*wrap_key),
            s(&v, "wrapKeyBase64Url"),
            "HKDF-Extract(salt, ss) → Expand(info = AAD)"
        );
    }

    #[test]
    fn wrap_and_unwrap_match_the_typescript_vector() {
        let v = vector();
        let uuids = &v["uuids"];
        let aad = s(&v, "aadUtf8");
        let salt = array::<32>(s(&v, "hkdfSaltBase64Url"));
        let nonce = bytes(s(&v["aead"], "nonceBase64Url"));
        let alice_secret =
            X25519SecretKey::from_bytes(array::<32>(s(&v, "aliceEphemeralPrivateKeyBase64Url")));
        let bob_secret =
            X25519SecretKey::from_bytes(array::<32>(s(&v, "bobAgreementPrivateKeyBase64Url")));
        let bob_public =
            X25519PublicKey::from_bytes(array::<32>(s(&v, "bobAgreementPublicKeyBase64Url")));
        let message_key = AeadKey::from_bytes(array::<32>(s(&v, "messageKeyBase64Url")));

        let mut rng = fixed_random(RKE_NONCE_BYTES, nonce.clone());
        let wrapped = wrap_message_key(
            &mut rng,
            &alice_secret,
            &bob_public,
            &salt,
            aad,
            &message_key,
        )
        .expect("wrap with vector inputs");

        assert_eq!(
            base64url::encode(wrapped.ephemeral_public_key.as_bytes()),
            s(&v, "aliceEphemeralPublicKeyBase64Url")
        );
        assert_eq!(
            base64url::encode(wrapped.nonce.as_bytes()),
            s(&v["aead"], "nonceBase64Url")
        );
        assert_eq!(
            base64url::encode(&wrapped.ciphertext),
            s(&v["aead"], "ciphertextBase64Url")
        );

        let unwrapped = unwrap_message_key(
            &bob_secret,
            &wrapped.ephemeral_public_key,
            &salt,
            aad,
            &wrapped.nonce,
            &wrapped.ciphertext,
        )
        .expect("unwrap with the recipient key");
        assert_eq!(unwrapped.as_bytes(), message_key.as_bytes());

        // The AAD line is the only metadata binding: a substituted message UUID
        // makes the recipient derive a different wrap key and the tag fails.
        let wrong_aad = aad.replace(
            s(uuids, "messageUuid"),
            "33333333-3333-4333-8333-333333333334",
        );
        assert_eq!(
            unwrap_message_key(
                &bob_secret,
                &wrapped.ephemeral_public_key,
                &salt,
                &wrong_aad,
                &wrapped.nonce,
                &wrapped.ciphertext,
            )
            .err(),
            Some(RkeError::Crypto(CryptoError::AeadAuthentication))
        );
    }

    #[test]
    fn recipient_key_envelope_reproduces_the_typescript_layout_and_opens() {
        let v = vector();
        let params = vector_params(&v);
        let nonce = bytes(s(&v["aead"], "nonceBase64Url"));
        let ephemeral = array::<32>(s(&v, "aliceEphemeralPrivateKeyBase64Url"));
        let salt = array::<32>(s(&v, "hkdfSaltBase64Url"));
        let bob_public =
            X25519PublicKey::from_bytes(array::<32>(s(&v, "bobAgreementPublicKeyBase64Url")));
        let bob_secret =
            X25519SecretKey::from_bytes(array::<32>(s(&v, "bobAgreementPrivateKeyBase64Url")));
        let message_key = AeadKey::from_bytes(array::<32>(s(&v, "messageKeyBase64Url")));

        let mut rng = sequence_random(vec![ephemeral.to_vec(), salt.to_vec(), nonce.clone()]);
        let envelope = build_recipient_key_envelope(&mut rng, &params, &bob_public, &message_key)
            .expect("envelope with vector randomness");

        assert_eq!(envelope.version, RKE_VERSION);
        assert_eq!(envelope.algorithm, RKE_ALGORITHM);
        assert_eq!(envelope.aead.name, RKE_AEAD_NAME);
        assert_eq!(envelope.pre_key_id, None);
        assert_eq!(
            envelope.ephemeral_public_key_base64_url,
            s(&v, "aliceEphemeralPublicKeyBase64Url")
        );
        assert_eq!(envelope.salt_base64_url, s(&v, "hkdfSaltBase64Url"));
        assert_eq!(
            envelope.aead.nonce_base64_url,
            s(&v["aead"], "nonceBase64Url")
        );
        assert_eq!(
            envelope.ciphertext_base64_url,
            s(&v["aead"], "ciphertextBase64Url")
        );
        assert_eq!(
            envelope.recipient_agreement_public_key_id,
            params.recipient_agreement_public_key_id
        );

        let uuids = &v["uuids"];
        let context = RecipientKeyEnvelopeContext {
            conversation_uuid: s(uuids, "conversationUuid"),
            key_epoch_id: s(uuids, "keyEpochId"),
            message_uuid: s(uuids, "messageUuid"),
            message_key_id: s(uuids, "messageKeyId"),
            sender_user_uuid: s(uuids, "senderUserUuid"),
            sender_device_uuid: s(uuids, "senderDeviceUuid"),
            recipient_user_uuid: s(uuids, "recipientUserUuid"),
            recipient_device_uuid: s(uuids, "recipientDeviceUuid"),
        };
        let opened = open_recipient_key_envelope(&envelope, &context, &bob_secret)
            .expect("recipient opens its own envelope");
        assert_eq!(opened.as_bytes(), message_key.as_bytes());
    }

    #[test]
    fn open_rejects_foreign_shapes_malformed_lengths_and_tampering() {
        let v = vector();
        let params = vector_params(&v);
        let bob_secret =
            X25519SecretKey::from_bytes(array::<32>(s(&v, "bobAgreementPrivateKeyBase64Url")));
        let context = RecipientKeyEnvelopeContext {
            conversation_uuid: params.conversation_uuid,
            key_epoch_id: params.key_epoch_id,
            message_uuid: params.message_uuid,
            message_key_id: params.message_key_id,
            sender_user_uuid: params.sender_user_uuid,
            sender_device_uuid: params.sender_device_uuid,
            recipient_user_uuid: params.recipient_user_uuid,
            recipient_device_uuid: params.recipient_device_uuid,
        };
        let valid = RecipientKeyEnvelope {
            version: RKE_VERSION,
            algorithm: String::from(RKE_ALGORITHM),
            ephemeral_public_key_base64_url: s(&v, "aliceEphemeralPublicKeyBase64Url").to_string(),
            recipient_agreement_public_key_id: s(&v["uuids"], "recipientAgreementPublicKeyId")
                .to_string(),
            pre_key_id: None,
            salt_base64_url: s(&v, "hkdfSaltBase64Url").to_string(),
            aead: RecipientKeyEnvelopeAead {
                name: String::from(RKE_AEAD_NAME),
                nonce_base64_url: s(&v["aead"], "nonceBase64Url").to_string(),
            },
            ciphertext_base64_url: s(&v["aead"], "ciphertextBase64Url").to_string(),
        };
        open_recipient_key_envelope(&valid, &context, &bob_secret).expect("baseline opens");

        let mut wrong_version = valid.clone();
        wrong_version.version = 2;
        assert_eq!(
            open_recipient_key_envelope(&wrong_version, &context, &bob_secret).err(),
            Some(RkeError::UnsupportedVersion(2))
        );

        let mut wrong_algorithm = valid.clone();
        wrong_algorithm.algorithm = String::from("x25519");
        assert_eq!(
            open_recipient_key_envelope(&wrong_algorithm, &context, &bob_secret).err(),
            Some(RkeError::UnsupportedAlgorithm)
        );

        let mut wrong_aead = valid.clone();
        wrong_aead.aead.name = String::from("aes-gcm");
        assert_eq!(
            open_recipient_key_envelope(&wrong_aead, &context, &bob_secret).err(),
            Some(RkeError::UnsupportedAead)
        );

        let mut with_pre_key = valid.clone();
        with_pre_key.pre_key_id = Some(String::from("11111111-1111-4111-8111-111111111111"));
        assert_eq!(
            open_recipient_key_envelope(&with_pre_key, &context, &bob_secret).err(),
            Some(RkeError::PreKeyNotSupported)
        );

        let mut short_salt = valid.clone();
        short_salt.salt_base64_url = base64url::encode(&[0_u8; 31]);
        assert_eq!(
            open_recipient_key_envelope(&short_salt, &context, &bob_secret).err(),
            Some(RkeError::Crypto(CryptoError::Length {
                context: "rke salt",
                expected: 32,
                actual: 31,
            }))
        );

        let mut short_nonce = valid.clone();
        short_nonce.aead.nonce_base64_url = base64url::encode(&[0_u8; 23]);
        assert_eq!(
            open_recipient_key_envelope(&short_nonce, &context, &bob_secret).err(),
            Some(RkeError::Crypto(CryptoError::Length {
                context: "aead nonce",
                expected: 24,
                actual: 23,
            }))
        );

        let mut malformed = valid.clone();
        malformed.ephemeral_public_key_base64_url = String::from("not base64url!");
        assert_eq!(
            open_recipient_key_envelope(&malformed, &context, &bob_secret).err(),
            Some(RkeError::Crypto(CryptoError::Base64Url))
        );

        let mut tampered = valid.clone();
        let mut ciphertext = bytes(&valid.ciphertext_base64_url);
        let last = ciphertext.len() - 1;
        ciphertext[last] ^= 0x01;
        tampered.ciphertext_base64_url = base64url::encode(&ciphertext);
        assert_eq!(
            open_recipient_key_envelope(&tampered, &context, &bob_secret).err(),
            Some(RkeError::Crypto(CryptoError::AeadAuthentication))
        );

        let other_key =
            X25519SecretKey::from_bytes(array::<32>(s(&v, "aliceEphemeralPrivateKeyBase64Url")));
        assert_eq!(
            open_recipient_key_envelope(&valid, &context, &other_key).err(),
            Some(RkeError::Crypto(CryptoError::AeadAuthentication))
        );
    }

    #[test]
    fn low_order_recipient_point_fails_closed() {
        let secret = X25519SecretKey::from_bytes([7_u8; 32]);
        let salt = [0_u8; RKE_SALT_BYTES];
        let message_key = AeadKey::from_bytes([1_u8; RKE_MESSAGE_KEY_BYTES]);
        let mut rng = fixed_random(RKE_NONCE_BYTES, vec![0_u8; RKE_NONCE_BYTES]);
        assert_eq!(
            wrap_message_key(
                &mut rng,
                &secret,
                &X25519PublicKey::from_bytes([0_u8; 32]),
                &salt,
                "aad",
                &message_key,
            )
            .err(),
            Some(RkeError::Crypto(CryptoError::X25519WeakPublicKey))
        );
    }

    #[test]
    fn random_source_failure_propagates() {
        let secret = X25519SecretKey::from_bytes([7_u8; 32]);
        let recipient = X25519PublicKey::from_bytes([9_u8; 32]);
        let salt = [0_u8; RKE_SALT_BYTES];
        let message_key = AeadKey::from_bytes([1_u8; RKE_MESSAGE_KEY_BYTES]);
        let mut failing = |_dst: &mut [u8]| Err(CryptoError::RandomSource);

        assert_eq!(
            wrap_message_key(
                &mut failing,
                &secret,
                &recipient,
                &salt,
                "aad",
                &message_key
            )
            .err(),
            Some(RkeError::Crypto(CryptoError::RandomSource))
        );
    }

    #[test]
    fn message_key_of_the_wrong_length_is_rejected() {
        let v = vector();
        let aad = s(&v, "aadUtf8");
        let salt = array::<32>(s(&v, "hkdfSaltBase64Url"));
        let nonce = bytes(s(&v["aead"], "nonceBase64Url"));
        let alice_secret =
            X25519SecretKey::from_bytes(array::<32>(s(&v, "aliceEphemeralPrivateKeyBase64Url")));
        let bob_secret =
            X25519SecretKey::from_bytes(array::<32>(s(&v, "bobAgreementPrivateKeyBase64Url")));
        let bob_public =
            X25519PublicKey::from_bytes(array::<32>(s(&v, "bobAgreementPublicKeyBase64Url")));
        let shared = scalarmult(&alice_secret, &bob_public).expect("vector point is valid");
        let wrap_key = derive_wrap_key(&shared, &salt, aad).expect("AAD fits");
        let short_ciphertext = encrypt(
            &AeadKey::from_bytes(*wrap_key),
            &AeadNonce::from_slice(&nonce).expect("vector nonce"),
            Some(aad.as_bytes()),
            &[0_u8; 16],
        )
        .expect("encrypt a 16-byte plaintext");

        assert_eq!(
            unwrap_message_key(
                &bob_secret,
                &X25519PublicKey::from_bytes(array::<32>(s(
                    &v,
                    "aliceEphemeralPublicKeyBase64Url"
                ))),
                &salt,
                aad,
                &AeadNonce::from_slice(&nonce).expect("vector nonce"),
                &short_ciphertext,
            )
            .err(),
            Some(RkeError::MessageKeyLength { actual: 16 })
        );
    }
}
