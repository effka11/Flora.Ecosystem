//! `flora-client-bridge-contracts` — command/event DTOs of the native UI <-> `flora-client-ffi`
//! bridge, generated from `artifacts/contracts/bridge/bridge.schema.json`.
//!
//! Owner: `Flora.Client`. Placement and ownership: `architecture.md` §5/§8.1; bridge ABI
//! prose: `documents/security/ffi_abi.md`; crate rules: `architecture.md` §2.3.
//!
//! ## Boundaries
//!
//! - **Generated only.** The checked-in module is produced by
//!   `cargo run -p flora-contracts-schema -- generate`; hand-written mirrors are forbidden
//!   (`architecture.md` §5). This crate adds constants, not DTOs.
//! - **No logic and no I/O.** The FFI envelope, numeric event/command kinds and delivery policy
//!   live in `flora-client-ffi` (`ffi_abi.md` §1–§3).
//! - **No workspace-crate dependencies.** Contracts are the bottom of the dependency graph.
//!
//! ## Versioning
//!
//! [`BRIDGE_ABI_VERSION`] is the ABI this crate publishes; a UI built against another version is
//! refused at handshake instead of downgraded (`ffi_abi.md` §1); the host accepts bridge ABI N
//! and N-1. [`BRIDGE_SCHEMA_VERSION`] marks
//! the payload schema revision of the source artifact: version 2 adds the async FSCP command
//! results and the host transport seam (`transport.request`/`transport.response`), version 3 adds
//! the local material lifecycle (status/clear/wipe and the optional sign-out wipe), version 4 adds
//! the FCS-2 directed-session surface (`fscp.v2.*` commands with their material/session/sent/
//! received events), version 5 adds the device-bundle read surface (`fscp.v2.deviceBundles`
//! with its `fscp.v2.bundles` event), and version 6 adds the safety-number v2 identity/request/
//! result DTOs and the exact-wire send-retry request/result DTOs; version 7 adds the
//! device-approval signing surface (`fscp.v2.signDeviceApproval` with
//! `fscp.v2.deviceApproval` and the closed approver-status vocabulary); version 8 adds the
//! verified sender account identity and the D54 identity-binding verdict to the
//! `fscp.v2.received` event; version 9 adds the D2D recovery envelope apply request and the
//! redacted applied-count event (`fscp.v2.applyD2dEnvelope`/`fscp.v2.d2dApplied`); version 10 adds
//! the mobile-first v2 bootstrap pair (`fscp.v2.bootstrapEpoch`/`fscp.v2.bootstrapOutcome`), the
//! closed outcome status/code vocabularies and the `postEpochs` transport operation; version 11
//! adds the active-device D2D recovery source surface (`fscp.v2.prepareD2dTarget` /
//! `fscp.v2.d2dTargetPrepared` and `fscp.v2.sendD2dRecovery` / `fscp.v2.d2dEnvelopeBuilt`) with the
//! closed stored-device status vocabulary; version 12 adds the password-bound bootstrap
//! (`fscp.v2.bootstrapEpochWithPassword`), the server key-backup restore and passphrase rotation
//! (`fscp.v2.restoreKeyBackup` / `fscp.v2.rotateKeyBackupPassphrase`) with the closed
//! `fscp.v2.backupOutcome` event; version 13 adds the per-request device proof signing surface
//! (`fscp.v2.signDeviceProof` with `fscp.v2.deviceProof`); version 14 adds the optional
//! `method`, `pathAndQuery` and `deviceProof` fields to `BridgeTransportRequestDto` so
//! core-orchestrated bootstrap and key-backup calls carry the signed proof; version 15 adds the
//! token-free session/auth surface (`session.*` request/result DTOs with closed status/error
//! vocabularies) and the authenticated API proxy surface (`api.request`/`api.response`,
//! `api.upload`/`api.download` with host-owned sandbox handles) and bumps the published bridge
//! ABI to 2 for that additive session/API surface; none changes an earlier DTO, kind number or
//! payload layout.

pub mod generated {
    include!("generated/bridge.rs");
}

// `typify` normalizes the `D2d` acronym in the generated item name; the contract keeps the
// published `FscpV2D2dAppliedDto` name on the crate surface.
pub use generated::{
    BridgeApiDownloadRequestDto, BridgeApiRequestDto, BridgeApiResponseDto,
    BridgeApiResponseHeadersDto, BridgeApiTransferMetadataDto, BridgeApiUploadRequestDto,
    BridgeCommandStatus, BridgeFscpBackupSkipReason, BridgeFscpBootstrapStatus,
    BridgeFscpEpochStatus, BridgeFscpFailureClass, BridgeFscpPendingOperation, BridgeHandshake,
    BridgeHttpMethod, BridgeSessionStatus, BridgeStateKind, BridgeTransportOperation,
    BridgeTransportOutcome, BridgeTransportRequestDto, BridgeTransportResponseDto,
    CommandResultDto, CommandResultDtoError, DropCountersDto, FscpBootstrapEventDto,
    FscpBootstrapResultDto, FscpCheckEpochRequest, FscpEpochEventDto, FscpMaterialEventDto,
    FscpMaterialRequest, FscpResolveRequest, FscpSyncOnLoginRequest, FscpV2ApplyD2dEnvelopeRequest,
    FscpV2BackupOutcomeCode, FscpV2BackupOutcomeDto, FscpV2BackupOutcomeStatus,
    FscpV2BootstrapEpochRequest, FscpV2BootstrapEpochWithPasswordRequest, FscpV2BootstrapFlowState,
    FscpV2BootstrapOutcomeCode, FscpV2BootstrapOutcomeDto, FscpV2BootstrapStatus,
    FscpV2DeviceApprovalDto, FscpV2DeviceApproverStatus, FscpV2DeviceBundlesDto,
    FscpV2DeviceBundlesRequest, FscpV2DeviceProofDto, FscpV2DeviceRefDto,
    FscpV2EstablishInboundRequest, FscpV2EstablishOutboundRequest, FscpV2HandshakeDto,
    FscpV2IdentityBindingVerdict, FscpV2MaterialEnsureRequest, FscpV2MaterialStateDto,
    FscpV2PrepareD2dTargetRequest, FscpV2ReceiveDmRequest, FscpV2ReceiveOutcome, FscpV2ReceivedDto,
    FscpV2RestoreKeyBackupRequest, FscpV2RotateKeyBackupPassphraseRequest, FscpV2SafetyIdentityDto,
    FscpV2SafetyNumberDto, FscpV2SafetyNumberRequest, FscpV2SendAttemptOutcome,
    FscpV2SendD2dRecoveryRequest, FscpV2SendDmRequest, FscpV2SendRecipientDto,
    FscpV2SendRetryAction, FscpV2SendRetryDto, FscpV2SendRetryRequest, FscpV2SenderDeviceStatus,
    FscpV2SentDto, FscpV2SessionDto, FscpV2SignDeviceApprovalRequest, FscpV2SignDeviceProofRequest,
    FscpV2StoredDeviceStatus, FscpV2d2dAppliedDto as FscpV2D2dAppliedDto,
    FscpV2d2dEnvelopeBuiltDto as FscpV2D2dEnvelopeBuiltDto,
    FscpV2d2dEnvelopeBuiltDtoRecoveryRequestId as FscpV2D2dEnvelopeBuiltDtoRecoveryRequestId,
    FscpV2d2dTargetPreparedDto as FscpV2D2dTargetPreparedDto,
    FscpV2d2dTargetPreparedDtoDeviceKeyId as FscpV2D2dTargetPreparedDtoDeviceKeyId,
    FscpV2d2dTargetPreparedDtoDeviceUuid as FscpV2D2dTargetPreparedDtoDeviceUuid,
    FscpV2d2dTargetPreparedDtoFingerprintHex as FscpV2D2dTargetPreparedDtoFingerprintHex,
    SessionAuthErrorCode, SessionAuthResultDto, SessionAuthStatus, SessionCompleteProfileRequest,
    SessionPasswordResetCompleteRequest, SessionPasswordResetStartRequest,
    SessionPasswordResetVerifyRequest, SessionRegisterCancelRequest, SessionRegisterRequest,
    SessionRegisterVerifyRequest, SessionSignInRequest, SessionSignOutRequest, SessionStateDto,
    SessionStateDtoChallengeError, SessionTwoFactorCodeRequest, SessionTwoFactorPasswordRequest,
    StateSnapshotDto, StateSnapshotRequest,
};

