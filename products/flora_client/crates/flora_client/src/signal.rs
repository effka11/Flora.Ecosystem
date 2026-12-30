//! Typed realtime signals and their parsers — a port of the `parse*Signal` functions and
//! `dispatchSseEvent` from `packages/flora_client_core/src/signals/stream.ts`.
//!
//! Parsing stays tolerant exactly as the TS client is: every field is read camelCase first with
//! a PascalCase fallback; a signal is rejected (`None`) when a required field is missing or the
//! JSON is not an object; unknown event names and unparsable payloads are dropped silently.
//! Validation of the `app_update` payload (64-hex `sha256`, `versionCode >= 1`) is preserved.

use serde_json::{Map, Value};

use crate::sse::SseEvent;

/// `connected` — the server acknowledged the stream with a connection id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectedSignal {
    /// Connection id assigned by the server.
    pub connection_id: String,
}

/// Conversation kind carried by a message signal. The vocabulary is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageKind {
    /// Direct message.
    Dm,
    /// Group chat.
    GroupChat,
}

/// `message` — a message was sent in a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageSignal {
    /// Conversation the message belongs to.
    pub conversation_uuid: String,
    /// User who sent it.
    pub sender_user_uuid: String,
    /// Send timestamp as the server writes it (`""` when absent).
    pub sent_at: String,
    /// Conversation kind, when the server names it.
    pub kind: Option<MessageKind>,
}

/// Sideload metadata for an `app_update` notification; never stored in the inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppUpdatePayload {
    /// Version label.
    pub version: String,
    /// Monotonic version code (`>= 1`).
    pub version_code: i64,
    /// Download URL of the artifact.
    pub apk_url: String,
    /// Lowercase hex SHA-256 of the artifact (`64` characters).
    pub sha256: String,
    /// Artifact size in bytes, when known and positive.
    pub size_bytes: Option<i64>,
}

/// `notification` — a notification was created for the current user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationSignal {
    /// Notification id.
    pub notification_uuid: String,
    /// Notification type (`"default"` when absent).
    pub r#type: String,
    /// Notification category (`"social"` when absent).
    pub category: String,
    /// Rendered text (`""` when absent).
    pub text: String,
    /// Acting user, when the notification has one.
    pub actor_user_uuid: Option<String>,
    /// Related post, when the notification has one.
    pub post_uuid: Option<String>,
    /// Related comment, when the notification has one.
    pub comment_uuid: Option<String>,
    /// Creation timestamp as the server writes it (`""` when absent).
    pub created_at: String,
    /// Parsed app-update metadata, when present and valid.
    pub update: Option<AppUpdatePayload>,
}

/// `notification_removed` — a notification was removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationRemovedSignal {
    /// Notification id.
    pub notification_uuid: String,
    /// Group key, when the removed notification belonged to a group.
    pub group_key: Option<String>,
}

/// `presence` — a user's online state changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresenceSignal {
    /// User whose presence changed.
    pub user_uuid: String,
    /// Whether the user is currently online.
    pub is_online: bool,
    /// Last-seen timestamp, when the server reports one.
    pub last_seen_at: Option<String>,
}

/// `typing` — a user started or stopped typing in a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypingSignal {
    /// Conversation the indicator belongs to.
    pub conversation_uuid: String,
    /// User typing.
    pub user_uuid: String,
    /// Whether the user is typing.
    pub is_typing: bool,
}

/// `read` — a user read a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadSignal {
    /// Conversation that was read.
    pub conversation_uuid: String,
    /// User who read it.
    pub reader_user_uuid: String,
}

/// A decoded realtime signal, tagged by its SSE event kind.
///
/// The `Notification` payload is boxed so a large variant does not inflate every other variant.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RealtimeSignal {
    /// `connected`.
    Connected(ConnectedSignal),
    /// `message`.
    Message(MessageSignal),
    /// `notification`.
    Notification(Box<NotificationSignal>),
    /// `notification_removed`.
    NotificationRemoved(NotificationRemovedSignal),
    /// `presence`.
    Presence(PresenceSignal),
    /// `typing`.
    Typing(TypingSignal),
    /// `read`.
    Read(ReadSignal),
}

