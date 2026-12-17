/**
 * Portable web orchestrator of the FCS-2 v2 device-to-device recovery source flow
 * (`fscp_v2.md` §3.4/§10.4).
 *
 * Reads the owner's device registry, verifies that this browser is an active source device in the
 * current primary epoch and still holds facade material, resolves the target bundle (approving a
 * pending target through the wasm facade and the server when no approve record exists yet), then
 * runs the two-phase target preparation: `prepareD2dTarget` yields the fingerprint, the caller must
 * explicitly confirm it, and only then `sendD2dRecovery` builds the signed envelope and the adapter
 * POSTs it to `recover-key`.
 *
 * This module owns no crypto and never holds a private key or logs a token: every signature and
 * envelope stays behind `@flora/client-core/fscp/v2`; HTTP and strict parsing stay in
 * `messaging_d2d_v2_api.ts`. Every failure is mapped onto the closed result union and never thrown.
 */

import { isApiRequestError } from "@flora/client-core/api";
import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2ApproveDeviceRequestDto,
  type FscpV2D2dTargetPrepared,
  type FscpV2D2dTargetRequest,
  type FscpV2Facade,
} from "@flora/client-core/fscp/v2";
import {
  getV2DeviceApprovalV2,
  getV2DeviceBundleV2,
  listV2PendingDevicesV2,
  postV2ApproveDeviceV2,
  postV2RecoveryEnvelopeV2,
  type V2DeviceApprovalReadV2,
  type V2DeviceBundleReadV2,
} from "../messaging_d2d_v2_api";
import { getUserDevicesV2, type E2eV2Fetch, type UserDeviceRefV2 } from "../messaging_e2e_v2_api";
import { getOrCreateV2DeviceUuid } from "./v2_device_identity";
import { getV2Facade } from "./v2_facade";

/** Pending v2 devices of the owner's current primary epoch. */
export type V2PendingDevicesForOwner = Readonly<{
  primaryKeyEpochId: string | null;
  devices: readonly UserDeviceRefV2[];
  autoApproveDeviceUuids: readonly string[];
}>;

/** Everything one source-side recovery needs: owner, epoch and pending target device. */
export type V2RecoverPendingParams = Readonly<{
  ownerUserUuid: string;
  keyEpochId: string;
  targetDeviceUuid: string;
}>;

/** Fingerprint the user must confirm on the source device before the envelope is built. */
export type V2RecoverFingerprint = Readonly<{
  deviceUuid: string;
  deviceKeyId: string;
  fingerprintHex: string;
}>;

/** Closed progress stage of one failed recovery attempt. */
export type V2RecoverPendingStage =
  | "params"
  | "material"
  | "source"
  | "target"
  | "approve"
  | "prepare"
  | "confirm"
  | "send"
  | "post"
  | "unexpected";

/** Terminal verdict of one source-side recovery attempt. */
export type V2RecoverPendingResult =
  | Readonly<{
      kind: "sent";
      recoveryRequestId: string;
      expiresAt: string;
      targetDeviceUuid: string;
    }>
  | Readonly<{ kind: "cancelled"; targetDeviceUuid: string }>
  | Readonly<{
      kind: "failed";
      stage: V2RecoverPendingStage;
      status?: number;
      code: string | null;
    }>;

/** Injectable seams; production uses the live facade, browser device id and `authorizedFetch`. */
export type V2RecoverPendingDeps = Readonly<{
  fetchImpl?: E2eV2Fetch;
  getFacade?: (ownerUserUuid: string) => Promise<FscpV2Facade>;
  getOwnDeviceUuid?: () => string;
  newRecoveryRequestId?: () => string;
  confirm: (fingerprint: V2RecoverFingerprint) => boolean | Promise<boolean>;
}>;

