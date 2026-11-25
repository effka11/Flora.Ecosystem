#![forbid(unsafe_code)]
//! Shell → `flora-api` notification inbox port (`P6-2m`).
//!
//! The shell is the single browser edge: `/notifications` and the
//! `/api/notifications` refresh route read the viewer's inbox with the
//! server-side access token. Request/response types are the generated
//! `flora-client-api-contracts` copies — the shell cannot import
//! `flora-notifications-contracts`, and a hand-written mirror is forbidden
//! (`next_architecture.md` §5).
//!
//! The upstream list is a bare array of closed items; the unread counter comes
//! from its own endpoint. Both are read concurrently and assembled into
//! [`NotificationsPageDto`]; either failure fails the whole read so the page
//! never shows a list with a stale counter. Bodies are capped and never logged.

use std::fmt;
use std::time::Duration;

use flora_client_api_contracts::{
    NotificationItemDto, NotificationsPageDto, NotificationsUnreadDto,
};

use crate::epoch_check::BoxFuture;

/// Inbox list path on `flora-api` (Bearer access token).
pub const NOTIFICATIONS_LIST_PATH: &str = "/api/auth/notifications";
/// Unread counter path on `flora-api` (Bearer access token).
pub const NOTIFICATIONS_UNREAD_PATH: &str = "/api/auth/notifications/unread-count";
/// Upstream request timeout.
pub const NOTIFICATIONS_UPSTREAM_TIMEOUT_SECONDS: u64 = 5;
/// Maximum accepted inbox response body (50 rows, default upstream page size).
pub const NOTIFICATIONS_UPSTREAM_MAX_BODY_BYTES: usize = 256 * 1024;
/// Maximum accepted unread-counter response body.
pub const NOTIFICATIONS_UNREAD_MAX_BODY_BYTES: usize = 4 * 1024;

/// Outcome of one inbox read.
pub enum NotificationsOutcome {
    /// Both the rows and the unread counter were read and parsed.
    Loaded(NotificationsPageDto),
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

impl fmt::Debug for NotificationsOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loaded(page) => formatter
                .debug_struct("Loaded")
                .field("items", &page.items.len())
                .field("unread_count", &page.unread_count)
                .finish(),
            Self::Unauthenticated => formatter.write_str("Unauthenticated"),
            Self::Unavailable => formatter.write_str("Unavailable"),
        }
    }
}

/// Notification transport failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotificationsUpstreamError {
    /// The request could not be built (invalid base/path).
    #[error("notifications upstream url is invalid")]
    InvalidUrl,
    /// The HTTP client could not be built or the request failed.
    #[error("notifications upstream is unavailable")]
    Client,
}

/// Shell → `flora-api` notification inbox port.
pub trait NotificationsUpstream: Send + Sync {
    /// Reads the inbox page and the unread counter with the server-side token.
    fn page<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, Result<NotificationsOutcome, NotificationsUpstreamError>>;
}

/// `reqwest` notification transport.
#[derive(Debug, Clone)]
pub struct ReqwestNotificationsUpstream {
    client: reqwest::Client,
    list_url: String,
    unread_url: String,
    max_body_bytes: usize,
}

impl ReqwestNotificationsUpstream {
    /// Builds the transport for one `flora-api` base.
    ///
    /// # Errors
    ///
    /// Returns [`NotificationsUpstreamError::InvalidUrl`] for a base/path the
    /// request builder rejects and [`NotificationsUpstreamError::Client`] when
    /// the HTTP client cannot be created.
    pub fn new(base: &str) -> Result<Self, NotificationsUpstreamError> {
        let list_url = flora_client_http::join_url(base, NOTIFICATIONS_LIST_PATH)
            .map_err(|_| NotificationsUpstreamError::InvalidUrl)?;
        let unread_url = flora_client_http::join_url(base, NOTIFICATIONS_UNREAD_PATH)
            .map_err(|_| NotificationsUpstreamError::InvalidUrl)?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(NOTIFICATIONS_UPSTREAM_TIMEOUT_SECONDS))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| NotificationsUpstreamError::Client)?;
        Ok(Self {
            client,
            list_url,
            unread_url,
            max_body_bytes: NOTIFICATIONS_UPSTREAM_MAX_BODY_BYTES,
        })
    }

    /// Overrides the response body cap (tests).
    #[must_use]
    pub fn with_max_body_bytes(mut self, max_body_bytes: usize) -> Self {
        self.max_body_bytes = max_body_bytes.max(1);
        self
    }
}

