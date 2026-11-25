//! One upstream subscription per session, fanned out to the shell edge.
//!
//! `SseHub` keeps the replay window and the live channels; this module owns the
//! upstream lifecycle. Every browser connection of one shell session shares one
//! `flora-api` stream, so two tabs do not double-publish the same signal, and the
//! subscription is cancelled when the last connection of the session is gone.
//!
//! A reconnect cannot recover frames the previous upstream connection lost: the
//! upstream stream carries no cursor. The supervisor therefore publishes one
//! `resync` frame before it reconnects, which makes every client refetch its
//! state through the ordinary data plane (`budgets.md` — explicit resync budget).
//!
//! A session that no longer resolves (`401` on the next token use) is terminal:
//! the supervisor publishes `resync` so live pages drop their stale view, then
//! stops; the next data request answers `401` and locks the surface.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Map;
use tokio::sync::oneshot;

use crate::session_guard::{AccessTokenOutcome, TokenResolver};
use crate::sse::{SSE_RESYNC_EVENT, SseHub};
use crate::sse_upstream::{SseUpstream, UpstreamFrame};

/// First retry delay after an upstream failure.
pub const SSE_UPSTREAM_RETRY_START: Duration = Duration::from_millis(500);

/// Longest retry delay after repeated upstream failures.
pub const SSE_UPSTREAM_RETRY_MAX: Duration = Duration::from_secs(30);

struct Entry {
    subscribers: usize,
    running: bool,
    cancel: Option<oneshot::Sender<()>>,
}

/// Per-session upstream subscriptions over one hub.
pub struct SseSupervisor {
    hub: Arc<SseHub>,
    upstream: Arc<dyn SseUpstream>,
    tokens: TokenResolver,
    retry_start: Duration,
    retry_max: Duration,
    entries: Mutex<HashMap<String, Entry>>,
}

impl std::fmt::Debug for SseSupervisor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let live = self
            .entries
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .values()
            .filter(|entry| entry.running)
            .count();
        formatter
            .debug_struct("SseSupervisor")
            .field("running", &live)
            .finish_non_exhaustive()
    }
}

impl SseSupervisor {
    /// Builds the supervisor with the production retry delays.
    #[must_use]
    pub fn new(
        hub: Arc<SseHub>,
        upstream: Arc<dyn SseUpstream>,
        tokens: TokenResolver,
    ) -> Arc<Self> {
        Arc::new(Self {
            hub,
            upstream,
            tokens,
            retry_start: SSE_UPSTREAM_RETRY_START,
            retry_max: SSE_UPSTREAM_RETRY_MAX,
            entries: Mutex::new(HashMap::new()),
        })
    }

    /// Supervisor with explicit retry delays (tests, profiles).
    #[must_use]
    pub fn with_retry(
        hub: Arc<SseHub>,
        upstream: Arc<dyn SseUpstream>,
        tokens: TokenResolver,
        retry_start: Duration,
        retry_max: Duration,
    ) -> Arc<Self> {
        Arc::new(Self {
            hub,
            upstream,
            tokens,
            retry_start,
            retry_max,
            entries: Mutex::new(HashMap::new()),
        })
    }

    /// The shell replay/live hub this supervisor publishes into.
    #[must_use]
    pub fn hub(&self) -> &Arc<SseHub> {
        &self.hub
    }

    /// Registers one browser connection for `session_id`.
    #[must_use]
    pub fn attach(self: &Arc<Self>, session_id: &str) -> SseAttachmentLease {
        let start = {
            let mut entries = self
                .entries
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let entry = entries
                .entry(session_id.to_string())
                .or_insert_with(|| Entry {
                    subscribers: 0,
                    running: false,
                    cancel: None,
                });
            entry.subscribers = entry.subscribers.saturating_add(1);
            if entry.running {
                false
            } else {
                entry.running = true;
                true
            }
        };
        if start {
            self.spawn(session_id);
        }
        SseAttachmentLease {
            supervisor: Arc::clone(self),
            subject: session_id.to_string(),
        }
    }

    fn detach(&self, session_id: &str) {
        let cancel = {
            let mut entries = self
                .entries
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let Some(entry) = entries.get_mut(session_id) else {
                return;
            };
            entry.subscribers = entry.subscribers.saturating_sub(1);
            if entry.subscribers == 0 && !entry.running {
                // A terminal (dead-session) task left the entry behind.
                entries.remove(session_id);
                return;
            }
            if entry.subscribers == 0 {
                entry.cancel.take()
            } else {
                None
            }
        };
        if let Some(cancel) = cancel {
            let _ = cancel.send(());
        }
    }

