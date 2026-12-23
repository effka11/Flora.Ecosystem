/**
 * Pure wrapper over the native `FloraFiles` module.
 *
 * The native side owns the document picker, the module cache and the authoritative limits.
 * This layer normalizes options, validates the frozen result contract, and rejects URIs that
 * cannot belong to the module cache before a native call. It has no Expo or React Native
 * imports, so the contract is unit-testable with a fake native module.
 */

export type FloraFileAsset = {
  uri: string;
  name: string;
  mimeType: string;
  sizeBytes: number;
};

export type PickDocumentsOptions = {
  multiple?: boolean;
  mimeTypes?: string[];
};

export type FloraFileInfo = {
  exists: boolean;
  sizeBytes: number;
  mimeType: string | null;
};

export type FloraFilesPickRequest = {
  multiple: boolean;
  mimeTypes: string[];
};

/**
 * Native surface of the module. `unknown` results are validated here instead of trusting the
 * platform bridge, so a broken native contract fails with a typed error rather than leaking
 * malformed objects to consumers.
 */
export type FloraFilesNativeModule = {
  pickDocuments(options: FloraFilesPickRequest): Promise<unknown>;
  getInfo(uri: string): Promise<unknown>;
  deleteCacheFile(uri: string): Promise<void>;
  clearCache(): Promise<void>;
};

export type FloraFilesErrorCode =
  | "module_unavailable"
  | "invalid_options"
  | "invalid_response"
  | "outside_cache"
  | "file_too_large"
  | "selection_too_large"
  | "pick_in_progress"
  | "read_failed"
  | "write_failed";

export class FloraFilesError extends Error {
  readonly code: FloraFilesErrorCode;

  constructor(code: FloraFilesErrorCode, message: string) {
    super(message);
    this.name = "FloraFilesError";
    this.code = code;
  }
}

/** Must match `FloraFilesLimits.CACHE_DIRECTORY_NAME` on Android and iOS. */
export const FLORA_FILES_CACHE_DIRECTORY = "flora_files";

export const MAX_FILE_BYTES = 64 * 1024 * 1024;
export const MAX_SELECTION_BYTES = 256 * 1024 * 1024;
export const MAX_FILE_NAME_LENGTH = 128;
export const DEFAULT_FILE_NAME = "file";
export const DEFAULT_MIME_TYPE_FILTER = "*/*";

const FILE_SCHEME_PREFIX = "file://";

const CONTROL_CHARACTERS = /[\u0000-\u001F\u007F-\u009F]/g;
const ASCII_WHITESPACE_RUN = /[ \t\n\r\u000B\u000C]+/g;
const NAME_EDGE_CHARACTERS = /^[ \t\n\r\u000B\u000C.]+|[ \t\n\r\u000B\u000C.]+$/g;

export type FloraFilesApi = {
  pickDocuments(options?: PickDocumentsOptions): Promise<FloraFileAsset[]>;
  getInfo(uri: string): Promise<FloraFileInfo>;
  deleteCacheFile(uri: string): Promise<void>;
  clearCache(): Promise<void>;
};

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function lastPathSegment(value: string): string {
  const segments = value.split(/[/\\]/);
  for (let index = segments.length - 1; index >= 0; index -= 1) {
    if (segments[index].length > 0) {
      return segments[index];
    }
  }
  return "";
}

function trimNameEdges(value: string): string {
  return value.replace(NAME_EDGE_CHARACTERS, "");
}

function truncateName(value: string): string {
  if (value.length <= MAX_FILE_NAME_LENGTH) {
    return value;
  }
  let truncated = value.slice(0, MAX_FILE_NAME_LENGTH);
  const lastCodeUnit = truncated.charCodeAt(truncated.length - 1);
  if (lastCodeUnit >= 0xd800 && lastCodeUnit <= 0xdbff) {
    truncated = truncated.slice(0, -1);
  }
  return truncated;
}

