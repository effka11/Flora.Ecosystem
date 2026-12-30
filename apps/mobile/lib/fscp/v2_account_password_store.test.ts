import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  clearAllV2AccountPasswords,
  clearV2AccountPassword,
  peekV2AccountPassword,
  setV2AccountPassword,
} from "./v2_account_password_store";

const OWNER = "11111111-1111-4111-8111-111111111111";
const OTHER = "22222222-2222-4222-8222-222222222222";
const TTL_MS = 5 * 60 * 1000;

beforeEach(() => {
  clearAllV2AccountPasswords();
});

afterEach(() => {
  vi.useRealTimers();
  clearAllV2AccountPasswords();
});

describe("the in-memory v2 account password store", () => {
  it("stores the password per normalized owner", () => {
    setV2AccountPassword(`  ${OWNER.toUpperCase()}  `, " secret password ");

    expect(peekV2AccountPassword(OWNER)).toBe(" secret password ");
    expect(peekV2AccountPassword(` ${OWNER.toUpperCase()} `)).toBe(" secret password ");
    expect(peekV2AccountPassword(OTHER)).toBeNull();
  });

  it("ignores a blank owner and clears on a blank password", () => {
    setV2AccountPassword("   ", "secret");
    expect(peekV2AccountPassword("   ")).toBeNull();

    setV2AccountPassword(OWNER, "secret");
    setV2AccountPassword(OWNER, "   ");
    expect(peekV2AccountPassword(OWNER)).toBeNull();
  });

  it("clears one owner or every owner", () => {
    setV2AccountPassword(OWNER, "first");
    setV2AccountPassword(OTHER, "second");

    clearV2AccountPassword(` ${OWNER.toUpperCase()} `);
    expect(peekV2AccountPassword(OWNER)).toBeNull();
    expect(peekV2AccountPassword(OTHER)).toBe("second");

    clearAllV2AccountPasswords();
    expect(peekV2AccountPassword(OTHER)).toBeNull();
  });

  it("expires after five minutes", () => {
    vi.useFakeTimers();
    vi.setSystemTime(1_000_000);

    setV2AccountPassword(OWNER, "secret");
    vi.advanceTimersByTime(TTL_MS - 1);
    expect(peekV2AccountPassword(OWNER)).toBe("secret");
    vi.advanceTimersByTime(1);
    expect(peekV2AccountPassword(OWNER)).toBeNull();

    setV2AccountPassword(OWNER, "fresh");
    expect(peekV2AccountPassword(OWNER)).toBe("fresh");
  });
});
