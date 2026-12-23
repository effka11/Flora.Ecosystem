import { requireOptionalNativeModule } from "expo-modules-core";

export type FloraCameraSource = "camera" | "gallery";

export type FloraCameraMediaType = "images" | "videos" | "all";

export type FloraCameraPickOptions = {
  source: FloraCameraSource;
  allowsMultiple?: boolean;
  mediaType?: FloraCameraMediaType;
};

export type FloraCameraAsset = {
  uri: string;
  fileName: string;
  mimeType: string;
  width: number;
  height: number;
  sizeBytes: number;
};

export type FloraPermission = {
  granted: boolean;
  canAskAgain: boolean;
};

/**
 * Stable error taxonomy shared by the TypeScript wrapper and the native modules.
 * `native_failure` is the wrapper-side fallback for malformed payloads and
 * unexpected native errors; specific native codes are passed through unchanged.
 */
export type FloraCameraErrorCode =
  | "module_unavailable"
  | "invalid_options"
  | "permission_denied"
  | "camera_unavailable"
  | "picker_busy"
  | "asset_too_large"
  | "asset_unsupported_type"
  | "asset_copy_failed"
  | "native_failure";

export class FloraCameraError extends Error {
  readonly code: FloraCameraErrorCode;

  constructor(code: FloraCameraErrorCode, message: string) {
    super(message);
    this.name = "FloraCameraError";
    this.code = code;
  }
}

const NATIVE_MODULE_NAME = "FloraCamera";
const MAX_ASSET_BYTES = 512 * 1024 * 1024;
const MAX_FILE_NAME_LENGTH = 120;
const CONTROL_CHARACTERS = /[\u0000-\u001f\u007f]/g;
const PATH_SEPARATORS = /[/\\]/g;

const ALLOWED_MIME_TYPES: ReadonlySet<string> = new Set([
  "image/jpeg",
  "image/png",
  "image/webp",
  "image/heic",
  "video/mp4",
  "video/quicktime",
]);

const MIME_EXTENSIONS: Readonly<Record<string, string>> = {
  "image/jpeg": "jpg",
  "image/png": "png",
  "image/webp": "webp",
  "image/heic": "heic",
  "video/mp4": "mp4",
  "video/quicktime": "mov",
};

const ERROR_MESSAGES: Readonly<Record<FloraCameraErrorCode, string>> = {
  module_unavailable: "The Flora camera module is not available in this build.",
  invalid_options: "Flora camera options are invalid.",
  permission_denied: "Camera permission is not granted.",
  camera_unavailable: "The device camera is unavailable.",
  picker_busy: "Another Flora camera picker is already open.",
  asset_too_large: "The selected asset exceeds the 512 MiB limit.",
  asset_unsupported_type: "The selected asset type is not supported.",
  asset_copy_failed: "The selected asset could not be copied.",
  native_failure: "The Flora camera module failed.",
};

const ERROR_CODES: ReadonlySet<string> = new Set(Object.keys(ERROR_MESSAGES));

type NormalizedPickOptions = {
  source: FloraCameraSource;
  allowsMultiple: boolean;
  mediaType: FloraCameraMediaType;
};

type FloraCameraNative = {
  pickImage(options: NormalizedPickOptions): Promise<unknown>;
  getCameraPermissions(): Promise<unknown>;
  requestCameraPermissions(): Promise<unknown>;
};

function nativeModule(): FloraCameraNative | null {
  return requireOptionalNativeModule<FloraCameraNative>(NATIVE_MODULE_NAME);
}

function requireNativeModule(): FloraCameraNative {
  const native = nativeModule();
  if (!native) {
    throw new FloraCameraError(
      "module_unavailable",
      ERROR_MESSAGES.module_unavailable,
    );
  }
  return native;
}

function isFloraCameraErrorCode(value: string): value is FloraCameraErrorCode {
  return ERROR_CODES.has(value);
}

function errorCode(error: unknown): string | null {
  if (typeof error !== "object" || error === null) return null;
  const code = (error as { code?: unknown }).code;
  return typeof code === "string" ? code : null;
}

function toFloraCameraError(error: unknown): FloraCameraError {
  if (error instanceof FloraCameraError) return error;
  const code = errorCode(error);
  if (code !== null && isFloraCameraErrorCode(code)) {
    return new FloraCameraError(code, ERROR_MESSAGES[code]);
  }
  return new FloraCameraError("native_failure", ERROR_MESSAGES.native_failure);
}

function invalidOptions(): FloraCameraError {
  return new FloraCameraError("invalid_options", ERROR_MESSAGES.invalid_options);
}

function normalizeOptions(options: FloraCameraPickOptions): NormalizedPickOptions {
  if (typeof options !== "object" || options === null) {
    throw invalidOptions();
  }
  const source = options.source;
  if (source !== "camera" && source !== "gallery") {
    throw invalidOptions();
  }
  const mediaType = options.mediaType ?? "images";
  if (mediaType !== "images" && mediaType !== "videos" && mediaType !== "all") {
    throw invalidOptions();
  }
  const allowsMultiple = options.allowsMultiple ?? false;
  if (typeof allowsMultiple !== "boolean") {
    throw invalidOptions();
  }
  // The camera path is a single photo capture on both platforms.
  if (source === "camera" && mediaType === "videos") {
    throw invalidOptions();
  }
  return {
    source,
    mediaType,
    allowsMultiple: source === "camera" ? false : allowsMultiple,
  };
}

