#![forbid(unsafe_code)]
//! `/feed` handler backed by `GET /api/auth/feed`.
//!
//! The page is signed-in only: the real upstream requires a session. A live
//! shell session resolves its server-side access token, reads one cursor page
//! with `take=20`, maps the closed DTO into the view source and renders
//! through the shared content resolver (`social_web_view::content::resolve_feed`)
//! so the SSR body is the same `main_body` the Leptos view defines.
//!
//! Fail closed: an unconfigured upstream keeps the route unmounted, an
//! anonymous or dead session is a `303` to the form, and a transport, status or
//! contract fault renders the localized unavailable page with `503` while
//! keeping the session.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_client_api_contracts::{FeedPageDto, FeedPostDto, PostVideoDto, PostVideoStatus};
use flora_shell::epoch_check::ShellState;
use flora_shell::feed_upstream::{
    FEED_SEARCH_TAKE, FeedKind, FeedOutcome, FeedQuery, FeedUpstream,
};
use flora_shell::render::ERROR_CACHE_CONTROL;
use flora_shell::session_guard::{self, AccessTokenOutcome};
use social_web_view::content::{
    self, ErrorKind, FeedKindSource, FeedPageSource, FeedPostSource, FeedReposterSource,
    FeedVideoSource, PostVideoState, Route,
};

use crate::routes::{
    locale, page_data, page_session, redirect_to_login, respond, respond_content, session_cookie,
};

/// GET `/feed`: the signed-in feed page.
pub async fn show(
    State(state): State<ShellState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    // An unconfigured upstream would render an empty feed; the page is not
    // mounted at all instead (fail closed, like notifications and music).
    let Some(feed) = state.feed.clone() else {
        return not_found();
    };
    let Ok(session) = page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return redirect_to_login();
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return redirect_to_login();
    };
    let page_locale = locale(&headers);
    let query = match parse_feed_query(query.as_deref()) {
        Ok(query) => query,
        Err(FeedQueryError::InvalidPage) => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::InvalidPage,
                },
                page_locale,
            );
            return respond(data, &session, &state, StatusCode::BAD_REQUEST);
        }
        Err(FeedQueryError::InvalidQuery) => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::InvalidQuery,
                },
                page_locale,
            );
            return respond(data, &session, &state, StatusCode::BAD_REQUEST);
        }
        Err(FeedQueryError::PageNotAvailable) => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::NotFound,
                },
                page_locale,
            );
            return respond(data, &session, &state, StatusCode::NOT_FOUND);
        }
    };

    let read = match query.search.as_deref() {
        Some(term) => read_feed_search(&state, &feed, &session_id, term).await,
        None => {
            read_feed(
                &state,
                &feed,
                &session_id,
                FeedQuery {
                    kind: query.kind,
                    refresh: query.refresh,
                    cursor: query.cursor.as_deref(),
                },
            )
            .await
        }
    };
    match read {
        FeedRead::Loaded(page) => {
            let kind = match query.kind {
                FeedKind::Subscriptions => FeedKindSource::Subscriptions,
                FeedKind::Recommendations => FeedKindSource::Recommendations,
            };
            let source = feed_source(
                page,
                query.cursor.is_some(),
                current_unix_seconds(),
                kind,
                query.search.unwrap_or_default(),
            );
            let data = page_data(&session, &state, Route::Feed { page: 1 }, page_locale);
            let Ok(content) = content::resolve_feed(&data, source) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            respond_content(&data, content, &session, &state, StatusCode::OK)
        }
        FeedRead::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            redirect_to_login()
        }
        // A transient upstream failure keeps the session: the retry page links
        // back to the same route.
        FeedRead::Unavailable => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::Unavailable,
                },
                page_locale,
            );
            respond(data, &session, &state, StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

/// Parsed `/feed` query (`?cursor=`, `?kind=`, `?refresh=1`, `?q=`; `?page=1` is kept as first page).
#[derive(Debug, Default, PartialEq, Eq)]
struct FeedPageQuery {
    cursor: Option<String>,
    kind: FeedKind,
    refresh: bool,
    search: Option<String>,
}

/// Maximum accepted feed search term length (characters).
const MAX_FEED_SEARCH_CHARS: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FeedQueryError {
    /// `page=` is not a positive integer.
    InvalidPage,
    /// `page=` names a page other than the cursor-backed first page.
    PageNotAvailable,
    /// `q=` is too long or carries control characters.
    InvalidQuery,
}

fn parse_feed_query(query: Option<&str>) -> Result<FeedPageQuery, FeedQueryError> {
    let mut parsed = FeedPageQuery::default();
    let mut page: Option<usize> = None;
    if let Some(query) = query {
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            match key {
                "page" => {
                    let value = percent_decode(value);
                    let parsed: usize = value.parse().map_err(|_| FeedQueryError::InvalidPage)?;
                    if parsed == 0 {
                        return Err(FeedQueryError::InvalidPage);
                    }
                    page = Some(parsed);
                }
                "cursor" => {
                    let decoded = percent_decode(value);
                    if !decoded.is_empty() {
                        parsed.cursor = Some(decoded);
                    }
                }
                "kind" => {
                    let decoded = percent_decode(value);
                    parsed.kind = FeedKind::parse(Some(&decoded));
                }
                "refresh" => {
                    let decoded = percent_decode(value);
                    let flag = decoded.trim();
                    parsed.refresh =
                        flag.eq_ignore_ascii_case("1") || flag.eq_ignore_ascii_case("true");
                }
                "q" => {
                    let decoded = percent_decode(value);
                    let term = normalize_search_term(&decoded)?;
                    parsed.search = term;
                }
                _ => {}
            }
        }
    }
    if page.is_some_and(|page| page > 1) && parsed.cursor.is_none() {
        return Err(FeedQueryError::PageNotAvailable);
    }
    Ok(parsed)
}

