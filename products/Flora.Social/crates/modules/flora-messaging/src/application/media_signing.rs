//! Media signing/access в `flora-messaging` (`documents/media/signed-urls.md` §1, §3, §4.1).
//!
//! `msg_<uuid>` resolves to image / voice / video inside this module's own tables
//! (peer and group assets). Every messaging asset is private: only `scope=user`
//! is signed, the requester must pass the same access rule the byte route uses,
//! and `uid` is the sender/uploader from metadata. Cross-module delegation is
//! rejected: `cnt_` ids never reach this signer.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use flora_shared::media_signing::{MediaByte, MediaSignError, MediaSigningHost};
use flora_users_contracts::BoxFuture;
use media_signing_contracts::url::{MediaUrl, MediaUrlError};
use media_signing_contracts::{
    MediaOwnerModule, MediaSignBatchResponse, MediaSignRequest, MediaSignResponse, MediaSignScope,
    MediaUrlClaims, validate_media_sign_response,
};
use uuid::Uuid;

use crate::infrastructure::{
    MessagingAssetKind, MessagingAssetRepo, MessagingAssetRow, active_group_ids, fetch_asset_kinds,
    participant_message_ids,
};

/// Storage seam of the module; `MessagingAssetRepo` implements it in production.
pub trait MessagingMediaSigningRepository: Send + Sync {
    fn asset_kinds(
        &self,
        asset_uuids: &[Uuid],
    ) -> BoxFuture<'_, Result<Vec<MessagingAssetRow>, String>>;

    fn participant_message_ids(
        &self,
        message_uuids: &[Uuid],
        user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Vec<Uuid>, String>>;

    fn active_group_ids(
        &self,
        conversation_uuids: &[Uuid],
        user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Vec<Uuid>, String>>;

    fn asset_bytes(
        &self,
        asset_uuid: Uuid,
        kind: MessagingAssetKind,
    ) -> BoxFuture<'_, Result<Option<Vec<u8>>, String>>;
}

impl MessagingMediaSigningRepository for MessagingAssetRepo {
    fn asset_kinds(
        &self,
        asset_uuids: &[Uuid],
    ) -> BoxFuture<'_, Result<Vec<MessagingAssetRow>, String>> {
        let pool = self.pool().clone();
        let asset_uuids = asset_uuids.to_vec();
        Box::pin(async move { fetch_asset_kinds(&pool, &asset_uuids).await })
    }

    fn participant_message_ids(
        &self,
        message_uuids: &[Uuid],
        user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
        let pool = self.pool().clone();
        let message_uuids = message_uuids.to_vec();
        Box::pin(async move { participant_message_ids(&pool, &message_uuids, user_uuid).await })
    }

    fn active_group_ids(
        &self,
        conversation_uuids: &[Uuid],
        user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
        let pool = self.pool().clone();
        let conversation_uuids = conversation_uuids.to_vec();
        Box::pin(async move { active_group_ids(&pool, &conversation_uuids, user_uuid).await })
    }

    fn asset_bytes(
        &self,
        asset_uuid: Uuid,
        kind: MessagingAssetKind,
    ) -> BoxFuture<'_, Result<Option<Vec<u8>>, String>> {
        Box::pin(async move { MessagingAssetRepo::asset_bytes(self, asset_uuid, kind).await })
    }
}

/// Per-module signer for `msg_` media; owns its key ring (KMS seam) and access check.
pub struct MessagingMediaSigning {
    repo: Arc<dyn MessagingMediaSigningRepository>,
    host: MediaSigningHost,
}

impl MessagingMediaSigning {
    pub fn new(repo: Arc<dyn MessagingMediaSigningRepository>, host: MediaSigningHost) -> Self {
        Self { repo, host }
    }

