//! Shell SSE proxy substrate: framing, per-user replay window, cursor/resync and
//! connection caps (W7a3, `budgets.md` SSE row, `next_architecture.md` §9.2).
//!
//! The shell is the only browser-facing SSE edge. Upstream frames arrive as the
//! generated [`SseEnvelope`]: `event_id` is the `Last-Event-ID` cursor, the event
//! name is carried as the SSE `event` field and `retry_ms`, when present, as the
//! `retry` field. Resync is an event, not a different envelope: a cursor outside
//! the replay window produces one `resync` frame and the client refetches state.
//!
//! Caps come from [`budgets.md`](../../../../documents/perf/budgets.md): a replay
//! window of [`SSE_RING_MAX_EVENTS`] events / [`SSE_RING_MAX_BYTES`] bytes per
//! user, [`SSE_MAX_CONNECTIONS_PER_USER`] and [`SSE_MAX_CONNECTIONS_PER_IP`]
//! concurrent connections. With a shared bus the **bus allocates the cursor**, so
//! `event_id` stays monotonic across shell instances; without one the hub keeps a
//! local counter. The browser-facing route, the upstream SSE transport and the
//! multi-instance trigger decision are live-stack work; this module owns the
//! state machine and its ports, including the Redis bus.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::StatusCode;
use redis::aio::ConnectionManager;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio::sync::broadcast;

use crate::shell_contract::{SseEnvelope, SseEnvelopeEvent};

/// Replay window per user, events (`budgets.md`).
pub const SSE_RING_MAX_EVENTS: usize = 256;

/// Replay window per user, payload bytes (`budgets.md`).
pub const SSE_RING_MAX_BYTES: usize = 256 * 1024;

/// Concurrent SSE connections per user (`budgets.md`).
pub const SSE_MAX_CONNECTIONS_PER_USER: usize = 4;

/// Concurrent SSE connections per IP (`budgets.md`).
pub const SSE_MAX_CONNECTIONS_PER_IP: usize = 32;

/// Event name the shell emits when the cursor cannot be replayed.
pub const SSE_RESYNC_EVENT: &str = "resync";

/// Live frames buffered per user between a publish and one connection's read.
///
/// A slow browser connection that falls further behind loses the frame and the
/// stream has to reconnect (the replay window then answers with `resync`), so the
/// buffer bounds memory instead of growing for one stalled socket.
pub const SSE_LIVE_BUFFER: usize = 64;

/// Boxed bus future.
pub type SseBusFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Limits applied to one hub.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SseLimits {
    /// Replay window length in events.
    pub max_events: usize,
    /// Replay window length in payload bytes.
    pub max_bytes: usize,
    /// Concurrent connections per user.
    pub max_connections_per_user: usize,
    /// Concurrent connections per IP.
    pub max_connections_per_ip: usize,
}

impl Default for SseLimits {
    fn default() -> Self {
        Self {
            max_events: SSE_RING_MAX_EVENTS,
            max_bytes: SSE_RING_MAX_BYTES,
            max_connections_per_user: SSE_MAX_CONNECTIONS_PER_USER,
            max_connections_per_ip: SSE_MAX_CONNECTIONS_PER_IP,
        }
    }
}

/// Hub failure. Connection limits map to `429`; invalid local input is a server
/// error.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum SseError {
    /// The event name is not a plain token (framing injection guard).
    #[error("sse event name is not a plain token")]
    InvalidEvent,
    /// One event exceeds the replay window by itself.
    #[error("sse event is {actual} bytes, the replay window holds {limit}")]
    EventTooLarge {
        /// Window limit.
        limit: usize,
        /// Event payload size.
        actual: usize,
    },
    /// A connection cap is reached.
    #[error("sse connection limit reached for {scope}")]
    ConnectionLimit {
        /// `user` or `ip`.
        scope: &'static str,
    },
    /// The shared bus is configured but unavailable: the cursor cannot be
    /// allocated safely, so the stream must close and the client resyncs.
    #[error(transparent)]
    Bus(#[from] SseBusError),
}

impl SseError {
    /// HTTP status for the rejection.
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        match self {
            Self::ConnectionLimit { .. } => StatusCode::TOO_MANY_REQUESTS,
            Self::Bus(_) => StatusCode::SERVICE_UNAVAILABLE,
            Self::InvalidEvent | Self::EventTooLarge { .. } => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

/// Why the shell tells the client to resync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResyncReason {
    /// This instance has no history for the user.
    NoHistory,
    /// The cursor is older than the retained replay window.
    CursorOutsideWindow,
    /// The cursor is ahead of this instance's counter.
    CursorAhead,
    /// The shared bus no longer retains the cursor.
    BusWindowExceeded,
    /// The shared bus could not be read.
    BusUnavailable,
}

/// Result of a subscribe attempt.
#[derive(Debug, Clone)]
pub enum SseSubscription {
    /// Nothing to replay; the stream continues from `cursor`.
    Live {
        /// Current cursor.
        cursor: u64,
    },
    /// Replay these frames in order, then continue live.
    Replay {
        /// Retained frames after the client cursor.
        frames: Vec<SseEnvelope>,
        /// Cursor after the last replayed frame.
        cursor: u64,
    },
    /// Send the resync frame; the client refetches its state.
    Resync {
        /// Envelope carrying the `resync` event.
        frame: SseEnvelope,
        /// Cursor the client should resume from.
        cursor: u64,
        /// Why history is unavailable.
        reason: ResyncReason,
    },
}

/// Outcome of one publish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishReport {
    /// Assigned cursor.
    pub event_id: u64,
    /// Whether the cursor came from the shared bus (multi-instance) instead of
    /// this instance's local counter.
    pub shared_cursor: bool,
}

