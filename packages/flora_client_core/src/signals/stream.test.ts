import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  SessionRecord,
  SessionSnapshot,
  SessionStore,
  SessionTokens,
} from "../auth/types.js";
import {
  configureApiClient,
  resetSessionRefreshStateForTests,
} from "../api/client.js";
import {
  connectSignalsStream,
  parseAppUpdatePayloadForTest,
  parseNotificationRemovedSignalForTest,
  parseReadSignalForTest,
  parseSseChunkForTest,
} from "./stream.js";

function createSessionStore(): SessionStore {
  const expiresAt = "2099-01-01T00:00:00.000Z";
  let revision = 1;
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
    async saveSession(_tokens: SessionTokens) {
      revision += 1;
    },
    async clearSession() {
      revision += 1;
    },
    async hasPendingProfileSetup() {
      return false;
    },
    async setPendingProfileSetup() {
      /* noop */
    },
    async readSession(): Promise<SessionSnapshot> {
      return { revision, session: record() };
    },
    async compareAndSetSession(expectedRevision, next) {
      if (revision !== expectedRevision) return false;
      void next;
      revision += 1;
      return true;
    },
    async compareAndClearSession(expectedRevision) {
      if (revision !== expectedRevision) return false;
      revision += 1;
      return true;
    },
  };
}

