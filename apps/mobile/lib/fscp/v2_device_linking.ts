/**
 * Mobile host adapter of the pure v2 device-linking core: stored device UUID.
 *
 * Binds `createV2DeviceLinking` to the MMKV-backed identifier of this installation. Pre-key ids
 * keep the core default (`floraNewUuidV4`), and no state lives here.
 */

import type { V2DeviceHost } from "./v2_device_host";
import { getOrCreateStoredV2DeviceUuid } from "./v2_device_identity";
import {
  createV2DeviceLinking,
  type V2DeviceLinking,
} from "./v2_device_linking_core";

/** The app-level linker over the device host, using the stored device UUID. */
export function createStoredV2DeviceLinking(
  host: Pick<V2DeviceHost, "enrollDevice" | "activateDevice">,
): V2DeviceLinking {
  return createV2DeviceLinking(host, { deviceUuid: getOrCreateStoredV2DeviceUuid });
}
