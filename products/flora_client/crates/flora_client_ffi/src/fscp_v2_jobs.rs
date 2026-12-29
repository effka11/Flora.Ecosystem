//! Execution of the FCS-2 bridge commands (`feature = "fcs2"`).
//!
//! [`crate::async_engine`] hands the validated v2 payloads here; this module owns the bridge DTO
//! to native-facade translation and nothing else. Every command runs against the per-owner
//! [`NativeV2Stores`] the runtime keeps, so the worker never touches the v1 facade.
//!
//! ## What never crosses
//!
//! The native facade returns the stored session ids, the public PQXDH transcript and the exact
//! `fscp2:` wire. Private keys, ratchet state and the decrypted plaintext of an *outbound* message
//! stay in the core: the received event carries the plaintext of an inbound DM only, because that
//! is the outcome the UI has to render.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use flora_client_bridge_contracts::generated::FscpV2SafetyNumberDtoSafetyNumber;
use flora_client_bridge_contracts::{
    FscpV2ApplyD2dEnvelopeRequest, FscpV2BackupOutcomeCode, FscpV2BackupOutcomeDto,
    FscpV2BackupOutcomeStatus, FscpV2BootstrapEpochRequest,
    FscpV2BootstrapEpochWithPasswordRequest, FscpV2BootstrapFlowState, FscpV2BootstrapOutcomeCode,
    FscpV2BootstrapOutcomeDto, FscpV2BootstrapStatus, FscpV2D2dAppliedDto,
    FscpV2D2dEnvelopeBuiltDto, FscpV2D2dEnvelopeBuiltDtoRecoveryRequestId,
    FscpV2D2dTargetPreparedDto, FscpV2D2dTargetPreparedDtoDeviceKeyId,
    FscpV2D2dTargetPreparedDtoDeviceUuid, FscpV2D2dTargetPreparedDtoFingerprintHex,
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
    FscpV2StoredDeviceStatus as BridgeStoredDeviceStatus,
};
use flora_client_native::{
    AccountIdentityPublicV2, EpochRotationRejectV2, FscpV2BootstrapAccountStateV2,
    FscpV2DeviceMaterialSpecV2, FscpV2ReceiveOutcomeV2,
    FscpV2StoredDeviceStatus as NativeStoredDeviceStatus, HandshakeInputV2,
    IdentityBindingVerdictV2, NativeV2BackupRefusal, NativeV2BackupRestoreOutcome,
    NativeV2BackupRotateOutcome, NativeV2BootstrapOutcome, NativeV2BootstrapRequest,
    NativeV2D2dPreparedTarget, NativeV2D2dRecoveryEnvelope, NativeV2D2dSendRequest,
    NativeV2D2dTargetRequest, NativeV2DeviceRef, NativeV2Handshake, NativeV2InboundSessionRequest,
    NativeV2ReceiveDmRequest, NativeV2ReceiveDmV2, NativeV2SafetyIdentity,
    NativeV2SendAttemptOutcome, NativeV2SendDmRequest, NativeV2SendRecipient,
    NativeV2SendRetryAction, NativeV2SenderDeviceStatus, NativeV2SessionError,
    NativeV2SignDeviceApproval, NativeV2Stores, bootstrap_epoch_v2_native, encode_base64url_v2,
    prepare_d2d_target_v2_native, restore_key_backup_v2_native,
    rotate_key_backup_passphrase_v2_native, safety_number_v2_hex,
};
use uuid::Uuid;

use crate::abi::FFI_FSCP_IDENTITY_REBIND;
use crate::async_engine::{JobOutcome, block_on};

/// `fscp.v2.materialEnsure`: generate the device material once, then echo the stored identity.
pub(crate) fn material_ensure(request_id: u64, request: FscpV2MaterialEnsureRequest) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    let spec = match material_spec(&request) {
        Ok(spec) => spec,
        Err(error) => return failed("fscp.v2.materialEnsure", error),
    };
    let store = lock_store(&store);
    // An unaccepted bootstrap's genesis material belongs to an epoch the server never created.
    // Replacing it for the requested server epoch lets enrollment recover after another device
    // initialized the account; valid material of the target epoch is never touched.
    if let Err(error) = store.discard_unaccepted_bootstrap_material_for_epoch(spec.key_epoch_id) {
        return failed("fscp.v2.materialEnsure", format!("{error}"));
    }
    match store.ensure_device_material(&spec) {
        Ok(material) => JobOutcome::V2MaterialState(FscpV2MaterialStateDto {
            request_id,
            owner_user_uuid: material.user_uuid().to_string(),
            device_uuid: material.device_uuid().to_string(),
            key_epoch_id: material.key_epoch_id().to_string(),
            device_key_id: material.device_key_id().to_string(),
            has_material: true,
        }),
        Err(error) => failed("fscp.v2.materialEnsure", format!("{error}")),
    }
}

/// `fscp.v2.deviceBundles`: return the public §3.2 bundles of the stored material.
///
/// Missing material is a typed rejection: the owner store exists but holds no device material,
/// so no bundle can be signed. No private half is read on the way out.
pub(crate) fn device_bundles(request_id: u64, request: FscpV2DeviceBundlesRequest) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    let store = lock_store(&store);
    match store.has_unaccepted_bootstrap_material() {
        Ok(true) => {
            // The bootstrap POST has not been accepted yet: this material is not a published
            // device identity, so provisioning treats the store as holding no material and
            // enrolls into the server primary epoch or resumes the pending bootstrap.
            return failed(
                "fscp.v2.deviceBundles",
                "the pending bootstrap has not been accepted".to_owned(),
            );
        }
        Ok(false) => {}
        Err(error) => return failed("fscp.v2.deviceBundles", format!("{error}")),
    }
    match store.device_bundles() {
        Ok(bundles) => {
            let (Some(pending_bundle), Some(active_bundle)) = (
                bundle_object(bundles.pending),
                bundle_object(bundles.active),
            ) else {
                // The kernel verifiers only accept objects; a future non-object fails closed.
                return failed(
                    "fscp.v2.deviceBundles",
                    "the stored material assembled a non-object bundle".to_owned(),
                );
            };
            JobOutcome::V2DeviceBundles(FscpV2DeviceBundlesDto {
                request_id,
                pending_bundle,
                active_bundle,
            })
        }
        Err(error) => failed("fscp.v2.deviceBundles", format!("{error}")),
    }
}

/// Narrow a material-verified bundle to the closed object the bridge DTO carries.
fn bundle_object(bundle: serde_json::Value) -> Option<serde_json::Map<String, serde_json::Value>> {
    match bundle {
        serde_json::Value::Object(map) => Some(map),
        _ => None,
    }
}

/// `fscp.v2.signDeviceApproval`: sign the exact §3.4 preimage with the stored device keys.
///
/// Only the approving uuid and both signature halves leave the store. The status literal is
/// narrowed here, so an unknown value is refused before the kernel sees it (the bridge enum is
/// already closed; this keeps the native parse explicit).
pub(crate) fn sign_device_approval(
    request_id: u64,
    request: FscpV2SignDeviceApprovalRequest,
) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    let approving_device_status = match request.approving_device_status {
        FscpV2DeviceApproverStatus::Active => "active",
        FscpV2DeviceApproverStatus::Pending => "pending",
        FscpV2DeviceApproverStatus::Revoked => "revoked",
    };
    let store = lock_store(&store);
    match store.sign_device_approval(NativeV2SignDeviceApproval {
        approving_device_uuid: &request.approving_device_uuid,
        approving_device_status,
        key_epoch_id: &request.key_epoch_id,
        new_device_uuid: &request.new_device_uuid,
        new_device_key_id: &request.new_device_key_id,
        new_device_signing_ed25519_public_key_base64_url: &request
            .new_device_signing_ed25519_public_key_base64_url,
        new_device_signing_ml_dsa65_public_key_base64_url: &request
            .new_device_signing_ml_dsa65_public_key_base64_url,
    }) {
        Ok(approval) => JobOutcome::V2DeviceApproval(FscpV2DeviceApprovalDto {
            request_id,
            approving_device_uuid: approval.approving_device_uuid,
            approval_signature_base64_url: approval.approval_signature_base64_url,
            approval_ml_dsa65_signature_base64_url: approval.approval_ml_dsa65_signature_base64_url,
        }),
        Err(error) => failed("fscp.v2.signDeviceApproval", format!("{error}")),
    }
}

