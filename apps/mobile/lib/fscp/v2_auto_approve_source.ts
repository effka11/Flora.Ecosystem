/**
 * Mobile orchestrator for the v2 auto-approve source flow (FCS2 D2D, §3.4/§10.4).
 *
 * An active device of the account approves pending devices the server listed in
 * `autoApproveDeviceUuids` (fresh step-up consent) and posts a signed D2D recovery envelope for
 * each one without a user tap. It mirrors the web auto-approve orchestrator: reads the owner's
 * device registry, verifies this installation is active in the current primary epoch, resolves
 * each target bundle (signing and posting the approve record when absent), prepares the target
 * fingerprint, builds the envelope over the native FFI commands and posts it to `recover-key`.
 *
 * Never throws and never logs tokens, key material or envelope bodies. One failing device is
 * reported in the closed failure list and does not stop the remaining devices.
 *
 * Closed failure codes per target device:
 * - `target_not_found` — the target bundle route answered 404
 * - `target_malformed` — the target bundle read failed or answered a malformed body
 * - `malformed` — the target bundle lacks the key id or signing keys, or a command result shape is
 *   invalid
 * - `revoked` — the target bundle is revoked
 * - `approve_failed` — approve read, signing, POST or re-read failed
 * - `source_not_active` — this device's own bundle is missing, unreadable or not active
 * - `prepare_failed` — `prepareD2dTarget` threw or produced no usable fingerprint
 * - `prepare_mismatch` — `prepareD2dTarget` returned another device uuid or key id
 * - `send_failed` — recovery request id generation or `sendD2dRecovery` failed
 * - `post_failed` — the `recover-key` POST failed or threw
 * - `unexpected` — any unclassified error in the per-device path
 */

import { createFscpV2Commands, floraClientFfi } from "flora-client-ffi";
import type {
  FscpV2D2dEnvelopeBuiltDto,
  FscpV2D2dTargetPreparedDto,
  FscpV2DeviceApprovalDto,
  FscpV2PrepareD2dTargetRequest,
} from "../../modules/flora_client_ffi/src/bridge";
import type { FscpV2Commands } from "../../modules/flora_client_ffi/src/v2";
import { floraNewUuidV4 } from "../flora_uuid";
import { getOrCreateStoredV2DeviceUuid } from "./v2_device_identity";
import {
  getV2DeviceApprovalV2,
  getUserDevicesV2,
  listV2PendingDevicesV2,
  postV2ApproveDeviceV2,
  postV2RecoveryEnvelopeV2,
  type V2D2dSourceFetch,
  type V2DeviceApprovalReadV2,
} from "./v2_d2d_source_api";
import { getV2DeviceBundle, type V2DeviceBundleRead } from "./v2_recovery_api";

/** Background polling cadence mirroring the web auto-approve cadence. */
export const V2_AUTO_APPROVE_INTERVAL_MS = 20_000;

/** Closed failure vocabulary of one target device auto-approve attempt. */
export const V2_AUTO_APPROVE_SOURCE_FAILURE_CODES = Object.freeze({
  targetNotFound: "target_not_found",
  targetMalformed: "target_malformed",
  malformed: "malformed",
  revoked: "revoked",
  approveFailed: "approve_failed",
  sourceNotActive: "source_not_active",
  prepareFailed: "prepare_failed",
  prepareMismatch: "prepare_mismatch",
  sendFailed: "send_failed",
  postFailed: "post_failed",
  unexpected: "unexpected",
} as const);

/** One device that could not be auto-approved; `code` is the closed failure code or null. */
export type V2AutoApproveSourceFailure = Readonly<{ deviceUuid: string; code: string | null }>;

/** Closed outcome of one pass: approved target uuids and per-device failures. */
export type V2AutoApproveSourceResult = Readonly<{
  approved: string[];
  failed: V2AutoApproveSourceFailure[];
}>;

type AutoApproveSourceCommands = Pick<
  FscpV2Commands,
  "signDeviceApproval" | "prepareD2dTarget" | "sendD2dRecovery"
