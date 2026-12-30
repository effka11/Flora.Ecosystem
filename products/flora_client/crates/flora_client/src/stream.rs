//! The signals stream state machine — one connection attempt, with reconnect, resync and
//! telemetry.
//!
//! [`SignalsStream::run_attempt`] is the whole per-attempt lifecycle from
//! `connectSignalsStream` in `packages/flora_client_core/src/signals/stream.ts`, minus the
//! waiting: the core computes the next backoff delay and *returns* it in
//! [`AttemptOutcome::Reconnect`], and the driver (adapter, or the test harness) performs the
//! wait. That keeps the core free of timers and leaves the only `async` edges on the
//! [`Transport`] port.
//!
//! Telemetry is emitted on every transition: `Connecting → Connected → Disconnected →
//! ReconnectScheduled`, or `… → Failed` when the failure is not retryable. A reconnect is
//! marked `resync` when it follows a stream that had actually been open — a real gap, where the
//! client's view of server state is stale — and not when the very first attempt never connected.
//! A successful connection resets the [`Backoff`], so the next outage starts from the base delay.

use crate::backoff::Backoff;
use crate::error::{TransportError, TransportFailureClass, classify};
use crate::port::{
    Clock, DisconnectReason, Rng, Telemetry, TelemetryEvent, Transport, TransportStream,
};
use crate::request::SignalsRequest;
use crate::signal::{RealtimeSignal, parse_signal};
use crate::sse::{SseEvent, SseParser};

/// Incremental UTF-8 decoder with `TextDecoder { stream: true }` semantics.
///
/// The transport owns the chunk boundaries, not this crate: a browser `fetch` body can split a
/// multi-byte character across two chunks. Bytes that form an incomplete *trailing* sequence are
/// therefore held back until the next chunk instead of failing the stream, while bytes that can
/// never be valid UTF-8 still fail closed.
///
/// A stream that ends while a trailing sequence is still buffered is a dropped connection, not a
/// malformed body: the tail is discarded, which matches `TextDecoder { stream: true }` never being
/// flushed at `done` in `connectSignalsStream`. The attempt then closes cleanly and the caller
/// reconnects with a resync.
#[derive(Debug, Default)]
struct Utf8Decoder {
    /// Bytes of an incomplete trailing sequence, carried into the next chunk.
    pending: Vec<u8>,
}

impl Utf8Decoder {
    /// Decode the longest valid prefix of `bytes` (plus anything pending).
    ///
    /// `None` means genuinely invalid UTF-8 — not merely an incomplete tail.
    fn push(&mut self, bytes: &[u8]) -> Option<String> {
        self.pending.extend_from_slice(bytes);

        let error = match std::str::from_utf8(&self.pending) {
            Ok(text) => {
                let text = text.to_owned();
                self.pending.clear();
                return Some(text);
            }
            Err(error) => error,
        };

        // An invalid byte inside the sequence is a real protocol error; only an incomplete
        // trailing sequence is held back.
        if error.error_len().is_some() {
            return None;
        }

        let valid = error.valid_up_to();
        // `valid_up_to()` is, by its contract, the length of a valid UTF-8 prefix.
        let text = match std::str::from_utf8(&self.pending[..valid]) {
            Ok(text) => text.to_owned(),
            Err(_) => return None,
        };
        self.pending.drain(..valid);
        Some(text)
    }
}

/// Consumer of decoded realtime signals.
///
/// The core decodes an event and hands ownership to the sink; the sink decides what to do with
/// it. Keeping this a trait (rather than a closure per event kind) mirrors the single dispatch
/// point of `dispatchSseEvent`.
pub trait SignalSink {
    /// Handle one decoded signal.
    fn on_signal(&mut self, signal: &RealtimeSignal);
}

/// Consumer of the raw SSE events of one stream.
///
/// [`SignalSink`] receives only the events this crate knows how to decode; this sink receives
/// every event, name and payload untouched. A host that already owns the parsing of the endpoint
/// (the web shell keeps the TS parsers, `packages/flora_client_core/src/signals/stream.ts`) uses it
/// so the two model layers cannot drift.
pub trait SseEventSink {
    /// Handle one SSE event as the server wrote it.
    fn on_event(&mut self, event: &SseEvent);
}

/// What a driver should do after one [`SignalsStream::run_attempt`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AttemptOutcome {
    /// The attempt is retryable: wait `after_ms`, then run the next attempt.
    Reconnect {
        /// 1-based number of the attempt the driver should run next.
        attempt: u32,
        /// Backoff delay before that attempt, in milliseconds.
        after_ms: u64,
        /// Whether the next attempt must resync because a live stream was lost.
        resync: bool,
    },
    /// The failure is not retryable; the driver should stop.
    Fatal {
        /// The classification that stopped the loop.
        class: TransportFailureClass,
    },
}

