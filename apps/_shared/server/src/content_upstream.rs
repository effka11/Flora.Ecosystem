#![forbid(unsafe_code)]
//! Shell → `flora-api` content write port (`web_upstream_trust.md` §1).
//!
//! The shell is the single browser edge: the no-JS composer posts to the shell,
//! which forwards the text to `POST /api/auth/posts` with the server-side access
//! token. Request/response types are the generated `flora-client-api-contracts`
//! copies — the shell cannot import `flora-content-contracts`, and a
//! hand-written mirror is forbidden (`next_architecture.md` §5).
//!
//! Only the post text travels upstream; cookies, CSRF and form tokens stay in
//! the shell. Bodies are capped and never logged.

use std::fmt;
use std::time::Duration;

use flora_client_api_contracts::{CreatePostRequest, CreatePostResponse};

use crate::epoch_check::BoxFuture;

/// Create-post path on `flora-api` (Bearer access token).
pub const CONTENT_CREATE_POST_PATH: &str = "/api/auth/posts";

/// Post reaction path prefix on `flora-api` (`{prefix}{post_uuid}/like` or `/repost`).
pub const CONTENT_POST_PATH_PREFIX: &str = "/api/auth/posts/";

/// Feed author-hide path prefix (`{prefix}{author_uuid}/hide` HTTP POST).
pub const CONTENT_FEED_AUTHOR_HIDE_PREFIX: &str = "/api/auth/feed/authors/";

/// Community dismiss path prefix (`{prefix}{community_id}/dismiss` HTTP POST).
pub const CONTENT_COMMUNITY_DISMISS_PREFIX: &str = "/api/auth/communities/";

/// Feed settings path (`GET`/`PATCH /api/auth/me/feed-settings`).
pub const CONTENT_FEED_SETTINGS_PATH: &str = "/api/auth/me/feed-settings";

/// Clear "not interested" marks (`DELETE /api/auth/me/feed/not-interested`).
pub const CONTENT_CLEAR_NOT_INTERESTED_PATH: &str = "/api/auth/me/feed/not-interested";

/// Hidden feed authors list (`GET /api/auth/me/feed/hidden-authors`).
pub const CONTENT_HIDDEN_AUTHORS_PATH: &str = "/api/auth/me/feed/hidden-authors";

/// Dismissed communities list (`GET /api/auth/me/feed/dismissed-communities`).
pub const CONTENT_DISMISSED_COMMUNITIES_PATH: &str = "/api/auth/me/feed/dismissed-communities";

/// Upstream request timeout.
pub const CONTENT_UPSTREAM_TIMEOUT_SECONDS: u64 = 5;

/// Maximum accepted create-post response body.
pub const CONTENT_UPSTREAM_MAX_BODY_BYTES: usize = 64 * 1024;

/// Outcome of one create-post attempt.
#[derive(Clone)]
pub enum CreatePostOutcome {
    /// The post was stored.
    Created(CreatePostResponse),
    /// The upstream rejected the text or the target community; the status is
    /// kept so the route can distinguish validation from a permission conflict.
    Rejected {
        /// Upstream HTTP status (400/403/409/422).
        status: u16,
    },
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

impl fmt::Debug for CreatePostOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Created(_) => formatter.write_str("Created(<redacted>)"),
            Self::Rejected { status } => formatter
                .debug_struct("Rejected")
                .field("status", status)
                .finish(),
            Self::Unauthenticated => formatter.write_str("Unauthenticated"),
            Self::Unavailable => formatter.write_str("Unavailable"),
        }
    }
}

/// Content transport failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ContentUpstreamError {
    /// The request could not be built (invalid base/path).
    #[error("content upstream url is invalid")]
    InvalidUrl,
    /// The HTTP client could not be built or the request failed.
    #[error("content upstream is unavailable")]
    Client,
}

/// Outcome of one post reaction mutation (like/repost).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostReactionOutcome {
    /// The reaction was applied or removed.
    Done,
    /// The post does not exist or is not visible to the viewer.
    NotFound,
    /// The upstream rejected the call (400/403/409/422).
    Rejected,
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

/// Outcome of one post video status read (`GET .../video/status`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VideoStatusOutcome {
    /// 200 with the closed upstream JSON body (`videoUuid`,`status`,...).
    Loaded(Vec<u8>),
    /// The post or its video is absent or not visible to the viewer.
    NotFound,
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy, broke the contract or the body exceeded the cap.
    Unavailable,
}

