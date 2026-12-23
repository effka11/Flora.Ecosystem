//! Unit tests for the pure login-handoff surface (`login_handoff.test.ts` parity).
//!
//! The SoT is a module-scope singleton that reads `Date.now()`; here the same contracts are
//! exercised on an ordinary instance with an injected clock. The two cases that could only
//! assert "no browser storage global exists" in vitest are pinned as what the Rust shape
//! actually guarantees: nothing is shared between instances, and nothing survives one.

use crate::login_handoff::{DEFAULT_TTL_MS, LoginHandoff};

const NOW_MS: i64 = 1_000_000;
const OWNER: &str = "user@example.com";
const PASSWORD: &str = "s3cret";

#[test]
fn default_ttl_is_90_seconds() {
    assert_eq!(DEFAULT_TTL_MS, 90_000);
}

#[test]
fn stash_in_one_instance_is_invisible_to_another() {
    let mut first = LoginHandoff::new();
    let mut second = LoginHandoff::new();

    first.stash(OWNER, PASSWORD, None, NOW_MS);

    assert_eq!(second.take(OWNER, NOW_MS), None);
    assert_eq!(first.take(OWNER, NOW_MS), Some(PASSWORD.to_string()));
}

#[test]
fn nothing_survives_a_fresh_instance() {
    let mut first = LoginHandoff::new();
    first.stash(OWNER, PASSWORD, None, NOW_MS);
    drop(first);

    let mut second = LoginHandoff::new();
    assert_eq!(second.take(OWNER, NOW_MS), None);
}

#[test]
fn take_returns_the_password_once_then_none() {
    let mut handoff = LoginHandoff::new();
    handoff.stash(OWNER, PASSWORD, None, NOW_MS);

    assert_eq!(handoff.take(OWNER, NOW_MS), Some(PASSWORD.to_string()));
    assert_eq!(handoff.take(OWNER, NOW_MS), None);
}

#[test]
fn take_returns_none_when_nothing_was_stashed() {
    let mut handoff = LoginHandoff::new();
    assert_eq!(handoff.take(OWNER, NOW_MS), None);
}

#[test]
fn returns_the_password_while_still_within_the_ttl() {
    let mut handoff = LoginHandoff::new();
    handoff.stash(OWNER, PASSWORD, Some(90_000), NOW_MS);

    assert_eq!(
        handoff.take(OWNER, NOW_MS + 89_000),
        Some(PASSWORD.to_string())
    );
}

#[test]
fn returns_none_once_the_ttl_has_elapsed_by_wall_clock() {
    let mut handoff = LoginHandoff::new();
    handoff.stash(OWNER, PASSWORD, Some(90_000), NOW_MS);

    assert_eq!(handoff.take(OWNER, NOW_MS + 90_001), None);
}

#[test]
fn expiry_is_inclusive_of_the_expiry_instant() {
    let mut handoff = LoginHandoff::new();
    handoff.stash(OWNER, PASSWORD, Some(90_000), NOW_MS);

    assert_eq!(handoff.take(OWNER, NOW_MS + 90_000), None);
}

#[test]
fn defaults_the_ttl_to_90s_when_not_provided() {
    let mut handoff = LoginHandoff::new();
    handoff.stash(OWNER, PASSWORD, None, NOW_MS);

    assert_eq!(
        handoff.take(OWNER, NOW_MS + 89_999),
        Some(PASSWORD.to_string())
    );
}

#[test]
fn defaults_the_ttl_to_90s_when_not_provided_and_expired() {
    let mut handoff = LoginHandoff::new();
    handoff.stash(OWNER, PASSWORD, None, NOW_MS);

    assert_eq!(handoff.take(OWNER, NOW_MS + 90_001), None);
}

#[test]
fn a_negative_ttl_is_clamped_to_zero() {
    let mut handoff = LoginHandoff::new();
    handoff.stash(OWNER, PASSWORD, Some(-5), NOW_MS);

    assert_eq!(handoff.take(OWNER, NOW_MS), None);
}

