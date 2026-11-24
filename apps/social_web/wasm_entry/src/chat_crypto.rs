#![forbid(unsafe_code)]
//! FSCP message build/open for the `chat` route group (`P6-2g`).
//!
//! The byte-critical work stays in `fscp-client` / `fscp-crypto`; this module
//! only binds the chat composer and thread to that kernel:
//!
//! - [`build_text_wire`] builds the frozen v1 `fscp1:` envelope for a 1:1 text
//!   message (bootstrap epoch, two recipients, detached Ed25519 signature);
//! - [`open_text`] opens one envelope for the signed-in viewer and returns its
//!   text blocks;
//! - [`peer_key_from_value`] decodes the peer agreement public key returned by
//!   the messaging E2E API.
//!
//! Nothing here decrypts history on the server, stores plaintext, weakens the
//! signature check or changes the wire: `emitFrankTag` stays off
//! (`documents/security/franking.md` §Активация) and `allowUnsignedLegacy`
//! stays false.

use flora_client_web::fscp_profile::{
    AgreementPublicKeyError, BuildFscpWireEnvelopeParams, DecryptFscpWireEnvelopeParams,
    EnvelopeBuildError, FscpLocalMaterial, FscpWireClock, SecureRandom, build_fscp_wire_envelope,
    decode_agreement_public_key_bytes, decrypt_fscp_wire_envelope, extract_text_from_plaintext,
};
use serde_json::Value;
use uuid::Uuid;

