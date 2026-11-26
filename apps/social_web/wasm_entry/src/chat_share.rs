#![forbid(unsafe_code)]
//! Share-card geometry and text fitting for the `chat` route group (`P6-4`).
//!
//! A share export is a client-side rendering of one already-decrypted message
//! into a 1080×1350 PNG (`budgets.md` — DOM-to-image share export). The card is
//! drawn from canvas primitives in [`crate::web_share`], so message text never
//! becomes markup and decrypted media never leaves the tab; this module owns the
//! host-testable half: text normalisation, line wrapping/truncation, the media
//! grid and the cover-crop maths.
//!
//! # Boundaries
//!
//! No wire, contract, DB or server change: the card is derived from the same
//! decrypted `MessageRow` the thread renders. The frozen v1 envelope and the
//! bridge media path stay untouched; media bytes are fetched through the same
//! `/api/messaging/*-assets` ciphertext route and opened with the message key.

/// Width of the exported card, pixels.
pub const CARD_WIDTH: u32 = 1080;

/// Height of the exported card, pixels (4:5, the story format).
pub const CARD_HEIGHT: u32 = 1350;

/// Outer card margin: six primary grid cells at the reference scale.
pub const CARD_MARGIN: f64 = 90.0;

/// Width available for content between the margins.
pub const CARD_CONTENT_WIDTH: f64 = CARD_WIDTH as f64 - 2.0 * CARD_MARGIN;

/// Image blocks one card draws; the wire allows more, the card stays readable.
pub const MAX_CARD_IMAGES: usize = 4;

/// Gap between media cells, two primary grid cells.
pub const MEDIA_GAP: f64 = 30.0;

/// Height of a one-row media strip (24 primary cells).
pub const MEDIA_ROW_HEIGHT: f64 = 360.0;

/// Height of one cell in a 2×2 media grid (14 primary cells).
pub const MEDIA_CELL_HEIGHT: f64 = 210.0;

/// Height of one voice/video meta line (4 primary cells).
pub const MEDIA_LINE_HEIGHT: f64 = 60.0;

/// `\r\n`/`\r` become `\n`; the card never carries trailing blank paragraphs.
#[must_use]
pub fn normalize_text(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_string()
}

