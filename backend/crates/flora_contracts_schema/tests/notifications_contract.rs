//! Notification inbox contract coverage: green/red fixtures against the checked-in generated copy
//! in `flora-client-api-contracts` (`P6-2m`; the wire SoT is `flora-notifications-contracts` and
//! `artifacts/contracts/notifications/notifications.schema.json`).
//!
//! The upstream list endpoint returns a bare array, so the same generated item type is exercised
//! both inside the shell page DTO and as `Vec<NotificationItemDto>`.

use flora_contracts_schema::generated::notifications::{
    NotificationItemDto, NotificationsPageDto, NotificationsUnreadDto,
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
fn notification_green_fixtures_round_trip() {
    round_trip::<NotificationsPageDto>(schema::NOTIFICATIONS_PAGE_GREEN);
    round_trip::<NotificationsPageDto>(schema::NOTIFICATIONS_PAGE_EMPTY_GREEN);
}

#[test]
fn the_upstream_list_parses_as_a_bare_item_array() {
    let page = schema::read_json(schema::NOTIFICATIONS_PAGE_GREEN).expect("fixture");
    let items: Vec<NotificationItemDto> =
        serde_json::from_value(page["items"].clone()).expect("items parse");
    assert_eq!(items.len(), 3);
    assert_eq!(
        items[0].notification_uuid,
        "44444444-4444-4444-8444-444444444444"
    );
    assert_eq!(items[0].type_, "like");
    assert!(!items[0].is_read);
    assert!(items[0].post_uuid.is_some());
    assert!(items[0].comment_uuid.is_none());
    assert_eq!(
        items[1].comment_uuid.as_deref(),
        Some("66666666-6666-4666-8666-666666666666")
    );
    assert!(items[2].is_read);
    assert!(items[2].post_uuid.is_none());
}

#[test]
fn notification_red_fixtures_are_rejected_by_the_generated_copy() {
    assert!(
        serde_json::from_value::<NotificationsPageDto>(
            schema::read_json(schema::NOTIFICATIONS_PAGE_UNKNOWN_FIELD).expect("fixture")
        )
        .is_err(),
        "the notifications page is closed"
    );
    assert!(
        serde_json::from_value::<NotificationItemDto>(
            schema::read_json(schema::NOTIFICATION_ITEM_MISSING_IS_READ).expect("fixture")
        )
        .is_err(),
        "isRead is required"
    );
    assert!(
        serde_json::from_value::<NotificationItemDto>(
            schema::read_json(schema::NOTIFICATION_ITEM_UNKNOWN_FIELD).expect("fixture")
        )
        .is_err(),
        "the notification item is closed"
    );
    assert!(
        serde_json::from_value::<NotificationsUnreadDto>(
            schema::read_json(schema::NOTIFICATIONS_UNREAD_NEGATIVE).expect("fixture")
        )
        .is_err(),
        "unreadCount is unsigned"
    );
}
