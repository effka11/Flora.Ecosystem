import { beforeEach, describe, expect, it } from "vitest";

import { ApiRequestError } from "@flora/client-core/api";
import type {
  FscpV2SendAttemptOutcome,
  FscpV2SendRetryDto,
  FscpV2SendRetryRequest,
} from "../../modules/flora_client_ffi/src/bridge";
import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";
import {
  createV2TextSendFlow,
  type V2TextSendFlowResult,
  type V2TextSendFlowSender,
} from "./v2_send_flow";
import { clearV2OwnPlaintexts, readV2OwnPlaintext } from "./v2_own_plaintext";
import type { V2TextSendOutcome, V2TextSendParams } from "./v2_send_text";

const OWNER = "owner-1";
const CONVERSATION = "conversation-1";
const RECIPIENT = "peer-1";
const SENDER_DEVICE = "device-local";
const TEXT = "hello";
const MESSAGE = "m1";
const MESSAGE_KEY = "message-key-1";
const CREATED_AT = "2026-12-07T10:00:00.000Z";
const REBUILT_AT = "2026-12-07T10:05:00.000Z";
const WIRE = "w1";

const RECIPIENTS_INCOMPLETE = "messaging.e2e.wire.recipients_incomplete";
const PREKEY_LEASE_EXPIRED = "messaging.e2e.wire.prekey_lease_expired";
const MESSAGE_UUID_CONFLICT = "messaging.e2e.wire.message_uuid_conflict";
const UNSUPPORTED_SUITE = "messaging.e2e.wire.unsupported_suite";

const BASE_PARAMS: V2TextSendParams = {
  ownerUserUuid: OWNER,
  conversationUuid: CONVERSATION,
  recipientUserUuid: RECIPIENT,
  senderDeviceUuid: SENDER_DEVICE,
  text: TEXT,
  messageUuid: MESSAGE,
  messageKeyId: MESSAGE_KEY,
  clientCreatedAt: CREATED_AT,
};

type Uploaded = Readonly<{ id: number }>;

type Harness<T> = Readonly<{
  sender: FakeSender;
  host: FakeSendRetryHost;
  upload: FakeUpload<T>;
  sleeps: number[];
  issuedUuids: string[];
  flow: { sendWithRetry(params: V2TextSendParams): Promise<V2TextSendFlowResult<T>> };
}>;

class FakeSendRetryHost implements Pick<FscpV2Host, "sendRetry"> {
  readonly requests: FscpV2SendRetryRequest[] = [];
  failure: Error | null = null;
  private readonly decisions: FscpV2SendRetryDto[];

  constructor(decisions: readonly FscpV2SendRetryDto[]) {
    this.decisions = [...decisions];
  }

  sendRetry(request: FscpV2SendRetryRequest): Promise<FscpV2SendRetryDto> {
    this.requests.push(request);
    if (this.failure !== null) {
      return Promise.reject(this.failure);
    }
    const decision = this.decisions.shift();
    if (decision === undefined) {
      return Promise.reject(new Error("unexpected sendRetry call"));
    }
    return Promise.resolve(decision);
  }

  outcomes(): FscpV2SendAttemptOutcome[] {
    return this.requests.map((request) => request.outcome);
  }
}

class FakeSender implements V2TextSendFlowSender {
  readonly calls: V2TextSendParams[] = [];
  private readonly outcomes: (V2TextSendOutcome | Error)[];

  constructor(outcomes: readonly (V2TextSendOutcome | Error)[]) {
    this.outcomes = [...outcomes];
  }

  send(params: V2TextSendParams): Promise<V2TextSendOutcome> {
    this.calls.push(params);
    const next = this.outcomes.shift();
    if (next === undefined) {
      return Promise.reject(new Error("unexpected sender call"));
    }
    return next instanceof Error ? Promise.reject(next) : Promise.resolve(next);
  }
}

class FakeUpload<T> {
  readonly wires: string[] = [];
  private readonly steps: (T | Error)[];

