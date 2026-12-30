#![forbid(unsafe_code)]
//! Shell → `flora-api` feed upstream (`GET /api/auth/feed`).
//!
//! The browser-facing `/feed` page reads the viewer's feed with the
//! server-side access token. Request/response types are the generated
//! `flora-client-api-contracts` copies — the shell cannot import
//! `flora-content-contracts`, and a hand-written mirror is forbidden
//! (`next_architecture.md` §5).
//!
//! The read is fail-closed: an unconfigured upstream keeps the page unmounted,
//! a dead token drops the shell session, and a transport, status or contract
//! fault is a retry page, never an empty feed. Bodies are capped and never
//! logged.

use std::fmt;
use std::time::Duration;

use flora_client_api_contracts::{FeedPageDto, FeedPostDto};

use crate::epoch_check::BoxFuture;

/// Feed page path on `flora-api` (Bearer access token).
pub const FEED_PAGE_PATH: &str = "/api/auth/feed";
/// Feed search path on `flora-api` (Bearer access token).
pub const FEED_SEARCH_PATH: &str = "/api/auth/feed/search";
/// Page size requested from the upstream (`take=20`).
pub const FEED_PAGE_TAKE: u16 = 20;
/// Search result size requested from the upstream (`take=30`).
pub const FEED_SEARCH_TAKE: u16 = 30;
/// Upstream request timeout.
pub const FEED_UPSTREAM_TIMEOUT_SECONDS: u64 = 5;
/// Maximum accepted feed response body (20 cards with media lists).
pub const FEED_UPSTREAM_MAX_BODY_BYTES: usize = 512 * 1024;

/// Outcome of one feed read.
pub enum FeedOutcome {
    /// The page was read and parsed into its closed DTO.
    Loaded(FeedPageDto),
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

impl fmt::Debug for FeedOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loaded(page) => formatter
                .debug_struct("Loaded")
                .field("items", &page.items.len())
                .field("has_more", &page.has_more)
                .field("has_next_cursor", &page.next_cursor.is_some())
                .finish(),
            Self::Unauthenticated => formatter.write_str("Unauthenticated"),
            Self::Unavailable => formatter.write_str("Unavailable"),
        }
    }
}

/// Feed transport failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FeedUpstreamError {
    /// The request could not be built (invalid base/path).
    #[error("feed upstream url is invalid")]
    InvalidUrl,
    /// The HTTP client could not be built or the request failed.
    #[error("feed upstream is unavailable")]
    Client,
}

/// Feed tab kind: recommendations (default) or subscriptions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FeedKind {
    /// Personal recommendations.
    #[default]
    Recommendations,
    /// Posts from followed authors/communities (`kind=subscriptions`).
    Subscriptions,
}

impl FeedKind {
    /// Parses the `kind` query value; unknown values fall back to recommendations.
    #[must_use]
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(str::trim) {
            Some(value) if value.eq_ignore_ascii_case("subscriptions") => Self::Subscriptions,
            _ => Self::Recommendations,
        }
    }

    /// Stable href segment for the tab link (`""` for recommendations).
    #[must_use]
    pub fn query_value(self) -> &'static str {
        match self {
            Self::Recommendations => "recommendations",
            Self::Subscriptions => "subscriptions",
        }
    }
}

/// Options for one feed page read.
#[derive(Debug, Clone, Copy, Default)]
pub struct FeedQuery<'a> {
    /// Active feed tab.
    pub kind: FeedKind,
    /// Ask the upstream to refresh the recommendations cache (`refresh=true`).
    pub refresh: bool,
    /// Opaque `nextCursor` of the previous page.
    pub cursor: Option<&'a str>,
}

/// Shell → `flora-api` feed read port.
pub trait FeedUpstream: Send + Sync {
    /// Reads one feed page with the server-side token; `cursor` is the opaque
    /// `nextCursor` of the previous page.
    fn page<'a>(
        &'a self,
        access_token: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<FeedOutcome, FeedUpstreamError>>;

