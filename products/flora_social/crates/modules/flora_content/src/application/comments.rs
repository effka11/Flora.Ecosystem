//! Комментарии к посту — паритет `GetComments` / `GetCommentReplies` / `CreateComment` / `DeleteComment`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use flora_auth_contracts::AccountDirectory;
use flora_notifications_contracts::{CreateUserNotificationCommand, UserNotificationDispatcher};
use flora_shared::flora_uuid::new_uuid;
use flora_users_contracts::{FeedAuthorProfiles, ProfileAccess, ProfileAccessField};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application::feed::FeedService;
use crate::application::post_access::PostAccessService;
use crate::application::posts::resolve_actor_presentation;
use crate::application::time::format_utc;
use crate::infrastructure::repo::{CommentRow, ContentRepo};

pub const MAX_COMMENT_CONTENT_LENGTH: usize = 1000;
/// Максимум ответов на один корень во вложенном списке комментариев.
pub const MAX_INCLUDED_REPLIES_PER_ROOT: i64 = 50;
/// Потолок страницы прямых ответов (`GET .../replies`).
pub const MAX_COMMENT_REPLIES_TAKE: i32 = 100;

pub struct CommentsService {
    repo: Arc<ContentRepo>,
    access: Arc<PostAccessService>,
    accounts: Arc<dyn AccountDirectory>,
    profiles: Arc<dyn FeedAuthorProfiles>,
    profile_access: Arc<dyn ProfileAccess>,
    feed: Arc<FeedService>,
    notifications: Arc<dyn UserNotificationDispatcher>,
}

impl CommentsService {
    pub fn new(
        repo: Arc<ContentRepo>,
        access: Arc<PostAccessService>,
        accounts: Arc<dyn AccountDirectory>,
        profiles: Arc<dyn FeedAuthorProfiles>,
        profile_access: Arc<dyn ProfileAccess>,
        feed: Arc<FeedService>,
        notifications: Arc<dyn UserNotificationDispatcher>,
    ) -> Self {
        Self {
            repo,
            access,
            accounts,
            profiles,
            profile_access,
            feed,
            notifications,
        }
    }

    pub async fn create(
        &self,
        author: Uuid,
        post_uuid: Uuid,
        content: &str,
        parent_comment_uuid: Option<Uuid>,
    ) -> Result<Result<Value, CreateCommentError>, String> {
        if !self.access.can_view(post_uuid, Some(author)).await? {
            return Ok(Err(CreateCommentError::PostNotFound));
        }
        let Some(post_author) = self
            .repo
            .post_author_uuid(post_uuid)
            .await
            .map_err(|e| e.to_string())?
        else {
            return Ok(Err(CreateCommentError::PostNotFound));
        };

        if !self
            .profile_access
            .can_access(Some(author), post_author, ProfileAccessField::Comments)
            .await?
        {
            return Ok(Err(CreateCommentError::CommentsForbidden));
        }

        let content = content.trim();
        if content.is_empty() {
            return Ok(Err(CreateCommentError::EmptyContent));
        }
        if content.chars().count() > MAX_COMMENT_CONTENT_LENGTH {
            return Ok(Err(CreateCommentError::TooLong));
        }

        let parent_comment_uuid = match parent_comment_uuid {
            None => None,
            Some(uuid) if uuid.is_nil() => return Ok(Err(CreateCommentError::InvalidParent)),
            Some(uuid) => {
                let Some(parent_parent) = self
                    .repo
                    .comment_parent_uuid(post_uuid, uuid)
                    .await
                    .map_err(|e| e.to_string())?
                else {
                    return Ok(Err(CreateCommentError::ParentNotFound));
                };
                if parent_parent.is_some() {
                    return Ok(Err(CreateCommentError::ParentNotRoot));
                }
                Some(uuid)
            }
        };

        let comment_uuid = new_uuid();
        let created_at = OffsetDateTime::now_utc();
        self.repo
            .insert_comment(
                comment_uuid,
                post_uuid,
                author,
                content,
                parent_comment_uuid,
                created_at,
            )
            .await
            .map_err(|e| e.to_string())?;

        self.feed.invalidate(author);
        self.try_notify_comment(
            author,
            post_uuid,
            post_author,
            comment_uuid,
            parent_comment_uuid,
        )
        .await;

        let username = self
            .accounts
            .usernames_by_uuids(&[author])
            .await?
            .into_iter()
            .next()
            .map(|(_, name)| name)
            .unwrap_or_default();
        let profile = self.profiles.by_uuids(&[author]).await?.into_iter().next();
        let author_account_blocked = profile
            .as_ref()
            .map(|profile| profile.account_blocked)
            .unwrap_or(false);
        let display = profile
            .map(|p| {
                if p.display_name.is_empty() {
                    username.clone()
                } else {
                    p.display_name
                }
            })
            .unwrap_or_else(|| username.clone());

        Ok(Ok(comment_json(
            comment_uuid,
            username,
            display,
            author_account_blocked,
            content,
            created_at,
            0,
            0,
            false,
            Vec::new(),
        )))
    }

