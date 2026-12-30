/**
 * Typed surface of the `flora-client-ffi` C ABI.
 *
 * Contract: `documents/security/ffi_abi.md` (envelope, command/event kinds, delivery policy) and
 * flora-client-bridge-contracts` (payload DTOs, `BRIDGE_ABI_VERSION = 1`,
 * `BRIDGE_SCHEMA_VERSION = 14`). Event kind 24 (`fscp.v2.deviceProof`) and command kind 29
 * (`fscp.v2.signDeviceProof`) are the additive v13 kinds carrying one signed per-request device
 * proof; schema v14 adds the optional `method`, `pathAndQuery` and `deviceProof` fields to
 * `BridgeTransportRequestDto` so core-orchestrated bootstrap and key-backup calls carry the
 * same signed proof. Earlier kinds 23 (`fscp.v2.backupOutcome`) and command kinds 26
 * (`fscp.v2.bootstrapEpochWithPassword`), 27 (`fscp.v2.restoreKeyBackup`) and 28
 * (`fscp.v2.rotateKeyBackupPassphrase`) are the v12 password-backed bootstrap, key-backup restore
 * and passphrase rotation; command 26 answers with the existing bootstrap outcome event 20. This file is plain
 * TypeScript without Expo imports so the wrapper can be exercised with a fake native module;
 * `index.ts` binds it to the real Expo module.
 *
 * Token-free by construction: the ABI never carries access tokens, keys, cookies or raw state to
 * the UI, and no type below declares one. `accountPassword` in `FscpResolveRequest` /
 * `FscpSyncOnLoginRequest` is the user's own input to the core, never a stored secret.
 */

/** Published ABI revision (`flora_ffi_abi_version`). */
export const FFI_ABI_VERSION = 1;

/** Fixed `#[repr(C)]` envelope prefix of every frame. */
export const FFI_ENVELOPE_SIZE = 24;

/** Maximum JSON payload of one command or event (`FFI_MAX_PAYLOAD`, bridge v6: 256 KiB). */
export const FFI_MAX_PAYLOAD = 256 * 1024;

/** Mask of every defined event kind (`event_kind::COUNT = 24`). */
export const ALL_EVENTS_MASK = 0xffffff;

/** Return codes of the ABI (`flora_ffi_status`). */
export const FFI_STATUS = {
  ok: 0,
  invalidArgument: -1,
  bufferTooSmall: -2,
  unsupportedKind: -3,
  notHandshaked: -4,
  unknownRequest: -5,
  payloadTooLarge: -6,
  panic: -7,
  subscriptionLimit: -8,
  backpressure: -9,
  unsupportedAbiVersion: -10,
  fscpError: -11,
  /** Mirror of `FFI_FSCP_IDENTITY_REBIND` in `flora-client-ffi`: D54 sender-identity rebind, only for `fscp.v2.receiveDm`. */
  identityRebind: -12,
} as const;

export type FfiStatus = (typeof FFI_STATUS)[keyof typeof FFI_STATUS];

/** Numeric event kinds (`flora_ffi_event_kind`). Bit `kind - 1` is the subscription mask bit. */
export const EVENT_KIND = {
  bridgeReady: 1,
  sessionState: 2,
  stateSnapshot: 3,
  commandCompleted: 4,
  metricsDropped: 5,
  transportRequest: 6,
  fscpBootstrap: 7,
  fscpEpoch: 8,
  fscpMaterial: 9,
  fscpV2MaterialState: 10,
  fscpV2Session: 11,
  fscpV2Sent: 12,
  fscpV2Received: 13,
  fscpV2Bundles: 14,
  fscpV2SafetyNumber: 15,
  fscpV2SendRetry: 16,
  fscpV2DeviceApproval: 17,
  fscpV2ReceivedPreview: 18,
  fscpV2D2dApplied: 19,
  fscpV2BootstrapOutcome: 20,
  fscpV2D2dTargetPrepared: 21,
  fscpV2D2dEnvelopeBuilt: 22,
  fscpV2BackupOutcome: 23,
  fscpV2DeviceProof: 24,
} as const;

export type FfiEventKind = (typeof EVENT_KIND)[keyof typeof EVENT_KIND];

/** Numeric command kinds (`flora_ffi_command_kind`). */
export const COMMAND_KIND = {
  bridgeHandshake: 1,
  stateSnapshot: 2,
  sessionSignOut: 3,
  bridgePing: 4,
  fscpResolve: 5,
  fscpSyncOnLogin: 6,
  fscpCheckEpoch: 7,
  transportResponse: 8,
  fscpMaterialStatus: 9,
  fscpClearMaterial: 10,
  fscpWipeMaterial: 11,
  fscpV2MaterialEnsure: 12,
  fscpV2EstablishOutbound: 13,
  fscpV2EstablishInbound: 14,
  fscpV2SendDm: 15,
  fscpV2ReceiveDm: 16,
  fscpV2DeviceBundles: 17,
  fscpV2SafetyNumber: 18,
  fscpV2SendRetry: 19,
  fscpV2SignDeviceApproval: 20,
  fscpV2ReceiveDmPreview: 21,
  fscpV2ApplyD2dEnvelope: 22,
  fscpV2BootstrapEpoch: 23,
  fscpV2PrepareD2dTarget: 24,
  fscpV2SendD2dRecovery: 25,
  fscpV2BootstrapEpochWithPassword: 26,
  fscpV2RestoreKeyBackup: 27,
  fscpV2RotateKeyBackupPassphrase: 28,
  fscpV2SignDeviceProof: 29,
} as const;

export type FfiCommandKind = (typeof COMMAND_KIND)[keyof typeof COMMAND_KIND];