/// Decode one SSE event into a [`RealtimeSignal`].
///
/// Port of `dispatchSseEvent`: an empty payload, invalid JSON, an unknown event name or a
/// payload missing a required field all yield `None`.
#[must_use]
pub fn parse_signal(event: &SseEvent) -> Option<RealtimeSignal> {
    if event.data.trim().is_empty() {
        return None;
    }
    let value: Value = serde_json::from_str(&event.data).ok()?;
    match event.event.as_str() {
        "connected" => Some(RealtimeSignal::Connected(parse_connected(&value)?)),
        "message" => Some(RealtimeSignal::Message(parse_message(&value)?)),
        "notification" => Some(RealtimeSignal::Notification(Box::new(parse_notification(
            &value,
        )?))),
        "notification_removed" => Some(RealtimeSignal::NotificationRemoved(
            parse_notification_removed(&value)?,
        )),
        "presence" => Some(RealtimeSignal::Presence(parse_presence(&value)?)),
        "typing" => Some(RealtimeSignal::Typing(parse_typing(&value)?)),
        "read" => Some(RealtimeSignal::Read(parse_read(&value)?)),
        _ => None,
    }
}

fn as_record(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

/// First key whose value is a string, camelCase first — the TS `readStr`.
fn read_str(map: &Map<String, Value>, keys: &[&str]) -> String {
    for key in keys {
        if let Some(Value::String(text)) = map.get(*key) {
            return text.clone();
        }
    }
    String::new()
}

/// A nullable string field: `None` when absent or the empty string (TS `readStr(...) || null`).
fn optional_str(map: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    let text = read_str(map, keys);
    if text.is_empty() { None } else { Some(text) }
}

fn default_if_empty(value: String, fallback: &str) -> String {
    if value.is_empty() {
        fallback.to_owned()
    } else {
        value
    }
}

/// Value of the first key that is present and non-null — the TS `??` fallback.
fn non_null_key<'a>(
    map: &'a Map<String, Value>,
    primary: &str,
    fallback: &str,
) -> Option<&'a Value> {
    match map.get(primary) {
        Some(value) if !value.is_null() => Some(value),
        _ => map.get(fallback).filter(|value| !value.is_null()),
    }
}

/// TS `raw === true || raw === "true"` over the `??`-selected key.
fn truthy_bool(map: &Map<String, Value>, primary: &str, fallback: &str) -> bool {
    match non_null_key(map, primary, fallback) {
        Some(Value::Bool(true)) => true,
        Some(Value::String(text)) => text == "true",
        _ => false,
    }
}

fn parse_connected(value: &Value) -> Option<ConnectedSignal> {
    let map = as_record(value)?;
    let connection_id = read_str(map, &["connectionId", "ConnectionId"]);
    if connection_id.is_empty() {
        return None;
    }
    Some(ConnectedSignal { connection_id })
}

fn parse_message(value: &Value) -> Option<MessageSignal> {
    let map = as_record(value)?;
    let conversation_uuid = read_str(map, &["conversationUuid", "ConversationUuid"]);
    let sender_user_uuid = read_str(map, &["senderUserUuid", "SenderUserUuid"]);
    if conversation_uuid.is_empty() || sender_user_uuid.is_empty() {
        return None;
    }
    let kind = match read_str(map, &["kind", "Kind"])
        .trim()
        .to_lowercase()
        .as_str()
    {
        "groupchat" | "group" => Some(MessageKind::GroupChat),
        "dm" => Some(MessageKind::Dm),
        _ => None,
    };
    Some(MessageSignal {
        conversation_uuid,
        sender_user_uuid,
        sent_at: read_str(map, &["sentAt", "SentAt"]),
        kind,
    })
}

fn parse_app_update(value: &Value) -> Option<AppUpdatePayload> {
    let map = as_record(value)?;
    let version = read_str(map, &["version", "Version"]);
    let apk_url = read_str(map, &["apkUrl", "ApkUrl"]);
    let sha256 = read_str(map, &["sha256", "Sha256"]).to_lowercase();
    let version_code = read_version_code(map)?;
    if version.is_empty() || apk_url.is_empty() || !is_lower_hex_64(&sha256) {
        return None;
    }
    Some(AppUpdatePayload {
        version,
        version_code,
        apk_url,
        sha256,
        size_bytes: read_size_bytes(map),
    })
}

fn parse_notification(value: &Value) -> Option<NotificationSignal> {
    let map = as_record(value)?;
    let notification_uuid = read_str(map, &["notificationUuid", "NotificationUuid"]);
    if notification_uuid.is_empty() {
        return None;
    }
    let update = non_null_key(map, "update", "Update").and_then(parse_app_update);
    Some(NotificationSignal {
        notification_uuid,
        r#type: default_if_empty(read_str(map, &["type", "Type"]), "default"),
        category: default_if_empty(read_str(map, &["category", "Category"]), "social"),
        text: read_str(map, &["text", "Text"]),
        actor_user_uuid: optional_str(map, &["actorUserUuid", "ActorUserUuid"]),
        post_uuid: optional_str(map, &["postUuid", "PostUuid"]),
        comment_uuid: optional_str(map, &["commentUuid", "CommentUuid"]),
        created_at: read_str(map, &["createdAt", "CreatedAt"]),
        update,
    })
}