fn normalize_search_term(raw: &str) -> Result<Option<String>, FeedQueryError> {
    let term = raw.trim();
    if term.is_empty() {
        return Ok(None);
    }
    if term.chars().count() > MAX_FEED_SEARCH_CHARS || term.chars().any(char::is_control) {
        return Err(FeedQueryError::InvalidQuery);
    }
    Ok(Some(term.to_string()))
}

pub(crate) fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
            {
                out.push((high << 4) | low);
                index += 3;
                continue;
            }
        }
        if byte == b'+' {
            out.push(b' ');
        } else {
            out.push(byte);
        }
        index += 1;
    }
    match String::from_utf8(out) {
        Ok(decoded) => decoded,
        Err(_) => raw.to_string(),
    }
}

const fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// One feed read: the access-token guard and the upstream share one verdict.
enum FeedRead {
    /// The closed upstream page.
    Loaded(FeedPageDto),
    /// The session or the upstream token is no longer valid.
    Unauthenticated,
    /// The upstream is unhealthy, broke the contract or could not be reached.
    Unavailable,
}

async fn read_feed(
    state: &ShellState,
    feed: &Arc<dyn FeedUpstream>,
    session_id: &str,
    query: FeedQuery<'_>,
) -> FeedRead {
    match session_guard::access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => match feed.page_query(&token, query).await {
            Ok(FeedOutcome::Loaded(page)) => FeedRead::Loaded(page),
            Ok(FeedOutcome::Unauthenticated) => FeedRead::Unauthenticated,
            Ok(FeedOutcome::Unavailable) | Err(_) => FeedRead::Unavailable,
        },
        AccessTokenOutcome::Unauthenticated => FeedRead::Unauthenticated,
        AccessTokenOutcome::Unavailable => FeedRead::Unavailable,
    }
}

async fn read_feed_search(
    state: &ShellState,
    feed: &Arc<dyn FeedUpstream>,
    session_id: &str,
    term: &str,
) -> FeedRead {
    match session_guard::access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => match feed.search(&token, term, FEED_SEARCH_TAKE).await
        {
            Ok(FeedOutcome::Loaded(page)) => FeedRead::Loaded(page),
            Ok(FeedOutcome::Unauthenticated) => FeedRead::Unauthenticated,
            Ok(FeedOutcome::Unavailable) | Err(_) => FeedRead::Unavailable,
        },
        AccessTokenOutcome::Unauthenticated => FeedRead::Unauthenticated,
        AccessTokenOutcome::Unavailable => FeedRead::Unavailable,
    }
}

