const { createRequire } = require("module");

const requireFromExpo = createRequire(require.resolve("expo/package.json"));

let configPlugins;
try {
  configPlugins = requireFromExpo("@expo/config-plugins");
} catch {
  configPlugins = require("@expo/config-plugins");
}

const { withInfoPlist } = configPlugins;

const CAMERA_USAGE_DESCRIPTION = "Flora использует камеру для фото и видео.";

/**
 * Declares the iOS camera purpose string for the Flora camera module. The
 * gallery path uses PHPickerViewController, which needs no photo-library
 * permission, and the Android module deliberately declares no CAMERA
 * permission, so neither platform gets an extra permission entry here.
 */
function withFloraCamera(config) {
  return withInfoPlist(config, (cfg) => {
    if (cfg.modResults.NSCameraUsageDescription == null) {
      cfg.modResults.NSCameraUsageDescription = CAMERA_USAGE_DESCRIPTION;
    }
    return cfg;
  });
}

module.exports = withFloraCamera;
