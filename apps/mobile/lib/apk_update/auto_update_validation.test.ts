import { describe, expect, it } from "vitest";
import { isTrustedAutoUpdateManifest } from "@/lib/apk_update/auto_update_validation";

const sha = "a".repeat(64);
const valid = {
  version: "1.2.3",
  versionCode: 1203,
  apkUrl: "https://social.flora-s.net/apk/flora-v1.2.3.apk",
  sha256: sha,
  sizeBytes: 5000,
};

describe("isTrustedAutoUpdateManifest", () => {
  it("accepts official channel manifests for the same version", () => {
    expect(isTrustedAutoUpdateManifest(valid)).toBe(true);
    expect(
      isTrustedAutoUpdateManifest({
        ...valid,
        apkUrl: "https://social.flora-s.net/apk/flora.social-v1.2.3-android-abcdef12.apk",
        sizeBytes: null,
      }),
    ).toBe(true);
    expect(isTrustedAutoUpdateManifest({ ...valid, sizeBytes: undefined })).toBe(true);
  });

  it("rejects untrusted URLs and version mismatches", () => {
    for (const apkUrl of [
      "http://social.flora-s.net/apk/flora-v1.2.3.apk",
      "https://evil.example/apk/flora-v1.2.3.apk",
      "https://social.flora-s.net/apk/flora-v1.2.4.apk",
      "https://social.flora-s.net/apk/flora-v1.2.3.apk?x=1",
      "file:///apk/flora-v1.2.3.apk",
    ]) {
      expect(isTrustedAutoUpdateManifest({ ...valid, apkUrl }), apkUrl).toBe(false);
    }
    expect(isTrustedAutoUpdateManifest({ ...valid, version: "bad version" })).toBe(false);
  });

  it("rejects invalid versionCode, sha256 and size values", () => {
    for (const versionCode of [0, -1, 1.5, Number.NaN, Number.POSITIVE_INFINITY]) {
      expect(isTrustedAutoUpdateManifest({ ...valid, versionCode }), String(versionCode)).toBe(false);
    }
    expect(isTrustedAutoUpdateManifest({ ...valid, sha256: "abc" })).toBe(false);
    for (const sizeBytes of [0, -5, 1.5, 512 * 1024 * 1024 + 1]) {
      expect(isTrustedAutoUpdateManifest({ ...valid, sizeBytes }), String(sizeBytes)).toBe(false);
    }
  });

  it("rejects runtime null and non-string fields without coercion", () => {
    const bad = { ...valid, version: null, apkUrl: null } as unknown as Parameters<
      typeof isTrustedAutoUpdateManifest
    >[0];
    expect(isTrustedAutoUpdateManifest(bad)).toBe(false);
    expect(
      isTrustedAutoUpdateManifest({ ...valid, apkUrl: null } as unknown as typeof valid),
    ).toBe(false);
    expect(
      isTrustedAutoUpdateManifest({ ...valid, version: null } as unknown as typeof valid),
    ).toBe(false);
    expect(
      isTrustedAutoUpdateManifest({ ...valid, sha256: 42 } as unknown as typeof valid),
    ).toBe(false);
  });
});
