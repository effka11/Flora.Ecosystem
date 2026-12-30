//! Доступ к посту — паритет `ResolvePostAccessAsync`.

use std::collections::{HashMap, HashSet};

use std::sync::Arc;

use flora_users_contracts::{AccountSanctionStatus, BoxFuture, ProfileAccess, ProfileAccessField};
use uuid::Uuid;

use crate::infrastructure::repo::ContentRepo;

type PostAccessTargets = Vec<(Uuid, Uuid, Option<Uuid>)>;

#[derive(Clone, Copy)]
struct PostAccessTarget {
    author_uuid: Uuid,
    community_id: Option<Uuid>,
}

trait PostAccessRepository: Send + Sync {
    fn post_author_and_community(
        &self,
        post_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Option<PostAccessTarget>, String>>;

    fn is_community_private(&self, community_id: Uuid) -> BoxFuture<'_, Result<bool, String>>;

    fn is_community_member(
        &self,
        community_id: Uuid,
        user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<bool, String>>;

    /// Batch equivalents for list/feed signing; one query per aspect, not per post.
    fn post_access_targets(
        &self,
        post_uuids: &[Uuid],
    ) -> BoxFuture<'_, Result<PostAccessTargets, String>>;

    fn community_privacy(
        &self,
        community_ids: &[Uuid],
    ) -> BoxFuture<'_, Result<Vec<(Uuid, bool)>, String>>;

    fn member_community_ids(
        &self,
        viewer_user_uuid: Uuid,
        community_ids: &[Uuid],
    ) -> BoxFuture<'_, Result<Vec<Uuid>, String>>;
}

impl PostAccessRepository for ContentRepo {
    fn post_author_and_community(
        &self,
        post_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Option<PostAccessTarget>, String>> {
        Box::pin(async move {
            ContentRepo::post_author_and_community(self, post_uuid)
                .await
                .map(|target| {
                    target.map(|(author_uuid, community_id)| PostAccessTarget {
                        author_uuid,
                        community_id,
                    })
                })
                .map_err(|e| e.to_string())
        })
    }

    fn is_community_private(&self, community_id: Uuid) -> BoxFuture<'_, Result<bool, String>> {
        Box::pin(async move {
            ContentRepo::is_community_private(self, community_id)
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn is_community_member(
        &self,
        community_id: Uuid,
        user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<bool, String>> {
        Box::pin(async move {
            ContentRepo::is_community_member(self, community_id, user_uuid)
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn post_access_targets(
        &self,
        post_uuids: &[Uuid],
    ) -> BoxFuture<'_, Result<PostAccessTargets, String>> {
        let post_uuids = post_uuids.to_vec();
        Box::pin(async move {
            ContentRepo::post_media_access_targets(self, &post_uuids)
                .await
                .map(|rows| {
                    rows.into_iter()
                        .map(|row| (row.post_uuid, row.author_user_uuid, row.community_id))
                        .collect()
                })
                .map_err(|e| e.to_string())
        })
    }

    fn community_privacy(
        &self,
        community_ids: &[Uuid],
    ) -> BoxFuture<'_, Result<Vec<(Uuid, bool)>, String>> {
        let community_ids = community_ids.to_vec();
        Box::pin(async move {
            ContentRepo::community_privacy(self, &community_ids)
                .await
                .map(|rows| {
                    rows.into_iter()
                        .map(|row| (row.community_id, row.is_private))
                        .collect()
                })
                .map_err(|e| e.to_string())
        })
    }

    fn member_community_ids(
        &self,
        viewer_user_uuid: Uuid,
        community_ids: &[Uuid],
    ) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
        let community_ids = community_ids.to_vec();
        Box::pin(async move {
            ContentRepo::member_community_ids(self, viewer_user_uuid, &community_ids)
                .await
                .map_err(|e| e.to_string())
        })
    }
}

pub struct PostAccessService {
    repo: Arc<dyn PostAccessRepository>,
    profile_access: Arc<dyn ProfileAccess>,
    account_sanction_status: Arc<dyn AccountSanctionStatus>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostReadAccess {
    Denied,
    Public,
    PrivateMember,
}

/// Access + media owner of one post, resolved in batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostMediaAccess {
    pub access: PostReadAccess,
    /// Post author; `None` when the post row is gone (access is denied).
    pub author_user_uuid: Option<Uuid>,
}

impl PostAccessService {
    pub fn new(
        repo: Arc<ContentRepo>,
        profile_access: Arc<dyn ProfileAccess>,
        account_sanction_status: Arc<dyn AccountSanctionStatus>,
    ) -> Self {
        let repo: Arc<dyn PostAccessRepository> = repo;
        Self {
            repo,
            profile_access,
            account_sanction_status,
        }
    }

    #[cfg(test)]
    fn with_repository(
        repo: Arc<dyn PostAccessRepository>,
        profile_access: Arc<dyn ProfileAccess>,
        account_sanction_status: Arc<dyn AccountSanctionStatus>,
    ) -> Self {
        Self {
            repo,
            profile_access,
            account_sanction_status,
        }
    }

    /// `viewer` — опциональный JWT sub (для приватных сообществ).
    pub async fn can_view(&self, post_uuid: Uuid, viewer: Option<Uuid>) -> Result<bool, String> {
        Ok(self.resolve(post_uuid, viewer).await? != PostReadAccess::Denied)
    }

    /// Возвращает не только разрешение, но и возможность безопасно кэшировать
    /// ответ в общем CDN. Медиа приватного сообщества нельзя помечать `public`.
    pub async fn resolve(
        &self,
        post_uuid: Uuid,
        viewer: Option<Uuid>,
    ) -> Result<PostReadAccess, String> {
        let Some(target) = self.repo.post_author_and_community(post_uuid).await? else {
            return Ok(PostReadAccess::Denied);
        };

        if self
            .account_sanction_status
            .is_blocked(target.author_uuid)
            .await?
        {
            return Ok(PostReadAccess::Denied);
        }

        if target.community_id.is_none() {
            let allowed = self
                .profile_access
                .can_access(viewer, target.author_uuid, ProfileAccessField::Posts)
                .await?;
            // ProfileAccess intentionally exposes only "can access", not the
            // underlying policy. Conservatively forbid shared caching even
            // when the current policy happens to be public.
            return Ok(if allowed {
                PostReadAccess::PrivateMember
            } else {
                PostReadAccess::Denied
            });
        }

        let cid = target.community_id.unwrap();

        let is_private = self.repo.is_community_private(cid).await?;

        if !is_private {
            return Ok(PostReadAccess::Public);
        }

        let Some(viewer) = viewer else {
            return Ok(PostReadAccess::Denied);
        };

        let is_member = self.repo.is_community_member(cid, viewer).await?;
        Ok(if is_member {
            PostReadAccess::PrivateMember
        } else {
            PostReadAccess::Denied
        })
    }

    /// Batch form of [`Self::resolve`] for list/feed media signing.
    ///
    /// Queries are bounded: one for targets, one for community privacy, one for
    /// memberships and one batch profile-access call, regardless of page size.
    /// Results without a live post row are [`PostReadAccess::Denied`].
    pub async fn resolve_many(
        &self,
        post_uuids: &[Uuid],
        viewer: Option<Uuid>,
    ) -> Result<HashMap<Uuid, PostMediaAccess>, String> {
        let mut unique = Vec::new();
        let mut seen = HashSet::new();
        for post_uuid in post_uuids {
            if seen.insert(*post_uuid) {
                unique.push(*post_uuid);
            }
        }
        if unique.is_empty() {
            return Ok(HashMap::new());
        }

        let targets: HashMap<Uuid, PostAccessTarget> = self
            .repo
            .post_access_targets(&unique)
            .await?
            .into_iter()
            .map(|(post_uuid, author_uuid, community_id)| {
                (
                    post_uuid,
                    PostAccessTarget {
                        author_uuid,
                        community_id,
                    },
                )
            })
            .collect();

        let authors: Vec<Uuid> = unique
            .iter()
            .filter_map(|post_uuid| targets.get(post_uuid).map(|target| target.author_uuid))
            .collect();
        let community_ids: Vec<Uuid> = unique
            .iter()
            .filter_map(|post_uuid| {
                targets
                    .get(post_uuid)
                    .and_then(|target| target.community_id)
            })
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let profile_owners: Vec<Uuid> = unique
            .iter()
            .filter_map(|post_uuid| targets.get(post_uuid))
            .filter(|target| target.community_id.is_none())
            .map(|target| target.author_uuid)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let (blocked, community_privacy, accessible_owners) = tokio::join!(
            async {
                self.account_sanction_status
                    .blocked_among(&authors)
                    .await
                    .map(|ids| ids.into_iter().collect::<HashSet<Uuid>>())
            },
            self.repo.community_privacy(&community_ids),
            async {
                if profile_owners.is_empty() {
                    Ok::<HashSet<Uuid>, String>(HashSet::new())
                } else {
                    self.profile_access
                        .accessible_owners(viewer, &profile_owners, ProfileAccessField::Posts)
                        .await
                        .map(|ids| ids.into_iter().collect())
                }
            },
        );
        let blocked = blocked?;
        let public_communities: HashSet<Uuid> = community_privacy?
            .into_iter()
            .filter(|(_, is_private)| !is_private)
            .map(|(community_id, _)| community_id)
            .collect();
        let accessible_owners = accessible_owners?;
        // A missing community row stays private, matching `is_community_private`.
        let private_communities: Vec<Uuid> = community_ids
            .iter()
            .copied()
            .filter(|community_id| !public_communities.contains(community_id))
            .collect();

        let memberships: HashSet<Uuid> = match viewer {
            Some(viewer) if !private_communities.is_empty() => self
                .repo
                .member_community_ids(viewer, &private_communities)
                .await?
                .into_iter()
                .collect(),
            _ => HashSet::new(),
        };

        let mut resolved = HashMap::with_capacity(unique.len());
        for post_uuid in unique {
            let Some(target) = targets.get(&post_uuid) else {
                resolved.insert(
                    post_uuid,
                    PostMediaAccess {
                        access: PostReadAccess::Denied,
                        author_user_uuid: None,
                    },
                );
                continue;
            };
            let access = if blocked.contains(&target.author_uuid) {
                PostReadAccess::Denied
            } else if let Some(community_id) = target.community_id {
                if !private_communities.contains(&community_id) {
                    PostReadAccess::Public
                } else if viewer.is_some() && memberships.contains(&community_id) {
                    PostReadAccess::PrivateMember
                } else {
                    PostReadAccess::Denied
                }
            } else if accessible_owners.contains(&target.author_uuid) {
                PostReadAccess::PrivateMember
            } else {
                PostReadAccess::Denied
            };
            resolved.insert(
                post_uuid,
                PostMediaAccess {
                    access,
                    author_user_uuid: Some(target.author_uuid),
                },
            );
        }
        Ok(resolved)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    struct StubRepo {
        target_post: Uuid,
        target: Option<PostAccessTarget>,
        community_private: bool,
        community_member: bool,
    }

    impl PostAccessRepository for StubRepo {
        fn post_author_and_community(
            &self,
            post_uuid: Uuid,
        ) -> BoxFuture<'_, Result<Option<PostAccessTarget>, String>> {
            let target = (post_uuid == self.target_post)
                .then_some(self.target)
                .flatten();
            Box::pin(async move { Ok(target) })
        }

        fn is_community_private(&self, _community_id: Uuid) -> BoxFuture<'_, Result<bool, String>> {
            Box::pin(async move { Ok(self.community_private) })
        }

        fn is_community_member(
            &self,
            _community_id: Uuid,
            _user_uuid: Uuid,
        ) -> BoxFuture<'_, Result<bool, String>> {
            Box::pin(async move { Ok(self.community_member) })
        }

        fn post_access_targets(
            &self,
            post_uuids: &[Uuid],
        ) -> BoxFuture<'_, Result<PostAccessTargets, String>> {
            let target = self.target;
            let target_post = self.target_post;
            let rows = post_uuids
                .iter()
                .filter(|post_uuid| **post_uuid == target_post)
                .filter_map(|post_uuid| {
                    target.map(|target| (*post_uuid, target.author_uuid, target.community_id))
                })
                .collect();
            Box::pin(async move { Ok(rows) })
        }

        fn community_privacy(
            &self,
            community_ids: &[Uuid],
        ) -> BoxFuture<'_, Result<Vec<(Uuid, bool)>, String>> {
            let is_private = self.community_private;
            let rows = community_ids.iter().map(|id| (*id, is_private)).collect();
            Box::pin(async move { Ok(rows) })
        }

        fn member_community_ids(
            &self,
            _viewer_user_uuid: Uuid,
            community_ids: &[Uuid],
        ) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
            let is_member = self.community_member;
            let ids = if is_member {
                community_ids.to_vec()
            } else {
                Vec::new()
            };
            Box::pin(async move { Ok(ids) })
        }
    }

    struct AllowProfiles;

    impl ProfileAccess for AllowProfiles {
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

    struct StubStatus {
        blocked: HashSet<Uuid>,
    }

    impl AccountSanctionStatus for StubStatus {
        fn is_blocked(&self, user_uuid: Uuid) -> BoxFuture<'_, Result<bool, String>> {
            Box::pin(async move { Ok(self.blocked.contains(&user_uuid)) })
        }

        fn blocked_among(&self, user_uuids: &[Uuid]) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
            let blocked = user_uuids
                .iter()
                .copied()
                .filter(|id| self.blocked.contains(id))
                .collect();
            Box::pin(async move { Ok(blocked) })
        }
    }