>;

/** Injectable seams; production uses the lazy command singleton, stored device id and `authFetch`. */
export type V2AutoApproveSourceDeps = Readonly<{
  fetchImpl?: V2D2dSourceFetch;
  commands?: AutoApproveSourceCommands;
  getOwnDeviceUuid?: () => string;
  newRecoveryRequestId?: () => string;
  newUuid?: () => string;
}>;

let defaultCommands: AutoApproveSourceCommands | null = null;

function resolveCommands(commands: AutoApproveSourceCommands | undefined): AutoApproveSourceCommands {
  if (commands !== undefined) return commands;
  if (defaultCommands === null) {
    defaultCommands = createFscpV2Commands(floraClientFfi);
  }
  return defaultCommands;
}

type TargetOutcome = Readonly<{ ok: true }> | Readonly<{ ok: false; code: string }>;

type AutoApproveTargetParams = Readonly<{
  owner: string;
  keyEpochId: string;
  ownDeviceUuid: string;
  targetDeviceUuid: string;
  fetchImpl: V2D2dSourceFetch | undefined;
  commands: AutoApproveSourceCommands;
  generateRecoveryRequestId: () => string;
}>;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNonBlankString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

function nonBlankString(value: unknown): string | null {
  return typeof value === "string" && value.trim().length > 0 ? value.trim() : null;
}

/** IDs compare case-insensitively, matching the native UUID canonicalization. */
function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

function failedTarget(code: string): TargetOutcome {
  return { ok: false, code };
}

function emptyResult(): V2AutoApproveSourceResult {
  return { approved: [], failed: [] };
}

