/**
 * Host-side HTTP adapters for the v2 device-to-device recovery reads (FCS2 D2D, §10.4).
 *
 * Two owner-scoped GETs: the stored `DeviceRecoveryEnvelopeResponseDto` of the addressed device
 * and the published bundle of one device beside its lifecycle status (`DeviceBundleV2ResponseDto`).
 * The fetch is injected (`authFetch` by default), so this layer carries no session, retry or UI
 * logic. A 404 answers `{ ok: true, found: false }` so the caller keeps waiting; any other non-2xx
 * response becomes an `ok: false` result with the server code; a malformed 2xx body is reported as
 * `code: "malformed"`; a transport failure is not caught and rejects the caller unchanged.
 */

import { authFetch } from "@flora/client-core/api";

/** The fetch-shaped seam; the session-backed `authFetch` by default. */
export type V2RecoveryFetch = (path: string, init?: RequestInit) => Promise<Response>;

/** Everything the envelope read needs; `keyEpochId` and `deviceUuid` travel in the path. */
export type V2RecoveryEnvelopeParams = Readonly<{ keyEpochId: string; deviceUuid: string }>;

/** The recovery-envelope read: absent (404), the parsed contract DTO or the HTTP failure. */
export type V2RecoveryEnvelopeRead =
  | Readonly<{ ok: true; found: false }>
  | Readonly<{
      ok: true;
      found: true;
      envelope: Record<string, unknown>;
      sourceDeviceUuid: string;
      recoveryRequestId: string;
      createdAt: string;
      expiresAt: string;
      expiresAtUnixSeconds: number;
    }>
  | Readonly<{ ok: false; status: number; code: string | null }>;

/** Everything the device-bundle read needs; `keyEpochId` and `deviceUuid` travel in the path. */
export type V2DeviceBundleParams = Readonly<{ keyEpochId: string; deviceUuid: string }>;

/** Server-side lifecycle status of one published device bundle. */
export type V2DeviceBundleStatus = "pending" | "active" | "revoked";

/** The device-bundle read: absent (404), the parsed contract DTO or the HTTP failure. */
export type V2DeviceBundleRead =
  | Readonly<{ ok: true; found: false }>
  | Readonly<{
      ok: true;
      found: true;
      status: V2DeviceBundleStatus;
      bundle: Record<string, unknown>;
    }>
  | Readonly<{ ok: false; status: number; code: string | null }>;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNonBlankString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

function isDeviceBundleStatus(value: unknown): value is V2DeviceBundleStatus {
  return value === "pending" || value === "active" || value === "revoked";
}

/** The first string under `code` or `Code`; `null` when the error body carries none. */
async function readErrorCode(response: Response): Promise<string | null> {
  let body: unknown = null;
  try {
    body = await response.json();
  } catch {
    return null;
  }
  if (!isRecord(body)) return null;
  if (typeof body.code === "string") return body.code;
  if (typeof body.Code === "string") return body.Code;
  return null;
}

function malformed(status: number): Readonly<{ ok: false; status: number; code: "malformed" }> {
  return { ok: false, status, code: "malformed" };
}

/**
 * Read the stored recovery envelope of the addressed target device from the owner's account.
 *
 * The server answers `404` while the source device has not published a v2 envelope yet, so an
 * absent envelope is a normal waiting state; any other non-2xx becomes an `ok: false` result. A
 * 2xx body is parsed strictly: `envelope` must be a JSON object, the three id/time fields must be
 * non-blank strings and `expiresAt` must parse as a date. `trustedDeviceApprovalToken` is optional
 * and ignored. Malformed bodies are reported as `code: "malformed"` rather than thrown.
 */
export async function getV2RecoveryEnvelope(
  params: V2RecoveryEnvelopeParams,
  fetchImpl: V2RecoveryFetch = authFetch,
): Promise<V2RecoveryEnvelopeRead> {
  const path =
    `/api/messaging/e2e/epochs/${encodeURIComponent(params.keyEpochId.trim())}` +
    `/devices/${encodeURIComponent(params.deviceUuid.trim())}/recover-key`;
  const response = await fetchImpl(path, { method: "GET" });

  if (response.status === 404) {
    return { ok: true, found: false };
  }
  if (!response.ok) {
    return { ok: false, status: response.status, code: await readErrorCode(response) };
  }

  let body: unknown;
  try {
    body = await response.json();
  } catch {
    return malformed(response.status);
  }
  if (!isRecord(body)) return malformed(response.status);

  const { envelope, sourceDeviceUuid, recoveryRequestId, createdAt, expiresAt } = body;
  if (
    !isRecord(envelope) ||
    !isNonBlankString(sourceDeviceUuid) ||
    !isNonBlankString(recoveryRequestId) ||
    !isNonBlankString(createdAt) ||
    !isNonBlankString(expiresAt)
  ) {
    return malformed(response.status);
  }
  const expiresAtMs = Date.parse(expiresAt);
  if (!Number.isFinite(expiresAtMs)) {
    return malformed(response.status);
  }

  return {
    ok: true,
    found: true,
    envelope,
    sourceDeviceUuid,
    recoveryRequestId,
    createdAt,
    expiresAt,
    expiresAtUnixSeconds: Math.floor(expiresAtMs / 1000),
  };
}

/**
 * Read one published device bundle and its lifecycle status from the owner's account.
 *
 * A foreign or unknown device/epoch answers `404`, which is reported as `{ ok: true, found: false }`
 * without leaking existence. A 2xx body is parsed strictly: `status` must be `pending`, `active` or
 * `revoked` and `bundle` must be a JSON object. Anything else is reported as `code: "malformed"`
 * rather than thrown; only a transport failure rejects.
 */
export async function getV2DeviceBundle(
  params: V2DeviceBundleParams,
  fetchImpl: V2RecoveryFetch = authFetch,
): Promise<V2DeviceBundleRead> {
  const path =
    `/api/messaging/e2e/epochs/${encodeURIComponent(params.keyEpochId.trim())}` +
    `/devices/${encodeURIComponent(params.deviceUuid.trim())}`;
  const response = await fetchImpl(path, { method: "GET" });

  if (response.status === 404) {
    return { ok: true, found: false };
  }
  if (!response.ok) {
    return { ok: false, status: response.status, code: await readErrorCode(response) };
  }

  let body: unknown;
  try {
    body = await response.json();
  } catch {
    return malformed(response.status);
  }
  if (!isRecord(body)) return malformed(response.status);

  const { status, bundle } = body;
  if (!isDeviceBundleStatus(status) || !isRecord(bundle)) {
    return malformed(response.status);
  }
  return { ok: true, found: true, status, bundle };
}
