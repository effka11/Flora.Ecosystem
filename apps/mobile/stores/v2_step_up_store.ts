import { create } from "zustand";

/** Keep a safety margin so a token is never sent close to its server-side expiry. */
export const V2_STEP_UP_SAFETY_MARGIN_MS = 5_000;

type V2StepUpEntry = Readonly<{
  token: string;
  expiresAtMs: number;
}>;

type V2StepUpState = {
  /** Normalized owner -> in-memory step-up token (never persisted). */
  byOwner: Record<string, V2StepUpEntry>;
  setEntry: (owner: string, entry: V2StepUpEntry) => void;
  deleteOwner: (owner: string) => void;
  clear: () => void;
};

function normalizeOwner(ownerUserUuid: string): string {
  return ownerUserUuid.trim().toLowerCase();
}

export const useV2StepUpStore = create<V2StepUpState>((set) => ({
  byOwner: {},
  setEntry(owner, entry) {
    set((state) => ({ byOwner: { ...state.byOwner, [owner]: entry } }));
  },
  deleteOwner(owner) {
    set((state) => {
      if (!(owner in state.byOwner)) return state;
      const next = { ...state.byOwner };
      delete next[owner];
      return { byOwner: next };
    });
  },
  clear() {
    set({ byOwner: {} });
  },
}));

/**
 * Record a step-up token for the owner in process memory only.
 *
 * Blank owners/tokens and non-positive TTLs are ignored, so a failed response can never poison
 * the store. The expiry is computed from the current wall clock plus the server TTL.
 */
export function recordStepUp(
  ownerUserUuid: string,
  stepUpToken: string,
  expiresInSeconds: number,
): void {
  const owner = normalizeOwner(ownerUserUuid);
  if (!owner) return;
  if (typeof stepUpToken !== "string" || stepUpToken.trim().length === 0) return;
  if (!Number.isFinite(expiresInSeconds) || expiresInSeconds <= 0) return;
  useV2StepUpStore.getState().setEntry(owner, {
    token: stepUpToken,
    expiresAtMs: Date.now() + expiresInSeconds * 1000,
  });
}

/**
 * Read the owner's token when it is still usable, otherwise drop it and return `null`.
 *
 * A token is usable only while `now < expiresAt - safetyMargin`; the expired entry is deleted so
 * a stale token is never retried after the server stopped accepting it.
 */
export function peekStepUp(ownerUserUuid: string): string | null {
  const owner = normalizeOwner(ownerUserUuid);
  if (!owner) return null;
  const entry = useV2StepUpStore.getState().byOwner[owner];
  if (entry === undefined) return null;
  if (Date.now() < entry.expiresAtMs - V2_STEP_UP_SAFETY_MARGIN_MS) {
    return entry.token;
  }
  useV2StepUpStore.getState().deleteOwner(owner);
  return null;
}

/** Clear the step-up token of one owner, or every owner when no owner is given. */
export function clearStepUp(ownerUserUuid?: string): void {
  if (ownerUserUuid === undefined) {
    useV2StepUpStore.getState().clear();
    return;
  }
  const owner = normalizeOwner(ownerUserUuid);
  if (!owner) return;
  useV2StepUpStore.getState().deleteOwner(owner);
}
