//! FFI ABI constants and the `#[repr(C)]` event envelope.
//!
//! Canonical prose: `documents/security/ffi_abi.md` §1–§2. The numbers below are the ABI: an
//! existing value is never reused or renumbered, and a breaking change bumps
//! [`FFI_ABI_VERSION`]. The C mirror is `include/flora_client_ffi.h`; a test asserts both
//! declare the same layout and constants.

/// ABI version returned by `ffi_abi_version`.
pub const FFI_ABI_VERSION: u32 = 1;

/// Version of the `#[repr(C)]` envelope header.
pub const FFI_ENVELOPE_VERSION: u32 = 1;

/// Size of [`FfiEnvelope`] in bytes (C header `FLORA_FFI_ENVELOPE_SIZE`).
pub const FFI_ENVELOPE_SIZE: usize = 24;

/// Maximum JSON payload of one command or event (`ffi_abi.md` §1).
///
/// Raised from 64 KiB when the FCS-2 commands landed: one `fscp2:` wire plus its recipient set
/// no longer fits 64 KiB. The limit is additive — a host that kept the 64 KiB buffer keeps
/// working — so it does not bump [`FFI_ABI_VERSION`].
pub const FFI_MAX_PAYLOAD: usize = 256 * 1024;

/// Maximum number of live subscriptions.
pub const FFI_MAX_SUBSCRIPTIONS: usize = 8;

/// Maximum number of `command.completed` events waiting in the queue.
pub const FFI_CRITICAL_QUEUE_LIMIT: usize = 64;

/// How many completed `request_id`s stay replayable for idempotent duplicates.
pub const FFI_COMPLETED_LIMIT: usize = 4096;

/// How many asynchronous commands may be in flight at once; the next one is
/// [`FFI_BACKPRESSURE`].
pub const FFI_ASYNC_INFLIGHT_LIMIT: usize = 8;

/// How long one host transport call may stay unanswered before the core gives up with a
/// `transient_error`. The host owns the HTTP timeout and should answer sooner.
pub const FFI_TRANSPORT_TIMEOUT_MS: u64 = 30_000;

/// Success.
pub const FFI_OK: i32 = 0;
/// Null pointer, invalid UTF-8 or malformed JSON.
pub const FFI_INVALID_ARGUMENT: i32 = -1;
/// The output buffer cannot hold every queued event; `out_written` carries the required size.
pub const FFI_BUFFER_TOO_SMALL: i32 = -2;
/// Unknown command kind or an event mask with undefined bits.
pub const FFI_UNSUPPORTED_KIND: i32 = -3;
/// The command needs a successful `bridge.handshake` first.
pub const FFI_NOT_HANDSHAKED: i32 = -4;
/// No such subscription or request id.
pub const FFI_UNKNOWN_REQUEST: i32 = -5;
/// Payload above [`FFI_MAX_PAYLOAD`].
pub const FFI_PAYLOAD_TOO_LARGE: i32 = -6;
/// A Rust panic crossed a handler and was caught at the boundary.
pub const FFI_PANIC: i32 = -7;
/// No free subscription slot.
pub const FFI_SUBSCRIPTION_LIMIT: i32 = -8;
/// The critical queue is full; the command was not executed and may be retried.
pub const FFI_BACKPRESSURE: i32 = -9;
/// The UI was built against another ABI version; the handshake is refused, never downgraded.
pub const FFI_UNSUPPORTED_ABI_VERSION: i32 = -10;
/// An FSCP operation failed before producing a typed outcome (store fault, failed read, refused
/// entropy); the diagnostic is for logs, the typed status arrives as a result event.
pub const FFI_FSCP_ERROR: i32 = -11;
/// The verified sender bundle of a `fscp.v2.receiveDm` wire is a D54 identity rebind: the account
/// identity differs from the one anchored for the same sender epoch. Reserved for that command
/// only: the wire is never decrypted, nothing is written and no typed result event is emitted.
pub const FFI_FSCP_IDENTITY_REBIND: i32 = -12;
/// The host-call boundary failed before an outcome existed: host services or the required
/// callback are not installed, the host refused the call, or its answer was outside the JSON
/// contract (`ffi_abi.md` §2.5).
pub const FFI_HOST_ERROR: i32 = -13;

