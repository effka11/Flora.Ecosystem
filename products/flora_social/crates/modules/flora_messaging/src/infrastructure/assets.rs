//! Opaque E2E media blobs — `user_message_*_assets` (bytea, server never decrypts).

use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

pub struct ImageAssetRow {
    pub sender_user_uuid: Uuid,
    pub receiver_user_uuid: Uuid,
    pub message_uuid: Option<Uuid>,
    pub content_type: String,
    pub encrypted_bytes: Vec<u8>,
}

pub struct VoiceAssetRow {
    pub sender_user_uuid: Uuid,
    pub receiver_user_uuid: Uuid,
    pub message_uuid: Option<Uuid>,
    pub content_type: String,
    pub duration_ms: i32,
    pub encrypted_bytes: Vec<u8>,
}

pub struct VideoAssetRow {
    pub sender_user_uuid: Uuid,
    pub receiver_user_uuid: Uuid,
    pub message_uuid: Option<Uuid>,
    pub content_type: String,
    pub encrypted_bytes: Vec<u8>,
}

pub async fn insert_image_asset(
    pool: &PgPool,
    asset_uuid: Uuid,
    sender_uuid: Uuid,
    receiver_uuid: Uuid,
    content_type: &str,
    encrypted_bytes: &[u8],
) -> Result<(), String> {
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_message_image_assets
            (image_asset_uuid, sender_user_uuid, receiver_user_uuid, content_type, encrypted_bytes, created_at)
        VALUES ($1, $2, $3, $4, $5, $6)
        "#,
    )
    .bind(asset_uuid)
    .bind(sender_uuid)
    .bind(receiver_uuid)
    .bind(content_type)
    .bind(encrypted_bytes)
    .bind(OffsetDateTime::now_utc())
    .execute(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub async fn delete_stale_unbound_image_assets(
    pool: &PgPool,
    older_than: OffsetDateTime,
) -> Result<u64, String> {
    sqlx::query(
        r#"
        DELETE FROM flora_core.user_message_image_assets
        WHERE message_uuid IS NULL AND created_at < $1
        "#,
    )
    .bind(older_than)
    .execute(pool)
    .await
    .map(|result| result.rows_affected())
    .map_err(|error| error.to_string())
}

pub async fn insert_voice_asset(
    pool: &PgPool,
    asset_uuid: Uuid,
    sender_uuid: Uuid,
    receiver_uuid: Uuid,
    content_type: &str,
    duration_ms: i32,
    encrypted_bytes: &[u8],
) -> Result<(), String> {
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_message_voice_assets
            (voice_asset_uuid, sender_user_uuid, receiver_user_uuid, content_type,
             duration_ms, encrypted_bytes, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        "#,
    )
    .bind(asset_uuid)
    .bind(sender_uuid)
    .bind(receiver_uuid)
    .bind(content_type)
    .bind(duration_ms)
    .bind(encrypted_bytes)
    .bind(OffsetDateTime::now_utc())
    .execute(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub async fn insert_video_asset(
    pool: &PgPool,
    asset_uuid: Uuid,
    sender_uuid: Uuid,
    receiver_uuid: Uuid,
    content_type: &str,
    duration_ms: i32,
    encrypted_bytes: &[u8],
) -> Result<(), String> {
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_message_video_assets
            (video_asset_uuid, sender_user_uuid, receiver_user_uuid, content_type,
             duration_ms, encrypted_bytes, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        "#,
    )
    .bind(asset_uuid)
    .bind(sender_uuid)
    .bind(receiver_uuid)
    .bind(content_type)
    .bind(duration_ms)
    .bind(encrypted_bytes)
    .bind(OffsetDateTime::now_utc())
    .execute(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub async fn fetch_image_asset(
    pool: &PgPool,
    asset_uuid: Uuid,
) -> Result<Option<ImageAssetRow>, String> {
    sqlx::query_as::<_, ImageAssetDbRow>(
        r#"
        SELECT sender_user_uuid, receiver_user_uuid, message_uuid, content_type, encrypted_bytes
        FROM flora_core.user_message_image_assets
        WHERE image_asset_uuid = $1
        "#,
    )
    .bind(asset_uuid)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())
    .map(|row| row.map(Into::into))
}

pub async fn fetch_voice_asset(
    pool: &PgPool,
    asset_uuid: Uuid,
) -> Result<Option<VoiceAssetRow>, String> {
    sqlx::query_as::<_, VoiceAssetDbRow>(
        r#"
        SELECT sender_user_uuid, receiver_user_uuid, message_uuid, content_type,
               duration_ms, encrypted_bytes
        FROM flora_core.user_message_voice_assets
        WHERE voice_asset_uuid = $1
        "#,
    )
    .bind(asset_uuid)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())
    .map(|row| row.map(Into::into))
}

pub async fn fetch_video_asset(
    pool: &PgPool,
    asset_uuid: Uuid,
) -> Result<Option<VideoAssetRow>, String> {
    sqlx::query_as::<_, VideoAssetDbRow>(
        r#"
        SELECT sender_user_uuid, receiver_user_uuid, message_uuid, content_type, encrypted_bytes
        FROM flora_core.user_message_video_assets
        WHERE video_asset_uuid = $1
        "#,
    )
    .bind(asset_uuid)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())
    .map(|row| row.map(Into::into))
}

pub async fn is_message_participant(
    pool: &PgPool,
    message_uuid: Uuid,
    user_uuid: Uuid,
) -> Result<bool, String> {
    let found: Option<(i32,)> = sqlx::query_as(
        r#"
        SELECT 1
        FROM flora_core.user_messages
        WHERE message_uuid = $1
          AND (sender_user_uuid = $2 OR receiver_user_uuid = $2)
        LIMIT 1
        "#,
    )
    .bind(message_uuid)
    .bind(user_uuid)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(found.is_some())
}

#[derive(sqlx::FromRow)]
struct ImageAssetDbRow {
    sender_user_uuid: Uuid,
    receiver_user_uuid: Uuid,
    message_uuid: Option<Uuid>,
    content_type: String,
    encrypted_bytes: Vec<u8>,
}

#[derive(sqlx::FromRow)]
struct VoiceAssetDbRow {
    sender_user_uuid: Uuid,
    receiver_user_uuid: Uuid,
    message_uuid: Option<Uuid>,
    content_type: String,
    duration_ms: i32,
    encrypted_bytes: Vec<u8>,
}

#[derive(sqlx::FromRow)]
struct VideoAssetDbRow {
    sender_user_uuid: Uuid,
    receiver_user_uuid: Uuid,
    message_uuid: Option<Uuid>,
    content_type: String,
    encrypted_bytes: Vec<u8>,
}

impl From<ImageAssetDbRow> for ImageAssetRow {
    fn from(r: ImageAssetDbRow) -> Self {
        Self {
            sender_user_uuid: r.sender_user_uuid,
            receiver_user_uuid: r.receiver_user_uuid,
            message_uuid: r.message_uuid,
            content_type: r.content_type,
            encrypted_bytes: r.encrypted_bytes,
        }
    }
}

impl From<VoiceAssetDbRow> for VoiceAssetRow {
    fn from(r: VoiceAssetDbRow) -> Self {
        Self {
            sender_user_uuid: r.sender_user_uuid,
            receiver_user_uuid: r.receiver_user_uuid,
            message_uuid: r.message_uuid,
            content_type: r.content_type,
            duration_ms: r.duration_ms,
            encrypted_bytes: r.encrypted_bytes,
        }
    }
}

impl From<VideoAssetDbRow> for VideoAssetRow {
    fn from(r: VideoAssetDbRow) -> Self {
        Self {
            sender_user_uuid: r.sender_user_uuid,
            receiver_user_uuid: r.receiver_user_uuid,
            message_uuid: r.message_uuid,
            content_type: r.content_type,
            encrypted_bytes: r.encrypted_bytes,
        }
    }
}

/// Kinds of opaque media the messaging module stores for chat bubbles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetMediaKind {
    Image,
    Voice,
    Video,
}

/// Containers the server is willing to echo back in `X-Flora-*-Content-Type`.
/// The payload stays opaque ciphertext; the list only keeps arbitrary or active
/// types (`text/html`, `image/svg+xml`, …) from round-tripping.
const IMAGE_MEDIA_TYPES: &[&str] = &[
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/avif",
    "image/gif",
    "image/x-flora-frc-i",
];
const VOICE_MEDIA_TYPES: &[&str] = &[
    "audio/webm",
    "audio/ogg",
    "audio/mp4",
    "audio/aac",
    "audio/mpeg",
    "audio/wav",
    "audio/3gpp",
    "audio/amr",
];
const VIDEO_MEDIA_TYPES: &[&str] = &["video/webm", "video/mp4", "video/quicktime", "video/3gpp"];

/// Longest container declaration accepted from a client before it degrades to
/// the opaque fallback.
pub const ASSET_CONTENT_TYPE_MAX_CHARS: usize = 128;

/// Type reported when the declaration is missing or not on the kind's list.
pub const ASSET_FALLBACK_CONTENT_TYPE: &str = "application/octet-stream";

fn allowed_media_types(kind: AssetMediaKind) -> &'static [&'static str] {
    match kind {
        AssetMediaKind::Image => IMAGE_MEDIA_TYPES,
        AssetMediaKind::Voice => VOICE_MEDIA_TYPES,
        AssetMediaKind::Video => VIDEO_MEDIA_TYPES,
    }
}

