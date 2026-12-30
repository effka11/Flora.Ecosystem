//! Media signing/access в `flora-content` (`documents/media/signed_urls.md` §1, §3, §4).
//!
//! Owner of this module is the only place that resolves `cnt_<uuid>` to a kind:
//! post image / post video / poster / avatar (user or community) by its own tables.
//! Unknown or ambiguous ids are `404`; a foreign namespace or a scope that would
//! expand access is `403`. There is no «content by default» fallback.
//!
//! Signing needs the requester identity from the authenticated context; it never
//! comes from the request DTO. `uid` in the URL is the media owner from metadata
//! (post author, or the requester for avatar kinds) and is informational, not an
//! authorization claim.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use flora_shared::media_signing::{MediaByte, MediaSignError, MediaSigningHost};
use flora_users_contracts::{AccountSanctionStatus, BoxFuture, UserAvatarMedia};
use media_signing_contracts::url::{MediaUrl, MediaUrlError};
use media_signing_contracts::{
    MediaOwnerModule, MediaSignBatchResponse, MediaSignRequest, MediaSignResponse, MediaSignScope,
    MediaUrlClaims, validate_media_sign_response,
};
use uuid::Uuid;

use crate::application::post_access::{PostAccessService, PostMediaAccess, PostReadAccess};
use crate::infrastructure::repo::{ContentMediaKindRow, ContentRepo};

/// Content-owned media kind, resolved from this module's bytea tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContentMediaKind {
    PostImage,
    PostVideo,
    Poster,
    CommunityAvatar,
    UserAvatar,
}

impl ContentMediaKind {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "post_image" => Some(Self::PostImage),
            "post_video" => Some(Self::PostVideo),
            "poster" => Some(Self::Poster),
            "community_avatar" => Some(Self::CommunityAvatar),
            _ => None,
        }
    }
}

/// Storage seam of the module; `ContentRepo` implements it in production.
pub trait ContentMediaSigningRepository: Send + Sync {
    fn content_media_kinds(
        &self,
        uuids: &[Uuid],
    ) -> BoxFuture<'_, Result<Vec<ContentMediaKindRow>, String>>;

    /// Bytes of a non-avatar kind; `None` when the row is gone or empty.
    fn media_bytes(
        &self,
        uuid: Uuid,
        kind: ContentMediaKind,
    ) -> BoxFuture<'_, Result<Option<MediaByte>, String>>;
}

impl ContentMediaSigningRepository for ContentRepo {
    fn content_media_kinds(
        &self,
        uuids: &[Uuid],
    ) -> BoxFuture<'_, Result<Vec<ContentMediaKindRow>, String>> {
        let uuids = uuids.to_vec();
        Box::pin(async move {
            ContentRepo::content_media_kinds(self, &uuids)
                .await
                .map_err(|error| error.to_string())
        })
    }

    fn media_bytes(
        &self,
        uuid: Uuid,
        kind: ContentMediaKind,
    ) -> BoxFuture<'_, Result<Option<MediaByte>, String>> {
        Box::pin(async move {
            let blob = match kind {
                ContentMediaKind::PostImage => ContentRepo::post_image_by_uuid(self, uuid)
                    .await
                    .map_err(|error| error.to_string())?
                    .map(|media| media.blob),
                ContentMediaKind::PostVideo => ContentRepo::post_video_by_uuid(self, uuid)
                    .await
                    .map_err(|error| error.to_string())?
                    .map(|media| media.blob),
                ContentMediaKind::Poster => ContentRepo::post_video_poster_by_uuid(self, uuid)
                    .await
                    .map_err(|error| error.to_string())?
                    .map(|media| media.blob),
                ContentMediaKind::CommunityAvatar => {
                    ContentRepo::community_avatar_by_uuid(self, uuid)
                        .await
                        .map_err(|error| error.to_string())?
                }
                // User avatars live in Users; the service serves them through the
                // `UserAvatarMedia` port and never reads the foreign table.
                ContentMediaKind::UserAvatar => None,
            };
            Ok(blob.map(|blob| MediaByte {
                data: blob.data,
                content_type: blob.content_type,
            }))
        })
    }
}