/// One user's replay window and live fan-out channel.
struct UserStream {
    next_event_id: u64,
    ring: VecDeque<SseEnvelope>,
    ring_bytes: usize,
    live: broadcast::Sender<SseEnvelope>,
}

impl UserStream {
    fn new() -> Self {
        let (live, _) = broadcast::channel(SSE_LIVE_BUFFER);
        Self {
            next_event_id: 0,
            ring: VecDeque::new(),
            ring_bytes: 0,
            live,
        }
    }

    fn push(&mut self, envelope: SseEnvelope, bytes: usize, limits: SseLimits) {
        self.ring.push_back(envelope);
        self.ring_bytes = self.ring_bytes.saturating_add(bytes);
        while self.ring.len() > limits.max_events || self.ring_bytes > limits.max_bytes {
            let Some(evicted) = self.ring.pop_front() else {
                break;
            };
            self.ring_bytes = self.ring_bytes.saturating_sub(envelope_bytes(&evicted));
        }
    }
}

#[derive(Debug, Default)]
struct Connections {
    per_user: HashMap<String, usize>,
    per_ip: HashMap<String, usize>,
}

/// Per-user SSE hub with a local replay window and an optional shared bus.
pub struct SseHub {
    limits: SseLimits,
    bus: Option<Arc<dyn SseBus>>,
    streams: Mutex<HashMap<String, UserStream>>,
    connections: Mutex<Connections>,
}

