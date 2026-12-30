import {
  isSafeReleaseVersion,
  normalizeTrustedSha256,
  trustedFloraSocialApkVersion,
} from "@/lib/apk_update/manifest_security";

const MAX_APK_SIZE_BYTES = 512 * 1024 * 1024;

export type AutoUpdateManifestLike = {
  version: string;
  versionCode: number;
  apkUrl: string;
  sha256: string;
  sizeBytes?: number | null;
};

/**
 * Realtime / push update payloads are untrusted input: require the official Flora
 * channel URL for the same version, an integer versionCode, a complete SHA-256 and
 * a bounded size before handing the manifest to the native updater.
 */
export function isTrustedAutoUpdateManifest(manifest: AutoUpdateManifestLike): boolean {
  if (typeof manifest.version !== "string") return false;
  if (typeof manifest.apkUrl !== "string") return false;
  if (typeof manifest.sha256 !== "string") return false;
  if (!isSafeReleaseVersion(manifest.version)) return false;
  if (trustedFloraSocialApkVersion(manifest.apkUrl) !== manifest.version) return false;
  if (typeof manifest.versionCode !== "number") return false;
  if (!Number.isSafeInteger(manifest.versionCode) || manifest.versionCode < 1) return false;
  if (normalizeTrustedSha256(manifest.sha256) === null) return false;
  if (manifest.sizeBytes !== undefined && manifest.sizeBytes !== null) {
    if (typeof manifest.sizeBytes !== "number") return false;
    if (
      !Number.isSafeInteger(manifest.sizeBytes) ||
      manifest.sizeBytes <= 0 ||
      manifest.sizeBytes > MAX_APK_SIZE_BYTES
    ) {
      return false;
    }
  }
  return true;
}
