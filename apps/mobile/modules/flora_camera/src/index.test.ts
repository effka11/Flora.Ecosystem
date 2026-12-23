import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  FloraCameraError,
  getCameraPermissions,
  pickImage,
  requestCameraPermissions,
} from "./index";

type FakeNative = {
  pickImage: ReturnType<typeof vi.fn>;
  getCameraPermissions: ReturnType<typeof vi.fn>;
  requestCameraPermissions: ReturnType<typeof vi.fn>;
};

const nativeHolder = vi.hoisted(() => ({
  module: null as unknown,
}));

vi.mock("expo-modules-core", () => ({
  requireOptionalNativeModule: () => nativeHolder.module,
}));

function installNative(): FakeNative {
  const native: FakeNative = {
    pickImage: vi.fn(),
    getCameraPermissions: vi.fn(),
    requestCameraPermissions: vi.fn(),
  };
  nativeHolder.module = native;
  return native;
}

function nativeAsset(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    uri: "file:///data/user/0/social.flora.mobile/cache/flora_camera/photo.jpg",
    fileName: "photo.jpg",
    mimeType: "image/jpeg",
    width: 1024,
    height: 768,
    sizeBytes: 2048,
    ...overrides,
  };
}

beforeEach(() => {
  nativeHolder.module = null;
});

describe("pickImage options", () => {
  it("defaults a gallery pick to one image", async () => {
    const native = installNative();
    native.pickImage.mockResolvedValue([]);

    await expect(pickImage({ source: "gallery" })).resolves.toEqual([]);

    expect(native.pickImage).toHaveBeenCalledWith({
      source: "gallery",
      allowsMultiple: false,
      mediaType: "images",
    });
  });

  it("passes multi-selection and media type through for the gallery", async () => {
    const native = installNative();
    native.pickImage.mockResolvedValue([]);

    await pickImage({ source: "gallery", allowsMultiple: true, mediaType: "all" });

    expect(native.pickImage).toHaveBeenCalledWith({
      source: "gallery",
      allowsMultiple: true,
      mediaType: "all",
    });
  });

  it("keeps the camera path to a single capture", async () => {
    const native = installNative();
    native.pickImage.mockResolvedValue([]);

    await pickImage({ source: "camera", allowsMultiple: true });

    expect(native.pickImage).toHaveBeenCalledWith({
      source: "camera",
      allowsMultiple: false,
      mediaType: "images",
    });
  });

  it("rejects unknown sources without calling the native module", async () => {
    const native = installNative();

    await expect(
      pickImage({ source: "screen" } as unknown as Parameters<typeof pickImage>[0]),
    ).rejects.toMatchObject({ code: "invalid_options" });
    expect(native.pickImage).not.toHaveBeenCalled();
  });

  it("rejects unknown media types without calling the native module", async () => {
    const native = installNative();

    await expect(
      pickImage({
        source: "gallery",
        mediaType: "audio",
      } as unknown as Parameters<typeof pickImage>[0]),
    ).rejects.toBeInstanceOf(FloraCameraError);
    expect(native.pickImage).not.toHaveBeenCalled();
  });

  it("rejects a non-boolean allowsMultiple", async () => {
    installNative();

    await expect(
      pickImage({
        source: "gallery",
        allowsMultiple: "yes",
      } as unknown as Parameters<typeof pickImage>[0]),
    ).rejects.toMatchObject({ code: "invalid_options" });
  });

  it("rejects camera video capture because the camera path is photo-only", async () => {
    const native = installNative();

    await expect(
      pickImage({ source: "camera", mediaType: "videos" }),
    ).rejects.toMatchObject({ code: "invalid_options" });
    expect(native.pickImage).not.toHaveBeenCalled();
  });
});

