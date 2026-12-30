#![forbid(unsafe_code)]
//! Shell → `flora-api` people discovery (`/api/auth/users/search`,
//! `/api/auth/users/recommended`).
//!
//! Both routes require the server-side Bearer access token. `/people` reads the
//! search list when the browser supplied a query and the viewer's
//! recommendations otherwise; an empty search result is a loaded empty list,
//! a dead token drops the shell session, and any transport, status or contract
//! fault is a retry page. Bodies are capped and never logged.

use std::fmt;
use std::time::Duration;

use crate::epoch_check::BoxFuture;

/// User search path on `flora-api` (Bearer access token).
pub const USERS_SEARCH_PATH: &str = "/api/auth/users/search";

/// Recommended users path on `flora-api` (Bearer access token).
pub const USERS_RECOMMENDED_PATH: &str = "/api/auth/users/recommended";

/// Follow/unfollow path prefix on `flora-api` (`{prefix}{username}/follow`).
pub const PROFILE_FOLLOW_PREFIX: &str = "/api/auth/profile/";

/// Dismiss recommendation path prefix (`{prefix}{uuid}/dismiss`).
pub const USERS_DISMISS_PREFIX: &str = "/api/auth/users/";

/// Maximum accepted username length for follow mutations.
pub const FOLLOW_USERNAME_MAX_CHARS: usize = 50;

/// Upstream request timeout.
pub const PEOPLE_UPSTREAM_TIMEOUT_SECONDS: u64 = 5;

/// Maximum accepted people response body (the largest read is the
/// recommendation page; 256 KiB matches the other shell read ports).
pub const PEOPLE_UPSTREAM_MAX_BODY_BYTES: usize = 256 * 1024;

/// Lowest `take` the search route honours; smaller values are clamped.
const SEARCH_TAKE_MIN: u16 = 1;
/// Highest `take` the search route honours; larger values are clamped.
const SEARCH_TAKE_MAX: u16 = 50;
/// Lowest recommendation `take`; smaller values are clamped.
const RECOMMENDED_TAKE_MIN: u16 = 1;
/// Highest recommendation `take`; larger values are clamped.
const RECOMMENDED_TAKE_MAX: u16 = 100;

/// One user item returned by search and recommended users.
#[derive(Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserSearchItemDto {
    /// Account id (UUID).
    pub user_uuid: String,
    /// Canonical username without `@`.
    pub username: String,
    /// Display name, falling back to the username.
    pub display_name: String,
    /// Avatar media id; null when absent or blocked.
    #[serde(deserialize_with = "::std::option::Option::deserialize")]
    pub avatar_uuid: Option<String>,
    /// Follower counter.
    pub follower_count: u64,
    /// Whether the authenticated viewer follows this account.
    pub is_following: bool,
    /// Presence snapshot for the viewer.
    pub is_online: bool,
    /// Last-seen timestamp; null when hidden or never seen.
    #[serde(deserialize_with = "::std::option::Option::deserialize")]
    pub last_seen_at: Option<String>,
    /// Whether the account carries an active sanction.
    pub account_blocked: bool,
}

impl fmt::Debug for UserSearchItemDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("UserSearchItemDto(<redacted>)")
    }
}

/// One row of `GET /api/auth/profile/{username}/followers|following`.
#[derive(Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FollowUserDto {
    /// Account id (UUID).
    pub user_uuid: String,
    /// Canonical username without `@`.
    pub username: String,
    /// Display name, falling back to the username.
    pub display_name: String,
    /// Avatar media id; null when absent or blocked.
    #[serde(deserialize_with = "::std::option::Option::deserialize")]
    pub avatar_uuid: Option<String>,
    /// Follower counter.
    pub follower_count: u64,
    /// Whether the profile is online right now.
    pub is_online: bool,
    /// Last-seen timestamp; null when hidden or never seen.
    #[serde(deserialize_with = "::std::option::Option::deserialize")]
    pub last_seen_at: Option<String>,
    /// Whether the account carries an active sanction.
    pub account_blocked: bool,
}

