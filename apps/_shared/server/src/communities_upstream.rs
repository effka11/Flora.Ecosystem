#![forbid(unsafe_code)]
//! Shell → `flora-api` community read ports (`166a`, `168a`).
//!
//! The `/communities` page (wave 167) reads the viewer's recommended
//! communities; the community profile read (168a) serves the later
//! `/communities/{slug}` page. Both use the server-side access token. Request/response types are the generated
//! `flora-client-api-contracts` copies — the shell cannot import
//! `flora-content-contracts`, and a hand-written mirror is forbidden
//! (`next_architecture.md` §5).
//!
//! The reads are fail-closed: an unconfigured upstream keeps the page unmounted,
//! a dead token drops the shell session, a missing community is a miss (404:
//! absent or private without membership), and a transport, status or contract
//! fault is a retry page, never an empty recommendation list. Bodies are capped
//! and never logged.

use std::fmt;
use std::time::Duration;

use flora_client_api_contracts::RecommendedCommunitiesDto;
use flora_client_api_contracts::generated::CommunityProfileDto;

use crate::epoch_check::BoxFuture;

/// Recommendation page path on `flora-api` (Bearer access token).
pub const COMMUNITIES_RECOMMENDED_PATH: &str = "/api/auth/communities/recommended";

/// Community profile path prefix on `flora-api` (Bearer access token); the
/// validated slug is appended verbatim.
pub const COMMUNITIES_PROFILE_PATH_PREFIX: &str = "/api/auth/communities/slug/";

/// Owned-communities path on `flora-api` (Bearer access token).
pub const COMMUNITIES_OWNED_PATH: &str = "/api/auth/communities/owned";

/// Upstream request timeout.
pub const COMMUNITIES_UPSTREAM_TIMEOUT_SECONDS: u64 = 5;

/// Maximum accepted communities response body (100 cards, the upstream clamp).
pub const COMMUNITIES_UPSTREAM_MAX_BODY_BYTES: usize = 256 * 1024;

/// Lowest `take` the upstream honours; larger and smaller values are clamped.
const RECOMMENDED_TAKE_MIN: u16 = 1;
/// Highest `take` the upstream honours; larger and smaller values are clamped.
const RECOMMENDED_TAKE_MAX: u16 = 100;

/// Outcome of one community read.
///
/// `T` is the closed payload of the read: [`RecommendedCommunitiesDto`] for the
/// recommendation page and [`CommunityProfileDto`] for one community profile.
pub enum CommunitiesOutcome<T = RecommendedCommunitiesDto> {
    /// The read was parsed into its closed DTO.
    Loaded(T),
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The community is absent or private without membership (profile read).
    NotFound,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

/// Safe `Debug` projection of one parsed payload; never includes names or slugs.
trait OutcomeSummary {
    fn summary(&self) -> String;
}

impl OutcomeSummary for RecommendedCommunitiesDto {
    fn summary(&self) -> String {
        format!("items: {}", self.items.len())
    }
}

impl OutcomeSummary for CommunityProfileDto {
    fn summary(&self) -> String {
        String::from("profile")
    }
}

impl OutcomeSummary for Vec<CommunityProfileDto> {
    fn summary(&self) -> String {
        format!("owned: {}", self.len())
    }
}

impl<T: OutcomeSummary> fmt::Debug for CommunitiesOutcome<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loaded(payload) => write!(formatter, "Loaded {{ {} }}", payload.summary()),
            Self::Unauthenticated => formatter.write_str("Unauthenticated"),
            Self::NotFound => formatter.write_str("NotFound"),
            Self::Unavailable => formatter.write_str("Unavailable"),
        }
    }
}

/// Community transport failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CommunitiesUpstreamError {
    /// The request could not be built (invalid base/path).
    #[error("communities upstream url is invalid")]
    InvalidUrl,
    /// The HTTP client could not be built or the request failed.
    #[error("communities upstream is unavailable")]
    Client,
}

