//! Контракты модуля Notifications — DTO и trait-порты без бизнес-логики (architecture.md §2.2).
//!
//! Realtime SSE payloads — паритет `RealtimeContracts.cs`. Чужим модулям разрешена
//! зависимость только от этого crate (§2.3).

pub mod preview_v2;

use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

pub use preview_v2::{
    PREVIEW_V2_MAX_TTL_SECONDS, PREVIEW_V2_MAX_WIRE_BYTES, PREVIEW_V2_WIRE_PREFIX,
    PendingPreviewsV2Dto, PreviewAeadV2Dto, PreviewEnvelopeV2Dto, PreviewHybridPublicKeyV2Dto,
    PreviewHybridSignatureV2Dto, PreviewV2SubmitRequestDto, PreviewV2SubmitResultDto,
    StoredPreviewV2Dto,
};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// SSE `event: message` payload (C# `RealtimeMessageSignal`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeMessageSignal {
    pub conversation_uuid: Uuid,
    pub sender_user_uuid: Uuid,
    /// Wire: RFC3339 UTC (`…Z`) — тот же формат, что отдавал `chrono` (ADR-24).
    #[serde(with = "flora_shared::time_fmt::serde_rfc3339")]
    pub sent_at: OffsetDateTime,
    /// Optional client hint: `"dm"` | `"groupChat"`. Absent on older servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// Sideload APK update metadata carried on FCM/SSE for `app_update` (not stored in DB).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdatePayload {
    pub version: String,
    pub version_code: i64,
    pub apk_url: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<i64>,
}

/// SSE `event: notification` payload (C# `RealtimeNotificationSignal`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeNotificationSignal {
    pub notification_uuid: Uuid,
    #[serde(rename = "type")]
    pub notification_type: String,
    pub category: String,
    pub text: String,
    pub actor_user_uuid: Option<Uuid>,
    pub post_uuid: Option<Uuid>,
    pub comment_uuid: Option<Uuid>,
    /// Wire: RFC3339 UTC (`…Z`) — тот же формат, что отдавал `chrono` (ADR-24).
    #[serde(with = "flora_shared::time_fmt::serde_rfc3339")]
    pub created_at: OffsetDateTime,
    /// Present for `app_update` broadcasts when the admin supplied a manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<AppUpdatePayload>,
    /// Structured metadata for actionable notifications (e.g. `login_alert`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<serde_json::Value>,
}

/// Паритет `CreateUserNotificationCommand` (C# NotificationContracts).
#[derive(Debug, Clone)]
pub struct CreateUserNotificationCommand {
    pub recipient_user_uuid: Uuid,
    pub actor_user_uuid: Option<Uuid>,
    pub notification_type: String,
    pub category: String,
    pub text: String,
    pub post_uuid: Option<Uuid>,
    pub comment_uuid: Option<Uuid>,
    /// Structured metadata persisted alongside the inbox row and echoed on the wire.
    pub payload: Option<serde_json::Value>,
}

/// Kind of social activity that Notifications may apply or retract.
#[derive(Debug, Clone)]
pub enum SocialActivityKind {
    Like { post_uuid: Uuid },
    Repost { post_uuid: Uuid },
    Follow,
}

/// Cross-module command: apply or retract a social activity notification.
#[derive(Debug, Clone)]
pub struct SocialActivityCommand {
    pub recipient_user_uuid: Uuid,
    pub actor_user_uuid: Uuid,
    pub actor_label: String,
    pub kind: SocialActivityKind,
    /// When `true` on Like retract: actor still has other likes on the author (partial undo).
    /// Apply paths, follow, and repost retract always use `false`.
    pub partial: bool,
}

/// SSE `event: notification_removed` payload when a social notification group is deleted.
///
/// Intentional additive realtime surface (plan: social notifications reliability):
/// inbox REST DTO shape unchanged; clients must ignore unknown SSE events until upgraded.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeNotificationRemovedSignal {
    pub notification_uuid: Uuid,
    /// Nullable contract field — always serialize `null` (§4.3); never `skip_serializing_if`.
    #[serde(default)]
    pub group_key: Option<String>,
}