impl fmt::Debug for FollowUserDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FollowUserDto(<redacted>)")
    }
}

/// `GET /api/auth/users/recommended` response body.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecommendedUsersDto {
    /// Recommended users in rank order.
    pub items: Vec<UserSearchItemDto>,
    /// ISO 8601 UTC - when the recommendation snapshot was generated.
    pub generated_at: String,
    /// ISO 8601 UTC - generatedAt plus the recommendation cache TTL.
    pub expires_at: String,
}

/// Outcome of one people read.
///
/// `T` is the closed payload: `Vec<UserSearchItemDto>` for the search list and
/// [`RecommendedUsersDto`] for the recommendation page.
pub enum PeopleOutcome<T = Vec<UserSearchItemDto>> {
    /// The read was parsed into its closed payload.
    Loaded(T),
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

/// Safe `Debug` projection of one parsed payload; never includes names.
trait OutcomeSummary {
    fn summary(&self) -> String;
}

impl OutcomeSummary for Vec<UserSearchItemDto> {
    fn summary(&self) -> String {
        format!("items: {}", self.len())
    }
}

impl OutcomeSummary for RecommendedUsersDto {
    fn summary(&self) -> String {
        format!("items: {}", self.items.len())
    }
}

impl OutcomeSummary for Vec<FollowUserDto> {
    fn summary(&self) -> String {
        format!("items: {}", self.len())
    }
}

impl<T: OutcomeSummary> fmt::Debug for PeopleOutcome<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loaded(payload) => write!(formatter, "Loaded {{ {} }}", payload.summary()),
            Self::Unauthenticated => formatter.write_str("Unauthenticated"),
            Self::Unavailable => formatter.write_str("Unavailable"),
        }
    }
}

/// People transport failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PeopleUpstreamError {
    /// The request could not be built (invalid base/path).
    #[error("people upstream url is invalid")]
    InvalidUrl,
    /// The HTTP client could not be built or the request failed.
    #[error("people upstream is unavailable")]
    Client,
}

/// Outcome of one people mutation (follow/unfollow/dismiss).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeopleMutationOutcome {
    /// The upstream accepted the mutation.
    Done,
    /// The target account does not exist (or vanished).
    NotFound,
    /// The upstream rejected the input (self-follow, invalid target, ...).
    Rejected,
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

/// Whether a username is safe to interpolate into the follow path.
#[must_use]
pub fn valid_follow_username(username: &str) -> bool {
    !username.is_empty()
        && username.len() <= FOLLOW_USERNAME_MAX_CHARS
        && username
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
}

/// Whether a user id is a canonical hyphenated UUID string.
#[must_use]
pub fn valid_user_uuid(uuid: &str) -> bool {
    crate::ids::valid_uuid(uuid)
}

/// Shell → `flora-api` people read port.
pub trait PeopleUpstream: Send + Sync {
    /// Searches users by name or username with the server-side token.
    fn search<'a>(
        &'a self,
        access_token: &'a str,
        query: &'a str,
        skip: u32,
        take: u16,
    ) -> BoxFuture<'a, Result<PeopleOutcome<Vec<UserSearchItemDto>>, PeopleUpstreamError>>;

    /// Reads the viewer's recommended users with the server-side token.
    fn recommended<'a>(
        &'a self,
        access_token: &'a str,
        take: u16,
    ) -> BoxFuture<'a, Result<PeopleOutcome<RecommendedUsersDto>, PeopleUpstreamError>>;

    /// Follows or unfollows `username` (`POST`/`DELETE .../follow`). Transports
    /// that do not override this fail closed as unavailable.
    fn set_follow<'a>(
        &'a self,
        access_token: &'a str,
        username: &'a str,
        follow: bool,
    ) -> BoxFuture<'a, PeopleMutationOutcome> {
        let _ = (access_token, username, follow);
        Box::pin(async { PeopleMutationOutcome::Unavailable })
    }

    /// Dismisses a recommended user (`POST .../dismiss`).
    fn dismiss_user<'a>(
        &'a self,
        access_token: &'a str,
        user_uuid: &'a str,
    ) -> BoxFuture<'a, PeopleMutationOutcome> {
        let _ = (access_token, user_uuid);
        Box::pin(async { PeopleMutationOutcome::Unavailable })
    }

    /// Reads the viewer's followers or following list (`GET .../followers|following`).
    fn follow_list<'a>(
        &'a self,
        access_token: &'a str,
        username: &'a str,
        followers: bool,
        skip: u32,
        take: u16,
    ) -> BoxFuture<'a, Result<PeopleOutcome<Vec<FollowUserDto>>, PeopleUpstreamError>> {
        let _ = (access_token, username, followers, skip, take);
        Box::pin(async { Ok(PeopleOutcome::Unavailable) })
    }
}

