/**
 * Pure v2 safety-number layer (`FCS2-5b`, mobile slice 96b).
 *
 * Derives the `fscp_v2.md` §9 safety number through `FscpV2Host.safetyNumber` and maps the native
 * answer plus the caller's previous verified state to one closed transition: `new`, `unchanged` or
 * `changed`, with the key-change warning and the verified reset. The identity pair compares
 * unordered, so swapped participants with the same keys and epochs are not a change; a changed
 * number without changed identities is a change without the key warning.
 *
 * Validation runs before the host call: the conversation UUID and every identity field must carry
 * text after trim, and the request carries the trimmed values in caller order. The native answer
 * must be exactly 128 lowercase hex characters and is never repaired or lowercased. The layer
 * stores, caches, retries and logs nothing, and host errors propagate unchanged, so it runs in node
 * vitest and in Hermes.
 */

import type { FscpV2SafetyNumberDto } from "../../modules/flora_client_ffi/src/bridge";
import { FscpV2HostError, type FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";

/** Exact length of the v2 safety number: `SHA-512` as lowercase hex. */
export const FSCP_V2_SAFETY_NUMBER_HEX_LENGTH = 128;

/** One endpoint identity of a 1:1 conversation: account, epoch and both public keys. */
export type V2SafetyIdentity = Readonly<{
  userUuid: string;
  keyEpochId: string;
  ed25519PublicKeyBase64Url: string;
  mlDsa65PublicKeyBase64Url: string;
}>;

/** Everything a derivation needs: the conversation and both endpoint identities. */
export type V2SafetyNumberParams = Readonly<{
  conversationUuid: string;
  first: V2SafetyIdentity;
  second: V2SafetyIdentity;
}>;

/** The value a caller keeps as its verified state; this layer only reads and builds it. */
export type V2SafetyVerifiedState = Readonly<{
  safetyNumber: string;
  first: V2SafetyIdentity;
  second: V2SafetyIdentity;
  verified: boolean;
}>;

/** One derivation verdict with the state the caller keeps for the next comparison. */
export type V2SafetyNumberOutcome = Readonly<{
  safetyNumber: string;
  status: "new" | "unchanged" | "changed";
  verified: boolean;
  keyChanged: boolean;
  state: V2SafetyVerifiedState;
}>;

/** The string body of a valid number; the length check enforces the exact 128 characters. */
const SAFETY_NUMBER_HEX_PATTERN = /^[0-9a-f]+$/;

function malformed(detail: string): FscpV2HostError {
  return new FscpV2HostError(`flora-client-ffi: ${detail}`);
}

/** A required string field as its trimmed value; the field name is the only message detail. */
function requireNonBlankField(value: unknown, field: string): string {
  if (typeof value !== "string" || value.trim().length === 0) {
    throw malformed(`safety number requires a non-empty ${field}`);
  }
  return value.trim();
}

/** Validate one endpoint identity and return its trimmed copy. */
function normalizeIdentity(identity: V2SafetyIdentity, label: "first" | "second"): V2SafetyIdentity {
  return {
    userUuid: requireNonBlankField(identity.userUuid, `${label}.userUuid`),
    keyEpochId: requireNonBlankField(identity.keyEpochId, `${label}.keyEpochId`),
    ed25519PublicKeyBase64Url: requireNonBlankField(
      identity.ed25519PublicKeyBase64Url,
      `${label}.ed25519PublicKeyBase64Url`,
    ),
    mlDsa65PublicKeyBase64Url: requireNonBlankField(
      identity.mlDsa65PublicKeyBase64Url,
      `${label}.mlDsa65PublicKeyBase64Url`,
    ),
  };
}

/** The native answer must already be 128 lowercase hex characters; it is never repaired. */
function requireSafetyNumber(result: FscpV2SafetyNumberDto): string {
  const value: unknown = result.safetyNumber;
  if (
    typeof value !== "string" ||
    value.length !== FSCP_V2_SAFETY_NUMBER_HEX_LENGTH ||
    !SAFETY_NUMBER_HEX_PATTERN.test(value)
  ) {
    throw malformed(
      `safety number must be ${FSCP_V2_SAFETY_NUMBER_HEX_LENGTH} lowercase hex characters`,
    );
  }
  return value;
}

/** Field-by-field equality on trimmed values. */
function sameIdentity(a: V2SafetyIdentity, b: V2SafetyIdentity): boolean {
  return (
    a.userUuid.trim() === b.userUuid.trim() &&
    a.keyEpochId.trim() === b.keyEpochId.trim() &&
    a.ed25519PublicKeyBase64Url.trim() === b.ed25519PublicKeyBase64Url.trim() &&
    a.mlDsa65PublicKeyBase64Url.trim() === b.mlDsa65PublicKeyBase64Url.trim()
  );
}

/** The pair is unordered: swapped participants with the same identities are the same pair. */
function sameIdentityPair(
  aFirst: V2SafetyIdentity,
  aSecond: V2SafetyIdentity,
  bFirst: V2SafetyIdentity,
  bSecond: V2SafetyIdentity,
): boolean {
  return (
    (sameIdentity(aFirst, bFirst) && sameIdentity(aSecond, bSecond)) ||
    (sameIdentity(aFirst, bSecond) && sameIdentity(aSecond, bFirst))
  );
}

/**
 * Bind the derivation to the host.
 *
 * `derive` validates the params, calls `host.safetyNumber` exactly once with the trimmed values in
 * caller order, validates the native answer and compares it with the previous state: a `null` or
 * absent previous state is `new`, the same unordered identity pair and the same number is
 * `unchanged`, everything else is `changed`. Only an unchanged pair keeps the previous verified
 * flag; a key change raises the warning, a number-only change does not. The returned state is a
 * fresh value, and nothing is stored, cached or retried here.
 */
export function createV2SafetyNumber(
  host: Pick<FscpV2Host, "safetyNumber">,
): {
  derive(
    params: V2SafetyNumberParams,
    previous?: V2SafetyVerifiedState | null,
  ): Promise<V2SafetyNumberOutcome>;
} {
  const derive = async (
    params: V2SafetyNumberParams,
    previous: V2SafetyVerifiedState | null = null,
  ): Promise<V2SafetyNumberOutcome> => {
    const conversationUuid = requireNonBlankField(params.conversationUuid, "conversationUuid");
    const first = normalizeIdentity(params.first, "first");
    const second = normalizeIdentity(params.second, "second");

    const result = await host.safetyNumber({ conversationUuid, first, second });
    const safetyNumber = requireSafetyNumber(result);

    const samePair =
      previous !== null && sameIdentityPair(first, second, previous.first, previous.second);
    const unchanged = samePair && previous !== null && previous.safetyNumber === safetyNumber;
    const status: V2SafetyNumberOutcome["status"] =
      previous === null ? "new" : unchanged ? "unchanged" : "changed";
    const keyChanged = previous !== null && !samePair;
    const verified = unchanged && previous !== null ? previous.verified : false;

    return {
      safetyNumber,
      status,
      verified,
      keyChanged,
      state: { safetyNumber, first, second, verified },
    };
  };

  return { derive };
}

/** Mark a state verified without mutating the input; every other field is kept as is. */
export function markV2SafetyVerified(state: V2SafetyVerifiedState): V2SafetyVerifiedState {
  return { ...state, verified: true };
}