impl NotificationsUpstream for ReqwestNotificationsUpstream {
    fn page<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, Result<NotificationsOutcome, NotificationsUpstreamError>> {
        Box::pin(async move {
            let list = get_capped(
                &self.client,
                &self.list_url,
                access_token,
                self.max_body_bytes,
            );
            let unread = get_capped(
                &self.client,
                &self.unread_url,
                access_token,
                NOTIFICATIONS_UNREAD_MAX_BODY_BYTES.min(self.max_body_bytes),
            );
            let (list, unread) = tokio::join!(list, unread);
            match (list, unread) {
                (Ok(list), Ok(unread)) => Ok(classify_page(list, unread)),
                _ => Ok(NotificationsOutcome::Unavailable),
            }
        })
    }
}

/// One bounded upstream response.
struct CappedResponse {
    status: u16,
    body: Vec<u8>,
}

async fn get_capped(
    client: &reqwest::Client,
    url: &str,
    access_token: &str,
    max_body_bytes: usize,
) -> Result<CappedResponse, ()> {
    let response = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|_| ())?;
    let status = response.status().as_u16();
    let body = read_capped(response, max_body_bytes).await.ok_or(())?;
    Ok(CappedResponse { status, body })
}

fn classify_page(list: CappedResponse, unread: CappedResponse) -> NotificationsOutcome {
    if list.status == 401 || unread.status == 401 {
        return NotificationsOutcome::Unauthenticated;
    }
    if list.status != 200 || unread.status != 200 {
        return NotificationsOutcome::Unavailable;
    }
    let Ok(items) = serde_json::from_slice::<Vec<NotificationItemDto>>(&list.body) else {
        return NotificationsOutcome::Unavailable;
    };
    let Ok(counter) = serde_json::from_slice::<NotificationsUnreadDto>(&unread.body) else {
        return NotificationsOutcome::Unavailable;
    };
    NotificationsOutcome::Loaded(NotificationsPageDto {
        items,
        unread_count: counter.unread_count,
    })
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

    fn response(status: u16, body: &[u8]) -> CappedResponse {
        CappedResponse {
            status,
            body: body.to_vec(),
        }
    }

    const ITEMS: &[u8] = br#"[
      {"notificationUuid":"44444444-4444-4444-8444-444444444444","type":"like","category":"social","text":"Alice liked your post","createdAt":"2026-11-24T10:00:00Z","isRead":false,"postUuid":"8e3f8f7c-3a0f-4c12-9d6f-3a8a4f2b1c9d","commentUuid":null},
      {"notificationUuid":"55555555-5555-4555-8555-555555555555","type":"follow","category":"social","text":"Bob started following you","createdAt":"2026-11-24T09:00:00Z","isRead":true,"postUuid":null,"commentUuid":null}
    ]"#;
    const UNREAD: &[u8] = br#"{"unreadCount":1}"#;

    #[test]
    fn a_loaded_page_carries_the_rows_and_the_counter() {
        let outcome = classify_page(response(200, ITEMS), response(200, UNREAD));
        let NotificationsOutcome::Loaded(page) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].type_, "like");
        assert!(!page.items[0].is_read);
        assert!(page.items[1].is_read);
        assert_eq!(page.unread_count, 1);
    }

    #[test]
    fn an_empty_inbox_is_a_loaded_page() {
        let outcome = classify_page(response(200, b"[]"), response(200, b"{\"unreadCount\":0}"));
        let NotificationsOutcome::Loaded(page) = outcome else {
            panic!("expected loaded, got {outcome:?}");
        };
        assert!(page.items.is_empty());
        assert_eq!(page.unread_count, 0);
    }

    #[test]
    fn auth_failures_are_distinguished_from_upstream_faults() {
        for (list, unread) in [
            (response(401, b""), response(200, UNREAD)),
            (response(200, ITEMS), response(401, b"")),
        ] {
            assert!(matches!(
                classify_page(list, unread),
                NotificationsOutcome::Unauthenticated
            ));
        }
        for (list, unread) in [
            (response(500, b""), response(200, UNREAD)),
            (response(200, ITEMS), response(503, b"")),
            (response(302, b""), response(200, UNREAD)),
            (response(200, b"{}"), response(200, UNREAD)),
            (response(200, ITEMS), response(200, b"{}")),
            // Unknown fields make the closed item contract fail closed.
            (
                response(
                    200,
                    br#"[{"notificationUuid":"x","type":"like","category":"social","text":"t","createdAt":"c","isRead":false,"postUuid":null,"commentUuid":null,"actor":"eve"}]"#,
                ),
                response(200, UNREAD),
            ),
            // Negative counters are not representable.
            (response(200, ITEMS), response(200, b"{\"unreadCount\":-1}")),
        ] {
            assert!(matches!(
                classify_page(list, unread),
                NotificationsOutcome::Unavailable
            ));
        }
    }

    #[test]
    fn debug_never_prints_notification_text() {
        let outcome = classify_page(response(200, ITEMS), response(200, UNREAD));
        let rendered = format!("{outcome:?}");
        assert!(!rendered.contains("Alice liked your post"));
        assert!(rendered.contains("items"));
        assert!(rendered.contains("unread_count"));
    }
}
