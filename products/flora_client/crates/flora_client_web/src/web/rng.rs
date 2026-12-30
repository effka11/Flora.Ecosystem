//! [`Rng`] over `crypto.getRandomValues`.

use flora_client::Rng;

/// 64 bits per call from the platform CSPRNG.
///
/// The port feeds reconnect jitter only, never key material — key generation lives in the FSCP
/// kernels and their `&mut impl CryptoRng`. When WebCrypto is unavailable (an insecure context, or
/// a non-browser host) there is nothing to fail into: [`Rng::next_u64`] has no error channel, the
/// core cannot schedule a delay without a value, and a coarse clock reading is still a valid jitter
/// source. The fallback is therefore the clock, and it never panics.
#[derive(Debug, Default, Clone, Copy)]
pub struct WebRng;

impl Rng for WebRng {
    fn next_u64(&mut self) -> u64 {
        let mut bytes = [0_u8; 8];
        if let Some(crypto) = web_crypto()
            && crypto.get_random_values_with_u8_array(&mut bytes).is_ok()
        {
            return u64::from_le_bytes(bytes);
        }
        js_sys::Date::now() as u64
    }
}

/// `crypto` of the current `Window`, if the platform exposes one.
fn web_crypto() -> Option<web_sys::Crypto> {
    web_sys::window().and_then(|window| window.crypto().ok())
}