/**
 * Produces a display name that cannot address a directory on either platform:
 * the last path segment wins, ISO control characters are removed, runs of ASCII spaces
 * collapse to one space, leading and trailing whitespace/dots are trimmed, and the
 * result is capped at `MAX_FILE_NAME_LENGTH` UTF-16 code units. The fallback is `file`.
 *
 * Native code mirrors these rules when it creates the cache file; applying them again
 * to a native result is idempotent.
 */
export function sanitizeFloraFileName(raw: string): string {
  const segment = lastPathSegment(raw).replace(CONTROL_CHARACTERS, "");
  const collapsed = segment.replace(ASCII_WHITESPACE_RUN, " ");
  const bounded = trimNameEdges(truncateName(trimNameEdges(collapsed)));
  return bounded.length > 0 ? bounded : DEFAULT_FILE_NAME;
}

function invalidOptions(message: string): FloraFilesError {
  return new FloraFilesError("invalid_options", message);
}

function invalidResponse(message: string): FloraFilesError {
  return new FloraFilesError("invalid_response", message);
}

function outsideCache(message: string): FloraFilesError {
  return new FloraFilesError("outside_cache", message);
}

function normalizePickOptions(input?: PickDocumentsOptions): FloraFilesPickRequest {
  if (input === undefined) {
    return { multiple: false, mimeTypes: [DEFAULT_MIME_TYPE_FILTER] };
  }

  const options: unknown = input;
  if (!isPlainObject(options)) {
    throw invalidOptions("Document picker options must be an object.");
  }

  const multipleValue = options.multiple;
  if (multipleValue !== undefined && typeof multipleValue !== "boolean") {
    throw invalidOptions("`multiple` must be a boolean when provided.");
  }
  const multiple = multipleValue === true;

  const mimeValues = options.mimeTypes;
  if (mimeValues === undefined) {
    return { multiple, mimeTypes: [DEFAULT_MIME_TYPE_FILTER] };
  }
  if (!Array.isArray(mimeValues)) {
    throw invalidOptions("`mimeTypes` must be an array of strings when provided.");
  }

  const mimeTypes: string[] = [];
  for (const entry of mimeValues) {
    if (typeof entry !== "string") {
      throw invalidOptions("`mimeTypes` must contain only strings.");
    }
    const normalized = entry.trim().toLowerCase();
    if (normalized.length === 0 || mimeTypes.includes(normalized)) {
      continue;
    }
    mimeTypes.push(normalized);
  }

  return {
    multiple,
    mimeTypes: mimeTypes.length > 0 ? mimeTypes : [DEFAULT_MIME_TYPE_FILTER],
  };
}

/**
 * Lexical pre-check of the cache-only contract. The native side resolves the URI and
 * checks canonical containment; this guard catches obvious non-cache inputs without a
 * bridge round-trip and on platforms where the native module is absent.
 */
function assertCacheFileUri(value: unknown): string {
  if (typeof value !== "string" || !value.startsWith(FILE_SCHEME_PREFIX)) {
    throw outsideCache("Only file:// URIs inside the flora_files cache are accepted.");
  }

  let decoded: string;
  try {
    decoded = decodeURIComponent(value);
  } catch {
    throw outsideCache("The file URI is malformed.");
  }

  if (!decoded.startsWith(FILE_SCHEME_PREFIX) || decoded.includes("\u0000")) {
    throw outsideCache("Only file:// URIs inside the flora_files cache are accepted.");
  }

  const segments = decoded.slice(FILE_SCHEME_PREFIX.length).split("/");
  if (segments.some((segment) => segment === "..")) {
    throw outsideCache("Path traversal is not allowed in a cache file URI.");
  }

  const cacheIndex = segments.lastIndexOf(FLORA_FILES_CACHE_DIRECTORY);
  if (cacheIndex < 0 || cacheIndex === segments.length - 1) {
    throw outsideCache("Only files inside the flora_files cache are accepted.");
  }

  return value;
}

