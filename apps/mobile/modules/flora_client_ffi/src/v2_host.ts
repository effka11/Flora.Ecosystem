/**
 * Portable host facade over `createFscpV2Commands`.
 *
 * Turns UI text into exactly one `fscp.v2.sendDm` command, reads `fscp.v2.receiveDm` /
 * `fscp.v2.receivePreview` results and exposes the public pending/active §3.2 device bundles:
 * §6.2 text-only plaintext assembly, the per-owner directed-session cache (sessionId plus the
 * first-message handshake), canonical recipient order/dedupe and the send choreography.
 *
 * No HTTP, no persistence and no Expo/React Native import, so the layer runs in node vitest and
 * inside Hermes. The kernel pads the plaintext and the native send writes the exact-wire outbox
 * record itself, so the host neither pads nor persists; the sender envelope bundle is resolved
 * natively from stored material when a handshake is announced.
 */

import type {
  FscpV2ApplyD2dEnvelopeRequest,
  FscpV2BackupOutcomeDto,
  FscpV2D2dAppliedDto,
  FscpV2DeviceApprovalDto,
  FscpV2DeviceBundlesDto,
  FscpV2DeviceProofDto,
  FscpV2DeviceRefDto,
  FscpV2MaterialEnsureRequest,
  FscpV2MaterialStateDto,
  FscpV2ReceiveDmRequest,
  FscpV2ReceiveIdentityVerdict,
  FscpV2ReceivedDto,
  FscpV2RestoreKeyBackupRequest,
  FscpV2RotateKeyBackupPassphraseRequest,
  FscpV2SafetyIdentityDto,
  FscpV2SafetyNumberDto,
  FscpV2SafetyNumberRequest,
  FscpV2SendDmRequest,
  FscpV2SendRetryDto,
  FscpV2SendRetryRequest,
  FscpV2SendRecipientDto,
  FscpV2SignDeviceApprovalRequest,
  FscpV2SignDeviceProofRequest,
} from "./bridge";
import type { FscpV2Commands } from "./v2";

/** One recipient device to advance with its verified bundle and optional pre-key lease. */
export type FscpV2HostRecipientPlan = Readonly<{
  userUuid: string;
  deviceUuid: string;
  deviceKeyId: string;
  /** Verified active bundle of the recipient device as JSON text. */
  bundleJson: string;
  /** Pre-key lease id, or null for the signed-pre-key fallback. */
  oneTimePreKeyId: string | null;
}>;

/** Everything the UI knows about a text DM before the host composes it. */
export type FscpV2HostSendTextParams = Readonly<{
  ownerUserUuid: string;
  conversationUuid: string;
  keyEpochId: string;
  senderDeviceUuid: string;
  senderDevices: readonly FscpV2DeviceRefDto[];
  receiverDevices: readonly FscpV2DeviceRefDto[];
  /** Final recipient plan; the caller has already prepared any §6.3 self-copy entries. */
  recipients: readonly FscpV2HostRecipientPlan[];
  text: string;
  /** UTC ISO-8601 with milliseconds, supplied by the caller. */
  clientCreatedAt: string;
  /** Caller-supplied message id (uuid v7 in the UI). */
  messageUuid: string;
  /** Caller-supplied message key id. */
  messageKeyId: string;
  replyTo?: Readonly<{ messageUuid: string; authorDisplayName: string; preview: string }>;
}>;

/** The kernel-built wire and the message id it was sealed under. */
export type FscpV2HostSent = Readonly<{ messageUuid: string; wire: string }>;

/**
 * One inbound verdict: plaintext only for opened/stored.
 *
 * `senderIdentity` and `identityVerdict` mirror the kernel verdict: non-null only for an opened
 * envelope that carried a `senderDeviceKeyBundle`; every other verdict carries null for both.
 */
export type FscpV2HostReceiveResult =
  | Readonly<{
      outcome: "opened" | "stored";
      plaintext: Record<string, unknown>;
      rejection: null;
      senderIdentity: FscpV2SafetyIdentityDto | null;
      identityVerdict: FscpV2ReceiveIdentityVerdict | null;
    }>
  | Readonly<{
      outcome: "dropped";
      plaintext: null;
      rejection: null;
      senderIdentity: FscpV2SafetyIdentityDto | null;
      identityVerdict: FscpV2ReceiveIdentityVerdict | null;
    }>
  | Readonly<{
      outcome: "rejected";
      plaintext: null;
      rejection: string | null;
      senderIdentity: FscpV2SafetyIdentityDto | null;
      identityVerdict: FscpV2ReceiveIdentityVerdict | null;
    }>;