/** Subscription bit of one event kind; `0` for an undefined kind. */
export function eventMask(kind: number): number {
  return kind >= 1 && kind <= EVENT_KIND.fscpV2DeviceProof ? 1 << (kind - 1) : 0;
}

const FFI_STATUS_VALUES: readonly number[] = Object.values(FFI_STATUS);

/** Narrow a raw native return code; an unknown code is a bug, not a silent `undefined`. */
export function asFfiStatus(code: number): FfiStatus {
  if (!FFI_STATUS_VALUES.includes(code)) {
    throw new Error(`flora-client-ffi: unknown FFI status ${code}`);
  }
  return code as FfiStatus;
}

export type BridgeSessionStatus = "anonymous" | "twoFactorPending" | "authenticated";

export type BridgeCommandStatus = "ok" | "rejected" | "cancelled";

export type BridgeStateKind = "session.state";

export type BridgeTransportOperation =
  | "e2eState"
  | "keyBackup.get"
  | "keyBackup.put"
  | "agreementKey.put"
  | "userAgreementKey"
  | "epochCheck"
  | "postEpochs";

export type BridgeTransportOutcome = "ok" | "network" | "timeout" | "protocol";

export type BridgeFscpBootstrapStatus =
  | "ready"
  | "not_initialized"
  | "needs_restore"
  | "wrong_password"
  | "backup_not_found"
  | "key_mismatch"
  | "orphan_local_profile"
  | "registration_pending"
  | "transient_error";

export type BridgeFscpBackupSkipReason =
  | "not_ready"
  | "locked_or_frozen"
  | "unchanged"
  | "no_password"
  | "conflict"
  | "upload_error"
  | "not_authenticated"
  | "pubkey_mismatch"
  | "self_check_failed"
  | "malformed"
  | "kdf_failed"
  | "transient_error";

export type BridgeFscpEpochStatus = "accepted" | "reUnlockRequired";

export type BridgeFscpFailureClass = "transient" | "wrong_password" | "not_found" | "permanent";

export type BridgeFscpPendingOperation = "publish" | "sync_device_uuid";

/** `BridgeHandshake` — keeps the published snake_case envelope (`bridge_abi_version`). */
export type BridgeHandshake = {
  bridge_abi_version: number;
  ui_build_id: string;
};

/**
 * `BridgeTransportRequestDto` — an operation name, never a URL or a credential.
 *
 * `method`, `pathAndQuery` and `deviceProof` are non-null when the core orchestrates a
 * device-proof route (bootstrap and key-backup): the host sends exactly that method and
 * `pathAndQuery` and attaches `deviceProof` as the `X-Flora-Device-Proof` header.
 */
export type BridgeTransportRequestDto = {
  transportId: number;
  operation: BridgeTransportOperation;
  subject: string | null;
  body: string | null;
  method: string | null;
  pathAndQuery: string | null;
  deviceProof: string | null;
};

/** `BridgeTransportResponseDto` — `ok` needs `status`, the failure outcomes carry neither field. */
export type BridgeTransportResponseDto = {
  transportId: number;
  outcome: BridgeTransportOutcome;
  status: number | null;
  body: string | null;
};

/** `CommandResultDto` — completion of one command, correlated by `requestId`. */
export type CommandResultDto = {
  requestId: number;
  status: BridgeCommandStatus;
  errorCode: number | null;
  error: string | null;
};

/** `DropCountersDto` — lossless critical coalescing and droppable drops. */
export type DropCountersDto = {
  criticalCoalesced: number;
  droppableDropped: number;
};

/** `SessionStateDto` — token-free session state (expiry time only, never the token). */
export type SessionStateDto = {
  status: BridgeSessionStatus;
  expiresAtMs: number | null;
  requiresProfileCompletion: boolean | null;
  twoFactorEnabled: boolean | null;
  challengeError: string | null;
};

/** `StateSnapshotRequest` — the state kinds the UI asks for after a gap. */
export type StateSnapshotRequest = {
  kinds: BridgeStateKind[];
};

/** `StateSnapshotDto` — full state at `generation`; a newer generation replaces local state. */
export type StateSnapshotDto = {
  requestId: number | null;
  generation: number;
  sessionState: SessionStateDto | null;
  dropCounters: DropCountersDto;
};

/** `SessionSignOutRequest` — an optional explicit local-material wipe. */
export type SessionSignOutRequest = {
  wipeLocalMaterial: boolean;
  ownerUserUuid: string | null;
};

/** `FscpResolveRequest` — token-free; `accountPassword` is the user's input only. */
export type FscpResolveRequest = {
  ownerUserUuid: string;
  accountPassword: string | null;
  forceRestoreFromBackupOnLogin: boolean;
  preferBackupOverLocal: boolean;
};

/** `FscpSyncOnLoginRequest` — resolve plus key-backup heal/create. */
export type FscpSyncOnLoginRequest = {
  ownerUserUuid: string;
  accountPassword: string | null;
  authoritativeOverwrite: boolean;
  autoPublishOnMismatch: boolean;
  forceRestoreFromBackupOnLogin: boolean;
  preferBackupOverLocal: boolean;
  skipKeyBackupUpload: boolean;
};

/** `FscpCheckEpochRequest` — the last server epoch and sequence this client applied. */
export type FscpCheckEpochRequest = {
  lastEpoch: number;
  lastSequence: number;
};

/** `FscpBootstrapResultDto` — existence and published halves only, never private material. */
export type FscpBootstrapResultDto = {
  status: BridgeFscpBootstrapStatus;
  hasLocalMaterial: boolean;
  failure: BridgeFscpFailureClass | null;
  localPubKey: string | null;
  serverPubKey: string | null;
  pendingOperation: BridgeFscpPendingOperation | null;
};