function normalizeMimeType(value: string): string {
  return value.split(";")[0].trim().toLowerCase();
}

function fileExtensionForMimeType(mimeType: string): string {
  return MIME_EXTENSIONS[mimeType] ?? "bin";
}

/**
 * Keeps only the final path segment, removes path separators and control
 * characters, and guarantees a non-empty, non-traversal file name.
 */
function sanitizeFileName(value: string, mimeType: string): string {
  const segments = value.split(/[/\\]/);
  const lastSegment = segments[segments.length - 1] ?? "";
  let fileName = lastSegment
    .replace(CONTROL_CHARACTERS, "")
    .replace(PATH_SEPARATORS, "")
    .trim();
  if (fileName.length > MAX_FILE_NAME_LENGTH) {
    fileName = fileName.slice(0, MAX_FILE_NAME_LENGTH);
  }
  if (fileName.length === 0 || fileName === "." || fileName === "..") {
    return `asset.${fileExtensionForMimeType(mimeType)}`;
  }
  if (!fileName.includes(".")) {
    return `${fileName}.${fileExtensionForMimeType(mimeType)}`;
  }
  return fileName;
}

function requireString(value: unknown): string {
  if (typeof value !== "string" || value.length === 0) {
    throw new FloraCameraError("native_failure", ERROR_MESSAGES.native_failure);
  }
  return value;
}

function requireNonNegativeNumber(value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0) {
    throw new FloraCameraError("native_failure", ERROR_MESSAGES.native_failure);
  }
  return value;
}

function normalizeAsset(raw: unknown): FloraCameraAsset {
  if (typeof raw !== "object" || raw === null) {
    throw new FloraCameraError("native_failure", ERROR_MESSAGES.native_failure);
  }
  const asset = raw as Record<string, unknown>;
  const uri = requireString(asset.uri);
  if (!uri.startsWith("file://")) {
    throw new FloraCameraError("native_failure", ERROR_MESSAGES.native_failure);
  }
  const mimeType = normalizeMimeType(requireString(asset.mimeType));
  if (!ALLOWED_MIME_TYPES.has(mimeType)) {
    throw new FloraCameraError(
      "asset_unsupported_type",
      ERROR_MESSAGES.asset_unsupported_type,
    );
  }
  const sizeBytes = requireNonNegativeNumber(asset.sizeBytes);
  if (sizeBytes > MAX_ASSET_BYTES) {
    throw new FloraCameraError("asset_too_large", ERROR_MESSAGES.asset_too_large);
  }
  return {
    uri,
    fileName: sanitizeFileName(requireString(asset.fileName), mimeType),
    mimeType,
    width: requireNonNegativeNumber(asset.width),
    height: requireNonNegativeNumber(asset.height),
    sizeBytes,
  };
}

function normalizeAssetList(raw: unknown): FloraCameraAsset[] {
  if (!Array.isArray(raw)) {
    throw new FloraCameraError("native_failure", ERROR_MESSAGES.native_failure);
  }
  return raw.map(normalizeAsset);
}

function normalizePermission(raw: unknown): FloraPermission {
  if (typeof raw !== "object" || raw === null) {
    throw new FloraCameraError("native_failure", ERROR_MESSAGES.native_failure);
  }
  const permission = raw as Record<string, unknown>;
  if (
    typeof permission.granted !== "boolean" ||
    typeof permission.canAskAgain !== "boolean"
  ) {
    throw new FloraCameraError("native_failure", ERROR_MESSAGES.native_failure);
  }
  return {
    granted: permission.granted,
    canAskAgain: permission.canAskAgain,
  };
}

/**
 * Opens the system camera or gallery picker and copies every selected asset
 * into the app cache directory `flora_camera`.
 *
 * A user cancel resolves to an empty array. The camera path captures a single
 * photo, so `allowsMultiple` applies to the gallery only. Assets above 512 MiB
 * and MIME types outside `image/jpeg`, `image/png`, `image/webp`, `image/heic`,
 * `video/mp4`, `video/quicktime` are rejected with a stable error code.
 */
export async function pickImage(
  options: FloraCameraPickOptions,
): Promise<FloraCameraAsset[]> {
  const normalized = normalizeOptions(options);
  const native = requireNativeModule();
  let result: unknown;
  try {
    result = await native.pickImage(normalized);
  } catch (error) {
    throw toFloraCameraError(error);
  }
  return normalizeAssetList(result);
}

export async function getCameraPermissions(): Promise<FloraPermission> {
  const native = requireNativeModule();
  let result: unknown;
  try {
    result = await native.getCameraPermissions();
  } catch (error) {
    throw toFloraCameraError(error);
  }
  return normalizePermission(result);
}

export async function requestCameraPermissions(): Promise<FloraPermission> {
  const native = requireNativeModule();
  let result: unknown;
  try {
    result = await native.requestCameraPermissions();
  } catch (error) {
    throw toFloraCameraError(error);
  }
  return normalizePermission(result);
}