/// Outcome of one content JSON read or settings update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentJsonOutcome {
    /// 200 with the closed upstream JSON body.
    Loaded(Vec<u8>),
    /// The upstream rejected the payload (400/422).
    Rejected,
    /// The resource is absent or not visible to the viewer.
    NotFound,
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy, broke the contract or the body exceeded the cap.
    Unavailable,
}

/// Shell → `flora-api` content port.
pub trait ContentUpstream: Send + Sync {
    /// Creates one post with the given server-side access token.
    fn create_post<'a>(
        &'a self,
        access_token: &'a str,
        request: &'a CreatePostRequest,
    ) -> BoxFuture<'a, Result<CreatePostOutcome, ContentUpstreamError>>;

    /// Applies (`liked = true`) or removes a like on a post. Transports that
    /// do not override this fail closed as unavailable.
    fn set_like<'a>(
        &'a self,
        access_token: &'a str,
        post_uuid: &'a str,
        liked: bool,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        let _ = (access_token, post_uuid, liked);
        Box::pin(async { PostReactionOutcome::Unavailable })
    }

    /// Applies or removes a repost on a post.
    fn set_repost<'a>(
        &'a self,
        _access_token: &'a str,
        _post_uuid: &'a str,
        _reposted: bool,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        let _ = (_access_token, _post_uuid, _reposted);
        Box::pin(async { PostReactionOutcome::Unavailable })
    }

    /// Marks a post as "not interested" for the viewer (`POST .../not-interested`).
    fn mark_not_interested<'a>(
        &'a self,
        _access_token: &'a str,
        _post_uuid: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        let _ = (_access_token, _post_uuid);
        Box::pin(async { PostReactionOutcome::Unavailable })
    }

    /// Hides a post author from the viewer's recommendations (`POST .../hide`).
    fn hide_author<'a>(
        &'a self,
        _access_token: &'a str,
        _author_uuid: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        let _ = (_access_token, _author_uuid);
        Box::pin(async { PostReactionOutcome::Unavailable })
    }

    /// Dismisses a community from the viewer's recommendations (`POST .../dismiss`).
    fn dismiss_community<'a>(
        &'a self,
        _access_token: &'a str,
        _community_id: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        let _ = (_access_token, _community_id);
        Box::pin(async { PostReactionOutcome::Unavailable })
    }

    /// Join (`join = true`) or leave one community.
    fn set_community_join<'a>(
        &'a self,
        _access_token: &'a str,
        _community_id: &'a str,
        _join: bool,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        let _ = (_access_token, _community_id, _join);
        Box::pin(async { PostReactionOutcome::Unavailable })
    }

    /// Reads the transcoding status of a post video (`GET .../video/status`).
    fn post_video_status<'a>(
        &'a self,
        _access_token: &'a str,
        _post_uuid: &'a str,
    ) -> BoxFuture<'a, VideoStatusOutcome> {
        let _ = (_access_token, _post_uuid);
        Box::pin(async { VideoStatusOutcome::Unavailable })
    }

    /// Deletes one post owned by the viewer (`DELETE /api/auth/posts/{uuid}`).
    fn delete_post<'a>(
        &'a self,
        _access_token: &'a str,
        _post_uuid: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        let _ = (_access_token, _post_uuid);
        Box::pin(async { PostReactionOutcome::Unavailable })
    }

    /// Reads the root comment thread of one post (`GET .../comments`).
    fn list_post_comments<'a>(
        &'a self,
        _access_token: &'a str,
        _post_uuid: &'a str,
        _skip: u32,
        _take: u16,
        _include_replies: bool,
    ) -> BoxFuture<'a, ContentJsonOutcome> {
        let _ = (_access_token, _post_uuid, _skip, _take, _include_replies);
        Box::pin(async { ContentJsonOutcome::Unavailable })
    }

    /// Reads direct replies to one comment (`GET .../comments/{id}/replies`).
    fn list_comment_replies<'a>(
        &'a self,
        _access_token: &'a str,
        _post_uuid: &'a str,
        _comment_uuid: &'a str,
        _skip: u32,
        _take: u16,
    ) -> BoxFuture<'a, ContentJsonOutcome> {
        let _ = (_access_token, _post_uuid, _comment_uuid, _skip, _take);
        Box::pin(async { ContentJsonOutcome::Unavailable })
    }

    /// Creates one root comment or a reply (`POST .../comments`).
    fn create_comment<'a>(
        &'a self,
        _access_token: &'a str,
        _post_uuid: &'a str,
        _content: &'a str,
        _parent_comment_uuid: Option<&'a str>,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        let _ = (_access_token, _post_uuid, _content, _parent_comment_uuid);
        Box::pin(async { PostReactionOutcome::Unavailable })
    }

    /// Likes (`like = true`) or unlikes one comment.
    fn set_comment_like<'a>(
        &'a self,
        _access_token: &'a str,
        _post_uuid: &'a str,
        _comment_uuid: &'a str,
        _like: bool,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        let _ = (_access_token, _post_uuid, _comment_uuid, _like);
        Box::pin(async { PostReactionOutcome::Unavailable })
    }

    /// Deletes one comment owned by the viewer.
    fn delete_comment<'a>(
        &'a self,
        _access_token: &'a str,
        _post_uuid: &'a str,
        _comment_uuid: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        let _ = (_access_token, _post_uuid, _comment_uuid);
        Box::pin(async { PostReactionOutcome::Unavailable })
    }

    /// Reads the viewer's feed settings (`GET /api/auth/me/feed-settings`).
    fn read_feed_settings<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, ContentJsonOutcome> {
        Box::pin(async { ContentJsonOutcome::Unavailable })
    }

    /// Updates the viewer's feed settings (`PATCH /api/auth/me/feed-settings`).
    fn update_feed_settings<'a>(
        &'a self,
        _access_token: &'a str,
        _patch: &'a serde_json::Value,
    ) -> BoxFuture<'a, ContentJsonOutcome> {
        Box::pin(async { ContentJsonOutcome::Unavailable })
    }

    /// Clears every "not interested" mark (`DELETE /api/auth/me/feed/not-interested`).
    fn clear_not_interested<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        Box::pin(async { PostReactionOutcome::Unavailable })
    }

    /// Lists hidden feed authors (`GET /api/auth/me/feed/hidden-authors`).
    fn list_hidden_authors<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, ContentJsonOutcome> {
        Box::pin(async { ContentJsonOutcome::Unavailable })
    }

    /// Restores one hidden author (`DELETE /api/auth/feed/authors/{uuid}/hide`).
    fn unhide_author<'a>(
        &'a self,
        _access_token: &'a str,
        _author_uuid: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        let _ = _author_uuid;
        Box::pin(async { PostReactionOutcome::Unavailable })
    }

    /// Lists dismissed communities (`GET /api/auth/me/feed/dismissed-communities`).
    fn list_dismissed_communities<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, ContentJsonOutcome> {
        Box::pin(async { ContentJsonOutcome::Unavailable })
    }

    /// Restores one dismissed community (`DELETE /api/auth/communities/{id}/dismiss`).
    fn undismiss_community<'a>(
        &'a self,
        _access_token: &'a str,
        _community_id: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        let _ = _community_id;
        Box::pin(async { PostReactionOutcome::Unavailable })
    }
}

