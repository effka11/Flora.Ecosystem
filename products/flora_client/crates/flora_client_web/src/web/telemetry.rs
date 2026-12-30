//! [`Telemetry`] that forwards the closed transport vocabulary to `console.log`.

use flora_client::{DisconnectReason, Telemetry, TelemetryEvent};
use wasm_bindgen::JsValue;

/// Console sink for transport lifecycle and failure events.
///
/// Only enumerable state is written: attempt counters, durations, disconnect reasons and failure
/// classes. `TelemetryEvent` carries no payload by construction and [`Telemetry`] is handed no
/// domain value, so message content, tokens and keys cannot reach the console through this sink.
#[derive(Debug, Default, Clone, Copy)]
pub struct ConsoleTelemetry;

impl Telemetry for ConsoleTelemetry {
    fn capture(&self, event: TelemetryEvent) {
        let detail = match event {
            TelemetryEvent::Connecting { attempt } => format!("connecting attempt={attempt}"),
            TelemetryEvent::Connected { attempt } => format!("connected attempt={attempt}"),
            TelemetryEvent::Disconnected {
                reason,
                connected_for_ms,
            } => format!(
                "disconnected reason={} connected_for_ms={connected_for_ms}",
                disconnect_label(reason)
            ),
            TelemetryEvent::ReconnectScheduled {
                attempt,
                after_ms,
                resync,
            } => format!("reconnect attempt={attempt} after_ms={after_ms} resync={resync}"),
            TelemetryEvent::Failed { class } => format!("failed class={}", class.as_str()),
            // `TelemetryEvent` is non-exhaustive: a future event is silently skipped rather than
            // guessed at.
            _ => return,
        };

        web_sys::console::log_1(&JsValue::from_str(&format!(
            "flora-client-web signals: {detail}"
        )));
    }
}

/// Stable label of a [`DisconnectReason`], mirroring the vocabulary of the TS stream.
const fn disconnect_label(reason: DisconnectReason) -> &'static str {
    match reason {
        DisconnectReason::Eof => "eof",
        DisconnectReason::Failure => "failure",
    }
}