impl SseHub {
    /// Single-instance hub with the budget limits.
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(SseLimits::default())
    }

    /// Hub with explicit limits (tests, profiles).
    #[must_use]
    pub fn with_limits(limits: SseLimits) -> Self {
        Self {
            limits,
            bus: None,
            streams: Mutex::new(HashMap::new()),
            connections: Mutex::new(Connections::default()),
        }
    }

    /// Attaches a shared bus for multi-instance replay.
    ///
    /// The bus owns the cursor and the replay window: local event ids are not
    /// comparable across instances, so a bus-backed hub neither invents ids nor
    /// serves replays from its local ring.
    #[must_use]
    pub fn with_bus(mut self, bus: Arc<dyn SseBus>) -> Self {
        self.bus = Some(bus);
        self
    }

    /// Limits in force.
    #[must_use]
    pub const fn limits(&self) -> SseLimits {
        self.limits
    }

    /// Publishes one event for `user`.
    ///
    /// Without a shared bus the hub assigns the cursor locally. With a bus the
    /// cursor is allocated by the bus (`INCR` in Redis), so cursors stay globally
    /// monotonic across shell instances; if the bus is unavailable the publish
    /// fails and the stream closes — the client reconnects and resyncs.
    ///
    /// # Errors
    ///
    /// Returns [`SseError::InvalidEvent`] for a malformed event name,
    /// [`SseError::EventTooLarge`] when the frame cannot fit the window, and
    /// [`SseError::Bus`] when the shared cursor cannot be allocated.
    pub async fn publish(
        &self,
        user: &str,
        event: &str,
        data: Map<String, Value>,
    ) -> Result<PublishReport, SseError> {
        let name = event_name(event)?;
        let probe = SseEnvelope {
            data,
            event: name,
            event_id: 0,
            retry_ms: None,
        };
        let bytes = envelope_bytes(&probe);
        if bytes > self.limits.max_bytes {
            return Err(SseError::EventTooLarge {
                limit: self.limits.max_bytes,
                actual: bytes,
            });
        }
        if let Some(bus) = &self.bus {
            let envelope = bus.publish(user, probe.event.as_str(), probe.data).await?;
            // The bus owns replay; local connections still need the live frame.
            self.broadcast(user, &envelope);
            return Ok(PublishReport {
                event_id: envelope.event_id,
                shared_cursor: true,
            });
        }
        let envelope = {
            let mut streams = self
                .streams
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let stream = streams
                .entry(user.to_string())
                .or_insert_with(UserStream::new);
            stream.next_event_id = stream.next_event_id.saturating_add(1);
            let mut envelope = probe;
            envelope.event_id = stream.next_event_id;
            stream.push(envelope.clone(), bytes, self.limits);
            let _ = stream.live.send(envelope.clone());
            envelope
        };
        Ok(PublishReport {
            event_id: envelope.event_id,
            shared_cursor: false,
        })
    }

    /// Sends one already-cursored frame to this instance's live connections.
    ///
    /// A user with no local receiver is not materialised: with a shared bus the
    /// replay window lives in the bus, and an entry created here would never be
    /// released.
    fn broadcast(&self, user: &str, envelope: &SseEnvelope) {
        let streams = self
            .streams
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(stream) = streams.get(user) {
            let _ = stream.live.send(envelope.clone());
        }
    }

    /// Drops the user entry after the last connection is gone.
    ///
    /// Without a bus the entry is the local replay window, so a reconnect that
    /// still carries a cursor gets `resync` instead of a stale replay. With a bus
    /// the bus keeps history; the local entry only held the live channel.
    pub fn release(&self, user: &str) {
        let mut streams = self
            .streams
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if streams
            .get(user)
            .is_some_and(|stream| stream.live.receiver_count() == 0)
        {
            streams.remove(user);
        }
    }

    /// Resolves the frames a (re)connecting client must receive.
    ///
    /// `None` means a fresh stream: no history is replayed, the client already
    /// has its snapshot. With a shared bus the bus is the only source of truth:
    /// local counters from different instances are not comparable.
    pub async fn subscribe(&self, user: &str, last_event_id: Option<u64>) -> SseSubscription {
        self.open(user, last_event_id).await.0
    }

    /// Resolves the replay frames and registers the live channel in one step.
    ///
    /// The receiver is created under the same lock that reads the cursor, so a
    /// frame published between the replay snapshot and the first read is
    /// delivered exactly once: it is either in the ring or in the channel. With
    /// a shared bus the replay snapshot is read after the channel is registered,
    /// so a frame can appear in both places; the edge stream keeps a cursor and
    /// drops anything at or below what it already sent.
    pub async fn open(
        &self,
        user: &str,
        last_event_id: Option<u64>,
    ) -> (SseSubscription, broadcast::Receiver<SseEnvelope>) {
        let (receiver, local) = {
            let mut streams = self
                .streams
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let stream = streams
                .entry(user.to_string())
                .or_insert_with(UserStream::new);
            (
                stream.live.subscribe(),
                (
                    stream.next_event_id,
                    stream.ring.iter().cloned().collect::<Vec<_>>(),
                ),
            )
        };
        let subscription = if let Some(bus) = &self.bus {
            match bus.replay(user).await {
                Ok(replay) => match last_event_id {
                    None | Some(0) => SseSubscription::Live {
                        cursor: replay.latest_event_id,
                    },
                    Some(last) => subscription_from_bus(&replay, last, self.limits),
                },
                Err(_) => resync(0, ResyncReason::BusUnavailable),
            }
        } else {
            subscription_from_local(local, last_event_id, self.limits)
        };
        (subscription, receiver)
    }

    /// Opens a connection slot; the guard releases it on drop.
    ///
    /// The guard also drops the user's replay entry once its last live receiver
    /// is gone, so an idle chat tab leaves no cursor window behind.
    ///
    /// # Errors
    ///
    /// Returns [`SseError::ConnectionLimit`] when the user or IP cap is reached.
    pub fn try_open_connection(
        self: &Arc<Self>,
        user: &str,
        ip: &str,
    ) -> Result<SseConnectionGuard, SseError> {
        let mut connections = self
            .connections
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let user_count = connections.per_user.get(user).copied().unwrap_or(0);
        if user_count >= self.limits.max_connections_per_user {
            return Err(SseError::ConnectionLimit { scope: "user" });
        }
        let ip_count = connections.per_ip.get(ip).copied().unwrap_or(0);
        if ip_count >= self.limits.max_connections_per_ip {
            return Err(SseError::ConnectionLimit { scope: "ip" });
        }
        connections
            .per_user
            .insert(user.to_string(), user_count + 1);
        connections.per_ip.insert(ip.to_string(), ip_count + 1);
        Ok(SseConnectionGuard {
            hub: Arc::clone(self),
            user: user.to_string(),
            ip: ip.to_string(),
        })
    }
}

impl Default for SseHub {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for SseHub {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SseHub")
            .field("limits", &self.limits)
            .field("shared_bus", &self.bus.is_some())
            .finish_non_exhaustive()
    }
}

/// RAII connection slot.
#[derive(Debug)]
pub struct SseConnectionGuard {
    hub: Arc<SseHub>,
    user: String,
    ip: String,
}

impl Drop for SseConnectionGuard {
    fn drop(&mut self) {
        {
            let mut connections = self
                .hub
                .connections
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            release(&mut connections.per_user, &self.user);
            release(&mut connections.per_ip, &self.ip);
        }
        self.hub.release(&self.user);
    }
}

/// Local replay decision for one cursor.
fn subscription_from_local(
    local: (u64, Vec<SseEnvelope>),
    last_event_id: Option<u64>,
    limits: SseLimits,
) -> SseSubscription {
    let (cursor, ring) = local;
    let Some(last) = last_event_id else {
        return SseSubscription::Live { cursor };
    };
    if last == cursor {
        return SseSubscription::Live { cursor };
    }
    if ring.is_empty() {
        // No history for this subject at all (never published, or the entry was
        // released with its last connection): any cursor has to resync.
        return resync(cursor, ResyncReason::NoHistory);
    }
    if last > cursor {
        return resync(cursor, ResyncReason::CursorAhead);
    }
    match replay_from(&ring, last, cursor, limits) {
        Some(frames) if frames.is_empty() => SseSubscription::Live { cursor },
        Some(frames) => SseSubscription::Replay { frames, cursor },
        None => resync(cursor, ResyncReason::CursorOutsideWindow),
    }
}

