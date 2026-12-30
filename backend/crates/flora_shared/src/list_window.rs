//! Shared ceiling for `skip`/`page` pagination inputs.
//!
//! List and search endpoints accept a client-supplied offset. Unbounded
//! offsets force expensive index walks or huge SQL `OFFSET` scans, so modules
//! clamp the value to [`MAX_LIST_SKIP`] before it reaches a repository.

/// Maximum accepted `skip` for list/search endpoints.
pub const MAX_LIST_SKIP: i32 = 1_000;

/// Clamps a client-supplied `skip` into `0..=MAX_LIST_SKIP`.
#[must_use]
pub fn bounded_skip(skip: i32) -> i32 {
    skip.clamp(0, MAX_LIST_SKIP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_skip_clamps_negative_and_oversized_offsets() {
        assert_eq!(bounded_skip(-5), 0);
        assert_eq!(bounded_skip(42), 42);
        assert_eq!(bounded_skip(MAX_LIST_SKIP), MAX_LIST_SKIP);
        assert_eq!(bounded_skip(MAX_LIST_SKIP + 1), MAX_LIST_SKIP);
        assert_eq!(bounded_skip(i32::MAX), MAX_LIST_SKIP);
    }
}
