#![forbid(unsafe_code)]
//! Cross-tab lifecycle channel of the messaging origin (`origin_bridge.md` §3/§5).
//!
//! Every messaging document holds its own bridge token and its own unlock lease, but all
//! documents of the origin share one sealed FSCP profile and one shell session. When one
//! document ends the session — a completed logout wipe or a definitive rejection of the
//! bridge token — the others must drop their open material instead of keeping plaintext
//! alive behind a dead session.
//!
//! The channel is a notification between same-origin documents, never an authority: a
//! message can only shorten a peer's surface (lock and drop keys), and a forged one costs
//! a lock, not a key. The closed shape below rejects unknown fields and foreign kinds;
//! `owner` scopes the event to one account and is omitted when the document has no hint.

use serde::{Deserialize, Serialize};

/// Same-origin coordination channel, versioned.
pub const CHANNEL_NAME: &str = "flora.messaging.lifecycle.v1";

/// Sender completed the logout wipe: the legacy sealed profile and the plaintext
/// caches are gone.
pub const PROFILE_WIPED: &str = "profile-wiped";

/// Sender saw a definitive session rejection (`401`/`403` on the exchange or the proxy).
pub const SESSION_ENDED: &str = "session-ended";

/// Largest accepted message, bytes.
pub const MAX_BYTES: usize = 256;

/// Closed event set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The sealed profile was wiped; peers must drop keys and cannot reopen it locally.
    ProfileWiped,
    /// The session is gone; peers must drop keys and the bridge token.
    SessionEnded,
}

impl Kind {
    /// Wire string of one kind.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ProfileWiped => PROFILE_WIPED,
            Self::SessionEnded => SESSION_ENDED,
        }
    }
}

/// One validated lifecycle event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LifecycleEvent {
    /// What happened in the sending document.
    pub kind: Kind,
    /// Normalized owner the event belongs to, when the sender named one.
    pub owner: Option<String>,
}

/// Encodes one event for `BroadcastChannel`, or `None` for an unknown kind.
#[must_use]
pub fn encode(kind: &str, owner: Option<&str>) -> Option<String> {
    let kind = match kind {
        PROFILE_WIPED => Kind::ProfileWiped,
        SESSION_ENDED => Kind::SessionEnded,
        _ => return None,
    };
    let owner = match owner {
        Some(value) => Some(canonical_owner(value)?),
        None => None,
    };
    let raw = RawMessage {
        kind: kind.as_str().to_string(),
        owner,
    };
    let value = serde_json::to_string(&raw).ok()?;
    (value.len() <= MAX_BYTES).then_some(value)
}

/// Parses one `BroadcastChannel` payload; anything outside the closed shape is ignored.
#[must_use]
pub fn accept(data: &str) -> Option<LifecycleEvent> {
    if data.len() > MAX_BYTES {
        return None;
    }
    let raw: RawMessage = serde_json::from_str(data).ok()?;
    let kind = match raw.kind.as_str() {
        PROFILE_WIPED => Kind::ProfileWiped,
        SESSION_ENDED => Kind::SessionEnded,
        _ => return None,
    };
    let owner = match raw.owner {
        Some(value) => Some(canonical_owner(&value)?),
        None => None,
    };
    Some(LifecycleEvent { kind, owner })
}

/// Whether an event belongs to this document.
///
/// A named owner on both sides must match; when either side has no hint the event
/// applies, because both documents still share the origin's profile namespace.
#[must_use]
pub fn applies(local_owner: Option<&str>, event: &LifecycleEvent) -> bool {
    match (
        local_owner.and_then(canonical_owner),
        event.owner.as_deref(),
    ) {
        (Some(local), Some(remote)) => local == remote,
        _ => true,
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMessage {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner: Option<String>,
}

/// Canonical lowercase UUID used by the ticket path and the profile AAD.
fn canonical_owner(value: &str) -> Option<String> {
    let value = value.trim().to_ascii_lowercase();
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return None;
    }
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 8 | 13 | 18 | 23) {
            if *byte != b'-' {
                return None;
            }
        } else if !byte.is_ascii_hexdigit() || byte.is_ascii_uppercase() {
            return None;
        }
    }
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNER: &str = "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d";

    #[test]
    fn events_round_trip_with_and_without_an_owner() {
        for kind in [PROFILE_WIPED, SESSION_ENDED] {
            let encoded = encode(kind, None).expect("event");
            assert_eq!(
                accept(&encoded),
                Some(LifecycleEvent {
                    kind: if kind == PROFILE_WIPED {
                        Kind::ProfileWiped
                    } else {
                        Kind::SessionEnded
                    },
                    owner: None,
                })
            );
            let encoded = encode(kind, Some(&OWNER.to_ascii_uppercase())).expect("event");
            assert_eq!(
                accept(&encoded).and_then(|event| event.owner),
                Some(OWNER.to_string())
            );
        }
    }

    #[test]
    fn unknown_kinds_and_malformed_owners_never_serialize() {
        assert_eq!(encode("lock", None), None);
        assert_eq!(encode(PROFILE_WIPED, Some("not-a-uuid")), None);
    }

    #[test]
    fn the_closed_shape_rejects_extra_fields_and_foreign_kinds() {
        assert_eq!(accept(r#"{"type":"profile-wiped","extra":1}"#), None);
        assert_eq!(accept(r#"{"type":"session-ended","owner":"nope"}"#), None);
        assert_eq!(accept(r#"{"type":"lock"}"#), None);
        assert_eq!(accept("{}"), None);
        assert_eq!(accept("not json"), None);
        assert_eq!(
            accept(r#"{"type":"session-ended","owner":null}"#),
            Some(LifecycleEvent {
                kind: Kind::SessionEnded,
                owner: None,
            })
        );
    }

    #[test]
    fn oversized_payloads_are_ignored() {
        let oversized = format!(
            r#"{{"type":"profile-wiped","owner":"{}"}}"#,
            "a".repeat(MAX_BYTES)
        );
        assert_eq!(accept(&oversized), None);
    }

    #[test]
    fn owner_filtering_keeps_foreign_accounts_untouched() {
        let event = LifecycleEvent {
            kind: Kind::SessionEnded,
            owner: Some(OWNER.to_string()),
        };
        assert!(applies(Some(OWNER), &event));
        assert!(applies(None, &event));
        assert!(!applies(
            Some("22222222-2222-4222-8222-222222222222"),
            &event
        ));
        let unscoped = LifecycleEvent {
            kind: Kind::ProfileWiped,
            owner: None,
        };
        assert!(applies(Some(OWNER), &unscoped));
        assert!(applies(None, &unscoped));
    }

    #[test]
    fn kind_strings_are_the_channel_contract() {
        assert_eq!(Kind::ProfileWiped.as_str(), "profile-wiped");
        assert_eq!(Kind::SessionEnded.as_str(), "session-ended");
        assert_eq!(CHANNEL_NAME, "flora.messaging.lifecycle.v1");
    }
}
