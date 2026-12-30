#![forbid(unsafe_code)]
//! Shell → `flora-api` public profile and profile-post reads.
//!
//! `GET /api/auth/profile/{username}` and
//! `GET /api/auth/profile/{username}/posts` are public routes with optional
//! Bearer authentication: a signed-in browser's token personalizes
//! `isFollowingByMe`, `canMessageByMe`, presence and post engagement, while an
//! anonymous browser or a rejected token still reads the public profile.
//!
//! The closed profile DTOs have no generated client copy yet, so their shapes
//! live here next to the transport that owns their status classification and
//! strict deserialization. Profile posts are a strict wall shape: they carry the
//! author from the profile header, so unlike the generated `FeedPostDto` they
//! have no author/community columns. Bodies are capped and never logged. Reads
//! are fail-closed: an unknown username is [`ProfileOutcome::NotFound`] (a
//! `404`), a rejected optional token is [`ProfileOutcome::Unauthenticated`], and
//! any transport, status or contract fault is [`ProfileOutcome::Unavailable`].

use std::fmt;
use std::time::Duration;

use flora_client_api_contracts::PostVideoDto;

use crate::epoch_check::BoxFuture;

/// Profile path prefix on `flora-api` (public, optional Bearer); the validated
/// username is appended verbatim.
pub const PROFILE_PATH_PREFIX: &str = "/api/auth/profile/";

/// Upstream request timeout.
pub const PROFILE_UPSTREAM_TIMEOUT_SECONDS: u64 = 5;

/// Maximum accepted profile response body (a profile and a page of feed posts;
/// 256 KiB matches the other shell read ports).
pub const PROFILE_UPSTREAM_MAX_BODY_BYTES: usize = 256 * 1024;

/// Default number of profile posts requested per wall read (the source page
/// loads the first wall page).
pub const PROFILE_POSTS_TAKE_DEFAULT: u16 = 20;

/// Lowest `take` the upstream honours; smaller values are clamped.
const PROFILE_POSTS_TAKE_MIN: u16 = 1;
/// Highest `take` the upstream honours; larger values are clamped.
const PROFILE_POSTS_TAKE_MAX: u16 = 50;

/// `GET /api/auth/profile/{username}` response body.
#[derive(Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublicProfileDto {
    /// Account id (UUID).
    pub user_uuid: String,
    /// Canonical username without `@`.
    pub username: String,
    /// Display name, already resolved to the username when empty.
    pub display_name: String,
    /// Profile status line; empty when unset.
    pub status: String,
    /// Avatar media id; null when absent or blocked.
    #[serde(deserialize_with = "::std::option::Option::deserialize")]
    pub avatar_uuid: Option<String>,
    /// Follower counter.
    pub followers_count: u64,
    /// Following counter (people plus communities).
    pub following_count: u64,
    /// Whether the authenticated viewer follows this profile.
    pub is_following_by_me: bool,
    /// Whether the authenticated viewer may open a chat with this profile.
    pub can_message_by_me: bool,
    /// Presence snapshot for the viewer.
    pub is_online: bool,
    /// Last-seen timestamp; null when hidden or never seen.
    #[serde(deserialize_with = "::std::option::Option::deserialize")]
    pub last_seen_at: Option<String>,
    /// Whether the account carries an active sanction.
    pub account_blocked: bool,
}

impl fmt::Debug for PublicProfileDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PublicProfileDto(<redacted>)")
    }
}

