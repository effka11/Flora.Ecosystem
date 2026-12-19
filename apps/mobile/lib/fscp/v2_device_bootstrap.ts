/**
 * Mobile host helper for the first v2 primary-epoch bootstrap.
 *
 * Assembles the public genesis request (owner, device, epoch and pre-key ids) and sends it over
 * the correlated FFI command `fscp.v2.bootstrapEpoch`. The native core owns the backup passphrase
 * and all key material, so this layer carries ids and timestamps only and never logs them.
 *
 * Commands are injected in tests and default to one lazy process-wide `createFscpV2Commands`
 * binding on the singleton bridge. The device UUID defaults to the MMKV-backed installation
 * identifier; ids are UUIDv4, the version the v2 kernel pins for protocol ids.
 */

import { createFscpV2Commands, floraClientFfi } from "flora-client-ffi";
import type {
  FscpV2BootstrapEpochRequest,
  FscpV2BootstrapEpochWithPasswordRequest,
  FscpV2BootstrapFlowState,
  FscpV2BootstrapOutcomeDto,
} from "../../modules/flora_client_ffi/src/bridge";
import type { FscpV2Commands } from "../../modules/flora_client_ffi/src/v2";
import { FSCP_V2_ENROLLMENT_OPK_COUNT } from "../../modules/flora_client_ffi/src/v2_enrollment";
import { floraNewUuidV4 } from "../flora_uuid";
import { getOrCreateStoredV2DeviceUuid } from "./v2_device_identity";

/** Terminal verdict of one first-epoch bootstrap attempt. */
export type V2DeviceBootstrapResult =
  | { kind: "bootstrapped"; newKeyEpochId: string }
  | { kind: "rejected"; code: string }
  | { kind: "failed"; code: string | null };

/** Seams of one bootstrap attempt; production uses the singleton bridge and stored device id. */
export type V2DeviceBootstrapDeps = Readonly<{
  commands?: BootstrapCommands;
  deviceUuid?: () => string;
  newUuid?: () => string;
  nowIso?: () => string;
  /** User's own account password; when present, seals the first backup with it (bridge v12). */
  accountPassword?: string | null;
  /** Account FSM state for the password-bound bootstrap; defaults to `notInitialized`. */
  accountState?: FscpV2BootstrapFlowState;
  /** Fresh account-recovery session for `locked`/`activeNewEpoch`; null for `notInitialized`. */
  accountRecoverySessionId?: string | null;
}>;

type BootstrapCommands = Pick<FscpV2Commands, "bootstrapEpoch"> &
  Partial<Pick<FscpV2Commands, "bootstrapEpochWithPassword">>;

let defaultCommands: BootstrapCommands | null = null;

function resolveCommands(commands: BootstrapCommands | undefined): BootstrapCommands {
  if (commands !== undefined) return commands;
  if (defaultCommands === null) {
    defaultCommands = createFscpV2Commands(floraClientFfi);
  }
  return defaultCommands;
}

function isNonBlankString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

/** Ids compare case-insensitively, matching the enrollment validator and native canonicalization. */
function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

type GeneratedPreKeyIds = Readonly<{
  signedPreKeyId: string;
  oneTimePreKeyIds: string[];
}>;

/**
 * Generate the signed pre-key id and the one-time pool, then require all 17 ids to be distinct.
 *
 * A blank or repeated id means a broken generator; returning `null` turns it into a closed
 * failure instead of retrying or sending a request the native layer would refuse.
 */
function generatePreKeyIds(newUuid: () => string): GeneratedPreKeyIds | null {
  const signedPreKeyId = newUuid();
  const oneTimePreKeyIds = Array.from({ length: FSCP_V2_ENROLLMENT_OPK_COUNT }, () => newUuid());

  const seen = new Set<string>();
  for (const id of [signedPreKeyId, ...oneTimePreKeyIds]) {
    if (!isNonBlankString(id)) return null;
    const normalized = normalizeId(id);
    if (seen.has(normalized)) return null;
    seen.add(normalized);
  }

  return { signedPreKeyId, oneTimePreKeyIds };
}

