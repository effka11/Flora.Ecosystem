//! FSCP client domain — I/O-free client surface (owner: functional product FSCP).
//!
//! Boundaries (`next-architecture.md` §8.1, INV-19/INV-25):
//!
//! - no I/O: this crate neither reads nor writes files, sockets, processes or environment;
//! - no dependency on `flora-client` (nor on any other Flora.Client crate): transport,
//!   storage and lifecycle are owned by the caller;
//! - the FSM never reads an ambient clock or RNG: `now` and `rng` are injected by the
//!   caller as part of `FscpInput` in P2-F2;
//! - persistence is owned by `flora-client-fscp-state`; wire constants live in
//!   `fscp-contracts`.
//!
//! Spec: `documents/security/fscp.md`. Purity is enforced by
//! `tools/check-fscp-purity.mjs`.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Scaffold schema marker of the I/O-free FSCP client surface.
///
/// Pins the shape of this scaffold only: the FSM, its transitions and
/// `FscpInput { now, rng }` arrive in P2-F2. This is not an FSCP wire version —
/// wire versions are owned by `fscp-contracts`.
pub const FSCP_CLIENT_SCHEMA_VERSION: u32 = 1;

/// `state_version` written by [`FscpState::current`].
const CURRENT_STATE_VERSION: u16 = 1;

/// Persisted FSCP state — opaque, versioned payload owned by this crate.
///
/// This is the persistence contract between the pure FSCP FSM and its only writer,
/// `flora-client-fscp-state`: the FSM produces the payload, and the store seals it into a
/// `ClientStateEnvelope` of the matching `fscp.*` kind. The bytes are opaque here;
/// ratchet/session semantics and their transitions arrive in P2-F2.
///
/// The JSON form is `{"state_version":<u16>,"payload":[<u8>,…]}`. Unknown fields, the
/// reserved `state_version: 0` and versions newer than [`CURRENT_STATE_VERSION`] are rejected,
/// so neither a version-0 nor a future state can be read back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "FscpStateWire")]
pub struct FscpState {
    state_version: u16,
    payload: Vec<u8>,
}

impl FscpState {
    /// State of the current version ([`CURRENT_STATE_VERSION`]) wrapping `payload`.
    #[must_use]
    pub fn current(payload: Vec<u8>) -> Self {
        Self {
            state_version: CURRENT_STATE_VERSION,
            payload,
        }
    }

    /// State rebuilt from its persisted parts.
    ///
    /// # Errors
    ///
    /// Returns [`FscpStateError::ZeroStateVersion`] when `state_version` is `0`: version `0`
    /// is reserved and never names a persistable state. Returns
    /// [`FscpStateError::UnsupportedStateVersion`] when `state_version` is newer than
    /// [`CURRENT_STATE_VERSION`]: an unknown future state fails closed instead of being read
    /// with stale semantics.
    pub fn from_parts(state_version: u16, payload: Vec<u8>) -> Result<Self, FscpStateError> {
        match state_version {
            0 => Err(FscpStateError::ZeroStateVersion),
            version if version > CURRENT_STATE_VERSION => {
                Err(FscpStateError::UnsupportedStateVersion {
                    found: version,
                    supported: CURRENT_STATE_VERSION,
                })
            }
            _ => Ok(Self {
                state_version,
                payload,
            }),
        }
    }

    /// Version of the persisted state format.
    #[must_use]
    pub const fn state_version(&self) -> u16 {
        self.state_version
    }

    /// Opaque state payload.
    #[must_use]
    pub fn payload(&self) -> &[u8] {
        &self.payload
    }

    /// Consumes the state and returns its persisted parts.
    #[must_use]
    pub fn into_parts(self) -> (u16, Vec<u8>) {
        (self.state_version, self.payload)
    }
}

/// Wire form of [`FscpState`]: rejects unknown fields before [`FscpState::from_parts`]
/// applies the version rule.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FscpStateWire {
    state_version: u16,
    payload: Vec<u8>,
}

impl TryFrom<FscpStateWire> for FscpState {
    type Error = FscpStateError;

    fn try_from(wire: FscpStateWire) -> Result<Self, Self::Error> {
        Self::from_parts(wire.state_version, wire.payload)
    }
}