#[test]
fn does_not_hand_the_password_to_a_different_owner() {
    let mut handoff = LoginHandoff::new();
    handoff.stash("owner-a@example.com", PASSWORD, None, NOW_MS);

    assert_eq!(handoff.take("owner-b@example.com", NOW_MS), None);
}

#[test]
fn consumes_the_slot_even_on_an_owner_mismatch() {
    let mut handoff = LoginHandoff::new();
    handoff.stash("owner-a@example.com", PASSWORD, None, NOW_MS);

    assert_eq!(handoff.take("owner-b@example.com", NOW_MS), None);
    // The rightful owner also gets nothing: the mismatched take already dropped the entry.
    assert_eq!(handoff.take("owner-a@example.com", NOW_MS), None);
}

#[test]
fn clear_drops_a_pending_stash() {
    let mut handoff = LoginHandoff::new();
    handoff.stash(OWNER, PASSWORD, None, NOW_MS);

    handoff.clear();

    assert_eq!(handoff.take(OWNER, NOW_MS), None);
}

#[test]
fn clear_is_a_no_op_when_nothing_was_stashed() {
    let mut handoff = LoginHandoff::new();
    handoff.clear();
    handoff.clear();

    assert_eq!(handoff.take(OWNER, NOW_MS), None);
}

#[test]
fn treats_padded_mixed_case_owners_as_the_same_account() {
    let mut handoff = LoginHandoff::new();
    handoff.stash("  ABC ", PASSWORD, None, NOW_MS);

    assert_eq!(handoff.take("abc", NOW_MS), Some(PASSWORD.to_string()));
}

#[test]
fn normalizes_the_owner_given_to_take_the_same_way() {
    let mut handoff = LoginHandoff::new();
    handoff.stash("abc", PASSWORD, None, NOW_MS);

    assert_eq!(handoff.take("  ABC ", NOW_MS), Some(PASSWORD.to_string()));
}

#[test]
fn does_not_stash_a_blank_owner() {
    let mut handoff = LoginHandoff::new();
    handoff.stash("   ", PASSWORD, None, NOW_MS);

    assert_eq!(handoff.take("", NOW_MS), None);
}

#[test]
fn does_not_stash_a_blank_or_whitespace_only_password() {
    let mut handoff = LoginHandoff::new();
    handoff.stash(OWNER, "   ", None, NOW_MS);

    assert_eq!(handoff.take(OWNER, NOW_MS), None);
}

#[test]
fn a_rejected_stash_does_not_clobber_a_previously_valid_one() {
    let mut handoff = LoginHandoff::new();
    handoff.stash(OWNER, PASSWORD, None, NOW_MS);
    handoff.stash("", "ignored", None, NOW_MS);
    handoff.stash(OWNER, "   ", None, NOW_MS);

    assert_eq!(handoff.take(OWNER, NOW_MS), Some(PASSWORD.to_string()));
}

#[test]
fn a_later_stash_replaces_an_earlier_one_instead_of_stacking() {
    let mut handoff = LoginHandoff::new();
    handoff.stash("owner-a@example.com", "first", None, NOW_MS);
    handoff.stash("owner-b@example.com", "second", None, NOW_MS);

    assert_eq!(
        handoff.take("owner-b@example.com", NOW_MS),
        Some("second".to_string())
    );
}

#[test]
fn debug_redacts_the_password() {
    let mut handoff = LoginHandoff::new();
    handoff.stash(OWNER, PASSWORD, None, NOW_MS);

    let rendered = format!("{handoff:?}");
    assert!(!rendered.contains(PASSWORD), "{rendered}");
    assert!(rendered.contains("<redacted>"), "{rendered}");
    assert!(rendered.contains(OWNER), "{rendered}");
}

#[test]
fn debug_of_an_empty_handoff_reports_no_entry() {
    let rendered = format!("{:?}", LoginHandoff::new());
    assert!(rendered.contains("<none>"), "{rendered}");
}