/// `reqwest` content transport.
#[derive(Debug, Clone)]
pub struct ReqwestContentUpstream {
    client: reqwest::Client,
    base: String,
    create_post_url: String,
    max_body_bytes: usize,
}

impl ReqwestContentUpstream {
    /// Builds the transport for one `flora-api` base.
    ///
    /// # Errors
    ///
    /// Returns [`ContentUpstreamError::InvalidUrl`] for a base/path the request
    /// builder rejects and [`ContentUpstreamError::Client`] when the HTTP client
    /// cannot be created.
    pub fn new(base: &str) -> Result<Self, ContentUpstreamError> {
        let create_post_url = flora_client_http::join_url(base, CONTENT_CREATE_POST_PATH)
            .map_err(|_| ContentUpstreamError::InvalidUrl)?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(CONTENT_UPSTREAM_TIMEOUT_SECONDS))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| ContentUpstreamError::Client)?;
        Ok(Self {
            client,
            base: base.to_string(),
            create_post_url,
            max_body_bytes: CONTENT_UPSTREAM_MAX_BODY_BYTES,
        })
    }

    /// Overrides the response body cap (tests).
    #[must_use]
    pub fn with_max_body_bytes(mut self, max_body_bytes: usize) -> Self {
        self.max_body_bytes = max_body_bytes.max(1);
        self
    }
}