/** `FscpBootstrapEventDto` — outcome of `fscp.resolve` / `fscp.syncOnLogin`. */
export type FscpBootstrapEventDto = {
  requestId: number;
  bootstrap: FscpBootstrapResultDto;
  attempts: number | null;
  backupUploaded: boolean | null;
  backupSkippedReason: BridgeFscpBackupSkipReason | null;
};

/** `FscpEpochEventDto` — verdict of `fscp.checkEpoch`. */
export type FscpEpochEventDto = {
  requestId: number;
  status: BridgeFscpEpochStatus;
  epoch: number;
  sequence: number;
};

/** `FscpMaterialRequest` — the owner whose local profile is queried or erased. */
export type FscpMaterialRequest = {
  ownerUserUuid: string;
};

/** `FscpMaterialEventDto` — token-free profile status, never a key. */
export type FscpMaterialEventDto = {
  requestId: number;
  ownerNorm: string;
  hasLocalMaterial: boolean;
  deviceUuidFromServer: string | null;
  hasDevicePair: boolean;
};

/** `FscpV2DeviceRefDto` — one device as the recipient policy sees it, keyed in its own epoch. */
export type FscpV2DeviceRefDto = {
  deviceKeyId: string;
  deviceUuid: string;
  userUuid: string;
};

/** `FscpV2HandshakeDto` — public PQXDH transcript block; the two base64url keys are not secret. */
export type FscpV2HandshakeDto = {
  ephemeralPublicKeyBase64Url: string;
  mlKemCiphertextBase64Url: string;
  recipientDeviceKeyId: string;
  recipientOneTimePreKeyId: string | null;
  recipientSignedPreKeyId: string;
};

/** `FscpV2MaterialEnsureRequest` — device identity and pre-key ids; no private key crosses. */
export type FscpV2MaterialEnsureRequest = {
  deviceUuid: string;
  keyEpochId: string;
  oneTimePreKeyIds: string[];
  ownerUserUuid: string;
  signedPreKeyId: string;
};

/** `FscpV2MaterialStateDto` — existence of the v2 material, never a key. */
export type FscpV2MaterialStateDto = {
  deviceKeyId: string;
  deviceUuid: string;
  hasMaterial: boolean;
  keyEpochId: string;
  ownerUserUuid: string;
  requestId: number;
};

/** `FscpV2EstablishOutboundRequest` — initiator side against a recipient active bundle. */
export type FscpV2EstablishOutboundRequest = {
  ownerUserUuid: string;
  recipientDeviceBundleJson: string;
  recipientOneTimePreKeyId: string | null;
};

/** `FscpV2EstablishInboundRequest` — responder side of one PQXDH handshake. */
export type FscpV2EstablishInboundRequest = {
  handshake: FscpV2HandshakeDto;
  initiatorRatchetDhPublicKeyBase64Url: string;
  ownerUserUuid: string;
  receivedSessionId: string;
  senderDeviceUuid: string;
  senderIdentityDhPublicKeyBase64Url: string;
  senderKeyEpochId: string;
  senderUserUuid: string;
};

/** `FscpV2SessionDto` — stored directed session; `handshake` is non-null for an outbound one. */
export type FscpV2SessionDto = {
  handshake: FscpV2HandshakeDto | null;
  requestId: number;
  sessionId: string;
};

/** `FscpV2SendRecipientDto` — one directed session to advance with its first-message handshake. */
export type FscpV2SendRecipientDto = {
  deviceUuid: string;
  handshake: FscpV2HandshakeDto | null;
  recipientDeviceKeyId: string;
  sessionId: string;
  userUuid: string;
};

/** `FscpV2SendDmRequest` — everything the host hands over to build and sign one directed DM. */
export type FscpV2SendDmRequest = {
  conversationUuid: string;
  createdAt: string;
  frankTagBase64Url: string | null;
  keyEpochId: string;
  messageKeyId: string;
  messageUuid: string;
  ownerUserUuid: string;
  plaintext: Record<string, unknown>;
  receiverDevices: FscpV2DeviceRefDto[];
  recipients: FscpV2SendRecipientDto[];
  senderDeviceKeyBundle: Record<string, unknown> | null;
  senderDeviceUuid: string;
  senderDevices: FscpV2DeviceRefDto[];
  senderOtherEpochDevices: FscpV2DeviceRefDto[];
  senderUserUuid: string;
};

/** `FscpV2SentDto` — the exact `fscp2:` wire the host uploads unchanged. */
export type FscpV2SentDto = {
  messageUuid: string;
  requestId: number;
  wire: string;
};

/** `FscpV2SenderDeviceStatus` — registry status of the sender device as the host verified it. */
export type FscpV2SenderDeviceStatus = "active" | "pending" | "revoked" | "unknown";

/** `FscpV2ReceiveDmRequest` — the exact wire plus the verified sender facts. */
export type FscpV2ReceiveDmRequest = {
  ownerUserUuid: string;
  receivedAtUnixSeconds: number;
  senderBundleRevisionRetained: boolean;
  senderDeviceStatus: FscpV2SenderDeviceStatus;
  senderDeviceUuid: string;
  senderEpochCurrent: boolean;
  senderUserUuid: string;
  wire: string;
};

/** `FscpV2ReceiveOutcome` — verdict of one inbound DM. */
export type FscpV2ReceiveOutcome = "opened" | "stored" | "dropped" | "rejected";

/**
 * `FscpV2ReceiveIdentityVerdict` — how the verified sender identity of an opened DM relates to
 * the pinned anchor: `bound` when it matched, `firstContact` when no anchor existed yet. A rebind
 * is an error, never a verdict.
 */
