//! OnlineStatusAccess — паритет `ProfileAccessPolicy` для OnlineStatus.

use std::collections::HashMap;

use flora_users_contracts::{BoxFuture, OnlineStatusAccess};
use sqlx::PgPool;
use uuid::Uuid;

use crate::infrastructure::store::{ONLINE_HIDDEN, ONLINE_VISIBLE};

pub struct SqlOnlineStatusAccess {
    pool: PgPool,
}

impl SqlOnlineStatusAccess {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl OnlineStatusAccess for SqlOnlineStatusAccess {
    fn can_see_online(
        &self,
        viewer_user_uuid: Uuid,
        subject_user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<bool, String>> {
        Box::pin(async move {
            if viewer_user_uuid == subject_user_uuid {
                return Ok(true);
            }

            // Subject заблокировал viewer → скрыть.
            let blocked: bool = sqlx::query_scalar(
                r#"
                SELECT EXISTS(
                    SELECT 1 FROM flora_core.user_blocks
                    WHERE owner_user_uuid = $1 AND blocked_user_uuid = $2
                )
                "#,
            )
            .bind(subject_user_uuid)
            .bind(viewer_user_uuid)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
            if blocked {
                return Ok(false);
            }

            let row: Option<(i32, i32)> = sqlx::query_as(
                r#"
                SELECT online_friends, online_strangers
                FROM flora_core.user_privacy_settings
                WHERE user_uuid = $1
                "#,
            )
            .bind(subject_user_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| e.to_string())?;

            let (online_friends, online_strangers) = row.unwrap_or((ONLINE_VISIBLE, ONLINE_HIDDEN));

            let is_friend: bool = sqlx::query_scalar(
                r#"
                SELECT EXISTS(
                    SELECT 1 FROM flora_core.user_followers
                    WHERE follower_user_uuid = $1 AND following_user_uuid = $2
                )
                AND EXISTS(
                    SELECT 1 FROM flora_core.user_followers
                    WHERE follower_user_uuid = $2 AND following_user_uuid = $1
                )
                "#,
            )
            .bind(viewer_user_uuid)
            .bind(subject_user_uuid)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| e.to_string())?;

            Ok(if is_friend {
                online_friends == ONLINE_VISIBLE
            } else {
                online_strangers == ONLINE_VISIBLE
            })
        })
    }

    fn can_see_online_many(
        &self,
        viewer_user_uuid: Uuid,
        subject_user_uuids: &[Uuid],
    ) -> BoxFuture<'_, Result<HashMap<Uuid, bool>, String>> {
        let subjects = subject_user_uuids.to_vec();
        Box::pin(async move {
            let mut out = HashMap::with_capacity(subjects.len());
            let mut foreign = Vec::with_capacity(subjects.len());
            for subject in &subjects {
                if *subject == viewer_user_uuid {
                    out.insert(*subject, true);
                } else if !subject.is_nil() {
                    foreign.push(*subject);
                }
            }
            if foreign.is_empty() {
                return Ok(out);
            }

            let rows: Vec<(Uuid, bool, i32, i32, bool)> = sqlx::query_as(
                r#"
                SELECT subjects.subject_uuid,
                       EXISTS(
                           SELECT 1 FROM flora_core.user_blocks blocks
                           WHERE blocks.owner_user_uuid = subjects.subject_uuid
                             AND blocks.blocked_user_uuid = $1
                       ) AS blocked_viewer,
                       COALESCE(privacy.online_friends, $3) AS online_friends,
                       COALESCE(privacy.online_strangers, $4) AS online_strangers,
                       EXISTS(
                           SELECT 1 FROM flora_core.user_followers forward_edge
                           WHERE forward_edge.follower_user_uuid = $1
                             AND forward_edge.following_user_uuid = subjects.subject_uuid
                       ) AND EXISTS(
                           SELECT 1 FROM flora_core.user_followers reverse_edge
                           WHERE reverse_edge.follower_user_uuid = subjects.subject_uuid
                             AND reverse_edge.following_user_uuid = $1
                       ) AS is_friend
                FROM UNNEST($2::uuid[]) AS subjects(subject_uuid)
                LEFT JOIN flora_core.user_privacy_settings privacy
                  ON privacy.user_uuid = subjects.subject_uuid
                "#,
            )
            .bind(viewer_user_uuid)
            .bind(&foreign)
            .bind(ONLINE_VISIBLE)
            .bind(ONLINE_HIDDEN)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| e.to_string())?;

            for (subject, blocked_viewer, online_friends, online_strangers, is_friend) in rows {
                let visible = if blocked_viewer {
                    false
                } else if is_friend {
                    online_friends == ONLINE_VISIBLE
                } else {
                    online_strangers == ONLINE_VISIBLE
                };
                out.insert(subject, visible);
            }
            Ok(out)
        })
    }

    fn can_see_online_for_viewers(
        &self,
        subject_user_uuid: Uuid,
        viewer_user_uuids: &[Uuid],
    ) -> BoxFuture<'_, Result<HashMap<Uuid, bool>, String>> {
        let viewers = viewer_user_uuids.to_vec();
        Box::pin(async move {
            let mut out = HashMap::with_capacity(viewers.len());
            let mut foreign = Vec::with_capacity(viewers.len());
            for viewer in &viewers {
                if *viewer == subject_user_uuid {
                    out.insert(*viewer, true);
                } else {
                    foreign.push(*viewer);
                }
            }
            if foreign.is_empty() {
                return Ok(out);
            }

            let rows: Vec<(Uuid, bool, i32, i32, bool)> = sqlx::query_as(
                r#"
                SELECT viewers.viewer_uuid,
                       EXISTS(
                           SELECT 1 FROM flora_core.user_blocks blocks
                           WHERE blocks.owner_user_uuid = $1
                             AND blocks.blocked_user_uuid = viewers.viewer_uuid
                       ) AS blocked_viewer,
                       COALESCE(privacy.online_friends, $3) AS online_friends,
                       COALESCE(privacy.online_strangers, $4) AS online_strangers,
                       EXISTS(
                           SELECT 1 FROM flora_core.user_followers forward_edge
                           WHERE forward_edge.follower_user_uuid = viewers.viewer_uuid
                             AND forward_edge.following_user_uuid = $1
                       ) AND EXISTS(
                           SELECT 1 FROM flora_core.user_followers reverse_edge
                           WHERE reverse_edge.follower_user_uuid = $1
                             AND reverse_edge.following_user_uuid = viewers.viewer_uuid
                       ) AS is_friend
                FROM UNNEST($2::uuid[]) AS viewers(viewer_uuid)
                LEFT JOIN flora_core.user_privacy_settings privacy
                  ON privacy.user_uuid = $1
                "#,
            )
            .bind(subject_user_uuid)
            .bind(&foreign)
            .bind(ONLINE_VISIBLE)
            .bind(ONLINE_HIDDEN)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| e.to_string())?;

            for (viewer, blocked_viewer, online_friends, online_strangers, is_friend) in rows {
                let visible = if blocked_viewer {
                    false
                } else if is_friend {
                    online_friends == ONLINE_VISIBLE
                } else {
                    online_strangers == ONLINE_VISIBLE
                };
                out.insert(viewer, visible);
            }
            Ok(out)
        })
    }
}
