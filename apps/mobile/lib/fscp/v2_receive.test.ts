import { describe, expect, it } from "vitest";

import {
  FFI_STATUS,
  type FscpV2ReceiveDmRequest,
} from "../../modules/flora_client_ffi/src/bridge";
import { FscpV2BridgeError } from "../../modules/flora_client_ffi/src/v2";
import {
  FscpV2HostError,
  type FscpV2HostReceiveResult,
} from "../../modules/flora_client_ffi/src/v2_host";
import {
  createV2Receive,
  FSCP_V2_DECRYPT_ERROR_TEXT,
  type V2ReceiveHost,
} from "./v2_receive";

const OWNER = "11111111-1111-4111-8111-111111111111";
const SENDER = "22222222-2222-4222-8222-222222222222";
const SENDER_DEVICE = "33333333-3333-4333-8333-333333333333";
const WIRE = "fscp2:inbound-wire";
const SECOND_WIRE = "fscp2:second-inbound-wire";
const RECEIVED_AT_UNIX_SECONDS = 1_780_000_000;
const REJECTION = "key_mismatch_suspect: secret";

const FAILED_OUTCOME = { kind: "failed", text: FSCP_V2_DECRYPT_ERROR_TEXT } as const;

function request(wire: string = WIRE): FscpV2ReceiveDmRequest {
  return {
    ownerUserUuid: OWNER,
    receivedAtUnixSeconds: RECEIVED_AT_UNIX_SECONDS,
    senderBundleRevisionRetained: true,
    senderDeviceStatus: "active",
    senderDeviceUuid: SENDER_DEVICE,
    senderEpochCurrent: true,
    senderUserUuid: SENDER,
    wire,
  };
}

type FakeHost = Readonly<{
  host: V2ReceiveHost;
  requests: FscpV2ReceiveDmRequest[];
}>;

/** A host whose one verdict answers every call; the requests it saw are recorded. */
function recordingHost(result: FscpV2HostReceiveResult): FakeHost {
  const requests: FscpV2ReceiveDmRequest[] = [];
  const host: V2ReceiveHost = {
    receiveDm: (received) => {
      requests.push(received);
      return Promise.resolve(result);
    },
  };
  return { host, requests };
}

/** A host whose answer per call is computed from the request it received. */
function answeringHost(
  answer: (request: FscpV2ReceiveDmRequest) => Promise<FscpV2HostReceiveResult>,
): FakeHost {
  const requests: FscpV2ReceiveDmRequest[] = [];
  const host: V2ReceiveHost = {
    receiveDm: (received) => {
      requests.push(received);
      return answer(received);
    },
  };
  return { host, requests };
}

/** A host that throws instead of answering; the caller must never see the failure. */
function failingHost(failure: Error): FakeHost {
  return answeringHost(() => Promise.reject(failure));
}

/**
 * A host outside the frozen contract, for the defensive default only. The cast is the seam that
 * lets the test hand the mapper a verdict TypeScript would otherwise reject.
 */
function unknownOutcomeHost(answer: unknown): V2ReceiveHost {
  const receiveDm = (() => Promise.resolve(answer)) as V2ReceiveHost["receiveDm"];
  return { receiveDm };
}