export type FscpV2ReceiveIdentityVerdict = "bound" | "firstContact";

/**
 * `FscpV2ReceivedDto` — inbound verdict; `plaintextJson` only for opened/stored outcomes.
 *
 * `senderIdentity` and `identityVerdict` are non-null exactly when `outcome` is `opened` and the
 * verified envelope carried a `senderDeviceKeyBundle`; a bundle-less open and every stored,
 * dropped or rejected verdict carry null for both.
 */
export type FscpV2ReceivedDto = {
  identityVerdict: FscpV2ReceiveIdentityVerdict | null;
  outcome: FscpV2ReceiveOutcome;
  plaintextJson: string | null;
  rejection: string | null;
  requestId: number;
  senderIdentity: FscpV2SafetyIdentityDto | null;
};

/** `FscpV2DeviceBundlesRequest` — owner whose public device bundles the UI reads. */
export type FscpV2DeviceBundlesRequest = {
  ownerUserUuid: string;
};

/**
 * `FscpV2DeviceBundlesDto` — the public signed §3.2 pending and active `UserDeviceKey` bundles of
 * this device; private key material never crosses the bridge.
 */
export type FscpV2DeviceBundlesDto = {
  requestId: number;
  pendingBundle: Record<string, unknown>;
  activeBundle: Record<string, unknown>;
};

/**
 * `FscpV2SafetyIdentityDto` — public identity of one endpoint of a 1:1 conversation for the
 * safety-number v2 derivation; private key material never crosses the bridge.
 */
export type FscpV2SafetyIdentityDto = {
  ed25519PublicKeyBase64Url: string;
  keyEpochId: string;
  mlDsa65PublicKeyBase64Url: string;
  userUuid: string;
};

/** `FscpV2SafetyNumberRequest` — the conversation and both identity pairs to derive against. */
export type FscpV2SafetyNumberRequest = {
  conversationUuid: string;
  first: FscpV2SafetyIdentityDto;
  second: FscpV2SafetyIdentityDto;
};

/** `FscpV2SafetyNumberDto` — 128 lowercase hex characters of the SHA-512 safety number. */
export type FscpV2SafetyNumberDto = {
  requestId: number;
  safetyNumber: string;
};

/** `FscpV2SendAttemptOutcome` — observed outcome of the last transport attempt. */
export type FscpV2SendAttemptOutcome =
  | "acked"
  | "transportFailure"
  | "recipientsIncomplete"
  | "messageUuidConflict"
  | "rejected";

/** `FscpV2SendRetryRequest` — last attempt outcome plus a fresh regenerated message id. */
export type FscpV2SendRetryRequest = {
  messageUuid: string;
  outcome: FscpV2SendAttemptOutcome;
  ownerUserUuid: string;
  regeneratedMessageUuid: string;
};

/** `FscpV2SendRetryAction` — retry decision of the kernel for one `messageUuid`. */
export type FscpV2SendRetryAction = "clearStored" | "retryPersistedWire" | "rebuild" | "fail";

/**
 * `FscpV2SendRetryDto` — retry decision; `wire` is set only for `retryPersistedWire`,
 * `newMessageUuid` only for `rebuild` and `code` only for `fail`.
 */
export type FscpV2SendRetryDto = {
  action: FscpV2SendRetryAction;
  code: string | null;
  messageUuid: string;
  newMessageUuid: string | null;
  requestId: number;
  wire: string | null;
};

/**
 * `FscpV2DeviceApproverStatus` — registry lifecycle of the approving device; the kernel accepts
 * only `active` as an approver and refuses `pending`, `revoked` and any other literal.
 */
export type FscpV2DeviceApproverStatus = "active" | "pending" | "revoked";

/**
 * `FscpV2SignDeviceApprovalRequest` — the approving device signs the exact device-approve
 * preimage with its stored identity keys; only the new device public signing halves travel.
 */
export type FscpV2SignDeviceApprovalRequest = {
  ownerUserUuid: string;
  approvingDeviceUuid: string;
  approvingDeviceStatus: FscpV2DeviceApproverStatus;
  keyEpochId: string;
  newDeviceUuid: string;
  newDeviceKeyId: string;
  newDeviceSigningEd25519PublicKeyBase64Url: string;
  newDeviceSigningMlDsa65PublicKeyBase64Url: string;
};

/**
 * `FscpV2DeviceApprovalDto` — the approving device and both signature halves over the exact
 * device-approve preimage; private key material never crosses the bridge.
 */
export type FscpV2DeviceApprovalDto = {
  requestId: number;
  approvingDeviceUuid: string;
  approvalSignatureBase64Url: string;
  approvalMlDsa65SignatureBase64Url: string;
};

/**
 * `FscpV2SignDeviceProofRequest` — the stored active device signs one per-request proof over the
 * uppercase HTTP method and the exact pathAndQuery; timestamp and nonce are generated in the core.
 */
export type FscpV2SignDeviceProofRequest = {
  ownerUserUuid: string;
  method: string;
  pathAndQuery: string;
};

/**
 * `FscpV2DeviceProofDto` — the signing device, signed timestamp, nonce and both signature halves
 * over the exact device-request-proof preimage; private key material never crosses the bridge.
 */
export type FscpV2DeviceProofDto = {
  requestId: number;
  deviceUuid: string;
  timestampUnixSeconds: number;
  nonceBase64Url: string;
  ed25519SignatureBase64Url: string;
  mlDsa65SignatureBase64Url: string;
};

