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
    EnvelopeBuildError, FscpAssetEncryption, FscpLocalMaterial, FscpMessageBlock,
    FscpMessagePlaintext, FscpWireClock, SecureRandom, build_fscp_wire_envelope,
    decode_agreement_public_key_bytes, decrypt_fscp_wire_envelope, extract_text_from_plaintext,
};
use serde_json::Value;
use uuid::Uuid;

use crate::chat;
use crate::chat_media;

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
    /// A media block carries an asset id that is not a UUID.
    #[error("media asset id is not a uuid")]
    AssetUuid,
    /// A media block carries a duration outside the accepted range.
    #[error("media duration is malformed")]
    Duration,
    /// A collage has no photos or more than `chat_media::MAX_COLLAGE_PHOTOS`.
    #[error("photo collage size is not supported")]
    CollageSize,
    /// The plaintext could not be serialised into the frozen blocks object.
    #[error("message plaintext is not serialisable")]
    Payload,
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

/// One voice asset as the FSCP payload carries it.
///
/// Keys and nonce are produced by [`chat_media::AssetKey`]; the waveform is the
/// raw `0.0..=1.0` level list the TS client sends (quantisation is a render
/// concern and happens on open).
pub struct VoiceAssetInput<'a> {
    /// Persisted asset uuid returned by the upload.
    pub asset_uuid: &'a str,
    /// Recorded duration in milliseconds (1..=`chat_media::MAX_VOICE_DURATION_MS`).
    pub duration_ms: u64,
    /// Raw waveform levels, `0.0..=1.0`.
    pub waveform: &'a [f64],
    /// Stored container type returned by the upload.
    pub content_type: &'a str,
    /// AES-GCM key, canonical unpadded base64url.
    pub key_base64_url: &'a str,
    /// AES-GCM nonce, canonical unpadded base64url.
    pub nonce_base64_url: &'a str,
}

/// Builds the v1 wire for one 1:1 voice message with the frozen blocks payload.
///
/// The voice block mirrors `products/fscp/ts/src/envelope.ts` exactly (camelCase
/// `assetUuid`/`durationMs`/`waveform`/`contentType`/`encryption`); the envelope
/// itself is the same dual-recipient v1 envelope as a text message.
///
/// # Errors
///
/// [`ChatCryptoError::Uuid`] for a non-UUID participant,
/// [`ChatCryptoError::AssetUuid`] for a non-UUID asset,
/// [`ChatCryptoError::Duration`] for an empty or too long voice,
/// [`ChatCryptoError::Payload`] when the blocks object cannot be serialised and
/// [`ChatCryptoError::Build`] when the kernel rejects the inputs.
#[allow(clippy::too_many_arguments)]
pub fn build_voice_wire<R>(
    rng: &mut R,
    material: &FscpLocalMaterial,
    message_uuid: Uuid,
    message_key_id: Uuid,
    sender_user_uuid: &str,
    receiver_user_uuid: &str,
    receiver_agreement_public_key: &[u8; 32],
    created_at: &str,
    voice: &VoiceAssetInput<'_>,
) -> Result<String, ChatCryptoError>
where
    R: SecureRandom + ?Sized,
{
    if voice.duration_ms == 0 || voice.duration_ms > chat_media::MAX_VOICE_DURATION_MS {
        return Err(ChatCryptoError::Duration);
    }
    let block = FscpMessageBlock::Voice {
        asset_uuid: voice.asset_uuid.to_string(),
        duration_ms: i64::try_from(voice.duration_ms).map_err(|_| ChatCryptoError::Duration)?,
        waveform: voice.waveform.to_vec(),
        content_type: voice.content_type.to_string(),
        encryption: FscpAssetEncryption {
            algorithm: "aes-gcm".to_string(),
            key_base64_url: voice.key_base64_url.to_string(),
            nonce_base64_url: Some(voice.nonce_base64_url.to_string()),
            version: None,
            header_base64_url: None,
            chunk_size: None,
            size: None,
        },
    };
    build_blocks_wire(
        rng,
        material,
        message_uuid,
        message_key_id,
        sender_user_uuid,
        receiver_user_uuid,
        receiver_agreement_public_key,
        created_at,
        vec![block],
    )
}