/// Shell → `flora-api` community read port.
pub trait CommunitiesUpstream: Send + Sync {
    /// Reads the recommendation page with the server-side token.
    fn recommended<'a>(
        &'a self,
        access_token: &'a str,
        take: u16,
    ) -> BoxFuture<'a, Result<CommunitiesOutcome, CommunitiesUpstreamError>>;

    /// Reads one community profile by slug with the server-side token.
    ///
    /// Recommendation-only stubs inherit the fail-closed
    /// [`CommunitiesOutcome::Unavailable`]: a port that does not implement the
    /// profile read must never look like a miss.
    fn profile<'a>(
        &'a self,
        _access_token: &'a str,
        _slug: &'a str,
    ) -> BoxFuture<'a, Result<CommunitiesOutcome<CommunityProfileDto>, CommunitiesUpstreamError>>
    {
        Box::pin(async { Ok(CommunitiesOutcome::Unavailable) })
    }

    /// Reads the communities owned by the viewer (`GET /api/auth/communities/owned`).
    ///
    /// Profile-only stubs inherit the fail-closed
    /// [`CommunitiesOutcome::Unavailable`].
    fn owned<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<CommunitiesOutcome<Vec<CommunityProfileDto>>, CommunitiesUpstreamError>>
    {
        Box::pin(async { Ok(CommunitiesOutcome::Unavailable) })
    }
}

/// `reqwest` community read transport.
#[derive(Debug, Clone)]
pub struct ReqwestCommunitiesUpstream {
    client: reqwest::Client,
    recommended_url: String,
    profile_url_prefix: String,
    owned_url: String,
    max_body_bytes: usize,
}

impl ReqwestCommunitiesUpstream {
    /// Builds the transport for one `flora-api` base.
    ///
    /// # Errors
    ///
    /// Returns [`CommunitiesUpstreamError::InvalidUrl`] for a base/path the
    /// request builder rejects and [`CommunitiesUpstreamError::Client`] when the
    /// HTTP client cannot be created.
    pub fn new(base: &str) -> Result<Self, CommunitiesUpstreamError> {
        let recommended_url = flora_client_http::join_url(base, COMMUNITIES_RECOMMENDED_PATH)
            .map_err(|_| CommunitiesUpstreamError::InvalidUrl)?;
        let profile_url_prefix = flora_client_http::join_url(base, COMMUNITIES_PROFILE_PATH_PREFIX)
            .map_err(|_| CommunitiesUpstreamError::InvalidUrl)?;
        let owned_url = flora_client_http::join_url(base, COMMUNITIES_OWNED_PATH)
            .map_err(|_| CommunitiesUpstreamError::InvalidUrl)?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(COMMUNITIES_UPSTREAM_TIMEOUT_SECONDS))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| CommunitiesUpstreamError::Client)?;
        Ok(Self {
            client,
            recommended_url,
            profile_url_prefix,
            owned_url,
            max_body_bytes: COMMUNITIES_UPSTREAM_MAX_BODY_BYTES,
        })
    }

    /// Overrides the response body cap (tests).
    #[must_use]
    pub fn with_max_body_bytes(mut self, max_body_bytes: usize) -> Self {
        self.max_body_bytes = max_body_bytes.max(1);
        self
    }
}

impl CommunitiesUpstream for ReqwestCommunitiesUpstream {
    fn recommended<'a>(
        &'a self,
        access_token: &'a str,
        take: u16,
    ) -> BoxFuture<'a, Result<CommunitiesOutcome, CommunitiesUpstreamError>> {
        Box::pin(async move {
            let take = take.clamp(RECOMMENDED_TAKE_MIN, RECOMMENDED_TAKE_MAX);
            // `take` is a clamped integer, so it needs no query encoding; the
            // joined URL carries no query of its own.
            let url = format!("{}?take={take}", self.recommended_url);
            let Some((status, body)) =
                read_json(&self.client, &url, access_token, self.max_body_bytes).await
            else {
                return Ok(CommunitiesOutcome::Unavailable);
            };
            Ok(classify_recommended(status, &body))
        })
    }

    fn profile<'a>(
        &'a self,
        access_token: &'a str,
        slug: &'a str,
    ) -> BoxFuture<'a, Result<CommunitiesOutcome<CommunityProfileDto>, CommunitiesUpstreamError>>
    {
        Box::pin(async move {
            // No percent-encoder exists in this crate: only the upstream's own
            // slug alphabet reaches the path, and anything else is a miss
            // without a request.
            if !is_profile_slug(slug) {
                return Ok(CommunitiesOutcome::NotFound);
            }
            let url = format!("{}{slug}", self.profile_url_prefix);
            let Some((status, body)) =
                read_json(&self.client, &url, access_token, self.max_body_bytes).await
            else {
                return Ok(CommunitiesOutcome::Unavailable);
            };
            Ok(classify_profile(status, &body))
        })
    }

    fn owned<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, Result<CommunitiesOutcome<Vec<CommunityProfileDto>>, CommunitiesUpstreamError>>
    {
        Box::pin(async move {
            let Some((status, body)) = read_json(
                &self.client,
                &self.owned_url,
                access_token,
                self.max_body_bytes,
            )
            .await
            else {
                return Ok(CommunitiesOutcome::Unavailable);
            };
            Ok(classify_owned(status, &body))
        })
    }
}

