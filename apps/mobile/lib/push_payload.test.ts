import { describe, expect, it } from "vitest";
import { parsePushPayload } from "./push_payload";

const CONVERSATION_UUID = "01900000-0000-7000-8000-000000000001";
const SENDER_UUID = "01900000-0000-7000-8000-000000000002";
const NOTIFICATION_UUID = "01900000-0000-7000-8000-000000000003";

describe("parsePushPayload message", () => {
  it("parses a message intent and normalizes UUIDs to lowercase", () => {
    expect(
      parsePushPayload({
        type: "message",
        conversationUuid: CONVERSATION_UUID.toUpperCase(),
        senderUserUuid: SENDER_UUID.toUpperCase(),
      }),
    ).toEqual({
      kind: "message",
      conversationUuid: CONVERSATION_UUID,
      senderUserUuid: SENDER_UUID,
    });
  });

  it("allows a message without senderUserUuid", () => {
    expect(
      parsePushPayload({ type: "message", conversationUuid: CONVERSATION_UUID }),
    ).toEqual({
      kind: "message",
      conversationUuid: CONVERSATION_UUID,
      senderUserUuid: null,
    });
  });

  it("drops plaintext and other non-allowlisted keys", () => {
    const intent = parsePushPayload({
      type: "message",
      conversationUuid: CONVERSATION_UUID,
      senderUserUuid: SENDER_UUID,
      messagePreview: "secret text",
      body: "secret text",
      text: "secret text",
      preview: "secret text",
      tag: CONVERSATION_UUID,
    });
    expect(intent).toEqual({
      kind: "message",
      conversationUuid: CONVERSATION_UUID,
      senderUserUuid: SENDER_UUID,
    });
    expect(JSON.stringify(intent)).not.toContain("secret text");
  });

  it("ignores a message without conversationUuid", () => {
    expect(parsePushPayload({ type: "message", senderUserUuid: SENDER_UUID })).toEqual({
      kind: "ignore",
      reason: "invalid_field",
    });
  });

  it("ignores a message with an invalid conversationUuid", () => {
    expect(
      parsePushPayload({ type: "message", conversationUuid: "not-a-uuid" }),
    ).toEqual({ kind: "ignore", reason: "invalid_field" });
    expect(
      parsePushPayload({ type: "message", conversationUuid: "01900000-0000-7000" }),
    ).toEqual({ kind: "ignore", reason: "invalid_field" });
  });

  it("ignores a message with an invalid senderUserUuid", () => {
    expect(
      parsePushPayload({
        type: "message",
        conversationUuid: CONVERSATION_UUID,
        senderUserUuid: "user@example.com",
      }),
    ).toEqual({ kind: "ignore", reason: "invalid_field" });
  });
});

describe("parsePushPayload notification", () => {
  it("parses notificationUuid when present", () => {
    expect(
      parsePushPayload({ type: "notification", notificationUuid: NOTIFICATION_UUID.toUpperCase() }),
    ).toEqual({ kind: "notification", notificationUuid: NOTIFICATION_UUID });
  });

  it("allows a notification without notificationUuid and drops extra keys", () => {
    expect(
      parsePushPayload({
        type: "notification",
        inboxType: "like",
        text: "someone liked your post",
      }),
    ).toEqual({ kind: "notification", notificationUuid: null });
  });

  it("ignores an invalid notificationUuid", () => {
    expect(
      parsePushPayload({ type: "notification", notificationUuid: "../messages" }),
    ).toEqual({ kind: "ignore", reason: "invalid_field" });
  });
});

describe("parsePushPayload notification_dismiss", () => {
  it("accepts a tag, a uuid, or both", () => {
    expect(parsePushPayload({ type: "notification_dismiss", tag: "follow" })).toEqual({
      kind: "notification_dismiss",
      tag: "follow",
      notificationUuid: null,
    });
    expect(
      parsePushPayload({ type: "notification_dismiss", notificationUuid: NOTIFICATION_UUID }),
    ).toEqual({
      kind: "notification_dismiss",
      tag: null,
      notificationUuid: NOTIFICATION_UUID,
    });
    expect(
      parsePushPayload({
        type: "notification_dismiss",
        tag: `like:${CONVERSATION_UUID}`,
        notificationUuid: NOTIFICATION_UUID,
      }),
    ).toEqual({
      kind: "notification_dismiss",
      tag: `like:${CONVERSATION_UUID}`,
      notificationUuid: NOTIFICATION_UUID,
    });
  });

  it("ignores a dismiss without tag or uuid", () => {
    expect(parsePushPayload({ type: "notification_dismiss" })).toEqual({
      kind: "ignore",
      reason: "invalid_field",
    });
  });

  it("ignores an oversized or control-character tag", () => {
    expect(
      parsePushPayload({ type: "notification_dismiss", tag: "a".repeat(129) }),
    ).toEqual({ kind: "ignore", reason: "invalid_field" });
    expect(
      parsePushPayload({ type: "notification_dismiss", tag: "follow\u0000" }),
    ).toEqual({ kind: "ignore", reason: "invalid_field" });
  });
});

describe("parsePushPayload app_update", () => {
  it("parses a bounded version and allows it to be absent", () => {
    expect(parsePushPayload({ type: "app_update", version: "1.2.3" })).toEqual({
      kind: "app_update",
      version: "1.2.3",
    });
    expect(parsePushPayload({ type: "app_update" })).toEqual({
      kind: "app_update",
      version: null,
    });
  });

  it("ignores empty, oversized and non-string versions", () => {
    expect(parsePushPayload({ type: "app_update", version: "   " })).toEqual({
      kind: "ignore",
      reason: "invalid_field",
    });
    expect(parsePushPayload({ type: "app_update", version: "1".repeat(41) })).toEqual({
      kind: "ignore",
      reason: "invalid_field",
    });
    expect(parsePushPayload({ type: "app_update", version: 3 })).toEqual({
      kind: "ignore",
      reason: "invalid_field",
    });
  });
});

describe("parsePushPayload closed allowlist", () => {
  it("ignores unknown and missing types", () => {
    expect(parsePushPayload({ type: "secure_message_v1", conversationUuid: CONVERSATION_UUID })).toEqual({
      kind: "ignore",
      reason: "unknown_type",
    });
    expect(parsePushPayload({ conversationUuid: CONVERSATION_UUID })).toEqual({
      kind: "ignore",
      reason: "unknown_type",
    });
    expect(parsePushPayload({ type: 42 })).toEqual({
      kind: "ignore",
      reason: "unknown_type",
    });
  });

  it("ignores non-object payloads without throwing", () => {
    for (const value of [null, undefined, "", "message", 7, [CONVERSATION_UUID]]) {
      expect(parsePushPayload(value)).toEqual({ kind: "ignore", reason: "not_object" });
    }
  });
});
