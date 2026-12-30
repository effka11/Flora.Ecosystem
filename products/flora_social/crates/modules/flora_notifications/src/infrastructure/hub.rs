//! In-process SSE fan-out — паритет `UserRealtimeHub` (C#).

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};

use flora_notifications_contracts::{
    RealtimeConnectedSignal, RealtimeMessageSignal, RealtimeNotificationRemovedSignal,
    RealtimeNotificationSignal, RealtimePresenceSignal, RealtimeReadSignal, RealtimeTypingSignal,
    SseConnectionHooks,
};
use tokio::sync::mpsc;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct HubFrame {
    pub event: String,
    pub data: String,
}

/// Frame buffer per SSE connection. A subscriber that stops draining the
/// stream is disconnected instead of letting the queue grow without bound;
/// the client reconnects and resyncs from its cursor.
pub const HUB_CHANNEL_CAPACITY: usize = 256;

/// Отравленный lock не должен навсегда глушить SSE-фанаут: под ящиками только
/// карта соединений и hooks-указатель.
fn lock_recover<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Upper bound of concurrent SSE connections per user; excess connections are
/// refused (429) instead of letting one account pin unlimited tasks/sockets.
pub const MAX_CONNECTIONS_PER_USER: usize = 8;
/// Global connection ceiling across all users.
pub const MAX_CONNECTIONS_TOTAL: usize = 10_000;

/// Per-user bounded channels; subscribe returns a stream + Drop-unsubscribe guard.
pub struct UserRealtimeHub {
    connections: Mutex<HashMap<Uuid, HashMap<Uuid, mpsc::Sender<HubFrame>>>>,
    /// Mirrors the sum of all per-user maps; only touched under `connections`.
    total: AtomicUsize,
    hooks: Mutex<Arc<dyn SseConnectionHooks>>,
}

struct SubscriptionGuard {
    hub: Arc<UserRealtimeHub>,
    user_uuid: Uuid,
    connection_id: Uuid,
}

impl Drop for SubscriptionGuard {
    fn drop(&mut self) {
        self.hub.unsubscribe(self.user_uuid, self.connection_id);
    }
}

/// Stream of hub frames; unsubscribes when dropped (client disconnect).
pub struct HubFrameStream {
    rx: mpsc::Receiver<HubFrame>,
    _guard: SubscriptionGuard,
}

impl futures_util::Stream for HubFrameStream {
    type Item = HubFrame;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx)
    }
}

impl UserRealtimeHub {
    pub fn new() -> Self {
        Self {
            connections: Mutex::new(HashMap::new()),
            total: AtomicUsize::new(0),
            hooks: Mutex::new(Arc::new(
                flora_notifications_contracts::NoopSseConnectionHooks,
            )),
        }
    }

    pub fn set_connection_hooks(&self, hooks: Arc<dyn SseConnectionHooks>) {
        *lock_recover(&self.hooks) = hooks;
    }

    /// Total open connections across all users (tests and metrics).
    pub fn connection_count(&self) -> usize {
        self.total.load(Ordering::Relaxed)
    }

    /// Opens a capped subscription. Returns `None` when the per-user or global
    /// connection ceiling is reached.
    pub fn try_subscribe(self: &Arc<Self>, user_uuid: Uuid) -> Option<HubFrameStream> {
        let connection_id = Uuid::now_v7();
        let (tx, rx) = mpsc::channel(HUB_CHANNEL_CAPACITY);
        {
            let mut map = lock_recover(&self.connections);
            if self.total.load(Ordering::Relaxed) >= MAX_CONNECTIONS_TOTAL {
                return None;
            }
            let user_conns = map.entry(user_uuid).or_default();
            if user_conns.len() >= MAX_CONNECTIONS_PER_USER {
                return None;
            }
            user_conns.insert(connection_id, tx.clone());
            self.total.fetch_add(1, Ordering::Relaxed);
        }
        {
            let hooks = lock_recover(&self.hooks).clone();
            hooks.on_subscribe(user_uuid, connection_id);
        }
        let connected = RealtimeConnectedSignal { connection_id };
        if let Ok(json) = serde_json::to_string(&connected) {
            let _ = tx.try_send(HubFrame {
                event: "connected".into(),
                data: json,
            });
        }
        Some(HubFrameStream {
            rx,
            _guard: SubscriptionGuard {
                hub: Arc::clone(self),
                user_uuid,
                connection_id,
            },
        })
    }