/// `fscp.v2.signDeviceProof`: sign one canonical per-request device proof with the stored
/// device keys.
///
/// The core generates the UTC timestamp and fresh nonce; only the device uuid, the nonce
/// and both public signature halves leave the store.
pub(crate) fn sign_device_proof(
    request_id: u64,
    request: FscpV2SignDeviceProofRequest,
) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    let timestamp_unix_seconds = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => match i64::try_from(duration.as_secs()) {
            Ok(seconds) => seconds,
            Err(_) => {
                return failed(
                    "fscp.v2.signDeviceProof",
                    "the system clock is out of range".to_owned(),
                );
            }
        },
        Err(_) => {
            return failed(
                "fscp.v2.signDeviceProof",
                "the system clock is before the Unix epoch".to_owned(),
            );
        }
    };
    let store = lock_store(&store);
    match store.sign_device_request_proof(
        &request.method,
        &request.path_and_query,
        timestamp_unix_seconds,
    ) {
        Ok(proof) => JobOutcome::V2DeviceProof(FscpV2DeviceProofDto {
            request_id,
            device_uuid: proof.device_uuid,
            timestamp_unix_seconds: proof.timestamp_unix_seconds,
            nonce_base64_url: proof.nonce_base64_url,
            ed25519_signature_base64_url: proof.ed25519_signature_base64_url,
            ml_dsa65_signature_base64_url: proof.ml_dsa65_signature_base64_url,
        }),
        Err(error) => failed("fscp.v2.signDeviceProof", format!("{error}")),
    }
}

/// `fscp.v2.safetyNumber`: compute the §9 safety number of two public identity pairs.
///
/// The kernel orders both identities by their public keys, so `first`/`second` order is
/// irrelevant. The command reads and writes nothing in the store: both identities are public
/// halves supplied by the host.
pub(crate) fn safety_number(request_id: u64, request: FscpV2SafetyNumberRequest) -> JobOutcome {
    let first = NativeV2SafetyIdentity {
        user_uuid: &request.first.user_uuid,
        key_epoch_id: &request.first.key_epoch_id,
        ed25519_public_key_base64_url: &request.first.ed25519_public_key_base64_url,
        ml_dsa65_public_key_base64_url: &request.first.ml_dsa65_public_key_base64_url,
    };
    let second = NativeV2SafetyIdentity {
        user_uuid: &request.second.user_uuid,
        key_epoch_id: &request.second.key_epoch_id,
        ed25519_public_key_base64_url: &request.second.ed25519_public_key_base64_url,
        ml_dsa65_public_key_base64_url: &request.second.ml_dsa65_public_key_base64_url,
    };
    let hex = match safety_number_v2_hex(&request.conversation_uuid, first, second) {
        Ok(hex) => hex,
        Err(error) => return failed("fscp.v2.safetyNumber", format!("{error}")),
    };
    let safety_number = match FscpV2SafetyNumberDtoSafetyNumber::try_from(hex.as_str()) {
        Ok(value) => value,
        Err(_) => {
            return failed(
                "fscp.v2.safetyNumber",
                "the kernel produced an off-contract safety number".to_owned(),
            );
        }
    };
    JobOutcome::V2SafetyNumber(FscpV2SafetyNumberDto {
        request_id,
        safety_number,
    })
}

/// `fscp.v2.sendRetry`: apply the kernel retry policy to one persisted outbound wire.
///
/// The owner store is locked for the decision; the exact stored wire is returned only when the
/// kernel action is `retryPersistedWire`.
pub(crate) fn send_retry(request_id: u64, request: FscpV2SendRetryRequest) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    let message_uuid = match parse_uuid("messageUuid", &request.message_uuid) {
        Ok(uuid) => uuid,
        Err(error) => return failed("fscp.v2.sendRetry", error),
    };
    let regenerated_message_uuid =
        match parse_uuid("regeneratedMessageUuid", &request.regenerated_message_uuid) {
            Ok(uuid) => uuid,
            Err(error) => return failed("fscp.v2.sendRetry", error),
        };
    let mut store = lock_store(&store);
    match block_on(store.retry_pending_send(
        message_uuid,
        send_outcome(request.outcome),
        regenerated_message_uuid,
    )) {
        Ok(decision) => JobOutcome::V2SendRetry(FscpV2SendRetryDto {
            action: retry_action(decision.action),
            code: decision.code.map(str::to_owned),
            message_uuid: decision.message_uuid.to_string(),
            new_message_uuid: decision.new_message_uuid.map(|uuid| uuid.to_string()),
            request_id,
            wire: decision.wire,
        }),
        Err(error) => failed("fscp.v2.sendRetry", format!("{error}")),
    }
}

/// Map the bridge attempt vocabulary onto the native mirror.
fn send_outcome(outcome: FscpV2SendAttemptOutcome) -> NativeV2SendAttemptOutcome {
    match outcome {
        FscpV2SendAttemptOutcome::Acked => NativeV2SendAttemptOutcome::Acked,
        FscpV2SendAttemptOutcome::TransportFailure => NativeV2SendAttemptOutcome::TransportFailure,
        FscpV2SendAttemptOutcome::RecipientsIncomplete => {
            NativeV2SendAttemptOutcome::RecipientsIncomplete
        }
        FscpV2SendAttemptOutcome::MessageUuidConflict => {
            NativeV2SendAttemptOutcome::MessageUuidConflict
        }
        FscpV2SendAttemptOutcome::Rejected => NativeV2SendAttemptOutcome::Rejected,
    }
}

/// Map the native retry action onto the closed bridge enum.
fn retry_action(action: NativeV2SendRetryAction) -> FscpV2SendRetryAction {
    match action {
        NativeV2SendRetryAction::ClearStored => FscpV2SendRetryAction::ClearStored,
        NativeV2SendRetryAction::RetryPersistedWire => FscpV2SendRetryAction::RetryPersistedWire,
        NativeV2SendRetryAction::Rebuild => FscpV2SendRetryAction::Rebuild,
        NativeV2SendRetryAction::Fail => FscpV2SendRetryAction::Fail,
    }
}

/// `fscp.v2.establishOutbound`: derive and store the initiator side of one directed session.
pub(crate) fn establish_outbound(
    request_id: u64,
    request: FscpV2EstablishOutboundRequest,
) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    let bundle: serde_json::Value =
        match serde_json::from_str(&request.recipient_device_bundle_json) {
            Ok(bundle) => bundle,
            Err(_) => {
                return failed(
                    "fscp.v2.establishOutbound",
                    "`recipientDeviceBundleJson` is not JSON".to_owned(),
                );
            }
        };
    let mut store = lock_store(&store);
    match block_on(
        store.establish_outbound_session(&bundle, request.recipient_one_time_pre_key_id.as_deref()),
    ) {
        Ok(established) => JobOutcome::V2Session(FscpV2SessionDto {
            request_id,
            session_id: established.session_id.clone(),
            handshake: Some(handshake_dto(&established.handshake)),
        }),
        Err(error) => failed("fscp.v2.establishOutbound", format!("{error}")),
    }
}

/// `fscp.v2.establishInbound`: answer one PQXDH handshake as received on the wire.
pub(crate) fn establish_inbound(
    request_id: u64,
    request: FscpV2EstablishInboundRequest,
) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    let handshake = match native_handshake(&request.handshake) {
        Ok(handshake) => handshake,
        Err(error) => return failed("fscp.v2.establishInbound", error),
    };
    let native = match inbound_request(&request, &handshake) {
        Ok(native) => native,
        Err(error) => return failed("fscp.v2.establishInbound", error),
    };
    let mut store = lock_store(&store);
    match block_on(store.establish_inbound_session(native)) {
        Ok(established) => JobOutcome::V2Session(FscpV2SessionDto {
            request_id,
            session_id: established.session_id.clone(),
            handshake: None,
        }),
        Err(error) => failed("fscp.v2.establishInbound", format!("{error}")),
    }
}