/// Access seam: `PostAccessService` in production, a stub in unit tests.
pub trait ContentPostAccess: Send + Sync {
    fn resolve_many(
        &self,
        post_uuids: &[Uuid],
        viewer: Option<Uuid>,
    ) -> BoxFuture<'_, Result<HashMap<Uuid, PostMediaAccess>, String>>;
}

impl ContentPostAccess for PostAccessService {
    fn resolve_many(
        &self,
        post_uuids: &[Uuid],
        viewer: Option<Uuid>,
    ) -> BoxFuture<'_, Result<HashMap<Uuid, PostMediaAccess>, String>> {
        let post_uuids = post_uuids.to_vec();
        Box::pin(async move {
            PostAccessService::resolve_many(self, &post_uuids, viewer)
                .await
                .map_err(|error| error.to_string())
        })
    }
}

#[derive(Debug, Clone, Copy)]
struct ResolvedMedia {
    kind: ContentMediaKind,
    post_uuid: Option<Uuid>,
}

/// Per-module signer for `cnt_` media; owns its key ring (KMS seam) and access check.
pub struct ContentMediaSigning {
    repo: Arc<dyn ContentMediaSigningRepository>,
    user_avatars: Arc<dyn UserAvatarMedia>,
    post_access: Arc<dyn ContentPostAccess>,
    account_sanction_status: Arc<dyn AccountSanctionStatus>,
    host: MediaSigningHost,
}

impl ContentMediaSigning {
    pub fn new(
        repo: Arc<dyn ContentMediaSigningRepository>,
        user_avatars: Arc<dyn UserAvatarMedia>,
        post_access: Arc<dyn ContentPostAccess>,
        account_sanction_status: Arc<dyn AccountSanctionStatus>,
        host: MediaSigningHost,
    ) -> Self {
        Self {
            repo,
            user_avatars,
            post_access,
            account_sanction_status,
            host,
        }
    }

    /// Avatars of blocked accounts are hidden everywhere (`MediaService::avatar` too).
    /// Missing owner row is treated as hidden (not signable/loadable).
    async fn blocked_avatars(
        &self,
        avatar_uuids: &[Uuid],
    ) -> Result<HashSet<Uuid>, MediaSignError> {
        if avatar_uuids.is_empty() {
            return Ok(HashSet::new());
        }
        let owners: HashMap<Uuid, Uuid> = self
            .user_avatars
            .owner_user_uuids(avatar_uuids)
            .await
            .map_err(MediaSignError::Internal)?
            .into_iter()
            .collect();
        let mut blocked: HashSet<Uuid> = avatar_uuids
            .iter()
            .copied()
            .filter(|avatar| !owners.contains_key(avatar))
            .collect();
        if !owners.is_empty() {
            let owner_ids: Vec<Uuid> = owners.values().copied().collect();
            let blocked_owners: HashSet<Uuid> = self
                .account_sanction_status
                .blocked_among(&owner_ids)
                .await
                .map_err(MediaSignError::Internal)?
                .into_iter()
                .collect();
            for (avatar, owner) in owners {
                if blocked_owners.contains(&owner) {
                    blocked.insert(avatar);
                }
            }
        }
        Ok(blocked)
    }