/// ABI version of the bridge command/event surface (`bridge_abi_version`).
pub const BRIDGE_ABI_VERSION: u32 = 2;

/// Revision of the bridge payload schema in `artifacts/contracts/bridge/bridge.schema.json`.
pub const BRIDGE_SCHEMA_VERSION: u32 = 15;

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
        assert_eq!(BRIDGE_ABI_VERSION, 2);
        assert_eq!(BRIDGE_SCHEMA_VERSION, 15);
    }

    #[test]
    fn a_transport_request_names_an_operation_and_carries_no_credential() {
        let request: BridgeTransportRequestDto =
            serde_json::from_value(fixture("bridge_transport_request.green.json"))
                .expect("the transport request parses");
        assert_eq!(request.transport_id, 11);
        assert_eq!(
            request.operation,
            BridgeTransportOperation::UserAgreementKey
        );
        assert_eq!(
            request.subject.as_deref().map(String::as_str),
            Some("8b1c2d3e-4f50-4a6b-8c9d-0e1f2a3b4c5d")
        );
        assert!(request.body.is_none());
        assert!(request.method.is_none());
        assert!(request.path_and_query.is_none());
        assert!(request.device_proof.is_none());
        let unknown = fixture("bridge_transport_request.red.unknown_operation.json");
        assert!(serde_json::from_value::<BridgeTransportRequestDto>(unknown).is_err());
    }

    #[test]
    fn a_transport_request_carries_the_signed_device_proof_fields() {
        let request: BridgeTransportRequestDto =
            serde_json::from_value(fixture("bridge_transport_request.device_proof.green.json"))
                .expect("the device-proof transport request parses");
        assert_eq!(request.operation, BridgeTransportOperation::PostEpochs);
        assert_eq!(request.method.as_deref(), Some("POST"));
        assert_eq!(
            request.path_and_query.as_deref(),
            Some("/api/messaging/e2e/epochs")
        );
        let proof: serde_json::Value = serde_json::from_str(
            request
                .device_proof
                .as_deref()
                .expect("the device proof is present"),
        )
        .expect("the device proof is JSON text");
        assert_eq!(proof["deviceUuid"], "abababab-abab-4bab-8bab-abababababac");
        assert_eq!(proof["timestampUnixSeconds"], 1_800_000_000);

        let unknown = fixture("bridge_transport_request.red.unknown_field.json");
        assert!(serde_json::from_value::<BridgeTransportRequestDto>(unknown).is_err());
        let bad_type = fixture("bridge_transport_request.red.bad_proof_type.json");
        assert!(serde_json::from_value::<BridgeTransportRequestDto>(bad_type).is_err());
    }

    #[test]
    fn a_transport_response_reports_status_only_with_an_ok_outcome() {
        let response: BridgeTransportResponseDto =
            serde_json::from_value(fixture("bridge_transport_response.green.json"))
                .expect("the transport response parses");
        assert_eq!(response.outcome, BridgeTransportOutcome::Ok);
        assert_eq!(response.status, Some(200));
        assert!(response.body.is_some());
        let unknown = fixture("bridge_transport_response.red.unknown_outcome.json");
        assert!(serde_json::from_value::<BridgeTransportResponseDto>(unknown).is_err());
    }

    #[test]
    fn the_fscp_requests_carry_no_result_and_the_events_carry_no_secret() {
        let resolve: FscpResolveRequest =
            serde_json::from_value(fixture("fscp_resolve_request.green.json"))
                .expect("the resolve request parses");
        assert!(resolve.account_password.is_none());
        let sync: FscpSyncOnLoginRequest =
            serde_json::from_value(fixture("fscp_sync_on_login_request.green.json"))
                .expect("the login-sync request parses");
        assert_eq!(
            sync.account_password.as_deref().map(String::as_str),
            Some("correct horse battery staple")
        );
        assert!(sync.authoritative_overwrite);

        let event: FscpBootstrapEventDto =
            serde_json::from_value(fixture("fscp_bootstrap_event.green.json"))
                .expect("the bootstrap event parses");
        assert_eq!(event.request_id, 21);
        assert_eq!(
            event.bootstrap.status,
            BridgeFscpBootstrapStatus::RegistrationPending
        );
        assert!(event.bootstrap.has_local_material);
        assert_eq!(event.attempts, Some(2));
        assert_eq!(
            event.backup_skipped_reason,
            Some(BridgeFscpBackupSkipReason::NotReady)
        );
    }

    #[test]
    fn the_epoch_event_is_a_value_not_an_error() {
        let event: FscpEpochEventDto =
            serde_json::from_value(fixture("fscp_epoch_event.green.json"))
                .expect("the epoch event parses");
        assert_eq!(event.status, BridgeFscpEpochStatus::ReUnlockRequired);
        assert_eq!((event.epoch, event.sequence), (5, 0));
    }

    #[test]
    fn the_material_surface_reports_existence_and_never_a_key() {
        let request: FscpMaterialRequest =
            serde_json::from_value(fixture("fscp_material_request.green.json"))
                .expect("the material request parses");
        assert_eq!(
            request.owner_user_uuid.as_str(),
            "4d0f1e2a-3b4c-4d5e-9f60-718293a4b5c6"
        );
        assert!(
            serde_json::from_value::<FscpMaterialRequest>(fixture(
                "fscp_material_request.red.empty_owner.json"
            ))
            .is_err(),
            "a blank owner is refused"
        );

        let event: FscpMaterialEventDto =
            serde_json::from_value(fixture("fscp_material_event.green.json"))
                .expect("the material event parses");
        assert_eq!(event.request_id, 61);
        assert!(event.has_local_material);
        assert!(event.has_device_pair);
        assert_eq!(
            event.device_uuid_from_server.as_deref().map(String::as_str),
            Some("9f60213a-4b5c-4d6e-8f70-8192a3b4c5d6")
        );
        assert!(
            serde_json::from_value::<FscpMaterialEventDto>(fixture(
                "fscp_material_event.red.negative_request_id.json"
            ))
            .is_err(),
            "request ids are non-negative"
        );
    }

    #[test]
    fn the_sign_out_payload_makes_the_wipe_explicit() {
        let request: SessionSignOutRequest =
            serde_json::from_value(fixture("session_sign_out_request.green.json"))
                .expect("the sign-out payload parses");
        assert!(request.wipe_local_material);
        assert_eq!(
            request.owner_user_uuid.as_deref().map(String::as_str),
            Some("4d0f1e2a-3b4c-4d5e-9f60-718293a4b5c6")
        );
        assert!(
            serde_json::from_value::<SessionSignOutRequest>(fixture(
                "session_sign_out_request.red.missing_wipe_flag.json"
            ))
            .is_err(),
            "the wipe switch is explicit"
        );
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
        // The generated envelope accepts any published ABI >= 1: the runtime narrows the
        // handshake to N/N-1 and refuses stale builds (`ffi_abi.md` §1, ffi handshake tests).
        let mut value = fixture("bridge_handshake.green.json");
        value["bridge_abi_version"] = serde_json::json!(BRIDGE_ABI_VERSION - 1);
        let previous: BridgeHandshake =
            serde_json::from_value(value).expect("the previous ABI is representable");
        assert_eq!(previous.bridge_abi_version.get(), BRIDGE_ABI_VERSION - 1);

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

    #[test]
    fn the_v2_material_surface_reports_the_device_id_and_never_a_key() {
        let request: FscpV2MaterialEnsureRequest =
            serde_json::from_value(fixture("fscp_v2_material_ensure_request.green.json"))
                .expect("the material request parses");
        assert_eq!(request.one_time_pre_key_ids.len(), 1);
        assert!(
            serde_json::from_value::<FscpV2MaterialEnsureRequest>(fixture(
                "fscp_v2_material_ensure_request.red.unknown_field.json"
            ))
            .is_err(),
            "a key-shaped field is not part of the request"
        );

        let state: FscpV2MaterialStateDto =
            serde_json::from_value(fixture("fscp_v2_material_state.green.json"))
                .expect("the material state parses");
        assert_eq!(state.request_id, 101);
        assert!(state.has_material);
        assert_eq!(
            state.device_key_id.as_str(),
            "0f1a2b3c-4d5e-4f60-8a1b-2c3d4e5f6a7b"
        );
        assert!(
            serde_json::from_value::<FscpV2MaterialStateDto>(fixture(
                "fscp_v2_material_state.red.negative_request_id.json"
            ))
            .is_err(),
            "request ids are non-negative"
        );
    }

    #[test]
    fn the_v2_handshake_is_a_public_transcript() {
        let handshake: FscpV2HandshakeDto =
            serde_json::from_value(fixture("fscp_v2_handshake.green.json"))
                .expect("the handshake parses");
        assert!(handshake.recipient_one_time_pre_key_id.is_none());
        assert!(!handshake.ephemeral_public_key_base64_url.is_empty());
        assert!(!handshake.ml_kem_ciphertext_base64_url.is_empty());
        assert!(
            serde_json::from_value::<FscpV2HandshakeDto>(fixture(
                "fscp_v2_handshake.red.missing_ciphertext.json"
            ))
            .is_err(),
            "both public halves are required"
        );
    }

    #[test]
    fn the_v2_establishment_requests_name_their_owner() {
        let outbound: FscpV2EstablishOutboundRequest =
            serde_json::from_value(fixture("fscp_v2_establish_outbound_request.green.json"))
                .expect("the outbound request parses");
        assert!(!outbound.recipient_device_bundle_json.is_empty());
        assert!(outbound.recipient_one_time_pre_key_id.is_none());
        assert!(
            serde_json::from_value::<FscpV2EstablishOutboundRequest>(fixture(
                "fscp_v2_establish_outbound_request.red.missing_owner.json"
            ))
            .is_err()
        );

        let inbound: FscpV2EstablishInboundRequest =
            serde_json::from_value(fixture("fscp_v2_establish_inbound_request.green.json"))
                .expect("the inbound request parses");
        assert_eq!(
            inbound.received_session_id.as_str(),
            "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"
        );
        assert!(
            !inbound
                .initiator_ratchet_dh_public_key_base64_url
                .is_empty()
        );
        assert!(
            serde_json::from_value::<FscpV2EstablishInboundRequest>(fixture(
                "fscp_v2_establish_inbound_request.red.missing_handshake.json"
            ))
            .is_err()
        );
    }

    #[test]
    fn the_v2_session_event_carries_the_handshake_only_for_an_outbound_session() {
        let session: FscpV2SessionDto =
            serde_json::from_value(fixture("fscp_v2_session.green.json"))
                .expect("the session event parses");
        assert!(session.handshake.is_some());
        assert!(
            serde_json::from_value::<FscpV2SessionDto>(fixture(
                "fscp_v2_session.red.unknown_field.json"
            ))
            .is_err(),
            "a session event never carries ratchet state"
        );

        let inbound = serde_json::json!({
            "requestId": 105,
            "sessionId": session.session_id,
            "handshake": null,
        });
        let parsed: FscpV2SessionDto =
            serde_json::from_value(inbound).expect("an inbound session has no handshake");
        assert!(parsed.handshake.is_none());
    }

    #[test]
    fn the_v2_send_request_carries_the_plaintext_as_an_object() {
        let request: FscpV2SendDmRequest =
            serde_json::from_value(fixture("fscp_v2_send_dm_request.green.json"))
                .expect("the send request parses");
        assert_eq!(request.recipients.len(), 1);
        assert!(request.recipients[0].handshake.is_some());
        assert!(request.sender_device_key_bundle.is_some());
        assert!(request.frank_tag_base64_url.is_none());
        assert!(request.sender_other_epoch_devices.is_empty());
        assert!(request.plaintext.contains_key("blocks"));
        assert!(
            serde_json::from_value::<FscpV2SendDmRequest>(fixture(
                "fscp_v2_send_dm_request.red.plaintext_not_object.json"
            ))
            .is_err(),
            "the plaintext is a JSON object"
        );

        let sent: FscpV2SentDto = serde_json::from_value(fixture("fscp_v2_sent.green.json"))
            .expect("the sent event parses");
        assert!(sent.wire.starts_with("fscp2:"));
        assert!(
            serde_json::from_value::<FscpV2SentDto>(fixture(
                "fscp_v2_sent.red.negative_request_id.json"
            ))
            .is_err()
        );
    }

    #[test]
    fn the_v2_receive_outcome_is_a_closed_verdict() {
        let request: FscpV2ReceiveDmRequest =
            serde_json::from_value(fixture("fscp_v2_receive_dm_request.green.json"))
                .expect("the receive request parses");
        assert_eq!(
            request.sender_device_status,
            FscpV2SenderDeviceStatus::Active
        );
        assert_eq!(request.received_at_unix_seconds, 1_796_308_800);
        assert!(
            serde_json::from_value::<FscpV2ReceiveDmRequest>(fixture(
                "fscp_v2_receive_dm_request.red.unknown_sender_status.json"
            ))
            .is_err()
        );

        let received: FscpV2ReceivedDto =
            serde_json::from_value(fixture("fscp_v2_received.green.json"))
                .expect("the received event parses");
        assert_eq!(received.outcome, FscpV2ReceiveOutcome::Stored);
        assert!(received.plaintext_json.is_some());
        assert!(received.rejection.is_none());
        // A stored replay is decided before the anchors: no D54 verdict or identity.
        assert!(received.identity_verdict.is_none());
        assert!(received.sender_identity.is_none());
        assert!(FscpV2ReceiveOutcome::from_str("opened").is_ok());
        assert!(matches!(
            FscpV2IdentityBindingVerdict::from_str("firstContact"),
            Ok(FscpV2IdentityBindingVerdict::FirstContact)
        ));
        assert!(FscpV2IdentityBindingVerdict::from_str("rebind").is_err());
        assert!(
            serde_json::from_value::<FscpV2ReceivedDto>(fixture(
                "fscp_v2_received.red.unknown_outcome.json"
            ))
            .is_err()
        );
    }

    #[test]
    fn the_device_bundle_read_surface_exposes_both_public_bundles() {
        let request: FscpV2DeviceBundlesRequest =
            serde_json::from_value(fixture("fscp_v2_device_bundles_request.green.json"))
                .expect("the device-bundle request parses");
        assert_eq!(
            request.owner_user_uuid,
            "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
        );
        assert!(
            serde_json::from_value::<FscpV2DeviceBundlesRequest>(fixture(
                "fscp_v2_device_bundles_request.red.unknown_field.json"
            ))
            .is_err(),
            "the device-bundle request is closed"
        );

        let bundles: FscpV2DeviceBundlesDto =
            serde_json::from_value(fixture("fscp_v2_device_bundles.green.json"))
                .expect("the device-bundle event parses");
        assert_eq!(bundles.request_id, 31);
        for bundle in [&bundles.pending_bundle, &bundles.active_bundle] {
            assert!(
                matches!(
                    serde_json::to_value(bundle).expect("the bundle serializes"),
                    serde_json::Value::Object(_)
                ),
                "each bundle is a JSON object"
            );
            assert_eq!(
                bundle.get("userUuid").and_then(serde_json::Value::as_str),
                Some("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa")
            );
            assert_eq!(
                bundle.get("deviceUuid").and_then(serde_json::Value::as_str),
                Some("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb")
            );
            assert!(bundle.get("deviceKeyId").is_some());
            assert!(bundle.get("keyEpochId").is_some());
        }
        assert!(
            serde_json::from_value::<FscpV2DeviceBundlesDto>(fixture(
                "fscp_v2_device_bundles.red.missing_active_bundle.json"
            ))
            .is_err(),
            "both public device bundles are required"
        );
        assert!(
            serde_json::from_value::<FscpV2DeviceBundlesDto>(fixture(
                "fscp_v2_device_bundles.red.null_active_bundle.json"
            ))
            .is_err(),
            "a null active bundle is not the approved-state object"
        );
    }

    #[test]
    fn the_safety_number_surface_binds_both_identity_pairs() {
        let identity: FscpV2SafetyIdentityDto =
            serde_json::from_value(fixture("fscp_v2_safety_identity.green.json"))
                .expect("the safety identity parses");
        assert_eq!(identity.user_uuid, "3f1a2b3c-4d5e-4f60-8a1b-2c3d4e5f6a7b");
        assert_eq!(
            identity.key_epoch_id,
            "7c8d9e0f-1a2b-4c3d-8e4f-5a6b7c8d9e0f"
        );
        assert!(!identity.ed25519_public_key_base64_url.is_empty());
        assert!(!identity.ml_dsa65_public_key_base64_url.is_empty());
        assert!(
            serde_json::from_value::<FscpV2SafetyIdentityDto>(fixture(
                "fscp_v2_safety_identity.red.missing_epoch.json"
            ))
            .is_err(),
            "the key epoch is part of every identity"
        );

        let request: FscpV2SafetyNumberRequest =
            serde_json::from_value(fixture("fscp_v2_safety_number_request.green.json"))
                .expect("the safety-number request parses");
        assert_eq!(
            request.conversation_uuid,
            "c1d2e3f4-a5b6-4c7d-8e9f-0a1b2c3d4e5f"
        );
        assert_eq!(
            request.first.key_epoch_id,
            "7c8d9e0f-1a2b-4c3d-8e4f-5a6b7c8d9e0f"
        );
        assert_eq!(
            request.second.key_epoch_id,
            "2b3c4d5e-6f7a-4b8c-9d0e-1f2a3b4c5d6e"
        );
        assert!(
            serde_json::from_value::<FscpV2SafetyNumberRequest>(fixture(
                "fscp_v2_safety_number_request.red.unknown_field.json"
            ))
            .is_err(),
            "the safety-number request is closed"
        );

        let number: FscpV2SafetyNumberDto =
            serde_json::from_value(fixture("fscp_v2_safety_number.green.json"))
                .expect("the safety-number event parses");
        assert_eq!(number.request_id, 41);
        assert_eq!(number.safety_number.as_str().len(), 128);
        assert!(
            number
                .safety_number
                .as_str()
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()),
            "the safety number is lowercase hex"
        );
        assert!(
            serde_json::from_value::<FscpV2SafetyNumberDto>(fixture(
                "fscp_v2_safety_number.red.bad_hex.json"
            ))
            .is_err(),
            "a 127-character safety number is not the SHA-512 form"
        );
    }

    #[test]
    fn the_send_retry_surface_keeps_the_exact_wire_and_explicit_nulls() {
        let request: FscpV2SendRetryRequest =
            serde_json::from_value(fixture("fscp_v2_send_retry_request.green.json"))
                .expect("the send-retry request parses");
        assert_eq!(request.outcome, FscpV2SendAttemptOutcome::TransportFailure);
        assert_eq!(
            request.regenerated_message_uuid,
            "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d"
        );
        assert!(
            serde_json::from_value::<FscpV2SendRetryRequest>(fixture(
                "fscp_v2_send_retry_request.red.unknown_outcome.json"
            ))
            .is_err(),
            "the send-attempt outcome vocabulary is closed"
        );

        let retry: FscpV2SendRetryDto =
            serde_json::from_value(fixture("fscp_v2_send_retry.green.json"))
                .expect("the send-retry event parses");
        assert_eq!(retry.request_id, 42);
        assert_eq!(retry.action, FscpV2SendRetryAction::RetryPersistedWire);
        assert_eq!(retry.message_uuid, "d2e3f4a5-b6c7-4d8e-9f0a-1b2c3d4e5f60");
        assert!(retry.new_message_uuid.is_none());
        assert_eq!(retry.wire.as_deref(), Some("fscp2:exact-wire"));
        assert!(retry.code.is_none());
        assert!(
            serde_json::from_value::<FscpV2SendRetryDto>(fixture(
                "fscp_v2_send_retry.red.unknown_action.json"
            ))
            .is_err(),
            "the send-retry action vocabulary is closed"
        );
    }

    #[test]
    fn the_device_approval_surface_signs_only_the_new_device_public_half() {
        let request: FscpV2SignDeviceApprovalRequest =
            serde_json::from_value(fixture("fscp_v2_sign_device_approval_request.green.json"))
                .expect("the device-approval request parses");
        assert_eq!(
            request.owner_user_uuid,
            "3f1a2b3c-4d5e-4f60-8a1b-2c3d4e5f6a7b"
        );
        assert_eq!(
            request.approving_device_uuid,
            "5a6b7c8d-9e0f-4a1b-8c2d-3e4f5a6b7c8d"
        );
        assert_eq!(
            request.approving_device_status,
            FscpV2DeviceApproverStatus::Active
        );
        assert_eq!(request.key_epoch_id, "7c8d9e0f-1a2b-4c3d-8e4f-5a6b7c8d9e0f");
        assert_eq!(
            request.new_device_uuid,
            "9e0f1a2b-3c4d-4e5f-8a6b-7c8d9e0f1a2b"
        );
        assert_eq!(
            request.new_device_key_id,
            "c1d2e3f4-a5b6-4c7d-8e9f-0a1b2c3d4e5f"
        );
        assert_eq!(
            request.new_device_signing_ed25519_public_key_base64_url,
            "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"
        );
        assert_eq!(
            request.new_device_signing_ml_dsa65_public_key_base64_url,
            "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8"
        );
        assert!(
            serde_json::from_value::<FscpV2SignDeviceApprovalRequest>(fixture(
                "fscp_v2_sign_device_approval_request.red.unknown_status.json"
            ))
            .is_err(),
            "the approver status vocabulary is closed"
        );
        assert!(
            serde_json::from_value::<FscpV2SignDeviceApprovalRequest>(fixture(
                "fscp_v2_sign_device_approval_request.red.missing_new_device_key.json"
            ))
            .is_err(),
            "every device-approval request field is required"
        );

        let approval: FscpV2DeviceApprovalDto =
            serde_json::from_value(fixture("fscp_v2_device_approval.green.json"))
                .expect("the device-approval event parses");
        assert_eq!(approval.request_id, 43);
        assert_eq!(
            approval.approving_device_uuid,
            "5a6b7c8d-9e0f-4a1b-8c2d-3e4f5a6b7c8d"
        );
        assert_eq!(
            approval.approval_signature_base64_url,
            "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"
        );
        assert_eq!(
            approval.approval_ml_dsa65_signature_base64_url,
            "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8"
        );
        assert!(
            serde_json::from_value::<FscpV2DeviceApprovalDto>(fixture(
                "fscp_v2_device_approval.red.unknown_field.json"
            ))
            .is_err(),
            "the device-approval event is closed and carries no private key"
        );
        assert!(
            serde_json::from_value::<FscpV2DeviceApprovalDto>(fixture(
                "fscp_v2_device_approval.red.negative_request_id.json"
            ))
            .is_err(),
            "request ids are non-negative"
        );
    }

    #[test]
    fn the_device_proof_surface_carries_only_public_halves() {
        let request: FscpV2SignDeviceProofRequest =
            serde_json::from_value(fixture("fscp_v2_sign_device_proof_request.green.json"))
                .expect("the device-proof request parses");
        assert_eq!(
            request.owner_user_uuid,
            "3f1a2b3c-4d5e-4f60-8a1b-2c3d4e5f6a7b"
        );
        assert_eq!(request.method, "POST");
        assert_eq!(
            request.path_and_query,
            "/api/messaging/e2e/history-backup?deviceUuid=5a6b7c8d-9e0f-4a1b-8c2d-3e4f5a6b7c8d"
        );
        assert!(
            serde_json::from_value::<FscpV2SignDeviceProofRequest>(fixture(
                "fscp_v2_sign_device_proof_request.red.unknown_field.json"
            ))
            .is_err(),
            "the device-proof request is closed"
        );
        assert!(
            serde_json::from_value::<FscpV2SignDeviceProofRequest>(fixture(
                "fscp_v2_sign_device_proof_request.red.missing_path.json"
            ))
            .is_err(),
            "every device-proof request field is required"
        );

        let proof: FscpV2DeviceProofDto =
            serde_json::from_value(fixture("fscp_v2_device_proof.green.json"))
                .expect("the device-proof event parses");
        assert_eq!(proof.request_id, 57);
        assert_eq!(proof.device_uuid, "5a6b7c8d-9e0f-4a1b-8c2d-3e4f5a6b7c8d");
        assert_eq!(proof.timestamp_unix_seconds, 1_800_000_000);
        assert_eq!(proof.nonce_base64_url, "AAECAwQFBgcICQoLDA0ODw");
        assert_eq!(
            proof.ed25519_signature_base64_url,
            "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"
        );
        assert_eq!(
            proof.ml_dsa65_signature_base64_url,
            "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8"
        );
        assert!(
            serde_json::from_value::<FscpV2DeviceProofDto>(fixture(
                "fscp_v2_device_proof.red.unknown_field.json"
            ))
            .is_err(),
            "the device-proof event is closed and carries no private key"
        );
        assert!(
            serde_json::from_value::<FscpV2DeviceProofDto>(fixture(
                "fscp_v2_device_proof.red.negative_request_id.json"
            ))
            .is_err(),
            "request ids are non-negative"
        );
    }

    #[test]
    fn the_d2d_recovery_surface_applies_a_redacted_epoch_count() {
        let request: FscpV2ApplyD2dEnvelopeRequest =
            serde_json::from_value(fixture("fscp_v2_apply_d2d_envelope_request.green.json"))
                .expect("the D2D envelope request parses");
        assert_eq!(
            request.owner_user_uuid,
            "3f1a2b3c-4d5e-4f60-8a1b-2c3d4e5f6a7b"
        );
        assert_eq!(
            request.recovery_request_id,
            "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d"
        );
        assert_eq!(
            request.source_device_uuid,
            "5a6b7c8d-9e0f-4a1b-8c2d-3e4f5a6b7c8d"
        );
        assert_eq!(request.expires_at_unix_seconds, 1_767_225_600);
        assert!(request.envelope.contains_key("envelopeVersion"));
        assert!(request.source_bundle.contains_key("deviceUuid"));
        assert!(
            serde_json::from_value::<FscpV2ApplyD2dEnvelopeRequest>(fixture(
                "fscp_v2_apply_d2d_envelope_request.red.unknown_field.json"
            ))
            .is_err(),
            "the D2D envelope request is closed and carries no private key"
        );
        assert!(
            serde_json::from_value::<FscpV2ApplyD2dEnvelopeRequest>(fixture(
                "fscp_v2_apply_d2d_envelope_request.red.non_object_envelope.json"
            ))
            .is_err(),
            "the sealed D2D envelope is a JSON object"
        );

        let applied: FscpV2D2dAppliedDto =
            serde_json::from_value(fixture("fscp_v2_d2d_applied.green.json"))
                .expect("the D2D applied event parses");
        assert_eq!(applied.request_id, 44);
        assert_eq!(
            applied.recovery_request_id,
            "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d"
        );
        assert_eq!(applied.epochs_applied, 2);
        assert!(
            serde_json::from_value::<FscpV2D2dAppliedDto>(fixture(
                "fscp_v2_d2d_applied.red.unknown_field.json"
            ))
            .is_err(),
            "the D2D applied event is closed and carries no ratchet state"
        );
        assert!(
            serde_json::from_value::<FscpV2D2dAppliedDto>(fixture(
                "fscp_v2_d2d_applied.red.negative_request_id.json"
            ))
            .is_err(),
            "request ids are non-negative"
        );
        assert!(
            serde_json::from_value::<FscpV2D2dAppliedDto>(fixture(
                "fscp_v2_d2d_applied.red.negative_epochs.json"
            ))
            .is_err(),
            "the applied epoch count is non-negative"
        );
    }

    fn bootstrap_outcome_consistent(outcome: &FscpV2BootstrapOutcomeDto) -> bool {
        match outcome.status {
            FscpV2BootstrapStatus::Bootstrapped => {
                matches!(
                    outcome.new_key_epoch_id.as_deref(),
                    Some(epoch) if !epoch.trim().is_empty()
                ) && outcome.code.is_none()
            }
            FscpV2BootstrapStatus::Rejected => {
                outcome.new_key_epoch_id.is_none() && outcome.code.is_some()
            }
        }
    }

    #[test]
    fn a_transport_request_can_post_epochs_for_the_first_v2_epoch() {
        let request: BridgeTransportRequestDto =
            serde_json::from_value(fixture("bridge_transport_request.post_epochs.green.json"))
                .expect("the postEpochs transport request parses");
        assert_eq!(request.transport_id, 12);
        assert_eq!(request.operation, BridgeTransportOperation::PostEpochs);
        assert_eq!(request.operation.to_string(), "postEpochs");
        assert_eq!(
            BridgeTransportOperation::from_str("postEpochs").expect("postEpochs is published"),
            BridgeTransportOperation::PostEpochs
        );
        assert!(request.subject.is_none());
        assert!(request.method.is_none());
        assert!(request.path_and_query.is_none());
        assert!(request.device_proof.is_none());
        let body: serde_json::Value = serde_json::from_str(
            request
                .body
                .as_deref()
                .expect("postEpochs carries a JSON body"),
        )
        .expect("the transport body is JSON text");
        assert_eq!(
            body["newKeyEpochId"],
            "7c8d9e0f-1a2b-4c3d-8e4f-5a6b7c8d9e0f"
        );
        assert!(BridgeTransportOperation::from_str("postSecrets").is_err());
    }

    #[test]
    fn the_bootstrap_epoch_surface_creates_the_first_v2_epoch_without_secrets() {
        let request: FscpV2BootstrapEpochRequest =
            serde_json::from_value(fixture("fscp_v2_bootstrap_epoch_request.green.json"))
                .expect("the bootstrap epoch request parses");
        assert_eq!(
            request.owner_user_uuid,
            "3f1a2b3c-4d5e-4f60-8a1b-2c3d4e5f6a7b"
        );
        assert_eq!(request.device_uuid, "5a6b7c8d-9e0f-4a1b-8c2d-3e4f5a6b7c8d");
        assert_eq!(
            request.new_key_epoch_id,
            "7c8d9e0f-1a2b-4c3d-8e4f-5a6b7c8d9e0f"
        );
        assert_eq!(
            request.idempotency_key,
            "8d9e0f1a-2b3c-4d4e-9f5a-6b7c8d9e0f1a"
        );
        assert_eq!(
            request.ux_confirmation_id,
            "9e0f1a2b-3c4d-4e5f-8a6b-7c8d9e0f1a2b"
        );
        assert_eq!(
            request.signed_pre_key_id,
            "4d5e6f7a-8b9c-4d0e-8f1a-2b3c4d5e6f7a"
        );
        assert_eq!(
            request.one_time_pre_key_ids,
            vec![
                "6f7a8b9c-0d1e-4f2a-8b3c-4d5e6f7a8b9c".to_owned(),
                "7a8b9c0d-1e2f-4a3b-8c4d-5e6f7a8b9c0d".to_owned(),
            ]
        );
        assert_eq!(
            request.backup_key_id,
            "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d"
        );
        assert_eq!(request.created_at, "2026-12-17T10:11:12.123Z");
        assert_eq!(request.updated_at, "2026-12-17T10:11:12.123Z");
        assert!(
            serde_json::from_value::<FscpV2BootstrapEpochRequest>(fixture(
                "fscp_v2_bootstrap_epoch_request.red.unknown_field.json"
            ))
            .is_err(),
            "the bootstrap request is closed and carries no passphrase or secret"
        );
        assert!(
            serde_json::from_value::<FscpV2BootstrapEpochRequest>(fixture(
                "fscp_v2_bootstrap_epoch_request.red.missing_field.json"
            ))
            .is_err(),
            "every bootstrap request field is required"
        );

        let bootstrapped: FscpV2BootstrapOutcomeDto =
            serde_json::from_value(fixture("fscp_v2_bootstrap_outcome.bootstrapped.green.json"))
                .expect("the bootstrapped outcome parses");
        assert_eq!(bootstrapped.request_id, 71);
        assert_eq!(
            bootstrapped.owner_user_uuid,
            "3f1a2b3c-4d5e-4f60-8a1b-2c3d4e5f6a7b"
        );
        assert_eq!(bootstrapped.status, FscpV2BootstrapStatus::Bootstrapped);
        assert_eq!(
            bootstrapped.new_key_epoch_id.as_deref(),
            Some("7c8d9e0f-1a2b-4c3d-8e4f-5a6b7c8d9e0f")
        );
        assert_eq!(bootstrapped.code, None);
        assert!(bootstrap_outcome_consistent(&bootstrapped));

        let rejected: FscpV2BootstrapOutcomeDto =
            serde_json::from_value(fixture("fscp_v2_bootstrap_outcome.rejected.green.json"))
                .expect("the rejected outcome parses");
        assert_eq!(rejected.request_id, 72);
        assert_eq!(rejected.status, FscpV2BootstrapStatus::Rejected);
        assert_eq!(rejected.new_key_epoch_id, None);
        assert_eq!(
            rejected.code,
            Some(FscpV2BootstrapOutcomeCode::StepUpRequired)
        );
        assert!(bootstrap_outcome_consistent(&rejected));

        for name in [
            "fscp_v2_bootstrap_outcome.red.unknown_status.json",
            "fscp_v2_bootstrap_outcome.red.unknown_code.json",
            "fscp_v2_bootstrap_outcome.red.unknown_field.json",
            "fscp_v2_bootstrap_outcome.red.negative_request_id.json",
            "fscp_v2_bootstrap_outcome.red.missing_new_key_epoch_id.json",
        ] {
            assert!(
                serde_json::from_value::<FscpV2BootstrapOutcomeDto>(fixture(name)).is_err(),
                "{name} must be rejected by the generated DTO"
            );
        }
        for name in [
            "fscp_v2_bootstrap_outcome.red.bootstrapped_with_code.json",
            "fscp_v2_bootstrap_outcome.red.rejected_with_epoch.json",
        ] {
            let outcome: FscpV2BootstrapOutcomeDto =
                serde_json::from_value(fixture(name)).expect("the red fixture decodes as a DTO");
            assert!(
                !bootstrap_outcome_consistent(&outcome),
                "{name} violates the bootstrapped/rejected invariant"
            );
        }
    }

    fn d2d_approver_fields_consistent(
        approver_bundle_present: bool,
        approver_status_present: bool,
    ) -> bool {
        approver_bundle_present == approver_status_present
    }

    #[test]
    fn the_d2d_target_prepare_request_is_closed_and_pairs_the_approver_fields() {
        let request: FscpV2PrepareD2dTargetRequest =
            serde_json::from_value(fixture("fscp_v2_prepare_d2d_target_request.green.json"))
                .expect("the prepare D2D target request parses");
        assert_eq!(request.user_uuid, "3f1a2b3c-4d5e-4f60-8a1b-2c3d4e5f6a7b");
        assert_eq!(request.key_epoch_id, "7c8d9e0f-1a2b-4c3d-8e4f-5a6b7c8d9e0f");
        assert_eq!(
            request.target_device_uuid,
            "5a6b7c8d-9e0f-4a1b-8c2d-3e4f5a6b7c8d"
        );
        assert_eq!(
            request.target_device_key_id,
            "6b7c8d9e-0f1a-4b2c-8d3e-4f5a6b7c8d9e"
        );
        assert_eq!(request.target_status, FscpV2StoredDeviceStatus::Pending);
        assert!(request.target_bundle.contains_key("deviceKeyId"));
        assert!(request.approve_record.is_some());
        assert!(request.approver_bundle.is_some());
        assert_eq!(
            request.approver_status,
            Some(FscpV2StoredDeviceStatus::Active)
        );
        assert!(d2d_approver_fields_consistent(
            request.approver_bundle.is_some(),
            request.approver_status.is_some()
        ));

        for name in [
            "fscp_v2_prepare_d2d_target_request.red.unknown_field.json",
            "fscp_v2_prepare_d2d_target_request.red.missing_field.json",
            "fscp_v2_prepare_d2d_target_request.red.non_object_target_bundle.json",
            "fscp_v2_prepare_d2d_target_request.red.non_object_approve_record.json",
            "fscp_v2_prepare_d2d_target_request.red.non_object_approver_bundle.json",
            "fscp_v2_prepare_d2d_target_request.red.unknown_status.json",
        ] {
            assert!(
                serde_json::from_value::<FscpV2PrepareD2dTargetRequest>(fixture(name)).is_err(),
                "{name} must be rejected by the generated DTO"
            );
        }
        for name in [
            "fscp_v2_prepare_d2d_target_request.red.approver_bundle_without_status.json",
            "fscp_v2_prepare_d2d_target_request.red.approver_status_without_bundle.json",
        ] {
            let request: FscpV2PrepareD2dTargetRequest =
                serde_json::from_value(fixture(name)).expect("the invariant red fixture decodes");
            assert!(
                !d2d_approver_fields_consistent(
                    request.approver_bundle.is_some(),
                    request.approver_status.is_some()
                ),
                "{name} violates the approver pair invariant"
            );
        }
    }

    #[test]
    fn the_prepared_target_event_carries_non_empty_ids_and_a_lowercase_fingerprint() {
        let prepared: FscpV2D2dTargetPreparedDto =
            serde_json::from_value(fixture("fscp_v2_d2d_target_prepared.green.json"))
                .expect("the prepared target event parses");
        assert_eq!(prepared.request_id, 81);
        assert_eq!(
            prepared.device_uuid.as_str(),
            "5a6b7c8d-9e0f-4a1b-8c2d-3e4f5a6b7c8d"
        );
        assert_eq!(
            prepared.device_key_id.as_str(),
            "6b7c8d9e-0f1a-4b2c-8d3e-4f5a6b7c8d9e"
        );
        assert_eq!(
            prepared.fingerprint_hex.as_str(),
            "0123456789abcdef".repeat(4)
        );

        for name in [
            "fscp_v2_d2d_target_prepared.red.unknown_field.json",
            "fscp_v2_d2d_target_prepared.red.negative_request_id.json",
            "fscp_v2_d2d_target_prepared.red.blank_device_uuid.json",
            "fscp_v2_d2d_target_prepared.red.blank_device_key_id.json",
            "fscp_v2_d2d_target_prepared.red.bad_fingerprint_hex.json",
            "fscp_v2_d2d_target_prepared.red.short_fingerprint_hex.json",
        ] {
            assert!(
                serde_json::from_value::<FscpV2D2dTargetPreparedDto>(fixture(name)).is_err(),
                "{name} must be rejected by the generated DTO"
            );
        }
    }

    #[test]
    fn the_send_d2d_recovery_request_has_no_approval_token_and_keeps_the_approver_pair() {
        let value = fixture("fscp_v2_send_d2d_recovery_request.green.json");
        assert!(
            !value
                .as_object()
                .is_some_and(|object| object.contains_key("trustedDeviceApprovalToken"))
        );
        let request: FscpV2SendD2dRecoveryRequest =
            serde_json::from_value(value).expect("the send D2D recovery request parses");
        assert_eq!(
            request.owner_user_uuid,
            "3f1a2b3c-4d5e-4f60-8a1b-2c3d4e5f6a7b"
        );
        assert_eq!(request.user_uuid, request.owner_user_uuid);
        assert_eq!(request.key_epoch_id, "7c8d9e0f-1a2b-4c3d-8e4f-5a6b7c8d9e0f");
        assert_eq!(
            request.target_device_uuid,
            "5a6b7c8d-9e0f-4a1b-8c2d-3e4f5a6b7c8d"
        );
        assert_eq!(
            request.target_device_key_id,
            "6b7c8d9e-0f1a-4b2c-8d3e-4f5a6b7c8d9e"
        );
        assert_eq!(request.target_status, FscpV2StoredDeviceStatus::Pending);
        assert!(request.target_bundle.contains_key("deviceKeyId"));
        assert!(request.approve_record.is_some());
        assert!(request.approver_bundle.is_some());
        assert_eq!(
            request.approver_status,
            Some(FscpV2StoredDeviceStatus::Active)
        );
        assert_eq!(
            request.recovery_request_id,
            "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d"
        );
        assert_eq!(request.confirmation_hex, "0123456789abcdef".repeat(4));
        assert!(d2d_approver_fields_consistent(
            request.approver_bundle.is_some(),
            request.approver_status.is_some()
        ));

        for name in [
            "fscp_v2_send_d2d_recovery_request.red.unknown_field.json",
            "fscp_v2_send_d2d_recovery_request.red.missing_field.json",
            "fscp_v2_send_d2d_recovery_request.red.non_object_target_bundle.json",
            "fscp_v2_send_d2d_recovery_request.red.unknown_status.json",
        ] {
            assert!(
                serde_json::from_value::<FscpV2SendD2dRecoveryRequest>(fixture(name)).is_err(),
                "{name} must be rejected by the generated DTO"
            );
        }
        for name in [
            "fscp_v2_send_d2d_recovery_request.red.approver_bundle_without_status.json",
            "fscp_v2_send_d2d_recovery_request.red.approver_status_without_bundle.json",
        ] {
            let request: FscpV2SendD2dRecoveryRequest =
                serde_json::from_value(fixture(name)).expect("the invariant red fixture decodes");
            assert!(
                !d2d_approver_fields_consistent(
                    request.approver_bundle.is_some(),
                    request.approver_status.is_some()
                ),
                "{name} violates the approver pair invariant"
            );
        }
    }

    #[test]
    fn the_built_envelope_event_carries_the_public_envelope_object_only() {
        let built: FscpV2D2dEnvelopeBuiltDto =
            serde_json::from_value(fixture("fscp_v2_d2d_envelope_built.green.json"))
                .expect("the built envelope event parses");
        assert_eq!(built.request_id, 82);
        assert_eq!(
            built.recovery_request_id.as_str(),
            "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d"
        );
        assert_eq!(built.envelope["version"], 2);
        assert_eq!(
            built.envelope["targetDeviceUuid"],
            "5a6b7c8d-9e0f-4a1b-8c2d-3e4f5a6b7c8d"
        );
        assert!(!built.envelope.contains_key("PrivateKey"));

        for name in [
            "fscp_v2_d2d_envelope_built.red.unknown_field.json",
            "fscp_v2_d2d_envelope_built.red.negative_request_id.json",
            "fscp_v2_d2d_envelope_built.red.non_object_envelope.json",
            "fscp_v2_d2d_envelope_built.red.blank_recovery_request_id.json",
        ] {
            assert!(
                serde_json::from_value::<FscpV2D2dEnvelopeBuiltDto>(fixture(name)).is_err(),
                "{name} must be rejected by the generated DTO"
            );
        }
    }

    #[test]
    fn the_session_auth_surface_takes_user_input_only_and_never_echoes_a_token() {
        let sign_in: SessionSignInRequest =
            serde_json::from_value(fixture("session_sign_in_request.green.json"))
                .expect("the sign-in request parses");
        assert_eq!(sign_in.identifier.as_str(), "user@example.com");
        assert_eq!(sign_in.password.as_str(), "correct horse battery staple");
        for name in [
            "session_sign_in_request.red.missing_password.json",
            "session_sign_in_request.red.unknown_field.json",
        ] {
            assert!(
                serde_json::from_value::<SessionSignInRequest>(fixture(name)).is_err(),
                "{name} must be rejected by the generated DTO"
            );
        }

        let password: SessionTwoFactorPasswordRequest =
            serde_json::from_value(fixture("session_two_factor_password_request.green.json"))
                .expect("the two-factor password variant parses");
        assert_eq!(password.password.as_str(), "correct horse battery staple");
        assert!(
            serde_json::from_value::<SessionTwoFactorPasswordRequest>(fixture(
                "session_two_factor_password_request.red.blank_password.json"
            ))
            .is_err()
        );
        let code: SessionTwoFactorCodeRequest =
            serde_json::from_value(fixture("session_two_factor_code_request.green.json"))
                .expect("the two-factor code variant parses");
        assert_eq!(code.code.as_str(), "123456");
        assert!(
            serde_json::from_value::<SessionTwoFactorCodeRequest>(fixture(
                "session_two_factor_code_request.red.blank_code.json"
            ))
            .is_err()
        );

        let register: SessionRegisterRequest =
            serde_json::from_value(fixture("session_register_request.green.json"))
                .expect("the register request parses");
        assert_eq!(register.email.as_str(), "new@example.com");
        let verify: SessionRegisterVerifyRequest =
            serde_json::from_value(fixture("session_register_verify_request.green.json"))
                .expect("the register verification parses");
        assert_eq!(verify.code.as_str(), "123456");
        assert_eq!(verify.email.as_str(), "new@example.com");
        let cancel: SessionRegisterCancelRequest =
            serde_json::from_value(fixture("session_register_cancel_request.green.json"))
                .expect("the register cancellation parses");
        assert_eq!(cancel.email.as_str(), "new@example.com");

        let reset_start: SessionPasswordResetStartRequest =
            serde_json::from_value(fixture("session_password_reset_start_request.green.json"))
                .expect("the reset start parses");
        assert_eq!(reset_start.email.as_str(), "user@example.com");
        let reset_verify: SessionPasswordResetVerifyRequest =
            serde_json::from_value(fixture("session_password_reset_verify_request.green.json"))
                .expect("the reset verification parses");
        assert_eq!(reset_verify.code.as_str(), "123456");
        let reset_complete: SessionPasswordResetCompleteRequest = serde_json::from_value(fixture(
            "session_password_reset_complete_request.green.json",
        ))
        .expect("the reset completion parses");
        assert_eq!(
            reset_complete.new_password.as_str(),
            "another strong password"
        );
        let profile: SessionCompleteProfileRequest =
            serde_json::from_value(fixture("session_complete_profile_request.green.json"))
                .expect("the complete-profile request parses");
        assert_eq!(profile.display_name.as_str(), "Egor");
        assert_eq!(profile.username.as_str(), "egor");

        let authenticated: SessionAuthResultDto =
            serde_json::from_value(fixture("session_auth_result.authenticated.green.json"))
                .expect("the authenticated result parses");
        assert_eq!(authenticated.status, SessionAuthStatus::Authenticated);
        assert!(authenticated.error_code.is_none());
        let rejected: SessionAuthResultDto =
            serde_json::from_value(fixture("session_auth_result.rejected.green.json"))
                .expect("the rejected result parses");
        assert_eq!(rejected.status, SessionAuthStatus::Rejected);
        assert_eq!(
            rejected.error_code,
            Some(SessionAuthErrorCode::InvalidCredentials)
        );
        for name in [
            "session_auth_result.red.unknown_status.json",
            "session_auth_result.red.unknown_error_code.json",
            "session_auth_result.red.unknown_field.json",
            "session_auth_result.red.negative_request_id.json",
        ] {
            assert!(
                serde_json::from_value::<SessionAuthResultDto>(fixture(name)).is_err(),
                "{name} must be rejected by the generated DTO"
            );
        }
        for name in [
            "session_auth_result.red.rejected_without_code.json",
            "session_auth_result.red.authenticated_with_code.json",
        ] {
            let result: SessionAuthResultDto =
                serde_json::from_value(fixture(name)).expect("the invariant red fixture decodes");
            let consistent = match result.status {
                SessionAuthStatus::Rejected => result.error_code.is_some(),
                _ => result.error_code.is_none(),
            };
            assert!(
                !consistent,
                "{name} violates the status/errorCode invariant"
            );
        }
    }

    #[test]
    fn the_api_proxy_surface_is_originless_and_header_allowlisted() {
        let request: BridgeApiRequestDto =
            serde_json::from_value(fixture("bridge_api_request.green.json"))
                .expect("the API request parses");
        assert_eq!(request.request_id, 501);
        assert_eq!(request.method, BridgeHttpMethod::Get);
        assert_eq!(request.path_and_query.as_str(), "/api/auth/me");
        assert!(request.body.is_none());
        assert!(BridgeHttpMethod::from_str("HEAD").is_err());
        for name in [
            "bridge_api_request.red.unknown_method.json",
            "bridge_api_request.red.origin_path.json",
            "bridge_api_request.red.unknown_field.json",
        ] {
            assert!(
                serde_json::from_value::<BridgeApiRequestDto>(fixture(name)).is_err(),
                "{name} must be rejected by the generated DTO"
            );
        }

        let response: BridgeApiResponseDto =
            serde_json::from_value(fixture("bridge_api_response.green.json"))
                .expect("the API response parses");
        assert_eq!(response.request_id, 501);
        assert_eq!(response.status, 200);
        assert_eq!(
            response
                .headers
                .content_type
                .as_ref()
                .map(|value| value.as_str()),
            Some("application/json")
        );
        assert!(response.headers.etag.is_none());
        assert!(response.body.is_some());
        for name in [
            "bridge_api_response.red.unknown_field.json",
            "bridge_api_response_headers.red.credential_header.json",
        ] {
            assert!(
                serde_json::from_value::<BridgeApiResponseDto>(fixture(name)).is_err(),
                "{name} must be rejected by the generated DTO"
            );
        }
        let headers: BridgeApiResponseHeadersDto =
            serde_json::from_value(fixture("bridge_api_response_headers.green.json"))
                .expect("the API response headers parse");
        assert!(headers.cache_control.is_none());
        assert!(headers.retry_after.is_none());

        let metadata: BridgeApiTransferMetadataDto =
            serde_json::from_value(fixture("bridge_api_transfer_metadata.green.json"))
                .expect("the transfer metadata parses");
        assert_eq!(metadata.content_length, Some(2048));
        assert_eq!(
            metadata.file_name.as_deref().map(String::as_str),
            Some("photo.jpg")
        );
        assert!(
            serde_json::from_value::<BridgeApiTransferMetadataDto>(fixture(
                "bridge_api_transfer_metadata.red.negative_content_length.json"
            ))
            .is_err()
        );

        let upload: BridgeApiUploadRequestDto =
            serde_json::from_value(fixture("bridge_api_upload_request.green.json"))
                .expect("the upload request parses");
        assert_eq!(upload.method, BridgeHttpMethod::Post);
        assert_eq!(upload.file_handle.as_str(), "sandbox:upload:7f3a9c2e");
        for name in [
            "bridge_api_upload_request.red.missing_handle.json",
            "bridge_api_upload_request.red.unknown_field.json",
        ] {
            assert!(
                serde_json::from_value::<BridgeApiUploadRequestDto>(fixture(name)).is_err(),
                "{name} must be rejected by the generated DTO"
            );
        }

        let download: BridgeApiDownloadRequestDto =
            serde_json::from_value(fixture("bridge_api_download_request.green.json"))
                .expect("the download request parses");
        assert_eq!(download.method, BridgeHttpMethod::Get);
        assert_eq!(download.file_handle.as_str(), "sandbox:download:2c4b8e1d");
        assert!(download.metadata.content_length.is_none());
        for name in [
            "bridge_api_download_request.red.origin_path.json",
            "bridge_api_download_request.red.missing_metadata.json",
        ] {
            assert!(
                serde_json::from_value::<BridgeApiDownloadRequestDto>(fixture(name)).is_err(),
                "{name} must be rejected by the generated DTO"
            );
        }
    }
}