function normalizeAssets(result: unknown, multiple: boolean): FloraFileAsset[] {
  if (!Array.isArray(result)) {
    throw invalidResponse("The native document picker returned a non-array result.");
  }

  const assets: FloraFileAsset[] = [];
  for (const entry of result) {
    if (!isPlainObject(entry)) {
      throw invalidResponse("The native document picker returned a malformed asset.");
    }

    const uri = entry.uri;
    const name = entry.name;
    const mimeType = entry.mimeType;
    const sizeBytes = entry.sizeBytes;

    if (typeof uri !== "string" || typeof name !== "string" || typeof mimeType !== "string") {
      throw invalidResponse("A picked document must carry string uri, name and mimeType.");
    }
    if (typeof sizeBytes !== "number" || !Number.isSafeInteger(sizeBytes) || sizeBytes < 0) {
      throw invalidResponse("A picked document must carry a non-negative integer sizeBytes.");
    }

    assets.push({
      uri: assertCacheFileUri(uri),
      name: sanitizeFloraFileName(name),
      mimeType,
      sizeBytes,
    });
  }

  const selected = multiple ? assets : assets.slice(0, 1);
  let totalBytes = 0;
  for (const asset of selected) {
    if (asset.sizeBytes > MAX_FILE_BYTES) {
      throw new FloraFilesError(
        "file_too_large",
        `A picked document exceeds the ${MAX_FILE_BYTES} byte per-file limit.`,
      );
    }
    totalBytes += asset.sizeBytes;
    if (totalBytes > MAX_SELECTION_BYTES) {
      throw new FloraFilesError(
        "selection_too_large",
        `The selection exceeds the ${MAX_SELECTION_BYTES} byte total limit.`,
      );
    }
  }

  return selected;
}

function normalizeFileInfo(result: unknown): FloraFileInfo {
  if (!isPlainObject(result)) {
    throw invalidResponse("The native cache info call returned a malformed result.");
  }

  const exists = result.exists;
  const sizeBytes = result.sizeBytes;
  const mimeType = result.mimeType;

  if (typeof exists !== "boolean") {
    throw invalidResponse("`exists` must be a boolean.");
  }
  if (typeof sizeBytes !== "number" || !Number.isSafeInteger(sizeBytes) || sizeBytes < 0) {
    throw invalidResponse("`sizeBytes` must be a non-negative integer.");
  }
  if (mimeType !== null && typeof mimeType !== "string") {
    throw invalidResponse("`mimeType` must be a string or null.");
  }

  return { exists, sizeBytes, mimeType };
}

function requireNative(native: FloraFilesNativeModule | null): FloraFilesNativeModule {
  if (native === null) {
    throw new FloraFilesError(
      "module_unavailable",
      "flora-files is unavailable: the native module is not part of this build.",
    );
  }
  return native;
}

export function createFloraFilesApi(native: FloraFilesNativeModule | null): FloraFilesApi {
  return {
    async pickDocuments(options?: PickDocumentsOptions): Promise<FloraFileAsset[]> {
      const request = normalizePickOptions(options);
      const nativeModule = requireNative(native);
      const result: unknown = await nativeModule.pickDocuments(request);
      return normalizeAssets(result, request.multiple);
    },

    async getInfo(uri: string): Promise<FloraFileInfo> {
      const cacheUri = assertCacheFileUri(uri);
      const nativeModule = requireNative(native);
      const result: unknown = await nativeModule.getInfo(cacheUri);
      return normalizeFileInfo(result);
    },

    async deleteCacheFile(uri: string): Promise<void> {
      const cacheUri = assertCacheFileUri(uri);
      const nativeModule = requireNative(native);
      await nativeModule.deleteCacheFile(cacheUri);
    },

    async clearCache(): Promise<void> {
      const nativeModule = requireNative(native);
      await nativeModule.clearCache();
    },
  };
}
