import { describe, expect, it } from "vitest";
import { FLORA_DEEP_LINK_SCHEMES, validateDeepLink } from "./deep_link_validation";

const CONVERSATION_UUID = "01900000-0000-7000-8000-0000000000aa";

describe("validateDeepLink allowed targets", () => {
  it("accepts the messages list", () => {
    expect(validateDeepLink("flora://messages")).toEqual({ kind: "messages" });
  });

  it("accepts a message thread and normalizes the UUID", () => {
    expect(validateDeepLink(`flora://messages/${CONVERSATION_UUID.toUpperCase()}`)).toEqual({
      kind: "messages_thread",
      conversationUuid: CONVERSATION_UUID,
    });
  });

  it("accepts the notifications screen", () => {
    expect(validateDeepLink("flora://notifications")).toEqual({ kind: "notifications" });
  });

  it("accepts the development scheme and an empty authority", () => {
    expect(FLORA_DEEP_LINK_SCHEMES).toEqual(["flora", "flora-dev"]);
    expect(validateDeepLink(`flora-dev://messages/${CONVERSATION_UUID}`)).toEqual({
      kind: "messages_thread",
      conversationUuid: CONVERSATION_UUID,
    });
    expect(validateDeepLink(`flora:///messages/${CONVERSATION_UUID}`)).toEqual({
      kind: "messages_thread",
      conversationUuid: CONVERSATION_UUID,
    });
  });
});

describe("validateDeepLink scheme and authority", () => {
  it("rejects foreign schemes", () => {
    expect(validateDeepLink(`https://flora.social/messages/${CONVERSATION_UUID}`)).toBeNull();
    expect(validateDeepLink(`evil://messages/${CONVERSATION_UUID}`)).toBeNull();
    expect(validateDeepLink(`flora:/messages/${CONVERSATION_UUID}`)).toBeNull();
  });

  it("rejects a non-lowercase scheme", () => {
    expect(validateDeepLink("Flora://messages")).toBeNull();
    expect(validateDeepLink("FLORA://notifications")).toBeNull();
  });

  it("rejects host injection", () => {
    expect(validateDeepLink("flora://evil.example/messages")).toBeNull();
    expect(validateDeepLink(`flora://messages.evil/${CONVERSATION_UUID}`)).toBeNull();
  });

  it("rejects userinfo and port injection", () => {
    expect(validateDeepLink(`flora://user@messages/${CONVERSATION_UUID}`)).toBeNull();
    expect(validateDeepLink(`flora://messages:8080/${CONVERSATION_UUID}`)).toBeNull();
    expect(validateDeepLink("flora://user:pass@notifications")).toBeNull();
  });
});

describe("validateDeepLink path hardening", () => {
  it("rejects traversal segments", () => {
    expect(validateDeepLink("flora://messages/../notifications")).toBeNull();
    expect(validateDeepLink("flora://messages/./notifications")).toBeNull();
    expect(validateDeepLink("flora://messages/%2e%2e/notifications")).toBeNull();
  });

  it("rejects encoded separators and percent-encoding", () => {
    expect(validateDeepLink(`flora://messages%2F${CONVERSATION_UUID}`)).toBeNull();
    expect(validateDeepLink(`flora://messages/${CONVERSATION_UUID}%2Fextra`)).toBeNull();
    expect(validateDeepLink(`flora://messages/${CONVERSATION_UUID}%5C..`)).toBeNull();
  });

  it("rejects query and fragment noise", () => {
    expect(validateDeepLink(`flora://messages/${CONVERSATION_UUID}?senderUserUuid=x`)).toBeNull();
    expect(validateDeepLink(`flora://messages/${CONVERSATION_UUID}#section`)).toBeNull();
    expect(validateDeepLink("flora://notifications?tab=all")).toBeNull();
  });

  it("rejects overlong links", () => {
    expect(validateDeepLink(`flora://messages/${"a".repeat(513)}`)).toBeNull();
  });

  it("rejects paths outside the allowlist", () => {
    expect(validateDeepLink(`flora://messages/${CONVERSATION_UUID}/extra`)).toBeNull();
    expect(validateDeepLink("flora://messages/")).toBeNull();
    expect(validateDeepLink("flora://notifications/")).toBeNull();
    expect(validateDeepLink("flora://profile")).toBeNull();
    expect(validateDeepLink(`flora://notifications/${CONVERSATION_UUID}`)).toBeNull();
  });

  it("rejects an invalid thread UUID and empty input", () => {
    expect(validateDeepLink("flora://messages/not-a-uuid")).toBeNull();
    expect(validateDeepLink("flora://messages/01900000-0000-7000")).toBeNull();
    expect(validateDeepLink("")).toBeNull();
    expect(validateDeepLink("not a url")).toBeNull();
  });
});