/// One item of `GET /api/auth/profile/{username}/posts`.
///
/// The wall response repeats no author or community columns: the page takes the
/// author from the profile header and keeps only post-owned content, media,
/// counters and viewer flags.
#[derive(Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfilePostDto {
    /// Post uuid.
    pub post_uuid: String,
    /// Post body as stored by flora-content.
    pub content: String,
    /// Post creation time, ISO 8601 UTC.
    pub created_at: String,
    /// Owned image uuids in display order; empty when the post has no images.
    pub image_uuids: Vec<String>,
    /// Attached video; null when the post has no video.
    #[serde(deserialize_with = "::std::option::Option::deserialize")]
    pub video: Option<PostVideoDto>,
    /// Visible comments on the post.
    pub comments_count: u64,
    /// Likes on the post.
    pub likes_count: u64,
    /// Reposts of the post.
    pub reposts_count: u64,
    /// Views of the post.
    pub views_count: u64,
    /// Whether the viewer liked the post.
    pub liked: bool,
    /// Whether the viewer reposted the post.
    pub reposted: bool,
    /// Whether the viewer has commented on the post.
    pub has_commented: bool,
}

impl fmt::Debug for ProfilePostDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ProfilePostDto(<redacted>)")
    }
}

/// Outcome of one profile or profile-post read.
///
/// `T` is the closed payload: [`PublicProfileDto`] for the profile header and
/// `Vec<ProfilePostDto>` for one wall page.
pub enum ProfileOutcome<T = PublicProfileDto> {
    /// The read was parsed into its closed payload.
    Loaded(T),
    /// The username is absent (404).
    NotFound,
    /// The optional access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

/// Safe `Debug` projection of one parsed payload; never includes names.
trait OutcomeSummary {
    fn summary(&self) -> String;
}

impl OutcomeSummary for PublicProfileDto {
    fn summary(&self) -> String {
        String::from("profile")
    }
}

impl OutcomeSummary for Vec<ProfilePostDto> {
    fn summary(&self) -> String {
        format!("posts: {}", self.len())
    }
}

impl<T: OutcomeSummary> fmt::Debug for ProfileOutcome<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loaded(payload) => write!(formatter, "Loaded {{ {} }}", payload.summary()),
            Self::NotFound => formatter.write_str("NotFound"),
            Self::Unauthenticated => formatter.write_str("Unauthenticated"),
            Self::Unavailable => formatter.write_str("Unavailable"),
        }
    }
}

/// Profile transport failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ProfileUpstreamError {
    /// The request could not be built (invalid base/path).
    #[error("profile upstream url is invalid")]
    InvalidUrl,
    /// The HTTP client could not be built or the request failed.
    #[error("profile upstream is unavailable")]
    Client,
}

/// Shell → `flora-api` profile read port.
pub trait ProfileUpstream: Send + Sync {
    /// Reads the public profile header; `access_token` is optional.
    fn profile<'a>(
        &'a self,
        username: &'a str,
        access_token: Option<&'a str>,
    ) -> BoxFuture<'a, Result<ProfileOutcome<PublicProfileDto>, ProfileUpstreamError>>;

    /// Reads one wall page of profile posts; `access_token` is optional.
    fn posts<'a>(
        &'a self,
        username: &'a str,
        skip: u32,
        take: u16,
        access_token: Option<&'a str>,
    ) -> BoxFuture<'a, Result<ProfileOutcome<Vec<ProfilePostDto>>, ProfileUpstreamError>>;
}

/// `reqwest` profile transport.
#[derive(Debug, Clone)]
pub struct ReqwestProfileUpstream {
    client: reqwest::Client,
    url_prefix: String,
    max_body_bytes: usize,
}

impl ReqwestProfileUpstream {
    /// Builds the transport for one `flora-api` base.
    ///
    /// # Errors
    ///
    /// Returns [`ProfileUpstreamError::InvalidUrl`] for a base/path the request
    /// builder rejects and [`ProfileUpstreamError::Client`] when the HTTP client
    /// cannot be created.
    pub fn new(base: &str) -> Result<Self, ProfileUpstreamError> {
        let url_prefix = flora_client_http::join_url(base, PROFILE_PATH_PREFIX)
            .map_err(|_| ProfileUpstreamError::InvalidUrl)?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(PROFILE_UPSTREAM_TIMEOUT_SECONDS))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| ProfileUpstreamError::Client)?;
        Ok(Self {
            client,
            url_prefix,
            max_body_bytes: PROFILE_UPSTREAM_MAX_BODY_BYTES,
        })
    }

    /// Overrides the response body cap (tests).
    #[must_use]
    pub fn with_max_body_bytes(mut self, max_body_bytes: usize) -> Self {
        self.max_body_bytes = max_body_bytes.max(1);
        self
    }
}

