import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SessionRecord, SessionSnapshot, SessionStore } from "../auth/types.js";
import { apiUrl, authFetch, configureApiClient, resetSessionRefreshStateForTests } from "./client.js";

function createSessionStore(): SessionStore {
  const expiresAt = "2099-01-01T00:00:00.000Z";
  const record = (): SessionRecord => ({
    accessToken: "tok",
    refresh: { kind: "cookie" },
    expiresAt,
  });
  return {
    async getAccessToken() {
      return "tok";
    },
    async getRefreshToken() {
      return null;
    },
    async getExpiresAt() {
      return expiresAt;
    },
    async saveSession() {
      /* noop */
    },
    async clearSession() {
      /* noop */
    },
    async hasPendingProfileSetup() {
      return false;
    },
    async setPendingProfileSetup() {
      /* noop */
    },
    async readSession(): Promise<SessionSnapshot> {
      return { revision: 1, session: record() };
    },
    async compareAndSetSession() {
      return true;
    },
    async compareAndClearSession() {
      return true;
    },
  };
}

describe("API URL guards", () => {
  beforeEach(() => {
    resetSessionRefreshStateForTests();
  });

  it("rejects protocol-relative, backslash and control-character paths", () => {
    configureApiClient({
      apiBaseUrl: "",
      session: createSessionStore(),
      clientIdentity: { platform: "web", appVersion: "test" },
    });

    expect(() => apiUrl("//evil.test/x")).toThrow();
    expect(() => apiUrl("/api/\\evil")).toThrow();
    expect(() => apiUrl("/api/\u0000x")).toThrow();
    expect(apiUrl("/api/auth/me")).toBe("/api/auth/me");
    expect(apiUrl("api/auth/me")).toBe("/api/auth/me");
  });

  it("rejects unsafe authFetch baseUrl overrides before any request", async () => {
    const fetchImpl = vi.fn();
    configureApiClient({
      apiBaseUrl: "https://api.test",
      session: createSessionStore(),
      clientIdentity: { platform: "web", appVersion: "test" },
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });

    await expect(authFetch("/api/x", {}, { baseUrl: "//evil.test" })).rejects.toThrow();
    await expect(
      authFetch("/api/x", {}, { baseUrl: "javascript:alert(1)" }),
    ).rejects.toThrow();
    expect(fetchImpl).not.toHaveBeenCalled();
  });

  it("keeps an explicit http(s) baseUrl for the stream override", async () => {
    const fetchImpl = vi.fn(
      async () =>
        new Response("{}", {
          status: 200,
          headers: { "Content-Type": "application/json" },
        }),
    );
    configureApiClient({
      apiBaseUrl: "https://api.test",
      session: createSessionStore(),
      clientIdentity: { platform: "web", appVersion: "test" },
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });

    await authFetch("/api/x", {}, { baseUrl: "https://stream.test/" });

    expect(fetchImpl.mock.calls[0]?.[0]).toBe("https://stream.test/api/x");
  });
});
