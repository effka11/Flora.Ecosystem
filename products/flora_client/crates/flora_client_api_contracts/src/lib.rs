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
//!   (`FeedPageDto`/`FeedPostDto`/`PostVideoDto`/`FollowedReposterDto`); owner `flora-content`
//!   (`FeedSerializer`), generated from `artifacts/contracts/feed/feed.schema.json`. The
//!   TypeScript consumer is `apps/web/lib/social_api.ts`.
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
    include!("generated/epoch_check.rs");
    include!("generated/feed.rs");
}

pub use generated::{
    FeedPageDto, FeedPostDto, FollowedReposterDto, FscpEpochCheckRequest, FscpEpochCheckResponse,
    PostVideoDto, PostVideoStatus,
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