/// Error returned when parts do not form a valid [`FscpState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpStateError {
    /// `state_version` was `0`, which is reserved.
    ZeroStateVersion,
    /// `state_version` is newer than the version this build supports.
    UnsupportedStateVersion {
        /// Version found in the persisted state.
        found: u16,
        /// Newest version this build can read.
        supported: u16,
    },
}

impl fmt::Display for FscpStateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroStateVersion => f.write_str("FSCP state version 0 is reserved"),
            Self::UnsupportedStateVersion { found, supported } => write!(
                f,
                "unsupported FSCP state version {found} (current is {supported})"
            ),
        }
    }
}

impl std::error::Error for FscpStateError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_version_is_pinned() {
        assert_eq!(FSCP_CLIENT_SCHEMA_VERSION, 1);
    }

    #[test]
    fn current_uses_version_1_and_keeps_payload() {
        let state = FscpState::current(vec![0x00, 0x01, 0x02, 0x03]);
        assert_eq!(state.state_version(), 1);
        assert_eq!(state.payload(), &[0x00, 0x01, 0x02, 0x03]);
        assert_eq!(state.into_parts(), (1, vec![0x00, 0x01, 0x02, 0x03]));
    }

    #[test]
    fn from_parts_accepts_the_current_version() {
        let state = FscpState::from_parts(1, vec![7]).expect("version 1 is supported");
        assert_eq!(state.into_parts(), (1, vec![7]));
    }

    #[test]
    fn from_parts_rejects_newer_versions() {
        for version in [2, u16::MAX] {
            assert_eq!(
                FscpState::from_parts(version, vec![7]),
                Err(FscpStateError::UnsupportedStateVersion {
                    found: version,
                    supported: 1,
                }),
                "version {version} must fail closed"
            );
        }
    }

    #[test]
    fn from_parts_rejects_version_0() {
        assert_eq!(
            FscpState::from_parts(0, Vec::new()),
            Err(FscpStateError::ZeroStateVersion)
        );
    }

    #[test]
    fn json_shape_is_pinned() {
        let json =
            serde_json::to_string(&FscpState::current(vec![0, 1, 2, 3])).expect("state serializes");
        assert_eq!(json, r#"{"state_version":1,"payload":[0,1,2,3]}"#);
    }

    #[test]
    fn json_round_trips() {
        let state = FscpState::current(vec![0xde, 0xad, 0xbe, 0xef]);
        let json = serde_json::to_string(&state).expect("state serializes");
        assert_eq!(
            serde_json::from_str::<FscpState>(&json).expect("state deserializes"),
            state
        );
    }

    #[test]
    fn json_rejects_version_0() {
        let error = serde_json::from_str::<FscpState>(r#"{"state_version":0,"payload":[]}"#)
            .expect_err("version 0 must be rejected");
        assert!(
            error
                .to_string()
                .contains("FSCP state version 0 is reserved"),
            "{error}"
        );
    }

    #[test]
    fn json_rejects_newer_version() {
        let error = serde_json::from_str::<FscpState>(r#"{"state_version":2,"payload":[0,1]}"#)
            .expect_err("newer versions must be rejected");
        assert!(
            error
                .to_string()
                .contains("unsupported FSCP state version 2"),
            "{error}"
        );
    }

    #[test]
    fn json_rejects_unknown_fields() {
        let error =
            serde_json::from_str::<FscpState>(r#"{"state_version":1,"payload":[],"ratchet":{}}"#)
                .expect_err("unknown fields must be rejected");
        assert!(error.to_string().contains("unknown field"), "{error}");
    }

    #[test]
    fn zero_version_is_a_std_error() {
        let error: &dyn std::error::Error = &FscpStateError::ZeroStateVersion;
        assert_eq!(error.to_string(), "FSCP state version 0 is reserved");
    }

    #[test]
    fn unsupported_version_is_a_std_error() {
        let error: &dyn std::error::Error = &FscpStateError::UnsupportedStateVersion {
            found: 2,
            supported: 1,
        };
        assert_eq!(
            error.to_string(),
            "unsupported FSCP state version 2 (current is 1)"
        );
    }
}