/// `reqwest` people transport.
#[derive(Debug, Clone)]
pub struct ReqwestPeopleUpstream {
    client: reqwest::Client,
    base: String,
    search_url: String,
    recommended_url: String,
    max_body_bytes: usize,
}

impl ReqwestPeopleUpstream {
    /// Builds the transport for one `flora-api` base.
    ///
    /// # Errors
    ///
    /// Returns [`PeopleUpstreamError::InvalidUrl`] for a base/path the request
    /// builder rejects and [`PeopleUpstreamError::Client`] when the HTTP client
    /// cannot be created.
    pub fn new(base: &str) -> Result<Self, PeopleUpstreamError> {
        let search_url = flora_client_http::join_url(base, USERS_SEARCH_PATH)
            .map_err(|_| PeopleUpstreamError::InvalidUrl)?;
        let recommended_url = flora_client_http::join_url(base, USERS_RECOMMENDED_PATH)
            .map_err(|_| PeopleUpstreamError::InvalidUrl)?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(PEOPLE_UPSTREAM_TIMEOUT_SECONDS))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| PeopleUpstreamError::Client)?;
        Ok(Self {
            client,
            base: base.to_string(),
            search_url,
            recommended_url,
            max_body_bytes: PEOPLE_UPSTREAM_MAX_BODY_BYTES,
        })
    }

    /// Overrides the response body cap (tests).
    #[must_use]
    pub fn with_max_body_bytes(mut self, max_body_bytes: usize) -> Self {
        self.max_body_bytes = max_body_bytes.max(1);
        self
    }
}