/// Numeric event kinds; bit `kind - 1` is the subscription mask bit.
pub mod event_kind {
    /// `bridge.ready`: the handshake was accepted; payload is the bridge `BridgeHandshake` DTO.
    pub const BRIDGE_READY: u32 = 1;
    /// `session.state`: token-free session state changed.
    pub const SESSION_STATE: u32 = 2;
    /// `state.snapshot`: full state at a generation; completes a snapshot command.
    pub const STATE_SNAPSHOT: u32 = 3;
    /// `command.completed`: one command finished; correlated by `request_id`.
    pub const COMMAND_COMPLETED: u32 = 4;
    /// `metrics.dropped`: droppable delivery counters (latest-wins).
    pub const METRICS_DROPPED: u32 = 5;
    /// `transport.request`: the core asks the host to perform one server call; payload is the
    /// bridge `BridgeTransportRequestDto`. Answered by a `transport.response` command.
    pub const TRANSPORT_REQUEST: u32 = 6;
    /// `fscp.bootstrap`: outcome of `fscp.resolve`/`fscp.syncOnLogin`; payload is the bridge
    /// `FscpBootstrapEventDto`, correlated by `requestId`.
    pub const FSCP_BOOTSTRAP: u32 = 7;
    /// `fscp.epoch`: verdict of `fscp.checkEpoch`; payload is the bridge `FscpEpochEventDto`.
    pub const FSCP_EPOCH: u32 = 8;
    /// `fscp.material`: token-free profile status of `fscp.materialStatus`; payload is the bridge
    /// `FscpMaterialEventDto`.
    pub const FSCP_MATERIAL: u32 = 9;
    /// `fscp.v2.material`: state of the FCS-2 device material of `fscp.v2.materialEnsure`; payload
    /// is the bridge `FscpV2MaterialStateDto`.
    pub const FSCP_V2_MATERIAL_STATE: u32 = 10;
    /// `fscp.v2.session`: stored directed session of `fscp.v2.establishOutbound` /
    /// `fscp.v2.establishInbound`; payload is the bridge `FscpV2SessionDto`.
    pub const FSCP_V2_SESSION: u32 = 11;
    /// `fscp.v2.sent`: built and persisted DM wire of `fscp.v2.sendDm`; payload is the bridge
    /// `FscpV2SentDto`.
    pub const FSCP_V2_SENT: u32 = 12;
    /// `fscp.v2.received`: verdict of `fscp.v2.receiveDm`; payload is the bridge
    /// `FscpV2ReceivedDto`.
    pub const FSCP_V2_RECEIVED: u32 = 13;
    /// `fscp.v2.bundles`: public §3.2 device bundles of `fscp.v2.deviceBundles`; payload is the
    /// bridge `FscpV2DeviceBundlesDto`.
    pub const FSCP_V2_BUNDLES: u32 = 14;
    /// `fscp.v2.safetyNumber`: §9 safety number of `fscp.v2.safetyNumber`; payload is the bridge
    /// `FscpV2SafetyNumberDto`.
    pub const FSCP_V2_SAFETY_NUMBER: u32 = 15;
    /// `fscp.v2.sendRetry`: retry decision of `fscp.v2.sendRetry`; payload is the bridge
    /// `FscpV2SendRetryDto`.
    pub const FSCP_V2_SEND_RETRY: u32 = 16;
    /// `fscp.v2.deviceApproval`: both hybrid halves of one §3.4 device approval; payload is the
    /// bridge `FscpV2DeviceApprovalDto`.
    pub const FSCP_V2_DEVICE_APPROVAL: u32 = 17;
    /// `fscp.v2.receivedPreview`: the same verdict as `fscp.v2.receiveDm`, computed against a
    /// discarded store copy; payload is the bridge `FscpV2ReceivedDto`.
    pub const FSCP_V2_RECEIVED_PREVIEW: u32 = 18;
    /// `fscp.v2.d2dApplied`: redacted outcome of `fscp.v2.applyD2dEnvelope`; payload is the bridge
    /// `FscpV2D2dAppliedDto`.
    pub const FSCP_V2_D2D_APPLIED: u32 = 19;
    /// `fscp.v2.bootstrapOutcome`: outcome of `fscp.v2.bootstrapEpoch`; payload is the bridge
    /// `FscpV2BootstrapOutcomeDto`.
    pub const FSCP_V2_BOOTSTRAP_OUTCOME: u32 = 20;
    /// `fscp.v2.d2dTargetPrepared`: verified target fingerprint of `fscp.v2.prepareD2dTarget`;
    /// payload is the bridge `FscpV2D2dTargetPreparedDto`.
    pub const FSCP_V2_D2D_TARGET_PREPARED: u32 = 21;
    /// `fscp.v2.d2dEnvelopeBuilt`: public recovery envelope of `fscp.v2.sendD2dRecovery`; payload
    /// is the bridge `FscpV2D2dEnvelopeBuiltDto`.
    pub const FSCP_V2_D2D_ENVELOPE_BUILT: u32 = 22;
    /// `fscp.v2.backupOutcome`: redacted outcome of `fscp.v2.restoreKeyBackup` /
    /// `fscp.v2.rotateKeyBackupPassphrase`; payload is the bridge `FscpV2BackupOutcomeDto`.
    pub const FSCP_V2_BACKUP_OUTCOME: u32 = 23;
    /// `fscp.v2.deviceProof`: the signing device, timestamp, nonce and both signature halves of
    /// `fscp.v2.signDeviceProof`; payload is the bridge `FscpV2DeviceProofDto`.
    pub const FSCP_V2_DEVICE_PROOF: u32 = 24;
    /// `session.auth`: token-free result of a `session.*` command; payload is the bridge
    /// `SessionAuthResultDto`, emitted immediately before `command.completed`.
    pub const SESSION_AUTH: u32 = 25;
    /// `api.response`: allowlisted HTTP answer of `api.request`/`api.upload`/`api.download`;
    /// payload is the bridge `BridgeApiResponseDto`.
    pub const API_RESPONSE: u32 = 26;
    /// Number of defined event kinds.
    pub const COUNT: u32 = 26;
}

