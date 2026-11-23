//! Unit tests for recovery phrase generation, normalization and validation.
//!
//! There is no dedicated `recoveryPhrase.test.ts` in the SoT, so these tests pin
//! the frozen shape of the wordlist, deterministic generation from a scripted
//! RNG, the JS-compatible normalization pipeline and the exact Russian UI
//! messages.

use fscp_crypto::CryptoError;

use crate::recovery_phrase::{
    generate_recovery_phrase, normalize_recovery_phrase, validate_recovery_phrase,
};
use crate::recovery_wordlist_en_v1::{
    RECOVERY_WORDLIST_EN_V1, RECOVERY_WORDLIST_ID, RECOVERY_WORDLIST_WORDS, RECOVERY_WORDS_COUNT,
};

const VALID_PHRASE: &str =
    "abandon ability able about above absent absorb abstract absurd abuse access accident";

/// Deterministic host CSPRNG that replays `bytes` cyclically.
fn fixed_random(bytes: Vec<u8>) -> impl FnMut(&mut [u8]) -> Result<(), CryptoError> {
    let mut cursor = 0_usize;
    move |destination: &mut [u8]| {
        for slot in destination {
            *slot = bytes[cursor % bytes.len()];
            cursor += 1;
        }
        Ok(())
    }
}

