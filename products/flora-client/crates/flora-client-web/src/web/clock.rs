//! [`Clock`] over `Date.now()`.

use flora_client::Clock;

/// Wall clock read from the browser, in whole milliseconds.
///
/// [`Clock`] only ever subtracts two readings (stream duration in telemetry), so the value needs
/// no epoch guarantee beyond monotonicity — `Date.now()` is milliseconds since the Unix epoch and
/// satisfies that. A non-finite reading cannot occur in a browser; the `as u64` cast saturates
/// rather than wrapping, so even a defensive worst case stays on the axis.
#[derive(Debug, Default, Clone, Copy)]
pub struct WebClock;

impl Clock for WebClock {
    fn now_ms(&self) -> u64 {
        js_sys::Date::now() as u64
    }
}