fn parse_notification_removed(value: &Value) -> Option<NotificationRemovedSignal> {
    let map = as_record(value)?;
    let notification_uuid = read_str(map, &["notificationUuid", "NotificationUuid"]);
    if notification_uuid.is_empty() {
        return None;
    }
    Some(NotificationRemovedSignal {
        notification_uuid,
        group_key: optional_str(map, &["groupKey", "GroupKey"]),
    })
}

fn parse_presence(value: &Value) -> Option<PresenceSignal> {
    let map = as_record(value)?;
    let user_uuid = read_str(map, &["userUuid", "UserUuid"]);
    if user_uuid.is_empty() {
        return None;
    }
    Some(PresenceSignal {
        user_uuid,
        is_online: truthy_bool(map, "isOnline", "IsOnline"),
        last_seen_at: optional_str(map, &["lastSeenAt", "LastSeenAt"]),
    })
}

fn parse_typing(value: &Value) -> Option<TypingSignal> {
    let map = as_record(value)?;
    let conversation_uuid = read_str(map, &["conversationUuid", "ConversationUuid"]);
    let user_uuid = read_str(map, &["userUuid", "UserUuid"]);
    if conversation_uuid.is_empty() || user_uuid.is_empty() {
        return None;
    }
    Some(TypingSignal {
        conversation_uuid,
        user_uuid,
        is_typing: truthy_bool(map, "isTyping", "IsTyping"),
    })
}

fn parse_read(value: &Value) -> Option<ReadSignal> {
    let map = as_record(value)?;
    let conversation_uuid = read_str(map, &["conversationUuid", "ConversationUuid"]);
    let reader_user_uuid = read_str(map, &["readerUserUuid", "ReaderUserUuid"]);
    if conversation_uuid.is_empty() || reader_user_uuid.is_empty() {
        return None;
    }
    Some(ReadSignal {
        conversation_uuid,
        reader_user_uuid,
    })
}

fn read_version_code(map: &Map<String, Value>) -> Option<i64> {
    let value = match non_null_key(map, "versionCode", "VersionCode")? {
        Value::Number(number) => json_int(number)?,
        Value::String(text) => read_int_prefix(text)?,
        _ => return None,
    };
    if value >= 1 { Some(value) } else { None }
}

fn read_size_bytes(map: &Map<String, Value>) -> Option<i64> {
    let value = match non_null_key(map, "sizeBytes", "SizeBytes")? {
        Value::Number(number) => json_int(number)?,
        Value::String(text) => read_int_prefix(text)?,
        _ => return None,
    };
    if value > 0 { Some(value) } else { None }
}

/// A JSON number as an integer; a fractional value is truncated (`Number.parseInt`-like).
fn json_int(number: &serde_json::Number) -> Option<i64> {
    number
        .as_i64()
        .or_else(|| number.as_f64().map(|value| value as i64))
}

