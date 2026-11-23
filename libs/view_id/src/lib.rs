#![forbid(unsafe_code)]
//! Stable `NodeId` for web Stage 2B hydration and future Desktop reuse.
//!
//! `NodeId(0)` is reserved for the window node (`WINDOW`). List items derive
//! their id from the domain key (message/profile/conversation id) so reorder
//! never changes hydration identity; a `disambiguator` separates repeated keys
//! inside one route generation.
//!
//! The format is an opaque `u64` rendered as decimal in `data-flora-id`.

use std::fmt;
use std::num::ParseIntError;
use std::str::FromStr;

use thiserror::Error;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
const TAG_SEPARATOR: u8 = 0x1f;

/// Stable node identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(u64);

/// Error returned when a raw `u64` or text cannot be a node id.
#[derive(Debug, Error)]
pub enum NodeIdError {
    /// `NodeId(0)` is reserved for the window; use [`NodeId::WINDOW`].
    #[error("NodeId(0) is reserved for the window")]
    ReservedZero,
    /// The text is not a decimal `u64`.
    #[error("invalid NodeId text: {0}")]
    Parse(#[from] ParseIntError),
}

impl NodeId {
    /// Reserved window node (`NodeId(0)`).
    pub const WINDOW: Self = Self(0);

    /// Builds an id from a non-zero raw value.
    ///
    /// # Errors
    ///
    /// Returns [`NodeIdError::ReservedZero`] for `0`.
    pub const fn from_raw(value: u64) -> Result<Self, NodeIdError> {
        if value == 0 {
            Err(NodeIdError::ReservedZero)
        } else {
            Ok(Self(value))
        }
    }

    /// Raw value (may be `0` only for [`NodeId::WINDOW`]).
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }

    /// Whether this is the reserved window node.
    #[must_use]
    pub const fn is_window(self) -> bool {
        self.0 == 0
    }

    /// Derives a stable id from a domain key.
    ///
    /// The same `(tag, key, disambiguator)` tuple always maps to the same id;
    /// reorder of list items does not change it. Collisions are 64-bit FNV-1a
    /// and are detected by the host when two live nodes share an id.
    #[must_use]
    pub fn from_domain_key(tag: &str, key: &str, disambiguator: u16) -> Self {
        let mut hash = fnv1a(FNV_OFFSET, tag.as_bytes());
        hash = fnv1a(hash, &[TAG_SEPARATOR]);
        hash = fnv1a(hash, key.as_bytes());
        hash = fnv1a(hash, &disambiguator.to_be_bytes());
        // `0` is reserved for the window; a zero hash folds to the FNV prime.
        Self(if hash == 0 { FNV_PRIME } else { hash })
    }

    /// Decimal `data-flora-id` attribute value.
    #[must_use]
    pub fn dom_attr(self) -> String {
        self.0.to_string()
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

impl FromStr for NodeId {
    type Err = NodeIdError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let value: u64 = text.parse()?;
        if value == 0 {
            return Ok(Self::WINDOW);
        }
        Ok(Self(value))
    }
}

fn fnv1a(seed: u64, bytes: &[u8]) -> u64 {
    let mut hash = seed;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_is_reserved() {
        assert!(NodeId::WINDOW.is_window());
        assert_eq!(NodeId::WINDOW.get(), 0);
        assert!(matches!(
            NodeId::from_raw(0),
            Err(NodeIdError::ReservedZero)
        ));
        assert_eq!(
            "0".parse::<NodeId>().expect("window parses"),
            NodeId::WINDOW
        );
    }

    #[test]
    fn domain_key_is_deterministic_and_separates_inputs() {
        let first = NodeId::from_domain_key("message", "conversation-uuid-1", 0);
        let again = NodeId::from_domain_key("message", "conversation-uuid-1", 0);
        assert_eq!(first, again);
        assert_ne!(
            first,
            NodeId::from_domain_key("message", "conversation-uuid-1", 1)
        );
        assert_ne!(
            first,
            NodeId::from_domain_key("profile", "conversation-uuid-1", 0)
        );
        assert_ne!(
            first,
            NodeId::from_domain_key("message", "conversation-uuid-2", 0)
        );
        assert!(!first.is_window());
    }

    #[test]
    fn display_round_trip() {
        let id = NodeId::from_domain_key("timeline", "post-uuid-7", 3);
        let text = id.to_string();
        assert_eq!(text.parse::<NodeId>().expect("round trip"), id);
        assert_eq!(id.dom_attr(), text);
        assert!("not-a-number".parse::<NodeId>().is_err());
    }
}
