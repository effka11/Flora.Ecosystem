import Constants from "expo-constants";
import { Platform } from "react-native";

const PRODUCTION_ANDROID_PACKAGE = "social.flora.mobile";
const PLAY_STORE_URL_PREFIX = "https://play.google.com/store/apps/details?id=";
const FLORA_SOCIAL_URL = "https://flora.social";

export type UpgradeLink = { url: string; label: string };

export type UpgradeLinkInput = {
  platform: string;
  /** EAS Play/AAB build (`extra.playStoreBuild === true`). */
  playStoreBuild?: boolean;
  androidPackage?: string;
  iosStoreUrl?: string;
};

export function resolveUpgradeLink(input: UpgradeLinkInput): UpgradeLink {
  if (input.platform === "android" && input.playStoreBuild === true) {
    const pkg = input.androidPackage?.trim() || PRODUCTION_ANDROID_PACKAGE;
    return {
      url: PLAY_STORE_URL_PREFIX + encodeURIComponent(pkg),
      label: "Открыть Google Play",
    };
  }
  if (input.platform === "ios") {
    const iosStoreUrl = input.iosStoreUrl?.trim();
    if (iosStoreUrl) {
      return { url: iosStoreUrl, label: "Открыть App Store" };
    }
  }
  return { url: FLORA_SOCIAL_URL, label: "Открыть flora.social" };
}

type StoreLinkExtra = {
  playStoreBuild?: boolean;
  storeLinks?: { ios?: string };
};

export function upgradeStoreLink(): UpgradeLink {
  const config = Constants.expoConfig;
  const extra = (config?.extra as StoreLinkExtra | undefined) ?? {};
  return resolveUpgradeLink({
    platform: Platform.OS,
    playStoreBuild: extra.playStoreBuild === true,
    androidPackage: config?.android?.package,
    iosStoreUrl: extra.storeLinks?.ios,
  });
}
