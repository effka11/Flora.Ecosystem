//! Minimal wasm-bindgen facade for the `core` profile.
//!
//! The exported surface is deliberately one type: the JS glue configures the attempt (base URL,
//! authorization) and runs it, receiving every SSE event as `(eventName, dataJson)`. Parsing stays
//! where it already lives — `packages/flora-client-core/src/signals/stream.ts` — so the wasm
//! transport cannot drift from the event model the dashboard consumes. Reconnect scheduling,
//! session/token handling and the production `wasm-entry` facade are P3-1b-2 / Stage 2B.

use flora_client::{AttemptOutcome, SignalsStream, SseEvent, SseEventSink};
use js_sys::Function;
use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::wasm_bindgen;

use super::clock::WebClock;
use super::outcome::outcome_json;
use super::rng::WebRng;
use super::telemetry::ConsoleTelemetry;
use super::transport::FetchTransport;

/// Why [`SignalsCore`] could not be constructed.
///
/// The adapters need a browser `Window` for `fetch`, `crypto` and `console`; outside one (SSR, a
/// worker scope, a Node smoke test) construction fails with a message instead of a panic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreInitError {
    /// There is no browser `Window` to attach the adapters to.
    NoWindow,
}

impl CoreInitError {
    /// The message that crosses the wasm boundary.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::NoWindow => {
                "flora-client-web: the core profile needs a browser Window (fetch/crypto/console)"
            }
        }
    }
}

/// Forwards each SSE event to a JS callback.
///
/// A throwing callback must not abort the stream: `call2` returns the thrown value as `Err` and
/// the attempt keeps reading, which mirrors the TS client wrapping its handlers in `try`.
struct JsEventSink {
    on_event: Function,
}

impl SseEventSink for JsEventSink {
    fn on_event(&mut self, event: &SseEvent) {
        let _ = self.on_event.call2(
            &JsValue::NULL,
            &JsValue::from_str(&event.event),
            &JsValue::from_str(&event.data),
        );
    }
}

/// Browser-side entry to the transport core for the `core` profile.
///
/// Built with the web adapters over `flora_client::SignalsStream`. `core` is token-free
/// (`next-architecture.md` §8.1): it neither acquires nor refreshes credentials. The shell passes
/// the `Authorization` header value it already holds through [`Self::set_authorization`], because
/// `/api/auth/signals/stream` terminates on `flora-api` behind `Extension<CurrentUser>`.
///
/// Not the production entry: `entry_abi_version`/`start`/`hydrate`/`on_sw_message`/
/// `on_browser_event`, the `apps/<App>/wasm-entry` cdylib and the export allowlist are Stage 2B
/// (P4), and the domain exports stay feature-gated until then.
#[wasm_bindgen]
pub struct SignalsCore {
    /// Shared config handle of the transport the stream owns.
    transport: FetchTransport,
    stream: SignalsStream<FetchTransport, WebClock, WebRng, ConsoleTelemetry>,
}

#[wasm_bindgen]
impl SignalsCore {
    /// Build the core with the web adapters.
    ///
    /// # Errors
    ///
    /// Throws when there is no browser `Window` (see [`CoreInitError`]).
    #[wasm_bindgen(constructor)]
    pub fn new() -> Result<Self, JsValue> {
        if web_sys::window().is_none() {
            return Err(JsValue::from_str(CoreInitError::NoWindow.message()));
        }

        let transport = FetchTransport::default();
        Ok(Self {
            stream: SignalsStream::new(transport.clone(), WebClock, WebRng, ConsoleTelemetry),
            transport,
        })
    }

    /// Base URL prepended to the contract path, or `undefined` for same-origin.
    ///
    /// Applies to the next attempt; the shell passes the value of
    /// `resolveRealtimeStreamApiRoot()` here.
    #[wasm_bindgen(js_name = setBaseUrl)]
    pub fn set_base_url(&mut self, base_url: Option<String>) {
        self.transport.set_base_url(base_url);
    }

    /// Complete `Authorization` header value of the next attempt, or `undefined` to send none.
    ///
    /// The shell writes the scheme (`Bearer <token>`); this crate never interprets it.
    #[wasm_bindgen(js_name = setAuthorization)]
    pub fn set_authorization(&mut self, authorization: Option<String>) {
        self.transport.set_authorization(authorization);
    }

    /// Run exactly one signals-stream attempt.
    ///
    /// `onEvent(eventName, dataJson)` is called for every SSE event of the attempt, in stream
    /// order. The promise resolves with the driver's next step as JSON when the attempt ends (the
    /// server closed the body or the read failed): see `super::outcome`. Scheduling the wait and
    /// looping belong to the driver (`flora_client::SignalsStream::run_attempt` returns the delay
    /// instead of sleeping), so a long-lived stream keeps this promise pending by design.
    #[wasm_bindgen(js_name = runAttempt)]
    pub async fn run_attempt(&mut self, on_event: Function) -> String {
        let mut sink = JsEventSink { on_event };
        let outcome: AttemptOutcome = self.stream.run_attempt_events(&mut sink).await;
        outcome_json(&outcome)
    }
}