impl ContentUpstream for ReqwestContentUpstream {
    fn create_post<'a>(
        &'a self,
        access_token: &'a str,
        request: &'a CreatePostRequest,
    ) -> BoxFuture<'a, Result<CreatePostOutcome, ContentUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.create_post_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .json(request)
                .send()
                .await
                .map_err(|_| ContentUpstreamError::Client)?;
            let status = response.status();
            let body = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(ContentUpstreamError::Client)?;
            Ok(classify_create_post(status.as_u16(), &body))
        })
    }

    fn set_like<'a>(
        &'a self,
        access_token: &'a str,
        post_uuid: &'a str,
        liked: bool,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        self.send_reaction(access_token, post_uuid, "like", liked)
    }

    fn set_repost<'a>(
        &'a self,
        access_token: &'a str,
        post_uuid: &'a str,
        reposted: bool,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        self.send_reaction(access_token, post_uuid, "repost", reposted)
    }

    fn mark_not_interested<'a>(
        &'a self,
        access_token: &'a str,
        post_uuid: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        self.send_control(
            access_token,
            CONTENT_POST_PATH_PREFIX,
            post_uuid,
            "not-interested",
        )
    }

    fn hide_author<'a>(
        &'a self,
        access_token: &'a str,
        author_uuid: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        self.send_control(
            access_token,
            CONTENT_FEED_AUTHOR_HIDE_PREFIX,
            author_uuid,
            "hide",
        )
    }

    fn dismiss_community<'a>(
        &'a self,
        access_token: &'a str,
        community_id: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        self.send_control(
            access_token,
            CONTENT_COMMUNITY_DISMISS_PREFIX,
            community_id,
            "dismiss",
        )
    }

    fn set_community_join<'a>(
        &'a self,
        access_token: &'a str,
        community_id: &'a str,
        join: bool,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        let method = if join {
            reqwest::Method::POST
        } else {
            reqwest::Method::DELETE
        };
        self.send_control_with(
            access_token,
            CONTENT_COMMUNITY_DISMISS_PREFIX,
            community_id,
            "join",
            method,
        )
    }

    fn post_video_status<'a>(
        &'a self,
        access_token: &'a str,
        post_uuid: &'a str,
    ) -> BoxFuture<'a, VideoStatusOutcome> {
        Box::pin(async move {
            if !crate::ids::valid_uuid(post_uuid) {
                return VideoStatusOutcome::NotFound;
            }
            let path = format!("{CONTENT_POST_PATH_PREFIX}{post_uuid}/video/status");
            let Ok(url) = flora_client_http::join_url(&self.base, &path) else {
                return VideoStatusOutcome::Unavailable;
            };
            let Ok(response) = self
                .client
                .get(&url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .send()
                .await
            else {
                return VideoStatusOutcome::Unavailable;
            };
            let status = response.status().as_u16();
            match status {
                200 => match read_capped(response, self.max_body_bytes).await {
                    Some(body) => VideoStatusOutcome::Loaded(body),
                    None => VideoStatusOutcome::Unavailable,
                },
                401 => VideoStatusOutcome::Unauthenticated,
                404 => VideoStatusOutcome::NotFound,
                _ => VideoStatusOutcome::Unavailable,
            }
        })
    }

    fn delete_post<'a>(
        &'a self,
        access_token: &'a str,
        post_uuid: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        Box::pin(async move {
            if !crate::ids::valid_uuid(post_uuid) {
                return PostReactionOutcome::NotFound;
            }
            let path = format!("{CONTENT_POST_PATH_PREFIX}{post_uuid}");
            let Ok(url) = flora_client_http::join_url(&self.base, &path) else {
                return PostReactionOutcome::Unavailable;
            };
            let Ok(response) = self
                .client
                .delete(&url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .send()
                .await
            else {
                return PostReactionOutcome::Unavailable;
            };
            let status = response.status().as_u16();
            if read_capped(response, self.max_body_bytes).await.is_none() {
                return PostReactionOutcome::Unavailable;
            }
            classify_reaction(status)
        })
    }

    fn list_post_comments<'a>(
        &'a self,
        access_token: &'a str,
        post_uuid: &'a str,
        skip: u32,
        take: u16,
        include_replies: bool,
    ) -> BoxFuture<'a, ContentJsonOutcome> {
        Box::pin(async move {
            if !crate::ids::valid_uuid(post_uuid) {
                return ContentJsonOutcome::NotFound;
            }
            let path = format!(
                "{CONTENT_POST_PATH_PREFIX}{post_uuid}/comments?skip={skip}&take={take}&includeReplies={}",
                if include_replies { "true" } else { "false" }
            );
            self.read_content_json(access_token, path).await
        })
    }

    fn list_comment_replies<'a>(
        &'a self,
        access_token: &'a str,
        post_uuid: &'a str,
        comment_uuid: &'a str,
        skip: u32,
        take: u16,
    ) -> BoxFuture<'a, ContentJsonOutcome> {
        Box::pin(async move {
            if !crate::ids::valid_uuid(post_uuid) || !crate::ids::valid_uuid(comment_uuid) {
                return ContentJsonOutcome::NotFound;
            }
            let path = format!(
                "{CONTENT_POST_PATH_PREFIX}{post_uuid}/comments/{comment_uuid}/replies?skip={skip}&take={take}"
            );
            self.read_content_json(access_token, path).await
        })
    }

    fn create_comment<'a>(
        &'a self,
        access_token: &'a str,
        post_uuid: &'a str,
        content: &'a str,
        parent_comment_uuid: Option<&'a str>,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        Box::pin(async move {
            if !crate::ids::valid_uuid(post_uuid) {
                return PostReactionOutcome::NotFound;
            }
            let mut body = serde_json::json!({ "content": content });
            if let Some(parent) = parent_comment_uuid {
                if !crate::ids::valid_uuid(parent) {
                    return PostReactionOutcome::NotFound;
                }
                body["parentCommentUuid"] = serde_json::Value::String(parent.to_string());
            }
            let path = format!("{CONTENT_POST_PATH_PREFIX}{post_uuid}/comments");
            self.send_comment_json(access_token, reqwest::Method::POST, path, body)
                .await
        })
    }

    fn set_comment_like<'a>(
        &'a self,
        access_token: &'a str,
        post_uuid: &'a str,
        comment_uuid: &'a str,
        like: bool,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        Box::pin(async move {
            if !crate::ids::valid_uuid(post_uuid) || !crate::ids::valid_uuid(comment_uuid) {
                return PostReactionOutcome::NotFound;
            }
            let path =
                format!("{CONTENT_POST_PATH_PREFIX}{post_uuid}/comments/{comment_uuid}/like");
            let method = if like {
                reqwest::Method::POST
            } else {
                reqwest::Method::DELETE
            };
            self.send_comment_json(access_token, method, path, serde_json::json!({}))
                .await
        })
    }

    fn delete_comment<'a>(
        &'a self,
        access_token: &'a str,
        post_uuid: &'a str,
        comment_uuid: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        Box::pin(async move {
            if !crate::ids::valid_uuid(post_uuid) || !crate::ids::valid_uuid(comment_uuid) {
                return PostReactionOutcome::NotFound;
            }
            let path = format!("{CONTENT_POST_PATH_PREFIX}{post_uuid}/comments/{comment_uuid}");
            self.send_comment_mutation(access_token, reqwest::Method::DELETE, path, None)
                .await
        })
    }

    fn read_feed_settings<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, ContentJsonOutcome> {
        self.read_content_json(access_token, CONTENT_FEED_SETTINGS_PATH.to_string())
    }

    fn update_feed_settings<'a>(
        &'a self,
        access_token: &'a str,
        patch: &'a serde_json::Value,
    ) -> BoxFuture<'a, ContentJsonOutcome> {
        Box::pin(async move {
            let Ok(url) = flora_client_http::join_url(&self.base, CONTENT_FEED_SETTINGS_PATH)
            else {
                return ContentJsonOutcome::Unavailable;
            };
            let Ok(response) = self
                .client
                .patch(&url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .json(patch)
                .send()
                .await
            else {
                return ContentJsonOutcome::Unavailable;
            };
            let status = response.status().as_u16();
            let body = read_capped(response, self.max_body_bytes).await;
            match (status, body) {
                (200, Some(body)) => ContentJsonOutcome::Loaded(body),
                (_, None) => ContentJsonOutcome::Unavailable,
                (400 | 422, _) => ContentJsonOutcome::Rejected,
                (401, _) => ContentJsonOutcome::Unauthenticated,
                (404, _) => ContentJsonOutcome::NotFound,
                _ => ContentJsonOutcome::Unavailable,
            }
        })
    }

    fn clear_not_interested<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        self.send_comment_mutation(
            access_token,
            reqwest::Method::DELETE,
            CONTENT_CLEAR_NOT_INTERESTED_PATH.to_string(),
            None,
        )
    }

    fn list_hidden_authors<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, ContentJsonOutcome> {
        self.read_content_json(access_token, CONTENT_HIDDEN_AUTHORS_PATH.to_string())
    }

    fn unhide_author<'a>(
        &'a self,
        access_token: &'a str,
        author_uuid: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        Box::pin(async move {
            if !crate::ids::valid_uuid(author_uuid) {
                return PostReactionOutcome::NotFound;
            }
            let path = format!("{CONTENT_FEED_AUTHOR_HIDE_PREFIX}{author_uuid}/hide");
            self.send_comment_mutation(access_token, reqwest::Method::DELETE, path, None)
                .await
        })
    }

    fn list_dismissed_communities<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, ContentJsonOutcome> {
        self.read_content_json(access_token, CONTENT_DISMISSED_COMMUNITIES_PATH.to_string())
    }

    fn undismiss_community<'a>(
        &'a self,
        access_token: &'a str,
        community_id: &'a str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        self.send_control_with(
            access_token,
            CONTENT_COMMUNITY_DISMISS_PREFIX,
            community_id,
            "dismiss",
            reqwest::Method::DELETE,
        )
    }
}