    /// Signs one media id after resolving kind and requester access.
    pub async fn sign(
        &self,
        requester: Option<Uuid>,
        request: &MediaSignRequest,
        now: i64,
    ) -> Result<MediaSignResponse, MediaSignError> {
        let media_id = request.media_id.as_str();
        let uuid = parse_content_media_id(media_id)?;
        let ttl = checked_ttl(request)?;

        let resolved = self
            .resolve(&[uuid])
            .await?
            .remove(&uuid)
            .ok_or(MediaSignError::NotFound)?;
        if resolved.kind == ContentMediaKind::UserAvatar
            && self.blocked_avatars(&[uuid]).await?.contains(&uuid)
        {
            return Err(MediaSignError::NotFound);
        }

        let access = self.post_access_for(&resolved, requester).await?;
        let uid = claim_uid(&resolved, request.scope, requester, access)?;
        let claims = build_claims(media_id, request.scope, now, ttl, &uid)?;
        self.finish(claims, now)
    }

    /// Batch sign for list/feed (`signed_urls.md` §4): positional, bounded queries.
    ///
    /// A failure of any item fails the whole batch: `MediaSignBatchResponse` has no
    /// per-item error slot, and a placeholder URL would be a silent access bug.
    pub async fn sign_batch(
        &self,
        requester: Option<Uuid>,
        requests: &[MediaSignRequest],
        now: i64,
    ) -> Result<MediaSignBatchResponse, MediaSignError> {
        if requests.is_empty() {
            return Ok(MediaSignBatchResponse { items: Vec::new() });
        }

        let mut prepared = Vec::with_capacity(requests.len());
        let mut unique = Vec::new();
        let mut seen = HashSet::new();
        for request in requests {
            let uuid = parse_content_media_id(&request.media_id)?;
            let ttl = checked_ttl(request)?;
            if seen.insert(uuid) {
                unique.push(uuid);
            }
            prepared.push((uuid, ttl));
        }

        let media = self.resolve(&unique).await?;
        let avatar_uuids: Vec<Uuid> = media
            .iter()
            .filter(|(_, resolved)| resolved.kind == ContentMediaKind::UserAvatar)
            .map(|(uuid, _)| *uuid)
            .collect();
        let blocked_avatars = self.blocked_avatars(&avatar_uuids);
        let post_uuids: Vec<Uuid> = unique
            .iter()
            .filter_map(|uuid| media.get(uuid))
            .filter(|media| media.kind.is_post())
            .filter_map(|media| media.post_uuid)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let access = async {
            self.post_access
                .resolve_many(&post_uuids, requester)
                .await
                .map_err(MediaSignError::Internal)
        };
        let (blocked_avatars, access) = tokio::join!(blocked_avatars, access);
        let blocked_avatars = blocked_avatars?;
        let access = access?;

        let mut items = Vec::with_capacity(requests.len());
        for (request, (uuid, ttl)) in requests.iter().zip(prepared) {
            let resolved = *media.get(&uuid).ok_or(MediaSignError::NotFound)?;
            if resolved.kind == ContentMediaKind::UserAvatar && blocked_avatars.contains(&uuid) {
                return Err(MediaSignError::NotFound);
            }
            let post_access = self.access_from_map(&resolved, &access);
            let uid = claim_uid(&resolved, request.scope, requester, post_access)?;
            let claims = build_claims(&request.media_id, request.scope, now, ttl, &uid)?;
            items.push(self.finish(claims, now)?);
        }
        Ok(MediaSignBatchResponse { items })
    }