/// Leading integer of a string, like `Number.parseInt(text, 10)`; `None` when it has no digits.
fn read_int_prefix(text: &str) -> Option<i64> {
    let trimmed = text.trim_start();
    let (sign, rest) = match trimmed.as_bytes().first() {
        Some(b'-') => (-1_i64, &trimmed[1..]),
        Some(b'+') => (1_i64, &trimmed[1..]),
        _ => (1_i64, trimmed),
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let value: i64 = rest[..digits].parse().ok()?;
    Some(sign * value)
}

fn is_lower_hex_64(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn event(name: &str, data: &str) -> SseEvent {
        SseEvent {
            event: name.to_owned(),
            data: data.to_owned(),
        }
    }

    fn decode(name: &str, data: serde_json::Value) -> Option<RealtimeSignal> {
        parse_signal(&event(name, &data.to_string()))
    }

    #[test]
    fn connected_reads_camel_and_pascal_case() {
        assert_eq!(
            decode("connected", json!({ "connectionId": "c1" })),
            Some(RealtimeSignal::Connected(ConnectedSignal {
                connection_id: "c1".to_owned(),
            }))
        );
        assert_eq!(
            decode("connected", json!({ "ConnectionId": "c2" })),
            Some(RealtimeSignal::Connected(ConnectedSignal {
                connection_id: "c2".to_owned(),
            }))
        );
        assert_eq!(decode("connected", json!({})), None);
        assert_eq!(decode("connected", json!("not an object")), None);
    }

    #[test]
    fn message_maps_the_kind_and_requires_uuids() {
        let parsed = decode(
            "message",
            json!({
                "conversationUuid": "conv-1",
                "senderUserUuid": "user-1",
                "sentAt": "2026-11-19T00:00:00Z",
                "kind": "GroupChat",
            }),
        );
        let Some(RealtimeSignal::Message(message)) = parsed else {
            panic!("expected a message signal");
        };
        assert_eq!(message.conversation_uuid, "conv-1");
        assert_eq!(message.sender_user_uuid, "user-1");
        assert_eq!(message.sent_at, "2026-11-19T00:00:00Z");
        assert_eq!(message.kind, Some(MessageKind::GroupChat));
    }

    #[test]
    fn message_kind_aliases_and_unknown_kinds() {
        let cases = [
            ("group", Some(MessageKind::GroupChat)),
            ("GroupChat", Some(MessageKind::GroupChat)),
            ("dm", Some(MessageKind::Dm)),
            ("thread", None),
        ];
        for (raw, expected) in cases {
            let parsed = decode(
                "message",
                json!({ "conversationUuid": "c", "senderUserUuid": "s", "kind": raw }),
            );
            let Some(RealtimeSignal::Message(message)) = parsed else {
                panic!("{raw}: expected a message signal");
            };
            assert_eq!(message.kind, expected, "{raw}");
        }
        assert_eq!(decode("message", json!({ "senderUserUuid": "s" })), None);
        assert_eq!(decode("message", json!({ "conversationUuid": "c" })), None);
    }

    #[test]
    fn notification_defaults_and_nullables() {
        let parsed = decode("notification", json!({ "notificationUuid": "n1" }));
        let Some(RealtimeSignal::Notification(notification)) = parsed else {
            panic!("expected a notification signal");
        };
        assert_eq!(notification.notification_uuid, "n1");
        assert_eq!(notification.r#type, "default");
        assert_eq!(notification.category, "social");
        assert_eq!(notification.text, "");
        assert_eq!(notification.actor_user_uuid, None);
        assert_eq!(notification.post_uuid, None);
        assert_eq!(notification.comment_uuid, None);
        assert_eq!(notification.created_at, "");
        assert_eq!(notification.update, None);

        assert_eq!(decode("notification", json!({ "type": "x" })), None);
    }

    #[test]
    fn notification_reads_the_app_update_sideload() {
        let parsed = decode(
            "notification",
            json!({
                "NotificationUuid": "n2",
                "Type": "app_update",
                "ActorUserUuid": "actor-1",
                "Update": {
                    "version": "1.2.3",
                    "versionCode": "7",
                    "apkUrl": "https://example.test/app.apk",
                    "sha256": "AABBCCDDEEFF00112233445566778899AABBCCDDEEFF00112233445566778899",
                    "sizeBytes": "1024",
                },
            }),
        );
        let Some(RealtimeSignal::Notification(notification)) = parsed else {
            panic!("expected a notification signal");
        };
        assert_eq!(notification.r#type, "app_update");
        assert_eq!(notification.actor_user_uuid.as_deref(), Some("actor-1"));
        let update = notification.update.expect("update parsed");
        assert_eq!(update.version, "1.2.3");
        assert_eq!(update.version_code, 7);
        assert_eq!(update.apk_url, "https://example.test/app.apk");
        assert_eq!(
            update.sha256,
            "aabbccddeeff00112233445566778899aabbccddeeff00112233445566778899"
        );
        assert_eq!(update.size_bytes, Some(1024));
    }

    #[test]
    fn invalid_app_update_is_dropped_but_the_notification_survives() {
        let hex = "a".repeat(64);
        let updates = [
            json!({ "version": "1", "versionCode": 1, "apkUrl": "u", "sha256": "short" }),
            json!({ "version": "1", "versionCode": 0, "apkUrl": "u", "sha256": hex }),
            json!({ "versionCode": 1, "apkUrl": "u", "sha256": hex }),
        ];
        for update in updates {
            let parsed = decode(
                "notification",
                json!({ "notificationUuid": "n3", "update": update }),
            );
            let Some(RealtimeSignal::Notification(notification)) = parsed else {
                panic!("expected a notification signal");
            };
            assert_eq!(notification.update, None);
        }
    }

    #[test]
    fn notification_removed_nulls_a_missing_group_key() {
        assert_eq!(
            decode(
                "notification_removed",
                json!({ "notificationUuid": "n1", "groupKey": "g1" })
            ),
            Some(RealtimeSignal::NotificationRemoved(
                NotificationRemovedSignal {
                    notification_uuid: "n1".to_owned(),
                    group_key: Some("g1".to_owned()),
                }
            ))
        );
        assert_eq!(
            decode(
                "notification_removed",
                json!({ "NotificationUuid": "n2", "GroupKey": "g2" })
            ),
            Some(RealtimeSignal::NotificationRemoved(
                NotificationRemovedSignal {
                    notification_uuid: "n2".to_owned(),
                    group_key: Some("g2".to_owned()),
                }
            ))
        );
        assert_eq!(
            decode("notification_removed", json!({ "notificationUuid": "n3" })),
            Some(RealtimeSignal::NotificationRemoved(
                NotificationRemovedSignal {
                    notification_uuid: "n3".to_owned(),
                    group_key: None,
                }
            ))
        );
        assert_eq!(
            decode("notification_removed", json!({ "groupKey": "g" })),
            None
        );
    }

    #[test]
    fn presence_accepts_bool_and_string_online_flags() {
        assert_eq!(
            decode("presence", json!({ "userUuid": "u1", "isOnline": true })),
            Some(RealtimeSignal::Presence(PresenceSignal {
                user_uuid: "u1".to_owned(),
                is_online: true,
                last_seen_at: None,
            }))
        );
        assert_eq!(
            decode(
                "presence",
                json!({ "userUuid": "u1", "isOnline": "true", "lastSeenAt": "t" })
            ),
            Some(RealtimeSignal::Presence(PresenceSignal {
                user_uuid: "u1".to_owned(),
                is_online: true,
                last_seen_at: Some("t".to_owned()),
            }))
        );
        assert_eq!(
            decode("presence", json!({ "userUuid": "u1", "IsOnline": false })),
            Some(RealtimeSignal::Presence(PresenceSignal {
                user_uuid: "u1".to_owned(),
                is_online: false,
                last_seen_at: None,
            }))
        );
        assert_eq!(decode("presence", json!({ "isOnline": true })), None);
    }

    #[test]
    fn typing_requires_both_uuids() {
        assert_eq!(
            decode(
                "typing",
                json!({ "conversationUuid": "c", "userUuid": "u", "isTyping": "true" })
            ),
            Some(RealtimeSignal::Typing(TypingSignal {
                conversation_uuid: "c".to_owned(),
                user_uuid: "u".to_owned(),
                is_typing: true,
            }))
        );
        assert_eq!(decode("typing", json!({ "conversationUuid": "c" })), None);
        assert_eq!(decode("typing", json!({ "userUuid": "u" })), None);
    }

    #[test]
    fn read_reads_camel_and_pascal_case() {
        assert_eq!(
            decode(
                "read",
                json!({ "conversationUuid": "c1", "readerUserUuid": "r1" })
            ),
            Some(RealtimeSignal::Read(ReadSignal {
                conversation_uuid: "c1".to_owned(),
                reader_user_uuid: "r1".to_owned(),
            }))
        );
        assert_eq!(
            decode(
                "read",
                json!({ "ConversationUuid": "c2", "ReaderUserUuid": "r2" })
            ),
            Some(RealtimeSignal::Read(ReadSignal {
                conversation_uuid: "c2".to_owned(),
                reader_user_uuid: "r2".to_owned(),
            }))
        );
        assert_eq!(decode("read", json!({ "conversationUuid": "c3" })), None);
    }

    #[test]
    fn unknown_events_and_bad_payloads_are_dropped() {
        assert_eq!(decode("unknown_event", json!({ "a": 1 })), None);
        assert_eq!(parse_signal(&event("read", "not json")), None);
        assert_eq!(parse_signal(&event("read", "   ")), None);
        assert_eq!(parse_signal(&event("read", "")), None);
    }

    #[test]
    fn int_prefix_matches_number_parse_int() {
        assert_eq!(read_int_prefix("42"), Some(42));
        assert_eq!(read_int_prefix("-7"), Some(-7));
        assert_eq!(read_int_prefix("+3"), Some(3));
        assert_eq!(read_int_prefix("  12  "), Some(12));
        assert_eq!(read_int_prefix("3abc"), Some(3));
        assert_eq!(read_int_prefix("abc"), None);
        assert_eq!(read_int_prefix(""), None);
        assert_eq!(read_int_prefix("-"), None);
    }

    #[test]
    fn sha256_must_be_sixty_four_hex_characters() {
        assert!(is_lower_hex_64(&"a".repeat(64)));
        assert!(is_lower_hex_64(&"0123456789abcdef".repeat(4)));
        assert!(!is_lower_hex_64(&"a".repeat(63)));
        assert!(!is_lower_hex_64(&"g".repeat(64)));
    }
}