/** Typed failure of the portable host facade; raised before any bridge call or on a bad verdict. */
export class FscpV2HostError extends Error {
  readonly code: "malformed";

  constructor(message: string) {
    super(message);
    this.name = "FscpV2HostError";
    this.code = "malformed";
  }
}

/** Portable host surface over the correlated v2 commands. */
export type FscpV2Host = {
  ensureMaterial(request: FscpV2MaterialEnsureRequest): Promise<FscpV2MaterialStateDto>;
  sendText(params: FscpV2HostSendTextParams): Promise<FscpV2HostSent>;
  receiveDm(request: FscpV2ReceiveDmRequest): Promise<FscpV2HostReceiveResult>;
  receiveDmPreview(request: FscpV2ReceiveDmRequest): Promise<FscpV2HostReceiveResult>;
  deviceBundles(ownerUserUuid: string): Promise<FscpV2DeviceBundlesDto>;
  safetyNumber(request: FscpV2SafetyNumberRequest): Promise<FscpV2SafetyNumberDto>;
  sendRetry(request: FscpV2SendRetryRequest): Promise<FscpV2SendRetryDto>;
  signDeviceApproval(request: FscpV2SignDeviceApprovalRequest): Promise<FscpV2DeviceApprovalDto>;
  signDeviceProof(request: FscpV2SignDeviceProofRequest): Promise<FscpV2DeviceProofDto>;
  applyD2dEnvelope(request: FscpV2ApplyD2dEnvelopeRequest): Promise<FscpV2D2dAppliedDto>;
  restoreKeyBackup(request: FscpV2RestoreKeyBackupRequest): Promise<FscpV2BackupOutcomeDto>;
  rotateKeyBackupPassphrase(
    request: FscpV2RotateKeyBackupPassphraseRequest,
  ): Promise<FscpV2BackupOutcomeDto>;
  forgetSessions(ownerUserUuid?: string): void;
};

/** NUL cannot occur in a UUID, so the composed cache key is unambiguous. */
const SESSION_CACHE_SEPARATOR = "\u0000";

