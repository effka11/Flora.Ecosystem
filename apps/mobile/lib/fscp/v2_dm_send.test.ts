import { describe, expect, it } from "vitest";

import type { MsgSentMessageDto } from "@flora/client-core/contracts";

import { createV2DmSend, type V2DmSendDeps, type V2DmSendUiParams } from "./v2_dm_send";
import type { V2TextSendFlowResult } from "./v2_send_flow";
import type { V2TextSendParams } from "./v2_send_text";

const OWNER = "owner-1";
const CONVERSATION = "conversation-1";
const RECIPIENT = "recipient-1";
const SENDER_DEVICE = "device-local";
const TEXT = "hello";
const MESSAGE = "message-1";
const MESSAGE_KEY = "message-key-1";
const CREATED_AT = "2026-12-09T10:00:00.000Z";
const ENCRYPTED_FOR_ME = "fscp2:encrypted-for-me";

const REPLY_TO = {
  messageUuid: "message-parent",
  authorDisplayName: "Alice",
  preview: "earlier message",
};

const BASE_PARAMS: V2DmSendUiParams = {
  ownerUserUuid: OWNER,
  conversationUuid: CONVERSATION,
  recipientUserUuid: RECIPIENT,
  text: TEXT,
  messageUuid: MESSAGE,
  messageKeyId: MESSAGE_KEY,
  clientCreatedAt: CREATED_AT,
};

const SENT_DTO: MsgSentMessageDto = {
  messageUuid: MESSAGE,
  createdAt: CREATED_AT,
  encryptedForMe: ENCRYPTED_FOR_ME,
};

const SENT_RESULT: V2TextSendFlowResult<MsgSentMessageDto> = {
  kind: "sent",
  sent: SENT_DTO,
  messageUuid: MESSAGE,
};

class FakeDmDeps implements V2DmSendDeps {
  enabledValue = true;
  resolverResult: string | null = SENDER_DEVICE;
  resolverFailure: Error | null = null;
  sendFailure: Error | null = null;
  readonly resolverCalls: string[] = [];
  readonly sends: V2TextSendParams[] = [];
  private readonly results: V2TextSendFlowResult<MsgSentMessageDto>[];

  constructor(results: readonly V2TextSendFlowResult<MsgSentMessageDto>[] = []) {
    this.results = [...results];
  }

  enabled(): boolean {
    return this.enabledValue;
  }

  async resolveSenderDeviceUuid(ownerUserUuid: string): Promise<string | null> {
    this.resolverCalls.push(ownerUserUuid);
    if (this.resolverFailure !== null) {
      throw this.resolverFailure;
    }
    return this.resolverResult;
  }

  async sendMessage(params: V2TextSendParams): Promise<V2TextSendFlowResult<MsgSentMessageDto>> {
    this.sends.push(params);
    if (this.sendFailure !== null) {
      throw this.sendFailure;
    }
    const next = this.results.shift();
    if (next === undefined) {
      throw new Error("unexpected sendMessage call");
    }
    return next;
  }
}