describe("createV2Receive", () => {
  it("passes an opened plaintext object through by reference", async () => {
    const plaintext: Record<string, unknown> = {
      type: "blocks",
      version: 2,
      blocks: [{ kind: "text", body: "hello" }],
    };
    const { host } = recordingHost({
      identityVerdict: null,
      outcome: "opened",
      plaintext,
      rejection: null,
      senderIdentity: null,
    });

    const outcome = await createV2Receive(host).receive(request());

    expect(outcome).toEqual({
      kind: "opened",
      plaintext,
      identityVerdict: null,
      senderIdentity: null,
    });
    if (outcome.kind === "opened" || outcome.kind === "stored") {
      expect(outcome.plaintext).toBe(plaintext);
    }
    expect(outcome).not.toHaveProperty("rejection");
    expect(Object.keys(outcome).sort()).toEqual([
      "identityVerdict",
      "kind",
      "plaintext",
      "senderIdentity",
    ]);
  });

  it("passes a stored plaintext object through by reference", async () => {
    const plaintext: Record<string, unknown> = {
      type: "blocks",
      version: 2,
      blocks: [{ kind: "text", body: "stored hello" }],
    };
    const { host } = recordingHost({
      identityVerdict: null,
      outcome: "stored",
      plaintext,
      rejection: null,
      senderIdentity: null,
    });

    const outcome = await createV2Receive(host).receive(request());

    expect(outcome).toEqual({
      kind: "stored",
      plaintext,
      identityVerdict: null,
      senderIdentity: null,
    });
    if (outcome.kind === "opened" || outcome.kind === "stored") {
      expect(outcome.plaintext).toBe(plaintext);
    }
    expect(outcome).not.toHaveProperty("rejection");
    expect(Object.keys(outcome).sort()).toEqual([
      "identityVerdict",
      "kind",
      "plaintext",
      "senderIdentity",
    ]);
  });

  it("maps a dropped verdict to the dropped outcome", async () => {
    const { host } = recordingHost({
      identityVerdict: null,
      outcome: "dropped",
      plaintext: null,
      rejection: null,
      senderIdentity: null,
    });

    const outcome = await createV2Receive(host).receive(request());

    expect(outcome).toEqual({ kind: "dropped" });
    expect(outcome).not.toHaveProperty("plaintext");
    expect(outcome).not.toHaveProperty("rejection");
    expect(Object.keys(outcome)).toEqual(["kind"]);
  });

  it("maps a rejected verdict to the one text and never leaks the rejection", async () => {
    const { host } = recordingHost({
      identityVerdict: null,
      outcome: "rejected",
      plaintext: null,
      rejection: REJECTION,
      senderIdentity: null,
    });

    const outcome = await createV2Receive(host).receive(request());

    expect(outcome).toEqual(FAILED_OUTCOME);
    const serialized = JSON.stringify(outcome);
    expect(serialized).not.toContain("key_mismatch_suspect");
    expect(serialized).not.toContain("secret");
    expect(outcome).not.toHaveProperty("rejection");
    expect(Object.keys(outcome).sort()).toEqual(["kind", "text"]);
  });

  it("maps a thrown host error to the one text without rethrowing or leaking", async () => {
    const failure = new Error("decrypt failed: key_mismatch_suspect secret");
    const { host, requests } = failingHost(failure);

    const outcome = await createV2Receive(host).receive(request());

    expect(outcome).toEqual(FAILED_OUTCOME);
    expect(outcome).not.toBe(failure);
    expect(JSON.stringify(outcome)).not.toContain("key_mismatch_suspect");
    expect(JSON.stringify(outcome)).not.toContain("secret");
    expect(requests).toHaveLength(1);
  });

  it("maps a thrown FscpV2HostError to the one text without leaking its message", async () => {
    const failure = new FscpV2HostError(
      "flora-client-ffi: received plaintext is not valid JSON",
    );
    const { host } = failingHost(failure);

    const outcome = await createV2Receive(host).receive(request());

    expect(outcome).toEqual(FAILED_OUTCOME);
    expect(JSON.stringify(outcome)).not.toContain("flora-client-ffi");
    expect(JSON.stringify(outcome)).not.toContain("plaintext is not valid JSON");
  });

  it("maps the stable identity-rebind code to the rebind outcome without a text", async () => {
    const failure = new FscpV2BridgeError(
      "rejected",
      "flora-client-ffi: v2 command 1 was rejected (error code -12): secret",
      {
        errorCode: FFI_STATUS.identityRebind,
        ffiStatus: FFI_STATUS.identityRebind,
      },
    );
    const { host } = failingHost(failure);

    const outcome = await createV2Receive(host).receive(request());

    expect(outcome).toEqual({ kind: "rebind" });
    expect(outcome).not.toHaveProperty("text");
    expect(Object.keys(outcome)).toEqual(["kind"]);
    expect(JSON.stringify(outcome)).not.toContain("secret");
  });

  it("keeps the one decrypt text for the generic FSCP error and other codes", async () => {
    for (const code of [FFI_STATUS.fscpError, FFI_STATUS.invalidArgument, null]) {
      const failure = new FscpV2BridgeError(
        "rejected",
        "flora-client-ffi: v2 command 1 was rejected",
        { errorCode: code, ffiStatus: null },
      );
      const { host } = failingHost(failure);

      const outcome = await createV2Receive(host).receive(request());

      expect(outcome).toEqual(FAILED_OUTCOME);
      if (outcome.kind === "failed") {
        expect(outcome.text).toBe(FSCP_V2_DECRYPT_ERROR_TEXT);
      }
    }
  });

  it("fails closed on a verdict outside the frozen outcome set", async () => {
    const unknown = unknownOutcomeHost({
      outcome: "unexpected",
      plaintext: null,
      rejection: REJECTION,
    });
    const absent = unknownOutcomeHost({ plaintext: null, rejection: null });

    await expect(createV2Receive(unknown).receive(request())).resolves.toEqual(FAILED_OUTCOME);
    await expect(createV2Receive(absent).receive(request())).resolves.toEqual(FAILED_OUTCOME);
  });

  it("carries the verified sender identity and verdict of an opened verdict", async () => {
    const plaintext: Record<string, unknown> = {
      type: "blocks",
      version: 2,
      blocks: [{ kind: "text", body: "hello" }],
    };
    const senderIdentity = {
      ed25519PublicKeyBase64Url: "ed-public",
      keyEpochId: "epoch-1",
      mlDsa65PublicKeyBase64Url: "ml-dsa-public",
      userUuid: SENDER,
    };
    const { host } = recordingHost({
      identityVerdict: "bound",
      outcome: "opened",
      plaintext,
      rejection: null,
      senderIdentity,
    });

    const outcome = await createV2Receive(host).receive(request());

    expect(outcome).toEqual({
      kind: "opened",
      plaintext,
      identityVerdict: "bound",
      senderIdentity,
    });
  });

  it("keeps the canonical text exact: no em dash, brackets or trailing period", () => {
    expect(FSCP_V2_DECRYPT_ERROR_TEXT).toBe("Не удалось расшифровать");
    expect(FSCP_V2_DECRYPT_ERROR_TEXT).not.toContain("\u2014");
    expect(FSCP_V2_DECRYPT_ERROR_TEXT.startsWith("[")).toBe(false);
    expect(FSCP_V2_DECRYPT_ERROR_TEXT.endsWith(".")).toBe(false);
    expect(FSCP_V2_DECRYPT_ERROR_TEXT.trim()).toBe(FSCP_V2_DECRYPT_ERROR_TEXT);
  });

  it("forwards each call's own request to the host", async () => {
    const { host, requests } = answeringHost((received) =>
      Promise.resolve(
        received.wire === WIRE
          ? {
              identityVerdict: null,
              outcome: "opened",
              plaintext: { body: "first" },
              rejection: null,
              senderIdentity: null,
            }
          : {
              identityVerdict: null,
              outcome: "dropped",
              plaintext: null,
              rejection: null,
              senderIdentity: null,
            },
      ),
    );
    const receive = createV2Receive(host).receive;
    const firstRequest = request(WIRE);
    const secondRequest = request(SECOND_WIRE);

    const first = await receive(firstRequest);
    const second = await receive(secondRequest);

    expect(requests).toHaveLength(2);
    expect(requests[0]).toBe(firstRequest);
    expect(requests[1]).toBe(secondRequest);
    expect(first.kind).toBe("opened");
    expect(second.kind).toBe("dropped");
  });
});
