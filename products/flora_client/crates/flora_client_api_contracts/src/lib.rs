//! `flora-client-api-contracts` — client-facing REST/SSE DTO contracts of the functional product
//! Flora.Client.
//!
//! Owner: `Flora.Client`. Placement and DTO ownership: `next_architecture.md` §5; crate rules:
//! `architecture.md` §2.3. This is the contracts layer — types and constants only, no business
//! logic, no I/O, no dependency on other workspace crates.
//!
//! Generated today (`P2-S1c`, `P2-S2`):
//!
//! - [`generated::epoch_check`] — generated copy of `FscpEpochCheckRequest`/`FscpEpochCheckResponse`;
//!   owner `flora-messaging-contracts`, generated from
//!   `artifacts/contracts/messaging/epoch_check.schema.json` with
//!   `cargo run -p flora-contracts-schema -- generate` and checked in;
//! - [`generated::feed`] — generated copy of the `/feed` wire DTOs
//!   (`FeedPageDto`/`FeedPostDto`/`PostVideoDto`/`FollowedReposterDto`) and the
//!   create-post command (`CreatePostRequest`/`CreatePostResponse`); owner
//!   `flora-content` (`FeedSerializer`/`PostService`), generated from
//!   `artifacts/contracts/feed/feed.schema.json`. The TypeScript consumer is
//!   `apps/web/lib/social_api.ts`;
//! - [`generated::auth`] — generated copy of the auth wire DTOs
//!   (`LoginRequest`/`LoginResponse`/`TwoFactorChallengeResponse`/…); owner
//!   `flora-auth-contracts`, generated from `artifacts/contracts/auth/auth.schema.json`.
//!   The Rust shell consumes `/api/auth/*` and cannot import the module-contract crate, so this
//!   generated copy is its client surface (P6-1).
//! - [`generated::bridge`] — generated copy of the origin-bridge exchange
//!   (`BridgeExchangeRequest`/`BridgeToken`) from `artifacts/contracts/shell/shell.schema.json`.
//!   The messaging-origin wasm entry consumes it (P6-2); the shell schema stays the source of
//!   truth.
//! - [`generated::messaging_chat`] — generated copy of the 1:1 chat data plane
//!   (`ConversationsPageDto`/`MessagesPageDto`/`PostConversationMessageRequest`/…) from
//!   `artifacts/contracts/messaging/chat.schema.json`. Owner `flora-messaging-contracts`; the
//!   messaging-origin wasm entry consumes it through the shell bridge (P6-2f).
//! - [`generated::notifications`] — generated copy of the notification inbox
//!   (`NotificationItemDto`/`NotificationsPageDto`/`NotificationsUnreadDto`) from
//!   `artifacts/contracts/notifications/notifications.schema.json`. Owner
//!   `flora-notifications-contracts`; the Rust shell consumes it (P6-2m).
//! - [`generated::communities`] — generated copy of the communities recommendation page
//!   (`RecommendedCommunitiesDto`/`CommunityCardDto`) from
//!   `artifacts/contracts/communities/communities.schema.json`. Owner `flora-content`
//!   (`CommunityRecommendationService`); the shell and the mobile UI read
//!   `/api/auth/communities/recommended` (165a).
//! - [`generated::music`] — generated copy of the music catalog and genre page
//!   (`MusicGenreCatalogDto`/`MusicGenrePageDto`/…) from
//!   `artifacts/contracts/music/music.schema.json`. Owner `flora-music` (`GenreService`);
//!   the shell reads `GET /api/music/genres` and `GET /api/music/genres/{genreId}` (170a).
//!
//! Deliberately absent in this scaffold (`documents/plan/w0b_scaffold_plan.md` §3, item P1-2):
//!
//! - the remaining generated REST/SSE DTOs and their consumed codegen — later client items;
//! - `ClientCacheSnapshot` — P1-6, schema SoT in `artifacts/contracts/shell`;
//! - bridge command/event DTOs — separate crate `flora-client-bridge-contracts`, P7-1a.
//!
//! Generated types arrive with provenance `generated` and are never hand-mirrored
//! (`next_architecture.md` §5), so nothing here anticipates their shape.

/// Generated contract copy; never edit — regenerate and commit instead.
pub mod generated {
    include!("generated/auth.rs");
    include!("generated/epoch_check.rs");
    include!("generated/feed.rs");
    include!("generated/communities.rs");

    /// Origin-bridge exchange DTOs; a nested module keeps its generated
    /// `error::ConversionError` from colliding with the feed copy.
    pub mod bridge {
        include!("generated/bridge.rs");
    }

    /// Chat data-plane DTOs; nested for the same generated-helper isolation.
    pub mod messaging_chat {
        include!("generated/messaging_chat.rs");
    }