/**
 * `FscpV2ApplyD2dEnvelopeRequest` — the stored recovery envelope and the verified active §3.2
 * source bundle the target device applies in one kernel transaction.
 */
export type FscpV2ApplyD2dEnvelopeRequest = {
  ownerUserUuid: string;
  recoveryRequestId: string;
  sourceDeviceUuid: string;
  expiresAtUnixSeconds: number;
  envelope: Record<string, unknown>;
  sourceBundle: Record<string, unknown>;
};

/**
 * `FscpV2D2dAppliedDto` — the `recoveryRequestId` the command applied and how many epochs the
 * single transaction wrote.
 */
export type FscpV2D2dAppliedDto = {
  requestId: number;
  recoveryRequestId: string;
  epochsApplied: number;
};

/** Outcome status of `fscp.v2.bootstrapOutcome`: either the first epoch exists or it was refused. */
export type FscpV2BootstrapStatus = "bootstrapped" | "rejected";

/** Closed refusal vocabulary of a rejected first-epoch bootstrap. */
export type FscpV2BootstrapOutcomeCode =
  | "notAllowed"
  | "stepUpRequired"
  | "revisionConflict"
  | "epochMismatch"
  | "identityConflict"
  | "unsupportedVersion"
  | "kdfNotAllowed"
  | "unknown";

/**
 * `FscpV2BootstrapEpochRequest` — public genesis ids and timestamps of the mobile-first first v2
 * primary epoch. It carries no passphrase, token or secret-shaped field: the backup passphrase is
 * generated inside the native core and never crosses the bridge.
 */
export type FscpV2BootstrapEpochRequest = {
  ownerUserUuid: string;
  deviceUuid: string;
  newKeyEpochId: string;
  idempotencyKey: string;
  uxConfirmationId: string;
  signedPreKeyId: string;
  oneTimePreKeyIds: string[];
  backupKeyId: string;
  createdAt: string;
  updatedAt: string;
};

/**
 * `FscpV2BootstrapOutcomeDto` — closed outcome of `fscp.v2.bootstrapEpoch` or
 * `fscp.v2.bootstrapEpochWithPassword`. `bootstrapped` carries the new epoch id and a null code;
 * `rejected` carries a closed refusal code and a null epoch id.
 */
export type FscpV2BootstrapOutcomeDto = {
  requestId: number;
  ownerUserUuid: string;
  status: FscpV2BootstrapStatus;
  newKeyEpochId: string | null;
  code: FscpV2BootstrapOutcomeCode | null;
};

/** Registry lifecycle of a device in one key epoch (kernel `FscpV2StoredDeviceStatus`). */
export type FscpV2StoredDeviceStatus = "pending" | "active" | "revoked";

/**
 * `FscpV2PrepareD2dTargetRequest` — the public target registry view resolved and fingerprinted
 * locally by the core without reading any store material. `approverBundle` and `approverStatus`
 * are present or null together; no private key, token or confirmation crosses the bridge.
 */
export type FscpV2PrepareD2dTargetRequest = {
  userUuid: string;
  keyEpochId: string;
  targetDeviceUuid: string;
  targetDeviceKeyId: string;
  targetBundle: Record<string, unknown>;
  targetStatus: FscpV2StoredDeviceStatus;
  approveRecord: Record<string, unknown> | null;
  approverBundle: Record<string, unknown> | null;
  approverStatus: FscpV2StoredDeviceStatus | null;
};

/**
 * `FscpV2D2dTargetPreparedDto` — the verified target ids and the 64-character lowercase hex
 * fingerprint the user confirms before any recovery envelope is built.
 */
export type FscpV2D2dTargetPreparedDto = {
  requestId: number;
  deviceUuid: string;
  deviceKeyId: string;
  fingerprintHex: string;
};

/**
 * `FscpV2SendD2dRecoveryRequest` — the owner whose stored material seals the recovery envelope
 * plus the public target view, the `recoveryRequestId` and the confirmed fingerprint. The
 * trusted-device approval token is deliberately absent: the host keeps it and posts it beside
 * the returned envelope to `POST .../recover-key`.
 */
export type FscpV2SendD2dRecoveryRequest = {
  ownerUserUuid: string;
  userUuid: string;
  keyEpochId: string;
  targetDeviceUuid: string;
  targetDeviceKeyId: string;
  targetBundle: Record<string, unknown>;
  targetStatus: FscpV2StoredDeviceStatus;
  approveRecord: Record<string, unknown> | null;
  approverBundle: Record<string, unknown> | null;
  approverStatus: FscpV2StoredDeviceStatus | null;
  recoveryRequestId: string;
  confirmationHex: string;
};

/**
 * `FscpV2D2dEnvelopeBuiltDto` — the `recoveryRequestId` and the exact public
 * `DeviceToDeviceRecoveryEnvelopeV2` JSON object the host posts to `POST .../recover-key`.
 */
export type FscpV2D2dEnvelopeBuiltDto = {
  requestId: number;
  recoveryRequestId: string;
  envelope: Record<string, unknown>;
};

/** Account FSM state driven by the password-bound first-epoch bootstrap. */
export type FscpV2BootstrapFlowState = "notInitialized" | "locked" | "activeNewEpoch";

/**
 * `FscpV2BootstrapEpochWithPasswordRequest` — the mobile-first bootstrap sealed by the user's own
 * account password. `accountPassword` is user input to the core only and never returned or stored;
 * `accountRecoverySessionId` is present for `locked`/`activeNewEpoch` and null for `notInitialized`.
 */
