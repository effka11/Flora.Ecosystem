/**
 * Host-side HTTP adapters for the v2 device approval (`ApproveDeviceV2RequestDto`, §3.4).
 *
 * Two calls: read the account's active devices, which proves the approving device may sign,
 * and POST the approve body assembled from the native signatures of that device. The fetch is
 * injected (`authFetch` by default), so this layer carries no session, retry or UI logic. A
 * non-2xx response becomes an `ok: false` result with the server code, letting the caller tell
 * signature, account-state and revision rejections apart; a transport failure is not caught
 * and rejects the caller unchanged.
 *
 * The approve only records the approval: the target stays `pending` until its active bundle is
 * PUT (D30). The adapter reports the response fields exactly as the server sent them.
 */

import { authFetch } from "@flora/client-core/api";

/** The fetch-shaped seam; the session-backed `authFetch` by default. */
export type V2ApproveFetch = (path: string, init?: RequestInit) => Promise<Response>;

/** Everything one approve needs; `userUuid`, `keyEpochId` and `deviceUuid` travel in the path. */
export type V2ApproveParams = Readonly<{
  keyEpochId: string;
  deviceUuid: string;
  approvingDeviceUuid: string;
  approvalSignatureBase64Url: string;
  approvalMlDsa65SignatureBase64Url: string;
  newDeviceKeyId: string;
  newDeviceSigningEd25519PublicKeyBase64Url: string;
  newDeviceSigningMlDsa65PublicKeyBase64Url: string;
}>;

/** One active device of the owner's current v2 primary epoch. */
export type V2ActiveDeviceRef = Readonly<{ deviceUuid: string; deviceKeyId: string }>;

/** The active device read: the primary epoch and its devices, or the HTTP failure. */
export type V2ActiveDevices =
  | Readonly<{
      ok: true;
      primaryKeyEpochId: string | null;
      devices: readonly V2ActiveDeviceRef[];
    }>
  | Readonly<{ ok: false; status: number; code: string | null }>;

type ApprovalFailure = Readonly<{ ok: false; status: number; code: string | null }>;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNonBlankString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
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

/** IDs compare case-insensitively, matching the native UUID canonicalization. */
function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

/** Token fields are optional in the response; a present value must carry text. */
function isOptionalToken(value: unknown): value is string | null | undefined {
  return value === undefined || value === null || isNonBlankString(value);
}

function malformed(status: number): ApprovalFailure {
  return { ok: false, status, code: "malformed" };
}

/**
 * POST one approve of the addressed device and report the approval token when the server
 * issues one.
 *
 * A 2xx body is parsed strictly: it must be an object, the echoed `deviceUuid` must be a
 * non-blank string normalized-equal to the target, and both token fields must be absent,
 * `null` or non-blank strings. Anything else is reported as `code: "malformed"` rather than
 * thrown. The token fields are `null` when absent or `null`; the approve does not activate
 * the device, so a success here only means the approval row was stored.
 */
export async function postV2DeviceApproval(
  params: V2ApproveParams,
  fetchImpl: V2ApproveFetch = authFetch,
): Promise<
  | Readonly<{
      ok: true;
      deviceUuid: string;
      trustedDeviceApprovalToken: string | null;
      trustedDeviceApprovalTokenExpiresAt: string | null;
    }>
  | Readonly<{ ok: false; status: number; code: string | null }>
> {
  const path =
    `/api/messaging/e2e/epochs/${encodeURIComponent(params.keyEpochId.trim())}` +
    `/devices/${encodeURIComponent(params.deviceUuid.trim())}/approve`;
  const body = {
    approvingDeviceUuid: params.approvingDeviceUuid,
    approvalSignatureBase64Url: params.approvalSignatureBase64Url,
    approvalMlDsa65SignatureBase64Url: params.approvalMlDsa65SignatureBase64Url,
    newDeviceKeyId: params.newDeviceKeyId,
    newDeviceSigningEd25519PublicKeyBase64Url: params.newDeviceSigningEd25519PublicKeyBase64Url,
    newDeviceSigningMlDsa65PublicKeyBase64Url: params.newDeviceSigningMlDsa65PublicKeyBase64Url,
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
  if (!isRecord(payload)) return malformed(response.status);

  const echoedDeviceUuid = payload.deviceUuid;
  if (
    !isNonBlankString(echoedDeviceUuid) ||
    normalizeId(echoedDeviceUuid) !== normalizeId(params.deviceUuid)
  ) {
    return malformed(response.status);
  }

  const token = payload.trustedDeviceApprovalToken;
  const expiresAt = payload.trustedDeviceApprovalTokenExpiresAt;
  if (!isOptionalToken(token) || !isOptionalToken(expiresAt)) {
    return malformed(response.status);
  }

  return {
    ok: true,
    deviceUuid: echoedDeviceUuid,
    trustedDeviceApprovalToken: token ?? null,
    trustedDeviceApprovalTokenExpiresAt: expiresAt ?? null,
  };
}

/**
 * Read the owner's active devices of the current v2 primary epoch; the approving device must
 * be one of them.
 *
 * A foreign or unknown account answers an empty list, never `404`. A 2xx body is parsed
 * strictly: `primaryKeyEpochId` is `null` or a non-blank string, and every device entry must be
 * an object with non-blank `deviceUuid`/`deviceKeyId`. Anything else is reported as
 * `code: "malformed"` rather than thrown; only a transport failure rejects.
 */
export async function getV2ActiveDevices(
  ownerUserUuid: string,
  fetchImpl: V2ApproveFetch = authFetch,
): Promise<V2ActiveDevices> {
  const path = `/api/messaging/e2e/users/${encodeURIComponent(ownerUserUuid.trim())}/devices`;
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
  if (!isRecord(body)) return malformed(response.status);

  const primaryKeyEpochId = body.primaryKeyEpochId;
  if (primaryKeyEpochId !== null && !isNonBlankString(primaryKeyEpochId)) {
    return malformed(response.status);
  }

  const rawDevices = body.devices;
  if (!Array.isArray(rawDevices)) return malformed(response.status);

  const devices: V2ActiveDeviceRef[] = [];
  for (const device of rawDevices) {
    if (
      !isRecord(device) ||
      !isNonBlankString(device.deviceUuid) ||
      !isNonBlankString(device.deviceKeyId)
    ) {
      return malformed(response.status);
    }
    devices.push({ deviceUuid: device.deviceUuid, deviceKeyId: device.deviceKeyId });
  }

  return { ok: true, primaryKeyEpochId, devices };
}
