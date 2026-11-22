#![forbid(unsafe_code)]
//! Host-testable entry contract: ABI version, service-worker messages and
//! browser events. The wasm exports in `web` are thin wrappers over these.

use serde::Deserialize;
use thiserror::Error;

/// Entry facade ABI. Bump only with an additive/compatible change to the five
/// exported functions; the JS loader and the Service Worker compare it.
pub const ENTRY_ABI_VERSION: u32 = 1;

/// Largest accepted service-worker message, bytes of JSON text.
pub const MAX_SW_MESSAGE_BYTES: usize = 4096;

/// Browser events the shell forwards to the entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserEvent {
    /// Back/forward cache restore.
    PageShow,
    /// History navigation.
    PopState,
    /// Network regained.
    Online,
    /// Network lost.
    Offline,
}

impl BrowserEvent {
    /// Parses a DOM event name.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "pageshow" => Some(Self::PageShow),
            "popstate" => Some(Self::PopState),
            "online" => Some(Self::Online),
            "offline" => Some(Self::Offline),
            _ => None,
        }
    }
}

/// Service-worker events the entry understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwEvent {
    /// A new entry build is cached and may activate.
    CacheReady,
    /// Cached artifacts were invalidated; the entry keeps no second cache.
    CacheInvalidated,
    /// The worker should skip waiting.
    SkipWaiting,
    /// The worker should claim clients.
    Claim,
}

impl SwEvent {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "cache-ready" => Some(Self::CacheReady),
            "cache-invalidated" => Some(Self::CacheInvalidated),
            "skip-waiting" => Some(Self::SkipWaiting),
            "claim" => Some(Self::Claim),
            _ => None,
        }
    }
}

/// Validated service-worker message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwMessage {
    /// Entry ABI version the worker was built against.
    pub entry_abi_version: u32,
    /// Event kind.
    pub event: SwEvent,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSwMessage {
    entry_abi_version: u32,
    event: String,
}

/// Entry contract failure.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum EntryError {
    /// Payload exceeds [`MAX_SW_MESSAGE_BYTES`].
    #[error("service-worker message is too large")]
    MessageTooLarge,
    /// Payload is not the closed JSON shape.
    #[error("invalid service-worker message")]
    InvalidMessage,
    /// The worker was built against another entry ABI.
    #[error("unsupported entry ABI {observed}; expected {expected}")]
    UnsupportedAbi {
        /// Version found in the message.
        observed: u32,
        /// Version this artifact implements.
        expected: u32,
    },
    /// The event name is outside the closed set.
    #[error("unsupported service-worker event {0:?}")]
    UnsupportedEvent(String),
    /// The browser event name is outside the closed set.
    #[error("unsupported browser event {0:?}")]
    UnsupportedBrowserEvent(String),
}

/// Parses and validates a service-worker message.
///
/// # Errors
///
/// Returns [`EntryError`] for oversized/invalid JSON, a foreign ABI version or
/// an event outside the closed set.
pub fn parse_sw_message(message: &str) -> Result<SwMessage, EntryError> {
    if message.len() > MAX_SW_MESSAGE_BYTES {
        return Err(EntryError::MessageTooLarge);
    }
    let raw: RawSwMessage =
        serde_json::from_str(message).map_err(|_| EntryError::InvalidMessage)?;
    if raw.entry_abi_version != ENTRY_ABI_VERSION {
        return Err(EntryError::UnsupportedAbi {
            observed: raw.entry_abi_version,
            expected: ENTRY_ABI_VERSION,
        });
    }
    let event = SwEvent::parse(&raw.event)
        .ok_or_else(|| EntryError::UnsupportedEvent(raw.event.clone()))?;
    Ok(SwMessage {
        entry_abi_version: raw.entry_abi_version,
        event,
    })
}

/// Validates a forwarded browser event name.
///
/// # Errors
///
/// Returns [`EntryError::UnsupportedBrowserEvent`] outside the closed set.
pub fn parse_browser_event(name: &str) -> Result<BrowserEvent, EntryError> {
    BrowserEvent::parse(name).ok_or_else(|| EntryError::UnsupportedBrowserEvent(name.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abi_version_is_positive_and_stable() {
        assert_eq!(ENTRY_ABI_VERSION, 1);
        assert_eq!(crate::ENTRY_ABI_VERSION, ENTRY_ABI_VERSION);
    }

    #[test]
    fn service_worker_messages_are_closed_and_versioned() {
        let message =
            parse_sw_message(r#"{"entry_abi_version":1,"event":"cache-ready"}"#).expect("message");
        assert_eq!(message.event, SwEvent::CacheReady);

        assert_eq!(
            parse_sw_message(r#"{"entry_abi_version":2,"event":"cache-ready"}"#),
            Err(EntryError::UnsupportedAbi {
                observed: 2,
                expected: 1
            })
        );
        assert_eq!(
            parse_sw_message(r#"{"entry_abi_version":1,"event":"other"}"#),
            Err(EntryError::UnsupportedEvent("other".to_string()))
        );
        assert_eq!(
            parse_sw_message(r#"{"entry_abi_version":1,"event":"cache-ready","x":1}"#),
            Err(EntryError::InvalidMessage)
        );
        assert_eq!(
            parse_sw_message("not json"),
            Err(EntryError::InvalidMessage)
        );
        let oversized = format!(
            r#"{{"entry_abi_version":1,"event":"cache-ready","pad":"{}"}}"#,
            "x".repeat(MAX_SW_MESSAGE_BYTES)
        );
        assert_eq!(
            parse_sw_message(&oversized),
            Err(EntryError::MessageTooLarge)
        );
    }

    #[test]
    fn browser_events_are_closed() {
        assert_eq!(
            parse_browser_event("pageshow").expect("pageshow"),
            BrowserEvent::PageShow
        );
        assert_eq!(
            parse_browser_event("popstate").expect("popstate"),
            BrowserEvent::PopState
        );
        assert!(parse_browser_event("click").is_err());
    }
}
