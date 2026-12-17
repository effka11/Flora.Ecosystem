/**
 * Auto-approve pending v2 devices the server marks as having an active step-up consent.
 *
 * Reads the owner's pending device list, keeps only the server-listed monitor uuids that are not
 * this browser's own device, and runs the existing D2D recovery source for each one with an
 * automatic `confirm`. Best-effort background helper: never throws, never logs tokens or key
 * material, and one failing device does not stop the others. No React or UI imports.
 */

import type { E2eV2Fetch } from "../messaging_e2e_v2_api";
import { getOrCreateV2DeviceUuid } from "./v2_device_identity";
import {
  listPendingV2DevicesForOwner,
  recoverPendingV2Device,
  type V2PendingDevicesForOwner,
  type V2RecoverPendingDeps,
  type V2RecoverPendingParams,
  type V2RecoverPendingResult,
} from "./v2_device_recovery_source";

/** Background polling cadence used by the dashboard wiring. */
export const V2_AUTO_APPROVE_INTERVAL_MS = 20_000;

/** One device that could not be auto-approved; `code` is the closed recovery code or null. */
export type V2AutoApproveFailure = Readonly<{
  deviceUuid: string;
  code: string | null;
}>;

/** Closed outcome of one pass: approved target uuids and per-device failures. */
export type V2AutoApproveResult = Readonly<{
  approved: string[];
  failed: V2AutoApproveFailure[];
}>;

/** Injectable seams; production uses the live recovery source, fetch and device id. */
export type V2AutoApproveDeps = Readonly<{
  fetchImpl?: E2eV2Fetch;
  listPending?: (
    ownerUserUuid: string,
    deps?: Readonly<{ fetchImpl?: E2eV2Fetch }>,
  ) => Promise<V2PendingDevicesForOwner>;
  recover?: (
    params: V2RecoverPendingParams,
    deps: V2RecoverPendingDeps,
  ) => Promise<V2RecoverPendingResult>;
  getOwnDeviceUuid?: () => string;
}>;

function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

function emptyResult(): V2AutoApproveResult {
  return { approved: [], failed: [] };
}

/**
 * Auto-approve every pending v2 device the server listed in `autoApproveDeviceUuids`.
 *
 * Returns an empty result without network calls for a blank owner, an account without a primary
 * epoch or an already-empty list. Never throws; a thrown or failed recovery is reported per device
 * while the remaining devices still run.
 */
export async function autoApprovePendingV2Devices(
  ownerUserUuid: string,
  deps: V2AutoApproveDeps = {},
): Promise<V2AutoApproveResult> {
  try {
    const owner = ownerUserUuid.trim();
    if (!owner) return emptyResult();

    const listPending = deps.listPending ?? listPendingV2DevicesForOwner;
    const pending = await listPending(owner, { fetchImpl: deps.fetchImpl });
    const keyEpochId = pending.primaryKeyEpochId?.trim() ?? "";
    if (!keyEpochId || pending.autoApproveDeviceUuids.length === 0) return emptyResult();

    const readOwnDeviceUuid = deps.getOwnDeviceUuid ?? (() => getOrCreateV2DeviceUuid());
    let ownDeviceUuid: string;
    try {
      ownDeviceUuid = normalizeId(readOwnDeviceUuid());
    } catch {
      return emptyResult();
    }

    const recover = deps.recover ?? recoverPendingV2Device;
    const approved: string[] = [];
    const failed: V2AutoApproveFailure[] = [];
    const seen = new Set<string>();

    for (const rawDeviceUuid of pending.autoApproveDeviceUuids) {
      const deviceUuid = rawDeviceUuid.trim();
      const normalized = normalizeId(deviceUuid);
      if (!normalized || normalized === ownDeviceUuid || seen.has(normalized)) continue;
      seen.add(normalized);

      try {
        const result = await recover(
          { ownerUserUuid: owner, keyEpochId, targetDeviceUuid: deviceUuid },
          {
            fetchImpl: deps.fetchImpl,
            confirm: async () => true,
            getOwnDeviceUuid: () => ownDeviceUuid,
          },
        );
        if (result.kind === "sent") {
          approved.push(deviceUuid);
        } else if (result.kind === "cancelled") {
          failed.push({ deviceUuid, code: "cancelled" });
        } else {
          failed.push({ deviceUuid, code: result.code });
        }
      } catch {
        failed.push({ deviceUuid, code: null });
      }
    }

    return { approved, failed };
  } catch {
    return emptyResult();
  }
}