fn release(map: &mut HashMap<String, usize>, key: &str) {
    if let Some(count) = map.get_mut(key) {
        *count = count.saturating_sub(1);
        if *count == 0 {
            map.remove(key);
        }
    }
}

fn resync(cursor: u64, reason: ResyncReason) -> SseSubscription {
    SseSubscription::Resync {
        frame: SseEnvelope {
            data: Map::new(),
            event: event_name(SSE_RESYNC_EVENT).expect("resync is a plain token"),
            event_id: cursor,
            retry_ms: None,
        },
        cursor,
        reason,
    }
}

fn replay_from(
    ring: &[SseEnvelope],
    last: u64,
    cursor: u64,
    limits: SseLimits,
) -> Option<Vec<SseEnvelope>> {
    let frames: Vec<SseEnvelope> = ring
        .iter()
        .filter(|envelope| envelope.event_id > last)
        .cloned()
        .collect();
    if frames.is_empty() {
        return (last == cursor).then(Vec::new);
    }
    let oldest = ring.first()?.event_id;
    if last.saturating_add(1) < oldest {
        return None;
    }
    let bytes: usize = frames.iter().map(envelope_bytes).sum();
    if frames.len() > limits.max_events
        || bytes > limits.max_bytes
        || frames
            .first()
            .is_some_and(|frame| frame.event_id != last.saturating_add(1))
        || frames.last().is_some_and(|frame| frame.event_id != cursor)
    {
        return None;
    }
    Some(frames)
}

fn subscription_from_bus(replay: &SseReplay, last: u64, limits: SseLimits) -> SseSubscription {
    if last > replay.latest_event_id {
        return resync(replay.latest_event_id, ResyncReason::CursorAhead);
    }
    match replay_from(&replay.events, last, replay.latest_event_id, limits) {
        Some(frames) if frames.is_empty() => SseSubscription::Live {
            cursor: replay.latest_event_id,
        },
        Some(frames) => SseSubscription::Replay {
            frames,
            cursor: replay.latest_event_id,
        },
        None => resync(replay.latest_event_id, ResyncReason::BusWindowExceeded),
    }
}

/// Encodes one envelope as an SSE frame.
///
/// # Errors
///
/// Returns [`SseError::InvalidEvent`] when the event name is not a plain token
/// (a newline there would inject extra fields).
pub fn encode_frame(envelope: &SseEnvelope) -> Result<String, SseError> {
    let name = event_name(envelope.event.as_str())?;
    let data = serde_json::to_string(&envelope.data).map_err(|_| SseError::InvalidEvent)?;
    let mut frame = format!("id: {}\nevent: {}\n", envelope.event_id, name.as_str());
    if let Some(retry_ms) = envelope.retry_ms {
        frame.push_str(&format!("retry: {retry_ms}\n"));
    }
    frame.push_str(&format!("data: {data}\n\n"));
    Ok(frame)
}

fn event_name(event: &str) -> Result<SseEnvelopeEvent, SseError> {
    if event.is_empty()
        || !event
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
    {
        return Err(SseError::InvalidEvent);
    }
    SseEnvelopeEvent::try_from(event.to_string()).map_err(|_| SseError::InvalidEvent)
}

fn envelope_bytes(envelope: &SseEnvelope) -> usize {
    serde_json::to_vec(&envelope.data)
        .map(|payload| payload.len() + envelope.event.as_str().len())
        .unwrap_or(usize::MAX)
}

/// Replay answer from the shared bus: the whole retained window.
#[derive(Debug, Clone)]
pub struct SseReplay {
    /// Retained events in ascending cursor order.
    pub events: Vec<SseEnvelope>,
    /// Last cursor the bus knows about (`0` when empty).
    pub latest_event_id: u64,
}

/// Shared bus for >1 shell instance.
///
/// The bus owns the cursor: with several instances a per-process counter would
/// produce duplicate `event_id`s, so `publish` allocates the global id.
pub trait SseBus: Send + Sync {
    /// Allocates the next global cursor for `user` and stores the frame.
    /// `event` is already a plain token (the hub validates it).
    fn publish<'a>(
        &'a self,
        user: &'a str,
        event: &'a str,
        data: Map<String, Value>,
    ) -> SseBusFuture<'a, Result<SseEnvelope, SseBusError>>;

    /// Reads the shared replay window for `user`.
    fn replay<'a>(&'a self, user: &'a str) -> SseBusFuture<'a, Result<SseReplay, SseBusError>>;
}

/// Bus failure.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum SseBusError {
    /// The bus is unreachable or misconfigured.
    #[error("sse bus unavailable: {0}")]
    Unavailable(String),
    /// A retained frame is not a valid envelope.
    #[error("sse bus carries a corrupt frame")]
    Corrupt,
    /// The event name is not a plain token.
    #[error("sse bus event name is not a plain token")]
    InvalidEvent,
    /// One frame exceeds the shared window by itself.
    #[error("sse bus frame is {actual} bytes, the window holds {limit}")]
    TooLarge {
        /// Window limit.
        limit: usize,
        /// Frame size.
        actual: usize,
    },
}

