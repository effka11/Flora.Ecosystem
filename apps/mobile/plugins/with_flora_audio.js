const { createRequire } = require("module");

const requireFromExpo = createRequire(require.resolve("expo/package.json"));
let configPlugins;
try {
  configPlugins = requireFromExpo("@expo/config-plugins");
} catch {
  configPlugins = require("@expo/config-plugins");
}

const { AndroidConfig, withAndroidManifest, withInfoPlist } = configPlugins;

const RECORD_AUDIO_PERMISSION = "android.permission.RECORD_AUDIO";
const MICROPHONE_USAGE_DESCRIPTION =
  "Flora использует микрофон для записи голосовых сообщений.";

function withFloraAudioAndroid(config) {
  return withAndroidManifest(config, (cfg) => {
    AndroidConfig.Permissions.ensurePermissions(cfg.modResults, [
      RECORD_AUDIO_PERMISSION,
    ]);
    return cfg;
  });
}

function withFloraAudioIos(config) {
  return withInfoPlist(config, (cfg) => {
    const current = cfg.modResults.NSMicrophoneUsageDescription;
    if (typeof current !== "string" || current.trim().length === 0) {
      cfg.modResults.NSMicrophoneUsageDescription = MICROPHONE_USAGE_DESCRIPTION;
    }
    return cfg;
  });
}

module.exports = function withFloraAudio(config) {
  config = withFloraAudioAndroid(config);
  return withFloraAudioIos(config);
};
