#![forbid(unsafe_code)]
//! Origin-bridge client state machine for the `chat` route group
//! (`origin_bridge.md` §2–§3).
//!
//! The shell page hands a one-time ticket to this document through
//! `postMessage`; this module validates the sender, consumes the closed message
//! set, exchanges the ticket for a bridge token and schedules renewal. All
//! decisions are host-testable; [`crate::web_chat`] is the thin DOM/fetch
//! adapter.
//!
//! `postMessage` payloads are JSON **text** (the shell serializes the closed
//! shape); the entry does not accept arbitrary objects or extra fields.
//!
//! Fail closed: a message from a foreign origin, from an untrusted window, with
//! extra fields, a malformed ticket or a stale expiry is ignored, and a token
//! the shell did not mint for `aud=messaging` is never stored.

use flora_client_api_contracts::{BridgeExchangeRequest, BridgeToken};
use serde::Deserialize;
use thiserror::Error;

/// Message the chat document sends to its shell parent/opener when ready.
pub const MESSAGE_READY: &str = "bridge:ready";
/// Shell → chat: a one-time ticket.
pub const MESSAGE_TICKET: &str = "bridge:ticket";
/// Chat → shell: request a fresh ticket before the token expires.
pub const MESSAGE_RENEW: &str = "bridge:renew";
/// Chat → shell: the bridge token is live and the proxy answered.
pub const MESSAGE_CONNECTED: &str = "bridge:connected";
/// Chat → shell: the exchange or the proxy probe failed.
pub const MESSAGE_ERROR: &str = "bridge:error";
/// Shell → chat: lock the surface and drop the token.
pub const MESSAGE_LOCK: &str = "bridge:lock";
/// Shell → chat: the session ended.
pub const MESSAGE_LOGOUT: &str = "bridge:logout";
/// Chat → shell: the surface is locked and the token is dropped (ack for
/// `bridge:lock` and for a self-lock at token expiry).
pub const MESSAGE_LOCKED: &str = "bridge:locked";
/// Chat → shell: the session ended and the local plaintext caches are wiped
/// (ack for `bridge:logout`); owner-scoped sealed v2 stores survive.
pub const MESSAGE_LOGGED_OUT: &str = "bridge:logged-out";

/// Renew this many seconds before the bridge token expires (`origin_bridge.md` §3).
pub const RENEW_LEAD_SECONDS: i64 = 60;

/// Retry a renewal that produced no new token this many seconds before the
/// token expires; without a token by `exp` the chat locks.
pub const RENEW_RETRY_LEAD_SECONDS: i64 = 30;

/// Re-announce this document once if the shell has not answered the first
/// `bridge:ready` within this many seconds (slow wasm load or a lost message).
pub const READY_RETRY_SECONDS: i64 = 2;

/// Largest accepted `postMessage` payload, bytes.
pub const MAX_MESSAGE_BYTES: usize = 2048;

/// Shell exchange path.
pub const BRIDGE_EXCHANGE_PATH: &str = "/api/bridge/exchange";

/// Shell proxy path used as the connectivity probe after a token is issued.
pub const UNREAD_COUNT_PATH: &str = "/api/messaging/unread-count";

/// Reads the server-rendered unlock idle lease (`data-flora-idle-seconds`).
///
/// A missing, malformed or non-positive value falls back to `max`, and a larger
/// value is clamped: the page may shorten its own lease but never outlive the
/// token-compatible maximum (`origin_bridge.md` §3).
#[must_use]
pub fn idle_lease_seconds(raw: Option<&str>, max: i64) -> i64 {
    let max = max.max(1);
    raw.and_then(|value| value.trim().parse::<i64>().ok())
        .filter(|seconds| *seconds >= 1)
        .map_or(max, |seconds| seconds.min(max))
}