    /// Verifies a signed URL and returns the bytes it addresses.
    ///
    /// This is a capability check only: the sign-time access decision is not
    /// repeated (the media origin has no requester and `uid` is informational).
    pub async fn load(
        &self,
        url: &MediaUrl,
        now: i64,
    ) -> Result<Option<MediaByte>, MediaSignError> {
        url.validate(now).map_err(|_| MediaSignError::Forbidden)?;
        if url.claims().owner_module() != MediaOwnerModule::Content {
            return Err(MediaSignError::Forbidden);
        }
        let canonical = url.claims().canonical_string();
        if !self
            .host
            .keys()
            .verify(url.kid(), &canonical, url.signature())
        {
            return Err(MediaSignError::Forbidden);
        }
        let uuid = parse_content_media_id(url.claims().media_id())?;
        let resolved = self
            .resolve(&[uuid])
            .await?
            .remove(&uuid)
            .ok_or(MediaSignError::NotFound)?;
        if resolved.kind == ContentMediaKind::UserAvatar {
            if self.blocked_avatars(&[uuid]).await?.contains(&uuid) {
                return Ok(None);
            }
            let blob = self
                .user_avatars
                .by_uuid(uuid)
                .await
                .map_err(MediaSignError::Internal)?;
            return Ok(blob.map(|blob| MediaByte {
                data: blob.data,
                content_type: blob.content_type,
            }));
        }
        self.repo
            .media_bytes(uuid, resolved.kind)
            .await
            .map_err(MediaSignError::Internal)
    }

    async fn resolve(
        &self,
        uuids: &[Uuid],
    ) -> Result<HashMap<Uuid, ResolvedMedia>, MediaSignError> {
        if uuids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows = self
            .repo
            .content_media_kinds(uuids)
            .await
            .map_err(MediaSignError::Internal)?;
        let user_avatars = self
            .user_avatars
            .existing_uuids(uuids)
            .await
            .map_err(MediaSignError::Internal)?;

        let mut found: HashMap<Uuid, Vec<ResolvedMedia>> = HashMap::new();
        for row in rows {
            let kind = ContentMediaKind::parse(&row.kind)
                .ok_or_else(|| MediaSignError::Internal("unknown content media kind".into()))?;
            found.entry(row.uuid).or_default().push(ResolvedMedia {
                kind,
                post_uuid: row.post_uuid,
            });
        }
        for uuid in user_avatars {
            found.entry(uuid).or_default().push(ResolvedMedia {
                kind: ContentMediaKind::UserAvatar,
                post_uuid: None,
            });
        }

        let mut resolved = HashMap::with_capacity(found.len());
        for (uuid, media) in found {
            let mut kinds = media.iter().map(|media| media.kind);
            let Some(first) = kinds.next() else {
                continue;
            };
            if kinds.any(|kind| kind != first) || media.len() > 1 {
                // Ambiguity is not resolved by precedence: no fallback kind exists.
                return Err(MediaSignError::NotFound);
            }
            resolved.insert(uuid, media[0]);
        }
        Ok(resolved)
    }

    async fn post_access_for(
        &self,
        media: &ResolvedMedia,
        requester: Option<Uuid>,
    ) -> Result<Option<PostMediaAccess>, MediaSignError> {
        if !media.kind.is_post() {
            return Ok(None);
        }
        let post_uuid = media.post_uuid.ok_or(MediaSignError::NotFound)?;
        let mut access = self
            .post_access
            .resolve_many(&[post_uuid], requester)
            .await
            .map_err(MediaSignError::Internal)?;
        Ok(access.remove(&post_uuid))
    }

    fn access_from_map(
        &self,
        media: &ResolvedMedia,
        access: &HashMap<Uuid, PostMediaAccess>,
    ) -> Option<PostMediaAccess> {
        media
            .post_uuid
            .and_then(|post_uuid| access.get(&post_uuid).copied())
    }

    fn finish(
        &self,
        claims: MediaUrlClaims,
        now: i64,
    ) -> Result<MediaSignResponse, MediaSignError> {
        let exp = claims.exp();
        let signature = self
            .host
            .keys()
            .sign(&claims.canonical_string())
            .map_err(|error| MediaSignError::Internal(error.to_string()))?;
        let url = MediaUrl::format(
            claims,
            &signature.kid,
            &signature.signature,
            self.host.media_origin(),
        )
        .map_err(|error| MediaSignError::Unavailable(format!("media url: {error}")))?;
        let response = MediaSignResponse {
            url,
            kid: signature.kid,
            owner_module: MediaOwnerModule::Content,
            exp,
        };
        validate_media_sign_response(&response, now)
            .map_err(|error| MediaSignError::Internal(error.to_string()))?;
        Ok(response)
    }
}

