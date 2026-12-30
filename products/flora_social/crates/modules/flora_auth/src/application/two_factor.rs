//! Shared TOTP second-factor check for login and step-up issuance.
//!
//! The stored secret is unsealed through [`TotpAtRest`]; an enabled account
//! whose stored secret is missing or cannot be unsealed fails closed as
//! [`SecondFactorOutcome::Misconfigured`].

use uuid::Uuid;

use crate::infrastructure::totp::verify_totp;
use crate::infrastructure::totp_at_rest::TotpAtRest;

/// Outcome of checking a submitted TOTP code against a stored account secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecondFactorOutcome {
    /// The account has no second factor enabled.
    NotEnabled,
    /// A valid TOTP code was supplied.
    Verified,
    /// The account needs a TOTP code and none was supplied.
    Required,
    /// The supplied code is wrong or malformed.
    Invalid,
    /// The account has 2FA enabled but the stored secret is unavailable;
    /// callers must fail closed.
    Misconfigured,
}

/// Checks the second factor for one account.
pub fn check_second_factor(
    totp: &TotpAtRest,
    user_uuid: Uuid,
    enabled: bool,
    stored_secret: Option<&str>,
    code: Option<&str>,
) -> SecondFactorOutcome {
    if !enabled {
        return SecondFactorOutcome::NotEnabled;
    }
    let Some(stored) = stored_secret.map(str::trim).filter(|s| !s.is_empty()) else {
        return SecondFactorOutcome::Misconfigured;
    };
    let Ok(secret) = totp.open(user_uuid, stored) else {
        return SecondFactorOutcome::Misconfigured;
    };
    let Some(code) = code.map(str::trim).filter(|c| !c.is_empty()) else {
        return SecondFactorOutcome::Required;
    };
    if verify_totp(Some(&secret), code) {
        SecondFactorOutcome::Verified
    } else {
        SecondFactorOutcome::Invalid
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::totp::current_totp_code;

    const USER: Uuid = Uuid::from_u128(0x2fa);
    const SECRET: &str = "JBSWY3DPEHPK3PXP";

    #[test]
    fn disabled_account_never_requires_a_code() {
        assert_eq!(
            check_second_factor(&TotpAtRest::plain(), USER, false, None, None),
            SecondFactorOutcome::NotEnabled
        );
        assert_eq!(
            check_second_factor(
                &TotpAtRest::plain(),
                USER,
                false,
                Some(SECRET),
                Some("000000")
            ),
            SecondFactorOutcome::NotEnabled
        );
    }

    #[test]
    fn enabled_account_requires_a_code_before_verifying() {
        assert_eq!(
            check_second_factor(&TotpAtRest::plain(), USER, true, Some(SECRET), None),
            SecondFactorOutcome::Required
        );
        assert_eq!(
            check_second_factor(&TotpAtRest::plain(), USER, true, Some(SECRET), Some("   ")),
            SecondFactorOutcome::Required
        );
    }

    #[test]
    fn valid_code_verifies_and_wrong_code_is_invalid() {
        let code = current_totp_code(SECRET).expect("totp code");
        assert_eq!(
            check_second_factor(&TotpAtRest::plain(), USER, true, Some(SECRET), Some(&code)),
            SecondFactorOutcome::Verified
        );
        let wrong = if code == "000000" { "111111" } else { "000000" };
        assert_eq!(
            check_second_factor(&TotpAtRest::plain(), USER, true, Some(SECRET), Some(wrong)),
            SecondFactorOutcome::Invalid
        );
    }

    #[test]
    fn missing_or_unreadable_secret_fails_closed() {
        assert_eq!(
            check_second_factor(&TotpAtRest::plain(), USER, true, None, Some("123456")),
            SecondFactorOutcome::Misconfigured
        );
        assert_eq!(
            check_second_factor(&TotpAtRest::plain(), USER, true, Some("  "), Some("123456")),
            SecondFactorOutcome::Misconfigured
        );
        // A sealed envelope cannot be opened in plaintext mode.
        assert_eq!(
            check_second_factor(
                &TotpAtRest::plain(),
                USER,
                true,
                Some("v1:k1:bm9uY2U=:Y3Q="),
                Some("123456")
            ),
            SecondFactorOutcome::Misconfigured
        );
    }
}