impl ReqwestContentUpstream {
    fn send_reaction<'a>(
        &'a self,
        access_token: &'a str,
        post_uuid: &'a str,
        action: &'static str,
        on: bool,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        Box::pin(async move {
            if !crate::ids::valid_uuid(post_uuid) {
                return PostReactionOutcome::NotFound;
            }
            let path = format!("{CONTENT_POST_PATH_PREFIX}{post_uuid}/{action}");
            let Ok(url) = flora_client_http::join_url(&self.base, &path) else {
                return PostReactionOutcome::Unavailable;
            };
            let method = if on {
                reqwest::Method::POST
            } else {
                reqwest::Method::DELETE
            };
            let Ok(response) = self
                .client
                .request(method, &url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .send()
                .await
            else {
                return PostReactionOutcome::Unavailable;
            };
            let status = response.status().as_u16();
            if read_capped(response, self.max_body_bytes).await.is_none() {
                return PostReactionOutcome::Unavailable;
            }
            classify_reaction(status)
        })
    }

    fn send_control<'a>(
        &'a self,
        access_token: &'a str,
        prefix: &'static str,
        uuid: &'a str,
        action: &'static str,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        self.send_control_with(access_token, prefix, uuid, action, reqwest::Method::POST)
    }

    fn send_control_with<'a>(
        &'a self,
        access_token: &'a str,
        prefix: &'static str,
        uuid: &'a str,
        action: &'static str,
        method: reqwest::Method,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        Box::pin(async move {
            if !crate::ids::valid_uuid(uuid) {
                return PostReactionOutcome::NotFound;
            }
            let path = format!("{prefix}{uuid}/{action}");
            let Ok(url) = flora_client_http::join_url(&self.base, &path) else {
                return PostReactionOutcome::Unavailable;
            };
            let Ok(response) = self
                .client
                .request(method, &url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .send()
                .await
            else {
                return PostReactionOutcome::Unavailable;
            };
            let status = response.status().as_u16();
            if read_capped(response, self.max_body_bytes).await.is_none() {
                return PostReactionOutcome::Unavailable;
            }
            classify_reaction(status)
        })
    }

    fn read_content_json<'a>(
        &'a self,
        access_token: &'a str,
        path: String,
    ) -> BoxFuture<'a, ContentJsonOutcome> {
        Box::pin(async move {
            let Ok(url) = flora_client_http::join_url(&self.base, &path) else {
                return ContentJsonOutcome::Unavailable;
            };
            let Ok(response) = self
                .client
                .get(&url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .send()
                .await
            else {
                return ContentJsonOutcome::Unavailable;
            };
            match response.status().as_u16() {
                200 => match read_capped(response, self.max_body_bytes).await {
                    Some(body) => ContentJsonOutcome::Loaded(body),
                    None => ContentJsonOutcome::Unavailable,
                },
                400 | 422 => ContentJsonOutcome::Rejected,
                401 => ContentJsonOutcome::Unauthenticated,
                404 => ContentJsonOutcome::NotFound,
                _ => ContentJsonOutcome::Unavailable,
            }
        })
    }

    fn send_comment_json<'a>(
        &'a self,
        access_token: &'a str,
        method: reqwest::Method,
        path: String,
        body: serde_json::Value,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        self.send_comment_mutation(access_token, method, path, Some(body))
    }

    fn send_comment_mutation<'a>(
        &'a self,
        access_token: &'a str,
        method: reqwest::Method,
        path: String,
        body: Option<serde_json::Value>,
    ) -> BoxFuture<'a, PostReactionOutcome> {
        Box::pin(async move {
            let Ok(url) = flora_client_http::join_url(&self.base, &path) else {
                return PostReactionOutcome::Unavailable;
            };
            let mut request = self
                .client
                .request(method, &url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token);
            if let Some(body) = body {
                request = request.json(&body);
            }
            let Ok(response) = request.send().await else {
                return PostReactionOutcome::Unavailable;
            };
            let status = response.status().as_u16();
            if read_capped(response, self.max_body_bytes).await.is_none() {
                return PostReactionOutcome::Unavailable;
            }
            classify_reaction(status)
        })
    }
}

