import { describe, expect, it, vi } from "vitest";

// `message_images` is a device module; only its pure helpers are exercised here.
vi.mock("expo-file-system", () => ({
  getInfoAsync: vi.fn(async () => ({ exists: false, size: null })),
}));

vi.mock("react-native-compressor", () => ({
  Image: { compress: vi.fn(async (uri: string) => uri) },
}));

const {
  MAX_MESSAGE_IMAGE_BYTES,
  MAX_MESSAGE_IMAGES,
  isSupportedMessageImageAsset,
  messageImageAttachError,
  normalizeMimeType,
} = await import("./message_images");

describe("message image limits", () => {
  it("keeps the caps shared with web and the API", () => {
    expect(MAX_MESSAGE_IMAGES).toBe(10);
    expect(MAX_MESSAGE_IMAGE_BYTES).toBe(5 * 1024 * 1024);
  });
});

describe("messageImageAttachError", () => {
  it("stays silent when at least one image was added", () => {
    expect(messageImageAttachError({ added: 1, skippedInvalid: 3, skippedLimit: 2 })).toBeNull();
  });

  it("reports the cap when every selected image exceeded it", () => {
    expect(messageImageAttachError({ added: 0, skippedInvalid: 0, skippedLimit: 2 })).toBe(
      `Можно прикрепить не более ${MAX_MESSAGE_IMAGES} фото.`,
    );
  });

  it("prefers the cap message when both cap and invalid assets were skipped", () => {
    expect(messageImageAttachError({ added: 0, skippedInvalid: 1, skippedLimit: 1 })).toBe(
      `Можно прикрепить не более ${MAX_MESSAGE_IMAGES} фото.`,
    );
  });

  it("reports unsupported assets when nothing was added", () => {
    expect(messageImageAttachError({ added: 0, skippedInvalid: 2, skippedLimit: 0 })).toBe(
      "Можно прикреплять только изображения до 5 МБ.",
    );
  });

  it("returns null for an empty selection", () => {
    expect(messageImageAttachError({ added: 0, skippedInvalid: 0, skippedLimit: 0 })).toBeNull();
  });
});

describe("isSupportedMessageImageAsset", () => {
  it("accepts every image mime type the camera module can return", () => {
    for (const mimeType of ["image/jpeg", "image/png", "image/webp", "image/heic"]) {
      expect(isSupportedMessageImageAsset({ mimeType, fileName: "photo" })).toBe(true);
    }
  });

  it("rejects non-image mime types", () => {
    expect(isSupportedMessageImageAsset({ mimeType: "video/mp4", fileName: "clip.mp4" })).toBe(
      false,
    );
    expect(isSupportedMessageImageAsset({ mimeType: "application/pdf", fileName: "doc.pdf" })).toBe(
      false,
    );
  });

  it("ignores case and mime parameters before deciding", () => {
    expect(
      isSupportedMessageImageAsset({ mimeType: "IMAGE/JPEG; charset=binary", fileName: "photo" }),
    ).toBe(true);
    expect(
      isSupportedMessageImageAsset({ mimeType: "VIDEO/MP4; charset=binary", fileName: "clip" }),
    ).toBe(false);
  });

  it("keeps assets with an empty mime type for JPEG re-encoding", () => {
    expect(isSupportedMessageImageAsset({ mimeType: "", fileName: "provider-asset" })).toBe(true);
    expect(isSupportedMessageImageAsset({ mimeType: "   ", fileName: "" })).toBe(true);
  });
});

describe("normalizeMimeType", () => {
  it("accepts allowed image types regardless of case and parameters", () => {
    expect(normalizeMimeType("image/jpeg", null)).toBe("image/jpeg");
    expect(normalizeMimeType("IMAGE/PNG; charset=utf-8", null)).toBe("image/png");
  });

  it("falls back to the file extension when the mime type is missing", () => {
    expect(normalizeMimeType("", "photo.jpg")).toBe("image/jpeg");
    expect(normalizeMimeType(null, "photo.JPEG")).toBe("image/jpeg");
    expect(normalizeMimeType(undefined, "photo.png")).toBe("image/png");
    expect(normalizeMimeType(null, "photo.webp")).toBe("image/webp");
  });

  it("returns null for unsupported or unknown media", () => {
    expect(normalizeMimeType("video/mp4", "clip.mp4")).toBeNull();
    expect(normalizeMimeType("image/heic", "photo.heic")).toBeNull();
    expect(normalizeMimeType(null, "archive.zip")).toBeNull();
    expect(normalizeMimeType(null, null)).toBeNull();
  });
});