impl ProfileUpstream for ReqwestProfileUpstream {
    fn profile<'a>(
        &'a self,
        username: &'a str,
        access_token: Option<&'a str>,
    ) -> BoxFuture<'a, Result<ProfileOutcome<PublicProfileDto>, ProfileUpstreamError>> {
        Box::pin(async move {
            // No percent-encoder exists in this crate: only the upstream's own
            // username alphabet reaches the path, and anything else is a miss
            // without a request.
            if !is_username(username) {
                return Ok(ProfileOutcome::NotFound);
            }
            let url = format!("{}{username}", self.url_prefix);
            let Some((status, body)) =
                read_json(&self.client, &url, access_token, self.max_body_bytes).await
            else {
                return Ok(ProfileOutcome::Unavailable);
            };
            Ok(classify_profile(status, &body))
        })
    }

    fn posts<'a>(
        &'a self,
        username: &'a str,
        skip: u32,
        take: u16,
        access_token: Option<&'a str>,
    ) -> BoxFuture<'a, Result<ProfileOutcome<Vec<ProfilePostDto>>, ProfileUpstreamError>> {
        Box::pin(async move {
            if !is_username(username) {
                return Ok(ProfileOutcome::NotFound);
            }
            let Ok(mut url) = reqwest::Url::parse(&format!("{}{username}/posts", self.url_prefix))
            else {
                return Err(ProfileUpstreamError::InvalidUrl);
            };
            let take = take.clamp(PROFILE_POSTS_TAKE_MIN, PROFILE_POSTS_TAKE_MAX);
            url.query_pairs_mut()
                .append_pair("skip", &skip.to_string())
                .append_pair("take", &take.to_string());
            let Some((status, body)) = read_json(
                &self.client,
                url.as_str(),
                access_token,
                self.max_body_bytes,
            )
            .await
            else {
                return Ok(ProfileOutcome::Unavailable);
            };
            Ok(classify_posts(status, &body))
        })
    }
}

