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
/// Mark-all-read path on `flora-api` (POST, Bearer access token).
pub const NOTIFICATIONS_MARK_ALL_READ_PATH: &str = "/api/auth/notifications/read";
/// Delete-all path on `flora-api` (DELETE, Bearer access token).
pub const NOTIFICATIONS_DELETE_ALL_PATH: &str = "/api/auth/notifications/all";
/// Suffix of the single mark-read path (`/api/auth/notifications/{uuid}/read`).
pub const NOTIFICATIONS_MARK_READ_SUFFIX: &str = "/read";
/// Upstream request timeout.
pub const NOTIFICATIONS_UPSTREAM_TIMEOUT_SECONDS: u64 = 5;
/// Maximum accepted inbox response body (50 rows, default upstream page size).
pub const NOTIFICATIONS_UPSTREAM_MAX_BODY_BYTES: usize = 256 * 1024;
/// Maximum accepted unread-counter response body.
pub const NOTIFICATIONS_UNREAD_MAX_BODY_BYTES: usize = 4 * 1024;
/// Maximum accepted mutation response body.
pub const NOTIFICATIONS_ACTION_MAX_BODY_BYTES: usize = 4 * 1024;
/// Longest search sentence accepted from the browser (`GET /api/notifications`).
pub const NOTIFICATIONS_SEARCH_MAX_CHARS: usize = 100;

/// Inbox category tab filter (`category=social|developer`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationsCategory {
    /// Social activity notifications.
    Social,
    /// Developer / product update notifications.
    Developer,
}

impl NotificationsCategory {
    /// Parses a wire category name; `all` and unknown values yield `None`.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "social" => Some(Self::Social),
            "developer" => Some(Self::Developer),
            _ => None,
        }
    }

    /// Wire value of the category filter.
    #[must_use]
    pub const fn as_wire(self) -> &'static str {
        match self {
            Self::Social => "social",
            Self::Developer => "developer",
        }
    }
}

/// Sanitized inbox query: optional category tab and search sentence.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotificationsQuery {
    /// Category tab filter (`None` — all).
    pub category: Option<NotificationsCategory>,
    /// Trimmed search sentence (`None` — no search).
    pub search: Option<String>,
}

impl NotificationsQuery {
    /// Builds a sanitized query from raw browser input.
    ///
    /// Unknown category values degrade to `None`; search is trimmed, control
    /// characters are dropped and the sentence is capped at
    /// [`NOTIFICATIONS_SEARCH_MAX_CHARS`].
    #[must_use]
    pub fn from_raw(category: Option<&str>, search: Option<&str>) -> Self {
        let category = category.and_then(NotificationsCategory::parse);
        let search = search
            .map(str::trim)
            .filter(|sentence| !sentence.is_empty())
            .map(|sentence| {
                sentence
                    .chars()
                    .filter(|ch| !ch.is_control())
                    .take(NOTIFICATIONS_SEARCH_MAX_CHARS)
                    .collect::<String>()
            })
            .filter(|sentence| !sentence.is_empty());
        Self { category, search }
    }

    /// Whether the query narrows the inbox at all.
    #[must_use]
    pub fn is_filtered(&self) -> bool {
        self.category.is_some() || self.search.as_deref().is_some_and(|s| !s.is_empty())
    }
}

/// Validates raw search text: no control characters and at most
/// [`NOTIFICATIONS_SEARCH_MAX_CHARS`] characters after trimming.
#[must_use]
pub fn valid_notifications_search(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.chars().count() <= NOTIFICATIONS_SEARCH_MAX_CHARS
        && !trimmed.chars().any(char::is_control)
}

/// Validates a notification uuid path segment: 36-character hyphenated hex shape.
#[must_use]
pub fn valid_notification_uuid(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(index, byte)| match index {
        8 | 13 | 18 | 23 => *byte == b'-',
        _ => byte.is_ascii_hexdigit(),
    })
}

/// Outcome of one inbox mutation (`mark_read` / `mark_all_read` / `delete_all`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationsActionOutcome {
    /// The upstream committed the mutation.
    Done,
    /// The notification row does not exist for this viewer (single mark-read).
    NotFound,
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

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

    /// Reads an inbox page filtered by tab/search. The default delegates to
    /// [`Self::page`], so a transport that ignores filters stays well-typed.
    fn page_query<'a>(
        &'a self,
        access_token: &'a str,
        query: &'a NotificationsQuery,
    ) -> BoxFuture<'a, Result<NotificationsOutcome, NotificationsUpstreamError>> {
        let _ = query;
        self.page(access_token)
    }

    /// Marks one notification read (`PATCH /api/auth/notifications/{uuid}/read`).
    fn mark_read<'a>(
        &'a self,
        access_token: &'a str,
        notification_uuid: &'a str,
    ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>>;

    /// Marks every notification read (`POST /api/auth/notifications/read`).
    fn mark_all_read<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>>;

    /// Deletes every notification (`DELETE /api/auth/notifications/all`).
    fn delete_all<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>>;
}