export type FscpV2BootstrapEpochWithPasswordRequest = {
  ownerUserUuid: string;
  deviceUuid: string;
  newKeyEpochId: string;
  idempotencyKey: string;
  uxConfirmationId: string;
  signedPreKeyId: string;
  oneTimePreKeyIds: string[];
  backupKeyId: string;
  createdAt: string;
  updatedAt: string;
  accountState: FscpV2BootstrapFlowState;
  accountRecoverySessionId: string | null;
  accountPassword: string;
};

/** `FscpV2RestoreKeyBackupRequest` — owner, current primary epoch and account password. */
export type FscpV2RestoreKeyBackupRequest = {
  ownerUserUuid: string;
  password: string;
  primaryKeyEpochId: string;
};

/** `FscpV2RotateKeyBackupPassphraseRequest` — re-seal the stored backup after a password change. */
export type FscpV2RotateKeyBackupPassphraseRequest = {
  ownerUserUuid: string;
  oldPassword: string;
  newPassword: string;
  updatedAt: string;
};

/** Outcome status of `fscp.v2.backupOutcome`. */
export type FscpV2BackupOutcomeStatus = "restored" | "rotated" | "missing" | "rejected";

/** Closed refusal vocabulary of a rejected key-backup restore or rotation. */
export type FscpV2BackupOutcomeCode =
  | "unreadable"
  | "revisionBelowWatermark"
  | "revisionBelowPin"
  | "epochMismatch"
  | "revisionConflict"
  | "malformed"
  | "deviceMaterial"
  | "unknown";

/**
 * `FscpV2BackupOutcomeDto` — redacted outcome of `fscp.v2.restoreKeyBackup` or
 * `fscp.v2.rotateKeyBackupPassphrase`. `restored` carries `epochsApplied`, `rotated` carries
 * `backupRevision`, `missing` carries neither and `rejected` carries a closed refusal code.
 */
export type FscpV2BackupOutcomeDto = {
  requestId: number;
  ownerUserUuid: string;
  status: FscpV2BackupOutcomeStatus;
  epochsApplied: number | null;
  backupRevision: number | null;
  code: FscpV2BackupOutcomeCode | null;
};

/** Payload type per event kind, mirroring the numeric ABI numbering. */
export type BridgeEventPayloads = {
  // 1 bridge.ready
  1: BridgeHandshake;
  // 2 session.state
  2: SessionStateDto;
  // 3 state.snapshot
  3: StateSnapshotDto;
  // 4 command.completed
  4: CommandResultDto;
  // 5 metrics.dropped
  5: DropCountersDto;
  // 6 transport.request
  6: BridgeTransportRequestDto;
  // 7 fscp.bootstrap
  7: FscpBootstrapEventDto;
  // 8 fscp.epoch
  8: FscpEpochEventDto;
  // 9 fscp.material
  9: FscpMaterialEventDto;
  // 10 fscp.v2.material
  10: FscpV2MaterialStateDto;
  // 11 fscp.v2.session
  11: FscpV2SessionDto;
  // 12 fscp.v2.sent
  12: FscpV2SentDto;
  // 13 fscp.v2.received
  13: FscpV2ReceivedDto;
  // 14 fscp.v2.bundles
  14: FscpV2DeviceBundlesDto;
  // 15 fscp.v2.safetyNumber
  15: FscpV2SafetyNumberDto;
  // 16 fscp.v2.sendRetry
  16: FscpV2SendRetryDto;
  // 17 fscp.v2.deviceApproval
  17: FscpV2DeviceApprovalDto;
  // 18 fscp.v2.receivedPreview
  18: FscpV2ReceivedDto;
  // 19 fscp.v2.d2dApplied
  19: FscpV2D2dAppliedDto;
  // 20 fscp.v2.bootstrapOutcome
  20: FscpV2BootstrapOutcomeDto;
  // 21 fscp.v2.d2dTargetPrepared
  21: FscpV2D2dTargetPreparedDto;
  // 22 fscp.v2.d2dEnvelopeBuilt
  22: FscpV2D2dEnvelopeBuiltDto;
  // 23 fscp.v2.backupOutcome
  23: FscpV2BackupOutcomeDto;
  // 24 fscp.v2.deviceProof
  24: FscpV2DeviceProofDto;
};

/** One drained frame: the ABI envelope header plus the UTF-8 JSON payload it carries. */
export type FloraClientFfiFrame = {
  kind: number;
  generation: number;
  payloadVersion: number;
  payload: string;
};

/**
 * Native module contract implemented by `FloraClientFfiNative.kt` / `FloraClientFfiModule.swift`.
 *
 * `pollEvents` is a manual drain of the same queue the background poll loop reads; use it before
 * `subscribe` or after `unsubscribe` (see `documents/security/ffi_abi.md` §1 — `poll_events` is
 * the only reader, so a single active reader per session keeps delivery deterministic).
 */
export type FloraClientFfiNativeModule = {
  isAvailable(): boolean;
  abiVersion(): number;
  subscribe(kindMask: number): number;
  unsubscribe(subscriptionId: number): void;
  pollEvents(): FloraClientFfiFrame[];
  command(kind: number, requestId: number, payload: string | null): number;
  cancel(requestId: number): number;
  addListener(
    event: "onFfiEvent",
    listener: (payload: { events: FloraClientFfiFrame[] }) => void,
  ): { remove(): void };
};

/** Result of submitting one command: the correlated id and the immediate ABI status. */
export type FloraClientFfiCommandTicket = {
  requestId: number;
  status: FfiStatus;
};

/**
 * Host transport seam (`ffi_abi.md` §2.1): the handler performs the HTTP call the core named and
 * answers with a `BridgeTransportResponseDto`. Returning `null` (or throwing) is answered as
 * `protocol`, which the core treats as a typed transient failure.
 */