/// Redis-backed replay window (multi-instance trigger in `budgets.md`).
///
/// The window keeps both caps and a configurable TTL: the replay lifetime is an
/// operational decision, so it is a constructor argument, not a constant here.
/// The event list expires with `replay_ttl`; the per-user sequence key stays
/// persistent so cursors never restart and a trimmed window always resyncs
/// instead of replaying duplicate ids. Key count per active user is therefore a
/// provisioning concern (infrastructure/Redis HA residual).
pub struct RedisSseBus {
    manager: ConnectionManager,
    prefix: String,
    replay_ttl: Duration,
    limits: SseLimits,
}

impl RedisSseBus {
    /// Connects to `url` (e.g. `redis://127.0.0.1:6379/0`).
    ///
    /// # Errors
    ///
    /// Returns [`SseBusError::Unavailable`] for a malformed URL, an empty prefix
    /// or an unreachable server.
    pub async fn connect(
        url: &str,
        prefix: &str,
        replay_ttl: Duration,
        limits: SseLimits,
    ) -> Result<Self, SseBusError> {
        if prefix.is_empty() || prefix.chars().any(char::is_whitespace) {
            return Err(SseBusError::Unavailable("invalid key prefix".to_string()));
        }
        let client = redis::Client::open(url).map_err(map_redis_error)?;
        let manager = client
            .get_connection_manager()
            .await
            .map_err(map_redis_error)?;
        Ok(Self {
            manager,
            prefix: prefix.to_string(),
            replay_ttl,
            limits,
        })
    }

    fn key(&self, user: &str) -> String {
        let digest = Sha256::digest(user.as_bytes());
        format!(
            "{}:sse:{}",
            self.prefix,
            data_encoding::HEXLOWER.encode(&digest)
        )
    }
}

impl std::fmt::Debug for RedisSseBus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RedisSseBus")
            .field("prefix", &self.prefix)
            .field("replay_ttl", &self.replay_ttl)
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl SseBus for RedisSseBus {
    fn publish<'a>(
        &'a self,
        user: &'a str,
        event: &'a str,
        data: Map<String, Value>,
    ) -> SseBusFuture<'a, Result<SseEnvelope, SseBusError>> {
        Box::pin(async move {
            let key = self.key(user);
            let sequence_key = format!("{key}:seq");
            let name = event_name(event).map_err(|_| SseBusError::InvalidEvent)?;
            let probe = SseEnvelope {
                data,
                event: name,
                event_id: 0,
                retry_ms: None,
            };
            let size = envelope_bytes(&probe);
            if size > self.limits.max_bytes {
                return Err(SseBusError::TooLarge {
                    limit: self.limits.max_bytes,
                    actual: size,
                });
            }
            let mut connection = self.manager.clone();
            let allocated: i64 = redis::cmd("INCR")
                .arg(&sequence_key)
                .query_async(&mut connection)
                .await
                .map_err(map_redis_error)?;
            let event_id = u64::try_from(allocated)
                .map_err(|_| SseBusError::Unavailable("sse cursor overflow".to_string()))?;
            let mut envelope = probe;
            envelope.event_id = event_id;
            let encoded = serde_json::to_string(&envelope).map_err(|_| SseBusError::Corrupt)?;
            redis::cmd("RPUSH")
                .arg(&key)
                .arg(encoded)
                .query_async::<i64>(&mut connection)
                .await
                .map_err(map_redis_error)?;
            let retained: Vec<String> = redis::cmd("LRANGE")
                .arg(&key)
                .arg(0)
                .arg(-1)
                .query_async(&mut connection)
                .await
                .map_err(map_redis_error)?;
            let mut keep = 0_usize;
            let mut bytes = 0_usize;
            for encoded in retained.iter().rev() {
                let frame: SseEnvelope =
                    serde_json::from_str(encoded).map_err(|_| SseBusError::Corrupt)?;
                let size = envelope_bytes(&frame);
                if keep + 1 > self.limits.max_events || bytes + size > self.limits.max_bytes {
                    break;
                }
                keep += 1;
                bytes += size;
            }
            let start = retained.len().saturating_sub(keep) as i64;
            let _: String = redis::cmd("LTRIM")
                .arg(&key)
                .arg(start)
                .arg(-1)
                .query_async(&mut connection)
                .await
                .map_err(map_redis_error)?;
            let _: i64 = redis::cmd("PEXPIRE")
                .arg(&key)
                .arg(ttl_millis(self.replay_ttl))
                .query_async(&mut connection)
                .await
                .map_err(map_redis_error)?;
            Ok(envelope)
        })
    }

    fn replay<'a>(&'a self, user: &'a str) -> SseBusFuture<'a, Result<SseReplay, SseBusError>> {
        Box::pin(async move {
            let key = self.key(user);
            let mut connection = self.manager.clone();
            let retained: Vec<String> = redis::cmd("LRANGE")
                .arg(&key)
                .arg(0)
                .arg(-1)
                .query_async(&mut connection)
                .await
                .map_err(map_redis_error)?;
            let mut events = Vec::with_capacity(retained.len());
            for encoded in retained {
                events.push(
                    serde_json::from_str::<SseEnvelope>(&encoded)
                        .map_err(|_| SseBusError::Corrupt)?,
                );
            }
            let sequence_key = format!("{key}:seq");
            let raw: Option<String> = redis::cmd("GET")
                .arg(&sequence_key)
                .query_async(&mut connection)
                .await
                .map_err(map_redis_error)?;
            let sequence = raw.and_then(|value| value.parse::<u64>().ok()).unwrap_or(0);
            let latest_event_id = events
                .last()
                .map(|event| event.event_id)
                .unwrap_or(0)
                .max(sequence);
            Ok(SseReplay {
                events,
                latest_event_id,
            })
        })
    }
}

