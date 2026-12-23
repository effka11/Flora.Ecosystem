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
  const primaryKeyEpochId = raw.primaryKeyEpochId;
  if (primaryKeyEpochId !== null && typeof primaryKeyEpochId !== "string") {
    throw new Error("FCS2 v2 devices API: primaryKeyEpochId must be a string or null.");
  }
  const devicesRaw = raw.devices;
  if (!Array.isArray(devicesRaw)) {
    throw new Error("FCS2 v2 devices API: devices must be an array.");
  }
  const devices = devicesRaw.map((entry) => {
    if (!isRecord(entry)) {
      throw new Error("FCS2 v2 devices API: each devices entry must be an object.");
    }
    return {
      deviceUuid: requireNonEmptyString(entry.deviceUuid, "devices[].deviceUuid"),
      deviceKeyId: requireNonEmptyString(entry.deviceKeyId, "devices[].deviceKeyId"),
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
 * Reserve a single one-time pre-key of a recipient device. The path carries the
 * requesting `keyEpochId`/`deviceUuid`; the body carries the four recipient and
 * idempotency fields exactly as `PreKeyLeaseRequestV2Dto` expects.
 */
export async function leasePreKeyV2(
  request: PreKeyLeaseRequestV2,
  fetchImpl: E2eV2Fetch = authorizedFetch,
): Promise<PreKeyLeaseResponseV2> {
  const path =
    `/api/messaging/e2e/epochs/${encodeURIComponent(request.keyEpochId.trim())}` +
    `/devices/${encodeURIComponent(request.deviceUuid.trim())}/pre-key`;
  const body: Record<string, unknown> = {
    recipientUserUuid: request.recipientUserUuid,
    recipientDeviceUuid: request.recipientDeviceUuid,
    recipientDeviceKeyId: request.recipientDeviceKeyId,
    idempotencyKey: request.idempotencyKey,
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
