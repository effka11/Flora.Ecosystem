//! Opaque message media assets (image/voice/video bytea).

use std::sync::Arc;

use flora_auth_contracts::AccountDirectory;
#[cfg(feature = "fcs2")]
use flora_messaging_contracts::{MediaKindV2Dto, UploadMediaAssetV2ResultDto};
use flora_messaging_contracts::{
    UploadImageAssetResultDto, UploadVideoAssetResultDto, UploadVoiceAssetResultDto,
};
use flora_users_contracts::MessagesAccess;
use sqlx::PgPool;
use uuid::Uuid;

#[cfg(feature = "fcs2")]
use crate::application::fscp_v2::media::{MediaV2Upload, media_cap_v2, validate_media_stream_v2};
use crate::infrastructure::{
    AssetMediaKind, GroupImageAssetRow, GroupVoiceAssetRow, ImageAssetRow, VideoAssetRow,
    VoiceAssetRow, fetch_group_image_asset, fetch_group_voice_asset, fetch_image_asset,
    fetch_video_asset, fetch_voice_asset, insert_group_image_asset, insert_group_voice_asset,
    insert_image_asset, insert_video_asset, insert_voice_asset, is_active_group_member,
    is_message_participant, normalize_media_content_type,
};

pub const MAX_MESSAGE_IMAGE_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_MESSAGE_VIDEO_BYTES: usize = 36 * 1024 * 1024;
pub const MAX_VOICE_ASSET_BYTES: usize = 14 * 1024 * 1024;
pub const MAX_VOICE_ASSET_DURATION_MS: i32 = 30 * 60 * 1000;

#[derive(Debug, Clone)]
pub enum AssetError {
    BadRequest(String),
    NotFound(String),
    Forbidden,
    Internal(String),
}

pub struct AssetBlob {
    pub bytes: Vec<u8>,
    pub content_type: String,
    pub duration_ms: Option<i32>,
}

pub struct AssetService {
    pool: PgPool,
    accounts: Arc<dyn AccountDirectory>,
    messages_access: Arc<dyn MessagesAccess>,
}

impl AssetService {
    pub fn new(
        pool: PgPool,
        accounts: Arc<dyn AccountDirectory>,
        messages_access: Arc<dyn MessagesAccess>,
    ) -> Self {
        Self {
            pool,
            accounts,
            messages_access,
        }
    }

    pub async fn upload_image(
        &self,
        sender_uuid: Uuid,
        to_user_uuid: Uuid,
        content_type: Option<&str>,
        file_content_type: Option<&str>,
        bytes: &[u8],
    ) -> Result<UploadImageAssetResultDto, AssetError> {
        validate_peer(
            sender_uuid,
            to_user_uuid,
            bytes.len(),
            MAX_MESSAGE_IMAGE_BYTES,
        )?;
        if bytes.is_empty() {
            return Err(AssetError::BadRequest("Файл фото пуст.".into()));
        }
        self.ensure_receiver_exists(to_user_uuid).await?;
        self.ensure_can_send(sender_uuid, to_user_uuid).await?;

        let stored_ct =
            normalize_media_content_type(AssetMediaKind::Image, content_type, file_content_type);
        let asset_uuid = Uuid::now_v7();
        insert_image_asset(
            &self.pool,
            asset_uuid,
            sender_uuid,
            to_user_uuid,
            &stored_ct,
            bytes,
        )
        .await
        .map_err(AssetError::Internal)?;

        Ok(UploadImageAssetResultDto {
            image_asset_uuid: asset_uuid,
            content_type: stored_ct,
        })
    }

    pub async fn upload_voice(
        &self,
        sender_uuid: Uuid,
        to_user_uuid: Uuid,
        duration_ms: i32,
        file_content_type: Option<&str>,
        bytes: &[u8],
    ) -> Result<UploadVoiceAssetResultDto, AssetError> {
        validate_peer(
            sender_uuid,
            to_user_uuid,
            bytes.len(),
            MAX_VOICE_ASSET_BYTES,
        )?;
        if duration_ms <= 0 || duration_ms > MAX_VOICE_ASSET_DURATION_MS {
            return Err(AssetError::BadRequest(
                "Недопустимая длительность голосового сообщения.".into(),
            ));
        }
        if bytes.is_empty() {
            return Err(AssetError::BadRequest(
                "Файл голосового сообщения пуст.".into(),
            ));
        }
        self.ensure_receiver_exists(to_user_uuid).await?;
        self.ensure_can_send(sender_uuid, to_user_uuid).await?;

        let stored_ct =
            normalize_media_content_type(AssetMediaKind::Voice, None, file_content_type);
        let asset_uuid = Uuid::now_v7();
        insert_voice_asset(
            &self.pool,
            asset_uuid,
            sender_uuid,
            to_user_uuid,
            &stored_ct,
            duration_ms,
            bytes,
        )
        .await
        .map_err(AssetError::Internal)?;

        Ok(UploadVoiceAssetResultDto {
            voice_asset_uuid: asset_uuid,
            content_type: stored_ct,
            duration_ms,
        })
    }