/// Maps the closed upstream page into the view source.
fn feed_source(
    page: FeedPageDto,
    has_previous: bool,
    now: i64,
    kind: FeedKindSource,
    search_query: String,
) -> FeedPageSource {
    FeedPageSource {
        items: page
            .items
            .into_iter()
            .map(|post| feed_post_source(post, now))
            .collect(),
        has_more: page.has_more,
        next_cursor: page.next_cursor,
        has_previous,
        kind,
        search_query,
    }
}

fn feed_post_source(post: FeedPostDto, now: i64) -> FeedPostSource {
    let time_label = relative_time_label(&post.created_at, now);
    FeedPostSource {
        post_uuid: post.post_uuid,
        content: post.content,
        created_at: post.created_at,
        time_label,
        author_username: post.author_username,
        author_user_uuid: post.author_user_uuid,
        author_display_name: post.author_display_name,
        author_avatar_uuid: post.author_avatar_uuid,
        author_account_blocked: post.author_account_blocked,
        community_name: post.community_name,
        community_id: post.community_id,
        community_slug: post.community_slug,
        community_avatar_uuid: post.community_avatar_uuid,
        image_uuids: post.image_uuids,
        video: post.video.map(video_source),
        likes_count: post.likes_count,
        comments_count: post.comments_count,
        reposts_count: post.reposts_count,
        views_count: post.views_count,
        liked: post.liked,
        reposted: post.reposted,
        has_commented: post.has_commented,
        followed_reposts: post
            .followed_reposts
            .unwrap_or_default()
            .into_iter()
            .map(|reposter| FeedReposterSource {
                username: reposter.username,
                display_name: reposter.display_name,
                avatar_uuid: reposter.avatar_uuid,
                account_blocked: reposter.account_blocked,
            })
            .collect(),
    }
}

fn video_source(video: PostVideoDto) -> FeedVideoSource {
    FeedVideoSource {
        video_uuid: video.video_uuid,
        state: match video.status {
            PostVideoStatus::Processing => PostVideoState::Processing,
            PostVideoStatus::Ready => PostVideoState::Ready,
            PostVideoStatus::Failed => PostVideoState::Failed,
        },
        width: video.width,
        height: video.height,
        duration_ms: video.duration_ms,
    }
}

pub(crate) fn current_unix_seconds() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => match i64::try_from(duration.as_secs()) {
            Ok(seconds) => seconds,
            Err(_) => i64::MAX,
        },
        Err(_) => 0,
    }
}

/// Source-page `formatRelativeTimeRu` over the wire ISO timestamp.
pub(crate) fn relative_time_label(created_at: &str, now: i64) -> String {
    let Some(timestamp) = parse_iso_utc(created_at) else {
        return String::new();
    };
    let elapsed = now.saturating_sub(timestamp);
    let minutes = elapsed / 60;
    if minutes < 1 {
        return "сейчас".to_string();
    }
    if minutes < 60 {
        return format!("{minutes} м");
    }
    let hours = minutes / 60;
    if hours < 24 {
        return format!("{hours} ч");
    }
    let days = hours / 24;
    if days < 7 {
        return format!("{days} д");
    }
    let (_, month, day) = civil_from_days(timestamp.div_euclid(86_400));
    const MONTHS: [&str; 12] = [
        "янв.",
        "февр.",
        "мар.",
        "апр.",
        "мая",
        "июн.",
        "июл.",
        "авг.",
        "сент.",
        "окт.",
        "нояб.",
        "дек.",
    ];
    let month_name = MONTHS
        .get((month as usize).saturating_sub(1))
        .copied()
        .unwrap_or("");
    format!("{day} {month_name}")
}

