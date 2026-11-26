//! CSP baseline for shell responses.
//!
//! `style-src-attr 'none'` forbids inline style attributes; dynamic values go
//! through `flora-ui::style_props`/`style.setProperty`. `script-src` carries a
//! per-response nonce and Trusted Types are required.

use thiserror::Error;

/// Invalid CSP nonce.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CspError {
    /// The nonce is empty, too long or contains characters outside base64.
    #[error("invalid CSP nonce")]
    InvalidNonce,
    /// A report group name contains unsafe characters.
    #[error("invalid CSP report group")]
    InvalidReportGroup,
    /// A `frame-src` source is not an absolute origin.
    #[error("invalid CSP frame source")]
    InvalidFrameSource,
}

/// Generates a 128-bit CSP nonce (base64url, no padding).
///
/// # Errors
///
/// Returns the platform RNG error.
pub fn nonce() -> Result<String, getrandom::Error> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes)?;
    Ok(data_encoding::BASE64URL_NOPAD.encode(&bytes))
}

/// Builds the `Content-Security-Policy` value.
///
/// # Errors
///
/// Returns [`CspError`] for a malformed nonce or report group.
pub fn content_security_policy(nonce: &str, report_to: Option<&str>) -> Result<String, CspError> {
    content_security_policy_with_frames(nonce, report_to, &[])
}

/// Builds the `Content-Security-Policy` value with explicit `frame-src`
/// origins.
///
/// The origin bridge needs exactly one framed origin (the messaging origin) on
/// the shell opener; every other shell page keeps `frame-src 'none'`. Each
/// source is validated as an absolute `http(s)` origin before it reaches the
/// header, so a configuration value cannot inject a directive.
///
/// # Errors
///
/// Returns [`CspError`] for a malformed nonce, report group or frame source.
pub fn content_security_policy_with_frames(
    nonce: &str,
    report_to: Option<&str>,
    frame_src: &[&str],
) -> Result<String, CspError> {
    let mut frames = Vec::with_capacity(frame_src.len());
    for source in frame_src {
        frames.push(frame_source(source).ok_or(CspError::InvalidFrameSource)?);
    }
    build_policy(nonce, report_to, &frames)
}

fn build_policy(
    nonce: &str,
    report_to: Option<&str>,
    frame_src: &[String],
) -> Result<String, CspError> {
    if !(16..=128).contains(&nonce.len())
        || !nonce
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '+' | '/' | '='))
    {
        return Err(CspError::InvalidNonce);
    }
    if let Some(group) = report_to
        && (group.is_empty()
            || !group
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_')))
    {
        return Err(CspError::InvalidReportGroup);
    }

    let mut directives = vec![
        "default-src 'self'".to_string(),
        format!("script-src 'self' 'nonce-{nonce}' 'wasm-unsafe-eval'"),
        format!("style-src 'self' 'nonce-{nonce}'"),
        "style-src-attr 'none'".to_string(),
        "img-src 'self' blob:".to_string(),
        "media-src 'self'".to_string(),
        "font-src 'self'".to_string(),
        "connect-src 'self'".to_string(),
        "worker-src 'self'".to_string(),
        "manifest-src 'self'".to_string(),
        if frame_src.is_empty() {
            "frame-src 'none'".to_string()
        } else {
            format!("frame-src {}", frame_src.join(" "))
        },
        "frame-ancestors 'none'".to_string(),
        "form-action 'self'".to_string(),
        "base-uri 'none'".to_string(),
        "object-src 'none'".to_string(),
        "require-trusted-types-for 'script'".to_string(),
        // One named policy for inert navigation parsing in the first-party
        // loader; every other policy name and every string sink stays blocked.
        "trusted-types flora-router".to_string(),
    ];
    if let Some(group) = report_to {
        directives.push(format!("report-to {group}"));
    }
    Ok(directives.join("; "))
}