/// The upstream slug alphabet: non-empty ASCII alphanumerics, `-` and `_`.
fn is_profile_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn classify_recommended(status: u16, body: &[u8]) -> CommunitiesOutcome {
    match status {
        200 => serde_json::from_slice::<RecommendedCommunitiesDto>(body)
            .map_or(CommunitiesOutcome::Unavailable, CommunitiesOutcome::Loaded),
        401 | 403 => CommunitiesOutcome::Unauthenticated,
        _ => CommunitiesOutcome::Unavailable,
    }
}

fn classify_profile(status: u16, body: &[u8]) -> CommunitiesOutcome<CommunityProfileDto> {
    match status {
        200 => serde_json::from_slice::<CommunityProfileDto>(body)
            .map_or(CommunitiesOutcome::Unavailable, CommunitiesOutcome::Loaded),
        401 | 403 => CommunitiesOutcome::Unauthenticated,
        404 => CommunitiesOutcome::NotFound,
        _ => CommunitiesOutcome::Unavailable,
    }
}

fn classify_owned(status: u16, body: &[u8]) -> CommunitiesOutcome<Vec<CommunityProfileDto>> {
    match status {
        200 => serde_json::from_slice::<Vec<CommunityProfileDto>>(body)
            .map_or(CommunitiesOutcome::Unavailable, CommunitiesOutcome::Loaded),
        401 | 403 => CommunitiesOutcome::Unauthenticated,
        _ => CommunitiesOutcome::Unavailable,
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

    const PAGE: &[u8] = br#"{
      "items": [
        {
          "communityId": "0b5a1d5e-1f4e-4d59-9f2a-6c1f2a7f4c11",
          "name": "Rustaceans",
          "slug": "rustaceans",
          "memberCount": 48,
          "avatarUuid": "9d7c0f2e-5a3b-4c8d-8e1f-2b3a4c5d6e7f"
        },
        {
          "communityId": "1c6b2e6f-2a5f-4e6a-8f3b-7d2f3b8f5d22",
          "name": "Quiet Corner",
          "slug": "quiet-corner",
          "memberCount": 0,
          "avatarUuid": null
        }
      ],
      "generatedAt": "2026-12-13T10:00:00.000Z",
      "expiresAt": "2026-12-13T10:05:00.000Z"
    }"#;

    const PROFILE: &[u8] = br#"{
      "communityId": "1c6b2e6f-2a5f-4e6a-8f3b-7d2f3b8f5d22",
      "name": "Quiet Corner",
      "slug": "quiet-corner",
      "memberCount": 0,
      "role": null,
      "avatarUuid": null,
      "isPrivate": null
    }"#;

    #[derive(Default)]
    struct Seen {
        authorization: Option<String>,
        query: Option<String>,
    }

    async fn spawn_stub(status: StatusCode, body: impl Into<String>) -> (String, Arc<Mutex<Seen>>) {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let shared = Arc::clone(&seen);
        let body = body.into();
        let app = Router::new().route(
            COMMUNITIES_RECOMMENDED_PATH,
            get(move |headers: HeaderMap, uri: Uri| {
                {
                    let mut seen = shared.lock().expect("seen");
                    seen.authorization = headers
                        .get("authorization")
                        .and_then(|value| value.to_str().ok())
                        .map(ToOwned::to_owned);
                    seen.query = uri.query().map(ToOwned::to_owned);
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

    #[derive(Default)]
    struct SeenProfile {
        authorization: Option<String>,
        path: Option<String>,
        requests: usize,
    }

    async fn spawn_profile_stub(
        status: StatusCode,
        body: impl Into<String>,
    ) -> (String, Arc<Mutex<SeenProfile>>) {
        let seen = Arc::new(Mutex::new(SeenProfile::default()));
        let shared = Arc::clone(&seen);
        let body = body.into();
        let app = Router::new().route(
            "/api/auth/communities/slug/{slug}",
            get(move |headers: HeaderMap, uri: Uri| {
                {
                    let mut seen = shared.lock().expect("seen");
                    seen.requests += 1;
                    seen.path = Some(uri.path().to_owned());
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
    async fn a_loaded_page_keeps_an_explicit_null_avatar_and_sends_take() {
        let (base, seen) = spawn_stub(StatusCode::OK, String::from_utf8_lossy(PAGE)).await;
        let upstream = ReqwestCommunitiesUpstream::new(&base).expect("transport");
        let outcome = upstream.recommended("access-1", 5).await.expect("read");
        let CommunitiesOutcome::Loaded(page) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].name, "Rustaceans");
        assert!(page.items[0].avatar_uuid.is_some());
        assert!(page.items[1].avatar_uuid.is_none());
        assert_eq!(page.items[1].member_count, 0);
        assert_eq!(page.generated_at, "2026-12-13T10:00:00.000Z");
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.query.as_deref(), Some("take=5"));
        assert_eq!(seen.authorization.as_deref(), Some("Bearer access-1"));
    }

    #[tokio::test]
    async fn take_is_clamped_to_the_upstream_band() {
        let (base, seen) = spawn_stub(StatusCode::OK, String::from_utf8_lossy(PAGE)).await;
        let upstream = ReqwestCommunitiesUpstream::new(&base).expect("transport");
        assert!(matches!(
            upstream.recommended("access-1", 0).await.expect("read"),
            CommunitiesOutcome::Loaded(_)
        ));
        assert_eq!(seen.lock().expect("seen").query.as_deref(), Some("take=1"));
        assert!(matches!(
            upstream
                .recommended("access-1", u16::MAX)
                .await
                .expect("read"),
            CommunitiesOutcome::Loaded(_)
        ));
        assert_eq!(
            seen.lock().expect("seen").query.as_deref(),
            Some("take=100")
        );
    }

    #[tokio::test]
    async fn an_oversized_response_is_unavailable() {
        let (base, _seen) = spawn_stub(StatusCode::OK, "x".repeat(1024)).await;
        let upstream = ReqwestCommunitiesUpstream::new(&base)
            .expect("transport")
            .with_max_body_bytes(64);
        assert!(matches!(
            upstream.recommended("access-1", 10).await.expect("read"),
            CommunitiesOutcome::Unavailable
        ));
    }

    #[test]
    fn auth_failures_are_distinguished_from_upstream_faults() {
        for status in [401, 403] {
            assert!(matches!(
                classify_recommended(status, b""),
                CommunitiesOutcome::Unauthenticated
            ));
        }
        for status in [302, 404, 429, 500, 503] {
            assert!(matches!(
                classify_recommended(status, b""),
                CommunitiesOutcome::Unavailable
            ));
        }
    }

    #[test]
    fn malformed_and_unknown_field_bodies_are_unavailable() {
        for body in [
            b"not json".as_slice(),
            // Missing the required timestamp pair.
            br#"{"items":[]}"#,
            // Unknown top-level field: the page is closed.
            br#"{"items":[],"generatedAt":"g","expiresAt":"e","total":0}"#,
            // Unknown card field: each card is closed too.
            br#"{"items":[{"communityId":"c","name":"n","slug":"s","memberCount":1,"avatarUuid":null,"rank":1}],"generatedAt":"g","expiresAt":"e"}"#,
            // A negative member counter is not representable.
            br#"{"items":[{"communityId":"c","name":"n","slug":"s","memberCount":-1,"avatarUuid":null}],"generatedAt":"g","expiresAt":"e"}"#,
        ] {
            assert!(
                matches!(
                    classify_recommended(200, body),
                    CommunitiesOutcome::Unavailable
                ),
                "accepted {body:?}"
            );
        }
    }

    #[test]
    fn debug_never_prints_a_community_name() {
        let outcome = classify_recommended(200, PAGE);
        let rendered = format!("{outcome:?}");
        assert!(!rendered.contains("Rustaceans"));
        assert!(!rendered.contains("rustaceans"));
        assert!(rendered.contains("items"));
    }

    #[tokio::test]
    async fn a_loaded_profile_keeps_explicit_nulls_and_sends_the_slug() {
        let (base, seen) =
            spawn_profile_stub(StatusCode::OK, String::from_utf8_lossy(PROFILE)).await;
        let upstream = ReqwestCommunitiesUpstream::new(&base).expect("transport");
        let outcome = upstream
            .profile("access-1", "quiet-corner")
            .await
            .expect("read");
        let CommunitiesOutcome::Loaded(profile) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert_eq!(profile.slug, "quiet-corner");
        assert_eq!(profile.member_count, 0);
        assert!(profile.role.is_none());
        assert!(profile.avatar_uuid.is_none());
        assert!(profile.is_private.is_none());
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.requests, 1);
        assert_eq!(
            seen.path.as_deref(),
            Some("/api/auth/communities/slug/quiet-corner")
        );
        assert_eq!(seen.authorization.as_deref(), Some("Bearer access-1"));
    }

    #[tokio::test]
    async fn profile_auth_absence_and_faults_are_distinguished() {
        for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
            let (base, _seen) = spawn_profile_stub(status, "{}").await;
            let upstream = ReqwestCommunitiesUpstream::new(&base).expect("transport");
            assert!(
                matches!(
                    upstream
                        .profile("access-1", "quiet-corner")
                        .await
                        .expect("read"),
                    CommunitiesOutcome::Unauthenticated
                ),
                "{status}"
            );
        }

        let (base, _seen) =
            spawn_profile_stub(StatusCode::NOT_FOUND, r#"{"error":"missing"}"#).await;
        let upstream = ReqwestCommunitiesUpstream::new(&base).expect("transport");
        assert!(matches!(
            upstream
                .profile("access-1", "quiet-corner")
                .await
                .expect("read"),
            CommunitiesOutcome::NotFound
        ));

        for status in [
            StatusCode::FOUND,
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::INTERNAL_SERVER_ERROR,
            StatusCode::SERVICE_UNAVAILABLE,
        ] {
            let (base, _seen) = spawn_profile_stub(status, "{}").await;
            let upstream = ReqwestCommunitiesUpstream::new(&base).expect("transport");
            assert!(
                matches!(
                    upstream
                        .profile("access-1", "quiet-corner")
                        .await
                        .expect("read"),
                    CommunitiesOutcome::Unavailable
                ),
                "{status}"
            );
        }
    }

    #[tokio::test]
    async fn an_oversized_profile_is_unavailable() {
        let (base, _seen) = spawn_profile_stub(StatusCode::OK, "x".repeat(1024)).await;
        let upstream = ReqwestCommunitiesUpstream::new(&base)
            .expect("transport")
            .with_max_body_bytes(64);
        assert!(matches!(
            upstream
                .profile("access-1", "quiet-corner")
                .await
                .expect("read"),
            CommunitiesOutcome::Unavailable
        ));
    }

    #[tokio::test]
    async fn an_invalid_slug_is_not_found_without_a_request() {
        let (base, seen) =
            spawn_profile_stub(StatusCode::OK, String::from_utf8_lossy(PROFILE)).await;
        let upstream = ReqwestCommunitiesUpstream::new(&base).expect("transport");
        for slug in [
            "",
            " ",
            "quiet corner",
            "quiet/corner",
            "quiet?x=1",
            "quiet%2Fcorner",
            "quiet.corner",
            "quiet:corner",
        ] {
            assert!(
                matches!(
                    upstream.profile("access-1", slug).await.expect("read"),
                    CommunitiesOutcome::NotFound
                ),
                "{slug:?}"
            );
        }
        assert_eq!(seen.lock().expect("seen").requests, 0);
    }

    #[test]
    fn malformed_and_unknown_profile_bodies_are_unavailable() {
        for body in [
            b"not json".as_slice(),
            // Missing a required field.
            br#"{"communityId":"c","name":"n","slug":"s","memberCount":1,"role":null,"avatarUuid":null}"#,
            // Missing a nullable field: the explicit null is part of the contract.
            br#"{"communityId":"c","name":"n","slug":"s","memberCount":1,"avatarUuid":null,"isPrivate":null}"#,
            // Unknown field: the profile is closed.
            br#"{"communityId":"c","name":"n","slug":"s","memberCount":1,"role":null,"avatarUuid":null,"isPrivate":null,"description":"d"}"#,
            // A negative member counter is not representable.
            br#"{"communityId":"c","name":"n","slug":"s","memberCount":-1,"role":null,"avatarUuid":null,"isPrivate":null}"#,
        ] {
            assert!(
                matches!(
                    classify_profile(200, body),
                    CommunitiesOutcome::Unavailable
                ),
                "accepted {body:?}"
            );
        }
    }

    #[test]
    fn profile_statuses_are_classified() {
        for status in [401, 403] {
            assert!(matches!(
                classify_profile(status, b""),
                CommunitiesOutcome::Unauthenticated
            ));
        }
        assert!(matches!(
            classify_profile(404, b""),
            CommunitiesOutcome::NotFound
        ));
        for status in [200, 302, 429, 500, 503] {
            assert!(
                matches!(
                    classify_profile(status, b""),
                    CommunitiesOutcome::Unavailable
                ),
                "{status}"
            );
        }
    }

    #[test]
    fn debug_never_prints_a_profile_name_or_slug() {
        let outcome = classify_profile(200, PROFILE);
        let rendered = format!("{outcome:?}");
        assert!(!rendered.contains("Quiet Corner"));
        assert!(!rendered.contains("quiet-corner"));
        assert!(rendered.contains("profile"));
    }

    struct RecommendationOnly;

    impl CommunitiesUpstream for RecommendationOnly {
        fn recommended<'a>(
            &'a self,
            _access_token: &'a str,
            _take: u16,
        ) -> BoxFuture<'a, Result<CommunitiesOutcome, CommunitiesUpstreamError>> {
            Box::pin(async { Ok(CommunitiesOutcome::Unavailable) })
        }
    }

    const OWNED: &[u8] = br#"[{"communityId":"1c6b2e6f-2a5f-4e6a-8f3b-7d2f3b8f5d22","name":"Quiet Corner","slug":"quiet-corner","memberCount":3,"role":"Owner","avatarUuid":null,"isPrivate":true}]"#;

    #[derive(Default)]
    struct SeenOwned {
        authorization: Option<String>,
        path: Option<String>,
    }

    async fn spawn_owned_stub(
        status: StatusCode,
        body: impl Into<String>,
    ) -> (String, Arc<Mutex<SeenOwned>>) {
        let seen = Arc::new(Mutex::new(SeenOwned::default()));
        let shared = Arc::clone(&seen);
        let body = body.into();
        let app = Router::new().route(
            COMMUNITIES_OWNED_PATH,
            get(move |headers: HeaderMap, uri: Uri| {
                {
                    let mut seen = shared.lock().expect("seen");
                    seen.path = Some(uri.path().to_owned());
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
    async fn a_loaded_owned_list_keeps_nulls_and_sends_the_owned_path() {
        let (base, seen) = spawn_owned_stub(StatusCode::OK, String::from_utf8_lossy(OWNED)).await;
        let upstream = ReqwestCommunitiesUpstream::new(&base).expect("transport");
        let outcome = upstream.owned("access-1").await.expect("read");
        let CommunitiesOutcome::Loaded(items) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].slug, "quiet-corner");
        assert!(items[0].avatar_uuid.is_none());
        assert_eq!(items[0].role.as_deref(), Some("Owner"));
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.path.as_deref(), Some(COMMUNITIES_OWNED_PATH));
        assert_eq!(seen.authorization.as_deref(), Some("Bearer access-1"));
    }

    #[test]
    fn owned_statuses_are_classified() {
        for status in [401, 403] {
            assert!(matches!(
                classify_owned(status, b""),
                CommunitiesOutcome::Unauthenticated
            ));
        }
        for status in [200, 302, 404, 429, 500, 503] {
            assert!(matches!(
                classify_owned(status, b""),
                CommunitiesOutcome::Unavailable
            ));
        }
        assert!(matches!(
            classify_owned(200, OWNED),
            CommunitiesOutcome::Loaded(_)
        ));
    }

    #[test]
    fn malformed_and_unknown_owned_bodies_are_unavailable() {
        for body in [
            b"not json".as_slice(),
            br#"{}"#,
            br#"[{"communityId":"c","name":"n","slug":"s","memberCount":1,"role":"Owner","avatarUuid":null,"isPrivate":false,"extra":1}]"#,
        ] {
            assert!(
                matches!(classify_owned(200, body), CommunitiesOutcome::Unavailable),
                "accepted {body:?}"
            );
        }
    }

    #[test]
    fn debug_never_prints_an_owned_name() {
        let outcome = classify_owned(200, OWNED);
        let rendered = format!("{outcome:?}");
        assert!(!rendered.contains("Quiet Corner"));
        assert!(!rendered.contains("quiet-corner"));
        assert!(rendered.contains("owned: 1"));
    }

    #[tokio::test]
    async fn recommendation_only_stubs_fail_the_profile_read_closed() {
        assert!(matches!(
            RecommendationOnly
                .profile("access-1", "quiet-corner")
                .await
                .expect("read"),
            CommunitiesOutcome::Unavailable
        ));
    }

    #[tokio::test]
    async fn recommendation_only_stubs_fail_the_owned_read_closed() {
        assert!(matches!(
            RecommendationOnly.owned("access-1").await.expect("read"),
            CommunitiesOutcome::Unavailable
        ));
    }
}
