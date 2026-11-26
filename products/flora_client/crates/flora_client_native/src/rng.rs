//! OS randomness for the reconnect/jitter ports.

use flora_client::Rng;

/// OS CSPRNG-backed [`Rng`] port for the native host.
///
/// The core consumes this port for backoff jitter only; FSCP keys and nonces never flow through
/// it (they use `fscp-crypto`). A failed OS read therefore degrades to a splitmix step instead of
/// aborting a running app: the value is not a credential and an aborted UI thread is worse than
/// a deterministic jitter sequence.
#[derive(Debug, Default, Clone, Copy)]
pub struct NativeRng {
    state: u64,
}

impl Rng for NativeRng {
    fn next_u64(&mut self) -> u64 {
        let mut bytes = [0_u8; 8];
        if getrandom::fill(&mut bytes).is_ok() {
            return u64::from_le_bytes(bytes);
        }
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_os_source_produces_varied_values() {
        let mut rng = NativeRng::default();
        let values = (0..8).map(|_| rng.next_u64()).collect::<Vec<_>>();
        assert!(
            values.iter().any(|value| *value != values[0]),
            "eight draws must not collapse to one value: {values:?}"
        );
    }
}
