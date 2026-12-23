import { requireOptionalNativeModule } from "expo-modules-core";

import { createFloraFilesApi } from "./flora_files";
import type { FloraFilesApi, FloraFilesNativeModule } from "./flora_files";

export {
  DEFAULT_FILE_NAME,
  DEFAULT_MIME_TYPE_FILTER,
  FLORA_FILES_CACHE_DIRECTORY,
  FloraFilesError,
  MAX_FILE_BYTES,
  MAX_FILE_NAME_LENGTH,
  MAX_SELECTION_BYTES,
  sanitizeFloraFileName,
} from "./flora_files";
export type {
  FloraFileAsset,
  FloraFileInfo,
  FloraFilesErrorCode,
  PickDocumentsOptions,
} from "./flora_files";

const native = requireOptionalNativeModule<FloraFilesNativeModule>("FloraFiles");

const api: FloraFilesApi = createFloraFilesApi(native);

/**
 * Opens the platform document picker, copies the selection into the `flora_files` cache
 * directory and resolves with the imported assets. Cancelling resolves with an empty array.
 * Defaults: a single document and the default wildcard MIME filter.
 */
export const pickDocuments = api.pickDocuments;

/**
 * Describes a cached file. Only `file://` URIs inside the module cache are accepted;
 * any other URI is rejected with `outside_cache` before the platform is called.
 */
export const getInfo = api.getInfo;

/** Deletes one cached file. Missing files are a no-op. */
export const deleteCacheFile = api.deleteCacheFile;

/** Deletes every file imported into the module cache. */
export const clearCache = api.clearCache;
