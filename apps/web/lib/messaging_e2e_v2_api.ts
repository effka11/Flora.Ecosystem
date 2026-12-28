/**
 * Typed client for the FCS-2 v2 recipient-device and single-OPK lease routes
 * (`FCS2-5a`, `fscp_v2.md` §3.3/§4). These wrappers only carry HTTP and strict
 * response validation; no UI, no crypto.
 *
 * Wire shapes mirror the Rust DTOs in
 * `flora_messaging_contracts::fscp_v2::devices`:
 * - `GET /api/messaging/e2e/users/{userUuid}/devices` -> `UserDevicesV2Dto`
 * - `GET /api/messaging/e2e/epochs/{keyEpochId}/devices/{deviceUuid}/pre-key`
 *   (or the browser-safe `POST` on the same path) with `PreKeyLeaseRequestV2Dto`
 *   in the body -> `PreKeyLeaseResponseV2Dto`.
 *
 * Every call goes through the Session Coordinator-backed `authorizedFetch` by
 * default; the fetch-shaped seam exists so tests can answer without a session.
 */

import { throwApiRequestError } from "@flora/client-core/api";
import { authorizedFetch } from "@/lib/authorized_fetch";

/** One active device of the recipient's current v2 primary epoch. */
export type UserDeviceRefV2 = Readonly<{ deviceUuid: string; deviceKeyId: string }>;

/** Response of the recipient device list; `primaryKeyEpochId` is `null` before any v2 epoch. */
export type UserDevicesV2 = Readonly<{
  primaryKeyEpochId: string | null;
  devices: UserDeviceRefV2[];
}>;

/**
 * Lease request. `keyEpochId`/`deviceUuid` address the route (the requesting
 * device); the remaining four fields are the body the handler reads.
 */
export type PreKeyLeaseRequestV2 = Readonly<{
  keyEpochId: string;
  deviceUuid: string;
  recipientUserUuid: string;
  recipientDeviceUuid: string;
  recipientDeviceKeyId: string;
  idempotencyKey: string;
}>;

/** Lease descriptor (§3.3); `leaseId` is an opaque idempotency handle, not a trust anchor. */
export type PreKeyLeaseV2 = Readonly<{
  leaseId: string;
  reservedByDeviceUuid: string;
  expiresAt: string;
  preKeyId: string;
}>;

/** Published active bundle in signed form plus the reserved lease. */
export type PreKeyLeaseResponseV2 = Readonly<{
  deviceKeyBundle: Record<string, unknown>;
  lease: PreKeyLeaseV2;
}>;

/** The fetch-shaped seam; the coordinator-backed `authorizedFetch` by default. */
export type E2eV2Fetch = (urlOrPath: string, init?: RequestInit) => Promise<Response>;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function requireNonEmptyString(value: unknown, field: string): string {
  if (typeof value !== "string" || value.trim().length === 0) {
    throw new Error(`FCS2 v2 devices API: ${field} must be a non-empty string.`);
  }
  return value;
}

/** Canonical lowercase hyphenated UUID shape of the v2 device/lease contract. */
const V2_UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

/** Protocol cap of active devices per epoch (`FSCP_V2_MAX_ACTIVE_DEVICES_PER_EPOCH`). */
export const USER_DEVICES_V2_MAX_ACTIVE = 16;

/**
 * Normalize one v2 id (trim + lowercase) and validate its UUID shape; `null` when invalid.
 *
 * Every id on the devices/lease contract is a lowercase UUID (`fscp_v2.md` §3.3/D63).
 */
export function normalizeV2Uuid(raw: string): string | null {
  const value = raw.trim().toLowerCase();
  return V2_UUID_RE.test(value) ? value : null;
}

function requireV2Uuid(value: unknown, field: string): string {
  if (typeof value !== "string") {
    throw new Error(`FCS2 v2 devices API: ${field} must be a UUID.`);
  }
  const normalized = normalizeV2Uuid(value);
  if (normalized === null) {
    throw new Error(`FCS2 v2 devices API: ${field} must be a UUID.`);
  }
  return normalized;
}

async function readJson(response: Response): Promise<unknown> {
  try {
    return await response.json();
  } catch {
    throw new Error("FCS2 v2 devices API: response body is not valid JSON.");
  }
}

function parseUserDevicesV2(raw: unknown): UserDevicesV2 {
  if (!isRecord(raw)) {
    throw new Error("FCS2 v2 devices API: response must be a JSON object.");
  }
  const primaryKeyEpochIdRaw = raw.primaryKeyEpochId;
  if (primaryKeyEpochIdRaw !== null && typeof primaryKeyEpochIdRaw !== "string") {
    throw new Error("FCS2 v2 devices API: primaryKeyEpochId must be a string or null.");
  }
  const devicesRaw = raw.devices;
  if (!Array.isArray(devicesRaw)) {
    throw new Error("FCS2 v2 devices API: devices must be an array.");
  }
  if (devicesRaw.length > USER_DEVICES_V2_MAX_ACTIVE) {
    throw new Error(
      `FCS2 v2 devices API: devices must not exceed ${USER_DEVICES_V2_MAX_ACTIVE} entries.`,
    );
  }
  const primaryKeyEpochId =
    primaryKeyEpochIdRaw === null
      ? null
      : requireV2Uuid(primaryKeyEpochIdRaw, "primaryKeyEpochId");
  const devices = devicesRaw.map((entry) => {
    if (!isRecord(entry)) {
      throw new Error("FCS2 v2 devices API: each devices entry must be an object.");
    }
    return {
      deviceUuid: requireV2Uuid(entry.deviceUuid, "devices[].deviceUuid"),
      deviceKeyId: requireV2Uuid(entry.deviceKeyId, "devices[].deviceKeyId"),
    };
  });
  return { primaryKeyEpochId, devices };
}

