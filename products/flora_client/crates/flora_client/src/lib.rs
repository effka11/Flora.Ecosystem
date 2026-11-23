//! `flora-client` — the portable Rust core of the functional product Flora.Client: the realtime
//! signals stream, its reconnect/backoff policy, transport-failure classification, the token-free
//! auth/session state machine and the I/O-free ports every adapter implements.
//!
//! Owner: `Flora.Client`. Crate rules: `architecture.md` §2.3; the crate's place in the family
//! and its dependency rule: `next_architecture.md` §8.1.
//!
//! ## Boundaries
//!
//! - **No I/O.** No network, no filesystem, no `std::time::now`, no ambient RNG and no globals.
//!   Time comes from [`Clock`], randomness from [`Rng`], the transport from [`Transport`] and
//!   telemetry from [`Telemetry`] — all injected. The only `async` edges are the transport port.
//! - **No FSCP, no domain kernels.** The dependency set is `flora-client-request` +
//!   `flora-client-state` (+ external crates). Key backup, epochs, devices and the chat domain
//!   are out of scope; a `fscp-*` dependency does not exist here by construction.
//! - **No platform code.** There are no `cfg(target_arch)` branches and no async runtime: the
//!   core is the same source for web, http and native, and each adapter supplies a [`Transport`].
//! - **Request shape is owned elsewhere.** URL/headers/body/errors are built in
//!   `flora-client-request`; this crate only takes the method vocabulary from there and names the
//!   endpoint ([`SignalsRequest`]).
//!
//! ## What is deliberately absent
//!
//! `session.meta` persistence: [`Storage`] is defined as a port but nothing binds to it, because
//! `flora-client-state` gains `StateStore`/`ClientStateEnvelope` only in P3-4. Until then the
//! core must not write state.
//!
//! Credentials: [`SessionState`] is token-free by construction and the native pair
//! ([`SessionTokens`], `TokenStore`, `SessionTransport`) exists only with the `native-session`
//! feature, which web never enables — `token_lifecycle.md` §1.
//!
//! ## Typical use
//!
//! A driver owns the port implementations and loops:
//!
//! ```no_run
//! use flora_client::{
//!     AttemptOutcome, Clock, Rng, SignalSink, SignalsStream, Telemetry, Transport,
//! };
//!
//! async fn drive<T, C, R, S, K>(stream: &mut SignalsStream<T, C, R, S>, sink: &mut K)
//! where
//!     T: Transport,
//!     C: Clock,
//!     R: Rng,
//!     S: Telemetry,
//!     K: SignalSink,
//! {
//!     loop {
//!         if let AttemptOutcome::Reconnect { after_ms, .. } = stream.run_attempt(sink).await {
//!             let _ = after_ms; // wait via the platform's timer
//!         } else {
//!             break;
//!         }
//!     }
//! }
//! ```

mod backoff;
mod error;
mod port;
mod request;
mod session;
mod signal;
mod sse;
mod stream;

pub use backoff::Backoff;
pub use error::{TransportError, TransportFailureClass, classify};
pub use port::{
    Clock, DisconnectReason, Rng, Storage, Telemetry, TelemetryEvent, Transport, TransportStream,
};
pub use request::{SIGNALS_STREAM_PATH, SSE_ACCEPT, SignalsRequest};
#[cfg(feature = "native-session")]
pub use session::{
    BearerSessionTransport, SessionTokens, SessionTransport, TokenStore, TokenStoreError,
};
pub use session::{RefreshRefusal, RefreshResult, SessionController, SessionMeta, SessionState};
pub use signal::{
    AppUpdatePayload, ConnectedSignal, MessageKind, MessageSignal, NotificationRemovedSignal,
    NotificationSignal, PresenceSignal, ReadSignal, RealtimeSignal, TypingSignal, parse_signal,
};
pub use sse::{SseEvent, SseParser};
pub use stream::{AttemptOutcome, SignalSink, SignalsStream, SseEventSink};
