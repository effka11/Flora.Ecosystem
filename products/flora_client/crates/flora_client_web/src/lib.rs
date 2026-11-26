//! `flora-client-web` — web client-domain surface of the functional product Flora.Client.
//!
//! Owner: `Flora.Client`. Target role: wasm-bindgen library that carries the client domain into
//! the browser as one artifact per web route group (`next_architecture.md` §8.1, INV-21). Crate
//! rules: `architecture.md` §2.3. This crate is not `wasm-entry` and owns no UI.
//!
//! # Profiles
//!
//! Exactly one profile per build; the feature graph makes each higher profile include the lower
//! one, so `fscp` is never enabled without `core` (`next_architecture.md` §8.1, «Web wasm-вход и
//! сборки»):
//!
//! | Feature | Composes | Symbols |
//! | --- | --- | --- |
//! | `default = []` | nothing | — |
//! | `bindings` | `core` | the wasm-bindgen JS exports of the Stage 2A artifact |
//! | `core` | `flora-client`, `flora-client-request`, `flora-client-state`, `wasm-bindgen`, `js-sys`, `web-sys`, `wasm-bindgen-futures` | `core_profile`, `web` |
//! | `fscp` | `core`, `fscp-client`, `fscp-crypto`, `flora-client-fscp`, `flora-client-fscp-state` | `fscp_profile` |
//!
//! `bindings` is opt-in: a Stage 2B route-group entry links this crate as an
//! rlib inside its own `cdylib`, and the route-group export gate rejects any
//! wasm-bindgen symbol outside the entry facade.
//!
//! `core` is the transport profile: it exposes the finished `flora_client` core through `web`,
//! which implements the `flora_client` ports (`Clock`, `Rng`, `Telemetry`, `Transport`,
//! `TransportStream`) over browser APIs. It is token-free — session material stays with the shell.
//!
//! # Deliberately absent in this slice
//!
//! - no production entry facade and no second wasm artifact: `entry_abi_version`/`start`/
//!   `hydrate`/`on_sw_message`/`on_browser_event`, the `apps/<App>/wasm-entry` cdylib and the
//!   export allowlist are Stage 2B (P4); the crate stays a library that the entry calls;
//! - no `chat` profile: `flora-client-chat` arrives in W2d;
//! - no direct dependency on `flora-client-api-contracts`: the `flora-client-web` adjacency in
//!   `tools/validate_architecture_rust.ps1` does not allow it, and `next_architecture.md` §8.1
//!   routes contracts through the `flora-client` core crate.
//!
//! # Checks
//!
//! `tools/check_client_web_features.mjs` asserts this exact feature map, scans for `wasm-entry`,
//! builds all three profiles on the host and for `wasm32-unknown-unknown`, and proves `core` pulls
//! no FSCP crate while `default` pulls no domain crate.

// The feature graph already implies `core` for `fscp`; this guard keeps a hand-edited manifest
// from breaking the "one profile per build" contract.
#[cfg(all(feature = "fscp", not(feature = "core")))]
compile_error!("flora-client-web: feature `fscp` requires feature `core`");

#[cfg(feature = "core")]
pub mod web;

/// Core web profile: the token-free part of the domain that every route family needs.
///
/// Re-exports the Flora.Client contracts this profile composes. Nothing is re-typed here, so the
/// web adapter cannot drift from the shared request and state vocabulary.
#[cfg(feature = "core")]
pub mod core_profile {
    pub use flora_client_request::ClientRequestMethod;
    pub use flora_client_state::StateKind;
}

/// FSCP web profile: the pure FSCP surface, the client orchestration and the `fscp.*`
/// state-kind mapping.
///
/// Superset of `core_profile`: enabling `fscp` enables `core`, and the crate fails to compile if
/// that edge is ever broken by hand. The orchestration re-exports are the same crate surface the
/// native FFI and the shell consume — nothing is re-typed here.
#[cfg(feature = "fscp")]
pub mod fscp_profile {
    pub use flora_client_fscp::{
        BOOTSTRAP_KEY_EPOCH_ID, BuildUnlockCompleteParams, Clock, DeliverRecoveryParams, E2eApi,
        FSCP_PROFILE_STATE_KIND, FscpBootstrapError, FscpBootstrapResult, FscpBootstrapStatus,
        FscpDeviceApi, FscpDeviceApproval, FscpDeviceConversion, FscpDeviceEnrollment,
        FscpDeviceEntry, FscpDeviceError, FscpDeviceKeys, FscpDeviceStatus, FscpE2eState,
        FscpEnrollmentState, FscpKeyMaterialError, FscpKnownBackup, FscpLocalMaterial,
        FscpLocalMaterialError, FscpPendingDevice, FscpPendingEnrollment, FscpPendingOperation,
        FscpProfileRecord, FscpReadSnapshot, FscpRecoveredEpoch, FscpRecoveredMaterial,
        FscpRecoveryApi, FscpRecoveryCompleted, FscpRecoveryDelivery, FscpRecoveryEnvelopeResponse,
        FscpRecoveryError, FscpResolveOptions, FscpResolveOutcome, FscpResolvePorts,
        FscpRetryOptions, FscpTransportFailureClass, FscpUnlockChallenge, FscpUnlockProof,
        FscpUnlockRecoveryOptions, KeyStorage, OpenRecoveredMaterialParams, OwnerSerializer, Rng,
        Sleeper, TransportError, UNLOCK_COMPLETE_CANONICAL_DOMAIN, UnlockCompleteCanonical,
        adopt_recovered_material, agreement_public_key_base64_url, approve_pending_device,
        begin_pending_enrollment, build_unlock_complete_canonical, build_unlock_complete_payload,
        clear_fscp_material_for_user, complete_pending_recovery, complete_unlock_recovery,
        convert_legacy_device_identity, create_pending_device_material, deliver_recovery_envelope,
        device_agreement_public_key_base64_url, device_signing_public_key_base64_url,
        ensure_registered_device, list_devices, load_fscp_local_material,
        local_material_self_check, open_recovered_material, parse_device_entries,
        parse_recovery_envelope_response, parse_unlock_challenge, pending_enrollment_state,
        persist_fscp_local_material, primary_key_epoch_id_from_backup,
        recovery_payload_from_local_material, register_pending_device,
        resolve_fscp_material_on_device,
    };
    pub use flora_client_fscp_state::{FSCP_STATE_KINDS, FscpStateKind};
    pub use fscp_client::{
        AgreementPublicKeyError, BuildFscpWireEnvelopeParams, DecryptFscpWireEnvelopeParams,
        EnvelopeBuildError, FSCP_CLIENT_SCHEMA_VERSION, FscpAssetEncryption, FscpDecryptError,
        FscpDecryptFailureCategory, FscpDecryptedWire, FscpEnvelopeWire, FscpMessageBlock,
        FscpMessagePlaintext, FscpState, FscpWireClock, build_fscp_wire_envelope,
        create_initial_fscp_identity, decode_agreement_public_key_bytes,
        decrypt_fscp_wire_envelope, decrypt_fscp_wire_envelope_detailed,
        derive_agreement_public_key_bytes, extract_text_from_plaintext, is_fscp_wire_payload,
        plaintext_to_preview,
    };
    pub use fscp_crypto::base64url;
    pub use fscp_crypto::{CryptoError, random::SecureRandom};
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