async function autoApproveTarget(params: AutoApproveTargetParams): Promise<TargetOutcome> {
  const { owner, keyEpochId, ownDeviceUuid, targetDeviceUuid, fetchImpl, commands } = params;

  let targetRead: V2DeviceBundleRead;
  try {
    targetRead = await getV2DeviceBundle({ keyEpochId, deviceUuid: targetDeviceUuid }, fetchImpl);
  } catch {
    return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.targetMalformed);
  }
  if (!targetRead.ok) {
    return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.targetMalformed);
  }
  if (!targetRead.found) {
    return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.targetNotFound);
  }
  if (targetRead.status === "revoked") {
    return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.revoked);
  }
  const targetStatus = targetRead.status;
  const targetBundle = targetRead.bundle;
  const targetDeviceKeyId = nonBlankString(targetBundle.deviceKeyId);
  if (targetDeviceKeyId === null) {
    return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.malformed);
  }

  let trustedDeviceApprovalToken: string | null = null;
  let approveRecord: Record<string, unknown> | null = null;
  let approverBundle: Record<string, unknown> | null = null;
  let approverStatus: "active" | null = null;

  if (targetStatus === "pending") {
    let approvalRead: V2DeviceApprovalReadV2;
    try {
      approvalRead = await getV2DeviceApprovalV2(targetDeviceUuid, fetchImpl);
    } catch {
      return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.approveFailed);
    }
    if (!approvalRead.ok) {
      return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.approveFailed);
    }

    if (!approvalRead.found) {
      const signingEd25519 = nonBlankString(targetBundle.signingEd25519PublicKeyBase64Url);
      const signingMlDsa65 = nonBlankString(targetBundle.signingMlDsa65PublicKeyBase64Url);
      if (signingEd25519 === null || signingMlDsa65 === null) {
        return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.malformed);
      }

      let approval: FscpV2DeviceApprovalDto;
      try {
        approval = await commands.signDeviceApproval({
          ownerUserUuid: owner,
          approvingDeviceUuid: ownDeviceUuid,
          approvingDeviceStatus: "active",
          keyEpochId,
          newDeviceUuid: targetDeviceUuid,
          newDeviceKeyId: targetDeviceKeyId,
          newDeviceSigningEd25519PublicKeyBase64Url: signingEd25519,
          newDeviceSigningMlDsa65PublicKeyBase64Url: signingMlDsa65,
        });
      } catch {
        return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.approveFailed);
      }
      if (
        !isRecord(approval) ||
        !isNonBlankString(approval.approvingDeviceUuid) ||
        !isNonBlankString(approval.approvalSignatureBase64Url) ||
        !isNonBlankString(approval.approvalMlDsa65SignatureBase64Url)
      ) {
        return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.malformed);
      }

      let approveResponse;
      try {
        approveResponse = await postV2ApproveDeviceV2(
          {
            keyEpochId,
            deviceUuid: targetDeviceUuid,
            body: {
              approvingDeviceUuid: approval.approvingDeviceUuid,
              approvalSignatureBase64Url: approval.approvalSignatureBase64Url,
              approvalMlDsa65SignatureBase64Url: approval.approvalMlDsa65SignatureBase64Url,
              newDeviceKeyId: targetDeviceKeyId,
              newDeviceSigningEd25519PublicKeyBase64Url: signingEd25519,
              newDeviceSigningMlDsa65PublicKeyBase64Url: signingMlDsa65,
            },
          },
          fetchImpl,
        );
      } catch {
        return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.approveFailed);
      }
      if (!approveResponse.ok) {
        return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.approveFailed);
      }
      trustedDeviceApprovalToken = approveResponse.trustedDeviceApprovalToken;

      try {
        approvalRead = await getV2DeviceApprovalV2(targetDeviceUuid, fetchImpl);
      } catch {
        return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.approveFailed);
      }
    }

    if (!approvalRead.ok) {
      return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.approveFailed);
    }
    if (!approvalRead.found) {
      return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.approveFailed);
    }
    approveRecord = { ...approvalRead.record };

    let ownBundleRead: V2DeviceBundleRead;
    try {
      ownBundleRead = await getV2DeviceBundle({ keyEpochId, deviceUuid: ownDeviceUuid }, fetchImpl);
    } catch {
      return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.sourceNotActive);
    }
    if (!ownBundleRead.ok) {
      return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.sourceNotActive);
    }
    if (!ownBundleRead.found) {
      return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.sourceNotActive);
    }
    if (ownBundleRead.status !== "active") {
      return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.sourceNotActive);
    }
    approverBundle = ownBundleRead.bundle;
    approverStatus = "active";
  }

  const targetRequest: FscpV2PrepareD2dTargetRequest = {
    userUuid: owner,
    keyEpochId,
    targetDeviceUuid,
    targetDeviceKeyId,
    targetBundle,
    targetStatus,
    approveRecord,
    approverBundle,
    approverStatus,
  };

  let prepared: FscpV2D2dTargetPreparedDto;
  try {
    prepared = await commands.prepareD2dTarget(targetRequest);
  } catch {
    return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.prepareFailed);
  }
  if (
    !isNonBlankString(prepared.deviceUuid) ||
    !isNonBlankString(prepared.deviceKeyId) ||
    !isNonBlankString(prepared.fingerprintHex)
  ) {
    return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.malformed);
  }
  if (
    normalizeId(prepared.deviceUuid) !== normalizeId(targetDeviceUuid) ||
    normalizeId(prepared.deviceKeyId) !== normalizeId(targetDeviceKeyId)
  ) {
    return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.prepareMismatch);
  }

  let recoveryRequestId: string;
  try {
    recoveryRequestId = params.generateRecoveryRequestId().trim();
  } catch {
    return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.sendFailed);
  }
  if (recoveryRequestId.length === 0) {
    return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.sendFailed);
  }

  let sent: FscpV2D2dEnvelopeBuiltDto;
  try {
    sent = await commands.sendD2dRecovery({
      ...targetRequest,
      ownerUserUuid: owner,
      recoveryRequestId,
      confirmationHex: prepared.fingerprintHex,
    });
  } catch {
    return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.sendFailed);
  }
  if (
    !isNonBlankString(sent.recoveryRequestId) ||
    !isRecord(sent.envelope)
  ) {
    return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.malformed);
  }

  let posted;
  try {
    posted = await postV2RecoveryEnvelopeV2(
      {
        keyEpochId,
        deviceUuid: targetDeviceUuid,
        envelope: sent.envelope,
        trustedDeviceApprovalToken,
      },
      fetchImpl,
    );
  } catch {
    return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.postFailed);
  }
  if (!posted.ok) {
    return failedTarget(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.postFailed);
  }
  return { ok: true };
}

