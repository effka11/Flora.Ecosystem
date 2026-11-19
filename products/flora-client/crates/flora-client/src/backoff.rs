//! Exponential backoff with a hard cap and RNG-bounded jitter.
//!
//! Port of the reconnect delay in `connectSignalsStream` (`1_000 * 2^attempt`, capped at
//! `30_000`) plus the ±25 % jitter of `withFscpRetry` in
//! `products/FSCP/ts/src/resilience.ts`. The randomness is taken from the injected [`Rng`], so
//! the delays are reproducible and provably bounded by the caller's port, never by a hidden
//! global generator.

use crate::port::Rng;

/// Exponential backoff: doubling delay, a hard ceiling, and RNG-bounded jitter.
///
/// The raw delay for the `n`-th call (0-based) is `min(max, base * 2^n)`; jitter then widens it
/// by ±`jitter_percent` of the raw value, and the result is clamped to `max`. With
/// `jitter_percent == 0` the sequence is exactly `base, 2*base, 4*base, … , max, max, …`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backoff {
    base_ms: u64,
    max_ms: u64,
    jitter_percent: u8,
    attempt: u32,
}

impl Backoff {
    /// Base used by the TS signals stream (`1_000`).
    pub const DEFAULT_BASE_MS: u64 = 1_000;

    /// Cap used by the TS signals stream (`30_000`).
    pub const DEFAULT_MAX_MS: u64 = 30_000;

    /// Jitter width as a percentage of the raw delay (`±25 %`, matching `withFscpRetry`).
    pub const DEFAULT_JITTER_PERCENT: u8 = 25;

    /// A backoff with `base_ms` doubling up to `max_ms` and the default ±25 % jitter.
    #[must_use]
    pub const fn new(base_ms: u64, max_ms: u64) -> Self {
        Self {
            base_ms,
            max_ms,
            jitter_percent: Self::DEFAULT_JITTER_PERCENT,
            attempt: 0,
        }
    }

    /// The same backoff with a different jitter width; `0` disables jitter.
    #[must_use]
    pub const fn with_jitter_percent(mut self, jitter_percent: u8) -> Self {
        self.jitter_percent = jitter_percent;
        self
    }

    /// Number of delays produced so far.
    #[must_use]
    pub const fn attempt(&self) -> u32 {
        self.attempt
    }

    /// Base delay in milliseconds.
    #[must_use]
    pub const fn base_ms(&self) -> u64 {
        self.base_ms
    }

    /// Ceiling in milliseconds.
    #[must_use]
    pub const fn max_ms(&self) -> u64 {
        self.max_ms
    }

    /// Restart the sequence from `base_ms`, e.g. after a connection succeeds.
    pub const fn reset(&mut self) {
        self.attempt = 0;
    }

    /// The next delay in milliseconds, advancing the sequence.
    ///
    /// Jitter consumes exactly one `rng` value and stays inside `[raw - spread, raw + spread]`,
    /// clamped to `max_ms`.
    pub fn next_delay<R: Rng + ?Sized>(&mut self, rng: &mut R) -> u64 {
        let raw = self.raw_delay();
        self.attempt = self.attempt.saturating_add(1);
        self.apply_jitter(raw, rng)
    }

    fn raw_delay(&self) -> u64 {
        if self.base_ms == 0 || self.attempt == 0 {
            return self.base_ms.min(self.max_ms);
        }
        let mut raw = self.base_ms;
        for _ in 0..self.attempt {
            match raw.checked_mul(2) {
                Some(next) if next <= self.max_ms => raw = next,
                _ => return self.max_ms,
            }
        }
        raw
    }

