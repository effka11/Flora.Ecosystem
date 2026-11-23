//! Unpadded base64url — encoder parity with `products/fscp/ts/src/base64url.ts`.
//!
//! The encoder is the frozen wire alphabet (`toBase64Url`): URL-safe alphabet,
//! no padding. The decoder is deliberately strict — only the URL-safe alphabet,
//! no padding, no whitespace, canonical trailing bits — so that two encodings of
//! the same bytes cannot both decode. The TypeScript decoder reaches `atob`,
//! which also tolerates padding, the standard alphabet and whitespace; wire bytes
//! produced by the SoT are canonical, so strictness costs no parity on real input
//! while removing the malleability that `atob` allows.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::error::CryptoError;

/// Encode with the URL-safe alphabet and no padding (`toBase64Url`).
#[must_use]
pub fn encode(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Decode canonical unpadded base64url (`fromBase64Url` for canonical input).
///
/// Accepted: `A–Z`, `a–z`, `0–9`, `-`, `_`; length ≢ 1 (mod 4); zero trailing bits.
///
/// # Errors
///
/// [`CryptoError::Base64Url`] for padding `=`, the standard-alphabet `+`/`/`,
/// whitespace, a length that cannot encode whole bytes, or non-canonical
/// trailing bits.
pub fn decode(value: &str) -> Result<Vec<u8>, CryptoError> {
    URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| CryptoError::Base64Url)
}
