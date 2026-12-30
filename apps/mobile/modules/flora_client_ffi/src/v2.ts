/**
 * Correlated command layer over the typed `flora-client-ffi` bridge.
 *
 * One FCS-2 command is submitted with `bridge.command`; its typed result arrives as a separate
 * event immediately before `command.completed`, and both replay on an idempotent `requestId`
 * (`documents/security/ffi_abi.md` §1, §2.3). This module owns only the correlation: request id to
 * pending promise, result-event validation, timeout, cancel and dispose. Persistence, HTTP and
 * message assembly stay in the host.
 *
 * Plain TypeScript without Expo imports, so the layer is exercised over a fake native module.
 */

import {
  COMMAND_KIND,
  EVENT_KIND,
  FFI_STATUS,
  type CommandResultDto,
  type FfiCommandKind,
  type FfiEventKind,
  type FfiStatus,
  type FloraClientFfiBridge,
  type FloraClientFfiCommandTicket,
  type FloraClientFfiFrame,
  type FscpV2ApplyD2dEnvelopeRequest,
  type FscpV2BackupOutcomeCode,
  type FscpV2BackupOutcomeDto,
  type FscpV2BootstrapEpochRequest,
  type FscpV2BootstrapEpochWithPasswordRequest,
  type FscpV2BootstrapOutcomeCode,
  type FscpV2BootstrapOutcomeDto,
  type FscpV2D2dAppliedDto,
  type FscpV2D2dEnvelopeBuiltDto,
  type FscpV2D2dTargetPreparedDto,
  type FscpV2DeviceApprovalDto,
  type FscpV2DeviceBundlesDto,
  type FscpV2DeviceBundlesRequest,
  type FscpV2DeviceProofDto,
  type FscpV2EstablishInboundRequest,
  type FscpV2EstablishOutboundRequest,
  type FscpV2MaterialEnsureRequest,
  type FscpV2MaterialStateDto,
  type FscpV2PrepareD2dTargetRequest,
  type FscpV2ReceiveDmRequest,
  type FscpV2ReceiveIdentityVerdict,
  type FscpV2ReceiveOutcome,
  type FscpV2ReceivedDto,
  type FscpV2RestoreKeyBackupRequest,
  type FscpV2RotateKeyBackupPassphraseRequest,
  type FscpV2SafetyIdentityDto,
  type FscpV2SafetyNumberDto,
  type FscpV2SafetyNumberRequest,
  type FscpV2SendD2dRecoveryRequest,
  type FscpV2SendDmRequest,
  type FscpV2SendRetryAction,
  type FscpV2SendRetryDto,
  type FscpV2SendRetryRequest,
  type FscpV2SentDto,
  type FscpV2SessionDto,
  type FscpV2SignDeviceApprovalRequest,
  type FscpV2SignDeviceProofRequest,
} from "./bridge";

/** Default wait for one v2 result event; matches the core transport wait (`ffi_abi.md` §2.1). */
export const FSCP_V2_COMMAND_TIMEOUT_MS = 30_000;

export type FscpV2BridgeErrorCode =
  | "unsupported_kind"
  | "rejected"
  | "cancelled"
  | "timeout"
  | "malformed";

/**
 * Typed failure of the v2 command layer.
 *
 * `ffiStatus` is the immediate `ffi_command` return code when the refusal happened at submission,
 * or the known status behind `command.completed.errorCode`. `errorCode` is the raw completion code.
 * Messages carry ids and codes only, never payload material.
 */
export class FscpV2BridgeError extends Error {
  readonly code: FscpV2BridgeErrorCode;
  readonly ffiStatus: FfiStatus | null;
  readonly errorCode: number | null;

  constructor(
    code: FscpV2BridgeErrorCode,
    message: string,
    details: { ffiStatus?: FfiStatus | null; errorCode?: number | null } = {},
  ) {
    super(message);
    this.name = "FscpV2BridgeError";
    this.code = code;
    this.ffiStatus = details.ffiStatus ?? null;
    this.errorCode = details.errorCode ?? null;
  }
}

