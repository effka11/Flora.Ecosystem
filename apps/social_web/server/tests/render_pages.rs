//! HTTP conformance for the P5-1 SSR pilot routes.

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use ed25519_dalek::SigningKey;
use flora_client_api_contracts::generated::CommunityProfileDto;
use flora_client_api_contracts::generated::music::{
    MusicArtistDto, MusicGenreCatalogDto, MusicGenreCollectionDto, MusicGenreDto,
    MusicGenrePageDto, MusicPlaylistDetailDto, MusicSubgenreDto, MusicTrackDto,
    PagedMusicTracksDto, TrackArtistCreditDto,
};
use flora_client_api_contracts::{
    CommunityCardDto, FeedPageDto, FeedPostDto, LoginRequest, MeResponse, NotificationItemDto,
    NotificationsPageDto, PostVideoDto, PostVideoStatus, RecommendedCommunitiesDto, RefreshRequest,
};
use flora_shell::auth_upstream::{
    AuthUpstream, AuthUpstreamError, SecurityOutcome, SecurityStatus, ViewerOutcome,
};
use flora_shell::epoch_check::{
    BoxFuture, EpochCheckResponse, EpochCheckUpstream, ShellState, UpstreamError,
};
use flora_shell::feed_upstream::{FeedOutcome, FeedUpstream, FeedUpstreamError};
use flora_shell::people_upstream::{
    PeopleOutcome, PeopleUpstream, PeopleUpstreamError, RecommendedUsersDto, UserSearchItemDto,
};
use flora_shell::policy::ShellPolicy;
use flora_shell::profile_upstream::{
    ProfileOutcome, ProfilePostDto, ProfileUpstream, ProfileUpstreamError, PublicProfileDto,
};
use flora_shell::sessions::{MemorySessions, SessionTokens};
use flora_shell::upstream_context::UpstreamKeyRing;
use flora_shell::{
    CommunitiesOutcome, CommunitiesUpstream, CommunitiesUpstreamError, InMemoryReplayStore,
    LoginOutcome, MusicOutcome, MusicUpstream, MusicUpstreamError, NotificationsActionOutcome,
    NotificationsOutcome, NotificationsUpstream, NotificationsUpstreamError, RefreshOutcome,
};
use social_web_server::opener::{OPENER_SCRIPT_PATH, script_integrity};
use social_web_server::{PEOPLE_QUERY_MAX_CHARS, RouteFlags, app, app_with};
use tower::util::ServiceExt;

const SESSION_COOKIE: &str = "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1";

struct NoUpstream;

impl EpochCheckUpstream for NoUpstream {
    fn check<'a>(
        &'a self,
        _access_token: &'a str,
        _body: &'a [u8],
    ) -> BoxFuture<'a, Result<EpochCheckResponse, UpstreamError>> {
        Box::pin(async { Err(UpstreamError::Unavailable) })
    }
}

/// Feed upstream stub: an authenticated page with one rich post and a cursor
/// page, mirroring the real `GET /api/auth/feed` contract.
struct MockFeed;

impl FeedUpstream for MockFeed {
    fn page<'a>(
        &'a self,
        access_token: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<FeedOutcome, FeedUpstreamError>> {
        let authenticated = access_token == "access-1";
        let has_cursor = cursor.is_some();
        Box::pin(async move {
            if !authenticated {
                return Ok(FeedOutcome::Unauthenticated);
            }
            let page = if has_cursor {
                FeedPageDto {
                    expires_at: "2026-11-24T11:00:00Z".to_string(),
                    generated_at: "2026-11-24T10:00:00Z".to_string(),
                    has_more: false,
                    items: vec![feed_post("post-2", "Second page post", "bob", "Bob", false)],
                    next_cursor: None,
                }
            } else {
                FeedPageDto {
                    expires_at: "2026-11-24T11:00:00Z".to_string(),
                    generated_at: "2026-11-24T10:00:00Z".to_string(),
                    has_more: true,
                    items: vec![feed_post("post-1", "Hello feed", "alice", "Alice", true)],
                    next_cursor: Some("cursor-2".to_string()),
                }
            };
            Ok(FeedOutcome::Loaded(page))
        })
    }
}

fn feed_post(
    post_uuid: &str,
    content: &str,
    username: &str,
    display_name: &str,
    rich_media: bool,
) -> FeedPostDto {
    FeedPostDto {
        author_account_blocked: false,
        author_avatar_uuid: Some(format!("avatar-{username}")),
        author_display_name: display_name.to_string(),
        author_user_uuid: format!("user-{username}"),
        author_username: username.to_string(),
        comments_count: 2,
        community_avatar_uuid: None,
        community_id: None,
        community_name: None,
        community_slug: None,
        content: content.to_string(),
        created_at: "2026-11-24T09:00:00Z".to_string(),
        followed_reposts: None,
        has_commented: false,
        image_uuids: if rich_media {
            vec!["img-1".to_string()]
        } else {
            Vec::new()
        },
        liked: rich_media,
        likes_count: if rich_media { 5 } else { 0 },
        post_uuid: post_uuid.to_string(),
        reposted: false,
        reposts_count: if rich_media { 1 } else { 0 },
        video: rich_media.then(|| PostVideoDto {
            duration_ms: 12_000,
            height: 720,
            status: PostVideoStatus::Ready,
            video_uuid: "vid-1".to_string(),
            width: 1280,
        }),
        views_count: if rich_media { 42 } else { 7 },
    }
}

/// Profile upstream stub: Alice/Bob/Carol headers and a three-post Alice wall.
struct MockProfile;

impl ProfileUpstream for MockProfile {
    fn profile<'a>(
        &'a self,
        username: &'a str,
        _access_token: Option<&'a str>,
    ) -> BoxFuture<'a, Result<ProfileOutcome<PublicProfileDto>, ProfileUpstreamError>> {
        let outcome = match public_profile(username) {
            Some(profile) => ProfileOutcome::Loaded(profile),
            None => ProfileOutcome::NotFound,
        };
        Box::pin(async move { Ok(outcome) })
    }

    fn posts<'a>(
        &'a self,
        username: &'a str,
        skip: u32,
        take: u16,
        _access_token: Option<&'a str>,
    ) -> BoxFuture<'a, Result<ProfileOutcome<Vec<ProfilePostDto>>, ProfileUpstreamError>> {
        let outcome = match username {
            "alice" => {
                let mut posts = vec![
                    profile_post("post-alice-1", "First wall post"),
                    profile_post("post-alice-2", "Second wall post"),
                    profile_post("post-alice-3", "Third wall post"),
                ];
                let skip = usize::try_from(skip).unwrap_or(usize::MAX);
                posts = posts.into_iter().skip(skip).collect();
                posts.truncate(usize::from(take));
                ProfileOutcome::Loaded(posts)
            }
            "bob" | "carol" => {
                ProfileOutcome::Loaded(vec![profile_post("post-single", "A wall post")])
            }
            _ => ProfileOutcome::NotFound,
        };
        Box::pin(async move { Ok(outcome) })
    }
}

fn profile_post(post_uuid: &str, content: &str) -> ProfilePostDto {
    ProfilePostDto {
        post_uuid: post_uuid.to_string(),
        content: content.to_string(),
        created_at: "2026-11-24T09:00:00Z".to_string(),
        image_uuids: Vec::new(),
        video: None,
        comments_count: 2,
        likes_count: 5,
        reposts_count: 1,
        views_count: 42,
        liked: true,
        reposted: false,
        has_commented: false,
    }
}

fn public_profile(username: &str) -> Option<PublicProfileDto> {
    let (display_name, status, followers_count, following_count) = match username {
        "alice" => (
            "Alice",
            "Building small tools and reading too much.",
            124_u64,
            17_u64,
        ),
        "bob" => ("Bob", "Coffee, code, and long walks.", 58, 9),
        "carol" => ("Carol", "Design systems and typography.", 311, 44),
        _ => return None,
    };
    Some(PublicProfileDto {
        user_uuid: format!("user-{username}"),
        username: username.to_string(),
        display_name: display_name.to_string(),
        status: status.to_string(),
        avatar_uuid: Some(format!("avatar-{username}")),
        followers_count,
        following_count,
        is_following_by_me: true,
        can_message_by_me: true,
        is_online: true,
        last_seen_at: Some("2026-11-24T09:00:00Z".to_string()),
        account_blocked: false,
    })
}

/// People upstream stub: search filters the directory; recommended returns all
/// three accounts.
struct MockPeople;

impl PeopleUpstream for MockPeople {
    fn search<'a>(
        &'a self,
        _access_token: &'a str,
        query: &'a str,
        _skip: u32,
        _take: u16,
    ) -> BoxFuture<'a, Result<PeopleOutcome<Vec<UserSearchItemDto>>, PeopleUpstreamError>> {
        let needle = query.trim().to_lowercase();
        let items = directory()
            .into_iter()
            .filter(|item| {
                item.username.to_lowercase().contains(&needle)
                    || item.display_name.to_lowercase().contains(&needle)
            })
            .collect();
        Box::pin(async move { Ok(PeopleOutcome::Loaded(items)) })
    }

    fn recommended<'a>(
        &'a self,
        _access_token: &'a str,
        _take: u16,
    ) -> BoxFuture<'a, Result<PeopleOutcome<RecommendedUsersDto>, PeopleUpstreamError>> {
        Box::pin(async move {
            Ok(PeopleOutcome::Loaded(RecommendedUsersDto {
                items: directory(),
                generated_at: "2026-11-24T10:00:00Z".to_string(),
                expires_at: "2026-11-24T11:00:00Z".to_string(),
            }))
        })
    }
}

fn directory() -> Vec<UserSearchItemDto> {
    vec![
        user_item("alice", "Alice", 124, true, true),
        user_item("bob", "Bob", 58, false, false),
        user_item("carol", "Carol", 311, true, true),
    ]
}

fn user_item(
    username: &str,
    display_name: &str,
    follower_count: u64,
    is_following: bool,
    is_online: bool,
) -> UserSearchItemDto {
    UserSearchItemDto {
        user_uuid: format!("user-{username}"),
        username: username.to_string(),
        display_name: display_name.to_string(),
        avatar_uuid: Some(format!("avatar-{username}")),
        follower_count,
        is_following,
        is_online,
        last_seen_at: Some("2026-11-24T09:00:00Z".to_string()),
        account_blocked: false,
    }
}

/// Auth upstream stub: the signed-in viewer is Alice and security status is the
/// clean (two-factor disabled) state.
struct MockAuth;

impl AuthUpstream for MockAuth {
    fn login<'a>(
        &'a self,
        _request: &'a LoginRequest,
    ) -> BoxFuture<'a, Result<LoginOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(LoginOutcome::Unavailable) })
    }

    fn refresh<'a>(
        &'a self,
        _request: &'a RefreshRequest,
    ) -> BoxFuture<'a, Result<RefreshOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(RefreshOutcome::Unavailable) })
    }

    fn logout<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<(), AuthUpstreamError>> {
        Box::pin(async { Ok(()) })
    }

    fn me<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<ViewerOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(ViewerOutcome::Viewer(Box::new(viewer()))) })
    }

    fn security_status<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<SecurityOutcome, AuthUpstreamError>> {
        Box::pin(async {
            Ok(SecurityOutcome::Status(SecurityStatus {
                two_factor_enabled: false,
                email_verified: true,
                phone_verified: false,
                require_new_device_approval: false,
                require_chat_protection_from_untrusted_devices: false,
            }))
        })
    }
}

fn viewer() -> MeResponse {
    MeResponse {
        account_blocked: false,
        account_blocked_until: None,
        avatar_uuid: Some("avatar-alice".to_string()),
        birth_date: None,
        display_name: "Alice".to_string(),
        email: String::new(),
        followers_count: 124,
        following_count: 17,
        gender: None,
        phone: String::new(),
        status: "Building small tools and reading too much.".to_string(),
        user_uuid: "user-alice".to_string(),
        username: "alice".to_string(),
    }
}

fn signed_in_sessions() -> Arc<MemorySessions> {
    let sessions = Arc::new(MemorySessions::new());
    sessions.insert_with_id(
        "session-1",
        SessionTokens {
            access_token: "access-1".to_string(),
            refresh_token: "refresh-1".to_string(),
            expires_at: flora_shell::service_jwt::unix_now() + 600,
        },
    );
    sessions
}

fn test_ring() -> Arc<UpstreamKeyRing> {
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    Arc::new(UpstreamKeyRing::new("test-kid", key).expect("ring"))
}

fn base_state() -> ShellState {
    ShellState::new(
        ShellPolicy::social(),
        signed_in_sessions(),
        Arc::new(NoUpstream),
        test_ring(),
    )
    .with_feed(Arc::new(MockFeed))
    .with_profile(Arc::new(MockProfile))
    .with_people(Arc::new(MockPeople))
    .with_auth(Arc::new(MockAuth))
    .with_replay(Arc::new(InMemoryReplayStore::new()))
}

fn state() -> ShellState {
    base_state()
}

fn router() -> axum::Router {
    app().with_state(state())
}

/// Shell state with a live server-side session for the signed-in chrome tests.
fn state_with_session() -> axum::Router {
    app().with_state(base_state())
}

async fn request_on(router: &axum::Router, uri: &str, headers: &[(&str, &str)]) -> Response {
    let mut builder = Request::builder().method("GET").uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    router
        .clone()
        .oneshot(builder.body(Body::empty()).expect("request"))
        .await
        .expect("response")
}

async fn signed_in_get(uri: &str) -> Response {
    request_on(&router(), uri, &[("cookie", SESSION_COOKIE)]).await
}

async fn request(method: &str, uri: &str, headers: &[(&str, &str)]) -> Response {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    router()
        .oneshot(builder.body(Body::empty()).expect("request"))
        .await
        .expect("response")
}

async fn body_text(response: Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), 1_000_000)
        .await
        .expect("body");
    String::from_utf8(bytes.to_vec()).expect("utf8")
}

/// Asserts a signed-in page carries no inline script: the only `<script>` is
/// the SRI-pinned shell live script (inbox refresh + sidebar badges).
fn assert_only_pinned_live_script(html: &str) {
    let pinned = format!(
        "<script src=\"{}\" integrity=\"{}\" defer></script>",
        social_web_server::notifications::LIVE_SCRIPT_PATH,
        social_web_server::notifications::script_integrity()
    );
    assert!(html.contains(&pinned), "the pinned live script is missing");
    let remaining = html.replacen(&pinned, "", 1);
    assert!(
        !remaining.contains("<script"),
        "unexpected inline script: {}",
        &remaining[remaining.find("<script").unwrap_or(0)..]
    );
}

fn header_value(response: &Response, name: axum::http::HeaderName) -> &str {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
}

