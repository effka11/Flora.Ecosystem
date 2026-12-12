import { describe, expect, it, vi } from "vitest";

import type { FscpMessagePlaintext } from "@flora/client-core/fscp";

import {
  FFI_STATUS,
  type FscpV2ReceiveDmRequest,
  type FscpV2SafetyIdentityDto,
} from "../../modules/flora_client_ffi/src/bridge";
import { FscpV2BridgeError } from "../../modules/flora_client_ffi/src/v2";
import type {
  FscpV2Host,
  FscpV2HostReceiveResult,
} from "../../modules/flora_client_ffi/src/v2_host";
import {
  createV2WireReceive,
  type V2ReceiveIdentityInfo,
  type V2WireReceiveDeps,
} from "./v2_wire_receive";

const OWNER = "11111111-1111-4111-8111-111111111111";
const SENDER = "22222222-2222-4222-8222-222222222222";
const SENDER_DEVICE = "33333333-3333-4333-8333-333333333333";
const CREATED_AT = "2026-12-09T10:00:00.000Z";
const NOW = 1_780_000_000;

const V1_WIRE = "fscp1:AAECAwQFBgc";
const BROKEN_V2_WIRE = "fscp2:!!not-base64!!";
const NO_SENDER_IDS_WIRE = v2Wire({ version: 2 });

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

const SENDER_IDENTITY: FscpV2SafetyIdentityDto = {
  ed25519PublicKeyBase64Url: "ed-public",
  keyEpochId: "epoch-1",
  mlDsa65PublicKeyBase64Url: "ml-dsa-public",
  userUuid: SENDER,
};

const WIRE = v2Wire({
  version: 2,
  senderUserUuid: SENDER,
  senderDeviceUuid: SENDER_DEVICE,
});

type WireHost = Pick<FscpV2Host, "receiveDm">;

type RecordingHost = Readonly<{
  host: WireHost;
  requests: FscpV2ReceiveDmRequest[];
}>;

/** A host whose one verdict answers every call; the requests it saw are recorded. */
function recordingHost(result: FscpV2HostReceiveResult): RecordingHost {
  const requests: FscpV2ReceiveDmRequest[] = [];
  const host: WireHost = {
    receiveDm: (request) => {
      requests.push(request);
      return Promise.resolve(result);
    },
  };
  return { host, requests };
}

/** A host that rejects with the given error instead of answering. */
function failingHost(failure: Error): WireHost {
  return {
    receiveDm: () => Promise.reject(failure),
  };
}

/**
 * A rebind rejection: the bridge reports the stable D54 sender-identity code, which the receive
 * layer maps to `{ kind: "rebind" }`.
 */
function rebindHost(): WireHost {
  return failingHost(
    new FscpV2BridgeError(
      "rejected",
      "flora-client-ffi: v2 command 1 was rejected (error code -12)",
      {
        errorCode: FFI_STATUS.identityRebind,
        ffiStatus: FFI_STATUS.identityRebind,
      },
    ),
  );
}

type Sink = ReturnType<typeof vi.fn<(info: V2ReceiveIdentityInfo) => void>>;

type Adapter = Readonly<{
  receive: (wire: string) => Promise<FscpMessagePlaintext | null>;
  sink: Sink;
  hostFactoryCalls: () => number;
}>;

/** Build the seam with a counted host factory; a missing `host` option resolves to `null`. */
function adapterOf(options: {
  host?: WireHost | null;
}): Adapter {
  const sink = vi.fn<(info: V2ReceiveIdentityInfo) => void>();
  const hostFactoryCalls = { count: 0 };
  const deps: V2WireReceiveDeps = {
    ownerUserUuid: OWNER,
    host: () => {
      hostFactoryCalls.count += 1;
      return options.host ?? null;
    },
    nowUnixSeconds: () => NOW,
    onIdentity: sink,
  };
  return {
    receive: createV2WireReceive(deps),
    sink,
    hostFactoryCalls: () => hostFactoryCalls.count,
  };
}

function v2Wire(envelope: Record<string, unknown>): string {
  const json = JSON.stringify(envelope);
  return (
    "fscp2:" +
    btoa(json).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "")
  );
}

function openedResult(
  identityVerdict: FscpV2HostReceiveResult["identityVerdict"],
  senderIdentity: FscpV2SafetyIdentityDto | null,
): FscpV2HostReceiveResult {
  return {
    outcome: "opened",
    plaintext: PLAINTEXT_RAW,
    rejection: null,
    senderIdentity,
    identityVerdict,
  };
}