export type FloraClientFfiTransportHandler = (
  request: BridgeTransportRequestDto,
) => BridgeTransportResponseDto | null | Promise<BridgeTransportResponseDto | null>;

export type FloraClientFfiBridge = {
  abiVersion(): number;
  subscribe(kinds?: readonly FfiEventKind[]): number;
  unsubscribe(subscriptionId: number): void;
  pollEvents(): FloraClientFfiFrame[];
  command(kind: FfiCommandKind, payload?: unknown, requestId?: number): FloraClientFfiCommandTicket;
  cancel(requestId: number): FfiStatus;
  handshake(uiBuildId: string): FloraClientFfiCommandTicket;
  setTransportHandler(handler: FloraClientFfiTransportHandler | null): void;
  onEvent(listener: (frame: FloraClientFfiFrame) => void): () => void;
  dispose(): void;
};

export type FloraClientFfiBridgeOptions = {
  /** Wall clock in milliseconds used to seed request ids; defaults to `Date.now`. */
  now?: () => number;
};

const ALL_EVENT_KINDS: readonly FfiEventKind[] = [
  EVENT_KIND.bridgeReady,
  EVENT_KIND.sessionState,
  EVENT_KIND.stateSnapshot,
  EVENT_KIND.commandCompleted,
  EVENT_KIND.metricsDropped,
  EVENT_KIND.transportRequest,
  EVENT_KIND.fscpBootstrap,
  EVENT_KIND.fscpEpoch,
  EVENT_KIND.fscpMaterial,
  EVENT_KIND.fscpV2MaterialState,
  EVENT_KIND.fscpV2Session,
  EVENT_KIND.fscpV2Sent,
  EVENT_KIND.fscpV2Received,
  EVENT_KIND.fscpV2Bundles,
  EVENT_KIND.fscpV2SafetyNumber,
  EVENT_KIND.fscpV2SendRetry,
  EVENT_KIND.fscpV2DeviceApproval,
  EVENT_KIND.fscpV2ReceivedPreview,
  EVENT_KIND.fscpV2D2dApplied,
  EVENT_KIND.fscpV2BootstrapOutcome,
  EVENT_KIND.fscpV2D2dTargetPrepared,
  EVENT_KIND.fscpV2D2dEnvelopeBuilt,
  EVENT_KIND.fscpV2BackupOutcome,
  EVENT_KIND.fscpV2DeviceProof,
];

/** Decode one frame payload into its contract DTO; throws on malformed JSON. */
export function decodeBridgeEvent<K extends FfiEventKind>(
  frame: FloraClientFfiFrame & { kind: K },
): BridgeEventPayloads[K] {
  return JSON.parse(frame.payload) as BridgeEventPayloads[K];
}

function isFrame(value: unknown): value is FloraClientFfiFrame {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const frame = value as Partial<FloraClientFfiFrame>;
  return (
    typeof frame.kind === "number" &&
    Number.isInteger(frame.kind) &&
    frame.kind >= 1 &&
    frame.kind <= EVENT_KIND.fscpV2DeviceProof &&
    typeof frame.generation === "number" &&
    Number.isSafeInteger(frame.generation) &&
    typeof frame.payloadVersion === "number" &&
    Number.isInteger(frame.payloadVersion) &&
    typeof frame.payload === "string"
  );
}

function assertFrame(value: unknown): FloraClientFfiFrame {
  if (!isFrame(value)) {
    throw new Error("flora-client-ffi: the native module returned a malformed event frame");
  }
  return value;
}

function serializePayload(payload: unknown): string | null {
  if (payload === undefined || payload === null) {
    return null;
  }
  // A string is passed through as already serialized JSON; everything else is encoded here.
  return typeof payload === "string" ? payload : JSON.stringify(payload);
}

function isTransportRequest(value: unknown): value is BridgeTransportRequestDto {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const request = value as Partial<BridgeTransportRequestDto>;
  const nullableString = (field: unknown): boolean =>
    field === null || typeof field === "string";
  return (
    typeof request.transportId === "number" &&
    Number.isSafeInteger(request.transportId) &&
    nullableString(request.method) &&
    nullableString(request.pathAndQuery) &&
    nullableString(request.deviceProof)
  );
}

/**
 * Shape the handler answer exactly as `BridgeTransportResponseDto` allows: `ok` carries a status
 * in 100..=599, the failure outcomes carry neither status nor body, anything else becomes
 * `protocol`. The core refuses a malformed response, so the wrapper never sends one.
 */
function shapeTransportResponse(
  transportId: number,
  candidate: BridgeTransportResponseDto | null,
): BridgeTransportResponseDto {
  const protocol = (): BridgeTransportResponseDto => ({
    transportId,
    outcome: "protocol",
    status: null,
    body: null,
  });
  if (candidate === null) {
    return protocol();
  }
  if (candidate.outcome === "ok") {
    const status = candidate.status;
    if (typeof status !== "number" || !Number.isInteger(status) || status < 100 || status > 599) {
      return protocol();
    }
    return {
      transportId,
      outcome: "ok",
      status,
      body: typeof candidate.body === "string" ? candidate.body : null,
    };
  }
  if (candidate.outcome === "network" || candidate.outcome === "timeout" || candidate.outcome === "protocol") {
    return { transportId, outcome: candidate.outcome, status: null, body: null };
  }
  return protocol();
}

/**
 * Bind the typed surface to a native module implementation.
 *
 * Request ids are allocated monotonically and never reused: the core replays a completed
 * `request_id` instead of re-executing it, so a wrap-around would resurrect a stale completion.
 */
