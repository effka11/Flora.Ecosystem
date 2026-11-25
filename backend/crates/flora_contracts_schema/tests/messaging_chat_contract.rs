//! Chat data-plane contract coverage: green/red fixtures against the checked-in generated copy in
//! `flora-client-api-contracts` (`P6-2f`; the wire SoT is
//! `flora-messaging-contracts` and `artifacts/contracts/messaging/chat.schema.json`).
//!
//! The generated module is included by path from the client crate, so a stale or hand-edited copy
//! cannot pass.

use flora_contracts_schema::generated::messaging_chat::{
    ConversationListItemDto, ConversationsPageDto, MessageItemDto, MessagesPageDto,
    PostConversationMessageRequest, SendMessageResultDto, UploadImageAssetResultDto,
    UploadVideoAssetResultDto, UploadVoiceAssetResultDto,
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
fn messaging_chat_green_fixtures_round_trip() {
    round_trip::<ConversationsPageDto>(schema::MESSAGING_CONVERSATIONS_PAGE_GREEN);
    round_trip::<MessagesPageDto>(schema::MESSAGING_MESSAGES_PAGE_GREEN);
    round_trip::<PostConversationMessageRequest>(schema::MESSAGING_SEND_REQUEST_GREEN);
    round_trip::<SendMessageResultDto>(schema::MESSAGING_SEND_RESPONSE_GREEN);
    round_trip::<UploadVoiceAssetResultDto>(schema::MESSAGING_VOICE_UPLOAD_GREEN);
    round_trip::<UploadImageAssetResultDto>(schema::MESSAGING_IMAGE_UPLOAD_GREEN);
    round_trip::<UploadVideoAssetResultDto>(schema::MESSAGING_VIDEO_UPLOAD_GREEN);
}

#[test]
fn messaging_chat_red_fixtures_are_rejected_by_the_generated_copy() {
    assert!(
        serde_json::from_value::<ConversationsPageDto>(
            schema::read_json(schema::MESSAGING_CONVERSATIONS_PAGE_UNKNOWN_FIELD)
                .expect("fixture is JSON")
        )
        .is_err(),
        "the conversations page is closed"
    );
    assert!(
        serde_json::from_value::<ConversationListItemDto>(
            schema::read_json(schema::MESSAGING_CONVERSATIONS_PAGE_NEGATIVE_UNREAD)
                .expect("fixture is JSON")
        )
        .is_err(),
        "unreadCount is unsigned"
    );
    assert!(
        serde_json::from_value::<MessageItemDto>(
            schema::read_json(schema::MESSAGING_MESSAGES_PAGE_MISSING_IS_FROM_ME)
                .expect("fixture is JSON")
        )
        .is_err(),
        "isFromMe is required"
    );
    assert!(
        serde_json::from_value::<MessageItemDto>(
            schema::read_json(schema::MESSAGING_MESSAGES_PAGE_UNKNOWN_FIELD)
                .expect("fixture is JSON")
        )
        .is_err(),
        "the message is closed"
    );
    assert!(
        serde_json::from_value::<PostConversationMessageRequest>(
            schema::read_json(schema::MESSAGING_SEND_REQUEST_UNKNOWN_FIELD)
                .expect("fixture is JSON")
        )
        .is_err(),
        "pushPreview is not part of the client request"
    );
    assert!(
        serde_json::from_value::<UploadVoiceAssetResultDto>(
            schema::read_json(schema::MESSAGING_VOICE_UPLOAD_UNKNOWN_FIELD)
                .expect("fixture is JSON")
        )
        .is_err(),
        "the upload response is closed"
    );
    assert!(
        serde_json::from_value::<UploadImageAssetResultDto>(
            schema::read_json(schema::MESSAGING_IMAGE_UPLOAD_UNKNOWN_FIELD)
                .expect("fixture is JSON")
        )
        .is_err(),
        "the image upload response is closed"
    );
    assert!(
        serde_json::from_value::<UploadVideoAssetResultDto>(
            schema::read_json(schema::MESSAGING_VIDEO_UPLOAD_UNKNOWN_FIELD)
                .expect("fixture is JSON")
        )
        .is_err(),
        "the video upload response is closed"
    );
}