/// Numeric command kinds.
pub mod command_kind {
    /// `bridge.handshake`: payload is the bridge `BridgeHandshake` DTO.
    pub const BRIDGE_HANDSHAKE: u32 = 1;
    /// `state.snapshot`: payload is the bridge `StateSnapshotRequest` DTO.
    pub const STATE_SNAPSHOT: u32 = 2;
    /// `session.sign_out`: the payload is optional; an empty body signs out without erasing local
    /// material, a bridge `SessionSignOutRequest` wipes the named profile (or every profile) before
    /// the completion. Either way the command cancels in-flight async commands.
    pub const SESSION_SIGN_OUT: u32 = 3;
    /// `bridge.ping`: no payload; a latency probe answered by `command.completed`.
    pub const BRIDGE_PING: u32 = 4;
    /// `fscp.resolve`: payload is the bridge `FscpResolveRequest`; asynchronous.
    pub const FSCP_RESOLVE: u32 = 5;
    /// `fscp.syncOnLogin`: payload is the bridge `FscpSyncOnLoginRequest`; asynchronous.
    pub const FSCP_SYNC_ON_LOGIN: u32 = 6;
    /// `fscp.checkEpoch`: payload is the bridge `FscpCheckEpochRequest`; asynchronous.
    pub const FSCP_CHECK_EPOCH: u32 = 7;
    /// `transport.response`: payload is the bridge `BridgeTransportResponseDto`; answers one
    /// `transport.request` and never executes server work itself.
    pub const TRANSPORT_RESPONSE: u32 = 8;
    /// `fscp.materialStatus`: payload is the bridge `FscpMaterialRequest`; asynchronous, answers
    /// with the `fscp.material` event.
    pub const FSCP_MATERIAL_STATUS: u32 = 9;
    /// `fscp.clearMaterial`: payload is the bridge `FscpMaterialRequest`; asynchronous, erases the
    /// stored profile of one owner.
    pub const FSCP_CLEAR_MATERIAL: u32 = 10;
    /// `fscp.wipeMaterial`: no payload; asynchronous, erases every stored profile.
    pub const FSCP_WIPE_MATERIAL: u32 = 11;
    /// `fscp.v2.materialEnsure`: payload is the bridge `FscpV2MaterialEnsureRequest`;
    /// asynchronous, answers with the `fscp.v2.material` event (`feature = "fcs2"`).
    pub const FSCP_V2_MATERIAL_ENSURE: u32 = 12;
    /// `fscp.v2.establishOutbound`: payload is the bridge `FscpV2EstablishOutboundRequest`;
    /// asynchronous, answers with the `fscp.v2.session` event (`feature = "fcs2"`).
    pub const FSCP_V2_ESTABLISH_OUTBOUND: u32 = 13;
    /// `fscp.v2.establishInbound`: payload is the bridge `FscpV2EstablishInboundRequest`;
    /// asynchronous, answers with the `fscp.v2.session` event (`feature = "fcs2"`).
    pub const FSCP_V2_ESTABLISH_INBOUND: u32 = 14;
    /// `fscp.v2.sendDm`: payload is the bridge `FscpV2SendDmRequest`; asynchronous, answers with
    /// the `fscp.v2.sent` event (`feature = "fcs2"`).
    pub const FSCP_V2_SEND_DM: u32 = 15;
    /// `fscp.v2.receiveDm`: payload is the bridge `FscpV2ReceiveDmRequest`; asynchronous, answers
    /// with the `fscp.v2.received` event (`feature = "fcs2"`).
    pub const FSCP_V2_RECEIVE_DM: u32 = 16;
    /// `fscp.v2.deviceBundles`: payload is the bridge `FscpV2DeviceBundlesRequest`; asynchronous,
    /// answers with the `fscp.v2.bundles` event (`feature = "fcs2"`).
    pub const FSCP_V2_DEVICE_BUNDLES: u32 = 17;
    /// `fscp.v2.safetyNumber`: payload is the bridge `FscpV2SafetyNumberRequest`; asynchronous,
    /// answers with the `fscp.v2.safetyNumber` event (`feature = "fcs2"`).
    pub const FSCP_V2_SAFETY_NUMBER: u32 = 18;
    /// `fscp.v2.sendRetry`: payload is the bridge `FscpV2SendRetryRequest`; asynchronous, answers
    /// with the `fscp.v2.sendRetry` event (`feature = "fcs2"`).
    pub const FSCP_V2_SEND_RETRY: u32 = 19;
    /// `fscp.v2.signDeviceApproval`: payload is the bridge `FscpV2SignDeviceApprovalRequest`;
    /// asynchronous, answers with the `fscp.v2.deviceApproval` event (`feature = "fcs2"`).
    pub const FSCP_V2_SIGN_DEVICE_APPROVAL: u32 = 20;
    /// `fscp.v2.receivePreview`: payload is the bridge `FscpV2ReceiveDmRequest`; asynchronous,
    /// answers with the `fscp.v2.receivedPreview` event and persists nothing
    /// (`feature = "fcs2"`).
    pub const FSCP_V2_RECEIVE_DM_PREVIEW: u32 = 21;
    /// `fscp.v2.applyD2dEnvelope`: payload is the bridge `FscpV2ApplyD2dEnvelopeRequest`;
    /// asynchronous, answers with the `fscp.v2.d2dApplied` event (`feature = "fcs2"`).
    pub const FSCP_V2_APPLY_D2D_ENVELOPE: u32 = 22;
    /// `fscp.v2.bootstrapEpoch`: payload is the bridge `FscpV2BootstrapEpochRequest`;
    /// asynchronous, answers with the `fscp.v2.bootstrapOutcome` event (`feature = "fcs2"`).
    pub const FSCP_V2_BOOTSTRAP_EPOCH: u32 = 23;
    /// `fscp.v2.prepareD2dTarget`: payload is the bridge `FscpV2PrepareD2dTargetRequest`;
    /// asynchronous, answers with the `fscp.v2.d2dTargetPrepared` event (`feature = "fcs2"`).
    pub const FSCP_V2_PREPARE_D2D_TARGET: u32 = 24;
    /// `fscp.v2.sendD2dRecovery`: payload is the bridge `FscpV2SendD2dRecoveryRequest`;
    /// asynchronous, answers with the `fscp.v2.d2dEnvelopeBuilt` event (`feature = "fcs2"`).
    pub const FSCP_V2_SEND_D2D_RECOVERY: u32 = 25;
    /// `fscp.v2.bootstrapEpochWithPassword`: payload is the bridge
    /// `FscpV2BootstrapEpochWithPasswordRequest`; asynchronous, answers with the
    /// `fscp.v2.bootstrapOutcome` event (`feature = "fcs2"`).
    pub const FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD: u32 = 26;
    /// `fscp.v2.restoreKeyBackup`: payload is the bridge `FscpV2RestoreKeyBackupRequest`;
    /// asynchronous, answers with the `fscp.v2.backupOutcome` event (`feature = "fcs2"`).
    pub const FSCP_V2_RESTORE_KEY_BACKUP: u32 = 27;
    /// `fscp.v2.rotateKeyBackupPassphrase`: payload is the bridge
    /// `FscpV2RotateKeyBackupPassphraseRequest`; asynchronous, answers with the
    /// `fscp.v2.backupOutcome` event (`feature = "fcs2"`).
    pub const FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE: u32 = 28;
    /// `fscp.v2.signDeviceProof`: payload is the bridge `FscpV2SignDeviceProofRequest`;
    /// asynchronous, answers with the `fscp.v2.deviceProof` event (`feature = "fcs2"`).
    pub const FSCP_V2_SIGN_DEVICE_PROOF: u32 = 29;
    /// `session.sign_in`: payload is the bridge `SessionSignInRequest`; asynchronous, answers
    /// with `session.auth` (`authenticated`/`twoFactorRequired`/`rejected`).
    pub const SESSION_SIGN_IN: u32 = 30;
    /// `session.two_factor_password`: payload is the bridge `SessionTwoFactorPasswordRequest`.
    pub const SESSION_TWO_FACTOR_PASSWORD: u32 = 31;
    /// `session.two_factor_code`: payload is the bridge `SessionTwoFactorCodeRequest`.
    pub const SESSION_TWO_FACTOR_CODE: u32 = 32;
    /// `session.register`: payload is the bridge `SessionRegisterRequest`.
    pub const SESSION_REGISTER: u32 = 33;
    /// `session.register_verify`: payload is the bridge `SessionRegisterVerifyRequest`.
    pub const SESSION_REGISTER_VERIFY: u32 = 34;
    /// `session.register_cancel`: payload is the bridge `SessionRegisterCancelRequest`.
    pub const SESSION_REGISTER_CANCEL: u32 = 35;
    /// `session.password_reset_start`: payload is the bridge
    /// `SessionPasswordResetStartRequest`.
    pub const SESSION_PASSWORD_RESET_START: u32 = 36;
    /// `session.password_reset_verify`: payload is the bridge
    /// `SessionPasswordResetVerifyRequest`.
    pub const SESSION_PASSWORD_RESET_VERIFY: u32 = 37;
    /// `session.password_reset_complete`: payload is the bridge
    /// `SessionPasswordResetCompleteRequest`.
    pub const SESSION_PASSWORD_RESET_COMPLETE: u32 = 38;
    /// `session.complete_profile`: payload is the bridge `SessionCompleteProfileRequest`.
    pub const SESSION_COMPLETE_PROFILE: u32 = 39;
    /// `session.refresh`: no payload; single-flight refresh of the stored pair.
    pub const SESSION_REFRESH: u32 = 40;
    /// `api.request`: payload is the bridge `BridgeApiRequestDto`; answers with `api.response`.
    pub const API_REQUEST: u32 = 41;
    /// `api.upload`: payload is the bridge `BridgeApiUploadRequestDto`; answers with
    /// `api.response` (body null).
    pub const API_UPLOAD: u32 = 42;
    /// `api.download`: payload is the bridge `BridgeApiDownloadRequestDto`; answers with
    /// `api.response` (body null).
    pub const API_DOWNLOAD: u32 = 43;
}

