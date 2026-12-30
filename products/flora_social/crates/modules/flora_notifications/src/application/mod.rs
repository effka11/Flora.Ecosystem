//! Application: inbox, push tokens, message→SSE+FCM notifier (срез ServeNative).

mod dispatcher;
mod inbox;
mod login_alert_notifier;
mod message_notifier;
mod notifications_search;
mod platform;
mod presence_publisher;
#[cfg(feature = "fcs2")]
mod preview_v2;
mod push_tokens;
mod read_notifier;
mod realtime_publisher;
mod social;
mod time;
mod typing_notifier;

pub use dispatcher::InboxNotificationDispatcher;
pub use inbox::InboxService;
pub use login_alert_notifier::InboxLoginAlertNotifier;
pub use message_notifier::MessagePushNotifier;
pub use notifications_search::NotificationSearchIndex;
pub use platform::client_platform_from_header;
pub use presence_publisher::HubPresencePublisher;
#[cfg(feature = "fcs2")]
pub use preview_v2::{
    PreviewStoreFuture, PreviewV2Outcome, PreviewV2Reject, PreviewV2Row, PreviewV2Service,
    PreviewV2Store, PreviewV2Write, submit_result,
};
pub use push_tokens::{PushTokenService, SecurePreviewRegistration};
pub use read_notifier::HubReadNotifier;
pub use realtime_publisher::UserRealtimePublisher;
pub use typing_notifier::HubTypingNotifier;