    /// Reads one feed page with tab kind and refresh options; transports that
    /// do not override this fall back to the plain page read.
    fn page_query<'a>(
        &'a self,
        access_token: &'a str,
        query: FeedQuery<'a>,
    ) -> BoxFuture<'a, Result<FeedOutcome, FeedUpstreamError>> {
        self.page(access_token, query.cursor)
    }

    /// Searches feed posts (`GET /api/auth/feed/search`); the default is an
    /// empty page so stubs that only read the feed keep compiling.
    fn search<'a>(
        &'a self,
        access_token: &'a str,
        term: &'a str,
        take: u16,
    ) -> BoxFuture<'a, Result<FeedOutcome, FeedUpstreamError>> {
        let _ = (access_token, term, take);
        Box::pin(async { Ok(FeedOutcome::Loaded(empty_page())) })
    }
}

fn empty_page() -> FeedPageDto {
    FeedPageDto {
        items: Vec::new(),
        next_cursor: None,
        has_more: false,
        generated_at: String::new(),
        expires_at: String::new(),
    }
}

/// `reqwest` feed transport.
#[derive(Debug, Clone)]
pub struct ReqwestFeedUpstream {
    client: reqwest::Client,
    feed_url: String,
    search_url: String,
    max_body_bytes: usize,
}

impl ReqwestFeedUpstream {
    /// Builds the transport for one `flora-api` base.
    ///
    /// # Errors
    ///
    /// Returns [`FeedUpstreamError::InvalidUrl`] for a base/path the request
    /// builder rejects and [`FeedUpstreamError::Client`] when the HTTP client
    /// cannot be created.
    pub fn new(base: &str) -> Result<Self, FeedUpstreamError> {
        let feed_url = flora_client_http::join_url(base, FEED_PAGE_PATH)
            .map_err(|_| FeedUpstreamError::InvalidUrl)?;
        let search_url = flora_client_http::join_url(base, FEED_SEARCH_PATH)
            .map_err(|_| FeedUpstreamError::InvalidUrl)?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(FEED_UPSTREAM_TIMEOUT_SECONDS))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| FeedUpstreamError::Client)?;
        Ok(Self {
            client,
            feed_url,
            search_url,
            max_body_bytes: FEED_UPSTREAM_MAX_BODY_BYTES,
        })
    }

    /// Overrides the response body cap (tests).
    #[must_use]
    pub fn with_max_body_bytes(mut self, max_body_bytes: usize) -> Self {
        self.max_body_bytes = max_body_bytes.max(1);
        self
    }
}

impl FeedUpstream for ReqwestFeedUpstream {
    fn page<'a>(
        &'a self,
        access_token: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<FeedOutcome, FeedUpstreamError>> {
        self.page_query(
            access_token,
            FeedQuery {
                kind: FeedKind::Recommendations,
                refresh: false,
                cursor,
            },
        )
    }

    fn page_query<'a>(
        &'a self,
        access_token: &'a str,
        options: FeedQuery<'a>,
    ) -> BoxFuture<'a, Result<FeedOutcome, FeedUpstreamError>> {
        Box::pin(async move {
            let Some(url) = build_feed_url(&self.feed_url, &options) else {
                return Err(FeedUpstreamError::InvalidUrl);
            };
            let Some((status, body)) = read_json(
                &self.client,
                url.as_str(),
                access_token,
                self.max_body_bytes,
            )
            .await
            else {
                return Ok(FeedOutcome::Unavailable);
            };
            Ok(classify(status, &body))
        })
    }

    fn search<'a>(
        &'a self,
        access_token: &'a str,
        term: &'a str,
        take: u16,
    ) -> BoxFuture<'a, Result<FeedOutcome, FeedUpstreamError>> {
        Box::pin(async move {
            let Some(url) = build_search_url(&self.search_url, term, take) else {
                return Err(FeedUpstreamError::InvalidUrl);
            };
            let Some((status, body)) = read_json(
                &self.client,
                url.as_str(),
                access_token,
                self.max_body_bytes,
            )
            .await
            else {
                return Ok(FeedOutcome::Unavailable);
            };
            Ok(classify_search(status, &body))
        })
    }
}