export function createFloraClientFfiBridge(
  native: FloraClientFfiNativeModule,
  options: FloraClientFfiBridgeOptions = {},
): FloraClientFfiBridge {
  const listeners = new Set<(frame: FloraClientFfiFrame) => void>();
  let transportHandler: FloraClientFfiTransportHandler | null = null;
  const now = options.now ?? Date.now;
  // The process-global native core replays a completed request_id instead of re-executing it, so a
  // recreated JS bridge (Metro reload / Fast Refresh) must not restart at 1. Seeding from the wall
  // clock in ms × 1000 keeps ids unique across reloads with 1000 ids/ms of headroom and stays below
  // Number.MAX_SAFE_INTEGER until ~2255.
  let nextRequestId = Math.max(1, Math.floor(now()) * 1000);
  let subscription: { remove(): void } | null = null;
  let activeSubscriptionId: number | null = null;

  const dropListener = (): void => {
    if (subscription !== null) {
      subscription.remove();
      subscription = null;
    }
  };

  const allocateRequestId = (): number => {
    if (nextRequestId > Number.MAX_SAFE_INTEGER) {
      throw new Error("flora-client-ffi: the request id space is exhausted");
    }
    const id = nextRequestId;
    nextRequestId = id + 1;
    return id;
  };

  const command = (
    kind: FfiCommandKind,
    payload?: unknown,
    requestId?: number,
  ): FloraClientFfiCommandTicket => {
    const id = requestId ?? allocateRequestId();
    if (!Number.isSafeInteger(id) || id < 0) {
      throw new Error(`flora-client-ffi: request id ${id} is not a non-negative safe integer`);
    }
    if (requestId !== undefined) {
      nextRequestId = Math.max(nextRequestId, id + 1);
    }
    return { requestId: id, status: asFfiStatus(native.command(kind, id, serializePayload(payload))) };
  };

  const answerTransport = async (frame: FloraClientFfiFrame): Promise<void> => {
    let parsed: unknown;
    try {
      parsed = JSON.parse(frame.payload);
    } catch {
      // A malformed request cannot be correlated; the core gives up after its transport timeout.
      return;
    }
    if (!isTransportRequest(parsed)) {
      return;
    }
    const request = parsed;
    const handler = transportHandler;
    if (handler === null) {
      // No host transport configured: answer at once instead of letting the core wait 30 s.
      command(COMMAND_KIND.transportResponse, {
        transportId: request.transportId,
        outcome: "timeout",
        status: null,
        body: null,
      } satisfies BridgeTransportResponseDto);
      return;
    }
    let answer: BridgeTransportResponseDto | null = null;
    try {
      answer = await handler(request);
    } catch {
      answer = null;
    }
    command(
      COMMAND_KIND.transportResponse,
      shapeTransportResponse(request.transportId, answer),
    );
  };

  const handleBatch = (payload: { events?: FloraClientFfiFrame[] }): void => {
    const frames = payload?.events;
    if (!Array.isArray(frames)) {
      return;
    }
    for (const raw of frames) {
      if (!isFrame(raw)) {
        continue;
      }
      for (const listener of listeners) {
        listener(raw);
      }
      if (raw.kind === EVENT_KIND.transportRequest) {
        void answerTransport(raw);
      }
    }
  };

  const subscribe = (kinds: readonly FfiEventKind[] = ALL_EVENT_KINDS): number => {
    const mask = kinds.reduce((accumulator, kind) => accumulator | eventMask(kind), 0);
    if (mask === 0) {
      throw new Error("flora-client-ffi: an empty subscription mask is refused");
    }
    if (subscription === null) {
      subscription = native.addListener("onFfiEvent", handleBatch);
    }
    let id = 0;
    try {
      id = native.subscribe(mask);
    } catch (error) {
      dropListener();
      throw error;
    }
    if (id <= 0) {
      dropListener();
      throw new Error("flora-client-ffi: the core refused the subscription");
    }
    activeSubscriptionId = id;
    return id;
  };

  const unsubscribe = (subscriptionId: number): void => {
    native.unsubscribe(subscriptionId);
    if (activeSubscriptionId === subscriptionId) {
      activeSubscriptionId = null;
    }
    dropListener();
  };

  return {
    abiVersion: () => native.abiVersion(),
    subscribe,
    unsubscribe,
    pollEvents: () => native.pollEvents().map(assertFrame),
    command,
    cancel: (requestId: number) => asFfiStatus(native.cancel(requestId)),
    handshake: (uiBuildId: string) =>
      command(COMMAND_KIND.bridgeHandshake, {
        bridge_abi_version: FFI_ABI_VERSION,
        ui_build_id: uiBuildId,
      } satisfies BridgeHandshake),
    setTransportHandler: (handler) => {
      transportHandler = handler;
    },
    onEvent: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    dispose: () => {
      if (activeSubscriptionId !== null) {
        // Teardown must not throw: the native module may already be gone with its runtime.
        try {
          native.unsubscribe(activeSubscriptionId);
        } catch {
          // ignore: the process is tearing the bridge down
        }
        activeSubscriptionId = null;
      }
      listeners.clear();
      transportHandler = null;
      dropListener();
    },
  };
}

/** Bridge for a build without the native module: every call fails with the same explanation. */
export function createUnavailableFloraClientFfiBridge(reason: string): FloraClientFfiBridge {
  const fail = (): never => {
    throw new Error(`flora-client-ffi is unavailable: ${reason}`);
  };
  return {
    abiVersion: fail,
    subscribe: fail,
    unsubscribe: fail,
    pollEvents: fail,
    command: fail,
    cancel: fail,
    handshake: fail,
    setTransportHandler: fail,
    onEvent: fail,
    dispose: () => undefined,
  };
}
