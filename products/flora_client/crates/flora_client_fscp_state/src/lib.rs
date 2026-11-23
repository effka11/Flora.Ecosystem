//! `flora-client-fscp-state` — persistence of FSCP state of the functional product Flora.Client.
//!
//! Owner: `Flora.Client`. `FscpState` itself is owned by `fscp-client` (pure FSM, no I/O);
//! this crate is the only writer of the `fscp.*` state kinds and maps them onto
//! `flora-client-state` (`next_architecture.md` §8.1, §10.1).
//!
//! Persistence contract only: `ClientStateEnvelope`, `StateStore` wiring and the `fscp.*`
//! migrations arrive in P3-4. No I/O, no storage, no envelope AEAD here.
//!
//! [`import`] is the **shadow import planner** of `W2c1a` (`legacy_state_migration.md` §2): it maps
//! the legacy sources to `fscp.profile`/`fscp.keyBackup`/`fscp.session` envelopes without touching
//! storage. [`shadow`] applies that plan, and [`dry_run`] rehearses the `W2c2` production import by
//! reading the production namespace through the `StateStore` port — the store is borrowed, so a
//! write is not reachable from the rehearsal.
//!
//! Round-trip fixtures: `fixtures/fscp_state.v1.green.json` (parsed and reserialized as is),
//! `fixtures/fscp_state.v0.red.json` (reserved version) and
//! `fixtures/fscp_state.v2.newer.red.json` (unknown newer version) — the red ones must be rejected.

use flora_client_state::StateKind;

pub mod dry_run;
pub mod import;
pub mod shadow;

/// Kind of FSCP state persisted by this crate.
///
/// Each variant maps to exactly one [`StateKind`] wire name; the mapping is part of the
/// `fscp.*` contract and never changes within a major version.
///
/// External consumers must include a wildcard arm in `match` because the enum is non-exhaustive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FscpStateKind {
    /// FSCP profile state.
    Profile,
    /// FSCP session state (ratchet).
    Session,
    /// FSCP key backup metadata.
    KeyBackup,
}

impl FscpStateKind {
    /// Client state kind this FSCP state kind is persisted as.
    #[must_use]
    pub const fn state_kind(self) -> StateKind {
        match self {
            Self::Profile => StateKind::FscpProfile,
            Self::Session => StateKind::FscpSession,
            Self::KeyBackup => StateKind::FscpKeyBackup,
        }
    }
}

/// Every FSCP state kind, in wire-name order.
pub const FSCP_STATE_KINDS: [FscpStateKind; 3] = [
    FscpStateKind::Profile,
    FscpStateKind::Session,
    FscpStateKind::KeyBackup,
];

#[cfg(test)]
mod tests {
    use fscp_client::FscpState;

    use super::*;

    /// Every variant, with the client state kind and wire name it must produce.
    const ALL: [(FscpStateKind, StateKind, &str); 3] = [
        (
            FscpStateKind::Profile,
            StateKind::FscpProfile,
            "fscp.profile",
        ),
        (
            FscpStateKind::Session,
            StateKind::FscpSession,
            "fscp.session",
        ),
        (
            FscpStateKind::KeyBackup,
            StateKind::FscpKeyBackup,
            "fscp.keyBackup",
        ),
    ];

    const GREEN: &str = include_str!("../fixtures/fscp_state.v1.green.json");
    const RED: &str = include_str!("../fixtures/fscp_state.v0.red.json");
    const NEWER: &str = include_str!("../fixtures/fscp_state.v2.newer.red.json");

    #[test]
    fn state_kind_maps_every_variant() {
        for (kind, state_kind, _) in ALL {
            assert_eq!(kind.state_kind(), state_kind, "{kind:?}");
        }
    }

    #[test]
    fn wire_names_are_exact() {
        for (kind, _, name) in ALL {
            assert_eq!(kind.state_kind().as_str(), name, "{kind:?}");
        }
    }

    #[test]
    fn this_crate_owns_every_mapped_kind() {
        for (kind, state_kind, _) in ALL {
            assert_eq!(
                state_kind.owner(),
                "flora-client-fscp-state",
                "{kind:?} must be owned by this crate"
            );
        }
    }

    #[test]
    fn kinds_constant_lists_every_variant() {
        assert_eq!(
            FSCP_STATE_KINDS,
            [
                FscpStateKind::Profile,
                FscpStateKind::Session,
                FscpStateKind::KeyBackup
            ]
        );
        let mut seen = Vec::new();
        for kind in FSCP_STATE_KINDS {
            assert!(!seen.contains(&kind.state_kind()), "duplicate {kind:?}");
            seen.push(kind.state_kind());
        }
        assert_eq!(seen.len(), FSCP_STATE_KINDS.len());
    }

    #[test]
    fn green_fixture_round_trips() {
        let state: FscpState = serde_json::from_str(GREEN).expect("green fixture must parse");
        assert_eq!(state.state_version(), 1);
        assert_eq!(state.payload(), &[0x00, 0x01, 0x02, 0x03]);
        assert_eq!(
            state,
            FscpState::current(vec![0x00, 0x01, 0x02, 0x03]),
            "green fixture must match the current constructor"
        );
        let reserialized = serde_json::to_string(&state).expect("state must serialize");
        assert_eq!(reserialized, GREEN.trim());
        assert!(
            serde_json::from_str::<FscpState>(NEWER).is_err(),
            "the newer fixture must not round-trip as a current state"
        );
    }

    #[test]
    fn red_fixture_is_rejected() {
        let zero = serde_json::from_str::<FscpState>(RED).expect_err("version 0 must be rejected");
        assert!(
            zero.to_string()
                .contains("FSCP state version 0 is reserved"),
            "{zero}"
        );
        assert_eq!(
            FscpState::from_parts(0, vec![0x00, 0x01, 0x02, 0x03]),
            Err(fscp_client::FscpStateError::ZeroStateVersion)
        );

        let newer =
            serde_json::from_str::<FscpState>(NEWER).expect_err("newer versions must be rejected");
        assert!(
            newer
                .to_string()
                .contains("unsupported FSCP state version 2"),
            "{newer}"
        );
        assert_eq!(
            FscpState::from_parts(2, vec![0x00, 0x01, 0x02, 0x03]),
            Err(fscp_client::FscpStateError::UnsupportedStateVersion {
                found: 2,
                supported: 1,
            })
        );
    }
}
