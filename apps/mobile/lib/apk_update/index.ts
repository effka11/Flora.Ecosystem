export {
  isApkUpdaterNativeReady,
  isPlayStoreBuildRuntime,
  isSideloadUpdatesEnabled,
} from "@/lib/apk_update/capabilities";
export {
  isAutoUpdateEnabled,
  isInAppUpdatesEnabled,
  reconcileInstallPermissionWithOs,
  setAutoUpdateEnabled,
  setInAppUpdatesEnabled,
  subscribeUpdatePreferences,
} from "@/lib/apk_update/auto_update_preference";
export {
  runAppUpdateCatchUp,
  runAutoUpdateFromManifest,
  runAutoUpdateFromRealtime,
} from "@/lib/apk_update/auto_update";
export {
  canInstallSilently,
  cancelInteractiveApkUpdate,
  checkAndInstall,
  runSilentUpdateCheck,
} from "@/lib/apk_update/check_and_install";
export { isOfficialChannelRelease } from "@/lib/apk_update/channel_officiality";
export {
  fetchChannelCatalog,
  fetchLatestUpdateManifest,
  fetchUpdateManifestFromNotificationText,
  fetchDirectUpdateManifestForVersion,
  getInstalledVersionCode,
  invalidateChannelManifestCache,
  resolveInstalledBuildOfficiality,
  type AndroidUpdateManifest,
  type InstalledBuildOfficiality,
} from "@/lib/apk_update/channel_release";
export {
  labelForApkUpdatePhase,
  type ApkUpdatePhase,
  type ApkUpdateProgress,
  type ApkUpdateProgressListener,
} from "@/lib/apk_update/progress";
export {
  runUserUpdateCheck,
  runUserUpdateFromNotification,
} from "@/lib/apk_update/user_update";
export { openInstallPermissionPrompt } from "@/lib/apk_update/install_permission_prompt";
export {
  FLORA_APK_UPDATE_CHANNELS,
  getUpdateChannelId,
  labelForUpdateChannel,
  setUpdateChannelId,
  type FloraApkUpdateChannelId,
  type FloraApkUpdateChannelOption,
} from "@/lib/apk_update/update_channel";