describe("createV2DmSend", () => {
  it("returns unsupported without resolving or sending when v2 is off", async () => {
    const deps = new FakeDmDeps([SENT_RESULT]);
    deps.enabledValue = false;

    const outcome = await createV2DmSend(deps).send(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "unsupported" });
    expect(deps.resolverCalls).toEqual([]);
    expect(deps.sends).toEqual([]);
  });

  it("rejects blank text before validating ids or resolving the sender", async () => {
    const deps = new FakeDmDeps([SENT_RESULT]);

    const outcome = await createV2DmSend(deps).send({
      ...BASE_PARAMS,
      conversationUuid: "  ",
      text: "  \n\t ",
    });

    expect(outcome).toEqual({
      kind: "rejected",
      code: "params",
      status: 0,
      message: "Пустой текст сообщения.",
    });
    expect(deps.resolverCalls).toEqual([]);
    expect(deps.sends).toEqual([]);
  });

  it("rejects every blank required id before resolving the sender", async () => {
    const cases: readonly (readonly [string, V2DmSendUiParams])[] = [
      ["ownerUserUuid", { ...BASE_PARAMS, ownerUserUuid: "  " }],
      ["conversationUuid", { ...BASE_PARAMS, conversationUuid: "  " }],
      ["recipientUserUuid", { ...BASE_PARAMS, recipientUserUuid: "  " }],
      ["messageUuid", { ...BASE_PARAMS, messageUuid: "  " }],
      ["messageKeyId", { ...BASE_PARAMS, messageKeyId: "  " }],
      ["clientCreatedAt", { ...BASE_PARAMS, clientCreatedAt: "  " }],
    ];

    for (const [field, params] of cases) {
      const deps = new FakeDmDeps([SENT_RESULT]);
      const outcome = await createV2DmSend(deps).send(params);
      expect(outcome, field).toEqual({
        kind: "rejected",
        code: "params",
        status: 0,
        message: "Не хватает параметров сообщения.",
      });
      expect(deps.resolverCalls, field).toEqual([]);
      expect(deps.sends, field).toEqual([]);
    }
  });

  it("returns unsupported when the sender-device resolver finds nothing", async () => {
    const deps = new FakeDmDeps([SENT_RESULT]);
    deps.resolverResult = null;

    const outcome = await createV2DmSend(deps).send(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "unsupported" });
    expect(deps.resolverCalls).toEqual([OWNER]);
    expect(deps.sends).toEqual([]);
  });

  it("returns unsupported when the resolved sender device is blank", async () => {
    const deps = new FakeDmDeps([SENT_RESULT]);
    deps.resolverResult = "  \n ";

    const outcome = await createV2DmSend(deps).send(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "unsupported" });
    expect(deps.sends).toEqual([]);
  });

  it("trims the text and sender device and maps sent to the UI outcome", async () => {
    const deps = new FakeDmDeps([
      { kind: "sent", sent: SENT_DTO, messageUuid: "flow-message-1" },
    ]);
    deps.resolverResult = "  device-local \n";

    const outcome = await createV2DmSend(deps).send({
      ...BASE_PARAMS,
      text: "  hello  ",
      replyTo: REPLY_TO,
    });

    expect(outcome).toEqual({
      kind: "sent",
      messageUuid: "flow-message-1",
      encryptedForMe: ENCRYPTED_FOR_ME,
    });
    expect(deps.resolverCalls).toEqual([OWNER]);
    expect(deps.sends).toStrictEqual([
      {
        ownerUserUuid: OWNER,
        conversationUuid: CONVERSATION,
        recipientUserUuid: RECIPIENT,
        senderDeviceUuid: SENDER_DEVICE,
        text: TEXT,
        messageUuid: MESSAGE,
        messageKeyId: MESSAGE_KEY,
        clientCreatedAt: CREATED_AT,
        replyTo: REPLY_TO,
      },
    ]);
  });

  it("omits replyTo when the intent has none", async () => {
    const deps = new FakeDmDeps([SENT_RESULT]);

    const outcome = await createV2DmSend(deps).send(BASE_PARAMS);

    expect(outcome.kind).toBe("sent");
    expect(deps.sends).toStrictEqual([
      {
        ownerUserUuid: OWNER,
        conversationUuid: CONVERSATION,
        recipientUserUuid: RECIPIENT,
        senderDeviceUuid: SENDER_DEVICE,
        text: TEXT,
        messageUuid: MESSAGE,
        messageKeyId: MESSAGE_KEY,
        clientCreatedAt: CREATED_AT,
      },
    ]);
  });

  it("maps pending to the UI outcome", async () => {
    const deps = new FakeDmDeps([
      {
        kind: "pending",
        messageUuid: "pending-message",
        wire: "fscp2:wire",
        createdAt: CREATED_AT,
      },
    ]);

    const outcome = await createV2DmSend(deps).send(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "pending", messageUuid: "pending-message" });
  });

  it("passes a rejection through unchanged", async () => {
    const rejection = {
      kind: "rejected" as const,
      code: "messaging.e2e.wire.unsupported_suite",
      status: 422,
      message: "server refused",
    };
    const deps = new FakeDmDeps([rejection]);

    const outcome = await createV2DmSend(deps).send(BASE_PARAMS);

    expect(outcome).toEqual(rejection);
  });

  it("resolves the sender device once for a single send", async () => {
    const deps = new FakeDmDeps([SENT_RESULT]);
    const adapter = createV2DmSend(deps);

    await adapter.send(BASE_PARAMS);

    expect(deps.resolverCalls).toEqual([OWNER]);
    expect(deps.sends).toHaveLength(1);
  });

  it("propagates a resolver failure unchanged", async () => {
    const failure = new Error("resolver failed");
    const deps = new FakeDmDeps([SENT_RESULT]);
    deps.resolverFailure = failure;

    await expect(createV2DmSend(deps).send(BASE_PARAMS)).rejects.toBe(failure);
    expect(deps.sends).toEqual([]);
  });

  it("propagates a send failure unchanged", async () => {
    const failure = new Error("send failed");
    const deps = new FakeDmDeps([SENT_RESULT]);
    deps.sendFailure = failure;

    await expect(createV2DmSend(deps).send(BASE_PARAMS)).rejects.toBe(failure);
    expect(deps.resolverCalls).toEqual([OWNER]);
  });
});