/// `fscp.v2.sendDm`: advance every recipient session, then build, sign and persist one DM.
pub(crate) fn send_dm(request_id: u64, request: FscpV2SendDmRequest) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    let native = match send_request(request) {
        Ok(native) => native,
        Err(error) => return failed("fscp.v2.sendDm", error),
    };
    let mut store = lock_store(&store);
    match block_on(store.send_dm(native)) {
        Ok(sent) => JobOutcome::V2Sent(FscpV2SentDto {
            request_id,
            message_uuid: sent.persisted.message_uuid.to_string(),
            // The exact bytes persisted before the first attempt (§7.16a); a retry of this
            // messageUuid re-sends them without re-signing.
            wire: sent.persisted.wire.clone(),
        }),
        Err(error) => failed("fscp.v2.sendDm", format!("{error}")),
    }
}

/// `fscp.v2.receiveDm`: gate, verify, decrypt and record one inbound DM.
pub(crate) fn receive_dm(request_id: u64, request: FscpV2ReceiveDmRequest) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    let native = match receive_request(request) {
        Ok(native) => native,
        Err(error) => return failed("fscp.v2.receiveDm", error),
    };
    let mut store = lock_store(&store);
    match block_on(store.receive_dm_with_identity(native)) {
        Ok(received) => match received_dto(request_id, received) {
            Ok(dto) => JobOutcome::V2Received(dto),
            Err(error) => failed("fscp.v2.receiveDm", error),
        },
        // A D54 rebind has its own stable code: the UI must be able to tell a key change apart
        // from a generic decrypt refusal. Nothing was decrypted or written on this path.
        Err(NativeV2SessionError::SenderIdentityRebind(error)) => JobOutcome::FailedCode {
            code: FFI_FSCP_IDENTITY_REBIND,
            detail: format!("fscp.v2.receiveDm: {error}"),
        },
        Err(error) => failed("fscp.v2.receiveDm", format!("{error}")),
    }
}

/// `fscp.v2.receivePreview`: compute the receive verdict against a discarded store copy.
///
/// The payload and result DTOs are the same as `fscp.v2.receiveDm`: the preview only changes the
/// storage target, so a chat-list warm-up cannot consume the replay/session state a later thread
/// read needs.
pub(crate) fn receive_dm_preview(request_id: u64, request: FscpV2ReceiveDmRequest) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    let native = match receive_request(request) {
        Ok(native) => native,
        Err(error) => return failed("fscp.v2.receivePreview", error),
    };
    let mut store = lock_store(&store);
    match block_on(store.receive_dm_preview(native)) {
        Ok(received) => match received_dto(request_id, received) {
            Ok(dto) => JobOutcome::V2ReceivedPreview(dto),
            Err(error) => failed("fscp.v2.receivePreview", error),
        },
        // The preview runs the same checked receive, so a D54 rebind keeps the same stable code
        // as `fscp.v2.receiveDm`; nothing was decrypted or written on either path.
        Err(NativeV2SessionError::SenderIdentityRebind(error)) => JobOutcome::FailedCode {
            code: FFI_FSCP_IDENTITY_REBIND,
            detail: format!("fscp.v2.receivePreview: {error}"),
        },
        Err(error) => failed("fscp.v2.receivePreview", format!("{error}")),
    }
}

/// `fscp.v2.applyD2dEnvelope`: open and apply one verified D2D recovery envelope.
///
/// The envelope and the public source bundle cross as JSON objects; the store's own device
/// material opens them inside the kernel and only the redacted recovery id and epoch count leave.
pub(crate) fn apply_d2d_envelope(
    request_id: u64,
    request: FscpV2ApplyD2dEnvelopeRequest,
) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    let recovery_request_id = match parse_uuid("recoveryRequestId", &request.recovery_request_id) {
        Ok(uuid) => uuid,
        Err(error) => return failed("fscp.v2.applyD2dEnvelope", error),
    };
    let source_device_uuid = match parse_uuid("sourceDeviceUuid", &request.source_device_uuid) {
        Ok(uuid) => uuid,
        Err(error) => return failed("fscp.v2.applyD2dEnvelope", error),
    };
    let now_unix_seconds = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => match i64::try_from(duration.as_secs()) {
            Ok(seconds) => seconds,
            Err(_) => {
                return failed(
                    "fscp.v2.applyD2dEnvelope",
                    "the system clock is out of range".to_owned(),
                );
            }
        },
        Err(_) => {
            return failed(
                "fscp.v2.applyD2dEnvelope",
                "the system clock is before the Unix epoch".to_owned(),
            );
        }
    };
    let envelope = serde_json::Value::Object(request.envelope);
    let source_bundle = serde_json::Value::Object(request.source_bundle);
    let mut store = lock_store(&store);
    match block_on(store.apply_d2d_envelope(
        recovery_request_id,
        source_device_uuid,
        request.expires_at_unix_seconds,
        now_unix_seconds,
        &envelope,
        &source_bundle,
    )) {
        Ok(summary) => match u64::try_from(summary.epochs_applied) {
            Ok(epochs_applied) => JobOutcome::V2D2dApplied(FscpV2D2dAppliedDto {
                request_id,
                recovery_request_id: summary.recovery_request_id.to_string(),
                epochs_applied,
            }),
            Err(_) => failed(
                "fscp.v2.applyD2dEnvelope",
                "the applied epoch count does not fit the bridge counter".to_owned(),
            ),
        },
        Err(error) => failed("fscp.v2.applyD2dEnvelope", format!("{error}")),
    }
}

/// `fscp.v2.bootstrapEpoch`: create the first v2 primary epoch for the owner.
///
/// The native orchestration (`flora_client_native::bootstrap_epoch_v2_native`) generates the
/// genesis device material and the backup passphrase inside Rust, posts the exact request over
/// the host transport seam (`operation = "postEpochs"`) and applies the accepted epoch to the
/// owner store. Only the closed outcome (status, epoch id or refusal code) leaves this function;
/// no passphrase, key half or recovery token crosses the bridge.
pub(crate) fn bootstrap_epoch(request_id: u64, request: FscpV2BootstrapEpochRequest) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    let native = match bootstrap_request(&request) {
        Ok(native) => native,
        Err(error) => return failed("fscp.v2.bootstrapEpoch", error),
    };
    let transport = crate::async_engine::ffi_transport();
    let mut store = lock_store(&store);
    let owner_user_uuid = store.owner_norm().to_owned();
    match block_on(bootstrap_epoch_v2_native(&mut store, &transport, &native)) {
        Ok(NativeV2BootstrapOutcome::Bootstrapped { new_key_epoch_id }) => {
            JobOutcome::V2BootstrapOutcome(FscpV2BootstrapOutcomeDto {
                request_id,
                owner_user_uuid,
                status: FscpV2BootstrapStatus::Bootstrapped,
                new_key_epoch_id: Some(new_key_epoch_id.to_string()),
                code: None,
            })
        }
        Ok(NativeV2BootstrapOutcome::Rejected(reject)) => {
            JobOutcome::V2BootstrapOutcome(FscpV2BootstrapOutcomeDto {
                request_id,
                owner_user_uuid,
                status: FscpV2BootstrapStatus::Rejected,
                new_key_epoch_id: None,
                code: Some(bootstrap_reject_code(reject)),
            })
        }
        // `NativeV2BootstrapOutcome` is non-exhaustive: a future outcome is a refusal this build
        // cannot classify, reported through the closed `unknown` code with no epoch id.
        Ok(_) => JobOutcome::V2BootstrapOutcome(FscpV2BootstrapOutcomeDto {
            request_id,
            owner_user_uuid,
            status: FscpV2BootstrapStatus::Rejected,
            new_key_epoch_id: None,
            code: Some(FscpV2BootstrapOutcomeCode::Unknown),
        }),
        Err(error) => failed("fscp.v2.bootstrapEpoch", format!("{error}")),
    }
}

/// Parse the bridge bootstrap request into the native request; only UUID fields and timestamps.
fn bootstrap_request(
    request: &FscpV2BootstrapEpochRequest,
) -> Result<NativeV2BootstrapRequest, String> {
    let mut one_time_pre_key_ids = Vec::with_capacity(request.one_time_pre_key_ids.len());
    for id in &request.one_time_pre_key_ids {
        one_time_pre_key_ids.push(parse_uuid("oneTimePreKeyIds", id)?);
    }
    Ok(NativeV2BootstrapRequest::new(
        parse_uuid("deviceUuid", &request.device_uuid)?,
        parse_uuid("newKeyEpochId", &request.new_key_epoch_id)?,
        parse_uuid("idempotencyKey", &request.idempotency_key)?,
        parse_uuid("uxConfirmationId", &request.ux_confirmation_id)?,
        parse_uuid("signedPreKeyId", &request.signed_pre_key_id)?,
        one_time_pre_key_ids,
        parse_uuid("backupKeyId", &request.backup_key_id)?,
        request.created_at.clone(),
        request.updated_at.clone(),
    ))
}