    /// Uncapped subscription helper for internal callers/tests that do not go
    /// through the HTTP edge; the HTTP stream always uses [`Self::try_subscribe`].
    pub fn subscribe(self: &Arc<Self>, user_uuid: Uuid) -> HubFrameStream {
        let connection_id = Uuid::now_v7();
        let (tx, rx) = mpsc::channel(HUB_CHANNEL_CAPACITY);
        {
            let mut map = lock_recover(&self.connections);
            map.entry(user_uuid)
                .or_default()
                .insert(connection_id, tx.clone());
            self.total.fetch_add(1, Ordering::Relaxed);
        }
        {
            let hooks = lock_recover(&self.hooks).clone();
            hooks.on_subscribe(user_uuid, connection_id);
        }
        let connected = RealtimeConnectedSignal { connection_id };
        if let Ok(json) = serde_json::to_string(&connected) {
            let _ = tx.try_send(HubFrame {
                event: "connected".into(),
                data: json,
            });
        }
        HubFrameStream {
            rx,
            _guard: SubscriptionGuard {
                hub: Arc::clone(self),
                user_uuid,
                connection_id,
            },
        }
    }

    pub fn unsubscribe(&self, user_uuid: Uuid, connection_id: Uuid) {
        let removed = {
            let mut map = lock_recover(&self.connections);
            if let Some(user_conns) = map.get_mut(&user_uuid) {
                let removed = user_conns.remove(&connection_id).is_some();
                if user_conns.is_empty() {
                    map.remove(&user_uuid);
                }
                if removed {
                    self.total.fetch_sub(1, Ordering::Relaxed);
                }
                removed
            } else {
                false
            }
        };
        if !removed {
            // Already evicted by a slow-consumer overflow; do not report a
            // second unsubscribe for the same connection.
            return;
        }
        let hooks = lock_recover(&self.hooks).clone();
        hooks.on_unsubscribe(user_uuid, connection_id);
    }

    fn report_evicted(&self, user_uuid: Uuid, connection_ids: Vec<Uuid>) {
        if connection_ids.is_empty() {
            return;
        }
        let hooks = lock_recover(&self.hooks).clone();
        for connection_id in connection_ids {
            hooks.on_unsubscribe(user_uuid, connection_id);
        }
    }

    pub fn publish_message(&self, user_uuid: Uuid, signal: &RealtimeMessageSignal) {
        self.broadcast(user_uuid, "message", signal);
    }

    pub fn publish_notification(&self, user_uuid: Uuid, signal: &RealtimeNotificationSignal) {
        self.broadcast(user_uuid, "notification", signal);
    }

    pub fn publish_notification_removed(
        &self,
        user_uuid: Uuid,
        signal: &RealtimeNotificationRemovedSignal,
    ) {
        self.broadcast(user_uuid, "notification_removed", signal);
    }

    pub fn publish_presence_to_connection(
        &self,
        user_uuid: Uuid,
        connection_id: Uuid,
        signal: &RealtimePresenceSignal,
    ) {
        self.send_to_connection(user_uuid, connection_id, "presence", signal);
    }

    pub fn publish_typing(&self, user_uuid: Uuid, signal: &RealtimeTypingSignal) {
        self.broadcast(user_uuid, "typing", signal);
    }

    pub fn publish_read(&self, user_uuid: Uuid, signal: &RealtimeReadSignal) {
        self.broadcast(user_uuid, "read", signal);
    }

