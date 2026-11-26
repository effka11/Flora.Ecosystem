//! Platform telemetry sink: counters only.

use std::sync::atomic::{AtomicU64, Ordering};

use flora_client::{Telemetry, TelemetryEvent};

/// Snapshot of [`NativeTelemetry`] counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NativeTelemetryCounters {
    /// Connection attempts started.
    pub connecting: u64,
    /// Streams that opened.
    pub connected: u64,
    /// Open streams that stopped, cleanly or not.
    pub disconnected: u64,
    /// Retries that were scheduled.
    pub reconnects: u64,
    /// Terminal failures (no further attempt).
    pub failed: u64,
}

/// Process-wide telemetry sink backed by monotonic counters.
///
/// The core only reports enumerable states and durations; this sink keeps no payloads, no
/// identifiers and no timestamps, so nothing here can leak a token or message content.
#[derive(Debug, Default)]
pub struct NativeTelemetry {
    connecting: AtomicU64,
    connected: AtomicU64,
    disconnected: AtomicU64,
    reconnects: AtomicU64,
    failed: AtomicU64,
}

impl NativeTelemetry {
    /// Current counter values.
    #[must_use]
    pub fn counters(&self) -> NativeTelemetryCounters {
        NativeTelemetryCounters {
            connecting: self.connecting.load(Ordering::Relaxed),
            connected: self.connected.load(Ordering::Relaxed),
            disconnected: self.disconnected.load(Ordering::Relaxed),
            reconnects: self.reconnects.load(Ordering::Relaxed),
            failed: self.failed.load(Ordering::Relaxed),
        }
    }
}

impl Telemetry for NativeTelemetry {
    fn capture(&self, event: TelemetryEvent) {
        match event {
            TelemetryEvent::Connecting { .. } => {
                self.connecting.fetch_add(1, Ordering::Relaxed);
            }
            TelemetryEvent::Connected { .. } => {
                self.connected.fetch_add(1, Ordering::Relaxed);
            }
            TelemetryEvent::Disconnected { .. } => {
                self.disconnected.fetch_add(1, Ordering::Relaxed);
            }
            TelemetryEvent::ReconnectScheduled { .. } => {
                self.reconnects.fetch_add(1, Ordering::Relaxed);
            }
            TelemetryEvent::Failed { .. } => {
                self.failed.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flora_client::{DisconnectReason, TransportFailureClass};

    #[test]
    fn every_lifecycle_event_lands_in_its_counter() {
        let telemetry = NativeTelemetry::default();
        telemetry.capture(TelemetryEvent::Connecting { attempt: 1 });
        telemetry.capture(TelemetryEvent::Connected { attempt: 1 });
        telemetry.capture(TelemetryEvent::Disconnected {
            reason: DisconnectReason::Eof,
            connected_for_ms: 10,
        });
        telemetry.capture(TelemetryEvent::ReconnectScheduled {
            attempt: 2,
            after_ms: 500,
            resync: true,
        });
        telemetry.capture(TelemetryEvent::Failed {
            class: TransportFailureClass::Permanent,
        });

        let counters = telemetry.counters();
        assert_eq!(counters.connecting, 1);
        assert_eq!(counters.connected, 1);
        assert_eq!(counters.disconnected, 1);
        assert_eq!(counters.reconnects, 1);
        assert_eq!(counters.failed, 1);
    }
}