function malformed(detail: string): FscpV2HostError {
  return new FscpV2HostError(`flora-client-ffi: ${detail}`);
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function requireNonBlankString(value: unknown, field: string): void {
  if (typeof value !== "string" || value.trim().length === 0) {
    throw malformed(`send params require a non-empty ${field}`);
  }
}

function requireStringValue(value: unknown, field: string): void {
  if (typeof value !== "string") {
    throw malformed(`send params require a string ${field}`);
  }
}

/** IDs compare case-insensitively; normalization is for keys and order only, not for DTOs. */
function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

function sessionCacheKey(ownerNorm: string, deviceKeyIdNorm: string): string {
  return `${ownerNorm}${SESSION_CACHE_SEPARATOR}${deviceKeyIdNorm}`;
}

/** A validated plan with its normalized pair and cache identity. */
type CanonicalRecipient = Readonly<{
  plan: FscpV2HostRecipientPlan;
  userUuid: string;
  deviceUuid: string;
  deviceKeyId: string;
}>;

/**
 * Put plans into the canonical `(userUuid, deviceUuid)` order and drop repeated pairs.
 *
 * The kernel rejects both an unsorted list and a repeated pair as `malformed` (§7 step 8), so the
 * facade owns the ordering. Normalized UUID strings compare bytewise in the same order as the
 * kernel's `Uuid`; a repeated pair keeps its first plan, including the caller's original values.
 */
function canonicalRecipients(
  plans: readonly FscpV2HostRecipientPlan[],
): CanonicalRecipient[] {
  const byIdentity = new Map<string, CanonicalRecipient>();
  for (const plan of plans) {
    const userUuid = normalizeId(plan.userUuid);
    const deviceUuid = normalizeId(plan.deviceUuid);
    const identity = `${userUuid}${SESSION_CACHE_SEPARATOR}${deviceUuid}`;
    if (byIdentity.has(identity)) {
      continue;
    }
    byIdentity.set(identity, {
      plan,
      userUuid,
      deviceUuid,
      deviceKeyId: normalizeId(plan.deviceKeyId),
    });
  }
  return [...byIdentity.values()].sort((a, b) => {
    if (a.userUuid !== b.userUuid) {
      return a.userUuid < b.userUuid ? -1 : 1;
    }
    if (a.deviceUuid !== b.deviceUuid) {
      return a.deviceUuid < b.deviceUuid ? -1 : 1;
    }
    return 0;
  });
}

/**
 * Validate everything that would otherwise reach the bridge or the outbox.
 *
 * Runs before any command, so a bad id or a missing field fails as {@link FscpV2HostError} with
 * no side effect. `text` may be empty (the §6.2 limit is on the block list, not the body), but it
 * must be a string; `replyTo` is validated only when present.
 */
function validateSendTextParams(params: FscpV2HostSendTextParams): void {
  requireNonBlankString(params.ownerUserUuid, "ownerUserUuid");
  requireNonBlankString(params.conversationUuid, "conversationUuid");
  requireNonBlankString(params.keyEpochId, "keyEpochId");
  requireNonBlankString(params.senderDeviceUuid, "senderDeviceUuid");
  requireStringValue(params.text, "text");
  requireNonBlankString(params.clientCreatedAt, "clientCreatedAt");
  requireNonBlankString(params.messageUuid, "messageUuid");
  requireNonBlankString(params.messageKeyId, "messageKeyId");

  if (!Array.isArray(params.senderDevices) || !Array.isArray(params.receiverDevices)) {
    throw malformed("send params require senderDevices and receiverDevices arrays");
  }
  if (!Array.isArray(params.recipients)) {
    throw malformed("send params require a recipients array");
  }
  params.recipients.forEach((plan, index) => {
    if (!isRecord(plan)) {
      throw malformed(`send params recipient ${index} is not an object`);
    }
    requireNonBlankString(plan.userUuid, `recipients[${index}].userUuid`);
    requireNonBlankString(plan.deviceUuid, `recipients[${index}].deviceUuid`);
    requireNonBlankString(plan.deviceKeyId, `recipients[${index}].deviceKeyId`);
    requireNonBlankString(plan.bundleJson, `recipients[${index}].bundleJson`);
  });

  if (params.replyTo !== undefined) {
    if (!isRecord(params.replyTo)) {
      throw malformed("send params replyTo is not an object");
    }
    requireNonBlankString(params.replyTo.messageUuid, "replyTo.messageUuid");
    requireNonBlankString(params.replyTo.authorDisplayName, "replyTo.authorDisplayName");
    requireNonBlankString(params.replyTo.preview, "replyTo.preview");
  }
}

/**
 * Build the exact §6.2 text root.
 *
 * `replyTo` is present only when the caller supplied one: v2 rejects `null` there. Padding stays
 * with the kernel (`padPlaintextJsonV2`), and franking stays disabled with an explicit `null`.
 */
function buildTextPlaintext(
  params: FscpV2HostSendTextParams,
): Record<string, unknown> {
  const plaintext: Record<string, unknown> = {
    type: "blocks",
    version: 2,
    blocks: [{ kind: "text", body: params.text }],
    clientCreatedAt: params.clientCreatedAt,
    frankingKeyBase64Url: null,
  };
  if (params.replyTo !== undefined) {
    plaintext.replyTo = {
      messageUuid: params.replyTo.messageUuid,
      authorDisplayName: params.replyTo.authorDisplayName,
      preview: params.replyTo.preview,
    };
  }
  return plaintext;
}

/** Parse the decrypted §6.2 plaintext; opened/stored must carry a JSON object. */
function parseReceivedPlaintext(plaintextJson: string | null): Record<string, unknown> {
  if (plaintextJson === null) {
    throw malformed("an opened/stored receive result has no plaintext");
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(plaintextJson);
  } catch {
    throw malformed("received plaintext is not valid JSON");
  }
  if (!isRecord(parsed)) {
    throw malformed("received plaintext is not a JSON object");
  }
  return parsed;
}

/**
 * Bind the host facade to the correlated command layer.
 *
 * The directed-session cache is per host instance and keyed by the normalized owner plus the
 * recipient `deviceKeyId`. A session is cached only after a successful establish, and it is
 * cached before the next recipient is resolved, so a later failure keeps earlier sessions. A send
 * whose recipients are all cached announces no handshake and passes `senderDeviceKeyBundle: null`;
 * the fresh handshake comes back in the `fscp.v2.session` DTO.
 */
export function createFscpV2Host(commands: FscpV2Commands): FscpV2Host {
  const sessions = new Map<string, string>();

  const resolveRecipients = async (
    params: FscpV2HostSendTextParams,
  ): Promise<FscpV2SendRecipientDto[]> => {
    const ownerNorm = normalizeId(params.ownerUserUuid);
    const recipients: FscpV2SendRecipientDto[] = [];

    for (const recipient of canonicalRecipients(params.recipients)) {
      const cacheKey = sessionCacheKey(ownerNorm, recipient.deviceKeyId);
      const knownSessionId = sessions.get(cacheKey);

      if (knownSessionId !== undefined) {
        recipients.push({
          deviceUuid: recipient.plan.deviceUuid,
          handshake: null,
          recipientDeviceKeyId: recipient.plan.deviceKeyId,
          sessionId: knownSessionId,
          userUuid: recipient.plan.userUuid,
        });
        continue;
      }

      // A failed establish propagates unchanged and leaves no cache entry, so a retry establishes
      // the same recipient again instead of sending against a session that was never stored.
      const established = await commands.establishOutbound({
        ownerUserUuid: params.ownerUserUuid,
        recipientDeviceBundleJson: recipient.plan.bundleJson,
        recipientOneTimePreKeyId: recipient.plan.oneTimePreKeyId,
      });
      sessions.set(cacheKey, established.sessionId);

      recipients.push({
        deviceUuid: recipient.plan.deviceUuid,
        handshake: established.handshake,
        recipientDeviceKeyId: recipient.plan.deviceKeyId,
        sessionId: established.sessionId,
        userUuid: recipient.plan.userUuid,
      });
    }

    return recipients;
  };

  const sendText = async (
    params: FscpV2HostSendTextParams,
  ): Promise<FscpV2HostSent> => {
    validateSendTextParams(params);
    const recipients = await resolveRecipients(params);

    const request: FscpV2SendDmRequest = {
      conversationUuid: params.conversationUuid,
      createdAt: params.clientCreatedAt,
      frankTagBase64Url: null,
      keyEpochId: params.keyEpochId,
      messageKeyId: params.messageKeyId,
      messageUuid: params.messageUuid,
      ownerUserUuid: params.ownerUserUuid,
      plaintext: buildTextPlaintext(params),
      receiverDevices: [...params.receiverDevices],
      recipients,
      senderDeviceKeyBundle: null,
      senderDeviceUuid: params.senderDeviceUuid,
      senderDevices: [...params.senderDevices],
      senderOtherEpochDevices: [],
      senderUserUuid: params.ownerUserUuid,
    };

    const sent = await commands.sendDm(request);
    return { messageUuid: sent.messageUuid, wire: sent.wire };
  };

  /**
   * Map one kernel receive verdict to the host result; both the durable receive and the preview
   * receive share this contract, so neither can drift from the other.
   */
  const mapReceiveResult = (received: FscpV2ReceivedDto): FscpV2HostReceiveResult => {
    switch (received.outcome) {
      case "opened":
      case "stored":
        return {
          outcome: received.outcome,
          plaintext: parseReceivedPlaintext(received.plaintextJson),
          rejection: null,
          senderIdentity: received.senderIdentity,
          identityVerdict: received.identityVerdict,
        };
      case "dropped":
        return {
          outcome: "dropped",
          plaintext: null,
          rejection: null,
          senderIdentity: received.senderIdentity,
          identityVerdict: received.identityVerdict,
        };
      case "rejected":
        return {
          outcome: "rejected",
          plaintext: null,
          rejection: received.rejection,
          senderIdentity: received.senderIdentity,
          identityVerdict: received.identityVerdict,
        };
      default: {
        const unexpected: never = received.outcome;
        throw malformed(`receive result carries an unknown outcome: ${String(unexpected)}`);
      }
    }
  };

  const receiveDm = async (
    request: FscpV2ReceiveDmRequest,
  ): Promise<FscpV2HostReceiveResult> => mapReceiveResult(await commands.receiveDm(request));

  const receiveDmPreview = async (
    request: FscpV2ReceiveDmRequest,
  ): Promise<FscpV2HostReceiveResult> => mapReceiveResult(await commands.receiveDmPreview(request));

  const deviceBundles = async (ownerUserUuid: string): Promise<FscpV2DeviceBundlesDto> => {
    if (typeof ownerUserUuid !== "string" || ownerUserUuid.trim().length === 0) {
      throw malformed("deviceBundles requires a non-empty ownerUserUuid");
    }
    return commands.deviceBundles({ ownerUserUuid });
  };

  const signDeviceApproval = async (
    request: FscpV2SignDeviceApprovalRequest,
  ): Promise<FscpV2DeviceApprovalDto> => {
    if (typeof request.ownerUserUuid !== "string" || request.ownerUserUuid.trim().length === 0) {
      throw malformed("signDeviceApproval requires a non-empty ownerUserUuid");
    }
    return commands.signDeviceApproval(request);
  };

  const signDeviceProof = async (
    request: FscpV2SignDeviceProofRequest,
  ): Promise<FscpV2DeviceProofDto> => {
    if (typeof request.ownerUserUuid !== "string" || request.ownerUserUuid.trim().length === 0) {
      throw malformed("signDeviceProof requires a non-empty ownerUserUuid");
    }
    if (typeof request.method !== "string" || request.method.trim().length === 0) {
      throw malformed("signDeviceProof requires a non-empty method");
    }
    if (typeof request.pathAndQuery !== "string" || request.pathAndQuery.length === 0) {
      throw malformed("signDeviceProof requires a non-empty pathAndQuery");
    }
    return commands.signDeviceProof(request);
  };

  const applyD2dEnvelope = async (
    request: FscpV2ApplyD2dEnvelopeRequest,
  ): Promise<FscpV2D2dAppliedDto> => {
    if (typeof request.ownerUserUuid !== "string" || request.ownerUserUuid.trim().length === 0) {
      throw malformed("applyD2dEnvelope requires a non-empty ownerUserUuid");
    }
    return commands.applyD2dEnvelope(request);
  };

  const restoreKeyBackup = async (
    request: FscpV2RestoreKeyBackupRequest,
  ): Promise<FscpV2BackupOutcomeDto> => {
    if (typeof request.ownerUserUuid !== "string" || request.ownerUserUuid.trim().length === 0) {
      throw malformed("restoreKeyBackup requires a non-empty ownerUserUuid");
    }
    return commands.restoreKeyBackup(request);
  };

  const rotateKeyBackupPassphrase = async (
    request: FscpV2RotateKeyBackupPassphraseRequest,
  ): Promise<FscpV2BackupOutcomeDto> => {
    if (typeof request.ownerUserUuid !== "string" || request.ownerUserUuid.trim().length === 0) {
      throw malformed("rotateKeyBackupPassphrase requires a non-empty ownerUserUuid");
    }
    return commands.rotateKeyBackupPassphrase(request);
  };

  const forgetSessions = (ownerUserUuid?: string): void => {
    if (ownerUserUuid === undefined) {
      sessions.clear();
      return;
    }
    const ownerNorm = normalizeId(ownerUserUuid);
    if (ownerNorm.length === 0) {
      return;
    }
    const prefix = `${ownerNorm}${SESSION_CACHE_SEPARATOR}`;
    for (const key of sessions.keys()) {
      if (key.startsWith(prefix)) {
        sessions.delete(key);
      }
    }
  };

  return {
    ensureMaterial: (request) => commands.ensureMaterial(request),
    sendText,
    receiveDm,
    receiveDmPreview,
    deviceBundles,
    safetyNumber: (request) => commands.safetyNumber(request),
    sendRetry: (request) => commands.sendRetry(request),
    signDeviceApproval,
    signDeviceProof,
    applyD2dEnvelope,
    restoreKeyBackup,
    rotateKeyBackupPassphrase,
    forgetSessions,
  };
}