/// One image asset as the FSCP payload carries it.
///
/// Keys and nonce are produced by [`chat_media::AssetKey`]; several of them in
/// one wire are the collage form the TS client already reads
/// (`products/fscp/ts/src/preview.ts` groups consecutive image blocks).
pub struct ImageAssetInput<'a> {
    /// Persisted asset uuid returned by the upload.
    pub asset_uuid: &'a str,
    /// Stored container type the sender declares (`image/jpeg`, …).
    pub content_type: &'a str,
    /// AES-GCM key, canonical unpadded base64url.
    pub key_base64_url: &'a str,
    /// AES-GCM nonce, canonical unpadded base64url.
    pub nonce_base64_url: &'a str,
}

/// Builds the v1 wire for one 1:1 photo message with the frozen blocks payload.
///
/// The image block mirrors `products/fscp/ts/src/envelope.ts` exactly (camelCase
/// `assetUuid`/`contentType`/`encryption`); the envelope itself is the same
/// dual-recipient v1 envelope as a text message. A one-photo message is the
/// one-block form of [`build_image_collage_wire`].
///
/// # Errors
///
/// [`ChatCryptoError::Uuid`] for a non-UUID participant,
/// [`ChatCryptoError::AssetUuid`] for a non-UUID asset,
/// [`ChatCryptoError::Payload`] when the blocks object cannot be serialised and
/// [`ChatCryptoError::Build`] when the kernel rejects the inputs.
#[allow(clippy::too_many_arguments)]
pub fn build_image_wire<R>(
    rng: &mut R,
    material: &FscpLocalMaterial,
    message_uuid: Uuid,
    message_key_id: Uuid,
    sender_user_uuid: &str,
    receiver_user_uuid: &str,
    receiver_agreement_public_key: &[u8; 32],
    created_at: &str,
    image: &ImageAssetInput<'_>,
) -> Result<String, ChatCryptoError>
where
    R: SecureRandom + ?Sized,
{
    build_image_collage_wire(
        rng,
        material,
        message_uuid,
        message_key_id,
        sender_user_uuid,
        receiver_user_uuid,
        receiver_agreement_public_key,
        created_at,
        std::slice::from_ref(image),
    )
}