    fn spawn(self: &Arc<Self>, session_id: &str) {
        let (cancel, receiver) = oneshot::channel();
        {
            let mut entries = self
                .entries
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let Some(entry) = entries.get_mut(session_id) else {
                return;
            };
            entry.running = true;
            entry.cancel = Some(cancel);
        }
        let supervisor = Arc::clone(self);
        let subject = session_id.to_string();
        tokio::spawn(async move {
            supervisor.run(subject, receiver).await;
        });
    }

    /// Runs the upstream subscription until cancelled or terminal.
    async fn run(self: Arc<Self>, subject: String, mut cancel: oneshot::Receiver<()>) {
        let mut attempt = 0_u32;
        let mut opened_once = false;
        loop {
            // A reconnect loses the frames of the previous connection; the
            // clients resync instead of pretending the stream was continuous.
            if opened_once {
                let _ = self
                    .hub
                    .publish(&subject, SSE_RESYNC_EVENT, Map::new())
                    .await;
            }
            match self.tokens.access_token(&subject).await {
                AccessTokenOutcome::Token(token) => {
                    if let Ok(mut connection) = self.upstream.open(&token).await {
                        opened_once = true;
                        attempt = 0;
                        loop {
                            tokio::select! {
                                _ = &mut cancel => {
                                    self.finish(&subject, true);
                                    return;
                                }
                                item = connection.frames.recv() => {
                                    match item {
                                        Some(Ok(frame)) => {
                                            if !self.forward(&subject, &frame).await {
                                                break;
                                            }
                                        }
                                        Some(Err(_)) | None => break,
                                    }
                                }
                            }
                        }
                    }
                }
                AccessTokenOutcome::Unauthenticated => {
                    // The session is gone: tell live pages to drop their view,
                    // then stop. Their next data request answers `401`.
                    let _ = self
                        .hub
                        .publish(&subject, SSE_RESYNC_EVENT, Map::new())
                        .await;
                    self.finish(&subject, false);
                    return;
                }
                AccessTokenOutcome::Unavailable => {}
            }
            attempt = attempt.saturating_add(1);
            let delay = retry_delay(attempt, self.retry_start, self.retry_max);
            tokio::select! {
                _ = &mut cancel => {
                    self.finish(&subject, true);
                    return;
                }
                _ = tokio::time::sleep(delay) => {}
            }
        }
    }

    /// Republishes one upstream frame; `false` means the cursor could not be
    /// allocated (the stream must reconnect and resync).
    async fn forward(&self, subject: &str, frame: &UpstreamFrame) -> bool {
        let Ok(serde_json::Value::Object(data)) =
            serde_json::from_str::<serde_json::Value>(&frame.data)
        else {
            // A frame the shell cannot carry is dropped; the stream stays open.
            return true;
        };
        self.hub.publish(subject, &frame.event, data).await.is_ok()
    }

    /// Marks the subscription stopped; respawns only when a detach/attach race
    /// left a connection waiting for a fresh task.
    fn finish(self: &Arc<Self>, subject: &str, respawn: bool) {
        {
            let mut entries = self
                .entries
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let Some(entry) = entries.get_mut(subject) else {
                return;
            };
            entry.running = false;
            entry.cancel = None;
            if entry.subscribers == 0 {
                entries.remove(subject);
                return;
            }
            if !respawn {
                return;
            }
        }
        self.spawn(subject);
    }
}

/// One browser connection's registration; dropping it releases the refcount.
pub struct SseAttachmentLease {
    supervisor: Arc<SseSupervisor>,
    subject: String,
}

impl std::fmt::Debug for SseAttachmentLease {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SseAttachmentLease")
            .field("subject_len", &self.subject.len())
            .finish()
    }
}

impl Drop for SseAttachmentLease {
    fn drop(&mut self) {
        self.supervisor.detach(&self.subject);
    }
}