fn ttl_millis(ttl: Duration) -> u64 {
    u64::try_from(ttl.as_millis()).unwrap_or(u64::MAX).max(1)
}

fn map_redis_error(error: redis::RedisError) -> SseBusError {
    // `kind` is a category; the raw error can echo the connection URL.
    SseBusError::Unavailable(format!("{:?}", error.kind()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(value: &str) -> Map<String, Value> {
        let mut map = Map::new();
        map.insert("text".to_string(), Value::String(value.to_string()));
        map
    }

    fn small_limits(max_events: usize, max_bytes: usize) -> SseLimits {
        SseLimits {
            max_events,
            max_bytes,
            ..SseLimits::default()
        }
    }

    fn assert_live(subscription: &SseSubscription, cursor: u64) {
        match subscription {
            SseSubscription::Live { cursor: actual } => assert_eq!(*actual, cursor),
            other => panic!("expected live {cursor}, got {other:?}"),
        }
    }

    fn assert_replay(subscription: &SseSubscription, expected: &[(u64, &str)], cursor: u64) {
        match subscription {
            SseSubscription::Replay {
                frames,
                cursor: actual,
            } => {
                assert_eq!(*actual, cursor);
                assert_eq!(frames.len(), expected.len(), "{frames:?}");
                for (frame, (event_id, text)) in frames.iter().zip(expected) {
                    assert_eq!(frame.event_id, *event_id);
                    assert_eq!(
                        frame.data.get("text"),
                        Some(&Value::String((*text).to_string()))
                    );
                }
            }
            other => panic!("expected replay {expected:?}, got {other:?}"),
        }
    }

    fn assert_resync(subscription: &SseSubscription, cursor: u64, reason: ResyncReason) {
        match subscription {
            SseSubscription::Resync {
                frame,
                cursor: actual,
                reason: actual_reason,
            } => {
                assert_eq!(*actual, cursor);
                assert_eq!(*actual_reason, reason);
                assert_eq!(frame.event.as_str(), SSE_RESYNC_EVENT);
                assert_eq!(frame.event_id, cursor);
                assert!(frame.data.is_empty());
            }
            other => panic!("expected resync {reason:?}, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn frames_carry_id_event_retry_and_data() {
        let hub = SseHub::new();
        hub.publish("u1", "message.new", data("hi"))
            .await
            .expect("p1");
        let report = hub
            .publish("u1", "presence.update", Map::new())
            .await
            .expect("p2");
        assert_eq!(report.event_id, 2);
        assert!(!report.shared_cursor);

        let mut envelope = SseEnvelope {
            data: data("hi"),
            event: event_name("message.new").expect("event"),
            event_id: 7,
            retry_ms: Some(1_500),
        };
        assert_eq!(
            encode_frame(&envelope).expect("frame"),
            "id: 7\nevent: message.new\nretry: 1500\ndata: {\"text\":\"hi\"}\n\n"
        );
        envelope.retry_ms = None;
        assert_eq!(
            encode_frame(&envelope).expect("frame"),
            "id: 7\nevent: message.new\ndata: {\"text\":\"hi\"}\n\n"
        );
        envelope.data.insert(
            "text".to_string(),
            Value::String("line\nbreak \"quoted\"".to_string()),
        );
        let frame = encode_frame(&envelope).expect("frame");
        assert_eq!(frame.matches("\ndata: ").count(), 1);
        assert!(frame.ends_with("\n\n"));
        assert!(frame.contains("line\\nbreak \\\"quoted\\\""));
    }

    #[tokio::test]
    async fn event_names_reject_framing_injection() {
        let hub = SseHub::new();
        for event in ["", "bad\nid: 1", "bad event", "bad:event"] {
            assert_eq!(
                hub.publish("u1", event, Map::new()).await,
                Err(SseError::InvalidEvent),
                "{event:?}"
            );
        }
        assert_eq!(
            SseError::InvalidEvent.status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }

    #[tokio::test]
    async fn publish_assigns_monotonic_cursors_per_user() {
        let hub = SseHub::new();
        assert_eq!(
            hub.publish("a", "e", Map::new())
                .await
                .expect("a1")
                .event_id,
            1
        );
        assert_eq!(
            hub.publish("a", "e", Map::new())
                .await
                .expect("a2")
                .event_id,
            2
        );
        assert_eq!(
            hub.publish("b", "e", Map::new())
                .await
                .expect("b1")
                .event_id,
            1
        );
    }

    #[tokio::test]
    async fn replay_window_evicts_by_events_and_bytes() {
        let hub = SseHub::with_limits(small_limits(2, SSE_RING_MAX_BYTES));
        for _ in 0..3 {
            hub.publish("u", "e", data("x")).await.expect("publish");
        }
        assert_resync(
            &hub.subscribe("u", Some(0)).await,
            3,
            ResyncReason::CursorOutsideWindow,
        );
        assert_replay(&hub.subscribe("u", Some(1)).await, &[(2, "x"), (3, "x")], 3);

        let hub = SseHub::with_limits(small_limits(SSE_RING_MAX_EVENTS, 40));
        hub.publish("u", "e", data("padding-padding"))
            .await
            .expect("p1");
        hub.publish("u", "e", data("padding-padding"))
            .await
            .expect("p2");
        assert_resync(
            &hub.subscribe("u", Some(0)).await,
            2,
            ResyncReason::CursorOutsideWindow,
        );
        assert_replay(
            &hub.subscribe("u", Some(1)).await,
            &[(2, "padding-padding")],
            2,
        );
    }

    #[tokio::test]
    async fn oversized_events_are_rejected() {
        let hub = SseHub::with_limits(small_limits(SSE_RING_MAX_EVENTS, 8));
        assert!(matches!(
            hub.publish("u", "e", data("far too large")).await,
            Err(SseError::EventTooLarge { limit: 8, .. })
        ));
        assert_eq!(
            SseError::EventTooLarge {
                limit: 8,
                actual: 9
            }
            .status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }

    #[tokio::test]
    async fn subscribe_reports_live_replay_and_resync() {
        let hub = SseHub::new();
        assert_live(&hub.subscribe("u", None).await, 0);
        hub.publish("u", "e", data("one")).await.expect("p1");
        hub.publish("u", "e", data("two")).await.expect("p2");
        assert_live(&hub.subscribe("u", Some(2)).await, 2);
        assert_replay(&hub.subscribe("u", Some(1)).await, &[(2, "two")], 2);
        assert_resync(
            &hub.subscribe("u", Some(3)).await,
            2,
            ResyncReason::CursorAhead,
        );
        assert_resync(
            &hub.subscribe("ghost", Some(5)).await,
            0,
            ResyncReason::NoHistory,
        );
        assert_live(&hub.subscribe("ghost", Some(0)).await, 0);
    }

    #[tokio::test]
    async fn connection_caps_are_per_user_and_per_ip() {
        let hub = Arc::new(SseHub::with_limits(SseLimits {
            max_connections_per_user: 2,
            max_connections_per_ip: 3,
            ..SseLimits::default()
        }));
        let first = hub.try_open_connection("u1", "ip-1").expect("first");
        let second = hub.try_open_connection("u1", "ip-1").expect("second");
        assert_eq!(
            hub.try_open_connection("u1", "ip-1").err(),
            Some(SseError::ConnectionLimit { scope: "user" })
        );
        let third = hub.try_open_connection("u2", "ip-1").expect("third");
        assert_eq!(
            hub.try_open_connection("u3", "ip-1").err(),
            Some(SseError::ConnectionLimit { scope: "ip" })
        );
        hub.try_open_connection("u4", "ip-2").expect("other ip");
        assert_eq!(
            SseError::ConnectionLimit { scope: "user" }.status(),
            StatusCode::TOO_MANY_REQUESTS
        );
        drop(first);
        assert!(hub.try_open_connection("u1", "ip-1").is_ok());
        drop(second);
        drop(third);
    }

    #[derive(Default)]
    struct FakeBus {
        next_event_id: Mutex<u64>,
        events: Mutex<Vec<SseEnvelope>>,
        fail_replay: Mutex<bool>,
        published: Mutex<usize>,
    }

    impl SseBus for FakeBus {
        fn publish<'a>(
            &'a self,
            _user: &'a str,
            event: &'a str,
            data: Map<String, Value>,
        ) -> SseBusFuture<'a, Result<SseEnvelope, SseBusError>> {
            Box::pin(async move {
                if *self.fail_replay.lock().expect("fail flag") {
                    return Err(SseBusError::Unavailable("down".to_string()));
                }
                let mut next = self.next_event_id.lock().expect("counter");
                *next += 1;
                let envelope = SseEnvelope {
                    data,
                    event: event_name(event).map_err(|_| SseBusError::InvalidEvent)?,
                    event_id: *next,
                    retry_ms: None,
                };
                drop(next);
                self.events.lock().expect("events").push(envelope.clone());
                *self.published.lock().expect("published") += 1;
                Ok(envelope)
            })
        }

        fn replay<'a>(
            &'a self,
            _user: &'a str,
        ) -> SseBusFuture<'a, Result<SseReplay, SseBusError>> {
            Box::pin(async move {
                if *self.fail_replay.lock().expect("fail flag") {
                    return Err(SseBusError::Unavailable("down".to_string()));
                }
                let events = self.events.lock().expect("events").clone();
                let latest_event_id = events.last().map(|event| event.event_id).unwrap_or(0);
                Ok(SseReplay {
                    events,
                    latest_event_id,
                })
            })
        }
    }

    #[tokio::test]
    async fn the_bus_recovers_history_after_a_secondary_instance_starts() {
        let bus = Arc::new(FakeBus::default());
        let primary = SseHub::new().with_bus(bus.clone());
        for value in ["one", "two", "three"] {
            let report = primary
                .publish("u", "e", data(value))
                .await
                .expect("publish");
            assert!(report.shared_cursor);
        }
        assert_eq!(*bus.published.lock().expect("published"), 3);

        let secondary = SseHub::new().with_bus(bus.clone());
        let fourth = secondary
            .publish("u", "e", data("four"))
            .await
            .expect("publish");
        assert_eq!(fourth.event_id, 4, "the bus allocates cursors globally");
        assert_replay(
            &secondary.subscribe("u", Some(1)).await,
            &[(2, "two"), (3, "three"), (4, "four")],
            4,
        );
        assert_resync(
            &secondary.subscribe("u", Some(9)).await,
            4,
            ResyncReason::CursorAhead,
        );

        *bus.fail_replay.lock().expect("fail flag") = true;
        assert!(matches!(
            secondary.publish("u", "e", data("lost")).await,
            Err(SseError::Bus(_))
        ));
        assert_eq!(
            SseError::Bus(SseBusError::Unavailable("down".to_string())).status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_resync(
            &secondary.subscribe("u", Some(1)).await,
            0,
            ResyncReason::BusUnavailable,
        );
    }

    #[tokio::test]
    async fn a_short_bus_window_forces_resync() {
        let bus = Arc::new(FakeBus::default());
        let hub = SseHub::new().with_bus(bus.clone());
        for value in ["one", "two", "three"] {
            hub.publish("u", "e", data(value)).await.expect("publish");
        }
        *bus.events.lock().expect("events") = vec![envelope(3, "e", "three")];
        let secondary = SseHub::new().with_bus(bus.clone());
        assert_resync(
            &secondary.subscribe("u", Some(1)).await,
            3,
            ResyncReason::BusWindowExceeded,
        );
    }

    #[tokio::test]
    async fn redis_bus_is_shared_when_configured() {
        let Ok(url) = std::env::var("FLORA_SSE_REDIS_URL") else {
            eprintln!(
                "FLORA_SSE_REDIS_URL not set: Redis SSE bus test skipped (dev/human residual)"
            );
            return;
        };
        let limits = SseLimits::default();
        let prefix = format!(
            "flora-test:{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        );
        let first = RedisSseBus::connect(&url, &prefix, Duration::from_secs(30), limits)
            .await
            .expect("first");
        let second = RedisSseBus::connect(&url, &prefix, Duration::from_secs(30), limits)
            .await
            .expect("second");
        let hub = SseHub::new().with_bus(Arc::new(first));
        hub.publish("redis-user", "e", data("one"))
            .await
            .expect("publish");
        hub.publish("redis-user", "e", data("two"))
            .await
            .expect("publish");
        let replay = second.replay("redis-user").await.expect("replay");
        assert_eq!(replay.latest_event_id, 2);
        assert_eq!(replay.events.len(), 2);
        assert_replay(
            &hub.subscribe("redis-user", Some(1)).await,
            &[(2, "two")],
            2,
        );
    }

    #[tokio::test]
    async fn a_live_receiver_gets_frames_published_after_open() {
        let hub = SseHub::new();
        let (subscription, mut live) = hub.open("u", None).await;
        assert_live(&subscription, 0);
        hub.publish("u", "e", data("one")).await.expect("p1");
        hub.publish("u", "e", data("two")).await.expect("p2");
        let first = live.try_recv().expect("live one");
        let second = live.try_recv().expect("live two");
        assert_eq!(first.event_id, 1);
        assert_eq!(second.event_id, 2);
        assert_eq!(
            second.data.get("text"),
            Some(&Value::String("two".to_string()))
        );
    }

    #[tokio::test]
    async fn a_replaying_connection_continues_live_without_losing_the_cursor() {
        let hub = SseHub::new();
        hub.publish("u", "e", data("one")).await.expect("p1");
        hub.publish("u", "e", data("two")).await.expect("p2");
        let (subscription, mut live) = hub.open("u", Some(1)).await;
        assert_replay(&subscription, &[(2, "two")], 2);
        hub.publish("u", "e", data("three")).await.expect("p3");
        let third = live.try_recv().expect("live three");
        assert_eq!(third.event_id, 3);
    }

    #[tokio::test]
    async fn the_last_released_connection_drops_the_replay_window() {
        let hub = Arc::new(SseHub::with_limits(SseLimits::default()));
        hub.publish("u", "e", data("one")).await.expect("p1");
        let (_subscription, live) = hub.open("u", None).await;
        let guard = hub.try_open_connection("u", "ip").expect("slot");
        // The edge stream drops the frame receiver before its guard, so the
        // guard's release sees the last receiver gone.
        drop(live);
        drop(guard);
        // The guard released the entry with its last receiver, so a cursor from
        // the closed page cannot be replayed against a stale window.
        assert_resync(
            &hub.subscribe("u", Some(1)).await,
            0,
            ResyncReason::NoHistory,
        );
    }

    #[tokio::test]
    async fn a_bus_publish_without_local_receivers_leaves_no_entry() {
        let bus = Arc::new(FakeBus::default());
        let hub = SseHub::new().with_bus(bus);
        hub.publish("u", "e", data("one")).await.expect("publish");
        assert!(
            hub.streams
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .is_empty(),
            "the bus owns replay; a local entry with no receiver must not exist"
        );
    }

    fn envelope(event_id: u64, event: &str, text: &str) -> SseEnvelope {
        SseEnvelope {
            data: data(text),
            event: event_name(event).expect("event"),
            event_id,
            retry_ms: None,
        }
    }
}