/// `reqwest` notification transport.
#[derive(Debug, Clone)]
pub struct ReqwestNotificationsUpstream {
    client: reqwest::Client,
    list_url: String,
    unread_url: String,
    mark_all_url: reqwest::Url,
    delete_all_url: reqwest::Url,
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
        let mark_all_url = reqwest::Url::parse(
            &flora_client_http::join_url(base, NOTIFICATIONS_MARK_ALL_READ_PATH)
                .map_err(|_| NotificationsUpstreamError::InvalidUrl)?,
        )
        .map_err(|_| NotificationsUpstreamError::InvalidUrl)?;
        let delete_all_url = reqwest::Url::parse(
            &flora_client_http::join_url(base, NOTIFICATIONS_DELETE_ALL_PATH)
                .map_err(|_| NotificationsUpstreamError::InvalidUrl)?,
        )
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
            mark_all_url,
            delete_all_url,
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
            self.read_page(access_token, &NotificationsQuery::default())
                .await
        })
    }

    fn page_query<'a>(
        &'a self,
        access_token: &'a str,
        query: &'a NotificationsQuery,
    ) -> BoxFuture<'a, Result<NotificationsOutcome, NotificationsUpstreamError>> {
        Box::pin(async move { self.read_page(access_token, query).await })
    }

    fn mark_read<'a>(
        &'a self,
        access_token: &'a str,
        notification_uuid: &'a str,
    ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>> {
        Box::pin(async move {
            let url = self.mark_read_url(notification_uuid)?;
            send_mutation(
                &self.client,
                reqwest::Method::PATCH,
                url,
                access_token,
                self.action_max_body_bytes(),
            )
            .await
        })
    }

    fn mark_all_read<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>> {
        Box::pin(async move {
            send_mutation(
                &self.client,
                reqwest::Method::POST,
                self.mark_all_url.clone(),
                access_token,
                self.action_max_body_bytes(),
            )
            .await
        })
    }

    fn delete_all<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>> {
        Box::pin(async move {
            send_mutation(
                &self.client,
                reqwest::Method::DELETE,
                self.delete_all_url.clone(),
                access_token,
                self.action_max_body_bytes(),
            )
            .await
        })
    }
}

impl ReqwestNotificationsUpstream {
    fn action_max_body_bytes(&self) -> usize {
        NOTIFICATIONS_ACTION_MAX_BODY_BYTES.min(self.max_body_bytes)
    }

