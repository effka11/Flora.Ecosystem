/**
 * Mobile device identity sent with login / registration.
 *
 * The UUID is the stable installation id already used by FCS-2; the display name prefers the
 * device's own name (`Samsung Galaxy S25`), falls back to the model, and finally to a generic
 * label so login alerts and the device list never show a bare UUID.
 */

import * as Device from "expo-device";
import { Platform } from "react-native";
import { getOrCreateStoredV2DeviceUuid } from "@/lib/fscp/v2_device_identity";

const MAX_DEVICE_NAME_CHARS = 120;

function clean(value: string | null | undefined): string {
  if (typeof value !== "string") return "";
  return value.trim().replace(/\s+/g, " ").slice(0, MAX_DEVICE_NAME_CHARS);
}

export function getMobileDeviceName(): string {
  const deviceName = clean(Device.deviceName);
  if (deviceName) return deviceName;
  const modelName = clean(Device.modelName);
  if (modelName) return modelName;
  const os = Platform.OS === "ios" ? "iOS" : "Android";
  return `Мобильное устройство (${os})`;
}

export function getMobilePlatform(): "android" | "ios" {
  return Platform.OS === "ios" ? "ios" : "android";
}

export type MobileLoginDevice = {
  deviceUuid: string;
  deviceName: string;
  platform: "android" | "ios";
};

export function getMobileLoginDevice(): MobileLoginDevice {
  return {
    deviceUuid: getOrCreateStoredV2DeviceUuid(),
    deviceName: getMobileDeviceName(),
    platform: getMobilePlatform(),
  };
}