impl ContentMediaKind {
    /// Post media shares the post access policy; avatar kinds are public.
    fn is_post(self) -> bool {
        matches!(self, Self::PostImage | Self::PostVideo | Self::Poster)
    }
}

fn parse_content_media_id(media_id: &str) -> Result<Uuid, MediaSignError> {
    if media_id.starts_with(MediaOwnerModule::Messaging.media_id_prefix()) {
        // Cross-module sign request: the messaging owner is the only signer.
        return Err(MediaSignError::Forbidden);
    }
    let Some(raw) = media_id.strip_prefix(MediaOwnerModule::Content.media_id_prefix()) else {
        return Err(MediaSignError::NotFound);
    };
    let uuid = Uuid::parse_str(raw).map_err(|_| MediaSignError::NotFound)?;
    // One media id per media: non-canonical UUID spellings are not ids.
    if uuid.hyphenated().to_string() != raw {
        return Err(MediaSignError::NotFound);
    }
    Ok(uuid)
}

fn checked_ttl(request: &MediaSignRequest) -> Result<i64, MediaSignError> {
    let ttl = i64::from(request.ttl_seconds);
    if ttl <= 0 || ttl > request.scope.max_ttl_seconds() {
        return Err(MediaSignError::InvalidRequest(
            "ttlSeconds exceeds the scope cap",
        ));
    }
    Ok(ttl)
}

fn claim_uid(
    media: &ResolvedMedia,
    scope: MediaSignScope,
    requester: Option<Uuid>,
    access: Option<PostMediaAccess>,
) -> Result<String, MediaSignError> {
    match media.kind {
        ContentMediaKind::UserAvatar | ContentMediaKind::CommunityAvatar => match scope {
            MediaSignScope::Public => Ok(String::new()),
            // Public avatar signed as `user`: no access expansion, the requester is
            // the only owner metadata available for these kinds.
            MediaSignScope::User => requester
                .map(|requester| requester.to_string())
                .ok_or(MediaSignError::Forbidden),
        },
        _ => {
            let access = access.ok_or(MediaSignError::NotFound)?;
            if access.access == PostReadAccess::Denied {
                return Err(MediaSignError::Forbidden);
            }
            let author = access.author_user_uuid.ok_or(MediaSignError::NotFound)?;
            match (scope, access.access) {
                (MediaSignScope::Public, PostReadAccess::Public) => Ok(String::new()),
                // Public media signed as `user`: shorter TTL, access unchanged.
                (MediaSignScope::User, PostReadAccess::Public) => {
                    requester.ok_or(MediaSignError::Forbidden)?;
                    Ok(author.to_string())
                }
                (MediaSignScope::User, PostReadAccess::PrivateMember) => {
                    requester.ok_or(MediaSignError::Forbidden)?;
                    Ok(author.to_string())
                }
                // Private-member media cannot be widened to a public capability.
                (MediaSignScope::Public, PostReadAccess::PrivateMember) => {
                    Err(MediaSignError::Forbidden)
                }
                (_, PostReadAccess::Denied) => Err(MediaSignError::Forbidden),
            }
        }
    }
}

fn build_claims(
    media_id: &str,
    scope: MediaSignScope,
    now: i64,
    ttl: i64,
    uid: &str,
) -> Result<MediaUrlClaims, MediaSignError> {
    MediaUrlClaims::new(media_id.to_string(), scope, now.saturating_add(ttl), uid).map_err(
        |error| match error {
            MediaUrlError::MissingUid | MediaUrlError::UnexpectedUid => MediaSignError::Forbidden,
            MediaUrlError::UnknownOwner(_) => MediaSignError::NotFound,
            other => MediaSignError::Internal(other.to_string()),
        },
    )
}

#[cfg(test)]
mod tests;