    /// Notification inbox DTOs; nested for the same generated-helper isolation.
    pub mod notifications {
        include!("generated/notifications.rs");
    }

    /// Music catalog/genre-page DTOs; nested for the same generated-helper isolation.
    pub mod music {
        include!("generated/music.rs");
    }
}

pub use generated::bridge::{
    BridgeExchangeRequest, BridgeExchangeRequestTicket, BridgeToken, BridgeTokenAud,
    BridgeTokenToken,
};
pub use generated::messaging_chat::{
    ConversationListItemDto, ConversationsPageDto, MessageItemDto, MessagesPageDto,
    PostConversationMessageRequest, SendMessageResultDto, ServerFrankReceiptDto,
    UploadImageAssetResultDto, UploadVideoAssetResultDto, UploadVoiceAssetResultDto,
};
pub use generated::notifications::{
    NotificationItemDto, NotificationsPageDto, NotificationsUnreadDto,
};
pub use generated::{
    CommunityCardDto, CreatePostRequest, CreatePostResponse, DisableTwoFactorRequest, FeedPageDto,
    FeedPostDto, FollowedReposterDto, FscpEpochCheckRequest, FscpEpochCheckResponse, LoginRequest,
    LoginResponse, MeResponse, PostVideoDto, PostVideoStatus, RecommendedCommunitiesDto,
    RefreshRequest, TwoFactorChallengeResponse, TwoFactorCodeRequest, TwoFactorPasswordRequest,
    TwoFactorSetupResponse,
};