    pub async fn upload_video(
        &self,
        sender_uuid: Uuid,
        to_user_uuid: Uuid,
        duration_ms: i32,
        content_type: Option<&str>,
        file_content_type: Option<&str>,
        bytes: &[u8],
    ) -> Result<UploadVideoAssetResultDto, AssetError> {
        validate_peer(
            sender_uuid,
            to_user_uuid,
            bytes.len(),
            MAX_MESSAGE_VIDEO_BYTES,
        )?;
        if bytes.is_empty() {
            return Err(AssetError::BadRequest("Файл видео пуст.".into()));
        }
        self.ensure_receiver_exists(to_user_uuid).await?;
        self.ensure_can_send(sender_uuid, to_user_uuid).await?;

        let stored_ct =
            normalize_media_content_type(AssetMediaKind::Video, content_type, file_content_type);
        let asset_uuid = Uuid::now_v7();
        insert_video_asset(
            &self.pool,
            asset_uuid,
            sender_uuid,
            to_user_uuid,
            &stored_ct,
            duration_ms.max(0),
            bytes,
        )
        .await
        .map_err(AssetError::Internal)?;

        Ok(UploadVideoAssetResultDto {
            video_asset_uuid: asset_uuid,
            content_type: stored_ct,
        })
    }

    pub async fn upload_group_image(
        &self,
        uploader_uuid: Uuid,
        conversation_uuid: Uuid,
        content_type: Option<&str>,
        file_content_type: Option<&str>,
        bytes: &[u8],
    ) -> Result<UploadImageAssetResultDto, AssetError> {
        validate_size(
            bytes.len(),
            MAX_MESSAGE_IMAGE_BYTES,
            "Фото слишком большое.",
        )?;
        if bytes.is_empty() {
            return Err(AssetError::BadRequest("Файл фото пуст.".into()));
        }
        self.ensure_active_group_member(conversation_uuid, uploader_uuid)
            .await?;

        let stored_ct =
            normalize_media_content_type(AssetMediaKind::Image, content_type, file_content_type);
        let asset_uuid = Uuid::now_v7();
        insert_group_image_asset(
            &self.pool,
            asset_uuid,
            conversation_uuid,
            uploader_uuid,
            &stored_ct,
            bytes,
        )
        .await
        .map_err(AssetError::Internal)?;

        Ok(UploadImageAssetResultDto {
            image_asset_uuid: asset_uuid,
            content_type: stored_ct,
        })
    }

    pub async fn upload_group_voice(
        &self,
        uploader_uuid: Uuid,
        conversation_uuid: Uuid,
        duration_ms: i32,
        file_content_type: Option<&str>,
        bytes: &[u8],
    ) -> Result<UploadVoiceAssetResultDto, AssetError> {
        validate_size(
            bytes.len(),
            MAX_VOICE_ASSET_BYTES,
            "Голосовое сообщение слишком большое.",
        )?;
        if duration_ms <= 0 || duration_ms > MAX_VOICE_ASSET_DURATION_MS {
            return Err(AssetError::BadRequest(
                "Недопустимая длительность голосового сообщения.".into(),
            ));
        }
        if bytes.is_empty() {
            return Err(AssetError::BadRequest(
                "Файл голосового сообщения пуст.".into(),
            ));
        }
        self.ensure_active_group_member(conversation_uuid, uploader_uuid)
            .await?;

        let stored_ct =
            normalize_media_content_type(AssetMediaKind::Voice, None, file_content_type);
        let asset_uuid = Uuid::now_v7();
        insert_group_voice_asset(
            &self.pool,
            asset_uuid,
            conversation_uuid,
            uploader_uuid,
            &stored_ct,
            duration_ms,
            bytes,
        )
        .await
        .map_err(AssetError::Internal)?;

        Ok(UploadVoiceAssetResultDto {
            voice_asset_uuid: asset_uuid,
            content_type: stored_ct,
            duration_ms,
        })
    }

