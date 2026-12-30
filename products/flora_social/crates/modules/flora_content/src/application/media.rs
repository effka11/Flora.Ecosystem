//! Публичная отдача bytea-медиа (post images, avatars, videos).

use std::sync::Arc;

use flora_users_contracts::{AccountSanctionStatus, UserAvatarMedia};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::application::post_access::{PostAccessService, PostReadAccess};
use crate::infrastructure::repo::{ContentRepo, MediaBlob, PostMediaBlob, VideoLite};

pub struct ServedPostMedia {
    pub blob: MediaBlob,
    pub publicly_cacheable: bool,
}

/// Video metadata served before any Range slice is read from the database.
pub struct ServedPostVideoMeta {
    pub content_type: String,
    pub total_len: u64,
    pub publicly_cacheable: bool,
}

pub struct MediaService {
    repo: Arc<ContentRepo>,
    user_avatars: Arc<dyn UserAvatarMedia>,
    post_access: Arc<PostAccessService>,
    account_sanction_status: Arc<dyn AccountSanctionStatus>,
}

impl MediaService {
    pub fn new(
        repo: Arc<ContentRepo>,
        user_avatars: Arc<dyn UserAvatarMedia>,
        post_access: Arc<PostAccessService>,
        account_sanction_status: Arc<dyn AccountSanctionStatus>,
    ) -> Self {
        Self {
            repo,
            user_avatars,
            post_access,
            account_sanction_status,
        }
    }

    pub async fn post_image(
        &self,
        uuid: Uuid,
        viewer: Option<Uuid>,
    ) -> Result<Option<ServedPostMedia>, String> {
        let media = self
            .repo
            .post_image_by_uuid(uuid)
            .await
            .map_err(|e| e.to_string())?;
        self.authorized_post_media(media, viewer).await
    }

