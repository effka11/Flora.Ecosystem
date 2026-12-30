#![forbid(unsafe_code)]
//! Shell → `flora-api` unread counters for the dashboard sidebar badges.
//!
//! The Next dashboard reads two small JSON counters with the viewer's access
//! Bearer on every signed-in page:
//!
//! - `GET /api/messaging/unread-count` — conversations with unread messages;
//! - `GET /api/auth/notifications/unread-count` — unread notifications.
//!
//! The shell resolves the access token server-side and folds both counters
//! into the rendered sidebar. Counters fail closed to `0` independently: a
//! broken or slow endpoint hides its badge instead of failing the page.

use std::time::Duration;

use serde::Deserialize;

use crate::epoch_check::BoxFuture;

/// Unread conversation counter path on `flora-api` (Bearer access token).
pub const MESSAGING_UNREAD_PATH: &str = "/api/messaging/unread-count";
/// Unread notification counter path on `flora-api` (Bearer access token).
pub const NOTIFICATIONS_UNREAD_PATH: &str = "/api/auth/notifications/unread-count";
/// Upstream request timeout.
pub const UNREAD_UPSTREAM_TIMEOUT_SECONDS: u64 = 5;
/// Maximum accepted counter response body.
pub const UNREAD_MAX_BODY_BYTES: usize = 4 * 1024;

/// Unread counter pair for the dashboard sidebar badges.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnreadCounts {
    /// Conversations with at least one unread message.
    pub messages: u32,
    /// Unread notifications of the viewer.
    pub notifications: u32,
}

/// Shell → `flora-api` unread counter port.
pub trait UnreadUpstream: Send + Sync {
    /// Reads both counters with the server-side access token.
    ///
    /// Any transport or contract failure yields `0` for that counter.
    fn counts<'a>(&'a self, access_token: &'a str) -> BoxFuture<'a, UnreadCounts>;
}

/// Counter transport configuration failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum UnreadUpstreamError {
    /// The request could not be built (invalid base/path).
    #[error("unread upstream url is invalid")]
    InvalidUrl,
    /// The HTTP client could not be built.
    #[error("unread upstream is unavailable")]
    Client,
}

/// `reqwest` unread counter transport.
#[derive(Debug, Clone)]
pub struct ReqwestUnreadUpstream {
    client: reqwest::Client,
    messaging_url: String,
    notifications_url: String,
}

impl ReqwestUnreadUpstream {
    /// Builds the transport for one `flora-api` base.
    ///
    /// # Errors
    ///
    /// Returns [`UnreadUpstreamError::InvalidUrl`] for a base/path the request
    /// builder rejects and [`UnreadUpstreamError::Client`] when the HTTP client
    /// cannot be created.
    pub fn new(base: &str) -> Result<Self, UnreadUpstreamError> {
        let messaging_url = flora_client_http::join_url(base, MESSAGING_UNREAD_PATH)
            .map_err(|_| UnreadUpstreamError::InvalidUrl)?;
        let notifications_url = flora_client_http::join_url(base, NOTIFICATIONS_UNREAD_PATH)
            .map_err(|_| UnreadUpstreamError::InvalidUrl)?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(UNREAD_UPSTREAM_TIMEOUT_SECONDS))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| UnreadUpstreamError::Client)?;
        Ok(Self {
            client,
            messaging_url,
            notifications_url,
        })
    }
}

impl UnreadUpstream for ReqwestUnreadUpstream {
    fn counts<'a>(&'a self, access_token: &'a str) -> BoxFuture<'a, UnreadCounts> {
        Box::pin(async move {
            let (messages, notifications) = tokio::join!(
                read_count(&self.client, &self.messaging_url, access_token),
                read_count(&self.client, &self.notifications_url, access_token),
            );
            UnreadCounts {
                messages: messages.unwrap_or(0),
                notifications: notifications.unwrap_or(0),
            }
        })
    }
}

#[derive(Deserialize)]
struct UnreadDto {
    #[serde(rename = "unreadCount", alias = "UnreadCount", default)]
    unread_count: u32,
}

fn parse_count(body: &[u8]) -> Option<u32> {
    serde_json::from_slice::<UnreadDto>(body)
        .ok()
        .map(|dto| dto.unread_count)
}

async fn read_count(client: &reqwest::Client, url: &str, access_token: &str) -> Option<u32> {
    let response = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .bearer_auth(access_token)
        .send()
        .await
        .ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    let mut body = Vec::new();
    let mut response = response;
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len().saturating_add(chunk.len()) > UNREAD_MAX_BODY_BYTES {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    parse_count(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_both_counter_shapes() {
        assert_eq!(parse_count(br#"{"unreadCount":1}"#), Some(1));
        assert_eq!(parse_count(br#"{"UnreadCount":4}"#), Some(4));
        assert_eq!(parse_count(br#"{"unreadCount":0}"#), Some(0));
        assert_eq!(parse_count(br#"{}"#), Some(0));
    }

    #[test]
    fn rejects_malformed_or_wrong_shaped_bodies() {
        assert_eq!(parse_count(b"1"), None);
        assert_eq!(parse_count(b"not json"), None);
        assert_eq!(parse_count(br#"{"unreadCount":"1"}"#), None);
        assert_eq!(parse_count(br#"{"unreadCount":-1}"#), None);
    }
}
