import { beforeEach, describe, expect, it, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  alert: vi.fn(),
  pickDocuments: vi.fn(),
  pickImage: vi.fn(),
}));

vi.mock("react-native", () => ({
  Alert: { alert: mocks.alert },
}));

vi.mock("flora-files", () => ({
  pickDocuments: mocks.pickDocuments,
}));

vi.mock("flora-camera", () => ({
  pickImage: mocks.pickImage,
}));

const {
  MUSIC_PICKER_BUSY_MESSAGE,
  MUSIC_PICKER_MODULE_UNAVAILABLE_MESSAGE,
  floraCameraAssetToPickedMusicFile,
  floraFileAssetToPickedMusicFile,
  musicPickerAlertMessage,
  musicPickerErrorCode,
  pickMusicAudioFile,
  pickMusicCoverFile,
} = await import("@/lib/music/music_media_pickers");

const FILE_ASSET = {
  uri: "file:///cache/flora_files/track.mp3",
  name: "track.mp3",
  mimeType: "audio/mpeg",
  sizeBytes: 1_234_567,
};

const CAMERA_ASSET = {
  uri: "file:///cache/flora_camera/cover.jpg",
  fileName: "cover.jpg",
  mimeType: "image/jpeg",
  width: 512,
  height: 512,
  sizeBytes: 204_800,
};

function pickerError(code: string): Error & { code: string } {
  return Object.assign(new Error(`picker failed: ${code}`), { code });
}

beforeEach(() => {
  mocks.alert.mockReset();
  mocks.pickDocuments.mockReset();
  mocks.pickImage.mockReset();
});

describe("asset mapping", () => {
  it("maps a flora-files document onto the music upload DTO", () => {
    expect(floraFileAssetToPickedMusicFile(FILE_ASSET)).toEqual({
      uri: FILE_ASSET.uri,
      name: "track.mp3",
      mimeType: "audio/mpeg",
      size: 1_234_567,
    });
  });

  it("maps a flora-camera asset using fileName as the display name", () => {
    expect(floraCameraAssetToPickedMusicFile(CAMERA_ASSET)).toEqual({
      uri: CAMERA_ASSET.uri,
      name: "cover.jpg",
      mimeType: "image/jpeg",
      size: 204_800,
    });
  });
});

describe("error code mapping", () => {
  it("extracts a string code from an error-like object", () => {
    expect(musicPickerErrorCode(pickerError("module_unavailable"))).toBe("module_unavailable");
    expect(musicPickerErrorCode({ code: "pick_in_progress" })).toBe("pick_in_progress");
  });

  it("returns null when no string code is present", () => {
    expect(musicPickerErrorCode(null)).toBeNull();
    expect(musicPickerErrorCode("module_unavailable")).toBeNull();
    expect(musicPickerErrorCode({})).toBeNull();
    expect(musicPickerErrorCode({ code: 42 })).toBeNull();
  });

  it("maps module_unavailable to the rebuild hint", () => {
    expect(musicPickerAlertMessage("module_unavailable")).toBe(
      MUSIC_PICKER_MODULE_UNAVAILABLE_MESSAGE,
    );
    expect(MUSIC_PICKER_MODULE_UNAVAILABLE_MESSAGE).not.toContain("expo-document-picker");
  });

  it("maps a concurrent picker to the busy message", () => {
    expect(musicPickerAlertMessage("pick_in_progress")).toBe(MUSIC_PICKER_BUSY_MESSAGE);
    expect(musicPickerAlertMessage("picker_busy")).toBe(MUSIC_PICKER_BUSY_MESSAGE);
  });

  it("returns null for errors that must be rethrown", () => {
    expect(musicPickerAlertMessage(null)).toBeNull();
    expect(musicPickerAlertMessage("invalid_options")).toBeNull();
    expect(musicPickerAlertMessage("native_failure")).toBeNull();
  });
});

