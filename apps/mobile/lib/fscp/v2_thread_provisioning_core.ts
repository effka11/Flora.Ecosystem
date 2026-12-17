/**
 * Portable background-retry coordinator for thread-triggered v2 device provisioning.
 *
 * A DM thread may be opened while the device is still pending the recovery envelope. The screen
 * asks this layer for one background retry on mount and on every foreground return; the gate
 * admits at most one attempt per owner+conversation cooldown, is closed for group chats, blank
 * ids, unavailable runtime or an already-known active device, and never polls. After the
 * provisioning attempt settles the coordinator re-reads the active device uuid and returns both
 * verdicts, swallowing every rejection so the caller never sees an exception.
 *
 * No React Native, Expo, storage or logging here; the provisioning and active-device reads are
 * injected, so the module runs in node vitest and inside Hermes.
 */

import type { V2DeviceProvisioningResult } from "./v2_device_provisioning_core";

/** Cooldown between two background attempts for the same owner and conversation. */
export const V2_THREAD_PROVISIONING_RETRY_COOLDOWN_MS = 15_000;

/** Inputs of one thread retry request: the signed-in owner, conversation and known device. */
export type V2ThreadProvisioningRetryParams = Readonly<{
  ownerUserUuid: string | null | undefined;
  conversationUuid: string | null | undefined;
  isGroupChat: boolean;
  activeDeviceUuid: string | null;
}>;

/** Gate input: the request plus the live runtime availability probe. */
export type V2ThreadProvisioningRetryGateInput = V2ThreadProvisioningRetryParams &
  Readonly<{ runtimeAvailable: boolean }>;

/**
 * Stable cooldown key of one eligible trigger, or `null` when the trigger must not run.
 * A group chat, unavailable runtime, blank owner/conversation or known active device is closed.
 */
export function v2ThreadProvisioningRetryKey(
  input: V2ThreadProvisioningRetryGateInput,
): string | null {
  if (input.isGroupChat || !input.runtimeAvailable) return null;
  const owner = typeof input.ownerUserUuid === "string" ? input.ownerUserUuid.trim() : "";
  const conversation =
    typeof input.conversationUuid === "string" ? input.conversationUuid.trim() : "";
  if (owner.length === 0 || conversation.length === 0) return null;
  const active = input.activeDeviceUuid?.trim() ?? "";
  if (active.length > 0) return null;
  return `${owner.toLowerCase()}|${conversation.toLowerCase()}`;
}

/** One-attempt-per-key cooldown gate; `tryAcquire` records the attempt only when it admits it. */
export type V2ThreadProvisioningRetryGate = Readonly<{
  tryAcquire(input: V2ThreadProvisioningRetryGateInput): string | null;
  reset(): void;
}>;

/**
 * Bind the cooldown gate to the clock.
 *
 * A key is admitted when it has never been seen or the cooldown elapsed since its last admitted
 * attempt. Different owner+conversation keys do not block each other. `reset` clears every key.
 */
export function createV2ThreadProvisioningRetryGate(
  options: Readonly<{ now?: () => number; cooldownMs?: number }> = {},
): V2ThreadProvisioningRetryGate {
  const now = options.now ?? (() => Date.now());
  const cooldownMs = options.cooldownMs ?? V2_THREAD_PROVISIONING_RETRY_COOLDOWN_MS;
  const lastAcquiredByKey = new Map<string, number>();

  return {
    tryAcquire(input) {
      const key = v2ThreadProvisioningRetryKey(input);
      if (key === null) return null;
      const at = now();
      const previous = lastAcquiredByKey.get(key);
      if (previous !== undefined && at - previous < cooldownMs) {
        return null;
      }
      lastAcquiredByKey.set(key, at);
      return key;
    },
    reset() {
      lastAcquiredByKey.clear();
    },
  };
}

/** Injected seams: runtime availability, provisioning attempt and the active-device read. */
export type V2ThreadProvisioningRetryDeps = Readonly<{
  isAvailable: () => boolean;
  provision: (ownerUserUuid: string) => Promise<V2DeviceProvisioningResult>;
  resolveActiveDeviceUuid: (ownerUserUuid: string) => Promise<string | null>;
  gate?: V2ThreadProvisioningRetryGate;
  now?: () => number;
  cooldownMs?: number;
}>;

/** Outcome of one trigger: no attempt was made, or provisioning settled and the device re-read. */
export type V2ThreadProvisioningRetryOutcome =
  | Readonly<{ kind: "skipped" }>
  | Readonly<{
      kind: "settled";
      result: V2DeviceProvisioningResult;
      activeDeviceUuid: string | null;
    }>;

/** Surface used by the thread screen: one non-throwing trigger plus a test/reset hook. */
export type V2ThreadProvisioningRetry = Readonly<{
  retry(params: V2ThreadProvisioningRetryParams): Promise<V2ThreadProvisioningRetryOutcome>;
  reset(): void;
}>;

/**
 * Bind the retry coordinator to its seams.
 *
 * A gated trigger runs the provisioning attempt and, whatever its verdict (including a
 * rejection mapped to `failed` / `unexpected`), re-reads the active device uuid through the
 * injected resolver. A throwing availability probe, resolver or attempt never rejects the
 * caller: an unavailable runtime skips, a resolver failure yields `null`.
 */
export function createV2ThreadProvisioningRetry(
  deps: V2ThreadProvisioningRetryDeps,
): V2ThreadProvisioningRetry {
  const gate =
    deps.gate ??
    createV2ThreadProvisioningRetryGate({
      ...(deps.now !== undefined ? { now: deps.now } : {}),
      ...(deps.cooldownMs !== undefined ? { cooldownMs: deps.cooldownMs } : {}),
    });

  const retry = async (
    params: V2ThreadProvisioningRetryParams,
  ): Promise<V2ThreadProvisioningRetryOutcome> => {
    try {
      let runtimeAvailable = false;
      try {
        runtimeAvailable = deps.isAvailable() === true;
      } catch {
        runtimeAvailable = false;
      }
      if (gate.tryAcquire({ ...params, runtimeAvailable }) === null) {
        return { kind: "skipped" };
      }

      const owner = params.ownerUserUuid?.trim() ?? "";
      let result: V2DeviceProvisioningResult;
      try {
        result = await deps.provision(owner);
      } catch {
        result = { kind: "failed", stage: "unexpected", code: null };
      }

      let activeDeviceUuid: string | null = null;
      try {
        const resolved = await deps.resolveActiveDeviceUuid(owner);
        const trimmed = typeof resolved === "string" ? resolved.trim() : "";
        activeDeviceUuid = trimmed.length > 0 ? trimmed : null;
      } catch {
        activeDeviceUuid = null;
      }

      return { kind: "settled", result, activeDeviceUuid };
    } catch {
      return { kind: "skipped" };
    }
  };

  return { retry, reset: () => gate.reset() };
}
