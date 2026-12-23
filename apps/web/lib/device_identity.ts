/**
 * Browser device identity sent with login / registration.
 *
 * `deviceUuid` is the stable per-browser FCS-2 id (already used by messaging), while `deviceName`
 * is a human-readable label shown in login alerts and the trusted-device list. Chrome's
 * high-entropy client hints provide the device model when available; otherwise the label falls
 * back to "Browser · OS" parsed from the user agent so the alert never shows a bare UUID.
 */

import { getOrCreateV2DeviceUuid } from "@/lib/fscp/v2_device_identity";

export const WEB_DEVICE_PLATFORM = "web" as const;

export type LoginDeviceIdentity = {
  deviceUuid: string;
  deviceName: string;
  platform: typeof WEB_DEVICE_PLATFORM;
};

type UaHighEntropyValues = {
  model?: string;
  platform?: string;
};

type NavigatorUaData = {
  platform?: string;
  getHighEntropyValues?: (hints: readonly string[]) => Promise<UaHighEntropyValues>;
};

const FALLBACK_DEVICE_NAME = "Веб-браузер";

function readUaData(): NavigatorUaData | null {
  if (typeof navigator === "undefined") return null;
  const candidate = (navigator as Navigator & { userAgentData?: unknown }).userAgentData;
  if (!candidate || typeof candidate !== "object") return null;
  return candidate as NavigatorUaData;
}

function readUserAgent(): string {
  if (typeof navigator === "undefined") return "";
  return typeof navigator.userAgent === "string" ? navigator.userAgent : "";
}

function cleanLabel(value: string | undefined | null): string {
  if (typeof value !== "string") return "";
  return value.trim().replace(/\s+/g, " ").slice(0, 80);
}

function browserNameFromUserAgent(ua: string): string {
  if (!ua) return "";
  if (/Edg\//.test(ua)) return "Edge";
  if (/OPR\/|Opera\//.test(ua)) return "Opera";
  if (/YaBrowser\//.test(ua)) return "Яндекс Браузер";
  if (/Firefox\//.test(ua)) return "Firefox";
  if (/Chrome\//.test(ua) && !/Chromium\//.test(ua)) return "Chrome";
  if (/Chromium\//.test(ua)) return "Chromium";
  if (/Safari\//.test(ua)) return "Safari";
  return "";
}

function osNameFromUserAgent(ua: string): string {
  if (!ua) return "";
  if (/Android/i.test(ua)) return "Android";
  if (/iPhone|iPad|iPod/i.test(ua)) return "iOS";
  if (/Windows NT/i.test(ua)) return "Windows";
  if (/Mac OS X|Macintosh/i.test(ua)) return "macOS";
  if (/CrOS/i.test(ua)) return "ChromeOS";
  if (/Linux/i.test(ua)) return "Linux";
  return "";
}

function joinLabel(primary: string, secondary: string): string {
  if (primary && secondary && primary.toLowerCase() !== secondary.toLowerCase()) {
    return `${primary} · ${secondary}`;
  }
  return primary || secondary;
}

/**
 * Resolve a readable device name for this browser.
 *
 * The async client-hint call is best-effort: a missing API, rejected promise or empty model falls
 * back to the user-agent derived "Browser · OS" label and finally to a neutral fallback.
 */
export async function resolveWebDeviceName(): Promise<string> {
  const uaData = readUaData();
  if (uaData?.getHighEntropyValues) {
    try {
      const values = await uaData.getHighEntropyValues(["model", "platform"]);
      const model = cleanLabel(values.model);
      if (model) {
        const platform = cleanLabel(values.platform || uaData.platform);
        return joinLabel(model, platform);
      }
    } catch {
      // Client hints are optional; continue with the user-agent label.
    }
  }
  const ua = readUserAgent();
  const label = joinLabel(browserNameFromUserAgent(ua), osNameFromUserAgent(ua));
  if (label) return label;
  return cleanLabel(readUaData()?.platform) || FALLBACK_DEVICE_NAME;
}

export async function getWebLoginDeviceIdentity(): Promise<LoginDeviceIdentity> {
  const deviceUuid = getOrCreateV2DeviceUuid();
  const deviceName = await resolveWebDeviceName();
  return { deviceUuid, deviceName, platform: WEB_DEVICE_PLATFORM };
}