/// Schema-version marker of the client API contract surface.
///
/// Scaffold value: `1`. It versions the contract surface this crate owns once the rest of the
/// generated REST/SSE DTOs land (P2-S2); until then it marks the scaffold and the epoch-check copy.
pub const CONTRACT_SCHEMA_VERSION: u32 = 1;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn contract_schema_version_is_pinned() {
        assert_eq!(CONTRACT_SCHEMA_VERSION, 1);
    }

    #[test]
    fn epoch_check_round_trips_with_camel_case_fields() {
        let value = json!({ "lastEpoch": 7, "lastSequence": 42 });
        let request: FscpEpochCheckRequest =
            serde_json::from_value(value.clone()).expect("generated request parses");

        assert_eq!(request.last_epoch, 7);
        assert_eq!(request.last_sequence, 42);
        assert_eq!(
            serde_json::to_value(&request).expect("request serializes"),
            value
        );

        let response: FscpEpochCheckResponse = serde_json::from_value(json!({
            "currentEpoch": 8,
            "currentSequence": 3,
            "reUnlockRequired": true,
        }))
        .expect("generated response parses");
        assert!(response.re_unlock_required);
        assert_eq!(response.current_epoch, 8);
        assert_eq!(response.current_sequence, 3);
    }

    #[test]
    fn epoch_check_rejects_unknown_fields_and_negative_counters() {
        assert!(
            serde_json::from_value::<FscpEpochCheckRequest>(json!({
                "lastEpoch": 7,
                "lastSequence": 42,
                "deviceId": "01900000-0000-7000-8000-0000000000c3",
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<FscpEpochCheckRequest>(json!({
                "lastEpoch": -1,
                "lastSequence": 42,
            }))
            .is_err()
        );
    }

    fn feed_fixture(name: &str) -> String {
        let path = format!(
            "{}/../../../../artifacts/contracts/feed/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn auth_fixture(name: &str) -> String {
        let path = format!(
            "{}/../../../../artifacts/contracts/auth/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn shell_fixture(name: &str) -> String {
        let path = format!(
            "{}/../../../../artifacts/contracts/shell/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn notifications_fixture(name: &str) -> String {
        let path = format!(
            "{}/../../../../artifacts/contracts/notifications/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn communities_fixture(name: &str) -> String {
        let path = format!(
            "{}/../../../../artifacts/contracts/communities/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    #[test]
    fn communities_recommendation_fixtures_round_trip_through_the_generated_copy() {
        for name in ["recommended.green.json", "recommended.empty.green.json"] {
            let expected: serde_json::Value =
                serde_json::from_str(&communities_fixture(name)).expect("fixture is JSON");
            let page: RecommendedCommunitiesDto = serde_json::from_value(expected.clone())
                .unwrap_or_else(|error| panic!("{name}: fixture rejected: {error}"));
            assert_eq!(
                serde_json::to_value(&page).expect("page serializes"),
                expected,
                "{name} does not round-trip"
            );
        }
    }

    #[test]
    fn communities_card_keeps_an_explicit_null_avatar_and_an_unsigned_counter() {
        let page: RecommendedCommunitiesDto =
            serde_json::from_str(&communities_fixture("recommended.green.json"))
                .expect("green page parses");

        assert_eq!(page.items.len(), 2);
        assert!(page.items[0].avatar_uuid.is_some());
        assert!(page.items[1].avatar_uuid.is_none());
        assert_eq!(page.items[0].member_count, 48);
        assert_eq!(page.items[1].member_count, 0);
        let serialized = serde_json::to_value(&page).expect("page serializes");
        assert_eq!(
            serialized["items"][1]["avatarUuid"],
            serde_json::Value::Null
        );

        let empty: RecommendedCommunitiesDto =
            serde_json::from_str(&communities_fixture("recommended.empty.green.json"))
                .expect("empty page parses");
        assert!(empty.items.is_empty());
    }

    #[test]
    fn communities_red_fixtures_are_rejected_by_the_generated_copy() {
        assert!(
            serde_json::from_str::<RecommendedCommunitiesDto>(&communities_fixture(
                "recommended.red.unknown_field.json",
            ))
            .is_err(),
            "the recommendation page is closed"
        );
        assert!(
            serde_json::from_str::<CommunityCardDto>(&communities_fixture(
                "community_card.red.missing_slug.json",
            ))
            .is_err(),
            "slug is required"
        );
        assert!(
            serde_json::from_str::<CommunityCardDto>(&communities_fixture(
                "community_card.red.negative_member_count.json",
            ))
            .is_err(),
            "memberCount is unsigned"
        );
    }

    #[test]
    fn notification_fixtures_round_trip_through_the_generated_copy() {
        for name in [
            "notifications_page.green.json",
            "notifications_page.empty.green.json",
        ] {
            let expected: serde_json::Value =
                serde_json::from_str(&notifications_fixture(name)).expect("fixture is JSON");
            let page: NotificationsPageDto = serde_json::from_value(expected.clone())
                .unwrap_or_else(|error| panic!("{name}: fixture rejected: {error}"));
            assert_eq!(
                serde_json::to_value(&page).expect("page serializes"),
                expected,
                "{name} does not round-trip"
            );
        }
    }

    #[test]
    fn notification_red_fixtures_are_rejected_by_the_generated_copy() {
        assert!(
            serde_json::from_str::<NotificationsPageDto>(&notifications_fixture(
                "notifications_page.red.unknown_field.json",
            ))
            .is_err(),
            "the notifications page is closed"
        );
        assert!(
            serde_json::from_str::<NotificationItemDto>(&notifications_fixture(
                "notification_item.red.missing_is_read.json",
            ))
            .is_err(),
            "isRead is required"
        );
        assert!(
            serde_json::from_str::<NotificationsUnreadDto>(&notifications_fixture(
                "notifications_unread.red.negative.json",
            ))
            .is_err(),
            "unreadCount is unsigned"
        );
    }

    #[test]
    fn bridge_fixtures_round_trip_through_the_generated_copy() {
        let request_value: serde_json::Value =
            serde_json::from_str(&shell_fixture("bridge_exchange_request.green.json"))
                .expect("request fixture is JSON");
        let request: BridgeExchangeRequest =
            serde_json::from_value(request_value.clone()).expect("exchange request parses");
        assert_eq!(request.ticket.as_str().len(), 32);
        assert_eq!(
            serde_json::to_value(&request).expect("request serializes"),
            request_value
        );

        let token_value: serde_json::Value =
            serde_json::from_str(&shell_fixture("bridge_token.green.json"))
                .expect("token fixture is JSON");
        let token: BridgeToken =
            serde_json::from_value(token_value.clone()).expect("bridge token parses");
        assert_eq!(token.aud.as_str(), "messaging");
        assert_eq!(token.token.as_str().len(), 64);
        assert_eq!(
            serde_json::to_value(&token).expect("token serializes"),
            token_value
        );
    }

    #[test]
    fn bridge_red_fixtures_are_rejected_by_the_generated_copy() {
        assert!(
            serde_json::from_str::<BridgeExchangeRequest>(&shell_fixture(
                "bridge_exchange_request.red.unknown_field.json",
            ))
            .is_err(),
            "the exchange request is closed"
        );
        assert!(
            serde_json::from_str::<BridgeToken>(&shell_fixture(
                "bridge_token.red.wrong_audience.json",
            ))
            .is_err(),
            "only aud=messaging is representable"
        );
    }

    fn auth_fixture_value(name: &str) -> serde_json::Value {
        serde_json::from_str(&auth_fixture(name)).expect("auth fixture is JSON")
    }

    #[test]
    fn auth_fixtures_round_trip_through_the_generated_copy() {
        let request_value = auth_fixture_value("login_request.green.json");
        let request: LoginRequest =
            serde_json::from_value(request_value.clone()).expect("login request parses");
        assert_eq!(request.email.as_deref(), Some("flora_user@example.com"));
        assert_eq!(
            serde_json::to_value(&request).expect("login request serializes"),
            request_value
        );

        let response_value = auth_fixture_value("login_response.green.json");
        let response: LoginResponse =
            serde_json::from_value(response_value.clone()).expect("login response parses");
        assert_eq!(response.token_type, "Bearer");
        assert!(!response.requires_profile_completion);
        assert_eq!(
            serde_json::to_value(&response).expect("login response serializes"),
            response_value
        );

        let challenge: TwoFactorChallengeResponse = serde_json::from_value(auth_fixture_value(
            "two_factor_challenge_response.green.json",
        ))
        .expect("challenge parses");
        assert!(challenge.requires_two_factor);
        assert_eq!(challenge.error.as_deref(), Some("invalid code"));
    }

    #[test]
    fn auth_red_fixtures_are_rejected_by_the_generated_copy() {
        assert!(
            serde_json::from_value::<LoginRequest>(auth_fixture_value(
                "login_request.red.unknown_field.json",
            ))
            .is_err(),
            "the login request is closed"
        );
        assert!(
            serde_json::from_value::<LoginRequest>(auth_fixture_value(
                "login_request.red.non_string_password.json",
            ))
            .is_err(),
            "password is a string"
        );
        assert!(
            serde_json::from_value::<LoginResponse>(auth_fixture_value(
                "login_response.red.missing_token_type.json",
            ))
            .is_err(),
            "tokenType is required"
        );
        assert!(
            serde_json::from_value::<TwoFactorChallengeResponse>(auth_fixture_value(
                "two_factor_challenge_response.red.non_boolean_requires.json",
            ))
            .is_err(),
            "requiresTwoFactor is a boolean"
        );
    }

    fn feed_fixture_value(name: &str) -> serde_json::Value {
        serde_json::from_str(&feed_fixture(name)).expect("feed fixture is JSON")
    }

    #[test]
    fn feed_page_fixtures_round_trip_through_the_generated_copy() {
        for name in ["feed_page.green.json", "feed_page.last_page.green.json"] {
            let expected = feed_fixture_value(name);
            let page: FeedPageDto = serde_json::from_value(expected.clone())
                .unwrap_or_else(|error| panic!("{name}: fixture rejected: {error}"));
            let actual = serde_json::to_value(&page).expect("feed page serializes");
            assert_eq!(actual, expected, "{name} does not round-trip");
        }
    }

    #[test]
    fn feed_page_keeps_an_explicit_null_cursor_and_repost_list() {
        let last: FeedPageDto =
            serde_json::from_value(feed_fixture_value("feed_page.last_page.green.json"))
                .expect("last page parses");
        assert!(last.next_cursor.is_none());
        assert!(last.items.is_empty());

        let page: FeedPageDto = serde_json::from_value(feed_fixture_value("feed_page.green.json"))
            .expect("green page parses");
        let serialized = serde_json::to_value(&page).expect("page serializes");
        assert_eq!(
            serialized["nextCursor"],
            json!("cursor:2026-11-17T08:30:00Z")
        );
        assert_eq!(serialized["items"][1]["video"], serde_json::Value::Null);
        assert_eq!(
            serialized["items"][1]["followedReposts"],
            serde_json::Value::Null
        );
        assert_eq!(serialized["items"][0]["video"]["status"], json!("ready"));
        assert_eq!(page.items[0].comments_count, 3);
        assert_eq!(page.items[0].video.as_ref().expect("video").width, 1920);
        assert_eq!(
            page.items[0]
                .followed_reposts
                .as_ref()
                .expect("followed reposts")
                .len(),
            1
        );
    }

    #[test]
    fn feed_red_fixtures_are_rejected_by_the_generated_copy() {
        assert!(
            serde_json::from_value::<FeedPageDto>(feed_fixture_value(
                "feed_page.red.unknown_field.json",
            ))
            .is_err(),
            "the feed page is closed"
        );
        assert!(
            serde_json::from_value::<FeedPostDto>(feed_fixture_value(
                "feed_post.red.missing_has_commented.json",
            ))
            .is_err(),
            "hasCommented is required"
        );
        assert!(
            serde_json::from_value::<FeedPostDto>(feed_fixture_value(
                "feed_post.red.negative_likes_count.json",
            ))
            .is_err(),
            "counters are unsigned"
        );
        assert!(
            serde_json::from_value::<PostVideoDto>(feed_fixture_value(
                "post_video.red.unknown_status.json",
            ))
            .is_err(),
            "status is a closed enum"
        );
        assert!(
            serde_json::from_value::<FollowedReposterDto>(feed_fixture_value(
                "followed_reposter.red.missing_user_uuid.json",
            ))
            .is_err(),
            "userUuid is required"
        );
    }
}
