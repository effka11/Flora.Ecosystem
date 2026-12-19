/**
 * Typed client for the FCS-2 v2 device approval and device-to-device recovery routes
 * (`fscp_v2.md` §3.4/§10.4). These wrappers only carry HTTP and strict response validation;
 * no UI, no crypto.
 *
 * Wire shapes mirror the Rust DTOs:
 * - `GET /api/messaging/e2e/epochs/{keyEpochId}/devices/{deviceUuid}` ->
 *   `DeviceBundleV2ResponseDto` (`{ status, bundle }`) or `404`.
 * - `GET /api/messaging/devices/{deviceUuid}/approve` -> `DeviceApprovalV2ResponseDto` (sealed
 *   seven-field record) or `404`.
 * - `GET /api/messaging/e2e/epochs/{keyEpochId}/pending-devices` -> `{ devices: [{ deviceUuid,
 *   deviceKeyId }], autoApproveDeviceUuids?: string[] }`; an absent `autoApproveDeviceUuids`
 *   defaults to `[]`.
 * - `POST /api/messaging/e2e/epochs/{keyEpochId}/devices/{deviceUuid}/approve` with
 *   `ApproveDeviceV2RequestDto` -> `ApproveDeviceResponseDto`.
 * - `POST /api/messaging/e2e/epochs/{keyEpochId}/devices/{deviceUuid}/recover-key` with
 *   `PostDeviceRecoveryEnvelopeRequestDto` -> `PostDeviceRecoveryEnvelopeResponseDto`.
 *
 * Every call goes through the Session Coordinator-backed `authorizedFetch` by default; the
 * fetch-shaped seam exists so tests can answer without a session.
 */

import { throwApiRequestError } from "@flora/client-core/api";
import type { FscpV2ApproveDeviceRequestDto } from "@/lib/fscp/v2_facade";
import { authorizedFetch } from "@/lib/authorized_fetch";
import type { E2eV2Fetch, UserDeviceRefV2 } from "./messaging_e2e_v2_api";

/** Server-side lifecycle status of one device bundle. */
export type V2DeviceBundleStatus = "pending" | "active" | "revoked";

/** Result of the device-bundle read: found with status and open bundle, or `404`. */
export type V2DeviceBundleReadV2 =
  | Readonly<{ found: false }>
  | Readonly<{
      found: true;
      status: V2DeviceBundleStatus;
      bundle: Record<string, unknown>;
    }>;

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

/** Result of the approve-record read: found with the sealed record, or `404`. */
export type V2DeviceApprovalReadV2 =
  | Readonly<{ found: false }>
  | Readonly<{ found: true; record: V2DeviceApprovalRecordV2 }>;

/** Pending devices of one primary epoch plus the devices the server may auto-approve. */
export type V2PendingDevices = Readonly<{
  devices: UserDeviceRefV2[];
  autoApproveDeviceUuids: string[];
}>;

/** Answer of the approve POST with the optional short-lived trusted-device token normalized. */
export type V2ApproveDeviceResponse = Readonly<{
  deviceUuid: string;
  trustedDeviceApprovalToken: string | null;
  trustedDeviceApprovalTokenExpiresAt: string | null;
}>;

/** Receipt of the stored recovery envelope. */
export type V2RecoveryEnvelopePosted = Readonly<{
  recoveryRequestId: string;
  expiresAt: string;
}>;

/** Result of the recovery-envelope read: absent while waiting, the parsed record, or `404`. */
export type V2RecoveryEnvelopeReadV2 =
  | Readonly<{ found: false }>
  | Readonly<{
      found: true;
      envelope: Record<string, unknown>;
      sourceDeviceUuid: string;
      recoveryRequestId: string;
      createdAt: string;
      expiresAt: string;
      expiresAtUnixSeconds: number;
    }>;

const APPROVAL_RECORD_KEYS = [
  "approvingDeviceUuid",
  "newDeviceKeyId",
  "newDeviceSigningEd25519PublicKeyBase64Url",
  "newDeviceSigningMlDsa65PublicKeyBase64Url",
  "approvalSignatureBase64Url",
  "approvalMlDsa65SignatureBase64Url",
  "approvedAt",
] as const;

