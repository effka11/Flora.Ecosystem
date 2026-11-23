//! The I/O-free ports the core pulls every side effect through.
//!
//! `next_architecture.md` §8.1 lists the trait seams (`Transport`, `Storage`, `SecureStore`,
//! `Clock`, `Rng`, `Telemetry`, …) and fixes their direction: the core *defines* the ports and
//! *uses* them; platform adapters (`flora-client-web`, `flora-client-http`,
//! `flora-client-native`) implement them. Nothing here performs I/O — `Transport` is the single
//! `async` seam, and even it is a declaration, not an implementation.
//!
//! `Storage` is defined but deliberately unwired: `flora-client-state` gains
//! `StateStore`/`ClientStateEnvelope` in P3-4, and only then does `session.meta` persistence get
//! bound to this port. Until then the core must not write state.

use std::error::Error;
use std::future::Future;

use flora_client_state::StateKind;

use crate::error::{TransportError, TransportFailureClass};
use crate::request::SignalsRequest;

/// Wall-clock source.
///
/// Injected so the core never reads an ambient clock (`std::time::now` and friends are absent
/// by construction). Values are milliseconds since the Unix epoch or any monotonic origin — the
/// core only ever subtracts two readings.
pub trait Clock {
    /// Current time in milliseconds.
    fn now_ms(&self) -> u64;
}

/// Randomness source.
///
/// Injected so backoff jitter is reproducible: the same seed script yields the same delays, and
/// a test can prove that jitter actually consults this port rather than a hidden global RNG.
pub trait Rng {
    /// Next raw 64-bit value. The core reduces it to its jitter range on its own.
    fn next_u64(&mut self) -> u64;
}

/// Telemetry sink.
///
/// `&self` (not `&mut self`) matches a process-wide sink: the core only reports, it never keeps
/// telemetry state. Payloads carry enumerable states and durations only — never tokens or
/// message content.
pub trait Telemetry {
    /// Record one transport lifecycle or failure event.
    fn capture(&self, event: TelemetryEvent);
}

/// Why a live stream stopped being live. The vocabulary is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisconnectReason {
    /// The server closed the stream cleanly (end of body).
    Eof,
    /// The read failed; the reason classifies the retry decision.
    Failure,
}

/// Transport lifecycle and failure events reported to [`Telemetry`].
///
/// The set is the transport half of the TS telemetry surface (`telemetry/index.ts`): connect,
/// disconnect, reconnect and the terminal failure, each keyed by the connection attempt so a
/// driver can reconstruct the reconnect history.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TelemetryEvent {
    /// A connection attempt started.
    Connecting {
        /// 1-based attempt number.
        attempt: u32,
    },
    /// The stream opened and is delivering events.
    Connected {
        /// 1-based attempt number.
        attempt: u32,
    },
    /// A stream that had been open stopped, cleanly or not.
    Disconnected {
        /// Whether the server closed cleanly or the read failed.
        reason: DisconnectReason,
        /// How long the stream had been open, from [`Clock`].
        connected_for_ms: u64,
    },
    /// A retry was scheduled after the given delay.
    ReconnectScheduled {
        /// 1-based number of the next attempt.
        attempt: u32,
        /// Backoff delay before that attempt, in milliseconds.
        after_ms: u64,
        /// Whether the next attempt must resync because a live stream was lost (a real gap).
        resync: bool,
    },
    /// The failure is not retryable; no further attempt follows.
    Failed {
        /// The classification that stopped the loop.
        class: TransportFailureClass,
    },
}

/// The transport port: opens the SSE stream, once per connection attempt.
///
/// Implementations bridge their platform I/O (browser `fetch`/`EventSource`, `reqwest`, …) to
/// this shape. The core calls [`Transport::open`] exactly once per attempt and then drives
/// [`TransportStream::next_chunk`] until it yields `None` or an error.
pub trait Transport {
    /// The response handle returned by a successful [`Transport::open`].
    type Stream: TransportStream;

    /// Open the realtime signals stream.
    ///
    /// Declared as `-> impl Future` rather than `async fn` so the port does not silently promise
    /// a `Send` future: wasm adapters and single-threaded native adapters may both implement it.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the stream cannot be opened; the core classifies it
    /// with [`crate::classify`].
    fn open(
        &mut self,
        request: &SignalsRequest,
    ) -> impl Future<Output = Result<Self::Stream, TransportError>>;
}

/// The streaming half of the transport port: pulls successive body chunks.
pub trait TransportStream {
    /// Next chunk of the response body, or `None` when the server closed the stream.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the read fails mid-stream.
    fn next_chunk(&mut self) -> impl Future<Output = Result<Option<Vec<u8>>, TransportError>>;
}

/// Persistence port for client state kinds, keyed by [`StateKind`].
///
/// Defined only. `flora-client-state` has no `StateStore`/`ClientStateEnvelope` yet (P3-4), so
/// nothing in this crate binds to the port — the core must not persist `session.meta` until the
/// sealed-envelope format exists.
pub trait Storage {
    /// Error returned by the backing store.
    type Error: Error + 'static;

    /// Read the stored bytes of `kind`, or `None` when nothing is stored.
    ///
    /// # Errors
    ///
    /// Returns [`Storage::Error`] when the store cannot be read.
    fn load(&self, kind: StateKind) -> impl Future<Output = Result<Option<Vec<u8>>, Self::Error>>;

    /// Overwrite the stored bytes of `kind`.
    ///
    /// # Errors
    ///
    /// Returns [`Storage::Error`] when the store cannot be written.
    fn save(
        &mut self,
        kind: StateKind,
        bytes: &[u8],
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Remove whatever is stored for `kind`.
    ///
    /// # Errors
    ///
    /// Returns [`Storage::Error`] when the store cannot be cleared.
    fn clear(&mut self, kind: StateKind) -> impl Future<Output = Result<(), Self::Error>>;
}