/// The upstream username alphabet: non-empty ASCII lowercase alphanumerics and
/// `_`, at most 50 bytes (the upstream canonical username bound).
fn is_username(username: &str) -> bool {
    !username.is_empty()
        && username.len() <= 50
        && username
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn classify_profile(status: u16, body: &[u8]) -> ProfileOutcome<PublicProfileDto> {
    match status {
        200 => serde_json::from_slice::<PublicProfileDto>(body)
            .map_or(ProfileOutcome::Unavailable, ProfileOutcome::Loaded),
        401 | 403 => ProfileOutcome::Unauthenticated,
        404 => ProfileOutcome::NotFound,
        _ => ProfileOutcome::Unavailable,
    }
}

fn classify_posts(status: u16, body: &[u8]) -> ProfileOutcome<Vec<ProfilePostDto>> {
    match status {
        200 => serde_json::from_slice::<Vec<ProfilePostDto>>(body)
            .map_or(ProfileOutcome::Unavailable, ProfileOutcome::Loaded),
        401 | 403 => ProfileOutcome::Unauthenticated,
        404 => ProfileOutcome::NotFound,
        _ => ProfileOutcome::Unavailable,
    }
}

/// Sends one public GET with an optional Bearer token and reads its capped
/// body; `None` covers transport and cap faults, so callers cannot classify a
/// partial body.
async fn read_json(
    client: &reqwest::Client,
    url: &str,
    access_token: Option<&str>,
    max_body_bytes: usize,
) -> Option<(u16, Vec<u8>)> {
    let mut request = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::CACHE_CONTROL, "no-cache");
    if let Some(token) = access_token.filter(|token| !token.is_empty()) {
        request = request.bearer_auth(token);
    }
    let response = request.send().await.ok()?;
    let status = response.status().as_u16();
    let body = read_capped(response, max_body_bytes).await?;
    Some((status, body))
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
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::http::{HeaderMap, StatusCode, Uri};
    use axum::routing::get;

    use super::*;

    const PROFILE: &[u8] = br#"{
      "userUuid": "0191a000-0000-7000-8000-0000000000a1",
      "username": "anna_moroz",
      "displayName": "Anna Moroz",
      "status": "Writing about grids",
      "avatarUuid": "0191a000-0000-7000-8000-0000000000b1",
      "followersCount": 42,
      "followingCount": 7,
      "isFollowingByMe": true,
      "canMessageByMe": false,
      "isOnline": true,
      "lastSeenAt": "2026-12-20T09:00:00Z",
      "accountBlocked": false
    }"#;

    const PROFILE_NULLS: &[u8] = br#"{
      "userUuid": "0191a000-0000-7000-8000-0000000000a2",
      "username": "bob",
      "displayName": "Bob",
      "status": "",
      "avatarUuid": null,
      "followersCount": 0,
      "followingCount": 0,
      "isFollowingByMe": false,
      "canMessageByMe": false,
      "isOnline": false,
      "lastSeenAt": null,
      "accountBlocked": true
    }"#;

    const POSTS: &[u8] = br#"[
      {
        "postUuid": "0191a000-0000-7000-8000-000000000001",
        "content": "First wall post",
        "createdAt": "2026-11-17T09:00:00Z",
        "imageUuids": [],
        "video": null,
        "commentsCount": 2,
        "likesCount": 5,
        "repostsCount": 1,
        "viewsCount": 40,
        "liked": true,
        "reposted": false,
        "hasCommented": false
      }
    ]"#;

    const POSTS_MEDIA: &[u8] = br#"[
      {
        "postUuid": "0191a000-0000-7000-8000-000000000002",
        "content": "",
        "createdAt": "2026-12-28T11:24:57.587Z",
        "imageUuids": ["0191a000-0000-7000-8000-0000000000c1"],
        "video": {
          "videoUuid": "0191a000-0000-7000-8000-0000000000d1",
          "status": "ready",
          "width": 640,
          "height": 360,
          "durationMs": 1200
        },
        "commentsCount": 0,
        "likesCount": 0,
        "repostsCount": 0,
        "viewsCount": 2,
        "liked": false,
        "reposted": false,
        "hasCommented": false
      }
    ]"#;

    #[derive(Default)]
    struct Seen {
        authorization: Option<String>,
        path: Option<String>,
        query: Option<String>,
        requests: usize,
    }

    async fn spawn_stub(
        route: &'static str,
        status: StatusCode,
        body: impl Into<String>,
    ) -> (String, Arc<Mutex<Seen>>) {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let shared = Arc::clone(&seen);
        let body = body.into();
        let app = Router::new().route(
            route,
            get(move |headers: HeaderMap, uri: Uri| {
                {
                    let mut seen = shared.lock().expect("seen");
                    seen.requests += 1;
                    seen.path = Some(uri.path().to_owned());
                    seen.query = uri.query().map(ToOwned::to_owned);
                    seen.authorization = headers
                        .get("authorization")
                        .and_then(|value| value.to_str().ok())
                        .map(ToOwned::to_owned);
                }
                let body = body.clone();
                async move { (status, body) }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });
        (format!("http://{address}"), seen)
    }

    #[tokio::test]
    async fn a_public_profile_is_read_without_a_token() {
        let (base, seen) = spawn_stub(
            "/api/auth/profile/{username}",
            StatusCode::OK,
            String::from_utf8_lossy(PROFILE),
        )
        .await;
        let upstream = ReqwestProfileUpstream::new(&base).expect("transport");
        let outcome = upstream.profile("anna_moroz", None).await.expect("read");
        let ProfileOutcome::Loaded(profile) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert_eq!(profile.username, "anna_moroz");
        assert_eq!(profile.display_name, "Anna Moroz");
        assert_eq!(profile.followers_count, 42);
        assert_eq!(profile.following_count, 7);
        assert!(profile.is_following_by_me);
        assert!(!profile.can_message_by_me);
        assert!(profile.is_online);
        assert!(profile.avatar_uuid.is_some());
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.requests, 1);
        assert_eq!(seen.path.as_deref(), Some("/api/auth/profile/anna_moroz"));
        assert_eq!(seen.authorization, None);
    }

    #[tokio::test]
    async fn an_optional_token_is_sent_and_nulls_are_kept() {
        let (base, seen) = spawn_stub(
            "/api/auth/profile/{username}",
            StatusCode::OK,
            String::from_utf8_lossy(PROFILE_NULLS),
        )
        .await;
        let upstream = ReqwestProfileUpstream::new(&base).expect("transport");
        let outcome = upstream
            .profile("bob", Some("access-1"))
            .await
            .expect("read");
        let ProfileOutcome::Loaded(profile) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert!(profile.avatar_uuid.is_none());
        assert!(profile.last_seen_at.is_none());
        assert!(profile.account_blocked);
        assert_eq!(
            seen.lock().expect("seen").authorization.as_deref(),
            Some("Bearer access-1")
        );
    }

    #[tokio::test]
    async fn posts_request_sends_skip_and_take_and_parses_the_closed_dto() {
        let (base, seen) = spawn_stub(
            "/api/auth/profile/{username}/posts",
            StatusCode::OK,
            String::from_utf8_lossy(POSTS),
        )
        .await;
        let upstream = ReqwestProfileUpstream::new(&base).expect("transport");
        let outcome = upstream
            .posts("anna_moroz", 0, 20, Some("access-1"))
            .await
            .expect("read");
        let ProfileOutcome::Loaded(posts) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert_eq!(posts.len(), 1);
        assert_eq!(posts[0].post_uuid, "0191a000-0000-7000-8000-000000000001");
        assert_eq!(posts[0].content, "First wall post");
        assert_eq!(posts[0].comments_count, 2);
        assert_eq!(posts[0].likes_count, 5);
        assert_eq!(posts[0].reposts_count, 1);
        assert_eq!(posts[0].views_count, 40);
        assert!(posts[0].liked);
        assert!(!posts[0].reposted);
        assert!(!posts[0].has_commented);
        assert!(posts[0].image_uuids.is_empty());
        assert!(posts[0].video.is_none());
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.requests, 1);
        assert_eq!(
            seen.path.as_deref(),
            Some("/api/auth/profile/anna_moroz/posts")
        );
        assert_eq!(seen.query.as_deref(), Some("skip=0&take=20"));
        assert_eq!(seen.authorization.as_deref(), Some("Bearer access-1"));
    }

    #[tokio::test]
    async fn a_profile_post_keeps_its_images_and_video() {
        let (base, _seen) = spawn_stub(
            "/api/auth/profile/{username}/posts",
            StatusCode::OK,
            String::from_utf8_lossy(POSTS_MEDIA),
        )
        .await;
        let upstream = ReqwestProfileUpstream::new(&base).expect("transport");
        let outcome = upstream.posts("test11", 0, 20, None).await.expect("read");
        let ProfileOutcome::Loaded(posts) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert_eq!(posts.len(), 1);
        assert_eq!(posts[0].content, "");
        assert_eq!(
            posts[0].image_uuids,
            vec!["0191a000-0000-7000-8000-0000000000c1".to_string()]
        );
        assert_eq!(posts[0].views_count, 2);
        let video = posts[0].video.as_ref().expect("video");
        assert_eq!(video.video_uuid, "0191a000-0000-7000-8000-0000000000d1");
        assert_eq!(video.width, 640);
        assert_eq!(video.height, 360);
        assert_eq!(video.duration_ms, 1200);
    }

    #[tokio::test]
    async fn take_is_clamped_to_the_upstream_band() {
        let (base, seen) =
            spawn_stub("/api/auth/profile/{username}/posts", StatusCode::OK, "[]").await;
        let upstream = ReqwestProfileUpstream::new(&base).expect("transport");
        assert!(matches!(
            upstream.posts("bob", 0, 0, None).await.expect("read"),
            ProfileOutcome::Loaded(_)
        ));
        assert_eq!(
            seen.lock().expect("seen").query.as_deref(),
            Some("skip=0&take=1")
        );
        assert!(matches!(
            upstream
                .posts("bob", 5, u16::MAX, None)
                .await
                .expect("read"),
            ProfileOutcome::Loaded(_)
        ));
        assert_eq!(
            seen.lock().expect("seen").query.as_deref(),
            Some("skip=5&take=50")
        );
    }

    #[tokio::test]
    async fn an_invalid_username_is_not_found_without_a_request() {
        let (base, seen) = spawn_stub(
            "/api/auth/profile/{username}",
            StatusCode::OK,
            String::from_utf8_lossy(PROFILE),
        )
        .await;
        let upstream = ReqwestProfileUpstream::new(&base).expect("transport");
        for username in ["", "Anna", "anna moroz", "anna/moroz", "anna?x=1", "@anna"] {
            assert!(
                matches!(
                    upstream.profile(username, None).await.expect("read"),
                    ProfileOutcome::NotFound
                ),
                "{username:?}"
            );
            assert!(
                matches!(
                    upstream.posts(username, 0, 20, None).await.expect("read"),
                    ProfileOutcome::NotFound
                ),
                "{username:?}"
            );
        }
        assert_eq!(seen.lock().expect("seen").requests, 0);
    }

    #[tokio::test]
    async fn upstream_statuses_are_classified() {
        let (base, _seen) =
            spawn_stub("/api/auth/profile/{username}", StatusCode::NOT_FOUND, "").await;
        let upstream = ReqwestProfileUpstream::new(&base).expect("transport");
        assert!(matches!(
            upstream.profile("bob", None).await.expect("read"),
            ProfileOutcome::NotFound
        ));

        let (base, _seen) =
            spawn_stub("/api/auth/profile/{username}", StatusCode::UNAUTHORIZED, "").await;
        let upstream = ReqwestProfileUpstream::new(&base).expect("transport");
        assert!(matches!(
            upstream.profile("bob", Some("stale")).await.expect("read"),
            ProfileOutcome::Unauthenticated
        ));

        let (base, _seen) = spawn_stub(
            "/api/auth/profile/{username}",
            StatusCode::SERVICE_UNAVAILABLE,
            "",
        )
        .await;
        let upstream = ReqwestProfileUpstream::new(&base).expect("transport");
        assert!(matches!(
            upstream.profile("bob", None).await.expect("read"),
            ProfileOutcome::Unavailable
        ));
    }

    #[tokio::test]
    async fn an_oversized_response_is_unavailable() {
        let (base, _seen) = spawn_stub(
            "/api/auth/profile/{username}",
            StatusCode::OK,
            "x".repeat(1024),
        )
        .await;
        let upstream = ReqwestProfileUpstream::new(&base)
            .expect("transport")
            .with_max_body_bytes(64);
        assert!(matches!(
            upstream.profile("bob", None).await.expect("read"),
            ProfileOutcome::Unavailable
        ));
    }

    #[test]
    fn malformed_and_unknown_field_bodies_are_unavailable() {
        for body in [
            b"not json".as_slice(),
            // Missing the required avatarUuid field: the contract is closed.
            br#"{"userUuid":"u","username":"bob","displayName":"Bob","status":"","followersCount":0,"followingCount":0,"isFollowingByMe":false,"canMessageByMe":false,"isOnline":false,"lastSeenAt":null,"accountBlocked":false}"#,
            // Unknown field.
            br#"{"userUuid":"u","username":"bob","displayName":"Bob","status":"","avatarUuid":null,"followersCount":0,"followingCount":0,"isFollowingByMe":false,"canMessageByMe":false,"isOnline":false,"lastSeenAt":null,"accountBlocked":false,"bio":"x"}"#,
            // Negative counter.
            br#"{"userUuid":"u","username":"bob","displayName":"Bob","status":"","avatarUuid":null,"followersCount":-1,"followingCount":0,"isFollowingByMe":false,"canMessageByMe":false,"isOnline":false,"lastSeenAt":null,"accountBlocked":false}"#,
        ] {
            assert!(
                matches!(classify_profile(200, body), ProfileOutcome::Unavailable),
                "{}",
                String::from_utf8_lossy(body)
            );
        }
        assert!(matches!(
            classify_posts(200, b"{}"),
            ProfileOutcome::Unavailable
        ));
        for body in [
            // The feed shape (author/community columns) is not the profile wall
            // contract.
            br#"[{"postUuid":"p","content":"c","createdAt":"t","authorUserUuid":"u","authorUsername":"a","authorDisplayName":"A","authorAvatarUuid":null,"authorAccountBlocked":false,"communityId":null,"communityName":null,"communitySlug":null,"communityAvatarUuid":null,"imageUuids":[],"video":null,"commentsCount":0,"likesCount":0,"repostsCount":0,"viewsCount":0,"liked":false,"reposted":false,"hasCommented":false,"followedReposts":null}]"#
                .as_slice(),
            // Missing the required video field: the wall contract is closed.
            br#"[{"postUuid":"p","content":"c","createdAt":"t","imageUuids":[],"commentsCount":0,"likesCount":0,"repostsCount":0,"viewsCount":0,"liked":false,"reposted":false,"hasCommented":false}]"#
                .as_slice(),
            // Unknown field.
            br#"[{"postUuid":"p","content":"c","createdAt":"t","imageUuids":[],"video":null,"commentsCount":0,"likesCount":0,"repostsCount":0,"viewsCount":0,"liked":false,"reposted":false,"hasCommented":false,"authorUsername":"a"}]"#
                .as_slice(),
            // Negative counter.
            br#"[{"postUuid":"p","content":"c","createdAt":"t","imageUuids":[],"video":null,"commentsCount":0,"likesCount":-1,"repostsCount":0,"viewsCount":0,"liked":false,"reposted":false,"hasCommented":false}]"#
                .as_slice(),
        ] {
            assert!(
                matches!(classify_posts(200, body), ProfileOutcome::Unavailable),
                "{}",
                String::from_utf8_lossy(body)
            );
        }
        let outcome = classify_posts(200, POSTS);
        let rendered = format!("{outcome:?}");
        assert!(!rendered.contains("First wall post"), "{rendered}");
        assert!(rendered.contains("posts: 1"), "{rendered}");
    }

    #[test]
    fn debug_never_prints_a_profile_name_or_username() {
        let ProfileOutcome::Loaded(profile) = classify_profile(200, PROFILE) else {
            panic!("expected loaded");
        };
        assert!(!format!("{profile:?}").contains("Anna"));
        let outcome: ProfileOutcome<PublicProfileDto> = ProfileOutcome::Loaded(profile);
        let rendered = format!("{outcome:?}");
        assert!(!rendered.contains("Anna"));
        assert!(!rendered.contains("anna_moroz"));
        assert!(rendered.contains("profile"));
    }

    #[test]
    fn profile_statuses_are_classified() {
        for status in [401, 403] {
            assert!(matches!(
                classify_profile(status, b""),
                ProfileOutcome::Unauthenticated
            ));
            assert!(matches!(
                classify_posts(status, b""),
                ProfileOutcome::Unauthenticated
            ));
        }
        assert!(matches!(
            classify_profile(404, b""),
            ProfileOutcome::NotFound
        ));
        assert!(matches!(classify_posts(404, b""), ProfileOutcome::NotFound));
        for status in [302, 400, 429, 500, 503] {
            assert!(matches!(
                classify_profile(status, b""),
                ProfileOutcome::Unavailable
            ));
            assert!(matches!(
                classify_posts(status, b""),
                ProfileOutcome::Unavailable
            ));
        }
    }
}