/// `fscp.v2.bootstrapEpochWithPassword`: create the first v2 primary epoch sealed by the
/// account password, driving the account FSM state (`notInitialized`/`locked`/`activeNewEpoch`).
///
/// The password is moved into the native request, used only to seal the backup and wiped on
/// drop; only the closed bootstrap outcome leaves.
pub(crate) fn bootstrap_epoch_with_password(
    request_id: u64,
    request: FscpV2BootstrapEpochWithPasswordRequest,
) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    let native = match bootstrap_password_request(request) {
        Ok(native) => native,
        Err(error) => return failed("fscp.v2.bootstrapEpochWithPassword", error),
    };
    let transport = crate::async_engine::ffi_transport();
    let mut store = lock_store(&store);
    let owner_user_uuid = store.owner_norm().to_owned();
    match block_on(bootstrap_epoch_v2_native(&mut store, &transport, &native)) {
        Ok(NativeV2BootstrapOutcome::Bootstrapped { new_key_epoch_id }) => {
            JobOutcome::V2BootstrapOutcome(FscpV2BootstrapOutcomeDto {
                request_id,
                owner_user_uuid,
                status: FscpV2BootstrapStatus::Bootstrapped,
                new_key_epoch_id: Some(new_key_epoch_id.to_string()),
                code: None,
            })
        }
        Ok(NativeV2BootstrapOutcome::Rejected(reject)) => {
            JobOutcome::V2BootstrapOutcome(FscpV2BootstrapOutcomeDto {
                request_id,
                owner_user_uuid,
                status: FscpV2BootstrapStatus::Rejected,
                new_key_epoch_id: None,
                code: Some(bootstrap_reject_code(reject)),
            })
        }
        Ok(_) => JobOutcome::V2BootstrapOutcome(FscpV2BootstrapOutcomeDto {
            request_id,
            owner_user_uuid,
            status: FscpV2BootstrapStatus::Rejected,
            new_key_epoch_id: None,
            code: Some(FscpV2BootstrapOutcomeCode::Unknown),
        }),
        Err(error) => failed("fscp.v2.bootstrapEpochWithPassword", format!("{error}")),
    }
}

/// Parse the password-bound bootstrap request into the native request.
fn bootstrap_password_request(
    request: FscpV2BootstrapEpochWithPasswordRequest,
) -> Result<NativeV2BootstrapRequest, String> {
    if request.account_password.trim().is_empty() {
        return Err("malformed `accountPassword`".to_owned());
    }
    let account_state = match request.account_state {
        FscpV2BootstrapFlowState::NotInitialized => FscpV2BootstrapAccountStateV2::NotInitialized,
        FscpV2BootstrapFlowState::Locked => FscpV2BootstrapAccountStateV2::Locked,
        FscpV2BootstrapFlowState::ActiveNewEpoch => FscpV2BootstrapAccountStateV2::ActiveNewEpoch,
    };
    let account_recovery_session_id = match request.account_recovery_session_id.as_deref() {
        Some(value) => Some(parse_uuid("accountRecoverySessionId", value)?),
        None => None,
    };
    let mut one_time_pre_key_ids = Vec::with_capacity(request.one_time_pre_key_ids.len());
    for id in &request.one_time_pre_key_ids {
        one_time_pre_key_ids.push(parse_uuid("oneTimePreKeyIds", id)?);
    }
    let device_uuid = parse_uuid("deviceUuid", &request.device_uuid)?;
    let new_key_epoch_id = parse_uuid("newKeyEpochId", &request.new_key_epoch_id)?;
    let idempotency_key = parse_uuid("idempotencyKey", &request.idempotency_key)?;
    let ux_confirmation_id = parse_uuid("uxConfirmationId", &request.ux_confirmation_id)?;
    let signed_pre_key_id = parse_uuid("signedPreKeyId", &request.signed_pre_key_id)?;
    let backup_key_id = parse_uuid("backupKeyId", &request.backup_key_id)?;
    Ok(NativeV2BootstrapRequest::new(
        device_uuid,
        new_key_epoch_id,
        idempotency_key,
        ux_confirmation_id,
        signed_pre_key_id,
        one_time_pre_key_ids,
        backup_key_id,
        request.created_at,
        request.updated_at,
    )
    .with_account_state(account_state, account_recovery_session_id)
    .with_account_password(Some(request.account_password)))
}

/// `fscp.v2.restoreKeyBackup`: open the server key backup with the account password and apply
/// its recovered epochs to the owner's store.
///
/// Only the redacted backup outcome leaves: restored carries the applied epoch count, missing
/// carries nothing, rejected carries a closed refusal code.
pub(crate) fn restore_key_backup(
    request_id: u64,
    request: FscpV2RestoreKeyBackupRequest,
) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    if request.password.trim().is_empty() {
        return failed(
            "fscp.v2.restoreKeyBackup",
            "malformed `password`".to_owned(),
        );
    }
    let primary_key_epoch_id = match parse_uuid("primaryKeyEpochId", &request.primary_key_epoch_id)
    {
        Ok(uuid) => uuid,
        Err(error) => return failed("fscp.v2.restoreKeyBackup", error),
    };
    let transport = crate::async_engine::ffi_transport();
    let mut store = lock_store(&store);
    let owner_user_uuid = store.owner_norm().to_owned();
    match block_on(restore_key_backup_v2_native(
        &mut store,
        &transport,
        &request.password,
        primary_key_epoch_id,
    )) {
        Ok(NativeV2BackupRestoreOutcome::Restored { epochs_applied }) => {
            match u64::try_from(epochs_applied) {
                Ok(epochs_applied) => JobOutcome::V2BackupOutcome(FscpV2BackupOutcomeDto {
                    request_id,
                    owner_user_uuid,
                    status: FscpV2BackupOutcomeStatus::Restored,
                    epochs_applied: Some(epochs_applied),
                    backup_revision: None,
                    code: None,
                }),
                Err(_) => failed(
                    "fscp.v2.restoreKeyBackup",
                    "the applied epoch count does not fit the bridge counter".to_owned(),
                ),
            }
        }
        Ok(NativeV2BackupRestoreOutcome::Missing) => {
            JobOutcome::V2BackupOutcome(FscpV2BackupOutcomeDto {
                request_id,
                owner_user_uuid,
                status: FscpV2BackupOutcomeStatus::Missing,
                epochs_applied: None,
                backup_revision: None,
                code: None,
            })
        }
        Ok(NativeV2BackupRestoreOutcome::Rejected(refusal)) => {
            JobOutcome::V2BackupOutcome(FscpV2BackupOutcomeDto {
                request_id,
                owner_user_uuid,
                status: FscpV2BackupOutcomeStatus::Rejected,
                epochs_applied: None,
                backup_revision: None,
                code: Some(backup_refusal_code(refusal)),
            })
        }
        Ok(_) => JobOutcome::V2BackupOutcome(FscpV2BackupOutcomeDto {
            request_id,
            owner_user_uuid,
            status: FscpV2BackupOutcomeStatus::Rejected,
            epochs_applied: None,
            backup_revision: None,
            code: Some(FscpV2BackupOutcomeCode::Unknown),
        }),
        Err(error) => failed("fscp.v2.restoreKeyBackup", format!("{error}")),
    }
}