  constructor(steps: readonly (T | Error)[]) {
    this.steps = [...steps];
  }

  upload(wire: string): Promise<T> {
    this.wires.push(wire);
    const next = this.steps.shift();
    if (next === undefined) {
      return Promise.reject(new Error("unexpected upload call"));
    }
    return next instanceof Error ? Promise.reject(next) : Promise.resolve(next);
  }
}

function decision(overrides: Partial<FscpV2SendRetryDto> = {}): FscpV2SendRetryDto {
  return {
    action: "clearStored",
    code: null,
    messageUuid: MESSAGE,
    newMessageUuid: null,
    requestId: 1,
    wire: null,
    ...overrides,
  };
}

function harness<T>(options: {
  outcomes: readonly (V2TextSendOutcome | Error)[];
  decisions: readonly FscpV2SendRetryDto[];
  uploads: readonly (T | Error)[];
}): Harness<T> {
  const sender = new FakeSender(options.outcomes);
  const host = new FakeSendRetryHost(options.decisions);
  const upload = new FakeUpload<T>(options.uploads);
  const sleeps: number[] = [];
  const issuedUuids: string[] = [];
  let sequence = 0;
  const flow = createV2TextSendFlow<T>(sender, host, {
    uploadWire: (wire) => upload.upload(wire),
    sleep: (ms) => {
      sleeps.push(ms);
      return Promise.resolve();
    },
    nowIso: () => REBUILT_AT,
    newUuid: () => {
      sequence += 1;
      const uuid = `uuid-${sequence}`;
      issuedUuids.push(uuid);
      return uuid;
    },
  });
  return { sender, host, upload, sleeps, issuedUuids, flow };
}

/**
 * Run one flow and lock the id invariant shared by every case: each report carries an id that the
 * injected generator issued, and no two reports carry the same `regeneratedMessageUuid`.
 */
async function run<T>(
  h: Harness<T>,
  params: V2TextSendParams = BASE_PARAMS,
): Promise<V2TextSendFlowResult<T>> {
  const result = await h.flow.sendWithRetry(params);
  const seen = new Set<string>();
  for (const request of h.host.requests) {
    expect(h.issuedUuids).toContain(request.regeneratedMessageUuid);
    expect(seen.has(request.regeneratedMessageUuid)).toBe(false);
    seen.add(request.regeneratedMessageUuid);
  }
  return result;
}