/**
 * Bootstrap the owner's first v2 primary epoch for this device.
 *
 * A blank owner, device or generated id is refused as `failed` with `code: "params"` before any
 * command call. The command maps `bootstrapped` to the new epoch id, `rejected` to the closed
 * refusal code (`"unknown"` when absent) and every thrown or malformed outcome to `failed`.
 */
export async function bootstrapV2DeviceForOwner(
  ownerUserUuid: string,
  deps: V2DeviceBootstrapDeps = {},
): Promise<V2DeviceBootstrapResult> {
  try {
    const owner = typeof ownerUserUuid === "string" ? ownerUserUuid.trim() : "";
    if (owner.length === 0) {
      return { kind: "failed", code: "params" };
    }

    const rawDeviceUuid = deps.deviceUuid ? deps.deviceUuid() : getOrCreateStoredV2DeviceUuid();
    const deviceUuid = typeof rawDeviceUuid === "string" ? rawDeviceUuid.trim() : "";
    if (deviceUuid.length === 0) {
      return { kind: "failed", code: "params" };
    }

    const newUuid = deps.newUuid ?? floraNewUuidV4;
    const nowIso = deps.nowIso ?? (() => new Date().toISOString());

    const preKeys = generatePreKeyIds(newUuid);
    if (preKeys === null) {
      return { kind: "failed", code: "params" };
    }

    const newKeyEpochId = newUuid();
    const idempotencyKey = newUuid();
    const uxConfirmationId = newUuid();
    const backupKeyId = newUuid();
    if (
      !isNonBlankString(newKeyEpochId) ||
      !isNonBlankString(idempotencyKey) ||
      !isNonBlankString(uxConfirmationId) ||
      !isNonBlankString(backupKeyId)
    ) {
      return { kind: "failed", code: "params" };
    }

    const createdAt = nowIso();
    if (!isNonBlankString(createdAt)) {
      return { kind: "failed", code: "params" };
    }

    const commands = resolveCommands(deps.commands);
    let outcome: FscpV2BootstrapOutcomeDto;
    if (typeof deps.accountPassword === "string" && deps.accountPassword.trim().length > 0) {
      const accountState: FscpV2BootstrapFlowState = deps.accountState ?? "notInitialized";
      const recoveryRaw = deps.accountRecoverySessionId;
      const accountRecoverySessionId =
        typeof recoveryRaw === "string" && recoveryRaw.trim().length > 0
          ? recoveryRaw.trim()
          : null;
      if (accountState !== "notInitialized" && accountRecoverySessionId === null) {
        return { kind: "failed", code: "params" };
      }
      if (commands.bootstrapEpochWithPassword === undefined) {
        return { kind: "failed", code: null };
      }
      const request: FscpV2BootstrapEpochWithPasswordRequest = {
        ownerUserUuid: owner,
        deviceUuid,
        newKeyEpochId,
        idempotencyKey,
        uxConfirmationId,
        signedPreKeyId: preKeys.signedPreKeyId,
        oneTimePreKeyIds: preKeys.oneTimePreKeyIds,
        backupKeyId,
        createdAt,
        updatedAt: createdAt,
        accountState,
        accountRecoverySessionId,
        accountPassword: deps.accountPassword,
      };
      outcome = await commands.bootstrapEpochWithPassword(request);
    } else {
      const request: FscpV2BootstrapEpochRequest = {
        ownerUserUuid: owner,
        deviceUuid,
        newKeyEpochId,
        idempotencyKey,
        uxConfirmationId,
        signedPreKeyId: preKeys.signedPreKeyId,
        oneTimePreKeyIds: preKeys.oneTimePreKeyIds,
        backupKeyId,
        createdAt,
        updatedAt: createdAt,
      };
      outcome = await commands.bootstrapEpoch(request);
    }
    if (outcome.status === "bootstrapped") {
      if (!isNonBlankString(outcome.newKeyEpochId)) {
        return { kind: "failed", code: null };
      }
      return { kind: "bootstrapped", newKeyEpochId: outcome.newKeyEpochId };
    }
    if (outcome.status === "rejected") {
      return { kind: "rejected", code: outcome.code ?? "unknown" };
    }
    return { kind: "failed", code: null };
  } catch {
    return { kind: "failed", code: null };
  }
}
