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

/// Shell → `flora-api` content port.
pub trait ContentUpstream: Send + Sync {
    /// Creates one post with the given server-side access token.
    fn create_post<'a>(
        &'a self,
        access_token: &'a str,
        request: &'a CreatePostRequest,
    ) -> BoxFuture<'a, Result<CreatePostOutcome, ContentUpstreamError>>;
}

/// `reqwest` content transport.
#[derive(Debug, Clone)]
pub struct ReqwestContentUpstream {
    client: reqwest::Client,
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
}