fn build_feed_url(feed_url: &str, options: &FeedQuery<'_>) -> Option<reqwest::Url> {
    let mut url = reqwest::Url::parse(feed_url).ok()?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("take", &FEED_PAGE_TAKE.to_string());
        if let Some(cursor) = options.cursor.filter(|value| !value.is_empty()) {
            pairs.append_pair("cursor", cursor);
        }
        if options.kind == FeedKind::Subscriptions {
            pairs.append_pair("kind", "subscriptions");
        }
        if options.refresh
            && options.kind == FeedKind::Recommendations
            && options.cursor.is_none_or(str::is_empty)
        {
            pairs.append_pair("refresh", "true");
        }
    }
    Some(url)
}

fn build_search_url(search_url: &str, term: &str, take: u16) -> Option<reqwest::Url> {
    let mut url = reqwest::Url::parse(search_url).ok()?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("q", term);
        pairs.append_pair("take", &take.clamp(1, 45).to_string());
    }
    Some(url)
}

/// Maps one upstream status/body pair to the closed outcome.
fn classify(status: u16, body: &[u8]) -> FeedOutcome {
    match status {
        200 => serde_json::from_slice::<FeedPageDto>(body)
            .map_or(FeedOutcome::Unavailable, FeedOutcome::Loaded),
        401 | 403 => FeedOutcome::Unauthenticated,
        _ => FeedOutcome::Unavailable,
    }
}