    pub async fn get_image(
        &self,
        user_uuid: Uuid,
        asset_uuid: Uuid,
    ) -> Result<AssetBlob, AssetError> {
        if let Some(asset) = fetch_image_asset(&self.pool, asset_uuid)
            .await
            .map_err(AssetError::Internal)?
        {
            if !peer_can_read(&self.pool, user_uuid, &asset).await? {
                return Err(AssetError::Forbidden);
            }
            return Ok(AssetBlob {
                bytes: asset.encrypted_bytes,
                content_type: asset.content_type,
                duration_ms: None,
            });
        }
        let Some(asset) = fetch_group_image_asset(&self.pool, asset_uuid)
            .await
            .map_err(AssetError::Internal)?
        else {
            return Err(AssetError::NotFound("Фото не найдено.".into()));
        };
        if !group_asset_can_read(&self.pool, user_uuid, &asset).await? {
            return Err(AssetError::Forbidden);
        }
        Ok(AssetBlob {
            bytes: asset.encrypted_bytes,
            content_type: asset.content_type,
            duration_ms: None,
        })
    }

    pub async fn get_voice(
        &self,
        user_uuid: Uuid,
        asset_uuid: Uuid,
    ) -> Result<AssetBlob, AssetError> {
        if let Some(asset) = fetch_voice_asset(&self.pool, asset_uuid)
            .await
            .map_err(AssetError::Internal)?
        {
            if !peer_can_read(&self.pool, user_uuid, &asset).await? {
                return Err(AssetError::Forbidden);
            }
            return Ok(AssetBlob {
                bytes: asset.encrypted_bytes,
                content_type: asset.content_type,
                duration_ms: Some(asset.duration_ms),
            });
        }
        let Some(asset) = fetch_group_voice_asset(&self.pool, asset_uuid)
            .await
            .map_err(AssetError::Internal)?
        else {
            return Err(AssetError::NotFound(
                "Голосовое сообщение не найдено.".into(),
            ));
        };
        if !group_voice_asset_can_read(&self.pool, user_uuid, &asset).await? {
            return Err(AssetError::Forbidden);
        }
        Ok(AssetBlob {
            bytes: asset.encrypted_bytes,
            content_type: asset.content_type,
            duration_ms: Some(asset.duration_ms),
        })
    }

    pub async fn get_video(
        &self,
        user_uuid: Uuid,
        asset_uuid: Uuid,
    ) -> Result<AssetBlob, AssetError> {
        let Some(asset) = fetch_video_asset(&self.pool, asset_uuid)
            .await
            .map_err(AssetError::Internal)?
        else {
            return Err(AssetError::NotFound("Видео не найдено.".into()));
        };
        if !sender_or_message_can_read(&self.pool, user_uuid, &asset).await? {
            return Err(AssetError::Forbidden);
        }
        Ok(AssetBlob {
            bytes: asset.encrypted_bytes,
            content_type: asset.content_type,
            duration_ms: None,
        })
    }

    async fn ensure_receiver_exists(&self, receiver_uuid: Uuid) -> Result<(), AssetError> {
        let exists = self
            .accounts
            .get_public(receiver_uuid)
            .await
            .map_err(AssetError::Internal)?;
        if exists.is_none() {
            return Err(AssetError::NotFound("Пользователь не найден.".into()));
        }
        Ok(())
    }

    async fn ensure_can_send(
        &self,
        sender_uuid: Uuid,
        receiver_uuid: Uuid,
    ) -> Result<(), AssetError> {
        let allowed = self
            .messages_access
            .can_send_messages(sender_uuid, receiver_uuid)
            .await
            .map_err(AssetError::Internal)?;
        if !allowed {
            return Err(AssetError::Forbidden);
        }
        Ok(())
    }

    async fn ensure_active_group_member(
        &self,
        conversation_uuid: Uuid,
        user_uuid: Uuid,
    ) -> Result<(), AssetError> {
        let ok = is_active_group_member(&self.pool, conversation_uuid, user_uuid)
            .await
            .map_err(AssetError::Internal)?;
        if !ok {
            return Err(AssetError::Forbidden);
        }
        Ok(())
    }

