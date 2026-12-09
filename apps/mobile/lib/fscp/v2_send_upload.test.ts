import { describe, expect, it } from "vitest";

import { ApiRequestError } from "@flora/client-core/api";

import { createV2MessageUploader, type V2MessageUploadPost } from "./v2_send_upload";

const CONVERSATION_UUID = "  conversation id/1  ";
const CONVERSATION_ENCODED = "conversation%20id%2F1";
const SEND_PATH = `/api/messaging/conversations/${CONVERSATION_ENCODED}/messages`;

const WIRE = "  fscp2:sealed-wire  ";
const WIRE_TRIMMED = "fscp2:sealed-wire";
const ENCRYPTED_FOR_ME = "fscp2:sealed-wire-for-me";

const RESPONSE_CREATED_AT = "2026-12-09T10:00:00.000Z";

const BODY_KEYS = [
  "encryptedForReceiver",
  "encryptedForSender",
  "imageAssetUuids",
  "videoAssetUuids",
  "voiceAssetUuids",
] as const;

const EXPECTED_BODY = {
  encryptedForReceiver: WIRE_TRIMMED,
  encryptedForSender: WIRE_TRIMMED,
  voiceAssetUuids: [],
  imageAssetUuids: [],
  videoAssetUuids: [],
} satisfies Record<string, unknown>;

const SENT_MESSAGE = {
  messageUuid: "message-1",
  createdAt: RESPONSE_CREATED_AT,
  encryptedForMe: ENCRYPTED_FOR_ME,
};

type RecordedCall = Readonly<{ path: string; body: Record<string, unknown> }>;

function recordingPost(
  respond: (call: RecordedCall) => unknown | Promise<unknown> = () => SENT_MESSAGE,
): Readonly<{ postJson: V2MessageUploadPost; calls: RecordedCall[] }> {
  const calls: RecordedCall[] = [];
  const postJson: V2MessageUploadPost = (path, body) => {
    calls.push({ path, body });
    return Promise.resolve(respond({ path, body }));
  };
  return { postJson, calls };
}

describe("createV2MessageUploader", () => {
  it("POSTs the exact trimmed and encoded conversation path", async () => {
    const { postJson, calls } = recordingPost();

    await createV2MessageUploader(CONVERSATION_UUID, postJson)(WIRE);

    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe(SEND_PATH);
    expect(SEND_PATH).toBe("/api/messaging/conversations/conversation%20id%2F1/messages");
  });

  it("sends the trimmed wire in both halves with exactly the five body keys", async () => {
    const { postJson, calls } = recordingPost();

    await createV2MessageUploader(CONVERSATION_UUID, postJson)(WIRE);

    const body = calls[0]?.body ?? {};
    expect(body).toEqual(EXPECTED_BODY);
    expect(Object.keys(body)).toHaveLength(5);
    expect([...Object.keys(body)].sort()).toEqual([...BODY_KEYS]);
    expect(body).not.toHaveProperty("encryptedPushPreviews");
  });

  it("parses a camelCase success body", async () => {
    const { postJson } = recordingPost();

    await expect(createV2MessageUploader("conversation-1", postJson)(WIRE)).resolves.toEqual(
      SENT_MESSAGE,
    );
  });

  it("parses a PascalCase success body", async () => {
    const { postJson } = recordingPost(() => ({
      MessageUuid: "message-2",
      CreatedAt: RESPONSE_CREATED_AT,
      EncryptedForMe: ENCRYPTED_FOR_ME,
    }));

    await expect(createV2MessageUploader("conversation-1", postJson)(WIRE)).resolves.toEqual({
      messageUuid: "message-2",
      createdAt: RESPONSE_CREATED_AT,
      encryptedForMe: ENCRYPTED_FOR_ME,
    });
  });

  it("keeps encryptedForMe and falls back to a non-empty createdAt", async () => {
    const { postJson } = recordingPost(() => ({
      messageUuid: "message-3",
      encryptedForMe: ENCRYPTED_FOR_ME,
    }));

    const sent = await createV2MessageUploader("conversation-1", postJson)(WIRE);

    expect(sent.messageUuid).toBe("message-3");
    expect(sent.encryptedForMe).toBe(ENCRYPTED_FOR_ME);
    expect(sent.createdAt.trim().length).toBeGreaterThan(0);
  });

  it.each([
    { label: "an empty object", body: {} },
    { label: "a whitespace-only messageUuid", body: { messageUuid: "   " } },
  ])("rejects a malformed success body: $label", async ({ body }) => {
    const { postJson } = recordingPost(() => body);

    await expect(
      createV2MessageUploader("conversation-1", postJson)(WIRE),
    ).rejects.toBeInstanceOf(Error);
  });

  it("propagates an ApiRequestError instance unchanged", async () => {
    const failure = new ApiRequestError(
      409,
      "recipients incomplete",
      "messaging.e2e.wire.recipients_incomplete",
    );
    const postJson: V2MessageUploadPost = () => Promise.reject(failure);

    await expect(createV2MessageUploader("conversation-1", postJson)(WIRE)).rejects.toBe(failure);
  });

  it("propagates a transport TypeError unchanged", async () => {
    const failure = new TypeError("Network request failed");
    const postJson: V2MessageUploadPost = () => Promise.reject(failure);

    await expect(createV2MessageUploader("conversation-1", postJson)(WIRE)).rejects.toBe(failure);
  });

  it("rejects a blank wire before calling postJson", async () => {
    const { postJson, calls } = recordingPost();
    const upload = createV2MessageUploader("conversation-1", postJson);

    await expect(upload("  \n\t ")).rejects.toThrow("wire is required");
    expect(calls).toHaveLength(0);
  });

  it.each(["", "   ", "\n\t "])('throws a TypeError for a blank conversation: %j', (value) => {
    const { postJson, calls } = recordingPost();

    expect(() => createV2MessageUploader(value, postJson)).toThrow(TypeError);
    expect(() => createV2MessageUploader(value, postJson)).toThrow("conversationUuid is required");
    expect(calls).toHaveLength(0);
  });

  it("uploads twice through one uploader with independent calls to the same path", async () => {
    const { postJson, calls } = recordingPost();
    const upload = createV2MessageUploader(CONVERSATION_UUID, postJson);

    await upload(WIRE);
    await upload(" fscp2:second-wire ");

    expect(calls).toHaveLength(2);
    expect(calls.map((call) => call.path)).toEqual([SEND_PATH, SEND_PATH]);
    expect(calls[0]?.body.encryptedForReceiver).toBe(WIRE_TRIMMED);
    expect(calls[1]?.body.encryptedForReceiver).toBe("fscp2:second-wire");
    expect(calls[1]?.body.encryptedForSender).toBe("fscp2:second-wire");
  });
});
