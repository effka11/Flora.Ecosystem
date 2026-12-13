#![forbid(unsafe_code)]
//! Shell → `flora-api` community recommendation read port (`166a`).
//!
//! The `/communities` page (wave 167) reads the viewer's recommended
//! communities with the server-side access token. Request/response types are
//! the generated `flora-client-api-contracts` copies — the shell cannot import
//! `flora-content-contracts`, and a hand-written mirror is forbidden
//! (`next_architecture.md` §5).
//!
//! The read is fail-closed: an unconfigured upstream keeps the page unmounted, a
//! dead token drops the shell session, and a transport, status or contract fault
//! is a retry page, never an empty recommendation list. Bodies are capped and
//! never logged.

use std::fmt;
use std::time::Duration;

use flora_client_api_contracts::RecommendedCommunitiesDto;

use crate::epoch_check::BoxFuture;

/// Recommendation page path on `flora-api` (Bearer access token).
pub const COMMUNITIES_RECOMMENDED_PATH: &str = "/api/auth/communities/recommended";

/// Upstream request timeout.
pub const COMMUNITIES_UPSTREAM_TIMEOUT_SECONDS: u64 = 5;

/// Maximum accepted recommendation response body (100 cards, the upstream clamp).
pub const COMMUNITIES_UPSTREAM_MAX_BODY_BYTES: usize = 256 * 1024;

/// Lowest `take` the upstream honours; larger and smaller values are clamped.
const RECOMMENDED_TAKE_MIN: u16 = 1;
/// Highest `take` the upstream honours; larger and smaller values are clamped.
const RECOMMENDED_TAKE_MAX: u16 = 100;

/// Outcome of one recommendation read.
pub enum CommunitiesOutcome {
    /// The recommendation page was read and parsed.
    Loaded(RecommendedCommunitiesDto),
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

impl fmt::Debug for CommunitiesOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loaded(page) => formatter
                .debug_struct("Loaded")
                .field("items", &page.items.len())
                .finish(),
            Self::Unauthenticated => formatter.write_str("Unauthenticated"),
            Self::Unavailable => formatter.write_str("Unavailable"),
        }
    }
}

/// Community recommendation transport failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CommunitiesUpstreamError {
    /// The request could not be built (invalid base/path).
    #[error("communities upstream url is invalid")]
    InvalidUrl,
    /// The HTTP client could not be built or the request failed.
    #[error("communities upstream is unavailable")]
    Client,
}

/// Shell → `flora-api` community recommendation port.
pub trait CommunitiesUpstream: Send + Sync {
    /// Reads the recommendation page with the server-side token.
    fn recommended<'a>(
        &'a self,
        access_token: &'a str,
        take: u16,
    ) -> BoxFuture<'a, Result<CommunitiesOutcome, CommunitiesUpstreamError>>;
}

/// `reqwest` community recommendation transport.
#[derive(Debug, Clone)]
pub struct ReqwestCommunitiesUpstream {
    client: reqwest::Client,
    recommended_url: String,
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
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(COMMUNITIES_UPSTREAM_TIMEOUT_SECONDS))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| CommunitiesUpstreamError::Client)?;
        Ok(Self {
            client,
            recommended_url,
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
            let Ok(response) = self
                .client
                .get(url)
                .header(reqwest::header::ACCEPT, "application/json")
                .header(reqwest::header::CACHE_CONTROL, "no-cache")
                .bearer_auth(access_token)
                .send()
                .await
            else {
                return Ok(CommunitiesOutcome::Unavailable);
            };
            let status = response.status().as_u16();
            let Some(body) = read_capped(response, self.max_body_bytes).await else {
                return Ok(CommunitiesOutcome::Unavailable);
            };
            Ok(classify_recommended(status, &body))
        })
    }
}

fn classify_recommended(status: u16, body: &[u8]) -> CommunitiesOutcome {
    match status {
        200 => serde_json::from_slice::<RecommendedCommunitiesDto>(body)
            .map_or(CommunitiesOutcome::Unavailable, CommunitiesOutcome::Loaded),
        401 | 403 => CommunitiesOutcome::Unauthenticated,
        _ => CommunitiesOutcome::Unavailable,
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
}