fn retry_delay(attempt: u32, start: Duration, max: Duration) -> Duration {
    let factor = 1_u32
        .checked_shl(attempt.saturating_sub(1).min(16))
        .unwrap_or(u32::MAX);
    start.saturating_mul(factor).min(max)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use tokio::sync::mpsc;

    use super::*;
    use crate::sessions::{MemorySessions, SessionTokens};
    use crate::sse_upstream::{SseUpstreamConnection, SseUpstreamError, SseUpstreamFuture};

    type UpstreamSender = mpsc::Sender<Result<UpstreamFrame, SseUpstreamError>>;

    #[derive(Default)]
    struct FakeUpstream {
        opens: Mutex<Vec<UpstreamSender>>,
    }

    impl FakeUpstream {
        fn count(&self) -> usize {
            self.opens.lock().expect("opens").len()
        }

        fn sender(&self, index: usize) -> UpstreamSender {
            self.opens.lock().expect("opens")[index].clone()
        }

        fn close(&self, index: usize) {
            self.opens.lock().expect("opens").remove(index);
        }
    }

    impl SseUpstream for FakeUpstream {
        fn open<'a>(&'a self, _access_token: &'a str) -> SseUpstreamFuture<'a> {
            Box::pin(async move {
                let (sender, frames) = mpsc::channel(4);
                self.opens.lock().expect("opens").push(sender);
                Ok(SseUpstreamConnection { frames })
            })
        }
    }

    fn frame(event: &str, data: &str) -> UpstreamFrame {
        UpstreamFrame {
            event: event.to_string(),
            data: data.to_string(),
        }
    }

    fn supervisor_with(
        session: Option<&str>,
    ) -> (Arc<SseSupervisor>, Arc<SseHub>, Arc<FakeUpstream>, String) {
        let hub = Arc::new(SseHub::new());
        let upstream = Arc::new(FakeUpstream::default());
        let sessions = Arc::new(MemorySessions::new());
        let id = session.map_or_else(String::new, |_| {
            sessions.insert_new(SessionTokens {
                access_token: "access".to_string(),
                refresh_token: String::new(),
                expires_at: crate::service_jwt::unix_now() + 600,
            })
        });
        let supervisor = SseSupervisor::with_retry(
            Arc::clone(&hub),
            Arc::clone(&upstream) as Arc<dyn SseUpstream>,
            TokenResolver::new(sessions, None),
            Duration::from_millis(5),
            Duration::from_millis(20),
        );
        (supervisor, hub, upstream, id)
    }

    async fn wait_for(mut condition: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !condition() {
            assert!(Instant::now() < deadline, "condition did not become true");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    #[tokio::test]
    async fn one_subscription_is_shared_and_frames_reach_the_hub() {
        let (supervisor, hub, upstream, id) = supervisor_with(Some("s"));
        let (_subscription, mut live) = hub.open(&id, None).await;
        let first = supervisor.attach(&id);
        let second = supervisor.attach(&id);
        wait_for(|| upstream.count() == 1).await;
        assert_eq!(upstream.count(), 1, "one upstream per session");

        upstream
            .sender(0)
            .send(Ok(frame("message", r#"{"conversationUuid":"c"}"#)))
            .await
            .expect("send");
        let envelope = tokio::time::timeout(Duration::from_secs(1), live.recv())
            .await
            .expect("frame")
            .expect("envelope");
        assert_eq!(envelope.event.as_str(), "message");
        assert_eq!(envelope.event_id, 1);

        // An upstream reconnect cannot replay its own frames: clients resync.
        upstream.close(0);
        let resync = tokio::time::timeout(Duration::from_secs(1), live.recv())
            .await
            .expect("resync")
            .expect("envelope");
        assert_eq!(resync.event.as_str(), SSE_RESYNC_EVENT);
        wait_for(|| upstream.count() == 1).await;
        drop(first);
        drop(second);
    }

    #[tokio::test]
    async fn the_last_attachment_cancels_the_upstream_subscription() {
        let (supervisor, hub, upstream, id) = supervisor_with(Some("s"));
        let (_subscription, mut live) = hub.open(&id, None).await;
        let first = supervisor.attach(&id);
        let second = supervisor.attach(&id);
        wait_for(|| upstream.count() == 1).await;
        drop(first);
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(upstream.count(), 1, "the remaining tab keeps the stream");
        let sender = upstream.sender(0);
        drop(second);
        wait_for(|| sender.is_closed()).await;
        assert!(
            live.try_recv().is_err(),
            "a cancelled stream publishes nothing"
        );
        let third = supervisor.attach(&id);
        wait_for(|| upstream.count() == 2).await;
        drop(third);
    }

    #[tokio::test]
    async fn a_dead_session_resyncs_and_stops() {
        let (_supervisor, hub, upstream, id) = supervisor_with(Some("s"));
        let empty = Arc::new(MemorySessions::new());
        let supervisor = SseSupervisor::with_retry(
            Arc::clone(&hub),
            Arc::clone(&upstream) as Arc<dyn SseUpstream>,
            TokenResolver::new(empty, None),
            Duration::from_millis(5),
            Duration::from_millis(20),
        );
        let (_subscription, mut live) = hub.open(&id, None).await;
        let attachment = supervisor.attach(&id);
        let resync = tokio::time::timeout(Duration::from_secs(1), live.recv())
            .await
            .expect("resync")
            .expect("envelope");
        assert_eq!(resync.event.as_str(), SSE_RESYNC_EVENT);
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(upstream.count(), 0, "no token, no upstream stream");
        drop(attachment);
    }

    #[test]
    fn retry_backoff_is_exponential_and_bounded() {
        let start = Duration::from_millis(500);
        let max = Duration::from_secs(30);
        assert_eq!(retry_delay(1, start, max), start);
        assert_eq!(retry_delay(2, start, max), start * 2);
        assert_eq!(retry_delay(3, start, max), start * 4);
        assert_eq!(retry_delay(100, start, max), max);
    }
}