/// Picks the first declaration the kind allows, ignoring case and parameters.
/// Anything else — including a missing declaration — becomes
/// [`ASSET_FALLBACK_CONTENT_TYPE`].
pub fn normalize_media_content_type(
    kind: AssetMediaKind,
    raw: Option<&str>,
    fallback: Option<&str>,
) -> String {
    let allowed = allowed_media_types(kind);
    raw.into_iter()
        .chain(fallback)
        .find_map(|candidate| {
            let declared = declared_mime(candidate)?;
            allowed.contains(&declared.as_str()).then_some(declared)
        })
        .unwrap_or_else(|| ASSET_FALLBACK_CONTENT_TYPE.to_string())
}

fn declared_mime(candidate: &str) -> Option<String> {
    let trimmed = candidate.split(';').next()?.trim();
    if trimmed.is_empty() || trimmed.len() > ASSET_CONTENT_TYPE_MAX_CHARS {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

// ── FSCP-G group opaque assets ──────────────────────────────────────────────

pub struct GroupImageAssetRow {
    pub conversation_uuid: Uuid,
    pub uploader_user_uuid: Uuid,
    pub message_uuid: Option<Uuid>,
    pub content_type: String,
    pub encrypted_bytes: Vec<u8>,
}

pub struct GroupVoiceAssetRow {
    pub conversation_uuid: Uuid,
    pub uploader_user_uuid: Uuid,
    pub message_uuid: Option<Uuid>,
    pub content_type: String,
    pub duration_ms: i32,
    pub encrypted_bytes: Vec<u8>,
}

pub async fn insert_group_image_asset(
    pool: &PgPool,
    asset_uuid: Uuid,
    conversation_uuid: Uuid,
    uploader_uuid: Uuid,
    content_type: &str,
    encrypted_bytes: &[u8],
) -> Result<(), String> {
    sqlx::query(
        r#"
        INSERT INTO flora_core.group_message_image_assets
            (image_asset_uuid, conversation_uuid, uploader_user_uuid, content_type,
             encrypted_bytes, created_at)
        VALUES ($1, $2, $3, $4, $5, $6)
        "#,
    )
    .bind(asset_uuid)
    .bind(conversation_uuid)
    .bind(uploader_uuid)
    .bind(content_type)
    .bind(encrypted_bytes)
    .bind(OffsetDateTime::now_utc())
    .execute(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub async fn insert_group_voice_asset(
    pool: &PgPool,
    asset_uuid: Uuid,
    conversation_uuid: Uuid,
    uploader_uuid: Uuid,
    content_type: &str,
    duration_ms: i32,
    encrypted_bytes: &[u8],
) -> Result<(), String> {
    sqlx::query(
        r#"
        INSERT INTO flora_core.group_message_voice_assets
            (voice_asset_uuid, conversation_uuid, uploader_user_uuid, content_type,
             duration_ms, encrypted_bytes, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        "#,
    )
    .bind(asset_uuid)
    .bind(conversation_uuid)
    .bind(uploader_uuid)
    .bind(content_type)
    .bind(duration_ms)
    .bind(encrypted_bytes)
    .bind(OffsetDateTime::now_utc())
    .execute(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub async fn fetch_group_image_asset(
    pool: &PgPool,
    asset_uuid: Uuid,
) -> Result<Option<GroupImageAssetRow>, String> {
    sqlx::query_as::<_, GroupImageAssetDbRow>(
        r#"
        SELECT conversation_uuid, uploader_user_uuid, message_uuid, content_type, encrypted_bytes
        FROM flora_core.group_message_image_assets
        WHERE image_asset_uuid = $1
        "#,
    )
    .bind(asset_uuid)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())
    .map(|row| row.map(Into::into))
}

pub async fn fetch_group_voice_asset(
    pool: &PgPool,
    asset_uuid: Uuid,
) -> Result<Option<GroupVoiceAssetRow>, String> {
    sqlx::query_as::<_, GroupVoiceAssetDbRow>(
        r#"
        SELECT conversation_uuid, uploader_user_uuid, message_uuid, content_type,
               duration_ms, encrypted_bytes
        FROM flora_core.group_message_voice_assets
        WHERE voice_asset_uuid = $1
        "#,
    )
    .bind(asset_uuid)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())
    .map(|row| row.map(Into::into))
}

pub async fn is_active_group_member(
    pool: &PgPool,
    conversation_uuid: Uuid,
    user_uuid: Uuid,
) -> Result<bool, String> {
    let found: Option<(i32,)> = sqlx::query_as(
        r#"
        SELECT 1
        FROM flora_core.group_members
        WHERE conversation_uuid = $1 AND user_uuid = $2 AND left_at IS NULL
        LIMIT 1
        "#,
    )
    .bind(conversation_uuid)
    .bind(user_uuid)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(found.is_some())
}

#[derive(sqlx::FromRow)]
struct GroupImageAssetDbRow {
    conversation_uuid: Uuid,
    uploader_user_uuid: Uuid,
    message_uuid: Option<Uuid>,
    content_type: String,
    encrypted_bytes: Vec<u8>,
}

#[derive(sqlx::FromRow)]
struct GroupVoiceAssetDbRow {
    conversation_uuid: Uuid,
    uploader_user_uuid: Uuid,
    message_uuid: Option<Uuid>,
    content_type: String,
    duration_ms: i32,
    encrypted_bytes: Vec<u8>,
}

impl From<GroupImageAssetDbRow> for GroupImageAssetRow {
    fn from(r: GroupImageAssetDbRow) -> Self {
        Self {
            conversation_uuid: r.conversation_uuid,
            uploader_user_uuid: r.uploader_user_uuid,
            message_uuid: r.message_uuid,
            content_type: r.content_type,
            encrypted_bytes: r.encrypted_bytes,
        }
    }
}

impl From<GroupVoiceAssetDbRow> for GroupVoiceAssetRow {
    fn from(r: GroupVoiceAssetDbRow) -> Self {
        Self {
            conversation_uuid: r.conversation_uuid,
            uploader_user_uuid: r.uploader_user_uuid,
            message_uuid: r.message_uuid,
            content_type: r.content_type,
            duration_ms: r.duration_ms,
            encrypted_bytes: r.encrypted_bytes,
        }
    }
}

// ── media signing: batch kind resolution and access (`signed_urls.md` §1) ────

/// Message asset kind as addressable through a `msg_<uuid>` media id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MessagingAssetKind {
    Image,
    Voice,
    Video,
    GroupImage,
    GroupVoice,
}

impl MessagingAssetKind {
    pub(crate) fn is_group(self) -> bool {
        matches!(self, Self::GroupImage | Self::GroupVoice)
    }
}

/// One message-owned media row resolved for signing.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MessagingAssetRow {
    pub uuid: Uuid,
    /// Raw kind literal from SQL (`image` / `voice` / `video` / `group_image` /
    /// `group_voice`); an unknown literal fails closed in the signer.
    pub kind: String,
    /// Sender or group uploader: the media owner used as the URL `uid` claim.
    pub owner_user_uuid: Uuid,
    pub receiver_user_uuid: Option<Uuid>,
    pub message_uuid: Option<Uuid>,
    pub conversation_uuid: Option<Uuid>,
}

impl MessagingAssetRow {
    #[must_use]
    pub fn parsed_kind(&self) -> Option<MessagingAssetKind> {
        match self.kind.as_str() {
            "image" => Some(MessagingAssetKind::Image),
            "voice" => Some(MessagingAssetKind::Voice),
            "video" => Some(MessagingAssetKind::Video),
            "group_image" => Some(MessagingAssetKind::GroupImage),
            "group_voice" => Some(MessagingAssetKind::GroupVoice),
            _ => None,
        }
    }
}

/// Batch kind resolution across all five asset tables, one query.
pub async fn fetch_asset_kinds(
    pool: &PgPool,
    asset_uuids: &[Uuid],
) -> Result<Vec<MessagingAssetRow>, String> {
    if asset_uuids.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_as(
        r#"
        SELECT image_asset_uuid AS uuid, 'image' AS kind, sender_user_uuid AS owner_user_uuid,
               receiver_user_uuid, message_uuid, NULL::uuid AS conversation_uuid
        FROM flora_core.user_message_image_assets
        WHERE image_asset_uuid = ANY($1) AND encrypted_bytes <> ''::bytea
        UNION ALL
        SELECT voice_asset_uuid, 'voice', sender_user_uuid,
               receiver_user_uuid, message_uuid, NULL::uuid
        FROM flora_core.user_message_voice_assets
        WHERE voice_asset_uuid = ANY($1) AND encrypted_bytes <> ''::bytea
        UNION ALL
        SELECT video_asset_uuid, 'video', sender_user_uuid,
               receiver_user_uuid, message_uuid, NULL::uuid
        FROM flora_core.user_message_video_assets
        WHERE video_asset_uuid = ANY($1) AND encrypted_bytes <> ''::bytea
        UNION ALL
        SELECT image_asset_uuid, 'group_image', uploader_user_uuid,
               NULL::uuid, message_uuid, conversation_uuid
        FROM flora_core.group_message_image_assets
        WHERE image_asset_uuid = ANY($1) AND encrypted_bytes <> ''::bytea
        UNION ALL
        SELECT voice_asset_uuid, 'group_voice', uploader_user_uuid,
               NULL::uuid, message_uuid, conversation_uuid
        FROM flora_core.group_message_voice_assets
        WHERE voice_asset_uuid = ANY($1) AND encrypted_bytes <> ''::bytea
        "#,
    )
    .bind(asset_uuids)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())
}

/// Messages among `message_uuids` the user participates in (sender or receiver).
pub async fn participant_message_ids(
    pool: &PgPool,
    message_uuids: &[Uuid],
    user_uuid: Uuid,
) -> Result<Vec<Uuid>, String> {
    if message_uuids.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_scalar(
        r#"
        SELECT DISTINCT message_uuid
        FROM flora_core.user_messages
        WHERE message_uuid = ANY($1)
          AND (sender_user_uuid = $2 OR receiver_user_uuid = $2)
        "#,
    )
    .bind(message_uuids)
    .bind(user_uuid)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())
}

/// Groups among `conversation_uuids` where the user is an active member.
pub async fn active_group_ids(
    pool: &PgPool,
    conversation_uuids: &[Uuid],
    user_uuid: Uuid,
) -> Result<Vec<Uuid>, String> {
    if conversation_uuids.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_scalar(
        r#"
        SELECT DISTINCT conversation_uuid
        FROM flora_core.group_members
        WHERE conversation_uuid = ANY($1)
          AND user_uuid = $2
          AND left_at IS NULL
        "#,
    )
    .bind(conversation_uuids)
    .bind(user_uuid)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())
}