impl PeopleUpstream for ReqwestPeopleUpstream {
    fn search<'a>(
        &'a self,
        access_token: &'a str,
        query: &'a str,
        skip: u32,
        take: u16,
    ) -> BoxFuture<'a, Result<PeopleOutcome<Vec<UserSearchItemDto>>, PeopleUpstreamError>> {
        Box::pin(async move {
            // The upstream returns an empty list for a blank query; short-circuit
            // without a request instead of echoing whitespace.
            if query.trim().is_empty() {
                return Ok(PeopleOutcome::Loaded(Vec::new()));
            }
            let Ok(mut url) = reqwest::Url::parse(&self.search_url) else {
                return Err(PeopleUpstreamError::InvalidUrl);
            };
            let take = take.clamp(SEARCH_TAKE_MIN, SEARCH_TAKE_MAX);
            url.query_pairs_mut()
                .append_pair("q", query.trim())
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
                return Ok(PeopleOutcome::Unavailable);
            };
            Ok(classify_search(status, &body))
        })
    }

    fn recommended<'a>(
        &'a self,
        access_token: &'a str,
        take: u16,
    ) -> BoxFuture<'a, Result<PeopleOutcome<RecommendedUsersDto>, PeopleUpstreamError>> {
        Box::pin(async move {
            let Ok(mut url) = reqwest::Url::parse(&self.recommended_url) else {
                return Err(PeopleUpstreamError::InvalidUrl);
            };
            let take = take.clamp(RECOMMENDED_TAKE_MIN, RECOMMENDED_TAKE_MAX);
            url.query_pairs_mut().append_pair("take", &take.to_string());
            let Some((status, body)) = read_json(
                &self.client,
                url.as_str(),
                access_token,
                self.max_body_bytes,
            )
            .await
            else {
                return Ok(PeopleOutcome::Unavailable);
            };
            Ok(classify_recommended(status, &body))
        })
    }

    fn set_follow<'a>(
        &'a self,
        access_token: &'a str,
        username: &'a str,
        follow: bool,
    ) -> BoxFuture<'a, PeopleMutationOutcome> {
        Box::pin(async move {
            if !valid_follow_username(username) {
                return PeopleMutationOutcome::Rejected;
            }
            let path = format!("{PROFILE_FOLLOW_PREFIX}{username}/follow");
            let Ok(url) = flora_client_http::join_url(&self.base, &path) else {
                return PeopleMutationOutcome::Unavailable;
            };
            let method = if follow {
                reqwest::Method::POST
            } else {
                reqwest::Method::DELETE
            };
            let Some(status) = send_mutation(
                &self.client,
                &url,
                method,
                access_token,
                self.max_body_bytes,
            )
            .await
            else {
                return PeopleMutationOutcome::Unavailable;
            };
            classify_mutation(status)
        })
    }

    fn dismiss_user<'a>(
        &'a self,
        access_token: &'a str,
        user_uuid: &'a str,
    ) -> BoxFuture<'a, PeopleMutationOutcome> {
        Box::pin(async move {
            if !valid_user_uuid(user_uuid) {
                return PeopleMutationOutcome::Rejected;
            }
            let path = format!("{USERS_DISMISS_PREFIX}{user_uuid}/dismiss");
            let Ok(url) = flora_client_http::join_url(&self.base, &path) else {
                return PeopleMutationOutcome::Unavailable;
            };
            let Some(status) = send_mutation(
                &self.client,
                &url,
                reqwest::Method::POST,
                access_token,
                self.max_body_bytes,
            )
            .await
            else {
                return PeopleMutationOutcome::Unavailable;
            };
            classify_mutation(status)
        })
    }

    fn follow_list<'a>(
        &'a self,
        access_token: &'a str,
        username: &'a str,
        followers: bool,
        skip: u32,
        take: u16,
    ) -> BoxFuture<'a, Result<PeopleOutcome<Vec<FollowUserDto>>, PeopleUpstreamError>> {
        Box::pin(async move {
            if !valid_follow_username(username) {
                return Ok(PeopleOutcome::Unavailable);
            }
            let relation = if followers { "followers" } else { "following" };
            let path = format!("{PROFILE_FOLLOW_PREFIX}{username}/{relation}");
            let Ok(joined) = flora_client_http::join_url(&self.base, &path) else {
                return Err(PeopleUpstreamError::InvalidUrl);
            };
            let Ok(mut url) = reqwest::Url::parse(&joined) else {
                return Err(PeopleUpstreamError::InvalidUrl);
            };
            let take = take.clamp(SEARCH_TAKE_MIN, SEARCH_TAKE_MAX);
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
                return Ok(PeopleOutcome::Unavailable);
            };
            Ok(classify_follow_list(status, &body))
        })
    }
}

fn classify_follow_list(status: u16, body: &[u8]) -> PeopleOutcome<Vec<FollowUserDto>> {
    match status {
        200 => serde_json::from_slice::<Vec<FollowUserDto>>(body)
            .map_or(PeopleOutcome::Unavailable, PeopleOutcome::Loaded),
        401 | 403 => PeopleOutcome::Unauthenticated,
        _ => PeopleOutcome::Unavailable,
    }
}

fn classify_mutation(status: u16) -> PeopleMutationOutcome {
    match status {
        200 | 201 | 204 => PeopleMutationOutcome::Done,
        401 | 403 => PeopleMutationOutcome::Unauthenticated,
        404 => PeopleMutationOutcome::NotFound,
        400 | 409 | 422 => PeopleMutationOutcome::Rejected,
        _ => PeopleMutationOutcome::Unavailable,
    }
}

