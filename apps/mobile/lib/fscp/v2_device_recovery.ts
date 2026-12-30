/**
 * Portable v2 device-to-device recovery choreographer (`fscp_v2.md` §10.4).
 *
 * Reads the stored recovery envelope of the target device over the injected HTTP port, reads the
 * source device's published bundle beside its lifecycle status, and only when that source bundle
 * is `active` hands the exact envelope plus the source bundle to the native `applyD2dEnvelope`
 * command. A missing envelope keeps the caller waiting; every refused or non-active source read
 * ends the attempt without touching the FFI command.
 *
 * Only the two injected ports touch the outside world: the native FFI `applyD2dEnvelope` command
 * and {@link V2DeviceRecoveryApi} (envelope read plus device-bundle read). The HTTP adapters live
 * in the host (`v2_recovery_api.ts`), so this layer stays import-free of HTTP, Expo and React
 * Native and runs in node vitest and in Hermes. FFI and transport errors are not caught, so a
 * broken native command or request rejects the attempt unchanged.
 */

import type { FscpV2Commands } from "../../modules/flora_client_ffi/src/v2";
import { FscpV2HostError } from "../../modules/flora_client_ffi/src/v2_host";
import type { V2DeviceBundleRead, V2RecoveryEnvelopeRead } from "./v2_recovery_api";

/** Stable codes reported for a source read that cannot proceed to the apply command. */
export const V2_DEVICE_RECOVERY_CODES = {
  sourceNotFound: "source_not_found",
  sourceNotActive: "source_not_active",
} as const;

/** Everything one recovery attempt needs: the owner, the epoch and the target device. */
export type V2DeviceRecoveryParams = Readonly<{
  ownerUserUuid: string;
  keyEpochId: string;
  deviceUuid: string;
}>;

/** HTTP-facing port; the host owns the transport and strict response decoding. */
export type V2DeviceRecoveryApi = {
  getRecoveryEnvelope(
    params: Readonly<{ keyEpochId: string; deviceUuid: string }>,
  ): Promise<V2RecoveryEnvelopeRead>;
  getDeviceBundle(
    params: Readonly<{ keyEpochId: string; deviceUuid: string }>,
  ): Promise<V2DeviceBundleRead>;
};

/** Terminal verdict of one recovery attempt; only `applied` means the kernel applied epochs. */
export type V2DeviceRecoveryOutcome =
  | { kind: "waiting" }
  | { kind: "applied"; recoveryRequestId: string; epochsApplied: number }
  | {
      kind: "rejected";
      stage: "envelope" | "source" | "apply";
      status: number;
      code: string | null;
    };

function malformed(detail: string): FscpV2HostError {
  return new FscpV2HostError(`flora-client-ffi: ${detail}`);
}

function requireNonBlankString(value: unknown, field: string): void {
  if (typeof value !== "string" || value.trim().length === 0) {
    throw malformed(`device recovery requires a non-empty ${field}`);
  }
}

/** Reject bad ids before the envelope read, so a typo fails without any HTTP or FFI side effect. */
function validateRecoveryParams(params: V2DeviceRecoveryParams): void {
  requireNonBlankString(params.ownerUserUuid, "ownerUserUuid");
  requireNonBlankString(params.keyEpochId, "keyEpochId");
  requireNonBlankString(params.deviceUuid, "deviceUuid");
}

/**
 * Bind the choreographer to its two ports.
 *
 * Flow: envelope read -> absent keeps waiting -> source bundle read -> active check -> one
 * `applyD2dEnvelope` command. A source read failure, an absent source bundle or a non-active
 * source status is rejected before any FFI command is issued. The envelope and source bundle are
 * forwarded to the kernel exactly as read; transport and FFI errors propagate unchanged.
 */
export function createV2DeviceRecovery(
  commands: Pick<FscpV2Commands, "applyD2dEnvelope">,
  api: V2DeviceRecoveryApi,
): { recover(params: V2DeviceRecoveryParams): Promise<V2DeviceRecoveryOutcome> } {
  const recover = async (params: V2DeviceRecoveryParams): Promise<V2DeviceRecoveryOutcome> => {
    validateRecoveryParams(params);

    const envelopeRead = await api.getRecoveryEnvelope({
      keyEpochId: params.keyEpochId,
      deviceUuid: params.deviceUuid,
    });
    if (!envelopeRead.ok) {
      return {
        kind: "rejected",
        stage: "envelope",
        status: envelopeRead.status,
        code: envelopeRead.code,
      };
    }
    if (!envelopeRead.found) {
      return { kind: "waiting" };
    }

    const sourceBundleRead = await api.getDeviceBundle({
      keyEpochId: params.keyEpochId,
      deviceUuid: envelopeRead.sourceDeviceUuid,
    });
    if (!sourceBundleRead.ok) {
      return {
        kind: "rejected",
        stage: "source",
        status: sourceBundleRead.status,
        code: sourceBundleRead.code,
      };
    }
    if (!sourceBundleRead.found) {
      return {
        kind: "rejected",
        stage: "source",
        status: 404,
        code: V2_DEVICE_RECOVERY_CODES.sourceNotFound,
      };
    }
    if (sourceBundleRead.status !== "active") {
      return {
        kind: "rejected",
        stage: "source",
        status: 0,
        code: V2_DEVICE_RECOVERY_CODES.sourceNotActive,
      };
    }

    const applied = await commands.applyD2dEnvelope({
      ownerUserUuid: params.ownerUserUuid,
      recoveryRequestId: envelopeRead.recoveryRequestId,
      sourceDeviceUuid: envelopeRead.sourceDeviceUuid,
      expiresAtUnixSeconds: envelopeRead.expiresAtUnixSeconds,
      envelope: envelopeRead.envelope,
      sourceBundle: sourceBundleRead.bundle,
    });
    return {
      kind: "applied",
      recoveryRequestId: applied.recoveryRequestId,
      epochsApplied: applied.epochsApplied,
    };
  };

  return { recover };
}
