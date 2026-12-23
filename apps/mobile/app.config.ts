import type { ConfigContext, ExpoConfig } from "expo/config";

const PRODUCTION_PACKAGE = "social.flora.mobile";
const DEVELOPMENT_PACKAGE = "social.flora.mobile.dev";
/** Set by the operator as FLORA_APP_STORE_URL while the App Store listing / numeric id is not fixed in the repository. */
const IOS_APP_STORE_URL = process.env.FLORA_APP_STORE_URL ?? "";

const PROD_ICON = "./assets/images/icon.png";
const DEV_ICON = "./assets/images/icon-dev.png";
const ADAPTIVE_FOREGROUND = "./assets/images/android-icon-foreground.png";
const ADAPTIVE_FOREGROUND_DEV = "./assets/images/android-icon-foreground-dev.png";
const ADAPTIVE_MONOCHROME = "./assets/images/android-icon-monochrome.png";
/** Light-theme canvas: release runs the light polarity, Dev the dark one. */
const PROD_ADAPTIVE_BG = "#f3f5f8";
const DEV_ADAPTIVE_BG = "#0a0a0a";

export const isDevelopmentVariant = () => process.env.APP_VARIANT === "development";

/** Exclude native module only for Play/EAS AAB (`FLORA_DISABLE_SIDELOAD_UPDATES=1`). Dev keeps it for permission UX. */
export const isPlayStoreBuild = () => process.env.FLORA_DISABLE_SIDELOAD_UPDATES === "1";

/** GitHub sideload self-update flag (production APK, not Dev, not Play). */
export const isSideloadUpdatesBuild = () =>
  !isDevelopmentVariant() && !isPlayStoreBuild();

export default ({ config }: ConfigContext): ExpoConfig => {
  const isDev = isDevelopmentVariant();
  const playBuild = isPlayStoreBuild();
  const sideloadUpdates = isSideloadUpdatesBuild();

  const plugins = [...(config.plugins ?? [])];

  if (isDev && !plugins.some((p) => p === "expo-dev-client" || (Array.isArray(p) && p[0] === "expo-dev-client"))) {
    plugins.unshift("expo-dev-client");
  }

  if (!isDev && !plugins.some((p) => p === "./plugins/with_google_services" || (Array.isArray(p) && p[0] === "./plugins/with_google_services"))) {
    plugins.push("./plugins/with_google_services");
  }

  if (!isDev && !plugins.some((p) => p === "./plugins/with_release_gradle" || (Array.isArray(p) && p[0] === "./plugins/with_release_gradle"))) {
    plugins.push("./plugins/with_release_gradle");
  }

  // Permissions for Dev (test prompt) + sideload release; never for Play.
  if (!playBuild && !plugins.some((p) => p === "./plugins/with_flora_apk_updater" || (Array.isArray(p) && p[0] === "./plugins/with_flora_apk_updater"))) {
    plugins.push("./plugins/with_flora_apk_updater");
  }
  if (!plugins.some((p) => p === "./plugins/with_flora_secure_push" || (Array.isArray(p) && p[0] === "./plugins/with_flora_secure_push"))) {
    plugins.push("./plugins/with_flora_secure_push");
  }
  if (!plugins.some((p) => p === "./plugins/with_flora_camera" || (Array.isArray(p) && p[0] === "./plugins/with_flora_camera"))) {
    plugins.push("./plugins/with_flora_camera");
  }
  if (!plugins.some((p) => p === "./plugins/with_flora_audio" || (Array.isArray(p) && p[0] === "./plugins/with_flora_audio"))) {
    plugins.push("./plugins/with_flora_audio");
  }

  const androidBase = { ...config.android };
  const iosBundleIdentifier = isDev
    ? DEVELOPMENT_PACKAGE
    : config.ios?.bundleIdentifier ?? PRODUCTION_PACKAGE;
  const adaptiveIcon = {
    ...(androidBase?.adaptiveIcon ?? {}),
    foregroundImage: isDev ? ADAPTIVE_FOREGROUND_DEV : ADAPTIVE_FOREGROUND,
    monochromeImage: ADAPTIVE_MONOCHROME,
    backgroundColor: isDev ? DEV_ADAPTIVE_BG : PROD_ADAPTIVE_BG,
  };

  return {
    ...config,
    name: isDev ? "Flora Dev" : (config.name ?? "Flora"),
    slug: config.slug ?? "flora-mobile",
    scheme: isDev ? "flora-dev" : (config.scheme ?? "flora"),
    icon: isDev ? DEV_ICON : (config.icon ?? PROD_ICON),
    plugins,
    extra: {
      ...(config.extra ?? {}),
      pushEnabled: !isDev,
      /** GitHub PackageInstaller self-update (sideload APK only). */
      sideloadUpdates,
      /** EAS Play AAB — never prompt for install-unknown-apps. */
      playStoreBuild: playBuild,
      /** App Store listing for the upgrade wall, empty until FLORA_APP_STORE_URL is set. */
      storeLinks: { ios: IOS_APP_STORE_URL },
      /** Cloudflare Social and Gov CDN — Linking without a rebuild of host names. */
      floraPublicOrigins: {
        socialCdn: "https://social.flora-s.net",
        govCdn: "https://gov.flora-s.net",
      },
      eas: {
        ...((config.extra?.eas as Record<string, unknown> | undefined) ?? {}),
        build: {
          experimental: {
            ios: {
              appExtensions: [
                {
                  targetName: "FloraSecurePushNSE",
                  bundleIdentifier: `${iosBundleIdentifier}.SecurePushNSE`,
                },
              ],
            },
          },
        },
      },
    },
    ios: {
      ...config.ios,
      bundleIdentifier: iosBundleIdentifier,
    },
    android: isDev
      ? {
          ...androidBase,
          package: DEVELOPMENT_PACKAGE,
          googleServicesFile: undefined,
          intentFilters: undefined,
          adaptiveIcon,
        }
      : {
          ...androidBase,
          package: androidBase.package ?? PRODUCTION_PACKAGE,
          adaptiveIcon,
        },
  };
};
