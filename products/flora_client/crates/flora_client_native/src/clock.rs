//! Wall clock for the native host.

use std::time::{SystemTime, UNIX_EPOCH};

use flora_client::Clock;

/// `SystemTime`-backed implementation of the core [`Clock`] port.
///
/// Milliseconds since the Unix epoch, saturating at both ends: a clock before 1970 reads as `0`
/// and a duration beyond `u64` reads as `u64::MAX`. The core only subtracts readings, so
/// saturation cannot wrap a comparison.
#[derive(Debug, Default, Clone, Copy)]
pub struct NativeClock;

impl Clock for NativeClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_native_clock_reports_epoch_milliseconds() {
        let clock = NativeClock;
        let now = clock.now_ms();
        assert!(
            now > 1_700_000_000_000,
            "expected a 2023+ epoch reading, got {now}"
        );
        assert!(
            clock.now_ms() >= now,
            "time does not run backwards in a test run"
        );
    }
}
