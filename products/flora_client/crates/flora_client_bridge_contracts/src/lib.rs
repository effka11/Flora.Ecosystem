//! `flora-client-bridge-contracts` — command/event DTOs of the native UI <-> `flora-client-ffi`
//! bridge, generated from `artifacts/contracts/bridge/bridge.schema.json`.
//!
//! Owner: `Flora.Client`. Placement and ownership: `next_architecture.md` §5/§8.1; bridge ABI
//! prose: `documents/security/ffi_abi.md`; crate rules: `architecture.md` §2.3.
//!
//! ## Boundaries
//!
//! - **Generated only.** The checked-in module is produced by
//!   `cargo run -p flora-contracts-schema -- generate`; hand-written mirrors are forbidden
//!   (`next_architecture.md` §5). This crate adds constants, not DTOs.
//! - **No logic and no I/O.** The FFI envelope, numeric event/command kinds and delivery policy
//!   live in `flora-client-ffi` (`ffi_abi.md` §1–§3).
//! - **No workspace-crate dependencies.** Contracts are the bottom of the dependency graph.
//!
//! ## Versioning
//!
//! [`BRIDGE_ABI_VERSION`] is the ABI this crate publishes; a UI built against another version is
//! refused at handshake instead of downgraded (`ffi_abi.md` §1). [`BRIDGE_SCHEMA_VERSION`] marks
//! the payload schema revision of the source artifact.

pub mod generated {
    include!("generated/bridge.rs");
}

pub use generated::{
    BridgeCommandStatus, BridgeHandshake, BridgeSessionStatus, BridgeStateKind, CommandResultDto,
    CommandResultDtoError, DropCountersDto, SessionStateDto, SessionStateDtoChallengeError,
    StateSnapshotDto, StateSnapshotRequest,
};

/// ABI version of the bridge command/event surface (`bridge_abi_version`).
pub const BRIDGE_ABI_VERSION: u32 = 1;

/// Revision of the bridge payload schema in `artifacts/contracts/bridge/bridge.schema.json`.
pub const BRIDGE_SCHEMA_VERSION: u32 = 1;

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn fixture(name: &str) -> serde_json::Value {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../artifacts/contracts/bridge/fixtures/"
        );
        let text = std::fs::read_to_string(format!("{path}{name}")).expect("fixture is readable");
        serde_json::from_str(&text).expect("fixture is JSON")
    }

    #[test]
    fn the_published_abi_and_schema_versions_are_pinned() {
        assert_eq!(BRIDGE_ABI_VERSION, 1);
        assert_eq!(BRIDGE_SCHEMA_VERSION, 1);
    }

    #[test]
    fn the_handshake_is_the_published_envelope() {
        let value = fixture("bridge_handshake.green.json");
        let handshake: BridgeHandshake =
            serde_json::from_value(value.clone()).expect("green handshake parses");
        assert_eq!(handshake.bridge_abi_version.get(), BRIDGE_ABI_VERSION);
        assert_eq!(handshake.ui_build_id.as_str(), "ui-2026.11.26+build.1");
        assert_eq!(
            serde_json::to_value(&handshake).expect("handshake serializes"),
            value
        );

        let published = fixture("bridge_abi_version.green.json");
        let published_keys = published
            .as_object()
            .expect("published envelope is an object")
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        let handshake_keys = value
            .as_object()
            .expect("handshake is an object")
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(
            published_keys, handshake_keys,
            "the handshake mirrors the envelope"
        );
    }

    #[test]
    fn the_envelope_fixtures_bind_the_handshake_version() {
        let green: BridgeHandshake =
            serde_json::from_value(fixture("bridge_abi_version.green.json"))
                .expect("the published envelope parses as the handshake");
        assert_eq!(green.bridge_abi_version.get(), BRIDGE_ABI_VERSION);

        let red = fixture("bridge_abi_version.red.json");
        assert!(
            serde_json::from_value::<BridgeHandshake>(red).is_err(),
            "a below-minimum version or a blank build id must be refused"
        );
    }

    #[test]
    fn a_stale_ui_is_refused_not_downgraded() {
        let mut value = fixture("bridge_handshake.green.json");
        value["bridge_abi_version"] = serde_json::json!(0);
        assert!(serde_json::from_value::<BridgeHandshake>(value).is_err());
    }

    #[test]
    fn the_session_state_carries_explicit_nulls() {
        let state: SessionStateDto =
            serde_json::from_value(fixture("session_state.authenticated.green.json"))
                .expect("authenticated state parses");
        assert_eq!(state.status, BridgeSessionStatus::Authenticated);
        assert_eq!(state.expires_at_ms, Some(1_764_500_000_000));
        assert_eq!(state.requires_profile_completion, Some(false));
        assert_eq!(state.two_factor_enabled, Some(true));
        assert_eq!(state.challenge_error, None);
    }

    #[test]
    fn the_snapshot_request_names_closed_state_kinds() {
        let request: StateSnapshotRequest =
            serde_json::from_value(fixture("state_snapshot_request.green.json"))
                .expect("the snapshot request parses");
        assert_eq!(request.kinds, vec![BridgeStateKind::SessionState]);
        assert_eq!(
            BridgeStateKind::from_str("session.state").expect("the kind resolves"),
            BridgeStateKind::SessionState
        );
        assert!(BridgeStateKind::from_str("chat.state").is_err());
    }

    #[test]
    fn the_snapshot_carries_generation_and_counters() {
        let snapshot: StateSnapshotDto =
            serde_json::from_value(fixture("state_snapshot.green.json"))
                .expect("the snapshot parses");
        assert_eq!(snapshot.request_id, Some(7));
        assert_eq!(snapshot.generation, 3);
        let session = snapshot
            .session_state
            .expect("the session state is present");
        assert_eq!(session.status, BridgeSessionStatus::TwoFactorPending);
        assert_eq!(
            session.challenge_error.as_ref().map(|error| error.as_str()),
            Some("Invalid code")
        );
        assert_eq!(snapshot.drop_counters.critical_coalesced, 1);
        assert_eq!(snapshot.drop_counters.droppable_dropped, 0);
    }

    #[test]
    fn a_command_result_reports_its_status_and_code() {
        let result: CommandResultDto = serde_json::from_value(fixture("command_result.green.json"))
            .expect("the command result parses");
        assert_eq!(result.request_id, 7);
        assert_eq!(result.status, BridgeCommandStatus::Ok);
        assert_eq!(result.error_code, None);
        assert_eq!(result.error, None);
        assert_eq!(
            BridgeCommandStatus::from_str("cancelled").expect("the status resolves"),
            BridgeCommandStatus::Cancelled
        );
    }

    #[test]
    fn drop_counters_are_non_negative() {
        let counters: DropCountersDto = serde_json::from_value(fixture("drop_counters.green.json"))
            .expect("the counters parse");
        assert_eq!(counters.droppable_dropped, 12);
        assert!(
            serde_json::from_value::<DropCountersDto>(fixture("drop_counters.red.negative.json"))
                .is_err()
        );
    }
}