    /// Signs one message asset after resolving kind and requester access.
    pub async fn sign(
        &self,
        requester: Option<Uuid>,
        request: &MediaSignRequest,
        now: i64,
    ) -> Result<MediaSignResponse, MediaSignError> {
        let uuid = parse_messaging_media_id(&request.media_id)?;
        let ttl = checked_ttl(request)?;
        let media = self
            .resolve(&[uuid])
            .await?
            .remove(&uuid)
            .ok_or(MediaSignError::NotFound)?;
        let allowed = self
            .allowed(std::slice::from_ref(&media), requester)
            .await?;
        if !allowed.get(&uuid).copied().unwrap_or(false) {
            return Err(MediaSignError::Forbidden);
        }
        self.sign_one(&request.media_id, &media, now, ttl)
    }

    /// Batch sign for list/feed: positional, bounded queries, fail-closed.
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
            let uuid = parse_messaging_media_id(&request.media_id)?;
            let ttl = checked_ttl(request)?;
            if seen.insert(uuid) {
                unique.push(uuid);
            }
            prepared.push((uuid, ttl));
        }

        let media = self.resolve(&unique).await?;
        let rows: Vec<MessagingAssetRow> = unique
            .iter()
            .filter_map(|uuid| media.get(uuid).cloned())
            .collect();
        let allowed = self.allowed(&rows, requester).await?;

        let mut items = Vec::with_capacity(requests.len());
        for (request, (uuid, ttl)) in requests.iter().zip(prepared) {
            let media = media.get(&uuid).ok_or(MediaSignError::NotFound)?;
            if !allowed.get(&uuid).copied().unwrap_or(false) {
                return Err(MediaSignError::Forbidden);
            }
            items.push(self.sign_one(&request.media_id, media, now, ttl)?);
        }
        Ok(MediaSignBatchResponse { items })
    }

    /// Verifies a signed URL and returns the (still E2E-encrypted) bytes.
    ///
    /// `Content-Type` is always `application/octet-stream`: the server never
    /// decrypts chat assets, so the stored plaintext type is not authoritative.
    pub async fn load(
        &self,
        url: &MediaUrl,
        now: i64,
    ) -> Result<Option<MediaByte>, MediaSignError> {
        url.validate(now).map_err(|_| MediaSignError::Forbidden)?;
        if url.claims().owner_module() != MediaOwnerModule::Messaging {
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
        let uuid = parse_messaging_media_id(url.claims().media_id())?;
        let media = self
            .resolve(&[uuid])
            .await?
            .remove(&uuid)
            .ok_or(MediaSignError::NotFound)?;
        let kind = media
            .parsed_kind()
            .ok_or_else(|| MediaSignError::Internal("unknown messaging asset kind".into()))?;
        Ok(self
            .repo
            .asset_bytes(uuid, kind)
            .await
            .map_err(MediaSignError::Internal)?
            .map(|data| MediaByte {
                data,
                content_type: "application/octet-stream".to_string(),
            }))
    }

    fn sign_one(
        &self,
        media_id: &str,
        media: &MessagingAssetRow,
        now: i64,
        ttl: i64,
    ) -> Result<MediaSignResponse, MediaSignError> {
        let claims = MediaUrlClaims::new(
            media_id.to_string(),
            MediaSignScope::User,
            now.saturating_add(ttl),
            media.owner_user_uuid.to_string(),
        )
        .map_err(|error| match error {
            MediaUrlError::MissingUid | MediaUrlError::UnexpectedUid => MediaSignError::Forbidden,
            other => MediaSignError::Internal(other.to_string()),
        })?;
        self.finish(claims, now)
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
            owner_module: MediaOwnerModule::Messaging,
            exp,
        };
        validate_media_sign_response(&response, now)
            .map_err(|error| MediaSignError::Internal(error.to_string()))?;
        Ok(response)
    }

    async fn resolve(
        &self,
        uuids: &[Uuid],
    ) -> Result<HashMap<Uuid, MessagingAssetRow>, MediaSignError> {
        if uuids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows = self
            .repo
            .asset_kinds(uuids)
            .await
            .map_err(MediaSignError::Internal)?;
        let mut resolved: HashMap<Uuid, MessagingAssetRow> = HashMap::new();
        for row in rows {
            if row.parsed_kind().is_none() {
                return Err(MediaSignError::Internal(
                    "unknown messaging asset kind".into(),
                ));
            }
            if resolved.insert(row.uuid, row).is_some() {
                // The same id in two asset tables has no defined kind.
                return Err(MediaSignError::NotFound);
            }
        }
        Ok(resolved)
    }

    async fn allowed(
        &self,
        rows: &[MessagingAssetRow],
        requester: Option<Uuid>,
    ) -> Result<HashMap<Uuid, bool>, MediaSignError> {
        let mut allowed: HashMap<Uuid, bool> = HashMap::new();
        let Some(requester) = requester else {
            for row in rows {
                allowed.insert(row.uuid, false);
            }
            return Ok(allowed);
        };

        let message_uuids: Vec<Uuid> = rows
            .iter()
            .filter(|row| !row.parsed_kind().is_some_and(MessagingAssetKind::is_group))
            .filter_map(|row| row.message_uuid)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let conversation_uuids: Vec<Uuid> = rows
            .iter()
            .filter(|row| row.parsed_kind().is_some_and(MessagingAssetKind::is_group))
            .filter_map(|row| row.conversation_uuid)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();

        let participant_messages: HashSet<Uuid> = self
            .repo
            .participant_message_ids(&message_uuids, requester)
            .await
            .map_err(MediaSignError::Internal)?
            .into_iter()
            .collect();
        let active_groups: HashSet<Uuid> = self
            .repo
            .active_group_ids(&conversation_uuids, requester)
            .await
            .map_err(MediaSignError::Internal)?
            .into_iter()
            .collect();

        for row in rows {
            let kind = row
                .parsed_kind()
                .ok_or_else(|| MediaSignError::Internal("unknown messaging asset kind".into()))?;
            let is_participant = row
                .message_uuid
                .is_some_and(|message| participant_messages.contains(&message));
            let can_read = match kind {
                MessagingAssetKind::Image | MessagingAssetKind::Voice => {
                    row.owner_user_uuid == requester
                        || row.receiver_user_uuid == Some(requester)
                        || is_participant
                }
                // Parity with the video byte route: sender or a message participant.
                MessagingAssetKind::Video => row.owner_user_uuid == requester || is_participant,
                MessagingAssetKind::GroupImage | MessagingAssetKind::GroupVoice => {
                    row.owner_user_uuid == requester
                        || row
                            .conversation_uuid
                            .is_some_and(|group| active_groups.contains(&group))
                }
            };
            allowed.insert(row.uuid, can_read);
        }
        Ok(allowed)
    }
}