    pub async fn delete(
        &self,
        author: Uuid,
        post_uuid: Uuid,
        comment_uuid: Uuid,
    ) -> Result<Result<(), DeleteCommentError>, String> {
        let Some(row) = self
            .repo
            .comment_for_delete(post_uuid, comment_uuid)
            .await
            .map_err(|e| e.to_string())?
        else {
            return Ok(Err(DeleteCommentError::NotFound));
        };
        if row.author_user_uuid != author {
            return Ok(Err(DeleteCommentError::Forbidden));
        }
        if !row.is_deleted {
            self.repo
                .soft_delete_comment(comment_uuid, OffsetDateTime::now_utc())
                .await
                .map_err(|e| e.to_string())?;
        }
        Ok(Ok(()))
    }

    pub async fn list_roots(
        &self,
        post_uuid: Uuid,
        viewer: Option<Uuid>,
        skip: i32,
        take: i32,
        include_replies: bool,
    ) -> Result<Result<Vec<Value>, CommentsError>, String> {
        if !self.access.can_view(post_uuid, viewer).await? {
            return Ok(Err(CommentsError::PostNotFound));
        }

        let take = i64::from(take.clamp(1, 100));
        let skip = i64::from(flora_shared::list_window::bounded_skip(skip));
        let roots = self
            .repo
            .comment_roots_page(post_uuid, skip, take)
            .await
            .map_err(|e| e.to_string())?;

        let list = self
            .map_nodes(post_uuid, &roots, include_replies, viewer)
            .await?;
        Ok(Ok(list))
    }

    pub async fn list_replies(
        &self,
        post_uuid: Uuid,
        comment_uuid: Uuid,
        viewer: Option<Uuid>,
        skip: i32,
        take: i32,
    ) -> Result<Result<Vec<Value>, CommentsError>, String> {
        if !self.access.can_view(post_uuid, viewer).await? {
            return Ok(Err(CommentsError::PostNotFound));
        }

        if !self
            .repo
            .comment_exists(post_uuid, comment_uuid)
            .await
            .map_err(|e| e.to_string())?
        {
            return Ok(Err(CommentsError::CommentNotFound));
        }

        let take = i64::from(take.clamp(1, MAX_COMMENT_REPLIES_TAKE));
        let skip = i64::from(flora_shared::list_window::bounded_skip(skip));
        let direct = self
            .repo
            .comment_replies_page(post_uuid, comment_uuid, skip, take)
            .await
            .map_err(|e| e.to_string())?;

        let list = self.map_nodes(post_uuid, &direct, false, viewer).await?;
        Ok(Ok(list))
    }

    pub async fn like(
        &self,
        user_uuid: Uuid,
        post_uuid: Uuid,
        comment_uuid: Uuid,
    ) -> Result<Result<Value, CommentsError>, String> {
        if !self.access.can_view(post_uuid, Some(user_uuid)).await? {
            return Ok(Err(CommentsError::PostNotFound));
        }
        if !self
            .repo
            .comment_exists(post_uuid, comment_uuid)
            .await
            .map_err(|e| e.to_string())?
        {
            return Ok(Err(CommentsError::CommentNotFound));
        }
        let already = self
            .repo
            .has_comment_liked(comment_uuid, user_uuid)
            .await
            .map_err(|e| e.to_string())?;
        if !already {
            self.repo
                .insert_comment_like(
                    post_uuid,
                    comment_uuid,
                    user_uuid,
                    OffsetDateTime::now_utc(),
                )
                .await
                .map_err(|e| e.to_string())?;
        }
        let count = self
            .repo
            .comment_like_count(comment_uuid)
            .await
            .map_err(|e| e.to_string())?;
        Ok(Ok(json!({
            "liked": true,
            "likesCount": count,
        })))
    }

