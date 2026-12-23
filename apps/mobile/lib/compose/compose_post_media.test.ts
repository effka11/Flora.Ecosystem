import { describe, expect, it, vi } from "vitest";

// The hook module is a device module; only its pure mime helpers are tested.
vi.mock("expo-file-system", () => ({
  getInfoAsync: vi.fn(async () => ({ exists: false, size: null })),
}));

vi.mock("react-native-compressor", () => ({
  Image: { compress: vi.fn(async (uri: string) => uri) },
}));

vi.mock("flora-camera", () => ({
  FloraCameraError: class FloraCameraError extends Error {},
  pickImage: vi.fn(async () => []),
}));

const { normalizeImageMime, normalizeVideoMime } = await import("./use_compose_post_media");
const { MAX_POST_IMAGES, MAX_POST_IMAGE_BYTES, MAX_POST_VIDEO_BYTES } = await import(
  "@/lib/compose/compose_modes"
);

describe("post media limits", () => {
  it("keeps the caps shared with web and the API", () => {
    expect(MAX_POST_IMAGES).toBe(10);
    expect(MAX_POST_IMAGE_BYTES).toBe(5 * 1024 * 1024);
    expect(MAX_POST_VIDEO_BYTES).toBe(200 * 1024 * 1024);
  });
});

describe("normalizeImageMime", () => {
  it("accepts allowed image types regardless of case and parameters", () => {
    expect(normalizeImageMime("image/jpeg")).toBe("image/jpeg");
    expect(normalizeImageMime("IMAGE/WEBP; charset=binary")).toBe("image/webp");
  });

  it("falls back to the file extension when the mime type is missing", () => {
    expect(normalizeImageMime("", "photo.jpg")).toBe("image/jpeg");
    expect(normalizeImageMime(null, "photo.JPEG")).toBe("image/jpeg");
    expect(normalizeImageMime(undefined, "photo.png")).toBe("image/png");
    expect(normalizeImageMime(null, "photo.webp")).toBe("image/webp");
  });

  it("returns null for non-image media", () => {
    expect(normalizeImageMime("video/mp4", "clip.mp4")).toBeNull();
    expect(normalizeImageMime("image/heic", "photo.heic")).toBeNull();
    expect(normalizeImageMime(null, null)).toBeNull();
  });
});

describe("normalizeVideoMime", () => {
  it("accepts allowed video types regardless of case and parameters", () => {
    expect(normalizeVideoMime("video/mp4")).toBe("video/mp4");
    expect(normalizeVideoMime("VIDEO/QUICKTIME; charset=binary")).toBe("video/quicktime");
  });

  it("falls back to the file extension when the mime type is missing", () => {
    expect(normalizeVideoMime("", "clip.mp4")).toBe("video/mp4");
    expect(normalizeVideoMime(null, "clip.m4v")).toBe("video/mp4");
    expect(normalizeVideoMime(undefined, "clip.MOV")).toBe("video/quicktime");
    expect(normalizeVideoMime(null, "clip.webm")).toBe("video/webm");
    expect(normalizeVideoMime(null, "clip.mkv")).toBe("video/x-matroska");
  });

  it("returns null for non-video media", () => {
    expect(normalizeVideoMime("image/jpeg", "photo.jpg")).toBeNull();
    expect(normalizeVideoMime("application/octet-stream", "archive.zip")).toBeNull();
    expect(normalizeVideoMime(null, null)).toBeNull();
  });
});