/// SSE `event: presence` — online/offline transition for a watched user.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimePresenceSignal {
    pub user_uuid: Uuid,
    pub is_online: bool,
    /// Wire: RFC3339 UTC (`…Z`) или `null` — тот же формат, что отдавал `chrono` (ADR-24).
    #[serde(with = "flora_shared::time_fmt::serde_rfc3339::option")]
    pub last_seen_at: Option<OffsetDateTime>,
}

/// SSE `event: typing` — DM compose activity (no FCM).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeTypingSignal {
    pub conversation_uuid: Uuid,
    pub user_uuid: Uuid,
    pub is_typing: bool,
}

/// SSE `event: read` — conversation marked read by peer (no FCM).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeReadSignal {
    pub conversation_uuid: Uuid,
    pub reader_user_uuid: Uuid,
}

/// SSE `event: connected` — first frame after subscribe.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeConnectedSignal {
    pub connection_id: Uuid,
}

/// Cross-module port: insert inbox row + SSE `event: notification` (+ FCM).
/// Implemented by Notifications; Content/Users must not touch `user_notifications`.
pub trait UserNotificationDispatcher: Send + Sync {
    fn dispatch(&self, command: CreateUserNotificationCommand)
    -> BoxFuture<'_, Result<(), String>>;

    fn apply_social(&self, command: SocialActivityCommand) -> BoxFuture<'_, Result<(), String>>;

    fn retract_social(&self, command: SocialActivityCommand) -> BoxFuture<'_, Result<(), String>>;
}

/// Publish presence SSE to a specific watcher SSE connection.
pub trait PresenceRealtimePublisher: Send + Sync {
    fn publish_to_connection(
        &self,
        recipient_user_uuid: Uuid,
        connection_id: Uuid,
        signal: &RealtimePresenceSignal,
    );
}

/// No-op when Notifications ServeNative is off.
pub struct NoopPresenceRealtimePublisher;

impl PresenceRealtimePublisher for NoopPresenceRealtimePublisher {
    fn publish_to_connection(
        &self,
        _recipient_user_uuid: Uuid,
        _connection_id: Uuid,
        _signal: &RealtimePresenceSignal,
    ) {
    }
}

/// Hooks for SSE connection lifecycle (wired in flora-social → PresenceService).
pub trait SseConnectionHooks: Send + Sync {
    fn on_subscribe(&self, user_uuid: Uuid, connection_id: Uuid);
    fn on_unsubscribe(&self, user_uuid: Uuid, connection_id: Uuid);
}

pub struct NoopSseConnectionHooks;

impl SseConnectionHooks for NoopSseConnectionHooks {
    fn on_subscribe(&self, _user_uuid: Uuid, _connection_id: Uuid) {}
    fn on_unsubscribe(&self, _user_uuid: Uuid, _connection_id: Uuid) {}
}

/// No-op when Notifications ServeNative is off.
pub struct NoopUserNotificationDispatcher;

impl UserNotificationDispatcher for NoopUserNotificationDispatcher {
    fn dispatch(
        &self,
        _command: CreateUserNotificationCommand,
    ) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    fn apply_social(&self, _command: SocialActivityCommand) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    fn retract_social(&self, _command: SocialActivityCommand) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

/// Паритет wire-формата дат (ADR-24): SSE-сигналы сериализуются той же строкой,
/// что отдавал `chrono::DateTime<Utc>` до миграции на `time`.
#[cfg(test)]
mod wire_timestamp_tests {
    use super::*;
    use serde::Serialize;
    use time::UtcOffset;
    use time::macros::datetime;

    #[derive(Serialize)]
    struct Rfc3339Probe {
        #[serde(with = "flora_shared::time_fmt::serde_rfc3339")]
        at: OffsetDateTime,
    }

