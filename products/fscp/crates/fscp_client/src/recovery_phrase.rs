//! Recovery phrase generation, normalization and validation — parity with
//! `products/fscp/ts/src/recovery_phrase.ts`.
//!
//! The phrase is the user-held half of a recovery backup: twelve words from the
//! frozen [`RECOVERY_WORDLIST_EN_V1`] list. Three properties are load-bearing and
//! mirrored exactly from the TypeScript SoT:
//!
//! - generation draws twelve `u32` values and takes `value % 2048`; 2048 divides
//!   `2^32`, so the modulo is unbiased, and the values are read little-endian
//!   like the `Uint32Array` view the SoT fills from `crypto.getRandomValues`;
//! - normalization is `trim → lowercase → NFC → collapse whitespace`, in that
//!   order, using the ECMAScript whitespace set (the same set `String#trim` and
//!   `\s` cover, so a client on any platform derives the same words);
//! - the validation messages are the exact Russian UI strings, because the
//!   client shows them verbatim.
//!
//! Everything ambient is injected: the phrase is generated from a caller-supplied
//! [`SecureRandom`], and no clock, I/O or storage is touched.
//!
//! Deferred to the host: persisting the phrase, showing it and driving the
//! recovery flow. Deferred to later plan parts: deriving the recovery wrap key
//! (already in `key_backup`) and the restore flow itself (P2-F2c3b).

use unicode_normalization::UnicodeNormalization;

use fscp_crypto::CryptoError;
use fscp_crypto::random::{SecureRandom, fill_random};

use crate::notification_preview::is_js_trim_whitespace;

pub use crate::recovery_wordlist_en_v1::{
    RECOVERY_WORDLIST_EN_V1, RECOVERY_WORDLIST_WORDS, RECOVERY_WORDS_COUNT,
};

/// Bytes drawn per phrase: twelve little-endian `u32` values.
const GENERATE_DRAW_BYTES: usize = RECOVERY_WORDS_COUNT * 4;

/// Generates a fresh twelve-word phrase from the fixed wordlist.
///
/// Parity with `generateRecoveryPhrase`: the host CSPRNG fills 48 bytes (twelve
/// `u32` values), each group of four is read as a little-endian `u32` (the layout
/// of the SoT's `Uint32Array`) and reduced modulo the wordlist length. Returns
/// [`CryptoError::RandomSource`] when the source fails.
///
/// # Errors
///
/// [`CryptoError::RandomSource`] when `rng` cannot produce bytes.
pub fn generate_recovery_phrase<R>(rng: &mut R) -> Result<String, CryptoError>
where
    R: SecureRandom + ?Sized,
{
    let mut draw = [0_u8; GENERATE_DRAW_BYTES];
    fill_random(rng, &mut draw)?;

    let mut phrase = String::new();
    for (position, chunk) in draw.chunks_exact(4).enumerate() {
        let value = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        let index = value as usize % RECOVERY_WORDLIST_WORDS;
        if position > 0 {
            phrase.push(' ');
        }
        phrase.push_str(RECOVERY_WORDLIST_EN_V1[index]);
    }
    Ok(phrase)
}

/// Normalizes a user-entered phrase the way the client SoT does.
///
/// The steps run in the frozen order — JS-compatible trim, lowercase, NFC,
/// collapse whitespace runs to a single space — so `"  ABANDON   Able "` and
/// `"abandon able"` normalize to the same phrase. Uses the ECMAScript whitespace
/// set for both trim and collapse, which is wider than ASCII: NBSP, ideographic
/// space and the BOM all separate words.
#[must_use]
pub fn normalize_recovery_phrase(input: &str) -> String {
    let lowered = input.trim_matches(is_js_trim_whitespace).to_lowercase();
    let composed: String = lowered.nfc().collect();

    let mut normalized = String::with_capacity(composed.len());
    let mut pending_space = false;
    for character in composed.chars() {
        if is_js_trim_whitespace(character) {
            pending_space = !normalized.is_empty();
        } else {
            if pending_space {
                normalized.push(' ');
                pending_space = false;
            }
            normalized.push(character);
        }
    }
    normalized
}

/// Validates a user-entered phrase, returning the UI message for the first
/// problem or `None` when the phrase is well-formed.
///
/// Parity with `validateRecoveryPhrase`: the input is normalized first, then
/// checked for empty input, word count and membership in the wordlist. The
/// messages are the exact Russian strings the client displays.
#[must_use]
pub fn validate_recovery_phrase(input: &str) -> Option<String> {
    let normalized = normalize_recovery_phrase(input);
    if normalized.is_empty() {
        return Some("Введите ключ-фразу.".to_string());
    }

    let words: Vec<&str> = normalized.split(' ').collect();
    if words.len() != RECOVERY_WORDS_COUNT {
        return Some(format!(
            "Ключ-фраза должна содержать {RECOVERY_WORDS_COUNT} слов."
        ));
    }

    for word in words {
        if !RECOVERY_WORDLIST_EN_V1.contains(&word) {
            return Some(format!(
                "Слово «{word}» отсутствует в словаре восстановления."
            ));
        }
    }
    None
}
