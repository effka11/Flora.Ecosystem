import { describe, expect, it, vi } from "vitest";

import type { MsgMessageDto } from "@flora/client-core/contracts";
import type { FscpMessagePlaintext } from "@flora/client-core/fscp";

import type { FscpV2ReceiveDmRequest } from "../../modules/flora_client_ffi/src/bridge";
import type {
  FscpV2Host,
  FscpV2HostReceiveResult,
} from "../../modules/flora_client_ffi/src/v2_host";
import type { V2SenderFacts } from "./v2_sender_facts";
import { createV2ThreadReceive, type V2ThreadReceiveDeps } from "./v2_thread_receive";
import type { V2ReceiveIdentityInfo } from "./v2_wire_receive";

const OWNER = "11111111-1111-4111-8111-111111111111";
const SENDER = "22222222-2222-4222-8222-222222222222";
const SENDER_DEVICE = "33333333-3333-4333-8333-333333333333";
const CREATED_AT = "2026-12-09T10:00:00.000Z";
const NOW = 1_780_000_000;

const V1_WIRE = "fscp1:AAECAwQFBgc";
const BROKEN_V2_WIRE = "fscp2:!!not-base64!!";
const NO_SENDER_IDS_WIRE = v2Wire({ version: 2 });

const SOLID_FACTS: V2SenderFacts = {
  senderDeviceStatus: "active",
  senderEpochCurrent: true,
};

const UNKNOWN_FACTS: V2SenderFacts = {
  senderDeviceStatus: "unknown",
  senderEpochCurrent: false,
};

const PLAINTEXT_RAW = {
  type: "blocks",
  version: 2,
  blocks: [{ kind: "text", body: "hi" }],
  clientCreatedAt: CREATED_AT,
};

const PLAINTEXT = {
  type: "blocks",
  version: 1,
  blocks: [{ kind: "text", body: "hi" }],
  clientCreatedAt: CREATED_AT,
} as const;

const OPENED_RESULT: FscpV2HostReceiveResult = {
  outcome: "opened",
  plaintext: PLAINTEXT_RAW,
  rejection: null,
  senderIdentity: null,
  identityVerdict: null,
};

const OPENED_FIRST_CONTACT_RESULT: FscpV2HostReceiveResult = {
  outcome: "opened",
  plaintext: PLAINTEXT_RAW,
  rejection: null,
  senderIdentity: {
    ed25519PublicKeyBase64Url: "ed-public",
    keyEpochId: "epoch-1",
    mlDsa65PublicKeyBase64Url: "ml-dsa-public",
    userUuid: SENDER,
  },
  identityVerdict: "firstContact",
};

const STORED_RESULT: FscpV2HostReceiveResult = {
  outcome: "stored",
  plaintext: PLAINTEXT_RAW,
  rejection: null,
  senderIdentity: null,
  identityVerdict: null,
};

const DROPPED_RESULT: FscpV2HostReceiveResult = {
  outcome: "dropped",
  plaintext: null,
  rejection: null,
  senderIdentity: null,
  identityVerdict: null,
};

const REJECTED_RESULT: FscpV2HostReceiveResult = {
  outcome: "rejected",
  plaintext: null,
  rejection: "key_mismatch_suspect: secret",
  senderIdentity: null,
  identityVerdict: null,
};

type ThreadHost = Pick<FscpV2Host, "receiveDm">;

type SenderFactsSeam = NonNullable<V2ThreadReceiveDeps["senderFacts"]>;

/** One recorded resolver call: `(ownerUserUuid, senderUserUuid, senderDeviceUuid)`. */
type ResolverCall = readonly [string, string, string];

type RecordingHost = Readonly<{
  host: ThreadHost;
  requests: FscpV2ReceiveDmRequest[];
}>;

/** A host whose one verdict answers every call; the requests it saw are recorded. */
function recordingHost(result: FscpV2HostReceiveResult): RecordingHost {
  const requests: FscpV2ReceiveDmRequest[] = [];
  const host: ThreadHost = {
    receiveDm: (request) => {
      requests.push(request);
      return Promise.resolve(result);
    },
  };
  return { host, requests };
}

type RecordingSenderFacts = Readonly<{
  senderFacts: SenderFactsSeam;
  calls: ResolverCall[];
}>;

/** A resolver whose one verdict answers every call; the arguments it saw are recorded. */
function recordingSenderFacts(facts: V2SenderFacts): RecordingSenderFacts {
  const calls: ResolverCall[] = [];
  const senderFacts: SenderFactsSeam = {
    resolve: (ownerUserUuid, senderUserUuid, senderDeviceUuid) => {
      calls.push([ownerUserUuid, senderUserUuid, senderDeviceUuid]);
      return Promise.resolve(facts);
    },
  };
  return { senderFacts, calls };
}