    /// §11 v2 media upload: the encrypted `header(24) || chunk…` stream plus the
    /// server-visible `encryption` descriptor (`version`/`algorithm`/`chunkSize`/
    /// `size`). The server stores the stream opaque and never sees the file key.
    ///
    /// The `size == decrypted plaintext length` rule is client-side; here the
    /// declared `size` is only checked against the stream length formula and the
    /// per-kind cap.
    #[cfg(feature = "fcs2")]
    pub async fn upload_media_v2(
        &self,
        sender_uuid: Uuid,
        request: MediaV2Upload<'_>,
    ) -> Result<UploadMediaAssetV2ResultDto, AssetError> {
        // §11 revision 20: over-cap or mismatch → the existing asset-limit error.
        let validated =
            validate_media_stream_v2(request.kind, request.descriptor, request.bytes)
                .map_err(|_| AssetError::BadRequest(media_limit_message(request.kind).into()))?;
        if validated.size == 0 {
            return Err(AssetError::BadRequest(
                empty_media_message(request.kind).into(),
            ));
        }
        validate_peer(
            sender_uuid,
            request.to_user_uuid,
            request.bytes.len(),
            media_cap_v2(request.kind),
        )?;
        let duration_ms = match request.kind {
            MediaKindV2Dto::Voice => {
                let duration_ms = request.duration_ms.unwrap_or(0);
                if duration_ms <= 0 || duration_ms > MAX_VOICE_ASSET_DURATION_MS {
                    return Err(AssetError::BadRequest(
                        "Недопустимая длительность голосового сообщения.".into(),
                    ));
                }
                duration_ms
            }
            MediaKindV2Dto::Image | MediaKindV2Dto::Video => {
                request.duration_ms.unwrap_or(0).max(0)
            }
        };
        self.ensure_receiver_exists(request.to_user_uuid).await?;
        self.ensure_can_send(sender_uuid, request.to_user_uuid)
            .await?;

        // §8 canonical encoding: every UUID except the named v7/v5 ids is UUIDv4, and the
        // client-side §6.2 validator rejects a media block whose assetUuid is not v4.
        let asset_uuid = Uuid::new_v4();
        let stored_ct = normalize_media_content_type(
            asset_media_kind(request.kind),
            request.content_type,
            request.file_content_type,
        );
        match request.kind {
            MediaKindV2Dto::Image => {
                insert_image_asset(
                    &self.pool,
                    asset_uuid,
                    sender_uuid,
                    request.to_user_uuid,
                    &stored_ct,
                    request.bytes,
                )
                .await
            }
            MediaKindV2Dto::Voice => {
                insert_voice_asset(
                    &self.pool,
                    asset_uuid,
                    sender_uuid,
                    request.to_user_uuid,
                    &stored_ct,
                    duration_ms,
                    request.bytes,
                )
                .await
            }
            MediaKindV2Dto::Video => {
                insert_video_asset(
                    &self.pool,
                    asset_uuid,
                    sender_uuid,
                    request.to_user_uuid,
                    &stored_ct,
                    duration_ms,
                    request.bytes,
                )
                .await
            }
        }
        .map_err(AssetError::Internal)?;

        Ok(UploadMediaAssetV2ResultDto {
            media_asset_uuid: asset_uuid,
            kind: request.kind,
            size: u64::try_from(validated.size).unwrap_or(u64::MAX),
            stream_length: u64::try_from(validated.stream_length).unwrap_or(u64::MAX),
        })
    }
}

trait AssetAccess {
    fn sender_user_uuid(&self) -> Uuid;
    fn receiver_user_uuid(&self) -> Uuid;
    fn message_uuid(&self) -> Option<Uuid>;
}

impl AssetAccess for ImageAssetRow {
    fn sender_user_uuid(&self) -> Uuid {
        self.sender_user_uuid
    }
    fn receiver_user_uuid(&self) -> Uuid {
        self.receiver_user_uuid
    }
    fn message_uuid(&self) -> Option<Uuid> {
        self.message_uuid
    }
}

impl AssetAccess for VoiceAssetRow {
    fn sender_user_uuid(&self) -> Uuid {
        self.sender_user_uuid
    }
    fn receiver_user_uuid(&self) -> Uuid {
        self.receiver_user_uuid
    }
    fn message_uuid(&self) -> Option<Uuid> {
        self.message_uuid
    }
}