/// `fscp.v2.rotateKeyBackupPassphrase`: re-seal the stored key backup under the new account
/// password after a password change.
///
/// Only the redacted backup outcome leaves: rotated carries the new backup revision, missing
/// carries nothing, rejected carries a closed refusal code.
pub(crate) fn rotate_key_backup_passphrase(
    request_id: u64,
    request: FscpV2RotateKeyBackupPassphraseRequest,
) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    if request.old_password.trim().is_empty() || request.new_password.trim().is_empty() {
        return failed(
            "fscp.v2.rotateKeyBackupPassphrase",
            "malformed `oldPassword`/`newPassword`".to_owned(),
        );
    }
    let transport = crate::async_engine::ffi_transport();
    let mut store = lock_store(&store);
    let owner_user_uuid = store.owner_norm().to_owned();
    match block_on(rotate_key_backup_passphrase_v2_native(
        &mut store,
        &transport,
        &request.old_password,
        &request.new_password,
        &request.updated_at,
    )) {
        Ok(NativeV2BackupRotateOutcome::Rotated { backup_revision }) => {
            JobOutcome::V2BackupOutcome(FscpV2BackupOutcomeDto {
                request_id,
                owner_user_uuid,
                status: FscpV2BackupOutcomeStatus::Rotated,
                epochs_applied: None,
                backup_revision: Some(backup_revision),
                code: None,
            })
        }
        Ok(NativeV2BackupRotateOutcome::Missing) => {
            JobOutcome::V2BackupOutcome(FscpV2BackupOutcomeDto {
                request_id,
                owner_user_uuid,
                status: FscpV2BackupOutcomeStatus::Missing,
                epochs_applied: None,
                backup_revision: None,
                code: None,
            })
        }
        Ok(NativeV2BackupRotateOutcome::Rejected(refusal)) => {
            JobOutcome::V2BackupOutcome(FscpV2BackupOutcomeDto {
                request_id,
                owner_user_uuid,
                status: FscpV2BackupOutcomeStatus::Rejected,
                epochs_applied: None,
                backup_revision: None,
                code: Some(backup_refusal_code(refusal)),
            })
        }
        Ok(_) => JobOutcome::V2BackupOutcome(FscpV2BackupOutcomeDto {
            request_id,
            owner_user_uuid,
            status: FscpV2BackupOutcomeStatus::Rejected,
            epochs_applied: None,
            backup_revision: None,
            code: Some(FscpV2BackupOutcomeCode::Unknown),
        }),
        Err(error) => failed("fscp.v2.rotateKeyBackupPassphrase", format!("{error}")),
    }
}

/// Map the native backup refusal vocabulary onto the closed bridge outcome code.
fn backup_refusal_code(refusal: NativeV2BackupRefusal) -> FscpV2BackupOutcomeCode {
    match refusal {
        NativeV2BackupRefusal::Unreadable => FscpV2BackupOutcomeCode::Unreadable,
        NativeV2BackupRefusal::RevisionBelowWatermark => {
            FscpV2BackupOutcomeCode::RevisionBelowWatermark
        }
        NativeV2BackupRefusal::RevisionBelowPin => FscpV2BackupOutcomeCode::RevisionBelowPin,
        NativeV2BackupRefusal::EpochMismatch => FscpV2BackupOutcomeCode::EpochMismatch,
        NativeV2BackupRefusal::RevisionConflict => FscpV2BackupOutcomeCode::RevisionConflict,
        NativeV2BackupRefusal::Malformed => FscpV2BackupOutcomeCode::Malformed,
        NativeV2BackupRefusal::DeviceMaterial => FscpV2BackupOutcomeCode::DeviceMaterial,
        _ => FscpV2BackupOutcomeCode::Unknown,
    }
}

/// Map the native refusal vocabulary onto the closed bridge outcome code.
fn bootstrap_reject_code(reject: EpochRotationRejectV2) -> FscpV2BootstrapOutcomeCode {
    match reject {
        EpochRotationRejectV2::NotAllowed => FscpV2BootstrapOutcomeCode::NotAllowed,
        EpochRotationRejectV2::StepUpRequired => FscpV2BootstrapOutcomeCode::StepUpRequired,
        EpochRotationRejectV2::RevisionConflict => FscpV2BootstrapOutcomeCode::RevisionConflict,
        EpochRotationRejectV2::EpochMismatch => FscpV2BootstrapOutcomeCode::EpochMismatch,
        EpochRotationRejectV2::IdentityConflict => FscpV2BootstrapOutcomeCode::IdentityConflict,
        EpochRotationRejectV2::UnsupportedVersion => FscpV2BootstrapOutcomeCode::UnsupportedVersion,
        EpochRotationRejectV2::KdfNotAllowed => FscpV2BootstrapOutcomeCode::KdfNotAllowed,
        EpochRotationRejectV2::Unknown => FscpV2BootstrapOutcomeCode::Unknown,
        _ => FscpV2BootstrapOutcomeCode::Unknown,
    }
}

/// Map the closed bridge stored-device status onto the kernel vocabulary.
fn stored_status(status: BridgeStoredDeviceStatus) -> NativeStoredDeviceStatus {
    match status {
        BridgeStoredDeviceStatus::Pending => NativeStoredDeviceStatus::Pending,
        BridgeStoredDeviceStatus::Active => NativeStoredDeviceStatus::Active,
        BridgeStoredDeviceStatus::Revoked => NativeStoredDeviceStatus::Revoked,
    }
}

/// Build the native D2D target request from the closed public bridge fields.
#[allow(clippy::too_many_arguments)]
fn d2d_target_request(
    user_uuid: &str,
    key_epoch_id: &str,
    target_device_uuid: &str,
    target_device_key_id: &str,
    target_bundle: &serde_json::Map<String, serde_json::Value>,
    target_status: BridgeStoredDeviceStatus,
    approve_record: Option<&serde_json::Map<String, serde_json::Value>>,
    approver_bundle: Option<&serde_json::Map<String, serde_json::Value>>,
    approver_status: Option<BridgeStoredDeviceStatus>,
) -> Result<NativeV2D2dTargetRequest, String> {
    if approver_bundle.is_some() != approver_status.is_some() {
        return Err("approverBundle and approverStatus must be present together".to_owned());
    }
    Ok(NativeV2D2dTargetRequest {
        user_uuid: parse_uuid("userUuid", user_uuid)?,
        key_epoch_id: parse_uuid("keyEpochId", key_epoch_id)?,
        target_device_uuid: parse_uuid("targetDeviceUuid", target_device_uuid)?,
        target_device_key_id: parse_uuid("targetDeviceKeyId", target_device_key_id)?,
        target_bundle: serde_json::Value::Object(target_bundle.clone()),
        target_status: stored_status(target_status),
        approve_record: approve_record.map(|record| serde_json::Value::Object(record.clone())),
        approver_bundle: approver_bundle.map(|bundle| serde_json::Value::Object(bundle.clone())),
        approver_status: approver_status.map(stored_status),
    })
}

/// Narrow the kernel's verified target ids and fingerprint to the closed event DTO.
fn d2d_target_prepared_dto(
    request_id: u64,
    prepared: &NativeV2D2dPreparedTarget,
) -> Result<FscpV2D2dTargetPreparedDto, String> {
    let device_uuid = prepared.device_uuid.to_string();
    let device_key_id = prepared.device_key_id.to_string();
    let device_uuid = FscpV2D2dTargetPreparedDtoDeviceUuid::try_from(device_uuid.as_str())
        .map_err(|_| "the kernel produced a blank target deviceUuid".to_owned())?;
    let device_key_id = FscpV2D2dTargetPreparedDtoDeviceKeyId::try_from(device_key_id.as_str())
        .map_err(|_| "the kernel produced a blank target deviceKeyId".to_owned())?;
    let fingerprint_hex =
        FscpV2D2dTargetPreparedDtoFingerprintHex::try_from(prepared.fingerprint_hex.as_str())
            .map_err(|_| "the kernel produced an off-contract D2D fingerprint".to_owned())?;
    Ok(FscpV2D2dTargetPreparedDto {
        request_id,
        device_uuid,
        device_key_id,
        fingerprint_hex,
    })
}

/// Narrow the kernel's built recovery envelope to the closed event DTO.
fn d2d_envelope_built_dto(
    request_id: u64,
    built: NativeV2D2dRecoveryEnvelope,
) -> Result<FscpV2D2dEnvelopeBuiltDto, String> {
    let NativeV2D2dRecoveryEnvelope {
        recovery_request_id,
        envelope,
    } = built;
    let envelope = match envelope {
        serde_json::Value::Object(map) => map,
        _ => return Err("the kernel produced a non-object D2D recovery envelope".to_owned()),
    };
    let recovery_text = recovery_request_id.to_string();
    let recovery_request_id =
        FscpV2D2dEnvelopeBuiltDtoRecoveryRequestId::try_from(recovery_text.as_str())
            .map_err(|_| "the kernel produced a blank recoveryRequestId".to_owned())?;
    Ok(FscpV2D2dEnvelopeBuiltDto {
        request_id,
        recovery_request_id,
        envelope,
    })
}