    fn apply_jitter<R: Rng + ?Sized>(&self, raw: u64, rng: &mut R) -> u64 {
        if raw == 0 || self.jitter_percent == 0 {
            return raw;
        }
        let spread = raw.saturating_mul(u64::from(self.jitter_percent)) / 100;
        if spread == 0 {
            return raw;
        }
        let span = spread.saturating_mul(2).saturating_add(1);
        let offset = rng.next_u64() % span;
        let delay = raw.saturating_sub(spread).saturating_add(offset);
        delay.min(self.max_ms)
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new(Self::DEFAULT_BASE_MS, Self::DEFAULT_MAX_MS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RNG that returns a fixed value, for reproducible jitter.
    struct FixedRng(u64);

    impl Rng for FixedRng {
        fn next_u64(&mut self) -> u64 {
            self.0
        }
    }

    /// RNG that consumes a script and then repeats the last value.
    struct ScriptRng {
        values: std::collections::VecDeque<u64>,
        last: u64,
    }

    impl ScriptRng {
        fn new(values: &[u64]) -> Self {
            let last = values.last().copied().unwrap_or(0);
            Self {
                values: values.iter().copied().collect(),
                last,
            }
        }
    }

    impl Rng for ScriptRng {
        fn next_u64(&mut self) -> u64 {
            self.values.pop_front().unwrap_or(self.last)
        }
    }

    #[test]
    fn doubles_then_caps_without_jitter() {
        let mut backoff = Backoff::new(1_000, 30_000).with_jitter_percent(0);
        let mut rng = FixedRng(0);
        let delays: Vec<u64> = (0..7).map(|_| backoff.next_delay(&mut rng)).collect();
        assert_eq!(
            delays,
            vec![1_000, 2_000, 4_000, 8_000, 16_000, 30_000, 30_000]
        );
        assert_eq!(backoff.attempt(), 7);
    }

    #[test]
    fn caps_immediately_when_base_exceeds_max() {
        let mut backoff = Backoff::new(50_000, 30_000).with_jitter_percent(0);
        let mut rng = FixedRng(0);
        assert_eq!(backoff.next_delay(&mut rng), 30_000);
    }

    #[test]
    fn jitter_is_bounded_below_and_above() {
        let mut span_low = Backoff::new(1_000, 30_000);
        let mut rng_low = FixedRng(0);
        assert_eq!(span_low.next_delay(&mut rng_low), 750, "raw 1000 - 25%");

        let mut span_high = Backoff::new(1_000, 30_000);
        let mut rng_high = FixedRng(500);
        assert_eq!(span_high.next_delay(&mut rng_high), 1_250, "raw 1000 + 25%");
    }

    #[test]
    fn jitter_never_exceeds_the_cap() {
        for seed in [0, 1, 7, 42, u64::MAX] {
            let mut backoff = Backoff::new(1_000, 30_000);
            let mut rng = FixedRng(seed);
            for _ in 0..10 {
                let delay = backoff.next_delay(&mut rng);
                assert!(delay <= 30_000, "seed {seed}: {delay}");
            }
        }
    }

    #[test]
    fn jitter_actually_consults_the_rng() {
        let mut low = Backoff::new(10_000, 30_000);
        let mut high = Backoff::new(10_000, 30_000);
        let low_delay = low.next_delay(&mut FixedRng(0));
        let high_delay = high.next_delay(&mut FixedRng(12_345));
        assert_ne!(low_delay, high_delay);
    }

    #[test]
    fn every_delay_stays_inside_the_jitter_window() {
        let mut backoff = Backoff::new(1_000, 30_000);
        let mut rng = ScriptRng::new(&[0, 123, 4_000, 9_999, 12_000]);
        let mut raw = 1_000;
        for _ in 0..5 {
            let delay = backoff.next_delay(&mut rng);
            let spread = raw * 25 / 100;
            assert!(
                delay >= raw - spread && delay <= raw + spread,
                "raw {raw}: {delay} outside [{}, {}]",
                raw - spread,
                raw + spread
            );
            raw = (raw * 2).min(30_000);
        }
    }

    #[test]
    fn reset_restarts_the_sequence() {
        let mut backoff = Backoff::new(1_000, 30_000).with_jitter_percent(0);
        let mut rng = FixedRng(0);
        assert_eq!(backoff.next_delay(&mut rng), 1_000);
        assert_eq!(backoff.next_delay(&mut rng), 2_000);
        backoff.reset();
        assert_eq!(backoff.attempt(), 0);
        assert_eq!(backoff.next_delay(&mut rng), 1_000);
    }

    #[test]
    fn zero_base_stays_zero() {
        let mut backoff = Backoff::new(0, 30_000);
        let mut rng = FixedRng(9);
        assert_eq!(backoff.next_delay(&mut rng), 0);
        assert_eq!(backoff.next_delay(&mut rng), 0);
    }

    #[test]
    fn default_matches_the_stream_constants() {
        let backoff = Backoff::default();
        assert_eq!(backoff.base_ms(), 1_000);
        assert_eq!(backoff.max_ms(), 30_000);
        assert_eq!(
            backoff,
            Backoff::new(Backoff::DEFAULT_BASE_MS, Backoff::DEFAULT_MAX_MS)
        );
    }
}