const APPROVE_RESPONSE_KEYS = [
  "deviceUuid",
  "trustedDeviceApprovalToken",
  "trustedDeviceApprovalTokenExpiresAt",
] as const;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function requireNonEmptyString(value: unknown, field: string): string {
  if (typeof value !== "string" || value.trim().length === 0) {
    throw new Error(`FCS2 v2 D2D API: ${field} must be a non-empty string.`);
  }
  return value;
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

function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

/** Canonical 8-4-4-4-12 hex UUID, case-insensitive. */
const UUID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

async function readJson(response: Response): Promise<unknown> {
  try {
    return await response.json();
  } catch {
    throw new Error("FCS2 v2 D2D API: response body is not valid JSON.");
  }
}

function encodeSegment(value: string): string {
  return encodeURIComponent(value.trim());
}

function parseDeviceBundleV2(raw: unknown): {
  status: V2DeviceBundleStatus;
  bundle: Record<string, unknown>;
} {
  if (!isRecord(raw)) {
    throw new Error("FCS2 v2 D2D API: device bundle response must be a JSON object.");
  }
  if (!hasExactKeys(raw, ["status", "bundle"])) {
    throw new Error("FCS2 v2 D2D API: device bundle response must contain exactly status and bundle.");
  }
  const status = raw.status;
  if (status !== "pending" && status !== "active" && status !== "revoked") {
    throw new Error("FCS2 v2 D2D API: status must be pending, active or revoked.");
  }
  if (!isRecord(raw.bundle)) {
    throw new Error("FCS2 v2 D2D API: bundle must be a JSON object.");
  }
  return { status, bundle: raw.bundle };
}

function parseApprovalRecordV2(raw: unknown): V2DeviceApprovalRecordV2 {
  if (!isRecord(raw)) {
    throw new Error("FCS2 v2 D2D API: approve record response must be a JSON object.");
  }
  if (!hasExactKeys(raw, APPROVAL_RECORD_KEYS)) {
    throw new Error("FCS2 v2 D2D API: approve record response must contain exactly seven fields.");
  }
  return {
    approvingDeviceUuid: requireNonEmptyString(raw.approvingDeviceUuid, "approvingDeviceUuid"),
    newDeviceKeyId: requireNonEmptyString(raw.newDeviceKeyId, "newDeviceKeyId"),
    newDeviceSigningEd25519PublicKeyBase64Url: requireNonEmptyString(
      raw.newDeviceSigningEd25519PublicKeyBase64Url,
      "newDeviceSigningEd25519PublicKeyBase64Url",
    ),
    newDeviceSigningMlDsa65PublicKeyBase64Url: requireNonEmptyString(
      raw.newDeviceSigningMlDsa65PublicKeyBase64Url,
      "newDeviceSigningMlDsa65PublicKeyBase64Url",
    ),
    approvalSignatureBase64Url: requireNonEmptyString(
      raw.approvalSignatureBase64Url,
      "approvalSignatureBase64Url",
    ),
    approvalMlDsa65SignatureBase64Url: requireNonEmptyString(
      raw.approvalMlDsa65SignatureBase64Url,
      "approvalMlDsa65SignatureBase64Url",
    ),
    approvedAt: requireNonEmptyString(raw.approvedAt, "approvedAt"),
  };
}

function parseAutoApproveDeviceUuidsV2(raw: Record<string, unknown>): string[] {
  if (!Object.prototype.hasOwnProperty.call(raw, "autoApproveDeviceUuids")) return [];
  const value = raw.autoApproveDeviceUuids;
  if (!Array.isArray(value)) {
    throw new Error("FCS2 v2 D2D API: autoApproveDeviceUuids must be an array.");
  }
  const seen = new Set<string>();
  const uuids: string[] = [];
  for (const entry of value) {
    if (typeof entry !== "string") {
      throw new Error("FCS2 v2 D2D API: autoApproveDeviceUuids entries must be UUID strings.");
    }
    const normalized = normalizeId(entry);
    if (!UUID_PATTERN.test(normalized)) {
      throw new Error("FCS2 v2 D2D API: autoApproveDeviceUuids entries must be UUID strings.");
    }
    if (seen.has(normalized)) continue;
    seen.add(normalized);
    uuids.push(normalized);
  }
  return uuids;
}

function parsePendingDevicesV2(raw: unknown): V2PendingDevices {
  if (!isRecord(raw)) {
    throw new Error("FCS2 v2 D2D API: pending devices response must be a JSON object.");
  }
  if (
    !Object.prototype.hasOwnProperty.call(raw, "devices") ||
    !hasOnlyKeys(raw, ["devices", "autoApproveDeviceUuids"])
  ) {
    throw new Error(
      "FCS2 v2 D2D API: pending devices response must contain devices and an optional autoApproveDeviceUuids.",
    );
  }
  if (!Array.isArray(raw.devices)) {
    throw new Error("FCS2 v2 D2D API: devices must be an array.");
  }
  const devices = raw.devices.map((entry) => {
    if (!isRecord(entry) || !hasExactKeys(entry, ["deviceUuid", "deviceKeyId"])) {
      throw new Error(
        "FCS2 v2 D2D API: each pending device must contain exactly deviceUuid and deviceKeyId.",
      );
    }
    return {
      deviceUuid: requireNonEmptyString(entry.deviceUuid, "devices[].deviceUuid"),
      deviceKeyId: requireNonEmptyString(entry.deviceKeyId, "devices[].deviceKeyId"),
    };
  });
  const autoApproveDeviceUuids = parseAutoApproveDeviceUuidsV2(raw);
  return { devices, autoApproveDeviceUuids };
}

function parseOptionalNonBlankString(
  record: Record<string, unknown>,
  field: string,
): string | null {
  if (!Object.prototype.hasOwnProperty.call(record, field)) return null;
  const value = record[field];
  if (value === null) return null;
  if (typeof value !== "string" || value.trim().length === 0) {
    throw new Error(`FCS2 v2 D2D API: ${field} must be a non-empty string or null.`);
  }
  return value;
}

function parseApproveResponseV2(raw: unknown, targetDeviceUuid: string): V2ApproveDeviceResponse {
  if (!isRecord(raw)) {
    throw new Error("FCS2 v2 D2D API: approve response must be a JSON object.");
  }
  if (!hasOnlyKeys(raw, APPROVE_RESPONSE_KEYS)) {
    throw new Error("FCS2 v2 D2D API: approve response contains an unexpected field.");
  }
  const deviceUuid = requireNonEmptyString(raw.deviceUuid, "deviceUuid");
  if (normalizeId(deviceUuid) !== normalizeId(targetDeviceUuid)) {
    throw new Error("FCS2 v2 D2D API: approve response deviceUuid does not match the target device.");
  }
  return {
    deviceUuid,
    trustedDeviceApprovalToken: parseOptionalNonBlankString(raw, "trustedDeviceApprovalToken"),
    trustedDeviceApprovalTokenExpiresAt: parseOptionalNonBlankString(
      raw,
      "trustedDeviceApprovalTokenExpiresAt",
    ),
  };
}

function parseRecoveryEnvelopePostedV2(raw: unknown): V2RecoveryEnvelopePosted {
  if (!isRecord(raw)) {
    throw new Error("FCS2 v2 D2D API: recovery envelope response must be a JSON object.");
  }
  if (!hasExactKeys(raw, ["recoveryRequestId", "expiresAt"])) {
    throw new Error(
      "FCS2 v2 D2D API: recovery envelope response must contain exactly recoveryRequestId and expiresAt.",
    );
  }
  return {
    recoveryRequestId: requireNonEmptyString(raw.recoveryRequestId, "recoveryRequestId"),
    expiresAt: requireNonEmptyString(raw.expiresAt, "expiresAt"),
  };
}

/** Read one published device bundle and its server lifecycle status; `404` answers `found: false`. */
export async function getV2DeviceBundleV2(
  params: Readonly<{ keyEpochId: string; deviceUuid: string }>,
  fetchImpl: E2eV2Fetch = authorizedFetch,
): Promise<V2DeviceBundleReadV2> {
  const path =
    `/api/messaging/e2e/epochs/${encodeSegment(params.keyEpochId)}` +
    `/devices/${encodeSegment(params.deviceUuid)}`;
  const response = await fetchImpl(path, { method: "GET" });
  if (response.status === 404) {
    return { found: false };
  }
  if (!response.ok) {
    return throwApiRequestError(response);
  }
  const parsed = parseDeviceBundleV2(await readJson(response));
  return { found: true, status: parsed.status, bundle: parsed.bundle };
}

/** Read the stored approve record of one device; `404` answers `found: false`. */
export async function getV2DeviceApprovalV2(
  deviceUuid: string,
  fetchImpl: E2eV2Fetch = authorizedFetch,
): Promise<V2DeviceApprovalReadV2> {
  const path = `/api/messaging/devices/${encodeSegment(deviceUuid)}/approve`;
  const response = await fetchImpl(path, { method: "GET" });
  if (response.status === 404) {
    return { found: false };
  }
  if (!response.ok) {
    return throwApiRequestError(response);
  }
  const record = parseApprovalRecordV2(await readJson(response));
  return { found: true, record };
}

/** List the pending v2 devices of the owner's primary epoch. */
export async function listV2PendingDevicesV2(
  keyEpochId: string,
  fetchImpl: E2eV2Fetch = authorizedFetch,
): Promise<V2PendingDevices> {
  const path = `/api/messaging/e2e/epochs/${encodeSegment(keyEpochId)}/pending-devices`;
  const response = await fetchImpl(path, { method: "GET" });
  if (!response.ok) {
    return throwApiRequestError(response);
  }
  return parsePendingDevicesV2(await readJson(response));
}

/** POST the signed approve request of a new device; the response must echo the target device. */
export async function postV2ApproveDeviceV2(
  params: Readonly<{
    keyEpochId: string;
    deviceUuid: string;
    body: FscpV2ApproveDeviceRequestDto;
  }>,
  fetchImpl: E2eV2Fetch = authorizedFetch,
): Promise<V2ApproveDeviceResponse> {
  const path =
    `/api/messaging/e2e/epochs/${encodeSegment(params.keyEpochId)}` +
    `/devices/${encodeSegment(params.deviceUuid)}/approve`;
  const targetDeviceUuid = params.deviceUuid.trim();
  const body = {
    approvingDeviceUuid: params.body.approvingDeviceUuid,
    newDeviceKeyId: params.body.newDeviceKeyId,
    newDeviceSigningEd25519PublicKeyBase64Url: params.body.newDeviceSigningEd25519PublicKeyBase64Url,
    newDeviceSigningMlDsa65PublicKeyBase64Url: params.body.newDeviceSigningMlDsa65PublicKeyBase64Url,
    approvalSignatureBase64Url: params.body.approvalSignatureBase64Url,
    approvalMlDsa65SignatureBase64Url: params.body.approvalMlDsa65SignatureBase64Url,
  };
  const response = await fetchImpl(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!response.ok) {
    return throwApiRequestError(response);
  }
  return parseApproveResponseV2(await readJson(response), targetDeviceUuid);
}

/** Read the stored D2D recovery envelope of the addressed target device; `404` answers `found: false`. */
export async function getV2RecoveryEnvelopeV2(
  params: Readonly<{ keyEpochId: string; deviceUuid: string }>,
  fetchImpl: E2eV2Fetch = authorizedFetch,
): Promise<V2RecoveryEnvelopeReadV2> {
  const path =
    `/api/messaging/e2e/epochs/${encodeSegment(params.keyEpochId)}` +
    `/devices/${encodeSegment(params.deviceUuid)}/recover-key`;
  const response = await fetchImpl(path, { method: "GET" });
  if (response.status === 404) {
    return { found: false };
  }
  if (!response.ok) {
    return throwApiRequestError(response);
  }
  const raw = await readJson(response);
  if (!isRecord(raw)) {
    throw new Error("FCS2 v2 D2D API: recovery envelope response must be a JSON object.");
  }
  const { envelope, sourceDeviceUuid, recoveryRequestId, createdAt, expiresAt } = raw;
  if (
    !isRecord(envelope) ||
    typeof sourceDeviceUuid !== "string" ||
    sourceDeviceUuid.trim().length === 0 ||
    typeof recoveryRequestId !== "string" ||
    recoveryRequestId.trim().length === 0 ||
    typeof createdAt !== "string" ||
    createdAt.trim().length === 0 ||
    typeof expiresAt !== "string" ||
    expiresAt.trim().length === 0
  ) {
    throw new Error("FCS2 v2 D2D API: recovery envelope response is malformed.");
  }
  const expiresAtMs = Date.parse(expiresAt);
  if (!Number.isFinite(expiresAtMs)) {
    throw new Error("FCS2 v2 D2D API: recovery envelope expiresAt is not a date.");
  }
  return {
    found: true,
    envelope,
    sourceDeviceUuid,
    recoveryRequestId,
    createdAt,
    expiresAt,
    expiresAtUnixSeconds: Math.floor(expiresAtMs / 1000),
  };
}

/** POST the signed D2D recovery envelope of one target device. */
export async function postV2RecoveryEnvelopeV2(
  params: Readonly<{
    keyEpochId: string;
    deviceUuid: string;
    envelope: Record<string, unknown>;
    trustedDeviceApprovalToken: string | null;
  }>,
  fetchImpl: E2eV2Fetch = authorizedFetch,
): Promise<V2RecoveryEnvelopePosted> {
  const path =
    `/api/messaging/e2e/epochs/${encodeSegment(params.keyEpochId)}` +
    `/devices/${encodeSegment(params.deviceUuid)}/recover-key`;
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
    return throwApiRequestError(response);
  }
  return parseRecoveryEnvelopePostedV2(await readJson(response));
}
