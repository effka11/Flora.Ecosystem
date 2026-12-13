//! Communities recommendation contract coverage: green/red fixtures against the checked-in
//! generated copy in `flora-client-api-contracts` (165a; the wire SoT is
//! `flora-content::application::community_recommendation::CommunityRecommendationService`).
//!
//! The generated module is included by path from the client crate, so a stale or hand-edited copy
//! cannot pass.

use flora_contracts_schema::generated::communities::{CommunityCardDto, RecommendedCommunitiesDto};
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
fn communities_green_fixtures_round_trip() {
    round_trip::<RecommendedCommunitiesDto>(schema::COMMUNITIES_RECOMMENDED_GREEN);
    round_trip::<RecommendedCommunitiesDto>(schema::COMMUNITIES_RECOMMENDED_EMPTY_GREEN);
}

#[test]
fn communities_card_keeps_an_explicit_null_avatar_and_an_unsigned_counter() {
    let page: RecommendedCommunitiesDto = serde_json::from_value(
        schema::read_json(schema::COMMUNITIES_RECOMMENDED_GREEN).expect("fixture is JSON"),
    )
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

    let empty: RecommendedCommunitiesDto = serde_json::from_value(
        schema::read_json(schema::COMMUNITIES_RECOMMENDED_EMPTY_GREEN).expect("fixture is JSON"),
    )
    .expect("empty page parses");
    assert!(empty.items.is_empty());
}

#[test]
fn communities_red_fixtures_are_rejected_by_the_generated_copy() {
    assert!(
        serde_json::from_value::<RecommendedCommunitiesDto>(
            schema::read_json(schema::COMMUNITIES_RECOMMENDED_UNKNOWN_FIELD)
                .expect("fixture is JSON")
        )
        .is_err(),
        "the recommendation page is closed"
    );
    assert!(
        serde_json::from_value::<CommunityCardDto>(
            schema::read_json(schema::COMMUNITIES_CARD_MISSING_SLUG).expect("fixture is JSON")
        )
        .is_err(),
        "slug is required"
    );
    assert!(
        serde_json::from_value::<CommunityCardDto>(
            schema::read_json(schema::COMMUNITIES_CARD_NEGATIVE_MEMBER_COUNT)
                .expect("fixture is JSON")
        )
        .is_err(),
        "memberCount is unsigned"
    );
}