describe("createV2TextSendFlow", () => {
  it("uploads the composed wire, reports acked and returns sent", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "sent", messageUuid: MESSAGE, wire: WIRE }],
      decisions: [decision({ action: "clearStored" })],
      uploads: [{ id: 1 }],
    });

    const result = await run(h);

    expect(result).toEqual({ kind: "sent", sent: { id: 1 }, messageUuid: MESSAGE });
    expect(h.sender.calls).toHaveLength(1);
    expect(h.sender.calls[0]).toBe(BASE_PARAMS);
    expect(h.upload.wires).toEqual([WIRE]);
    expect(h.host.requests).toHaveLength(1);
    expect(h.host.requests[0]).toMatchObject({
      ownerUserUuid: OWNER,
      messageUuid: MESSAGE,
      outcome: "acked",
    });
    expect(h.sleeps).toEqual([]);
  });

  it("resends the exact persisted wire after a network failure", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "sent", messageUuid: MESSAGE, wire: WIRE }],
      decisions: [
        decision({ action: "retryPersistedWire", messageUuid: MESSAGE, wire: WIRE }),
        decision({ action: "clearStored" }),
      ],
      uploads: [new TypeError("fetch failed"), { id: 7 }],
    });

    const result = await run(h);

    expect(result).toEqual({ kind: "sent", sent: { id: 7 }, messageUuid: MESSAGE });
    expect(h.upload.wires).toEqual([WIRE, WIRE]);
    expect(h.upload.wires[1]).toBe(WIRE);
    expect(h.sleeps).toEqual([300]);
    expect(h.host.outcomes()).toEqual(["transportFailure", "acked"]);
  });

  it("keeps the stored wire pending once the transport budget is exhausted", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "sent", messageUuid: MESSAGE, wire: WIRE }],
      decisions: [
        decision({ action: "retryPersistedWire", messageUuid: MESSAGE, wire: WIRE }),
        decision({ action: "retryPersistedWire", messageUuid: MESSAGE, wire: WIRE }),
        decision({ action: "retryPersistedWire", messageUuid: MESSAGE, wire: WIRE }),
      ],
      uploads: [
        new TypeError("fetch failed"),
        new TypeError("fetch failed"),
        new TypeError("fetch failed"),
      ],
    });

    const result = await run(h);

    expect(result).toEqual({
      kind: "pending",
      messageUuid: MESSAGE,
      wire: WIRE,
      createdAt: CREATED_AT,
    });
    expect(h.upload.wires).toEqual([WIRE, WIRE, WIRE]);
    expect(h.sleeps).toEqual([300, 600]);
    expect(h.host.outcomes()).toEqual([
      "transportFailure",
      "transportFailure",
      "transportFailure",
    ]);
  });

  it("keeps the last wire pending when the kernel refuses to retry", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "sent", messageUuid: MESSAGE, wire: WIRE }],
      decisions: [
        decision({ action: "fail", code: "wire_expired", messageUuid: "kernel-record" }),
      ],
      uploads: [new TypeError("fetch failed")],
    });

    const result = await run(h);

    expect(result).toEqual({
      kind: "pending",
      messageUuid: "kernel-record",
      wire: WIRE,
      createdAt: CREATED_AT,
    });
    expect(h.sleeps).toEqual([]);
    expect(h.host.outcomes()).toEqual(["transportFailure"]);
  });

  it("keeps the last wire pending when the kernel has no stored bytes to resend", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "sent", messageUuid: MESSAGE, wire: WIRE }],
      decisions: [decision({ action: "retryPersistedWire", wire: null })],
      uploads: [new TypeError("fetch failed")],
    });

    const result = await run(h);

    expect(result).toEqual({
      kind: "pending",
      messageUuid: MESSAGE,
      wire: WIRE,
      createdAt: CREATED_AT,
    });
    expect(h.sleeps).toEqual([]);
    expect(h.host.outcomes()).toEqual(["transportFailure"]);
  });

  it("rebuilds under a fresh messageUuid when the recipient set is stale", async () => {
    const h = harness<Uploaded>({
      outcomes: [
        { kind: "sent", messageUuid: MESSAGE, wire: WIRE },
        { kind: "sent", messageUuid: "m2", wire: "w2" },
      ],
      decisions: [
        decision({ action: "rebuild", messageUuid: MESSAGE, newMessageUuid: "m2" }),
        decision({ action: "clearStored", messageUuid: "m2" }),
      ],
      uploads: [new ApiRequestError(409, "stale", RECIPIENTS_INCOMPLETE), { id: 2 }],
    });

    const result = await run(h);

    expect(result).toEqual({ kind: "sent", sent: { id: 2 }, messageUuid: "m2" });
    expect(h.sender.calls).toHaveLength(2);
    expect(h.sender.calls[1]).toMatchObject({
      messageUuid: "m2",
      clientCreatedAt: REBUILT_AT,
    });
    expect(h.sender.calls[1]?.messageKeyId).not.toBe(MESSAGE_KEY);
    expect(h.issuedUuids).toContain(h.sender.calls[1]?.messageKeyId);
    expect(h.host.outcomes()).toEqual(["recipientsIncomplete", "acked"]);
    expect(h.host.requests[1]).toMatchObject({ messageUuid: "m2", outcome: "acked" });
    expect(h.upload.wires).toEqual([WIRE, "w2"]);
  });

  it("rebuilds the same way when the pre-key lease expired", async () => {
    const h = harness<Uploaded>({
      outcomes: [
        { kind: "sent", messageUuid: MESSAGE, wire: WIRE },
        { kind: "sent", messageUuid: "m2", wire: "w2" },
      ],
      decisions: [
        decision({ action: "rebuild", messageUuid: MESSAGE, newMessageUuid: "m2" }),
        decision({ action: "clearStored", messageUuid: "m2" }),
      ],
      uploads: [new ApiRequestError(400, "lease expired", PREKEY_LEASE_EXPIRED), { id: 3 }],
    });

    const result = await run(h);

    expect(result).toEqual({ kind: "sent", sent: { id: 3 }, messageUuid: "m2" });
    expect(h.host.outcomes()).toEqual(["recipientsIncomplete", "acked"]);
    expect(h.upload.wires).toEqual([WIRE, "w2"]);
  });

  it("reports a message_uuid conflict and rejects with the server verdict", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "sent", messageUuid: MESSAGE, wire: WIRE }],
      decisions: [decision({ action: "fail", code: "message_uuid_conflict" })],
      uploads: [new ApiRequestError(409, "uuid conflict", MESSAGE_UUID_CONFLICT)],
    });

    const result = await run(h);

    expect(result).toEqual({
      kind: "rejected",
      code: MESSAGE_UUID_CONFLICT,
      status: 409,
      message: "uuid conflict",
    });
    expect(h.host.outcomes()).toEqual(["messageUuidConflict"]);
    expect(h.upload.wires).toEqual([WIRE]);
  });

  it("clears the record like an ack when the suite is unsupported", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "sent", messageUuid: MESSAGE, wire: WIRE }],
      decisions: [decision({ action: "clearStored" })],
      uploads: [new ApiRequestError(422, "unsupported suite", UNSUPPORTED_SUITE)],
    });

    const result = await run(h);

    expect(result).toEqual({
      kind: "rejected",
      code: UNSUPPORTED_SUITE,
      status: 422,
      message: "unsupported suite",
    });
    expect(h.host.outcomes()).toEqual(["acked"]);
  });

  it("reports any other API rejection and keeps the server code", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "sent", messageUuid: MESSAGE, wire: WIRE }],
      decisions: [decision({ action: "fail", code: "server_error" })],
      uploads: [new ApiRequestError(500, "server down", "server_error")],
    });

    const result = await run(h);

    expect(result).toEqual({
      kind: "rejected",
      code: "server_error",
      status: 500,
      message: "server down",
    });
    expect(h.host.outcomes()).toEqual(["rejected"]);
  });

  it("rejects with the rebuild budget exhausted instead of composing a third time", async () => {
    const h = harness<Uploaded>({
      outcomes: [
        { kind: "sent", messageUuid: MESSAGE, wire: WIRE },
        { kind: "sent", messageUuid: "m2", wire: "w2" },
        { kind: "sent", messageUuid: "m3", wire: "w3" },
      ],
      decisions: [
        decision({ action: "rebuild", messageUuid: MESSAGE, newMessageUuid: "m2" }),
        decision({ action: "rebuild", messageUuid: "m2", newMessageUuid: "m3" }),
        decision({ action: "rebuild", messageUuid: "m3", newMessageUuid: "m4" }),
      ],
      uploads: [
        new ApiRequestError(409, "stale", RECIPIENTS_INCOMPLETE),
        new ApiRequestError(409, "stale", RECIPIENTS_INCOMPLETE),
        new ApiRequestError(409, "stale", RECIPIENTS_INCOMPLETE),
      ],
    });

    const result = await run(h);

    expect(result).toEqual({
      kind: "rejected",
      code: RECIPIENTS_INCOMPLETE,
      status: 409,
      message: "stale",
    });
    expect(h.sender.calls).toHaveLength(3);
    expect(h.upload.wires).toEqual([WIRE, "w2", "w3"]);
    expect(h.host.outcomes()).toEqual([
      "recipientsIncomplete",
      "recipientsIncomplete",
      "recipientsIncomplete",
    ]);
  });

  it("rejects a bundle refusal without touching the transport or the kernel", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "bundle", reason: "own-bundle" }],
      decisions: [],
      uploads: [],
    });

    const result = await run(h);

    expect(result).toEqual({
      kind: "rejected",
      code: "fscp.v2.bundle",
      status: 0,
      message: "own-bundle",
    });
    expect(h.host.requests).toEqual([]);
    expect(h.upload.wires).toEqual([]);
  });

  it("rejects a composition refusal without a kernel report", async () => {
    const h = harness<Uploaded>({
      outcomes: [
        { kind: "rejected", stage: "recipient-lease", status: 400, code: "lease.denied" },
      ],
      decisions: [],
      uploads: [],
    });

    const result = await run(h);

    expect(result).toEqual({
      kind: "rejected",
      code: "lease.denied",
      status: 400,
      message: "recipient-lease",
    });
    expect(h.host.requests).toEqual([]);
    expect(h.upload.wires).toEqual([]);
  });

  it("derives a composition rejection code from the stage when the server sent none", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "rejected", stage: "recipient-devices", status: 404, code: null }],
      decisions: [],
      uploads: [],
    });

    const result = await run(h);

    expect(result).toEqual({
      kind: "rejected",
      code: "fscp.v2.recipient-devices",
      status: 404,
      message: "recipient-devices",
    });
    expect(h.host.requests).toEqual([]);
  });

  it("rebuilds a stale composition refusal without a kernel report", async () => {
    const h = harness<Uploaded>({
      outcomes: [
        {
          kind: "rejected",
          stage: "recipient-devices",
          status: 409,
          code: RECIPIENTS_INCOMPLETE,
        },
        { kind: "sent", messageUuid: "uuid-1", wire: "w2" },
      ],
      decisions: [decision({ action: "clearStored", messageUuid: "uuid-1" })],
      uploads: [{ id: 4 }],
    });

    const result = await run(h);

    expect(result).toEqual({ kind: "sent", sent: { id: 4 }, messageUuid: "uuid-1" });
    expect(h.sender.calls).toHaveLength(2);
    // The stale composition produced no wire, so both fresh ids come from the injected generator.
    expect(h.sender.calls[1]).toMatchObject({
      messageUuid: "uuid-1",
      messageKeyId: "uuid-2",
      clientCreatedAt: REBUILT_AT,
    });
    expect(h.host.outcomes()).toEqual(["acked"]);
    expect(h.host.requests[0]).toMatchObject({ messageUuid: "uuid-1", outcome: "acked" });
    expect(h.upload.wires).toEqual(["w2"]);
  });

  it("rejects an unclassified composition failure as unknown", async () => {
    const h = harness<Uploaded>({
      outcomes: [new Error("compose exploded")],
      decisions: [],
      uploads: [],
    });

    const result = await run(h);

    expect(result).toEqual({
      kind: "rejected",
      code: "unknown",
      status: 0,
      message: "compose exploded",
    });
    expect(h.host.requests).toEqual([]);
  });

  it("propagates a sendRetry failure instead of inventing a verdict", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "sent", messageUuid: MESSAGE, wire: WIRE }],
      decisions: [],
      uploads: [{ id: 1 }],
    });
    const failure = new Error("kernel offline");
    h.host.failure = failure;

    await expect(h.flow.sendWithRetry(BASE_PARAMS)).rejects.toBe(failure);
    expect(h.host.outcomes()).toEqual(["acked"]);
  });

  it("rejects an unclassified upload failure as unknown without a report", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "sent", messageUuid: MESSAGE, wire: WIRE }],
      decisions: [],
      uploads: [new Error("upload blew up")],
    });

    const result = await run(h);

    expect(result).toEqual({
      kind: "rejected",
      code: "unknown",
      status: 0,
      message: "upload blew up",
    });
    expect(h.host.requests).toEqual([]);
    expect(h.upload.wires).toEqual([WIRE]);
  });
});