/// Parses `YYYY-MM-DDTHH:MM:SS[.fff]Z` into Unix seconds.
fn parse_iso_utc(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    let (date, time) = raw.split_once('T').or_else(|| raw.split_once(' '))?;
    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: u32 = date_parts.next()?.parse().ok()?;
    let day: u32 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() {
        return None;
    }
    let time = time
        .strip_suffix('Z')
        .or_else(|| time.strip_suffix('z'))
        .unwrap_or(time);
    let time = time.split('.').next().unwrap_or(time);
    let mut time_parts = time.split(':');
    let hour: u32 = time_parts.next()?.parse().ok()?;
    let minute: u32 = time_parts.next()?.parse().ok()?;
    let second: u32 = time_parts.next()?.parse().ok()?;
    if time_parts.next().is_some()
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let days = days_from_civil(year, i64::from(month), i64::from(day));
    Some(days * 86_400 + i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second))
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * adjusted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let adjusted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * adjusted_month + 2) / 5 + 1;
    let month = adjusted_month + if adjusted_month < 10 { 3 } else { -9 };
    let year = year + i64::from(month <= 2);
    (year, month as u32, day as u32)
}

fn not_found() -> Response {
    let mut response = StatusCode::NOT_FOUND.into_response();
    if let Ok(value) = HeaderValue::from_str(ERROR_CACHE_CONTROL) {
        response.headers_mut().insert(header::CACHE_CONTROL, value);
    }
    response
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use ed25519_dalek::SigningKey;
    use flora_shell::epoch_check::BoxFuture;
    use flora_shell::feed_upstream::FeedUpstreamError;
    use flora_shell::session_guard::session_is_live;
    use flora_shell::{
        MemorySessions, ReqwestEpochUpstream, SessionTokens, ShellPolicy, UpstreamKeyRing,
        service_jwt::unix_now,
    };

    use super::*;

    const SESSION: &str = "__Host-flora_refresh=session-1";

    #[derive(Clone, Copy)]
    enum Stub {
        Page,
        Unauthenticated,
        Unavailable,
        Error,
    }

    type SeenCalls = Arc<Mutex<Vec<(String, Option<String>)>>>;

    struct StubFeed {
        outcome: Stub,
        seen: SeenCalls,
    }

    impl FeedUpstream for StubFeed {
        fn page<'a>(
            &'a self,
            access_token: &'a str,
            cursor: Option<&'a str>,
        ) -> BoxFuture<'a, Result<FeedOutcome, FeedUpstreamError>> {
            let outcome = self.outcome;
            Box::pin(async move {
                self.seen
                    .lock()
                    .expect("seen")
                    .push((access_token.to_string(), cursor.map(str::to_string)));
                match outcome {
                    Stub::Page => Ok(FeedOutcome::Loaded(page())),
                    Stub::Unauthenticated => Ok(FeedOutcome::Unauthenticated),
                    Stub::Unavailable => Ok(FeedOutcome::Unavailable),
                    Stub::Error => Err(FeedUpstreamError::Client),
                }
            })
        }
    }

    fn page() -> FeedPageDto {
        FeedPageDto {
            expires_at: "2026-11-24T11:00:00Z".to_string(),
            generated_at: "2026-11-24T10:00:00Z".to_string(),
            has_more: true,
            items: vec![post()],
            next_cursor: Some("cursor-2".to_string()),
        }
    }

    fn post() -> FeedPostDto {
        FeedPostDto {
            author_account_blocked: false,
            author_avatar_uuid: Some("avatar-1".to_string()),
            author_display_name: "Alice".to_string(),
            author_user_uuid: "user-1".to_string(),
            author_username: "alice".to_string(),
            comments_count: 2,
            community_avatar_uuid: None,
            community_id: None,
            community_name: None,
            community_slug: None,
            content: "Hello feed".to_string(),
            created_at: "2026-11-24T09:00:00Z".to_string(),
            followed_reposts: None,
            has_commented: false,
            image_uuids: vec!["img-1".to_string()],
            liked: true,
            likes_count: 5,
            post_uuid: "post-1".to_string(),
            reposted: false,
            reposts_count: 1,
            video: Some(PostVideoDto {
                duration_ms: 12_000,
                height: 720,
                status: PostVideoStatus::Ready,
                video_uuid: "vid-1".to_string(),
                width: 1280,
            }),
            views_count: 42,
        }
    }

    fn base_state() -> ShellState {
        let sessions = Arc::new(MemorySessions::new());
        sessions.insert_with_id(
            "session-1",
            SessionTokens {
                access_token: "access-1".to_string(),
                refresh_token: "refresh-1".to_string(),
                expires_at: unix_now() + 600,
            },
        );
        ShellState::new(
            ShellPolicy::social(),
            sessions,
            Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base")),
            Arc::new(
                UpstreamKeyRing::new("kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
            ),
        )
    }

    fn state_with(outcome: Stub) -> (ShellState, SeenCalls) {
        let seen: SeenCalls = Arc::new(Mutex::new(Vec::new()));
        let feed = Arc::new(StubFeed {
            outcome,
            seen: Arc::clone(&seen),
        });
        (base_state().with_feed(feed), seen)
    }

    fn headers(cookie: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(cookie) = cookie {
            headers.insert(
                header::COOKIE,
                HeaderValue::from_str(cookie).expect("cookie"),
            );
        }
        headers
    }

    async fn call_show(state: &ShellState, cookie: Option<&str>, query: Option<&str>) -> Response {
        show(
            State(state.clone()),
            headers(cookie),
            RawQuery(query.map(ToOwned::to_owned)),
        )
        .await
    }

    fn header_value(response: &Response, name: header::HeaderName) -> Option<&str> {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    }

    async fn body_text(response: Response) -> String {
        let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("body");
        String::from_utf8(body.to_vec()).expect("utf8")
    }

    #[tokio::test]
    async fn anonymous_browsers_are_sent_to_the_form() {
        let (state, seen) = state_with(Stub::Page);
        let response = call_show(&state, None, None).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
        assert!(seen.lock().expect("seen").is_empty());
    }

    #[tokio::test]
    async fn a_loaded_page_renders_the_real_feed_with_next_visuals() {
        let (state, seen) = state_with(Stub::Page);
        let response = call_show(&state, Some(SESSION), None).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("private, no-store")
        );
        let html = body_text(response).await;
        assert!(html.contains("flora-page flora-trellis-web-feed"));
        assert!(html.contains("class=\"flora-trellis-web-feed-post\""));
        assert!(html.contains("Hello feed"));
        assert!(html.contains("Alice"));
        assert!(html.contains("@alice"));
        assert!(html.contains("flora-parity-feed-avatar"));
        assert!(html.contains("src=\"/api/auth/avatar/avatar-1?fmt=png\""));
        assert!(!html.contains("class=\"flora-parity-feed-avatar-initials\""));
        assert!(html.contains("class=\"flora-parity-feed-more\""));
        assert!(html.contains("href=\"/profile/alice\""));
        assert!(html.contains("href=\"/feed/compose\""));
        assert!(html.contains("src=\"/api/auth/posts/images/img-1?fmt=png\""));
        assert!(html.contains("src=\"/api/auth/posts/videos/vid-1\""));
        assert!(html.contains("poster=\"/api/auth/posts/videos/vid-1/poster?fmt=png\""));
        assert!(html.contains("aria-label=\"Убрать лайк\""));
        assert!(html.contains("aria-label=\"Показать комментарии к посту\""));
        assert!(html.contains("aria-label=\"Сделать репост\""));
        assert!(html.contains(">5</span>"));
        assert!(html.contains(">2</span>"));
        assert!(html.contains(">1</span>"));
        assert!(html.contains(">42</span>"));
        assert!(html.contains("href=\"/feed?cursor=cursor-2\""));
        assert!(html.contains("<link rel=\"canonical\" href=\"https://social.flora-s.net/feed\">"));
        assert!(html.contains("<title>Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}Feed</title>"));
        assert!(!html.contains(" style=\""));
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, "access-1");
        assert_eq!(seen[0].1, None);
    }

    #[tokio::test]
    async fn the_cursor_is_decoded_and_forwarded_with_a_back_link() {
        let (state, seen) = state_with(Stub::Page);
        let response = call_show(&state, Some(SESSION), Some("cursor=next%2Fpage+1")).await;
        assert_eq!(response.status(), StatusCode::OK);
        let html = body_text(response).await;
        assert!(html.contains("rel=\"prev\""));
        assert!(html.contains("href=\"/feed\""));
        let seen = seen.lock().expect("seen");
        assert_eq!(seen[0].1.as_deref(), Some("next/page 1"));
    }

    #[tokio::test]
    async fn page_query_keeps_page_one_and_rejects_invalid_numbers() {
        let (state, _seen) = state_with(Stub::Page);
        let response = call_show(&state, Some(SESSION), Some("page=1")).await;
        assert_eq!(response.status(), StatusCode::OK);

        for query in ["page=0", "page=abc", "page="] {
            let response = call_show(&state, Some(SESSION), Some(query)).await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
            assert_eq!(
                header_value(&response, header::CACHE_CONTROL),
                Some("no-store")
            );
        }

        let response = call_show(&state, Some(SESSION), Some("page=2")).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn an_expired_token_drops_the_session_and_redirects() {
        let (state, _seen) = state_with(Stub::Unauthenticated);
        let response = call_show(&state, Some(SESSION), None).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
        assert!(!session_is_live(&state, "session-1"));
    }

    #[tokio::test]
    async fn an_unavailable_or_failing_upstream_renders_the_retry_page() {
        for stub in [Stub::Unavailable, Stub::Error] {
            let (state, _seen) = state_with(stub);
            let response = call_show(&state, Some(SESSION), None).await;
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(
                header_value(&response, header::CACHE_CONTROL),
                Some("no-store")
            );
            let html = body_text(response).await;
            assert!(html.contains("Service temporarily unavailable"));
            assert!(session_is_live(&state, "session-1"));
        }
    }

    #[tokio::test]
    async fn an_unconfigured_upstream_unmounts_the_page() {
        let state = base_state();
        let response = call_show(&state, Some(SESSION), None).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("no-store")
        );
    }

    #[test]
    fn relative_time_matches_the_source_shape() {
        let base = parse_iso_utc("2026-11-24T10:00:00Z").expect("timestamp");
        assert_eq!(
            relative_time_label("2026-11-24T10:00:00Z", base + 30),
            "сейчас"
        );
        assert_eq!(
            relative_time_label("2026-11-24T10:00:00Z", base + 300),
            "5 м"
        );
        assert_eq!(
            relative_time_label("2026-11-24T10:00:00Z", base + 7_200),
            "2 ч"
        );
        assert_eq!(
            relative_time_label("2026-11-24T10:00:00Z", base + 3 * 86_400),
            "3 д"
        );
        assert_eq!(
            relative_time_label("2026-11-24T10:00:00Z", base + 10 * 86_400),
            "24 нояб."
        );
        assert_eq!(relative_time_label("not a date", base), "");
    }

    #[test]
    fn iso_parsing_round_trips_the_calendar_date() {
        let timestamp = parse_iso_utc("2026-11-24T10:00:00Z").expect("timestamp");
        let (year, month, day) = civil_from_days(timestamp.div_euclid(86_400));
        assert_eq!((year, month, day), (2026, 11, 24));
        assert!(parse_iso_utc("2026-13-01T00:00:00Z").is_none());
        assert!(parse_iso_utc("").is_none());
    }

    #[derive(Default)]
    struct RecordedFeed {
        pages: Vec<(FeedKind, bool, Option<String>)>,
        searches: Vec<(String, u16)>,
    }

    struct RecordingFeed {
        outcome: Stub,
        seen: Arc<Mutex<RecordedFeed>>,
    }

    impl FeedUpstream for RecordingFeed {
        fn page<'a>(
            &'a self,
            _access_token: &'a str,
            _cursor: Option<&'a str>,
        ) -> BoxFuture<'a, Result<FeedOutcome, FeedUpstreamError>> {
            Box::pin(async { Ok(FeedOutcome::Unavailable) })
        }

        fn page_query<'a>(
            &'a self,
            _access_token: &'a str,
            query: FeedQuery<'a>,
        ) -> BoxFuture<'a, Result<FeedOutcome, FeedUpstreamError>> {
            let outcome = self.outcome;
            Box::pin(async move {
                self.seen.lock().expect("seen").pages.push((
                    query.kind,
                    query.refresh,
                    query.cursor.map(str::to_string),
                ));
                Ok(match outcome {
                    Stub::Page => FeedOutcome::Loaded(page()),
                    Stub::Unauthenticated => FeedOutcome::Unauthenticated,
                    Stub::Unavailable => FeedOutcome::Unavailable,
                    Stub::Error => return Err(FeedUpstreamError::Client),
                })
            })
        }

        fn search<'a>(
            &'a self,
            _access_token: &'a str,
            term: &'a str,
            take: u16,
        ) -> BoxFuture<'a, Result<FeedOutcome, FeedUpstreamError>> {
            let outcome = self.outcome;
            Box::pin(async move {
                self.seen
                    .lock()
                    .expect("seen")
                    .searches
                    .push((term.to_string(), take));
                Ok(match outcome {
                    Stub::Page => FeedOutcome::Loaded(FeedPageDto {
                        items: vec![post()],
                        has_more: false,
                        next_cursor: None,
                        generated_at: String::new(),
                        expires_at: String::new(),
                    }),
                    Stub::Unauthenticated => FeedOutcome::Unauthenticated,
                    Stub::Unavailable => FeedOutcome::Unavailable,
                    Stub::Error => return Err(FeedUpstreamError::Client),
                })
            })
        }
    }

    fn state_with_recording(outcome: Stub) -> (ShellState, Arc<Mutex<RecordedFeed>>) {
        let seen = Arc::new(Mutex::new(RecordedFeed::default()));
        let feed = Arc::new(RecordingFeed {
            outcome,
            seen: Arc::clone(&seen),
        });
        (base_state().with_feed(feed), seen)
    }

    #[tokio::test]
    async fn subscriptions_tab_forwards_kind_and_marks_the_tab_active() {
        let (state, seen) = state_with_recording(Stub::Page);
        let response = call_show(&state, Some(SESSION), Some("kind=subscriptions")).await;
        assert_eq!(response.status(), StatusCode::OK);
        let html = body_text(response).await;
        assert!(html.contains("class=\"flora-feed-tab flora-feed-tab--active\""));
        assert!(html.contains("href=\"/feed?kind=subscriptions\""));
        assert!(html.contains("aria-current=\"page\""));
        assert!(html.contains("href=\"/feed?kind=subscriptions&amp;refresh=1\""));
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.pages.len(), 1);
        assert_eq!(seen.pages[0].0, FeedKind::Subscriptions);
        assert!(!seen.pages[0].1);
        assert!(seen.searches.is_empty());
    }

    #[tokio::test]
    async fn refresh_and_search_forward_and_render_the_current_query() {
        let (state, seen) = state_with_recording(Stub::Page);
        let response = call_show(&state, Some(SESSION), Some("refresh=1")).await;
        assert_eq!(response.status(), StatusCode::OK);
        {
            let seen = seen.lock().expect("seen");
            assert_eq!(seen.pages.len(), 1);
            assert_eq!(seen.pages[0].0, FeedKind::Recommendations);
            assert!(seen.pages[0].1);
        }

        let response = call_show(&state, Some(SESSION), Some("q=hello%20world")).await;
        assert_eq!(response.status(), StatusCode::OK);
        let html = body_text(response).await;
        assert!(html.contains("value=\"hello world\""));
        assert!(html.contains("action=\"/feed\""));
        {
            let seen = seen.lock().expect("seen");
            assert_eq!(
                seen.searches,
                vec![("hello world".to_string(), FEED_SEARCH_TAKE)]
            );
        }

        let too_long = format!("q={}", "a".repeat(MAX_FEED_SEARCH_CHARS + 1));
        let response = call_show(&state, Some(SESSION), Some(&too_long)).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let control = call_show(&state, Some(SESSION), Some("q=a%00b")).await;
        assert_eq!(control.status(), StatusCode::BAD_REQUEST);
    }
}