fn parse_messaging_media_id(media_id: &str) -> Result<Uuid, MediaSignError> {
    if media_id.starts_with(MediaOwnerModule::Content.media_id_prefix()) {
        // Cross-module sign request: content owns `cnt_`.
        return Err(MediaSignError::Forbidden);
    }
    let Some(raw) = media_id.strip_prefix(MediaOwnerModule::Messaging.media_id_prefix()) else {
        return Err(MediaSignError::NotFound);
    };
    let uuid = Uuid::parse_str(raw).map_err(|_| MediaSignError::NotFound)?;
    if uuid.hyphenated().to_string() != raw {
        return Err(MediaSignError::NotFound);
    }
    Ok(uuid)
}

fn checked_ttl(request: &MediaSignRequest) -> Result<i64, MediaSignError> {
    if request.scope != MediaSignScope::User {
        // Chat attachments are E2E-private; a public capability would widen access.
        return Err(MediaSignError::Forbidden);
    }
    let ttl = i64::from(request.ttl_seconds);
    if ttl <= 0 || ttl > request.scope.max_ttl_seconds() {
        return Err(MediaSignError::InvalidRequest(
            "ttlSeconds exceeds the scope cap",
        ));
    }
    Ok(ttl)
}

#[cfg(test)]
mod tests;