    fn broadcast<T: serde::Serialize>(&self, user_uuid: Uuid, event_name: &str, payload: &T) {
        let Ok(json) = serde_json::to_string(payload) else {
            return;
        };
        let frame = HubFrame {
            event: event_name.to_string(),
            data: json,
        };
        let mut evicted = Vec::new();
        let mut removed = 0usize;
        {
            let mut map = lock_recover(&self.connections);
            let empty = {
                let Some(user_conns) = map.get_mut(&user_uuid) else {
                    return;
                };
                user_conns.retain(|connection_id, tx| match tx.try_send(frame.clone()) {
                    Ok(()) => true,
                    Err(mpsc::error::TrySendError::Full(_)) => {
                        evicted.push(*connection_id);
                        removed += 1;
                        false
                    }
                    Err(mpsc::error::TrySendError::Closed(_)) => {
                        removed += 1;
                        false
                    }
                });
                user_conns.is_empty()
            };
            if empty {
                map.remove(&user_uuid);
            }
            if removed > 0 {
                self.total.fetch_sub(removed, Ordering::Relaxed);
            }
        }
        self.report_evicted(user_uuid, evicted);
    }

    fn send_to_connection<T: serde::Serialize>(
        &self,
        user_uuid: Uuid,
        connection_id: Uuid,
        event_name: &str,
        payload: &T,
    ) {
        let Ok(json) = serde_json::to_string(payload) else {
            return;
        };
        let frame = HubFrame {
            event: event_name.to_string(),
            data: json,
        };
        let evicted = {
            let mut map = lock_recover(&self.connections);
            let mut evicted = Vec::new();
            let empty = {
                let Some(user_conns) = map.get_mut(&user_uuid) else {
                    return;
                };
                if let Some(tx) = user_conns.get(&connection_id) {
                    let drop_connection = match tx.try_send(frame) {
                        Ok(()) => false,
                        Err(
                            mpsc::error::TrySendError::Full(_)
                            | mpsc::error::TrySendError::Closed(_),
                        ) => true,
                    };
                    if drop_connection {
                        user_conns.remove(&connection_id);
                        evicted.push(connection_id);
                        self.total.fetch_sub(1, Ordering::Relaxed);
                    }
                }
                user_conns.is_empty()
            };
            if empty {
                map.remove(&user_uuid);
            }
            evicted
        };
        self.report_evicted(user_uuid, evicted);
    }
}

impl Default for UserRealtimeHub {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;
    use std::sync::Arc;
    use time::OffsetDateTime;

    #[tokio::test]
    async fn publish_reaches_subscriber() {
        let hub = Arc::new(UserRealtimeHub::new());
        let user = Uuid::now_v7();
        let mut stream = hub.subscribe(user);
        // First frame is connected
        let connected = tokio::time::timeout(std::time::Duration::from_secs(1), stream.next())
            .await
            .expect("timeout")
            .expect("frame");
        assert_eq!(connected.event, "connected");

        let signal = RealtimeMessageSignal {
            conversation_uuid: Uuid::now_v7(),
            sender_user_uuid: Uuid::now_v7(),
            sent_at: OffsetDateTime::now_utc(),
            kind: Some("dm".into()),
        };
        hub.publish_message(user, &signal);
        let frame = tokio::time::timeout(std::time::Duration::from_secs(1), stream.next())
            .await
            .expect("timeout")
            .expect("frame");
        assert_eq!(frame.event, "message");
        assert!(frame.data.contains("conversationUuid"));
    }

    #[tokio::test]
    async fn publish_notification_event_name() {
        let hub = Arc::new(UserRealtimeHub::new());
        let user = Uuid::now_v7();
        let mut stream = hub.subscribe(user);
        let _ = stream.next().await; // connected
        let signal = RealtimeNotificationSignal {
            notification_uuid: Uuid::now_v7(),
            notification_type: "like".into(),
            category: "social".into(),
            text: "Alice оценил ваш пост".into(),
            actor_user_uuid: Some(Uuid::now_v7()),
            post_uuid: Some(Uuid::now_v7()),
            comment_uuid: None,
            created_at: OffsetDateTime::now_utc(),
            update: None,
            payload: None,
        };
        hub.publish_notification(user, &signal);
        let frame = tokio::time::timeout(std::time::Duration::from_secs(1), stream.next())
            .await
            .expect("timeout")
            .expect("frame");
        assert_eq!(frame.event, "notification");
        assert!(frame.data.contains("notificationUuid"));
        assert!(frame.data.contains("\"type\":\"like\""));
    }

