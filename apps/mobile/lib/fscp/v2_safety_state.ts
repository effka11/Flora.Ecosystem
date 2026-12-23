/**
 * Persistence for the v2 safety-number verified state (`FCS2-5b`, mobile slice 104b).
 *
 * Keeps one record per owner and conversation: the last state built by `v2_safety_number` plus
 * the caller-supplied `updatedAt` timestamp. The storage port is injected, so the layer runs in
 * node vitest and in any host that provides read/write/remove.
 *
 * `load` never throws: a storage failure, unreadable JSON or a value outside the stored-state
 * contract is `null`. `save` and `clear` are no-ops for a blank owner or conversation and
 * propagate storage errors unchanged. The layer does not derive safety numbers, call the network
 * or import Expo/React Native APIs.
 */

import {
  FSCP_V2_SAFETY_NUMBER_HEX_LENGTH,
  type V2SafetyIdentity,
  type V2SafetyVerifiedState,
} from "./v2_safety_number";

/** Minimal asynchronous storage port; keys and values are opaque strings. */
export type V2SafetyStateStorage = Readonly<{
  read(key: string): Promise<string | null>;
  write(key: string, value: string): Promise<void>;
  remove(key: string): Promise<void>;
}>;

/** One persisted record: the verified state and the caller's UTC ISO-8601 save time. */
export type V2SafetyStoredState = Readonly<{
  state: V2SafetyVerifiedState;
  updatedAt: string;
}>;

/** Injected seams: the only storage the store uses. */
export type V2SafetyStateStoreDeps = Readonly<{
  storage: V2SafetyStateStorage;
}>;

/**
 * Prefix of every persisted safety-state key. The session-end wipe deletes by this prefix, so the
 * key shape has exactly one owner.
 */
export const V2_SAFETY_STATE_KEY_PREFIX = "fscp.v2.safety.v1.";

/** The body of a valid safety number; the length check enforces the exact 128 characters. */
const SAFETY_NUMBER_HEX_PATTERN = /^[0-9a-f]+$/;

/** The canonical key for an owner/conversation pair, or `null` when either side is blank. */
function storageKey(ownerUserUuid: string, conversationUuid: string): string | null {
  const owner = ownerUserUuid.trim().toLowerCase();
  const conversation = conversationUuid.trim().toLowerCase();
  if (owner.length === 0 || conversation.length === 0) {
    return null;
  }
  return `${V2_SAFETY_STATE_KEY_PREFIX}${owner}.${conversation}`;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** A required string field; whitespace-only text counts as blank. */
function isNonBlankString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

/** One endpoint identity with the four contract fields only; unknown keys are dropped. */
function identityFromJson(value: unknown): V2SafetyIdentity | null {
  if (!isRecord(value)) {
    return null;
  }
  const { userUuid, keyEpochId, ed25519PublicKeyBase64Url, mlDsa65PublicKeyBase64Url } = value;
  if (
    !isNonBlankString(userUuid) ||
    !isNonBlankString(keyEpochId) ||
    !isNonBlankString(ed25519PublicKeyBase64Url) ||
    !isNonBlankString(mlDsa65PublicKeyBase64Url)
  ) {
    return null;
  }
  return { userUuid, keyEpochId, ed25519PublicKeyBase64Url, mlDsa65PublicKeyBase64Url };
}

function isSafetyNumber(value: unknown): value is string {
  return (
    typeof value === "string" &&
    value.length === FSCP_V2_SAFETY_NUMBER_HEX_LENGTH &&
    SAFETY_NUMBER_HEX_PATTERN.test(value)
  );
}

/** Strict parse: any shape outside `V2SafetyStoredState` is `null`, extra fields are dropped. */
function storedStateFromJson(raw: string): V2SafetyStoredState | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return null;
  }

  if (!isRecord(parsed) || !isNonBlankString(parsed.updatedAt) || !isRecord(parsed.state)) {
    return null;
  }

  const { safetyNumber, first, second, verified } = parsed.state;
  if (!isSafetyNumber(safetyNumber) || typeof verified !== "boolean") {
    return null;
  }

  const firstIdentity = identityFromJson(first);
  const secondIdentity = identityFromJson(second);
  if (firstIdentity === null || secondIdentity === null) {
    return null;
  }

  return {
    state: { safetyNumber, first: firstIdentity, second: secondIdentity, verified },
    updatedAt: parsed.updatedAt,
  };
}

/** A fresh identity with the four contract fields only; unknown keys never reach storage. */
function canonicalIdentity(identity: V2SafetyIdentity): V2SafetyIdentity {
  return {
    userUuid: identity.userUuid,
    keyEpochId: identity.keyEpochId,
    ed25519PublicKeyBase64Url: identity.ed25519PublicKeyBase64Url,
    mlDsa65PublicKeyBase64Url: identity.mlDsa65PublicKeyBase64Url,
  };
}

/** The exact persisted JSON: canonical fields only, unknown input keys are dropped. */
function serializeStoredState(stored: V2SafetyStoredState): string {
  return JSON.stringify({
    state: {
      safetyNumber: stored.state.safetyNumber,
      first: canonicalIdentity(stored.state.first),
      second: canonicalIdentity(stored.state.second),
      verified: stored.state.verified,
    },
    updatedAt: stored.updatedAt,
  });
}

/**
 * Bind the store to one storage port.
 *
 * `load` maps a missing key, a storage failure and an invalid record to `null`. `save` and
 * `clear` never touch storage for a blank owner or conversation; otherwise storage errors
 * propagate unchanged to the caller.
 */
export function createV2SafetyStateStore(deps: V2SafetyStateStoreDeps): {
  load(ownerUserUuid: string, conversationUuid: string): Promise<V2SafetyStoredState | null>;
  save(
    ownerUserUuid: string,
    conversationUuid: string,
    stored: V2SafetyStoredState,
  ): Promise<void>;
  clear(ownerUserUuid: string, conversationUuid: string): Promise<void>;
} {
  const load = async (
    ownerUserUuid: string,
    conversationUuid: string,
  ): Promise<V2SafetyStoredState | null> => {
    const key = storageKey(ownerUserUuid, conversationUuid);
    if (key === null) {
      return null;
    }

    try {
      const raw = await deps.storage.read(key);
      return raw === null ? null : storedStateFromJson(raw);
    } catch {
      return null;
    }
  };

  const save = async (
    ownerUserUuid: string,
    conversationUuid: string,
    stored: V2SafetyStoredState,
  ): Promise<void> => {
    const key = storageKey(ownerUserUuid, conversationUuid);
    if (key === null) {
      return;
    }
    await deps.storage.write(key, serializeStoredState(stored));
  };

  const clear = async (ownerUserUuid: string, conversationUuid: string): Promise<void> => {
    const key = storageKey(ownerUserUuid, conversationUuid);
    if (key === null) {
      return;
    }
    await deps.storage.remove(key);
  };

  return { load, save, clear };
}