describe("pickMusicAudioFile", () => {
  it("picks a single document with the audio and mp4 filters", async () => {
    mocks.pickDocuments.mockResolvedValueOnce([FILE_ASSET]);

    await expect(pickMusicAudioFile()).resolves.toEqual({
      uri: FILE_ASSET.uri,
      name: "track.mp3",
      mimeType: "audio/mpeg",
      size: 1_234_567,
    });
    expect(mocks.pickDocuments).toHaveBeenCalledWith({
      multiple: false,
      mimeTypes: ["audio/*", "video/mp4"],
    });
  });

  it("returns null when the user cancels", async () => {
    mocks.pickDocuments.mockResolvedValueOnce([]);

    await expect(pickMusicAudioFile()).resolves.toBeNull();
    expect(mocks.alert).not.toHaveBeenCalled();
  });

  it("returns null and alerts when the native module is unavailable", async () => {
    mocks.pickDocuments.mockRejectedValueOnce(pickerError("module_unavailable"));

    await expect(pickMusicAudioFile()).resolves.toBeNull();
    expect(mocks.alert).toHaveBeenCalledWith("Выбор файла", MUSIC_PICKER_MODULE_UNAVAILABLE_MESSAGE);
  });

  it("returns null and alerts when another picker is already open", async () => {
    mocks.pickDocuments.mockRejectedValueOnce(pickerError("pick_in_progress"));

    await expect(pickMusicAudioFile()).resolves.toBeNull();
    expect(mocks.alert).toHaveBeenCalledWith("Выбор файла", MUSIC_PICKER_BUSY_MESSAGE);
  });

  it("rethrows unexpected errors without an alert", async () => {
    const failure = new Error("boom");
    mocks.pickDocuments.mockRejectedValueOnce(failure);

    await expect(pickMusicAudioFile()).rejects.toBe(failure);
    expect(mocks.alert).not.toHaveBeenCalled();
  });
});

describe("pickMusicCoverFile", () => {
  it("picks a single image from the gallery and uses the first asset", async () => {
    mocks.pickImage.mockResolvedValueOnce([CAMERA_ASSET, { ...CAMERA_ASSET, fileName: "other.jpg" }]);

    await expect(pickMusicCoverFile()).resolves.toEqual({
      uri: CAMERA_ASSET.uri,
      name: "cover.jpg",
      mimeType: "image/jpeg",
      size: 204_800,
    });
    expect(mocks.pickImage).toHaveBeenCalledWith({
      source: "gallery",
      mediaType: "images",
      allowsMultiple: false,
    });
  });

  it("returns null when the user cancels", async () => {
    mocks.pickImage.mockResolvedValueOnce([]);

    await expect(pickMusicCoverFile()).resolves.toBeNull();
    expect(mocks.alert).not.toHaveBeenCalled();
  });

  it("returns null and alerts when the native module is unavailable", async () => {
    mocks.pickImage.mockRejectedValueOnce(pickerError("module_unavailable"));

    await expect(pickMusicCoverFile()).resolves.toBeNull();
    expect(mocks.alert).toHaveBeenCalledWith("Выбор файла", MUSIC_PICKER_MODULE_UNAVAILABLE_MESSAGE);
  });

  it("returns null and alerts when the picker is busy", async () => {
    mocks.pickImage.mockRejectedValueOnce(pickerError("picker_busy"));

    await expect(pickMusicCoverFile()).resolves.toBeNull();
    expect(mocks.alert).toHaveBeenCalledWith("Выбор файла", MUSIC_PICKER_BUSY_MESSAGE);
  });

  it("rethrows unexpected errors without an alert", async () => {
    const failure = pickerError("native_failure");
    mocks.pickImage.mockRejectedValueOnce(failure);

    await expect(pickMusicCoverFile()).rejects.toBe(failure);
    expect(mocks.alert).not.toHaveBeenCalled();
  });
});