export type FscpV2CommandsOptions = {
  /** Per-command wait for the result event; must be a positive finite number. */
  timeoutMs?: number;
};

/** Correlated v2 surface; one command per method, results resolved by `requestId`. */
export type FscpV2Commands = {
  ensureMaterial(request: FscpV2MaterialEnsureRequest): Promise<FscpV2MaterialStateDto>;
  establishOutbound(request: FscpV2EstablishOutboundRequest): Promise<FscpV2SessionDto>;
  establishInbound(request: FscpV2EstablishInboundRequest): Promise<FscpV2SessionDto>;
  sendDm(request: FscpV2SendDmRequest): Promise<FscpV2SentDto>;
  receiveDm(request: FscpV2ReceiveDmRequest): Promise<FscpV2ReceivedDto>;
  receiveDmPreview(request: FscpV2ReceiveDmRequest): Promise<FscpV2ReceivedDto>;
  deviceBundles(request: FscpV2DeviceBundlesRequest): Promise<FscpV2DeviceBundlesDto>;
  safetyNumber(request: FscpV2SafetyNumberRequest): Promise<FscpV2SafetyNumberDto>;
  sendRetry(request: FscpV2SendRetryRequest): Promise<FscpV2SendRetryDto>;
  signDeviceApproval(request: FscpV2SignDeviceApprovalRequest): Promise<FscpV2DeviceApprovalDto>;
  signDeviceProof(request: FscpV2SignDeviceProofRequest): Promise<FscpV2DeviceProofDto>;
  applyD2dEnvelope(request: FscpV2ApplyD2dEnvelopeRequest): Promise<FscpV2D2dAppliedDto>;
  bootstrapEpoch(request: FscpV2BootstrapEpochRequest): Promise<FscpV2BootstrapOutcomeDto>;
  bootstrapEpochWithPassword(
    request: FscpV2BootstrapEpochWithPasswordRequest,
  ): Promise<FscpV2BootstrapOutcomeDto>;
  restoreKeyBackup(request: FscpV2RestoreKeyBackupRequest): Promise<FscpV2BackupOutcomeDto>;
  rotateKeyBackupPassphrase(
    request: FscpV2RotateKeyBackupPassphraseRequest,
  ): Promise<FscpV2BackupOutcomeDto>;
  prepareD2dTarget(request: FscpV2PrepareD2dTargetRequest): Promise<FscpV2D2dTargetPreparedDto>;
  sendD2dRecovery(request: FscpV2SendD2dRecoveryRequest): Promise<FscpV2D2dEnvelopeBuiltDto>;
  cancel(requestId: number): void;
  dispose(): void;
  pendingCount(): number;
};

const V2_EVENT_KINDS: readonly FfiEventKind[] = [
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
  EVENT_KIND.commandCompleted,
];

const FFI_STATUS_CODES: readonly number[] = Object.values(FFI_STATUS);

type Pending = {
  requestId: number;
  resultKind: number;
  resolve: (value: unknown) => void;
  reject: (error: FscpV2BridgeError) => void;
  timer: ReturnType<typeof setTimeout> | null;
  settled: boolean;
};

function resolveTimeout(timeoutMs: number | undefined): number {
  if (timeoutMs === undefined) {
    return FSCP_V2_COMMAND_TIMEOUT_MS;
  }
  if (typeof timeoutMs !== "number" || !Number.isFinite(timeoutMs) || timeoutMs <= 0) {
    throw new RangeError(
      `flora-client-ffi: timeoutMs must be a positive finite number, got ${String(timeoutMs)}`,
    );
  }
  return timeoutMs;
}