describe("createV2TextSendFlow own plaintext cache", () => {
  beforeEach(() => {
    clearV2OwnPlaintexts();
  });

  it("records the text and the exact wire after a sent outcome", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "sent", messageUuid: MESSAGE, wire: WIRE }],
      decisions: [decision({ action: "clearStored" })],
      uploads: [{ id: 1 }],
    });

    const result = await run(h);

    expect(result.kind).toBe("sent");
    const expected = {
      messageUuid: MESSAGE,
      wirePrefix: WIRE,
      text: TEXT,
      createdAt: CREATED_AT,
    };
    expect(readV2OwnPlaintext(OWNER, { messageUuid: MESSAGE })).toEqual(expected);
    expect(readV2OwnPlaintext(OWNER, { wire: WIRE })).toEqual(expected);
  });

  it("records the last uploaded wire when a transport retry succeeds", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "sent", messageUuid: MESSAGE, wire: WIRE }],
      decisions: [
        decision({ action: "retryPersistedWire", messageUuid: MESSAGE, wire: "w-retry" }),
        decision({ action: "clearStored" }),
      ],
      uploads: [new TypeError("fetch failed"), { id: 2 }],
    });

    const result = await run(h);

    expect(result.kind).toBe("sent");
    expect(readV2OwnPlaintext(OWNER, { messageUuid: MESSAGE })?.wirePrefix).toBe("w-retry");
  });

  it("records the rebuilt wire after a sent rebuild", async () => {
    const h = harness<Uploaded>({
      outcomes: [
        { kind: "sent", messageUuid: MESSAGE, wire: WIRE },
        { kind: "sent", messageUuid: "m2", wire: "w2" },
      ],
      decisions: [
        decision({ action: "rebuild", messageUuid: MESSAGE, newMessageUuid: "m2" }),
        decision({ action: "clearStored", messageUuid: "m2" }),
      ],
      uploads: [new ApiRequestError(409, "stale", RECIPIENTS_INCOMPLETE), { id: 3 }],
    });

    const result = await run(h);

    expect(result.kind).toBe("sent");
    expect(readV2OwnPlaintext(OWNER, { messageUuid: "m2" })).toEqual({
      messageUuid: "m2",
      wirePrefix: "w2",
      text: TEXT,
      createdAt: REBUILT_AT,
    });
    expect(readV2OwnPlaintext(OWNER, { wire: "w2" })?.text).toBe(TEXT);
    expect(readV2OwnPlaintext(OWNER, { messageUuid: MESSAGE })).toBeNull();
    expect(readV2OwnPlaintext(OWNER, { wire: WIRE })).toBeNull();
  });

  it("leaves no record after a pending outcome", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "sent", messageUuid: MESSAGE, wire: WIRE }],
      decisions: [decision({ action: "fail", code: "wire_expired" })],
      uploads: [new TypeError("fetch failed")],
    });

    const result = await run(h);

    expect(result.kind).toBe("pending");
    expect(readV2OwnPlaintext(OWNER, { messageUuid: MESSAGE })).toBeNull();
    expect(readV2OwnPlaintext(OWNER, { wire: WIRE })).toBeNull();
  });

  it("leaves no record after a rejected outcome", async () => {
    const h = harness<Uploaded>({
      outcomes: [{ kind: "sent", messageUuid: MESSAGE, wire: WIRE }],
      decisions: [decision({ action: "fail", code: "message_uuid_conflict" })],
      uploads: [new ApiRequestError(409, "uuid conflict", MESSAGE_UUID_CONFLICT)],
    });

    const result = await run(h);

    expect(result.kind).toBe("rejected");
    expect(readV2OwnPlaintext(OWNER, { messageUuid: MESSAGE })).toBeNull();
    expect(readV2OwnPlaintext(OWNER, { wire: WIRE })).toBeNull();
  });
});
