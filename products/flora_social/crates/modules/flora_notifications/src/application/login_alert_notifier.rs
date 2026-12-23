//! Login alert notifier: bridges Auth's `LoginAlert` port onto the inbox
//! dispatcher as a `developer` notification of type `login_alert`.
//!
//! The payload is what the "От разработчика" tab uses to render the
//! "Подробнее" modal (device name and id for trust/block actions).

use std::sync::Arc;

use flora_auth_contracts::{BoxFuture, LoginAlert, LoginAlertNotifier};
use flora_notifications_contracts::{CreateUserNotificationCommand, UserNotificationDispatcher};
use serde_json::json;

const MAX_DEVICE_NAME_CHARS: usize = 120;

pub struct InboxLoginAlertNotifier {
    dispatcher: Arc<dyn UserNotificationDispatcher>,
}

impl InboxLoginAlertNotifier {
    pub fn new(dispatcher: Arc<dyn UserNotificationDispatcher>) -> Self {
        Self { dispatcher }
    }
}

fn normalized_device_name(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(MAX_DEVICE_NAME_CHARS)
        .collect();
    if cleaned.is_empty() {
        "Неизвестное устройство".to_string()
    } else {
        cleaned
    }
}

impl LoginAlertNotifier for InboxLoginAlertNotifier {
    fn notify_login(&self, alert: LoginAlert) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            if alert.user_uuid.is_nil() || alert.device_uuid.is_nil() {
                return Ok(());
            }
            let device_name = normalized_device_name(&alert.device_name);
            let text = format!("Выполнен вход с устройства \"{device_name}\"");
            let payload = json!({
                "kind": "login_alert",
                "deviceUuid": alert.device_uuid.to_string(),
                "deviceName": device_name,
                "platform": alert.platform,
                "sessionId": alert.session_id.to_string(),
            });
            self.dispatcher
                .dispatch(CreateUserNotificationCommand {
                    recipient_user_uuid: alert.user_uuid,
                    actor_user_uuid: None,
                    notification_type: "login_alert".into(),
                    category: "developer".into(),
                    text,
                    post_uuid: None,
                    comment_uuid: None,
                    payload: Some(payload),
                })
                .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::normalized_device_name;

    #[test]
    fn device_name_is_trimmed_bounded_and_falls_back() {
        assert_eq!(
            normalized_device_name("  Samsung Galaxy S25  "),
            "Samsung Galaxy S25"
        );
        assert_eq!(normalized_device_name("   "), "Неизвестное устройство");
        assert_eq!(normalized_device_name("Big\nDevice\u{0007}"), "BigDevice");
        assert_eq!(
            normalized_device_name(&"x".repeat(300)).chars().count(),
            120
        );
    }
}