describe("asset normalization", () => {
  it("normalizes MIME case, parameters and surrounding file-name whitespace", async () => {
    const native = installNative();
    native.pickImage.mockResolvedValue([
      nativeAsset({
        fileName: "  photo.jpg  ",
        mimeType: " IMAGE/JPEG; charset=binary ",
      }),
    ]);

    await expect(pickImage({ source: "gallery" })).resolves.toEqual([
      {
        uri: "file:///data/user/0/social.flora.mobile/cache/flora_camera/photo.jpg",
        fileName: "photo.jpg",
        mimeType: "image/jpeg",
        width: 1024,
        height: 768,
        sizeBytes: 2048,
      },
    ]);
  });

  it("accepts exactly 512 MiB and rejects one byte above it", async () => {
    const native = installNative();
    const limit = 512 * 1024 * 1024;

    native.pickImage.mockResolvedValueOnce([nativeAsset({ sizeBytes: limit })]);
    await expect(pickImage({ source: "gallery" })).resolves.toHaveLength(1);

    native.pickImage.mockResolvedValueOnce([nativeAsset({ sizeBytes: limit + 1 })]);
    await expect(pickImage({ source: "gallery" })).rejects.toMatchObject({
      code: "asset_too_large",
    });
  });

  it("rejects MIME types outside the allowlist", async () => {
    const native = installNative();
    native.pickImage.mockResolvedValueOnce([
      nativeAsset({ fileName: "clip.gif", mimeType: "image/gif" }),
    ]);

    await expect(pickImage({ source: "gallery" })).rejects.toMatchObject({
      code: "asset_unsupported_type",
    });
  });

  it("strips path segments and control characters from file names", async () => {
    const native = installNative();

    native.pickImage.mockResolvedValueOnce([
      nativeAsset({ fileName: "../../etc/pass\u0000wd.jpg" }),
    ]);
    const [sanitized] = await pickImage({ source: "gallery" });
    expect(sanitized.fileName).toBe("passwd.jpg");

    native.pickImage.mockResolvedValueOnce([
      nativeAsset({ fileName: "..\\..\\windows\\evil.png", mimeType: "image/png" }),
    ]);
    const [windows] = await pickImage({ source: "gallery" });
    expect(windows.fileName).toBe("evil.png");
  });

  it("replaces traversal-only and extensionless file names", async () => {
    const native = installNative();

    native.pickImage.mockResolvedValueOnce([nativeAsset({ fileName: ".." })]);
    const [traversal] = await pickImage({ source: "gallery" });
    expect(traversal.fileName).toBe("asset.jpg");

    native.pickImage.mockResolvedValueOnce([nativeAsset({ fileName: "camera" })]);
    const [extensionless] = await pickImage({ source: "gallery" });
    expect(extensionless.fileName).toBe("camera.jpg");
  });

  it("rejects malformed native payloads", async () => {
    const native = installNative();

    native.pickImage.mockResolvedValueOnce({ assets: [] });
    await expect(pickImage({ source: "gallery" })).rejects.toMatchObject({
      code: "native_failure",
    });

    native.pickImage.mockResolvedValueOnce([
      nativeAsset({ uri: "content://media/external/images/1" }),
    ]);
    await expect(pickImage({ source: "gallery" })).rejects.toMatchObject({
      code: "native_failure",
    });

    native.pickImage.mockResolvedValueOnce([nativeAsset({ width: -1 })]);
    await expect(pickImage({ source: "gallery" })).rejects.toMatchObject({
      code: "native_failure",
    });
  });
});

describe("camera permissions", () => {
  it("maps the native permission payload", async () => {
    const native = installNative();
    native.getCameraPermissions.mockResolvedValue({
      granted: true,
      canAskAgain: false,
    });
    native.requestCameraPermissions.mockResolvedValue({
      granted: false,
      canAskAgain: true,
    });

    await expect(getCameraPermissions()).resolves.toEqual({
      granted: true,
      canAskAgain: false,
    });
    await expect(requestCameraPermissions()).resolves.toEqual({
      granted: false,
      canAskAgain: true,
    });
  });

  it("rejects malformed permission payloads", async () => {
    const native = installNative();
    native.getCameraPermissions.mockResolvedValue({ granted: "yes" });

    await expect(getCameraPermissions()).rejects.toMatchObject({
      code: "native_failure",
    });
  });
});

describe("errors", () => {
  it("passes a known native error code through", async () => {
    const native = installNative();
    native.pickImage.mockRejectedValue(
      Object.assign(new Error("Camera permission is not granted."), {
        code: "permission_denied",
      }),
    );

    await expect(pickImage({ source: "camera" })).rejects.toMatchObject({
      code: "permission_denied",
    });
  });

  it("maps an unknown native error to native_failure", async () => {
    const native = installNative();
    native.pickImage.mockRejectedValue(
      Object.assign(new Error("file:///private/path leaked"), {
        code: "E_UNEXPECTED",
      }),
    );

    const error = await pickImage({ source: "gallery" }).catch((cause: unknown) => cause);
    expect(error).toBeInstanceOf(FloraCameraError);
    expect(error).toMatchObject({ code: "native_failure" });
    expect((error as Error).message).not.toContain("file://");
  });

  it("reports a missing native module", async () => {
    await expect(pickImage({ source: "gallery" })).rejects.toMatchObject({
      code: "module_unavailable",
    });
    await expect(getCameraPermissions()).rejects.toMatchObject({
      code: "module_unavailable",
    });
    await expect(requestCameraPermissions()).rejects.toMatchObject({
      code: "module_unavailable",
    });
  });
});
