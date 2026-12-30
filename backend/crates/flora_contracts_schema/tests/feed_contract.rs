//! Feed contract coverage: green/red fixtures against the checked-in generated copy in
//! `flora-client-api-contracts` (`P2-S2`; the wire SoT is
//! `flora-content::application::serialize::FeedSerializer`).
//!
//! The generated module is included by path from the client crate, so a stale or hand-edited copy
//! cannot pass.

use flora_contracts_schema::generated::feed::{
    CreatePostRequest, CreatePostResponse, FeedPageDto, FeedPostDto, FollowedReposterDto,
    PostVideoDto,
};
use flora_contracts_schema::schema;

fn round_trip<T>(fixture: &str)
where
    T: serde::de::DeserializeOwned + serde::Serialize,
{
    let expected = schema::read_json(fixture).expect("fixture is JSON");
    let typed: T = serde_json::from_value(expected.clone())
        .unwrap_or_else(|error| panic!("{fixture}: fixture rejected: {error}"));
    let actual = serde_json::to_value(&typed).expect("fixture serializes");
    assert_eq!(actual, expected, "{fixture} does not round-trip");
}

#[test]
fn feed_green_fixtures_round_trip() {
    round_trip::<FeedPageDto>(schema::FEED_PAGE_GREEN);
    round_trip::<FeedPageDto>(schema::FEED_PAGE_LAST_GREEN);
    round_trip::<CreatePostRequest>(schema::FEED_CREATE_POST_REQUEST_GREEN);
    round_trip::<CreatePostResponse>(schema::FEED_CREATE_POST_RESPONSE_GREEN);
}

#[test]
fn feed_red_fixtures_are_rejected_by_the_generated_copy() {
    assert!(
        serde_json::from_value::<FeedPageDto>(
            schema::read_json(schema::FEED_PAGE_UNKNOWN_FIELD).expect("fixture is JSON")
        )
        .is_err(),
        "the feed page is closed"
    );
    assert!(
        serde_json::from_value::<FeedPostDto>(
            schema::read_json(schema::FEED_POST_MISSING_HAS_COMMENTED).expect("fixture is JSON")
        )
        .is_err(),
        "hasCommented is required"
    );
    assert!(
        serde_json::from_value::<FeedPostDto>(
            schema::read_json(schema::FEED_POST_NEGATIVE_LIKES).expect("fixture is JSON")
        )
        .is_err(),
        "counters are unsigned"
    );
    assert!(
        serde_json::from_value::<PostVideoDto>(
            schema::read_json(schema::POST_VIDEO_UNKNOWN_STATUS).expect("fixture is JSON")
        )
        .is_err(),
        "status is a closed enum"
    );
    assert!(
        serde_json::from_value::<FollowedReposterDto>(
            schema::read_json(schema::FOLLOWED_REPOSTER_MISSING_USER).expect("fixture is JSON")
        )
        .is_err(),
        "userUuid is required"
    );
    assert!(
        serde_json::from_value::<CreatePostRequest>(
            schema::read_json(schema::FEED_CREATE_POST_REQUEST_UNKNOWN_FIELD)
                .expect("fixture is JSON")
        )
        .is_err(),
        "the create-post request is closed"
    );
    assert!(
        serde_json::from_value::<CreatePostRequest>(
            schema::read_json(schema::FEED_CREATE_POST_REQUEST_NON_STRING)
                .expect("fixture is JSON")
        )
        .is_err(),
        "content is a nullable string"
    );
    assert!(
        serde_json::from_value::<CreatePostResponse>(
            schema::read_json(schema::FEED_CREATE_POST_RESPONSE_MISSING_UUID)
                .expect("fixture is JSON")
        )
        .is_err(),
        "postUuid is required"
    );
    assert!(
        serde_json::from_value::<CreatePostResponse>(
            schema::read_json(schema::FEED_CREATE_POST_RESPONSE_UNKNOWN_FIELD)
                .expect("fixture is JSON")
        )
        .is_err(),
        "the create-post response is closed"
    );
}
