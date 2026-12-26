//! Contract-schema producer: schema well-formedness, deterministic codegen, fixture gates.
//!
//! Two entry points, one per CI job (`documents/plan/w0b_scaffold_plan.md` §1.4):
//!
//! - [`check`] — `contract-schema`: every `artifacts/contracts/**/*.schema.json` is a
//!   well-formed JSON Schema 2020-12 document, the `bridge_abi_version` fixtures hold, and the
//!   shell/bff contracts publish their declared `$defs`, provisional markers and closed field
//!   allowlists with green fixtures accepted and red fixtures rejected.
//! - [`generate`] — `generate` rewrites the checked-in artifacts; `generate --check` is
//!   `schema-diff` and fails when the checked-in bytes differ from generator output.
//!
//! Nothing here runs at build time: there is no `build.rs`, no network access, and the
//! generated Rust and TypeScript are committed (`next_architecture.md` §5).

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::generated::auth_contract::{
    DisableTwoFactorRequest, LoginRequest, LoginResponse, MeResponse, RefreshRequest,
    TwoFactorChallengeResponse, TwoFactorCodeRequest, TwoFactorPasswordRequest,
    TwoFactorSetupResponse,
};
use crate::generated::bff_policy::BffPolicy;
use crate::generated::bridge_abi_version::BridgeAbiVersion;
use crate::generated::bridge_contracts::{
    BridgeApiDownloadRequestDto, BridgeApiRequestDto, BridgeApiResponseDto,
    BridgeApiResponseHeadersDto, BridgeApiTransferMetadataDto, BridgeApiUploadRequestDto,
    BridgeHandshake, BridgeTransportRequestDto, BridgeTransportResponseDto, CommandResultDto,
    DropCountersDto, FscpBootstrapEventDto, FscpBootstrapResultDto, FscpCheckEpochRequest,
    FscpEpochEventDto, FscpMaterialEventDto, FscpMaterialRequest, FscpResolveRequest,
    FscpSyncOnLoginRequest, FscpV2ApplyD2dEnvelopeRequest, FscpV2BackupOutcomeDto,
    FscpV2BootstrapEpochRequest, FscpV2BootstrapEpochWithPasswordRequest,
    FscpV2BootstrapOutcomeDto, FscpV2BootstrapStatus, FscpV2DeviceApprovalDto,
    FscpV2DeviceBundlesDto, FscpV2DeviceBundlesRequest, FscpV2DeviceProofDto,
    FscpV2EstablishInboundRequest, FscpV2EstablishOutboundRequest, FscpV2HandshakeDto,
    FscpV2MaterialEnsureRequest, FscpV2MaterialStateDto, FscpV2PrepareD2dTargetRequest,
    FscpV2ReceiveDmRequest, FscpV2ReceivedDto, FscpV2RestoreKeyBackupRequest,
    FscpV2RotateKeyBackupPassphraseRequest, FscpV2SafetyIdentityDto, FscpV2SafetyNumberDto,
    FscpV2SafetyNumberRequest, FscpV2SendD2dRecoveryRequest, FscpV2SendDmRequest,
    FscpV2SendRetryDto, FscpV2SendRetryRequest, FscpV2SentDto, FscpV2SessionDto,
    FscpV2SignDeviceApprovalRequest, FscpV2SignDeviceProofRequest,
    FscpV2d2dAppliedDto as FscpV2D2dAppliedDto,
    FscpV2d2dEnvelopeBuiltDto as FscpV2D2dEnvelopeBuiltDto,
    FscpV2d2dTargetPreparedDto as FscpV2D2dTargetPreparedDto, SessionAuthResultDto,
    SessionAuthStatus, SessionCompleteProfileRequest, SessionPasswordResetCompleteRequest,
    SessionPasswordResetStartRequest, SessionPasswordResetVerifyRequest,
    SessionRegisterCancelRequest, SessionRegisterRequest, SessionRegisterVerifyRequest,
    SessionSignInRequest, SessionSignOutRequest, SessionStateDto, SessionTwoFactorCodeRequest,
    SessionTwoFactorPasswordRequest, StateSnapshotDto, StateSnapshotRequest,
};
use crate::generated::communities::{
    CommunityCardDto, CommunityProfileDto, RecommendedCommunitiesDto,
};
use crate::generated::epoch_check::{FscpEpochCheckRequest, FscpEpochCheckResponse};
use crate::generated::feed::{
    CreatePostRequest, CreatePostResponse, FeedPageDto, FeedPostDto, FollowedReposterDto,
    PostVideoDto,
};
use crate::generated::music::{
    MusicArtistDto, MusicGenreCatalogDto, MusicGenrePageDto, MusicPlaylistDetailDto,
    PagedMusicTracksDto,
};
use crate::generated::shell_contract::{
    BridgeExchangeRequest, BridgeTicket, BridgeTicketGrant, BridgeToken, ClientCacheSnapshot,
    FormToken, RenderContext, SseEnvelope, UpstreamContext,
};
use crate::{instance, kotlin, typescript};

/// Contract artifacts, relative to the repository root.
pub const CONTRACTS_DIR: &str = "artifacts/contracts";

/// Hand-authored bridge ABI envelope schema (source for the generated Rust DTO).
pub const BRIDGE_ABI_VERSION_SCHEMA: &str =
    "artifacts/contracts/bridge/bridge_abi_version.schema.json";
/// Valid `bridge_abi_version` envelope.
pub const BRIDGE_ABI_VERSION_GREEN_FIXTURE: &str =
    "artifacts/contracts/bridge/fixtures/bridge_abi_version.green.json";
/// Invalid `bridge_abi_version` envelope (version below minimum, blank `ui_build_id`).
pub const BRIDGE_ABI_VERSION_RED_FIXTURE: &str =
    "artifacts/contracts/bridge/fixtures/bridge_abi_version.red.json";
/// Hand-authored native UI <-> `flora-client-ffi` command/event schema (`$defs` only, P7-1a).
pub const BRIDGE_SCHEMA: &str = "artifacts/contracts/bridge/bridge.schema.json";
/// Valid `BridgeHandshake` payload (matches the published envelope fixtures).
pub const BRIDGE_HANDSHAKE_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/bridge_handshake.green.json";
/// `BridgeHandshake` with a blank `ui_build_id`; must be rejected.
pub const BRIDGE_HANDSHAKE_BLANK_BUILD_ID: &str =
    "artifacts/contracts/bridge/fixtures/bridge_handshake.red.blank_ui_build_id.json";
/// `BridgeHandshake` with version `0`; must be rejected.
pub const BRIDGE_HANDSHAKE_ZERO_VERSION: &str =
    "artifacts/contracts/bridge/fixtures/bridge_handshake.red.zero_version.json";
/// `BridgeHandshake` with an undeclared field; must be rejected.
pub const BRIDGE_HANDSHAKE_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/bridge_handshake.red.unknown_field.json";
/// Valid authenticated `SessionStateDto`.
pub const SESSION_STATE_AUTHENTICATED_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/session_state.authenticated.green.json";
/// `SessionStateDto` without `twoFactorEnabled`; must be rejected.
pub const SESSION_STATE_MISSING_TWO_FACTOR: &str =
    "artifacts/contracts/bridge/fixtures/session_state.red.missing_two_factor.json";
/// `SessionStateDto` with an undeclared status; must be rejected.
pub const SESSION_STATE_UNKNOWN_STATUS: &str =
    "artifacts/contracts/bridge/fixtures/session_state.red.unknown_status.json";
/// Valid `StateSnapshotDto` with a pending-challenge session.
pub const STATE_SNAPSHOT_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/state_snapshot.green.json";
/// `StateSnapshotDto` without `generation`; must be rejected.
pub const STATE_SNAPSHOT_MISSING_GENERATION: &str =
    "artifacts/contracts/bridge/fixtures/state_snapshot.red.missing_generation.json";
/// Valid `StateSnapshotRequest`.
pub const STATE_SNAPSHOT_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/state_snapshot_request.green.json";
/// `StateSnapshotRequest` with no kinds; must be rejected.
pub const STATE_SNAPSHOT_REQUEST_EMPTY: &str =
    "artifacts/contracts/bridge/fixtures/state_snapshot_request.red.empty_kinds.json";
/// `StateSnapshotRequest` with an undeclared kind; must be rejected.
pub const STATE_SNAPSHOT_REQUEST_UNKNOWN_KIND: &str =
    "artifacts/contracts/bridge/fixtures/state_snapshot_request.red.unknown_kind.json";
/// Valid `CommandResultDto`.
pub const COMMAND_RESULT_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/command_result.green.json";
/// `CommandResultDto` with an undeclared status; must be rejected.
pub const COMMAND_RESULT_UNKNOWN_STATUS: &str =
    "artifacts/contracts/bridge/fixtures/command_result.red.unknown_status.json";
/// `CommandResultDto` with a negative `requestId`; must be rejected.
pub const COMMAND_RESULT_NEGATIVE_REQUEST_ID: &str =
    "artifacts/contracts/bridge/fixtures/command_result.red.negative_request_id.json";
/// Valid `DropCountersDto`.
pub const DROP_COUNTERS_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/drop_counters.green.json";
/// `DropCountersDto` with a negative counter; must be rejected.
pub const DROP_COUNTERS_NEGATIVE: &str =
    "artifacts/contracts/bridge/fixtures/drop_counters.red.negative.json";
/// Valid `BridgeTransportRequestDto` (peer-key read).
pub const BRIDGE_TRANSPORT_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/bridge_transport_request.green.json";
/// `BridgeTransportRequestDto` with an undeclared operation; must be rejected.
pub const BRIDGE_TRANSPORT_REQUEST_UNKNOWN_OPERATION: &str =
    "artifacts/contracts/bridge/fixtures/bridge_transport_request.red.unknown_operation.json";
/// Valid `BridgeTransportRequestDto` carrying the `postEpochs` operation.
pub const BRIDGE_TRANSPORT_REQUEST_POST_EPOCHS_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/bridge_transport_request.post_epochs.green.json";
/// `BridgeTransportRequestDto` with a negative `transportId`; must be rejected.
pub const BRIDGE_TRANSPORT_REQUEST_NEGATIVE_ID: &str =
    "artifacts/contracts/bridge/fixtures/bridge_transport_request.red.negative_id.json";
/// Valid `BridgeTransportRequestDto` carrying the per-request device proof fields.
pub const BRIDGE_TRANSPORT_REQUEST_DEVICE_PROOF_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/bridge_transport_request.device_proof.green.json";
/// `BridgeTransportRequestDto` with an undeclared field; must be rejected.
pub const BRIDGE_TRANSPORT_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/bridge_transport_request.red.unknown_field.json";
/// `BridgeTransportRequestDto` with a non-string proof field; must be rejected.
pub const BRIDGE_TRANSPORT_REQUEST_BAD_PROOF_TYPE: &str =
    "artifacts/contracts/bridge/fixtures/bridge_transport_request.red.bad_proof_type.json";
/// Valid `BridgeTransportResponseDto`.
pub const BRIDGE_TRANSPORT_RESPONSE_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/bridge_transport_response.green.json";
/// `BridgeTransportResponseDto` with an undeclared outcome; must be rejected.
pub const BRIDGE_TRANSPORT_RESPONSE_UNKNOWN_OUTCOME: &str =
    "artifacts/contracts/bridge/fixtures/bridge_transport_response.red.unknown_outcome.json";
/// `BridgeTransportResponseDto` with an out-of-range HTTP status; must be rejected.
pub const BRIDGE_TRANSPORT_RESPONSE_STATUS_OUT_OF_RANGE: &str =
    "artifacts/contracts/bridge/fixtures/bridge_transport_response.red.status_out_of_range.json";
/// Valid `FscpResolveRequest`.
pub const FSCP_RESOLVE_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_resolve_request.green.json";
/// `FscpResolveRequest` with a blank owner; must be rejected.
pub const FSCP_RESOLVE_REQUEST_EMPTY_OWNER: &str =
    "artifacts/contracts/bridge/fixtures/fscp_resolve_request.red.empty_owner.json";
/// `FscpResolveRequest` with an undeclared field; must be rejected.
pub const FSCP_RESOLVE_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_resolve_request.red.unknown_field.json";
/// Valid `FscpSyncOnLoginRequest`.
pub const FSCP_SYNC_ON_LOGIN_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_sync_on_login_request.green.json";
/// `FscpSyncOnLoginRequest` without `authoritativeOverwrite`; must be rejected.
pub const FSCP_SYNC_ON_LOGIN_REQUEST_MISSING_FLAG: &str =
    "artifacts/contracts/bridge/fixtures/fscp_sync_on_login_request.red.missing_flag.json";
/// Valid `FscpCheckEpochRequest`.
pub const FSCP_CHECK_EPOCH_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_check_epoch_request.green.json";
/// `FscpCheckEpochRequest` with a negative epoch; must be rejected.
pub const FSCP_CHECK_EPOCH_REQUEST_NEGATIVE_EPOCH: &str =
    "artifacts/contracts/bridge/fixtures/fscp_check_epoch_request.red.negative_epoch.json";
/// Valid `FscpBootstrapResultDto`.
pub const FSCP_BOOTSTRAP_RESULT_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_bootstrap_result.green.json";
/// `FscpBootstrapResultDto` with an undeclared status; must be rejected.
pub const FSCP_BOOTSTRAP_RESULT_UNKNOWN_STATUS: &str =
    "artifacts/contracts/bridge/fixtures/fscp_bootstrap_result.red.unknown_status.json";
/// Valid `FscpBootstrapEventDto` (login sync outcome).
pub const FSCP_BOOTSTRAP_EVENT_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_bootstrap_event.green.json";
/// `FscpBootstrapEventDto` without `bootstrap`; must be rejected.
pub const FSCP_BOOTSTRAP_EVENT_MISSING_BOOTSTRAP: &str =
    "artifacts/contracts/bridge/fixtures/fscp_bootstrap_event.red.missing_bootstrap.json";
/// Valid `FscpEpochEventDto`.
pub const FSCP_EPOCH_EVENT_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_epoch_event.green.json";
/// `FscpEpochEventDto` with an undeclared status; must be rejected.
pub const FSCP_EPOCH_EVENT_UNKNOWN_STATUS: &str =
    "artifacts/contracts/bridge/fixtures/fscp_epoch_event.red.unknown_status.json";
/// Valid `FscpMaterialRequest`.
pub const FSCP_MATERIAL_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_material_request.green.json";
/// `FscpMaterialRequest` with a blank owner; must be rejected.
pub const FSCP_MATERIAL_REQUEST_EMPTY_OWNER: &str =
    "artifacts/contracts/bridge/fixtures/fscp_material_request.red.empty_owner.json";
/// Valid `FscpMaterialEventDto`.
pub const FSCP_MATERIAL_EVENT_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_material_event.green.json";
/// `FscpMaterialEventDto` with a negative request id; must be rejected.
pub const FSCP_MATERIAL_EVENT_NEGATIVE_REQUEST_ID: &str =
    "artifacts/contracts/bridge/fixtures/fscp_material_event.red.negative_request_id.json";
/// Valid `SessionSignOutRequest`.
pub const SESSION_SIGN_OUT_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/session_sign_out_request.green.json";
/// `SessionSignOutRequest` without `wipeLocalMaterial`; must be rejected.
pub const SESSION_SIGN_OUT_REQUEST_MISSING_WIPE_FLAG: &str =
    "artifacts/contracts/bridge/fixtures/session_sign_out_request.red.missing_wipe_flag.json";
/// Valid `BridgeApiRequestDto` (GET with a relative path and null body).
pub const BRIDGE_API_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_request.green.json";
/// `BridgeApiRequestDto` with an undeclared method; must be rejected.
pub const BRIDGE_API_REQUEST_UNKNOWN_METHOD: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_request.red.unknown_method.json";
/// `BridgeApiRequestDto` with an absolute origin in `pathAndQuery`; must be rejected.
pub const BRIDGE_API_REQUEST_ORIGIN_PATH: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_request.red.origin_path.json";
/// `BridgeApiRequestDto` with an undeclared origin field; must be rejected.
pub const BRIDGE_API_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_request.red.unknown_field.json";
/// Valid `BridgeApiResponseDto` (allowlisted headers and JSON body).
pub const BRIDGE_API_RESPONSE_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_response.green.json";
/// `BridgeApiResponseDto` with a status outside 100..=599; must be rejected.
pub const BRIDGE_API_RESPONSE_STATUS_OUT_OF_RANGE: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_response.red.status_out_of_range.json";
/// `BridgeApiResponseDto` carrying a credential-bearing header; must be rejected.
pub const BRIDGE_API_RESPONSE_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_response.red.unknown_field.json";
/// Valid `BridgeApiResponseHeadersDto`.
pub const BRIDGE_API_RESPONSE_HEADERS_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_response_headers.green.json";
/// `BridgeApiResponseHeadersDto` carrying a `Set-Cookie`-shaped header; must be rejected.
pub const BRIDGE_API_RESPONSE_HEADERS_CREDENTIAL_HEADER: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_response_headers.red.credential_header.json";
/// Valid `BridgeApiTransferMetadataDto`.
pub const BRIDGE_API_TRANSFER_METADATA_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_transfer_metadata.green.json";
/// `BridgeApiTransferMetadataDto` with a negative content length; must be rejected.
pub const BRIDGE_API_TRANSFER_METADATA_NEGATIVE_CONTENT_LENGTH: &str = "artifacts/contracts/bridge/fixtures/bridge_api_transfer_metadata.red.negative_content_length.json";
/// Valid `BridgeApiUploadRequestDto` (sandbox handle and non-secret metadata).
pub const BRIDGE_API_UPLOAD_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_upload_request.green.json";
/// `BridgeApiUploadRequestDto` without its sandbox file handle; must be rejected.
pub const BRIDGE_API_UPLOAD_REQUEST_MISSING_HANDLE: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_upload_request.red.missing_handle.json";
/// `BridgeApiUploadRequestDto` carrying a file body over the bridge; must be rejected.
pub const BRIDGE_API_UPLOAD_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_upload_request.red.unknown_field.json";
/// Valid `BridgeApiDownloadRequestDto` (sandbox handle and non-secret metadata).
pub const BRIDGE_API_DOWNLOAD_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_download_request.green.json";
/// `BridgeApiDownloadRequestDto` with a protocol-relative origin path; must be rejected.
pub const BRIDGE_API_DOWNLOAD_REQUEST_ORIGIN_PATH: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_download_request.red.origin_path.json";
/// `BridgeApiDownloadRequestDto` without metadata; must be rejected.
pub const BRIDGE_API_DOWNLOAD_REQUEST_MISSING_METADATA: &str =
    "artifacts/contracts/bridge/fixtures/bridge_api_download_request.red.missing_metadata.json";
/// Valid `SessionSignInRequest` (identifier and user-entered password).
pub const SESSION_SIGN_IN_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/session_sign_in_request.green.json";
/// `SessionSignInRequest` missing its password; must be rejected.
pub const SESSION_SIGN_IN_REQUEST_MISSING_PASSWORD: &str =
    "artifacts/contracts/bridge/fixtures/session_sign_in_request.red.missing_password.json";
/// `SessionSignInRequest` carrying an undeclared token field; must be rejected.
pub const SESSION_SIGN_IN_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/session_sign_in_request.red.unknown_field.json";
/// Valid `SessionTwoFactorPasswordRequest`.
pub const SESSION_TWO_FACTOR_PASSWORD_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/session_two_factor_password_request.green.json";
/// `SessionTwoFactorPasswordRequest` with a blank password; must be rejected.
pub const SESSION_TWO_FACTOR_PASSWORD_REQUEST_BLANK_PASSWORD: &str = "artifacts/contracts/bridge/fixtures/session_two_factor_password_request.red.blank_password.json";
/// Valid `SessionTwoFactorCodeRequest`.
pub const SESSION_TWO_FACTOR_CODE_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/session_two_factor_code_request.green.json";
/// `SessionTwoFactorCodeRequest` with a blank code; must be rejected.
pub const SESSION_TWO_FACTOR_CODE_REQUEST_BLANK_CODE: &str =
    "artifacts/contracts/bridge/fixtures/session_two_factor_code_request.red.blank_code.json";
/// Valid `SessionRegisterRequest`.
pub const SESSION_REGISTER_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/session_register_request.green.json";
/// `SessionRegisterRequest` missing its email; must be rejected.
pub const SESSION_REGISTER_REQUEST_MISSING_EMAIL: &str =
    "artifacts/contracts/bridge/fixtures/session_register_request.red.missing_email.json";
/// Valid `SessionRegisterVerifyRequest`.
pub const SESSION_REGISTER_VERIFY_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/session_register_verify_request.green.json";
/// `SessionRegisterVerifyRequest` missing its code; must be rejected.
pub const SESSION_REGISTER_VERIFY_REQUEST_MISSING_CODE: &str =
    "artifacts/contracts/bridge/fixtures/session_register_verify_request.red.missing_code.json";
/// Valid `SessionRegisterCancelRequest`.
pub const SESSION_REGISTER_CANCEL_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/session_register_cancel_request.green.json";
/// `SessionRegisterCancelRequest` with a blank email; must be rejected.
pub const SESSION_REGISTER_CANCEL_REQUEST_BLANK_EMAIL: &str =
    "artifacts/contracts/bridge/fixtures/session_register_cancel_request.red.blank_email.json";
/// Valid `SessionPasswordResetStartRequest`.
pub const SESSION_PASSWORD_RESET_START_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/session_password_reset_start_request.green.json";
/// `SessionPasswordResetStartRequest` with a blank email; must be rejected.
pub const SESSION_PASSWORD_RESET_START_REQUEST_BLANK_EMAIL: &str =
    "artifacts/contracts/bridge/fixtures/session_password_reset_start_request.red.blank_email.json";
/// Valid `SessionPasswordResetVerifyRequest`.
pub const SESSION_PASSWORD_RESET_VERIFY_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/session_password_reset_verify_request.green.json";
/// `SessionPasswordResetVerifyRequest` missing its code; must be rejected.
pub const SESSION_PASSWORD_RESET_VERIFY_REQUEST_MISSING_CODE: &str = "artifacts/contracts/bridge/fixtures/session_password_reset_verify_request.red.missing_code.json";
/// Valid `SessionPasswordResetCompleteRequest`.
pub const SESSION_PASSWORD_RESET_COMPLETE_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/session_password_reset_complete_request.green.json";
/// `SessionPasswordResetCompleteRequest` with a blank new password; must be rejected.
pub const SESSION_PASSWORD_RESET_COMPLETE_REQUEST_BLANK_PASSWORD: &str = "artifacts/contracts/bridge/fixtures/session_password_reset_complete_request.red.blank_password.json";
/// Valid `SessionCompleteProfileRequest`.
pub const SESSION_COMPLETE_PROFILE_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/session_complete_profile_request.green.json";
/// `SessionCompleteProfileRequest` missing its username; must be rejected.
pub const SESSION_COMPLETE_PROFILE_REQUEST_MISSING_USERNAME: &str = "artifacts/contracts/bridge/fixtures/session_complete_profile_request.red.missing_username.json";
/// Valid authenticated `SessionAuthResultDto` (no error code).
pub const SESSION_AUTH_RESULT_AUTHENTICATED_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/session_auth_result.authenticated.green.json";
/// Valid rejected `SessionAuthResultDto` (closed error code).
pub const SESSION_AUTH_RESULT_REJECTED_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/session_auth_result.rejected.green.json";
/// `SessionAuthResultDto` with an undeclared status; must be rejected.
pub const SESSION_AUTH_RESULT_UNKNOWN_STATUS: &str =
    "artifacts/contracts/bridge/fixtures/session_auth_result.red.unknown_status.json";
/// `SessionAuthResultDto` with an undeclared error code; must be rejected.
pub const SESSION_AUTH_RESULT_UNKNOWN_ERROR_CODE: &str =
    "artifacts/contracts/bridge/fixtures/session_auth_result.red.unknown_error_code.json";
/// `SessionAuthResultDto` rejected without an error code; violates the closed invariant.
pub const SESSION_AUTH_RESULT_REJECTED_WITHOUT_CODE: &str =
    "artifacts/contracts/bridge/fixtures/session_auth_result.red.rejected_without_code.json";
/// `SessionAuthResultDto` accepted with an error code; violates the closed invariant.
pub const SESSION_AUTH_RESULT_AUTHENTICATED_WITH_CODE: &str =
    "artifacts/contracts/bridge/fixtures/session_auth_result.red.authenticated_with_code.json";
/// `SessionAuthResultDto` carrying an undeclared token field; must be rejected.
pub const SESSION_AUTH_RESULT_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/session_auth_result.red.unknown_field.json";
/// `SessionAuthResultDto` with a negative request id; must be rejected.
pub const SESSION_AUTH_RESULT_NEGATIVE_REQUEST_ID: &str =
    "artifacts/contracts/bridge/fixtures/session_auth_result.red.negative_request_id.json";
/// Valid `FscpV2MaterialEnsureRequest`.
pub const FSCP_V2_MATERIAL_ENSURE_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_material_ensure_request.green.json";
/// `FscpV2MaterialEnsureRequest` with an undeclared (key-shaped) field; must be rejected.
pub const FSCP_V2_MATERIAL_ENSURE_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_material_ensure_request.red.unknown_field.json";
/// Valid `FscpV2MaterialStateDto`.
pub const FSCP_V2_MATERIAL_STATE_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_material_state.green.json";
/// `FscpV2MaterialStateDto` with a negative request id; must be rejected.
pub const FSCP_V2_MATERIAL_STATE_NEGATIVE_REQUEST_ID: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_material_state.red.negative_request_id.json";
/// Valid `FscpV2HandshakeDto`.
pub const FSCP_V2_HANDSHAKE_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_handshake.green.json";
/// `FscpV2HandshakeDto` without the ML-KEM ciphertext; must be rejected.
pub const FSCP_V2_HANDSHAKE_MISSING_CIPHERTEXT: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_handshake.red.missing_ciphertext.json";
/// Valid `FscpV2EstablishOutboundRequest`.
pub const FSCP_V2_ESTABLISH_OUTBOUND_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_establish_outbound_request.green.json";
/// `FscpV2EstablishOutboundRequest` without its owner; must be rejected.
pub const FSCP_V2_ESTABLISH_OUTBOUND_REQUEST_MISSING_OWNER: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_establish_outbound_request.red.missing_owner.json";
/// Valid `FscpV2EstablishInboundRequest`.
pub const FSCP_V2_ESTABLISH_INBOUND_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_establish_inbound_request.green.json";
/// `FscpV2EstablishInboundRequest` without its handshake; must be rejected.
pub const FSCP_V2_ESTABLISH_INBOUND_REQUEST_MISSING_HANDSHAKE: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_establish_inbound_request.red.missing_handshake.json";
/// Valid `FscpV2SessionDto` (outbound, with the handshake block).
pub const FSCP_V2_SESSION_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_session.green.json";
/// `FscpV2SessionDto` with an undeclared (ratchet-shaped) field; must be rejected.
pub const FSCP_V2_SESSION_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_session.red.unknown_field.json";
/// Valid `FscpV2SendDmRequest`.
pub const FSCP_V2_SEND_DM_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_send_dm_request.green.json";
/// `FscpV2SendDmRequest` whose plaintext is not a JSON object; must be rejected.
pub const FSCP_V2_SEND_DM_REQUEST_PLAINTEXT_NOT_OBJECT: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_send_dm_request.red.plaintext_not_object.json";
/// Valid `FscpV2SentDto`.
pub const FSCP_V2_SENT_GREEN: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_sent.green.json";
/// `FscpV2SentDto` with a negative request id; must be rejected.
pub const FSCP_V2_SENT_NEGATIVE_REQUEST_ID: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_sent.red.negative_request_id.json";
/// Valid `FscpV2ReceiveDmRequest`.
pub const FSCP_V2_RECEIVE_DM_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_receive_dm_request.green.json";
/// `FscpV2ReceiveDmRequest` with an undeclared sender device status; must be rejected.
pub const FSCP_V2_RECEIVE_DM_REQUEST_UNKNOWN_STATUS: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_receive_dm_request.red.unknown_sender_status.json";
/// Valid `FscpV2ReceivedDto` (stored replay with the plaintext).
pub const FSCP_V2_RECEIVED_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_received.green.json";
/// `FscpV2ReceivedDto` with an undeclared outcome; must be rejected.
pub const FSCP_V2_RECEIVED_UNKNOWN_OUTCOME: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_received.red.unknown_outcome.json";
/// Valid `FscpV2DeviceBundlesRequest`.
pub const FSCP_V2_DEVICE_BUNDLES_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_device_bundles_request.green.json";
/// `FscpV2DeviceBundlesRequest` with an undeclared field; must be rejected.
pub const FSCP_V2_DEVICE_BUNDLES_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_device_bundles_request.red.unknown_field.json";
/// Valid `FscpV2DeviceBundlesDto` (both public bundles present).
pub const FSCP_V2_DEVICE_BUNDLES_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_device_bundles.green.json";
/// `FscpV2DeviceBundlesDto` without `activeBundle`; must be rejected.
pub const FSCP_V2_DEVICE_BUNDLES_MISSING_ACTIVE_BUNDLE: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_device_bundles.red.missing_active_bundle.json";
/// `FscpV2DeviceBundlesDto` with a null `activeBundle`; must be rejected.
pub const FSCP_V2_DEVICE_BUNDLES_NULL_ACTIVE_BUNDLE: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_device_bundles.red.null_active_bundle.json";
/// Valid `FscpV2SafetyIdentityDto` (both account-identity public keys).
pub const FSCP_V2_SAFETY_IDENTITY_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_safety_identity.green.json";
/// `FscpV2SafetyIdentityDto` without `keyEpochId`; must be rejected.
pub const FSCP_V2_SAFETY_IDENTITY_MISSING_EPOCH: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_safety_identity.red.missing_epoch.json";
/// Valid `FscpV2SafetyNumberRequest` (two identity objects).
pub const FSCP_V2_SAFETY_NUMBER_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_safety_number_request.green.json";
/// `FscpV2SafetyNumberRequest` with an undeclared field; must be rejected.
pub const FSCP_V2_SAFETY_NUMBER_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_safety_number_request.red.unknown_field.json";
/// Valid `FscpV2SafetyNumberDto` (128 lowercase hex characters).
pub const FSCP_V2_SAFETY_NUMBER_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_safety_number.green.json";
/// `FscpV2SafetyNumberDto` with a 127-character hex string; must be rejected.
pub const FSCP_V2_SAFETY_NUMBER_BAD_HEX: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_safety_number.red.bad_hex.json";
/// Valid `FscpV2SendRetryRequest` (transport failure, fresh regenerated uuid).
pub const FSCP_V2_SEND_RETRY_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_send_retry_request.green.json";
/// `FscpV2SendRetryRequest` with an undeclared outcome; must be rejected.
pub const FSCP_V2_SEND_RETRY_REQUEST_UNKNOWN_OUTCOME: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_send_retry_request.red.unknown_outcome.json";
/// Valid `FscpV2SendRetryDto` (exact-wire retry with explicit nulls).
pub const FSCP_V2_SEND_RETRY_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_send_retry.green.json";
/// `FscpV2SendRetryDto` with an undeclared action; must be rejected.
pub const FSCP_V2_SEND_RETRY_UNKNOWN_ACTION: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_send_retry.red.unknown_action.json";
/// Valid `FscpV2SignDeviceApprovalRequest` (active approver, both new-device public halves).
pub const FSCP_V2_SIGN_DEVICE_APPROVAL_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_sign_device_approval_request.green.json";
/// `FscpV2SignDeviceApprovalRequest` with an undeclared approver status; must be rejected.
pub const FSCP_V2_SIGN_DEVICE_APPROVAL_REQUEST_UNKNOWN_STATUS: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_sign_device_approval_request.red.unknown_status.json";
/// `FscpV2SignDeviceApprovalRequest` without `newDeviceKeyId`; must be rejected.
pub const FSCP_V2_SIGN_DEVICE_APPROVAL_REQUEST_MISSING_NEW_DEVICE_KEY: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_sign_device_approval_request.red.missing_new_device_key.json";
/// Valid `FscpV2DeviceApprovalDto` (both approval signature halves).
pub const FSCP_V2_DEVICE_APPROVAL_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_device_approval.green.json";
/// `FscpV2DeviceApprovalDto` with an undeclared (private-key-shaped) field; must be rejected.
pub const FSCP_V2_DEVICE_APPROVAL_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_device_approval.red.unknown_field.json";
/// `FscpV2DeviceApprovalDto` with a negative request id; must be rejected.
pub const FSCP_V2_DEVICE_APPROVAL_NEGATIVE_REQUEST_ID: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_device_approval.red.negative_request_id.json";
/// Valid `FscpV2SignDeviceProofRequest` (owner, uppercase method and exact pathAndQuery).
pub const FSCP_V2_SIGN_DEVICE_PROOF_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_sign_device_proof_request.green.json";
/// `FscpV2SignDeviceProofRequest` with an undeclared field; must be rejected.
pub const FSCP_V2_SIGN_DEVICE_PROOF_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_sign_device_proof_request.red.unknown_field.json";
/// `FscpV2SignDeviceProofRequest` without `pathAndQuery`; must be rejected.
pub const FSCP_V2_SIGN_DEVICE_PROOF_REQUEST_MISSING_PATH: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_sign_device_proof_request.red.missing_path.json";
/// Valid `FscpV2DeviceProofDto` (both proof signature halves and the signed nonce).
pub const FSCP_V2_DEVICE_PROOF_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_device_proof.green.json";
/// `FscpV2DeviceProofDto` with an undeclared (private-key-shaped) field; must be rejected.
pub const FSCP_V2_DEVICE_PROOF_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_device_proof.red.unknown_field.json";
/// `FscpV2DeviceProofDto` with a negative request id; must be rejected.
pub const FSCP_V2_DEVICE_PROOF_NEGATIVE_REQUEST_ID: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_device_proof.red.negative_request_id.json";
/// Valid `FscpV2ApplyD2dEnvelopeRequest` (owner, ids, expiry, envelope and public source bundle).
pub const FSCP_V2_APPLY_D2D_ENVELOPE_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_apply_d2d_envelope_request.green.json";
/// `FscpV2ApplyD2dEnvelopeRequest` with an undeclared (private-key-shaped) field; must be rejected.
pub const FSCP_V2_APPLY_D2D_ENVELOPE_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_apply_d2d_envelope_request.red.unknown_field.json";
/// `FscpV2ApplyD2dEnvelopeRequest` whose `envelope` is not a JSON object; must be rejected.
pub const FSCP_V2_APPLY_D2D_ENVELOPE_REQUEST_NON_OBJECT_ENVELOPE: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_apply_d2d_envelope_request.red.non_object_envelope.json";
/// `FscpV2ApplyD2dEnvelopeRequest` with a negative expiry; must be rejected.
pub const FSCP_V2_APPLY_D2D_ENVELOPE_REQUEST_NEGATIVE_EXPIRY: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_apply_d2d_envelope_request.red.negative_expiry.json";
/// Valid `FscpV2D2dAppliedDto` (redacted recovery id and applied epoch count).
pub const FSCP_V2_D2D_APPLIED_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_applied.green.json";
/// `FscpV2D2dAppliedDto` with an undeclared (ratchet-shaped) field; must be rejected.
pub const FSCP_V2_D2D_APPLIED_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_applied.red.unknown_field.json";
/// `FscpV2D2dAppliedDto` with a negative request id; must be rejected.
pub const FSCP_V2_D2D_APPLIED_NEGATIVE_REQUEST_ID: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_applied.red.negative_request_id.json";
/// `FscpV2D2dAppliedDto` with a negative epoch count; must be rejected.
pub const FSCP_V2_D2D_APPLIED_NEGATIVE_EPOCHS: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_applied.red.negative_epochs.json";
/// Valid `FscpV2BootstrapEpochRequest` (mobile-first first v2 primary epoch).
pub const FSCP_V2_BOOTSTRAP_EPOCH_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_epoch_request.green.json";
/// `FscpV2BootstrapEpochRequest` with a secret-shaped undeclared field; must be rejected.
pub const FSCP_V2_BOOTSTRAP_EPOCH_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_epoch_request.red.unknown_field.json";
/// `FscpV2BootstrapEpochRequest` missing a required field; must be rejected.
pub const FSCP_V2_BOOTSTRAP_EPOCH_REQUEST_MISSING_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_epoch_request.red.missing_field.json";
/// `FscpV2BootstrapEpochRequest` with more than 48 one-time pre-key ids; must be rejected.
pub const FSCP_V2_BOOTSTRAP_EPOCH_REQUEST_TOO_MANY_PREKEYS: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_epoch_request.red.too_many_one_time_prekeys.json";
/// `FscpV2BootstrapEpochRequest` with a repeated one-time pre-key id; must be rejected.
pub const FSCP_V2_BOOTSTRAP_EPOCH_REQUEST_DUPLICATE_PREKEY: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_epoch_request.red.duplicate_one_time_prekey.json";
/// Valid bootstrapped `FscpV2BootstrapOutcomeDto`.
pub const FSCP_V2_BOOTSTRAP_OUTCOME_BOOTSTRAPPED_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_outcome.bootstrapped.green.json";
/// Valid rejected `FscpV2BootstrapOutcomeDto`.
pub const FSCP_V2_BOOTSTRAP_OUTCOME_REJECTED_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_outcome.rejected.green.json";
/// `FscpV2BootstrapOutcomeDto` with an undeclared status; must be rejected.
pub const FSCP_V2_BOOTSTRAP_OUTCOME_UNKNOWN_STATUS: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_outcome.red.unknown_status.json";
/// `FscpV2BootstrapOutcomeDto` with an undeclared refusal code; must be rejected.
pub const FSCP_V2_BOOTSTRAP_OUTCOME_UNKNOWN_CODE: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_outcome.red.unknown_code.json";
/// `FscpV2BootstrapOutcomeDto` with an undeclared (secret-shaped) field; must be rejected.
pub const FSCP_V2_BOOTSTRAP_OUTCOME_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_outcome.red.unknown_field.json";
/// `FscpV2BootstrapOutcomeDto` with a negative request id; must be rejected.
pub const FSCP_V2_BOOTSTRAP_OUTCOME_NEGATIVE_REQUEST_ID: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_outcome.red.negative_request_id.json";
/// `FscpV2BootstrapOutcomeDto` missing `newKeyEpochId`; must be rejected.
pub const FSCP_V2_BOOTSTRAP_OUTCOME_MISSING_EPOCH: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_outcome.red.missing_new_key_epoch_id.json";
/// Bootstrapped outcome carrying a refusal code; violates the closed invariant.
pub const FSCP_V2_BOOTSTRAP_OUTCOME_BOOTSTRAPPED_WITH_CODE: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_outcome.red.bootstrapped_with_code.json";
/// Rejected outcome carrying an epoch id; violates the closed invariant.
pub const FSCP_V2_BOOTSTRAP_OUTCOME_REJECTED_WITH_EPOCH: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_outcome.red.rejected_with_epoch.json";
/// Valid `FscpV2PrepareD2dTargetRequest` (pending target with its approve record and approver).
pub const FSCP_V2_PREPARE_D2D_TARGET_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_prepare_d2d_target_request.green.json";
/// `FscpV2PrepareD2dTargetRequest` with an undeclared field; must be rejected.
pub const FSCP_V2_PREPARE_D2D_TARGET_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_prepare_d2d_target_request.red.unknown_field.json";
/// `FscpV2PrepareD2dTargetRequest` missing a required field; must be rejected.
pub const FSCP_V2_PREPARE_D2D_TARGET_REQUEST_MISSING_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_prepare_d2d_target_request.red.missing_field.json";
/// `FscpV2PrepareD2dTargetRequest` whose `targetBundle` is not an object; must be rejected.
pub const FSCP_V2_PREPARE_D2D_TARGET_REQUEST_NON_OBJECT_TARGET_BUNDLE: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_prepare_d2d_target_request.red.non_object_target_bundle.json";
/// `FscpV2PrepareD2dTargetRequest` whose `approveRecord` is not an object or null; must be rejected.
pub const FSCP_V2_PREPARE_D2D_TARGET_REQUEST_NON_OBJECT_APPROVE_RECORD: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_prepare_d2d_target_request.red.non_object_approve_record.json";
/// `FscpV2PrepareD2dTargetRequest` whose `approverBundle` is not an object or null; must be rejected.
pub const FSCP_V2_PREPARE_D2D_TARGET_REQUEST_NON_OBJECT_APPROVER_BUNDLE: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_prepare_d2d_target_request.red.non_object_approver_bundle.json";
/// `FscpV2PrepareD2dTargetRequest` with an undeclared target status; must be rejected.
pub const FSCP_V2_PREPARE_D2D_TARGET_REQUEST_UNKNOWN_STATUS: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_prepare_d2d_target_request.red.unknown_status.json";
/// `FscpV2PrepareD2dTargetRequest` carrying an approver bundle without a status.
pub const FSCP_V2_PREPARE_D2D_TARGET_REQUEST_APPROVER_BUNDLE_WITHOUT_STATUS: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_prepare_d2d_target_request.red.approver_bundle_without_status.json";
/// `FscpV2PrepareD2dTargetRequest` carrying an approver status without a bundle.
pub const FSCP_V2_PREPARE_D2D_TARGET_REQUEST_APPROVER_STATUS_WITHOUT_BUNDLE: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_prepare_d2d_target_request.red.approver_status_without_bundle.json";
/// Valid `FscpV2D2dTargetPreparedDto` (verified target ids and fingerprint).
pub const FSCP_V2_D2D_TARGET_PREPARED_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_target_prepared.green.json";
/// `FscpV2D2dTargetPreparedDto` with an undeclared field; must be rejected.
pub const FSCP_V2_D2D_TARGET_PREPARED_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_target_prepared.red.unknown_field.json";
/// `FscpV2D2dTargetPreparedDto` with a negative request id; must be rejected.
pub const FSCP_V2_D2D_TARGET_PREPARED_NEGATIVE_REQUEST_ID: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_target_prepared.red.negative_request_id.json";
/// `FscpV2D2dTargetPreparedDto` with a blank device uuid; must be rejected.
pub const FSCP_V2_D2D_TARGET_PREPARED_BLANK_DEVICE_UUID: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_target_prepared.red.blank_device_uuid.json";
/// `FscpV2D2dTargetPreparedDto` with a blank device key id; must be rejected.
pub const FSCP_V2_D2D_TARGET_PREPARED_BLANK_DEVICE_KEY_ID: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_target_prepared.red.blank_device_key_id.json";
/// `FscpV2D2dTargetPreparedDto` with an uppercase fingerprint; must be rejected.
pub const FSCP_V2_D2D_TARGET_PREPARED_BAD_FINGERPRINT_HEX: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_target_prepared.red.bad_fingerprint_hex.json";
/// `FscpV2D2dTargetPreparedDto` with a short fingerprint; must be rejected.
pub const FSCP_V2_D2D_TARGET_PREPARED_SHORT_FINGERPRINT_HEX: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_target_prepared.red.short_fingerprint_hex.json";
/// Valid `FscpV2SendD2dRecoveryRequest` (all public target fields and confirmation).
pub const FSCP_V2_SEND_D2D_RECOVERY_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_send_d2d_recovery_request.green.json";
/// `FscpV2SendD2dRecoveryRequest` carrying an approval token; must be rejected.
pub const FSCP_V2_SEND_D2D_RECOVERY_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_send_d2d_recovery_request.red.unknown_field.json";
/// `FscpV2SendD2dRecoveryRequest` missing a required field; must be rejected.
pub const FSCP_V2_SEND_D2D_RECOVERY_REQUEST_MISSING_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_send_d2d_recovery_request.red.missing_field.json";
/// `FscpV2SendD2dRecoveryRequest` whose `targetBundle` is not an object; must be rejected.
pub const FSCP_V2_SEND_D2D_RECOVERY_REQUEST_NON_OBJECT_TARGET_BUNDLE: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_send_d2d_recovery_request.red.non_object_target_bundle.json";
/// `FscpV2SendD2dRecoveryRequest` with an undeclared target status; must be rejected.
pub const FSCP_V2_SEND_D2D_RECOVERY_REQUEST_UNKNOWN_STATUS: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_send_d2d_recovery_request.red.unknown_status.json";
/// `FscpV2SendD2dRecoveryRequest` carrying an approver bundle without a status.
pub const FSCP_V2_SEND_D2D_RECOVERY_REQUEST_APPROVER_BUNDLE_WITHOUT_STATUS: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_send_d2d_recovery_request.red.approver_bundle_without_status.json";
/// `FscpV2SendD2dRecoveryRequest` carrying an approver status without a bundle.
pub const FSCP_V2_SEND_D2D_RECOVERY_REQUEST_APPROVER_STATUS_WITHOUT_BUNDLE: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_send_d2d_recovery_request.red.approver_status_without_bundle.json";
/// Valid `FscpV2D2dEnvelopeBuiltDto` (recovery id and public envelope).
pub const FSCP_V2_D2D_ENVELOPE_BUILT_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_envelope_built.green.json";
/// `FscpV2D2dEnvelopeBuiltDto` with an undeclared field; must be rejected.
pub const FSCP_V2_D2D_ENVELOPE_BUILT_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_envelope_built.red.unknown_field.json";
/// `FscpV2D2dEnvelopeBuiltDto` with a negative request id; must be rejected.
pub const FSCP_V2_D2D_ENVELOPE_BUILT_NEGATIVE_REQUEST_ID: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_envelope_built.red.negative_request_id.json";
/// `FscpV2D2dEnvelopeBuiltDto` whose `envelope` is not an object; must be rejected.
pub const FSCP_V2_D2D_ENVELOPE_BUILT_NON_OBJECT_ENVELOPE: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_envelope_built.red.non_object_envelope.json";
/// `FscpV2D2dEnvelopeBuiltDto` with a blank recovery request id; must be rejected.
pub const FSCP_V2_D2D_ENVELOPE_BUILT_BLANK_RECOVERY_REQUEST_ID: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_d2d_envelope_built.red.blank_recovery_request_id.json";
/// Valid `FscpV2BootstrapEpochWithPasswordRequest` (not-initialized bootstrap).
pub const FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_epoch_with_password_request.green.json";
/// `FscpV2BootstrapEpochWithPasswordRequest` missing `accountPassword`; must be rejected.
pub const FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD_REQUEST_MISSING_FIELD: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_epoch_with_password_request.red.missing_field.json";
/// `FscpV2BootstrapEpochWithPasswordRequest` with an undeclared field; must be rejected.
pub const FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD_REQUEST_UNKNOWN_FIELD: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_epoch_with_password_request.red.unknown_field.json";
/// `FscpV2BootstrapEpochWithPasswordRequest` with an undeclared state; must be rejected.
pub const FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD_REQUEST_UNKNOWN_STATE: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_bootstrap_epoch_with_password_request.red.unknown_state.json";
/// Valid `FscpV2RestoreKeyBackupRequest`.
pub const FSCP_V2_RESTORE_KEY_BACKUP_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_restore_key_backup_request.green.json";
/// `FscpV2RestoreKeyBackupRequest` missing `password`; must be rejected.
pub const FSCP_V2_RESTORE_KEY_BACKUP_REQUEST_MISSING_PASSWORD: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_restore_key_backup_request.red.missing_password.json";
/// `FscpV2RestoreKeyBackupRequest` with an undeclared field; must be rejected.
pub const FSCP_V2_RESTORE_KEY_BACKUP_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_restore_key_backup_request.red.unknown_field.json";
/// Valid `FscpV2RotateKeyBackupPassphraseRequest`.
pub const FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE_REQUEST_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_rotate_key_backup_passphrase_request.green.json";
/// `FscpV2RotateKeyBackupPassphraseRequest` missing `newPassword`; must be rejected.
pub const FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE_REQUEST_MISSING_NEW_PASSWORD: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_rotate_key_backup_passphrase_request.red.missing_new_password.json";
/// `FscpV2RotateKeyBackupPassphraseRequest` with an undeclared field; must be rejected.
pub const FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE_REQUEST_UNKNOWN_FIELD: &str = "artifacts/contracts/bridge/fixtures/fscp_v2_rotate_key_backup_passphrase_request.red.unknown_field.json";
/// Valid restored `FscpV2BackupOutcomeDto`.
pub const FSCP_V2_BACKUP_OUTCOME_RESTORED_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_backup_outcome.restored.green.json";
/// Valid rotated `FscpV2BackupOutcomeDto`.
pub const FSCP_V2_BACKUP_OUTCOME_ROTATED_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_backup_outcome.rotated.green.json";
/// Valid missing `FscpV2BackupOutcomeDto`.
pub const FSCP_V2_BACKUP_OUTCOME_MISSING_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_backup_outcome.missing.green.json";
/// Valid rejected `FscpV2BackupOutcomeDto`.
pub const FSCP_V2_BACKUP_OUTCOME_REJECTED_GREEN: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_backup_outcome.rejected.green.json";
/// `FscpV2BackupOutcomeDto` with an undeclared status; must be rejected.
pub const FSCP_V2_BACKUP_OUTCOME_UNKNOWN_STATUS: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_backup_outcome.red.unknown_status.json";
/// `FscpV2BackupOutcomeDto` with an undeclared refusal code; must be rejected.
pub const FSCP_V2_BACKUP_OUTCOME_UNKNOWN_CODE: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_backup_outcome.red.unknown_code.json";
/// `FscpV2BackupOutcomeDto` with a negative revision; must be rejected.
pub const FSCP_V2_BACKUP_OUTCOME_NEGATIVE_REVISION: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_backup_outcome.red.negative_revision.json";
/// `FscpV2BackupOutcomeDto` missing a required field; must be rejected.
pub const FSCP_V2_BACKUP_OUTCOME_MISSING_FIELD: &str =
    "artifacts/contracts/bridge/fixtures/fscp_v2_backup_outcome.red.missing_field.json";
/// Generated `FscpContractsManifest` schema.
pub const FSCP_CONTRACTS_SCHEMA: &str = "artifacts/contracts/fscp-contracts.schema.json";

/// Hand-authored shell control-plane schema (`$defs` only).
pub const SHELL_SCHEMA: &str = "artifacts/contracts/shell/shell.schema.json";
/// Hand-authored BFF behavior/policy schema.
pub const BFF_SCHEMA: &str = "artifacts/contracts/bff/bff.schema.json";
/// Hand-authored auth wire DTO schema (`$defs` only).
pub const AUTH_SCHEMA: &str = "artifacts/contracts/auth/auth.schema.json";
/// Hand-authored FSCP epoch-check schema (`$defs` only).
pub const EPOCH_CHECK_SCHEMA: &str = "artifacts/contracts/messaging/epoch_check.schema.json";
/// Hand-authored media sign DTO schema (`$defs` only).
pub const MEDIA_SIGNING_SCHEMA: &str =
    "artifacts/contracts/media-signing/media_signing.schema.json";
/// Hand-authored feed wire DTO schema (`$defs` only).
pub const FEED_SCHEMA: &str = "artifacts/contracts/feed/feed.schema.json";
/// Hand-authored communities recommendation wire DTO schema (`$defs` only).
pub const COMMUNITIES_SCHEMA: &str = "artifacts/contracts/communities/communities.schema.json";
/// Hand-authored music catalog/genre-page wire DTO schema (`$defs` only).
pub const MUSIC_SCHEMA: &str = "artifacts/contracts/music/music.schema.json";
/// Hand-authored chat data-plane schema (`$defs` only).
pub const MESSAGING_CHAT_SCHEMA: &str = "artifacts/contracts/messaging/chat.schema.json";
/// Hand-authored notification inbox schema (`$defs` only).
pub const NOTIFICATIONS_SCHEMA: &str =
    "artifacts/contracts/notifications/notifications.schema.json";

/// Valid `UpstreamContext`.
pub const SHELL_UPSTREAM_CONTEXT_GREEN: &str =
    "artifacts/contracts/shell/fixtures/upstream_context.green.json";
/// Valid `RenderContext` carrying a `form_token`.
pub const SHELL_RENDER_CONTEXT_GREEN: &str =
    "artifacts/contracts/shell/fixtures/render_context.green.json";
/// Valid standalone `FormToken`.
pub const SHELL_FORM_TOKEN_GREEN: &str = "artifacts/contracts/shell/fixtures/form_token.green.json";
/// Valid `BridgeTicket`.
pub const SHELL_BRIDGE_TICKET_GREEN: &str =
    "artifacts/contracts/shell/fixtures/bridge_ticket.green.json";
/// Valid `BridgeExchangeRequest`.
pub const SHELL_BRIDGE_EXCHANGE_REQUEST_GREEN: &str =
    "artifacts/contracts/shell/fixtures/bridge_exchange_request.green.json";
/// `BridgeExchangeRequest` with an undeclared field; must be rejected.
pub const SHELL_BRIDGE_EXCHANGE_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/shell/fixtures/bridge_exchange_request.red.unknown_field.json";
/// Valid `BridgeTicketGrant`.
pub const SHELL_BRIDGE_TICKET_GRANT_GREEN: &str =
    "artifacts/contracts/shell/fixtures/bridge_ticket_grant.green.json";
/// `BridgeTicketGrant` without `origin`; must be rejected.
pub const SHELL_BRIDGE_TICKET_GRANT_MISSING_ORIGIN: &str =
    "artifacts/contracts/shell/fixtures/bridge_ticket_grant.red.missing_origin.json";
/// Valid `BridgeToken`.
pub const SHELL_BRIDGE_TOKEN_GREEN: &str =
    "artifacts/contracts/shell/fixtures/bridge_token.green.json";
/// `BridgeToken` with a foreign audience; must be rejected.
pub const SHELL_BRIDGE_TOKEN_WRONG_AUDIENCE: &str =
    "artifacts/contracts/shell/fixtures/bridge_token.red.wrong_audience.json";
/// Valid `SseEnvelope`.
pub const SHELL_SSE_ENVELOPE_GREEN: &str =
    "artifacts/contracts/shell/fixtures/sse_envelope.green.json";
/// Valid `ClientCacheSnapshot` (`snapshot_version` 1).
pub const SHELL_CACHE_SNAPSHOT_GREEN: &str =
    "artifacts/contracts/shell/fixtures/client_cache_snapshot.v1.green.json";
/// Snapshot with an unknown `snapshot_version`; must be rejected.
pub const SHELL_CACHE_SNAPSHOT_UNKNOWN_VERSION: &str =
    "artifacts/contracts/shell/fixtures/client_cache_snapshot.v2.unknown.json";
/// Valid `BffPolicy`.
pub const BFF_POLICY_GREEN: &str = "artifacts/contracts/bff/fixtures/bff_policy.green.json";
/// `BffPolicy` with an upstream write mode; must be rejected.
pub const BFF_POLICY_RED: &str = "artifacts/contracts/bff/fixtures/bff_policy.red.json";

/// Valid `LoginRequest`.
pub const AUTH_LOGIN_REQUEST_GREEN: &str =
    "artifacts/contracts/auth/fixtures/login_request.green.json";
/// `LoginRequest` with an undeclared field; must be rejected.
pub const AUTH_LOGIN_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/auth/fixtures/login_request.red.unknown_field.json";
/// `LoginRequest` with a numeric password; must be rejected.
pub const AUTH_LOGIN_REQUEST_NON_STRING_PASSWORD: &str =
    "artifacts/contracts/auth/fixtures/login_request.red.non_string_password.json";
/// Valid `LoginResponse`.
pub const AUTH_LOGIN_RESPONSE_GREEN: &str =
    "artifacts/contracts/auth/fixtures/login_response.green.json";
/// `LoginResponse` without `tokenType`; must be rejected.
pub const AUTH_LOGIN_RESPONSE_MISSING_TOKEN_TYPE: &str =
    "artifacts/contracts/auth/fixtures/login_response.red.missing_token_type.json";
/// Valid `MeResponse`.
pub const AUTH_ME_RESPONSE_GREEN: &str = "artifacts/contracts/auth/fixtures/me_response.green.json";
/// `MeResponse` with an undeclared field; must be rejected.
pub const AUTH_ME_RESPONSE_UNKNOWN_FIELD: &str =
    "artifacts/contracts/auth/fixtures/me_response.red.unknown_field.json";
/// `MeResponse` without `userUuid`; must be rejected.
pub const AUTH_ME_RESPONSE_MISSING_USER_UUID: &str =
    "artifacts/contracts/auth/fixtures/me_response.red.missing_user_uuid.json";
/// Valid `RefreshRequest`.
pub const AUTH_REFRESH_REQUEST_GREEN: &str =
    "artifacts/contracts/auth/fixtures/refresh_request.green.json";
/// Valid `TwoFactorChallengeResponse` carrying an error.
pub const AUTH_TWO_FACTOR_CHALLENGE_GREEN: &str =
    "artifacts/contracts/auth/fixtures/two_factor_challenge_response.green.json";
/// `TwoFactorChallengeResponse` with a non-boolean `requiresTwoFactor`; must be rejected.
pub const AUTH_TWO_FACTOR_CHALLENGE_NON_BOOLEAN: &str =
    "artifacts/contracts/auth/fixtures/two_factor_challenge_response.red.non_boolean_requires.json";
/// Valid `TwoFactorPasswordRequest`.
pub const AUTH_TWO_FACTOR_PASSWORD_REQUEST_GREEN: &str =
    "artifacts/contracts/auth/fixtures/two_factor_password_request.green.json";
/// Valid `TwoFactorCodeRequest`.
pub const AUTH_TWO_FACTOR_CODE_REQUEST_GREEN: &str =
    "artifacts/contracts/auth/fixtures/two_factor_code_request.green.json";
/// Valid `DisableTwoFactorRequest` carrying both password and code.
pub const AUTH_DISABLE_TWO_FACTOR_REQUEST_GREEN: &str =
    "artifacts/contracts/auth/fixtures/disable_two_factor_request.green.json";
/// Valid `TwoFactorSetupResponse`.
pub const AUTH_TWO_FACTOR_SETUP_RESPONSE_GREEN: &str =
    "artifacts/contracts/auth/fixtures/two_factor_setup_response.green.json";
/// `TwoFactorSetupResponse` without `otpAuthUri`; must be rejected.
pub const AUTH_TWO_FACTOR_SETUP_MISSING_URI: &str =
    "artifacts/contracts/auth/fixtures/two_factor_setup_response.red.missing_otp_auth_uri.json";

/// Valid `FscpEpochCheckRequest`.
pub const EPOCH_CHECK_REQUEST_GREEN: &str =
    "artifacts/contracts/messaging/fixtures/fscp_epoch_check_request.green.json";
/// `FscpEpochCheckRequest` with an undeclared field; must be rejected.
pub const EPOCH_CHECK_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/messaging/fixtures/fscp_epoch_check_request.red.unknown_field.json";
/// `FscpEpochCheckRequest` with a negative epoch; must be rejected.
pub const EPOCH_CHECK_REQUEST_NEGATIVE_EPOCH: &str =
    "artifacts/contracts/messaging/fixtures/fscp_epoch_check_request.red.negative_epoch.json";
/// `FscpEpochCheckRequest` above the JS safe-integer range; must be rejected.
pub const EPOCH_CHECK_REQUEST_UNSAFE_INTEGER: &str =
    "artifacts/contracts/messaging/fixtures/fscp_epoch_check_request.red.unsafe_integer.json";
/// Valid `FscpEpochCheckResponse`.
pub const EPOCH_CHECK_RESPONSE_GREEN: &str =
    "artifacts/contracts/messaging/fixtures/fscp_epoch_check_response.green.json";
/// `FscpEpochCheckResponse` without `reUnlockRequired`; must be rejected.
pub const EPOCH_CHECK_RESPONSE_MISSING_RE_UNLOCK: &str = "artifacts/contracts/messaging/fixtures/fscp_epoch_check_response.red.missing_re_unlock_required.json";
/// `FscpEpochCheckResponse` with a fractional sequence; must be rejected.
pub const EPOCH_CHECK_RESPONSE_NON_INTEGER: &str = "artifacts/contracts/messaging/fixtures/fscp_epoch_check_response.red.non_integer_sequence.json";

/// Accepted `MediaSignRequest`.
pub const MEDIA_SIGN_REQUEST_GREEN: &str =
    "artifacts/contracts/media-signing/fixtures/media_sign_request.green.json";
/// Accepted `MediaSignResponse`.
pub const MEDIA_SIGN_RESPONSE_GREEN: &str =
    "artifacts/contracts/media-signing/fixtures/media_sign_response.green.json";
/// Accepted `MediaSignBatchRequest`.
pub const MEDIA_SIGN_BATCH_REQUEST_GREEN: &str =
    "artifacts/contracts/media-signing/fixtures/media_sign_batch_request.green.json";
/// Accepted `MediaSignBatchResponse`.
pub const MEDIA_SIGN_BATCH_RESPONSE_GREEN: &str =
    "artifacts/contracts/media-signing/fixtures/media_sign_batch_response.green.json";
/// `MediaSignRequest` with `ttlSeconds: 0`; must be rejected.
pub const MEDIA_SIGN_REQUEST_ZERO_TTL: &str =
    "artifacts/contracts/media-signing/fixtures/media_sign_request.red.zero_ttl.json";
/// `MediaSignRequest` with an undeclared field; must be rejected.
pub const MEDIA_SIGN_REQUEST_EXTRA_FIELD: &str =
    "artifacts/contracts/media-signing/fixtures/media_sign_request.red.extra_field.json";
/// `MediaSignResponse` with an empty `kid`; must be rejected.
pub const MEDIA_SIGN_RESPONSE_EMPTY_KID: &str =
    "artifacts/contracts/media-signing/fixtures/media_sign_response.red.empty_kid.json";
/// `MediaSignResponse` with an unknown owner module; must be rejected.
pub const MEDIA_SIGN_RESPONSE_UNKNOWN_OWNER: &str =
    "artifacts/contracts/media-signing/fixtures/media_sign_response.red.unknown_owner.json";

/// Valid `FeedPageDto` carrying a video and followed reposts.
pub const FEED_PAGE_GREEN: &str = "artifacts/contracts/feed/fixtures/feed_page.green.json";
/// Valid last `FeedPageDto`: empty `items` and an explicit null `nextCursor`.
pub const FEED_PAGE_LAST_GREEN: &str =
    "artifacts/contracts/feed/fixtures/feed_page.last_page.green.json";
/// `FeedPageDto` with an undeclared field; must be rejected.
pub const FEED_PAGE_UNKNOWN_FIELD: &str =
    "artifacts/contracts/feed/fixtures/feed_page.red.unknown_field.json";
/// `FeedPostDto` without `hasCommented`; must be rejected.
pub const FEED_POST_MISSING_HAS_COMMENTED: &str =
    "artifacts/contracts/feed/fixtures/feed_post.red.missing_has_commented.json";
/// `FeedPostDto` with a negative `likesCount`; must be rejected.
pub const FEED_POST_NEGATIVE_LIKES: &str =
    "artifacts/contracts/feed/fixtures/feed_post.red.negative_likes_count.json";
/// `PostVideoDto` with a status outside `PostVideoStatus`; must be rejected.
pub const POST_VIDEO_UNKNOWN_STATUS: &str =
    "artifacts/contracts/feed/fixtures/post_video.red.unknown_status.json";
/// `FollowedReposterDto` without `userUuid`; must be rejected.
pub const FOLLOWED_REPOSTER_MISSING_USER: &str =
    "artifacts/contracts/feed/fixtures/followed_reposter.red.missing_user_uuid.json";
/// Valid `CreatePostRequest` (personal post; `communityId` absent).
pub const FEED_CREATE_POST_REQUEST_GREEN: &str =
    "artifacts/contracts/feed/fixtures/create_post_request.green.json";
/// `CreatePostRequest` with an undeclared field; must be rejected.
pub const FEED_CREATE_POST_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/feed/fixtures/create_post_request.red.unknown_field.json";
/// `CreatePostRequest` with a numeric content; must be rejected.
pub const FEED_CREATE_POST_REQUEST_NON_STRING: &str =
    "artifacts/contracts/feed/fixtures/create_post_request.red.non_string_content.json";
/// `CreatePostRequest` above the 5000-character bound; schema must reject it.
pub const FEED_CREATE_POST_REQUEST_TOO_LONG: &str =
    "artifacts/contracts/feed/fixtures/create_post_request.red.too_long_content.json";
/// Valid `CreatePostResponse`.
pub const FEED_CREATE_POST_RESPONSE_GREEN: &str =
    "artifacts/contracts/feed/fixtures/create_post_response.green.json";
/// `CreatePostResponse` without `postUuid`; must be rejected.
pub const FEED_CREATE_POST_RESPONSE_MISSING_UUID: &str =
    "artifacts/contracts/feed/fixtures/create_post_response.red.missing_post_uuid.json";
/// `CreatePostResponse` with an undeclared field; must be rejected.
pub const FEED_CREATE_POST_RESPONSE_UNKNOWN_FIELD: &str =
    "artifacts/contracts/feed/fixtures/create_post_response.red.unknown_field.json";

/// Valid `RecommendedCommunitiesDto` with two cards, the second without an avatar.
pub const COMMUNITIES_RECOMMENDED_GREEN: &str =
    "artifacts/contracts/communities/fixtures/recommended.green.json";
/// Valid `RecommendedCommunitiesDto` with an empty `items` array.
pub const COMMUNITIES_RECOMMENDED_EMPTY_GREEN: &str =
    "artifacts/contracts/communities/fixtures/recommended.empty.green.json";
/// `RecommendedCommunitiesDto` with an undeclared field; must be rejected.
pub const COMMUNITIES_RECOMMENDED_UNKNOWN_FIELD: &str =
    "artifacts/contracts/communities/fixtures/recommended.red.unknown_field.json";
/// `CommunityCardDto` without `slug`; must be rejected.
pub const COMMUNITIES_CARD_MISSING_SLUG: &str =
    "artifacts/contracts/communities/fixtures/community_card.red.missing_slug.json";
/// `CommunityCardDto` with a negative `memberCount`; must be rejected.
pub const COMMUNITIES_CARD_NEGATIVE_MEMBER_COUNT: &str =
    "artifacts/contracts/communities/fixtures/community_card.red.negative_member_count.json";
/// Valid `CommunityProfileDto` for a public community the viewer has not joined: every
/// nullable field is an explicit `null`.
pub const COMMUNITIES_PROFILE_GREEN: &str =
    "artifacts/contracts/communities/fixtures/community_profile.green.json";
/// Valid `CommunityProfileDto` for the owner of a private community.
pub const COMMUNITIES_PROFILE_OWNER_GREEN: &str =
    "artifacts/contracts/communities/fixtures/community_profile.owner.green.json";
/// `CommunityProfileDto` with an undeclared field; must be rejected.
pub const COMMUNITIES_PROFILE_UNKNOWN_FIELD: &str =
    "artifacts/contracts/communities/fixtures/community_profile.red.unknown_field.json";
/// `CommunityProfileDto` without `slug`; must be rejected.
pub const COMMUNITIES_PROFILE_MISSING_SLUG: &str =
    "artifacts/contracts/communities/fixtures/community_profile.red.missing_slug.json";
/// `CommunityProfileDto` with a negative `memberCount`; must be rejected.
pub const COMMUNITIES_PROFILE_NEGATIVE_MEMBER_COUNT: &str =
    "artifacts/contracts/communities/fixtures/community_profile.red.negative_member_count.json";

/// Valid `MusicGenreCatalogDto` with two genres; the second has no description.
pub const MUSIC_GENRE_CATALOG_GREEN: &str =
    "artifacts/contracts/music/fixtures/music_genre_catalog.green.json";
/// Valid `MusicGenrePageDto` with optional description/activeSubgenre and a track without optional
/// metadata.
pub const MUSIC_GENRE_PAGE_GREEN: &str =
    "artifacts/contracts/music/fixtures/music_genre_page.green.json";
/// Valid `MusicGenrePageDto` with required fields only: every optional key is absent.
pub const MUSIC_GENRE_PAGE_REQUIRED_GREEN: &str =
    "artifacts/contracts/music/fixtures/music_genre_page.required.green.json";
/// `MusicGenrePageDto` with an undeclared field; must be rejected.
pub const MUSIC_GENRE_PAGE_UNKNOWN_FIELD: &str =
    "artifacts/contracts/music/fixtures/music_genre_page.red.unknown_field.json";
/// `MusicGenrePageDto` without `genre`; must be rejected.
pub const MUSIC_GENRE_PAGE_MISSING_REQUIRED: &str =
    "artifacts/contracts/music/fixtures/music_genre_page.red.missing_required.json";
/// `MusicGenreDto` with a negative `trackCount`; must be rejected.
pub const MUSIC_GENRE_NEGATIVE_TRACK_COUNT: &str =
    "artifacts/contracts/music/fixtures/music_genre_page.red.negative_track_count.json";
/// Valid `MusicArtistDto` with a linked user and three tracks.
pub const MUSIC_ARTIST_GREEN: &str = "artifacts/contracts/music/fixtures/music_artist.green.json";
/// Valid `MusicArtistDto` with required fields only: `linkedUserUuid` is absent.
pub const MUSIC_ARTIST_REQUIRED_GREEN: &str =
    "artifacts/contracts/music/fixtures/music_artist.required.green.json";
/// `MusicArtistDto` with an undeclared field; must be rejected.
pub const MUSIC_ARTIST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/music/fixtures/music_artist.red.unknown_field.json";
/// `MusicArtistDto` with a negative `tracksCount`; must be rejected.
pub const MUSIC_ARTIST_NEGATIVE_TRACKS_COUNT: &str =
    "artifacts/contracts/music/fixtures/music_artist.red.negative_tracks_count.json";
/// Valid `PagedMusicTracksDto` with two tracks, one carrying every optional field.
pub const MUSIC_PAGED_TRACKS_GREEN: &str =
    "artifacts/contracts/music/fixtures/music_paged_tracks.green.json";
/// `PagedMusicTracksDto` without `page`; must be rejected.
pub const MUSIC_PAGED_TRACKS_MISSING_REQUIRED: &str =
    "artifacts/contracts/music/fixtures/music_paged_tracks.red.missing_required.json";
/// Valid `MusicPlaylistDetailDto` with a cover color and one track.
pub const MUSIC_PLAYLIST_GREEN: &str =
    "artifacts/contracts/music/fixtures/music_playlist.green.json";
/// Valid `MusicPlaylistDetailDto` with required fields only: no cover color, no tracks.
pub const MUSIC_PLAYLIST_REQUIRED_GREEN: &str =
    "artifacts/contracts/music/fixtures/music_playlist.required.green.json";
/// `MusicPlaylistDetailDto` with an undeclared field; must be rejected.
pub const MUSIC_PLAYLIST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/music/fixtures/music_playlist.red.unknown_field.json";

/// Valid `ConversationsPageDto`.
pub const MESSAGING_CONVERSATIONS_PAGE_GREEN: &str =
    "artifacts/contracts/messaging/fixtures/conversations_page.green.json";
/// `ConversationsPageDto` with an undeclared page field; must be rejected.
pub const MESSAGING_CONVERSATIONS_PAGE_UNKNOWN_FIELD: &str =
    "artifacts/contracts/messaging/fixtures/conversations_page.red.unknown_field.json";
/// `ConversationListItemDto` with a negative unread counter; must be rejected.
pub const MESSAGING_CONVERSATIONS_PAGE_NEGATIVE_UNREAD: &str =
    "artifacts/contracts/messaging/fixtures/conversations_page.red.negative_unread.json";
/// Valid `MessagesPageDto`.
pub const MESSAGING_MESSAGES_PAGE_GREEN: &str =
    "artifacts/contracts/messaging/fixtures/messages_page.green.json";
/// `MessageItemDto` without `isFromMe`; must be rejected.
pub const MESSAGING_MESSAGES_PAGE_MISSING_IS_FROM_ME: &str =
    "artifacts/contracts/messaging/fixtures/messages_page.red.missing_is_from_me.json";
/// `MessageItemDto` with an undeclared field; must be rejected.
pub const MESSAGING_MESSAGES_PAGE_UNKNOWN_FIELD: &str =
    "artifacts/contracts/messaging/fixtures/messages_page.red.unknown_field.json";
/// Valid `PostConversationMessageRequest` (the client subset).
pub const MESSAGING_SEND_REQUEST_GREEN: &str =
    "artifacts/contracts/messaging/fixtures/send_message_request.green.json";
/// Send request with a server-only `pushPreview` field; must be rejected.
pub const MESSAGING_SEND_REQUEST_UNKNOWN_FIELD: &str =
    "artifacts/contracts/messaging/fixtures/send_message_request.red.unknown_field.json";
/// Valid `SendMessageResultDto`.
pub const MESSAGING_SEND_RESPONSE_GREEN: &str =
    "artifacts/contracts/messaging/fixtures/send_message_response.green.json";
/// Valid `UploadVoiceAssetResultDto`.
pub const MESSAGING_VOICE_UPLOAD_GREEN: &str =
    "artifacts/contracts/messaging/fixtures/voice_upload.green.json";
/// `UploadVoiceAssetResultDto` with an undeclared field; must be rejected.
pub const MESSAGING_VOICE_UPLOAD_UNKNOWN_FIELD: &str =
    "artifacts/contracts/messaging/fixtures/voice_upload.red.unknown_field.json";
/// Valid `UploadImageAssetResultDto`.
pub const MESSAGING_IMAGE_UPLOAD_GREEN: &str =
    "artifacts/contracts/messaging/fixtures/image_upload.green.json";
/// `UploadImageAssetResultDto` with an undeclared field; must be rejected.
pub const MESSAGING_IMAGE_UPLOAD_UNKNOWN_FIELD: &str =
    "artifacts/contracts/messaging/fixtures/image_upload.red.unknown_field.json";
/// Valid `UploadVideoAssetResultDto`.
pub const MESSAGING_VIDEO_UPLOAD_GREEN: &str =
    "artifacts/contracts/messaging/fixtures/video_upload.green.json";
/// `UploadVideoAssetResultDto` with an undeclared field; must be rejected.
pub const MESSAGING_VIDEO_UPLOAD_UNKNOWN_FIELD: &str =
    "artifacts/contracts/messaging/fixtures/video_upload.red.unknown_field.json";

/// Valid `NotificationsPageDto` (three rows, two unread).
pub const NOTIFICATIONS_PAGE_GREEN: &str =
    "artifacts/contracts/notifications/fixtures/notifications_page.green.json";
/// Valid empty `NotificationsPageDto`.
pub const NOTIFICATIONS_PAGE_EMPTY_GREEN: &str =
    "artifacts/contracts/notifications/fixtures/notifications_page.empty.green.json";
/// `NotificationsPageDto` with an undeclared page field; must be rejected.
pub const NOTIFICATIONS_PAGE_UNKNOWN_FIELD: &str =
    "artifacts/contracts/notifications/fixtures/notifications_page.red.unknown_field.json";
/// `NotificationItemDto` without `isRead`; must be rejected.
pub const NOTIFICATION_ITEM_MISSING_IS_READ: &str =
    "artifacts/contracts/notifications/fixtures/notification_item.red.missing_is_read.json";
/// `NotificationItemDto` with an undeclared field; must be rejected.
pub const NOTIFICATION_ITEM_UNKNOWN_FIELD: &str =
    "artifacts/contracts/notifications/fixtures/notification_item.red.unknown_field.json";
/// `NotificationsUnreadDto` with a negative counter; must be rejected.
pub const NOTIFICATIONS_UNREAD_NEGATIVE: &str =
    "artifacts/contracts/notifications/fixtures/notifications_unread.red.negative.json";

/// Checked-in `typify` output for the bridge ABI envelope.
const BRIDGE_ABI_VERSION_RUST: &str =
    "backend/crates/flora_contracts_schema/generated/bridge_abi_version.rs";
/// Checked-in `typify` output for the FSCP contract manifest.
const FSCP_CONTRACTS_MANIFEST_RUST: &str =
    "backend/crates/flora_contracts_schema/generated/fscp_contracts_manifest.rs";
/// Checked-in `typify` output for the bridge command/event DTOs (P7-1a).
const BRIDGE_CONTRACTS_RUST: &str =
    "products/flora_client/crates/flora_client_bridge_contracts/src/generated/bridge.rs";
/// Checked-in `typify` output for the shell `$defs`; consumed by `apps/_shared/server` in P4-2a.
const SHELL_CONTRACT_RUST: &str = "apps/_shared/server/schema/shell_contract.rs";
/// Checked-in `typify` output for `BffPolicy`.
const BFF_POLICY_RUST: &str = "apps/_shared/server/schema/bff_policy.rs";
/// Generated module file that exposes the shared-shell schema modules.
const SHARED_SERVER_SCHEMA_MOD: &str = "apps/_shared/server/schema/mod.rs";
/// Checked-in `typify` output for the auth `$defs`; exercised by the fixture tests.
const AUTH_CONTRACT_RUST: &str = "backend/crates/flora_contracts_schema/generated/auth_contract.rs";
/// Checked-in `typify` output for the epoch check, owned by the client contract crate.
const EPOCH_CHECK_CLIENT_RUST: &str =
    "products/flora_client/crates/flora_client_api_contracts/src/generated/epoch_check.rs";
/// Checked-in `typify` output for the feed wire DTOs, owned by the client contract crate.
const FEED_CLIENT_RUST: &str =
    "products/flora_client/crates/flora_client_api_contracts/src/generated/feed.rs";
/// Checked-in `typify` output for the communities recommendation DTOs, owned by the client
/// contract crate.
///
/// The shell and the mobile UI read `/api/auth/communities/recommended` and cannot import
/// `flora-content`; this generated copy is the sanctioned consumer surface
/// (`next_architecture.md` §5).
const COMMUNITIES_CLIENT_RUST: &str =
    "products/flora_client/crates/flora_client_api_contracts/src/generated/communities.rs";
/// Checked-in `typify` output for the music catalog/genre page, owned by the client contract
/// crate.
///
/// The shell cannot import `flora-music-contracts` (`module-contracts`); this generated copy is
/// its music read surface (`next_architecture.md` §5).
const MUSIC_CLIENT_RUST: &str =
    "products/flora_client/crates/flora_client_api_contracts/src/generated/music.rs";
/// Checked-in `typify` output for the notification inbox, owned by the client contract crate.
///
/// The shell cannot import `flora-notifications-contracts` (`module-contracts`); this generated
/// copy is its notification data-plane surface.
const NOTIFICATIONS_CLIENT_RUST: &str =
    "products/flora_client/crates/flora_client_api_contracts/src/generated/notifications.rs";
/// Checked-in `typify` output for the chat data plane, owned by the client contract crate.
///
/// The messaging-origin wasm entry is an app crate and cannot import
/// `flora-messaging-contracts` (`module-contracts`); this generated copy is its
/// sanctioned consumer surface (`next_architecture.md` §5).
const MESSAGING_CHAT_CLIENT_RUST: &str =
    "products/flora_client/crates/flora_client_api_contracts/src/generated/messaging_chat.rs";
/// Checked-in `typify` output for the auth wire DTOs, owned by the client contract crate.
///
/// The Rust shell is a client of `/api/auth/*` and cannot import
/// `flora-auth-contracts` (`module-contracts`); this generated copy is the
/// sanctioned consumer surface (`next_architecture.md` §5).
const AUTH_CLIENT_RUST: &str =
    "products/flora_client/crates/flora_client_api_contracts/src/generated/auth.rs";
/// Checked-in `typify` output for the origin-bridge ticket exchange, owned by
/// the client contract crate.
///
/// The messaging-origin wasm entry exchanges a ticket and parses the token; a
/// hand-written mirror is forbidden, so the two shell `$defs` are generated
/// into the client surface.
const BRIDGE_CLIENT_RUST: &str =
    "products/flora_client/crates/flora_client_api_contracts/src/generated/bridge.rs";
/// Shell `$defs` the messaging-origin client consumes.
const BRIDGE_CLIENT_DEFS: [&str; 2] = ["BridgeExchangeRequest", "BridgeToken"];
/// Generated TypeScript aliases consumed by `@flora/client-core`.
const TS_GENERATED_AUTH: &str = "packages/flora_client_core/src/contracts/generated/auth.ts";
const TS_GENERATED_EPOCH_CHECK: &str =
    "packages/flora_client_core/src/contracts/generated/epoch_check.ts";
const TS_GENERATED_MEDIA_SIGNING: &str =
    "packages/flora_client_core/src/contracts/generated/media_signing.ts";
const TS_GENERATED_FEED: &str = "packages/flora_client_core/src/contracts/generated/feed.ts";
const TS_GENERATED_COMMUNITIES: &str =
    "packages/flora_client_core/src/contracts/generated/communities.ts";
const TS_GENERATED_MUSIC: &str = "packages/flora_client_core/src/contracts/generated/music.ts";
const TS_GENERATED_INDEX: &str = "packages/flora_client_core/src/contracts/generated/index.ts";
/// Checked-in `kotlinx.serialization` DTOs for the bridge schema (`social.flora.ffi.contracts`).
pub const BRIDGE_KOTLIN: &str = "apps/mobile/android/core/ffi/src/generated/kotlin/social/flora/ffi/contracts/BridgeContracts.kt";

/// The `$defs` the shell contract must publish (`implementation_plan.md` §4 P1-6).
const SHELL_DEFS: [&str; 10] = [
    "BridgeExchangeRequest",
    "BridgeTicket",
    "BridgeTicketGrant",
    "BridgeToken",
    "CacheEntry",
    "ClientCacheSnapshot",
    "FormToken",
    "RenderContext",
    "SseEnvelope",
    "UpstreamContext",
];
/// `$defs` that are provisional until their superseding item; the value is that item.
const SHELL_PROVISIONAL_DEFS: [(&str, &str); 2] =
    [("FormToken", "P4-2a"), ("RenderContext", "P4-2a")];
/// `ClientCacheSnapshot` field allowlist (`next_architecture.md` §8.3), sorted.
const SHELL_CACHE_SNAPSHOT_FIELDS: [&str; 5] = [
    "entries",
    "generated_at",
    "route",
    "snapshot_version",
    "ttl_seconds",
];
/// `CacheEntry` field allowlist (`next_architecture.md` §8.3), sorted.
const SHELL_CACHE_ENTRY_FIELDS: [&str; 5] = ["count", "display_name", "id", "kind", "updated_at"];
/// `BffPolicy` field set (`next_architecture.md` §9.2, INV-24), sorted.
const BFF_POLICY_FIELDS: [&str; 6] = [
    "auth_edge",
    "bff_version",
    "mutation_owner",
    "session_csrf_owner",
    "upstream_cache",
    "upstream_mode",
];
/// Single-valued `BffPolicy` fields and the only value they may hold.
const BFF_POLICY_CONSTANTS: [(&str, &str); 4] = [
    ("mutation_owner", "shell"),
    ("session_csrf_owner", "shell"),
    ("upstream_cache", "private,no-store"),
    ("upstream_mode", "read-only"),
];

/// One auth wire DTO: exported field allowlist and required field set, both sorted.
struct AuthDefinition {
    name: &'static str,
    fields: &'static [&'static str],
    required: &'static [&'static str],
}

/// The auth `$defs` inventory (`W2a1s`): a DTO is never dropped or added silently.
const AUTH_DEFINITIONS: [AuthDefinition; 9] = [
    AuthDefinition {
        name: "DisableTwoFactorRequest",
        fields: &["code", "password"],
        required: &[],
    },
    AuthDefinition {
        name: "LoginRequest",
        fields: &["email", "password", "phone", "twoFactorCode"],
        required: &[],
    },
    AuthDefinition {
        name: "LoginResponse",
        fields: &[
            "accessToken",
            "expiresAt",
            "refreshToken",
            "requiresProfileCompletion",
            "tokenType",
        ],
        required: &[
            "accessToken",
            "expiresAt",
            "refreshToken",
            "requiresProfileCompletion",
            "tokenType",
        ],
    },
    AuthDefinition {
        name: "MeResponse",
        fields: &[
            "accountBlocked",
            "accountBlockedUntil",
            "avatarUuid",
            "birthDate",
            "displayName",
            "email",
            "followersCount",
            "followingCount",
            "gender",
            "phone",
            "status",
            "userUuid",
            "username",
        ],
        required: &[
            "accountBlocked",
            "displayName",
            "email",
            "followersCount",
            "followingCount",
            "phone",
            "status",
            "userUuid",
            "username",
        ],
    },
    AuthDefinition {
        name: "RefreshRequest",
        fields: &["refreshToken"],
        required: &[],
    },
    AuthDefinition {
        name: "TwoFactorChallengeResponse",
        fields: &["error", "requiresTwoFactor"],
        required: &["requiresTwoFactor"],
    },
    AuthDefinition {
        name: "TwoFactorCodeRequest",
        fields: &["code"],
        required: &[],
    },
    AuthDefinition {
        name: "TwoFactorPasswordRequest",
        fields: &["password"],
        required: &[],
    },
    AuthDefinition {
        name: "TwoFactorSetupResponse",
        fields: &["otpAuthUri", "secret"],
        required: &["otpAuthUri", "secret"],
    },
];

/// The epoch-check `$defs` inventory, sorted; both objects are fully required.
const EPOCH_CHECK_FIELDS: [(&str, &[&str]); 2] = [
    ("FscpEpochCheckRequest", &["lastEpoch", "lastSequence"]),
    (
        "FscpEpochCheckResponse",
        &["currentEpoch", "currentSequence", "reUnlockRequired"],
    ),
];
/// Counter fields: non-negative integers in the JS safe-integer range.
const EPOCH_CHECK_COUNTERS: [(&str, &str); 4] = [
    ("FscpEpochCheckRequest", "lastEpoch"),
    ("FscpEpochCheckRequest", "lastSequence"),
    ("FscpEpochCheckResponse", "currentEpoch"),
    ("FscpEpochCheckResponse", "currentSequence"),
];
/// `Number.MAX_SAFE_INTEGER`: the same counters travel to the TypeScript client.
const JS_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

/// The bridge command/event `$defs` objects and their sorted field allowlists (P7-1a).
/// `BridgeHandshake` keeps the published envelope's snake_case fields; every other object is
/// camelCase (`ffi_abi.md` §2, ADR-22). Version 2 adds the async FSCP surface and the host
/// transport seam; version 3 adds the local material lifecycle; version 4 the FCS-2
/// directed-session surface; version 5 the device-bundle read surface; version 6 the
/// safety-number v2 and exact-wire send-retry surfaces; version 7 the device-approval signing
/// surface (`FCS2-5b`); version 8 the verified sender identity and the D54 binding verdict on the
/// `fscp.v2.received` event; version 9 the D2D recovery envelope apply surface
/// (`fscp.v2.applyD2dEnvelope`/`fscp.v2.d2dApplied`); version 11 the active-device D2D
/// target/recovery source surface (`fscp.v2.prepareD2dTarget`/`fscp.v2.sendD2dRecovery` and
/// the `fscp.v2.d2dTargetPrepared`/`fscp.v2.d2dEnvelopeBuilt` events); version 12 the
/// password-bound bootstrap, key-backup restore and passphrase rotation surface
/// (`fscp.v2.bootstrapEpochWithPassword`, `fscp.v2.restoreKeyBackup`,
/// `fscp.v2.rotateKeyBackupPassphrase` and `fscp.v2.backupOutcome`); version 15 the token-free
/// session/auth and authenticated API proxy surface (`ffi_abi.md` §2.4).
const BRIDGE_OBJECT_FIELDS: [(&str, &[&str]); 69] = [
    (
        "BridgeApiDownloadRequestDto",
        &[
            "fileHandle",
            "metadata",
            "method",
            "pathAndQuery",
            "requestId",
        ],
    ),
    (
        "BridgeApiRequestDto",
        &["body", "method", "pathAndQuery", "requestId"],
    ),
    (
        "BridgeApiResponseDto",
        &["body", "headers", "requestId", "status"],
    ),
    (
        "BridgeApiResponseHeadersDto",
        &[
            "cacheControl",
            "contentType",
            "etag",
            "requestId",
            "retryAfter",
        ],
    ),
    (
        "BridgeApiTransferMetadataDto",
        &["contentLength", "contentType", "fileName"],
    ),
    (
        "BridgeApiUploadRequestDto",
        &[
            "fileHandle",
            "metadata",
            "method",
            "pathAndQuery",
            "requestId",
        ],
    ),
    ("BridgeHandshake", &["bridge_abi_version", "ui_build_id"]),
    (
        "BridgeTransportRequestDto",
        &[
            "body",
            "deviceProof",
            "method",
            "operation",
            "pathAndQuery",
            "subject",
            "transportId",
        ],
    ),
    (
        "BridgeTransportResponseDto",
        &["body", "outcome", "status", "transportId"],
    ),
    (
        "CommandResultDto",
        &["error", "errorCode", "requestId", "status"],
    ),
    (
        "DropCountersDto",
        &["criticalCoalesced", "droppableDropped"],
    ),
    (
        "FscpBootstrapEventDto",
        &[
            "attempts",
            "backupSkippedReason",
            "backupUploaded",
            "bootstrap",
            "requestId",
        ],
    ),
    (
        "FscpBootstrapResultDto",
        &[
            "failure",
            "hasLocalMaterial",
            "localPubKey",
            "pendingOperation",
            "serverPubKey",
            "status",
        ],
    ),
    ("FscpCheckEpochRequest", &["lastEpoch", "lastSequence"]),
    (
        "FscpEpochEventDto",
        &["epoch", "requestId", "sequence", "status"],
    ),
    (
        "FscpMaterialEventDto",
        &[
            "deviceUuidFromServer",
            "hasDevicePair",
            "hasLocalMaterial",
            "ownerNorm",
            "requestId",
        ],
    ),
    ("FscpMaterialRequest", &["ownerUserUuid"]),
    (
        "FscpResolveRequest",
        &[
            "accountPassword",
            "forceRestoreFromBackupOnLogin",
            "ownerUserUuid",
            "preferBackupOverLocal",
        ],
    ),
    (
        "FscpSyncOnLoginRequest",
        &[
            "accountPassword",
            "authoritativeOverwrite",
            "autoPublishOnMismatch",
            "forceRestoreFromBackupOnLogin",
            "ownerUserUuid",
            "preferBackupOverLocal",
            "skipKeyBackupUpload",
        ],
    ),
    (
        "FscpV2ApplyD2dEnvelopeRequest",
        &[
            "envelope",
            "expiresAtUnixSeconds",
            "ownerUserUuid",
            "recoveryRequestId",
            "sourceBundle",
            "sourceDeviceUuid",
        ],
    ),
    (
        "FscpV2BackupOutcomeDto",
        &[
            "backupRevision",
            "code",
            "epochsApplied",
            "ownerUserUuid",
            "requestId",
            "status",
        ],
    ),
    (
        "FscpV2BootstrapEpochRequest",
        &[
            "backupKeyId",
            "createdAt",
            "deviceUuid",
            "idempotencyKey",
            "newKeyEpochId",
            "oneTimePreKeyIds",
            "ownerUserUuid",
            "signedPreKeyId",
            "updatedAt",
            "uxConfirmationId",
        ],
    ),
    (
        "FscpV2BootstrapEpochWithPasswordRequest",
        &[
            "accountPassword",
            "accountRecoverySessionId",
            "accountState",
            "backupKeyId",
            "createdAt",
            "deviceUuid",
            "idempotencyKey",
            "newKeyEpochId",
            "oneTimePreKeyIds",
            "ownerUserUuid",
            "signedPreKeyId",
            "updatedAt",
            "uxConfirmationId",
        ],
    ),
    (
        "FscpV2BootstrapOutcomeDto",
        &[
            "code",
            "newKeyEpochId",
            "ownerUserUuid",
            "requestId",
            "status",
        ],
    ),
    (
        "FscpV2D2dAppliedDto",
        &["epochsApplied", "recoveryRequestId", "requestId"],
    ),
    (
        "FscpV2D2dEnvelopeBuiltDto",
        &["envelope", "recoveryRequestId", "requestId"],
    ),
    (
        "FscpV2D2dTargetPreparedDto",
        &["deviceKeyId", "deviceUuid", "fingerprintHex", "requestId"],
    ),
    (
        "FscpV2DeviceApprovalDto",
        &[
            "approvalMlDsa65SignatureBase64Url",
            "approvalSignatureBase64Url",
            "approvingDeviceUuid",
            "requestId",
        ],
    ),
    (
        "FscpV2DeviceBundlesDto",
        &["activeBundle", "pendingBundle", "requestId"],
    ),
    ("FscpV2DeviceBundlesRequest", &["ownerUserUuid"]),
    (
        "FscpV2DeviceProofDto",
        &[
            "deviceUuid",
            "ed25519SignatureBase64Url",
            "mlDsa65SignatureBase64Url",
            "nonceBase64Url",
            "requestId",
            "timestampUnixSeconds",
        ],
    ),
    (
        "FscpV2DeviceRefDto",
        &["deviceKeyId", "deviceUuid", "userUuid"],
    ),
    (
        "FscpV2EstablishInboundRequest",
        &[
            "handshake",
            "initiatorRatchetDhPublicKeyBase64Url",
            "ownerUserUuid",
            "receivedSessionId",
            "senderDeviceUuid",
            "senderIdentityDhPublicKeyBase64Url",
            "senderKeyEpochId",
            "senderUserUuid",
        ],
    ),
    (
        "FscpV2EstablishOutboundRequest",
        &[
            "ownerUserUuid",
            "recipientDeviceBundleJson",
            "recipientOneTimePreKeyId",
        ],
    ),
    (
        "FscpV2HandshakeDto",
        &[
            "ephemeralPublicKeyBase64Url",
            "mlKemCiphertextBase64Url",
            "recipientDeviceKeyId",
            "recipientOneTimePreKeyId",
            "recipientSignedPreKeyId",
        ],
    ),
    (
        "FscpV2MaterialEnsureRequest",
        &[
            "deviceUuid",
            "keyEpochId",
            "oneTimePreKeyIds",
            "ownerUserUuid",
            "signedPreKeyId",
        ],
    ),
    (
        "FscpV2MaterialStateDto",
        &[
            "deviceKeyId",
            "deviceUuid",
            "hasMaterial",
            "keyEpochId",
            "ownerUserUuid",
            "requestId",
        ],
    ),
    (
        "FscpV2PrepareD2dTargetRequest",
        &[
            "approveRecord",
            "approverBundle",
            "approverStatus",
            "keyEpochId",
            "targetBundle",
            "targetDeviceKeyId",
            "targetDeviceUuid",
            "targetStatus",
            "userUuid",
        ],
    ),
    (
        "FscpV2ReceiveDmRequest",
        &[
            "ownerUserUuid",
            "receivedAtUnixSeconds",
            "senderBundleRevisionRetained",
            "senderDeviceStatus",
            "senderDeviceUuid",
            "senderEpochCurrent",
            "senderUserUuid",
            "wire",
        ],
    ),
    (
        "FscpV2ReceivedDto",
        &[
            "identityVerdict",
            "outcome",
            "plaintextJson",
            "rejection",
            "requestId",
            "senderIdentity",
        ],
    ),
    (
        "FscpV2RestoreKeyBackupRequest",
        &["ownerUserUuid", "password", "primaryKeyEpochId"],
    ),
    (
        "FscpV2RotateKeyBackupPassphraseRequest",
        &["newPassword", "oldPassword", "ownerUserUuid", "updatedAt"],
    ),
    (
        "FscpV2SafetyIdentityDto",
        &[
            "ed25519PublicKeyBase64Url",
            "keyEpochId",
            "mlDsa65PublicKeyBase64Url",
            "userUuid",
        ],
    ),
    ("FscpV2SafetyNumberDto", &["requestId", "safetyNumber"]),
    (
        "FscpV2SafetyNumberRequest",
        &["conversationUuid", "first", "second"],
    ),
    (
        "FscpV2SendD2dRecoveryRequest",
        &[
            "approveRecord",
            "approverBundle",
            "approverStatus",
            "confirmationHex",
            "keyEpochId",
            "ownerUserUuid",
            "recoveryRequestId",
            "targetBundle",
            "targetDeviceKeyId",
            "targetDeviceUuid",
            "targetStatus",
            "userUuid",
        ],
    ),
    (
        "FscpV2SendDmRequest",
        &[
            "conversationUuid",
            "createdAt",
            "frankTagBase64Url",
            "keyEpochId",
            "messageKeyId",
            "messageUuid",
            "ownerUserUuid",
            "plaintext",
            "receiverDevices",
            "recipients",
            "senderDeviceKeyBundle",
            "senderDeviceUuid",
            "senderDevices",
            "senderOtherEpochDevices",
            "senderUserUuid",
        ],
    ),
    (
        "FscpV2SendRecipientDto",
        &[
            "deviceUuid",
            "handshake",
            "recipientDeviceKeyId",
            "sessionId",
            "userUuid",
        ],
    ),
    (
        "FscpV2SendRetryDto",
        &[
            "action",
            "code",
            "messageUuid",
            "newMessageUuid",
            "requestId",
            "wire",
        ],
    ),
    (
        "FscpV2SendRetryRequest",
        &[
            "messageUuid",
            "outcome",
            "ownerUserUuid",
            "regeneratedMessageUuid",
        ],
    ),
    ("FscpV2SentDto", &["messageUuid", "requestId", "wire"]),
    ("FscpV2SessionDto", &["handshake", "requestId", "sessionId"]),
    (
        "FscpV2SignDeviceApprovalRequest",
        &[
            "approvingDeviceStatus",
            "approvingDeviceUuid",
            "keyEpochId",
            "newDeviceKeyId",
            "newDeviceSigningEd25519PublicKeyBase64Url",
            "newDeviceSigningMlDsa65PublicKeyBase64Url",
            "newDeviceUuid",
            "ownerUserUuid",
        ],
    ),
    (
        "FscpV2SignDeviceProofRequest",
        &["method", "ownerUserUuid", "pathAndQuery"],
    ),
    (
        "SessionAuthResultDto",
        &["errorCode", "requestId", "status"],
    ),
    (
        "SessionCompleteProfileRequest",
        &["displayName", "username"],
    ),
    (
        "SessionPasswordResetCompleteRequest",
        &["email", "newPassword"],
    ),
    ("SessionPasswordResetStartRequest", &["email"]),
    ("SessionPasswordResetVerifyRequest", &["code", "email"]),
    ("SessionRegisterCancelRequest", &["email"]),
    ("SessionRegisterRequest", &["email", "password"]),
    ("SessionRegisterVerifyRequest", &["code", "email"]),
    ("SessionSignInRequest", &["identifier", "password"]),
    (
        "SessionSignOutRequest",
        &["ownerUserUuid", "wipeLocalMaterial"],
    ),
    (
        "SessionStateDto",
        &[
            "challengeError",
            "expiresAtMs",
            "requiresProfileCompletion",
            "status",
            "twoFactorEnabled",
        ],
    ),
    ("SessionTwoFactorCodeRequest", &["code"]),
    ("SessionTwoFactorPasswordRequest", &["password"]),
    (
        "StateSnapshotDto",
        &["dropCounters", "generation", "requestId", "sessionState"],
    ),
    ("StateSnapshotRequest", &["kinds"]),
];
/// The bridge command/event `$defs` enums and their closed vocabularies, in declaration order.
const BRIDGE_ENUMS: [(&str, &[&str]); 25] = [
    ("BridgeCommandStatus", &["ok", "rejected", "cancelled"]),
    (
        "BridgeFscpBackupSkipReason",
        &[
            "not_ready",
            "locked_or_frozen",
            "unchanged",
            "no_password",
            "conflict",
            "upload_error",
            "not_authenticated",
            "pubkey_mismatch",
            "self_check_failed",
            "malformed",
            "kdf_failed",
            "transient_error",
        ],
    ),
    (
        "BridgeFscpBootstrapStatus",
        &[
            "ready",
            "not_initialized",
            "needs_restore",
            "wrong_password",
            "backup_not_found",
            "key_mismatch",
            "orphan_local_profile",
            "registration_pending",
            "transient_error",
        ],
    ),
    ("BridgeFscpEpochStatus", &["accepted", "reUnlockRequired"]),
    (
        "BridgeFscpFailureClass",
        &["transient", "wrong_password", "not_found", "permanent"],
    ),
    (
        "BridgeFscpPendingOperation",
        &["publish", "sync_device_uuid"],
    ),
    (
        "BridgeHttpMethod",
        &["GET", "POST", "PUT", "PATCH", "DELETE"],
    ),
    (
        "BridgeSessionStatus",
        &["anonymous", "twoFactorPending", "authenticated"],
    ),
    ("BridgeStateKind", &["session.state"]),
    (
        "BridgeTransportOperation",
        &[
            "e2eState",
            "keyBackup.get",
            "keyBackup.put",
            "agreementKey.put",
            "userAgreementKey",
            "epochCheck",
            "postEpochs",
        ],
    ),
    (
        "BridgeTransportOutcome",
        &["ok", "network", "timeout", "protocol"],
    ),
    (
        "FscpV2BackupOutcomeCode",
        &[
            "unreadable",
            "revisionBelowWatermark",
            "revisionBelowPin",
            "epochMismatch",
            "revisionConflict",
            "malformed",
            "deviceMaterial",
            "unknown",
        ],
    ),
    (
        "FscpV2BackupOutcomeStatus",
        &["restored", "rotated", "missing", "rejected"],
    ),
    (
        "FscpV2BootstrapFlowState",
        &["notInitialized", "locked", "activeNewEpoch"],
    ),
    (
        "FscpV2BootstrapOutcomeCode",
        &[
            "notAllowed",
            "stepUpRequired",
            "revisionConflict",
            "epochMismatch",
            "identityConflict",
            "unsupportedVersion",
            "kdfNotAllowed",
            "unknown",
        ],
    ),
    ("FscpV2BootstrapStatus", &["bootstrapped", "rejected"]),
    (
        "FscpV2DeviceApproverStatus",
        &["active", "pending", "revoked"],
    ),
    ("FscpV2IdentityBindingVerdict", &["bound", "firstContact"]),
    (
        "FscpV2ReceiveOutcome",
        &["opened", "stored", "dropped", "rejected"],
    ),
    (
        "FscpV2SenderDeviceStatus",
        &["active", "pending", "revoked", "unknown"],
    ),
    (
        "FscpV2SendAttemptOutcome",
        &[
            "acked",
            "transportFailure",
            "recipientsIncomplete",
            "messageUuidConflict",
            "rejected",
        ],
    ),
    (
        "FscpV2SendRetryAction",
        &["clearStored", "retryPersistedWire", "rebuild", "fail"],
    ),
    (
        "FscpV2StoredDeviceStatus",
        &["pending", "active", "revoked"],
    ),
    (
        "SessionAuthErrorCode",
        &[
            "invalidCredentials",
            "invalidCode",
            "expiredCode",
            "accountBlocked",
            "upgradeRequired",
            "rateLimited",
            "conflict",
            "malformed",
            "unavailable",
            "unknown",
        ],
    ),
    (
        "SessionAuthStatus",
        &[
            "authenticated",
            "twoFactorRequired",
            "verificationPending",
            "completed",
            "rejected",
        ],
    ),
];
/// Bridge counter fields: non-negative `uint64` inside the JS safe-integer range.
const BRIDGE_COUNTERS: [(&str, &str); 39] = [
    ("BridgeApiDownloadRequestDto", "requestId"),
    ("BridgeApiRequestDto", "requestId"),
    ("BridgeApiResponseDto", "requestId"),
    ("BridgeApiTransferMetadataDto", "contentLength"),
    ("BridgeApiUploadRequestDto", "requestId"),
    ("BridgeTransportRequestDto", "transportId"),
    ("BridgeTransportResponseDto", "transportId"),
    ("CommandResultDto", "requestId"),
    ("DropCountersDto", "criticalCoalesced"),
    ("DropCountersDto", "droppableDropped"),
    ("FscpBootstrapEventDto", "attempts"),
    ("FscpBootstrapEventDto", "requestId"),
    ("FscpCheckEpochRequest", "lastEpoch"),
    ("FscpCheckEpochRequest", "lastSequence"),
    ("FscpEpochEventDto", "epoch"),
    ("FscpEpochEventDto", "requestId"),
    ("FscpEpochEventDto", "sequence"),
    ("FscpMaterialEventDto", "requestId"),
    ("FscpV2BackupOutcomeDto", "backupRevision"),
    ("FscpV2BackupOutcomeDto", "epochsApplied"),
    ("FscpV2BackupOutcomeDto", "requestId"),
    ("FscpV2BootstrapOutcomeDto", "requestId"),
    ("FscpV2D2dAppliedDto", "epochsApplied"),
    ("FscpV2D2dAppliedDto", "requestId"),
    ("FscpV2D2dEnvelopeBuiltDto", "requestId"),
    ("FscpV2D2dTargetPreparedDto", "requestId"),
    ("FscpV2DeviceApprovalDto", "requestId"),
    ("FscpV2DeviceBundlesDto", "requestId"),
    ("FscpV2DeviceProofDto", "requestId"),
    ("FscpV2MaterialStateDto", "requestId"),
    ("FscpV2ReceivedDto", "requestId"),
    ("FscpV2SafetyNumberDto", "requestId"),
    ("FscpV2SendRetryDto", "requestId"),
    ("FscpV2SentDto", "requestId"),
    ("FscpV2SessionDto", "requestId"),
    ("SessionAuthResultDto", "requestId"),
    ("SessionStateDto", "expiresAtMs"),
    ("StateSnapshotDto", "generation"),
    ("StateSnapshotDto", "requestId"),
];

/// The media sign `$defs` inventory and the field allowlist of its objects, sorted.
const MEDIA_SIGNING_OBJECT_FIELDS: [(&str, &[&str]); 4] = [
    ("MediaSignBatchRequest", &["items"]),
    ("MediaSignBatchResponse", &["items"]),
    ("MediaSignRequest", &["mediaId", "scope", "ttlSeconds"]),
    ("MediaSignResponse", &["exp", "kid", "ownerModule", "url"]),
];
/// The two media sign enums and their only values.
const MEDIA_SIGNING_ENUMS: [(&str, &[&str]); 2] = [
    ("MediaOwnerModule", &["content", "messaging"]),
    ("MediaSignScope", &["public", "user"]),
];
/// Non-empty id/URL fields the red media fixtures rely on.
const MEDIA_SIGNING_NON_EMPTY: [(&str, &str); 3] = [
    ("MediaSignRequest", "mediaId"),
    ("MediaSignResponse", "kid"),
    ("MediaSignResponse", "url"),
];

/// The feed `$defs` objects and their field allowlists, sorted; every field is required.
const FEED_OBJECT_FIELDS: [(&str, &[&str]); 5] = [
    ("CreatePostResponse", &["content", "createdAt", "postUuid"]),
    (
        "FeedPageDto",
        &["expiresAt", "generatedAt", "hasMore", "items", "nextCursor"],
    ),
    (
        "FeedPostDto",
        &[
            "authorAccountBlocked",
            "authorAvatarUuid",
            "authorDisplayName",
            "authorUserUuid",
            "authorUsername",
            "commentsCount",
            "communityAvatarUuid",
            "communityId",
            "communityName",
            "communitySlug",
            "content",
            "createdAt",
            "followedReposts",
            "hasCommented",
            "imageUuids",
            "liked",
            "likesCount",
            "postUuid",
            "reposted",
            "repostsCount",
            "video",
            "viewsCount",
        ],
    ),
    (
        "FollowedReposterDto",
        &[
            "accountBlocked",
            "avatarUuid",
            "displayName",
            "userUuid",
            "username",
        ],
    ),
    (
        "PostVideoDto",
        &["durationMs", "height", "status", "videoUuid", "width"],
    ),
];
/// Fields of the optional request DTO; none of them is required.
const FEED_REQUEST_FIELDS: [&str; 2] = ["communityId", "content"];
const FEED_ENUMS: [(&str, &[&str]); 1] = [("PostVideoStatus", &["processing", "ready", "failed"])];
/// Non-negative integer counters, the same fields travel to the TypeScript client.
const FEED_COUNTERS: [(&str, &str); 7] = [
    ("FeedPostDto", "commentsCount"),
    ("FeedPostDto", "likesCount"),
    ("FeedPostDto", "repostsCount"),
    ("FeedPostDto", "viewsCount"),
    ("PostVideoDto", "width"),
    ("PostVideoDto", "height"),
    ("PostVideoDto", "durationMs"),
];
/// The communities `$defs` objects and their field allowlists, sorted; every field is required.
const COMMUNITIES_OBJECT_FIELDS: [(&str, &[&str]); 3] = [
    (
        "CommunityCardDto",
        &["avatarUuid", "communityId", "memberCount", "name", "slug"],
    ),
    (
        "CommunityProfileDto",
        &[
            "avatarUuid",
            "communityId",
            "isPrivate",
            "memberCount",
            "name",
            "role",
            "slug",
        ],
    ),
    (
        "RecommendedCommunitiesDto",
        &["expiresAt", "generatedAt", "items"],
    ),
];
/// Fields that carry an explicit `null` on the wire (`architecture.md` §4.3).
const COMMUNITIES_NULLABLE: [(&str, &str); 4] = [
    ("CommunityCardDto", "avatarUuid"),
    ("CommunityProfileDto", "avatarUuid"),
    ("CommunityProfileDto", "isPrivate"),
    ("CommunityProfileDto", "role"),
];
/// The communities counters; they are unsigned on the wire.
const COMMUNITIES_COUNTERS: [(&str, &str); 2] = [
    ("CommunityCardDto", "memberCount"),
    ("CommunityProfileDto", "memberCount"),
];
/// The music `$defs` objects and their field allowlists; optional fields are absent, never null.
const MUSIC_OBJECT_FIELDS: [(&str, &[&str]); 10] = [
    (
        "MusicArtistDto",
        &[
            "artistUuid",
            "createdByUserUuid",
            "displayName",
            "hasCoverImage",
            "linkedUserUuid",
            "tracksCount",
        ],
    ),
    ("MusicGenreCatalogDto", &["genres"]),
    ("MusicGenreCollectionDto", &["id", "title", "tracks"]),
    (
        "MusicGenreDto",
        &["description", "id", "subgenres", "title", "trackCount"],
    ),
    (
        "MusicGenrePageDto",
        &["activeSubgenre", "collections", "genre"],
    ),
    (
        "MusicPlaylistDetailDto",
        &[
            "canDelete",
            "coverColorId",
            "id",
            "kind",
            "title",
            "trackCount",
            "tracks",
            "variant",
        ],
    ),
    (
        "MusicSubgenreDto",
        &["description", "id", "title", "trackCount"],
    ),
    (
        "MusicTrackDto",
        &[
            "artistCredits",
            "artistDisplay",
            "coverColorId",
            "createdAt",
            "durationMs",
            "genreId",
            "hasCoverImage",
            "licenseId",
            "publishedAt",
            "scope",
            "tags",
            "title",
            "trackKindId",
            "trackUuid",
        ],
    ),
    (
        "PagedMusicTracksDto",
        &["page", "pageSize", "totalCount", "tracks"],
    ),
    (
        "TrackArtistCreditDto",
        &["artistUuid", "displayName", "joinerBefore"],
    ),
];
/// Music optional fields: absent from `required` and from the wire when `None`.
const MUSIC_OPTIONAL: [(&str, &str); 11] = [
    ("MusicArtistDto", "linkedUserUuid"),
    ("MusicGenreDto", "description"),
    ("MusicGenrePageDto", "activeSubgenre"),
    ("MusicPlaylistDetailDto", "coverColorId"),
    ("MusicSubgenreDto", "description"),
    ("MusicTrackDto", "coverColorId"),
    ("MusicTrackDto", "genreId"),
    ("MusicTrackDto", "licenseId"),
    ("MusicTrackDto", "publishedAt"),
    ("MusicTrackDto", "tags"),
    ("MusicTrackDto", "trackKindId"),
];
/// Music counters and durations; they are unsigned on the wire.
const MUSIC_COUNTERS: [(&str, &str); 6] = [
    ("MusicArtistDto", "tracksCount"),
    ("MusicGenreDto", "trackCount"),
    ("MusicSubgenreDto", "trackCount"),
    ("MusicTrackDto", "durationMs"),
    ("PagedMusicTracksDto", "pageSize"),
    ("PagedMusicTracksDto", "totalCount"),
];
/// The chat `$defs` objects and their field allowlists; every field is required.
const MESSAGING_CHAT_OBJECT_FIELDS: [(&str, &[&str]); 10] = [
    (
        "ConversationListItemDto",
        &[
            "conversationUuid",
            "lastMessageAt",
            "lastMessageContent",
            "lastMessageEncryptedForMe",
            "lastMessageIsFromMe",
            "lastMessageIsRead",
            "otherAvatarUuid",
            "otherDisplayName",
            "otherUserIsOnline",
            "otherUserLastSeenAt",
            "otherUserUuid",
            "otherUsername",
            "unreadCount",
        ],
    ),
    ("ConversationsPageDto", &["hasMore", "items", "nextCursor"]),
    (
        "MessageItemDto",
        &[
            "content",
            "createdAt",
            "encryptedForMe",
            "frankTagBase64Url",
            "imageAssetUuids",
            "isFromMe",
            "isRead",
            "messageUuid",
            "senderUserUuid",
            "serverFrankReceipt",
            "videoAssetUuids",
            "voiceAssetUuids",
        ],
    ),
    ("MessagesPageDto", &["hasMore", "items", "nextCursor"]),
    (
        "PostConversationMessageRequest",
        &[
            "encryptedForReceiver",
            "encryptedForSender",
            "imageAssetUuids",
            "videoAssetUuids",
            "voiceAssetUuids",
        ],
    ),
    (
        "SendMessageResultDto",
        &["createdAt", "encryptedForMe", "messageUuid"],
    ),
    (
        "ServerFrankReceiptDto",
        &[
            "serverFrankingKeyId",
            "serverReceivedAt",
            "signatureBase64Url",
        ],
    ),
    (
        "UploadImageAssetResultDto",
        &["contentType", "imageAssetUuid"],
    ),
    (
        "UploadVideoAssetResultDto",
        &["contentType", "videoAssetUuid"],
    ),
    (
        "UploadVoiceAssetResultDto",
        &["contentType", "durationMs", "voiceAssetUuid"],
    ),
];
/// Chat fields that carry an explicit `null` on the wire (`architecture.md` §4.3).
const MESSAGING_CHAT_NULLABLE: [(&str, &str); 10] = [
    ("ConversationListItemDto", "lastMessageContent"),
    ("ConversationListItemDto", "lastMessageEncryptedForMe"),
    ("ConversationListItemDto", "otherAvatarUuid"),
    ("ConversationListItemDto", "otherUserLastSeenAt"),
    ("ConversationsPageDto", "nextCursor"),
    ("MessageItemDto", "content"),
    ("MessageItemDto", "encryptedForMe"),
    ("MessageItemDto", "frankTagBase64Url"),
    ("MessageItemDto", "serverFrankReceipt"),
    ("MessagesPageDto", "nextCursor"),
];
/// The only chat counter; it is unsigned on the wire.
const MESSAGING_CHAT_COUNTERS: [(&str, &str); 1] = [("ConversationListItemDto", "unreadCount")];
/// Attachment arrays that are plain string lists, not DTO references.
const MESSAGING_CHAT_STRING_ARRAYS: [(&str, &str); 6] = [
    ("MessageItemDto", "imageAssetUuids"),
    ("MessageItemDto", "videoAssetUuids"),
    ("MessageItemDto", "voiceAssetUuids"),
    ("PostConversationMessageRequest", "imageAssetUuids"),
    ("PostConversationMessageRequest", "videoAssetUuids"),
    ("PostConversationMessageRequest", "voiceAssetUuids"),
];
/// The notification inbox `$defs` objects and their field allowlists; every field is required.
const NOTIFICATIONS_OBJECT_FIELDS: [(&str, &[&str]); 3] = [
    (
        "NotificationItemDto",
        &[
            "category",
            "commentUuid",
            "createdAt",
            "isRead",
            "notificationUuid",
            "postUuid",
            "text",
            "type",
        ],
    ),
    ("NotificationsUnreadDto", &["unreadCount"]),
    ("NotificationsPageDto", &["items", "unreadCount"]),
];
/// Notification fields that carry an explicit `null` on the wire.
const NOTIFICATIONS_NULLABLE: [(&str, &str); 2] = [
    ("NotificationItemDto", "postUuid"),
    ("NotificationItemDto", "commentUuid"),
];
/// Unsigned notification counters.
const NOTIFICATIONS_COUNTERS: [(&str, &str); 2] = [
    ("NotificationsUnreadDto", "unreadCount"),
    ("NotificationsPageDto", "unreadCount"),
];
/// Fields that carry an explicit `null` on the wire (`architecture.md` §4.3).
const FEED_NULLABLE: [(&str, &str); 9] = [
    ("FeedPageDto", "nextCursor"),
    ("FeedPostDto", "authorAvatarUuid"),
    ("FeedPostDto", "communityId"),
    ("FeedPostDto", "communityName"),
    ("FeedPostDto", "communitySlug"),
    ("FeedPostDto", "communityAvatarUuid"),
    ("FeedPostDto", "video"),
    ("FeedPostDto", "followedReposts"),
    ("FollowedReposterDto", "avatarUuid"),
];

/// The only dialect the contract artifacts are written in.
const DRAFT_2020_12: &str = "https://json-schema.org/draft/2020-12/schema";

/// Instance types of JSON Schema 2020-12 §4.2.1.
const INSTANCE_TYPES: [&str; 7] = [
    "null", "boolean", "object", "array", "number", "string", "integer",
];

/// One file owned by the generator.
pub struct GeneratedFile {
    /// Path relative to the repository root.
    pub path: &'static str,
    /// Exact contents written to `path`.
    pub contents: String,
}

/// Repository root, derived from this crate's location (`backend/crates/<crate>`).
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// Read a repository-relative JSON document.
pub fn read_json(relative_path: &str) -> Result<Value> {
    let text = fs::read_to_string(repo_root().join(relative_path))
        .with_context(|| format!("{relative_path}: cannot be read"))?;
    serde_json::from_str(&text).with_context(|| format!("{relative_path}: not valid JSON"))
}

/// Parse and validate a `bridge_abi_version` envelope.
///
/// The generated type enforces the schema: both fields are required, unknown fields are
/// rejected, `bridge_abi_version` cannot be `0` (`NonZeroU32`) and `ui_build_id` cannot be
/// empty (newtype carrying `minLength`). The check here covers what a generated `serde` impl
/// cannot state on its own: the envelope round-trips without losing a field.
pub fn bridge_abi_version(value: &Value) -> Result<BridgeAbiVersion> {
    let envelope: BridgeAbiVersion = serde_json::from_value(value.clone())
        .context("bridge_abi_version: envelope rejected by the generated type")?;
    let round_trip = serde_json::to_value(&envelope)
        .context("bridge_abi_version: envelope is not serializable")?;
    if round_trip != *value {
        bail!("bridge_abi_version: envelope does not round-trip through the generated type");
    }
    Ok(envelope)
}

/// `contract-schema` job.
pub fn check() -> Result<()> {
    let root = repo_root();
    let mut schema_files = Vec::new();
    collect_schemas(&root.join(CONTRACTS_DIR), &mut schema_files)?;
    let mut bridge_schema = None;
    let mut bridge_contract_schema = None;
    let mut shell_schema = None;
    let mut bff_schema = None;
    let mut auth_schema = None;
    let mut epoch_check_schema = None;
    let mut media_signing_schema = None;
    let mut feed_schema = None;
    let mut communities_schema = None;
    let mut music_schema = None;
    let mut messaging_chat_schema = None;
    let mut notifications_schema = None;

    let checked_in = [
        BRIDGE_ABI_VERSION_SCHEMA,
        BRIDGE_SCHEMA,
        FSCP_CONTRACTS_SCHEMA,
        SHELL_SCHEMA,
        BFF_SCHEMA,
        AUTH_SCHEMA,
        EPOCH_CHECK_SCHEMA,
        MEDIA_SIGNING_SCHEMA,
        FEED_SCHEMA,
        COMMUNITIES_SCHEMA,
        MUSIC_SCHEMA,
        MESSAGING_CHAT_SCHEMA,
        NOTIFICATIONS_SCHEMA,
    ];
    let relative = schema_files
        .iter()
        .map(|path| {
            path.strip_prefix(&root)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect::<Vec<_>>();
    for expected in checked_in {
        if !relative.iter().any(|found| found == expected) {
            bail!("{expected}: contract artifact is missing");
        }
    }
    for (path, name) in schema_files.iter().zip(&relative) {
        let text = fs::read_to_string(path).with_context(|| format!("{name}: cannot be read"))?;
        let schema: Value =
            serde_json::from_str(&text).with_context(|| format!("{name}: not valid JSON"))?;
        validate_schema_document(name, &schema)?;
        if name == BRIDGE_ABI_VERSION_SCHEMA {
            bridge_schema = Some(schema);
        } else if name == BRIDGE_SCHEMA {
            bridge_contract_schema = Some(schema);
        } else if name == SHELL_SCHEMA {
            shell_schema = Some(schema);
        } else if name == BFF_SCHEMA {
            bff_schema = Some(schema);
        } else if name == AUTH_SCHEMA {
            auth_schema = Some(schema);
        } else if name == EPOCH_CHECK_SCHEMA {
            epoch_check_schema = Some(schema);
        } else if name == MEDIA_SIGNING_SCHEMA {
            media_signing_schema = Some(schema);
        } else if name == FEED_SCHEMA {
            feed_schema = Some(schema);
        } else if name == COMMUNITIES_SCHEMA {
            communities_schema = Some(schema);
        } else if name == MUSIC_SCHEMA {
            music_schema = Some(schema);
        } else if name == MESSAGING_CHAT_SCHEMA {
            messaging_chat_schema = Some(schema);
        } else if name == NOTIFICATIONS_SCHEMA {
            notifications_schema = Some(schema);
        }
    }
    let bridge_schema =
        bridge_schema.with_context(|| format!("{BRIDGE_ABI_VERSION_SCHEMA}: not validated"))?;
    assert_bridge_envelope_invariants(&bridge_schema)?;
    let bridge_contract_schema =
        bridge_contract_schema.with_context(|| format!("{BRIDGE_SCHEMA}: not validated"))?;
    assert_bridge_contract(&bridge_contract_schema)?;
    let shell_schema = shell_schema.with_context(|| format!("{SHELL_SCHEMA}: not validated"))?;
    assert_shell_contract(&shell_schema)?;
    let bff_schema = bff_schema.with_context(|| format!("{BFF_SCHEMA}: not validated"))?;
    assert_bff_policy(&bff_schema)?;
    let auth_schema = auth_schema.with_context(|| format!("{AUTH_SCHEMA}: not validated"))?;
    assert_auth_contract(&auth_schema)?;
    let epoch_check_schema =
        epoch_check_schema.with_context(|| format!("{EPOCH_CHECK_SCHEMA}: not validated"))?;
    assert_epoch_check(&epoch_check_schema)?;
    let media_signing_schema =
        media_signing_schema.with_context(|| format!("{MEDIA_SIGNING_SCHEMA}: not validated"))?;
    assert_media_signing(&media_signing_schema)?;
    let feed_schema = feed_schema.with_context(|| format!("{FEED_SCHEMA}: not validated"))?;
    assert_feed_contract(&feed_schema)?;
    let communities_schema =
        communities_schema.with_context(|| format!("{COMMUNITIES_SCHEMA}: not validated"))?;
    assert_communities_contract(&communities_schema)?;
    let music_schema = music_schema.with_context(|| format!("{MUSIC_SCHEMA}: not validated"))?;
    assert_music_contract(&music_schema)?;
    let messaging_chat_schema =
        messaging_chat_schema.with_context(|| format!("{MESSAGING_CHAT_SCHEMA}: not validated"))?;
    assert_messaging_chat_contract(&messaging_chat_schema)?;
    let notifications_schema =
        notifications_schema.with_context(|| format!("{NOTIFICATIONS_SCHEMA}: not validated"))?;
    assert_notifications_contract(&notifications_schema)?;
    println!(
        "contract-schema: {} schema document(s) are well-formed 2020-12",
        schema_files.len()
    );

    let green = read_json(BRIDGE_ABI_VERSION_GREEN_FIXTURE)?;
    bridge_abi_version(&green).with_context(|| {
        format!("{BRIDGE_ABI_VERSION_GREEN_FIXTURE}: green fixture must be accepted")
    })?;
    if field_names(&green)? != required_fields(&bridge_schema)? {
        bail!(
            "{BRIDGE_ABI_VERSION_GREEN_FIXTURE}: envelope fields do not match the schema's required fields"
        );
    }

    let red = read_json(BRIDGE_ABI_VERSION_RED_FIXTURE)?;
    if bridge_abi_version(&red).is_ok() {
        bail!(
            "{BRIDGE_ABI_VERSION_RED_FIXTURE}: red fixture was accepted — a below-minimum version or a blank ui_build_id must be rejected"
        );
    }
    println!("contract-schema: bridge_abi_version green fixture accepted, red fixture rejected");

    check_shell_fixtures()?;
    check_bridge_contract_fixtures(&bridge_contract_schema)?;
    check_bff_fixtures()?;
    check_auth_fixtures(&auth_schema)?;
    check_epoch_check_fixtures(&epoch_check_schema)?;
    check_media_signing_fixtures(&media_signing_schema)?;
    check_feed_fixtures(&feed_schema)?;
    check_communities_fixtures(&communities_schema)?;
    check_music_fixtures(&music_schema)?;
    check_messaging_chat_fixtures(&messaging_chat_schema)?;
    check_notifications_fixtures(&notifications_schema)?;
    Ok(())
}

/// The ABI invariants the generated DTO relies on must stay declared by the schema itself:
/// dropping one of them here would leave the codegen enforcing a contract nobody published.
fn assert_bridge_envelope_invariants(schema: &Value) -> Result<()> {
    let object = schema
        .as_object()
        .with_context(|| format!("{BRIDGE_ABI_VERSION_SCHEMA}: root must be an object"))?;
    if object.get("additionalProperties") != Some(&Value::Bool(false)) {
        bail!("{BRIDGE_ABI_VERSION_SCHEMA}: additionalProperties must be false");
    }
    let properties = object
        .get("properties")
        .and_then(Value::as_object)
        .with_context(|| format!("{BRIDGE_ABI_VERSION_SCHEMA}: properties must be an object"))?;
    let version = properties.get("bridge_abi_version").with_context(|| {
        format!("{BRIDGE_ABI_VERSION_SCHEMA}: bridge_abi_version is not declared")
    })?;
    if version.get("format").and_then(Value::as_str) != Some("uint32") {
        bail!("{BRIDGE_ABI_VERSION_SCHEMA}: bridge_abi_version must declare format uint32");
    }
    if version.get("minimum").and_then(Value::as_u64) != Some(1) {
        bail!("{BRIDGE_ABI_VERSION_SCHEMA}: bridge_abi_version must declare minimum 1");
    }
    let ui_build_id = properties
        .get("ui_build_id")
        .with_context(|| format!("{BRIDGE_ABI_VERSION_SCHEMA}: ui_build_id is not declared"))?;
    if ui_build_id.get("minLength").and_then(Value::as_u64) != Some(1) {
        bail!("{BRIDGE_ABI_VERSION_SCHEMA}: ui_build_id must declare minLength 1");
    }
    Ok(())
}

fn field_names(value: &Value) -> Result<Vec<String>> {
    let mut names = value
        .as_object()
        .context("envelope must be an object")?
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    names.sort();
    Ok(names)
}

fn required_fields(schema: &Value) -> Result<Vec<String>> {
    let mut names = schema
        .get("required")
        .and_then(Value::as_array)
        .context("schema must declare required fields")?
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .map(str::to_owned)
                .context("required entries must be strings")
        })
        .collect::<Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}

/// One `$defs` entry of a contract schema.
fn schema_def<'a>(
    source: &str,
    defs: &'a serde_json::Map<String, Value>,
    name: &str,
) -> Result<&'a Value> {
    defs.get(name)
        .with_context(|| format!("{source}: $defs.{name} is missing"))
}

fn sorted_object_keys(object: &serde_json::Map<String, Value>) -> Vec<String> {
    let mut names = object.keys().cloned().collect::<Vec<_>>();
    names.sort();
    names
}

fn defs_of<'a>(source: &str, schema: &'a Value) -> Result<&'a serde_json::Map<String, Value>> {
    schema
        .get("$defs")
        .and_then(Value::as_object)
        .with_context(|| format!("{source}: $defs must be an object"))
}

/// The bridge command/event contract stays a closed, additive surface: object DTOs are closed
/// with explicit nulls, enums are closed, counters are JS-safe `uint64` and the snapshot
/// request names its kinds (`ffi_abi.md` §1-§4, ADR-22). Version 2 adds the async FSCP commands
/// and the host transport seam, version 3 the local material lifecycle, version 5 the
/// device-bundle read surface, version 6 the safety-number v2 and exact-wire send-retry
/// surface, version 6 the safety-number v2 and exact-wire send-retry
/// surfaces, version 7 the device-approval signing surface, version 9 the D2D recovery
/// envelope apply surface, version 11 the active-device D2D target/recovery source
/// surface and version 12 the password-bound bootstrap, key-backup restore and passphrase
/// rotation surface, version 13 the per-request device proof signing surface, version 14 the
/// per-request device proof fields of the host transport request and version 15 the token-free
/// session/auth and authenticated API proxy surface, without touching an earlier kind, field or
/// layout.
fn assert_bridge_contract(schema: &Value) -> Result<()> {
    if schema.get("x-bridge-version").and_then(Value::as_u64) != Some(15) {
        bail!("{BRIDGE_SCHEMA}: x-bridge-version must be 15");
    }
    let defs = defs_of(BRIDGE_SCHEMA, schema)?;
    let mut inventory = BRIDGE_OBJECT_FIELDS
        .iter()
        .map(|(name, _)| *name)
        .chain(BRIDGE_ENUMS.iter().map(|(name, _)| *name))
        .collect::<Vec<_>>();
    inventory.sort_unstable();
    assert_defs_inventory(BRIDGE_SCHEMA, defs, &inventory)?;

    for (name, fields) in BRIDGE_OBJECT_FIELDS {
        assert_object_definition(BRIDGE_SCHEMA, defs, name)?;
        assert_closed_properties(BRIDGE_SCHEMA, defs, name, fields)?;
        assert_required_set(BRIDGE_SCHEMA, defs, name, fields)?;
        if name == "BridgeHandshake" {
            continue;
        }
        for field in fields {
            assert_camel_case(BRIDGE_SCHEMA, name, field)?;
        }
    }
    for (name, values) in BRIDGE_ENUMS {
        let definition = schema_def(BRIDGE_SCHEMA, defs, name)?;
        if definition.get("type").and_then(Value::as_str) != Some("string") {
            bail!("{BRIDGE_SCHEMA}: $defs.{name} must be a string enum");
        }
        let declared = definition
            .get("enum")
            .and_then(Value::as_array)
            .with_context(|| format!("{BRIDGE_SCHEMA}: $defs.{name}.enum must be an array"))?
            .iter()
            .map(|value| {
                value.as_str().map(str::to_owned).with_context(|| {
                    format!("{BRIDGE_SCHEMA}: $defs.{name}.enum entries must be strings")
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let expected = values
            .iter()
            .map(|value| (*value).to_owned())
            .collect::<Vec<_>>();
        if declared != expected {
            bail!(
                "{BRIDGE_SCHEMA}: $defs.{name}.enum drifted: expected {expected:?}, found {declared:?}"
            );
        }
    }
    for (name, field) in BRIDGE_COUNTERS {
        let counter = property_of(BRIDGE_SCHEMA, defs, name, field)?;
        if counter.get("format").and_then(Value::as_str) != Some("uint64") {
            bail!("{BRIDGE_SCHEMA}: $defs.{name}.{field} must declare format uint64");
        }
        if counter.get("minimum").and_then(Value::as_u64) != Some(0) {
            bail!("{BRIDGE_SCHEMA}: $defs.{name}.{field} must declare minimum 0");
        }
        if counter.get("maximum").and_then(Value::as_u64) != Some(JS_SAFE_INTEGER) {
            bail!("{BRIDGE_SCHEMA}: $defs.{name}.{field} must declare maximum {JS_SAFE_INTEGER}");
        }
    }
    let version = property_of(BRIDGE_SCHEMA, defs, "BridgeHandshake", "bridge_abi_version")?;
    if version.get("type").and_then(Value::as_str) != Some("integer")
        || version.get("format").and_then(Value::as_str) != Some("uint32")
        || version.get("minimum").and_then(Value::as_u64) != Some(1)
    {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.BridgeHandshake.bridge_abi_version must be a uint32 >= 1 (published envelope)"
        );
    }
    let status = property_of(BRIDGE_SCHEMA, defs, "SessionStateDto", "status")?;
    if status.get("$ref").and_then(Value::as_str) != Some("#/$defs/BridgeSessionStatus") {
        bail!("{BRIDGE_SCHEMA}: $defs.SessionStateDto.status must reference BridgeSessionStatus");
    }
    let kinds = property_of(BRIDGE_SCHEMA, defs, "StateSnapshotRequest", "kinds")?;
    if kinds.get("type").and_then(Value::as_str) != Some("array") {
        bail!("{BRIDGE_SCHEMA}: $defs.StateSnapshotRequest.kinds must be an array");
    }
    if kinds
        .get("items")
        .and_then(|items| items.get("$ref"))
        .and_then(Value::as_str)
        != Some("#/$defs/BridgeStateKind")
    {
        bail!("{BRIDGE_SCHEMA}: $defs.StateSnapshotRequest.kinds must reference BridgeStateKind");
    }
    if kinds.get("minItems").and_then(Value::as_u64) != Some(1)
        || kinds.get("maxItems").and_then(Value::as_u64) != Some(8)
        || kinds.get("uniqueItems") != Some(&Value::Bool(true))
    {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.StateSnapshotRequest.kinds must declare minItems 1, maxItems 8 and uniqueItems true"
        );
    }
    let session_state = property_of(BRIDGE_SCHEMA, defs, "StateSnapshotDto", "sessionState")?;
    let any_of = session_state
        .get("anyOf")
        .and_then(Value::as_array)
        .with_context(|| {
            format!("{BRIDGE_SCHEMA}: $defs.StateSnapshotDto.sessionState must be an anyOf")
        })?;
    let references_session = any_of
        .iter()
        .any(|entry| entry.get("$ref").and_then(Value::as_str) == Some("#/$defs/SessionStateDto"));
    let allows_null = any_of
        .iter()
        .any(|entry| entry.get("type").and_then(Value::as_str) == Some("null"));
    if !references_session || !allows_null {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.StateSnapshotDto.sessionState must allow SessionStateDto or null"
        );
    }
    assert_bridge_async_surface(defs)?;
    assert_bridge_bootstrap_surface(defs)?;
    assert_bridge_v2_surface(defs)?;
    assert_bridge_device_bundles(defs)?;
    assert_bridge_safety_and_retry(defs)?;
    assert_bridge_device_approval(defs)?;
    assert_bridge_device_proof(defs)?;
    assert_bridge_d2d_recovery(defs)?;
    assert_bridge_d2d_source(defs)?;
    assert_bridge_backup_surface(defs)?;
    assert_bridge_session_and_api_surface(defs)?;
    Ok(())
}

/// The mobile-first v2 epoch bootstrap surface: the request carries the genesis device ids and
/// no secret-shaped field, the one-time pre-key pool keeps the §3.3 cap and the outcome allows
/// the two closed statuses with nullable epoch id and refusal code (`ffi_abi.md` §2.4).
fn assert_bridge_bootstrap_surface(defs: &serde_json::Map<String, Value>) -> Result<()> {
    let pre_keys = property_of(
        BRIDGE_SCHEMA,
        defs,
        "FscpV2BootstrapEpochRequest",
        "oneTimePreKeyIds",
    )?;
    if pre_keys.get("type").and_then(Value::as_str) != Some("array")
        || pre_keys.get("maxItems").and_then(Value::as_u64) != Some(48)
        || pre_keys.get("uniqueItems") != Some(&Value::Bool(true))
        || pre_keys
            .get("items")
            .and_then(|items| items.get("type"))
            .and_then(Value::as_str)
            != Some("string")
    {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2BootstrapEpochRequest.oneTimePreKeyIds must be a unique string array capped at 48"
        );
    }
    let status = property_of(BRIDGE_SCHEMA, defs, "FscpV2BootstrapOutcomeDto", "status")?;
    if status.get("$ref").and_then(Value::as_str) != Some("#/$defs/FscpV2BootstrapStatus") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2BootstrapOutcomeDto.status must reference FscpV2BootstrapStatus"
        );
    }
    let code = property_of(BRIDGE_SCHEMA, defs, "FscpV2BootstrapOutcomeDto", "code")?;
    if !declares_null(code) || !refers_to(code, "FscpV2BootstrapOutcomeCode") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2BootstrapOutcomeDto.code must allow FscpV2BootstrapOutcomeCode or null"
        );
    }
    let epoch = property_of(
        BRIDGE_SCHEMA,
        defs,
        "FscpV2BootstrapOutcomeDto",
        "newKeyEpochId",
    )?;
    if !declares_nullable_string(epoch) {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2BootstrapOutcomeDto.newKeyEpochId must be a string or null"
        );
    }
    for (name, field) in [
        ("FscpV2BootstrapEpochRequest", "ownerUserUuid"),
        ("FscpV2BootstrapOutcomeDto", "ownerUserUuid"),
    ] {
        let property = property_of(BRIDGE_SCHEMA, defs, name, field)?;
        if property.get("type").and_then(Value::as_str) != Some("string") {
            bail!("{BRIDGE_SCHEMA}: $defs.{name}.{field} must be a string");
        }
    }
    Ok(())
}

/// The FCS-2 directed-session surface (`FCS2-5b`): every handshake is the one closed
/// `FscpV2HandshakeDto`, the receive verdict is a closed enum, the plaintext travels as a JSON
/// object and the one-time pre-key pool keeps the §3.3 cap.
fn assert_bridge_v2_surface(defs: &serde_json::Map<String, Value>) -> Result<()> {
    let handshake = property_of(
        BRIDGE_SCHEMA,
        defs,
        "FscpV2EstablishInboundRequest",
        "handshake",
    )?;
    if handshake.get("$ref").and_then(Value::as_str) != Some("#/$defs/FscpV2HandshakeDto") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2EstablishInboundRequest.handshake must reference FscpV2HandshakeDto"
        );
    }
    for (name, field) in [
        ("FscpV2SendRecipientDto", "handshake"),
        ("FscpV2SessionDto", "handshake"),
    ] {
        let property = property_of(BRIDGE_SCHEMA, defs, name, field)?;
        if !declares_null(property) || !refers_to(property, "FscpV2HandshakeDto") {
            bail!("{BRIDGE_SCHEMA}: $defs.{name}.{field} must allow FscpV2HandshakeDto or null");
        }
    }
    let plaintext = property_of(BRIDGE_SCHEMA, defs, "FscpV2SendDmRequest", "plaintext")?;
    if plaintext.get("type").and_then(Value::as_str) != Some("object") {
        bail!("{BRIDGE_SCHEMA}: $defs.FscpV2SendDmRequest.plaintext must be a JSON object");
    }
    let status = property_of(
        BRIDGE_SCHEMA,
        defs,
        "FscpV2ReceiveDmRequest",
        "senderDeviceStatus",
    )?;
    if status.get("$ref").and_then(Value::as_str) != Some("#/$defs/FscpV2SenderDeviceStatus") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2ReceiveDmRequest.senderDeviceStatus must reference FscpV2SenderDeviceStatus"
        );
    }
    let outcome = property_of(BRIDGE_SCHEMA, defs, "FscpV2ReceivedDto", "outcome")?;
    if outcome.get("$ref").and_then(Value::as_str) != Some("#/$defs/FscpV2ReceiveOutcome") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2ReceivedDto.outcome must reference FscpV2ReceiveOutcome"
        );
    }
    let verdict = property_of(BRIDGE_SCHEMA, defs, "FscpV2ReceivedDto", "identityVerdict")?;
    if !declares_null(verdict) || !refers_to(verdict, "FscpV2IdentityBindingVerdict") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2ReceivedDto.identityVerdict must allow FscpV2IdentityBindingVerdict or null"
        );
    }
    let sender_identity = property_of(BRIDGE_SCHEMA, defs, "FscpV2ReceivedDto", "senderIdentity")?;
    if !declares_null(sender_identity) || !refers_to(sender_identity, "FscpV2SafetyIdentityDto") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2ReceivedDto.senderIdentity must allow FscpV2SafetyIdentityDto or null"
        );
    }
    let pre_keys = property_of(
        BRIDGE_SCHEMA,
        defs,
        "FscpV2MaterialEnsureRequest",
        "oneTimePreKeyIds",
    )?;
    if pre_keys.get("maxItems").and_then(Value::as_u64) != Some(48) {
        bail!("{BRIDGE_SCHEMA}: $defs.FscpV2MaterialEnsureRequest.oneTimePreKeyIds must cap at 48");
    }
    Ok(())
}

/// The device-bundle read surface (`FCS2-5b`): both §3.2 bundles travel as public JSON
/// objects and stay non-nullable, so a later edit cannot degrade them into opaque strings.
fn assert_bridge_device_bundles(defs: &serde_json::Map<String, Value>) -> Result<()> {
    for field in ["pendingBundle", "activeBundle"] {
        let bundle = property_of(BRIDGE_SCHEMA, defs, "FscpV2DeviceBundlesDto", field)?;
        if bundle.get("type").and_then(Value::as_str) != Some("object") || declares_null(bundle) {
            bail!(
                "{BRIDGE_SCHEMA}: $defs.FscpV2DeviceBundlesDto.{field} must be a non-nullable JSON object"
            );
        }
    }
    Ok(())
}

/// The safety-number v2 and exact-wire send-retry surfaces (`FCS2-5b`): the safety request
/// carries two identity objects, the safety number stays the 128-hex SHA-512 form, and the
/// retry DTO keeps `wire`/`newMessageUuid`/`code` explicitly nullable so an absent value is
/// never confused with an absent field (`ffi_abi.md` §2.4, `fscp_v2.md` §7.16a/§9).
fn assert_bridge_safety_and_retry(defs: &serde_json::Map<String, Value>) -> Result<()> {
    for field in ["first", "second"] {
        let identity = property_of(BRIDGE_SCHEMA, defs, "FscpV2SafetyNumberRequest", field)?;
        if identity.get("$ref").and_then(Value::as_str) != Some("#/$defs/FscpV2SafetyIdentityDto") {
            bail!(
                "{BRIDGE_SCHEMA}: $defs.FscpV2SafetyNumberRequest.{field} must reference FscpV2SafetyIdentityDto"
            );
        }
    }
    let safety_number = property_of(BRIDGE_SCHEMA, defs, "FscpV2SafetyNumberDto", "safetyNumber")?;
    if safety_number.get("type").and_then(Value::as_str) != Some("string")
        || safety_number.get("minLength").and_then(Value::as_u64) != Some(128)
        || safety_number.get("maxLength").and_then(Value::as_u64) != Some(128)
        || safety_number.get("pattern").and_then(Value::as_str) != Some("^[0-9a-f]{128}$")
    {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2SafetyNumberDto.safetyNumber must be the 128-character lowercase hex form"
        );
    }
    let outcome = property_of(BRIDGE_SCHEMA, defs, "FscpV2SendRetryRequest", "outcome")?;
    if outcome.get("$ref").and_then(Value::as_str) != Some("#/$defs/FscpV2SendAttemptOutcome") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2SendRetryRequest.outcome must reference FscpV2SendAttemptOutcome"
        );
    }
    let action = property_of(BRIDGE_SCHEMA, defs, "FscpV2SendRetryDto", "action")?;
    if action.get("$ref").and_then(Value::as_str) != Some("#/$defs/FscpV2SendRetryAction") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2SendRetryDto.action must reference FscpV2SendRetryAction"
        );
    }
    for field in ["newMessageUuid", "wire", "code"] {
        let property = property_of(BRIDGE_SCHEMA, defs, "FscpV2SendRetryDto", field)?;
        if !declares_nullable_string(property) {
            bail!("{BRIDGE_SCHEMA}: $defs.FscpV2SendRetryDto.{field} must be a string or null");
        }
    }
    Ok(())
}

/// The device-approval signing surface (`FCS2-5b`, ADR-27): the approver status is the closed
/// kernel vocabulary, both new-device signing keys travel as non-nullable public halves, and no
/// private key, passphrase or backup plaintext may name a field (`ffi_abi.md` §2.4,
/// `fscp_v2.md` §3.4).
fn assert_bridge_device_approval(defs: &serde_json::Map<String, Value>) -> Result<()> {
    let status = property_of(
        BRIDGE_SCHEMA,
        defs,
        "FscpV2SignDeviceApprovalRequest",
        "approvingDeviceStatus",
    )?;
    if status.get("$ref").and_then(Value::as_str) != Some("#/$defs/FscpV2DeviceApproverStatus") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2SignDeviceApprovalRequest.approvingDeviceStatus must reference FscpV2DeviceApproverStatus"
        );
    }
    for (name, field) in [
        (
            "FscpV2SignDeviceApprovalRequest",
            "newDeviceSigningEd25519PublicKeyBase64Url",
        ),
        (
            "FscpV2SignDeviceApprovalRequest",
            "newDeviceSigningMlDsa65PublicKeyBase64Url",
        ),
        ("FscpV2DeviceApprovalDto", "approvalSignatureBase64Url"),
        (
            "FscpV2DeviceApprovalDto",
            "approvalMlDsa65SignatureBase64Url",
        ),
    ] {
        let property = property_of(BRIDGE_SCHEMA, defs, name, field)?;
        if property.get("type").and_then(Value::as_str) != Some("string") || declares_null(property)
        {
            bail!("{BRIDGE_SCHEMA}: $defs.{name}.{field} must be a non-nullable base64url string");
        }
    }
    for name in ["FscpV2SignDeviceApprovalRequest", "FscpV2DeviceApprovalDto"] {
        let definition = schema_def(BRIDGE_SCHEMA, defs, name)?;
        let properties = definition
            .get("properties")
            .and_then(Value::as_object)
            .with_context(|| {
                format!("{BRIDGE_SCHEMA}: $defs.{name}.properties must be an object")
            })?;
        for field in properties.keys() {
            let lower = field.to_ascii_lowercase();
            if lower.contains("private") || lower.contains("passphrase") || lower.contains("backup")
            {
                bail!(
                    "{BRIDGE_SCHEMA}: $defs.{name}.{field} must not carry private key material, a passphrase or backup plaintext (ffi_abi.md §6)"
                );
            }
        }
    }
    Ok(())
}

/// The per-request device proof signing surface (bridge v13): the request names the owner,
/// uppercase method and exact pathAndQuery only, and the event carries the signing device,
/// signed timestamp/nonce and both base64url signature halves; no private key may name a field
/// (`ffi_abi.md` §2.4, `fscp_v2.md` §3.4).
fn assert_bridge_device_proof(defs: &serde_json::Map<String, Value>) -> Result<()> {
    for field in ["method", "ownerUserUuid", "pathAndQuery"] {
        let property = property_of(BRIDGE_SCHEMA, defs, "FscpV2SignDeviceProofRequest", field)?;
        if property.get("type").and_then(Value::as_str) != Some("string") || declares_null(property)
        {
            bail!(
                "{BRIDGE_SCHEMA}: $defs.FscpV2SignDeviceProofRequest.{field} must be a non-nullable string"
            );
        }
    }
    for field in [
        "deviceUuid",
        "nonceBase64Url",
        "ed25519SignatureBase64Url",
        "mlDsa65SignatureBase64Url",
    ] {
        let property = property_of(BRIDGE_SCHEMA, defs, "FscpV2DeviceProofDto", field)?;
        if property.get("type").and_then(Value::as_str) != Some("string") || declares_null(property)
        {
            bail!(
                "{BRIDGE_SCHEMA}: $defs.FscpV2DeviceProofDto.{field} must be a non-nullable string"
            );
        }
    }
    let timestamp = property_of(
        BRIDGE_SCHEMA,
        defs,
        "FscpV2DeviceProofDto",
        "timestampUnixSeconds",
    )?;
    if timestamp.get("type").and_then(Value::as_str) != Some("integer")
        || timestamp.get("format").and_then(Value::as_str) != Some("int64")
        || timestamp.get("minimum").and_then(Value::as_u64) != Some(0)
        || timestamp.get("maximum").and_then(Value::as_u64) != Some(JS_SAFE_INTEGER)
    {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2DeviceProofDto.timestampUnixSeconds must be non-negative Unix seconds inside the JS safe-integer range"
        );
    }
    for name in ["FscpV2SignDeviceProofRequest", "FscpV2DeviceProofDto"] {
        let definition = schema_def(BRIDGE_SCHEMA, defs, name)?;
        let properties = definition
            .get("properties")
            .and_then(Value::as_object)
            .with_context(|| {
                format!("{BRIDGE_SCHEMA}: $defs.{name}.properties must be an object")
            })?;
        for field in properties.keys() {
            let lower = field.to_ascii_lowercase();
            if lower.contains("private") || lower.contains("passphrase") || lower.contains("backup")
            {
                bail!(
                    "{BRIDGE_SCHEMA}: $defs.{name}.{field} must not carry private key material, a passphrase or backup plaintext (ffi_abi.md §6)"
                );
            }
        }
    }
    Ok(())
}

/// The D2D recovery envelope apply surface (`FCS2-3b`): the sealed envelope and the verified
/// public source bundle travel as non-nullable JSON objects, the expiry is non-negative Unix
/// seconds and the result carries only the server-visible recovery id and applied epoch count
/// (`ffi_abi.md` §2.4, `fscp_v2.md` §17).
fn assert_bridge_d2d_recovery(defs: &serde_json::Map<String, Value>) -> Result<()> {
    for (name, field) in [
        ("FscpV2ApplyD2dEnvelopeRequest", "envelope"),
        ("FscpV2ApplyD2dEnvelopeRequest", "sourceBundle"),
    ] {
        let property = property_of(BRIDGE_SCHEMA, defs, name, field)?;
        if property.get("type").and_then(Value::as_str) != Some("object") || declares_null(property)
        {
            bail!("{BRIDGE_SCHEMA}: $defs.{name}.{field} must be a non-nullable JSON object");
        }
    }
    let expiry = property_of(
        BRIDGE_SCHEMA,
        defs,
        "FscpV2ApplyD2dEnvelopeRequest",
        "expiresAtUnixSeconds",
    )?;
    if expiry.get("type").and_then(Value::as_str) != Some("integer")
        || expiry.get("format").and_then(Value::as_str) != Some("int64")
        || expiry.get("minimum").and_then(Value::as_u64) != Some(0)
        || expiry.get("maximum").and_then(Value::as_u64) != Some(JS_SAFE_INTEGER)
    {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2ApplyD2dEnvelopeRequest.expiresAtUnixSeconds must be non-negative Unix seconds inside the JS safe-integer range"
        );
    }
    Ok(())
}

/// The active-device D2D recovery source surface (bridge v11): the target/approver fields
/// travel as public objects with the closed stored-device status vocabulary, the prepared
/// result carries non-empty target ids and the 64-character lowercase hex fingerprint, and
/// the built envelope result carries the exact public envelope object only; the
/// trusted-device approval token is deliberately absent from the bridge request
/// (`ffi_abi.md` §2.4, §6, `fscp_v2.md` §10.4).
fn assert_bridge_d2d_source(defs: &serde_json::Map<String, Value>) -> Result<()> {
    for name in [
        "FscpV2PrepareD2dTargetRequest",
        "FscpV2SendD2dRecoveryRequest",
    ] {
        let status = property_of(BRIDGE_SCHEMA, defs, name, "targetStatus")?;
        if status.get("$ref").and_then(Value::as_str) != Some("#/$defs/FscpV2StoredDeviceStatus") {
            bail!(
                "{BRIDGE_SCHEMA}: $defs.{name}.targetStatus must reference FscpV2StoredDeviceStatus"
            );
        }
        let bundle = property_of(BRIDGE_SCHEMA, defs, name, "targetBundle")?;
        if bundle.get("type").and_then(Value::as_str) != Some("object") || declares_null(bundle) {
            bail!("{BRIDGE_SCHEMA}: $defs.{name}.targetBundle must be a non-nullable JSON object");
        }
        let approve_record = property_of(BRIDGE_SCHEMA, defs, name, "approveRecord")?;
        if !declares_nullable_object(approve_record) {
            bail!("{BRIDGE_SCHEMA}: $defs.{name}.approveRecord must be a JSON object or null");
        }
        let approver_bundle = property_of(BRIDGE_SCHEMA, defs, name, "approverBundle")?;
        if !declares_nullable_object(approver_bundle) {
            bail!("{BRIDGE_SCHEMA}: $defs.{name}.approverBundle must be a JSON object or null");
        }
        let approver_status = property_of(BRIDGE_SCHEMA, defs, name, "approverStatus")?;
        if !declares_null(approver_status)
            || !refers_to(approver_status, "FscpV2StoredDeviceStatus")
        {
            bail!(
                "{BRIDGE_SCHEMA}: $defs.{name}.approverStatus must allow FscpV2StoredDeviceStatus or null"
            );
        }
        for field in [
            "userUuid",
            "keyEpochId",
            "targetDeviceUuid",
            "targetDeviceKeyId",
        ] {
            let property = property_of(BRIDGE_SCHEMA, defs, name, field)?;
            if property.get("type").and_then(Value::as_str) != Some("string")
                || declares_null(property)
            {
                bail!("{BRIDGE_SCHEMA}: $defs.{name}.{field} must be a non-nullable string");
            }
        }
    }
    for field in ["ownerUserUuid", "recoveryRequestId", "confirmationHex"] {
        let property = property_of(BRIDGE_SCHEMA, defs, "FscpV2SendD2dRecoveryRequest", field)?;
        if property.get("type").and_then(Value::as_str) != Some("string") || declares_null(property)
        {
            bail!(
                "{BRIDGE_SCHEMA}: $defs.FscpV2SendD2dRecoveryRequest.{field} must be a non-nullable string"
            );
        }
    }
    let send = schema_def(BRIDGE_SCHEMA, defs, "FscpV2SendD2dRecoveryRequest")?;
    let send_properties = send
        .get("properties")
        .and_then(Value::as_object)
        .with_context(|| {
            format!(
                "{BRIDGE_SCHEMA}: $defs.FscpV2SendD2dRecoveryRequest.properties must be an object"
            )
        })?;
    if send_properties.contains_key("trustedDeviceApprovalToken") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2SendD2dRecoveryRequest must not carry trustedDeviceApprovalToken; the host keeps the token beside the bridge (ffi_abi.md §6)"
        );
    }
    for field in ["deviceUuid", "deviceKeyId"] {
        let property = property_of(BRIDGE_SCHEMA, defs, "FscpV2D2dTargetPreparedDto", field)?;
        if property.get("type").and_then(Value::as_str) != Some("string")
            || property.get("minLength").and_then(Value::as_u64) != Some(1)
            || declares_null(property)
        {
            bail!(
                "{BRIDGE_SCHEMA}: $defs.FscpV2D2dTargetPreparedDto.{field} must be a non-empty string"
            );
        }
    }
    let fingerprint = property_of(
        BRIDGE_SCHEMA,
        defs,
        "FscpV2D2dTargetPreparedDto",
        "fingerprintHex",
    )?;
    if fingerprint.get("type").and_then(Value::as_str) != Some("string")
        || fingerprint.get("minLength").and_then(Value::as_u64) != Some(64)
        || fingerprint.get("maxLength").and_then(Value::as_u64) != Some(64)
        || fingerprint.get("pattern").and_then(Value::as_str) != Some("^[0-9a-f]{64}$")
    {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2D2dTargetPreparedDto.fingerprintHex must be the 64-character lowercase hex form"
        );
    }
    let envelope = property_of(BRIDGE_SCHEMA, defs, "FscpV2D2dEnvelopeBuiltDto", "envelope")?;
    if envelope.get("type").and_then(Value::as_str) != Some("object") || declares_null(envelope) {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2D2dEnvelopeBuiltDto.envelope must be a non-nullable JSON object"
        );
    }
    let recovery = property_of(
        BRIDGE_SCHEMA,
        defs,
        "FscpV2D2dEnvelopeBuiltDto",
        "recoveryRequestId",
    )?;
    if recovery.get("type").and_then(Value::as_str) != Some("string")
        || recovery.get("minLength").and_then(Value::as_u64) != Some(1)
        || declares_null(recovery)
    {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2D2dEnvelopeBuiltDto.recoveryRequestId must be a non-empty string"
        );
    }
    Ok(())
}

/// The password-backed key-backup surface (bridge v12): the bootstrap state is the closed
/// FSM subset, the password fields are user input only (never credentials of the bridge) and
/// the backup outcome keeps the nullable epoch/revision/refusal-code fields explicit
/// (`ffi_abi.md` §2.4, §6, `fscp_v2.md` §3.4).
fn assert_bridge_backup_surface(defs: &serde_json::Map<String, Value>) -> Result<()> {
    let state = property_of(
        BRIDGE_SCHEMA,
        defs,
        "FscpV2BootstrapEpochWithPasswordRequest",
        "accountState",
    )?;
    if state.get("$ref").and_then(Value::as_str) != Some("#/$defs/FscpV2BootstrapFlowState") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2BootstrapEpochWithPasswordRequest.accountState must reference FscpV2BootstrapFlowState"
        );
    }
    let pre_keys = property_of(
        BRIDGE_SCHEMA,
        defs,
        "FscpV2BootstrapEpochWithPasswordRequest",
        "oneTimePreKeyIds",
    )?;
    if pre_keys.get("type").and_then(Value::as_str) != Some("array")
        || pre_keys.get("maxItems").and_then(Value::as_u64) != Some(48)
        || pre_keys.get("uniqueItems") != Some(&Value::Bool(true))
        || pre_keys
            .get("items")
            .and_then(|items| items.get("type"))
            .and_then(Value::as_str)
            != Some("string")
    {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2BootstrapEpochWithPasswordRequest.oneTimePreKeyIds must be a unique string array capped at 48"
        );
    }
    let recovery_session = property_of(
        BRIDGE_SCHEMA,
        defs,
        "FscpV2BootstrapEpochWithPasswordRequest",
        "accountRecoverySessionId",
    )?;
    if !declares_nullable_string(recovery_session) {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2BootstrapEpochWithPasswordRequest.accountRecoverySessionId must be a string or null"
        );
    }
    let bootstrap_password = property_of(
        BRIDGE_SCHEMA,
        defs,
        "FscpV2BootstrapEpochWithPasswordRequest",
        "accountPassword",
    )?;
    if bootstrap_password.get("type").and_then(Value::as_str) != Some("string")
        || declares_null(bootstrap_password)
    {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2BootstrapEpochWithPasswordRequest.accountPassword must be a non-nullable string"
        );
    }
    for (name, field) in [
        ("FscpV2RestoreKeyBackupRequest", "password"),
        ("FscpV2RotateKeyBackupPassphraseRequest", "oldPassword"),
        ("FscpV2RotateKeyBackupPassphraseRequest", "newPassword"),
    ] {
        let property = property_of(BRIDGE_SCHEMA, defs, name, field)?;
        if property.get("type").and_then(Value::as_str) != Some("string") || declares_null(property)
        {
            bail!("{BRIDGE_SCHEMA}: $defs.{name}.{field} must be a non-nullable string");
        }
    }
    for (name, field) in [
        ("FscpV2RestoreKeyBackupRequest", "ownerUserUuid"),
        ("FscpV2RestoreKeyBackupRequest", "primaryKeyEpochId"),
        ("FscpV2RotateKeyBackupPassphraseRequest", "ownerUserUuid"),
        ("FscpV2RotateKeyBackupPassphraseRequest", "updatedAt"),
        ("FscpV2BackupOutcomeDto", "ownerUserUuid"),
    ] {
        let property = property_of(BRIDGE_SCHEMA, defs, name, field)?;
        if property.get("type").and_then(Value::as_str) != Some("string") || declares_null(property)
        {
            bail!("{BRIDGE_SCHEMA}: $defs.{name}.{field} must be a non-nullable string");
        }
    }
    let outcome_status = property_of(BRIDGE_SCHEMA, defs, "FscpV2BackupOutcomeDto", "status")?;
    if outcome_status.get("$ref").and_then(Value::as_str)
        != Some("#/$defs/FscpV2BackupOutcomeStatus")
    {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2BackupOutcomeDto.status must reference FscpV2BackupOutcomeStatus"
        );
    }
    let outcome_code = property_of(BRIDGE_SCHEMA, defs, "FscpV2BackupOutcomeDto", "code")?;
    if !declares_null(outcome_code) || !refers_to(outcome_code, "FscpV2BackupOutcomeCode") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpV2BackupOutcomeDto.code must allow FscpV2BackupOutcomeCode or null"
        );
    }
    for field in ["epochsApplied", "backupRevision"] {
        let property = property_of(BRIDGE_SCHEMA, defs, "FscpV2BackupOutcomeDto", field)?;
        if !declares_null(property) {
            bail!("{BRIDGE_SCHEMA}: $defs.FscpV2BackupOutcomeDto.{field} must allow null");
        }
    }
    Ok(())
}

/// The v15 session/auth and API proxy surface: `session.*` requests carry only user input and
/// token-free results name closed status/error vocabularies; the API proxy accepts a closed HTTP
/// method set, an origin-less relative path, nullable JSON text and allowlisted response headers
/// only; transfers carry a host-owned sandbox handle and non-secret metadata without any body
/// (`ffi_abi.md` §2.4).
fn assert_bridge_session_and_api_surface(defs: &serde_json::Map<String, Value>) -> Result<()> {
    let expected_path_pattern = Some("^/([^/\\s]|$)[^\\s]*$");
    for name in [
        "BridgeApiRequestDto",
        "BridgeApiUploadRequestDto",
        "BridgeApiDownloadRequestDto",
    ] {
        let method = property_of(BRIDGE_SCHEMA, defs, name, "method")?;
        if method.get("$ref").and_then(Value::as_str) != Some("#/$defs/BridgeHttpMethod") {
            bail!("{BRIDGE_SCHEMA}: $defs.{name}.method must reference BridgeHttpMethod");
        }
        let path = property_of(BRIDGE_SCHEMA, defs, name, "pathAndQuery")?;
        if path.get("pattern").and_then(Value::as_str) != expected_path_pattern {
            bail!(
                "{BRIDGE_SCHEMA}: $defs.{name}.pathAndQuery must declare the origin-less relative path pattern"
            );
        }
    }
    for (name, field) in [
        ("BridgeApiRequestDto", "body"),
        ("BridgeApiResponseDto", "body"),
    ] {
        let property = property_of(BRIDGE_SCHEMA, defs, name, field)?;
        if !declares_nullable_string(property) {
            bail!("{BRIDGE_SCHEMA}: $defs.{name}.{field} must be nullable JSON text");
        }
    }
    let status = property_of(BRIDGE_SCHEMA, defs, "BridgeApiResponseDto", "status")?;
    if status.get("minimum").and_then(Value::as_u64) != Some(100)
        || status.get("maximum").and_then(Value::as_u64) != Some(599)
        || declares_null(status)
    {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.BridgeApiResponseDto.status must be a required 100..=599 integer"
        );
    }
    let headers = property_of(BRIDGE_SCHEMA, defs, "BridgeApiResponseDto", "headers")?;
    if headers.get("$ref").and_then(Value::as_str) != Some("#/$defs/BridgeApiResponseHeadersDto") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.BridgeApiResponseDto.headers must reference BridgeApiResponseHeadersDto"
        );
    }
    let header_fields = BRIDGE_OBJECT_FIELDS
        .iter()
        .find(|(name, _)| *name == "BridgeApiResponseHeadersDto")
        .map(|(_, fields)| *fields)
        .context("BridgeApiResponseHeadersDto is not in the bridge field inventory")?;
    for field in header_fields {
        let property = property_of(BRIDGE_SCHEMA, defs, "BridgeApiResponseHeadersDto", field)?;
        if !declares_nullable_string(property) {
            bail!(
                "{BRIDGE_SCHEMA}: $defs.BridgeApiResponseHeadersDto.{field} must be an explicit nullable string"
            );
        }
    }
    for name in ["BridgeApiUploadRequestDto", "BridgeApiDownloadRequestDto"] {
        let handle = property_of(BRIDGE_SCHEMA, defs, name, "fileHandle")?;
        if handle.get("type").and_then(Value::as_str) != Some("string")
            || handle.get("minLength").and_then(Value::as_u64) != Some(1)
        {
            bail!("{BRIDGE_SCHEMA}: $defs.{name}.fileHandle must be a non-empty opaque string");
        }
        let metadata = property_of(BRIDGE_SCHEMA, defs, name, "metadata")?;
        if metadata.get("$ref").and_then(Value::as_str)
            != Some("#/$defs/BridgeApiTransferMetadataDto")
        {
            bail!(
                "{BRIDGE_SCHEMA}: $defs.{name}.metadata must reference BridgeApiTransferMetadataDto"
            );
        }
    }
    let status = property_of(BRIDGE_SCHEMA, defs, "SessionAuthResultDto", "status")?;
    if status.get("$ref").and_then(Value::as_str) != Some("#/$defs/SessionAuthStatus") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.SessionAuthResultDto.status must reference SessionAuthStatus"
        );
    }
    let error_code = property_of(BRIDGE_SCHEMA, defs, "SessionAuthResultDto", "errorCode")?;
    if !declares_null(error_code) || !refers_to(error_code, "SessionAuthErrorCode") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.SessionAuthResultDto.errorCode must allow SessionAuthErrorCode or null"
        );
    }
    Ok(())
}

/// Whether a nullable property's `anyOf` names `definition`.
fn refers_to(property: &Value, definition: &str) -> bool {
    property
        .get("anyOf")
        .and_then(Value::as_array)
        .is_some_and(|branches| {
            branches.iter().any(|branch| {
                branch
                    .get("$ref")
                    .and_then(Value::as_str)
                    .is_some_and(|reference| reference == format!("#/$defs/{definition}"))
            })
        })
}

/// The v2 async surface: the transport seam names its operations and outcomes, the FSCP results
/// carry the frozen status vocabularies, and no event or result field may carry a credential
/// (`ffi_abi.md` §6).
fn assert_bridge_async_surface(defs: &serde_json::Map<String, Value>) -> Result<()> {
    let operation = property_of(
        BRIDGE_SCHEMA,
        defs,
        "BridgeTransportRequestDto",
        "operation",
    )?;
    if operation.get("$ref").and_then(Value::as_str) != Some("#/$defs/BridgeTransportOperation") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.BridgeTransportRequestDto.operation must reference BridgeTransportOperation"
        );
    }
    let outcome = property_of(BRIDGE_SCHEMA, defs, "BridgeTransportResponseDto", "outcome")?;
    if outcome.get("$ref").and_then(Value::as_str) != Some("#/$defs/BridgeTransportOutcome") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.BridgeTransportResponseDto.outcome must reference BridgeTransportOutcome"
        );
    }
    let status = property_of(BRIDGE_SCHEMA, defs, "BridgeTransportResponseDto", "status")?;
    if status.get("minimum").and_then(Value::as_u64) != Some(100)
        || status.get("maximum").and_then(Value::as_u64) != Some(599)
        || !declares_null(status)
    {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.BridgeTransportResponseDto.status must be a nullable 100..=599 integer"
        );
    }
    let bootstrap = property_of(BRIDGE_SCHEMA, defs, "FscpBootstrapEventDto", "bootstrap")?;
    if bootstrap.get("$ref").and_then(Value::as_str) != Some("#/$defs/FscpBootstrapResultDto") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpBootstrapEventDto.bootstrap must reference FscpBootstrapResultDto"
        );
    }
    let skipped = property_of(
        BRIDGE_SCHEMA,
        defs,
        "FscpBootstrapEventDto",
        "backupSkippedReason",
    )?;
    if !declares_null(skipped) {
        bail!("{BRIDGE_SCHEMA}: $defs.FscpBootstrapEventDto.backupSkippedReason must allow null");
    }
    let bootstrap_status = property_of(BRIDGE_SCHEMA, defs, "FscpBootstrapResultDto", "status")?;
    if bootstrap_status.get("$ref").and_then(Value::as_str)
        != Some("#/$defs/BridgeFscpBootstrapStatus")
    {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpBootstrapResultDto.status must reference BridgeFscpBootstrapStatus"
        );
    }
    let epoch_status = property_of(BRIDGE_SCHEMA, defs, "FscpEpochEventDto", "status")?;
    if epoch_status.get("$ref").and_then(Value::as_str) != Some("#/$defs/BridgeFscpEpochStatus") {
        bail!(
            "{BRIDGE_SCHEMA}: $defs.FscpEpochEventDto.status must reference BridgeFscpEpochStatus"
        );
    }
    for (name, fields) in BRIDGE_OBJECT_FIELDS {
        for field in fields {
            let lower = field.to_ascii_lowercase();
            if lower.contains("token")
                || lower.contains("privatekey")
                || lower.contains("secret")
                || lower.contains("authorization")
                || lower.contains("cookie")
            {
                bail!(
                    "{BRIDGE_SCHEMA}: $defs.{name}.{field} looks like a credential; the bridge carries no tokens, keys or secrets (ffi_abi.md §6)"
                );
            }
        }
    }
    Ok(())
}

/// The shell contract publishes the exact `$defs` inventory, keeps provisional parts marked
/// and owns a closed snapshot field allowlist (`implementation_plan.md` §4 P1-6).
fn assert_shell_contract(schema: &Value) -> Result<()> {
    if schema.get("x-shell-version").and_then(Value::as_u64) != Some(2) {
        bail!("{SHELL_SCHEMA}: x-shell-version must be 2");
    }
    let defs = defs_of(SHELL_SCHEMA, schema)?;
    for name in SHELL_DEFS {
        let definition = schema_def(SHELL_SCHEMA, defs, name)?;
        if definition.get("additionalProperties") != Some(&Value::Bool(false)) {
            bail!("{SHELL_SCHEMA}: $defs.{name} must be closed (additionalProperties: false)");
        }
    }
    for (name, superseded_by) in SHELL_PROVISIONAL_DEFS {
        let definition = schema_def(SHELL_SCHEMA, defs, name)?;
        let marker = definition.get("x-provisional").with_context(|| {
            format!("{SHELL_SCHEMA}: $defs.{name} must carry x-provisional until {superseded_by}")
        })?;
        if marker.get("superseded-by").and_then(Value::as_str) != Some(superseded_by) {
            bail!(
                "{SHELL_SCHEMA}: $defs.{name} x-provisional.superseded-by must be {superseded_by}"
            );
        }
    }
    for name in SHELL_DEFS {
        let definition = schema_def(SHELL_SCHEMA, defs, name)?;
        let is_provisional = SHELL_PROVISIONAL_DEFS
            .iter()
            .any(|(provisional, _)| *provisional == name);
        if !is_provisional && definition.get("x-provisional").is_some() {
            bail!("{SHELL_SCHEMA}: $defs.{name} is final for P1-6 and must not be provisional");
        }
    }
    assert_closed_properties(
        SHELL_SCHEMA,
        defs,
        "ClientCacheSnapshot",
        &SHELL_CACHE_SNAPSHOT_FIELDS,
    )?;
    assert_closed_properties(SHELL_SCHEMA, defs, "CacheEntry", &SHELL_CACHE_ENTRY_FIELDS)?;
    if defs.len() != SHELL_DEFS.len() {
        bail!(
            "{SHELL_SCHEMA}: $defs publishes {} entries, expected {} — shell-contract is a closed inventory",
            defs.len(),
            SHELL_DEFS.len()
        );
    }
    Ok(())
}

fn assert_closed_properties(
    source: &str,
    defs: &serde_json::Map<String, Value>,
    name: &str,
    allowlist: &[&str],
) -> Result<()> {
    let definition = schema_def(source, defs, name)?;
    let properties = definition
        .get("properties")
        .and_then(Value::as_object)
        .with_context(|| format!("{source}: $defs.{name}.properties must be an object"))?;
    let declared = sorted_object_keys(properties);
    let expected = allowlist
        .iter()
        .map(|field| (*field).to_owned())
        .collect::<Vec<_>>();
    if declared != expected {
        bail!(
            "{source}: $defs.{name} allowlist drifted: expected {expected:?}, found {declared:?}"
        );
    }
    Ok(())
}

/// `BffPolicy` is policy only: a closed field set, no upstream writes, one auth edge.
fn assert_bff_policy(schema: &Value) -> Result<()> {
    if schema.get("x-bff-version").and_then(Value::as_u64) != Some(1) {
        bail!("{BFF_SCHEMA}: x-bff-version must be 1");
    }
    let defs = defs_of(BFF_SCHEMA, schema)?;
    let policy = schema_def(BFF_SCHEMA, defs, "BffPolicy")?;
    if policy.get("additionalProperties") != Some(&Value::Bool(false)) {
        bail!("{BFF_SCHEMA}: $defs.BffPolicy must be closed (additionalProperties: false)");
    }
    assert_closed_properties(BFF_SCHEMA, defs, "BffPolicy", &BFF_POLICY_FIELDS)?;
    let required = required_fields(policy).with_context(|| format!("{BFF_SCHEMA}: BffPolicy"))?;
    let expected = BFF_POLICY_FIELDS.map(str::to_owned).to_vec();
    if required != expected {
        bail!("{BFF_SCHEMA}: BffPolicy required fields must be {expected:?}, found {required:?}");
    }
    let properties = policy
        .get("properties")
        .and_then(Value::as_object)
        .with_context(|| format!("{BFF_SCHEMA}: $defs.BffPolicy.properties must be an object"))?;
    let auth_edge = properties
        .get("auth_edge")
        .with_context(|| format!("{BFF_SCHEMA}: auth_edge is not declared"))?;
    let edges = auth_edge
        .get("enum")
        .and_then(Value::as_array)
        .map(|values| values.iter().filter_map(Value::as_str).collect::<Vec<_>>())
        .unwrap_or_default();
    if edges != ["nextjs", "rust-shell"] {
        bail!("{BFF_SCHEMA}: auth_edge must enumerate nextjs and rust-shell");
    }
    for (field, value) in BFF_POLICY_CONSTANTS {
        let property = properties
            .get(field)
            .with_context(|| format!("{BFF_SCHEMA}: {field} is not declared"))?;
        if property.get("const").and_then(Value::as_str) != Some(value) {
            bail!("{BFF_SCHEMA}: {field} must be const {value}");
        }
    }
    Ok(())
}

/// `$defs` inventory of a contract: no definition is added or dropped silently.
fn assert_defs_inventory(
    source: &str,
    defs: &serde_json::Map<String, Value>,
    expected: &[&str],
) -> Result<()> {
    let declared = sorted_object_keys(defs);
    let expected = expected
        .iter()
        .map(|name| (*name).to_owned())
        .collect::<Vec<_>>();
    if declared != expected {
        bail!("{source}: $defs drifted: expected {expected:?}, found {declared:?}");
    }
    Ok(())
}

fn assert_object_definition(
    source: &str,
    defs: &serde_json::Map<String, Value>,
    name: &str,
) -> Result<()> {
    let definition = schema_def(source, defs, name)?;
    if definition.get("type").and_then(Value::as_str) != Some("object") {
        bail!("{source}: $defs.{name} must be an object");
    }
    if definition.get("additionalProperties") != Some(&Value::Bool(false)) {
        bail!("{source}: $defs.{name} must be closed (additionalProperties: false)");
    }
    Ok(())
}

/// Required field names of a definition, sorted; absent `required` means none.
fn declared_required(definition: &Value) -> Vec<String> {
    let mut names = definition
        .get("required")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn assert_required_set(
    source: &str,
    defs: &serde_json::Map<String, Value>,
    name: &str,
    expected: &[&str],
) -> Result<()> {
    let definition = schema_def(source, defs, name)?;
    let declared = declared_required(definition);
    let expected = expected
        .iter()
        .map(|field| (*field).to_owned())
        .collect::<Vec<_>>();
    if declared != expected {
        bail!("{source}: $defs.{name} required fields must be {expected:?}, found {declared:?}");
    }
    Ok(())
}

fn property_of<'a>(
    source: &str,
    defs: &'a serde_json::Map<String, Value>,
    name: &str,
    field: &str,
) -> Result<&'a Value> {
    let definition = schema_def(source, defs, name)?;
    definition
        .get("properties")
        .and_then(Value::as_object)
        .and_then(|properties| properties.get(field))
        .with_context(|| format!("{source}: $defs.{name}.properties.{field} is missing"))
}

fn assert_camel_case(source: &str, name: &str, field: &str) -> Result<()> {
    let mut characters = field.chars();
    let valid = characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase())
        && characters.all(|character| character.is_ascii_alphanumeric());
    if !valid {
        bail!("{source}: $defs.{name}.properties.{field} is not camelCase");
    }
    Ok(())
}

/// The property is a `type` array that pairs a string with `null`.
fn declares_nullable_string(property: &Value) -> bool {
    property
        .get("type")
        .and_then(Value::as_array)
        .is_some_and(|names| {
            names.iter().any(|name| name.as_str() == Some("string"))
                && names.iter().any(|name| name.as_str() == Some("null"))
        })
}

/// The property is a `type` array that pairs an object with `null`.
fn declares_nullable_object(property: &Value) -> bool {
    property
        .get("type")
        .and_then(Value::as_array)
        .is_some_and(|names| {
            names.iter().any(|name| name.as_str() == Some("object"))
                && names.iter().any(|name| name.as_str() == Some("null"))
        })
}

/// The property accepts `null` explicitly, either through `type: ["null", …]` or `anyOf`.
fn declares_null(property: &Value) -> bool {
    match property.get("type") {
        Some(Value::String(name)) => name == "null",
        Some(Value::Array(names)) => names.iter().any(|name| name.as_str() == Some("null")),
        _ => property
            .get("anyOf")
            .and_then(Value::as_array)
            .is_some_and(|branches| {
                branches
                    .iter()
                    .any(|branch| branch.get("type").and_then(Value::as_str) == Some("null"))
            }),
    }
}

/// Auth is a closed `$defs` inventory with camelCase fields, explicit nullability and fixed
/// required sets (`architecture.md` §4.3; `W2a1s`).
fn assert_auth_contract(schema: &Value) -> Result<()> {
    if schema.get("x-auth-version").and_then(Value::as_u64) != Some(2) {
        bail!("{AUTH_SCHEMA}: x-auth-version must be 2");
    }
    let defs = defs_of(AUTH_SCHEMA, schema)?;
    let inventory = AUTH_DEFINITIONS
        .iter()
        .map(|definition| definition.name)
        .collect::<Vec<_>>();
    assert_defs_inventory(AUTH_SCHEMA, defs, &inventory)?;

    for definition in AUTH_DEFINITIONS {
        assert_object_definition(AUTH_SCHEMA, defs, definition.name)?;
        assert_closed_properties(AUTH_SCHEMA, defs, definition.name, definition.fields)?;
        assert_required_set(AUTH_SCHEMA, defs, definition.name, definition.required)?;
        let declared = schema_def(AUTH_SCHEMA, defs, definition.name)?;
        let properties = declared
            .get("properties")
            .and_then(Value::as_object)
            .with_context(|| {
                format!(
                    "{AUTH_SCHEMA}: $defs.{}.properties must be an object",
                    definition.name
                )
            })?;
        for (field, property) in properties {
            assert_camel_case(AUTH_SCHEMA, definition.name, field)?;
            let nullable = declares_null(property);
            let required = definition.required.contains(&field.as_str());
            match (required, nullable) {
                (true, true) => bail!(
                    "{AUTH_SCHEMA}: $defs.{}.{field} is required and therefore must not be nullable",
                    definition.name
                ),
                (false, false) => bail!(
                    "{AUTH_SCHEMA}: $defs.{}.{field} is optional and therefore must declare null explicitly",
                    definition.name
                ),
                _ => {}
            }
        }
    }
    Ok(())
}

/// Epoch check counters are non-negative JS safe integers, so the TS client never loses
/// precision; both objects are closed and fully required (`W2a1s`).
fn assert_epoch_check(schema: &Value) -> Result<()> {
    if schema.get("x-epoch-check-version").and_then(Value::as_u64) != Some(1) {
        bail!("{EPOCH_CHECK_SCHEMA}: x-epoch-check-version must be 1");
    }
    let defs = defs_of(EPOCH_CHECK_SCHEMA, schema)?;
    let inventory = EPOCH_CHECK_FIELDS
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>();
    assert_defs_inventory(EPOCH_CHECK_SCHEMA, defs, &inventory)?;

    for (name, fields) in EPOCH_CHECK_FIELDS {
        assert_object_definition(EPOCH_CHECK_SCHEMA, defs, name)?;
        assert_closed_properties(EPOCH_CHECK_SCHEMA, defs, name, fields)?;
        assert_required_set(EPOCH_CHECK_SCHEMA, defs, name, fields)?;
        for field in fields {
            assert_camel_case(EPOCH_CHECK_SCHEMA, name, field)?;
        }
    }
    for (name, field) in EPOCH_CHECK_COUNTERS {
        let counter = property_of(EPOCH_CHECK_SCHEMA, defs, name, field)?;
        if counter.get("type").and_then(Value::as_str) != Some("integer") {
            bail!("{EPOCH_CHECK_SCHEMA}: $defs.{name}.{field} must be an integer");
        }
        // `format: uint64` is what makes `typify` emit `u64` instead of `i64`; without it the
        // generated client copy would accept a negative counter.
        if counter.get("format").and_then(Value::as_str) != Some("uint64") {
            bail!("{EPOCH_CHECK_SCHEMA}: $defs.{name}.{field} must declare format uint64");
        }
        if counter.get("minimum").and_then(Value::as_u64) != Some(0) {
            bail!("{EPOCH_CHECK_SCHEMA}: $defs.{name}.{field} must declare minimum 0");
        }
        if counter.get("maximum").and_then(Value::as_u64) != Some(JS_SAFE_INTEGER) {
            bail!(
                "{EPOCH_CHECK_SCHEMA}: $defs.{name}.{field} must declare maximum {JS_SAFE_INTEGER}"
            );
        }
    }
    let re_unlock = property_of(
        EPOCH_CHECK_SCHEMA,
        defs,
        "FscpEpochCheckResponse",
        "reUnlockRequired",
    )?;
    if re_unlock.get("type").and_then(Value::as_str) != Some("boolean") {
        bail!(
            "{EPOCH_CHECK_SCHEMA}: $defs.FscpEpochCheckResponse.reUnlockRequired must be boolean"
        );
    }
    Ok(())
}

/// Media sign objects stay closed, the two enums stay closed and the TTL/id bounds back the red
/// fixtures (`signed_urls.md` §3, §4).
fn assert_media_signing(schema: &Value) -> Result<()> {
    if schema
        .get("x-media-signing-version")
        .and_then(Value::as_u64)
        != Some(1)
    {
        bail!("{MEDIA_SIGNING_SCHEMA}: x-media-signing-version must be 1");
    }
    let defs = defs_of(MEDIA_SIGNING_SCHEMA, schema)?;
    let mut inventory = MEDIA_SIGNING_OBJECT_FIELDS
        .iter()
        .map(|(name, _)| *name)
        .chain(MEDIA_SIGNING_ENUMS.iter().map(|(name, _)| *name))
        .collect::<Vec<_>>();
    inventory.sort_unstable();
    assert_defs_inventory(MEDIA_SIGNING_SCHEMA, defs, &inventory)?;

    for (name, fields) in MEDIA_SIGNING_OBJECT_FIELDS {
        assert_object_definition(MEDIA_SIGNING_SCHEMA, defs, name)?;
        assert_closed_properties(MEDIA_SIGNING_SCHEMA, defs, name, fields)?;
    }
    for (name, values) in MEDIA_SIGNING_ENUMS {
        let definition = schema_def(MEDIA_SIGNING_SCHEMA, defs, name)?;
        if definition.get("type").and_then(Value::as_str) != Some("string") {
            bail!("{MEDIA_SIGNING_SCHEMA}: $defs.{name} must be a string enum");
        }
        let declared = definition
            .get("enum")
            .and_then(Value::as_array)
            .map(|values| values.iter().filter_map(Value::as_str).collect::<Vec<_>>())
            .unwrap_or_default();
        if declared != values {
            bail!(
                "{MEDIA_SIGNING_SCHEMA}: $defs.{name} must enumerate {values:?}, found {declared:?}"
            );
        }
    }
    let ttl = property_of(MEDIA_SIGNING_SCHEMA, defs, "MediaSignRequest", "ttlSeconds")?;
    if ttl.get("minimum").and_then(Value::as_u64) != Some(1)
        || ttl.get("maximum").and_then(Value::as_u64) != Some(3600)
    {
        bail!("{MEDIA_SIGNING_SCHEMA}: MediaSignRequest.ttlSeconds must stay within 1..=3600");
    }
    for (name, field) in MEDIA_SIGNING_NON_EMPTY {
        let property = property_of(MEDIA_SIGNING_SCHEMA, defs, name, field)?;
        if property.get("minLength").and_then(Value::as_u64) != Some(1) {
            bail!("{MEDIA_SIGNING_SCHEMA}: $defs.{name}.{field} must declare minLength 1");
        }
    }
    Ok(())
}

/// Feed is a closed `$defs` inventory: every object fully required and closed, camelCase fields,
/// explicit nullability, non-negative counters and a closed video status enum
/// (`architecture.md` §4.3; `FeedSerializer` is the wire SoT).
fn assert_feed_contract(schema: &Value) -> Result<()> {
    if schema.get("x-feed-version").and_then(Value::as_u64) != Some(2) {
        bail!("{FEED_SCHEMA}: x-feed-version must be 2");
    }
    let defs = defs_of(FEED_SCHEMA, schema)?;
    let mut inventory = FEED_OBJECT_FIELDS
        .iter()
        .map(|(name, _)| *name)
        .chain(FEED_ENUMS.iter().map(|(name, _)| *name))
        .chain(std::iter::once("CreatePostRequest"))
        .collect::<Vec<_>>();
    inventory.sort_unstable();
    assert_defs_inventory(FEED_SCHEMA, defs, &inventory)?;

    // The create-post request is closed but has no required field: absent and
    // explicit null are the same request on this wire.
    let request = schema_def(FEED_SCHEMA, defs, "CreatePostRequest")?;
    if request.get("required").is_some() {
        bail!("{FEED_SCHEMA}: $defs.CreatePostRequest must not declare required fields");
    }
    assert_object_definition(FEED_SCHEMA, defs, "CreatePostRequest")?;
    assert_closed_properties(FEED_SCHEMA, defs, "CreatePostRequest", &FEED_REQUEST_FIELDS)?;
    for field in FEED_REQUEST_FIELDS {
        assert_camel_case(FEED_SCHEMA, "CreatePostRequest", field)?;
        let property = property_of(FEED_SCHEMA, defs, "CreatePostRequest", field)?;
        if !declares_null(property) {
            bail!("{FEED_SCHEMA}: $defs.CreatePostRequest.{field} must declare null");
        }
    }
    let content = property_of(FEED_SCHEMA, defs, "CreatePostRequest", "content")?;
    if content.get("maxLength").and_then(Value::as_u64) != Some(5000) {
        bail!("{FEED_SCHEMA}: $defs.CreatePostRequest.content must declare maxLength 5000");
    }

    for (name, fields) in FEED_OBJECT_FIELDS {
        assert_object_definition(FEED_SCHEMA, defs, name)?;
        assert_closed_properties(FEED_SCHEMA, defs, name, fields)?;
        assert_required_set(FEED_SCHEMA, defs, name, fields)?;
        for field in fields {
            assert_camel_case(FEED_SCHEMA, name, field)?;
            let property = property_of(FEED_SCHEMA, defs, name, field)?;
            let nullable = FEED_NULLABLE
                .iter()
                .any(|(owner, candidate)| *owner == name && candidate == field);
            if declares_null(property) != nullable {
                bail!(
                    "{FEED_SCHEMA}: $defs.{name}.{field} must {}declare null",
                    if nullable { "" } else { "not " }
                );
            }
        }
    }

    for (name, values) in FEED_ENUMS {
        let definition = schema_def(FEED_SCHEMA, defs, name)?;
        if definition.get("type").and_then(Value::as_str) != Some("string") {
            bail!("{FEED_SCHEMA}: $defs.{name} must be a string enum");
        }
        let declared = definition
            .get("enum")
            .and_then(Value::as_array)
            .map(|values| values.iter().filter_map(Value::as_str).collect::<Vec<_>>())
            .unwrap_or_default();
        if declared != values {
            bail!("{FEED_SCHEMA}: $defs.{name} must enumerate {values:?}, found {declared:?}");
        }
    }

    for (name, field) in FEED_COUNTERS {
        let counter = property_of(FEED_SCHEMA, defs, name, field)?;
        if counter.get("type").and_then(Value::as_str) != Some("integer") {
            bail!("{FEED_SCHEMA}: $defs.{name}.{field} must be an integer");
        }
        // `format: uint64` is what makes `typify` emit `u64` instead of `i64`; without it the
        // generated client copy would accept a negative counter.
        if counter.get("format").and_then(Value::as_str) != Some("uint64") {
            bail!("{FEED_SCHEMA}: $defs.{name}.{field} must declare format uint64");
        }
        if counter.get("minimum").and_then(Value::as_u64) != Some(0) {
            bail!("{FEED_SCHEMA}: $defs.{name}.{field} must declare minimum 0");
        }
    }

    // Nested references are part of the wire shape: renaming a nested DTO or dropping its null
    // branch would leave a page no consumer can parse.
    assert_array_ref(
        FEED_SCHEMA,
        "FeedPageDto.items",
        property_of(FEED_SCHEMA, defs, "FeedPageDto", "items")?,
        "#/$defs/FeedPostDto",
    )?;
    let image_uuids = property_of(FEED_SCHEMA, defs, "FeedPostDto", "imageUuids")?;
    if image_uuids
        .get("items")
        .and_then(|items| items.get("type"))
        .and_then(Value::as_str)
        != Some("string")
    {
        bail!("{FEED_SCHEMA}: $defs.FeedPostDto.imageUuids items must be strings");
    }
    assert_nullable_ref(
        FEED_SCHEMA,
        "FeedPostDto.video",
        property_of(FEED_SCHEMA, defs, "FeedPostDto", "video")?,
        "#/$defs/PostVideoDto",
    )?;
    assert_nullable_array_ref(
        FEED_SCHEMA,
        "FeedPostDto.followedReposts",
        property_of(FEED_SCHEMA, defs, "FeedPostDto", "followedReposts")?,
        "#/$defs/FollowedReposterDto",
    )?;
    let status = property_of(FEED_SCHEMA, defs, "PostVideoDto", "status")?;
    if status.get("$ref").and_then(Value::as_str) != Some("#/$defs/PostVideoStatus") {
        bail!("{FEED_SCHEMA}: $defs.PostVideoDto.status must reference #/$defs/PostVideoStatus");
    }
    Ok(())
}

/// Communities reads are a closed `$defs` inventory: every object fully required and closed,
/// camelCase fields, explicit nulls for nullable fields and unsigned member counters
/// (`architecture.md` §4.3; the `flora-content` services are the wire SoT).
fn assert_communities_contract(schema: &Value) -> Result<()> {
    if schema.get("x-communities-version").and_then(Value::as_u64) != Some(2) {
        bail!("{COMMUNITIES_SCHEMA}: x-communities-version must be 2");
    }
    let defs = defs_of(COMMUNITIES_SCHEMA, schema)?;
    let mut inventory = COMMUNITIES_OBJECT_FIELDS
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>();
    inventory.sort_unstable();
    assert_defs_inventory(COMMUNITIES_SCHEMA, defs, &inventory)?;

    for (name, fields) in COMMUNITIES_OBJECT_FIELDS {
        assert_object_definition(COMMUNITIES_SCHEMA, defs, name)?;
        assert_closed_properties(COMMUNITIES_SCHEMA, defs, name, fields)?;
        assert_required_set(COMMUNITIES_SCHEMA, defs, name, fields)?;
        for field in fields {
            assert_camel_case(COMMUNITIES_SCHEMA, name, field)?;
            let property = property_of(COMMUNITIES_SCHEMA, defs, name, field)?;
            let nullable = COMMUNITIES_NULLABLE
                .iter()
                .any(|(owner, candidate)| *owner == name && candidate == field);
            if declares_null(property) != nullable {
                bail!(
                    "{COMMUNITIES_SCHEMA}: $defs.{name}.{field} must {}declare null",
                    if nullable { "" } else { "not " }
                );
            }
        }
    }

    for (name, field) in COMMUNITIES_COUNTERS {
        let counter = property_of(COMMUNITIES_SCHEMA, defs, name, field)?;
        if counter.get("type").and_then(Value::as_str) != Some("integer") {
            bail!("{COMMUNITIES_SCHEMA}: $defs.{name}.{field} must be an integer");
        }
        // `format: uint64` is what makes `typify` emit `u64` instead of `i64`; without it the
        // generated client copy would accept a negative counter.
        if counter.get("format").and_then(Value::as_str) != Some("uint64") {
            bail!("{COMMUNITIES_SCHEMA}: $defs.{name}.{field} must declare format uint64");
        }
        if counter.get("minimum").and_then(Value::as_u64) != Some(0) {
            bail!("{COMMUNITIES_SCHEMA}: $defs.{name}.{field} must declare minimum 0");
        }
    }

    // The page stays parseable only while `items` keeps its item DTO reference.
    assert_array_ref(
        COMMUNITIES_SCHEMA,
        "RecommendedCommunitiesDto.items",
        property_of(
            COMMUNITIES_SCHEMA,
            defs,
            "RecommendedCommunitiesDto",
            "items",
        )?,
        "#/$defs/CommunityCardDto",
    )?;
    Ok(())
}

/// Music reads are a closed `$defs` inventory: every object closed and camelCase, optional fields
/// absent from `required` and never nullable, unsigned counters
/// (`architecture.md` §4.3; `flora-music` is the wire SoT).
fn assert_music_contract(schema: &Value) -> Result<()> {
    if schema.get("x-music-version").and_then(Value::as_u64) != Some(2) {
        bail!("{MUSIC_SCHEMA}: x-music-version must be 2");
    }
    let defs = defs_of(MUSIC_SCHEMA, schema)?;
    let mut inventory = MUSIC_OBJECT_FIELDS
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>();
    inventory.sort_unstable();
    assert_defs_inventory(MUSIC_SCHEMA, defs, &inventory)?;

    for (name, fields) in MUSIC_OBJECT_FIELDS {
        assert_object_definition(MUSIC_SCHEMA, defs, name)?;
        assert_closed_properties(MUSIC_SCHEMA, defs, name, fields)?;
        let required = fields
            .iter()
            .copied()
            .filter(|field| {
                !MUSIC_OPTIONAL
                    .iter()
                    .any(|(owner, candidate)| *owner == name && candidate == field)
            })
            .collect::<Vec<_>>();
        assert_required_set(MUSIC_SCHEMA, defs, name, &required)?;
        for field in fields {
            assert_camel_case(MUSIC_SCHEMA, name, field)?;
            let property = property_of(MUSIC_SCHEMA, defs, name, field)?;
            // Music optional fields are omitted, never sent as an explicit null; every other
            // field is required and non-null.
            if declares_null(property) {
                bail!("{MUSIC_SCHEMA}: $defs.{name}.{field} must not declare null");
            }
        }
    }

    for (name, field) in MUSIC_COUNTERS {
        let counter = property_of(MUSIC_SCHEMA, defs, name, field)?;
        if counter.get("type").and_then(Value::as_str) != Some("integer") {
            bail!("{MUSIC_SCHEMA}: $defs.{name}.{field} must be an integer");
        }
        // `format: uint32` is what makes `typify` emit `u32`; a negative music counter is not
        // representable.
        if counter.get("format").and_then(Value::as_str) != Some("uint32") {
            bail!("{MUSIC_SCHEMA}: $defs.{name}.{field} must declare format uint32");
        }
        if counter.get("minimum").and_then(Value::as_u64) != Some(0) {
            bail!("{MUSIC_SCHEMA}: $defs.{name}.{field} must declare minimum 0");
        }
    }

    // `page` is a counter but starts at 1, so it is validated separately from `MUSIC_COUNTERS`.
    let page = property_of(MUSIC_SCHEMA, defs, "PagedMusicTracksDto", "page")?;
    if page.get("type").and_then(Value::as_str) != Some("integer") {
        bail!("{MUSIC_SCHEMA}: $defs.PagedMusicTracksDto.page must be an integer");
    }
    if page.get("format").and_then(Value::as_str) != Some("uint32") {
        bail!("{MUSIC_SCHEMA}: $defs.PagedMusicTracksDto.page must declare format uint32");
    }
    if page.get("minimum").and_then(Value::as_u64) != Some(1) {
        bail!("{MUSIC_SCHEMA}: $defs.PagedMusicTracksDto.page must declare minimum 1");
    }

    for (name, field, expected) in [
        (
            "MusicTrackDto",
            "artistCredits",
            "#/$defs/TrackArtistCreditDto",
        ),
        ("MusicGenreDto", "subgenres", "#/$defs/MusicSubgenreDto"),
        ("MusicGenreCollectionDto", "tracks", "#/$defs/MusicTrackDto"),
        ("MusicGenreCatalogDto", "genres", "#/$defs/MusicGenreDto"),
        (
            "MusicGenrePageDto",
            "collections",
            "#/$defs/MusicGenreCollectionDto",
        ),
        ("PagedMusicTracksDto", "tracks", "#/$defs/MusicTrackDto"),
        ("MusicPlaylistDetailDto", "tracks", "#/$defs/MusicTrackDto"),
    ] {
        assert_array_ref(
            MUSIC_SCHEMA,
            &format!("{name}.{field}"),
            property_of(MUSIC_SCHEMA, defs, name, field)?,
            expected,
        )?;
    }

    // The active subgenre is optional, so the property is a bare reference (no null branch).
    let active = property_of(MUSIC_SCHEMA, defs, "MusicGenrePageDto", "activeSubgenre")?;
    if active.get("$ref").and_then(Value::as_str) != Some("#/$defs/MusicSubgenreDto") {
        bail!(
            "{MUSIC_SCHEMA}: $defs.MusicGenrePageDto.activeSubgenre must reference #/$defs/MusicSubgenreDto"
        );
    }
    Ok(())
}

fn assert_messaging_chat_contract(schema: &Value) -> Result<()> {
    if schema.get("x-messaging-version").and_then(Value::as_u64) != Some(1) {
        bail!("{MESSAGING_CHAT_SCHEMA}: x-messaging-version must be 1");
    }
    let defs = defs_of(MESSAGING_CHAT_SCHEMA, schema)?;
    let mut inventory = MESSAGING_CHAT_OBJECT_FIELDS
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>();
    inventory.sort_unstable();
    assert_defs_inventory(MESSAGING_CHAT_SCHEMA, defs, &inventory)?;

    for (name, fields) in MESSAGING_CHAT_OBJECT_FIELDS {
        assert_object_definition(MESSAGING_CHAT_SCHEMA, defs, name)?;
        assert_closed_properties(MESSAGING_CHAT_SCHEMA, defs, name, fields)?;
        assert_required_set(MESSAGING_CHAT_SCHEMA, defs, name, fields)?;
        for field in fields {
            assert_camel_case(MESSAGING_CHAT_SCHEMA, name, field)?;
            let property = property_of(MESSAGING_CHAT_SCHEMA, defs, name, field)?;
            let nullable = MESSAGING_CHAT_NULLABLE
                .iter()
                .any(|(owner, candidate)| *owner == name && candidate == field);
            if declares_null(property) != nullable {
                bail!(
                    "{MESSAGING_CHAT_SCHEMA}: $defs.{name}.{field} must {}declare null",
                    if nullable { "" } else { "not " }
                );
            }
        }
    }

    for (name, field) in MESSAGING_CHAT_COUNTERS {
        let counter = property_of(MESSAGING_CHAT_SCHEMA, defs, name, field)?;
        if counter.get("type").and_then(Value::as_str) != Some("integer") {
            bail!("{MESSAGING_CHAT_SCHEMA}: $defs.{name}.{field} must be an integer");
        }
        // `format: uint32` is what makes `typify` emit `u32`; without it a negative
        // unread counter would survive the generated client copy.
        if counter.get("format").and_then(Value::as_str) != Some("uint32") {
            bail!("{MESSAGING_CHAT_SCHEMA}: $defs.{name}.{field} must declare format uint32");
        }
        if counter.get("minimum").and_then(Value::as_u64) != Some(0) {
            bail!("{MESSAGING_CHAT_SCHEMA}: $defs.{name}.{field} must declare minimum 0");
        }
    }

    for (name, field) in MESSAGING_CHAT_STRING_ARRAYS {
        let array = property_of(MESSAGING_CHAT_SCHEMA, defs, name, field)?;
        let items = array.get("items").and_then(|items| items.get("type"));
        if array.get("type").and_then(Value::as_str) != Some("array")
            || items.and_then(Value::as_str) != Some("string")
        {
            bail!("{MESSAGING_CHAT_SCHEMA}: $defs.{name}.{field} must be an array of strings");
        }
    }

    assert_array_ref(
        MESSAGING_CHAT_SCHEMA,
        "ConversationsPageDto.items",
        property_of(MESSAGING_CHAT_SCHEMA, defs, "ConversationsPageDto", "items")?,
        "#/$defs/ConversationListItemDto",
    )?;
    assert_array_ref(
        MESSAGING_CHAT_SCHEMA,
        "MessagesPageDto.items",
        property_of(MESSAGING_CHAT_SCHEMA, defs, "MessagesPageDto", "items")?,
        "#/$defs/MessageItemDto",
    )?;
    assert_nullable_ref(
        MESSAGING_CHAT_SCHEMA,
        "MessageItemDto.serverFrankReceipt",
        property_of(
            MESSAGING_CHAT_SCHEMA,
            defs,
            "MessageItemDto",
            "serverFrankReceipt",
        )?,
        "#/$defs/ServerFrankReceiptDto",
    )?;
    Ok(())
}

/// An array property whose items reference one `$defs` entry.
fn assert_array_ref(source: &str, at: &str, property: &Value, expected: &str) -> Result<()> {
    let reference = property
        .get("items")
        .and_then(|items| items.get("$ref"))
        .and_then(Value::as_str);
    if reference != Some(expected) {
        bail!("{source}: $defs.{at} items must reference {expected}");
    }
    Ok(())
}

/// A two-branch `anyOf` of a `$ref` and `null`.
fn assert_nullable_ref(source: &str, at: &str, property: &Value, expected: &str) -> Result<()> {
    let branches = nullable_branches(source, at, property)?;
    if !branches
        .iter()
        .any(|branch| branch.get("$ref").and_then(Value::as_str) == Some(expected))
    {
        bail!("{source}: $defs.{at} must reference {expected} alongside its null branch");
    }
    Ok(())
}

/// A two-branch `anyOf` of an array of `$ref` and `null`.
fn assert_nullable_array_ref(
    source: &str,
    at: &str,
    property: &Value,
    expected: &str,
) -> Result<()> {
    let branches = nullable_branches(source, at, property)?;
    let matches = branches.iter().any(|branch| {
        branch.get("type").and_then(Value::as_str) == Some("array")
            && branch
                .get("items")
                .and_then(|items| items.get("$ref"))
                .and_then(Value::as_str)
                == Some(expected)
    });
    if !matches {
        bail!("{source}: $defs.{at} must be an array of {expected} alongside its null branch");
    }
    Ok(())
}

/// The branches of a nullable property: exactly one schema plus `null`.
fn nullable_branches<'a>(source: &str, at: &str, property: &'a Value) -> Result<&'a [Value]> {
    let branches = property
        .get("anyOf")
        .and_then(Value::as_array)
        .with_context(|| format!("{source}: $defs.{at} must pair a schema with null in anyOf"))?;
    if branches.len() != 2
        || !branches
            .iter()
            .any(|branch| branch.get("type").and_then(Value::as_str) == Some("null"))
    {
        bail!("{source}: $defs.{at} must pair exactly one schema with null");
    }
    Ok(branches)
}

/// Validate a green fixture against one `$defs` entry of its schema.
fn accept_instance(source: &str, schema: &Value, definition: &str, fixture: &str) -> Result<()> {
    let defs = defs_of(source, schema)?;
    let definition_schema = schema_def(source, defs, definition)?;
    let value = read_json(fixture)?;
    instance::validate_instance(
        &format!("{source}#/$defs/{definition}"),
        schema,
        definition_schema,
        &value,
    )
    .with_context(|| format!("{fixture}: green fixture must be accepted by the schema"))
}

/// A red fixture must be rejected by the same schema entry.
fn reject_instance(
    source: &str,
    schema: &Value,
    definition: &str,
    fixture: &str,
    why: &str,
) -> Result<()> {
    let defs = defs_of(source, schema)?;
    let definition_schema = schema_def(source, defs, definition)?;
    let value = read_json(fixture)?;
    if instance::validate_instance(
        &format!("{source}#/$defs/{definition}"),
        schema,
        definition_schema,
        &value,
    )
    .is_ok()
    {
        bail!("{fixture}: red fixture was accepted — {why}");
    }
    Ok(())
}

fn check_auth_fixtures(schema: &Value) -> Result<()> {
    for (definition, fixture) in [
        ("LoginRequest", AUTH_LOGIN_REQUEST_GREEN),
        ("LoginResponse", AUTH_LOGIN_RESPONSE_GREEN),
        ("MeResponse", AUTH_ME_RESPONSE_GREEN),
        ("RefreshRequest", AUTH_REFRESH_REQUEST_GREEN),
        (
            "TwoFactorChallengeResponse",
            AUTH_TWO_FACTOR_CHALLENGE_GREEN,
        ),
        (
            "TwoFactorPasswordRequest",
            AUTH_TWO_FACTOR_PASSWORD_REQUEST_GREEN,
        ),
        ("TwoFactorCodeRequest", AUTH_TWO_FACTOR_CODE_REQUEST_GREEN),
        (
            "DisableTwoFactorRequest",
            AUTH_DISABLE_TWO_FACTOR_REQUEST_GREEN,
        ),
        (
            "TwoFactorSetupResponse",
            AUTH_TWO_FACTOR_SETUP_RESPONSE_GREEN,
        ),
    ] {
        accept_instance(AUTH_SCHEMA, schema, definition, fixture)?;
    }

    accept_fixture::<LoginRequest>(AUTH_LOGIN_REQUEST_GREEN)?;
    accept_fixture::<LoginResponse>(AUTH_LOGIN_RESPONSE_GREEN)?;
    accept_fixture::<MeResponse>(AUTH_ME_RESPONSE_GREEN)?;
    accept_fixture::<RefreshRequest>(AUTH_REFRESH_REQUEST_GREEN)?;
    accept_fixture::<TwoFactorChallengeResponse>(AUTH_TWO_FACTOR_CHALLENGE_GREEN)?;
    accept_fixture::<TwoFactorPasswordRequest>(AUTH_TWO_FACTOR_PASSWORD_REQUEST_GREEN)?;
    accept_fixture::<TwoFactorCodeRequest>(AUTH_TWO_FACTOR_CODE_REQUEST_GREEN)?;
    accept_fixture::<DisableTwoFactorRequest>(AUTH_DISABLE_TWO_FACTOR_REQUEST_GREEN)?;
    accept_fixture::<TwoFactorSetupResponse>(AUTH_TWO_FACTOR_SETUP_RESPONSE_GREEN)?;

    for (definition, fixture, why) in [
        (
            "LoginRequest",
            AUTH_LOGIN_REQUEST_UNKNOWN_FIELD,
            "an undeclared field is not part of the login request",
        ),
        (
            "LoginRequest",
            AUTH_LOGIN_REQUEST_NON_STRING_PASSWORD,
            "password is a nullable string",
        ),
        (
            "LoginResponse",
            AUTH_LOGIN_RESPONSE_MISSING_TOKEN_TYPE,
            "tokenType is required",
        ),
        (
            "MeResponse",
            AUTH_ME_RESPONSE_UNKNOWN_FIELD,
            "the me response is closed",
        ),
        (
            "MeResponse",
            AUTH_ME_RESPONSE_MISSING_USER_UUID,
            "userUuid is required",
        ),
        (
            "TwoFactorChallengeResponse",
            AUTH_TWO_FACTOR_CHALLENGE_NON_BOOLEAN,
            "requiresTwoFactor is a boolean",
        ),
        (
            "TwoFactorSetupResponse",
            AUTH_TWO_FACTOR_SETUP_MISSING_URI,
            "otpAuthUri is required",
        ),
    ] {
        reject_instance(AUTH_SCHEMA, schema, definition, fixture, why)?;
    }

    reject_fixture::<LoginRequest>(
        AUTH_LOGIN_REQUEST_UNKNOWN_FIELD,
        "an undeclared field is not part of the login request",
    )?;
    reject_fixture::<LoginRequest>(
        AUTH_LOGIN_REQUEST_NON_STRING_PASSWORD,
        "password is a nullable string",
    )?;
    reject_fixture::<LoginResponse>(
        AUTH_LOGIN_RESPONSE_MISSING_TOKEN_TYPE,
        "tokenType is required",
    )?;
    reject_fixture::<MeResponse>(AUTH_ME_RESPONSE_UNKNOWN_FIELD, "the me response is closed")?;
    reject_fixture::<MeResponse>(AUTH_ME_RESPONSE_MISSING_USER_UUID, "userUuid is required")?;
    reject_fixture::<TwoFactorChallengeResponse>(
        AUTH_TWO_FACTOR_CHALLENGE_NON_BOOLEAN,
        "requiresTwoFactor is a boolean",
    )?;
    reject_fixture::<TwoFactorSetupResponse>(
        AUTH_TWO_FACTOR_SETUP_MISSING_URI,
        "otpAuthUri is required",
    )?;
    println!("contract-schema: auth green fixtures accepted, red fixtures rejected");
    Ok(())
}

fn check_bridge_contract_fixtures(schema: &Value) -> Result<()> {
    for (definition, fixture) in [
        ("BridgeHandshake", BRIDGE_HANDSHAKE_GREEN),
        ("SessionStateDto", SESSION_STATE_AUTHENTICATED_GREEN),
        ("StateSnapshotDto", STATE_SNAPSHOT_GREEN),
        ("StateSnapshotRequest", STATE_SNAPSHOT_REQUEST_GREEN),
        ("CommandResultDto", COMMAND_RESULT_GREEN),
        ("DropCountersDto", DROP_COUNTERS_GREEN),
        ("BridgeTransportRequestDto", BRIDGE_TRANSPORT_REQUEST_GREEN),
        (
            "BridgeTransportRequestDto",
            BRIDGE_TRANSPORT_REQUEST_POST_EPOCHS_GREEN,
        ),
        (
            "BridgeTransportRequestDto",
            BRIDGE_TRANSPORT_REQUEST_DEVICE_PROOF_GREEN,
        ),
        (
            "BridgeTransportResponseDto",
            BRIDGE_TRANSPORT_RESPONSE_GREEN,
        ),
        ("FscpResolveRequest", FSCP_RESOLVE_REQUEST_GREEN),
        ("FscpSyncOnLoginRequest", FSCP_SYNC_ON_LOGIN_REQUEST_GREEN),
        ("FscpCheckEpochRequest", FSCP_CHECK_EPOCH_REQUEST_GREEN),
        ("FscpBootstrapResultDto", FSCP_BOOTSTRAP_RESULT_GREEN),
        ("FscpBootstrapEventDto", FSCP_BOOTSTRAP_EVENT_GREEN),
        ("FscpEpochEventDto", FSCP_EPOCH_EVENT_GREEN),
        ("FscpMaterialRequest", FSCP_MATERIAL_REQUEST_GREEN),
        ("FscpMaterialEventDto", FSCP_MATERIAL_EVENT_GREEN),
        ("SessionSignOutRequest", SESSION_SIGN_OUT_REQUEST_GREEN),
        ("BridgeApiRequestDto", BRIDGE_API_REQUEST_GREEN),
        ("BridgeApiResponseDto", BRIDGE_API_RESPONSE_GREEN),
        (
            "BridgeApiResponseHeadersDto",
            BRIDGE_API_RESPONSE_HEADERS_GREEN,
        ),
        (
            "BridgeApiTransferMetadataDto",
            BRIDGE_API_TRANSFER_METADATA_GREEN,
        ),
        ("BridgeApiUploadRequestDto", BRIDGE_API_UPLOAD_REQUEST_GREEN),
        (
            "BridgeApiDownloadRequestDto",
            BRIDGE_API_DOWNLOAD_REQUEST_GREEN,
        ),
        ("SessionSignInRequest", SESSION_SIGN_IN_REQUEST_GREEN),
        (
            "SessionTwoFactorPasswordRequest",
            SESSION_TWO_FACTOR_PASSWORD_REQUEST_GREEN,
        ),
        (
            "SessionTwoFactorCodeRequest",
            SESSION_TWO_FACTOR_CODE_REQUEST_GREEN,
        ),
        ("SessionRegisterRequest", SESSION_REGISTER_REQUEST_GREEN),
        (
            "SessionRegisterVerifyRequest",
            SESSION_REGISTER_VERIFY_REQUEST_GREEN,
        ),
        (
            "SessionRegisterCancelRequest",
            SESSION_REGISTER_CANCEL_REQUEST_GREEN,
        ),
        (
            "SessionPasswordResetStartRequest",
            SESSION_PASSWORD_RESET_START_REQUEST_GREEN,
        ),
        (
            "SessionPasswordResetVerifyRequest",
            SESSION_PASSWORD_RESET_VERIFY_REQUEST_GREEN,
        ),
        (
            "SessionPasswordResetCompleteRequest",
            SESSION_PASSWORD_RESET_COMPLETE_REQUEST_GREEN,
        ),
        (
            "SessionCompleteProfileRequest",
            SESSION_COMPLETE_PROFILE_REQUEST_GREEN,
        ),
        (
            "SessionAuthResultDto",
            SESSION_AUTH_RESULT_AUTHENTICATED_GREEN,
        ),
        ("SessionAuthResultDto", SESSION_AUTH_RESULT_REJECTED_GREEN),
        (
            "FscpV2MaterialEnsureRequest",
            FSCP_V2_MATERIAL_ENSURE_REQUEST_GREEN,
        ),
        ("FscpV2MaterialStateDto", FSCP_V2_MATERIAL_STATE_GREEN),
        ("FscpV2HandshakeDto", FSCP_V2_HANDSHAKE_GREEN),
        (
            "FscpV2EstablishOutboundRequest",
            FSCP_V2_ESTABLISH_OUTBOUND_REQUEST_GREEN,
        ),
        (
            "FscpV2EstablishInboundRequest",
            FSCP_V2_ESTABLISH_INBOUND_REQUEST_GREEN,
        ),
        ("FscpV2SessionDto", FSCP_V2_SESSION_GREEN),
        ("FscpV2SendDmRequest", FSCP_V2_SEND_DM_REQUEST_GREEN),
        ("FscpV2SentDto", FSCP_V2_SENT_GREEN),
        ("FscpV2ReceiveDmRequest", FSCP_V2_RECEIVE_DM_REQUEST_GREEN),
        ("FscpV2ReceivedDto", FSCP_V2_RECEIVED_GREEN),
        (
            "FscpV2DeviceBundlesRequest",
            FSCP_V2_DEVICE_BUNDLES_REQUEST_GREEN,
        ),
        ("FscpV2DeviceBundlesDto", FSCP_V2_DEVICE_BUNDLES_GREEN),
        ("FscpV2SafetyIdentityDto", FSCP_V2_SAFETY_IDENTITY_GREEN),
        (
            "FscpV2SafetyNumberRequest",
            FSCP_V2_SAFETY_NUMBER_REQUEST_GREEN,
        ),
        // `FscpV2SafetyNumberDto` is checked by `accept_fixture` only; the generated newtype
        // enforces length and pattern as one contract.
        ("FscpV2SendRetryRequest", FSCP_V2_SEND_RETRY_REQUEST_GREEN),
        ("FscpV2SendRetryDto", FSCP_V2_SEND_RETRY_GREEN),
        (
            "FscpV2SignDeviceApprovalRequest",
            FSCP_V2_SIGN_DEVICE_APPROVAL_REQUEST_GREEN,
        ),
        ("FscpV2DeviceApprovalDto", FSCP_V2_DEVICE_APPROVAL_GREEN),
        (
            "FscpV2SignDeviceProofRequest",
            FSCP_V2_SIGN_DEVICE_PROOF_REQUEST_GREEN,
        ),
        ("FscpV2DeviceProofDto", FSCP_V2_DEVICE_PROOF_GREEN),
        (
            "FscpV2ApplyD2dEnvelopeRequest",
            FSCP_V2_APPLY_D2D_ENVELOPE_REQUEST_GREEN,
        ),
        ("FscpV2D2dAppliedDto", FSCP_V2_D2D_APPLIED_GREEN),
        (
            "FscpV2BootstrapEpochRequest",
            FSCP_V2_BOOTSTRAP_EPOCH_REQUEST_GREEN,
        ),
        (
            "FscpV2BootstrapOutcomeDto",
            FSCP_V2_BOOTSTRAP_OUTCOME_BOOTSTRAPPED_GREEN,
        ),
        (
            "FscpV2BootstrapOutcomeDto",
            FSCP_V2_BOOTSTRAP_OUTCOME_REJECTED_GREEN,
        ),
        (
            "FscpV2PrepareD2dTargetRequest",
            FSCP_V2_PREPARE_D2D_TARGET_REQUEST_GREEN,
        ),
        (
            "FscpV2SendD2dRecoveryRequest",
            FSCP_V2_SEND_D2D_RECOVERY_REQUEST_GREEN,
        ),
        (
            "FscpV2D2dEnvelopeBuiltDto",
            FSCP_V2_D2D_ENVELOPE_BUILT_GREEN,
        ),
        (
            "FscpV2BootstrapEpochWithPasswordRequest",
            FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD_REQUEST_GREEN,
        ),
        (
            "FscpV2RestoreKeyBackupRequest",
            FSCP_V2_RESTORE_KEY_BACKUP_REQUEST_GREEN,
        ),
        (
            "FscpV2RotateKeyBackupPassphraseRequest",
            FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE_REQUEST_GREEN,
        ),
        (
            "FscpV2BackupOutcomeDto",
            FSCP_V2_BACKUP_OUTCOME_RESTORED_GREEN,
        ),
        (
            "FscpV2BackupOutcomeDto",
            FSCP_V2_BACKUP_OUTCOME_ROTATED_GREEN,
        ),
        (
            "FscpV2BackupOutcomeDto",
            FSCP_V2_BACKUP_OUTCOME_MISSING_GREEN,
        ),
        (
            "FscpV2BackupOutcomeDto",
            FSCP_V2_BACKUP_OUTCOME_REJECTED_GREEN,
        ),
    ] {
        accept_instance(BRIDGE_SCHEMA, schema, definition, fixture)?;
    }

    accept_fixture::<BridgeHandshake>(BRIDGE_HANDSHAKE_GREEN)?;
    accept_fixture::<SessionStateDto>(SESSION_STATE_AUTHENTICATED_GREEN)?;
    accept_fixture::<StateSnapshotDto>(STATE_SNAPSHOT_GREEN)?;
    accept_fixture::<StateSnapshotRequest>(STATE_SNAPSHOT_REQUEST_GREEN)?;
    accept_fixture::<CommandResultDto>(COMMAND_RESULT_GREEN)?;
    accept_fixture::<DropCountersDto>(DROP_COUNTERS_GREEN)?;
    accept_fixture::<BridgeTransportRequestDto>(BRIDGE_TRANSPORT_REQUEST_GREEN)?;
    accept_fixture::<BridgeTransportRequestDto>(BRIDGE_TRANSPORT_REQUEST_POST_EPOCHS_GREEN)?;
    accept_fixture::<BridgeTransportRequestDto>(BRIDGE_TRANSPORT_REQUEST_DEVICE_PROOF_GREEN)?;
    accept_fixture::<BridgeTransportResponseDto>(BRIDGE_TRANSPORT_RESPONSE_GREEN)?;
    accept_fixture::<FscpResolveRequest>(FSCP_RESOLVE_REQUEST_GREEN)?;
    accept_fixture::<FscpSyncOnLoginRequest>(FSCP_SYNC_ON_LOGIN_REQUEST_GREEN)?;
    accept_fixture::<FscpCheckEpochRequest>(FSCP_CHECK_EPOCH_REQUEST_GREEN)?;
    accept_fixture::<FscpBootstrapResultDto>(FSCP_BOOTSTRAP_RESULT_GREEN)?;
    accept_fixture::<FscpBootstrapEventDto>(FSCP_BOOTSTRAP_EVENT_GREEN)?;
    accept_fixture::<FscpEpochEventDto>(FSCP_EPOCH_EVENT_GREEN)?;
    accept_fixture::<FscpMaterialRequest>(FSCP_MATERIAL_REQUEST_GREEN)?;
    accept_fixture::<FscpMaterialEventDto>(FSCP_MATERIAL_EVENT_GREEN)?;
    accept_fixture::<SessionSignOutRequest>(SESSION_SIGN_OUT_REQUEST_GREEN)?;
    accept_fixture::<BridgeApiRequestDto>(BRIDGE_API_REQUEST_GREEN)?;
    accept_fixture::<BridgeApiResponseDto>(BRIDGE_API_RESPONSE_GREEN)?;
    accept_fixture::<BridgeApiResponseHeadersDto>(BRIDGE_API_RESPONSE_HEADERS_GREEN)?;
    accept_fixture::<BridgeApiTransferMetadataDto>(BRIDGE_API_TRANSFER_METADATA_GREEN)?;
    accept_fixture::<BridgeApiUploadRequestDto>(BRIDGE_API_UPLOAD_REQUEST_GREEN)?;
    accept_fixture::<BridgeApiDownloadRequestDto>(BRIDGE_API_DOWNLOAD_REQUEST_GREEN)?;
    accept_fixture::<SessionSignInRequest>(SESSION_SIGN_IN_REQUEST_GREEN)?;
    accept_fixture::<SessionTwoFactorPasswordRequest>(SESSION_TWO_FACTOR_PASSWORD_REQUEST_GREEN)?;
    accept_fixture::<SessionTwoFactorCodeRequest>(SESSION_TWO_FACTOR_CODE_REQUEST_GREEN)?;
    accept_fixture::<SessionRegisterRequest>(SESSION_REGISTER_REQUEST_GREEN)?;
    accept_fixture::<SessionRegisterVerifyRequest>(SESSION_REGISTER_VERIFY_REQUEST_GREEN)?;
    accept_fixture::<SessionRegisterCancelRequest>(SESSION_REGISTER_CANCEL_REQUEST_GREEN)?;
    accept_fixture::<SessionPasswordResetStartRequest>(SESSION_PASSWORD_RESET_START_REQUEST_GREEN)?;
    accept_fixture::<SessionPasswordResetVerifyRequest>(
        SESSION_PASSWORD_RESET_VERIFY_REQUEST_GREEN,
    )?;
    accept_fixture::<SessionPasswordResetCompleteRequest>(
        SESSION_PASSWORD_RESET_COMPLETE_REQUEST_GREEN,
    )?;
    accept_fixture::<SessionCompleteProfileRequest>(SESSION_COMPLETE_PROFILE_REQUEST_GREEN)?;
    accept_fixture::<SessionAuthResultDto>(SESSION_AUTH_RESULT_AUTHENTICATED_GREEN)?;
    accept_fixture::<SessionAuthResultDto>(SESSION_AUTH_RESULT_REJECTED_GREEN)?;
    for fixture in [
        SESSION_AUTH_RESULT_AUTHENTICATED_GREEN,
        SESSION_AUTH_RESULT_REJECTED_GREEN,
    ] {
        let outcome = serde_json::from_value::<SessionAuthResultDto>(read_json(fixture)?)
            .with_context(|| format!("{fixture}: green auth result must decode"))?;
        if !session_auth_result_consistent(&outcome) {
            bail!("{fixture}: green auth result violates the status/errorCode invariant");
        }
    }
    for fixture in [
        SESSION_AUTH_RESULT_REJECTED_WITHOUT_CODE,
        SESSION_AUTH_RESULT_AUTHENTICATED_WITH_CODE,
    ] {
        let outcome = serde_json::from_value::<SessionAuthResultDto>(read_json(fixture)?)
            .with_context(|| {
                format!("{fixture}: invariant red fixture must still decode as an auth result")
            })?;
        if session_auth_result_consistent(&outcome) {
            bail!(
                "{fixture}: the auth result violates the status/errorCode invariant but was consistent"
            );
        }
    }
    accept_fixture::<FscpV2MaterialEnsureRequest>(FSCP_V2_MATERIAL_ENSURE_REQUEST_GREEN)?;
    accept_fixture::<FscpV2MaterialStateDto>(FSCP_V2_MATERIAL_STATE_GREEN)?;
    accept_fixture::<FscpV2HandshakeDto>(FSCP_V2_HANDSHAKE_GREEN)?;
    accept_fixture::<FscpV2EstablishOutboundRequest>(FSCP_V2_ESTABLISH_OUTBOUND_REQUEST_GREEN)?;
    accept_fixture::<FscpV2EstablishInboundRequest>(FSCP_V2_ESTABLISH_INBOUND_REQUEST_GREEN)?;
    accept_fixture::<FscpV2SessionDto>(FSCP_V2_SESSION_GREEN)?;
    accept_fixture::<FscpV2SendDmRequest>(FSCP_V2_SEND_DM_REQUEST_GREEN)?;
    accept_fixture::<FscpV2SentDto>(FSCP_V2_SENT_GREEN)?;
    accept_fixture::<FscpV2ReceiveDmRequest>(FSCP_V2_RECEIVE_DM_REQUEST_GREEN)?;
    accept_fixture::<FscpV2ReceivedDto>(FSCP_V2_RECEIVED_GREEN)?;
    accept_fixture::<FscpV2DeviceBundlesRequest>(FSCP_V2_DEVICE_BUNDLES_REQUEST_GREEN)?;
    accept_fixture::<FscpV2DeviceBundlesDto>(FSCP_V2_DEVICE_BUNDLES_GREEN)?;
    accept_fixture::<FscpV2SafetyIdentityDto>(FSCP_V2_SAFETY_IDENTITY_GREEN)?;
    accept_fixture::<FscpV2SafetyNumberRequest>(FSCP_V2_SAFETY_NUMBER_REQUEST_GREEN)?;
    accept_fixture::<FscpV2SafetyNumberDto>(FSCP_V2_SAFETY_NUMBER_GREEN)?;
    accept_fixture::<FscpV2SendRetryRequest>(FSCP_V2_SEND_RETRY_REQUEST_GREEN)?;
    accept_fixture::<FscpV2SendRetryDto>(FSCP_V2_SEND_RETRY_GREEN)?;
    accept_fixture::<FscpV2SignDeviceApprovalRequest>(FSCP_V2_SIGN_DEVICE_APPROVAL_REQUEST_GREEN)?;
    accept_fixture::<FscpV2DeviceApprovalDto>(FSCP_V2_DEVICE_APPROVAL_GREEN)?;
    accept_fixture::<FscpV2SignDeviceProofRequest>(FSCP_V2_SIGN_DEVICE_PROOF_REQUEST_GREEN)?;
    accept_fixture::<FscpV2DeviceProofDto>(FSCP_V2_DEVICE_PROOF_GREEN)?;
    accept_fixture::<FscpV2ApplyD2dEnvelopeRequest>(FSCP_V2_APPLY_D2D_ENVELOPE_REQUEST_GREEN)?;
    accept_fixture::<FscpV2D2dAppliedDto>(FSCP_V2_D2D_APPLIED_GREEN)?;
    accept_fixture::<FscpV2BootstrapEpochRequest>(FSCP_V2_BOOTSTRAP_EPOCH_REQUEST_GREEN)?;
    accept_fixture::<FscpV2BootstrapOutcomeDto>(FSCP_V2_BOOTSTRAP_OUTCOME_BOOTSTRAPPED_GREEN)?;
    accept_fixture::<FscpV2BootstrapOutcomeDto>(FSCP_V2_BOOTSTRAP_OUTCOME_REJECTED_GREEN)?;
    accept_fixture::<FscpV2PrepareD2dTargetRequest>(FSCP_V2_PREPARE_D2D_TARGET_REQUEST_GREEN)?;
    accept_fixture::<FscpV2D2dTargetPreparedDto>(FSCP_V2_D2D_TARGET_PREPARED_GREEN)?;
    accept_fixture::<FscpV2SendD2dRecoveryRequest>(FSCP_V2_SEND_D2D_RECOVERY_REQUEST_GREEN)?;
    accept_fixture::<FscpV2D2dEnvelopeBuiltDto>(FSCP_V2_D2D_ENVELOPE_BUILT_GREEN)?;
    accept_fixture::<FscpV2BootstrapEpochWithPasswordRequest>(
        FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD_REQUEST_GREEN,
    )?;
    accept_fixture::<FscpV2RestoreKeyBackupRequest>(FSCP_V2_RESTORE_KEY_BACKUP_REQUEST_GREEN)?;
    accept_fixture::<FscpV2RotateKeyBackupPassphraseRequest>(
        FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE_REQUEST_GREEN,
    )?;
    accept_fixture::<FscpV2BackupOutcomeDto>(FSCP_V2_BACKUP_OUTCOME_RESTORED_GREEN)?;
    accept_fixture::<FscpV2BackupOutcomeDto>(FSCP_V2_BACKUP_OUTCOME_ROTATED_GREEN)?;
    accept_fixture::<FscpV2BackupOutcomeDto>(FSCP_V2_BACKUP_OUTCOME_MISSING_GREEN)?;
    accept_fixture::<FscpV2BackupOutcomeDto>(FSCP_V2_BACKUP_OUTCOME_REJECTED_GREEN)?;
    for fixture in [
        FSCP_V2_BACKUP_OUTCOME_RESTORED_GREEN,
        FSCP_V2_BACKUP_OUTCOME_ROTATED_GREEN,
        FSCP_V2_BACKUP_OUTCOME_MISSING_GREEN,
        FSCP_V2_BACKUP_OUTCOME_REJECTED_GREEN,
    ] {
        let outcome = serde_json::from_value::<FscpV2BackupOutcomeDto>(read_json(fixture)?)
            .with_context(|| format!("{fixture}: green backup outcome must decode"))?;
        if !backup_outcome_consistent(&outcome) {
            bail!("{fixture}: green backup outcome violates the status/code invariant");
        }
    }
    for fixture in [
        FSCP_V2_BOOTSTRAP_OUTCOME_BOOTSTRAPPED_GREEN,
        FSCP_V2_BOOTSTRAP_OUTCOME_REJECTED_GREEN,
    ] {
        let outcome = serde_json::from_value::<FscpV2BootstrapOutcomeDto>(read_json(fixture)?)
            .with_context(|| format!("{fixture}: green bootstrap outcome must decode"))?;
        if !bootstrap_outcome_consistent(&outcome) {
            bail!(
                "{fixture}: green bootstrap outcome violates the bootstrapped/rejected invariant"
            );
        }
    }
    for fixture in [
        FSCP_V2_BOOTSTRAP_OUTCOME_BOOTSTRAPPED_WITH_CODE,
        FSCP_V2_BOOTSTRAP_OUTCOME_REJECTED_WITH_EPOCH,
    ] {
        let outcome = serde_json::from_value::<FscpV2BootstrapOutcomeDto>(read_json(fixture)?)
            .with_context(|| {
                format!("{fixture}: invariant red fixture must still decode as an outcome")
            })?;
        if bootstrap_outcome_consistent(&outcome) {
            bail!(
                "{fixture}: the outcome violates the bootstrapped/rejected invariant but was consistent"
            );
        }
    }
    let prepare_green: FscpV2PrepareD2dTargetRequest =
        serde_json::from_value(read_json(FSCP_V2_PREPARE_D2D_TARGET_REQUEST_GREEN)?)
            .with_context(|| "green prepare D2D target request must decode")?;
    if !d2d_approver_fields_consistent(
        prepare_green.approver_bundle.is_some(),
        prepare_green.approver_status.is_some(),
    ) {
        bail!("the green prepare D2D target request violates the approver pair invariant");
    }
    let send_green: FscpV2SendD2dRecoveryRequest =
        serde_json::from_value(read_json(FSCP_V2_SEND_D2D_RECOVERY_REQUEST_GREEN)?)
            .with_context(|| "green send D2D recovery request must decode")?;
    if !d2d_approver_fields_consistent(
        send_green.approver_bundle.is_some(),
        send_green.approver_status.is_some(),
    ) {
        bail!("the green send D2D recovery request violates the approver pair invariant");
    }
    for fixture in [
        FSCP_V2_PREPARE_D2D_TARGET_REQUEST_APPROVER_BUNDLE_WITHOUT_STATUS,
        FSCP_V2_PREPARE_D2D_TARGET_REQUEST_APPROVER_STATUS_WITHOUT_BUNDLE,
    ] {
        let request: FscpV2PrepareD2dTargetRequest = serde_json::from_value(read_json(fixture)?)
            .with_context(|| {
                format!("{fixture}: invariant red fixture must still decode as a prepare request")
            })?;
        if d2d_approver_fields_consistent(
            request.approver_bundle.is_some(),
            request.approver_status.is_some(),
        ) {
            bail!(
                "{fixture}: the prepare request violates the approver pair invariant but was consistent"
            );
        }
    }
    for fixture in [
        FSCP_V2_SEND_D2D_RECOVERY_REQUEST_APPROVER_BUNDLE_WITHOUT_STATUS,
        FSCP_V2_SEND_D2D_RECOVERY_REQUEST_APPROVER_STATUS_WITHOUT_BUNDLE,
    ] {
        let request: FscpV2SendD2dRecoveryRequest = serde_json::from_value(read_json(fixture)?)
            .with_context(|| {
                format!("{fixture}: invariant red fixture must still decode as a send request")
            })?;
        if d2d_approver_fields_consistent(
            request.approver_bundle.is_some(),
            request.approver_status.is_some(),
        ) {
            bail!(
                "{fixture}: the send request violates the approver pair invariant but was consistent"
            );
        }
    }

    for (definition, fixture, why) in [
        (
            "BridgeHandshake",
            BRIDGE_HANDSHAKE_BLANK_BUILD_ID,
            "ui_build_id cannot be blank",
        ),
        (
            "BridgeHandshake",
            BRIDGE_HANDSHAKE_ZERO_VERSION,
            "the ABI version starts at 1",
        ),
        (
            "BridgeHandshake",
            BRIDGE_HANDSHAKE_UNKNOWN_FIELD,
            "the handshake is a closed envelope",
        ),
        (
            "SessionStateDto",
            SESSION_STATE_MISSING_TWO_FACTOR,
            "every session field is explicit",
        ),
        (
            "SessionStateDto",
            SESSION_STATE_UNKNOWN_STATUS,
            "the session status vocabulary is closed",
        ),
        (
            "StateSnapshotDto",
            STATE_SNAPSHOT_MISSING_GENERATION,
            "a snapshot always carries its generation",
        ),
        (
            "StateSnapshotRequest",
            STATE_SNAPSHOT_REQUEST_EMPTY,
            "a snapshot request names at least one kind",
        ),
        (
            "StateSnapshotRequest",
            STATE_SNAPSHOT_REQUEST_UNKNOWN_KIND,
            "the state kind vocabulary is closed",
        ),
        (
            "CommandResultDto",
            COMMAND_RESULT_UNKNOWN_STATUS,
            "the command status vocabulary is closed",
        ),
        (
            "CommandResultDto",
            COMMAND_RESULT_NEGATIVE_REQUEST_ID,
            "request ids are non-negative",
        ),
        (
            "DropCountersDto",
            DROP_COUNTERS_NEGATIVE,
            "drop counters are non-negative",
        ),
        (
            "BridgeTransportRequestDto",
            BRIDGE_TRANSPORT_REQUEST_UNKNOWN_OPERATION,
            "the transport operation vocabulary is closed",
        ),
        (
            "BridgeTransportRequestDto",
            BRIDGE_TRANSPORT_REQUEST_NEGATIVE_ID,
            "transport ids are non-negative",
        ),
        (
            "BridgeTransportRequestDto",
            BRIDGE_TRANSPORT_REQUEST_UNKNOWN_FIELD,
            "transport requests are closed and carry no private key",
        ),
        (
            "BridgeTransportRequestDto",
            BRIDGE_TRANSPORT_REQUEST_BAD_PROOF_TYPE,
            "device proof request fields are nullable strings",
        ),
        (
            "BridgeTransportResponseDto",
            BRIDGE_TRANSPORT_RESPONSE_UNKNOWN_OUTCOME,
            "the transport outcome vocabulary is closed",
        ),
        (
            "BridgeTransportResponseDto",
            BRIDGE_TRANSPORT_RESPONSE_STATUS_OUT_OF_RANGE,
            "a HTTP status stays within 100..=599",
        ),
        (
            "FscpResolveRequest",
            FSCP_RESOLVE_REQUEST_EMPTY_OWNER,
            "a resolve always names its owner",
        ),
        (
            "FscpResolveRequest",
            FSCP_RESOLVE_REQUEST_UNKNOWN_FIELD,
            "the resolve request is closed",
        ),
        (
            "FscpSyncOnLoginRequest",
            FSCP_SYNC_ON_LOGIN_REQUEST_MISSING_FLAG,
            "every login-sync switch is explicit",
        ),
        (
            "FscpCheckEpochRequest",
            FSCP_CHECK_EPOCH_REQUEST_NEGATIVE_EPOCH,
            "epoch counters are non-negative",
        ),
        (
            "FscpBootstrapResultDto",
            FSCP_BOOTSTRAP_RESULT_UNKNOWN_STATUS,
            "the bootstrap status vocabulary is closed",
        ),
        (
            "FscpBootstrapEventDto",
            FSCP_BOOTSTRAP_EVENT_MISSING_BOOTSTRAP,
            "a bootstrap event always carries its outcome",
        ),
        (
            "FscpEpochEventDto",
            FSCP_EPOCH_EVENT_UNKNOWN_STATUS,
            "the epoch status vocabulary is closed",
        ),
        (
            "FscpMaterialRequest",
            FSCP_MATERIAL_REQUEST_EMPTY_OWNER,
            "a material request always names its owner",
        ),
        (
            "FscpMaterialEventDto",
            FSCP_MATERIAL_EVENT_NEGATIVE_REQUEST_ID,
            "request ids are non-negative",
        ),
        (
            "SessionSignOutRequest",
            SESSION_SIGN_OUT_REQUEST_MISSING_WIPE_FLAG,
            "the sign-out wipe switch is explicit",
        ),
        (
            "BridgeApiRequestDto",
            BRIDGE_API_REQUEST_UNKNOWN_METHOD,
            "the API proxy method vocabulary is closed",
        ),
        (
            "BridgeApiRequestDto",
            BRIDGE_API_REQUEST_ORIGIN_PATH,
            "pathAndQuery is an origin-less relative path",
        ),
        (
            "BridgeApiRequestDto",
            BRIDGE_API_REQUEST_UNKNOWN_FIELD,
            "the API request is closed and carries no origin",
        ),
        (
            "BridgeApiResponseDto",
            BRIDGE_API_RESPONSE_STATUS_OUT_OF_RANGE,
            "an API status stays within 100..=599",
        ),
        (
            "BridgeApiResponseDto",
            BRIDGE_API_RESPONSE_UNKNOWN_FIELD,
            "the API response is closed and carries no cookie header",
        ),
        (
            "BridgeApiResponseHeadersDto",
            BRIDGE_API_RESPONSE_HEADERS_CREDENTIAL_HEADER,
            "credential-bearing response headers are not representable",
        ),
        (
            "BridgeApiTransferMetadataDto",
            BRIDGE_API_TRANSFER_METADATA_NEGATIVE_CONTENT_LENGTH,
            "transfer content lengths are non-negative",
        ),
        (
            "BridgeApiUploadRequestDto",
            BRIDGE_API_UPLOAD_REQUEST_MISSING_HANDLE,
            "an upload names its sandbox file handle",
        ),
        (
            "BridgeApiUploadRequestDto",
            BRIDGE_API_UPLOAD_REQUEST_UNKNOWN_FIELD,
            "the upload request is closed and carries no body",
        ),
        (
            "BridgeApiDownloadRequestDto",
            BRIDGE_API_DOWNLOAD_REQUEST_ORIGIN_PATH,
            "pathAndQuery is an origin-less relative path",
        ),
        (
            "BridgeApiDownloadRequestDto",
            BRIDGE_API_DOWNLOAD_REQUEST_MISSING_METADATA,
            "a download transfer carries its metadata object",
        ),
        (
            "SessionSignInRequest",
            SESSION_SIGN_IN_REQUEST_MISSING_PASSWORD,
            "sign-in always carries the user password input",
        ),
        (
            "SessionSignInRequest",
            SESSION_SIGN_IN_REQUEST_UNKNOWN_FIELD,
            "the sign-in request is closed and carries no token",
        ),
        (
            "SessionTwoFactorPasswordRequest",
            SESSION_TWO_FACTOR_PASSWORD_REQUEST_BLANK_PASSWORD,
            "the two-factor password variant requires a non-empty password",
        ),
        (
            "SessionTwoFactorCodeRequest",
            SESSION_TWO_FACTOR_CODE_REQUEST_BLANK_CODE,
            "the two-factor code variant requires a non-empty code",
        ),
        (
            "SessionRegisterRequest",
            SESSION_REGISTER_REQUEST_MISSING_EMAIL,
            "registration always names its email",
        ),
        (
            "SessionRegisterVerifyRequest",
            SESSION_REGISTER_VERIFY_REQUEST_MISSING_CODE,
            "registration verification always carries the code",
        ),
        (
            "SessionRegisterCancelRequest",
            SESSION_REGISTER_CANCEL_REQUEST_BLANK_EMAIL,
            "registration cancellation names a non-empty email",
        ),
        (
            "SessionPasswordResetStartRequest",
            SESSION_PASSWORD_RESET_START_REQUEST_BLANK_EMAIL,
            "password reset start names a non-empty email",
        ),
        (
            "SessionPasswordResetVerifyRequest",
            SESSION_PASSWORD_RESET_VERIFY_REQUEST_MISSING_CODE,
            "password reset verification always carries the code",
        ),
        (
            "SessionPasswordResetCompleteRequest",
            SESSION_PASSWORD_RESET_COMPLETE_REQUEST_BLANK_PASSWORD,
            "password reset completion requires a non-empty new password",
        ),
        (
            "SessionCompleteProfileRequest",
            SESSION_COMPLETE_PROFILE_REQUEST_MISSING_USERNAME,
            "profile completion always names the username",
        ),
        (
            "SessionAuthResultDto",
            SESSION_AUTH_RESULT_UNKNOWN_STATUS,
            "the session auth status vocabulary is closed",
        ),
        (
            "SessionAuthResultDto",
            SESSION_AUTH_RESULT_UNKNOWN_ERROR_CODE,
            "the session auth error vocabulary is closed",
        ),
        (
            "SessionAuthResultDto",
            SESSION_AUTH_RESULT_UNKNOWN_FIELD,
            "the session auth result is closed and carries no token",
        ),
        (
            "SessionAuthResultDto",
            SESSION_AUTH_RESULT_NEGATIVE_REQUEST_ID,
            "request ids are non-negative",
        ),
        (
            "FscpV2MaterialEnsureRequest",
            FSCP_V2_MATERIAL_ENSURE_REQUEST_UNKNOWN_FIELD,
            "a material request carries no key material and no undeclared field",
        ),
        (
            "FscpV2MaterialStateDto",
            FSCP_V2_MATERIAL_STATE_NEGATIVE_REQUEST_ID,
            "request ids are non-negative",
        ),
        (
            "FscpV2HandshakeDto",
            FSCP_V2_HANDSHAKE_MISSING_CIPHERTEXT,
            "the PQXDH transcript needs both public halves",
        ),
        (
            "FscpV2EstablishOutboundRequest",
            FSCP_V2_ESTABLISH_OUTBOUND_REQUEST_MISSING_OWNER,
            "an establishment always names its owner",
        ),
        (
            "FscpV2EstablishInboundRequest",
            FSCP_V2_ESTABLISH_INBOUND_REQUEST_MISSING_HANDSHAKE,
            "an inbound establishment answers a handshake",
        ),
        (
            "FscpV2SessionDto",
            FSCP_V2_SESSION_UNKNOWN_FIELD,
            "a session event never carries ratchet state",
        ),
        (
            "FscpV2SendDmRequest",
            FSCP_V2_SEND_DM_REQUEST_PLAINTEXT_NOT_OBJECT,
            "the plaintext is a compact JSON object",
        ),
        (
            "FscpV2SentDto",
            FSCP_V2_SENT_NEGATIVE_REQUEST_ID,
            "request ids are non-negative",
        ),
        (
            "FscpV2ReceiveDmRequest",
            FSCP_V2_RECEIVE_DM_REQUEST_UNKNOWN_STATUS,
            "the sender device status vocabulary is closed",
        ),
        (
            "FscpV2ReceivedDto",
            FSCP_V2_RECEIVED_UNKNOWN_OUTCOME,
            "the receive outcome vocabulary is closed",
        ),
        (
            "FscpV2DeviceBundlesRequest",
            FSCP_V2_DEVICE_BUNDLES_REQUEST_UNKNOWN_FIELD,
            "the device-bundle request is closed",
        ),
        (
            "FscpV2DeviceBundlesDto",
            FSCP_V2_DEVICE_BUNDLES_MISSING_ACTIVE_BUNDLE,
            "both public device bundles are explicit",
        ),
        (
            "FscpV2DeviceBundlesDto",
            FSCP_V2_DEVICE_BUNDLES_NULL_ACTIVE_BUNDLE,
            "both public device bundles are non-nullable",
        ),
        (
            "FscpV2SafetyIdentityDto",
            FSCP_V2_SAFETY_IDENTITY_MISSING_EPOCH,
            "the safety identity requires its key epoch",
        ),
        (
            "FscpV2SafetyNumberRequest",
            FSCP_V2_SAFETY_NUMBER_REQUEST_UNKNOWN_FIELD,
            "the safety-number request is closed",
        ),
        // `FscpV2SafetyNumberDto` is rejected by `reject_fixture` only; see the green list.
        (
            "FscpV2SendRetryRequest",
            FSCP_V2_SEND_RETRY_REQUEST_UNKNOWN_OUTCOME,
            "the send-attempt outcome vocabulary is closed",
        ),
        (
            "FscpV2SendRetryDto",
            FSCP_V2_SEND_RETRY_UNKNOWN_ACTION,
            "the send-retry action vocabulary is closed",
        ),
        (
            "FscpV2SignDeviceApprovalRequest",
            FSCP_V2_SIGN_DEVICE_APPROVAL_REQUEST_UNKNOWN_STATUS,
            "the device-approver status vocabulary is closed",
        ),
        (
            "FscpV2SignDeviceApprovalRequest",
            FSCP_V2_SIGN_DEVICE_APPROVAL_REQUEST_MISSING_NEW_DEVICE_KEY,
            "every device-approval request field is required",
        ),
        (
            "FscpV2DeviceApprovalDto",
            FSCP_V2_DEVICE_APPROVAL_UNKNOWN_FIELD,
            "the device-approval event is closed and carries no private key",
        ),
        (
            "FscpV2DeviceApprovalDto",
            FSCP_V2_DEVICE_APPROVAL_NEGATIVE_REQUEST_ID,
            "request ids are non-negative",
        ),
        (
            "FscpV2SignDeviceProofRequest",
            FSCP_V2_SIGN_DEVICE_PROOF_REQUEST_UNKNOWN_FIELD,
            "the device proof request is closed and carries no private key",
        ),
        (
            "FscpV2SignDeviceProofRequest",
            FSCP_V2_SIGN_DEVICE_PROOF_REQUEST_MISSING_PATH,
            "every device proof request field is required",
        ),
        (
            "FscpV2DeviceProofDto",
            FSCP_V2_DEVICE_PROOF_UNKNOWN_FIELD,
            "the device proof event is closed and carries no private key",
        ),
        (
            "FscpV2DeviceProofDto",
            FSCP_V2_DEVICE_PROOF_NEGATIVE_REQUEST_ID,
            "request ids are non-negative",
        ),
        (
            "FscpV2ApplyD2dEnvelopeRequest",
            FSCP_V2_APPLY_D2D_ENVELOPE_REQUEST_UNKNOWN_FIELD,
            "the D2D envelope request is closed and carries no private key",
        ),
        (
            "FscpV2ApplyD2dEnvelopeRequest",
            FSCP_V2_APPLY_D2D_ENVELOPE_REQUEST_NON_OBJECT_ENVELOPE,
            "the sealed D2D envelope is a JSON object",
        ),
        (
            "FscpV2ApplyD2dEnvelopeRequest",
            FSCP_V2_APPLY_D2D_ENVELOPE_REQUEST_NEGATIVE_EXPIRY,
            "the envelope expiry is non-negative Unix seconds",
        ),
        (
            "FscpV2D2dAppliedDto",
            FSCP_V2_D2D_APPLIED_UNKNOWN_FIELD,
            "the D2D applied event is closed and carries no ratchet state",
        ),
        (
            "FscpV2D2dAppliedDto",
            FSCP_V2_D2D_APPLIED_NEGATIVE_REQUEST_ID,
            "request ids are non-negative",
        ),
        (
            "FscpV2D2dAppliedDto",
            FSCP_V2_D2D_APPLIED_NEGATIVE_EPOCHS,
            "the applied epoch count is non-negative",
        ),
        (
            "FscpV2BootstrapEpochRequest",
            FSCP_V2_BOOTSTRAP_EPOCH_REQUEST_UNKNOWN_FIELD,
            "the bootstrap request is closed and carries no passphrase or secret",
        ),
        (
            "FscpV2BootstrapEpochRequest",
            FSCP_V2_BOOTSTRAP_EPOCH_REQUEST_MISSING_FIELD,
            "every bootstrap request field is required",
        ),
        (
            "FscpV2BootstrapEpochRequest",
            FSCP_V2_BOOTSTRAP_EPOCH_REQUEST_TOO_MANY_PREKEYS,
            "the one-time pre-key pool is capped at 48",
        ),
        (
            "FscpV2BootstrapEpochRequest",
            FSCP_V2_BOOTSTRAP_EPOCH_REQUEST_DUPLICATE_PREKEY,
            "the one-time pre-key pool is unique",
        ),
        (
            "FscpV2BootstrapOutcomeDto",
            FSCP_V2_BOOTSTRAP_OUTCOME_UNKNOWN_STATUS,
            "the bootstrap status vocabulary is closed",
        ),
        (
            "FscpV2BootstrapOutcomeDto",
            FSCP_V2_BOOTSTRAP_OUTCOME_UNKNOWN_CODE,
            "the bootstrap refusal code vocabulary is closed",
        ),
        (
            "FscpV2BootstrapOutcomeDto",
            FSCP_V2_BOOTSTRAP_OUTCOME_UNKNOWN_FIELD,
            "the bootstrap outcome is closed and carries no passphrase or secret",
        ),
        (
            "FscpV2BootstrapOutcomeDto",
            FSCP_V2_BOOTSTRAP_OUTCOME_NEGATIVE_REQUEST_ID,
            "request ids are non-negative",
        ),
        (
            "FscpV2BootstrapOutcomeDto",
            FSCP_V2_BOOTSTRAP_OUTCOME_MISSING_EPOCH,
            "the outcome always carries its nullable epoch id",
        ),
        (
            "FscpV2PrepareD2dTargetRequest",
            FSCP_V2_PREPARE_D2D_TARGET_REQUEST_UNKNOWN_FIELD,
            "the prepare D2D target request is closed and carries no secret",
        ),
        (
            "FscpV2PrepareD2dTargetRequest",
            FSCP_V2_PREPARE_D2D_TARGET_REQUEST_MISSING_FIELD,
            "every prepare D2D target request field is required",
        ),
        (
            "FscpV2PrepareD2dTargetRequest",
            FSCP_V2_PREPARE_D2D_TARGET_REQUEST_NON_OBJECT_TARGET_BUNDLE,
            "the target bundle is a JSON object",
        ),
        (
            "FscpV2PrepareD2dTargetRequest",
            FSCP_V2_PREPARE_D2D_TARGET_REQUEST_NON_OBJECT_APPROVE_RECORD,
            "the approve record is a JSON object or null",
        ),
        (
            "FscpV2PrepareD2dTargetRequest",
            FSCP_V2_PREPARE_D2D_TARGET_REQUEST_NON_OBJECT_APPROVER_BUNDLE,
            "the approver bundle is a JSON object or null",
        ),
        (
            "FscpV2PrepareD2dTargetRequest",
            FSCP_V2_PREPARE_D2D_TARGET_REQUEST_UNKNOWN_STATUS,
            "the stored device status vocabulary is closed",
        ),
        (
            "FscpV2SendD2dRecoveryRequest",
            FSCP_V2_SEND_D2D_RECOVERY_REQUEST_UNKNOWN_FIELD,
            "the send D2D recovery request is closed and carries no approval token",
        ),
        (
            "FscpV2SendD2dRecoveryRequest",
            FSCP_V2_SEND_D2D_RECOVERY_REQUEST_MISSING_FIELD,
            "every send D2D recovery request field is required",
        ),
        (
            "FscpV2SendD2dRecoveryRequest",
            FSCP_V2_SEND_D2D_RECOVERY_REQUEST_NON_OBJECT_TARGET_BUNDLE,
            "the target bundle is a JSON object",
        ),
        (
            "FscpV2SendD2dRecoveryRequest",
            FSCP_V2_SEND_D2D_RECOVERY_REQUEST_UNKNOWN_STATUS,
            "the stored device status vocabulary is closed",
        ),
        (
            "FscpV2D2dEnvelopeBuiltDto",
            FSCP_V2_D2D_ENVELOPE_BUILT_UNKNOWN_FIELD,
            "the built envelope event is closed and carries no approval token",
        ),
        (
            "FscpV2D2dEnvelopeBuiltDto",
            FSCP_V2_D2D_ENVELOPE_BUILT_NEGATIVE_REQUEST_ID,
            "request ids are non-negative",
        ),
        (
            "FscpV2D2dEnvelopeBuiltDto",
            FSCP_V2_D2D_ENVELOPE_BUILT_NON_OBJECT_ENVELOPE,
            "the D2D envelope is a JSON object",
        ),
        (
            "FscpV2D2dEnvelopeBuiltDto",
            FSCP_V2_D2D_ENVELOPE_BUILT_BLANK_RECOVERY_REQUEST_ID,
            "the recoveryRequestId is a non-empty string",
        ),
        (
            "FscpV2BootstrapEpochWithPasswordRequest",
            FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD_REQUEST_UNKNOWN_FIELD,
            "the password-bound bootstrap request is closed and carries no private key",
        ),
        (
            "FscpV2BootstrapEpochWithPasswordRequest",
            FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD_REQUEST_MISSING_FIELD,
            "every password-bound bootstrap request field is required",
        ),
        (
            "FscpV2BootstrapEpochWithPasswordRequest",
            FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD_REQUEST_UNKNOWN_STATE,
            "the bootstrap flow-state vocabulary is closed",
        ),
        (
            "FscpV2RestoreKeyBackupRequest",
            FSCP_V2_RESTORE_KEY_BACKUP_REQUEST_UNKNOWN_FIELD,
            "the restore backup request is closed and carries no passphrase",
        ),
        (
            "FscpV2RestoreKeyBackupRequest",
            FSCP_V2_RESTORE_KEY_BACKUP_REQUEST_MISSING_PASSWORD,
            "every restore backup request field is required",
        ),
        (
            "FscpV2RotateKeyBackupPassphraseRequest",
            FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE_REQUEST_UNKNOWN_FIELD,
            "the rotate passphrase request is closed and carries no private key",
        ),
        (
            "FscpV2RotateKeyBackupPassphraseRequest",
            FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE_REQUEST_MISSING_NEW_PASSWORD,
            "every rotate passphrase request field is required",
        ),
        (
            "FscpV2BackupOutcomeDto",
            FSCP_V2_BACKUP_OUTCOME_UNKNOWN_STATUS,
            "the backup outcome status vocabulary is closed",
        ),
        (
            "FscpV2BackupOutcomeDto",
            FSCP_V2_BACKUP_OUTCOME_UNKNOWN_CODE,
            "the backup outcome refusal code vocabulary is closed",
        ),
        (
            "FscpV2BackupOutcomeDto",
            FSCP_V2_BACKUP_OUTCOME_NEGATIVE_REVISION,
            "backup revisions are non-negative",
        ),
        (
            "FscpV2BackupOutcomeDto",
            FSCP_V2_BACKUP_OUTCOME_MISSING_FIELD,
            "the backup outcome always carries its fields explicitly",
        ),
    ] {
        reject_instance(BRIDGE_SCHEMA, schema, definition, fixture, why)?;
    }

    reject_fixture::<BridgeHandshake>(
        BRIDGE_HANDSHAKE_BLANK_BUILD_ID,
        "ui_build_id cannot be blank",
    )?;
    reject_fixture::<BridgeHandshake>(
        BRIDGE_HANDSHAKE_ZERO_VERSION,
        "the ABI version starts at 1",
    )?;
    reject_fixture::<BridgeHandshake>(
        BRIDGE_HANDSHAKE_UNKNOWN_FIELD,
        "the handshake is a closed envelope",
    )?;
    reject_fixture::<SessionStateDto>(
        SESSION_STATE_MISSING_TWO_FACTOR,
        "every session field is explicit",
    )?;
    reject_fixture::<StateSnapshotDto>(
        STATE_SNAPSHOT_MISSING_GENERATION,
        "a snapshot always carries its generation",
    )?;
    reject_fixture::<CommandResultDto>(
        COMMAND_RESULT_NEGATIVE_REQUEST_ID,
        "request ids are non-negative",
    )?;
    reject_fixture::<DropCountersDto>(DROP_COUNTERS_NEGATIVE, "drop counters are non-negative")?;
    reject_fixture::<FscpMaterialRequest>(
        FSCP_MATERIAL_REQUEST_EMPTY_OWNER,
        "a material request always names its owner",
    )?;
    reject_fixture::<FscpMaterialEventDto>(
        FSCP_MATERIAL_EVENT_NEGATIVE_REQUEST_ID,
        "request ids are non-negative",
    )?;
    reject_fixture::<SessionSignOutRequest>(
        SESSION_SIGN_OUT_REQUEST_MISSING_WIPE_FLAG,
        "the sign-out wipe switch is explicit",
    )?;
    reject_fixture::<BridgeApiRequestDto>(
        BRIDGE_API_REQUEST_UNKNOWN_METHOD,
        "the API proxy method vocabulary is closed",
    )?;
    reject_fixture::<BridgeApiRequestDto>(
        BRIDGE_API_REQUEST_ORIGIN_PATH,
        "pathAndQuery is an origin-less relative path",
    )?;
    reject_fixture::<BridgeApiRequestDto>(
        BRIDGE_API_REQUEST_UNKNOWN_FIELD,
        "the API request is closed and carries no origin",
    )?;

    reject_fixture::<BridgeApiResponseDto>(
        BRIDGE_API_RESPONSE_UNKNOWN_FIELD,
        "the API response is closed and carries no cookie header",
    )?;
    reject_fixture::<BridgeApiResponseHeadersDto>(
        BRIDGE_API_RESPONSE_HEADERS_CREDENTIAL_HEADER,
        "credential-bearing response headers are not representable",
    )?;
    reject_fixture::<BridgeApiTransferMetadataDto>(
        BRIDGE_API_TRANSFER_METADATA_NEGATIVE_CONTENT_LENGTH,
        "transfer content lengths are non-negative",
    )?;
    reject_fixture::<BridgeApiUploadRequestDto>(
        BRIDGE_API_UPLOAD_REQUEST_MISSING_HANDLE,
        "an upload names its sandbox file handle",
    )?;
    reject_fixture::<BridgeApiUploadRequestDto>(
        BRIDGE_API_UPLOAD_REQUEST_UNKNOWN_FIELD,
        "the upload request is closed and carries no body",
    )?;
    reject_fixture::<BridgeApiDownloadRequestDto>(
        BRIDGE_API_DOWNLOAD_REQUEST_ORIGIN_PATH,
        "pathAndQuery is an origin-less relative path",
    )?;
    reject_fixture::<BridgeApiDownloadRequestDto>(
        BRIDGE_API_DOWNLOAD_REQUEST_MISSING_METADATA,
        "a download transfer carries its metadata object",
    )?;
    reject_fixture::<SessionSignInRequest>(
        SESSION_SIGN_IN_REQUEST_MISSING_PASSWORD,
        "sign-in always carries the user password input",
    )?;
    reject_fixture::<SessionSignInRequest>(
        SESSION_SIGN_IN_REQUEST_UNKNOWN_FIELD,
        "the sign-in request is closed and carries no token",
    )?;
    reject_fixture::<SessionTwoFactorPasswordRequest>(
        SESSION_TWO_FACTOR_PASSWORD_REQUEST_BLANK_PASSWORD,
        "the two-factor password variant requires a non-empty password",
    )?;
    reject_fixture::<SessionTwoFactorCodeRequest>(
        SESSION_TWO_FACTOR_CODE_REQUEST_BLANK_CODE,
        "the two-factor code variant requires a non-empty code",
    )?;
    reject_fixture::<SessionRegisterRequest>(
        SESSION_REGISTER_REQUEST_MISSING_EMAIL,
        "registration always names its email",
    )?;
    reject_fixture::<SessionRegisterVerifyRequest>(
        SESSION_REGISTER_VERIFY_REQUEST_MISSING_CODE,
        "registration verification always carries the code",
    )?;
    reject_fixture::<SessionRegisterCancelRequest>(
        SESSION_REGISTER_CANCEL_REQUEST_BLANK_EMAIL,
        "registration cancellation names a non-empty email",
    )?;
    reject_fixture::<SessionPasswordResetStartRequest>(
        SESSION_PASSWORD_RESET_START_REQUEST_BLANK_EMAIL,
        "password reset start names a non-empty email",
    )?;
    reject_fixture::<SessionPasswordResetVerifyRequest>(
        SESSION_PASSWORD_RESET_VERIFY_REQUEST_MISSING_CODE,
        "password reset verification always carries the code",
    )?;
    reject_fixture::<SessionPasswordResetCompleteRequest>(
        SESSION_PASSWORD_RESET_COMPLETE_REQUEST_BLANK_PASSWORD,
        "password reset completion requires a non-empty new password",
    )?;
    reject_fixture::<SessionCompleteProfileRequest>(
        SESSION_COMPLETE_PROFILE_REQUEST_MISSING_USERNAME,
        "profile completion always names the username",
    )?;
    reject_fixture::<SessionAuthResultDto>(
        SESSION_AUTH_RESULT_UNKNOWN_STATUS,
        "the session auth status vocabulary is closed",
    )?;
    reject_fixture::<SessionAuthResultDto>(
        SESSION_AUTH_RESULT_UNKNOWN_ERROR_CODE,
        "the session auth error vocabulary is closed",
    )?;
    reject_fixture::<SessionAuthResultDto>(
        SESSION_AUTH_RESULT_UNKNOWN_FIELD,
        "the session auth result is closed and carries no token",
    )?;
    reject_fixture::<SessionAuthResultDto>(
        SESSION_AUTH_RESULT_NEGATIVE_REQUEST_ID,
        "request ids are non-negative",
    )?;
    reject_fixture::<FscpV2MaterialEnsureRequest>(
        FSCP_V2_MATERIAL_ENSURE_REQUEST_UNKNOWN_FIELD,
        "a material request carries no key material and no undeclared field",
    )?;
    reject_fixture::<FscpV2MaterialStateDto>(
        FSCP_V2_MATERIAL_STATE_NEGATIVE_REQUEST_ID,
        "request ids are non-negative",
    )?;
    reject_fixture::<FscpV2HandshakeDto>(
        FSCP_V2_HANDSHAKE_MISSING_CIPHERTEXT,
        "the PQXDH transcript needs both public halves",
    )?;
    reject_fixture::<FscpV2EstablishOutboundRequest>(
        FSCP_V2_ESTABLISH_OUTBOUND_REQUEST_MISSING_OWNER,
        "an establishment always names its owner",
    )?;
    reject_fixture::<FscpV2EstablishInboundRequest>(
        FSCP_V2_ESTABLISH_INBOUND_REQUEST_MISSING_HANDSHAKE,
        "an inbound establishment answers a handshake",
    )?;
    reject_fixture::<FscpV2SessionDto>(
        FSCP_V2_SESSION_UNKNOWN_FIELD,
        "a session event never carries ratchet state",
    )?;
    reject_fixture::<FscpV2SendDmRequest>(
        FSCP_V2_SEND_DM_REQUEST_PLAINTEXT_NOT_OBJECT,
        "the plaintext is a compact JSON object",
    )?;
    reject_fixture::<FscpV2SentDto>(
        FSCP_V2_SENT_NEGATIVE_REQUEST_ID,
        "request ids are non-negative",
    )?;
    reject_fixture::<FscpV2ReceiveDmRequest>(
        FSCP_V2_RECEIVE_DM_REQUEST_UNKNOWN_STATUS,
        "the sender device status vocabulary is closed",
    )?;
    reject_fixture::<FscpV2ReceivedDto>(
        FSCP_V2_RECEIVED_UNKNOWN_OUTCOME,
        "the receive outcome vocabulary is closed",
    )?;
    reject_fixture::<FscpV2DeviceBundlesRequest>(
        FSCP_V2_DEVICE_BUNDLES_REQUEST_UNKNOWN_FIELD,
        "the device-bundle request is closed",
    )?;
    reject_fixture::<FscpV2DeviceBundlesDto>(
        FSCP_V2_DEVICE_BUNDLES_MISSING_ACTIVE_BUNDLE,
        "both public device bundles are explicit",
    )?;
    reject_fixture::<FscpV2DeviceBundlesDto>(
        FSCP_V2_DEVICE_BUNDLES_NULL_ACTIVE_BUNDLE,
        "both public device bundles are non-nullable",
    )?;
    reject_fixture::<FscpV2SafetyIdentityDto>(
        FSCP_V2_SAFETY_IDENTITY_MISSING_EPOCH,
        "the safety identity requires its key epoch",
    )?;
    reject_fixture::<FscpV2SafetyNumberRequest>(
        FSCP_V2_SAFETY_NUMBER_REQUEST_UNKNOWN_FIELD,
        "the safety-number request is closed",
    )?;
    reject_fixture::<FscpV2SafetyNumberDto>(
        FSCP_V2_SAFETY_NUMBER_BAD_HEX,
        "the safety number is exactly 128 lowercase hex characters",
    )?;
    reject_fixture::<FscpV2SendRetryRequest>(
        FSCP_V2_SEND_RETRY_REQUEST_UNKNOWN_OUTCOME,
        "the send-attempt outcome vocabulary is closed",
    )?;
    reject_fixture::<FscpV2SendRetryDto>(
        FSCP_V2_SEND_RETRY_UNKNOWN_ACTION,
        "the send-retry action vocabulary is closed",
    )?;
    reject_fixture::<FscpV2SignDeviceApprovalRequest>(
        FSCP_V2_SIGN_DEVICE_APPROVAL_REQUEST_UNKNOWN_STATUS,
        "the device-approver status vocabulary is closed",
    )?;
    reject_fixture::<FscpV2SignDeviceApprovalRequest>(
        FSCP_V2_SIGN_DEVICE_APPROVAL_REQUEST_MISSING_NEW_DEVICE_KEY,
        "every device-approval request field is required",
    )?;
    reject_fixture::<FscpV2DeviceApprovalDto>(
        FSCP_V2_DEVICE_APPROVAL_UNKNOWN_FIELD,
        "the device-approval event is closed and carries no private key",
    )?;
    reject_fixture::<FscpV2DeviceApprovalDto>(
        FSCP_V2_DEVICE_APPROVAL_NEGATIVE_REQUEST_ID,
        "request ids are non-negative",
    )?;
    reject_fixture::<FscpV2SignDeviceProofRequest>(
        FSCP_V2_SIGN_DEVICE_PROOF_REQUEST_UNKNOWN_FIELD,
        "the device proof request is closed and carries no private key",
    )?;
    reject_fixture::<FscpV2SignDeviceProofRequest>(
        FSCP_V2_SIGN_DEVICE_PROOF_REQUEST_MISSING_PATH,
        "every device proof request field is required",
    )?;
    reject_fixture::<FscpV2DeviceProofDto>(
        FSCP_V2_DEVICE_PROOF_UNKNOWN_FIELD,
        "the device proof event is closed and carries no private key",
    )?;
    reject_fixture::<FscpV2DeviceProofDto>(
        FSCP_V2_DEVICE_PROOF_NEGATIVE_REQUEST_ID,
        "request ids are non-negative",
    )?;
    reject_fixture::<FscpV2ApplyD2dEnvelopeRequest>(
        FSCP_V2_APPLY_D2D_ENVELOPE_REQUEST_UNKNOWN_FIELD,
        "the D2D envelope request is closed and carries no private key",
    )?;
    reject_fixture::<FscpV2ApplyD2dEnvelopeRequest>(
        FSCP_V2_APPLY_D2D_ENVELOPE_REQUEST_NON_OBJECT_ENVELOPE,
        "the sealed D2D envelope is a JSON object",
    )?;
    // `fscp_v2_apply_d2d_envelope_request.red.negative_expiry.json` is rejected by the schema
    // only: the generated `i64` has no lower bound and the FFI passes the expiry to the kernel.
    reject_fixture::<FscpV2D2dAppliedDto>(
        FSCP_V2_D2D_APPLIED_UNKNOWN_FIELD,
        "the D2D applied event is closed and carries no ratchet state",
    )?;
    reject_fixture::<FscpV2D2dAppliedDto>(
        FSCP_V2_D2D_APPLIED_NEGATIVE_REQUEST_ID,
        "request ids are non-negative",
    )?;
    reject_fixture::<FscpV2D2dAppliedDto>(
        FSCP_V2_D2D_APPLIED_NEGATIVE_EPOCHS,
        "the applied epoch count is non-negative",
    )?;

    reject_fixture::<FscpV2BootstrapEpochRequest>(
        FSCP_V2_BOOTSTRAP_EPOCH_REQUEST_UNKNOWN_FIELD,
        "the bootstrap request is closed and carries no passphrase or secret",
    )?;
    reject_fixture::<FscpV2BootstrapEpochRequest>(
        FSCP_V2_BOOTSTRAP_EPOCH_REQUEST_MISSING_FIELD,
        "every bootstrap request field is required",
    )?;
    // `fscp_v2_bootstrap_epoch_request.red.too_many_one_time_prekeys.json` and
    // `fscp_v2_bootstrap_epoch_request.red.duplicate_one_time_prekey.json` are rejected by the
    // schema only: typify has no `maxItems`/`uniqueItems` for a `Vec`, so the generated type
    // accepts them and the FFI runtime validates the request before executing it.
    reject_fixture::<FscpV2BootstrapOutcomeDto>(
        FSCP_V2_BOOTSTRAP_OUTCOME_UNKNOWN_STATUS,
        "the bootstrap status vocabulary is closed",
    )?;
    reject_fixture::<FscpV2BootstrapOutcomeDto>(
        FSCP_V2_BOOTSTRAP_OUTCOME_UNKNOWN_CODE,
        "the bootstrap refusal code vocabulary is closed",
    )?;
    reject_fixture::<FscpV2BootstrapOutcomeDto>(
        FSCP_V2_BOOTSTRAP_OUTCOME_UNKNOWN_FIELD,
        "the bootstrap outcome is closed and carries no passphrase or secret",
    )?;
    reject_fixture::<FscpV2BootstrapOutcomeDto>(
        FSCP_V2_BOOTSTRAP_OUTCOME_NEGATIVE_REQUEST_ID,
        "request ids are non-negative",
    )?;
    reject_fixture::<FscpV2BootstrapOutcomeDto>(
        FSCP_V2_BOOTSTRAP_OUTCOME_MISSING_EPOCH,
        "the outcome always carries its nullable epoch id",
    )?;
    reject_fixture::<FscpV2PrepareD2dTargetRequest>(
        FSCP_V2_PREPARE_D2D_TARGET_REQUEST_UNKNOWN_FIELD,
        "the prepare D2D target request is closed and carries no secret",
    )?;
    reject_fixture::<FscpV2PrepareD2dTargetRequest>(
        FSCP_V2_PREPARE_D2D_TARGET_REQUEST_MISSING_FIELD,
        "every prepare D2D target request field is required",
    )?;
    reject_fixture::<FscpV2PrepareD2dTargetRequest>(
        FSCP_V2_PREPARE_D2D_TARGET_REQUEST_NON_OBJECT_TARGET_BUNDLE,
        "the target bundle is a JSON object",
    )?;
    reject_fixture::<FscpV2PrepareD2dTargetRequest>(
        FSCP_V2_PREPARE_D2D_TARGET_REQUEST_NON_OBJECT_APPROVE_RECORD,
        "the approve record is a JSON object or null",
    )?;
    reject_fixture::<FscpV2PrepareD2dTargetRequest>(
        FSCP_V2_PREPARE_D2D_TARGET_REQUEST_NON_OBJECT_APPROVER_BUNDLE,
        "the approver bundle is a JSON object or null",
    )?;
    reject_fixture::<FscpV2PrepareD2dTargetRequest>(
        FSCP_V2_PREPARE_D2D_TARGET_REQUEST_UNKNOWN_STATUS,
        "the stored device status vocabulary is closed",
    )?;
    // `fscp_v2_d2d_target_prepared.*` is checked by `accept_fixture`/`reject_fixture` only;
    // the generated newtypes enforce non-empty ids and the 64-character lowercase hex
    // fingerprint as one contract.
    reject_fixture::<FscpV2D2dTargetPreparedDto>(
        FSCP_V2_D2D_TARGET_PREPARED_UNKNOWN_FIELD,
        "the prepared target event is closed and carries no ratchet state",
    )?;
    reject_fixture::<FscpV2D2dTargetPreparedDto>(
        FSCP_V2_D2D_TARGET_PREPARED_NEGATIVE_REQUEST_ID,
        "request ids are non-negative",
    )?;
    reject_fixture::<FscpV2D2dTargetPreparedDto>(
        FSCP_V2_D2D_TARGET_PREPARED_BLANK_DEVICE_UUID,
        "the verified deviceUuid is non-empty",
    )?;
    reject_fixture::<FscpV2D2dTargetPreparedDto>(
        FSCP_V2_D2D_TARGET_PREPARED_BLANK_DEVICE_KEY_ID,
        "the verified deviceKeyId is non-empty",
    )?;
    reject_fixture::<FscpV2D2dTargetPreparedDto>(
        FSCP_V2_D2D_TARGET_PREPARED_BAD_FINGERPRINT_HEX,
        "the fingerprint is 64 lowercase hex characters",
    )?;
    reject_fixture::<FscpV2D2dTargetPreparedDto>(
        FSCP_V2_D2D_TARGET_PREPARED_SHORT_FINGERPRINT_HEX,
        "the fingerprint is 64 lowercase hex characters",
    )?;
    reject_fixture::<FscpV2SendD2dRecoveryRequest>(
        FSCP_V2_SEND_D2D_RECOVERY_REQUEST_UNKNOWN_FIELD,
        "the send D2D recovery request is closed and carries no approval token",
    )?;
    reject_fixture::<FscpV2SendD2dRecoveryRequest>(
        FSCP_V2_SEND_D2D_RECOVERY_REQUEST_MISSING_FIELD,
        "every send D2D recovery request field is required",
    )?;
    reject_fixture::<FscpV2SendD2dRecoveryRequest>(
        FSCP_V2_SEND_D2D_RECOVERY_REQUEST_NON_OBJECT_TARGET_BUNDLE,
        "the target bundle is a JSON object",
    )?;
    reject_fixture::<FscpV2SendD2dRecoveryRequest>(
        FSCP_V2_SEND_D2D_RECOVERY_REQUEST_UNKNOWN_STATUS,
        "the stored device status vocabulary is closed",
    )?;
    reject_fixture::<FscpV2D2dEnvelopeBuiltDto>(
        FSCP_V2_D2D_ENVELOPE_BUILT_UNKNOWN_FIELD,
        "the built envelope event is closed and carries no approval token",
    )?;
    reject_fixture::<FscpV2D2dEnvelopeBuiltDto>(
        FSCP_V2_D2D_ENVELOPE_BUILT_NEGATIVE_REQUEST_ID,
        "request ids are non-negative",
    )?;
    reject_fixture::<FscpV2D2dEnvelopeBuiltDto>(
        FSCP_V2_D2D_ENVELOPE_BUILT_NON_OBJECT_ENVELOPE,
        "the D2D envelope is a JSON object",
    )?;
    reject_fixture::<FscpV2D2dEnvelopeBuiltDto>(
        FSCP_V2_D2D_ENVELOPE_BUILT_BLANK_RECOVERY_REQUEST_ID,
        "the recoveryRequestId is a non-empty string",
    )?;
    reject_fixture::<FscpV2BootstrapEpochWithPasswordRequest>(
        FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD_REQUEST_UNKNOWN_FIELD,
        "the password-bound bootstrap request is closed and carries no private key",
    )?;
    reject_fixture::<FscpV2BootstrapEpochWithPasswordRequest>(
        FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD_REQUEST_MISSING_FIELD,
        "every password-bound bootstrap request field is required",
    )?;
    reject_fixture::<FscpV2BootstrapEpochWithPasswordRequest>(
        FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD_REQUEST_UNKNOWN_STATE,
        "the bootstrap flow-state vocabulary is closed",
    )?;
    reject_fixture::<FscpV2RestoreKeyBackupRequest>(
        FSCP_V2_RESTORE_KEY_BACKUP_REQUEST_UNKNOWN_FIELD,
        "the restore backup request is closed and carries no passphrase",
    )?;
    reject_fixture::<FscpV2RestoreKeyBackupRequest>(
        FSCP_V2_RESTORE_KEY_BACKUP_REQUEST_MISSING_PASSWORD,
        "every restore backup request field is required",
    )?;
    reject_fixture::<FscpV2RotateKeyBackupPassphraseRequest>(
        FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE_REQUEST_UNKNOWN_FIELD,
        "the rotate passphrase request is closed and carries no private key",
    )?;
    reject_fixture::<FscpV2RotateKeyBackupPassphraseRequest>(
        FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE_REQUEST_MISSING_NEW_PASSWORD,
        "every rotate passphrase request field is required",
    )?;
    reject_fixture::<FscpV2BackupOutcomeDto>(
        FSCP_V2_BACKUP_OUTCOME_UNKNOWN_STATUS,
        "the backup outcome status vocabulary is closed",
    )?;
    reject_fixture::<FscpV2BackupOutcomeDto>(
        FSCP_V2_BACKUP_OUTCOME_UNKNOWN_CODE,
        "the backup outcome refusal code vocabulary is closed",
    )?;
    reject_fixture::<FscpV2BackupOutcomeDto>(
        FSCP_V2_BACKUP_OUTCOME_NEGATIVE_REVISION,
        "backup revisions are non-negative",
    )?;
    reject_fixture::<FscpV2BackupOutcomeDto>(
        FSCP_V2_BACKUP_OUTCOME_MISSING_FIELD,
        "the backup outcome always carries its fields explicitly",
    )?;
    // `state_snapshot_request.red.empty_kinds.json` is rejected by the schema only: typify has
    // no `minItems` for a `Vec`, so the generated type accepts an empty list and the FFI
    // validates the request before executing it.
    println!("contract-schema: bridge green fixtures accepted, red fixtures rejected");
    Ok(())
}

fn check_epoch_check_fixtures(schema: &Value) -> Result<()> {
    accept_instance(
        EPOCH_CHECK_SCHEMA,
        schema,
        "FscpEpochCheckRequest",
        EPOCH_CHECK_REQUEST_GREEN,
    )?;
    accept_instance(
        EPOCH_CHECK_SCHEMA,
        schema,
        "FscpEpochCheckResponse",
        EPOCH_CHECK_RESPONSE_GREEN,
    )?;

    accept_fixture::<FscpEpochCheckRequest>(EPOCH_CHECK_REQUEST_GREEN)?;
    accept_fixture::<FscpEpochCheckResponse>(EPOCH_CHECK_RESPONSE_GREEN)?;

    for (definition, fixture, why) in [
        (
            "FscpEpochCheckRequest",
            EPOCH_CHECK_REQUEST_UNKNOWN_FIELD,
            "an undeclared field is not part of the epoch check request",
        ),
        (
            "FscpEpochCheckRequest",
            EPOCH_CHECK_REQUEST_NEGATIVE_EPOCH,
            "epochs are non-negative",
        ),
        (
            "FscpEpochCheckRequest",
            EPOCH_CHECK_REQUEST_UNSAFE_INTEGER,
            "counters must stay inside the JS safe-integer range",
        ),
        (
            "FscpEpochCheckResponse",
            EPOCH_CHECK_RESPONSE_MISSING_RE_UNLOCK,
            "reUnlockRequired is required",
        ),
        (
            "FscpEpochCheckResponse",
            EPOCH_CHECK_RESPONSE_NON_INTEGER,
            "counters are integers",
        ),
    ] {
        reject_instance(EPOCH_CHECK_SCHEMA, schema, definition, fixture, why)?;
    }

    reject_fixture::<FscpEpochCheckRequest>(
        EPOCH_CHECK_REQUEST_UNKNOWN_FIELD,
        "an undeclared field is not part of the epoch check request",
    )?;
    reject_fixture::<FscpEpochCheckRequest>(
        EPOCH_CHECK_REQUEST_NEGATIVE_EPOCH,
        "epochs are non-negative",
    )?;
    reject_fixture::<FscpEpochCheckResponse>(
        EPOCH_CHECK_RESPONSE_MISSING_RE_UNLOCK,
        "reUnlockRequired is required",
    )?;
    reject_fixture::<FscpEpochCheckResponse>(
        EPOCH_CHECK_RESPONSE_NON_INTEGER,
        "counters are integers",
    )?;
    // `fscp_epoch_check_request.red.unsafe_integer.json` is rejected by the schema only: typify
    // 0.10 emits `u64` and cannot express a range narrower than the Rust type it picks, so the
    // generated copy accepts values above `Number.MAX_SAFE_INTEGER`.
    println!("contract-schema: epoch-check green fixtures accepted, red fixtures rejected");
    Ok(())
}

fn check_media_signing_fixtures(schema: &Value) -> Result<()> {
    for (definition, fixture) in [
        ("MediaSignRequest", MEDIA_SIGN_REQUEST_GREEN),
        ("MediaSignResponse", MEDIA_SIGN_RESPONSE_GREEN),
        ("MediaSignBatchRequest", MEDIA_SIGN_BATCH_REQUEST_GREEN),
        ("MediaSignBatchResponse", MEDIA_SIGN_BATCH_RESPONSE_GREEN),
    ] {
        accept_instance(MEDIA_SIGNING_SCHEMA, schema, definition, fixture)?;
    }
    for (definition, fixture, why) in [
        (
            "MediaSignRequest",
            MEDIA_SIGN_REQUEST_ZERO_TTL,
            "ttlSeconds starts at 1",
        ),
        (
            "MediaSignRequest",
            MEDIA_SIGN_REQUEST_EXTRA_FIELD,
            "the sign request is closed",
        ),
        (
            "MediaSignResponse",
            MEDIA_SIGN_RESPONSE_EMPTY_KID,
            "kid must not be empty",
        ),
        (
            "MediaSignResponse",
            MEDIA_SIGN_RESPONSE_UNKNOWN_OWNER,
            "ownerModule is a closed enum",
        ),
    ] {
        reject_instance(MEDIA_SIGNING_SCHEMA, schema, definition, fixture, why)?;
    }
    println!("contract-schema: media-signing green fixtures accepted, red fixtures rejected");
    Ok(())
}

fn check_feed_fixtures(schema: &Value) -> Result<()> {
    accept_instance(FEED_SCHEMA, schema, "FeedPageDto", FEED_PAGE_GREEN)?;
    accept_instance(FEED_SCHEMA, schema, "FeedPageDto", FEED_PAGE_LAST_GREEN)?;
    accept_instance(
        FEED_SCHEMA,
        schema,
        "CreatePostRequest",
        FEED_CREATE_POST_REQUEST_GREEN,
    )?;
    accept_instance(
        FEED_SCHEMA,
        schema,
        "CreatePostResponse",
        FEED_CREATE_POST_RESPONSE_GREEN,
    )?;

    accept_fixture::<FeedPageDto>(FEED_PAGE_GREEN)?;
    accept_fixture::<FeedPageDto>(FEED_PAGE_LAST_GREEN)?;
    accept_fixture::<CreatePostRequest>(FEED_CREATE_POST_REQUEST_GREEN)?;
    accept_fixture::<CreatePostResponse>(FEED_CREATE_POST_RESPONSE_GREEN)?;

    for (definition, fixture, why) in [
        (
            "FeedPageDto",
            FEED_PAGE_UNKNOWN_FIELD,
            "the feed page is closed",
        ),
        (
            "FeedPostDto",
            FEED_POST_MISSING_HAS_COMMENTED,
            "hasCommented is required",
        ),
        (
            "FeedPostDto",
            FEED_POST_NEGATIVE_LIKES,
            "counters are non-negative",
        ),
        (
            "PostVideoDto",
            POST_VIDEO_UNKNOWN_STATUS,
            "status is a closed enum",
        ),
        (
            "FollowedReposterDto",
            FOLLOWED_REPOSTER_MISSING_USER,
            "userUuid is required",
        ),
        (
            "CreatePostRequest",
            FEED_CREATE_POST_REQUEST_UNKNOWN_FIELD,
            "the create-post request is closed",
        ),
        (
            "CreatePostRequest",
            FEED_CREATE_POST_REQUEST_NON_STRING,
            "content is a nullable string",
        ),
        (
            "CreatePostRequest",
            FEED_CREATE_POST_REQUEST_TOO_LONG,
            "content is bounded at 5000 characters",
        ),
        (
            "CreatePostResponse",
            FEED_CREATE_POST_RESPONSE_MISSING_UUID,
            "postUuid is required",
        ),
        (
            "CreatePostResponse",
            FEED_CREATE_POST_RESPONSE_UNKNOWN_FIELD,
            "the create-post response is closed",
        ),
    ] {
        reject_instance(FEED_SCHEMA, schema, definition, fixture, why)?;
    }

    reject_fixture::<FeedPageDto>(FEED_PAGE_UNKNOWN_FIELD, "the feed page is closed")?;
    reject_fixture::<FeedPostDto>(FEED_POST_MISSING_HAS_COMMENTED, "hasCommented is required")?;
    reject_fixture::<FeedPostDto>(FEED_POST_NEGATIVE_LIKES, "counters are non-negative")?;
    reject_fixture::<PostVideoDto>(POST_VIDEO_UNKNOWN_STATUS, "status is a closed enum")?;
    reject_fixture::<FollowedReposterDto>(FOLLOWED_REPOSTER_MISSING_USER, "userUuid is required")?;
    reject_fixture::<CreatePostRequest>(
        FEED_CREATE_POST_REQUEST_UNKNOWN_FIELD,
        "the create-post request is closed",
    )?;
    reject_fixture::<CreatePostRequest>(
        FEED_CREATE_POST_REQUEST_NON_STRING,
        "content is a nullable string",
    )?;
    reject_fixture::<CreatePostResponse>(
        FEED_CREATE_POST_RESPONSE_MISSING_UUID,
        "postUuid is required",
    )?;
    reject_fixture::<CreatePostResponse>(
        FEED_CREATE_POST_RESPONSE_UNKNOWN_FIELD,
        "the create-post response is closed",
    )?;
    println!("contract-schema: feed green fixtures accepted, red fixtures rejected");
    Ok(())
}

fn check_communities_fixtures(schema: &Value) -> Result<()> {
    accept_instance(
        COMMUNITIES_SCHEMA,
        schema,
        "CommunityProfileDto",
        COMMUNITIES_PROFILE_GREEN,
    )?;
    accept_instance(
        COMMUNITIES_SCHEMA,
        schema,
        "CommunityProfileDto",
        COMMUNITIES_PROFILE_OWNER_GREEN,
    )?;
    accept_instance(
        COMMUNITIES_SCHEMA,
        schema,
        "RecommendedCommunitiesDto",
        COMMUNITIES_RECOMMENDED_GREEN,
    )?;
    accept_instance(
        COMMUNITIES_SCHEMA,
        schema,
        "RecommendedCommunitiesDto",
        COMMUNITIES_RECOMMENDED_EMPTY_GREEN,
    )?;

    for (definition, fixture, why) in [
        (
            "RecommendedCommunitiesDto",
            COMMUNITIES_RECOMMENDED_UNKNOWN_FIELD,
            "the recommendation page is closed",
        ),
        (
            "CommunityCardDto",
            COMMUNITIES_CARD_MISSING_SLUG,
            "slug is required",
        ),
        (
            "CommunityCardDto",
            COMMUNITIES_CARD_NEGATIVE_MEMBER_COUNT,
            "memberCount is non-negative",
        ),
        (
            "CommunityProfileDto",
            COMMUNITIES_PROFILE_UNKNOWN_FIELD,
            "the community profile is closed",
        ),
        (
            "CommunityProfileDto",
            COMMUNITIES_PROFILE_MISSING_SLUG,
            "slug is required",
        ),
        (
            "CommunityProfileDto",
            COMMUNITIES_PROFILE_NEGATIVE_MEMBER_COUNT,
            "memberCount is non-negative",
        ),
    ] {
        reject_instance(COMMUNITIES_SCHEMA, schema, definition, fixture, why)?;
    }

    accept_fixture::<RecommendedCommunitiesDto>(COMMUNITIES_RECOMMENDED_GREEN)?;
    accept_fixture::<RecommendedCommunitiesDto>(COMMUNITIES_RECOMMENDED_EMPTY_GREEN)?;
    reject_fixture::<RecommendedCommunitiesDto>(
        COMMUNITIES_RECOMMENDED_UNKNOWN_FIELD,
        "the recommendation page is closed",
    )?;
    reject_fixture::<CommunityCardDto>(COMMUNITIES_CARD_MISSING_SLUG, "slug is required")?;
    reject_fixture::<CommunityCardDto>(
        COMMUNITIES_CARD_NEGATIVE_MEMBER_COUNT,
        "memberCount is non-negative",
    )?;
    accept_fixture::<CommunityProfileDto>(COMMUNITIES_PROFILE_GREEN)?;
    accept_fixture::<CommunityProfileDto>(COMMUNITIES_PROFILE_OWNER_GREEN)?;
    reject_fixture::<CommunityProfileDto>(
        COMMUNITIES_PROFILE_UNKNOWN_FIELD,
        "the community profile is closed",
    )?;
    reject_fixture::<CommunityProfileDto>(COMMUNITIES_PROFILE_MISSING_SLUG, "slug is required")?;
    reject_fixture::<CommunityProfileDto>(
        COMMUNITIES_PROFILE_NEGATIVE_MEMBER_COUNT,
        "memberCount is non-negative",
    )?;

    println!("contract-schema: communities green fixtures accepted, red fixtures rejected");
    Ok(())
}

fn check_music_fixtures(schema: &Value) -> Result<()> {
    accept_instance(
        MUSIC_SCHEMA,
        schema,
        "MusicGenreCatalogDto",
        MUSIC_GENRE_CATALOG_GREEN,
    )?;
    accept_instance(
        MUSIC_SCHEMA,
        schema,
        "MusicGenrePageDto",
        MUSIC_GENRE_PAGE_GREEN,
    )?;
    accept_instance(
        MUSIC_SCHEMA,
        schema,
        "MusicGenrePageDto",
        MUSIC_GENRE_PAGE_REQUIRED_GREEN,
    )?;
    accept_instance(MUSIC_SCHEMA, schema, "MusicArtistDto", MUSIC_ARTIST_GREEN)?;
    accept_instance(
        MUSIC_SCHEMA,
        schema,
        "MusicArtistDto",
        MUSIC_ARTIST_REQUIRED_GREEN,
    )?;
    accept_instance(
        MUSIC_SCHEMA,
        schema,
        "PagedMusicTracksDto",
        MUSIC_PAGED_TRACKS_GREEN,
    )?;
    accept_instance(
        MUSIC_SCHEMA,
        schema,
        "MusicPlaylistDetailDto",
        MUSIC_PLAYLIST_GREEN,
    )?;
    accept_instance(
        MUSIC_SCHEMA,
        schema,
        "MusicPlaylistDetailDto",
        MUSIC_PLAYLIST_REQUIRED_GREEN,
    )?;

    for (definition, fixture, why) in [
        (
            "MusicGenrePageDto",
            MUSIC_GENRE_PAGE_UNKNOWN_FIELD,
            "the genre page is closed",
        ),
        (
            "MusicGenrePageDto",
            MUSIC_GENRE_PAGE_MISSING_REQUIRED,
            "genre is required",
        ),
        (
            "MusicGenreDto",
            MUSIC_GENRE_NEGATIVE_TRACK_COUNT,
            "trackCount is unsigned",
        ),
        (
            "MusicArtistDto",
            MUSIC_ARTIST_UNKNOWN_FIELD,
            "the artist is closed",
        ),
        (
            "MusicArtistDto",
            MUSIC_ARTIST_NEGATIVE_TRACKS_COUNT,
            "tracksCount is unsigned",
        ),
        (
            "PagedMusicTracksDto",
            MUSIC_PAGED_TRACKS_MISSING_REQUIRED,
            "page is required",
        ),
        (
            "MusicPlaylistDetailDto",
            MUSIC_PLAYLIST_UNKNOWN_FIELD,
            "the playlist is closed",
        ),
    ] {
        reject_instance(MUSIC_SCHEMA, schema, definition, fixture, why)?;
    }

    accept_fixture::<MusicGenreCatalogDto>(MUSIC_GENRE_CATALOG_GREEN)?;
    accept_fixture::<MusicGenrePageDto>(MUSIC_GENRE_PAGE_GREEN)?;
    accept_fixture::<MusicGenrePageDto>(MUSIC_GENRE_PAGE_REQUIRED_GREEN)?;
    reject_fixture::<MusicGenrePageDto>(
        MUSIC_GENRE_PAGE_UNKNOWN_FIELD,
        "the genre page is closed",
    )?;
    reject_fixture::<MusicGenrePageDto>(MUSIC_GENRE_PAGE_MISSING_REQUIRED, "genre is required")?;
    reject_fixture::<MusicGenrePageDto>(
        MUSIC_GENRE_NEGATIVE_TRACK_COUNT,
        "trackCount is unsigned",
    )?;

    accept_fixture::<MusicArtistDto>(MUSIC_ARTIST_GREEN)?;
    accept_fixture::<MusicArtistDto>(MUSIC_ARTIST_REQUIRED_GREEN)?;
    reject_fixture::<MusicArtistDto>(MUSIC_ARTIST_UNKNOWN_FIELD, "the artist is closed")?;
    reject_fixture::<MusicArtistDto>(
        MUSIC_ARTIST_NEGATIVE_TRACKS_COUNT,
        "tracksCount is unsigned",
    )?;
    accept_fixture::<PagedMusicTracksDto>(MUSIC_PAGED_TRACKS_GREEN)?;
    reject_fixture::<PagedMusicTracksDto>(MUSIC_PAGED_TRACKS_MISSING_REQUIRED, "page is required")?;
    accept_fixture::<MusicPlaylistDetailDto>(MUSIC_PLAYLIST_GREEN)?;
    accept_fixture::<MusicPlaylistDetailDto>(MUSIC_PLAYLIST_REQUIRED_GREEN)?;
    reject_fixture::<MusicPlaylistDetailDto>(
        MUSIC_PLAYLIST_UNKNOWN_FIELD,
        "the playlist is closed",
    )?;

    println!("contract-schema: music green fixtures accepted, red fixtures rejected");
    Ok(())
}

fn check_messaging_chat_fixtures(schema: &Value) -> Result<()> {
    accept_instance(
        MESSAGING_CHAT_SCHEMA,
        schema,
        "ConversationsPageDto",
        MESSAGING_CONVERSATIONS_PAGE_GREEN,
    )?;
    accept_instance(
        MESSAGING_CHAT_SCHEMA,
        schema,
        "MessagesPageDto",
        MESSAGING_MESSAGES_PAGE_GREEN,
    )?;
    accept_instance(
        MESSAGING_CHAT_SCHEMA,
        schema,
        "PostConversationMessageRequest",
        MESSAGING_SEND_REQUEST_GREEN,
    )?;
    accept_instance(
        MESSAGING_CHAT_SCHEMA,
        schema,
        "SendMessageResultDto",
        MESSAGING_SEND_RESPONSE_GREEN,
    )?;
    accept_instance(
        MESSAGING_CHAT_SCHEMA,
        schema,
        "UploadVideoAssetResultDto",
        MESSAGING_VIDEO_UPLOAD_GREEN,
    )?;

    for (definition, fixture, why) in [
        (
            "ConversationsPageDto",
            MESSAGING_CONVERSATIONS_PAGE_UNKNOWN_FIELD,
            "the conversations page is closed",
        ),
        (
            "ConversationListItemDto",
            MESSAGING_CONVERSATIONS_PAGE_NEGATIVE_UNREAD,
            "unreadCount is unsigned",
        ),
        (
            "MessageItemDto",
            MESSAGING_MESSAGES_PAGE_MISSING_IS_FROM_ME,
            "isFromMe is required",
        ),
        (
            "MessageItemDto",
            MESSAGING_MESSAGES_PAGE_UNKNOWN_FIELD,
            "the message is closed",
        ),
        (
            "PostConversationMessageRequest",
            MESSAGING_SEND_REQUEST_UNKNOWN_FIELD,
            "pushPreview is not part of the client request",
        ),
        (
            "UploadVideoAssetResultDto",
            MESSAGING_VIDEO_UPLOAD_UNKNOWN_FIELD,
            "the video upload response is closed",
        ),
    ] {
        reject_instance(MESSAGING_CHAT_SCHEMA, schema, definition, fixture, why)?;
    }

    println!("contract-schema: messaging chat green fixtures accepted, red fixtures rejected");
    Ok(())
}

fn assert_notifications_contract(schema: &Value) -> Result<()> {
    if schema
        .get("x-notifications-version")
        .and_then(Value::as_u64)
        != Some(1)
    {
        bail!("{NOTIFICATIONS_SCHEMA}: x-notifications-version must be 1");
    }
    let defs = defs_of(NOTIFICATIONS_SCHEMA, schema)?;
    let mut inventory = NOTIFICATIONS_OBJECT_FIELDS
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>();
    inventory.sort_unstable();
    assert_defs_inventory(NOTIFICATIONS_SCHEMA, defs, &inventory)?;

    for (name, fields) in NOTIFICATIONS_OBJECT_FIELDS {
        assert_object_definition(NOTIFICATIONS_SCHEMA, defs, name)?;
        assert_closed_properties(NOTIFICATIONS_SCHEMA, defs, name, fields)?;
        assert_required_set(NOTIFICATIONS_SCHEMA, defs, name, fields)?;
        for field in fields {
            assert_camel_case(NOTIFICATIONS_SCHEMA, name, field)?;
            let property = property_of(NOTIFICATIONS_SCHEMA, defs, name, field)?;
            let nullable = NOTIFICATIONS_NULLABLE
                .iter()
                .any(|(owner, candidate)| *owner == name && candidate == field);
            if declares_null(property) != nullable {
                bail!(
                    "{NOTIFICATIONS_SCHEMA}: $defs.{name}.{field} must {}declare null",
                    if nullable { "" } else { "not " }
                );
            }
        }
    }

    for (name, field) in NOTIFICATIONS_COUNTERS {
        let counter = property_of(NOTIFICATIONS_SCHEMA, defs, name, field)?;
        if counter.get("type").and_then(Value::as_str) != Some("integer") {
            bail!("{NOTIFICATIONS_SCHEMA}: $defs.{name}.{field} must be an integer");
        }
        // `format: uint32` is what makes `typify` emit `u32`; otherwise a negative
        // unread counter would survive the generated client copy.
        if counter.get("format").and_then(Value::as_str) != Some("uint32") {
            bail!("{NOTIFICATIONS_SCHEMA}: $defs.{name}.{field} must declare format uint32");
        }
        if counter.get("minimum").and_then(Value::as_u64) != Some(0) {
            bail!("{NOTIFICATIONS_SCHEMA}: $defs.{name}.{field} must declare minimum 0");
        }
    }

    assert_array_ref(
        NOTIFICATIONS_SCHEMA,
        "NotificationsPageDto.items",
        property_of(NOTIFICATIONS_SCHEMA, defs, "NotificationsPageDto", "items")?,
        "#/$defs/NotificationItemDto",
    )?;
    Ok(())
}

fn check_notifications_fixtures(schema: &Value) -> Result<()> {
    accept_instance(
        NOTIFICATIONS_SCHEMA,
        schema,
        "NotificationsPageDto",
        NOTIFICATIONS_PAGE_GREEN,
    )?;
    accept_instance(
        NOTIFICATIONS_SCHEMA,
        schema,
        "NotificationsPageDto",
        NOTIFICATIONS_PAGE_EMPTY_GREEN,
    )?;

    for (definition, fixture, why) in [
        (
            "NotificationsPageDto",
            NOTIFICATIONS_PAGE_UNKNOWN_FIELD,
            "the notifications page is closed",
        ),
        (
            "NotificationItemDto",
            NOTIFICATION_ITEM_MISSING_IS_READ,
            "isRead is required",
        ),
        (
            "NotificationItemDto",
            NOTIFICATION_ITEM_UNKNOWN_FIELD,
            "the notification item is closed",
        ),
        (
            "NotificationsUnreadDto",
            NOTIFICATIONS_UNREAD_NEGATIVE,
            "unreadCount is unsigned",
        ),
    ] {
        reject_instance(NOTIFICATIONS_SCHEMA, schema, definition, fixture, why)?;
    }

    println!("contract-schema: notification inbox green fixtures accepted, red fixtures rejected");
    Ok(())
}

/// Deserialize a fixture through the generated type and require a lossless round-trip.
fn accept_fixture<T>(fixture: &str) -> Result<()>
where
    T: serde::de::DeserializeOwned + serde::Serialize,
{
    let value = read_json(fixture)?;
    let typed: T = serde_json::from_value(value.clone()).with_context(|| {
        format!("{fixture}: green fixture must be accepted by the generated type")
    })?;
    let round_trip = serde_json::to_value(&typed)
        .with_context(|| format!("{fixture}: fixture is not serializable"))?;
    if round_trip != value {
        bail!("{fixture}: fixture does not round-trip through the generated type");
    }
    Ok(())
}

/// A red fixture must fail to deserialize into the generated type.
fn reject_fixture<T>(fixture: &str, why: &str) -> Result<()>
where
    T: serde::de::DeserializeOwned,
{
    let value = read_json(fixture)?;
    if serde_json::from_value::<T>(value).is_ok() {
        bail!("{fixture}: red fixture was accepted — {why}");
    }
    Ok(())
}

/// The closed bootstrap outcome invariant: `bootstrapped` carries the new epoch id and no
/// refusal code; `rejected` carries a refusal code and no epoch id (`ffi_abi.md` §2.4).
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

/// The closed backup outcome invariant (`ffi_abi.md` §2.4, bridge v12): `restored` carries
/// only `epochsApplied`, `rotated` carries only `backupRevision`, `missing` carries neither
/// and `rejected` carries a refusal code with neither counter.
fn backup_outcome_consistent(outcome: &FscpV2BackupOutcomeDto) -> bool {
    match outcome.status {
        crate::generated::bridge_contracts::FscpV2BackupOutcomeStatus::Restored => {
            outcome.epochs_applied.is_some()
                && outcome.backup_revision.is_none()
                && outcome.code.is_none()
        }
        crate::generated::bridge_contracts::FscpV2BackupOutcomeStatus::Rotated => {
            outcome.epochs_applied.is_none()
                && outcome.backup_revision.is_some()
                && outcome.code.is_none()
        }
        crate::generated::bridge_contracts::FscpV2BackupOutcomeStatus::Missing => {
            outcome.epochs_applied.is_none()
                && outcome.backup_revision.is_none()
                && outcome.code.is_none()
        }
        crate::generated::bridge_contracts::FscpV2BackupOutcomeStatus::Rejected => {
            outcome.epochs_applied.is_none()
                && outcome.backup_revision.is_none()
                && outcome.code.is_some()
        }
    }
}

/// The closed session auth result invariant (`ffi_abi.md` §2.4, bridge v15): a `rejected`
/// result carries a closed error code; every accepted status carries null.
fn session_auth_result_consistent(outcome: &SessionAuthResultDto) -> bool {
    match outcome.status {
        SessionAuthStatus::Rejected => outcome.error_code.is_some(),
        _ => outcome.error_code.is_none(),
    }
}

/// The closed D2D approver pair invariant: `approverBundle` and `approverStatus` are present
/// together or null together (`ffi_abi.md` §2.4, bridge v11).
fn d2d_approver_fields_consistent(
    approver_bundle_present: bool,
    approver_status_present: bool,
) -> bool {
    approver_bundle_present == approver_status_present
}

fn check_shell_fixtures() -> Result<()> {
    accept_fixture::<UpstreamContext>(SHELL_UPSTREAM_CONTEXT_GREEN)?;
    accept_fixture::<RenderContext>(SHELL_RENDER_CONTEXT_GREEN)?;
    accept_fixture::<FormToken>(SHELL_FORM_TOKEN_GREEN)?;
    accept_fixture::<BridgeTicket>(SHELL_BRIDGE_TICKET_GREEN)?;
    accept_fixture::<BridgeExchangeRequest>(SHELL_BRIDGE_EXCHANGE_REQUEST_GREEN)?;
    accept_fixture::<BridgeTicketGrant>(SHELL_BRIDGE_TICKET_GRANT_GREEN)?;
    accept_fixture::<BridgeToken>(SHELL_BRIDGE_TOKEN_GREEN)?;
    reject_fixture::<BridgeExchangeRequest>(
        SHELL_BRIDGE_EXCHANGE_REQUEST_UNKNOWN_FIELD,
        "the exchange request is closed",
    )?;
    reject_fixture::<BridgeTicketGrant>(
        SHELL_BRIDGE_TICKET_GRANT_MISSING_ORIGIN,
        "origin is required",
    )?;
    reject_fixture::<BridgeToken>(
        SHELL_BRIDGE_TOKEN_WRONG_AUDIENCE,
        "the bridge token audience is fixed to messaging",
    )?;
    accept_fixture::<SseEnvelope>(SHELL_SSE_ENVELOPE_GREEN)?;
    accept_fixture::<ClientCacheSnapshot>(SHELL_CACHE_SNAPSHOT_GREEN)?;
    reject_fixture::<ClientCacheSnapshot>(
        SHELL_CACHE_SNAPSHOT_UNKNOWN_VERSION,
        "an unknown snapshot_version must be discarded, not parsed",
    )?;
    println!("contract-schema: shell green fixtures accepted, snapshot v2 rejected");
    Ok(())
}

fn check_bff_fixtures() -> Result<()> {
    accept_fixture::<BffPolicy>(BFF_POLICY_GREEN)?;
    reject_fixture::<BffPolicy>(
        BFF_POLICY_RED,
        "upstream_mode read-write is not a representable policy",
    )?;
    println!("contract-schema: bff policy green fixture accepted, red fixture rejected");
    Ok(())
}

/// `generate` job; `check_only` is `schema-diff` (`generate --check`).
pub fn generate(check_only: bool) -> Result<()> {
    let root = repo_root();
    let outputs = render_outputs()?;

    if !check_only {
        for file in &outputs {
            let path = root.join(file.path);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("{}: cannot create directory", file.path))?;
            }
            fs::write(&path, &file.contents)
                .with_context(|| format!("{}: cannot be written", file.path))?;
            println!("wrote {}", file.path);
        }
        return Ok(());
    }

    let mut drift = Vec::new();
    for file in &outputs {
        let path = root.join(file.path);
        match fs::read_to_string(&path) {
            // Line endings are checkout-local (`core.autocrlf`); content drift is not.
            Ok(actual) if normalize_newlines(&actual) == normalize_newlines(&file.contents) => {}
            Ok(_) => drift.push(format!("{}: differs from generator output", file.path)),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                drift.push(format!("{}: missing", file.path));
            }
            Err(error) => {
                return Err(error).with_context(|| format!("{}: cannot be read", file.path));
            }
        }
    }
    if !drift.is_empty() {
        for entry in &drift {
            eprintln!("drift: {entry}");
        }
        bail!(
            "schema-diff: {} checked-in contract artifact(s) drifted; run `cargo run -p flora-contracts-schema -- generate`",
            drift.len()
        );
    }
    println!(
        "schema-diff: {} checked-in contract artifact(s) match the generator",
        outputs.len()
    );
    Ok(())
}

/// Everything `generate` writes, in a stable order.
pub fn render_outputs() -> Result<Vec<GeneratedFile>> {
    let fscp_schema = fscp_contracts_schema()?;
    validate_schema_document(FSCP_CONTRACTS_SCHEMA, &fscp_schema)?;
    let bridge_schema = read_json(BRIDGE_ABI_VERSION_SCHEMA)?;
    validate_schema_document(BRIDGE_ABI_VERSION_SCHEMA, &bridge_schema)?;
    let bridge_contract_schema = read_json(BRIDGE_SCHEMA)?;
    validate_schema_document(BRIDGE_SCHEMA, &bridge_contract_schema)?;
    assert_bridge_contract(&bridge_contract_schema)?;
    let shell_schema = read_json(SHELL_SCHEMA)?;
    validate_schema_document(SHELL_SCHEMA, &shell_schema)?;
    assert_shell_contract(&shell_schema)?;
    let bff_schema = read_json(BFF_SCHEMA)?;
    validate_schema_document(BFF_SCHEMA, &bff_schema)?;
    assert_bff_policy(&bff_schema)?;
    let auth_schema = read_json(AUTH_SCHEMA)?;
    validate_schema_document(AUTH_SCHEMA, &auth_schema)?;
    assert_auth_contract(&auth_schema)?;
    let epoch_check_schema = read_json(EPOCH_CHECK_SCHEMA)?;
    validate_schema_document(EPOCH_CHECK_SCHEMA, &epoch_check_schema)?;
    assert_epoch_check(&epoch_check_schema)?;
    let media_signing_schema = read_json(MEDIA_SIGNING_SCHEMA)?;
    validate_schema_document(MEDIA_SIGNING_SCHEMA, &media_signing_schema)?;
    assert_media_signing(&media_signing_schema)?;
    let feed_schema = read_json(FEED_SCHEMA)?;
    validate_schema_document(FEED_SCHEMA, &feed_schema)?;
    assert_feed_contract(&feed_schema)?;
    let communities_schema = read_json(COMMUNITIES_SCHEMA)?;
    validate_schema_document(COMMUNITIES_SCHEMA, &communities_schema)?;
    assert_communities_contract(&communities_schema)?;
    let music_schema = read_json(MUSIC_SCHEMA)?;
    validate_schema_document(MUSIC_SCHEMA, &music_schema)?;
    assert_music_contract(&music_schema)?;
    let messaging_chat_schema = read_json(MESSAGING_CHAT_SCHEMA)?;
    validate_schema_document(MESSAGING_CHAT_SCHEMA, &messaging_chat_schema)?;
    assert_messaging_chat_contract(&messaging_chat_schema)?;
    let notifications_schema = read_json(NOTIFICATIONS_SCHEMA)?;
    validate_schema_document(NOTIFICATIONS_SCHEMA, &notifications_schema)?;
    assert_notifications_contract(&notifications_schema)?;

    Ok(vec![
        GeneratedFile {
            path: FSCP_CONTRACTS_SCHEMA,
            contents: to_pretty_json(&fscp_schema)?,
        },
        GeneratedFile {
            path: BRIDGE_ABI_VERSION_RUST,
            contents: rust_from_schema(BRIDGE_ABI_VERSION_SCHEMA, &bridge_schema)?,
        },
        GeneratedFile {
            path: BRIDGE_CONTRACTS_RUST,
            contents: rust_from_defs(BRIDGE_SCHEMA, &bridge_contract_schema)?,
        },
        GeneratedFile {
            path: FSCP_CONTRACTS_MANIFEST_RUST,
            contents: rust_from_schema(FSCP_CONTRACTS_SCHEMA, &fscp_schema)?,
        },
        GeneratedFile {
            path: SHELL_CONTRACT_RUST,
            contents: rust_from_defs(SHELL_SCHEMA, &shell_schema)?,
        },
        GeneratedFile {
            path: BFF_POLICY_RUST,
            contents: rust_from_defs(BFF_SCHEMA, &bff_schema)?,
        },
        GeneratedFile {
            path: SHARED_SERVER_SCHEMA_MOD,
            contents: shared_schema_mod(),
        },
        GeneratedFile {
            path: AUTH_CONTRACT_RUST,
            contents: rust_from_defs(AUTH_SCHEMA, &auth_schema)?,
        },
        GeneratedFile {
            path: EPOCH_CHECK_CLIENT_RUST,
            contents: rust_from_defs(EPOCH_CHECK_SCHEMA, &epoch_check_schema)?,
        },
        GeneratedFile {
            path: FEED_CLIENT_RUST,
            contents: rust_from_defs(FEED_SCHEMA, &feed_schema)?,
        },
        GeneratedFile {
            path: COMMUNITIES_CLIENT_RUST,
            contents: rust_from_defs(COMMUNITIES_SCHEMA, &communities_schema)?,
        },
        GeneratedFile {
            path: MUSIC_CLIENT_RUST,
            contents: rust_from_defs(MUSIC_SCHEMA, &music_schema)?,
        },
        GeneratedFile {
            path: MESSAGING_CHAT_CLIENT_RUST,
            contents: rust_from_defs(MESSAGING_CHAT_SCHEMA, &messaging_chat_schema)?,
        },
        GeneratedFile {
            path: NOTIFICATIONS_CLIENT_RUST,
            contents: rust_from_defs(NOTIFICATIONS_SCHEMA, &notifications_schema)?,
        },
        GeneratedFile {
            path: AUTH_CLIENT_RUST,
            contents: rust_from_defs(AUTH_SCHEMA, &auth_schema)?,
        },
        GeneratedFile {
            path: BRIDGE_CLIENT_RUST,
            contents: rust_from_defs_subset(SHELL_SCHEMA, &shell_schema, &BRIDGE_CLIENT_DEFS)?,
        },
        GeneratedFile {
            path: TS_GENERATED_AUTH,
            contents: typescript::render_module(AUTH_SCHEMA, &auth_schema)?,
        },
        GeneratedFile {
            path: TS_GENERATED_EPOCH_CHECK,
            contents: typescript::render_module(EPOCH_CHECK_SCHEMA, &epoch_check_schema)?,
        },
        GeneratedFile {
            path: TS_GENERATED_MEDIA_SIGNING,
            contents: typescript::render_module(MEDIA_SIGNING_SCHEMA, &media_signing_schema)?,
        },
        GeneratedFile {
            path: TS_GENERATED_FEED,
            contents: typescript::render_module(FEED_SCHEMA, &feed_schema)?,
        },
        GeneratedFile {
            path: TS_GENERATED_COMMUNITIES,
            contents: typescript::render_module(COMMUNITIES_SCHEMA, &communities_schema)?,
        },
        GeneratedFile {
            path: TS_GENERATED_MUSIC,
            contents: typescript::render_module(MUSIC_SCHEMA, &music_schema)?,
        },
        GeneratedFile {
            path: TS_GENERATED_INDEX,
            contents: typescript_index(),
        },
        GeneratedFile {
            path: BRIDGE_KOTLIN,
            contents: kotlin::render_module(BRIDGE_SCHEMA, &bridge_contract_schema)?,
        },
    ])
}

/// Schema of [`fscp_contracts::FscpContractsManifest`], derived from the Rust type.
pub fn fscp_contracts_schema() -> Result<Value> {
    let root =
        draft_2020_12_generator().into_root_schema_for::<fscp_contracts::FscpContractsManifest>();
    serde_json::to_value(&root).context("fscp-contracts.schema.json: schema is not serializable")
}

/// `schemars` 0.8 only ships draft-07/2019-09/OpenAPI presets, and its output shape for the
/// keywords the contract manifests use is valid 2020-12; the dialect is fixed explicitly so
/// `contract-schema` and consumers read one version.
fn draft_2020_12_generator() -> schemars::r#gen::SchemaGenerator {
    schemars::r#gen::SchemaSettings::draft07()
        .with(|settings| settings.meta_schema = Some(DRAFT_2020_12.to_owned()))
        .into_generator()
}

/// Render one schema into a formatted Rust module with `typify`.
fn rust_from_schema(source: &str, schema: &Value) -> Result<String> {
    let mut type_space = typify::TypeSpace::new(&typify::TypeSpaceSettings::default());
    // `add_root_schema` fixes the schema type: typify speaks `schemars` 0.8 `RootSchema`.
    type_space
        .add_root_schema(
            serde_json::from_value(schema.clone())
                .with_context(|| format!("{source}: unsupported schema shape"))?,
        )
        .with_context(|| format!("{source}: typify rejected the schema"))?;

    render_types(type_space, source)
}

/// Render a `$defs`-only schema into a formatted Rust module: every definition becomes a named
/// type, which is what a contract without a root DTO needs.
fn rust_from_defs(source: &str, schema: &Value) -> Result<String> {
    let defs = defs_of(source, schema)?;
    let names: Vec<&str> = defs.keys().map(String::as_str).collect();
    rust_from_named_defs(source, defs, &names)
}

/// Render the named `$defs` of a schema: a portable client copy consumes a
/// subset of a larger contract without duplicating the source of truth.
fn rust_from_defs_subset(source: &str, schema: &Value, names: &[&str]) -> Result<String> {
    let defs = defs_of(source, schema)?;
    rust_from_named_defs(source, defs, names)
}

fn rust_from_named_defs(
    source: &str,
    defs: &serde_json::Map<String, Value>,
    names: &[&str],
) -> Result<String> {
    let definitions = names
        .iter()
        .map(|name| {
            let definition = defs
                .get(*name)
                .with_context(|| format!("{source}: $defs.{name} is missing"))?;
            let definition = serde_json::from_value::<schemars::schema::Schema>(definition.clone())
                .with_context(|| {
                    format!("{source}: $defs.{name} is not a supported schema shape")
                })?;
            Ok(((*name).to_string(), definition))
        })
        .collect::<Result<Vec<_>>>()?;

    let mut type_space = typify::TypeSpace::new(&typify::TypeSpaceSettings::default());
    type_space
        .add_ref_types(definitions)
        .with_context(|| format!("{source}: typify rejected the schema"))?;

    render_types(type_space, source)
}

fn render_types(type_space: typify::TypeSpace, source: &str) -> Result<String> {
    let tokens = type_space
        .to_stream()
        .with_context(|| format!("{source}: generated types cannot be rendered"))?;
    let file: syn::File = syn::parse2(tokens)
        .with_context(|| format!("{source}: generated types are not valid Rust"))?;

    let mut contents = format!(
        "// @generated by `cargo run -p flora-contracts-schema -- generate` from {source}.\n\
         // Do not edit: `cargo run -p flora-contracts-schema -- generate --check` fails on drift.\n\n"
    );
    contents.push_str(&prettyplease::unparse(&file));
    if !contents.ends_with('\n') {
        contents.push('\n');
    }
    Ok(contents)
}

/// Module file for `apps/_shared/server/schema`: the P4-2a crate declares these modules, while
/// `flora-contracts-schema` includes the two files directly.
fn shared_schema_mod() -> String {
    let allow = "#[allow(\n    dead_code,\n    unused_qualifications,\n    non_camel_case_types,\n    rustdoc::broken_intra_doc_links,\n    clippy::all\n)]";
    format!(
        "// @generated by `cargo run -p flora-contracts-schema -- generate` from {SHELL_SCHEMA} and {BFF_SCHEMA}.\n\
         // Do not edit: `cargo run -p flora-contracts-schema -- generate --check` fails on drift.\n\n\
         //! Generated contract types for the shared shell (consumed by `apps/_shared/server` in P4-2a).\n\
         //!\n\
         //! Sources:\n\
         //! - `{SHELL_SCHEMA}`\n\
         //! - `{BFF_SCHEMA}`\n\
         //!\n\
         //! Hand-written DTOs that mirror these types are forbidden (`next_architecture.md` §5).\n\n\
         {allow}\npub mod bff_policy;\n\n\
         {allow}\npub mod shell_contract;\n"
    )
}

/// Index of the generated TypeScript modules. `auth.ts` is re-exported as a namespace until the
/// `/login` consumer rewires `contracts/auth.ts` (P2-S3): a flat re-export would collide with the
/// hand-written `LoginResponse` that item replaces.
fn typescript_index() -> String {
    format!(
        "// @generated by `cargo run -p flora-contracts-schema -- generate` from {AUTH_SCHEMA}, {EPOCH_CHECK_SCHEMA} and {MEDIA_SIGNING_SCHEMA}.\n\
         // Do not edit: `cargo run -p flora-contracts-schema -- generate --check` fails on drift.\n\n\
         export * from \"./epoch_check.js\";\nexport * from \"./media_signing.js\";\nexport * as generatedAuth from \"./auth.js\";\n"
    )
}

fn to_pretty_json(value: &Value) -> Result<String> {
    let mut contents = serde_json::to_string_pretty(value)
        .context("contract schema is not serializable as JSON")?;
    contents.push('\n');
    Ok(contents)
}

fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn collect_schemas(directory: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let mut entries = fs::read_dir(directory)
        .with_context(|| format!("{}: cannot be read", directory.display()))?
        .map(|entry| entry.map(|entry| entry.path()).map_err(anyhow::Error::from))
        .collect::<Result<Vec<_>>>()?;
    entries.sort();
    for entry in entries {
        if entry.is_dir() {
            collect_schemas(&entry, out)?;
        } else if entry
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".schema.json"))
        {
            out.push(entry);
        }
    }
    Ok(())
}

/// Structural check of a JSON Schema 2020-12 document.
///
/// This is a well-formedness gate, not a validator of instances: it rejects malformed
/// keyword shapes, unknown instance types, `required` entries that no `properties` object
/// declares, and a missing or foreign `$schema` dialect. Unknown keywords are allowed —
/// JSON Schema explicitly permits them.
pub fn validate_schema_document(name: &str, schema: &Value) -> Result<()> {
    let object = schema
        .as_object()
        .with_context(|| format!("{name}: schema root must be a JSON object"))?;
    match object.get("$schema").and_then(Value::as_str) {
        Some(DRAFT_2020_12) => {}
        Some(other) => bail!("{name}: unsupported $schema {other}; expected {DRAFT_2020_12}"),
        None => bail!("{name}: missing $schema; expected {DRAFT_2020_12}"),
    }
    validate_subschema(name, schema)
}

fn validate_subschema(name: &str, schema: &Value) -> Result<()> {
    let object = schema
        .as_object()
        .with_context(|| format!("{name}: subschema must be a JSON object"))?;

    for keyword in ["$id", "title", "description", "format", "pattern"] {
        if let Some(value) = object.get(keyword) {
            require_string(name, keyword, value)?;
        }
    }

    if let Some(instance_type) = object.get("type") {
        validate_instance_type(name, instance_type)?;
    }

    for keyword in ["properties", "$defs"] {
        if let Some(definitions) = object.get(keyword) {
            let definitions = definitions
                .as_object()
                .with_context(|| format!("{name}: {keyword} must be an object"))?;
            for (field, subschema) in definitions {
                validate_subschema(&format!("{name}.{keyword}.{field}"), subschema)?;
            }
        }
    }

    if let Some(required) = object.get("required") {
        let required = required
            .as_array()
            .with_context(|| format!("{name}: required must be an array"))?;
        if required.is_empty() {
            bail!("{name}: required must not be empty");
        }
        let properties = object.get("properties").and_then(Value::as_object);
        for entry in required {
            let entry = entry
                .as_str()
                .with_context(|| format!("{name}: required entries must be strings"))?;
            if let Some(properties) = properties
                && !properties.contains_key(entry)
            {
                bail!("{name}: required field {entry} is not declared in properties");
            }
        }
    }

    if let Some(additional) = object.get("additionalProperties") {
        if additional.is_object() {
            validate_subschema(&format!("{name}.additionalProperties"), additional)?;
        } else if !additional.is_boolean() {
            bail!("{name}: additionalProperties must be a boolean or a schema");
        }
    }

    if let Some(items) = object.get("items") {
        if !items.is_object() {
            bail!("{name}: items must be a single schema object");
        }
        validate_subschema(&format!("{name}.items"), items)?;
    }

    for keyword in ["oneOf", "anyOf", "allOf"] {
        if let Some(branches) = object.get(keyword) {
            let branches = branches
                .as_array()
                .with_context(|| format!("{name}: {keyword} must be an array"))?;
            if branches.is_empty() {
                bail!("{name}: {keyword} must not be empty");
            }
            for (index, branch) in branches.iter().enumerate() {
                validate_subschema(&format!("{name}.{keyword}[{index}]"), branch)?;
            }
        }
    }

    for keyword in ["minimum", "maximum"] {
        if let Some(bound) = object.get(keyword)
            && !bound.is_number()
        {
            bail!("{name}: {keyword} must be a number");
        }
    }
    for keyword in ["minLength", "maxLength"] {
        if let Some(bound) = object.get(keyword)
            && bound.as_u64().is_none()
        {
            bail!("{name}: {keyword} must be a non-negative integer");
        }
    }

    if let Some(values) = object.get("enum")
        && values.as_array().is_none_or(|values| values.is_empty())
    {
        bail!("{name}: enum must be a non-empty array");
    }
    Ok(())
}

fn validate_instance_type(name: &str, instance_type: &Value) -> Result<()> {
    let is_type = |value: &Value| -> bool {
        value
            .as_str()
            .is_some_and(|value| INSTANCE_TYPES.contains(&value))
    };
    let valid = match instance_type {
        Value::Array(types) => !types.is_empty() && types.iter().all(is_type),
        other => is_type(other),
    };
    if !valid {
        bail!("{name}: type must be one of {INSTANCE_TYPES:?}, or a non-empty array of them");
    }
    Ok(())
}

fn require_string(name: &str, keyword: &str, value: &Value) -> Result<()> {
    if value.as_str().is_none() {
        bail!("{name}: {keyword} must be a string");
    }
    Ok(())
}
