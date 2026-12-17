/**
 * Expo binding of the portable v2 device-provisioning choreographer.
 *
 * Binds the process-wide lazy v2 host runtime and the MMKV-backed installation device UUID to
 * `createV2DeviceProvisioning`, so login can fire one background provisioning attempt without
 * adding any policy of its own. Overlapping triggers for the same owner share one in-flight
 * attempt through the portable runner; the background retry helper never rejects.
 */

import { useV2ProvisioningStore } from "@/stores/v2_provisioning_store";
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
  })
    .provision(ownerUserUuid)
    .then((result) => {
      useV2ProvisioningStore.getState().record(ownerUserUuid, result);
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
 * Background retry suitable for thread/foreground triggers: shares the in-flight attempt with
 * login provisioning and never rejects. No secrets are logged.
 */
export function retryV2DeviceProvisioning(
  ownerUserUuid: string,
): Promise<V2DeviceProvisioningResult> {
  return v2DeviceProvisioningRunner.retryForOwner(ownerUserUuid);
}
