#![forbid(unsafe_code)]
//! Token-only CSS gate for `flora_ui::COMPONENT_CSS` (P4-1b parity, Wave 109c).
//!
//! `COMPONENT_CSS` ships to the browser as the component stylesheet, so it has
//! to stay inside the generated token surface: values resolve through
//! `var(--flora-*)`, and no raw color literal or external resource is allowed.
//! The unit test in `src/components.rs` keeps every referenced token defined by
//! `flora-tokens`; this integration test guards the public constant against
//! values that bypass the tokens and against CSP-unsafe constructs.

use flora_ui::COMPONENT_CSS;

/// Returns a one-line description of the CSS bytes around `offset`.
fn describe(css: &str, offset: usize) -> String {
    let bytes = css.as_bytes();
    let start = offset.saturating_sub(24);
    let end = (offset + 24).min(bytes.len());
    let fragment = String::from_utf8_lossy(&bytes[start..end]);
    let line = bytes[..offset]
        .iter()
        .filter(|&&byte| byte == b'\n')
        .count()
        + 1;
    format!("line {line}: `{}`", fragment.trim())
}

#[test]
fn component_css_is_present_and_token_driven() {
    assert!(!COMPONENT_CSS.is_empty(), "COMPONENT_CSS must not be empty");
    assert!(
        COMPONENT_CSS.contains("var(--flora-"),
        "COMPONENT_CSS must resolve values through generated tokens (var(--flora-*))"
    );
}

#[test]
fn component_css_has_no_raw_color_literals() {
    let mut violations = Vec::new();
    let bytes = COMPONENT_CSS.as_bytes();

    // Hex color: `#` followed by exactly 3, 4, 6 or 8 hex digits.
    for (offset, byte) in bytes.iter().enumerate() {
        if *byte != b'#' {
            continue;
        }
        let digits = bytes[offset + 1..]
            .iter()
            .take_while(|byte| byte.is_ascii_hexdigit())
            .count();
        if matches!(digits, 3 | 4 | 6 | 8) {
            violations.push(format!("hex color at {}", describe(COMPONENT_CSS, offset)));
        }
    }

    // rgb()/rgba()/hsl()/hsla() in any letter case. The lowercased copy keeps
    // byte offsets identical because the needles and the CSS syntax are ASCII.
    let lower = COMPONENT_CSS.to_ascii_lowercase();
    for function in ["rgb(", "rgba(", "hsl(", "hsla("] {
        for (offset, _) in lower.match_indices(function) {
            violations.push(format!(
                "`{function}` at {}",
                describe(COMPONENT_CSS, offset)
            ));
        }
    }

    assert!(
        violations.is_empty(),
        "COMPONENT_CSS must not contain raw colors; found {}:\n{}",
        violations.len(),
        violations.join("\n")
    );
}

#[test]
fn component_css_references_no_external_resources() {
    // External resources break the CSP-safe contract: `url(...)` pulls fonts or
    // images into the shell, `@import` pulls another stylesheet, and
    // `expression(...)` (legacy IE) executes script from CSS.
    let lower = COMPONENT_CSS.to_ascii_lowercase();
    let banned = ["url(", "@import", "expression("];
    let mut violations = Vec::new();
    for needle in banned {
        for (offset, _) in lower.match_indices(needle) {
            violations.push(format!("`{needle}` at {}", describe(COMPONENT_CSS, offset)));
        }
    }

    assert!(
        violations.is_empty(),
        "COMPONENT_CSS must not reference external resources or script-in-CSS; found {}:\n{}",
        violations.len(),
        violations.join("\n")
    );
}