    #[test]
    fn rfc3339_annotation_matches_chrono_wire_bytes() {
        // Ожидаемые строки сняты с `chrono 0.4.45` до миграции: дробная часть
        // печатается группами 3/6/9 знаков, хвостовые нули сохраняются,
        // нулевые наносекунды — без точки.
        for (at, expected) in [
            (datetime!(2026-07-14 11:20:00 UTC), "2026-07-14T11:20:00Z"),
            (
                datetime!(2026-07-14 11:20:00.123 UTC),
                "2026-07-14T11:20:00.123Z",
            ),
            (
                datetime!(2026-07-14 11:20:00.500 UTC),
                "2026-07-14T11:20:00.500Z",
            ),
            (
                datetime!(2026-07-14 11:20:00.120 UTC),
                "2026-07-14T11:20:00.120Z",
            ),
            (
                datetime!(2026-07-14 11:20:00.123456 UTC),
                "2026-07-14T11:20:00.123456Z",
            ),
            (
                datetime!(2026-07-14 11:20:00.123456789 UTC),
                "2026-07-14T11:20:00.123456789Z",
            ),
            (
                datetime!(2026-07-14 11:20:00.000000001 UTC),
                "2026-07-14T11:20:00.000000001Z",
            ),
        ] {
            let json = serde_json::to_string(&Rfc3339Probe { at }).expect("serialize probe");
            assert_eq!(json, format!("{{\"at\":\"{expected}\"}}"));
        }
    }

    #[test]
    fn realtime_message_signal_sent_at_is_rfc3339_utc_z() {
        let signal = RealtimeMessageSignal {
            conversation_uuid: Uuid::nil(),
            sender_user_uuid: Uuid::nil(),
            sent_at: datetime!(2026-07-14 11:20:00.123 UTC),
            kind: Some("dm".to_owned()),
        };

        let json = serde_json::to_value(&signal).expect("serialize");
        assert_eq!(json["sentAt"], "2026-07-14T11:20:00.123Z");

        let restored: RealtimeMessageSignal = serde_json::from_value(json).expect("deserialize");
        assert_eq!(restored.sent_at, signal.sent_at);
        assert_eq!(restored.sent_at.offset(), UtcOffset::UTC);
    }

    #[test]
    fn realtime_notification_signal_created_at_has_no_fraction_at_whole_second() {
        let signal = RealtimeNotificationSignal {
            notification_uuid: Uuid::nil(),
            notification_type: "like".to_owned(),
            category: "social".to_owned(),
            text: "x".to_owned(),
            actor_user_uuid: None,
            post_uuid: None,
            comment_uuid: None,
            created_at: datetime!(2026-07-14 11:20:00 UTC),
            update: None,
            payload: None,
        };

        let json = serde_json::to_value(&signal).expect("serialize");
        assert_eq!(json["createdAt"], "2026-07-14T11:20:00Z");

        let restored: RealtimeNotificationSignal =
            serde_json::from_value(json).expect("deserialize");
        assert_eq!(restored.created_at, signal.created_at);
        assert_eq!(restored.created_at.offset(), UtcOffset::UTC);
    }

    #[test]
    fn realtime_presence_last_seen_at_is_nullable_rfc3339() {
        let signal = RealtimePresenceSignal {
            user_uuid: Uuid::nil(),
            is_online: true,
            last_seen_at: Some(datetime!(2026-07-14 11:20:00.500 UTC)),
        };

        let json = serde_json::to_value(&signal).expect("serialize");
        assert_eq!(json["lastSeenAt"], "2026-07-14T11:20:00.500Z");

        let restored: RealtimePresenceSignal = serde_json::from_value(json).expect("deserialize");
        assert_eq!(restored.last_seen_at, signal.last_seen_at);

        let offline = RealtimePresenceSignal {
            user_uuid: Uuid::nil(),
            is_online: false,
            last_seen_at: None,
        };
        let json = serde_json::to_value(&offline).expect("serialize");
        assert!(json["lastSeenAt"].is_null());
        let restored: RealtimePresenceSignal = serde_json::from_value(json).expect("deserialize");
        assert_eq!(restored.last_seen_at, None);
    }
}
