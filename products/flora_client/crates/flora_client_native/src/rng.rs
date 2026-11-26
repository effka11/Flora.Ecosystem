//! OS randomness for the reconnect/jitter ports and for FSCP key material.

use flora_client::Rng;

/// OS CSPRNG-backed [`Rng`] port for the native host.
///
/// The core consumes this port for backoff jitter only; FSCP keys and nonces never flow through
/// it (they use [`NativeCryptoRng`]). A failed OS read therefore degrades to a splitmix step
/// instead of aborting a running app: the value is not a credential and an aborted UI thread is
/// worse than a deterministic jitter sequence.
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

/// Fail-closed OS entropy for FSCP key material.
///
/// `flora-client-fscp` draws identity keys from the injected [`Rng`] port, so this source must
/// never degrade: if the OS CSPRNG is unavailable the operation stops instead of deriving
/// predictable keys. The panic is deliberate and is caught at the `extern "C"` boundary by the
/// FFI (`catch_unwind`/`panic=abort`, `ffi_abi.md` §1); a panic is a failed unlock, never a weak
/// key.
#[derive(Debug, Default, Clone, Copy)]
pub struct NativeCryptoRng;

impl Rng for NativeCryptoRng {
    fn next_u64(&mut self) -> u64 {
        let mut bytes = [0_u8; 8];
        if let Err(error) = getrandom::fill(&mut bytes) {
            panic!("native CSPRNG is unavailable ({error}); refusing to derive FSCP key material");
        }
        u64::from_le_bytes(bytes)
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

    #[test]
    fn the_crypto_source_produces_varied_values() {
        let mut rng = NativeCryptoRng;
        let values = (0..8).map(|_| rng.next_u64()).collect::<Vec<_>>();
        assert!(
            values.iter().any(|value| *value != values[0]),
            "eight draws must not collapse to one value: {values:?}"
        );
    }
}