/// Builds the v1 wire for one 1:1 photo collage with the frozen blocks payload.
///
/// Every image becomes one `image` block in pick order, exactly the shape the
/// TS client already renders as a grid (`FscpImageBlock[]`); the wire stays the
/// same dual-recipient v1 envelope. The composer caps the count, so an empty or
/// oversized slice is rejected instead of being cut silently.
///
/// # Errors
///
/// [`ChatCryptoError::CollageSize`] for zero photos or more than
/// [`chat_media::MAX_COLLAGE_PHOTOS`],
/// [`ChatCryptoError::Uuid`] for a non-UUID participant,
/// [`ChatCryptoError::AssetUuid`] for a non-UUID asset,
/// [`ChatCryptoError::Payload`] when the blocks object cannot be serialised and
/// [`ChatCryptoError::Build`] when the kernel rejects the inputs.
#[allow(clippy::too_many_arguments)]
pub fn build_image_collage_wire<R>(
    rng: &mut R,
    material: &FscpLocalMaterial,
    message_uuid: Uuid,
    message_key_id: Uuid,
    sender_user_uuid: &str,
    receiver_user_uuid: &str,
    receiver_agreement_public_key: &[u8; 32],
    created_at: &str,
    images: &[ImageAssetInput<'_>],
) -> Result<String, ChatCryptoError>
where
    R: SecureRandom + ?Sized,
{
    if images.is_empty() || images.len() > chat_media::MAX_COLLAGE_PHOTOS {
        return Err(ChatCryptoError::CollageSize);
    }
    let blocks = images
        .iter()
        .map(|image| FscpMessageBlock::Image {
            asset_uuid: image.asset_uuid.to_string(),
            content_type: image.content_type.to_string(),
            encryption: FscpAssetEncryption {
                algorithm: "aes-gcm".to_string(),
                key_base64_url: image.key_base64_url.to_string(),
                nonce_base64_url: Some(image.nonce_base64_url.to_string()),
                version: None,
                header_base64_url: None,
                chunk_size: None,
                size: None,
            },
        })
        .collect();
    build_blocks_wire(
        rng,
        material,
        message_uuid,
        message_key_id,
        sender_user_uuid,
        receiver_user_uuid,
        receiver_agreement_public_key,
        created_at,
        blocks,
    )
}

/// One video asset as the FSCP payload carries it.
///
/// Keys and nonce are produced by [`chat_media::AssetKey`]; the duration and
/// dimensions are the values the browser probed (unknown stays `0`, exactly
/// like the TS client).
pub struct VideoAssetInput<'a> {
    /// Persisted asset uuid returned by the upload.
    pub asset_uuid: &'a str,
    /// Stored container type the sender declares (`video/webm`, …).
    pub content_type: &'a str,
    /// Probed duration in milliseconds (`0` when unknown).
    pub duration_ms: u64,
    /// Probed width in pixels (`0` when unknown).
    pub width: u32,
    /// Probed height in pixels (`0` when unknown).
    pub height: u32,
    /// AES-GCM key, canonical unpadded base64url.
    pub key_base64_url: &'a str,
    /// AES-GCM nonce, canonical unpadded base64url.
    pub nonce_base64_url: &'a str,
}

/// Builds the v1 wire for one 1:1 video message with the frozen blocks payload.
///
/// The video block mirrors `products/fscp/ts/src/envelope.ts` exactly (camelCase
/// `assetUuid`/`contentType`/`durationMs`/`width`/`height`/`encryption`); the
/// envelope itself is the same dual-recipient v1 envelope as a text message.
///
/// # Errors
///
/// [`ChatCryptoError::Uuid`] for a non-UUID participant,
/// [`ChatCryptoError::AssetUuid`] for a non-UUID asset,
/// [`ChatCryptoError::Duration`] for a clip longer than the message limit,
/// [`ChatCryptoError::Payload`] when the blocks object cannot be serialised and
/// [`ChatCryptoError::Build`] when the kernel rejects the inputs.
#[allow(clippy::too_many_arguments)]
pub fn build_video_wire<R>(
    rng: &mut R,
    material: &FscpLocalMaterial,
    message_uuid: Uuid,
    message_key_id: Uuid,
    sender_user_uuid: &str,
    receiver_user_uuid: &str,
    receiver_agreement_public_key: &[u8; 32],
    created_at: &str,
    video: &VideoAssetInput<'_>,
) -> Result<String, ChatCryptoError>
where
    R: SecureRandom + ?Sized,
{
    if video.duration_ms > chat_media::MAX_VIDEO_DURATION_MS {
        return Err(ChatCryptoError::Duration);
    }
    let block = FscpMessageBlock::Video {
        asset_uuid: video.asset_uuid.to_string(),
        content_type: video.content_type.to_string(),
        duration_ms: i64::try_from(video.duration_ms).map_err(|_| ChatCryptoError::Duration)?,
        width: i64::from(video.width),
        height: i64::from(video.height),
        encryption: FscpAssetEncryption {
            algorithm: "aes-gcm".to_string(),
            key_base64_url: video.key_base64_url.to_string(),
            nonce_base64_url: Some(video.nonce_base64_url.to_string()),
            version: None,
            header_base64_url: None,
            chunk_size: None,
            size: None,
        },
    };
    build_blocks_wire(
        rng,
        material,
        message_uuid,
        message_key_id,
        sender_user_uuid,
        receiver_user_uuid,
        receiver_agreement_public_key,
        created_at,
        vec![block],
    )
}