/// Drives one SSE stream at a time, reconnecting on retryable failures.
///
/// Holds the port set, the backoff sequence and the attempt counter; all state is per-run, so a
/// `SignalsStream` is created for one logical stream and reused across attempts.
pub struct SignalsStream<T, C, R, S> {
    transport: T,
    clock: C,
    rng: R,
    telemetry: S,
    backoff: Backoff,
    attempt: u32,
    was_connected: bool,
}

impl<T, C, R, S> SignalsStream<T, C, R, S>
where
    T: Transport,
    C: Clock,
    R: Rng,
    S: Telemetry,
{
    /// Assemble the core from its four ports, using the default [`Backoff`].
    #[must_use]
    pub fn new(transport: T, clock: C, rng: R, telemetry: S) -> Self {
        Self {
            transport,
            clock,
            rng,
            telemetry,
            backoff: Backoff::default(),
            attempt: 1,
            was_connected: false,
        }
    }

    /// The same core with a caller-supplied backoff sequence.
    #[must_use]
    pub fn with_backoff(mut self, backoff: Backoff) -> Self {
        self.backoff = backoff;
        self
    }

    /// 1-based number of the attempt the next [`run_attempt`](Self::run_attempt) will run.
    #[must_use]
    pub const fn attempt(&self) -> u32 {
        self.attempt
    }

    /// Run exactly one connection attempt and report what the driver should do next.
    ///
    /// The request is (re)built here for every attempt through
    /// [`SignalsRequest::signals_stream`], so the transport always receives the same shape.
    pub async fn run_attempt<K: SignalSink>(&mut self, sink: &mut K) -> AttemptOutcome {
        self.run_attempt_with(|event| {
            if let Some(signal) = parse_signal(event) {
                sink.on_signal(&signal);
            }
        })
        .await
    }

    /// The same attempt, delivering every SSE event instead of the decoded signals.
    ///
    /// Use this when the host owns the event model; [`Self::run_attempt`] stays the entry point
    /// for hosts that consume [`RealtimeSignal`].
    pub async fn run_attempt_events<K: SseEventSink>(&mut self, sink: &mut K) -> AttemptOutcome {
        self.run_attempt_with(|event| sink.on_event(event)).await
    }

    async fn run_attempt_with<F>(&mut self, mut deliver: F) -> AttemptOutcome
    where
        F: FnMut(&SseEvent),
    {
        let request = SignalsRequest::signals_stream();
        let attempt = self.attempt.max(1);
        self.telemetry
            .capture(TelemetryEvent::Connecting { attempt });

        let opened = self.transport.open(&request).await;
        match opened {
            Ok(mut stream) => {
                let connected_at = self.clock.now_ms();
                self.telemetry
                    .capture(TelemetryEvent::Connected { attempt });
                // A healthy connection restarts the sequence, exactly as `reconnectAttempt = 0`
                // does in the TS client: the next outage backs off from the base delay again.
                self.backoff.reset();

                let mut parser = SseParser::new();
                let mut utf8 = Utf8Decoder::default();
                let failure = loop {
                    match stream.next_chunk().await {
                        Ok(Some(bytes)) => {
                            let Some(text) = utf8.push(&bytes) else {
                                break Some(TransportError::Protocol);
                            };
                            let events = parser.push(&text);
                            if parser.overflowed() {
                                break Some(TransportError::Protocol);
                            }
                            for event in events {
                                deliver(&event);
                            }
                        }
                        // Any bytes still buffered belong to a frame that never completed; the
                        // resync on reconnect covers them, as with the TS `TextDecoder` client.
                        Ok(None) => break None,
                        Err(error) => break Some(error),
                    }
                };

                let connected_for_ms = self.clock.now_ms().saturating_sub(connected_at);
                self.was_connected = true;
                let reason = match failure {
                    Some(_) => DisconnectReason::Failure,
                    None => DisconnectReason::Eof,
                };
                self.telemetry.capture(TelemetryEvent::Disconnected {
                    reason,
                    connected_for_ms,
                });

                match failure {
                    None => self.schedule_reconnect(),
                    Some(error) => self.finish_with_error(&error),
                }
            }
            Err(error) => self.finish_with_error(&error),
        }
    }

    fn finish_with_error(&mut self, error: &TransportError) -> AttemptOutcome {
        let class = classify(error);
        if class.is_transient() {
            self.schedule_reconnect()
        } else {
            self.telemetry.capture(TelemetryEvent::Failed { class });
            AttemptOutcome::Fatal { class }
        }
    }

    fn schedule_reconnect(&mut self) -> AttemptOutcome {
        let resync = self.was_connected;
        let after_ms = self.backoff.next_delay(&mut self.rng);
        let attempt = self.attempt.saturating_add(1).max(1);
        self.telemetry.capture(TelemetryEvent::ReconnectScheduled {
            attempt,
            after_ms,
            resync,
        });
        self.attempt = attempt;
        AttemptOutcome::Reconnect {
            attempt,
            after_ms,
            resync,
        }
    }
}
