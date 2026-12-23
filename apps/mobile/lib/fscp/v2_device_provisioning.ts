/**
 * Expo binding of the portable v2 device-provisioning choreographer.
 *
 * Binds the process-wide lazy v2 host runtime and the MMKV-backed installation device UUID to
 * `createV2DeviceProvisioning`, so login can fire one background provisioning attempt without
 * adding any policy of its own. Overlapping triggers for the same owner share one in-flight
 * attempt through the portable runner; the background retry helper never rejects.
 */

import { apiGetSecurityStatus } from "@flora/client-core/auth";
import { useV2ProvisioningStore } from "@/stores/v2_provisioning_store";
import { peekV2AccountPassword } from "./v2_account_password_store";
import { syncV2HistoryBackupForOwner } from "./v2_history_backup";
import { bootstrapV2DeviceForOwner } from "./v2_device_bootstrap";
import { getOrCreateStoredV2DeviceUuid } from "./v2_device_identity";
import {
  createV2DeviceProvisioning,
  type V2DeviceProvisioningResult,
} from "./v2_device_provisioning_core";
import { createV2DeviceProvisioningRunner } from "./v2_device_provisioning_retry_core";
import { floraV2Runtime } from "./v2_runtime_expo";

export type { V2DeviceProvisioningResult };

function attemptV2DeviceProvisioning(
  ownerUserUuid: string,
): Promise<V2DeviceProvisioningResult> {
  return createV2DeviceProvisioning({
    host: () => floraV2Runtime.host(),
    deviceUuid: getOrCreateStoredV2DeviceUuid,
    getRequireNewDeviceApproval: () =>
      apiGetSecurityStatus().then((status) => status.requireNewDeviceApproval),
    getAccountPassword: (owner) => peekV2AccountPassword(owner),
    bootstrapEpoch: (owner, deviceUuid) =>
      bootstrapV2DeviceForOwner(owner, {
        deviceUuid: () => deviceUuid,
        accountPassword: peekV2AccountPassword(owner),
      }),
  })
    .provision(ownerUserUuid)
    .then((result) => {
      useV2ProvisioningStore.getState().record(ownerUserUuid, result);
      if (result.kind === "active" || result.kind === "already-active") {
        void syncV2HistoryBackupForOwner(ownerUserUuid);
      }
      return result;
    });
}

const v2DeviceProvisioningRunner = createV2DeviceProvisioningRunner(
  attemptV2DeviceProvisioning,
);

/**
 * One provisioning attempt for the signed-in owner over the app runtime and stored device UUID.
 * Overlapping calls for the same owner share the in-flight attempt and its result.
 */
export function provisionV2DeviceForOwner(
  ownerUserUuid: string,
): Promise<V2DeviceProvisioningResult> {
  return v2DeviceProvisioningRunner.provisionForOwner(ownerUserUuid);
}

/**
 * Seed the in-memory v2 verdict from durable local material before the first network pass.
 *
 * After a reload or cold start the legacy v1 bootstrap reports no keys for a v2 account until
 * provisioning answers; without this local seed the Messages screen would briefly (or, while
 * offline, persistently) open the legacy password unlock sheet. Only a usable device bundle
 * counts as material; every failure stays silent and leaves the store untouched.
 */
export async function seedV2ProvisioningFromLocalMaterial(
  ownerUserUuid: string,
): Promise<void> {
  try {
    const owner = ownerUserUuid.trim().toLowerCase();
    if (!owner) return;
    const host = floraV2Runtime.host();
    if (host === null) return;
    const bundles = await host.deviceBundles(owner);
    const active = bundles.activeBundle?.deviceUuid;
    if (typeof active === "string" && active.trim().length > 0) {
      useV2ProvisioningStore.getState().record(owner, { kind: "active" });
      return;
    }
    const pending = bundles.pendingBundle?.deviceUuid;
    if (typeof pending === "string" && pending.trim().length > 0) {
      useV2ProvisioningStore.getState().record(owner, { kind: "pending" });
    }
  } catch {
    // Local seeding is best-effort; provisioning still runs after bootstrap.
  }
}

/**
 * Background retry suitable for thread/foreground triggers: shares the in-flight attempt with
 * login provisioning and never rejects. No secrets are logged.
 */
export function retryV2DeviceProvisioning(
  ownerUserUuid: string,
): Promise<V2DeviceProvisioningResult> {
  return v2DeviceProvisioningRunner.retryForOwner(ownerUserUuid);
}