/// Sends one Bearer mutation and drains a capped response body; `None` covers
/// transport and cap faults.
async fn send_mutation(
    client: &reqwest::Client,
    url: &str,
    method: reqwest::Method,
    access_token: &str,
    max_body_bytes: usize,
) -> Option<u16> {
    let response = client
        .request(method, url)
        .header(reqwest::header::ACCEPT, "application/json")
        .bearer_auth(access_token)
        .send()
        .await
        .ok()?;
    let status = response.status().as_u16();
    read_capped(response, max_body_bytes).await?;
    Some(status)
}

fn classify_search(status: u16, body: &[u8]) -> PeopleOutcome<Vec<UserSearchItemDto>> {
    match status {
        200 => serde_json::from_slice::<Vec<UserSearchItemDto>>(body)
            .map_or(PeopleOutcome::Unavailable, PeopleOutcome::Loaded),
        401 | 403 => PeopleOutcome::Unauthenticated,
        _ => PeopleOutcome::Unavailable,
    }
}

fn classify_recommended(status: u16, body: &[u8]) -> PeopleOutcome<RecommendedUsersDto> {
    match status {
        200 => serde_json::from_slice::<RecommendedUsersDto>(body)
            .map_or(PeopleOutcome::Unavailable, PeopleOutcome::Loaded),
        401 | 403 => PeopleOutcome::Unauthenticated,
        _ => PeopleOutcome::Unavailable,
    }
}