/// Little-endian byte layout of `values`, the shape `Uint32Array` produces.
fn little_endian(values: &[u32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

#[test]
fn wordlist_has_the_frozen_shape() {
    assert_eq!(RECOVERY_WORDLIST_WORDS, 2048);
    assert_eq!(RECOVERY_WORDLIST_EN_V1.len(), RECOVERY_WORDLIST_WORDS);
    assert_eq!(RECOVERY_WORDS_COUNT, 12);
    assert_eq!(RECOVERY_WORDLIST_ID, "flora-recovery-en-v1");

    assert_eq!(RECOVERY_WORDLIST_EN_V1[0], "abandon");
    assert_eq!(RECOVERY_WORDLIST_EN_V1[1], "ability");
    assert_eq!(RECOVERY_WORDLIST_EN_V1[1000], "laptop");
    assert_eq!(RECOVERY_WORDLIST_EN_V1[1024], "length");
    assert_eq!(RECOVERY_WORDLIST_EN_V1[RECOVERY_WORDLIST_WORDS - 1], "zoo");
}

#[test]
fn wordlist_entries_are_unique_ascii_lowercase() {
    let mut seen = std::collections::HashSet::with_capacity(RECOVERY_WORDLIST_WORDS);
    for word in RECOVERY_WORDLIST_EN_V1.iter().copied() {
        assert!(!word.is_empty(), "empty entry");
        assert!(
            word.bytes().all(|byte| byte.is_ascii_lowercase()),
            "non ascii-lowercase entry: {word}"
        );
        assert!(seen.insert(word), "duplicate entry: {word}");
    }
    assert_eq!(seen.len(), RECOVERY_WORDLIST_WORDS);
}

#[test]
fn generate_from_a_sequence_is_deterministic() {
    let bytes: Vec<u8> = (0..48_u8).collect();
    let mut rng = fixed_random(bytes);
    let phrase = generate_recovery_phrase(&mut rng).expect("test rng never fails");

    assert_eq!(
        phrase,
        "cactus party canal pave capital penalty cart phone catch pig celery pitch"
    );
    assert_eq!(phrase.split(' ').count(), RECOVERY_WORDS_COUNT);
}

#[test]
fn generate_with_all_ones_selects_the_last_word() {
    let mut rng = fixed_random(vec![0xFF_u8; 48]);
    let phrase = generate_recovery_phrase(&mut rng).expect("test rng never fails");
    assert_eq!(phrase, ["zoo"; RECOVERY_WORDS_COUNT].join(" "));
}

#[test]
fn generate_reduces_values_modulo_the_wordlist_length() {
    // Both values differ in every high bit but share their low eleven bits, so
    // they must select the same word: only the low bits index the list.
    let values: Vec<u32> = (0..RECOVERY_WORDS_COUNT)
        .map(|position| {
            if position % 2 == 0 {
                0xFFFF_F800
            } else {
                0x0000_07FF
            }
        })
        .collect();
    let mut rng = fixed_random(little_endian(&values));
    let phrase = generate_recovery_phrase(&mut rng).expect("test rng never fails");

    let expected = (0..RECOVERY_WORDS_COUNT)
        .map(|position| if position % 2 == 0 { "abandon" } else { "zoo" })
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(phrase, expected);
}

#[test]
fn normalize_trims_lowercases_and_collapses_whitespace() {
    assert_eq!(
        normalize_recovery_phrase("  ABANDON   ABLE\n\tAbout  "),
        "abandon able about"
    );
    assert_eq!(
        normalize_recovery_phrase("abandon\u{00A0}able"),
        "abandon able"
    );
    assert_eq!(
        normalize_recovery_phrase("abandon\u{3000}able"),
        "abandon able"
    );
    assert_eq!(
        normalize_recovery_phrase("abandon\u{2003}\u{2009}able"),
        "abandon able"
    );
    assert_eq!(normalize_recovery_phrase("\u{FEFF}abandon"), "abandon");
}

#[test]
fn normalize_handles_empty_and_whitespace_only_input() {
    assert_eq!(normalize_recovery_phrase(""), "");
    assert_eq!(normalize_recovery_phrase("   \t\n\u{00A0} "), "");
}

#[test]
fn normalize_applies_nfc_after_lowercasing() {
    assert_eq!(normalize_recovery_phrase("E\u{0301}"), "\u{00E9}");
    assert_eq!(normalize_recovery_phrase("\u{00C9}"), "\u{00E9}");
    // Turkish dotted capital I lowercases to "i" + combining dot above, which has
    // no precomposed form, so NFC keeps both code points.
    assert_eq!(normalize_recovery_phrase("\u{0130}"), "i\u{0307}");
}

#[test]
fn validate_rejects_empty_input() {
    assert_eq!(
        validate_recovery_phrase(""),
        Some("Введите ключ-фразу.".to_string())
    );
    assert_eq!(
        validate_recovery_phrase(" \t\n "),
        Some("Введите ключ-фразу.".to_string())
    );
}

#[test]
fn validate_rejects_a_wrong_word_count() {
    let eleven = "abandon ability able about above absent absorb abstract absurd abuse access";
    assert_eq!(eleven.split(' ').count(), 11);
    assert_eq!(
        validate_recovery_phrase(eleven),
        Some("Ключ-фраза должна содержать 12 слов.".to_string())
    );

    let thirteen = format!("{VALID_PHRASE} abandon");
    assert_eq!(
        validate_recovery_phrase(&thirteen),
        Some("Ключ-фраза должна содержать 12 слов.".to_string())
    );
}

#[test]
fn validate_rejects_an_unknown_word_with_the_exact_message() {
    let phrase = "zzz ability able about above absent absorb abstract absurd abuse access accident";
    assert_eq!(
        validate_recovery_phrase(phrase),
        Some("Слово «zzz» отсутствует в словаре восстановления.".to_string())
    );
}

#[test]
fn validate_reports_the_normalized_unknown_word() {
    let phrase = "ZZZ ability able about above absent absorb abstract absurd abuse access accident";
    assert_eq!(
        validate_recovery_phrase(phrase),
        Some("Слово «zzz» отсутствует в словаре восстановления.".to_string())
    );
}

#[test]
fn validate_accepts_a_well_formed_phrase() {
    assert_eq!(validate_recovery_phrase(VALID_PHRASE), None);
    assert_eq!(
        validate_recovery_phrase(
            "  ABANDON   ability able about above absent absorb abstract absurd abuse access accident  "
        ),
        None
    );
}

#[test]
fn validate_accepts_a_generated_phrase() {
    let mut rng = fixed_random(vec![0x11_u8; 48]);
    let phrase = generate_recovery_phrase(&mut rng).expect("test rng never fails");
    assert_eq!(validate_recovery_phrase(&phrase), None);
}