impl AssetAccess for VideoAssetRow {
    fn sender_user_uuid(&self) -> Uuid {
        self.sender_user_uuid
    }
    fn receiver_user_uuid(&self) -> Uuid {
        self.receiver_user_uuid
    }
    fn message_uuid(&self) -> Option<Uuid> {
        self.message_uuid
    }
}

async fn peer_can_read(
    pool: &PgPool,
    user_uuid: Uuid,
    asset: &impl AssetAccess,
) -> Result<bool, AssetError> {
    let mut can_read =
        asset.sender_user_uuid() == user_uuid || asset.receiver_user_uuid() == user_uuid;
    if !can_read && let Some(msg) = asset.message_uuid() {
        can_read = is_message_participant(pool, msg, user_uuid)
            .await
            .map_err(AssetError::Internal)?;
    }
    Ok(can_read)
}

async fn sender_or_message_can_read(
    pool: &PgPool,
    user_uuid: Uuid,
    asset: &impl AssetAccess,
) -> Result<bool, AssetError> {
    let mut can_read = asset.sender_user_uuid() == user_uuid;
    if !can_read && let Some(msg) = asset.message_uuid() {
        can_read = is_message_participant(pool, msg, user_uuid)
            .await
            .map_err(AssetError::Internal)?;
    }
    Ok(can_read)
}

fn validate_peer(
    sender_uuid: Uuid,
    to_user_uuid: Uuid,
    len: usize,
    max_bytes: usize,
) -> Result<(), AssetError> {
    if to_user_uuid == sender_uuid {
        let msg = if max_bytes == MAX_MESSAGE_IMAGE_BYTES {
            "Нельзя отправить фото себе."
        } else if max_bytes == MAX_VOICE_ASSET_BYTES {
            "Нельзя отправить голосовое себе."
        } else {
            "Нельзя отправить видео себе."
        };
        return Err(AssetError::BadRequest(msg.into()));
    }
    let msg = if max_bytes == MAX_MESSAGE_IMAGE_BYTES {
        "Фото слишком большое."
    } else if max_bytes == MAX_VOICE_ASSET_BYTES {
        "Голосовое сообщение слишком большое."
    } else {
        "Видео слишком большое."
    };
    validate_size(len, max_bytes, msg)
}

fn validate_size(len: usize, max_bytes: usize, msg: &str) -> Result<(), AssetError> {
    if len > max_bytes {
        return Err(AssetError::BadRequest(msg.into()));
    }
    Ok(())
}

#[cfg(feature = "fcs2")]
const fn asset_media_kind(kind: MediaKindV2Dto) -> AssetMediaKind {
    match kind {
        MediaKindV2Dto::Image => AssetMediaKind::Image,
        MediaKindV2Dto::Voice => AssetMediaKind::Voice,
        MediaKindV2Dto::Video => AssetMediaKind::Video,
    }
}

/// Existing per-kind asset-limit error (§11: over-cap and framing mismatch share it).
#[cfg(feature = "fcs2")]
const fn media_limit_message(kind: MediaKindV2Dto) -> &'static str {
    match kind {
        MediaKindV2Dto::Image => "Фото слишком большое.",
        MediaKindV2Dto::Voice => "Голосовое сообщение слишком большое.",
        MediaKindV2Dto::Video => "Видео слишком большое.",
    }
}

#[cfg(feature = "fcs2")]
pub(crate) const fn empty_media_message(kind: MediaKindV2Dto) -> &'static str {
    match kind {
        MediaKindV2Dto::Image => "Файл фото пуст.",
        MediaKindV2Dto::Voice => "Файл голосового сообщения пуст.",
        MediaKindV2Dto::Video => "Файл видео пуст.",
    }
}

async fn group_asset_can_read(
    pool: &PgPool,
    user_uuid: Uuid,
    asset: &GroupImageAssetRow,
) -> Result<bool, AssetError> {
    if asset.uploader_user_uuid == user_uuid {
        return Ok(true);
    }
    is_active_group_member(pool, asset.conversation_uuid, user_uuid)
        .await
        .map_err(AssetError::Internal)
}

async fn group_voice_asset_can_read(
    pool: &PgPool,
    user_uuid: Uuid,
    asset: &GroupVoiceAssetRow,
) -> Result<bool, AssetError> {
    if asset.uploader_user_uuid == user_uuid {
        return Ok(true);
    }
    is_active_group_member(pool, asset.conversation_uuid, user_uuid)
        .await
        .map_err(AssetError::Internal)
}