function parsePayload(payload: string): unknown {
  try {
    return JSON.parse(payload);
  } catch {
    return null;
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isStringOrNull(value: unknown): value is string | null {
  return value === null || typeof value === "string";
}

function isHandshakeOrNull(value: unknown): boolean {
  return value === null || isRecord(value);
}

function isReceiveOutcome(value: unknown): value is FscpV2ReceiveOutcome {
  return value === "opened" || value === "stored" || value === "dropped" || value === "rejected";
}

function readRequestId(payload: unknown): number | null {
  if (!isRecord(payload)) {
    return null;
  }
  const requestId = payload.requestId;
  return typeof requestId === "number" && Number.isSafeInteger(requestId) && requestId >= 0
    ? requestId
    : null;
}

function isMaterialState(payload: unknown, requestId: number): payload is FscpV2MaterialStateDto {
  if (!isRecord(payload)) {
    return false;
  }
  return (
    payload.requestId === requestId &&
    typeof payload.deviceKeyId === "string" &&
    typeof payload.deviceUuid === "string" &&
    typeof payload.hasMaterial === "boolean" &&
    typeof payload.keyEpochId === "string" &&
    typeof payload.ownerUserUuid === "string"
  );
}

function isSession(payload: unknown, requestId: number): payload is FscpV2SessionDto {
  if (!isRecord(payload)) {
    return false;
  }
  return (
    payload.requestId === requestId &&
    typeof payload.sessionId === "string" &&
    isHandshakeOrNull(payload.handshake)
  );
}

function isSent(payload: unknown, requestId: number): payload is FscpV2SentDto {
  if (!isRecord(payload)) {
    return false;
  }
  return (
    payload.requestId === requestId &&
    typeof payload.messageUuid === "string" &&
    typeof payload.wire === "string"
  );
}

function isIdentityVerdictOrNull(value: unknown): value is FscpV2ReceiveIdentityVerdict | null {
  return value === null || value === "bound" || value === "firstContact";
}

function isSafetyIdentity(value: unknown): value is FscpV2SafetyIdentityDto {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonBlankString(value.ed25519PublicKeyBase64Url) &&
    isNonBlankString(value.keyEpochId) &&
    isNonBlankString(value.mlDsa65PublicKeyBase64Url) &&
    isNonBlankString(value.userUuid)
  );
}

function isSafetyIdentityOrNull(value: unknown): value is FscpV2SafetyIdentityDto | null {
  return value === null || isSafetyIdentity(value);
}

function isReceived(payload: unknown, requestId: number): payload is FscpV2ReceivedDto {
  if (!isRecord(payload)) {
    return false;
  }
  return (
    payload.requestId === requestId &&
    isReceiveOutcome(payload.outcome) &&
    isStringOrNull(payload.plaintextJson) &&
    isStringOrNull(payload.rejection) &&
    isIdentityVerdictOrNull(payload.identityVerdict) &&
    isSafetyIdentityOrNull(payload.senderIdentity)
  );
}

function isDeviceBundles(payload: unknown, requestId: number): payload is FscpV2DeviceBundlesDto {
  if (!isRecord(payload)) {
    return false;
  }
  return (
    payload.requestId === requestId &&
    isRecord(payload.pendingBundle) &&
    isRecord(payload.activeBundle)
  );
}

const SAFETY_NUMBER_PATTERN = /^[0-9a-f]{128}$/;

function isSafetyNumber(payload: unknown, requestId: number): payload is FscpV2SafetyNumberDto {
  if (!isRecord(payload)) {
    return false;
  }
  return (
    payload.requestId === requestId &&
    typeof payload.safetyNumber === "string" &&
    SAFETY_NUMBER_PATTERN.test(payload.safetyNumber)
  );
}

function isSendRetryAction(value: unknown): value is FscpV2SendRetryAction {
  return (
    value === "clearStored" ||
    value === "retryPersistedWire" ||
    value === "rebuild" ||
    value === "fail"
  );
}

function isSendRetry(payload: unknown, requestId: number): payload is FscpV2SendRetryDto {
  if (!isRecord(payload)) {
    return false;
  }
  return (
    payload.requestId === requestId &&
    isSendRetryAction(payload.action) &&
    isStringOrNull(payload.code) &&
    typeof payload.messageUuid === "string" &&
    isStringOrNull(payload.newMessageUuid) &&
    isStringOrNull(payload.wire)
  );
}

function isNonBlankString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

function isDeviceApproval(
  payload: unknown,
  requestId: number,
): payload is FscpV2DeviceApprovalDto {
  if (!isRecord(payload)) {
    return false;
  }
  return (
    payload.requestId === requestId &&
    isNonBlankString(payload.approvingDeviceUuid) &&
    isNonBlankString(payload.approvalSignatureBase64Url) &&
    isNonBlankString(payload.approvalMlDsa65SignatureBase64Url)
  );
}

function isDeviceProof(payload: unknown, requestId: number): payload is FscpV2DeviceProofDto {
  if (!isRecord(payload)) {
    return false;
  }
  return (
    payload.requestId === requestId &&
    isNonBlankString(payload.deviceUuid) &&
    isNonBlankString(payload.nonceBase64Url) &&
    isNonBlankString(payload.ed25519SignatureBase64Url) &&
    isNonBlankString(payload.mlDsa65SignatureBase64Url) &&
    isNonNegativeSafeInteger(payload.timestampUnixSeconds)
  );
}

function isD2dApplied(payload: unknown, requestId: number): payload is FscpV2D2dAppliedDto {
  if (!isRecord(payload)) {
    return false;
  }
  return (
    payload.requestId === requestId &&
    isNonBlankString(payload.recoveryRequestId) &&
    typeof payload.epochsApplied === "number" &&
    Number.isSafeInteger(payload.epochsApplied) &&
    payload.epochsApplied >= 0
  );
}

const BOOTSTRAP_OUTCOME_CODES: readonly FscpV2BootstrapOutcomeCode[] = [
  "notAllowed",
  "stepUpRequired",
  "revisionConflict",
  "epochMismatch",
  "identityConflict",
  "unsupportedVersion",
  "kdfNotAllowed",
  "unknown",
];

function isBootstrapOutcomeCode(value: unknown): value is FscpV2BootstrapOutcomeCode {
  return (
    typeof value === "string" &&
    (BOOTSTRAP_OUTCOME_CODES as readonly string[]).includes(value)
  );
}

/**
 * Closed outcome invariant: `bootstrapped` carries the new epoch id and a null code while
 * `rejected` carries a closed refusal code and a null epoch id. An outcome breaking either half
 * is refused as malformed instead of resolving a command promise.
 */
function isBootstrapOutcome(
  payload: unknown,
  requestId: number,
): payload is FscpV2BootstrapOutcomeDto {
  if (!isRecord(payload)) {
    return false;
  }
  if (
    payload.requestId !== requestId ||
    !isNonBlankString(payload.ownerUserUuid) ||
    (payload.status !== "bootstrapped" && payload.status !== "rejected")
  ) {
    return false;
  }
  if (payload.status === "bootstrapped") {
    return isNonBlankString(payload.newKeyEpochId) && payload.code === null;
  }
  return payload.newKeyEpochId === null && isBootstrapOutcomeCode(payload.code);
}

const D2D_FINGERPRINT_PATTERN = /^[0-9a-f]{64}$/;

function isD2dTargetPrepared(
  payload: unknown,
  requestId: number,
): payload is FscpV2D2dTargetPreparedDto {
  if (!isRecord(payload)) {
    return false;
  }
  return (
    payload.requestId === requestId &&
    isNonBlankString(payload.deviceUuid) &&
    isNonBlankString(payload.deviceKeyId) &&
    typeof payload.fingerprintHex === "string" &&
    D2D_FINGERPRINT_PATTERN.test(payload.fingerprintHex)
  );
}

function isD2dEnvelopeBuilt(
  payload: unknown,
  requestId: number,
): payload is FscpV2D2dEnvelopeBuiltDto {
  if (!isRecord(payload)) {
    return false;
  }
  return (
    payload.requestId === requestId &&
    isNonBlankString(payload.recoveryRequestId) &&
    isRecord(payload.envelope)
  );
}

const BACKUP_OUTCOME_CODES: readonly FscpV2BackupOutcomeCode[] = [
  "unreadable",
  "revisionBelowWatermark",
  "revisionBelowPin",
  "epochMismatch",
  "revisionConflict",
  "malformed",
  "deviceMaterial",
  "unknown",
];

function isBackupOutcomeCode(value: unknown): value is FscpV2BackupOutcomeCode {
  return (
    typeof value === "string" &&
    (BACKUP_OUTCOME_CODES as readonly string[]).includes(value)
  );
}

function isNonNegativeSafeInteger(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

/**
 * Closed outcome invariant: `restored` carries only `epochsApplied`, `rotated` carries only
 * `backupRevision`, `missing` carries neither and `rejected` carries a refusal code.
 */
function isBackupOutcome(
  payload: unknown,
  requestId: number,
): payload is FscpV2BackupOutcomeDto {
  if (!isRecord(payload)) {
    return false;
  }
  if (
    payload.requestId !== requestId ||
    !isNonBlankString(payload.ownerUserUuid)
  ) {
    return false;
  }
  switch (payload.status) {
    case "restored":
      return (
        isNonNegativeSafeInteger(payload.epochsApplied) &&
        payload.backupRevision === null &&
        payload.code === null
      );
    case "rotated":
      return (
        payload.epochsApplied === null &&
        isNonNegativeSafeInteger(payload.backupRevision) &&
        payload.code === null
      );
    case "missing":
      return (
        payload.epochsApplied === null &&
        payload.backupRevision === null &&
        payload.code === null
      );
    case "rejected":
      return (
        payload.epochsApplied === null &&
        payload.backupRevision === null &&
        isBackupOutcomeCode(payload.code)
      );
    default:
      return false;
  }
}

function isResultPayload(kind: number, payload: unknown, requestId: number): boolean {
  switch (kind) {
    case EVENT_KIND.fscpV2MaterialState:
      return isMaterialState(payload, requestId);
    case EVENT_KIND.fscpV2Session:
      return isSession(payload, requestId);
    case EVENT_KIND.fscpV2Sent:
      return isSent(payload, requestId);
    case EVENT_KIND.fscpV2Received:
      return isReceived(payload, requestId);
    case EVENT_KIND.fscpV2Bundles:
      return isDeviceBundles(payload, requestId);
    case EVENT_KIND.fscpV2SafetyNumber:
      return isSafetyNumber(payload, requestId);
    case EVENT_KIND.fscpV2SendRetry:
      return isSendRetry(payload, requestId);
    case EVENT_KIND.fscpV2DeviceApproval:
      return isDeviceApproval(payload, requestId);
    case EVENT_KIND.fscpV2DeviceProof:
      return isDeviceProof(payload, requestId);
    case EVENT_KIND.fscpV2ReceivedPreview:
      return isReceived(payload, requestId);
    case EVENT_KIND.fscpV2D2dApplied:
      return isD2dApplied(payload, requestId);
    case EVENT_KIND.fscpV2BootstrapOutcome:
      return isBootstrapOutcome(payload, requestId);
    case EVENT_KIND.fscpV2D2dTargetPrepared:
      return isD2dTargetPrepared(payload, requestId);
    case EVENT_KIND.fscpV2D2dEnvelopeBuilt:
      return isD2dEnvelopeBuilt(payload, requestId);
    case EVENT_KIND.fscpV2BackupOutcome:
      return isBackupOutcome(payload, requestId);
    default:
      return false;
  }
}

function isCommandResult(value: unknown): value is CommandResultDto {
  if (!isRecord(value)) {
    return false;
  }
  return (
    typeof value.requestId === "number" &&
    Number.isSafeInteger(value.requestId) &&
    (value.status === "ok" || value.status === "rejected" || value.status === "cancelled") &&
    (value.errorCode === undefined ||
      value.errorCode === null ||
      typeof value.errorCode === "number") &&
    (value.error === undefined || value.error === null || typeof value.error === "string")
  );
}

function toFfiStatus(code: number | null): FfiStatus | null {
  return code !== null && FFI_STATUS_CODES.includes(code) ? (code as FfiStatus) : null;
}

/**
 * Bind the correlated layer to a bridge.
 *
 * Subscribes once to the fourteen v2 result kinds plus `command.completed`; every method returns a
 * promise settled by the event carrying its `requestId`. Options are validated here, so a bad
 * `timeoutMs` fails before any native subscription exists.
 */
export function createFscpV2Commands(
  bridge: FloraClientFfiBridge,
  options: FscpV2CommandsOptions = {},
): FscpV2Commands {
  const timeoutMs = resolveTimeout(options.timeoutMs);
  const pending = new Map<number, Pending>();
  let disposed = false;

  const clearEntry = (entry: Pending): void => {
    if (entry.timer !== null) {
      clearTimeout(entry.timer);
      entry.timer = null;
    }
    pending.delete(entry.requestId);
  };

  const settle = (entry: Pending, value: unknown): void => {
    if (entry.settled) {
      return;
    }
    entry.settled = true;
    clearEntry(entry);
    entry.resolve(value);
  };

  const fail = (entry: Pending, error: FscpV2BridgeError): void => {
    if (entry.settled) {
      return;
    }
    entry.settled = true;
    clearEntry(entry);
    entry.reject(error);
  };

  const cancelBestEffort = (requestId: number): void => {
    try {
      bridge.cancel(requestId);
    } catch {
      // The pending promise is already failing; a gone native library must not change the outcome.
    }
  };

  // A result event that cannot be tied to a pending still means correlation is broken for the
  // command waiting on this kind: fail the oldest such command instead of hanging until timeout.
  const rejectOldestForKind = (kind: number, detail: string): void => {
    for (const entry of pending.values()) {
      if (entry.resultKind === kind) {
        fail(
          entry,
          new FscpV2BridgeError(
            "malformed",
            `flora-client-ffi: ${detail} (request ${entry.requestId}, event kind ${kind})`,
          ),
        );
        return;
      }
    }
  };

  const handleResultEvent = (frame: FloraClientFfiFrame): void => {
    const parsed = parsePayload(frame.payload);
    const requestId = readRequestId(parsed);
    if (parsed === null || requestId === null) {
      rejectOldestForKind(frame.kind, "malformed v2 result payload");
      return;
    }
    const entry = pending.get(requestId);
    if (entry === undefined) {
      rejectOldestForKind(frame.kind, `result event carries an unknown request id ${requestId}`);
      return;
    }
    if (entry.resultKind !== frame.kind) {
      fail(
        entry,
        new FscpV2BridgeError(
          "malformed",
          `flora-client-ffi: result event kind ${frame.kind} does not match the command (request ${requestId})`,
        ),
      );
      return;
    }
    if (!isResultPayload(frame.kind, parsed, requestId)) {
      fail(
        entry,
        new FscpV2BridgeError(
          "malformed",
          `flora-client-ffi: malformed v2 result payload (request ${requestId}, event kind ${frame.kind})`,
        ),
      );
      return;
    }
    settle(entry, parsed);
  };

  const handleCompletedEvent = (frame: FloraClientFfiFrame): void => {
    const parsed = parsePayload(frame.payload);
    if (!isRecord(parsed)) {
      return;
    }
    const requestId = readRequestId(parsed);
    if (requestId === null) {
      return;
    }
    const entry = pending.get(requestId);
    if (entry === undefined) {
      // The result already settled this request (a late completion) or the id is not ours.
      return;
    }
    if (!isCommandResult(parsed)) {
      fail(
        entry,
        new FscpV2BridgeError(
          "malformed",
          `flora-client-ffi: malformed command.completed for request ${requestId}`,
        ),
      );
      return;
    }
    if (parsed.status === "ok") {
      // The typed result event is still on its way; keep the pending alive for it.
      return;
    }
    if (parsed.status === "cancelled") {
      fail(
        entry,
        new FscpV2BridgeError("cancelled", `flora-client-ffi: v2 command ${requestId} was cancelled`, {
          errorCode: typeof parsed.errorCode === "number" ? parsed.errorCode : null,
        }),
      );
      return;
    }
    const errorCode = typeof parsed.errorCode === "number" ? parsed.errorCode : null;
    const detail = typeof parsed.error === "string" ? `: ${parsed.error}` : "";
    const codeText = errorCode === null ? "" : ` (error code ${errorCode})`;
    fail(
      entry,
      new FscpV2BridgeError(
        "rejected",
        `flora-client-ffi: v2 command ${requestId} was rejected${codeText}${detail}`,
        { ffiStatus: toFfiStatus(errorCode), errorCode },
      ),
    );
  };

  const handleEvent = (frame: FloraClientFfiFrame): void => {
    if (disposed) {
      return;
    }
    if (frame.kind === EVENT_KIND.commandCompleted) {
      handleCompletedEvent(frame);
      return;
    }
    if (
      frame.kind >= EVENT_KIND.fscpV2MaterialState &&
      frame.kind <= EVENT_KIND.fscpV2DeviceProof
    ) {
      handleResultEvent(frame);
    }
  };

  const removeListener = bridge.onEvent(handleEvent);
  let subscriptionId: number;
  try {
    subscriptionId = bridge.subscribe(V2_EVENT_KINDS);
  } catch (error) {
    removeListener();
    throw error;
  }

  const run = <T>(
    kind: FfiCommandKind,
    payload: unknown,
    resultKind: FfiEventKind,
  ): Promise<T> => {
    if (disposed) {
      return Promise.reject(
        new FscpV2BridgeError("cancelled", "flora-client-ffi: the v2 command layer was disposed"),
      );
    }
    let ticket: FloraClientFfiCommandTicket;
    try {
      ticket = bridge.command(kind, payload);
    } catch {
      return Promise.reject(
        new FscpV2BridgeError(
          "rejected",
          `flora-client-ffi: v2 command kind ${kind} could not be submitted`,
        ),
      );
    }
    if (ticket.status === FFI_STATUS.unsupportedKind) {
      return Promise.reject(
        new FscpV2BridgeError(
          "unsupported_kind",
          `flora-client-ffi: v2 command kind ${kind} is not supported by this build`,
          { ffiStatus: ticket.status },
        ),
      );
    }
    if (ticket.status !== FFI_STATUS.ok) {
      return Promise.reject(
        new FscpV2BridgeError(
          "rejected",
          `flora-client-ffi: v2 command kind ${kind} was refused with FFI status ${ticket.status}`,
          { ffiStatus: ticket.status },
        ),
      );
    }
    const requestId = ticket.requestId;
    return new Promise<T>((resolve, reject) => {
      const entry: Pending = {
        requestId,
        resultKind,
        resolve: (value) => resolve(value as T),
        reject,
        timer: null,
        settled: false,
      };
      pending.set(requestId, entry);
      entry.timer = setTimeout(() => {
        cancelBestEffort(requestId);
        fail(
          entry,
          new FscpV2BridgeError(
            "timeout",
            `flora-client-ffi: v2 command ${requestId} timed out after ${timeoutMs} ms`,
          ),
        );
      }, timeoutMs);
    });
  };

  return {
    ensureMaterial: (request) =>
      run(COMMAND_KIND.fscpV2MaterialEnsure, request, EVENT_KIND.fscpV2MaterialState),
    establishOutbound: (request) =>
      run(COMMAND_KIND.fscpV2EstablishOutbound, request, EVENT_KIND.fscpV2Session),
    establishInbound: (request) =>
      run(COMMAND_KIND.fscpV2EstablishInbound, request, EVENT_KIND.fscpV2Session),
    sendDm: (request) => run(COMMAND_KIND.fscpV2SendDm, request, EVENT_KIND.fscpV2Sent),
    receiveDm: (request) => run(COMMAND_KIND.fscpV2ReceiveDm, request, EVENT_KIND.fscpV2Received),
    receiveDmPreview: (request) =>
      run(COMMAND_KIND.fscpV2ReceiveDmPreview, request, EVENT_KIND.fscpV2ReceivedPreview),
    deviceBundles: (request) =>
      run(COMMAND_KIND.fscpV2DeviceBundles, request, EVENT_KIND.fscpV2Bundles),
    safetyNumber: (request) =>
      run(COMMAND_KIND.fscpV2SafetyNumber, request, EVENT_KIND.fscpV2SafetyNumber),
    sendRetry: (request) =>
      run(COMMAND_KIND.fscpV2SendRetry, request, EVENT_KIND.fscpV2SendRetry),
    signDeviceApproval: (request) =>
      run(COMMAND_KIND.fscpV2SignDeviceApproval, request, EVENT_KIND.fscpV2DeviceApproval),
    signDeviceProof: (request) =>
      run(COMMAND_KIND.fscpV2SignDeviceProof, request, EVENT_KIND.fscpV2DeviceProof),
    applyD2dEnvelope: (request) =>
      run(COMMAND_KIND.fscpV2ApplyD2dEnvelope, request, EVENT_KIND.fscpV2D2dApplied),
    bootstrapEpoch: (request) =>
      run(COMMAND_KIND.fscpV2BootstrapEpoch, request, EVENT_KIND.fscpV2BootstrapOutcome),
    bootstrapEpochWithPassword: (request) =>
      run(
        COMMAND_KIND.fscpV2BootstrapEpochWithPassword,
        request,
        EVENT_KIND.fscpV2BootstrapOutcome,
      ),
    restoreKeyBackup: (request) =>
      run(COMMAND_KIND.fscpV2RestoreKeyBackup, request, EVENT_KIND.fscpV2BackupOutcome),
    rotateKeyBackupPassphrase: (request) =>
      run(
        COMMAND_KIND.fscpV2RotateKeyBackupPassphrase,
        request,
        EVENT_KIND.fscpV2BackupOutcome,
      ),
    prepareD2dTarget: (request) =>
      run(
        COMMAND_KIND.fscpV2PrepareD2dTarget,
        request,
        EVENT_KIND.fscpV2D2dTargetPrepared,
      ),
    sendD2dRecovery: (request) =>
      run(
        COMMAND_KIND.fscpV2SendD2dRecovery,
        request,
        EVENT_KIND.fscpV2D2dEnvelopeBuilt,
      ),
    cancel: (requestId) => {
      cancelBestEffort(requestId);
      const entry = pending.get(requestId);
      if (entry !== undefined) {
        fail(
          entry,
          new FscpV2BridgeError("cancelled", `flora-client-ffi: v2 command ${requestId} was cancelled`),
        );
      }
    },
    dispose: () => {
      if (disposed) {
        return;
      }
      disposed = true;
      removeListener();
      try {
        bridge.unsubscribe(subscriptionId);
      } catch {
        // Teardown must not throw: the native module may already be gone with its runtime.
      }
      for (const entry of [...pending.values()]) {
        fail(
          entry,
          new FscpV2BridgeError("cancelled", "flora-client-ffi: the v2 command layer was disposed"),
        );
      }
      pending.clear();
    },
    pendingCount: () => pending.size,
  };
}