    pub async fn avatar(&self, uuid: Uuid) -> Result<Option<MediaBlob>, String> {
        // Аватар заблокированного аккаунта скрыт так же, как его `avatarUuid` в профиле.
        if let Some(owner_uuid) = self.user_avatars.owner_user_uuid(uuid).await? {
            let blocked = self.account_sanction_status.is_blocked(owner_uuid).await?;
            if blocked {
                return Ok(None);
            }
        }
        if let Some(blob) = self.user_avatars.by_uuid(uuid).await? {
            return Ok(Some(MediaBlob {
                data: blob.data,
                content_type: blob.content_type,
            }));
        }
        self.repo
            .community_avatar_by_uuid(uuid)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn post_video(
        &self,
        uuid: Uuid,
        viewer: Option<Uuid>,
    ) -> Result<Option<ServedPostMedia>, String> {
        let media = self
            .repo
            .post_video_by_uuid(uuid)
            .await
            .map_err(|e| e.to_string())?;
        self.authorized_post_media(media, viewer).await
    }

    /// Access-checked video metadata (no bytea read); `None` when the video is
    /// absent, not ready or denied to the viewer.
    pub async fn post_video_meta(
        &self,
        uuid: Uuid,
        viewer: Option<Uuid>,
    ) -> Result<Option<ServedPostVideoMeta>, String> {
        let Some(meta) = self
            .repo
            .post_video_meta_by_uuid(uuid)
            .await
            .map_err(|e| e.to_string())?
        else {
            return Ok(None);
        };
        let access = self.post_access.resolve(meta.post_uuid, viewer).await?;
        if access == PostReadAccess::Denied {
            return Ok(None);
        }
        let total_len = u64::try_from(meta.total_len).unwrap_or(0);
        if total_len == 0 {
            return Ok(None);
        }
        Ok(Some(ServedPostVideoMeta {
            content_type: meta.content_type,
            total_len,
            publicly_cacheable: access == PostReadAccess::Public,
        }))
    }

    /// Reads one requested byte window of a ready video; callers must have
    /// passed [`Self::post_video_meta`] first so access was already checked.
    pub async fn post_video_slice(
        &self,
        uuid: Uuid,
        offset: u64,
        length: u64,
    ) -> Result<Option<Vec<u8>>, String> {
        let offset =
            i64::try_from(offset).map_err(|_| "video range offset overflow".to_string())?;
        let length =
            i64::try_from(length).map_err(|_| "video range length overflow".to_string())?;
        self.repo
            .post_video_slice_by_uuid(uuid, offset, length)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn post_video_poster(
        &self,
        uuid: Uuid,
        viewer: Option<Uuid>,
    ) -> Result<Option<ServedPostMedia>, String> {
        let media = self
            .repo
            .post_video_poster_by_uuid(uuid)
            .await
            .map_err(|e| e.to_string())?;
        self.authorized_post_media(media, viewer).await
    }

    pub async fn post_video_status(
        &self,
        post_uuid: Uuid,
        viewer: Option<Uuid>,
    ) -> Result<Option<Value>, String> {
        if self.post_access.resolve(post_uuid, viewer).await? == PostReadAccess::Denied {
            return Ok(None);
        }
        let row = self
            .repo
            .video_status_by_post(post_uuid)
            .await
            .map_err(|e| e.to_string())?;
        Ok(row.map(video_status_json))
    }

    async fn authorized_post_media(
        &self,
        media: Option<PostMediaBlob>,
        viewer: Option<Uuid>,
    ) -> Result<Option<ServedPostMedia>, String> {
        let Some(media) = media else {
            return Ok(None);
        };
        let access = self.post_access.resolve(media.post_uuid, viewer).await?;
        if access == PostReadAccess::Denied {
            return Ok(None);
        }
        Ok(Some(ServedPostMedia {
            blob: media.blob,
            publicly_cacheable: access == PostReadAccess::Public,
        }))
    }
}

pub fn video_status_json(v: VideoLite) -> Value {
    let status = match v.status {
        1 => "ready",
        2 => "failed",
        _ => "processing",
    };
    json!({
        "videoUuid": v.video_uuid,
        "status": status,
        "width": v.width,
        "height": v.height,
        "durationMs": v.duration_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flora_users_contracts::{
        BoxFuture, ProfileAccess, ProfileAccessField, UserAvatarMediaBlob,
    };
    use sqlx::postgres::PgPoolOptions;

    struct SingleAvatar {
        avatar_uuid: Uuid,
        owner_uuid: Uuid,
    }

    impl UserAvatarMedia for SingleAvatar {
        fn by_uuid(
            &self,
            avatar_uuid: Uuid,
        ) -> BoxFuture<'_, Result<Option<UserAvatarMediaBlob>, String>> {
            let blob = (avatar_uuid == self.avatar_uuid).then(|| UserAvatarMediaBlob {
                data: vec![1, 2, 3],
                content_type: "image/png".into(),
            });
            Box::pin(async move { Ok(blob) })
        }

        fn owner_user_uuid(
            &self,
            avatar_uuid: Uuid,
        ) -> BoxFuture<'_, Result<Option<Uuid>, String>> {
            let owner = (avatar_uuid == self.avatar_uuid).then_some(self.owner_uuid);
            Box::pin(async move { Ok(owner) })
        }

        fn existing_uuids(
            &self,
            avatar_uuids: &[Uuid],
        ) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
            let ids: Vec<Uuid> = avatar_uuids
                .iter()
                .copied()
                .filter(|uuid| *uuid == self.avatar_uuid)
                .collect();
            Box::pin(async move { Ok(ids) })
        }
    }

    struct Status(bool);

    impl AccountSanctionStatus for Status {
        fn is_blocked(&self, _user_uuid: Uuid) -> BoxFuture<'_, Result<bool, String>> {
            Box::pin(async move { Ok(self.0) })
        }

        fn blocked_among(&self, user_uuids: &[Uuid]) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
            let all = user_uuids.to_vec();
            let blocked = self.0;
            Box::pin(async move { Ok(if blocked { all } else { Vec::new() }) })
        }
    }

    struct OpenAccess;

    impl ProfileAccess for OpenAccess {
        fn can_access(
            &self,
            _viewer_user_uuid: Option<Uuid>,
            _owner_user_uuid: Uuid,
            _field: ProfileAccessField,
        ) -> BoxFuture<'_, Result<bool, String>> {
            Box::pin(async { Ok(true) })
        }

        fn accessible_owners(
            &self,
            _viewer_user_uuid: Option<Uuid>,
            owner_user_uuids: &[Uuid],
            _field: ProfileAccessField,
        ) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
            let owners = owner_user_uuids.to_vec();
            Box::pin(async move { Ok(owners) })
        }
    }

    fn service(avatar_uuid: Uuid, owner_uuid: Uuid, blocked: bool) -> MediaService {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect_lazy("postgres://postgres@localhost:1/flora")
            .expect("lazy pool");
        let repo = Arc::new(ContentRepo::new(pool));
        let status: Arc<dyn AccountSanctionStatus> = Arc::new(Status(blocked));
        let access = Arc::new(PostAccessService::new(
            repo.clone(),
            Arc::new(OpenAccess),
            status.clone(),
        ));
        MediaService::new(
            repo,
            Arc::new(SingleAvatar {
                avatar_uuid,
                owner_uuid,
            }),
            access,
            status,
        )
    }

    #[tokio::test]
    async fn blocked_account_avatar_is_not_served() {
        let avatar_uuid = Uuid::now_v7();
        let owner_uuid = Uuid::now_v7();
        let svc = service(avatar_uuid, owner_uuid, true);
        assert!(svc.avatar(avatar_uuid).await.expect("avatar").is_none());
    }

    #[tokio::test]
    async fn unblocked_account_avatar_is_served() {
        let avatar_uuid = Uuid::now_v7();
        let owner_uuid = Uuid::now_v7();
        let svc = service(avatar_uuid, owner_uuid, false);
        let blob = svc
            .avatar(avatar_uuid)
            .await
            .expect("avatar")
            .expect("blob");
        assert_eq!(blob.data, vec![1, 2, 3]);
        assert_eq!(blob.content_type, "image/png");
    }
}