/** Stable failure codes reported by {@link recoverPendingV2Device}. */
export const V2_RECOVER_FAILURE_CODES = Object.freeze({
  invalidParams: "invalid_params",
  needsBootstrap: "needs-bootstrap",
  epochMismatch: "epoch-mismatch",
  sourceNotActive: "source_not_active",
  sourceNotFound: "source_not_found",
  materialFailed: "material_failed",
  notFound: "not_found",
  revoked: "revoked",
  malformedBundle: "malformed_bundle",
  approvalNotFound: "approval_not_found",
  prepareMismatch: "prepare_mismatch",
  confirmFailed: "confirm_failed",
  d2dFailed: "d2d_failed",
} as const);

type FailedResult = Extract<V2RecoverPendingResult, { kind: "failed" }>;

/** Reverse of {@link FSCP_V2_FACADE_ERROR_CODES}: numeric handle code to its stable name. */
const FACADE_ERROR_NAMES: ReadonlyMap<number, string> = new Map(
  Object.entries(FSCP_V2_FACADE_ERROR_CODES).map(([name, code]) => [code, name] as const),
);

function facadeFailureCode(error: FscpV2FacadeError): string {
  const name = error.code === null ? undefined : FACADE_ERROR_NAMES.get(error.code);
  return name === undefined ? "fscp.v2.unknown" : `fscp.v2.${name.toLowerCase()}`;
}

function failed(stage: V2RecoverPendingStage, code: string | null, status?: number): FailedResult {
  return status === undefined ? { kind: "failed", stage, code } : { kind: "failed", stage, code, status };
}

function failureFromThrown(
  stage: V2RecoverPendingStage,
  error: unknown,
  fallbackCode: string | null = null,
): FailedResult {
  if (isApiRequestError(error)) {
    return failed(stage, error.code ?? fallbackCode, error.status);
  }
  if (error instanceof FscpV2FacadeError) {
    return failed(stage, facadeFailureCode(error));
  }
  return failed(stage, fallbackCode);
}

function materialFailure(error: unknown): FailedResult {
  if (error instanceof FscpV2FacadeError) {
    return failed("material", facadeFailureCode(error));
  }
  return failed("material", V2_RECOVER_FAILURE_CODES.materialFailed);
}

function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

function nonBlankString(value: unknown): string | null {
  return typeof value === "string" && value.trim().length > 0 ? value.trim() : null;
}

/**
 * List the pending v2 devices of the owner's current primary epoch.
 *
 * Reads the primary epoch through the existing recipient-device adapter; an account without a v2
 * epoch answers `{ primaryKeyEpochId: null, devices: [], autoApproveDeviceUuids: [] }` without a
 * second request. Transport and HTTP errors propagate unchanged so the caller can show a
 * non-blocking hint.
 */
export async function listPendingV2DevicesForOwner(
  ownerUserUuid: string,
  deps: Readonly<{ fetchImpl?: E2eV2Fetch }> = {},
): Promise<V2PendingDevicesForOwner> {
  const userDevices = await getUserDevicesV2(ownerUserUuid, deps.fetchImpl);
  if (userDevices.primaryKeyEpochId === null) {
    return { primaryKeyEpochId: null, devices: [], autoApproveDeviceUuids: [] };
  }
  const pending = await listV2PendingDevicesV2(userDevices.primaryKeyEpochId, deps.fetchImpl);
  return {
    primaryKeyEpochId: userDevices.primaryKeyEpochId,
    devices: pending.devices,
    autoApproveDeviceUuids: pending.autoApproveDeviceUuids,
  };
}

/**
 * Approve (when needed), prepare, confirm and send the D2D recovery envelope of one pending target.
 *
 * Never throws: every transport, HTTP, parse, facade or confirmation failure maps onto the closed
 * result union. `confirm` is awaited before `sendD2dRecovery` and the POST; a non-`true` answer
 * returns `cancelled` without any send or upload side effect. No token or key material is logged.
 */