/// Greedy word wrap measured by `measure`, with hard breaks for long words.
///
/// The card is a raster, so the caller supplies the real width of the rendered
/// font. Blank paragraphs are dropped: a share card is a single composed block,
/// not a document.
#[must_use]
pub fn wrap_text<F>(text: &str, max_width: f64, mut measure: F) -> Vec<String>
where
    F: FnMut(&str) -> f64,
{
    let mut lines = Vec::new();
    for paragraph in normalize_text(text).split('\n') {
        if paragraph.trim().is_empty() {
            continue;
        }
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let mut word = word;
            if line.is_empty() {
                word = break_word(word, max_width, &mut measure, &mut lines);
                line.push_str(word);
                continue;
            }
            let candidate = format!("{line} {word}");
            if measure(&candidate) <= max_width {
                line = candidate;
                continue;
            }
            lines.push(std::mem::take(&mut line));
            let rest = break_word(word, max_width, &mut measure, &mut lines);
            line.push_str(rest);
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

/// Pushes every full-width prefix of `word` and returns the remainder that still
/// fits on the current line (possibly empty).
fn break_word<'a, F>(
    word: &'a str,
    max_width: f64,
    measure: &mut F,
    lines: &mut Vec<String>,
) -> &'a str
where
    F: FnMut(&str) -> f64,
{
    let mut remainder = word;
    while measure(remainder) > max_width {
        let mut taken = 0;
        for (index, ch) in remainder.char_indices() {
            let end = index + ch.len_utf8();
            if taken > 0 && measure(&remainder[..end]) > max_width {
                break;
            }
            taken = end;
        }
        // A single character wider than the card still advances: an empty
        // prefix would loop forever.
        if taken == 0 {
            taken = remainder.chars().next().map_or(0, char::len_utf8);
        }
        let (head, rest) = remainder.split_at(taken);
        lines.push(head.to_string());
        remainder = rest;
        if remainder.is_empty() {
            break;
        }
    }
    remainder
}

/// Caps the wrapped lines, marking the truncation with an ellipsis.
#[must_use]
pub fn fit_lines<F>(
    lines: Vec<String>,
    max_lines: usize,
    max_width: f64,
    mut measure: F,
) -> Vec<String>
where
    F: FnMut(&str) -> f64,
{
    if lines.len() <= max_lines {
        return lines;
    }
    if max_lines == 0 {
        return Vec::new();
    }
    let mut kept: Vec<String> = lines.into_iter().take(max_lines).collect();
    let last = kept.pop().unwrap_or_default();
    let mut candidate = last;
    while !candidate.is_empty() && measure(&format!("{candidate}…")) > max_width {
        candidate.pop();
    }
    let trimmed = candidate.trim_end().to_string();
    kept.push(format!("{trimmed}…"));
    kept
}

/// Columns and rows of the media grid; `0` images means no grid at all.
#[must_use]
pub fn media_grid(count: usize) -> (usize, usize) {
    match count {
        0 => (0, 0),
        1 => (1, 1),
        2 => (2, 1),
        _ => (2, 2),
    }
}

/// Source rectangle that covers `cell` from an image of `image` size.
///
/// Returns `(sx, sy, sw, sh)` in image pixels; `None` for a degenerate image or
/// cell, so the caller draws the placeholder instead of a broken bitmap.
#[must_use]
pub fn cover_crop(image: (u32, u32), cell: (f64, f64)) -> Option<(f64, f64, f64, f64)> {
    let (image_w, image_h) = (f64::from(image.0), f64::from(image.1));
    let (cell_w, cell_h) = cell;
    if image_w <= 0.0 || image_h <= 0.0 || cell_w <= 0.0 || cell_h <= 0.0 {
        return None;
    }
    let image_ratio = image_w / image_h;
    let cell_ratio = cell_w / cell_h;
    if image_ratio > cell_ratio {
        let width = image_h * cell_ratio;
        Some(((image_w - width) / 2.0, 0.0, width, image_h))
    } else {
        let height = image_w / cell_ratio;
        Some((0.0, (image_h - height) / 2.0, image_w, height))
    }
}

/// Download name of one export; the message id is filtered to a safe charset.
#[must_use]
pub fn share_filename(message_uuid: &str) -> String {
    let safe: String = message_uuid
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-')
        .take(64)
        .collect();
    if safe.is_empty() {
        "flora-message.png".to_string()
    } else {
        format!("flora-message-{safe}.png")
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_CARD_IMAGES, cover_crop, fit_lines, media_grid, normalize_text, share_filename,
        wrap_text,
    };

    /// A deterministic font: every character is ten pixels wide.
    fn mono(text: &str) -> f64 {
        text.chars().count() as f64 * 10.0
    }

    #[test]
    fn normalises_line_endings_and_blank_paragraphs() {
        assert_eq!(normalize_text("  a\r\n\r\nb\rc  "), "a\n\nb\nc");
        assert!(wrap_text("\n\n", 100.0, mono).is_empty());
    }

    #[test]
    fn wraps_at_word_boundaries() {
        let lines = wrap_text("one two three four", 90.0, mono);
        assert_eq!(lines, ["one two", "three", "four"]);
    }

    #[test]
    fn hard_breaks_a_word_wider_than_the_card() {
        let lines = wrap_text("abcdefghij", 35.0, mono);
        assert_eq!(lines, ["abc", "def", "ghi", "j"]);
    }

    #[test]
    fn caps_lines_and_marks_the_truncation() {
        let lines = fit_lines(
            vec!["one".into(), "two".into(), "three".into()],
            2,
            100.0,
            mono,
        );
        assert_eq!(lines, ["one", "two…"]);
        let tight = fit_lines(vec!["abcdef".into(), "x".into()], 1, 35.0, mono);
        assert_eq!(tight, ["ab…"]);
    }

    #[test]
    fn media_grid_is_bounded_by_the_product_cap() {
        assert_eq!(media_grid(0), (0, 0));
        assert_eq!(media_grid(1), (1, 1));
        assert_eq!(media_grid(2), (2, 1));
        assert_eq!(media_grid(MAX_CARD_IMAGES), (2, 2));
        assert_eq!(media_grid(10), (2, 2));
    }

    #[test]
    fn cover_crop_centres_the_overflow() {
        // A 4:3 image in a square cell: the sides are cropped.
        let (sx, sy, sw, sh) = cover_crop((400, 300), (100.0, 100.0)).expect("crop");
        assert_eq!((sx, sy, sw, sh), (50.0, 0.0, 300.0, 300.0));
        // A portrait image in a landscape cell: the top/bottom are cropped.
        let (sx, sy, sw, sh) = cover_crop((300, 400), (200.0, 100.0)).expect("crop");
        assert_eq!((sx, sy, sw, sh), (0.0, 125.0, 300.0, 150.0));
        assert!(cover_crop((0, 10), (1.0, 1.0)).is_none());
    }

    #[test]
    fn filename_keeps_only_a_safe_charset() {
        assert_eq!(
            share_filename("77777777-7777-4777-8777-777777777777"),
            "flora-message-77777777-7777-4777-8777-777777777777.png"
        );
        assert_eq!(
            share_filename("../a b?c"),
            "flora-message-abc.png",
            "path separators, spaces and query marks never reach the name"
        );
        assert_eq!(share_filename("***"), "flora-message.png");
    }
}