fn classify_reaction(status: u16) -> PostReactionOutcome {
    match status {
        200 | 201 | 204 => PostReactionOutcome::Done,
        400 | 403 | 409 | 422 => PostReactionOutcome::Rejected,
        401 => PostReactionOutcome::Unauthenticated,
        404 => PostReactionOutcome::NotFound,
        _ => PostReactionOutcome::Unavailable,
    }
}

fn classify_create_post(status: u16, body: &[u8]) -> CreatePostOutcome {
    match status {
        200 | 201 => serde_json::from_slice::<CreatePostResponse>(body)
            .map_or(CreatePostOutcome::Unavailable, CreatePostOutcome::Created),
        400 | 403 | 409 | 422 => CreatePostOutcome::Rejected { status },
        401 => CreatePostOutcome::Unauthenticated,
        _ => CreatePostOutcome::Unavailable,
    }
}

async fn read_capped(mut response: reqwest::Response, max_body_bytes: usize) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len().saturating_add(chunk.len()) > max_body_bytes {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CREATED: &[u8] = br#"{"postUuid":"8e3f8f7c-3a0f-4c12-9d6f-3a8a4f2b1c9d","content":"hello","createdAt":"2026-11-23T10:00:00Z"}"#;

    #[test]
    fn a_created_post_must_match_the_closed_contract() {
        match classify_create_post(200, CREATED) {
            CreatePostOutcome::Created(response) => {
                assert_eq!(response.content.to_string(), "hello");
            }
            other => panic!("expected created, got {other:?}"),
        }
        assert!(matches!(
            classify_create_post(201, CREATED),
            CreatePostOutcome::Created(_)
        ));
        assert!(matches!(
            classify_create_post(200, br#"{"postUuid":"x"}"#),
            CreatePostOutcome::Unavailable
        ));
    }

    #[test]
    fn rejection_and_auth_failures_are_distinguished() {
        for status in [400, 403, 409, 422] {
            assert!(matches!(
                classify_create_post(status, b""),
                CreatePostOutcome::Rejected { status: observed } if observed == status
            ));
        }
        assert!(matches!(
            classify_create_post(401, b""),
            CreatePostOutcome::Unauthenticated
        ));
        for status in [302, 404, 429, 500, 503] {
            assert!(matches!(
                classify_create_post(status, b""),
                CreatePostOutcome::Unavailable
            ));
        }
    }

    #[test]
    fn debug_never_prints_post_text() {
        let outcome = classify_create_post(200, CREATED);
        let rendered = format!("{outcome:?}");
        assert!(!rendered.contains("hello"));
        assert!(rendered.contains("redacted"));
    }

    #[test]
    fn reaction_statuses_map_to_closed_outcomes() {
        for status in [200, 201, 204] {
            assert_eq!(classify_reaction(status), PostReactionOutcome::Done);
        }
        for status in [400, 403, 409, 422] {
            assert_eq!(classify_reaction(status), PostReactionOutcome::Rejected);
        }
        assert_eq!(classify_reaction(401), PostReactionOutcome::Unauthenticated);
        assert_eq!(classify_reaction(404), PostReactionOutcome::NotFound);
        for status in [302, 429, 500, 503] {
            assert_eq!(classify_reaction(status), PostReactionOutcome::Unavailable);
        }
    }
}
