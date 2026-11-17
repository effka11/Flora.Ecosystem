//! `flora-client-web` — web client-domain surface of the functional product Flora.Client.
//!
//! Owner: `Flora.Client`. Target role: wasm-bindgen library that carries the client domain into
//! the browser as one artifact per web route group (`next-architecture.md` §8.1, INV-21). Crate
//! rules: `architecture.md` §2.3. This crate is not `wasm-entry` and owns no UI.
//!
//! # Profiles
//!
//! Exactly one profile per build; the feature graph makes each higher profile include the lower
//! one, so `fscp` is never enabled without `core` (`next-architecture.md` §8.1, «Web wasm-вход и
//! сборки»):
//!
//! | Feature | Composes | Symbols |
//! | --- | --- | --- |
//! | `default = []` | nothing | — |
//! | `core` | `flora-client-request`, `flora-client-state` | `core_profile` |
//! | `fscp` | `core`, `fscp-client`, `flora-client-fscp-state` | `fscp_profile` |
//!
//! # Deliberately absent in this scaffold
//!
//! `documents/plan/w0b-scaffold-plan.md` §3 item P1-5 fixes the profile map only:
//!
//! - no `wasm-bindgen` dependency, no exports and no generated TS: the bindings arrive with the
//!   `flora-client` core crate in P3-1/P3-3, and the production entry then exposes only its
//!   facade;
//! - no `wasm-entry` and no second wasm artifact: the crate stays a library, and
//!   `apps/<App>/wasm-entry` does not exist before Stage 2B;
//! - no `chat` profile: `flora-client-chat` arrives in W2d;
//! - no direct dependency on `flora-client-api-contracts`: the `flora-client-web` adjacency in
//!   `tools/validate-architecture-rust.ps1` does not allow it, and `next-architecture.md` §8.1
//!   routes contracts through the `flora-client` core crate, which is not in the tree until P3-1.
//!
//! # Checks
//!
//! `tools/check-client-web-features.mjs` asserts this exact feature map, scans for `wasm-entry`
//! and builds all three profiles: `--no-default-features`, `--features core`, `--features fscp`.

// The feature graph already implies `core` for `fscp`; this guard keeps a hand-edited manifest
// from breaking the "one profile per build" contract.
#[cfg(all(feature = "fscp", not(feature = "core")))]
compile_error!("flora-client-web: feature `fscp` requires feature `core`");

/// Core web profile: the token-free part of the domain that every route family needs.
///
/// Re-exports the Flora.Client contracts this profile composes. Nothing is re-typed here, so the
/// web adapter cannot drift from the shared request and state vocabulary.
#[cfg(feature = "core")]
pub mod core_profile {
    pub use flora_client_request::ClientRequestMethod;
    pub use flora_client_state::StateKind;
}

/// FSCP web profile: the pure FSCP surface plus the `fscp.*` state-kind mapping.
///
/// Superset of `core_profile`: enabling `fscp` enables `core`, and the crate fails to compile if
/// that edge is ever broken by hand.
#[cfg(feature = "fscp")]
pub mod fscp_profile {
    pub use flora_client_fscp_state::{FSCP_STATE_KINDS, FscpStateKind};
    pub use fscp_client::{FSCP_CLIENT_SCHEMA_VERSION, FscpState};
}

#[cfg(all(test, feature = "core"))]
mod core_profile_tests {
    use crate::core_profile::{ClientRequestMethod, StateKind};

    #[test]
    fn request_vocabulary_resolves_through_the_profile() {
        assert_eq!(ClientRequestMethod::Get.as_str(), "GET");
        assert_eq!(ClientRequestMethod::Post.as_str(), "POST");
        assert!(ClientRequestMethod::Head.is_safe());
        assert!(!ClientRequestMethod::Delete.is_safe());
    }

    #[test]
    fn state_kinds_resolve_through_the_profile() {
        assert_eq!(StateKind::FscpSession.as_str(), "fscp.session");
        assert_eq!(StateKind::FscpSession.owner(), "flora-client-fscp-state");
        assert_eq!(StateKind::SessionMeta.owner(), "flora-client");
    }
}

#[cfg(all(test, feature = "fscp"))]
mod fscp_profile_tests {
    use crate::core_profile::{ClientRequestMethod, StateKind};
    use crate::fscp_profile::{
        FSCP_CLIENT_SCHEMA_VERSION, FSCP_STATE_KINDS, FscpState, FscpStateKind,
    };

    #[test]
    fn fscp_profile_includes_the_core_symbols() {
        assert!(ClientRequestMethod::Options.is_safe());
        assert_eq!(StateKind::FscpProfile.as_str(), "fscp.profile");
    }

    #[test]
    fn fscp_profile_exposes_the_state_surface() {
        assert_eq!(FSCP_CLIENT_SCHEMA_VERSION, 1);

        let state = FscpState::current(vec![1, 2, 3]);
        assert_eq!(state.state_version(), 1);
        assert_eq!(state.payload(), &[1, 2, 3]);
        assert_eq!(state.into_parts(), (1, vec![1, 2, 3]));
    }

    #[test]
    fn every_fscp_state_kind_maps_onto_a_shared_state_kind() {
        assert_eq!(FSCP_STATE_KINDS.len(), 3);
        for kind in FSCP_STATE_KINDS {
            assert_eq!(
                kind.state_kind().owner(),
                "flora-client-fscp-state",
                "{kind:?}"
            );
        }
        assert_eq!(FscpStateKind::Session.state_kind(), StateKind::FscpSession);
    }
}
