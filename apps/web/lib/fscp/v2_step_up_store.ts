/**
 * In-memory step-up token store for the FCS-2 web flows (D29).
 *
 * The token is obtained once after a password login and used for at most the server TTL (300 s) by
 * the v2 bootstrap step-up and pending-device auto-approve consent. It exists only in module
 * memory, never in localStorage/sessionStorage/IndexedDB/cookies, and is cleared on logout or a
 * 403 rejection. Mirrors mobile's `v2_step_up_store`.
 */

/** Keep a safety margin so a token is never sent close to its server-side expiry. */
export const V2_STEP_UP_SAFETY_MARGIN_MS = 5_000;

type V2StepUpEntry = Readonly<{
  token: string;
  expiresAtMs: number;
}>;

const tokens = new Map<string, V2StepUpEntry>();

function normalizeOwner(ownerUserUuid: string): string {
  return ownerUserUuid.trim().toLowerCase();
}

/**
 * Record a step-up token for `ownerUserUuid` in process memory only.
 *
 * Blank owners/tokens and non-positive or non-finite TTLs are ignored.
 */
export function recordV2StepUp(
  ownerUserUuid: string,
  stepUpToken: string,
  expiresInSeconds: number,
): void {
  const owner = normalizeOwner(ownerUserUuid);
  if (!owner) return;
  if (typeof stepUpToken !== "string" || stepUpToken.trim().length === 0) return;
  if (!Number.isFinite(expiresInSeconds) || expiresInSeconds <= 0) return;
  tokens.set(owner, {
    token: stepUpToken,
    expiresAtMs: Date.now() + expiresInSeconds * 1000,
  });
}

/**
 * Read the owner's token when it is still usable, otherwise drop it and return `null`.
 *
 * A token is usable only while `now < expiresAt - safetyMargin`.
 */
export function peekV2StepUp(ownerUserUuid: string): string | null {
  const owner = normalizeOwner(ownerUserUuid);
  if (!owner) return null;
  const entry = tokens.get(owner);
  if (entry === undefined) return null;
  if (Date.now() < entry.expiresAtMs - V2_STEP_UP_SAFETY_MARGIN_MS) {
    return entry.token;
  }
  tokens.delete(owner);
  return null;
}

/** Clear the step-up token of one owner, or every owner when no owner is given. */
export function clearV2StepUp(ownerUserUuid?: string): void {
  if (ownerUserUuid === undefined) {
    tokens.clear();
    return;
  }
  const owner = normalizeOwner(ownerUserUuid);
  if (!owner) return;
  tokens.delete(owner);
}