type Adapter = Readonly<{
  receive: (m: MsgMessageDto) => Promise<FscpMessagePlaintext | null>;
  hostFactoryCalls: () => number;
}>;

/** Build the seam with a counted host factory; a missing `host` option resolves to `null`. */
function adapterOf(options: {
  host?: ThreadHost | null;
  nowUnixSeconds?: () => number;
  senderFacts?: SenderFactsSeam;
  onIdentity?: (info: V2ReceiveIdentityInfo) => void;
}): Adapter {
  const hostFactoryCalls = { count: 0 };
  const deps: V2ThreadReceiveDeps = {
    ownerUserUuid: OWNER,
    host: () => {
      hostFactoryCalls.count += 1;
      return options.host ?? null;
    },
    ...(options.nowUnixSeconds !== undefined
      ? { nowUnixSeconds: options.nowUnixSeconds }
      : {}),
    ...(options.senderFacts !== undefined ? { senderFacts: options.senderFacts } : {}),
    ...(options.onIdentity !== undefined ? { onIdentity: options.onIdentity } : {}),
  };
  return {
    receive: createV2ThreadReceive(deps),
    hostFactoryCalls: () => hostFactoryCalls.count,
  };
}

/** A stored row whose wire is the only field this adapter reads. */
function message(encryptedPayload: string): MsgMessageDto {
  return {
    messageUuid: "message-1",
    conversationUuid: "conversation-1",
    senderUserUuid: SENDER,
    encryptedPayload,
    createdAt: CREATED_AT,
    isFromMe: false,
    isRead: false,
  };
}

function v2Wire(envelope: Record<string, unknown>): string {
  const json = JSON.stringify(envelope);
  return (
    "fscp2:" +
    btoa(json).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "")
  );
}

const WIRE = v2Wire({
  version: 2,
  senderUserUuid: SENDER,
  senderDeviceUuid: SENDER_DEVICE,
});

