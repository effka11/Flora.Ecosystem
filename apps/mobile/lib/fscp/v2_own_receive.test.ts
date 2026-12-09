import { beforeEach, describe, expect, it } from "vitest";

import type { MsgMessageDto } from "@flora/client-core/contracts";
import type { FscpMessagePlaintext } from "@flora/client-core/fscp";

import { createV2OwnReceive, type V2OwnReceiveDeps } from "./v2_own_receive";
import {
  clearV2OwnPlaintexts,
  readV2OwnPlaintext,
  recordV2OwnPlaintext,
} from "./v2_own_plaintext";

const OWNER = "11111111-1111-4111-8111-111111111111";
const PEER = "22222222-2222-4222-8222-222222222222";
const SENDER_DEVICE = "33333333-3333-4333-8333-333333333333";
const CREATED_AT = "2026-12-09T10:00:00.000Z";
const TEXT = "hello";
const ROW_UUID = "row-1";

const BASE_PLAINTEXT: FscpMessagePlaintext = {
  type: "blocks",
  version: 1,
  blocks: [{ kind: "text", body: "from base" }],
  clientCreatedAt: CREATED_AT,
};

function base64UrlOf(value: unknown): string {
  return btoa(JSON.stringify(value))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/g, "");
}

function wireOf(envelope: Record<string, unknown>): string {
  return `fscp2:${base64UrlOf(envelope)}`;
}

/** A readable `fscp2:` envelope whose sender is `senderUserUuid`; the long tail fills the index. */
function v2Wire(senderUserUuid: string): string {
  return wireOf({
    version: 2,
    messageUuid: "wire-uuid",
    senderUserUuid,
    senderDeviceUuid: SENDER_DEVICE,
    padding: "x".repeat(160),
  });
}

function message(encryptedPayload: string, messageUuid: string = ROW_UUID): MsgMessageDto {
  return {
    messageUuid,
    conversationUuid: "conversation-1",
    senderUserUuid: OWNER,
    encryptedPayload,
    createdAt: CREATED_AT,
    isFromMe: true,
    isRead: true,
  };
}

type Harness = Readonly<{
  receive: (m: MsgMessageDto) => Promise<FscpMessagePlaintext | null>;
  baseCalls: MsgMessageDto[];
}>;

function harness(
  base: (m: MsgMessageDto) => Promise<FscpMessagePlaintext | null> = () =>
    Promise.resolve(BASE_PLAINTEXT),
  ownerUserUuid: string = OWNER,
): Harness {
  const baseCalls: MsgMessageDto[] = [];
  const deps: V2OwnReceiveDeps = {
    ownerUserUuid,
    base: (m) => {
      baseCalls.push(m);
      return base(m);
    },
  };
  return { receive: createV2OwnReceive(deps), baseCalls };
}

describe("createV2OwnReceive", () => {
  beforeEach(() => {
    clearV2OwnPlaintexts();
  });

  it("answers an own row from the cache without calling the base receive", async () => {
    const wire = v2Wire(OWNER);
    recordV2OwnPlaintext(OWNER, { messageUuid: ROW_UUID, wire, text: TEXT, createdAt: CREATED_AT });
    const { receive, baseCalls } = harness();

    await expect(receive(message(`  ${wire} \r\n`))).resolves.toEqual({
      type: "blocks",
      version: 1,
      blocks: [{ kind: "text", body: TEXT }],
      clientCreatedAt: CREATED_AT,
    });
    expect(baseCalls).toHaveLength(0);
  });

  it("finds an own row by the wire when the row id differs from the wire id", async () => {
    const wire = v2Wire(OWNER);
    recordV2OwnPlaintext(OWNER, {
      messageUuid: "client-minted",
      wire,
      text: TEXT,
      createdAt: CREATED_AT,
    });
    const { receive, baseCalls } = harness();

    await expect(receive(message(wire, "server-minted"))).resolves.toMatchObject({
      blocks: [{ kind: "text", body: TEXT }],
    });
    expect(baseCalls).toHaveLength(0);
  });

  it("compares the wire sender with the owner case-insensitively", async () => {
    const wire = v2Wire(OWNER);
    recordV2OwnPlaintext(OWNER, { messageUuid: ROW_UUID, wire, text: TEXT, createdAt: CREATED_AT });
    const { receive, baseCalls } = harness(undefined, `  ${OWNER.toUpperCase()}  `);

    await expect(receive(message(wire))).resolves.toMatchObject({
      blocks: [{ kind: "text", body: TEXT }],
    });
    expect(baseCalls).toHaveLength(0);
  });

  it("delegates an own row miss to the base receive and leaves the cache untouched", async () => {
    const wire = v2Wire(OWNER);
    const { receive, baseCalls } = harness();
    const row = message(wire);

    await expect(receive(row)).resolves.toEqual(BASE_PLAINTEXT);

    expect(baseCalls).toEqual([row]);
    expect(readV2OwnPlaintext(OWNER, { messageUuid: ROW_UUID, wire })).toBeNull();
  });

  it("delegates a peer row to the base receive even when the wire prefix is cached", async () => {
    const wire = v2Wire(PEER);
    recordV2OwnPlaintext(OWNER, { messageUuid: ROW_UUID, wire, text: TEXT, createdAt: CREATED_AT });
    const { receive, baseCalls } = harness();

    await expect(receive(message(wire))).resolves.toEqual(BASE_PLAINTEXT);

    expect(baseCalls).toHaveLength(1);
  });

  it("delegates a non-v2 wire to the base receive", async () => {
    const { receive, baseCalls } = harness();

    await expect(receive(message("fscp1:AAECAwQFBgc"))).resolves.toEqual(BASE_PLAINTEXT);
    await expect(receive(message("fscpg1:AAECAwQFBgc"))).resolves.toEqual(BASE_PLAINTEXT);
    await expect(receive(message("   "))).resolves.toEqual(BASE_PLAINTEXT);

    expect(baseCalls).toHaveLength(3);
  });

  it("delegates an fscp2 wire with unreadable sender facts", async () => {
    const { receive, baseCalls } = harness();

    await expect(receive(message("fscp2:!!not-base64!!"))).resolves.toEqual(BASE_PLAINTEXT);
    await expect(
      receive(message(wireOf({ version: 2, padding: "no sender ids" }))),
    ).resolves.toEqual(BASE_PLAINTEXT);

    expect(baseCalls).toHaveLength(2);
  });

  it("propagates a base rejection without a second call", async () => {
    const failure = new Error("base exploded");
    const { receive, baseCalls } = harness(() => Promise.reject(failure));

    await expect(receive(message(v2Wire(OWNER)))).rejects.toThrow("base exploded");
    expect(baseCalls).toHaveLength(1);
  });
});