describe("connectSignalsStream", () => {
  beforeEach(() => {
    resetSessionRefreshStateForTests();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("does not reject when fetch fails (reconnect path)", async () => {
    vi.useFakeTimers();
    const errors: unknown[] = [];
    const rejections: unknown[] = [];
    const onUnhandled = (reason: unknown) => {
      rejections.push(reason);
    };
    process.on("unhandledRejection", onUnhandled);

    configureApiClient({
      apiBaseUrl: "https://api.flora.test",
      session: createSessionStore(),
      clientIdentity: { platform: "web", appVersion: "test" },
      fetchImpl: (async () => {
        throw new TypeError("Failed to fetch");
      }) as typeof fetch,
      runRefreshExclusive: async (operation) => operation(),
    });

    const handle = connectSignalsStream({
      onError: (error) => {
        errors.push(error);
      },
    });

    await vi.advanceTimersByTimeAsync(0);
    await Promise.resolve();
    await Promise.resolve();

    expect(errors.length).toBeGreaterThanOrEqual(1);
    expect(errors[0]).toBeInstanceOf(TypeError);
    expect(rejections).toEqual([]);

    handle.close();
    process.off("unhandledRejection", onUnhandled);
  });
});

describe("parseReadSignal", () => {
  it("parses camelCase read receipt payload", () => {
    expect(
      parseReadSignalForTest({
        conversationUuid: "conv-1",
        readerUserUuid: "reader-1",
      }),
    ).toEqual({ conversationUuid: "conv-1", readerUserUuid: "reader-1" });
  });

  it("parses PascalCase read receipt payload", () => {
    expect(
      parseReadSignalForTest({
        ConversationUuid: "conv-2",
        ReaderUserUuid: "reader-2",
      }),
    ).toEqual({ conversationUuid: "conv-2", readerUserUuid: "reader-2" });
  });

  it("rejects incomplete payload", () => {
    expect(parseReadSignalForTest({ conversationUuid: "conv-3" })).toBeNull();
    expect(parseReadSignalForTest(null)).toBeNull();
  });
});

describe("parseNotificationRemovedSignal", () => {
  it("parses camelCase notification_removed payload", () => {
    expect(
      parseNotificationRemovedSignalForTest({
        notificationUuid: "notif-1",
        groupKey: "group-a",
      }),
    ).toEqual({ notificationUuid: "notif-1", groupKey: "group-a" });
  });

  it("parses PascalCase notification_removed payload", () => {
    expect(
      parseNotificationRemovedSignalForTest({
        NotificationUuid: "notif-2",
        GroupKey: "group-b",
      }),
    ).toEqual({ notificationUuid: "notif-2", groupKey: "group-b" });
  });

  it("nulls missing groupKey and rejects missing uuid", () => {
    expect(
      parseNotificationRemovedSignalForTest({
        notificationUuid: "notif-3",
      }),
    ).toEqual({ notificationUuid: "notif-3", groupKey: null });
    expect(parseNotificationRemovedSignalForTest({ groupKey: "group-c" })).toBeNull();
    expect(parseNotificationRemovedSignalForTest(null)).toBeNull();
  });
});

describe("parseAppUpdatePayload", () => {
  const sha = "a".repeat(64);
  const valid = {
    version: "1.2.3",
    versionCode: 1203,
    apkUrl: "https://social.flora-s.net/apk/flora-v1.2.3.apk",
    sha256: sha,
    sizeBytes: 5000,
  };

  it("accepts trusted channel URLs with matching version and strict numbers", () => {
    expect(parseAppUpdatePayloadForTest(valid)).toEqual(valid);
    expect(
      parseAppUpdatePayloadForTest({
        Version: "1.2.3",
        VersionCode: "1203",
        ApkUrl: "https://social.flora-s.net/apk/flora.social-v1.2.3-android-abcdef12.apk",
        Sha256: sha.toUpperCase(),
        SizeBytes: "5000",
      }),
    ).toEqual({
      ...valid,
      apkUrl: "https://social.flora-s.net/apk/flora.social-v1.2.3-android-abcdef12.apk",
    });
    expect(
      parseAppUpdatePayloadForTest({ ...valid, sizeBytes: undefined }),
    ).toEqual({ ...valid, sizeBytes: undefined });
  });

  it("rejects untrusted APK URLs", () => {
    for (const apkUrl of [
      "http://social.flora-s.net/apk/flora-v1.2.3.apk",
      "https://evil.example/apk/flora-v1.2.3.apk",
      "https://social.flora-s.net/other/flora-v1.2.3.apk",
      "https://social.flora-s.net/apk/flora-v1.2.3.apk?x=1",
      "https://social.flora-s.net/apk/flora-v1.2.4.apk",
      "file:///apk/flora-v1.2.3.apk",
    ]) {
      expect(parseAppUpdatePayloadForTest({ ...valid, apkUrl }), apkUrl).toBeNull();
    }
  });

  it("rejects non-integer, non-finite and oversized numerics", () => {
    for (const versionCode of [0, -1, 1.5, Number.NaN, Number.POSITIVE_INFINITY, "12abc", "", 3_000_000_000]) {
      expect(parseAppUpdatePayloadForTest({ ...valid, versionCode }), String(versionCode)).toBeNull();
    }
    for (const sizeBytes of [0, -5, 1.5, "abc", 512 * 1024 * 1024 + 1]) {
      expect(parseAppUpdatePayloadForTest({ ...valid, sizeBytes }), String(sizeBytes)).toBeNull();
    }
    expect(parseAppUpdatePayloadForTest({ ...valid, sha256: "abc" })).toBeNull();
    expect(parseAppUpdatePayloadForTest({ ...valid, version: "bad version" })).toBeNull();
  });
});

describe("parseSseChunk", () => {
  it("normalizes CRLF frames split across chunks", () => {
    const connected: unknown[] = [];
    const options = { onConnected: (signal: unknown) => connected.push(signal) };
    const rest = parseSseChunkForTest(
      'event: connected\r\ndata: {"connectionId":"c1"}\r\n\r',
      options,
    );
    expect(connected).toEqual([]);
    expect(parseSseChunkForTest(`${rest}\n`, options)).toBe("");
    expect(connected).toEqual([{ connectionId: "c1" }]);
  });

  it("drops an oversized unterminated frame instead of buffering without bound", () => {
    const messages: unknown[] = [];
    const options = { onMessage: (signal: unknown) => messages.push(signal) };
    expect(parseSseChunkForTest("x".repeat(1_048_577), options)).toBe("");
    expect(messages).toEqual([]);
  });
});
