/**
 * Host-side HTTP adapters for the v2 auto-approve source flow (FCS2 D2D, §3.4/§10.4).
 *
 * Five calls used by an active mobile device that approves pending devices of its own account:
 * - `GET /api/messaging/e2e/users/{owner}/devices`
 * - `GET /api/messaging/e2e/epochs/{keyEpochId}/pending-devices`
 * - `GET /api/messaging/devices/{deviceUuid}/approve`
 * - `POST /api/messaging/e2e/epochs/{keyEpochId}/devices/{deviceUuid}/approve`
 * - `POST /api/messaging/e2e/epochs/{keyEpochId}/devices/{deviceUuid}/recover-key`
 *
 * The fetch is injected (`authFetch` by default), so this layer carries no session, crypto, retry
 * or UI logic. Every HTTP refusal or malformed 2xx body becomes an `ok: false` result with the
 * server code or `malformed`; only a transport failure rejects the caller unchanged.
 */

import { authFetch } from "@flora/client-core/api";
import {
  getV2ActiveDevices,
  postV2DeviceApproval,
  type V2ActiveDeviceRef,
  type V2ActiveDevices,
} from "./v2_approve_api";

/** The fetch-shaped seam; the session-backed `authFetch` by default. */
export type V2D2dSourceFetch = (path: string, init?: RequestInit) => Promise<Response>;

/** Shared HTTP failure shape of this adapter layer. */
export type V2D2dSourceFailure = Readonly<{ ok: false; status: number; code: string | null }>;

/** The owner's current primary epoch and active devices, or the HTTP failure. */
export type V2UserDevicesRead = V2ActiveDevices;

/** Pending devices of one primary epoch plus the devices the server may auto-approve. */
export type V2PendingDevicesRead =
  | Readonly<{
      ok: true;
      devices: V2ActiveDeviceRef[];
      autoApproveDeviceUuids: string[];
    }>
  | V2D2dSourceFailure;

/** The seven-field approve record the server keeps for one target device. */
export type V2DeviceApprovalRecordV2 = Readonly<{
  approvingDeviceUuid: string;
  newDeviceKeyId: string;
  newDeviceSigningEd25519PublicKeyBase64Url: string;
  newDeviceSigningMlDsa65PublicKeyBase64Url: string;
  approvalSignatureBase64Url: string;
  approvalMlDsa65SignatureBase64Url: string;
  approvedAt: string;
}>;

/** The approve-record read: absent (404), the parsed record or the HTTP failure. */
export type V2DeviceApprovalReadV2 =
  | Readonly<{ ok: true; found: false }>
  | Readonly<{ ok: true; found: true; record: V2DeviceApprovalRecordV2 }>
  | V2D2dSourceFailure;

/** The six approve request fields sent beside the epoch and device path ids. */
export type V2ApproveDeviceBodyV2 = Readonly<{
  approvingDeviceUuid: string;
  approvalSignatureBase64Url: string;
  approvalMlDsa65SignatureBase64Url: string;
  newDeviceKeyId: string;
  newDeviceSigningEd25519PublicKeyBase64Url: string;
  newDeviceSigningMlDsa65PublicKeyBase64Url: string;
}>;

/** Everything one approve POST needs; `keyEpochId` and `deviceUuid` travel in the path. */
export type V2ApproveDeviceParamsV2 = Readonly<{
  keyEpochId: string;
  deviceUuid: string;
  body: V2ApproveDeviceBodyV2;
}>;

/** The approve POST result with the optional short-lived trusted-device token normalized. */
export type V2ApproveDeviceResultV2 =
  | Readonly<{
      ok: true;
      deviceUuid: string;
      trustedDeviceApprovalToken: string | null;
      trustedDeviceApprovalTokenExpiresAt: string | null;
    }>
  | V2D2dSourceFailure;

/** Everything the recovery-envelope POST needs; `keyEpochId` and `deviceUuid` travel in the path. */
export type V2RecoveryEnvelopePostParams = Readonly<{
  keyEpochId: string;
  deviceUuid: string;
  envelope: Record<string, unknown>;
  trustedDeviceApprovalToken: string | null;
}>;

/** Receipt of the stored recovery envelope, or the HTTP failure. */
export type V2RecoveryEnvelopePostResult =
  | Readonly<{ ok: true; recoveryRequestId: string; expiresAt: string }>
  | V2D2dSourceFailure;

const APPROVAL_RECORD_KEYS = [
  "approvingDeviceUuid",
  "newDeviceKeyId",
  "newDeviceSigningEd25519PublicKeyBase64Url",
  "newDeviceSigningMlDsa65PublicKeyBase64Url",
  "approvalSignatureBase64Url",
  "approvalMlDsa65SignatureBase64Url",
  "approvedAt",
] as const;

