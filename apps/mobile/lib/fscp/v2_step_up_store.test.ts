import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  V2_STEP_UP_SAFETY_MARGIN_MS,
  clearStepUp,
  peekStepUp,
  recordStepUp,
  useV2StepUpStore,
} from "@/stores/v2_step_up_store";

describe("v2 step-up store", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-17T10:00:00.000Z"));
    clearStepUp();
  });

  afterEach(() => {
    clearStepUp();
    vi.useRealTimers();
  });

  it("returns the recorded token for the normalized owner", () => {
    recordStepUp("  Owner-UUID  ", "fs2s1.token", 300);

    expect(peekStepUp("owner-uuid")).toBe("fs2s1.token");
    expect(peekStepUp(" OWNER-UUID ")).toBe("fs2s1.token");
    expect(peekStepUp("other-owner")).toBeNull();
  });

  it("drops the token once the safety margin is reached", () => {
    recordStepUp("owner-1", "fs2s1.token", 60);

    vi.advanceTimersByTime(60_000 - V2_STEP_UP_SAFETY_MARGIN_MS - 1);
    expect(peekStepUp("owner-1")).toBe("fs2s1.token");

    vi.advanceTimersByTime(1);
    expect(peekStepUp("owner-1")).toBeNull();
    expect(peekStepUp("owner-1")).toBeNull();
    expect(useV2StepUpStore.getState().byOwner).toEqual({});
  });

  it("deletes the expired entry from the store state", () => {
    recordStepUp("owner-1", "fs2s1.token", 10);
    expect(Object.keys(useV2StepUpStore.getState().byOwner)).toEqual(["owner-1"]);

    vi.advanceTimersByTime(10_000);
    expect(peekStepUp("owner-1")).toBeNull();
    expect(useV2StepUpStore.getState().byOwner).toEqual({});
  });

  it("ignores blank owners, blank tokens and non-positive ttls", () => {
    recordStepUp("   ", "fs2s1.token", 300);
    recordStepUp("owner-1", "   ", 300);
    recordStepUp("owner-1", "fs2s1.token", 0);
    recordStepUp("owner-1", "fs2s1.token", -10);
    recordStepUp("owner-1", "fs2s1.token", Number.NaN);

    expect(useV2StepUpStore.getState().byOwner).toEqual({});
  });

  it("clears one owner or every owner", () => {
    recordStepUp("owner-1", "token-1", 300);
    recordStepUp("owner-2", "token-2", 300);

    clearStepUp(" OWNER-1 ");
    expect(peekStepUp("owner-1")).toBeNull();
    expect(peekStepUp("owner-2")).toBe("token-2");

    clearStepUp();
    expect(peekStepUp("owner-2")).toBeNull();
    expect(useV2StepUpStore.getState().byOwner).toEqual({});
  });
});
