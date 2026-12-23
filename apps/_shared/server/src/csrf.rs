//! Session-bound double-submit CSRF check for browser mutations.

use http::HeaderMap;
use thiserror::Error;

use crate::cookies::read_cookie;
use crate::policy::ShellPolicy;

/// CSRF failure.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CsrfError {
    /// The CSRF cookie is missing.
    #[error("csrf cookie is missing")]
    MissingCookie,
    /// The CSRF header is missing.
    #[error("csrf header is missing")]
    MissingHeader,
    /// The no-JS form did not carry the CSRF hidden field.
    #[error("csrf form field is missing")]
    MissingFormField,
    /// Cookie and header differ.
    #[error("csrf tokens do not match")]
    Mismatch,
}

/// Verifies the double-submit token.
///
/// # Errors
///
/// Returns [`CsrfError`] when the cookie/header is missing or does not match.
pub fn verify(policy: &ShellPolicy, headers: &HeaderMap) -> Result<(), CsrfError> {
    let cookie_header = headers
        .get(http::header::COOKIE)
        .and_then(|value| value.to_str().ok());
    let cookie = read_cookie(cookie_header, &policy.csrf_cookie).ok_or(CsrfError::MissingCookie)?;
    let header = headers
        .get(policy.csrf_header.as_str())
        .and_then(|value| value.to_str().ok())
        .ok_or(CsrfError::MissingHeader)?;
    if constant_time_eq(cookie.as_bytes(), header.as_bytes()) {
        Ok(())
    } else {
        Err(CsrfError::Mismatch)
    }
}

/// Verifies the double-submit token for a no-JS form, where the token travels in
/// a hidden field instead of a request header.
///
/// The cookie half is unchanged: the session cookie is still the server-side
/// value, so a cross-site form cannot guess it.
///
/// # Errors
///
/// Returns [`CsrfError`] when the cookie or the hidden field is missing, or the
/// values differ.
pub fn verify_form_field(
    policy: &ShellPolicy,
    headers: &HeaderMap,
    submitted: Option<&str>,
) -> Result<(), CsrfError> {
    let cookie_header = headers
        .get(http::header::COOKIE)
        .and_then(|value| value.to_str().ok());
    let cookie = read_cookie(cookie_header, &policy.csrf_cookie).ok_or(CsrfError::MissingCookie)?;
    let submitted = submitted
        .filter(|value| !value.is_empty())
        .ok_or(CsrfError::MissingFormField)?;
    if constant_time_eq(cookie.as_bytes(), submitted.as_bytes()) {
        Ok(())
    } else {
        Err(CsrfError::Mismatch)
    }
}

/// Generates a 256-bit CSRF token (base64url, no padding).
///
/// # Panics
///
/// Panics if the OS RNG fails; the shell has no safe fallback for a token.
#[must_use]
pub fn new_csrf_token() -> String {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).expect("os rng");
    data_encoding::BASE64URL_NOPAD.encode(&bytes)
}

/// Compares two byte slices without an early exit on the first mismatch.
#[must_use]
pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (a, b) in left.iter().zip(right) {
        diff |= a ^ b;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderValue;

    fn headers(cookie: Option<&str>, csrf: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(cookie) = cookie {
            headers.insert(
                http::header::COOKIE,
                HeaderValue::from_str(cookie).expect("cookie"),
            );
        }
        if let Some(csrf) = csrf {
            headers.insert(
                http::HeaderName::from_static("x-flora-csrf"),
                HeaderValue::from_str(csrf).expect("csrf"),
            );
        }
        headers
    }

    #[test]
    fn matching_tokens_pass() {
        let policy = ShellPolicy::social();
        let headers = headers(Some("__Host-flora_csrf=abc123"), Some("abc123"));
        assert_eq!(verify(&policy, &headers), Ok(()));
    }

    #[test]
    fn missing_cookie_or_header_or_mismatch_fail() {
        let policy = ShellPolicy::social();
        assert_eq!(
            verify(&policy, &headers(None, Some("abc"))),
            Err(CsrfError::MissingCookie)
        );
        assert_eq!(
            verify(&policy, &headers(Some("__Host-flora_csrf=abc"), None)),
            Err(CsrfError::MissingHeader)
        );
        assert_eq!(
            verify(
                &policy,
                &headers(Some("__Host-flora_csrf=abc"), Some("abd"))
            ),
            Err(CsrfError::Mismatch)
        );
    }

    #[test]
    fn constant_time_eq_is_length_safe() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"ab"));
        assert!(!constant_time_eq(b"abc", b"abd"));
    }

    #[test]
    fn no_js_form_field_is_double_submitted_against_the_cookie() {
        let policy = ShellPolicy::gov();
        let request_headers = headers(Some("__Host-flora_csrf=abc123"), None);
        assert_eq!(
            verify_form_field(&policy, &request_headers, Some("abc123")),
            Ok(())
        );
        assert_eq!(
            verify_form_field(&policy, &request_headers, Some("abd123")),
            Err(CsrfError::Mismatch)
        );
        assert_eq!(
            verify_form_field(&policy, &request_headers, None),
            Err(CsrfError::MissingFormField)
        );
        assert_eq!(
            verify_form_field(&policy, &request_headers, Some("")),
            Err(CsrfError::MissingFormField)
        );
        assert_eq!(
            verify_form_field(&policy, &headers(None, None), Some("abc123")),
            Err(CsrfError::MissingCookie)
        );
    }
}
