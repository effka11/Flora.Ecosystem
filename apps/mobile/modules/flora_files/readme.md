# flora-files

Native document picker and cache importer for the Flora mobile shell (Expo native module,
Android Kotlin + iOS Swift). This is a foundation module for the native shell (`P7-4`); the
current Expo screens keep using `expo-document-picker` / `expo-file-system` until that
migration.

## Public API

The TypeScript wrapper in `src/index.ts` is the usage surface:

- `pickDocuments(options?: { multiple?: boolean; mimeTypes?: string[] }): Promise<FloraFileAsset[]>`
- `getInfo(uri: string): Promise<{ exists: boolean; sizeBytes: number; mimeType: string | null }>`
- `deleteCacheFile(uri: string): Promise<void>`
- `clearCache(): Promise<void>`
- `FloraFileAsset = { uri: string; name: string; mimeType: string; sizeBytes: number }`

Defaults: `multiple: false`, `mimeTypes: ["*/*"]`. Cancelling the picker resolves with an
empty array. Returned `uri` values are always `file://` URIs inside the module cache.

Errors reject with an `Error` carrying a `code`:

| code | meaning |
| --- | --- |
| `module_unavailable` | the native module is not part of this build |
| `invalid_options` | runtime options do not match the contract |
| `invalid_response` | the native bridge returned a malformed result |
| `outside_cache` | the URI is not a `file://` URI inside `flora_files` |
| `file_too_large` | one file exceeds 64 MiB |
| `selection_too_large` | the selection exceeds 256 MiB |
| `pick_in_progress` | a picker session is already open |
| `read_failed` / `write_failed` | platform I/O failure or unavailable cache |

## Configuration plugin: not needed

No config plugin is shipped for this module.

- **Android:** the storage access framework (`ActivityResultContracts.OpenDocument` /
  `OpenMultipleDocuments`) returns user-selected documents through a transient content
  grant. No manifest permission is required, and the module reads those grants only to
  copy the stream into the app cache.
- **iOS:** `UIDocumentPickerViewController(forOpeningContentTypes:asCopy:)` imports a
  user-selected file into the app sandbox. iOS defines no usage-description key for
  document import, and the module never requests access to the photo library or the
  documents directory.

`apps/mobile/plugins/` stays untouched; device permissions and `Info.plist` keys are not
part of this surface.

## Cache and limits

- Cache directory: `cache/flora_files` (`Caches/flora_files` on iOS), owned exclusively by
  the module.
- Per-file cap: 64 MiB. Total selection cap: 256 MiB (inclusive; four 64 MiB files are
  allowed). The TypeScript wrapper re-checks the caps and sanitizes returned names
  defensively; the native side remains authoritative.
- The import is all-or-nothing: on any failure the files copied during that call are
  deleted.
- Display names are reduced to the last path segment, ISO control characters are removed,
  runs of ASCII spaces collapse to one space, whitespace and dots are trimmed at both
  edges, and the name is capped at 128 UTF-16 code units. The fallback name is `file`.
  Collisions get a `-1`, `-2`, ... suffix before the extension.
- `getInfo` and `deleteCacheFile` accept only `file://` URIs that resolve inside the module
  cache. The TypeScript wrapper rejects non-file and traversal URIs before the bridge; the
  native side resolves canonical paths and symlinks and rejects everything outside the
  cache. `deleteCacheFile` on a missing file is a no-op.

## Platform notes

- Android uses the platform `OpenDocument` contract for a single pick and
  `OpenMultipleDocuments` for `multiple: true`, both with the MIME list in
  `Intent.EXTRA_MIME_TYPES`. Names and sizes come from `OpenableColumns`, the MIME type
  from `ContentResolver.getType` (falling back to the file extension).
- iOS uses `UIDocumentPickerViewController` with `asCopy: true` and `UTType` filters. The
  MIME type comes from the resource values, falling back to the file extension.
- Both platforms serialize cache mutations (Kotlin `@Synchronized`, a serial dispatch
  queue in Swift). Copies run off the Android main thread; iOS copies in the picker
  delegate because the `asCopy` URLs are only valid there.

## Tests

The pure wrapper is tested with a fake native module:

```sh
cd apps/mobile
npx vitest run --config modules/flora_files/vitest.config.ts
```

The module is not referenced from `apps/mobile/package.json` yet; wiring and native
compilation are done by the orchestrator after the wave.