pub struct MessagingAssetRepo {
    pool: PgPool,
}

impl MessagingAssetRepo {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Bytes of one asset kind; `None` when the row is gone or empty.
    pub async fn asset_bytes(
        &self,
        asset_uuid: Uuid,
        kind: MessagingAssetKind,
    ) -> Result<Option<Vec<u8>>, String> {
        let bytes = match kind {
            MessagingAssetKind::Image => fetch_image_asset(&self.pool, asset_uuid)
                .await?
                .map(|row| row.encrypted_bytes),
            MessagingAssetKind::Voice => fetch_voice_asset(&self.pool, asset_uuid)
                .await?
                .map(|row| row.encrypted_bytes),
            MessagingAssetKind::Video => fetch_video_asset(&self.pool, asset_uuid)
                .await?
                .map(|row| row.encrypted_bytes),
            MessagingAssetKind::GroupImage => fetch_group_image_asset(&self.pool, asset_uuid)
                .await?
                .map(|row| row.encrypted_bytes),
            MessagingAssetKind::GroupVoice => fetch_group_voice_asset(&self.pool, asset_uuid)
                .await?
                .map(|row| row.encrypted_bytes),
        };
        Ok(bytes.filter(|bytes| !bytes.is_empty()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_allow_listed_containers_survive_normalization() {
        assert_eq!(
            normalize_media_content_type(AssetMediaKind::Image, Some("IMAGE/PNG; q=1"), None),
            "image/png"
        );
        assert_eq!(
            normalize_media_content_type(AssetMediaKind::Image, Some("image/x-flora-frc-i"), None),
            "image/x-flora-frc-i",
            "native uploads FRC-I images through the same endpoint"
        );
        assert_eq!(
            normalize_media_content_type(
                AssetMediaKind::Voice,
                None,
                Some("audio/mp4; codecs=mp4a.40.5")
            ),
            "audio/mp4",
            "HE-AAC asks for audio/mp4"
        );
        assert_eq!(
            normalize_media_content_type(AssetMediaKind::Image, Some("text/html"), None),
            ASSET_FALLBACK_CONTENT_TYPE
        );
        assert_eq!(
            normalize_media_content_type(AssetMediaKind::Image, Some("image/svg+xml"), None),
            ASSET_FALLBACK_CONTENT_TYPE,
            "inline SVG is never echoed back"
        );
        assert_eq!(
            normalize_media_content_type(
                AssetMediaKind::Image,
                Some("text/html"),
                Some("image/webp")
            ),
            "image/webp",
            "a rejected declaration falls through to the file part"
        );
        assert_eq!(
            normalize_media_content_type(AssetMediaKind::Image, None, None),
            ASSET_FALLBACK_CONTENT_TYPE
        );
    }

    #[test]
    fn a_kind_never_accepts_another_kinds_container() {
        assert_eq!(
            normalize_media_content_type(AssetMediaKind::Voice, Some("image/png"), None),
            ASSET_FALLBACK_CONTENT_TYPE
        );
        assert_eq!(
            normalize_media_content_type(AssetMediaKind::Video, Some("audio/webm"), None),
            ASSET_FALLBACK_CONTENT_TYPE
        );
        assert_eq!(
            normalize_media_content_type(AssetMediaKind::Image, Some("video/mp4"), None),
            ASSET_FALLBACK_CONTENT_TYPE
        );
    }

    #[test]
    fn oversized_declarations_degrade_to_opaque_bytes() {
        let long = format!("image/{}", "a".repeat(ASSET_CONTENT_TYPE_MAX_CHARS));
        assert_eq!(
            normalize_media_content_type(AssetMediaKind::Image, Some(&long), None),
            ASSET_FALLBACK_CONTENT_TYPE
        );
    }
}