    pub async fn unlike(
        &self,
        user_uuid: Uuid,
        post_uuid: Uuid,
        comment_uuid: Uuid,
    ) -> Result<Result<Value, CommentsError>, String> {
        if !self.access.can_view(post_uuid, Some(user_uuid)).await? {
            return Ok(Err(CommentsError::PostNotFound));
        }
        if !self
            .repo
            .comment_exists(post_uuid, comment_uuid)
            .await
            .map_err(|e| e.to_string())?
        {
            return Ok(Err(CommentsError::CommentNotFound));
        }
        let liked = self
            .repo
            .has_comment_liked(comment_uuid, user_uuid)
            .await
            .map_err(|e| e.to_string())?;
        if liked {
            self.repo
                .delete_comment_like(comment_uuid, user_uuid)
                .await
                .map_err(|e| e.to_string())?;
        }
        let count = self
            .repo
            .comment_like_count(comment_uuid)
            .await
            .map_err(|e| e.to_string())?;
        Ok(Ok(json!({
            "liked": false,
            "likesCount": count,
        })))
    }

    async fn map_nodes(
        &self,
        post_uuid: Uuid,
        nodes: &[CommentRow],
        include_replies: bool,
        viewer: Option<Uuid>,
    ) -> Result<Vec<Value>, String> {
        if nodes.is_empty() {
            return Ok(Vec::new());
        }
        let node_ids: Vec<Uuid> = nodes.iter().map(|c| c.comment_uuid).collect();
        let replies = if include_replies {
            self.repo
                .comment_replies_by_parents(post_uuid, &node_ids, MAX_INCLUDED_REPLIES_PER_ROOT)
                .await
                .map_err(|e| e.to_string())?
        } else {
            Vec::new()
        };
        // Счётчик всегда из полного агрегата, даже если вложенные ответы
        // усечены окном на каждый корень.
        let reply_counts: HashMap<Uuid, i64> = self
            .repo
            .comment_reply_counts(post_uuid, &node_ids)
            .await
            .map_err(|e| e.to_string())?;

        let mut author_set = HashSet::new();
        for c in nodes {
            author_set.insert(c.author_user_uuid);
        }
        for r in &replies {
            author_set.insert(r.author_user_uuid);
        }
        let author_ids: Vec<Uuid> = author_set.into_iter().collect();

        let usernames = self
            .accounts
            .usernames_by_uuids(&author_ids)
            .await?
            .into_iter()
            .collect::<HashMap<_, _>>();

        let profiles = self
            .profiles
            .by_uuids(&author_ids)
            .await?
            .into_iter()
            .map(|p| (p.user_uuid, p))
            .collect::<HashMap<_, _>>();

        let mut like_ids = node_ids;
        like_ids.extend(replies.iter().map(|r| r.comment_uuid));
        let like_counts = self
            .repo
            .comment_like_counts(&like_ids)
            .await
            .map_err(|e| e.to_string())?;
        let liked_by_viewer = match viewer {
            Some(user_uuid) => self
                .repo
                .comment_liked_by_viewer(user_uuid, &like_ids)
                .await
                .map_err(|e| e.to_string())?,
            None => HashSet::new(),
        };

        let mut replies_by_parent: HashMap<Uuid, Vec<&CommentRow>> = HashMap::new();
        for reply in &replies {
            if let Some(parent) = reply.parent_comment_uuid {
                replies_by_parent.entry(parent).or_default().push(reply);
            }
        }

        let map_comment = |c: &CommentRow, replies_count: usize, replies: Vec<Value>| -> Value {
            let username = usernames
                .get(&c.author_user_uuid)
                .cloned()
                .unwrap_or_default();
            let profile = profiles.get(&c.author_user_uuid);
            let display = profile
                .map(|pr| {
                    if pr.display_name.is_empty() {
                        username.clone()
                    } else {
                        pr.display_name.clone()
                    }
                })
                .unwrap_or_else(|| username.clone());
            let author_account_blocked = profile.map(|pr| pr.account_blocked).unwrap_or(false);

            comment_json(
                c.comment_uuid,
                username,
                display,
                author_account_blocked,
                &c.content,
                c.created_at,
                replies_count,
                like_counts.get(&c.comment_uuid).copied().unwrap_or(0),
                liked_by_viewer.contains(&c.comment_uuid),
                replies,
            )
        };

        let mut out = Vec::with_capacity(nodes.len());
        for c in nodes {
            let direct_replies = replies_by_parent
                .get(&c.comment_uuid)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let replies: Vec<Value> = if include_replies {
                direct_replies
                    .iter()
                    .map(|r| map_comment(r, 0, Vec::new()))
                    .collect()
            } else {
                Vec::new()
            };
            let replies_count =
                usize::try_from(reply_counts.get(&c.comment_uuid).copied().unwrap_or(0))
                    .unwrap_or(0);
            out.push(map_comment(c, replies_count, replies));
        }

        Ok(out)
    }