/// Validates one CSP `frame-src` source: an absolute `http(s)` origin with a
/// host and an optional numeric port, or the `blob:` scheme keyword. Scheme
/// keywords other than `blob:`, paths, wildcards and separators are rejected.
#[must_use]
pub fn frame_source(value: &str) -> Option<String> {
    let trimmed = value.trim().trim_end_matches('/');
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    // Firefox checks a sandboxed iframe's anchor download against the top-level
    // `frame-src`; the chat share export hands the card over as a same-origin
    // blob URL (P6-4).
    if trimmed == "blob:" {
        return Some("blob:".to_string());
    }
    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))?;
    if rest.is_empty() {
        return None;
    }
    let mut host = rest;
    if let Some((candidate, port)) = rest.rsplit_once(':') {
        if port.is_empty() || !port.chars().all(|ch| ch.is_ascii_digit()) {
            return None;
        }
        host = candidate;
    }
    if host.is_empty()
        || !host
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | '[' | ']'))
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// Baseline `Permissions-Policy` value.
pub const PERMISSIONS_POLICY: &str = "camera=(), microphone=(), geolocation=(), payment=(), usb=()";

/// Messaging-origin policy: the chat records voice messages, so the origin
/// itself may use the microphone. Every other feature stays off, and the shell
/// page that frames the chat must delegate `microphone` to this origin
/// (`FramePolicy::permissions_policy`).
pub const MESSAGING_PERMISSIONS_POLICY: &str =
    "camera=(), microphone=(self), geolocation=(), payment=(), usb=()";

/// Baseline `Referrer-Policy` value.
pub const REFERRER_POLICY: &str = "strict-origin-when-cross-origin";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_forbids_inline_and_requires_trusted_types() {
        let csp = content_security_policy("0123456789abcdef", Some("flora-csp")).expect("csp");
        assert!(csp.contains("style-src-attr 'none'"));
        assert!(csp.contains("require-trusted-types-for 'script'"));
        assert!(csp.contains("trusted-types flora-router"));
        assert!(csp.contains("'nonce-0123456789abcdef'"));
        assert!(csp.contains("form-action 'self'"));
        assert!(csp.contains("frame-ancestors 'none'"));
        assert!(csp.contains("report-to flora-csp"));
        assert!(csp.contains("'wasm-unsafe-eval'"));
        assert!(!csp.contains("unsafe-inline"));
        assert!(!csp.contains("'unsafe-eval'"));
    }

    #[test]
    fn frame_sources_are_allow_listed_origins() {
        let csp = content_security_policy_with_frames(
            "0123456789abcdef",
            None,
            &["https://messaging.flora-s.net"],
        )
        .expect("csp");
        assert!(csp.contains("frame-src https://messaging.flora-s.net"));
        assert!(csp.contains("frame-ancestors 'none'"));
        let csp = content_security_policy_with_frames(
            "0123456789abcdef",
            None,
            &["https://messaging.flora-s.net", "blob:"],
        )
        .expect("blob frames");
        assert!(csp.contains("frame-src https://messaging.flora-s.net blob:"));
        let csp = content_security_policy_with_frames("0123456789abcdef", None, &[])
            .expect("empty frames");
        assert!(csp.contains("frame-src 'none'"));
        assert_eq!(
            content_security_policy_with_frames("0123456789abcdef", None, &["'self'"]),
            Err(CspError::InvalidFrameSource)
        );
        for bad in [
            "https://messaging.flora-s.net/path",
            "https://messaging.flora-s.net?x=1",
            "*",
            "messaging.flora-s.net",
            "https://messaging.flora-s.net:bad",
            "https://",
        ] {
            assert_eq!(
                content_security_policy_with_frames("0123456789abcdef", None, &[bad]),
                Err(CspError::InvalidFrameSource),
                "{bad}"
            );
        }
        assert_eq!(
            frame_source("http://127.0.0.1:8083").as_deref(),
            Some("http://127.0.0.1:8083")
        );
        assert_eq!(
            frame_source("https://messaging.flora-s.net/").as_deref(),
            Some("https://messaging.flora-s.net")
        );
    }

    #[test]
    fn rejects_bad_nonce_and_report_group() {
        assert_eq!(
            content_security_policy("short", None),
            Err(CspError::InvalidNonce)
        );
        assert_eq!(
            content_security_policy("0123456789abcdef", Some("bad group")),
            Err(CspError::InvalidReportGroup)
        );
    }
}