/// Closed shell → chat message set.
#[derive(Debug, Clone)]
pub enum RemoteMessage {
    /// Hand a ticket to the exchange.
    Ticket {
        /// Validated exchange request (ticket pattern enforced by the generated
        /// contract).
        request: BridgeExchangeRequest,
        /// Grant expiry, unix seconds.
        exp: i64,
        /// Signed-in account id from the shell page, when it named one.
        user_uuid: Option<String>,
    },
    /// Request a new ticket from the shell.
    Renew,
    /// Lock the surface and drop the token.
    Lock,
    /// The session ended; same effect as [`Self::Lock`].
    Logout,
}

/// Handshake failure. Every variant tells the user to reopen chat from Flora.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BridgeError {
    /// The exchange URL cannot be built from the shell origin.
    #[error("bridge shell origin is invalid")]
    InvalidOrigin,
    /// The exchange response is not a 200 with the closed token shape.
    #[error("bridge exchange was rejected")]
    ExchangeRejected,
    /// The token is already expired or carries no usable lifetime.
    #[error("bridge token is expired")]
    Expired,
    /// The proxy probe answered outside the closed shape.
    #[error("bridge proxy probe failed")]
    ProbeFailed,
}

/// Validates one `postMessage` payload.
///
/// `source_origin` is `MessageEvent.origin`, `source_is_trusted` compares
/// `MessageEvent.source` with the shell window this document was opened from,
/// and `expected_origin` is the shell origin rendered into the page. All three
/// must agree before any field is read.
#[must_use]
pub fn accept_message(
    source_origin: &str,
    source_is_trusted: bool,
    expected_origin: &str,
    data: &str,
    now: i64,
) -> Option<RemoteMessage> {
    if !source_is_trusted
        || normalize(source_origin) != normalize(expected_origin)
        || data.len() > MAX_MESSAGE_BYTES
    {
        return None;
    }
    let raw: RawMessage = serde_json::from_str(data).ok()?;
    match raw {
        RawMessage::Ticket {
            ticket,
            exp,
            user_uuid,
        } => {
            // The ticket is a wire DTO, not a free-form string: the generated
            // contract enforces the 128-bit lowercase hex shape.
            let request: BridgeExchangeRequest =
                serde_json::from_value(serde_json::json!({ "ticket": ticket })).ok()?;
            if exp <= now || exp > now.saturating_add(300) {
                return None;
            }
            let user_uuid = match user_uuid {
                Some(value) if is_canonical_uuid(&value) => Some(value),
                Some(_) => return None,
                None => None,
            };
            Some(RemoteMessage::Ticket {
                request,
                exp,
                user_uuid,
            })
        }
        RawMessage::Renew => Some(RemoteMessage::Renew),
        RawMessage::Lock => Some(RemoteMessage::Lock),
        RawMessage::Logout => Some(RemoteMessage::Logout),
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
enum RawMessage {
    #[serde(rename = "bridge:ticket")]
    Ticket {
        ticket: String,
        exp: i64,
        #[serde(default, rename = "userUuid")]
        user_uuid: Option<String>,
    },
    #[serde(rename = "bridge:renew")]
    Renew,
    #[serde(rename = "bridge:lock")]
    Lock,
    #[serde(rename = "bridge:logout")]
    Logout,
}

/// Exchange URL derived from the shell origin rendered into the page.
///
/// # Errors
///
/// Returns [`BridgeError::InvalidOrigin`] for a non-absolute or malformed
/// origin.
pub fn exchange_url(shell_origin: &str) -> Result<String, BridgeError> {
    let origin = origin_only(shell_origin).ok_or(BridgeError::InvalidOrigin)?;
    Ok(format!("{origin}{BRIDGE_EXCHANGE_PATH}"))
}

/// Unread-count URL for the proxy probe.
///
/// # Errors
///
/// Returns [`BridgeError::InvalidOrigin`] for a malformed shell origin.
pub fn unread_url(shell_origin: &str) -> Result<String, BridgeError> {
    let origin = origin_only(shell_origin).ok_or(BridgeError::InvalidOrigin)?;
    Ok(format!("{origin}{UNREAD_COUNT_PATH}"))
}

/// JSON body of the exchange POST (ticket in the body, never in the URL).
///
/// # Errors
///
/// Returns [`BridgeError::ExchangeRejected`] when serialization fails.
pub fn exchange_body(request: &BridgeExchangeRequest) -> Result<String, BridgeError> {
    serde_json::to_string(request).map_err(|_| BridgeError::ExchangeRejected)
}

/// Parses the exchange response into a token usable at `now`.
///
/// # Errors
///
/// Returns [`BridgeError::ExchangeRejected`] for a non-200 status or a body
/// outside the closed `BridgeToken` shape, and [`BridgeError::Expired`] for a
/// token whose lifetime already ended.
pub fn parse_exchange(status: u16, body: &str, now: i64) -> Result<BridgeToken, BridgeError> {
    if status != 200 {
        return Err(BridgeError::ExchangeRejected);
    }
    let token: BridgeToken =
        serde_json::from_str(body).map_err(|_| BridgeError::ExchangeRejected)?;
    if token.exp <= now {
        return Err(BridgeError::Expired);
    }
    Ok(token)
}

/// When the chat asks the shell for a new ticket.
#[must_use]
pub const fn renewal_due(exp: i64) -> i64 {
    let due = exp.saturating_sub(RENEW_LEAD_SECONDS);
    if due < 0 { 0 } else { due }
}

/// When the chat retries a renewal that produced no new token.
#[must_use]
pub const fn renewal_retry_due(exp: i64) -> i64 {
    let due = exp.saturating_sub(RENEW_RETRY_LEAD_SECONDS);
    if due < 0 { 0 } else { due }
}

/// Parses the probe body `{ "unreadCount": <non-negative integer> }`.
#[must_use]
pub fn parse_unread_count(body: &str) -> Option<u64> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    value.get("unreadCount")?.as_u64()
}

fn normalize(value: &str) -> String {
    value.trim().trim_end_matches('/').to_ascii_lowercase()
}

/// Canonical UUID shape the shell renders into the opener page.
fn is_canonical_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 8 | 13 | 18 | 23) {
            if *byte != b'-' {
                return false;
            }
        } else if !byte.is_ascii_hexdigit() || byte.is_ascii_uppercase() {
            return false;
        }
    }
    true
}