/// Why a chat message could not be built or decoded.
#[derive(Debug, thiserror::Error)]
pub enum ChatCryptoError {
    /// A participant id is not a UUID.
    #[error("chat participant id is not a uuid")]
    Uuid,
    /// The peer agreement public key is not a 32-byte base64 value.
    #[error(transparent)]
    Key(#[from] AgreementPublicKeyError),
    /// The envelope builder rejected the inputs.
    #[error(transparent)]
    Build(#[from] EnvelopeBuildError),
    /// The peer-key response carries no `publicKeyBase64` string.
    #[error("the peer publishes no agreement public key")]
    MissingKey,
}

/// Decodes `UserE2ePublicKeyDto.publicKeyBase64` into the raw agreement key.
///
/// # Errors
///
/// [`ChatCryptoError::MissingKey`] when the field is absent or not a string, and
/// [`ChatCryptoError::Key`] when it is not a 32-byte base64 value.
pub fn peer_key_from_value(value: &Value) -> Result<[u8; 32], ChatCryptoError> {
    let key = value
        .get("publicKeyBase64")
        .and_then(Value::as_str)
        .ok_or(ChatCryptoError::MissingKey)?;
    decode_agreement_public_key_bytes(key).map_err(ChatCryptoError::Key)
}

/// Builds the v1 wire for one 1:1 text message.
///
/// Both `encryptedForReceiver` and `encryptedForSender` are this exact string:
/// the v1 envelope carries one recipient row per participant, so one wire
/// serves the peer and the sender's own devices
/// (`try_validate_dual_wire` requires equality).
///
/// # Errors
///
/// [`ChatCryptoError::Uuid`] for a non-UUID participant and
/// [`ChatCryptoError::Build`] when the kernel rejects the inputs.
#[allow(clippy::too_many_arguments)]
pub fn build_text_wire<R>(
    rng: &mut R,
    material: &FscpLocalMaterial,
    message_uuid: Uuid,
    message_key_id: Uuid,
    sender_user_uuid: &str,
    receiver_user_uuid: &str,
    receiver_agreement_public_key: &[u8; 32],
    created_at: &str,
    text: &str,
) -> Result<String, ChatCryptoError>
where
    R: SecureRandom + ?Sized,
{
    let sender = Uuid::parse_str(sender_user_uuid).map_err(|_| ChatCryptoError::Uuid)?;
    let receiver = Uuid::parse_str(receiver_user_uuid).map_err(|_| ChatCryptoError::Uuid)?;
    let clock = FscpWireClock {
        message_uuid,
        message_key_id,
        created_at: created_at.to_string(),
    };
    build_fscp_wire_envelope(
        rng,
        &clock,
        &BuildFscpWireEnvelopeParams {
            sender_user_uuid: sender,
            receiver_user_uuid: receiver,
            sender_agreement_private_key: *material.agreement_private_key(),
            sender_signing_private_key: material.signing_private_key().to_vec(),
            receiver_agreement_public_key: *receiver_agreement_public_key,
            message_body: Some(text.to_string()),
            message_payload: None,
            emit_frank_tag: false,
        },
    )
    .map_err(ChatCryptoError::Build)
}

/// Opens one `fscp1:` envelope for `viewer_user_uuid` and returns its text.
///
/// `None` means "cannot open": not FSCP, a foreign/mismatched key, a malformed
/// or unsigned envelope, or a media-only payload. The thread then shows the
/// localized locked/attachment label instead of guessing.
#[must_use]
pub fn open_text(
    wire: &str,
    viewer_user_uuid: &str,
    material: &FscpLocalMaterial,
) -> Option<String> {
    let plaintext = decrypt_fscp_wire_envelope(&DecryptFscpWireEnvelopeParams {
        wire,
        viewer_user_uuid,
        agreement_private_key: material.agreement_private_key(),
        allow_unsigned_legacy: false,
    })
    .ok()?;
    let text = extract_text_from_plaintext(&plaintext);
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use flora_client_web::fscp_profile::{
        agreement_public_key_base64_url, create_initial_fscp_identity,
        derive_agreement_public_key_bytes,
    };

    use super::*;

    fn deterministic_rng(seed: u8) -> impl SecureRandom {
        let mut state = u64::from(seed) | 1;
        move |dst: &mut [u8]| {
            for byte in dst {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                *byte = (state >> 33) as u8;
            }
            Ok(())
        }
    }

    fn identity(seed: u8) -> FscpLocalMaterial {
        create_initial_fscp_identity(&mut deterministic_rng(seed)).expect("identity")
    }

    #[test]
    fn a_built_wire_opens_for_both_participants_and_only_them() {
        let sender = identity(1);
        let receiver = identity(2);
        let receiver_key = derive_agreement_public_key_bytes(&receiver);
        let message = Uuid::from_u128(0x1111);
        let message_key = Uuid::from_u128(0x2222);
        let sender_uuid = "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d";
        let receiver_uuid = "22222222-2222-4222-8222-222222222222";

        let wire = build_text_wire(
            &mut deterministic_rng(3),
            &sender,
            message,
            message_key,
            sender_uuid,
            receiver_uuid,
            &receiver_key,
            "2026-11-24T10:00:00.000Z",
            "Hello Bob",
        )
        .expect("wire");

        assert!(wire.starts_with("fscp1:"));
        assert_eq!(
            open_text(&wire, receiver_uuid, &receiver).as_deref(),
            Some("Hello Bob")
        );
        assert_eq!(
            open_text(&wire, sender_uuid, &sender).as_deref(),
            Some("Hello Bob")
        );
        assert!(open_text(&wire, "33333333-3333-4333-8333-333333333333", &identity(4)).is_none());
        assert!(open_text("not-fscp", sender_uuid, &sender).is_none());
    }

    #[test]
    fn peer_key_decoding_is_fail_closed() {
        let material = identity(5);
        let key = derive_agreement_public_key_bytes(&material);
        let encoded = agreement_public_key_base64_url(&material);
        let value = serde_json::json!({ "publicKeyBase64": encoded });
        assert_eq!(peer_key_from_value(&value).expect("key"), key);
        assert!(matches!(
            peer_key_from_value(&serde_json::json!({})),
            Err(ChatCryptoError::MissingKey)
        ));
        assert!(matches!(
            peer_key_from_value(&serde_json::json!({ "publicKeyBase64": "xxxx" })),
            Err(ChatCryptoError::Key(_))
        ));
    }

    #[test]
    fn non_uuid_participants_are_rejected_before_building() {
        let material = identity(6);
        let key = [0_u8; 32];
        assert!(matches!(
            build_text_wire(
                &mut deterministic_rng(7),
                &material,
                Uuid::from_u128(1),
                Uuid::from_u128(2),
                "../../me",
                "22222222-2222-4222-8222-222222222222",
                &key,
                "2026-11-24T10:00:00.000Z",
                "x",
            ),
            Err(ChatCryptoError::Uuid)
        ));
    }
}