    async fn read_page(
        &self,
        access_token: &str,
        query: &NotificationsQuery,
    ) -> Result<NotificationsOutcome, NotificationsUpstreamError> {
        let list_url = list_url_with_query(&self.list_url, query)?;
        let list = get_capped(
            &self.client,
            list_url.as_str(),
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
    }

    fn mark_read_url(
        &self,
        notification_uuid: &str,
    ) -> Result<reqwest::Url, NotificationsUpstreamError> {
        if !valid_notification_uuid(notification_uuid) {
            return Err(NotificationsUpstreamError::InvalidUrl);
        }
        reqwest::Url::parse(&format!(
            "{}/{}{}",
            self.list_url.trim_end_matches('/'),
            notification_uuid,
            NOTIFICATIONS_MARK_READ_SUFFIX
        ))
        .map_err(|_| NotificationsUpstreamError::InvalidUrl)
    }
}

/// Appends the sanitized category/search query to the inbox list URL.
fn list_url_with_query(
    list_url: &str,
    query: &NotificationsQuery,
) -> Result<reqwest::Url, NotificationsUpstreamError> {
    let mut url =
        reqwest::Url::parse(list_url).map_err(|_| NotificationsUpstreamError::InvalidUrl)?;
    if let Some(category) = query.category {
        url.query_pairs_mut()
            .append_pair("category", category.as_wire());
    }
    if let Some(search) = query
        .search
        .as_deref()
        .map(str::trim)
        .filter(|sentence| !sentence.is_empty())
    {
        url.query_pairs_mut().append_pair("search", search);
    }
    Ok(url)
}

/// Classifies a mutation response status into a closed outcome.
fn classify_action_status(status: u16) -> NotificationsActionOutcome {
    match status {
        200 | 204 => NotificationsActionOutcome::Done,
        404 => NotificationsActionOutcome::NotFound,
        401 => NotificationsActionOutcome::Unauthenticated,
        _ => NotificationsActionOutcome::Unavailable,
    }
}

/// Sends one bounded same-token mutation and classifies the response status.
async fn send_mutation(
    client: &reqwest::Client,
    method: reqwest::Method,
    url: reqwest::Url,
    access_token: &str,
    max_body_bytes: usize,
) -> Result<NotificationsActionOutcome, NotificationsUpstreamError> {
    let mut request = client
        .request(method.clone(), url)
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .bearer_auth(access_token);
    if method == reqwest::Method::POST {
        request = request
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body("{}");
    }
    let response = request
        .send()
        .await
        .map_err(|_| NotificationsUpstreamError::Client)?;
    let status = response.status().as_u16();
    // A broken/oversized body fails the mutation closed instead of passing a
    // status-only verdict from a transport that did not finish speaking JSON.
    read_capped(response, max_body_bytes)
        .await
        .ok_or(NotificationsUpstreamError::Client)?;
    Ok(classify_action_status(status))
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

    #[test]
    fn query_sanitizes_category_and_search() {
        assert_eq!(
            NotificationsCategory::parse(" Social "),
            Some(NotificationsCategory::Social)
        );
        assert_eq!(
            NotificationsCategory::parse("DEVELOPER"),
            Some(NotificationsCategory::Developer)
        );
        assert_eq!(NotificationsCategory::parse("all"), None);
        assert_eq!(NotificationsCategory::parse("music"), None);

        let query = NotificationsQuery::from_raw(Some("social"), Some("  кот  "));
        assert_eq!(query.category, Some(NotificationsCategory::Social));
        assert_eq!(query.search.as_deref(), Some("кот"));
        assert!(query.is_filtered());

        let empty = NotificationsQuery::from_raw(Some("all"), Some("   "));
        assert_eq!(empty, NotificationsQuery::default());
        assert!(!empty.is_filtered());
    }

    #[test]
    fn query_caps_search_and_drops_control_characters() {
        let long = "a".repeat(NOTIFICATIONS_SEARCH_MAX_CHARS + 20);
        let query = NotificationsQuery::from_raw(None, Some(&long));
        assert_eq!(
            query.search.as_deref().map(str::len),
            Some(NOTIFICATIONS_SEARCH_MAX_CHARS)
        );
        let noisy = NotificationsQuery::from_raw(None, Some("кот\tпёс"));
        assert_eq!(noisy.search.as_deref(), Some("котпёс"));
    }

    #[test]
    fn search_validator_rejects_controls_and_overlong_sentences() {
        assert!(valid_notifications_search("привет"));
        assert!(valid_notifications_search(""));
        assert!(valid_notifications_search(
            &"я".repeat(NOTIFICATIONS_SEARCH_MAX_CHARS)
        ));
        assert!(!valid_notifications_search(
            &"я".repeat(NOTIFICATIONS_SEARCH_MAX_CHARS + 1)
        ));
        assert!(!valid_notifications_search("a\nb"));
    }

    #[test]
    fn notification_uuid_validator_accepts_only_the_hyphenated_shape() {
        assert!(valid_notification_uuid(
            "44444444-4444-4444-8444-444444444444"
        ));
        assert!(valid_notification_uuid(
            "AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE"
        ));
        for bad in [
            "",
            "44444444-4444-4444-8444-44444444444",
            "44444444-4444-4444-8444-4444444444444",
            "../4444444-4444-4444-8444-444444444444",
            "4444444444444444844444444444444444",
            "44444444-4444-4444-8444-44444444444z",
        ] {
            assert!(!valid_notification_uuid(bad), "{bad}");
        }
    }

    #[test]
    fn list_url_carries_only_present_filters_and_encodes_the_search() {
        let base = "http://127.0.0.1:5290/api/auth/notifications";
        let plain = list_url_with_query(base, &NotificationsQuery::default()).expect("url");
        assert_eq!(plain.as_str(), base);

        let query = NotificationsQuery::from_raw(Some("developer"), Some("кот & пёс"));
        let filtered = list_url_with_query(base, &query).expect("url");
        let pairs: Vec<(String, String)> = filtered.query_pairs().into_owned().collect();
        assert_eq!(
            pairs,
            vec![
                ("category".to_string(), "developer".to_string()),
                ("search".to_string(), "кот & пёс".to_string()),
            ]
        );
    }

    #[test]
    fn mutation_statuses_map_to_the_closed_outcome() {
        assert_eq!(
            classify_action_status(200),
            NotificationsActionOutcome::Done
        );
        assert_eq!(
            classify_action_status(204),
            NotificationsActionOutcome::Done
        );
        assert_eq!(
            classify_action_status(404),
            NotificationsActionOutcome::NotFound
        );
        assert_eq!(
            classify_action_status(401),
            NotificationsActionOutcome::Unauthenticated
        );
        for status in [302, 400, 409, 500, 503] {
            assert_eq!(
                classify_action_status(status),
                NotificationsActionOutcome::Unavailable
            );
        }
    }

    #[test]
    fn mark_read_url_rejects_path_injection() {
        let upstream =
            ReqwestNotificationsUpstream::new("http://127.0.0.1:5290").expect("upstream");
        let url = upstream
            .mark_read_url("44444444-4444-4444-8444-444444444444")
            .expect("url");
        assert_eq!(
            url.as_str(),
            "http://127.0.0.1:5290/api/auth/notifications/44444444-4444-4444-8444-444444444444/read"
        );
        assert!(upstream.mark_read_url("../../admin").is_err());
    }
}