    #[tokio::test]
    async fn publish_notification_removed_event_name() {
        let hub = Arc::new(UserRealtimeHub::new());
        let user = Uuid::now_v7();
        let mut stream = hub.subscribe(user);
        let _ = stream.next().await; // connected
        let signal = RealtimeNotificationRemovedSignal {
            notification_uuid: Uuid::now_v7(),
            group_key: Some("like:01900000-0000-7000-8000-000000000001".into()),
        };
        hub.publish_notification_removed(user, &signal);
        let frame = tokio::time::timeout(std::time::Duration::from_secs(1), stream.next())
            .await
            .expect("timeout")
            .expect("frame");
        assert_eq!(frame.event, "notification_removed");
        assert!(frame.data.contains("notificationUuid"));
        assert!(frame.data.contains("groupKey"));

        // §4.3: nullable groupKey serializes as explicit null (not omitted).
        let null_signal = RealtimeNotificationRemovedSignal {
            notification_uuid: Uuid::now_v7(),
            group_key: None,
        };
        hub.publish_notification_removed(user, &null_signal);
        let null_frame = tokio::time::timeout(std::time::Duration::from_secs(1), stream.next())
            .await
            .expect("timeout")
            .expect("frame");
        assert!(null_frame.data.contains("\"groupKey\":null"));
    }

    #[tokio::test]
    async fn publish_presence_to_one_connection() {
        let hub = Arc::new(UserRealtimeHub::new());
        let user = Uuid::now_v7();
        let mut a = hub.subscribe(user);
        let mut b = hub.subscribe(user);
        let a_conn = {
            let frame = a.next().await.expect("connected");
            let v: serde_json::Value = serde_json::from_str(&frame.data).unwrap();
            Uuid::parse_str(v["connectionId"].as_str().unwrap()).unwrap()
        };
        let _ = b.next().await;

        let signal = RealtimePresenceSignal {
            user_uuid: Uuid::now_v7(),
            is_online: true,
            last_seen_at: Some(OffsetDateTime::now_utc()),
        };
        hub.publish_presence_to_connection(user, a_conn, &signal);

        let frame = tokio::time::timeout(std::time::Duration::from_secs(1), a.next())
            .await
            .expect("timeout")
            .expect("frame");
        assert_eq!(frame.event, "presence");

        let raced = tokio::time::timeout(std::time::Duration::from_millis(50), b.next()).await;
        assert!(raced.is_err() || raced.ok().flatten().is_none());
    }

    #[tokio::test]
    async fn try_subscribe_is_capped_per_user_and_releases_on_drop() {
        let hub = Arc::new(UserRealtimeHub::new());
        let user = Uuid::now_v7();
        let streams: Vec<_> = (0..MAX_CONNECTIONS_PER_USER)
            .map(|_| hub.try_subscribe(user).expect("within per-user cap"))
            .collect();
        assert!(hub.try_subscribe(user).is_none());
        assert_eq!(hub.connection_count(), MAX_CONNECTIONS_PER_USER);
        drop(streams);
        assert_eq!(hub.connection_count(), 0);
        assert!(hub.try_subscribe(user).is_some());
    }

    #[tokio::test]
    async fn slow_subscriber_is_disconnected_instead_of_buffering_without_bound() {
        let hub = Arc::new(UserRealtimeHub::new());
        let user = Uuid::now_v7();
        let mut stream = hub.subscribe(user);
        let signal = RealtimeMessageSignal {
            conversation_uuid: Uuid::now_v7(),
            sender_user_uuid: Uuid::now_v7(),
            sent_at: OffsetDateTime::now_utc(),
            kind: Some("dm".into()),
        };
        // Never poll the stream: after the bounded queue fills, the hub evicts
        // the connection instead of letting memory grow.
        for _ in 0..(HUB_CHANNEL_CAPACITY + 8) {
            hub.publish_message(user, &signal);
        }
        let mut frames = 0usize;
        while let Ok(frame) =
            tokio::time::timeout(std::time::Duration::from_millis(200), stream.next()).await
        {
            if frame.is_none() {
                break;
            }
            frames += 1;
        }
        assert!(frames <= HUB_CHANNEL_CAPACITY);
        let connections = hub.connections.lock().expect("hub lock");
        assert!(!connections.contains_key(&user));
    }
}
