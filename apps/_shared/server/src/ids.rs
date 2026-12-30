//! Canonical hyphenated UUID validation for upstream path segments.

/// Whether `value` is a 36-character hyphenated UUID string
/// (`8-4-4-4-12` hex digits). Path interpolation is only safe for such values.
#[must_use]
pub fn valid_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        let hyphen = matches!(index, 8 | 13 | 18 | 23);
        if hyphen {
            if *byte != b'-' {
                return false;
            }
        } else if !byte.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_uuid_accepts_canonical_and_rejects_injection() {
        assert!(valid_uuid("0191a000-0000-7000-8000-0000000000a1"));
        assert!(valid_uuid("0191A000-0000-7000-8000-0000000000A1"));
        for bad in [
            "",
            "not-a-uuid",
            "0191a000-0000-7000-8000-0000000000a",
            "0191a000-0000-7000-8000-0000000000a1/../x",
            "0191a0000000700080000000000000a1",
            "0191a000-0000-7000-8000-0000000000zz",
        ] {
            assert!(!valid_uuid(bad), "{bad}");
        }
    }
}
