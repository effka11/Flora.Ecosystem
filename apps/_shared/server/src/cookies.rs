//! Cookie construction and parsing for the shell edge.
//!
//! Session and CSRF cookies use the `__Host-` convention (`Path=/`, `Secure`,
//! no `Domain`). CSRF is the session-bound double-submit token: browser-readable
//! by design, echoed in `x-flora-csrf`.

use thiserror::Error;

use crate::policy::ShellPolicy;

/// Invalid cookie value.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CookieError {
    /// The value contains characters that could break the header.
    #[error("invalid cookie value")]
    InvalidValue,
}

/// Session refresh cookie (`HttpOnly`, `SameSite=Strict`, `Path=/`).
///
/// # Errors
///
/// Returns [`CookieError`] for an unsafe value.
pub fn refresh_cookie(
    policy: &ShellPolicy,
    value: &str,
    max_age_seconds: u64,
) -> Result<String, CookieError> {
    validate_value(value)?;
    Ok(format!(
        "{}={value}; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age={max_age_seconds}; Priority=High",
        policy.session_cookie
    ))
}

/// Clears the session cookie.
///
/// # Errors
///
/// The empty value is always valid.
pub fn clear_refresh_cookie(policy: &ShellPolicy) -> Result<String, CookieError> {
    refresh_cookie(policy, "", 0)
}

/// Session-bound double-submit CSRF cookie (no `HttpOnly`).
///
/// # Errors
///
/// Returns [`CookieError`] for an unsafe value.
pub fn csrf_cookie(policy: &ShellPolicy, value: &str) -> Result<String, CookieError> {
    validate_value(value)?;
    Ok(format!(
        "{}={value}; Path=/; Secure; SameSite=Strict; Priority=Medium",
        policy.csrf_cookie
    ))
}

/// Clears the CSRF cookie.
///
/// # Errors
///
/// The empty value is always valid.
pub fn clear_csrf_cookie(policy: &ShellPolicy) -> Result<String, CookieError> {
    Ok(format!(
        "{}=; Path=/; Secure; SameSite=Strict; Max-Age=0; Priority=Medium",
        policy.csrf_cookie
    ))
}

/// `Clear-Site-Data` value used on logout.
pub const CLEAR_SITE_DATA: &str = "\"cookies\", \"storage\"";

/// Reads one cookie from a `Cookie` header.
#[must_use]
pub fn read_cookie<'a>(header: Option<&'a str>, name: &str) -> Option<&'a str> {
    let header = header?;
    for pair in header.split(';') {
        let Some((key, value)) = pair.trim().split_once('=') else {
            continue;
        };
        if key == name {
            return Some(value);
        }
    }
    None
}

fn validate_value(value: &str) -> Result<(), CookieError> {
    if value
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace() || matches!(ch, ';' | ',' | '\\' | '"'))
    {
        return Err(CookieError::InvalidValue);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_cookie_is_host_hardened() {
        let policy = ShellPolicy::social();
        let cookie = refresh_cookie(&policy, "token-1", 604_800).expect("cookie");
        assert!(cookie.starts_with("__Host-flora_refresh=token-1;"));
        assert!(cookie.contains("HttpOnly"));
        assert!(cookie.contains("Secure"));
        assert!(cookie.contains("SameSite=Strict"));
        assert!(!cookie.contains("Domain="));
    }

    #[test]
    fn csrf_cookie_is_browser_readable_and_hardened() {
        let policy = ShellPolicy::social();
        let cookie = csrf_cookie(&policy, "csrf-1").expect("cookie");
        assert!(cookie.starts_with("__Host-flora_csrf=csrf-1;"));
        assert!(!cookie.contains("HttpOnly"));
        assert!(cookie.contains("Secure"));
        assert!(cookie.contains("SameSite=Strict"));
    }

    #[test]
    fn rejects_header_breaking_values() {
        let policy = ShellPolicy::social();
        for value in ["a;b", "a b", "a\r\nb", "a,b"] {
            assert_eq!(
                refresh_cookie(&policy, value, 1),
                Err(CookieError::InvalidValue),
                "{value:?}"
            );
        }
    }

    #[test]
    fn reads_cookie_by_exact_name() {
        let header = "a=1; __Host-flora_csrf=abc; __Host-flora_refresh=xyz";
        assert_eq!(read_cookie(Some(header), "__Host-flora_csrf"), Some("abc"));
        assert_eq!(
            read_cookie(Some(header), "__Host-flora_refresh"),
            Some("xyz")
        );
        assert_eq!(read_cookie(Some(header), "flora_csrf"), None);
        assert_eq!(read_cookie(None, "x"), None);
    }
}