/// An absolute `http(s)` origin with no path, query, fragment, userinfo or
/// backslash; the only accepted trailing slash is stripped.
pub(crate) fn origin_only(value: &str) -> Option<String> {
    let trimmed = value.trim().trim_end_matches('/');
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))?;
    if rest.is_empty()
        || rest
            .chars()
            .any(|ch| matches!(ch, '/' | '?' | '#' | '@' | '\\'))
    {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHELL: &str = "https://social.flora-s.net";
    const TICKET: &str = "0123456789abcdef0123456789abcdef";

    fn ticket_message(exp: i64) -> String {
        serde_json::json!({ "type": MESSAGE_TICKET, "ticket": TICKET, "exp": exp }).to_string()
    }

    #[test]
    fn a_trusted_ticket_from_the_shell_origin_is_accepted() {
        let message =
            accept_message(SHELL, true, SHELL, &ticket_message(1_100), 1_000).expect("ticket");
        match message {
            RemoteMessage::Ticket {
                request,
                exp,
                user_uuid,
            } => {
                assert_eq!(request.ticket.as_str(), TICKET);
                assert_eq!(exp, 1_100);
                assert!(user_uuid.is_none());
            }
            other => panic!("expected ticket, got {other:?}"),
        }
    }

    #[test]
    fn ticket_carries_the_optional_account_hint() {
        let user = "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d";
        let data = serde_json::json!({
            "type": MESSAGE_TICKET,
            "ticket": TICKET,
            "exp": 1_100,
            "userUuid": user,
        })
        .to_string();
        match accept_message(SHELL, true, SHELL, &data, 1_000).expect("ticket with user") {
            RemoteMessage::Ticket { user_uuid, .. } => {
                assert_eq!(user_uuid.as_deref(), Some(user));
            }
            other => panic!("expected ticket, got {other:?}"),
        }
        for bad in [
            user.to_ascii_uppercase(),
            "not-a-uuid".to_string(),
            "../../me".to_string(),
        ] {
            let data = serde_json::json!({
                "type": MESSAGE_TICKET,
                "ticket": TICKET,
                "exp": 1_100,
                "userUuid": bad,
            })
            .to_string();
            assert!(
                accept_message(SHELL, true, SHELL, &data, 1_000).is_none(),
                "{bad}"
            );
        }
    }

    #[test]
    fn foreign_origin_source_or_shape_is_ignored() {
        let data = ticket_message(1_100);
        assert!(accept_message("https://evil.example", true, SHELL, &data, 1_000).is_none());
        assert!(accept_message(SHELL, false, SHELL, &data, 1_000).is_none());
        assert!(
            accept_message(
                SHELL,
                true,
                SHELL,
                r#"{"type":"bridge:ticket","ticket":"x"}"#,
                1_000
            )
            .is_none(),
            "the message is closed"
        );
        assert!(
            accept_message(
                SHELL,
                true,
                SHELL,
                &serde_json::json!({
                    "type": MESSAGE_TICKET,
                    "ticket": TICKET.to_ascii_uppercase(),
                    "exp": 1_100,
                })
                .to_string(),
                1_000,
            )
            .is_none(),
            "the ticket pattern is enforced by the generated contract"
        );
        assert!(
            accept_message(
                SHELL,
                true,
                SHELL,
                &serde_json::json!({ "type": MESSAGE_TICKET, "ticket": TICKET, "exp": 1_100, "x": 1 })
                    .to_string(),
                1_000,
            )
            .is_none(),
            "extra fields are rejected"
        );
        assert!(
            accept_message(
                SHELL,
                true,
                SHELL,
                &"x".repeat(MAX_MESSAGE_BYTES + 1),
                1_000
            )
            .is_none()
        );
    }

    #[test]
    fn stale_or_overlong_ticket_expiry_is_ignored() {
        assert!(accept_message(SHELL, true, SHELL, &ticket_message(1_000), 1_000).is_none());
        assert!(accept_message(SHELL, true, SHELL, &ticket_message(999), 1_000).is_none());
        assert!(accept_message(SHELL, true, SHELL, &ticket_message(1_301), 1_000).is_none());
        assert!(accept_message(SHELL, true, SHELL, &ticket_message(1_300), 1_000).is_some());
    }

    #[test]
    fn control_messages_are_closed() {
        let data = serde_json::json!({ "type": MESSAGE_RENEW }).to_string();
        assert!(matches!(
            accept_message(SHELL, true, SHELL, &data, 1_000),
            Some(RemoteMessage::Renew)
        ));
        let data = serde_json::json!({ "type": MESSAGE_LOCK }).to_string();
        assert!(matches!(
            accept_message(SHELL, true, SHELL, &data, 1_000),
            Some(RemoteMessage::Lock)
        ));
        let data = serde_json::json!({ "type": MESSAGE_LOGOUT }).to_string();
        assert!(matches!(
            accept_message(SHELL, true, SHELL, &data, 1_000),
            Some(RemoteMessage::Logout)
        ));
        assert!(accept_message(SHELL, true, SHELL, r#"{"type":"bridge:other"}"#, 1_000).is_none());
        // Chat → shell acks are not shell → chat commands.
        for ack in [
            MESSAGE_CONNECTED,
            MESSAGE_ERROR,
            MESSAGE_LOCKED,
            MESSAGE_LOGGED_OUT,
        ] {
            let data = serde_json::json!({ "type": ack }).to_string();
            assert!(
                accept_message(SHELL, true, SHELL, &data, 1_000).is_none(),
                "{ack} is chat → shell only"
            );
        }
    }

    #[test]
    fn the_idle_lease_is_clamped_to_the_rendered_maximum() {
        let max = idle_lease_seconds(None, 300);
        assert_eq!(max, 300);
        assert_eq!(idle_lease_seconds(Some("300"), 300), 300);
        assert_eq!(idle_lease_seconds(Some("1"), 300), 1);
        for over in ["301", "9999", "86400"] {
            assert_eq!(idle_lease_seconds(Some(over), 300), max, "{over}");
        }
        for invalid in ["0", "-5", "", "  ", "soon", "1.5"] {
            assert_eq!(idle_lease_seconds(Some(invalid), 300), max, "{invalid}");
        }
        assert_eq!(
            idle_lease_seconds(Some("5"), 0),
            1,
            "a broken max stays safe"
        );
    }

    #[test]
    fn urls_are_built_from_a_valid_shell_origin_only() {
        assert_eq!(
            exchange_url(SHELL).expect("exchange"),
            "https://social.flora-s.net/api/bridge/exchange"
        );
        assert_eq!(
            exchange_url("https://social.flora-s.net/").expect("slash"),
            "https://social.flora-s.net/api/bridge/exchange"
        );
        assert_eq!(
            unread_url(SHELL).expect("unread"),
            "https://social.flora-s.net/api/messaging/unread-count"
        );
        for bad in [
            "social.flora-s.net",
            "ftp://social.flora-s.net",
            "https://social.flora-s.net/api",
            "https://social.flora-s.net?x=1",
        ] {
            assert_eq!(exchange_url(bad), Err(BridgeError::InvalidOrigin), "{bad}");
        }
    }

    #[test]
    fn exchange_bodies_and_responses_use_the_generated_contract() {
        let request: BridgeExchangeRequest =
            serde_json::from_value(serde_json::json!({ "ticket": TICKET })).expect("request");
        assert_eq!(
            exchange_body(&request).expect("body"),
            format!(r#"{{"ticket":"{TICKET}"}}"#)
        );

        let token = serde_json::json!({
            "aud": "messaging",
            "token": "ab".repeat(32),
            "exp": 1_300,
        })
        .to_string();
        let parsed = parse_exchange(200, &token, 1_000).expect("token");
        assert_eq!(parsed.aud.as_str(), "messaging");
        assert_eq!(parsed.token.as_str(), "ab".repeat(32));
        assert_eq!(
            parse_exchange(401, &token, 1_000).unwrap_err(),
            BridgeError::ExchangeRejected
        );
        assert_eq!(
            parse_exchange(200, &token, 1_300).unwrap_err(),
            BridgeError::Expired
        );
        assert_eq!(
            parse_exchange(200, r#"{"aud":"social","token":"ab","exp":2}"#, 1_000).unwrap_err(),
            BridgeError::ExchangeRejected
        );
        assert_eq!(
            parse_exchange(
                200,
                r#"{"aud":"messaging","token":"ab","exp":2,"x":1}"#,
                1_000
            )
            .unwrap_err(),
            BridgeError::ExchangeRejected
        );
    }

    #[test]
    fn renewal_and_probe_numbers_are_exact() {
        assert_eq!(renewal_due(1_000), 940);
        assert_eq!(renewal_due(10), 0);
        assert_eq!(renewal_retry_due(1_000), 970);
        assert_eq!(renewal_retry_due(10), 0);
        assert!(renewal_due(1_000) < renewal_retry_due(1_000));
        assert_eq!(parse_unread_count(r#"{"unreadCount":3}"#), Some(3));
        assert_eq!(parse_unread_count(r#"{"unreadCount":0}"#), Some(0));
        assert_eq!(parse_unread_count(r#"{"unreadCount":-1}"#), None);
        assert_eq!(parse_unread_count(r#"{"unreadCount":"3"}"#), None);
        assert_eq!(parse_unread_count("nope"), None);
    }
}