/**
 * Auto-approve every pending v2 device the server listed in `autoApproveDeviceUuids`.
 *
 * Returns an empty result without side effects for a blank owner, an account without a primary
 * epoch, a device that is not active in that epoch or an empty eligible list. Never throws; a
 * failing device is reported per device while the remaining devices still run.
 */
export async function autoApprovePendingV2DevicesForOwner(
  ownerUserUuid: string,
  deps: V2AutoApproveSourceDeps = {},
): Promise<V2AutoApproveSourceResult> {
  try {
    const owner = typeof ownerUserUuid === "string" ? ownerUserUuid.trim() : "";
    if (owner.length === 0) return emptyResult();

    let userDevices;
    try {
      userDevices = await getUserDevicesV2(owner, deps.fetchImpl);
    } catch {
      return emptyResult();
    }
    if (!userDevices.ok) return emptyResult();
    if (userDevices.primaryKeyEpochId === null) return emptyResult();
    const keyEpochId = userDevices.primaryKeyEpochId.trim();
    if (keyEpochId.length === 0) return emptyResult();

    let ownDeviceUuid: string;
    try {
      const readOwnDeviceUuid = deps.getOwnDeviceUuid ?? getOrCreateStoredV2DeviceUuid;
      const raw = readOwnDeviceUuid();
      ownDeviceUuid = typeof raw === "string" ? raw.trim() : "";
    } catch {
      return emptyResult();
    }
    if (ownDeviceUuid.length === 0) return emptyResult();
    const ownNormalized = normalizeId(ownDeviceUuid);
    const ownDeviceActive = userDevices.devices.some(
      (device) => normalizeId(device.deviceUuid) === ownNormalized,
    );
    if (!ownDeviceActive) return emptyResult();

    let pending;
    try {
      pending = await listV2PendingDevicesV2(keyEpochId, deps.fetchImpl);
    } catch {
      return emptyResult();
    }
    if (!pending.ok) return emptyResult();

    const eligible: string[] = [];
    const seen = new Set<string>();
    for (const rawDeviceUuid of pending.autoApproveDeviceUuids) {
      if (typeof rawDeviceUuid !== "string") continue;
      const deviceUuid = rawDeviceUuid.trim();
      const normalized = normalizeId(deviceUuid);
      if (normalized.length === 0 || normalized === ownNormalized || seen.has(normalized)) continue;
      seen.add(normalized);
      eligible.push(deviceUuid);
    }
    if (eligible.length === 0) return emptyResult();

    const commands = resolveCommands(deps.commands);
    const generateRecoveryRequestId = (): string => {
      if (deps.newRecoveryRequestId !== undefined) {
        const id = deps.newRecoveryRequestId();
        if (isNonBlankString(id)) return id;
      }
      const fallback = deps.newUuid ?? floraNewUuidV4;
      return fallback();
    };

    const approved: string[] = [];
    const failed: V2AutoApproveSourceFailure[] = [];
    for (const targetDeviceUuid of eligible) {
      try {
        const outcome = await autoApproveTarget({
          owner,
          keyEpochId,
          ownDeviceUuid,
          targetDeviceUuid,
          fetchImpl: deps.fetchImpl,
          commands,
          generateRecoveryRequestId,
        });
        if (outcome.ok) {
          approved.push(targetDeviceUuid);
        } else {
          failed.push({ deviceUuid: targetDeviceUuid, code: outcome.code });
        }
      } catch {
        failed.push({
          deviceUuid: targetDeviceUuid,
          code: V2_AUTO_APPROVE_SOURCE_FAILURE_CODES.unexpected,
        });
      }
    }
    return { approved, failed };
  } catch {
    return emptyResult();
  }
}