describe("createV2ThreadReceive", () => {
  it("resolves a v1 wire to null without touching the host", async () => {
    const { host, requests } = recordingHost(OPENED_RESULT);
    const { receive, hostFactoryCalls } = adapterOf({ host });

    await expect(receive(message(V1_WIRE))).resolves.toBeNull();

    expect(hostFactoryCalls()).toBe(0);
    expect(requests).toHaveLength(0);
  });

  it("resolves an fscp2 wire with an unreadable body to null without touching the host", async () => {
    const { host, requests } = recordingHost(OPENED_RESULT);
    const { receive, hostFactoryCalls } = adapterOf({ host });

    await expect(receive(message(BROKEN_V2_WIRE))).resolves.toBeNull();

    expect(hostFactoryCalls()).toBe(0);
    expect(requests).toHaveLength(0);
  });

  it("resolves to null when the host is not available", async () => {
    const { receive } = adapterOf({ host: null });

    await expect(receive(message(WIRE))).resolves.toBeNull();
  });

  it("returns the normalized plaintext for an opened verdict", async () => {
    const { host } = recordingHost(OPENED_RESULT);
    const { receive } = adapterOf({ host });

    await expect(receive(message(WIRE))).resolves.toEqual(PLAINTEXT);
  });

  it("returns the normalized plaintext for a stored verdict", async () => {
    const { host } = recordingHost(STORED_RESULT);
    const { receive } = adapterOf({ host });

    await expect(receive(message(WIRE))).resolves.toEqual(PLAINTEXT);
  });

  it("resolves dropped and rejected verdicts to null", async () => {
    const dropped = adapterOf({ host: recordingHost(DROPPED_RESULT).host });
    const rejected = adapterOf({ host: recordingHost(REJECTED_RESULT).host });

    await expect(dropped.receive(message(WIRE))).resolves.toBeNull();
    await expect(rejected.receive(message(WIRE))).resolves.toBeNull();
  });

  it("resolves a malformed plaintext to null instead of throwing", async () => {
    const { host } = recordingHost({
      outcome: "opened",
      plaintext: {},
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });
    const { receive } = adapterOf({ host });

    await expect(receive(message(WIRE))).resolves.toBeNull();
  });

  it("collapses a throwing receiveDm to null through the closed receive verdict", async () => {
    const failure = new Error("host exploded");
    const rejecting: ThreadHost = {
      receiveDm: () => Promise.reject(failure),
    };
    const throwing: ThreadHost = {
      receiveDm: () => {
        throw failure;
      },
    };

    await expect(adapterOf({ host: rejecting }).receive(message(WIRE))).resolves.toBeNull();
    await expect(adapterOf({ host: throwing }).receive(message(WIRE))).resolves.toBeNull();
  });

  it("forwards the exact request with trimmed wire, sender facts and solid defaults", async () => {
    const wire = v2Wire({
      version: 2,
      senderUserUuid: `  ${SENDER}\t`,
      senderDeviceUuid: `\n${SENDER_DEVICE}  `,
    });
    const { host, requests } = recordingHost(OPENED_RESULT);
    const { receive, hostFactoryCalls } = adapterOf({
      host,
      nowUnixSeconds: () => NOW,
    });

    await receive(message(`  ${wire} \r\n`));

    expect(hostFactoryCalls()).toBe(1);
    expect(requests).toEqual([
      {
        ownerUserUuid: OWNER,
        receivedAtUnixSeconds: NOW,
        senderBundleRevisionRetained: true,
        senderDeviceStatus: "active",
        senderDeviceUuid: SENDER_DEVICE,
        senderEpochCurrent: true,
        senderUserUuid: SENDER,
        wire,
      },
    ]);
  });

  it("takes the request sender facts from the registry resolver", async () => {
    const { host, requests } = recordingHost(OPENED_RESULT);
    const { senderFacts, calls } = recordingSenderFacts(UNKNOWN_FACTS);
    const { receive } = adapterOf({
      host,
      senderFacts,
      nowUnixSeconds: () => NOW,
    });

    await receive(message(WIRE));

    expect(calls).toEqual([[OWNER, SENDER, SENDER_DEVICE]]);
    expect(requests).toEqual([
      {
        ownerUserUuid: OWNER,
        receivedAtUnixSeconds: NOW,
        senderBundleRevisionRetained: true,
        senderDeviceStatus: "unknown",
        senderDeviceUuid: SENDER_DEVICE,
        senderEpochCurrent: false,
        senderUserUuid: SENDER,
        wire: WIRE,
      },
    ]);
  });

  it("falls back to the solid sender facts when the resolver throws", async () => {
    const rejection = recordingHost(OPENED_RESULT);
    const syncThrow = recordingHost(OPENED_RESULT);
    const rejecting: SenderFactsSeam = {
      resolve: () => Promise.reject(new Error("registry exploded")),
    };
    const throwing: SenderFactsSeam = {
      resolve: () => {
        throw new Error("registry exploded");
      },
    };

    await expect(
      adapterOf({ host: rejection.host, senderFacts: rejecting }).receive(message(WIRE)),
    ).resolves.toEqual(PLAINTEXT);
    await expect(
      adapterOf({ host: syncThrow.host, senderFacts: throwing }).receive(message(WIRE)),
    ).resolves.toEqual(PLAINTEXT);

    const expectedRequest = {
      ownerUserUuid: OWNER,
      receivedAtUnixSeconds: expect.any(Number),
      senderBundleRevisionRetained: true,
      senderDeviceStatus: SOLID_FACTS.senderDeviceStatus,
      senderDeviceUuid: SENDER_DEVICE,
      senderEpochCurrent: SOLID_FACTS.senderEpochCurrent,
      senderUserUuid: SENDER,
      wire: WIRE,
    };
    expect(rejection.requests).toEqual([expectedRequest]);
    expect(syncThrow.requests).toEqual([expectedRequest]);
  });

  it("forwards the identity sink through the row adapter", async () => {
    const { host } = recordingHost(OPENED_FIRST_CONTACT_RESULT);
    const sink = vi.fn<(info: V2ReceiveIdentityInfo) => void>();
    const { receive } = adapterOf({ host, onIdentity: sink });

    await expect(receive(message(WIRE))).resolves.toEqual(PLAINTEXT);

    expect(sink).toHaveBeenCalledTimes(1);
    expect(sink).toHaveBeenCalledWith({
      verdict: "firstContact",
      userUuid: SENDER,
      deviceUuid: SENDER_DEVICE,
    });
  });

  it("does not report a row without a wire", async () => {
    const { host, requests } = recordingHost(OPENED_FIRST_CONTACT_RESULT);
    const sink = vi.fn<(info: V2ReceiveIdentityInfo) => void>();
    const { receive } = adapterOf({ host, onIdentity: sink });

    await expect(receive(message("   "))).resolves.toBeNull();

    expect(sink).not.toHaveBeenCalled();
    expect(requests).toHaveLength(0);
  });

  it("does not ask the resolver for a non-v2 wire", async () => {
    const { host, requests } = recordingHost(OPENED_RESULT);
    const { senderFacts, calls } = recordingSenderFacts(SOLID_FACTS);
    const { receive } = adapterOf({ host, senderFacts });

    await expect(receive(message(V1_WIRE))).resolves.toBeNull();

    expect(calls).toHaveLength(0);
    expect(requests).toHaveLength(0);
  });

  it("does not ask the resolver for an fscp2 wire without sender ids", async () => {
    const { host, requests } = recordingHost(OPENED_RESULT);
    const { senderFacts, calls } = recordingSenderFacts(SOLID_FACTS);
    const { receive } = adapterOf({ host, senderFacts });

    await expect(receive(message(NO_SENDER_IDS_WIRE))).resolves.toBeNull();

    expect(calls).toHaveLength(0);
    expect(requests).toHaveLength(0);
  });
});