#[allow(clippy::too_many_arguments)]
fn build_blocks_wire<R>(
    rng: &mut R,
    material: &FscpLocalMaterial,
    message_uuid: Uuid,
    message_key_id: Uuid,
    sender_user_uuid: &str,
    receiver_user_uuid: &str,
    receiver_agreement_public_key: &[u8; 32],
    created_at: &str,
    blocks: Vec<FscpMessageBlock>,
) -> Result<String, ChatCryptoError>
where
    R: SecureRandom + ?Sized,
{
    let sender = Uuid::parse_str(sender_user_uuid).map_err(|_| ChatCryptoError::Uuid)?;
    let receiver = Uuid::parse_str(receiver_user_uuid).map_err(|_| ChatCryptoError::Uuid)?;
    for block in &blocks {
        let asset_uuid = match block {
            FscpMessageBlock::Voice { asset_uuid, .. }
            | FscpMessageBlock::Image { asset_uuid, .. }
            | FscpMessageBlock::Video { asset_uuid, .. } => asset_uuid,
            _ => return Err(ChatCryptoError::Payload),
        };
        Uuid::parse_str(asset_uuid).map_err(|_| ChatCryptoError::AssetUuid)?;
    }
    let payload = FscpMessagePlaintext {
        kind: "blocks".to_string(),
        version: 1,
        blocks,
        client_created_at: created_at.to_string(),
        reply_to: None,
    };
    let payload = serde_json::to_value(&payload).map_err(|_| ChatCryptoError::Payload)?;
    build_wire(
        rng,
        material,
        message_uuid,
        message_key_id,
        sender,
        receiver,
        receiver_agreement_public_key,
        created_at,
        None,
        Some(payload),
    )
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
    build_wire(
        rng,
        material,
        message_uuid,
        message_key_id,
        sender,
        receiver,
        receiver_agreement_public_key,
        created_at,
        Some(text.to_string()),
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_wire<R>(
    rng: &mut R,
    material: &FscpLocalMaterial,
    message_uuid: Uuid,
    message_key_id: Uuid,
    sender: Uuid,
    receiver: Uuid,
    receiver_agreement_public_key: &[u8; 32],
    created_at: &str,
    message_body: Option<String>,
    message_payload: Option<Value>,
) -> Result<String, ChatCryptoError>
where
    R: SecureRandom + ?Sized,
{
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
            message_body,
            message_payload,
            emit_frank_tag: false,
        },
    )
    .map_err(ChatCryptoError::Build)
}

/// Opens one `fscp1:` envelope for `viewer_user_uuid`.
///
/// `None` means "cannot open": not FSCP, a foreign/mismatched key, a malformed
/// or unsigned envelope. The thread then shows the localized locked label
/// instead of guessing.
#[must_use]
pub fn open_message(
    wire: &str,
    viewer_user_uuid: &str,
    material: &FscpLocalMaterial,
) -> Option<FscpMessagePlaintext> {
    decrypt_fscp_wire_envelope(&DecryptFscpWireEnvelopeParams {
        wire,
        viewer_user_uuid,
        agreement_private_key: material.agreement_private_key(),
        allow_unsigned_legacy: false,
    })
    .ok()
}