describe("createV2WireReceive identity sink", () => {
  it("reports an opened first contact once with the verified sender user", async () => {
    const { host } = recordingHost(openedResult("firstContact", SENDER_IDENTITY));
    const { receive, sink } = adapterOf({ host });

    await expect(receive(WIRE)).resolves.toEqual(PLAINTEXT);

    expect(sink).toHaveBeenCalledTimes(1);
    expect(sink).toHaveBeenCalledWith({
      verdict: "firstContact",
      userUuid: SENDER,
      deviceUuid: SENDER_DEVICE,
    });
  });

  it("reports an opened bound verdict", async () => {
    const { host } = recordingHost(openedResult("bound", SENDER_IDENTITY));
    const { receive, sink } = adapterOf({ host });

    await expect(receive(WIRE)).resolves.toEqual(PLAINTEXT);

    expect(sink).toHaveBeenCalledTimes(1);
    expect(sink).toHaveBeenCalledWith({
      verdict: "bound",
      userUuid: SENDER,
      deviceUuid: SENDER_DEVICE,
    });
  });

  it("reports a stored verdict that carries a verified sender identity", async () => {
    const { host } = recordingHost({
      outcome: "stored",
      plaintext: PLAINTEXT_RAW,
      rejection: null,
      senderIdentity: SENDER_IDENTITY,
      identityVerdict: "firstContact",
    });
    const { receive, sink } = adapterOf({ host });

    await expect(receive(WIRE)).resolves.toEqual(PLAINTEXT);

    expect(sink).toHaveBeenCalledTimes(1);
    expect(sink).toHaveBeenCalledWith({
      verdict: "firstContact",
      userUuid: SENDER,
      deviceUuid: SENDER_DEVICE,
    });
  });

  it("never reports a stored verdict without an identity verdict", async () => {
    const { host } = recordingHost({
      outcome: "stored",
      plaintext: PLAINTEXT_RAW,
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });
    const { receive, sink } = adapterOf({ host });

    await expect(receive(WIRE)).resolves.toEqual(PLAINTEXT);

    expect(sink).not.toHaveBeenCalled();
  });

  it("never reports a verdict without a verified sender identity", async () => {
    const { host } = recordingHost(openedResult("bound", null));
    const { receive, sink } = adapterOf({ host });

    await expect(receive(WIRE)).resolves.toEqual(PLAINTEXT);

    expect(sink).not.toHaveBeenCalled();
  });

  it("reports a rebind with the sender facts decoded from the wire", async () => {
    const { receive, sink } = adapterOf({ host: rebindHost() });

    await expect(receive(WIRE)).resolves.toBeNull();

    expect(sink).toHaveBeenCalledTimes(1);
    expect(sink).toHaveBeenCalledWith({
      verdict: "rebind",
      userUuid: SENDER,
      deviceUuid: SENDER_DEVICE,
    });
  });

  it("never reports dropped or failed verdicts", async () => {
    const dropped = adapterOf({
      host: recordingHost({
        outcome: "dropped",
        plaintext: null,
        rejection: null,
        senderIdentity: SENDER_IDENTITY,
        identityVerdict: "firstContact",
      }).host,
    });
    const rejected = adapterOf({
      host: recordingHost({
        outcome: "rejected",
        plaintext: null,
        rejection: "key_mismatch_suspect: secret",
        senderIdentity: SENDER_IDENTITY,
        identityVerdict: "firstContact",
      }).host,
    });
    const thrown = adapterOf({ host: failingHost(new Error("host exploded")) });

    await expect(dropped.receive(WIRE)).resolves.toBeNull();
    await expect(rejected.receive(WIRE)).resolves.toBeNull();
    await expect(thrown.receive(WIRE)).resolves.toBeNull();

    expect(dropped.sink).not.toHaveBeenCalled();
    expect(rejected.sink).not.toHaveBeenCalled();
    expect(thrown.sink).not.toHaveBeenCalled();
  });

  it("keeps the plaintext when the sink throws", async () => {
    const { host } = recordingHost(openedResult("firstContact", SENDER_IDENTITY));
    const sink = vi.fn<(info: V2ReceiveIdentityInfo) => void>(() => {
      throw new Error("queue exploded");
    });
    const receive = createV2WireReceive({
      ownerUserUuid: OWNER,
      host: () => host,
      nowUnixSeconds: () => NOW,
      onIdentity: sink,
    });

    await expect(receive(WIRE)).resolves.toEqual(PLAINTEXT);

    expect(sink).toHaveBeenCalledTimes(1);
  });

  it("never reports a non-v2 wire, an unreadable wire or a missing host", async () => {
    const { host } = recordingHost(openedResult("firstContact", SENDER_IDENTITY));
    const nonV2 = adapterOf({ host });
    const broken = adapterOf({ host });
    const noSenderIds = adapterOf({ host });
    const noHost = adapterOf({ host: null });

    await expect(nonV2.receive(V1_WIRE)).resolves.toBeNull();
    await expect(broken.receive(BROKEN_V2_WIRE)).resolves.toBeNull();
    await expect(noSenderIds.receive(NO_SENDER_IDS_WIRE)).resolves.toBeNull();
    await expect(noHost.receive(WIRE)).resolves.toBeNull();

    expect(nonV2.sink).not.toHaveBeenCalled();
    expect(broken.sink).not.toHaveBeenCalled();
    expect(noSenderIds.sink).not.toHaveBeenCalled();
    expect(noHost.sink).not.toHaveBeenCalled();
    expect(nonV2.hostFactoryCalls()).toBe(0);
    expect(broken.hostFactoryCalls()).toBe(0);
    expect(noSenderIds.hostFactoryCalls()).toBe(0);
    expect(noHost.hostFactoryCalls()).toBe(1);
  });
});
