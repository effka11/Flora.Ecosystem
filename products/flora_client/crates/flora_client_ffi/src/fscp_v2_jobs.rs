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

use std::sync::{Arc, Mutex, PoisonError};

use flora_client_bridge_contracts::generated::FscpV2SafetyNumberDtoSafetyNumber;
use flora_client_bridge_contracts::{
    FscpV2DeviceApprovalDto, FscpV2DeviceApproverStatus, FscpV2DeviceBundlesDto,
    FscpV2DeviceBundlesRequest, FscpV2DeviceRefDto, FscpV2EstablishInboundRequest,
    FscpV2EstablishOutboundRequest, FscpV2HandshakeDto, FscpV2MaterialEnsureRequest,
    FscpV2MaterialStateDto, FscpV2ReceiveDmRequest, FscpV2ReceiveOutcome, FscpV2ReceivedDto,
    FscpV2SafetyNumberDto, FscpV2SafetyNumberRequest, FscpV2SendAttemptOutcome,
    FscpV2SendDmRequest, FscpV2SendRecipientDto, FscpV2SendRetryAction, FscpV2SendRetryDto,
    FscpV2SendRetryRequest, FscpV2SenderDeviceStatus, FscpV2SentDto, FscpV2SessionDto,
    FscpV2SignDeviceApprovalRequest,
};
use flora_client_native::{
    FscpV2DeviceMaterialSpecV2, FscpV2ReceiveOutcomeV2, HandshakeInputV2, NativeV2DeviceRef,
    NativeV2Handshake, NativeV2InboundSessionRequest, NativeV2ReceiveDmRequest,
    NativeV2SafetyIdentity, NativeV2SendAttemptOutcome, NativeV2SendDmRequest,
    NativeV2SendRecipient, NativeV2SendRetryAction, NativeV2SenderDeviceStatus,
    NativeV2SignDeviceApproval, NativeV2Stores, encode_base64url_v2, safety_number_v2_hex,
};
use uuid::Uuid;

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
    match block_on(store.receive_dm(native)) {
        Ok(outcome) => JobOutcome::V2Received(received_dto(request_id, outcome)),
        Err(error) => failed("fscp.v2.receiveDm", format!("{error}")),
    }
}

/// The store of one owner; a blank owner is a rejection, not a new store.
fn store_of(owner_user_uuid: &str) -> Result<Arc<Mutex<NativeV2Stores>>, String> {
    crate::lock_runtime()
        .v2_store(owner_user_uuid)
        .ok_or_else(|| "the owner is blank; no FCS-2 store can be bound".to_owned())
}

fn blank_owner(error: String) -> JobOutcome {
    JobOutcome::Failed(format!("fcs2: {error}"))
}

fn lock_store(store: &Mutex<NativeV2Stores>) -> std::sync::MutexGuard<'_, NativeV2Stores> {
    store.lock().unwrap_or_else(PoisonError::into_inner)
}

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

/// The replay verdict as the bridge reports it.
///
/// Only a fresh wire and an exact replay carry the plaintext: a consumed ratchet position without
/// a stored result is dropped silently, and a refusal never reaches this function (the facade
/// reports it as an error).
fn received_dto(request_id: u64, outcome: FscpV2ReceiveOutcomeV2) -> FscpV2ReceivedDto {
    let (outcome, plaintext_json, rejection) = match outcome {
        FscpV2ReceiveOutcomeV2::Opened(opened) => (
            FscpV2ReceiveOutcome::Opened,
            Some(opened.opened.plaintext_json),
            None,
        ),
        FscpV2ReceiveOutcomeV2::Stored(stored) => (
            FscpV2ReceiveOutcome::Stored,
            Some(stored.plaintext_json),
            None,
        ),
        FscpV2ReceiveOutcomeV2::Duplicate => (FscpV2ReceiveOutcome::Dropped, None, None),
        // The kernel verdict enum is non-exhaustive; a future variant is refused, not treated as
        // an open message.
        other => (
            FscpV2ReceiveOutcome::Rejected,
            None,
            Some(format!("unknown receive verdict {other:?}")),
        ),
    };
    FscpV2ReceivedDto {
        request_id,
        outcome,
        plaintext_json,
        rejection,
    }
}
