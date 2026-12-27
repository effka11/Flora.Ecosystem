import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SessionRecord, SessionSnapshot, SessionStore } from "../auth/types.js";
import { configureApiClient, resetSessionRefreshStateForTests } from "./client.js";
import { apiGetMessages, apiMarkConversationRead, apiSendMessage } from "./messaging.js";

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

describe("messaging API path encoding", () => {
  beforeEach(() => {
    resetSessionRefreshStateForTests();
  });

  it("encodes the conversation id on read, send and mark-read", async () => {
    const urls: string[] = [];
    const fetchImpl = vi.fn(async (url: string) => {
      urls.push(url);
      return new Response(JSON.stringify({ items: [], nextCursor: null }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      });
    });
    configureApiClient({
      apiBaseUrl: "https://api.test",
      session: createSessionStore(),
      clientIdentity: { platform: "web", appVersion: "test" },
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });

    const id = "../other?x=1#frag";
    const encoded = encodeURIComponent(id);
    await apiGetMessages(id);
    await apiSendMessage(id, "wire");
    await apiMarkConversationRead(id);

    expect(urls).toEqual([
      `https://api.test/api/messaging/conversations/${encoded}/messages`,
      `https://api.test/api/messaging/conversations/${encoded}/messages`,
      `https://api.test/api/messaging/conversations/${encoded}/read`,
    ]);
  });
});