/// Maps a `GET /api/auth/feed/search` bare-array response into a closed page.
fn classify_search(status: u16, body: &[u8]) -> FeedOutcome {
    match status {
        200 => match serde_json::from_slice::<Vec<FeedPostDto>>(body) {
            Ok(items) => FeedOutcome::Loaded(FeedPageDto {
                items,
                ..empty_page()
            }),
            Err(_) => FeedOutcome::Unavailable,
        },
        401 | 403 => FeedOutcome::Unauthenticated,
        _ => FeedOutcome::Unavailable,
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
    use super::*;

    const PAGE: &[u8] = br#"{
      "expiresAt":"2026-11-24T11:00:00Z",
      "generatedAt":"2026-11-24T10:00:00Z",
      "hasMore":true,
      "items":[
        {
          "authorAccountBlocked":false,
          "authorAvatarUuid":"11111111-1111-4111-8111-111111111111",
          "authorDisplayName":"Alice",
          "authorUserUuid":"22222222-2222-4222-8222-222222222222",
          "authorUsername":"alice",
          "commentsCount":2,
          "communityAvatarUuid":null,
          "communityId":null,
          "communityName":null,
          "communitySlug":null,
          "content":"Hello feed",
          "createdAt":"2026-11-24T09:00:00Z",
          "followedReposts":null,
          "hasCommented":false,
          "imageUuids":["33333333-3333-4333-8333-333333333333"],
          "liked":true,
          "likesCount":5,
          "postUuid":"44444444-4444-4444-8444-444444444444",
          "reposted":false,
          "repostsCount":1,
          "video":null,
          "viewsCount":42
        }
      ],
      "nextCursor":"cursor-1"
    }"#;

    const LAST_PAGE: &[u8] = br#"{
      "expiresAt":"2026-11-24T11:00:00Z",
      "generatedAt":"2026-11-24T10:00:00Z",
      "hasMore":false,
      "items":[],
      "nextCursor":null
    }"#;

    #[test]
    fn a_loaded_page_carries_the_cards_and_the_cursor() {
        let FeedOutcome::Loaded(page) = classify(200, PAGE) else {
            panic!("expected loaded");
        };
        assert_eq!(page.items.len(), 1);
        assert!(page.has_more);
        assert_eq!(page.next_cursor.as_deref(), Some("cursor-1"));
        let post = &page.items[0];
        assert_eq!(post.post_uuid, "44444444-4444-4444-8444-444444444444");
        assert_eq!(post.author_username, "alice");
        assert_eq!(post.likes_count, 5);
        assert_eq!(post.views_count, 42);
        assert!(post.liked);
        assert!(!post.reposted);
        assert_eq!(post.image_uuids.len(), 1);
    }

    #[test]
    fn the_last_page_is_a_loaded_empty_page() {
        let FeedOutcome::Loaded(page) = classify(200, LAST_PAGE) else {
            panic!("expected loaded");
        };
        assert!(page.items.is_empty());
        assert!(!page.has_more);
        assert!(page.next_cursor.is_none());
    }

    #[test]
    fn auth_failures_are_distinguished_from_upstream_faults() {
        for status in [401, 403] {
            assert!(matches!(
                classify(status, b""),
                FeedOutcome::Unauthenticated
            ));
        }
        for (status, body) in [
            (500, &b""[..]),
            (503, &b"{}"[..]),
            (302, &b""[..]),
            (200, &b"{}"[..]),
            (200, &b"not json"[..]),
            (
                200,
                &br#"{"expiresAt":"x","generatedAt":"y","hasMore":false,"items":[],"nextCursor":null,"extra":1}"#[..],
            ),
        ] {
            assert!(
                matches!(classify(status, body), FeedOutcome::Unavailable),
                "{status}"
            );
        }
    }

    #[test]
    fn debug_never_prints_post_content() {
        let outcome = classify(200, PAGE);
        let rendered = format!("{outcome:?}");
        assert!(!rendered.contains("Hello feed"));
        assert!(rendered.contains("items"));
        assert!(rendered.contains("has_more"));
        assert!(rendered.contains("has_next_cursor"));
    }

    #[test]
    fn feed_url_carries_kind_refresh_and_cursor() {
        let base = "https://api.example/api/auth/feed";
        let plain = build_feed_url(base, &FeedQuery::default()).expect("url");
        let plain_pairs: Vec<(String, String)> = plain.query_pairs().into_owned().collect();
        assert_eq!(plain_pairs, vec![("take".to_string(), "20".to_string())]);

        let subscriptions = build_feed_url(
            base,
            &FeedQuery {
                kind: FeedKind::Subscriptions,
                refresh: true,
                cursor: Some("c1"),
            },
        )
        .expect("url");
        let pairs: Vec<(String, String)> = subscriptions.query_pairs().into_owned().collect();
        assert!(pairs.contains(&("kind".to_string(), "subscriptions".to_string())));
        assert!(pairs.contains(&("cursor".to_string(), "c1".to_string())));
        // Refresh is a recommendations-only flag (TS parity).
        assert!(!pairs.iter().any(|(key, _)| key == "refresh"));

        let refresh = build_feed_url(
            base,
            &FeedQuery {
                kind: FeedKind::Recommendations,
                refresh: true,
                cursor: None,
            },
        )
        .expect("url");
        let pairs: Vec<(String, String)> = refresh.query_pairs().into_owned().collect();
        assert!(pairs.contains(&("refresh".to_string(), "true".to_string())));
    }

    #[test]
    fn search_url_encodes_the_term_and_reads_a_bare_array() {
        let url = build_search_url(
            "https://api.example/api/auth/feed/search",
            "hello world",
            30,
        )
        .expect("url");
        let pairs: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        assert!(pairs.contains(&("q".to_string(), "hello world".to_string())));
        assert!(pairs.contains(&("take".to_string(), "30".to_string())));

        let value: serde_json::Value = serde_json::from_slice(PAGE).expect("page json");
        let array = serde_json::to_vec(&value["items"]).expect("array");
        let FeedOutcome::Loaded(page) = classify_search(200, &array) else {
            panic!("expected loaded search page");
        };
        assert_eq!(page.items.len(), 1);
        assert!(!page.has_more);
        assert!(page.next_cursor.is_none());
        assert!(matches!(
            classify_search(401, b"[]"),
            FeedOutcome::Unauthenticated
        ));
        assert!(matches!(
            classify_search(200, b"{}"),
            FeedOutcome::Unavailable
        ));
    }
}