/// `fscp.v2.prepareD2dTarget`: resolve and fingerprint one D2D target without any store.
///
/// The request carries only public registry fields, so no owner store is opened and no material
/// is read; the kernel returns the verified target ids and the confirmation fingerprint.
pub(crate) fn prepare_d2d_target(
    request_id: u64,
    request: FscpV2PrepareD2dTargetRequest,
) -> JobOutcome {
    let native = match d2d_target_request(
        &request.user_uuid,
        &request.key_epoch_id,
        &request.target_device_uuid,
        &request.target_device_key_id,
        &request.target_bundle,
        request.target_status,
        request.approve_record.as_ref(),
        request.approver_bundle.as_ref(),
        request.approver_status,
    ) {
        Ok(native) => native,
        Err(error) => return failed("fscp.v2.prepareD2dTarget", error),
    };
    match block_on(prepare_d2d_target_v2_native(&native)) {
        Ok(prepared) => match d2d_target_prepared_dto(request_id, &prepared) {
            Ok(dto) => JobOutcome::V2D2dTargetPrepared(dto),
            Err(error) => failed("fscp.v2.prepareD2dTarget", error),
        },
        Err(error) => failed("fscp.v2.prepareD2dTarget", format!("{error}")),
    }
}

/// `fscp.v2.sendD2dRecovery`: seal one D2D recovery envelope from the owner's stored material.
///
/// The owner store is locked for the build. Only the public envelope object leaves; the
/// trusted-device approval token stays with the host and is never part of this request.
pub(crate) fn send_d2d_recovery(
    request_id: u64,
    request: FscpV2SendD2dRecoveryRequest,
) -> JobOutcome {
    let store = match store_of(&request.owner_user_uuid) {
        Ok(store) => store,
        Err(error) => return blank_owner(error),
    };
    let target = match d2d_target_request(
        &request.user_uuid,
        &request.key_epoch_id,
        &request.target_device_uuid,
        &request.target_device_key_id,
        &request.target_bundle,
        request.target_status,
        request.approve_record.as_ref(),
        request.approver_bundle.as_ref(),
        request.approver_status,
    ) {
        Ok(target) => target,
        Err(error) => return failed("fscp.v2.sendD2dRecovery", error),
    };
    let recovery_request_id = match parse_uuid("recoveryRequestId", &request.recovery_request_id) {
        Ok(uuid) => uuid,
        Err(error) => return failed("fscp.v2.sendD2dRecovery", error),
    };
    let native = NativeV2D2dSendRequest {
        target,
        recovery_request_id,
        confirmation_hex: request.confirmation_hex,
    };
    let mut store = lock_store(&store);
    match block_on(store.send_d2d_recovery(&native)) {
        Ok(built) => match d2d_envelope_built_dto(request_id, built) {
            Ok(dto) => JobOutcome::V2D2dEnvelopeBuilt(dto),
            Err(error) => failed("fscp.v2.sendD2dRecovery", error),
        },
        Err(error) => failed("fscp.v2.sendD2dRecovery", format!("{error}")),
    }
}

/// The store of one owner; a malformed owner or a full owner-store table is a rejection, not a
/// new store.
fn store_of(owner_user_uuid: &str) -> Result<Arc<crate::runtime::V2StoreSlot>, String> {
    let slot = crate::lock_runtime()
        .v2_store(owner_user_uuid)
        .ok_or_else(|| {
            "the owner is malformed or the owner-store table is full; no FCS-2 store can be bound"
                .to_owned()
        })?;
    slot.ensure_hydrated()?;
    Ok(slot)
}

fn blank_owner(error: String) -> JobOutcome {
    JobOutcome::Failed(format!("fcs2: {error}"))
}

fn lock_store(store: &crate::runtime::V2StoreSlot) -> std::sync::MutexGuard<'_, NativeV2Stores> {
    store.lock_store()
}

/// Flush the owner's v2 store to the host sealed storage after one job.
///
/// Runs even when the job failed: a pending rotation/bootstrap or partially applied state must
/// survive a restart so the next command can resume or fail closed. A failed flush turns the
/// outcome into a rejected command instead of reporting success on unpersisted keys.
pub(crate) fn persist_after<F>(owner_user_uuid: &str, run: F) -> JobOutcome
where
    F: FnOnce() -> JobOutcome,
{
    let outcome = run();
    persist_outcome_after(owner_user_uuid, outcome)
}

fn persist_outcome_after(owner_user_uuid: &str, outcome: JobOutcome) -> JobOutcome {
    #[cfg(test)]
    PERSIST_OUTCOME_CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let slot = crate::lock_runtime().v2_store_existing(owner_user_uuid);
    if let Some(slot) = slot
        && let Err(error) = slot.persist_if_loaded()
    {
        return JobOutcome::Failed(format!("fcs2: {error}"));
    }
    outcome
}

/// `fscp.v2.receiveDm` wrapper: skip the flush when the kernel replay gate mutated nothing.
///
/// `receive_dm_v2`/`receive_dm_checked_v2` (`flora_client_fscp/src/v2.rs`) return both terminal
/// duplicate verdicts before verification, unwrap, session access or any store write; the doc
/// comments there require that they "mutate nothing". `received_dto` maps the kernel
/// `ExactStoredReplay` to bridge `Stored` and `DuplicateWithoutStoredResult` to bridge `Dropped`.
/// An `Opened` receive and every failure still flush: a first-contact handshake may have written
/// session state before a later error.
pub(crate) fn persist_after_receive_dm<F>(owner_user_uuid: &str, run: F) -> JobOutcome
where
    F: FnOnce() -> JobOutcome,
{
    let outcome = run();
    if receive_dm_mutates_nothing(&outcome) {
        return outcome;
    }
    persist_outcome_after(owner_user_uuid, outcome)
}

fn receive_dm_mutates_nothing(outcome: &JobOutcome) -> bool {
    matches!(
        outcome,
        JobOutcome::V2Received(dto)
            if matches!(
                dto.outcome,
                FscpV2ReceiveOutcome::Stored | FscpV2ReceiveOutcome::Dropped
            )
    )
}

#[cfg(test)]
static PERSIST_OUTCOME_CALLS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

fn failed(operation: &str, detail: String) -> JobOutcome {
    JobOutcome::Failed(format!("{operation}: {detail}"))
}

fn parse_uuid(field: &'static str, value: &str) -> Result<Uuid, String> {
    Uuid::parse_str(value).map_err(|_| format!("malformed `{field}`"))
}

fn material_spec(
    request: &FscpV2MaterialEnsureRequest,
) -> Result<FscpV2DeviceMaterialSpecV2, String> {
    let mut one_time_pre_key_ids = Vec::with_capacity(request.one_time_pre_key_ids.len());
    for id in &request.one_time_pre_key_ids {
        one_time_pre_key_ids.push(parse_uuid("oneTimePreKeyIds", id)?);
    }
    Ok(FscpV2DeviceMaterialSpecV2 {
        user_uuid: parse_uuid("ownerUserUuid", &request.owner_user_uuid)?,
        device_uuid: parse_uuid("deviceUuid", &request.device_uuid)?,
        key_epoch_id: parse_uuid("keyEpochId", &request.key_epoch_id)?,
        signed_pre_key_id: parse_uuid("signedPreKeyId", &request.signed_pre_key_id)?,
        one_time_pre_key_ids,
    })
}

/// The kernel handshake block as the bridge hands it back.
fn handshake_dto(handshake: &HandshakeInputV2) -> FscpV2HandshakeDto {
    FscpV2HandshakeDto {
        recipient_device_key_id: handshake.recipient_device_key_id.to_string(),
        recipient_signed_pre_key_id: handshake.recipient_signed_pre_key_id.to_string(),
        recipient_one_time_pre_key_id: handshake
            .recipient_one_time_pre_key_id
            .map(|id| id.to_string()),
        ephemeral_public_key_base64_url: encode_base64url_v2(
            handshake.ephemeral_public_key.as_bytes(),
        ),
        ml_kem_ciphertext_base64_url: encode_base64url_v2(&handshake.ml_kem_ciphertext),
    }
}