#[tokio::test]
async fn feed_is_signed_in_only_and_renders_server_side_without_javascript() {
    let anonymous = request("GET", "/feed", &[]).await;
    assert_eq!(anonymous.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&anonymous, header::LOCATION), "/login");
    assert_eq!(header_value(&anonymous, header::CACHE_CONTROL), "no-store");
    assert_eq!(header_value(&anonymous, header::VARY), "Cookie");

    let response = signed_in_get("/feed").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "en");
    assert!(header_value(&response, header::CONTENT_SECURITY_POLICY).contains("'nonce-"));
    assert!(response.headers().get(header::SET_COOKIE).is_none());

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"en\" dir=\"ltr\">"));
    assert!(html.contains("id=\"flora-main\""));
    assert!(html.contains("class=\"flora-page flora-trellis-web-feed\""));
    let body = document_body(&html);
    assert!(body.contains(
        "class=\"flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-feed-title\""
    ));
    assert!(body.contains(
        "class=\"flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-feed-intro\""
    ));
    assert!(body.contains("class=\"flora-ui-list flora-feed__list flora-trellis-web-feed-list\""));
    assert!(body.contains("class=\"flora-trellis-web-feed-post\""));
    assert!(body.contains("class=\"flora-pagination flora-trellis-web-feed-pagination\""));
    assert!(!document_body(&html).contains("flora-skip-link"));
    assert!(html.contains("<h1"));
    assert!(html.contains("href=\"/profile/alice\""));
    assert!(html.contains("href=\"/feed?cursor=cursor-2\""));
    assert!(html.contains("<link rel=\"canonical\" href=\"https://social.flora-s.net/feed\">"));
    assert!(html.contains("<title>Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}Feed</title>"));
    assert!(html.contains("<meta property=\"og:title\""));
    assert!(html.contains("data-flora-theme=\"dark\""));
    assert!(html.contains("Hello feed"));
    assert!(html.contains("Alice"));
    assert!(html.contains("@alice"));
    assert!(html.contains("src=\"/api/auth/avatar/avatar-alice?fmt=png\""));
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
    assert!(html.contains("data-flora-id=\""));
    assert!(!html.contains("__flora_snapshot"));
    assert!(!html.contains("data-flora-payload=\""));
    assert!(!html.contains("data-flora-view=\""));
    assert!(!html.contains("flora_entry.js"));
    assert_only_pinned_live_script(&html);
    assert!(!html.contains(" style=\""));
    assert!(!html.contains(" onclick="));
}

#[tokio::test]
async fn signed_in_feed_carries_the_trellis_compose_box() {
    let response = signed_in_get("/feed").await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("href=\"/feed/compose\""));
    assert!(
        html.contains("class=\"flora-profile__links flora-trellis-web-feed-compose\""),
        "the signed-in composer link is the compose trellis box"
    );
}

#[tokio::test]
async fn other_routes_stay_outside_the_feed_trellis_scope() {
    for uri in ["/profile/bob", "/people", "/rules"] {
        let response = signed_in_get(uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        assert!(
            !document_body(&html).contains("flora-trellis-web-feed"),
            "{uri}"
        );
    }
}

#[tokio::test]
async fn feed_localizes_and_mirrors_rtl() {
    let response = request_on(
        &router(),
        "/feed",
        &[
            ("cookie", SESSION_COOKIE),
            ("accept-language", "ru-RU,ru;q=0.9"),
        ],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ru");
    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains("Лента"));

    let response = request_on(
        &router(),
        "/feed",
        &[("cookie", SESSION_COOKIE), ("accept-language", "ar")],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ar");
    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ar\" dir=\"rtl\">"));
    assert!(html.contains("الخلاصة"));
}

#[tokio::test]
async fn feed_cursor_pages_link_back_and_keep_the_canonical() {
    let response = signed_in_get("/feed?cursor=cursor-2").await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("Second page post"));
    assert!(html.contains("rel=\"prev\""));
    assert!(html.contains("href=\"/feed\""));
    assert!(!html.contains("rel=\"next\""));
    assert!(html.contains("<link rel=\"canonical\" href=\"https://social.flora-s.net/feed\">"));
    assert!(html.contains("<meta name=\"robots\" content=\"index,follow\">"));
    assert!(!html.contains("data-flora-payload=\""));
}

#[tokio::test]
async fn invalid_and_missing_pages_are_localized_errors() {
    for uri in ["/feed?page=0", "/feed?page=abc", "/feed?page="] {
        let response = request_on(
            &router(),
            uri,
            &[("cookie", SESSION_COOKIE), ("accept-language", "ru")],
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
        let html = body_text(response).await;
        assert!(html.contains("Неверная страница"), "{uri}");
        assert!(html.contains("noindex,nofollow"), "{uri}");
    }

    let response = signed_in_get("/feed?page=99").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn profile_has_dynamic_seo_and_a_localized_not_found() {
    let response = request("GET", "/profile/alice", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "public, max-age=60"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "en");
    let html = body_text(response).await;
    assert!(html.contains("<title>Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}Alice</title>"));
    assert!(html.contains("Building small tools"));
    assert!(html.contains("https://social.flora-s.net/profile/alice"));
    assert!(html.contains("content=\"index,follow\""));
    assert!(html.contains("src=\"/api/auth/avatar/avatar-alice?fmt=png\""));
    assert!(!html.contains("data-flora-payload=\""));
    assert!(!html.contains("data-flora-view=\""));
    assert!(!html.contains("<script"));

    let response = request("GET", "/profile/nobody", &[]).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    let html = body_text(response).await;
    assert!(html.contains("Profile not found"));
    assert!(html.contains("noindex,nofollow"));
}

#[tokio::test]
async fn profile_carries_the_trellis_profile_username_scope() {
    let response = request("GET", "/profile/alice", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-profile_username\""));
    for class in [
        "flora-trellis-web-profile_username-avatar",
        "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-profile_username-title",
        "flora-page__intro flora-trellis-web-profile_username-handle",
        "flora-profile__bio flora-trellis-web-profile_username-bio",
        "flora-ui-text flora-ui-text--primary flora-trellis-web-profile_username-posts_heading",
        "flora-ui-list flora-profile__posts flora-trellis-web-profile_username-list",
        "flora-profile__back flora-trellis-web-profile_username-back",
    ] {
        assert!(html.contains(class), "missing profile class {class}");
    }
    assert_eq!(
        html.matches("class=\"flora-ui-card flora-trellis-web-profile_username-profile_post\"")
            .count(),
        3,
        "one generated box class per Alice post"
    );
    assert!(html.contains("First wall post"));
    assert!(html.contains("flora-profile-post__action--liked"));
    assert!(html.contains("flora-profile-post__more"));
    assert!(html.contains("flora-profile-post__time"));
    assert!(html.contains("href=\"/profile/alice\""));
    assert!(!html.contains("data-flora-payload=\""));
}

#[tokio::test]
async fn the_signed_in_viewers_public_profile_slug_redirects_to_the_own_profile() {
    for slug in ["/profile/alice", "/profile/ALICE"] {
        let response = signed_in_get(slug).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER, "{slug}");
        assert_eq!(header_value(&response, header::LOCATION), "/profile");
        assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    }
}

#[tokio::test]
async fn feed_rules_and_people_stay_outside_the_profile_username_trellis_scope() {
    for uri in ["/feed", "/rules", "/people"] {
        let response = signed_in_get(uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        assert!(
            !document_body(&html).contains("flora-trellis-web-profile_username"),
            "{uri}"
        );
    }
}

#[tokio::test]
async fn own_profile_carries_the_trellis_web_profile_scope() {
    let response = request_on(
        &state_with_session(),
        "/profile",
        &[("cookie", SESSION_COOKIE)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "en");
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-profile\""));
    for class in [
        "class=\"flora-trellis-web-profile-avatar\"",
        "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-profile-title",
        "flora-page__intro flora-trellis-web-profile-handle",
        "flora-profile__bio flora-trellis-web-profile-bio",
        "flora-ui-text flora-ui-text--primary flora-trellis-web-profile-posts_heading",
        "flora-ui-list flora-profile__posts flora-trellis-web-profile-list",
    ] {
        assert!(html.contains(class), "missing own profile class {class}");
    }
    assert!(
        !html.contains("flora-profile__links flora-trellis-web-profile-links"),
        "the own profile has no extra links after the Next actions"
    );
    assert!(
        !document_body(&html).contains("flora-trellis-web-profile-back"),
        "the own profile has no back link"
    );
    assert_eq!(
        html.matches("class=\"flora-ui-card flora-trellis-web-profile-profile_post\"")
            .count(),
        3,
        "one generated box class per viewer post"
    );
    assert_eq!(
        html.matches("href=\"/profile/alice\"").count(),
        6,
        "two author links (avatar and name) per viewer post, as in Next"
    );
    assert!(html.contains("<title>Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}Profile</title>"));
    assert!(html.contains("noindex,nofollow"));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert!(html.contains("First wall post"));
    assert!(!html.contains("data-flora-payload=\""));
    assert!(!html.contains("data-flora-view=\""));
}