const PENDING_DEVICE_KEYS = ["deviceUuid", "deviceKeyId"] as const;

const RECOVERY_POST_RESPONSE_KEYS = ["recoveryRequestId", "expiresAt"] as const;

/** Canonical 8-4-4-4-12 hex UUID, case-insensitive. */
const UUID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNonBlankString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

function hasExactKeys(record: Record<string, unknown>, keys: readonly string[]): boolean {
  const actual = Object.keys(record);
  return (
    actual.length === keys.length &&
    keys.every((key) => Object.prototype.hasOwnProperty.call(record, key))
  );
}

function hasOnlyKeys(record: Record<string, unknown>, keys: readonly string[]): boolean {
  return Object.keys(record).every((key) => keys.includes(key));
}

/** IDs compare case-insensitively, matching the native UUID canonicalization. */
function normalizeId(value: string): string {
  return value.trim().toLowerCase();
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

function malformed(status: number): V2D2dSourceFailure {
  return { ok: false, status, code: "malformed" };
}

function parseApprovalRecord(raw: unknown): V2DeviceApprovalRecordV2 | null {
  if (!isRecord(raw) || !hasExactKeys(raw, APPROVAL_RECORD_KEYS)) return null;
  const {
    approvingDeviceUuid,
    newDeviceKeyId,
    newDeviceSigningEd25519PublicKeyBase64Url,
    newDeviceSigningMlDsa65PublicKeyBase64Url,
    approvalSignatureBase64Url,
    approvalMlDsa65SignatureBase64Url,
    approvedAt,
  } = raw;
  if (
    !isNonBlankString(approvingDeviceUuid) ||
    !isNonBlankString(newDeviceKeyId) ||
    !isNonBlankString(newDeviceSigningEd25519PublicKeyBase64Url) ||
    !isNonBlankString(newDeviceSigningMlDsa65PublicKeyBase64Url) ||
    !isNonBlankString(approvalSignatureBase64Url) ||
    !isNonBlankString(approvalMlDsa65SignatureBase64Url) ||
    !isNonBlankString(approvedAt)
  ) {
    return null;
  }
  return {
    approvingDeviceUuid,
    newDeviceKeyId,
    newDeviceSigningEd25519PublicKeyBase64Url,
    newDeviceSigningMlDsa65PublicKeyBase64Url,
    approvalSignatureBase64Url,
    approvalMlDsa65SignatureBase64Url,
    approvedAt,
  };
}

function parsePendingDevices(
  raw: unknown,
): { devices: V2ActiveDeviceRef[]; autoApproveDeviceUuids: string[] } | null {
  if (!isRecord(raw)) return null;
  if (
    !Object.prototype.hasOwnProperty.call(raw, "devices") ||
    !hasOnlyKeys(raw, ["devices", "autoApproveDeviceUuids"])
  ) {
    return null;
  }
  if (!Array.isArray(raw.devices)) return null;

  const devices: V2ActiveDeviceRef[] = [];
  for (const entry of raw.devices) {
    if (!isRecord(entry) || !hasExactKeys(entry, PENDING_DEVICE_KEYS)) return null;
    if (!isNonBlankString(entry.deviceUuid) || !isNonBlankString(entry.deviceKeyId)) {
      return null;
    }
    devices.push({ deviceUuid: entry.deviceUuid, deviceKeyId: entry.deviceKeyId });
  }

  let autoApproveDeviceUuids: string[] = [];
  if (Object.prototype.hasOwnProperty.call(raw, "autoApproveDeviceUuids")) {
    const value = raw.autoApproveDeviceUuids;
    if (!Array.isArray(value)) return null;
    const seen = new Set<string>();
    const uuids: string[] = [];
    for (const entry of value) {
      if (typeof entry !== "string") return null;
      const normalized = normalizeId(entry);
      if (!UUID_PATTERN.test(normalized)) return null;
      if (seen.has(normalized)) continue;
      seen.add(normalized);
      uuids.push(normalized);
    }
    autoApproveDeviceUuids = uuids;
  }

  return { devices, autoApproveDeviceUuids };
}

/** Active v2 devices of an owner's current primary epoch. */
export function getUserDevicesV2(
  ownerUserUuid: string,
  fetchImpl: V2D2dSourceFetch = authFetch,
): Promise<V2UserDevicesRead> {
  return getV2ActiveDevices(ownerUserUuid, fetchImpl);
}

/**
 * List the pending v2 devices of one primary epoch and the device uuids the server may
 * auto-approve.
 *
 * A 2xx body is parsed strictly: `devices` is required with only-`deviceUuid`/`deviceKeyId`
 * entries, and an absent `autoApproveDeviceUuids` defaults to `[]`; a present list must hold UUID
 * strings which are trimmed, lowercased and deduplicated. Anything else is reported as
 * `code: "malformed"` rather than thrown; only a transport failure rejects.
 */
export async function listV2PendingDevicesV2(
  keyEpochId: string,
  fetchImpl: V2D2dSourceFetch = authFetch,
): Promise<V2PendingDevicesRead> {
  const path = `/api/messaging/e2e/epochs/${encodeURIComponent(keyEpochId.trim())}/pending-devices`;
  const response = await fetchImpl(path, { method: "GET" });

  if (!response.ok) {
    return { ok: false, status: response.status, code: await readErrorCode(response) };
  }

  let body: unknown;
  try {
    body = await response.json();
  } catch {
    return malformed(response.status);
  }
  const parsed = parsePendingDevices(body);
  if (parsed === null) return malformed(response.status);
  return {
    ok: true,
    devices: parsed.devices,
    autoApproveDeviceUuids: parsed.autoApproveDeviceUuids,
  };
}

/**
 * Read the stored approve record of one device from the owner's account.
 *
 * The server answers `404` while the device has no approve record, reported as
 * `{ ok: true, found: false }`; any other non-2xx becomes an `ok: false` result. A 2xx body must
 * contain exactly the seven non-blank string fields of `DeviceApprovalV2ResponseDto`. Anything
 * else is reported as `code: "malformed"` rather than thrown; only a transport failure rejects.
 */
export async function getV2DeviceApprovalV2(
  deviceUuid: string,
  fetchImpl: V2D2dSourceFetch = authFetch,
): Promise<V2DeviceApprovalReadV2> {
  const path = `/api/messaging/devices/${encodeURIComponent(deviceUuid.trim())}/approve`;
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
  const record = parseApprovalRecord(body);
  if (record === null) return malformed(response.status);
  return { ok: true, found: true, record };
}

/** POST the signed approve request of a new device through the existing approval adapter. */
export function postV2ApproveDeviceV2(
  params: V2ApproveDeviceParamsV2,
  fetchImpl: V2D2dSourceFetch = authFetch,
): Promise<V2ApproveDeviceResultV2> {
  return postV2DeviceApproval(
    {
      keyEpochId: params.keyEpochId,
      deviceUuid: params.deviceUuid,
      approvingDeviceUuid: params.body.approvingDeviceUuid,
      approvalSignatureBase64Url: params.body.approvalSignatureBase64Url,
      approvalMlDsa65SignatureBase64Url: params.body.approvalMlDsa65SignatureBase64Url,
      newDeviceKeyId: params.body.newDeviceKeyId,
      newDeviceSigningEd25519PublicKeyBase64Url:
        params.body.newDeviceSigningEd25519PublicKeyBase64Url,
      newDeviceSigningMlDsa65PublicKeyBase64Url:
        params.body.newDeviceSigningMlDsa65PublicKeyBase64Url,
    },
    fetchImpl,
  );
}

/**
 * POST the signed D2D recovery envelope of one target device.
 *
 * The body carries `{ envelope }` and adds `trustedDeviceApprovalToken` only when a token was
 * issued, matching the server DTO. A 2xx body must contain exactly the non-blank
 * `recoveryRequestId` and `expiresAt` strings; anything else is reported as `code: "malformed"`
 * rather than thrown; only a transport failure rejects.
 */
export async function postV2RecoveryEnvelopeV2(
  params: V2RecoveryEnvelopePostParams,
  fetchImpl: V2D2dSourceFetch = authFetch,
): Promise<V2RecoveryEnvelopePostResult> {
  const path =
    `/api/messaging/e2e/epochs/${encodeURIComponent(params.keyEpochId.trim())}` +
    `/devices/${encodeURIComponent(params.deviceUuid.trim())}/recover-key`;
  const body: Record<string, unknown> =
    params.trustedDeviceApprovalToken === null
      ? { envelope: params.envelope }
      : {
          envelope: params.envelope,
          trustedDeviceApprovalToken: params.trustedDeviceApprovalToken,
        };
  const response = await fetchImpl(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });

  if (!response.ok) {
    return { ok: false, status: response.status, code: await readErrorCode(response) };
  }

  let payload: unknown;
  try {
    payload = await response.json();
  } catch {
    return malformed(response.status);
  }
  if (!isRecord(payload) || !hasExactKeys(payload, RECOVERY_POST_RESPONSE_KEYS)) {
    return malformed(response.status);
  }
  const { recoveryRequestId, expiresAt } = payload;
  if (!isNonBlankString(recoveryRequestId) || !isNonBlankString(expiresAt)) {
    return malformed(response.status);
  }
  return { ok: true, recoveryRequestId, expiresAt };
}
