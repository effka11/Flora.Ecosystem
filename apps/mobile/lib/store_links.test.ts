import { beforeEach, describe, expect, it, vi } from "vitest";

type MockExpoConfig = {
  android?: { package?: string };
  extra?: {
    playStoreBuild?: boolean;
    storeLinks?: { ios?: string };
  };
};

const mocks = vi.hoisted(() => ({
  expoConfig: null as MockExpoConfig | null,
  platformOS: "android",
}));

vi.mock("expo-constants", () => ({
  default: {
    get expoConfig() {
      return mocks.expoConfig;
    },
  },
}));

vi.mock("react-native", () => ({
  Platform: {
    get OS() {
      return mocks.platformOS;
    },
  },
}));

const { resolveUpgradeLink, upgradeStoreLink } = await import("./store_links");

const PLAY_STORE_URL = "https://play.google.com/store/apps/details?id=";
const FALLBACK_LINK = { url: "https://flora.social", label: "Открыть flora.social" };

describe("resolveUpgradeLink", () => {
  it("points a Play build to the Play listing of the configured package", () => {
    expect(
      resolveUpgradeLink({
        platform: "android",
        playStoreBuild: true,
        androidPackage: "social.flora.mobile",
      }),
    ).toEqual({
      url: `${PLAY_STORE_URL}social.flora.mobile`,
      label: "Открыть Google Play",
    });
  });

  it("uses the production package when the Android package is missing or blank", () => {
    expect(resolveUpgradeLink({ platform: "android", playStoreBuild: true })).toEqual({
      url: `${PLAY_STORE_URL}social.flora.mobile`,
      label: "Открыть Google Play",
    });
    expect(
      resolveUpgradeLink({ platform: "android", playStoreBuild: true, androidPackage: "   " }),
    ).toEqual({
      url: `${PLAY_STORE_URL}social.flora.mobile`,
      label: "Открыть Google Play",
    });
  });

  it("keeps the flora.social fallback for dev and sideload Android builds", () => {
    expect(
      resolveUpgradeLink({
        platform: "android",
        playStoreBuild: false,
        androidPackage: "social.flora.mobile",
      }),
    ).toEqual(FALLBACK_LINK);
    expect(resolveUpgradeLink({ platform: "android" })).toEqual(FALLBACK_LINK);
  });

  it("trims the App Store URL and labels the link for iOS", () => {
    expect(
      resolveUpgradeLink({
        platform: "ios",
        iosStoreUrl: "  https://apps.apple.com/app/id123456789 \n",
      }),
    ).toEqual({
      url: "https://apps.apple.com/app/id123456789",
      label: "Открыть App Store",
    });
  });

  it("falls back for iOS until the store URL is configured", () => {
    expect(resolveUpgradeLink({ platform: "ios" })).toEqual(FALLBACK_LINK);
    expect(resolveUpgradeLink({ platform: "ios", iosStoreUrl: "   " })).toEqual(FALLBACK_LINK);
  });

  it("falls back on web and unknown platforms", () => {
    expect(
      resolveUpgradeLink({
        platform: "web",
        playStoreBuild: true,
        iosStoreUrl: "https://apps.apple.com/app/id123456789",
      }),
    ).toEqual(FALLBACK_LINK);
    expect(resolveUpgradeLink({ platform: "windows" })).toEqual(FALLBACK_LINK);
  });
});

describe("upgradeStoreLink", () => {
  beforeEach(() => {
    mocks.expoConfig = null;
    mocks.platformOS = "android";
  });

  it("reads the Play flag and package from the runtime config", () => {
    mocks.expoConfig = {
      android: { package: "social.flora.mobile" },
      extra: { playStoreBuild: true },
    };
    expect(upgradeStoreLink()).toEqual({
      url: `${PLAY_STORE_URL}social.flora.mobile`,
      label: "Открыть Google Play",
    });
  });

  it("reads the App Store URL from extra.storeLinks.ios", () => {
    mocks.platformOS = "ios";
    mocks.expoConfig = {
      extra: { storeLinks: { ios: " https://apps.apple.com/app/id123456789 " } },
    };
    expect(upgradeStoreLink()).toEqual({
      url: "https://apps.apple.com/app/id123456789",
      label: "Открыть App Store",
    });
  });

  it("falls back on a dev/sideload Android build", () => {
    mocks.expoConfig = {
      android: { package: "social.flora.mobile" },
      extra: { playStoreBuild: false },
    };
    expect(upgradeStoreLink()).toEqual(FALLBACK_LINK);
  });

  it("falls back when the Expo config is absent", () => {
    mocks.platformOS = "ios";
    mocks.expoConfig = null;
    expect(upgradeStoreLink()).toEqual(FALLBACK_LINK);
  });
});