/// Sends one Bearer GET and reads its capped body; `None` covers transport and
/// cap faults, so callers cannot classify a partial body.
async fn read_json(
    client: &reqwest::Client,
    url: &str,
    access_token: &str,
    max_body_bytes: usize,
) -> Option<(u16, Vec<u8>)> {
    let response = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .bearer_auth(access_token)
        .send()
        .await
        .ok()?;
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

    const ITEM: &[u8] = br#"{
      "userUuid": "0191a000-0000-7000-8000-0000000000a1",
      "username": "anna_moroz",
      "displayName": "Anna Moroz",
      "avatarUuid": "0191a000-0000-7000-8000-0000000000b1",
      "followerCount": 42,
      "isFollowing": true,
      "isOnline": true,
      "lastSeenAt": "2026-12-20T09:00:00Z",
      "accountBlocked": false
    }"#;

    const ITEM_NULLS: &[u8] = br#"{
      "userUuid": "0191a000-0000-7000-8000-0000000000a2",
      "username": "bob",
      "displayName": "Bob",
      "avatarUuid": null,
      "followerCount": 0,
      "isFollowing": false,
      "isOnline": false,
      "lastSeenAt": null,
      "accountBlocked": true
    }"#;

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
    async fn a_search_sends_the_query_skip_take_and_token() {
        let (base, seen) = spawn_stub(
            USERS_SEARCH_PATH,
            StatusCode::OK,
            format!("[{}]", String::from_utf8_lossy(ITEM)),
        )
        .await;
        let upstream = ReqwestPeopleUpstream::new(&base).expect("transport");
        let outcome = upstream
            .search("access-1", "Anna", 0, 20)
            .await
            .expect("read");
        let PeopleOutcome::Loaded(items) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].username, "anna_moroz");
        assert_eq!(items[0].follower_count, 42);
        assert!(items[0].is_following);
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.requests, 1);
        assert_eq!(seen.path.as_deref(), Some(USERS_SEARCH_PATH));
        assert_eq!(seen.query.as_deref(), Some("q=Anna&skip=0&take=20"));
        assert_eq!(seen.authorization.as_deref(), Some("Bearer access-1"));
    }

    #[tokio::test]
    async fn a_blank_search_is_loaded_empty_without_a_request() {
        let (base, seen) = spawn_stub(USERS_SEARCH_PATH, StatusCode::OK, "[]").await;
        let upstream = ReqwestPeopleUpstream::new(&base).expect("transport");
        let outcome = upstream
            .search("access-1", "   ", 0, 20)
            .await
            .expect("read");
        assert!(matches!(outcome, PeopleOutcome::Loaded(items) if items.is_empty()));
        assert_eq!(seen.lock().expect("seen").requests, 0);
    }

    #[tokio::test]
    async fn search_take_is_clamped() {
        let (base, seen) = spawn_stub(USERS_SEARCH_PATH, StatusCode::OK, "[]").await;
        let upstream = ReqwestPeopleUpstream::new(&base).expect("transport");
        assert!(matches!(
            upstream.search("access-1", "a", 0, 0).await.expect("read"),
            PeopleOutcome::Loaded(_)
        ));
        assert_eq!(
            seen.lock().expect("seen").query.as_deref(),
            Some("q=a&skip=0&take=1")
        );
        assert!(matches!(
            upstream
                .search("access-1", "a", 3, u16::MAX)
                .await
                .expect("read"),
            PeopleOutcome::Loaded(_)
        ));
        assert_eq!(
            seen.lock().expect("seen").query.as_deref(),
            Some("q=a&skip=3&take=50")
        );
    }

    #[tokio::test]
    async fn a_recommended_page_keeps_nulls_and_sends_take() {
        let body = format!(
            "{{\"items\":[{},{}],\"generatedAt\":\"g\",\"expiresAt\":\"e\"}}",
            String::from_utf8_lossy(ITEM),
            String::from_utf8_lossy(ITEM_NULLS)
        );
        let (base, seen) = spawn_stub(USERS_RECOMMENDED_PATH, StatusCode::OK, body).await;
        let upstream = ReqwestPeopleUpstream::new(&base).expect("transport");
        let outcome = upstream.recommended("access-2", 30).await.expect("read");
        let PeopleOutcome::Loaded(page) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert_eq!(page.items.len(), 2);
        assert!(page.items[0].avatar_uuid.is_some());
        assert!(page.items[1].avatar_uuid.is_none());
        assert!(page.items[1].last_seen_at.is_none());
        assert_eq!(page.generated_at, "g");
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.requests, 1);
        assert_eq!(seen.path.as_deref(), Some(USERS_RECOMMENDED_PATH));
        assert_eq!(seen.query.as_deref(), Some("take=30"));
        assert_eq!(seen.authorization.as_deref(), Some("Bearer access-2"));
    }

    #[tokio::test]
    async fn upstream_statuses_are_classified() {
        for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
            let (base, _seen) = spawn_stub(USERS_SEARCH_PATH, status, "").await;
            let upstream = ReqwestPeopleUpstream::new(&base).expect("transport");
            assert!(matches!(
                upstream.search("stale", "a", 0, 20).await.expect("read"),
                PeopleOutcome::Unauthenticated
            ));
        }
        for status in [
            StatusCode::BAD_REQUEST,
            StatusCode::NOT_FOUND,
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::INTERNAL_SERVER_ERROR,
            StatusCode::SERVICE_UNAVAILABLE,
        ] {
            let (base, _seen) = spawn_stub(USERS_RECOMMENDED_PATH, status, "").await;
            let upstream = ReqwestPeopleUpstream::new(&base).expect("transport");
            assert!(matches!(
                upstream.recommended("access-1", 30).await.expect("read"),
                PeopleOutcome::Unavailable
            ));
        }
    }

    #[tokio::test]
    async fn an_oversized_response_is_unavailable() {
        let (base, _seen) = spawn_stub(USERS_SEARCH_PATH, StatusCode::OK, "x".repeat(1024)).await;
        let upstream = ReqwestPeopleUpstream::new(&base)
            .expect("transport")
            .with_max_body_bytes(64);
        assert!(matches!(
            upstream.search("access-1", "a", 0, 20).await.expect("read"),
            PeopleOutcome::Unavailable
        ));
    }

    #[test]
    fn malformed_and_unknown_field_bodies_are_unavailable() {
        for body in [
            b"not json".as_slice(),
            // Missing the required lastSeenAt field: the card contract is closed.
            br#"[{"userUuid":"u","username":"bob","displayName":"Bob","avatarUuid":null,"followerCount":0,"isFollowing":false,"isOnline":false,"accountBlocked":false}]"#,
            // Unknown field on a card.
            br#"[{"userUuid":"u","username":"bob","displayName":"Bob","avatarUuid":null,"followerCount":0,"isFollowing":false,"isOnline":false,"lastSeenAt":null,"accountBlocked":false,"bio":"x"}]"#,
            // Negative follower counter.
            br#"[{"userUuid":"u","username":"bob","displayName":"Bob","avatarUuid":null,"followerCount":-1,"isFollowing":false,"isOnline":false,"lastSeenAt":null,"accountBlocked":false}]"#,
        ] {
            assert!(
                matches!(classify_search(200, body), PeopleOutcome::Unavailable),
                "{}",
                String::from_utf8_lossy(body)
            );
        }
        for body in [
            b"{}".as_slice(),
            br#"{"items":[],"generatedAt":"g"}"#,
            br#"{"items":[],"generatedAt":"g","expiresAt":"e","total":0}"#,
        ] {
            assert!(
                matches!(classify_recommended(200, body), PeopleOutcome::Unavailable),
                "{}",
                String::from_utf8_lossy(body)
            );
        }
    }

    #[test]
    fn debug_never_prints_a_user_name() {
        let outcome: PeopleOutcome = classify_search(
            200,
            format!("[{}]", String::from_utf8_lossy(ITEM)).as_bytes(),
        );
        let rendered = format!("{outcome:?}");
        assert!(!rendered.contains("Anna"));
        assert!(!rendered.contains("anna_moroz"));
        assert!(rendered.contains("items: 1"));
    }

    #[test]
    fn follow_username_and_user_uuid_validators_reject_path_injection() {
        assert!(valid_follow_username("anna_moroz"));
        assert!(valid_follow_username("user_1"));
        for bad in ["", "../x", "Anna", "a/b", "a b", "a.b", &"a".repeat(51)] {
            assert!(!valid_follow_username(bad), "{bad}");
        }
        let uuid = "0191a000-0000-7000-8000-0000000000a1";
        assert!(valid_user_uuid(uuid));
        for bad in [
            "",
            "not-a-uuid",
            "0191a000-0000-7000-8000-0000000000a",
            "0191a0000000700080000000000000a1",
            "0191a000-0000-7000-8000-0000000000zz",
            "../../etc/passwd/0000000000000000",
        ] {
            assert!(!valid_user_uuid(bad), "{bad}");
        }
    }

    #[test]
    fn mutation_statuses_map_to_closed_outcomes() {
        assert_eq!(classify_mutation(200), PeopleMutationOutcome::Done);
        assert_eq!(classify_mutation(204), PeopleMutationOutcome::Done);
        assert_eq!(
            classify_mutation(401),
            PeopleMutationOutcome::Unauthenticated
        );
        assert_eq!(
            classify_mutation(403),
            PeopleMutationOutcome::Unauthenticated
        );
        assert_eq!(classify_mutation(404), PeopleMutationOutcome::NotFound);
        assert_eq!(classify_mutation(400), PeopleMutationOutcome::Rejected);
        assert_eq!(classify_mutation(409), PeopleMutationOutcome::Rejected);
        assert_eq!(classify_mutation(500), PeopleMutationOutcome::Unavailable);
        assert_eq!(classify_mutation(302), PeopleMutationOutcome::Unavailable);
    }

    #[tokio::test]
    async fn follow_and_dismiss_send_bearer_mutations_and_classify_statuses() {
        use axum::extract::State;
        use axum::http::Method;

        type Calls = Arc<Mutex<Vec<(String, String, Option<String>)>>>;
        let calls: Calls = Arc::new(Mutex::new(Vec::new()));
        async fn record(
            State(calls): State<Calls>,
            method: Method,
            uri: Uri,
            headers: HeaderMap,
        ) -> (StatusCode, &'static str) {
            calls.lock().expect("calls").push((
                method.to_string(),
                uri.path().to_owned(),
                headers
                    .get("authorization")
                    .and_then(|value| value.to_str().ok())
                    .map(ToOwned::to_owned),
            ));
            if uri.path().contains("/profile/missing/") {
                (StatusCode::NOT_FOUND, "{}")
            } else if headers
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                == Some("Bearer dead")
            {
                (StatusCode::UNAUTHORIZED, "{}")
            } else if uri.path().contains("/dismiss") {
                (StatusCode::OK, "{\"dismissed\":true}")
            } else {
                (StatusCode::NO_CONTENT, "")
            }
        }
        let app = Router::new()
            .route(
                "/api/auth/profile/{username}/follow",
                axum::routing::post(record).delete(record),
            )
            .route(
                "/api/auth/users/{uuid}/dismiss",
                axum::routing::post(record),
            )
            .with_state(Arc::clone(&calls));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });

        let upstream = ReqwestPeopleUpstream::new(&base).expect("transport");
        assert_eq!(
            upstream.set_follow("access-1", "anna_moroz", true).await,
            PeopleMutationOutcome::Done
        );
        assert_eq!(
            upstream.set_follow("access-1", "anna_moroz", false).await,
            PeopleMutationOutcome::Done
        );
        assert_eq!(
            upstream.set_follow("dead", "anna_moroz", true).await,
            PeopleMutationOutcome::Unauthenticated
        );
        assert_eq!(
            upstream.set_follow("access-1", "missing", true).await,
            PeopleMutationOutcome::NotFound
        );
        assert_eq!(
            upstream.set_follow("access-1", "../etc", true).await,
            PeopleMutationOutcome::Rejected
        );
        let uuid = "0191a000-0000-7000-8000-0000000000a1";
        assert_eq!(
            upstream.dismiss_user("access-1", uuid).await,
            PeopleMutationOutcome::Done
        );
        assert_eq!(
            upstream.dismiss_user("access-1", "../x").await,
            PeopleMutationOutcome::Rejected
        );

        let calls = calls.lock().expect("calls");
        assert_eq!(calls.len(), 5, "invalid inputs must not reach the upstream");
        assert_eq!(
            calls[0],
            (
                "POST".to_string(),
                "/api/auth/profile/anna_moroz/follow".to_string(),
                Some("Bearer access-1".to_string())
            )
        );
        assert_eq!(
            calls[1],
            (
                "DELETE".to_string(),
                "/api/auth/profile/anna_moroz/follow".to_string(),
                Some("Bearer access-1".to_string())
            )
        );
        assert_eq!(
            calls[3],
            (
                "POST".to_string(),
                "/api/auth/profile/missing/follow".to_string(),
                Some("Bearer access-1".to_string())
            )
        );
        assert_eq!(
            calls[4],
            (
                "POST".to_string(),
                format!("/api/auth/users/{uuid}/dismiss"),
                Some("Bearer access-1".to_string())
            )
        );
    }

    #[tokio::test]
    async fn follow_list_reads_entries_and_clamps_pagination() {
        let body = r#"[{"userUuid":"0191a000-0000-7000-8000-0000000000a1","username":"anna_moroz","displayName":"Anna Moroz","avatarUuid":null,"followerCount":7,"isOnline":true,"lastSeenAt":null,"accountBlocked":false}]"#;
        let (base, seen) = spawn_stub(
            "/api/auth/profile/anna_moroz/followers",
            StatusCode::OK,
            body,
        )
        .await;
        let upstream = ReqwestPeopleUpstream::new(&base).expect("transport");
        let outcome = upstream
            .follow_list("access-1", "anna_moroz", true, 5, 200)
            .await
            .expect("read");
        let PeopleOutcome::Loaded(items) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].follower_count, 7);
        {
            let seen = seen.lock().expect("seen");
            assert_eq!(
                seen.path.as_deref(),
                Some("/api/auth/profile/anna_moroz/followers")
            );
            assert_eq!(seen.query.as_deref(), Some("skip=5&take=50"));
            assert_eq!(seen.requests, 1);
        }
        let rejected = upstream
            .follow_list("access-1", "../x", true, 0, 20)
            .await
            .expect("read");
        assert!(matches!(rejected, PeopleOutcome::Unavailable));
        assert_eq!(seen.lock().expect("seen").requests, 1);
    }
}