/// One event frame header: a fixed `#[repr(C)]` prefix followed by `payload_len` UTF-8 JSON
/// bytes. Field order, offsets and size are the ABI (`ffi_abi.md` §1).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FfiEnvelope {
    /// [`FFI_ENVELOPE_VERSION`].
    pub version: u32,
    /// Event kind; one of [`event_kind`].
    pub kind: u32,
    /// Critical-state generation the frame was produced at.
    pub generation: u64,
    /// Payload schema version of this kind.
    pub payload_version: u32,
    /// UTF-8 JSON payload length in bytes; a frame is `size_of::<FfiEnvelope>() + payload_len`.
    pub payload_len: u32,
}

/// Subscriptions take a bit per event kind.
#[must_use]
pub const fn event_mask(kind: u32) -> u32 {
    if kind >= 1 && kind <= event_kind::COUNT {
        1 << (kind - 1)
    } else {
        0
    }
}

/// Mask of every defined event kind.
#[must_use]
pub const fn all_events_mask() -> u32 {
    (1 << event_kind::COUNT) - 1
}

impl FfiEnvelope {
    /// Serialize the header into its wire bytes (native endianness, like the C struct).
    #[must_use]
    pub fn to_bytes(self) -> [u8; FFI_ENVELOPE_SIZE] {
        let mut bytes = [0_u8; FFI_ENVELOPE_SIZE];
        bytes[0..4].copy_from_slice(&self.version.to_ne_bytes());
        bytes[4..8].copy_from_slice(&self.kind.to_ne_bytes());
        bytes[8..16].copy_from_slice(&self.generation.to_ne_bytes());
        bytes[16..20].copy_from_slice(&self.payload_version.to_ne_bytes());
        bytes[20..24].copy_from_slice(&self.payload_len.to_ne_bytes());
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{align_of, size_of};

    #[test]
    fn the_envelope_layout_matches_the_c_header() {
        assert_eq!(size_of::<FfiEnvelope>(), FFI_ENVELOPE_SIZE);
        assert_eq!(size_of::<FfiEnvelope>(), 24);
        assert_eq!(align_of::<FfiEnvelope>(), 8);
        let header = include_str!("../include/flora_client_ffi.h");
        assert!(header.contains("FLORA_FFI_ENVELOPE_SIZE 24"), "{header}");
        assert!(header.contains("uint32_t version;"), "{header}");
        assert!(header.contains("uint32_t kind;"), "{header}");
        assert!(header.contains("uint64_t generation;"), "{header}");
        assert!(header.contains("uint32_t payload_version;"), "{header}");
        assert!(header.contains("uint32_t payload_len;"), "{header}");
    }

    #[test]
    fn the_envelope_bytes_are_field_order_preserving() {
        let envelope = FfiEnvelope {
            version: FFI_ENVELOPE_VERSION,
            kind: event_kind::STATE_SNAPSHOT,
            generation: 7,
            payload_version: 1,
            payload_len: 3,
        };
        let bytes = envelope.to_bytes();
        assert_eq!(
            u32::from_ne_bytes(bytes[0..4].try_into().expect("4 bytes")),
            1
        );
        assert_eq!(
            u32::from_ne_bytes(bytes[4..8].try_into().expect("4 bytes")),
            3
        );
        assert_eq!(
            u64::from_ne_bytes(bytes[8..16].try_into().expect("8 bytes")),
            7
        );
        assert_eq!(
            u32::from_ne_bytes(bytes[16..20].try_into().expect("4 bytes")),
            1
        );
        assert_eq!(
            u32::from_ne_bytes(bytes[20..24].try_into().expect("4 bytes")),
            3
        );
    }

    #[test]
    fn every_defined_kind_has_its_own_mask_bit() {
        assert_eq!(event_mask(event_kind::BRIDGE_READY), 1);
        assert_eq!(event_mask(event_kind::METRICS_DROPPED), 1 << 4);
        assert_eq!(event_mask(event_kind::TRANSPORT_REQUEST), 1 << 5);
        assert_eq!(event_mask(event_kind::FSCP_EPOCH), 1 << 7);
        assert_eq!(event_mask(event_kind::FSCP_MATERIAL), 1 << 8);
        assert_eq!(event_mask(event_kind::FSCP_V2_MATERIAL_STATE), 1 << 9);
        assert_eq!(event_mask(event_kind::FSCP_V2_SESSION), 1 << 10);
        assert_eq!(event_mask(event_kind::FSCP_V2_SENT), 1 << 11);
        assert_eq!(event_mask(event_kind::FSCP_V2_RECEIVED), 1 << 12);
        assert_eq!(event_mask(event_kind::FSCP_V2_BUNDLES), 1 << 13);
        assert_eq!(event_mask(event_kind::FSCP_V2_SAFETY_NUMBER), 1 << 14);
        assert_eq!(event_mask(event_kind::FSCP_V2_SEND_RETRY), 1 << 15);
        assert_eq!(event_mask(event_kind::FSCP_V2_DEVICE_APPROVAL), 1 << 16);
        assert_eq!(event_mask(event_kind::FSCP_V2_RECEIVED_PREVIEW), 1 << 17);
        assert_eq!(event_mask(event_kind::FSCP_V2_D2D_APPLIED), 1 << 18);
        assert_eq!(event_mask(event_kind::FSCP_V2_BOOTSTRAP_OUTCOME), 1 << 19);
        assert_eq!(event_mask(event_kind::FSCP_V2_D2D_TARGET_PREPARED), 1 << 20);
        assert_eq!(event_mask(event_kind::FSCP_V2_D2D_ENVELOPE_BUILT), 1 << 21);
        assert_eq!(event_mask(event_kind::FSCP_V2_BACKUP_OUTCOME), 1 << 22);
        assert_eq!(event_mask(event_kind::FSCP_V2_DEVICE_PROOF), 1 << 23);
        assert_eq!(event_mask(19), 1 << 18);
        assert_eq!(event_mask(20), 1 << 19);
        assert_eq!(event_mask(21), 1 << 20);
        assert_eq!(event_mask(22), 1 << 21);
        assert_eq!(event_mask(23), 1 << 22);
        assert_eq!(event_mask(24), 1 << 23);
        assert_eq!(event_mask(event_kind::SESSION_AUTH), 1 << 24);
        assert_eq!(event_mask(event_kind::API_RESPONSE), 1 << 25);
        assert_eq!(all_events_mask(), 0x3ffffff);
        assert_eq!(event_mask(0), 0);
        assert_eq!(event_mask(27), 0);
        assert_eq!(event_mask(event_kind::COUNT + 1), 0);
    }

    #[test]
    fn the_payload_limit_covers_one_fscp2_wire() {
        assert_eq!(FFI_MAX_PAYLOAD, 256 * 1024);
        assert_eq!(
            event_kind::COUNT,
            26,
            "the session/auth and API proxy result events were appended after the FCS-2 surface"
        );
        assert_eq!(command_kind::FSCP_V2_RECEIVE_DM, 16);
        assert_eq!(command_kind::FSCP_V2_DEVICE_BUNDLES, 17);
        assert_eq!(command_kind::FSCP_V2_SAFETY_NUMBER, 18);
        assert_eq!(command_kind::FSCP_V2_SEND_RETRY, 19);
        assert_eq!(command_kind::FSCP_V2_SIGN_DEVICE_APPROVAL, 20);
        assert_eq!(command_kind::FSCP_V2_RECEIVE_DM_PREVIEW, 21);
        assert_eq!(command_kind::FSCP_V2_APPLY_D2D_ENVELOPE, 22);
        assert_eq!(command_kind::FSCP_V2_BOOTSTRAP_EPOCH, 23);
        assert_eq!(command_kind::FSCP_V2_PREPARE_D2D_TARGET, 24);
        assert_eq!(command_kind::FSCP_V2_SEND_D2D_RECOVERY, 25);
        assert_eq!(command_kind::FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD, 26);
        assert_eq!(command_kind::FSCP_V2_RESTORE_KEY_BACKUP, 27);
        assert_eq!(command_kind::FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE, 28);
        assert_eq!(command_kind::FSCP_V2_SIGN_DEVICE_PROOF, 29);
        assert_eq!(command_kind::SESSION_SIGN_IN, 30);
        assert_eq!(command_kind::SESSION_TWO_FACTOR_PASSWORD, 31);
        assert_eq!(command_kind::SESSION_TWO_FACTOR_CODE, 32);
        assert_eq!(command_kind::SESSION_REGISTER, 33);
        assert_eq!(command_kind::SESSION_REGISTER_VERIFY, 34);
        assert_eq!(command_kind::SESSION_REGISTER_CANCEL, 35);
        assert_eq!(command_kind::SESSION_PASSWORD_RESET_START, 36);
        assert_eq!(command_kind::SESSION_PASSWORD_RESET_VERIFY, 37);
        assert_eq!(command_kind::SESSION_PASSWORD_RESET_COMPLETE, 38);
        assert_eq!(command_kind::SESSION_COMPLETE_PROFILE, 39);
        assert_eq!(command_kind::SESSION_REFRESH, 40);
        assert_eq!(command_kind::API_REQUEST, 41);
        assert_eq!(command_kind::API_UPLOAD, 42);
        assert_eq!(command_kind::API_DOWNLOAD, 43);
        let header = include_str!("../include/flora_client_ffi.h");
        assert!(
            header.contains("FLORA_FFI_MAX_PAYLOAD (256u * 1024u)"),
            "{header}"
        );
    }

    #[test]
    fn the_header_publishes_the_async_surface() {
        let header = include_str!("../include/flora_client_ffi.h");
        assert!(
            header.contains("FLORA_FFI_ASYNC_INFLIGHT_LIMIT 8"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_TRANSPORT_TIMEOUT_MS 30000"),
            "{header}"
        );
        assert!(header.contains("FLORA_FFI_FSCP_ERROR = -11"), "{header}");
        assert!(
            header.contains("FLORA_FFI_FSCP_IDENTITY_REBIND = -12"),
            "{header}"
        );
        assert_eq!(FFI_FSCP_IDENTITY_REBIND, -12);
        assert!(
            header.contains("FLORA_FFI_EVENT_TRANSPORT_REQUEST = 6"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_FSCP_EPOCH = 8"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_RESOLVE = 5"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_TRANSPORT_RESPONSE = 8"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_FSCP_MATERIAL = 9"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_MATERIAL_STATUS = 9"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_CLEAR_MATERIAL = 10"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_WIPE_MATERIAL = 11"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_FSCP_V2_MATERIAL_STATE = 10"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_FSCP_V2_RECEIVED = 13"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_FSCP_V2_BUNDLES = 14"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_FSCP_V2_SAFETY_NUMBER = 15"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_FSCP_V2_SEND_RETRY = 16"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_V2_MATERIAL_ENSURE = 12"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_V2_RECEIVE_DM = 16"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_V2_DEVICE_BUNDLES = 17"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_V2_SAFETY_NUMBER = 18"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_V2_SEND_RETRY = 19"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_FSCP_V2_DEVICE_APPROVAL = 17"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_FSCP_V2_RECEIVED_PREVIEW = 18"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_V2_SIGN_DEVICE_APPROVAL = 20"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_V2_RECEIVE_DM_PREVIEW = 21"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_FSCP_V2_D2D_APPLIED = 19"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_V2_APPLY_D2D_ENVELOPE = 22"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_FSCP_V2_BOOTSTRAP_OUTCOME = 20"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_V2_BOOTSTRAP_EPOCH = 23"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_FSCP_V2_D2D_TARGET_PREPARED = 21"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_FSCP_V2_D2D_ENVELOPE_BUILT = 22"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_V2_PREPARE_D2D_TARGET = 24"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_V2_SEND_D2D_RECOVERY = 25"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_FSCP_V2_BACKUP_OUTCOME = 23"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD = 26"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_V2_RESTORE_KEY_BACKUP = 27"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE = 28"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_FSCP_V2_DEVICE_PROOF = 24"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_FSCP_V2_SIGN_DEVICE_PROOF = 29"),
            "{header}"
        );
        assert!(header.contains("flora_ffi_state_host"), "{header}");
        assert!(header.contains("flora_ffi_set_state_host"), "{header}");
        assert!(header.contains("flora_ffi_set_state_dir"), "{header}");
        assert!(header.contains("FLORA_FFI_HOST_ERROR = -13"), "{header}");
        assert!(
            header.contains("FLORA_FFI_EVENT_SESSION_AUTH = 25"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_EVENT_API_RESPONSE = 26"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_SESSION_SIGN_IN = 30"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_SESSION_TWO_FACTOR_PASSWORD = 31"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_SESSION_TWO_FACTOR_CODE = 32"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_SESSION_REGISTER = 33"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_SESSION_REGISTER_VERIFY = 34"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_SESSION_REGISTER_CANCEL = 35"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_SESSION_PASSWORD_RESET_START = 36"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_SESSION_PASSWORD_RESET_VERIFY = 37"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_SESSION_PASSWORD_RESET_COMPLETE = 38"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_SESSION_COMPLETE_PROFILE = 39"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_SESSION_REFRESH = 40"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_API_REQUEST = 41"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_API_UPLOAD = 42"),
            "{header}"
        );
        assert!(
            header.contains("FLORA_FFI_COMMAND_API_DOWNLOAD = 43"),
            "{header}"
        );
        assert!(header.contains("flora_ffi_host_services"), "{header}");
        assert!(header.contains("flora_ffi_set_host_services"), "{header}");
    }
}

/// Command kinds that exist only in test builds; never part of the published ABI.
#[cfg(test)]
pub mod test_command_kind {
    /// Panics inside the handler to prove the boundary catches unwinding.
    pub const PANIC: u32 = 0xFFFF_FF01;
    /// Emits a droppable metrics event to exercise the drop policy.
    pub const DROPPABLE: u32 = 0xFFFF_FF02;
}