/// The bridge handshake DTO back to the native facade.
fn native_handshake(handshake: &FscpV2HandshakeDto) -> Result<NativeV2Handshake, String> {
    Ok(NativeV2Handshake {
        recipient_device_key_id: parse_uuid(
            "handshake.recipientDeviceKeyId",
            &handshake.recipient_device_key_id,
        )?,
        recipient_signed_pre_key_id: parse_uuid(
            "handshake.recipientSignedPreKeyId",
            &handshake.recipient_signed_pre_key_id,
        )?,
        recipient_one_time_pre_key_id: handshake
            .recipient_one_time_pre_key_id
            .as_deref()
            .map(|id| parse_uuid("handshake.recipientOneTimePreKeyId", id))
            .transpose()?,
        ephemeral_public_key_base64_url: handshake.ephemeral_public_key_base64_url.clone(),
        ml_kem_ciphertext_base64_url: handshake.ml_kem_ciphertext_base64_url.clone(),
    })
}

fn inbound_request<'a>(
    request: &'a FscpV2EstablishInboundRequest,
    handshake: &'a NativeV2Handshake,
) -> Result<NativeV2InboundSessionRequest<'a>, String> {
    Ok(NativeV2InboundSessionRequest {
        sender_user_uuid: parse_uuid("senderUserUuid", &request.sender_user_uuid)?,
        sender_device_uuid: parse_uuid("senderDeviceUuid", &request.sender_device_uuid)?,
        sender_key_epoch_id: parse_uuid("senderKeyEpochId", &request.sender_key_epoch_id)?,
        sender_identity_dh_public_key_base64_url: &request.sender_identity_dh_public_key_base64_url,
        handshake,
        received_session_id: &request.received_session_id,
        initiator_ratchet_dh_public_key_base64_url: &request
            .initiator_ratchet_dh_public_key_base64_url,
    })
}

fn device_ref(device: &FscpV2DeviceRefDto) -> Result<NativeV2DeviceRef, String> {
    Ok(NativeV2DeviceRef {
        user_uuid: parse_uuid("deviceRef.userUuid", &device.user_uuid)?,
        device_uuid: parse_uuid("deviceRef.deviceUuid", &device.device_uuid)?,
        device_key_id: parse_uuid("deviceRef.deviceKeyId", &device.device_key_id)?,
    })
}

fn device_refs(devices: &[FscpV2DeviceRefDto]) -> Result<Vec<NativeV2DeviceRef>, String> {
    devices.iter().map(device_ref).collect()
}

fn recipient(recipient: &FscpV2SendRecipientDto) -> Result<NativeV2SendRecipient, String> {
    Ok(NativeV2SendRecipient {
        user_uuid: parse_uuid("recipients.userUuid", &recipient.user_uuid)?,
        device_uuid: parse_uuid("recipients.deviceUuid", &recipient.device_uuid)?,
        recipient_device_key_id: parse_uuid(
            "recipients.recipientDeviceKeyId",
            &recipient.recipient_device_key_id,
        )?,
        session_id: recipient.session_id.clone(),
        handshake: recipient
            .handshake
            .as_ref()
            .map(native_handshake)
            .transpose()?,
    })
}

fn send_request(request: FscpV2SendDmRequest) -> Result<NativeV2SendDmRequest, String> {
    let mut recipients = Vec::with_capacity(request.recipients.len());
    for entry in &request.recipients {
        recipients.push(recipient(entry)?);
    }
    Ok(NativeV2SendDmRequest {
        conversation_uuid: parse_uuid("conversationUuid", &request.conversation_uuid)?,
        key_epoch_id: parse_uuid("keyEpochId", &request.key_epoch_id)?,
        message_uuid: parse_uuid("messageUuid", &request.message_uuid)?,
        message_key_id: parse_uuid("messageKeyId", &request.message_key_id)?,
        sender_user_uuid: parse_uuid("senderUserUuid", &request.sender_user_uuid)?,
        sender_device_uuid: parse_uuid("senderDeviceUuid", &request.sender_device_uuid)?,
        created_at: request.created_at,
        plaintext: serde_json::Value::Object(request.plaintext),
        recipients,
        sender_device_key_bundle: request
            .sender_device_key_bundle
            .map(serde_json::Value::Object),
        frank_tag_base64_url: request.frank_tag_base64_url,
        sender_devices: device_refs(&request.sender_devices)?,
        receiver_devices: device_refs(&request.receiver_devices)?,
        sender_other_epoch_devices: device_refs(&request.sender_other_epoch_devices)?,
    })
}

/// Registry status of the sender device in the kernel vocabulary.
fn sender_status(status: FscpV2SenderDeviceStatus) -> NativeV2SenderDeviceStatus {
    match status {
        FscpV2SenderDeviceStatus::Active => NativeV2SenderDeviceStatus::Active,
        FscpV2SenderDeviceStatus::Pending => NativeV2SenderDeviceStatus::Pending,
        FscpV2SenderDeviceStatus::Revoked => NativeV2SenderDeviceStatus::Revoked,
        FscpV2SenderDeviceStatus::Unknown => NativeV2SenderDeviceStatus::Unknown,
    }
}

fn receive_request(request: FscpV2ReceiveDmRequest) -> Result<NativeV2ReceiveDmRequest, String> {
    Ok(NativeV2ReceiveDmRequest {
        wire: request.wire,
        sender_user_uuid: parse_uuid("senderUserUuid", &request.sender_user_uuid)?,
        sender_device_uuid: parse_uuid("senderDeviceUuid", &request.sender_device_uuid)?,
        sender_device_status: sender_status(request.sender_device_status),
        sender_epoch_current: request.sender_epoch_current,
        sender_bundle_revision_retained: request.sender_bundle_revision_retained,
        received_at_unix_seconds: request.received_at_unix_seconds,
    })
}

/// The replay verdict as the bridge reports it, with the D54 sender-identity result.
///
/// Only a fresh wire and an exact replay carry the plaintext: a consumed ratchet position without
/// a stored result is dropped silently, and a refusal never reaches this function (the facade
/// reports it as an error). The verdict and the verified account identity travel together and
/// only with an opened outcome; an inconsistent combination is refused instead of being papered
/// over, and a rebind is never an accepted receive.
fn received_dto(
    request_id: u64,
    received: NativeV2ReceiveDmV2,
) -> Result<FscpV2ReceivedDto, String> {
    let NativeV2ReceiveDmV2 {
        outcome,
        identity,
        account_identity,
    } = received;
    let identity_verdict = identity_verdict(identity)?;
    let (outcome, plaintext_json, rejection, envelope) = match outcome {
        FscpV2ReceiveOutcomeV2::Opened(opened) => (
            FscpV2ReceiveOutcome::Opened,
            Some(opened.opened.plaintext_json),
            None,
            Some((
                opened.opened.envelope.sender_user_uuid,
                opened.opened.envelope.key_epoch_id,
            )),
        ),
        FscpV2ReceiveOutcomeV2::Stored(stored) => (
            FscpV2ReceiveOutcome::Stored,
            Some(stored.plaintext_json),
            None,
            None,
        ),
        FscpV2ReceiveOutcomeV2::Duplicate => (FscpV2ReceiveOutcome::Dropped, None, None, None),
        // The kernel verdict enum is non-exhaustive; a future variant is refused, not treated as
        // an open message.
        other => (
            FscpV2ReceiveOutcome::Rejected,
            None,
            Some(format!("unknown receive verdict {other:?}")),
            None,
        ),
    };
    if identity_verdict.is_some() != account_identity.is_some() {
        return Err(
            "the D54 identity verdict and the verified sender account identity must be present together"
                .to_owned(),
        );
    }
    let sender_identity = match (envelope, account_identity) {
        (Some((user_uuid, key_epoch_id)), Some(identity)) => {
            Some(sender_identity_dto(user_uuid, key_epoch_id, &identity))
        }
        (Some(_), None) => None,
        (None, Some(_)) => {
            return Err(
                "the verified sender account identity is only reported for an opened outcome"
                    .to_owned(),
            );
        }
        (None, None) => None,
    };
    Ok(FscpV2ReceivedDto {
        request_id,
        outcome,
        plaintext_json,
        rejection,
        identity_verdict,
        sender_identity,
    })
}