#[tokio::test]
async fn other_routes_stay_outside_the_own_profile_trellis_scope() {
    for uri in ["/feed", "/people", "/rules", "/profile/bob"] {
        let response = signed_in_get(uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        let body = document_body(&html);
        assert!(
            !body.contains("flora-trellis-web-profile-"),
            "{uri} carries an own profile box class"
        );
        assert!(
            !body.contains("class=\"flora-page flora-trellis-web-profile\""),
            "{uri} carries the own profile scope"
        );
    }
    let response = request("GET", "/login", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(!document_body(&html).contains("flora-trellis-web-profile"));
}

#[tokio::test]
async fn rules_are_static_and_canonical() {
    let response = request("GET", "/rules", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-rules\""));
    assert!(html.contains(
        "class=\"flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-rules-title\""
    ));
    assert!(html.contains(
        "class=\"flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-rules-intro\""
    ));
    assert!(
        html.contains("class=\"flora-ui-list flora-rules__list flora-trellis-web-rules-list\"")
    );
    assert_eq!(
        html.matches("class=\"flora-trellis-web-rules-rule\"")
            .count(),
        17,
        "one generated box class per rule"
    );
    let list_items = html.matches("<li>").count() + html.matches("<li ").count();
    assert_eq!(
        list_items, 17,
        "seventeen rules; the Next public header has no nav list"
    );
    assert!(html.contains("Shocking and disturbing content"));
    assert!(html.contains("flora-rules__footer-note"));
    assert!(html.contains("https://social.flora-s.net/rules"));
    assert!(html.contains("index,follow"));
}

#[tokio::test]
async fn feed_and_people_stay_outside_the_rules_trellis_scope() {
    for uri in ["/feed", "/people", "/profile/bob"] {
        let response = signed_in_get(uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        assert!(
            !document_body(&html).contains("flora-trellis-web-rules"),
            "{uri}"
        );
    }
}

#[tokio::test]
async fn download_renders_the_channel_snapshot_with_trellis_scope() {
    let response = request("GET", "/download", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "public, max-age=60"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ru");

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains("class=\"flora-page flora-trellis-web-download\""));
    for class in [
        "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-download-title",
        "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-download-intro",
        "flora-download__cta flora-trellis-web-download-cta",
        "flora-download__meta flora-trellis-web-download-meta",
        "flora-download__versions-heading flora-trellis-web-download-versions_heading",
        "flora-download__list flora-trellis-web-download-versions_list",
    ] {
        assert!(html.contains(class), "missing download class {class}");
    }
    assert!(html.contains("Скачать Flora Social"));
    assert!(html.contains("Официальный релиз от Flora."));
    assert!(html.contains("aria-label=\"Скачать для Android\""));
    assert!(html.contains("Версия <!>0.16.0-alpha<!> · 29 декабря 2026 г.<!> · ~54 МБ"));
    assert!(html.contains("<h2 id=\"other-versions-heading\""));
    assert!(html.contains("aria-labelledby=\"other-versions-heading\""));
    assert!(html.contains("Другие версии"));
    assert_eq!(
        html.matches("class=\"flora-download__row flora-trellis-web-download-version\"")
            .count(),
        18,
        "one generated box class per older release"
    );
    assert!(html.contains("href=\"https://social.flora-s.net/apk/flora-v0.16.0-alpha.apk\""));
    assert!(
        html.contains(
            "href=\"https://social.flora-s.net/apk/flora.social-v0.1.0-alpha-android.apk\""
        )
    );
    assert_eq!(
        html.matches("rel=\"noopener noreferrer\"").count(),
        19,
        "the primary CTA plus one link per older release"
    );
    assert!(html.contains("<link rel=\"canonical\" href=\"https://social.flora-s.net/download\">"));
    assert!(html.contains("<meta name=\"robots\" content=\"index,follow\">"));
    assert!(html.contains("data-flora-theme=\"dark\""));
    assert!(!html.contains("data-flora-payload="));
    assert!(!html.contains("data-flora-view="));
    assert!(!html.contains("<script"));
    assert!(!html.contains(" style=\""));
    assert!(!html.contains('\u{2014}'));
}

#[tokio::test]
async fn the_download_rollback_flag_unmounts_only_that_route() {
    let router = app_with(RouteFlags {
        download: false,
        ..RouteFlags::all()
    })
    .with_state(state());
    let download = request_on(&router, "/download", &[]).await;
    assert_eq!(download.status(), StatusCode::NOT_FOUND);
    let rules = request_on(&router, "/rules", &[]).await;
    assert_eq!(rules.status(), StatusCode::OK);
}

#[tokio::test]
async fn other_routes_stay_outside_the_download_trellis_scope() {
    for uri in ["/feed", "/rules", "/people", "/profile/bob"] {
        let response = signed_in_get(uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        assert!(
            !document_body(&html).contains("flora-trellis-web-download"),
            "{uri}"
        );
    }
    let response = request("GET", "/login", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(!document_body(&html).contains("flora-trellis-web-download"));
}

#[tokio::test]
async fn people_carries_the_trellis_web_people_scope() {
    let response = signed_in_get("/people").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-people\""));
    for class in [
        "class=\"flora-trellis-web-people-search\"",
        "class=\"flora-ui-list flora-people__list flora-trellis-web-people-list\"",
    ] {
        assert!(html.contains(class), "missing people class {class}");
    }
    assert!(!document_body(&html).contains("flora-trellis-web-people-title"));
    assert!(!document_body(&html).contains("flora-trellis-web-people-intro"));
    assert!(!document_body(&html).contains("flora-trellis-web-people-summary"));
    assert_eq!(
        html.matches("class=\"flora-trellis-web-people-person\"")
            .count(),
        3,
        "one generated box class per recommended person"
    );
    let people_body = document_body(&html);
    let mut cursor = 0;
    for (name, handle, href, followers) in [
        ("Alice", "@alice", "/profile/alice", "124 followers"),
        ("Bob", "@bob", "/profile/bob", "58 followers"),
        ("Carol", "@carol", "/profile/carol", "311 followers"),
    ] {
        let class_at = people_body[cursor..]
            .find("class=\"flora-trellis-web-people-person\"")
            .map(|at| cursor + at)
            .expect("person list item class");
        let start = people_body[..class_at]
            .rfind("<li ")
            .expect("person list item");
        let end = start + people_body[start..].find("</li>").expect("person item end");
        let item = &people_body[start..end];
        for expected in [
            "class=\"flora-ui-avatar flora-ui-avatar--small\"".to_string(),
            format!("<h2 class=\"flora-post__title\">{name}</h2>"),
            format!("<p class=\"flora-post__meta\">{handle}</p>"),
            format!(
                "<p class=\"flora-people__followers\"><strong>{}</strong><span>{}</span></p>",
                followers.split_once(' ').expect("count and word").0,
                followers.split_once(' ').expect("count and word").1
            ),
            format!("href=\"{href}\""),
            format!("aria-label=\"Open profile of {name}\""),
        ] {
            assert!(
                item.contains(&expected),
                "{name} keeps {expected} inside the list item"
            );
        }
        cursor = end;
    }
    let body = document_body(&html);
    assert!(!body.contains("flora-trellis-web-feed"));
    assert!(!body.contains("flora-trellis-web-rules"));
    assert!(!body.contains("flora-trellis-web-profile_username"));
    assert!(!html.contains("data-flora-payload=\""));
    assert!(!html.contains("data-flora-view=\""));

    let filtered = request_on(&router(), "/people?q=carol", &[("cookie", SESSION_COOKIE)]).await;
    assert_eq!(filtered.status(), StatusCode::OK);
    let filtered_html = body_text(filtered).await;
    let filtered_body = main_html(&filtered_html);
    assert!(filtered_body.contains("@carol"));
    assert!(!filtered_body.contains("@alice"));
    let action_at = filtered_body
        .find("action=\"/people\"")
        .expect("people search form action");
    let form_start = filtered_body[..action_at]
        .rfind("<form")
        .expect("search form");
    let form_end = form_start
        + filtered_body[form_start..]
            .find("</form>")
            .expect("form end");
    let clear_at = filtered_body
        .find("flora-people__clear")
        .expect("clear link");
    assert!(
        clear_at > form_start && clear_at < form_end,
        "the clear-search link is inside the search form, not a grid child of main"
    );
}

#[tokio::test]
async fn other_routes_stay_outside_the_people_trellis_scope() {
    for uri in ["/feed", "/rules", "/profile/bob"] {
        let response = signed_in_get(uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        assert!(
            !document_body(&html).contains("flora-trellis-web-people"),
            "{uri}"
        );
    }
    let response = request("GET", "/login", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(!document_body(&html).contains("flora-trellis-web-people"));
}

#[tokio::test]
async fn pilot_pages_carry_no_inline_executable_content() {
    let signed_in = ["/feed", "/people", "/profile", "/settings"];
    for uri in signed_in {
        let response = signed_in_get(uri).await;
        let csp = header_value(&response, header::CONTENT_SECURITY_POLICY).to_string();
        let html = body_text(response).await;
        assert_only_pinned_live_script(&html);
        assert!(!html.contains(" style=\""), "{uri}");
        assert!(!html.contains(" onclick="), "{uri}");
        assert!(csp.contains("script-src 'self' 'nonce-"), "{uri}");
        assert!(csp.contains("style-src-attr 'none'"), "{uri}");
    }
    for uri in [
        "/profile/alice",
        "/rules",
        "/login",
        "/download",
        "/communities/own",
    ] {
        let response = request("GET", uri, &[]).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let csp = header_value(&response, header::CONTENT_SECURITY_POLICY).to_string();
        let html = body_text(response).await;
        assert!(!html.contains("<script"), "{uri}");
        assert!(!html.contains(" style=\""), "{uri}");
        assert!(!html.contains(" onclick="), "{uri}");
        assert!(csp.contains("script-src 'self' 'nonce-"), "{uri}");
        assert!(csp.contains("style-src-attr 'none'"), "{uri}");
    }
    let response = request("GET", "/profile/nobody", &[]).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let csp = header_value(&response, header::CONTENT_SECURITY_POLICY).to_string();
    let html = body_text(response).await;
    assert!(!html.contains("<script"));
    assert!(!html.contains(" style=\""));
    assert!(!html.contains(" onclick="));
    assert!(csp.contains("script-src 'self' 'nonce-"));
    assert!(csp.contains("style-src-attr 'none'"));
}

#[tokio::test]
async fn head_requests_return_no_body() {
    let response = request("HEAD", "/rules", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1_000_000)
        .await
        .expect("body");
    assert!(bytes.is_empty());

    let response = request("HEAD", "/feed", &[]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    let bytes = axum::body::to_bytes(response.into_body(), 1_000_000)
        .await
        .expect("body");
    assert!(bytes.is_empty());
}

#[tokio::test]
async fn people_lists_filters_and_marks_search_pages_noindex() {
    let response = signed_in_get("/people").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    let html = body_text(response).await;
    assert!(html.contains("<title>Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}People</title>"));
    assert!(html.contains("href=\"https://social.flora-s.net/people\""));
    assert!(html.contains("content=\"index,follow\""));
    assert!(html.contains("action=\"/people\""));
    assert!(html.contains("method=\"get\""));
    assert!(html.contains("name=\"q\""));
    assert!(html.contains("@alice"));
    assert!(html.contains("@bob"));
    assert!(html.contains("@carol"));
    assert!(!html.contains("Found: 3"));
    assert!(html.contains("aria-current=\"page\""));
    assert!(!html.contains("Clear search"));

    let filtered = request_on(&router(), "/people?q=carol", &[("cookie", SESSION_COOKIE)]).await;
    assert_eq!(filtered.status(), StatusCode::OK);
    let html = body_text(filtered).await;
    assert!(html.contains("@carol"));
    assert!(!main_html(&html).contains("@alice"));
    assert!(!html.contains("Found: 1"));
    assert!(html.contains("value=\"carol\""));
    assert!(html.contains("Clear search"));
    assert!(
        html.contains("content=\"noindex,follow\""),
        "a search result page must not be indexed"
    );
}

#[tokio::test]
async fn empty_people_search_renders_the_localized_empty_state() {
    let response = request_on(
        &router(),
        "/people?q=nobody",
        &[("cookie", SESSION_COOKIE), ("accept-language", "ru")],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("Никого не найдено"));
    assert!(!html.contains("Найдено: 0"));
    assert!(!main_html(&html).contains("@alice"));
}

#[tokio::test]
async fn people_echoes_the_query_escaped() {
    let response = request_on(
        &router(),
        "/people?q=%3Cscript%3Ealert(1)%3C%2Fscript%3E",
        &[("cookie", SESSION_COOKIE)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(
        !html.contains("<script>"),
        "the query must not become markup"
    );
    assert!(html.contains("&lt;script&gt;"));
    assert!(
        !main_html(&html).contains("@alice"),
        "the hostile query matches nobody"
    );
}

#[tokio::test]
async fn people_rejects_overlong_and_control_queries() {
    let overlong = format!("/people?q={}", "a".repeat(PEOPLE_QUERY_MAX_CHARS + 1));
    for uri in [
        overlong.as_str(),
        "/people?q=%00broken",
        "/people?q=a%0Ab",
        "/people?q=ali&q=bob",
    ] {
        let response = request_on(
            &router(),
            uri,
            &[("cookie", SESSION_COOKIE), ("accept-language", "ru")],
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
        let html = body_text(response).await;
        assert!(html.contains("Некорректный запрос"), "{uri}");
        assert!(html.contains("noindex,nofollow"), "{uri}");
    }

    let boundary = format!("/people?q={}", "a".repeat(PEOPLE_QUERY_MAX_CHARS));
    let response = request_on(&router(), &boundary, &[("cookie", SESSION_COOKIE)]).await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn signed_out_pages_offer_the_sign_in_link() {
    let response = request("GET", "/rules", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.headers().get(header::SET_COOKIE).is_none());
    let html = body_text(response).await;
    assert!(html.contains("href=\"/login\""));
    assert!(!html.contains("action=\"/logout\""));
}

#[tokio::test]
async fn protected_pages_redirect_anonymous_browsers_to_the_form() {
    for uri in ["/feed", "/people", "/profile", "/settings", "/messages"] {
        let response = request("GET", uri, &[]).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER, "{uri}");
        assert_eq!(header_value(&response, header::LOCATION), "/login", "{uri}");
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            "no-store",
            "{uri}"
        );
        assert_eq!(header_value(&response, header::VARY), "Cookie", "{uri}");
        assert!(
            response.headers().get(header::SET_COOKIE).is_none(),
            "{uri}"
        );
    }
}

#[tokio::test]
async fn settings_requires_a_session_and_renders_ssr_only_security_forms() {
    let anonymous = request("GET", "/settings", &[]).await;
    assert_eq!(anonymous.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&anonymous, header::LOCATION), "/login");
    assert_eq!(header_value(&anonymous, header::CACHE_CONTROL), "no-store");

    let response = signed_in_get("/settings").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "en");
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-settings\""));
    assert!(html.contains("flora-settings__section flora-trellis-web-settings-setup"));
    assert!(html.contains("flora-settings__section flora-trellis-web-settings-disable"));
    assert!(!html.contains("class=\"flora-page__title flora-trellis-web-settings-title\""));
    assert!(!html.contains("class=\"flora-page__intro flora-trellis-web-settings-intro\""));
    assert!(!html.contains("Вернуться к профилю"));
    assert!(html.contains("value=\"Alice\""));
    assert!(html.contains("value=\"alice\""));
    assert!(html.contains("src=\"/api/auth/avatar/avatar-alice?fmt=png\""));
    assert!(html.contains("Building small tools and reading too much."));
    assert!(html.contains(">Назад</a>"));
    assert!(html.contains("form action=\"/logout\""));
    let session_card = html
        .split("class=\"flora-settings__card\"")
        .nth(1)
        .expect("session card");
    assert!(session_card.contains("<form action=\"/logout\""));
    assert_eq!(
        html.matches("action=\"/settings\"").count(),
        7,
        "2FA setup + disable, password, email, phone, delete, profile"
    );
    assert!(html.contains("name=\"__flora_form_id\" value=\"settings-2fa-setup\""));
    assert!(html.contains("name=\"__flora_form_id\" value=\"settings-2fa-disable\""));
    assert!(html.contains("name=\"__flora_form_id\" value=\"settings-password\""));
    assert!(html.contains("name=\"__flora_form_id\" value=\"settings-email\""));
    assert!(html.contains("name=\"__flora_form_id\" value=\"settings-phone\""));
    assert!(html.contains("name=\"__flora_form_id\" value=\"settings-delete\""));
    assert!(html.contains("name=\"__flora_form_id\" value=\"settings-profile\""));
    assert!(html.contains("id=\"settings-profile\""));
    assert!(html.contains("name=\"display_name\""));
    assert!(!html.contains("settings-2fa-enable"));
    assert!(html.contains("name=\"confirm\" value=\"1\""));
    assert!(html.contains("name=\"password\""));
    assert!(html.contains("name=\"code\""));
    assert!(html.contains("name=\"__flora_website\""));
    assert!(html.contains("content=\"noindex,nofollow\""));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert_only_pinned_live_script(&html);
    assert!(!html.contains("data-flora-payload=\""));
    assert!(!html.contains("data-flora-view=\""));
    assert!(!html.contains(" style=\""));
}

#[tokio::test]
async fn other_routes_stay_outside_the_settings_trellis_scope() {
    for uri in [
        "/feed",
        "/people",
        "/rules",
        "/profile/bob",
        "/profile",
        "/feed/compose",
    ] {
        let response = signed_in_get(uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        assert!(
            !document_body(&html).contains("flora-trellis-web-settings"),
            "{uri}"
        );
    }
    let response = request("GET", "/login", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(!document_body(&html).contains("flora-trellis-web-settings"));
}

#[tokio::test]
async fn a_live_session_renders_the_dashboard_chrome_with_private_caching() {
    let router = state_with_session();
    let response = request_on(
        &router,
        "/feed",
        &[(
            "cookie",
            "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1",
        )],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert!(
        response.headers().get(header::SET_COOKIE).is_none(),
        "an existing CSRF cookie is not rotated on page render"
    );
    let html = body_text(response).await;
    assert!(html.contains("data-flora-shell=\"dashboard\""));
    assert!(html.contains("class=\"flora-dash-nav\""));
    assert!(html.contains("class=\"flora-dash-user__name flora-type-15\">Alice</span>"));
    assert!(html.contains("@alice"));
    assert!(!html.contains("action=\"/logout\""));
    assert!(!document_body(&html).contains("flora-skip-link"));
    assert!(!html.contains("href=\"/login\""));
}

#[tokio::test]
async fn a_session_without_a_csrf_cookie_gets_one_on_the_page() {
    let response = request_on(
        &state_with_session(),
        "/settings",
        &[("cookie", "__Host-flora_refresh=session-1")],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    let cookies: Vec<String> = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok().map(str::to_string))
        .collect();
    assert_eq!(cookies.len(), 1, "{cookies:?}");
    assert!(cookies[0].starts_with("__Host-flora_csrf="), "{cookies:?}");
    let html = body_text(response).await;
    let token = cookies[0]
        .split(';')
        .next()
        .and_then(|pair| pair.split_once('='))
        .map(|(_, value)| value.to_string())
        .expect("token");
    assert!(
        html.contains(&format!("name=\"__flora_csrf\" value=\"{token}\"")),
        "the form posts the token the response cookie carries"
    );
}

#[tokio::test]
async fn login_carries_the_trellis_web_login_scope() {
    let response = request("GET", "/login", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-login\""));
    for class in [
        "class=\"flora-login__logo-row\"",
        "class=\"flora-trellis-web-login-form\"",
        "class=\"flora-login__submit\"",
    ] {
        assert!(html.contains(class), "missing login class {class}");
    }
    assert!(html.contains("aria-label=\"Показать пароль\""));
    assert!(!document_body(&html).contains("flora-login__sr-only"));
    let body = html
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body");
    assert!(body.contains("id=\"login-identifier\""));
    assert!(body.contains("id=\"login-password\""));
    assert!(body.contains("action=\"/login\""));
    for other in [
        "flora-trellis-web-feed",
        "flora-trellis-web-rules",
        "flora-trellis-web-profile_username",
        "flora-trellis-web-people",
    ] {
        assert!(!body.contains(other), "login must not carry {other}");
    }
}

#[tokio::test]
async fn other_routes_stay_outside_the_login_trellis_scope() {
    for uri in ["/feed", "/people", "/rules", "/profile/bob"] {
        let response = signed_in_get(uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        assert!(
            !document_body(&html).contains("flora-trellis-web-login"),
            "{uri}"
        );
    }
}

#[tokio::test]
async fn compose_carries_the_trellis_web_feed_compose_scope() {
    let response = request_on(
        &state_with_session(),
        "/feed/compose",
        &[(
            "cookie",
            "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1",
        )],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-feed_compose\""));
    assert!(
        html.contains("class=\"flora-trellis-web-feed_compose-form\""),
        "missing compose form box class"
    );
    let body = html
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body");
    assert!(body.contains("id=\"compose-content\""));
    assert!(body.contains("name=\"content\""));
    assert!(body.contains("rows=\"1\""));
    assert!(body.contains("required"));
    assert!(body.contains("maxlength=\"5000\""));
    assert!(body.contains("action=\"/feed/compose\""));
    assert!(body.contains("name=\"__flora_form_token\""));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert!(html.contains("name=\"robots\" content=\"noindex,nofollow\""));
}

#[tokio::test]
async fn the_compose_field_error_stays_inside_the_form_box() {
    let response = request_on(
        &state_with_session(),
        "/feed/compose",
        &[(
            "cookie",
            "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1",
        )],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    let body = html
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body");
    // A successful GET has no error; the error state is produced by the view
    // unit test, which asserts the same containment on the rendered markup.
    assert!(!body.contains("flora-ui-field__error"));
}

#[tokio::test]
async fn other_routes_stay_outside_the_compose_trellis_scope() {
    for uri in ["/feed", "/people", "/rules", "/profile"] {
        let response = signed_in_get(uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        assert!(
            !document_body(&html).contains("flora-trellis-web-feed_compose"),
            "{uri}"
        );
    }
    let response = request("GET", "/login", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(!document_body(&html).contains("flora-trellis-web-feed_compose"));
}

#[tokio::test]
async fn compose_alias_renders_the_same_form_under_the_compose_scope() {
    let response = request_on(
        &state_with_session(),
        "/compose",
        &[(
            "cookie",
            "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1",
        )],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-compose\""));
    assert!(
        html.contains("class=\"flora-trellis-web-compose-form\""),
        "missing compose alias form box class"
    );
    let body = html
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body");
    assert!(body.contains("action=\"/feed/compose\""));
    assert!(body.contains("id=\"compose-content\""));
    assert!(body.contains("name=\"content\""));
    assert!(body.contains("rows=\"1\""));
    assert!(body.contains("required"));
    assert!(body.contains("maxlength=\"5000\""));
    assert!(body.contains("name=\"__flora_form_token\""));
    for label in ["Post text", "Publish"] {
        assert!(body.contains(label), "missing compose label {label}");
    }
    assert!(!body.contains("flora-trellis-web-feed_compose"));
    assert!(!html.contains("data-flora-payload="));
    assert!(!html.contains("data-flora-view="));
}

#[tokio::test]
async fn compose_alias_requires_a_live_session() {
    let response = request("GET", "/compose", &[]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn communities_own_renders_the_empty_surface_with_trellis_scope() {
    let response = request("GET", "/communities/own", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ru");
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains("class=\"flora-page flora-trellis-web-communities_own\""));
    assert!(!document_body(&html).contains("flora-trellis-web-communities_own-title"));
    assert!(html.contains("class=\"flora-page__empty flora-trellis-web-communities_own-empty\""));
    assert!(!document_body(&html).contains("Ваши сообщества"));
    assert!(html.contains("Сообщество не найдено."));
    assert!(html.contains("href=\"/communities\""));
    assert!(html.contains(">К списку</a>"));
    assert!(html.contains("name=\"robots\" content=\"noindex,nofollow\""));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert!(!html.contains("data-flora-payload="));
    assert!(!html.contains("data-flora-view="));
    assert!(!html.contains("<script"));
    assert!(!html.contains(" style=\""));
    assert!(!html.contains('\u{2014}'));
}

#[tokio::test]
async fn other_routes_stay_outside_the_compose_alias_trellis_scope() {
    for uri in ["/feed", "/people", "/rules", "/communities/own"] {
        let response = signed_in_get(uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        assert!(
            !document_body(&html).contains("flora-trellis-web-compose"),
            "{uri}"
        );
    }
    let response = signed_in_get("/feed/compose").await;
    assert_eq!(response.status(), StatusCode::OK, "/feed/compose");
    let html = body_text(response).await;
    assert!(!document_body(&html).contains("flora-trellis-web-compose"));
}

#[tokio::test]
async fn other_routes_stay_outside_the_communities_own_trellis_scope() {
    for uri in [
        "/feed",
        "/people",
        "/rules",
        "/profile/bob",
        "/compose",
        "/feed/compose",
    ] {
        let response = signed_in_get(uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        assert!(
            !document_body(&html).contains("flora-trellis-web-communities_own"),
            "{uri}"
        );
    }
}

#[tokio::test]
async fn an_unknown_session_cookie_renders_the_signed_out_header() {
    let response = request_on(
        &state_with_session(),
        "/rules",
        &[("cookie", "__Host-flora_refresh=missing")],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "public, max-age=60"
    );
    let html = body_text(response).await;
    assert!(html.contains("href=\"/login\""));
    assert!(!html.contains("action=\"/logout\""));
}

/// Stub inbox with the measured state: two unread rows and a counter of two.
struct TwoRowInbox;

impl NotificationsUpstream for TwoRowInbox {
    fn page<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<NotificationsOutcome, NotificationsUpstreamError>> {
        Box::pin(async {
            Ok(NotificationsOutcome::Loaded(NotificationsPageDto {
                items: vec![
                    NotificationItemDto {
                        category: "social".to_string(),
                        comment_uuid: None,
                        created_at: "2026-11-24T10:00:00Z".to_string(),
                        is_read: false,
                        notification_uuid: "44444444-4444-4444-8444-444444444444".to_string(),
                        post_uuid: Some("8e3f8f7c-3a0f-4c12-9d6f-3a8a4f2b1c9d".to_string()),
                        text: "Alice liked your post".to_string(),
                        type_: "like".to_string(),
                    },
                    NotificationItemDto {
                        category: "social".to_string(),
                        comment_uuid: None,
                        created_at: "2026-11-24T09:00:00Z".to_string(),
                        is_read: false,
                        notification_uuid: "55555555-5555-4555-8555-555555555555".to_string(),
                        post_uuid: None,
                        text: "Bob started following you".to_string(),
                        type_: "follow".to_string(),
                    },
                ],
                unread_count: 2,
            }))
        })
    }

    fn mark_read<'a>(
        &'a self,
        _access_token: &'a str,
        _notification_uuid: &'a str,
    ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>> {
        Box::pin(async { Ok(NotificationsActionOutcome::Done) })
    }

    fn mark_all_read<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>> {
        Box::pin(async { Ok(NotificationsActionOutcome::Done) })
    }

    fn delete_all<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<NotificationsActionOutcome, NotificationsUpstreamError>> {
        Box::pin(async { Ok(NotificationsActionOutcome::Done) })
    }
}

fn notifications_router() -> axum::Router {
    let sessions = Arc::new(MemorySessions::new());
    sessions.insert_with_id(
        "session-1",
        SessionTokens {
            access_token: "access-1".to_string(),
            refresh_token: "refresh-1".to_string(),
            expires_at: flora_shell::service_jwt::unix_now() + 600,
        },
    );
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    let state = ShellState::new(
        ShellPolicy::social(),
        sessions,
        Arc::new(NoUpstream),
        Arc::new(UpstreamKeyRing::new("test-kid", key).expect("ring")),
    )
    .with_notifications(Arc::new(TwoRowInbox));
    app_with(RouteFlags::all()).with_state(state)
}

const NOTIFICATIONS_SESSION: &str = "__Host-flora_refresh=session-1";

fn document_body(html: &str) -> &str {
    html.split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body")
}

/// `<main>…</main>` only (the signed-in sidebar carries the viewer identity).
fn main_html(html: &str) -> &str {
    let main_at = html.find("<main").expect("main");
    let rest = &html[main_at..];
    let end = rest
        .find("</main>")
        .map_or(rest.len(), |at| at + "</main>".len());
    &rest[..end]
}

#[tokio::test]
async fn notifications_carries_the_trellis_web_notifications_scope() {
    let response = request_on(
        &notifications_router(),
        "/notifications",
        &[("cookie", NOTIFICATIONS_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-notifications\""));
    let body = document_body(&html);
    for class in [
        "flora-notifications__scroll",
        "flora-notifications__searchBox",
        "flora-notifications__tabsWrap",
        "flora-notifications__tab flora-type-15 flora-notifications__tab--active",
        "flora-notifications__clearBtn",
        "flora-notifications__listSection",
        "flora-notifications__unread flora-trellis-web-notifications-unread",
        "flora-notifications__list flora-trellis-web-notifications-list",
    ] {
        assert!(body.contains(class), "missing notifications class {class}");
    }
    assert!(!body.contains("flora-trellis-web-notifications-title"));
    assert!(!body.contains("flora-trellis-web-notifications-intro"));
    assert!(body.contains("placeholder=\"Поиск по уведомлениям\""));
    assert!(body.contains("<span class=\"flora-notifications__tabLabel\">Все</span>"));
    assert!(body.contains("<span class=\"flora-notifications__tabLabel\">Социальные</span>"));
    assert!(body.contains("<span class=\"flora-notifications__tabLabel\">От разработчика</span>"));
    assert!(body.contains("aria-label=\"Стереть уведомления\""));
    assert!(
        body.contains("Пока нет уведомлений. Здесь появятся лайки, комментарии и другие события.")
    );
    assert_eq!(
        body.matches(
            "class=\"flora-notifications__item flora-trellis-web-notifications-notification\""
        )
        .count(),
        2,
        "one generated box class per rendered notification"
    );
    assert!(body.contains("flora-notifications__icon flora-notifications__icon--like"));
    assert!(body.contains("flora-notifications__icon flora-notifications__icon--reply"));
    assert!(body.contains("class=\"flora-notifications__body\""));
    for id in [
        "flora-notifications-list",
        "flora-notifications-empty",
        "flora-notifications-unread",
        "flora-notifications-status",
    ] {
        assert!(body.contains(&format!("id=\"{id}\"")), "missing {id}");
    }
    // The live-refresh contract is frozen: ids, row attributes and the list
    // payload hooks keep their names; the hidden conditionals stay unboxed.
    assert!(body.contains("aria-live=\"polite\""));
    assert!(body.contains("data-flora-unread-template=\"Unread: {count}\""));
    assert!(body.contains("data-flora-label-error="));
    assert_eq!(body.matches("data-flora-unread=\"true\"").count(), 2);
    assert!(body.contains("Unread: 2"));
    assert!(!body.contains("flora-trellis-web-notifications-empty"));
    assert!(!body.contains("flora-trellis-web-notifications-status"));
    assert!(
        !html.contains("data-flora-payload=\""),
        "the page is SSR-only and carries no hydration payload"
    );
}

#[test]
fn the_live_refresh_replaces_only_the_list_children() {
    let script = social_web_server::notifications::LIVE_SCRIPT;
    for needle in [
        "var LIST_ID = \"flora-notifications-list\"",
        "var EMPTY_ID = \"flora-notifications-empty\"",
        "var UNREAD_ID = \"flora-notifications-unread\"",
        "var STATUS_ID = \"flora-notifications-status\"",
        "while (list.firstChild) list.removeChild(list.firstChild);",
        "list.appendChild(rows);",
        "flora-notifications__icon",
        "flora-notifications__body",
    ] {
        assert!(script.contains(needle), "{needle}");
    }
    // The list element, its id and its row attributes survive a refresh: the
    // script never replaces the list itself and never rewrites outer markup.
    for forbidden in ["replaceChild", "outerHTML", "innerHTML", "parentNode"] {
        assert!(!script.contains(forbidden), "{forbidden}");
    }
}

#[tokio::test]
async fn other_routes_stay_outside_the_notifications_trellis_scope() {
    for uri in ["/feed", "/people", "/rules", "/profile", "/feed/compose"] {
        let response = signed_in_get(uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        assert!(
            !document_body(&html).contains("flora-trellis-web-notifications"),
            "{uri}"
        );
    }
    let response = request("GET", "/login", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(!document_body(&html).contains("flora-trellis-web-notifications"));
}

/// Two recommendation cards: the measured repeat state for `/communities`.
struct RecommendedCommunities {
    items: Vec<CommunityCardDto>,
}

impl CommunitiesUpstream for RecommendedCommunities {
    fn recommended<'a>(
        &'a self,
        _access_token: &'a str,
        _take: u16,
    ) -> BoxFuture<'a, Result<CommunitiesOutcome, CommunitiesUpstreamError>> {
        let items = self.items.clone();
        Box::pin(async move {
            Ok(CommunitiesOutcome::Loaded(RecommendedCommunitiesDto {
                expires_at: "2026-12-13T10:05:00.000Z".to_string(),
                generated_at: "2026-12-13T10:00:00.000Z".to_string(),
                items,
            }))
        })
    }
}

/// Recommendation read that fails without touching the transport.
#[derive(Clone, Copy)]
enum CommunityVerdict {
    Unauthenticated,
    Unavailable,
}

struct RejectingCommunities(CommunityVerdict);

impl CommunitiesUpstream for RejectingCommunities {
    fn recommended<'a>(
        &'a self,
        _access_token: &'a str,
        _take: u16,
    ) -> BoxFuture<'a, Result<CommunitiesOutcome, CommunitiesUpstreamError>> {
        Box::pin(async move {
            Ok(match self.0 {
                CommunityVerdict::Unauthenticated => CommunitiesOutcome::Unauthenticated,
                CommunityVerdict::Unavailable => CommunitiesOutcome::Unavailable,
            })
        })
    }
}

fn community_cards() -> Vec<CommunityCardDto> {
    vec![
        CommunityCardDto {
            avatar_uuid: Some("9d7c0f2e-5a3b-4c8d-8e1f-2b3a4c5d6e7f".to_string()),
            community_id: "0b5a1d5e-1f4e-4d59-9f2a-6c1f2a7f4c11".to_string(),
            member_count: 48,
            name: "Rustaceans".to_string(),
            slug: "rustaceans".to_string(),
        },
        CommunityCardDto {
            avatar_uuid: None,
            community_id: "1c6b2e6f-2a5f-4e6a-8f3b-7d2f3b8f5d22".to_string(),
            member_count: 0,
            name: "Quiet Corner".to_string(),
            slug: "quiet-corner".to_string(),
        },
    ]
}

fn communities_router(upstream: Arc<dyn CommunitiesUpstream>) -> axum::Router {
    let sessions = Arc::new(MemorySessions::new());
    sessions.insert_with_id(
        "session-1",
        SessionTokens {
            access_token: "access-1".to_string(),
            refresh_token: "refresh-1".to_string(),
            expires_at: flora_shell::service_jwt::unix_now() + 600,
        },
    );
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    let state = ShellState::new(
        ShellPolicy::social(),
        sessions,
        Arc::new(NoUpstream),
        Arc::new(UpstreamKeyRing::new("test-kid", key).expect("ring")),
    )
    .with_communities(upstream);
    app_with(RouteFlags::all()).with_state(state)
}

const COMMUNITIES_SESSION: &str = "__Host-flora_refresh=session-1";

/// One community-profile read outcome for `/communities/{slug}`.
enum ProfileVerdict {
    Loaded(CommunityProfileDto),
    NotFound,
    Unauthenticated,
    Unavailable,
}

struct ProfileCommunities(ProfileVerdict);

impl CommunitiesUpstream for ProfileCommunities {
    fn recommended<'a>(
        &'a self,
        _access_token: &'a str,
        _take: u16,
    ) -> BoxFuture<'a, Result<CommunitiesOutcome, CommunitiesUpstreamError>> {
        Box::pin(async { Ok(CommunitiesOutcome::Unavailable) })
    }

    fn profile<'a>(
        &'a self,
        _access_token: &'a str,
        _slug: &'a str,
    ) -> BoxFuture<'a, Result<CommunitiesOutcome<CommunityProfileDto>, CommunitiesUpstreamError>>
    {
        match &self.0 {
            ProfileVerdict::Loaded(profile) => {
                let profile = profile.clone();
                Box::pin(async move { Ok(CommunitiesOutcome::Loaded(profile)) })
            }
            ProfileVerdict::NotFound => Box::pin(async { Ok(CommunitiesOutcome::NotFound) }),
            ProfileVerdict::Unauthenticated => {
                Box::pin(async { Ok(CommunitiesOutcome::Unauthenticated) })
            }
            ProfileVerdict::Unavailable => Box::pin(async { Ok(CommunitiesOutcome::Unavailable) }),
        }
    }
}

fn community_profile() -> CommunityProfileDto {
    CommunityProfileDto {
        avatar_uuid: None,
        community_id: "0b5a1d5e-1f4e-4d59-9f2a-6c1f2a7f4c11".to_string(),
        is_private: Some(true),
        member_count: 48,
        name: "Rustaceans".to_string(),
        role: Some("Owner".to_string()),
        slug: "rustaceans".to_string(),
    }
}

/// Owned-list read outcomes for `/communities/own`.
enum OwnedVerdict {
    Loaded(Vec<CommunityProfileDto>),
    Unauthenticated,
    Unavailable,
}

struct OwnedCommunities(OwnedVerdict);

impl CommunitiesUpstream for OwnedCommunities {
    fn recommended<'a>(
        &'a self,
        _access_token: &'a str,
        _take: u16,
    ) -> BoxFuture<'a, Result<CommunitiesOutcome, CommunitiesUpstreamError>> {
        Box::pin(async { Ok(CommunitiesOutcome::Unavailable) })
    }

    fn owned<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<CommunitiesOutcome<Vec<CommunityProfileDto>>, CommunitiesUpstreamError>>
    {
        match &self.0 {
            OwnedVerdict::Loaded(items) => {
                let items = items.clone();
                Box::pin(async move { Ok(CommunitiesOutcome::Loaded(items)) })
            }
            OwnedVerdict::Unauthenticated => {
                Box::pin(async { Ok(CommunitiesOutcome::Unauthenticated) })
            }
            OwnedVerdict::Unavailable => Box::pin(async { Ok(CommunitiesOutcome::Unavailable) }),
        }
    }
}

#[tokio::test]
async fn communities_own_redirects_to_the_first_owned_community() {
    let router = communities_router(Arc::new(OwnedCommunities(OwnedVerdict::Loaded(vec![
        community_profile(),
    ]))));
    let response = request_on(
        &router,
        "/communities/own",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        header_value(&response, header::LOCATION),
        "/communities/rustaceans"
    );
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn communities_own_with_no_owned_list_keeps_the_empty_surface() {
    let router = communities_router(Arc::new(OwnedCommunities(OwnedVerdict::Loaded(Vec::new()))));
    let response = request_on(
        &router,
        "/communities/own",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-communities_own\""));
    assert!(html.contains("Сообщество не найдено."));
}

#[tokio::test]
async fn communities_own_unauthenticated_owned_read_signs_the_session_out() {
    let router = communities_router(Arc::new(OwnedCommunities(OwnedVerdict::Unauthenticated)));
    let response = request_on(
        &router,
        "/communities/own",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn communities_own_owned_read_failure_renders_unavailable() {
    let router = communities_router(Arc::new(OwnedCommunities(OwnedVerdict::Unavailable)));
    let response = request_on(
        &router,
        "/communities/own",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let html = body_text(response).await;
    assert!(html.contains("Сообщества недоступны"));
}

#[tokio::test]
async fn communities_carries_the_trellis_web_communities_scope_and_cards() {
    let router = communities_router(Arc::new(RecommendedCommunities {
        items: community_cards(),
    }));
    let response = request_on(&router, "/communities", &[("cookie", COMMUNITIES_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ru");

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains("class=\"flora-page flora-trellis-web-communities\""));
    let body = document_body(&html);
    let list_class = "flora-communities__list flora-trellis-web-communities-list";
    assert!(
        body.contains(list_class),
        "missing communities class {list_class}"
    );
    assert!(!body.contains("flora-trellis-web-communities-title"));
    assert!(!body.contains("flora-communities__own"));
    assert!(!body.contains("flora-trellis-web-communities-empty"));
    assert_eq!(
        body.matches("class=\"flora-communities__card flora-trellis-web-communities-card\"")
            .count(),
        2,
        "one generated box class per recommended card"
    );
    for text in [
        "Rustaceans",
        "<strong class=\"flora-communities__members-count\">48</strong>",
        "Quiet Corner",
        "<strong class=\"flora-communities__members-count\">1</strong>",
        "участников",
        "Подписаться",
    ] {
        assert!(body.contains(text), "missing communities text {text}");
    }
    assert_eq!(
        body.matches("class=\"flora-communities__join\"").count(),
        2,
        "every recommendation card carries the Next join button"
    );
    assert!(body.contains("aria-label=\"Не интересно: Rustaceans\""));
    assert!(
        !body.contains(
            "Пока нет рекомендаций. Загляните позже или создайте своё во вкладке «Ваши сообщества»."
        ),
        "the source omits the empty hint when cards are present"
    );
    assert!(!body.contains("/communities/own"));
    assert!(!body.contains(">Ваши сообщества</a>"));
    assert!(!body.contains("flora-trellis-web-communities_own"));
    assert!(html.contains("name=\"robots\" content=\"noindex,nofollow\""));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert!(!html.contains("data-flora-payload="));
    assert!(!html.contains("data-flora-view="));
    assert_only_pinned_live_script(&html);
    assert!(!html.contains(" style=\""));
    assert!(!html.contains('\u{2014}'));
}

#[tokio::test]
async fn an_empty_communities_page_renders_the_source_hint() {
    let router = communities_router(Arc::new(RecommendedCommunities { items: Vec::new() }));
    let response = request_on(&router, "/communities", &[("cookie", COMMUNITIES_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-communities\""));
    assert!(html.contains(
        "Пока нет рекомендаций. Загляните позже или создайте своё во вкладке «Ваши сообщества»."
    ));
    assert!(!document_body(&html).contains("flora-trellis-web-communities-card"));
}

#[tokio::test]
async fn anonymous_communities_requests_are_sent_to_the_form() {
    let router = communities_router(Arc::new(RecommendedCommunities {
        items: community_cards(),
    }));
    let response = request_on(&router, "/communities", &[]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    assert_eq!(header_value(&response, header::VARY), "Cookie");
}

#[tokio::test]
async fn a_rejected_communities_token_signs_the_session_out() {
    let router = communities_router(Arc::new(RejectingCommunities(
        CommunityVerdict::Unauthenticated,
    )));
    let response = request_on(&router, "/communities", &[("cookie", COMMUNITIES_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn an_unavailable_communities_upstream_renders_the_shell_error_page() {
    let router = communities_router(Arc::new(RejectingCommunities(
        CommunityVerdict::Unavailable,
    )));
    let response = request_on(&router, "/communities", &[("cookie", COMMUNITIES_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    let html = body_text(response).await;
    assert!(html.contains("Сообщества недоступны"));
    assert!(!html.contains("flora-trellis-web-communities\""));
}

#[tokio::test]
async fn an_unconfigured_communities_upstream_unmounts_the_page() {
    let response = request_on(
        &state_with_session(),
        "/communities",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn community_carries_the_trellis_web_community_scope_and_header() {
    let router = communities_router(Arc::new(ProfileCommunities(ProfileVerdict::Loaded(
        community_profile(),
    ))));
    let response = request_on(
        &router,
        "/communities/rustaceans",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ru");

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains("class=\"flora-page flora-trellis-web-community\""));
    let body = document_body(&html);
    for class in [
        "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-community-title",
        "flora-community__members flora-trellis-web-community-members",
        "flora-community__privacy flora-trellis-web-community-privacy",
    ] {
        assert!(body.contains(class), "missing community class {class}");
    }
    assert!(
        body.contains(
            "<h2 class=\"flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-community-title\">Rustaceans</h2>"
        ),
        "the source renders the community name as an H2"
    );
    for text in [
        "Rustaceans",
        "<strong>48</strong>\u{a0}участников",
        "Приватное сообщество",
    ] {
        assert!(body.contains(text), "missing community text {text}");
    }
    let main = main_html(&html);
    assert!(!main.contains("flora-profile__back"));
    assert!(!main.contains("href=\"/communities\""));
    assert!(!main.contains(">К списку</a>"));
    assert!(!body.contains("flora-trellis-web-communities\""));
    assert!(!body.contains("flora-trellis-web-communities_own"));
    assert!(html.contains("name=\"robots\" content=\"noindex,nofollow\""));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert!(!html.contains("data-flora-payload="));
    assert!(!html.contains("data-flora-view="));
    assert_only_pinned_live_script(&html);
    assert!(!html.contains(" style=\""));
    assert!(!html.contains('\u{2014}'));
}

#[tokio::test]
async fn the_community_slug_route_keeps_the_owned_communities_page() {
    let router = communities_router(Arc::new(ProfileCommunities(ProfileVerdict::NotFound)));
    let own = request_on(&router, "/communities/own", &[]).await;
    assert_eq!(own.status(), StatusCode::OK);
    let html = body_text(own).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-communities_own\""));
}

#[tokio::test]
async fn a_missing_community_renders_the_shell_error_page() {
    let router = communities_router(Arc::new(ProfileCommunities(ProfileVerdict::NotFound)));
    let response = request_on(
        &router,
        "/communities/quiet-corner",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    let html = body_text(response).await;
    assert!(html.contains("Страница не найдена"));
    assert!(!html.contains("flora-trellis-web-community\""));
}

#[tokio::test]
async fn an_unavailable_community_profile_renders_the_shell_error_page() {
    let router = communities_router(Arc::new(ProfileCommunities(ProfileVerdict::Unavailable)));
    let response = request_on(
        &router,
        "/communities/rustaceans",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    let html = body_text(response).await;
    assert!(html.contains("Сообщества недоступны"));
    assert!(!html.contains("flora-trellis-web-community\""));
}

#[tokio::test]
async fn anonymous_community_requests_are_sent_to_the_form() {
    let router = communities_router(Arc::new(ProfileCommunities(ProfileVerdict::Loaded(
        community_profile(),
    ))));
    let response = request_on(&router, "/communities/rustaceans", &[]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    assert_eq!(header_value(&response, header::VARY), "Cookie");
}

#[tokio::test]
async fn a_rejected_community_token_signs_the_session_out() {
    let router = communities_router(Arc::new(ProfileCommunities(
        ProfileVerdict::Unauthenticated,
    )));
    let response = request_on(
        &router,
        "/communities/rustaceans",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn an_unconfigured_communities_upstream_unmounts_the_profile_page() {
    let response = request_on(
        &state_with_session(),
        "/communities/rustaceans",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn community_settings_carry_the_trellis_web_community_settings_scope_and_sections() {
    let router = communities_router(Arc::new(ProfileCommunities(ProfileVerdict::Loaded(
        community_profile(),
    ))));
    let response = request_on(
        &router,
        "/communities/rustaceans/settings",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ru");

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains("<title>Настройки сообщества</title>"));
    assert!(html.contains("class=\"flora-page flora-trellis-web-community_settings\""));
    let body = document_body(&html);
    for class in [
        "flora-community-settings__feed",
        "flora-community-settings__sidebar flora-trellis-web-community_settings-sidebar",
        "flora-community-settings__heading flora-trellis-web-community_settings-general_heading",
        "flora-community-settings__form-row flora-trellis-web-community_settings-general_fields",
        "flora-community-settings__heading flora-trellis-web-community_settings-privacy_heading",
        "flora-community-settings__card flora-trellis-web-community_settings-privacy_card",
        "flora-community-settings__heading flora-trellis-web-community_settings-danger_heading",
        "flora-community-settings__danger-hint flora-trellis-web-community_settings-danger_hint",
        "flora-community-settings__danger-action flora-trellis-web-community_settings-danger_action",
    ] {
        assert!(
            body.contains(class),
            "missing community settings class {class}"
        );
    }
    assert!(!body.contains("flora-trellis-web-community_settings-title"));
    assert!(!body.contains("flora-profile__back"));
    for text in [
        "Основное",
        "Приватность",
        "Опасная зона",
        "Название",
        "Ссылка",
        "Rustaceans",
        "value=\"rustaceans\"",
        "Адрес сообщества: /communities/rustaceans",
        "Публичное сообщество",
        "Удаление сообщества",
        "Это действие необратимо. Все участники, посты и настройки сообщества будут удалены.",
        "Удалить сообщество",
        "К сообществу",
    ] {
        assert!(
            body.contains(text),
            "missing community settings text {text}"
        );
    }
    for section in ["general", "privacy", "danger"] {
        assert!(body.contains(&format!("id=\"flora-community-settings-tab-{section}\"")));
    }
    assert!(body.contains("href=\"/communities/rustaceans\""));
    assert!(body.contains("type=\"checkbox\""));
    assert!(body.contains("type=\"radio\""));
    assert!(body.contains("disabled"));
    // The signed-in header carries the logout form; the settings body itself
    // renders no forms and its fields stay read-only.
    let main_start = body.find("<main").expect("main");
    let main_end = main_start + body[main_start..].find("</main>").expect("main close");
    let main = &body[main_start..main_end];
    assert_eq!(
        main.matches(" checked").count(),
        1,
        "the general tab radio is the only checked control"
    );
    assert_eq!(
        main.matches("<input").count(),
        8,
        "three tab radios, two read-only fields, avatar file, toggle and confirm"
    );
    assert!(
        !main.contains("<form"),
        "the settings body renders no forms"
    );
    assert!(html.contains("name=\"robots\" content=\"noindex,nofollow\""));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert!(!html.contains("data-flora-payload="));
    assert!(!html.contains("data-flora-view="));
    assert_only_pinned_live_script(&html);
}

#[tokio::test]
async fn a_non_owner_reads_the_forbidden_notice_in_community_settings() {
    let mut profile = community_profile();
    profile.role = Some("Member".to_string());
    let router = communities_router(Arc::new(ProfileCommunities(ProfileVerdict::Loaded(
        profile,
    ))));
    let response = request_on(
        &router,
        "/communities/rustaceans/settings",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-community_settings\""));
    let main = main_html(&html);
    assert!(main.contains("flora-community-settings__placeholder"));
    assert!(main.contains("Настройки доступны только владельцу сообщества."));
    assert!(!main.contains("Страница не найдена"));
    assert!(!main.contains("flora-community-settings__sidebar"));
    assert!(!main.contains("type=\"checkbox\""));
    assert!(!main.contains("Сохранить"));
    assert!(!main.contains("Удалить сообщество"));
    assert!(!main.contains("<input"));
}

#[tokio::test]
async fn an_unknown_community_settings_slug_renders_the_missing_notice() {
    let router = communities_router(Arc::new(ProfileCommunities(ProfileVerdict::NotFound)));
    let response = request_on(
        &router,
        "/communities/quiet-corner/settings",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-community_settings\""));
    let main = main_html(&html);
    assert!(main.contains("flora-community-settings__placeholder"));
    assert!(main.contains("Сообщество не найдено."));
    assert!(!main.contains("Страница не найдена"));
    assert!(!main.contains("flora-community-settings__sidebar"));
    assert!(!main.contains("<input"));
}

#[tokio::test]
async fn an_unavailable_community_settings_profile_renders_the_shell_error_page() {
    let router = communities_router(Arc::new(ProfileCommunities(ProfileVerdict::Unavailable)));
    let response = request_on(
        &router,
        "/communities/rustaceans/settings",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    let html = body_text(response).await;
    assert!(html.contains("Сообщества недоступны"));
    assert!(!html.contains("class=\"flora-page flora-trellis-web-community_settings\""));
}

#[tokio::test]
async fn anonymous_community_settings_requests_are_sent_to_the_form() {
    let router = communities_router(Arc::new(ProfileCommunities(ProfileVerdict::Loaded(
        community_profile(),
    ))));
    let response = request_on(&router, "/communities/rustaceans/settings", &[]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    assert_eq!(header_value(&response, header::VARY), "Cookie");
}

#[tokio::test]
async fn a_rejected_community_settings_token_signs_the_session_out() {
    let router = communities_router(Arc::new(ProfileCommunities(
        ProfileVerdict::Unauthenticated,
    )));
    let response = request_on(
        &router,
        "/communities/rustaceans/settings",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn an_unconfigured_communities_upstream_unmounts_the_settings_page() {
    let response = request_on(
        &state_with_session(),
        "/communities/rustaceans/settings",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn the_community_settings_rollback_flag_unmounts_only_that_route() {
    let sessions = Arc::new(MemorySessions::new());
    sessions.insert_with_id(
        "session-1",
        SessionTokens {
            access_token: "access-1".to_string(),
            refresh_token: "refresh-1".to_string(),
            expires_at: flora_shell::service_jwt::unix_now() + 600,
        },
    );
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    let state = ShellState::new(
        ShellPolicy::social(),
        sessions,
        Arc::new(NoUpstream),
        Arc::new(UpstreamKeyRing::new("test-kid", key).expect("ring")),
    )
    .with_communities(Arc::new(ProfileCommunities(ProfileVerdict::Loaded(
        community_profile(),
    ))));
    let router = app_with(RouteFlags {
        community_settings: false,
        ..RouteFlags::all()
    })
    .with_state(state);
    let settings = request_on(
        &router,
        "/communities/rustaceans/settings",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(settings.status(), StatusCode::NOT_FOUND);
    let community = request_on(
        &router,
        "/communities/rustaceans",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(community.status(), StatusCode::OK);
}

#[tokio::test]
async fn the_community_rollback_flag_unmounts_only_that_route() {
    let sessions = Arc::new(MemorySessions::new());
    sessions.insert_with_id(
        "session-1",
        SessionTokens {
            access_token: "access-1".to_string(),
            refresh_token: "refresh-1".to_string(),
            expires_at: flora_shell::service_jwt::unix_now() + 600,
        },
    );
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    let state = ShellState::new(
        ShellPolicy::social(),
        sessions,
        Arc::new(NoUpstream),
        Arc::new(UpstreamKeyRing::new("test-kid", key).expect("ring")),
    )
    .with_communities(Arc::new(RecommendedCommunities {
        items: community_cards(),
    }));
    let router = app_with(RouteFlags {
        community: false,
        ..RouteFlags::all()
    })
    .with_state(state);
    let response = request_on(
        &router,
        "/communities/rustaceans",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let communities = request_on(&router, "/communities", &[("cookie", COMMUNITIES_SESSION)]).await;
    assert_eq!(communities.status(), StatusCode::OK);
    let own = request_on(&router, "/communities/own", &[]).await;
    assert_eq!(own.status(), StatusCode::OK);
}

#[tokio::test]
async fn the_communities_rollback_flag_unmounts_only_that_route() {
    let sessions = Arc::new(MemorySessions::new());
    sessions.insert_with_id(
        "session-1",
        SessionTokens {
            access_token: "access-1".to_string(),
            refresh_token: "refresh-1".to_string(),
            expires_at: flora_shell::service_jwt::unix_now() + 600,
        },
    );
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    let state = ShellState::new(
        ShellPolicy::social(),
        sessions,
        Arc::new(NoUpstream),
        Arc::new(UpstreamKeyRing::new("test-kid", key).expect("ring")),
    )
    .with_communities(Arc::new(RecommendedCommunities {
        items: community_cards(),
    }));
    let router = app_with(RouteFlags {
        communities: false,
        ..RouteFlags::all()
    })
    .with_state(state);
    let response = request_on(&router, "/communities", &[("cookie", COMMUNITIES_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let own = request_on(&router, "/communities/own", &[]).await;
    assert_eq!(own.status(), StatusCode::OK);
}

/// One music genre-page read outcome for `/music/genre/{genreId}`.
#[derive(Clone, Copy)]
enum GenreVerdict {
    Loaded,
    LoadedEmpty,
    NotFound,
    Unauthenticated,
    Unavailable,
    TransportError,
}

struct GenreMusic(GenreVerdict);

impl MusicUpstream for GenreMusic {
    fn catalog<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenreCatalogDto>, MusicUpstreamError>> {
        Box::pin(async { Ok(MusicOutcome::Unavailable) })
    }

    fn genre_page<'a>(
        &'a self,
        _access_token: &'a str,
        _genre_id: &'a str,
        _subgenre_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenrePageDto>, MusicUpstreamError>> {
        match self.0 {
            GenreVerdict::Loaded => {
                let page = music_genre_page();
                Box::pin(async move { Ok(MusicOutcome::Loaded(page)) })
            }
            GenreVerdict::LoadedEmpty => {
                let mut page = music_genre_page();
                page.collections[0].tracks = Vec::new();
                Box::pin(async move { Ok(MusicOutcome::Loaded(page)) })
            }
            GenreVerdict::NotFound => Box::pin(async { Ok(MusicOutcome::NotFound) }),
            GenreVerdict::Unauthenticated => Box::pin(async { Ok(MusicOutcome::Unauthenticated) }),
            GenreVerdict::Unavailable => Box::pin(async { Ok(MusicOutcome::Unavailable) }),
            GenreVerdict::TransportError => Box::pin(async { Err(MusicUpstreamError::Client) }),
        }
    }
}

/// One music catalog read outcome for `/music`.
#[derive(Clone, Copy)]
enum HubVerdict {
    Loaded,
    NotFound,
    Unauthenticated,
    Unavailable,
    TransportError,
}

struct HubMusic(HubVerdict);

impl MusicUpstream for HubMusic {
    fn catalog<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenreCatalogDto>, MusicUpstreamError>> {
        match self.0 {
            HubVerdict::Loaded => {
                let catalog = music_catalog();
                Box::pin(async move { Ok(MusicOutcome::Loaded(catalog)) })
            }
            HubVerdict::NotFound => Box::pin(async { Ok(MusicOutcome::NotFound) }),
            HubVerdict::Unauthenticated => Box::pin(async { Ok(MusicOutcome::Unauthenticated) }),
            HubVerdict::Unavailable => Box::pin(async { Ok(MusicOutcome::Unavailable) }),
            HubVerdict::TransportError => Box::pin(async { Err(MusicUpstreamError::Client) }),
        }
    }

    fn genre_page<'a>(
        &'a self,
        _access_token: &'a str,
        _genre_id: &'a str,
        _subgenre_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenrePageDto>, MusicUpstreamError>> {
        let page = music_genre_page();
        Box::pin(async move { Ok(MusicOutcome::Loaded(page)) })
    }
}

/// A loaded subgenre page that records the ids the handler read.
#[derive(Default)]
struct ScopedMusic {
    seen: Mutex<Option<(String, Option<String>)>>,
}

impl MusicUpstream for ScopedMusic {
    fn catalog<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenreCatalogDto>, MusicUpstreamError>> {
        Box::pin(async { Ok(MusicOutcome::Unavailable) })
    }

    fn genre_page<'a>(
        &'a self,
        _access_token: &'a str,
        genre_id: &'a str,
        subgenre_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenrePageDto>, MusicUpstreamError>> {
        *self.seen.lock().expect("seen") =
            Some((genre_id.to_string(), subgenre_id.map(str::to_string)));
        let page = music_genre_page();
        Box::pin(async move { Ok(MusicOutcome::Loaded(page)) })
    }
}

fn music_track(title: &str, artist: &str, duration_ms: u32, uuid: &str) -> MusicTrackDto {
    MusicTrackDto {
        artist_credits: vec![TrackArtistCreditDto {
            artist_uuid: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".to_string(),
            display_name: artist.to_string(),
            joiner_before: String::new(),
        }],
        artist_display: artist.to_string(),
        cover_color_id: None,
        created_at: "2026-12-01T10:00:00.000Z".to_string(),
        duration_ms,
        genre_id: None,
        has_cover_image: false,
        license_id: None,
        published_at: None,
        scope: "platform".to_string(),
        tags: None,
        title: title.to_string(),
        track_kind_id: None,
        track_uuid: uuid.to_string(),
    }
}

fn music_catalog() -> MusicGenreCatalogDto {
    let genres = [
        ("pop", "Поп"),
        ("hiphop", "Хип-хоп"),
        ("electronics", "Электроника"),
        ("rock", "Рок"),
        ("instrumental", "Инструментальная"),
        ("jazz", "Джаз"),
        ("folk", "Фолк"),
        ("rnb", "R&B"),
    ];
    MusicGenreCatalogDto {
        genres: genres
            .into_iter()
            .enumerate()
            .map(|(index, (id, title))| MusicGenreDto {
                description: None,
                id: id.to_string(),
                subgenres: Vec::new(),
                title: title.to_string(),
                track_count: u32::try_from(index).expect("track count"),
            })
            .collect(),
    }
}

fn music_genre_page() -> MusicGenrePageDto {
    MusicGenrePageDto {
        active_subgenre: None,
        genre: MusicGenreDto {
            description: None,
            id: "rock".to_string(),
            subgenres: vec![
                MusicSubgenreDto {
                    description: None,
                    id: "indie".to_string(),
                    title: "Инди".to_string(),
                    track_count: 2,
                },
                MusicSubgenreDto {
                    description: None,
                    id: "punk".to_string(),
                    title: "Панк".to_string(),
                    track_count: 2,
                },
            ],
            title: "Рок".to_string(),
            track_count: 6,
        },
        collections: vec![
            MusicGenreCollectionDto {
                id: "popular".to_string(),
                title: "Популярное".to_string(),
                tracks: vec![
                    music_track(
                        "Ночной город",
                        "Аврора",
                        225_000,
                        "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
                    ),
                    music_track(
                        "Тихий дождь",
                        "Моно",
                        198_000,
                        "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
                    ),
                ],
            },
            MusicGenreCollectionDto {
                id: "new".to_string(),
                title: "Новое".to_string(),
                tracks: vec![music_track(
                    "Первый свет",
                    "Аврора",
                    241_000,
                    "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
                )],
            },
        ],
    }
}

fn music_state(upstream: Arc<dyn MusicUpstream>) -> ShellState {
    let sessions = Arc::new(MemorySessions::new());
    sessions.insert_with_id(
        "session-1",
        SessionTokens {
            access_token: "access-1".to_string(),
            refresh_token: "refresh-1".to_string(),
            expires_at: flora_shell::service_jwt::unix_now() + 600,
        },
    );
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    ShellState::new(
        ShellPolicy::social(),
        sessions,
        Arc::new(NoUpstream),
        Arc::new(UpstreamKeyRing::new("test-kid", key).expect("ring")),
    )
    .with_music(upstream)
}

fn music_router(upstream: Arc<dyn MusicUpstream>) -> axum::Router {
    app_with(RouteFlags::all()).with_state(music_state(upstream))
}

const MUSIC_SESSION: &str = "__Host-flora_refresh=session-1";

#[tokio::test]
async fn music_genre_carries_the_trellis_web_music_genre_scope_and_collections() {
    let router = music_router(Arc::new(GenreMusic(GenreVerdict::Loaded)));
    let response = request_on(&router, "/music/genre/rock", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ru");

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains("class=\"flora-page flora-trellis-web-music_genre\""));
    let body = document_body(&html);
    for class in [
        "flora-music-genre__heading flora-trellis-web-music_genre-title",
        "flora-music-genre__chips flora-trellis-web-music_genre-chips",
        "flora-music-genre__collection flora-trellis-web-music_genre-popular",
        "flora-music-genre__collection flora-trellis-web-music_genre-fresh",
    ] {
        assert!(body.contains(class), "missing music genre class {class}");
    }
    assert_eq!(
        body.matches("flora-music-genre__chip ").count(),
        3,
        "«Всё» plus two subgenre chips"
    );
    assert_eq!(
        body.matches("flora-music-genre__chip--active").count(),
        1,
        "only «Всё» is active on the genre route"
    );
    assert!(body.contains("flora-music-genre__chip--active\">Всё<"));
    assert!(!body.contains("flora-music-genre__chip--active\">Инди<"));
    assert!(!body.contains("flora-music-genre__chip--active\">Панк<"));
    for text in [
        "Жанр",
        "Рок",
        "Всё",
        "Инди",
        "Панк",
        "Популярное",
        "Новое",
        "Ночной город",
        "Аврора",
        "3:45",
        "Тихий дождь",
        "3:18",
        "Первый свет",
        "4:01",
    ] {
        assert!(body.contains(text), "missing music genre text {text}");
    }
    assert!(body.contains("aria-labelledby=\"music-genre-collection-0\""));
    assert!(body.contains("aria-labelledby=\"music-genre-collection-1\""));
    assert!(
        !body.contains("<a class=\"flora-music-genre__chip"),
        "chips are inert spans"
    );
    assert!(html.contains("name=\"robots\" content=\"noindex,nofollow\""));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert!(!html.contains("data-flora-payload="));
    assert!(!html.contains("data-flora-view="));
    assert_only_pinned_live_script(&html);
    assert!(!html.contains(" style=\""));
    assert!(!html.contains('\u{2014}'));
}

#[tokio::test]
async fn music_subgenre_carries_the_scope_and_marks_the_matching_chip_active() {
    let music = Arc::new(ScopedMusic::default());
    let router = music_router(music.clone());
    let response = request_on(
        &router,
        "/music/genre/rock/punk",
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ru");
    assert_eq!(
        *music.seen.lock().expect("seen"),
        Some(("rock".to_string(), Some("punk".to_string()))),
        "the handler reads the genre page with the subgenre query"
    );

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains("class=\"flora-page flora-trellis-web-music_subgenre\""));
    let body = document_body(&html);
    for class in [
        "flora-music-genre__heading flora-trellis-web-music_subgenre-title",
        "flora-music-genre__chips flora-trellis-web-music_subgenre-chips",
        "flora-music-genre__collection flora-trellis-web-music_subgenre-popular",
        "flora-music-genre__collection flora-trellis-web-music_subgenre-fresh",
        "flora-music-genre__chip flora-trellis-web-music_subgenre-chip",
    ] {
        assert!(body.contains(class), "missing music subgenre class {class}");
    }
    assert_eq!(
        body.matches("flora-music-genre__chip ").count(),
        3,
        "«Всё» plus two subgenre chips"
    );
    assert_eq!(
        body.matches("flora-music-genre__chip--active").count(),
        1,
        "exactly one matching chip is active"
    );
    assert!(body.contains("flora-music-genre__chip--active\">Панк<"));
    assert!(!body.contains("flora-music-genre__chip--active\">Всё<"));
    assert!(!body.contains("flora-trellis-web-music_genre-"));
    for text in [
        "Жанр",
        "Рок",
        "Всё",
        "Инди",
        "Панк",
        "Популярное",
        "Новое",
        "Ночной город",
        "Аврора",
        "3:45",
        "Тихий дождь",
        "3:18",
        "Первый свет",
        "4:01",
    ] {
        assert!(body.contains(text), "missing music subgenre text {text}");
    }
    assert!(body.contains("aria-labelledby=\"music-genre-collection-0\""));
    assert!(body.contains("aria-labelledby=\"music-genre-collection-1\""));
    assert!(html.contains("name=\"robots\" content=\"noindex,nofollow\""));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert!(!html.contains("data-flora-payload="));
    assert!(!html.contains("data-flora-view="));
    assert_only_pinned_live_script(&html);
    assert!(!html.contains(" style=\""));
    assert!(!html.contains('\u{2014}'));
}

#[tokio::test]
async fn a_missing_music_subgenre_renders_the_shell_error_page() {
    let router = music_router(Arc::new(GenreMusic(GenreVerdict::NotFound)));
    let response = request_on(
        &router,
        "/music/genre/rock/punk",
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    let html = body_text(response).await;
    assert!(html.contains("Страница не найдена"));
    assert!(!html.contains("flora-trellis-web-music_subgenre\""));
}

#[tokio::test]
async fn anonymous_music_subgenre_requests_are_sent_to_the_form() {
    let router = music_router(Arc::new(GenreMusic(GenreVerdict::Loaded)));
    let response = request_on(&router, "/music/genre/rock/punk", &[]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    assert_eq!(header_value(&response, header::VARY), "Cookie");
}

#[tokio::test]
async fn the_music_subgenre_rollback_flag_unmounts_only_that_route() {
    let router = app_with(RouteFlags {
        music_subgenre: false,
        ..RouteFlags::all()
    })
    .with_state(music_state(Arc::new(GenreMusic(GenreVerdict::Loaded))));
    let subgenre = request_on(
        &router,
        "/music/genre/rock/punk",
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(subgenre.status(), StatusCode::NOT_FOUND);
    let genre = request_on(&router, "/music/genre/rock", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(genre.status(), StatusCode::OK);
}

#[tokio::test]
async fn an_empty_music_collection_keeps_its_box_and_source_empty_text() {
    let router = music_router(Arc::new(GenreMusic(GenreVerdict::LoadedEmpty)));
    let response = request_on(&router, "/music/genre/rock", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    let body = document_body(&html);
    assert!(body.contains("flora-music-genre__collection flora-trellis-web-music_genre-popular"));
    assert!(body.contains("flora-music-genre__collection flora-trellis-web-music_genre-fresh"));
    assert!(body.contains("Здесь появятся треки жанра."));
    assert!(!body.contains("Ночной город"));
}

#[tokio::test]
async fn a_missing_music_genre_renders_the_shell_error_page() {
    let router = music_router(Arc::new(GenreMusic(GenreVerdict::NotFound)));
    let response = request_on(&router, "/music/genre/jazz", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    let html = body_text(response).await;
    assert!(html.contains("Страница не найдена"));
    assert!(!html.contains("flora-trellis-web-music_genre\""));
}

#[tokio::test]
async fn an_unavailable_music_upstream_renders_the_retry_page() {
    let router = music_router(Arc::new(GenreMusic(GenreVerdict::Unavailable)));
    let response = request_on(&router, "/music/genre/rock", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    let html = body_text(response).await;
    assert!(html.contains("Музыка недоступна"));
    assert!(!html.contains("flora-trellis-web-music_genre\""));
}

#[tokio::test]
async fn a_music_transport_error_renders_the_retry_page() {
    let router = music_router(Arc::new(GenreMusic(GenreVerdict::TransportError)));
    let response = request_on(&router, "/music/genre/rock", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let html = body_text(response).await;
    assert!(html.contains("Музыка недоступна"));
}

#[tokio::test]
async fn anonymous_music_genre_requests_are_sent_to_the_form() {
    let router = music_router(Arc::new(GenreMusic(GenreVerdict::Loaded)));
    let response = request_on(&router, "/music/genre/rock", &[]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    assert_eq!(header_value(&response, header::VARY), "Cookie");
}

#[tokio::test]
async fn a_rejected_music_token_signs_the_session_out() {
    let router = music_router(Arc::new(GenreMusic(GenreVerdict::Unauthenticated)));
    let response = request_on(&router, "/music/genre/rock", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn an_unconfigured_music_upstream_unmounts_the_genre_page() {
    let response = request_on(
        &state_with_session(),
        "/music/genre/rock",
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn the_music_genre_rollback_flag_unmounts_only_that_route() {
    let sessions = Arc::new(MemorySessions::new());
    sessions.insert_with_id(
        "session-1",
        SessionTokens {
            access_token: "access-1".to_string(),
            refresh_token: "refresh-1".to_string(),
            expires_at: flora_shell::service_jwt::unix_now() + 600,
        },
    );
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    let state = ShellState::new(
        ShellPolicy::social(),
        sessions,
        Arc::new(NoUpstream),
        Arc::new(UpstreamKeyRing::new("test-kid", key).expect("ring")),
    )
    .with_music(Arc::new(GenreMusic(GenreVerdict::Loaded)));
    let router = app_with(RouteFlags {
        music_genre: false,
        ..RouteFlags::all()
    })
    .with_state(state);
    let response = request_on(&router, "/music/genre/rock", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let rules = request_on(&router, "/rules", &[]).await;
    assert_eq!(rules.status(), StatusCode::OK);
}

#[tokio::test]
async fn music_hub_carries_the_trellis_scope_and_the_genre_carousel() {
    let router = music_router(Arc::new(HubMusic(HubVerdict::Loaded)));
    let response = request_on(&router, "/music", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ru");

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains("class=\"flora-page flora-trellis-web-music\""));
    let body = document_body(&html);
    for class in [
        "flora-music__heading flora-trellis-web-music-title",
        "flora-music__search flora-trellis-web-music-search",
        "flora-music__tabs flora-trellis-web-music-tabs",
        "flora-music__genres-heading flora-trellis-web-music-genres_heading",
        "flora-music__genres flora-trellis-web-music-genres",
    ] {
        assert!(body.contains(class), "missing music hub class {class}");
    }
    for text in [
        "Добавить трек",
        "Поиск по музыке",
        "Рекомендации",
        "Моя музыка",
        "Мой поток",
        "Бесконечный микс из публичных треков",
        "Жанры",
        "Поп",
        "Хип-хоп",
        "Электроника",
        "Рок",
        "Инструментальная",
        "Джаз",
        "Фолк",
        "R&amp;B",
    ] {
        assert!(body.contains(text), "missing music hub text {text}");
    }
    assert!(
        !body.contains("flora-music__title"),
        "the source hub has no visible title heading"
    );
    let mut cursor = 0;
    for genre in [
        "pop",
        "hiphop",
        "electronics",
        "rock",
        "instrumental",
        "jazz",
        "folk",
        "rnb",
    ] {
        let needle = format!("href=\"/music/genre/{genre}\"");
        let offset = body[cursor..]
            .find(&needle)
            .unwrap_or_else(|| panic!("missing music hub genre {genre}"));
        cursor += offset + needle.len();
    }
    assert_eq!(
        body.matches("flora-trellis-web-music-genre\"").count(),
        8,
        "one card per catalog genre"
    );
    assert_eq!(
        body.matches("flora-music__tab--active").count(),
        1,
        "only «Рекомендации» is active"
    );
    assert!(body.contains(
        "flora-music__tab--active\"><span class=\"flora-music__tab-label\">Рекомендации</span>"
    ));
    assert!(body.contains("href=\"/music/genre/rock\""));
    assert!(
        !body.contains("<a class=\"flora-music__tab"),
        "tabs are inert spans"
    );
    assert!(html.contains("name=\"robots\" content=\"noindex,nofollow\""));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert!(!html.contains("data-flora-payload="));
    assert!(!html.contains("data-flora-view="));
    assert_only_pinned_live_script(&html);
    assert!(!html.contains(" style=\""));
    assert!(!html.contains('\u{2014}'));
}

#[tokio::test]
async fn an_unavailable_music_hub_upstream_renders_the_retry_page() {
    let router = music_router(Arc::new(HubMusic(HubVerdict::Unavailable)));
    let response = request_on(&router, "/music", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    let html = body_text(response).await;
    assert!(html.contains("Музыка недоступна"));
    assert!(!html.contains("flora-trellis-web-music\""));
}

#[tokio::test]
async fn a_music_hub_transport_error_renders_the_retry_page() {
    let router = music_router(Arc::new(HubMusic(HubVerdict::TransportError)));
    let response = request_on(&router, "/music", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let html = body_text(response).await;
    assert!(html.contains("Музыка недоступна"));
}

#[tokio::test]
async fn a_missing_music_catalog_renders_the_retry_page() {
    let router = music_router(Arc::new(HubMusic(HubVerdict::NotFound)));
    let response = request_on(&router, "/music", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let html = body_text(response).await;
    assert!(html.contains("Музыка недоступна"));
}

#[tokio::test]
async fn a_rejected_music_hub_token_signs_the_session_out() {
    let router = music_router(Arc::new(HubMusic(HubVerdict::Unauthenticated)));
    let response = request_on(&router, "/music", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn anonymous_music_hub_requests_are_sent_to_the_form() {
    let router = music_router(Arc::new(HubMusic(HubVerdict::Loaded)));
    let response = request_on(&router, "/music", &[]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    assert_eq!(header_value(&response, header::VARY), "Cookie");
}

#[tokio::test]
async fn an_unconfigured_music_upstream_unmounts_the_hub() {
    let response = request_on(
        &state_with_session(),
        "/music",
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn the_music_rollback_flag_unmounts_only_the_hub() {
    let router = app_with(RouteFlags {
        music: false,
        ..RouteFlags::all()
    })
    .with_state(music_state(Arc::new(HubMusic(HubVerdict::Loaded))));
    let hub = request_on(&router, "/music", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(hub.status(), StatusCode::NOT_FOUND);
    let genre = request_on(&router, "/music/genre/rock", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(genre.status(), StatusCode::OK);
}

/// One artist-page read outcome for `/music/artist/{uuid}`.
#[derive(Clone, Copy)]
enum ArtistVerdict {
    Loaded,
    LoadedEmpty,
    NotFound,
    Unauthenticated,
    Unavailable,
    TransportError,
}

struct ArtistMusic {
    verdict: ArtistVerdict,
    seen: Mutex<Vec<(String, u32, u32)>>,
}

impl ArtistMusic {
    fn new(verdict: ArtistVerdict) -> Self {
        Self {
            verdict,
            seen: Mutex::new(Vec::new()),
        }
    }
}

impl MusicUpstream for ArtistMusic {
    fn catalog<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenreCatalogDto>, MusicUpstreamError>> {
        Box::pin(async { Ok(MusicOutcome::Unavailable) })
    }

    fn genre_page<'a>(
        &'a self,
        _access_token: &'a str,
        _genre_id: &'a str,
        _subgenre_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenrePageDto>, MusicUpstreamError>> {
        Box::pin(async { Ok(MusicOutcome::Unavailable) })
    }

    fn artist<'a>(
        &'a self,
        _access_token: &'a str,
        artist_uuid: &'a str,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicArtistDto>, MusicUpstreamError>> {
        self.seen
            .lock()
            .expect("seen")
            .push((artist_uuid.to_string(), 0, 0));
        match self.verdict {
            ArtistVerdict::Loaded => {
                let artist = music_artist();
                Box::pin(async move { Ok(MusicOutcome::Loaded(artist)) })
            }
            ArtistVerdict::LoadedEmpty => {
                let mut artist = music_artist();
                artist.tracks_count = 0;
                Box::pin(async move { Ok(MusicOutcome::Loaded(artist)) })
            }
            ArtistVerdict::NotFound => Box::pin(async { Ok(MusicOutcome::NotFound) }),
            ArtistVerdict::Unauthenticated => Box::pin(async { Ok(MusicOutcome::Unauthenticated) }),
            ArtistVerdict::Unavailable => Box::pin(async { Ok(MusicOutcome::Unavailable) }),
            ArtistVerdict::TransportError => Box::pin(async { Err(MusicUpstreamError::Client) }),
        }
    }

    fn artist_tracks<'a>(
        &'a self,
        _access_token: &'a str,
        artist_uuid: &'a str,
        page: u32,
        page_size: u32,
    ) -> BoxFuture<'a, Result<MusicOutcome<PagedMusicTracksDto>, MusicUpstreamError>> {
        self.seen
            .lock()
            .expect("seen")
            .push((artist_uuid.to_string(), page, page_size));
        match self.verdict {
            ArtistVerdict::Loaded => {
                let tracks = music_artist_tracks_page();
                Box::pin(async move { Ok(MusicOutcome::Loaded(tracks)) })
            }
            ArtistVerdict::LoadedEmpty => {
                let mut tracks = music_artist_tracks_page();
                tracks.tracks = Vec::new();
                tracks.total_count = 0;
                Box::pin(async move { Ok(MusicOutcome::Loaded(tracks)) })
            }
            ArtistVerdict::NotFound => Box::pin(async { Ok(MusicOutcome::NotFound) }),
            ArtistVerdict::Unauthenticated => Box::pin(async { Ok(MusicOutcome::Unauthenticated) }),
            ArtistVerdict::Unavailable => Box::pin(async { Ok(MusicOutcome::Unavailable) }),
            ArtistVerdict::TransportError => Box::pin(async { Err(MusicUpstreamError::Client) }),
        }
    }
}

fn music_artist() -> MusicArtistDto {
    MusicArtistDto {
        artist_uuid: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".to_string(),
        created_by_user_uuid: "11111111-1111-4111-8111-111111111111".to_string(),
        display_name: "Аврора".to_string(),
        has_cover_image: false,
        linked_user_uuid: Some("11111111-1111-4111-8111-111111111111".to_string()),
        tracks_count: 2,
    }
}

fn music_artist_tracks_page() -> PagedMusicTracksDto {
    PagedMusicTracksDto {
        page: std::num::NonZeroU32::new(1).expect("page"),
        page_size: 30,
        total_count: 2,
        tracks: vec![
            music_track(
                "Ночной город",
                "Аврора",
                225_000,
                "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            ),
            music_track(
                "Первый свет",
                "Аврора",
                241_000,
                "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
            ),
        ],
    }
}

const MUSIC_ARTIST_UUID: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const MUSIC_ARTIST_LINKED_USER: &str = "11111111-1111-4111-8111-111111111111";

#[tokio::test]
async fn music_artist_carries_the_trellis_scope_and_the_artist_tracks() {
    let music = Arc::new(ArtistMusic::new(ArtistVerdict::Loaded));
    let router = music_router(music.clone());
    let response = request_on(
        &router,
        &format!("/music/artist/{MUSIC_ARTIST_UUID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ru");
    assert_eq!(
        *music.seen.lock().expect("seen"),
        vec![
            (MUSIC_ARTIST_UUID.to_string(), 0, 0),
            (MUSIC_ARTIST_UUID.to_string(), 1, 30),
        ],
        "the handler reads the artist and its first track page"
    );

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains("<title>Артист</title>"));
    assert!(html.contains("class=\"flora-page flora-trellis-web-music_artist\""));
    let body = document_body(&html);
    for class in [
        "flora-music-artist__kicker flora-trellis-web-music_artist-kicker",
        "flora-music-artist__title flora-trellis-web-music_artist-title",
        "flora-music-artist__meta flora-trellis-web-music_artist-meta",
        "flora-music-artist__actions flora-trellis-web-music_artist-actions",
        "flora-music-artist__divider flora-trellis-web-music_artist-divider",
        "flora-music-artist__tracks flora-trellis-web-music_artist-tracks",
        "flora-music-artist__track flora-trellis-web-music_artist-track",
    ] {
        assert!(body.contains(class), "missing music artist class {class}");
    }
    for text in [
        "Артист",
        "Аврора",
        "2 трека",
        "Слушать",
        "Ночной город",
        "3:45",
        "Первый свет",
        "4:01",
        "Профиль",
    ] {
        assert!(body.contains(text), "missing music artist text {text}");
    }
    assert_eq!(
        body.matches("flora-music-artist__track flora-trellis")
            .count(),
        2,
        "one row per artist track"
    );
    assert!(body.contains("myMusicTrackOwnBadgeWrap"));
    assert!(body.contains("aria-label=\"Удалить «Ночной город» с площадки\""));
    assert!(body.contains(&format!("href=\"/profile/{MUSIC_ARTIST_LINKED_USER}\"")));
    assert!(!body.contains("disabled"), "the listen button is enabled");
    assert!(html.contains("name=\"robots\" content=\"noindex,nofollow\""));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert!(!html.contains("data-flora-payload="));
    assert!(!html.contains("data-flora-view="));
    assert_only_pinned_live_script(&html);
    assert!(!html.contains(" style=\""));
    assert!(!html.contains('\u{2014}'));
}

#[tokio::test]
async fn an_empty_music_artist_renders_the_source_hint_and_disables_listening() {
    let router = music_router(Arc::new(ArtistMusic::new(ArtistVerdict::LoadedEmpty)));
    let response = request_on(
        &router,
        &format!("/music/artist/{MUSIC_ARTIST_UUID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    let body = document_body(&html);
    assert!(body.contains("У этого артиста пока нет треков."));
    assert!(body.contains("flora-music-artist__tracks flora-trellis-web-music_artist-tracks"));
    assert!(
        body.contains("disabled"),
        "the empty artist cannot be played"
    );
    assert!(!body.contains("flora-music-artist__track flora-trellis"));
    assert!(body.contains("0 треков"));
}

#[tokio::test]
async fn a_missing_music_artist_renders_the_shell_error_page() {
    let router = music_router(Arc::new(ArtistMusic::new(ArtistVerdict::NotFound)));
    let response = request_on(
        &router,
        &format!("/music/artist/{MUSIC_ARTIST_UUID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    let html = body_text(response).await;
    assert!(html.contains("Страница не найдена"));
    assert!(!html.contains("flora-trellis-web-music_artist\""));
}

#[tokio::test]
async fn an_unavailable_music_artist_upstream_renders_the_retry_page() {
    let router = music_router(Arc::new(ArtistMusic::new(ArtistVerdict::Unavailable)));
    let response = request_on(
        &router,
        &format!("/music/artist/{MUSIC_ARTIST_UUID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    let html = body_text(response).await;
    assert!(html.contains("Музыка недоступна"));
    assert!(!html.contains("flora-trellis-web-music_artist\""));
}

#[tokio::test]
async fn a_music_artist_transport_error_renders_the_retry_page() {
    let router = music_router(Arc::new(ArtistMusic::new(ArtistVerdict::TransportError)));
    let response = request_on(
        &router,
        &format!("/music/artist/{MUSIC_ARTIST_UUID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let html = body_text(response).await;
    assert!(html.contains("Музыка недоступна"));
}

#[tokio::test]
async fn anonymous_music_artist_requests_are_sent_to_the_form() {
    let router = music_router(Arc::new(ArtistMusic::new(ArtistVerdict::Loaded)));
    let response = request_on(&router, &format!("/music/artist/{MUSIC_ARTIST_UUID}"), &[]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    assert_eq!(header_value(&response, header::VARY), "Cookie");
}

#[tokio::test]
async fn a_rejected_music_artist_token_signs_the_session_out() {
    let router = music_router(Arc::new(ArtistMusic::new(ArtistVerdict::Unauthenticated)));
    let response = request_on(
        &router,
        &format!("/music/artist/{MUSIC_ARTIST_UUID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn an_unconfigured_music_upstream_unmounts_the_artist_page() {
    let response = request_on(
        &state_with_session(),
        &format!("/music/artist/{MUSIC_ARTIST_UUID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn the_music_artist_rollback_flag_unmounts_only_that_route() {
    let router = app_with(RouteFlags {
        music_artist: false,
        ..RouteFlags::all()
    })
    .with_state(music_state(Arc::new(HubMusic(HubVerdict::Loaded))));
    let artist = request_on(
        &router,
        &format!("/music/artist/{MUSIC_ARTIST_UUID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(artist.status(), StatusCode::NOT_FOUND);
    let genre = request_on(&router, "/music/genre/rock", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(genre.status(), StatusCode::OK);
}

/// One playlist-page read outcome for `/music/playlist/{id}`.
#[derive(Clone, Copy)]
enum PlaylistVerdict {
    Loaded,
    LoadedEmpty,
    NotFound,
    Unauthenticated,
    Unavailable,
    TransportError,
}

struct PlaylistMusic {
    verdict: PlaylistVerdict,
    seen: Mutex<Vec<String>>,
}

impl PlaylistMusic {
    fn new(verdict: PlaylistVerdict) -> Self {
        Self {
            verdict,
            seen: Mutex::new(Vec::new()),
        }
    }
}

impl MusicUpstream for PlaylistMusic {
    fn catalog<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenreCatalogDto>, MusicUpstreamError>> {
        Box::pin(async { Ok(MusicOutcome::Unavailable) })
    }

    fn genre_page<'a>(
        &'a self,
        _access_token: &'a str,
        _genre_id: &'a str,
        _subgenre_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicGenrePageDto>, MusicUpstreamError>> {
        Box::pin(async { Ok(MusicOutcome::Unavailable) })
    }

    fn playlist<'a>(
        &'a self,
        _access_token: &'a str,
        playlist_id: &'a str,
    ) -> BoxFuture<'a, Result<MusicOutcome<MusicPlaylistDetailDto>, MusicUpstreamError>> {
        self.seen
            .lock()
            .expect("seen")
            .push(playlist_id.to_string());
        match self.verdict {
            PlaylistVerdict::Loaded => {
                let playlist = music_playlist();
                Box::pin(async move { Ok(MusicOutcome::Loaded(playlist)) })
            }
            PlaylistVerdict::LoadedEmpty => {
                let mut playlist = music_playlist();
                playlist.track_count = 0;
                playlist.tracks = Vec::new();
                Box::pin(async move { Ok(MusicOutcome::Loaded(playlist)) })
            }
            PlaylistVerdict::NotFound => Box::pin(async { Ok(MusicOutcome::NotFound) }),
            PlaylistVerdict::Unauthenticated => {
                Box::pin(async { Ok(MusicOutcome::Unauthenticated) })
            }
            PlaylistVerdict::Unavailable => Box::pin(async { Ok(MusicOutcome::Unavailable) }),
            PlaylistVerdict::TransportError => Box::pin(async { Err(MusicUpstreamError::Client) }),
        }
    }
}

fn music_playlist() -> MusicPlaylistDetailDto {
    MusicPlaylistDetailDto {
        can_delete: true,
        cover_color_id: Some("aurora".to_string()),
        id: MUSIC_PLAYLIST_ID.to_string(),
        kind: "custom".to_string(),
        title: "Избранное".to_string(),
        track_count: 1,
        tracks: vec![music_track(
            "Ночной город",
            "Аврора",
            225_000,
            "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
        )],
        variant: "grid".to_string(),
    }
}

const MUSIC_PLAYLIST_ID: &str = "playlist-favorites";

#[tokio::test]
async fn music_playlist_carries_the_trellis_scope_and_the_tracks() {
    let music = Arc::new(PlaylistMusic::new(PlaylistVerdict::Loaded));
    let router = music_router(music.clone());
    let response = request_on(
        &router,
        &format!("/music/playlist/{MUSIC_PLAYLIST_ID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ru");
    assert_eq!(
        *music.seen.lock().expect("seen"),
        vec![MUSIC_PLAYLIST_ID.to_string()],
        "the handler reads the playlist by its URL id"
    );

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains("<title>Плейлист</title>"));
    assert!(html.contains("class=\"flora-page flora-trellis-web-music_playlist\""));
    let body = document_body(&html);
    for class in [
        "flora-music-playlist__cover flora-trellis-web-music_playlist-cover",
        "flora-music-playlist__kicker flora-trellis-web-music_playlist-kicker",
        "flora-music-playlist__title flora-trellis-web-music_playlist-title",
        "flora-music-playlist__meta flora-trellis-web-music_playlist-meta",
        "flora-music-playlist__actions flora-trellis-web-music_playlist-actions",
        "flora-music-playlist__divider flora-trellis-web-music_playlist-divider",
        "flora-music-playlist__tracks flora-trellis-web-music_playlist-tracks",
        "flora-music-playlist__track flora-trellis-web-music_playlist-track",
    ] {
        assert!(body.contains(class), "missing music playlist class {class}");
    }
    for text in [
        "Плейлист",
        "Избранное",
        "1 трек",
        "Слушать",
        "Ночной город",
        "Аврора",
        "3:45",
    ] {
        assert!(body.contains(text), "missing music playlist text {text}");
    }
    assert_eq!(
        body.matches("flora-music-playlist__track flora-trellis")
            .count(),
        1,
        "one row per playlist track"
    );
    assert!(body.contains("myMusicTrackOwnBadgeWrap"));
    assert!(body.contains("aria-label=\"Удалить «Ночной город» с площадки\""));
    assert!(!body.contains("disabled"), "the listen button is enabled");
    assert!(html.contains("name=\"robots\" content=\"noindex,nofollow\""));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert!(!html.contains("data-flora-payload="));
    assert!(!html.contains("data-flora-view="));
    assert_only_pinned_live_script(&html);
    assert!(!html.contains(" style=\""));
    assert!(!html.contains('\u{2014}'));
}

#[tokio::test]
async fn an_empty_music_playlist_renders_the_source_hint_and_disables_listening() {
    let router = music_router(Arc::new(PlaylistMusic::new(PlaylistVerdict::LoadedEmpty)));
    let response = request_on(
        &router,
        &format!("/music/playlist/{MUSIC_PLAYLIST_ID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    let body = document_body(&html);
    assert!(body.contains("В этом плейлисте пока нет треков."));
    assert!(body.contains("flora-music-playlist__tracks flora-trellis-web-music_playlist-tracks"));
    assert!(
        body.contains("disabled"),
        "the empty playlist cannot be played"
    );
    assert!(!body.contains("flora-music-playlist__track flora-trellis"));
    assert!(body.contains("0 треков"));
}

#[tokio::test]
async fn a_missing_music_playlist_renders_the_shell_error_page() {
    let router = music_router(Arc::new(PlaylistMusic::new(PlaylistVerdict::NotFound)));
    let response = request_on(
        &router,
        &format!("/music/playlist/{MUSIC_PLAYLIST_ID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    let html = body_text(response).await;
    assert!(html.contains("Страница не найдена"));
    assert!(!html.contains("flora-trellis-web-music_playlist\""));
}

#[tokio::test]
async fn an_unavailable_music_playlist_upstream_renders_the_retry_page() {
    let router = music_router(Arc::new(PlaylistMusic::new(PlaylistVerdict::Unavailable)));
    let response = request_on(
        &router,
        &format!("/music/playlist/{MUSIC_PLAYLIST_ID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    let html = body_text(response).await;
    assert!(html.contains("Музыка недоступна"));
    assert!(!html.contains("flora-trellis-web-music_playlist\""));
}

#[tokio::test]
async fn a_music_playlist_transport_error_renders_the_retry_page() {
    let router = music_router(Arc::new(PlaylistMusic::new(
        PlaylistVerdict::TransportError,
    )));
    let response = request_on(
        &router,
        &format!("/music/playlist/{MUSIC_PLAYLIST_ID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let html = body_text(response).await;
    assert!(html.contains("Музыка недоступна"));
}

#[tokio::test]
async fn anonymous_music_playlist_requests_are_sent_to_the_form() {
    let router = music_router(Arc::new(PlaylistMusic::new(PlaylistVerdict::Loaded)));
    let response = request_on(
        &router,
        &format!("/music/playlist/{MUSIC_PLAYLIST_ID}"),
        &[],
    )
    .await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    assert_eq!(header_value(&response, header::VARY), "Cookie");
}

#[tokio::test]
async fn a_rejected_music_playlist_token_signs_the_session_out() {
    let router = music_router(Arc::new(PlaylistMusic::new(
        PlaylistVerdict::Unauthenticated,
    )));
    let response = request_on(
        &router,
        &format!("/music/playlist/{MUSIC_PLAYLIST_ID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn an_unconfigured_music_upstream_unmounts_the_playlist_page() {
    let response = request_on(
        &state_with_session(),
        &format!("/music/playlist/{MUSIC_PLAYLIST_ID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn the_music_playlist_rollback_flag_unmounts_only_that_route() {
    let router = app_with(RouteFlags {
        music_playlist: false,
        ..RouteFlags::all()
    })
    .with_state(music_state(Arc::new(HubMusic(HubVerdict::Loaded))));
    let playlist = request_on(
        &router,
        &format!("/music/playlist/{MUSIC_PLAYLIST_ID}"),
        &[("cookie", MUSIC_SESSION)],
    )
    .await;
    assert_eq!(playlist.status(), StatusCode::NOT_FOUND);
    let genre = request_on(&router, "/music/genre/rock", &[("cookie", MUSIC_SESSION)]).await;
    assert_eq!(genre.status(), StatusCode::OK);
}

const MESSAGES_SESSION: &str = "__Host-flora_refresh=session-1";

#[tokio::test]
async fn messages_opens_the_framed_messaging_origin_and_pins_the_script() {
    let response = request_on(
        &state_with_session(),
        "/messages",
        &[("cookie", MESSAGES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    let csp = header_value(&response, header::CONTENT_SECURITY_POLICY).to_string();
    assert!(csp.contains("frame-src https://messaging.flora-s.net blob:"));
    assert!(!csp.contains("frame-src 'none'"));
    assert!(csp.contains("frame-ancestors 'none'"));
    assert!(!csp.contains("unsafe-inline"));
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "en");
    assert_eq!(
        header_value(
            &response,
            header::HeaderName::from_static("cross-origin-opener-policy")
        ),
        "same-origin-allow-popups"
    );
    assert_eq!(
        header_value(
            &response,
            header::HeaderName::from_static("permissions-policy")
        ),
        "camera=(), microphone=(self \"https://messaging.flora-s.net\"), geolocation=(), payment=(), usb=()"
    );
    assert!(
        response.headers().get(header::SET_COOKIE).is_some(),
        "a missing CSRF cookie is minted for the opener"
    );

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"en\" dir=\"ltr\">"));
    assert!(html.contains("<title>Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}Messages</title>"));
    assert!(html.contains("id=\"flora-main\""));
    assert!(html.contains("class=\"flora-page flora-page--opener\""));
    assert!(html.contains("src=\"https://messaging.flora-s.net/messages\""));
    assert!(html.contains("id=\"flora-messaging-frame\""));
    assert!(html.contains("allow=\"microphone\""));
    assert!(html.contains("data-flora-messaging-origin=\"https://messaging.flora-s.net\""));
    assert!(html.contains("data-flora-ticket-path=\"/api/bridge/ticket\""));
    assert!(html.contains("data-flora-csrf-header=\"x-flora-csrf\""));
    assert!(html.contains("data-flora-csrf=\""));
    assert!(html.contains("data-flora-user=\"user-alice\""));
    assert!(html.contains("name=\"robots\" content=\"noindex,nofollow\""));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert!(html.contains(&format!(
        "<script src=\"{OPENER_SCRIPT_PATH}\" integrity=\"{}\" defer></script>",
        script_integrity()
    )));
    assert!(!html.contains("data-flora-payload"));
    assert!(!html.contains("flora_entry.js"));
    assert!(
        !document_body(&html).contains("flora-trellis-web-messages"),
        "the old read-only conversation list is gone"
    );
}

#[tokio::test]
async fn the_messages_opener_requires_the_bridge_configuration() {
    let mut policy = ShellPolicy::social();
    policy.messaging_origin = None;
    let without_origin = ShellState::new(
        policy,
        signed_in_sessions(),
        Arc::new(NoUpstream),
        test_ring(),
    )
    .with_replay(Arc::new(InMemoryReplayStore::new()));
    let response = request_on(
        &app().with_state(without_origin),
        "/messages",
        &[("cookie", MESSAGES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");

    let without_replay = ShellState::new(
        ShellPolicy::social(),
        signed_in_sessions(),
        Arc::new(NoUpstream),
        test_ring(),
    );
    let response = request_on(
        &app().with_state(without_replay),
        "/messages",
        &[("cookie", MESSAGES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn anonymous_messages_requests_are_sent_to_the_form() {
    let response = request_on(&state_with_session(), "/messages", &[]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    assert_eq!(header_value(&response, header::VARY), "Cookie");
}

#[tokio::test]
async fn the_messages_rollback_flag_unmounts_only_the_opener_route() {
    let router = app_with(RouteFlags {
        messages: false,
        ..RouteFlags::all()
    })
    .with_state(state());
    let messages = request_on(&router, "/messages", &[("cookie", MESSAGES_SESSION)]).await;
    assert_eq!(messages.status(), StatusCode::NOT_FOUND);
    let feed = request_on(&router, "/feed", &[("cookie", MESSAGES_SESSION)]).await;
    assert_eq!(feed.status(), StatusCode::OK);
}
