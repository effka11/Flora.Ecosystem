/**
 * Mobile host adapter of the pure v2 device-identifier core: MMKV-backed storage.
 */

import { mmkv } from "../mmkv";
import {
  getOrCreateV2DeviceUuid,
  type V2DeviceUuidStorage,
} from "./v2_device_identity_core";

/** Sync MMKV surface for the identifier; the storage key is owned by the core. */
export const mmkvV2DeviceUuidStorage: V2DeviceUuidStorage = {
  getItem(key) {
    return mmkv.getString(key);
  },
  setItem(key, value) {
    mmkv.set(key, value);
  },
};

/** The v2 device identifier of this installation, persisted in the shared MMKV instance. */
export function getOrCreateStoredV2DeviceUuid(): string {
  return getOrCreateV2DeviceUuid(mmkvV2DeviceUuidStorage);
}
