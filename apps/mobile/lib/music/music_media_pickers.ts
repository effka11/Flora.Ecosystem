import { Alert } from "react-native";

import type { FloraCameraAsset } from "flora-camera";
import type { FloraFileAsset } from "flora-files";
import type { PickedMusicFile } from "@/lib/music/music_upload";

export const MUSIC_PICKER_MODULE_UNAVAILABLE_MESSAGE =
  "Выбор файлов доступен после пересборки dev build (expo run:android) с нативными модулями Flora.";

export const MUSIC_PICKER_BUSY_MESSAGE =
  "Другое окно выбора уже открыто. Закройте его и попробуйте снова.";

const MUSIC_PICKER_ALERT_TITLE = "Выбор файла";

/** Maps a `flora-files` document asset onto the upload DTO. */
export function floraFileAssetToPickedMusicFile(asset: FloraFileAsset): PickedMusicFile {
  return {
    uri: asset.uri,
    name: asset.name,
    mimeType: asset.mimeType,
    size: asset.sizeBytes,
  };
}

/** Maps a `flora-camera` gallery asset onto the upload DTO. */
export function floraCameraAssetToPickedMusicFile(asset: FloraCameraAsset): PickedMusicFile {
  return {
    uri: asset.uri,
    name: asset.fileName,
    mimeType: asset.mimeType,
    size: asset.sizeBytes,
  };
}

/**
 * Reads the stable `code` of a `FloraFilesError` / `FloraCameraError` without
 * importing the native-backed modules, so the mapping stays unit-testable.
 */
export function musicPickerErrorCode(error: unknown): string | null {
  if (typeof error !== "object" || error === null) return null;
  const code = (error as { code?: unknown }).code;
  return typeof code === "string" ? code : null;
}

/** Returns the alert copy for a picker error code, or null when the error is unexpected. */
export function musicPickerAlertMessage(code: string | null): string | null {
  if (code === "module_unavailable") return MUSIC_PICKER_MODULE_UNAVAILABLE_MESSAGE;
  if (code === "pick_in_progress" || code === "picker_busy") return MUSIC_PICKER_BUSY_MESSAGE;
  return null;
}

function showMusicPickerAlert(code: string | null): boolean {
  const message = musicPickerAlertMessage(code);
  if (message === null) return false;
  Alert.alert(MUSIC_PICKER_ALERT_TITLE, message);
  return true;
}

export async function pickMusicAudioFile(): Promise<PickedMusicFile | null> {
  try {
    const { pickDocuments } = await import("flora-files");
    const assets = await pickDocuments({
      multiple: false,
      mimeTypes: ["audio/*", "video/mp4"],
    });
    const asset = assets[0];
    return asset ? floraFileAssetToPickedMusicFile(asset) : null;
  } catch (error) {
    if (showMusicPickerAlert(musicPickerErrorCode(error))) return null;
    throw error;
  }
}

export async function pickMusicCoverFile(): Promise<PickedMusicFile | null> {
  try {
    const { pickImage } = await import("flora-camera");
    const assets = await pickImage({
      source: "gallery",
      mediaType: "images",
      allowsMultiple: false,
    });
    const asset = assets[0];
    return asset ? floraCameraAssetToPickedMusicFile(asset) : null;
  } catch (error) {
    if (showMusicPickerAlert(musicPickerErrorCode(error))) return null;
    throw error;
  }
}