function parsePreKeyLeaseResponseV2(raw: unknown): PreKeyLeaseResponseV2 {
  if (!isRecord(raw)) {
    throw new Error("FCS2 v2 devices API: lease response must be a JSON object.");
  }
  const deviceKeyBundle = raw.deviceKeyBundle;
  if (!isRecord(deviceKeyBundle)) {
    throw new Error("FCS2 v2 devices API: deviceKeyBundle must be an object.");
  }
  const leaseRaw = raw.lease;
  if (!isRecord(leaseRaw)) {
    throw new Error("FCS2 v2 devices API: lease must be an object.");
  }
  return {
    deviceKeyBundle,
    lease: {
      leaseId: requireNonEmptyString(leaseRaw.leaseId, "lease.leaseId"),
      reservedByDeviceUuid: requireNonEmptyString(
        leaseRaw.reservedByDeviceUuid,
        "lease.reservedByDeviceUuid",
      ),
      expiresAt: requireNonEmptyString(leaseRaw.expiresAt, "lease.expiresAt"),
      preKeyId: requireNonEmptyString(leaseRaw.preKeyId, "lease.preKeyId"),
    },
  };
}

/**
 * Active v2 devices of a recipient's current primary epoch. A foreign or
 * unknown account answers an empty list, never `404`.
 */
export async function getUserDevicesV2(
  userUuid: string,
  fetchImpl: E2eV2Fetch = authorizedFetch,
): Promise<UserDevicesV2> {
  const path = `/api/messaging/e2e/users/${encodeURIComponent(userUuid.trim())}/devices`;
  const response = await fetchImpl(path, { method: "GET" });
  if (!response.ok) {
    return throwApiRequestError(response);
  }
  return parseUserDevicesV2(await readJson(response));
}

/**
 * Published active bundle of one device in the user's current primary epoch.
 *
 * A sender reads it only for the signed-pre-key fallback after a denied pre-key lease; no OPK
 * is reserved or consumed by this call.
 */
export async function getPublishedDeviceBundleV2(
  params: Readonly<{ userUuid: string; deviceUuid: string }>,
  fetchImpl: E2eV2Fetch = authorizedFetch,
): Promise<Record<string, unknown>> {
  const userUuid = requireV2Uuid(params.userUuid, "userUuid");
  const deviceUuid = requireV2Uuid(params.deviceUuid, "deviceUuid");
  const path =
    `/api/messaging/e2e/users/${encodeURIComponent(userUuid)}` +
    `/devices/${encodeURIComponent(deviceUuid)}/bundle`;
  const response = await fetchImpl(path, { method: "GET" });
  if (!response.ok) {
    return throwApiRequestError(response);
  }
  const raw = await readJson(response);
  if (!isRecord(raw)) {
    throw new Error("FCS2 v2 devices API: published bundle response must be a JSON object.");
  }
  return raw;
}

/**
 * Reserve a single one-time pre-key of a recipient device. The path carries the
 * requesting `keyEpochId`/`deviceUuid`; the body carries the four recipient and
 * idempotency fields exactly as `PreKeyLeaseRequestV2Dto` expects.
 */
export async function leasePreKeyV2(
  request: PreKeyLeaseRequestV2,
  fetchImpl: E2eV2Fetch = authorizedFetch,
): Promise<PreKeyLeaseResponseV2> {
  const keyEpochId = requireV2Uuid(request.keyEpochId, "keyEpochId");
  const senderDeviceUuid = requireV2Uuid(request.deviceUuid, "deviceUuid");
  const recipientUserUuid = requireV2Uuid(request.recipientUserUuid, "recipientUserUuid");
  const recipientDeviceUuid = requireV2Uuid(
    request.recipientDeviceUuid,
    "recipientDeviceUuid",
  );
  const recipientDeviceKeyId = requireV2Uuid(
    request.recipientDeviceKeyId,
    "recipientDeviceKeyId",
  );
  const idempotencyKey = requireV2Uuid(request.idempotencyKey, "idempotencyKey");
  const path =
    `/api/messaging/e2e/epochs/${encodeURIComponent(keyEpochId)}` +
    `/devices/${encodeURIComponent(senderDeviceUuid)}/pre-key`;
  const body: Record<string, unknown> = {
    recipientUserUuid,
    recipientDeviceUuid,
    recipientDeviceKeyId,
    idempotencyKey,
  };
  const response = await fetchImpl(path, {
    // Browsers reject a body on GET; the server accepts POST on the same path (D63 method
    // extension for the web transport).
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!response.ok) {
    return throwApiRequestError(response);
  }
  return parsePreKeyLeaseResponseV2(await readJson(response));
}