    /// Паритет `TryNotifyCommentAsync` — ошибки только в лог.
    async fn try_notify_comment(
        &self,
        actor_user_uuid: Uuid,
        post_uuid: Uuid,
        post_author: Uuid,
        comment_uuid: Uuid,
        parent_comment_uuid: Option<Uuid>,
    ) {
        if let Err(e) = self
            .notify_comment(
                actor_user_uuid,
                post_uuid,
                post_author,
                comment_uuid,
                parent_comment_uuid,
            )
            .await
        {
            tracing::warn!(
                error = %e,
                post = %post_uuid,
                "Не удалось создать уведомление о комментарии к посту"
            );
        }
    }

    async fn notify_comment(
        &self,
        actor_user_uuid: Uuid,
        post_uuid: Uuid,
        post_author: Uuid,
        comment_uuid: Uuid,
        parent_comment_uuid: Option<Uuid>,
    ) -> Result<(), String> {
        let (label, _) =
            resolve_actor_presentation(&*self.accounts, &*self.profiles, actor_user_uuid).await;

        let mut recipients = std::collections::HashSet::new();
        if post_author != actor_user_uuid {
            recipients.insert(post_author);
        }
        if let Some(parent_uuid) = parent_comment_uuid
            && let Some(parent_author) = self
                .repo
                .comment_author_uuid(parent_uuid)
                .await
                .map_err(|e| e.to_string())?
            && parent_author != actor_user_uuid
        {
            recipients.insert(parent_author);
        }

        let text = if parent_comment_uuid.is_some() {
            format!("{label} ответил(а) в обсуждении")
        } else {
            format!("{label} прокомментировал(а) ваш пост")
        };

        for recipient in recipients {
            self.notifications
                .dispatch(CreateUserNotificationCommand {
                    recipient_user_uuid: recipient,
                    actor_user_uuid: Some(actor_user_uuid),
                    notification_type: "reply".into(),
                    category: "social".into(),
                    text: text.clone(),
                    post_uuid: Some(post_uuid),
                    comment_uuid: Some(comment_uuid),
                    payload: None,
                })
                .await?;
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn comment_json(
    comment_uuid: Uuid,
    author_username: String,
    author_display_name: String,
    author_account_blocked: bool,
    content: &str,
    created_at: OffsetDateTime,
    replies_count: usize,
    likes_count: i64,
    liked: bool,
    replies: Vec<Value>,
) -> Value {
    json!({
        "commentUuid": comment_uuid,
        "authorUsername": author_username,
        "authorDisplayName": author_display_name,
        "authorAccountBlocked": author_account_blocked,
        "content": content,
        "createdAt": format_utc(created_at),
        "repliesCount": replies_count,
        "likesCount": likes_count,
        "liked": liked,
        "replies": replies,
    })
}

pub enum CommentsError {
    PostNotFound,
    CommentNotFound,
}

pub enum CreateCommentError {
    PostNotFound,
    CommentsForbidden,
    EmptyContent,
    TooLong,
    InvalidParent,
    ParentNotFound,
    ParentNotRoot,
}

pub enum DeleteCommentError {
    NotFound,
    Forbidden,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comment_wire_uses_frozen_author_account_blocked_key() {
        let value = comment_json(
            Uuid::from_u128(1),
            "blocked".to_string(),
            "Blocked".to_string(),
            true,
            "comment",
            OffsetDateTime::UNIX_EPOCH,
            0,
            0,
            false,
            Vec::new(),
        );

        assert_eq!(value.get("authorAccountBlocked"), Some(&Value::Bool(true)));
        assert!(value.get("accountBlocked").is_none());
        assert_eq!(value.get("likesCount"), Some(&json!(0)));
        assert_eq!(value.get("liked"), Some(&Value::Bool(false)));
    }
}