/// The successful D54 verdict as the bridge vocabulary; a rebind is a receive error.
fn identity_verdict(
    identity: Option<IdentityBindingVerdictV2>,
) -> Result<Option<FscpV2IdentityBindingVerdict>, String> {
    match identity {
        None => Ok(None),
        Some(IdentityBindingVerdictV2::Bound) => Ok(Some(FscpV2IdentityBindingVerdict::Bound)),
        Some(IdentityBindingVerdictV2::FirstContact) => {
            Ok(Some(FscpV2IdentityBindingVerdict::FirstContact))
        }
        Some(IdentityBindingVerdictV2::Rebind) => Err(
            "the checked receive accepted a wire whose sender identity is a D54 rebind".to_owned(),
        ),
        // The verdict enum is non-exhaustive: a future variant is refused instead of being
        // reported as a known binding.
        Some(other) => Err(format!("unknown D54 identity verdict {other:?}")),
    }
}

/// The verified account identity of the sender as the bridge reports it.
fn sender_identity_dto(
    user_uuid: Uuid,
    key_epoch_id: Uuid,
    identity: &AccountIdentityPublicV2,
) -> FscpV2SafetyIdentityDto {
    FscpV2SafetyIdentityDto {
        user_uuid: user_uuid.to_string(),
        key_epoch_id: key_epoch_id.to_string(),
        ed25519_public_key_base64_url: encode_base64url_v2(identity.ed25519_public_key()),
        ml_dsa65_public_key_base64_url: encode_base64url_v2(identity.ml_dsa_65_public_key()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn received_outcome(outcome: FscpV2ReceiveOutcome) -> JobOutcome {
        JobOutcome::V2Received(FscpV2ReceivedDto {
            request_id: 7,
            outcome,
            plaintext_json: None,
            rejection: None,
            identity_verdict: None,
            sender_identity: None,
        })
    }

    fn persist_calls() -> usize {
        PERSIST_OUTCOME_CALLS.load(Ordering::SeqCst)
    }

    #[test]
    fn a_replayed_receive_skips_the_post_job_flush() {
        crate::tests::scoped(|| {
            let owner = user_uuid().to_string();
            let before = persist_calls();
            let outcome =
                persist_after_receive_dm(&owner, || received_outcome(FscpV2ReceiveOutcome::Stored));
            assert!(matches!(
                outcome,
                JobOutcome::V2Received(dto) if dto.outcome == FscpV2ReceiveOutcome::Stored
            ));
            assert_eq!(
                persist_calls(),
                before,
                "a stored replay mutates nothing and must not flush the store"
            );
        });
    }

    #[test]
    fn a_dropped_duplicate_receive_skips_the_post_job_flush() {
        crate::tests::scoped(|| {
            let owner = user_uuid().to_string();
            let before = persist_calls();
            let outcome = persist_after_receive_dm(&owner, || {
                received_outcome(FscpV2ReceiveOutcome::Dropped)
            });
            assert!(matches!(
                outcome,
                JobOutcome::V2Received(dto) if dto.outcome == FscpV2ReceiveOutcome::Dropped
            ));
            assert_eq!(
                persist_calls(),
                before,
                "a duplicate without a stored result mutates nothing and must not flush"
            );
        });
    }

    #[test]
    fn an_opened_receive_and_rejections_still_flush() {
        crate::tests::scoped(|| {
            let owner = user_uuid().to_string();
            for outcome in [
                received_outcome(FscpV2ReceiveOutcome::Opened),
                received_outcome(FscpV2ReceiveOutcome::Rejected),
                JobOutcome::Failed("fscp.v2.receiveDm: bad envelope".to_owned()),
                JobOutcome::FailedCode {
                    code: FFI_FSCP_IDENTITY_REBIND,
                    detail: "fscp.v2.receiveDm: identity rebind".to_owned(),
                },
            ] {
                let before = persist_calls();
                let _ = persist_after_receive_dm(&owner, || outcome);
                assert_eq!(
                    persist_calls(),
                    before + 1,
                    "a mutating or failed receive must still flush"
                );
            }
        });
    }

    #[test]
    fn persist_after_still_flushes_every_other_v2_job() {
        crate::tests::scoped(|| {
            let owner = user_uuid().to_string();
            let before = persist_calls();
            let outcome = persist_after(&owner, || JobOutcome::Done);
            assert!(matches!(outcome, JobOutcome::Done));
            assert_eq!(persist_calls(), before + 1);
        });
    }

    fn user_uuid() -> Uuid {
        Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").expect("user uuid")
    }

    fn key_epoch_id() -> Uuid {
        Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaac").expect("epoch uuid")
    }

    fn account_identity() -> AccountIdentityPublicV2 {
        AccountIdentityPublicV2::from_public_keys([0x26; 32], vec![0x27; 1952])
            .expect("account identity public keys")
    }

    fn received(
        outcome: FscpV2ReceiveOutcomeV2,
        identity: Option<IdentityBindingVerdictV2>,
        account_identity: Option<AccountIdentityPublicV2>,
    ) -> NativeV2ReceiveDmV2 {
        NativeV2ReceiveDmV2 {
            outcome,
            identity,
            account_identity,
        }
    }

    #[test]
    fn the_d54_verdict_maps_to_the_bridge_vocabulary() {
        assert_eq!(identity_verdict(None).expect("no verdict"), None);
        assert_eq!(
            identity_verdict(Some(IdentityBindingVerdictV2::Bound)).expect("bound"),
            Some(FscpV2IdentityBindingVerdict::Bound)
        );
        assert_eq!(
            identity_verdict(Some(IdentityBindingVerdictV2::FirstContact)).expect("first contact"),
            Some(FscpV2IdentityBindingVerdict::FirstContact)
        );
        let error = identity_verdict(Some(IdentityBindingVerdictV2::Rebind))
            .expect_err("a rebind is not an accepted receive");
        assert!(error.contains("rebind"), "{error}");
    }

    #[test]
    fn the_verified_identity_carries_both_public_halves() {
        let dto = sender_identity_dto(user_uuid(), key_epoch_id(), &account_identity());
        assert_eq!(dto.user_uuid, user_uuid().to_string());
        assert_eq!(dto.key_epoch_id, key_epoch_id().to_string());
        assert_eq!(
            dto.ed25519_public_key_base64_url,
            encode_base64url_v2(&[0x26; 32])
        );
        assert_eq!(
            dto.ml_dsa65_public_key_base64_url,
            encode_base64url_v2(&[0x27; 1952])
        );
    }

    #[test]
    fn a_terminal_replay_carries_no_verdict_and_no_identity() {
        let dto = received_dto(7, received(FscpV2ReceiveOutcomeV2::Duplicate, None, None))
            .expect("a duplicate maps");
        assert_eq!(dto.request_id, 7);
        assert_eq!(dto.outcome, FscpV2ReceiveOutcome::Dropped);
        assert!(dto.plaintext_json.is_none());
        assert!(dto.identity_verdict.is_none());
        assert!(dto.sender_identity.is_none());
    }

    #[test]
    fn a_rebind_never_maps_to_an_accepted_receive() {
        let error = received_dto(
            7,
            received(
                FscpV2ReceiveOutcomeV2::Duplicate,
                Some(IdentityBindingVerdictV2::Rebind),
                None,
            ),
        )
        .expect_err("a rebind must fail the command");
        assert!(error.contains("rebind"), "{error}");
    }

    #[test]
    fn a_verdict_without_an_identity_is_refused() {
        let error = received_dto(
            7,
            received(
                FscpV2ReceiveOutcomeV2::Duplicate,
                Some(IdentityBindingVerdictV2::Bound),
                None,
            ),
        )
        .expect_err("the verdict and the identity travel together");
        assert!(error.contains("together"), "{error}");
    }

    #[test]
    fn an_identity_without_a_verdict_is_refused() {
        let error = received_dto(
            7,
            received(
                FscpV2ReceiveOutcomeV2::Duplicate,
                None,
                Some(account_identity()),
            ),
        )
        .expect_err("the verdict and the identity travel together");
        assert!(error.contains("together"), "{error}");
    }

    #[test]
    fn an_identity_on_a_non_opened_outcome_is_refused() {
        let error = received_dto(
            7,
            received(
                FscpV2ReceiveOutcomeV2::Duplicate,
                Some(IdentityBindingVerdictV2::Bound),
                Some(account_identity()),
            ),
        )
        .expect_err("only an opened outcome carries the sender identity");
        assert!(error.contains("opened"), "{error}");
    }
}
