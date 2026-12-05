/**
 * Typed client for the FCS-2 v2 media upload route (`FCS2-5a`, `fscp_v2.md`
 * §11). It carries the opaque encrypted stream plus the server-visible part of
 * the §11 `encryption` block; no UI, no crypto.
 *
 * Wire shape mirrors `UploadMediaAssetV2ResultDto` of
 * `flora_messaging_contracts::fscp_v2::media`:
 * - `POST /api/messaging/media-assets` with a `multipart/form-data` body:
 *   `kind`, `toUserUuid`, `encryption` (JSON), optional `durationMs`,
 *   `contentType` and the `file` part.
 *
 * The `encryption` field deliberately omits `keyBase64Url`/`headerBase64Url`:
 * those stay client-side (server DTO denies unknown fields).
 *
 * Every call goes through the Session Coordinator-backed `authorizedFetch` by
 * default; the fetch-shaped seam exists so tests can answer without a session.
 */

import { throwApiRequestError } from "@flora/client-core/api";
import type { FscpMediaStreamEncryptionV2 } from "@flora/client-core/fscp";
import { authorizedFetch } from "@/lib/authorized_fetch";
import type { E2eV2Fetch } from "./messaging_e2e_v2_api";

/** §11 media `kind` accepted by the v2 upload path. */
export type MediaV2Kind = "image" | "voice" | "video";

/** Upload request; `file` is the already-encrypted v2 secretstream. */
export type UploadMessageMediaV2Params = Readonly<{
  kind: MediaV2Kind;
  toUserUuid: string;
  encryption: FscpMediaStreamEncryptionV2;
  durationMs?: number;
  contentType: string;
  file: Blob;
}>;

/** Response of the v2 media upload; `size`/`streamLength` echo the §11 framing. */
export type UploadedMessageMediaV2 = Readonly<{
  mediaAssetUuid: string;
  kind: MediaV2Kind;
  size: number;
  streamLength: number;
}>;

const MEDIA_V2_UPLOAD_PATH = "/api/messaging/media-assets";

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function requireNonEmptyString(value: unknown, field: string): string {
  if (typeof value !== "string" || value.trim().length === 0) {
    throw new Error(`FCS2 v2 media API: ${field} must be a non-empty string.`);
  }
  return value;
}

function requireMediaKind(value: unknown, field: string): MediaV2Kind {
  if (value === "image" || value === "voice" || value === "video") {
    return value;
  }
  throw new Error(`FCS2 v2 media API: ${field} must be one of image, voice, video.`);
}

function requireNonNegativeInteger(value: unknown, field: string): number {
  if (typeof value !== "number" || !Number.isInteger(value) || value < 0) {
    throw new Error(`FCS2 v2 media API: ${field} must be a non-negative integer.`);
  }
  return value;
}

async function readJson(response: Response): Promise<unknown> {
  try {
    return await response.json();
  } catch {
    throw new Error("FCS2 v2 media API: response body is not valid JSON.");
  }
}

function parseUploadedMessageMediaV2(raw: unknown): UploadedMessageMediaV2 {
  if (!isRecord(raw)) {
    throw new Error("FCS2 v2 media API: response must be a JSON object.");
  }
  return {
    mediaAssetUuid: requireNonEmptyString(raw.mediaAssetUuid, "mediaAssetUuid"),
    kind: requireMediaKind(raw.kind, "kind"),
    size: requireNonNegativeInteger(raw.size, "size"),
    streamLength: requireNonNegativeInteger(raw.streamLength, "streamLength"),
  };
}

/**
 * Name the `file` part so its MIME type is visible to the server: a bare `Blob`
 * is sent as `application/octet-stream`. Where `File` is unavailable, the blob
 * is sent as is.
 */
function toFilePart(blob: Blob, contentType: string): Blob {
  if (typeof File === "undefined") return blob;
  return new File([blob], "asset.bin", { type: contentType });
}

/**
 * Upload one encrypted §11 stream. The browser sets the `multipart/form-data`
 * boundary, so no `Content-Type` header is passed here.
 */
export async function uploadMessageMediaV2(
  params: UploadMessageMediaV2Params,
  fetchImpl: E2eV2Fetch = authorizedFetch,
): Promise<UploadedMessageMediaV2> {
  const form = new FormData();
  form.append("kind", params.kind);
  form.append("toUserUuid", params.toUserUuid);
  form.append(
    "encryption",
    JSON.stringify({
      version: params.encryption.version,
      algorithm: params.encryption.algorithm,
      chunkSize: params.encryption.chunkSize,
      size: params.encryption.size,
    }),
  );
  if (params.durationMs !== undefined) {
    form.append("durationMs", String(params.durationMs));
  }
  form.append("contentType", params.contentType);
  form.append("file", toFilePart(params.file, params.contentType));

  const response = await fetchImpl(MEDIA_V2_UPLOAD_PATH, {
    method: "POST",
    body: form,
  });
  if (!response.ok) {
    return throwApiRequestError(response);
  }
  return parseUploadedMessageMediaV2(await readJson(response));
}