/// Maps one opened plaintext onto the render model of the thread.
///
/// Text blocks keep their order and are trimmed as before; the first voice
/// block becomes a [`chat::VoiceMessage`] with quantised bars, every image
/// block becomes a [`chat::ImageMessage`] with its key material, and the first
/// video block becomes a [`chat::VideoMessage`].
#[must_use]
pub fn decrypted_message(plain: &FscpMessagePlaintext) -> chat::DecryptedMessage {
    let text = extract_text_from_plaintext(plain).trim().to_string();
    let mut voice = None;
    let mut images = Vec::new();
    let mut video = None;
    let mut has_media = false;
    for block in &plain.blocks {
        match block {
            FscpMessageBlock::Voice {
                asset_uuid,
                duration_ms,
                waveform,
                content_type,
                encryption,
            } => {
                if voice.is_none() {
                    voice = Some(chat::VoiceMessage {
                        asset_uuid: asset_uuid.clone(),
                        duration_ms: u64::try_from(*duration_ms).unwrap_or(0),
                        waveform: chat_media::quantize_waveform(waveform),
                        content_type: content_type.clone(),
                        key_base64_url: encryption.key_base64_url.clone(),
                        nonce_base64_url: encryption.nonce_base64_url.clone().unwrap_or_default(),
                    });
                }
                has_media = true;
            }
            FscpMessageBlock::Image {
                asset_uuid,
                content_type,
                encryption,
            } => images.push(chat::ImageMessage {
                asset_uuid: asset_uuid.clone(),
                content_type: content_type.clone(),
                key_base64_url: encryption.key_base64_url.clone(),
                nonce_base64_url: encryption.nonce_base64_url.clone().unwrap_or_default(),
            }),
            FscpMessageBlock::Video {
                asset_uuid,
                content_type,
                duration_ms,
                width,
                height,
                encryption,
            } => {
                if video.is_none() {
                    video = Some(chat::VideoMessage {
                        asset_uuid: asset_uuid.clone(),
                        content_type: content_type.clone(),
                        duration_ms: u64::try_from(*duration_ms).unwrap_or(0),
                        width: u32::try_from(*width).unwrap_or(0),
                        height: u32::try_from(*height).unwrap_or(0),
                        key_base64_url: encryption.key_base64_url.clone(),
                        nonce_base64_url: encryption.nonce_base64_url.clone().unwrap_or_default(),
                    });
                }
                has_media = true;
            }
            FscpMessageBlock::Text { .. } | FscpMessageBlock::Unknown { .. } => {}
        }
    }
    chat::DecryptedMessage {
        text,
        voice,
        images,
        video,
        has_media,
    }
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
            open_message(&wire, receiver_uuid, &receiver)
                .map(|plain| decrypted_message(&plain).text)
                .as_deref(),
            Some("Hello Bob")
        );
        assert_eq!(
            open_message(&wire, sender_uuid, &sender)
                .map(|plain| decrypted_message(&plain).text)
                .as_deref(),
            Some("Hello Bob")
        );
        assert!(
            open_message(&wire, "33333333-3333-4333-8333-333333333333", &identity(4)).is_none()
        );
        assert!(open_message("not-fscp", sender_uuid, &sender).is_none());
    }

    #[test]
    fn a_voice_wire_carries_the_block_and_opens_as_a_voice_row() {
        let sender = identity(1);
        let receiver = identity(2);
        let receiver_key = derive_agreement_public_key_bytes(&receiver);
        let sender_uuid = "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d";
        let receiver_uuid = "22222222-2222-4222-8222-222222222222";
        let waveform = [0.0, 0.55, 1.0];
        let voice = VoiceAssetInput {
            asset_uuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            duration_ms: 1_500,
            waveform: &waveform,
            content_type: "audio/webm",
            key_base64_url: "a2V5",
            nonce_base64_url: "bm9uY2U",
        };
        let wire = build_voice_wire(
            &mut deterministic_rng(3),
            &sender,
            Uuid::from_u128(0x1111),
            Uuid::from_u128(0x2222),
            sender_uuid,
            receiver_uuid,
            &receiver_key,
            "2026-11-24T10:00:00.000Z",
            &voice,
        )
        .expect("wire");

        let plain = open_message(&wire, receiver_uuid, &receiver).expect("open");
        match &plain.blocks[0] {
            FscpMessageBlock::Voice {
                asset_uuid,
                waveform,
                ..
            } => {
                assert_eq!(asset_uuid, "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa");
                assert_eq!(waveform.as_slice(), [0.0, 0.55, 1.0]);
            }
            other => panic!("expected a voice block, got {other:?}"),
        }
        let row = decrypted_message(&plain);
        assert_eq!(row.text, "");
        assert!(row.has_media);
        assert!(row.images.is_empty());
        let voice = row.voice.expect("voice row");
        assert_eq!(voice.duration_ms, 1_500);
        assert_eq!(voice.waveform, vec![0, 6, 11]);
        assert_eq!(voice.key_base64_url, "a2V5");
    }

    #[test]
    fn an_image_wire_carries_the_block_and_opens_as_a_photo_row() {
        let sender = identity(1);
        let receiver = identity(2);
        let receiver_key = derive_agreement_public_key_bytes(&receiver);
        let sender_uuid = "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d";
        let receiver_uuid = "22222222-2222-4222-8222-222222222222";
        let image = ImageAssetInput {
            asset_uuid: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
            content_type: "image/jpeg",
            key_base64_url: "a2V5",
            nonce_base64_url: "bm9uY2U",
        };
        let wire = build_image_wire(
            &mut deterministic_rng(3),
            &sender,
            Uuid::from_u128(0x3333),
            Uuid::from_u128(0x4444),
            sender_uuid,
            receiver_uuid,
            &receiver_key,
            "2026-11-25T10:00:00.000Z",
            &image,
        )
        .expect("wire");

        let plain = open_message(&wire, receiver_uuid, &receiver).expect("open");
        match &plain.blocks[0] {
            FscpMessageBlock::Image {
                asset_uuid,
                content_type,
                encryption,
            } => {
                assert_eq!(asset_uuid, "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb");
                assert_eq!(content_type, "image/jpeg");
                assert_eq!(encryption.algorithm, "aes-gcm");
            }
            other => panic!("expected an image block, got {other:?}"),
        }
        let row = decrypted_message(&plain);
        assert_eq!(row.text, "");
        assert!(!row.has_media);
        assert!(row.voice.is_none());
        let photo = row.images.first().expect("photo row");
        assert_eq!(photo.asset_uuid, "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb");
        assert_eq!(photo.content_type, "image/jpeg");
        assert_eq!(photo.nonce_base64_url, "bm9uY2U");

        let bad = ImageAssetInput {
            asset_uuid: "../../me",
            content_type: "image/jpeg",
            key_base64_url: "a2V5",
            nonce_base64_url: "bm9uY2U",
        };
        assert!(matches!(
            build_image_wire(
                &mut deterministic_rng(4),
                &sender,
                Uuid::from_u128(1),
                Uuid::from_u128(2),
                sender_uuid,
                receiver_uuid,
                &receiver_key,
                "2026-11-25T10:00:00.000Z",
                &bad,
            ),
            Err(ChatCryptoError::AssetUuid)
        ));
    }

    #[test]
    fn an_image_collage_wire_carries_every_block_in_order() {
        let sender = identity(1);
        let receiver = identity(2);
        let receiver_key = derive_agreement_public_key_bytes(&receiver);
        let sender_uuid = "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d";
        let receiver_uuid = "22222222-2222-4222-8222-222222222222";
        let first = ImageAssetInput {
            asset_uuid: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
            content_type: "image/jpeg",
            key_base64_url: "a2V5",
            nonce_base64_url: "bm9uY2U",
        };
        let second = ImageAssetInput {
            asset_uuid: "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
            content_type: "image/jpeg",
            key_base64_url: "a2V5Mg",
            nonce_base64_url: "bm9uY2Uy",
        };
        let wire = build_image_collage_wire(
            &mut deterministic_rng(3),
            &sender,
            Uuid::from_u128(0x7777),
            Uuid::from_u128(0x8888),
            sender_uuid,
            receiver_uuid,
            &receiver_key,
            "2026-11-26T10:00:00.000Z",
            &[first, second],
        )
        .expect("wire");

        let plain = open_message(&wire, receiver_uuid, &receiver).expect("open");
        let row = decrypted_message(&plain);
        assert_eq!(row.text, "");
        assert!(!row.has_media);
        let assets: Vec<&str> = row
            .images
            .iter()
            .map(|image| image.asset_uuid.as_str())
            .collect();
        assert_eq!(
            assets,
            [
                "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
                "dddddddd-dddd-4ddd-8ddd-dddddddddddd"
            ]
        );
        assert_eq!(row.images[1].key_base64_url, "a2V5Mg");

        let empty: [ImageAssetInput<'_>; 0] = [];
        assert!(matches!(
            build_image_collage_wire(
                &mut deterministic_rng(4),
                &sender,
                Uuid::from_u128(1),
                Uuid::from_u128(2),
                sender_uuid,
                receiver_uuid,
                &receiver_key,
                "2026-11-26T10:00:00.000Z",
                &empty,
            ),
            Err(ChatCryptoError::CollageSize)
        ));

        let too_many: [ImageAssetInput<'_>; chat_media::MAX_COLLAGE_PHOTOS + 1] =
            std::array::from_fn(|_| ImageAssetInput {
                asset_uuid: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
                content_type: "image/jpeg",
                key_base64_url: "a2V5",
                nonce_base64_url: "bm9uY2U",
            });
        assert!(matches!(
            build_image_collage_wire(
                &mut deterministic_rng(5),
                &sender,
                Uuid::from_u128(1),
                Uuid::from_u128(2),
                sender_uuid,
                receiver_uuid,
                &receiver_key,
                "2026-11-26T10:00:00.000Z",
                &too_many,
            ),
            Err(ChatCryptoError::CollageSize)
        ));
    }

    #[test]
    fn a_video_wire_carries_the_block_and_opens_as_a_video_row() {
        let sender = identity(1);
        let receiver = identity(2);
        let receiver_key = derive_agreement_public_key_bytes(&receiver);
        let sender_uuid = "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d";
        let receiver_uuid = "22222222-2222-4222-8222-222222222222";
        let video = VideoAssetInput {
            asset_uuid: "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
            content_type: "video/webm",
            duration_ms: 4_000,
            width: 640,
            height: 480,
            key_base64_url: "a2V5",
            nonce_base64_url: "bm9uY2U",
        };
        let wire = build_video_wire(
            &mut deterministic_rng(3),
            &sender,
            Uuid::from_u128(0x5555),
            Uuid::from_u128(0x6666),
            sender_uuid,
            receiver_uuid,
            &receiver_key,
            "2026-11-25T12:00:00.000Z",
            &video,
        )
        .expect("wire");

        let plain = open_message(&wire, receiver_uuid, &receiver).expect("open");
        match &plain.blocks[0] {
            FscpMessageBlock::Video {
                asset_uuid,
                content_type,
                duration_ms,
                width,
                height,
                encryption,
            } => {
                assert_eq!(asset_uuid, "cccccccc-cccc-4ccc-8ccc-cccccccccccc");
                assert_eq!(content_type, "video/webm");
                assert_eq!((*duration_ms, *width, *height), (4_000, 640, 480));
                assert_eq!(encryption.algorithm, "aes-gcm");
            }
            other => panic!("expected a video block, got {other:?}"),
        }
        let row = decrypted_message(&plain);
        assert_eq!(row.text, "");
        assert!(row.has_media);
        assert!(row.voice.is_none());
        assert!(row.images.is_empty());
        let video = row.video.expect("video row");
        assert_eq!(video.duration_ms, 4_000);
        assert_eq!((video.width, video.height), (640, 480));
        assert_eq!(video.key_base64_url, "a2V5");

        let too_long = VideoAssetInput {
            asset_uuid: "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
            content_type: "video/webm",
            duration_ms: chat_media::MAX_VIDEO_DURATION_MS + 1,
            width: 640,
            height: 480,
            key_base64_url: "a2V5",
            nonce_base64_url: "bm9uY2U",
        };
        assert!(matches!(
            build_video_wire(
                &mut deterministic_rng(4),
                &sender,
                Uuid::from_u128(1),
                Uuid::from_u128(2),
                sender_uuid,
                receiver_uuid,
                &receiver_key,
                "2026-11-25T12:00:00.000Z",
                &too_long,
            ),
            Err(ChatCryptoError::Duration)
        ));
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