export async function recoverPendingV2Device(
  params: V2RecoverPendingParams,
  deps: V2RecoverPendingDeps,
): Promise<V2RecoverPendingResult> {
  try {
    const owner = params.ownerUserUuid.trim();
    const keyEpochId = params.keyEpochId.trim();
    const targetDeviceUuid = params.targetDeviceUuid.trim();
    if (!owner || !keyEpochId || !targetDeviceUuid) {
      return failed("params", V2_RECOVER_FAILURE_CODES.invalidParams);
    }
    const fetchImpl = deps.fetchImpl;

    let sourceDevices;
    try {
      sourceDevices = await getUserDevicesV2(owner, fetchImpl);
    } catch (error) {
      return failureFromThrown("source", error);
    }
    if (sourceDevices.primaryKeyEpochId === null) {
      return failed("source", V2_RECOVER_FAILURE_CODES.needsBootstrap);
    }
    if (normalizeId(sourceDevices.primaryKeyEpochId) !== normalizeId(keyEpochId)) {
      return failed("source", V2_RECOVER_FAILURE_CODES.epochMismatch);
    }

    let ownDeviceUuid: string;
    try {
      const readOwnDeviceUuid = deps.getOwnDeviceUuid ?? (() => getOrCreateV2DeviceUuid());
      ownDeviceUuid = readOwnDeviceUuid().trim();
    } catch (error) {
      return failureFromThrown("source", error, V2_RECOVER_FAILURE_CODES.sourceNotActive);
    }
    const ownDeviceActive =
      ownDeviceUuid.length > 0 &&
      sourceDevices.devices.some(
        (device) => normalizeId(device.deviceUuid) === normalizeId(ownDeviceUuid),
      );
    if (!ownDeviceActive) {
      return failed("source", V2_RECOVER_FAILURE_CODES.sourceNotActive);
    }

    let facade: FscpV2Facade;
    try {
      facade = await (deps.getFacade ?? getV2Facade)(owner);
    } catch (error) {
      return materialFailure(error);
    }
    try {
      facade.deviceBundle();
    } catch (error) {
      return materialFailure(error);
    }

    let targetRead: V2DeviceBundleReadV2;
    try {
      targetRead = await getV2DeviceBundleV2(
        { keyEpochId, deviceUuid: targetDeviceUuid },
        fetchImpl,
      );
    } catch (error) {
      return failureFromThrown("target", error);
    }
    if (!targetRead.found) {
      return failed("target", V2_RECOVER_FAILURE_CODES.notFound);
    }
    if (targetRead.status === "revoked") {
      return failed("target", V2_RECOVER_FAILURE_CODES.revoked);
    }
    const targetStatus = targetRead.status;
    const targetBundle = targetRead.bundle;
    const targetDeviceKeyId = nonBlankString(targetBundle.deviceKeyId);
    if (targetDeviceKeyId === null) {
      return failed("target", V2_RECOVER_FAILURE_CODES.malformedBundle);
    }

    let trustedDeviceApprovalToken: string | null = null;
    let approveRecord: Record<string, unknown> | null = null;
    let approverBundle: Record<string, unknown> | null = null;
    let approverStatus: "pending" | "active" | "revoked" | null = null;

    if (targetStatus === "pending") {
      let approvalRead: V2DeviceApprovalReadV2;
      try {
        approvalRead = await getV2DeviceApprovalV2(targetDeviceUuid, fetchImpl);
      } catch (error) {
        return failureFromThrown("approve", error);
      }

      if (!approvalRead.found) {
        const signingEd25519 = nonBlankString(targetBundle.signingEd25519PublicKeyBase64Url);
        const signingMlDsa65 = nonBlankString(targetBundle.signingMlDsa65PublicKeyBase64Url);
        if (signingEd25519 === null || signingMlDsa65 === null) {
          return failed("target", V2_RECOVER_FAILURE_CODES.malformedBundle);
        }

        let approvalDto: FscpV2ApproveDeviceRequestDto;
        try {
          approvalDto = facade.approveDevice({
            userUuid: owner,
            keyEpochId,
            approverStatus: "active",
            newDeviceUuid: targetDeviceUuid,
            newDeviceKeyId: targetDeviceKeyId,
            newDeviceSigningEd25519PublicKeyBase64Url: signingEd25519,
            newDeviceSigningMlDsa65PublicKeyBase64Url: signingMlDsa65,
          });
        } catch (error) {
          return failureFromThrown("approve", error);
        }

        let approveResponse;
        try {
          approveResponse = await postV2ApproveDeviceV2(
            { keyEpochId, deviceUuid: targetDeviceUuid, body: approvalDto },
            fetchImpl,
          );
        } catch (error) {
          return failureFromThrown("approve", error);
        }
        trustedDeviceApprovalToken = approveResponse.trustedDeviceApprovalToken;

        try {
          approvalRead = await getV2DeviceApprovalV2(targetDeviceUuid, fetchImpl);
        } catch (error) {
          return failureFromThrown("approve", error);
        }
        if (!approvalRead.found) {
          return failed("approve", V2_RECOVER_FAILURE_CODES.approvalNotFound);
        }
      }
      approveRecord = { ...approvalRead.record };

      let ownBundleRead: V2DeviceBundleReadV2;
      try {
        ownBundleRead = await getV2DeviceBundleV2(
          { keyEpochId, deviceUuid: ownDeviceUuid },
          fetchImpl,
        );
      } catch (error) {
        return failureFromThrown("source", error);
      }
      if (!ownBundleRead.found) {
        return failed("source", V2_RECOVER_FAILURE_CODES.sourceNotFound);
      }
      if (ownBundleRead.status !== "active") {
        return failed("source", V2_RECOVER_FAILURE_CODES.sourceNotActive);
      }
      approverBundle = ownBundleRead.bundle;
      approverStatus = "active";
    }

    const targetRequest: FscpV2D2dTargetRequest = {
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

    let prepared: FscpV2D2dTargetPrepared;
    try {
      prepared = await facade.prepareD2dTarget(targetRequest);
    } catch (error) {
      return failureFromThrown("prepare", error);
    }
    if (
      normalizeId(prepared.deviceUuid) !== normalizeId(targetDeviceUuid) ||
      normalizeId(prepared.deviceKeyId) !== normalizeId(targetDeviceKeyId)
    ) {
      return failed("prepare", V2_RECOVER_FAILURE_CODES.prepareMismatch);
    }
    if (prepared.fingerprintHex.trim().length === 0) {
      return failed("prepare", V2_RECOVER_FAILURE_CODES.d2dFailed);
    }

    let confirmed: boolean;
    try {
      confirmed = await deps.confirm({
        deviceUuid: prepared.deviceUuid,
        deviceKeyId: prepared.deviceKeyId,
        fingerprintHex: prepared.fingerprintHex,
      });
    } catch {
      return failed("confirm", V2_RECOVER_FAILURE_CODES.confirmFailed);
    }
    if (confirmed !== true) {
      return { kind: "cancelled", targetDeviceUuid };
    }

    let recoveryRequestId: string;
    try {
      const newRecoveryRequestId = deps.newRecoveryRequestId ?? (() => crypto.randomUUID());
      recoveryRequestId = newRecoveryRequestId().trim();
    } catch {
      return failed("send", V2_RECOVER_FAILURE_CODES.d2dFailed);
    }
    if (recoveryRequestId.length === 0) {
      return failed("send", V2_RECOVER_FAILURE_CODES.d2dFailed);
    }

    let envelope: Record<string, unknown>;
    try {
      envelope = await facade.sendD2dRecovery({
        ...targetRequest,
        recoveryRequestId,
        confirmationHex: prepared.fingerprintHex,
        trustedDeviceApprovalToken,
      });
    } catch (error) {
      return failureFromThrown("send", error);
    }

    let posted;
    try {
      posted = await postV2RecoveryEnvelopeV2(
        {
          keyEpochId,
          deviceUuid: targetDeviceUuid,
          envelope,
          trustedDeviceApprovalToken,
        },
        fetchImpl,
      );
    } catch (error) {
      return failureFromThrown("post", error);
    }

    return {
      kind: "sent",
      recoveryRequestId: posted.recoveryRequestId,
      expiresAt: posted.expiresAt,
      targetDeviceUuid,
    };
  } catch {
    return failed("unexpected", null);
  }
}