    fn service(author: Uuid, blocked: bool) -> PostAccessService {
        let community = Uuid::from_u128(20);
        PostAccessService::with_repository(
            Arc::new(StubRepo {
                target_post: Uuid::from_u128(1),
                target: Some(PostAccessTarget {
                    author_uuid: author,
                    community_id: Some(community),
                }),
                community_private: false,
                community_member: false,
            }),
            Arc::new(AllowProfiles),
            Arc::new(StubStatus {
                blocked: if blocked {
                    HashSet::from([author])
                } else {
                    HashSet::new()
                },
            }),
        )
    }

    #[tokio::test]
    async fn blocked_post_author_denies_like_comment_and_media_access() {
        let post = Uuid::from_u128(1);
        let viewer = Uuid::from_u128(2);
        let access = service(Uuid::from_u128(3), true);

        assert!(!access.can_view(post, Some(viewer)).await.unwrap());
        assert!(!access.can_view(post, Some(viewer)).await.unwrap());
        assert_eq!(
            access.resolve(post, Some(viewer)).await.unwrap(),
            PostReadAccess::Denied
        );
    }

    #[tokio::test]
    async fn unblocked_public_community_post_remains_public() {
        let access = service(Uuid::from_u128(3), false);

        assert_eq!(
            access.resolve(Uuid::from_u128(1), None).await.unwrap(),
            PostReadAccess::Public
        );
    }

    #[tokio::test]
    async fn resolve_many_matches_single_post_semantics() {
        let author = Uuid::from_u128(3);
        let post = Uuid::from_u128(1);
        let viewer = Uuid::from_u128(2);
        let access = service(author, false);

        let resolved = access
            .resolve_many(&[post, post, Uuid::from_u128(99)], None)
            .await
            .unwrap();
        assert_eq!(resolved.len(), 2);
        assert_eq!(resolved[&post].access, PostReadAccess::Public);
        assert_eq!(resolved[&post].author_user_uuid, Some(author));
        assert_eq!(
            resolved[&Uuid::from_u128(99)].access,
            PostReadAccess::Denied
        );
        assert_eq!(resolved[&Uuid::from_u128(99)].author_user_uuid, None);

        let blocked = service(author, true);
        assert_eq!(
            blocked.resolve_many(&[post], Some(viewer)).await.unwrap()[&post].access,
            PostReadAccess::Denied
        );
    }
}
