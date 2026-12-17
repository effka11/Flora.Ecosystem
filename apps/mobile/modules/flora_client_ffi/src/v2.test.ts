import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";

import {
  COMMAND_KIND,
  EVENT_KIND,
  FFI_ABI_VERSION,
  FFI_STATUS,
  createFloraClientFfiBridge,
  eventMask,
} from "./bridge";
import type {
  FloraClientFfiFrame,
  FloraClientFfiNativeModule,
  FscpV2ApplyD2dEnvelopeRequest,
  FscpV2D2dAppliedDto,
  FscpV2DeviceBundlesRequest,
  FscpV2EstablishInboundRequest,
  FscpV2EstablishOutboundRequest,
  FscpV2MaterialEnsureRequest,
  FscpV2ReceiveDmRequest,
  FscpV2SafetyNumberRequest,
  FscpV2SendDmRequest,
  FscpV2SendRetryRequest,
  FscpV2SignDeviceApprovalRequest,
} from "./bridge";
import { FscpV2BridgeError, createFscpV2Commands } from "./v2";
import type { FscpV2Commands } from "./v2";

beforeAll(() => {
  // Pin the wall clock so freshly created bridges seed request ids at 1 for the assertions below.
  vi.spyOn(Date, "now").mockReturnValue(0);
});

afterAll(() => {
  vi.restoreAllMocks();
});

type CommandCall = { kind: number; requestId: number; payload: string | null };

type FakeNative = FloraClientFfiNativeModule & {
  emit(...frames: FloraClientFfiFrame[]): void;
  commands: CommandCall[];
  listenerCount(): number;
};

function fakeNative(): FakeNative {
  const listeners = new Set<(payload: { events: FloraClientFfiFrame[] }) => void>();
  const commands: CommandCall[] = [];
  let nextSubscription = 7;
  return {
    commands,
    isAvailable: () => true,
    abiVersion: () => FFI_ABI_VERSION,
    subscribe: (kindMask: number) => (kindMask === 0 ? 0 : (nextSubscription += 1)),
    unsubscribe: vi.fn(),
    pollEvents: () => [],
    command: (kind: number, requestId: number, payload: string | null) => {
      commands.push({ kind, requestId, payload });
      return FFI_STATUS.ok;
    },
    cancel: () => FFI_STATUS.ok,
    addListener: (
      event: "onFfiEvent",
      listener: (payload: { events: FloraClientFfiFrame[] }) => void,
    ) => {
      expect(event).toBe("onFfiEvent");
      listeners.add(listener);
      return {
        remove: () => {
          listeners.delete(listener);
        },
      };
    },
    emit: (...frames: FloraClientFfiFrame[]) => {
      for (const listener of listeners) {
        listener({ events: frames });
      }
    },
    listenerCount: () => listeners.size,
  };
}

function frame(kind: number, payload: unknown): FloraClientFfiFrame {
  return { kind, generation: 5, payloadVersion: 1, payload: JSON.stringify(payload) };
}

const MATERIAL_REQUEST: FscpV2MaterialEnsureRequest = {
  deviceUuid: "device-1",
  keyEpochId: "epoch-1",
  oneTimePreKeyIds: ["opk-1", "opk-2"],
  ownerUserUuid: "owner-1",
  signedPreKeyId: "spk-1",
};

const OUTBOUND_REQUEST: FscpV2EstablishOutboundRequest = {
  ownerUserUuid: "owner-1",
  recipientDeviceBundleJson: "{\"bundle\":true}",
  recipientOneTimePreKeyId: null,
};

const INBOUND_REQUEST: FscpV2EstablishInboundRequest = {
  handshake: {
    ephemeralPublicKeyBase64Url: "epk",
    mlKemCiphertextBase64Url: "ct",
    recipientDeviceKeyId: "recipient-device-key",
    recipientOneTimePreKeyId: null,
    recipientSignedPreKeyId: "recipient-spk",
  },
  initiatorRatchetDhPublicKeyBase64Url: "ratchet-dh",
  ownerUserUuid: "owner-1",
  receivedSessionId: "received-session",
  senderDeviceUuid: "sender-device",
  senderIdentityDhPublicKeyBase64Url: "identity-dh",
  senderKeyEpochId: "sender-epoch",
  senderUserUuid: "sender-1",
};

const SEND_REQUEST: FscpV2SendDmRequest = {
  conversationUuid: "conversation-1",
  createdAt: "2026-12-06T00:00:00Z",
  frankTagBase64Url: null,
  keyEpochId: "epoch-1",
  messageKeyId: "message-key-1",
  messageUuid: "message-1",
  ownerUserUuid: "owner-1",
  plaintext: { text: "hi" },
  receiverDevices: [],
  recipients: [],
  senderDeviceKeyBundle: null,
  senderDeviceUuid: "device-1",
  senderDevices: [],
  senderOtherEpochDevices: [],
  senderUserUuid: "owner-1",
};

const RECEIVE_REQUEST: FscpV2ReceiveDmRequest = {
  ownerUserUuid: "owner-1",
  receivedAtUnixSeconds: 1_765_000_000,
  senderBundleRevisionRetained: false,
  senderDeviceStatus: "active",
  senderDeviceUuid: "sender-device",
  senderEpochCurrent: true,
  senderUserUuid: "sender-1",
  wire: "fscp2:wire",
};

const BUNDLES_REQUEST: FscpV2DeviceBundlesRequest = { ownerUserUuid: "owner-1" };

const SAFETY_REQUEST: FscpV2SafetyNumberRequest = {
  conversationUuid: "conversation-1",
  first: {
    ed25519PublicKeyBase64Url: "ed-1",
    keyEpochId: "epoch-1",
    mlDsa65PublicKeyBase64Url: "ml-1",
    userUuid: "owner-1",
  },
  second: {
    ed25519PublicKeyBase64Url: "ed-2",
    keyEpochId: "epoch-2",
    mlDsa65PublicKeyBase64Url: "ml-2",
    userUuid: "peer-1",
  },
};

const RETRY_REQUEST: FscpV2SendRetryRequest = {
  messageUuid: "message-1",
  outcome: "transportFailure",
  ownerUserUuid: "owner-1",
  regeneratedMessageUuid: "message-2",
};

const SIGN_APPROVAL_REQUEST: FscpV2SignDeviceApprovalRequest = {
  ownerUserUuid: "owner-1",
  approvingDeviceUuid: "approver-device",
  approvingDeviceStatus: "active",
  keyEpochId: "epoch-1",
  newDeviceUuid: "new-device",
  newDeviceKeyId: "new-device-key",
  newDeviceSigningEd25519PublicKeyBase64Url: "ed-public",
  newDeviceSigningMlDsa65PublicKeyBase64Url: "ml-dsa-public",
};

const APPLY_D2D_REQUEST: FscpV2ApplyD2dEnvelopeRequest = {
  ownerUserUuid: "owner-1",
  recoveryRequestId: "recovery-request-1",
  sourceDeviceUuid: "source-device-1",
  expiresAtUnixSeconds: 1_796_552_430,
  envelope: { version: 2, recoveryRequestId: "recovery-request-1" },
  sourceBundle: { bundleRevision: 2, deviceKeyId: "source-device-key" },
};

function materialState(requestId: number) {
  return {
    deviceKeyId: "device-key-1",
    deviceUuid: "device-1",
    hasMaterial: true,
    keyEpochId: "epoch-1",
    ownerUserUuid: "owner-1",
    requestId,
  };
}

function sessionDto(requestId: number) {
  return { handshake: null, requestId, sessionId: `session-${requestId}` };
}

function sentDto(requestId: number) {
  return { messageUuid: `message-${requestId}`, requestId, wire: `fscp2:wire-${requestId}` };
}

function receivedDto(requestId: number) {
  return {
    identityVerdict: null,
    outcome: "opened",
    plaintextJson: "{\"text\":\"hi\"}",
    rejection: null,
    requestId,
    senderIdentity: null,
  };
}

function deviceBundlesDto(requestId: number) {
  return {
    activeBundle: { deviceKeyId: `active-device-key-${requestId}` },
    pendingBundle: { deviceKeyId: `pending-device-key-${requestId}` },
    requestId,
  };
}

function safetyNumberDto(requestId: number) {
  return { requestId, safetyNumber: "0123456789abcdef".repeat(8) };
}

function sendRetryDto(requestId: number) {
  return {
    action: "retryPersistedWire",
    code: null,
    messageUuid: `message-${requestId}`,
    newMessageUuid: null,
    requestId,
    wire: `fscp2:wire-${requestId}`,
  };
}

function deviceApprovalDto(requestId: number) {
  return {
    requestId,
    approvingDeviceUuid: "approver-device",
    approvalSignatureBase64Url: "ed25519-signature",
    approvalMlDsa65SignatureBase64Url: "ml-dsa-65-signature",
  };
}

function d2dAppliedDto(requestId: number): FscpV2D2dAppliedDto {
  return {
    requestId,
    recoveryRequestId: `recovery-request-${requestId}`,
    epochsApplied: 3,
  };
}

function completed(requestId: number, status: "ok" | "rejected" | "cancelled", errorCode: number | null = null, error: string | null = null) {
  return frame(EVENT_KIND.commandCompleted, { requestId, status, errorCode, error });
}

describe("the v2 command layer", () => {
  it("subscribes once to the v2 result kinds and command completion", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const subscribe = vi.spyOn(native, "subscribe");
    const commands = createFscpV2Commands(bridge);

    const expectedMask =
      eventMask(EVENT_KIND.fscpV2MaterialState) |
      eventMask(EVENT_KIND.fscpV2Session) |
      eventMask(EVENT_KIND.fscpV2Sent) |
      eventMask(EVENT_KIND.fscpV2Received) |
      eventMask(EVENT_KIND.fscpV2Bundles) |
      eventMask(EVENT_KIND.fscpV2SafetyNumber) |
      eventMask(EVENT_KIND.fscpV2SendRetry) |
      eventMask(EVENT_KIND.fscpV2DeviceApproval) |
      eventMask(EVENT_KIND.fscpV2ReceivedPreview) |
      eventMask(EVENT_KIND.fscpV2D2dApplied) |
      eventMask(EVENT_KIND.commandCompleted);
    expect(expectedMask).toBe(0x7fe08);
    expect(subscribe).toHaveBeenCalledTimes(1);
    expect(subscribe).toHaveBeenCalledWith(expectedMask);
    expect(native.listenerCount()).toBe(1);

    commands.dispose();
  });

  it("correlates all five commands by request id and hands over the payloads", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const material = commands.ensureMaterial(MATERIAL_REQUEST);
    const outbound = commands.establishOutbound(OUTBOUND_REQUEST);
    const inbound = commands.establishInbound(INBOUND_REQUEST);
    const sent = commands.sendDm(SEND_REQUEST);
    const received = commands.receiveDm(RECEIVE_REQUEST);

    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2MaterialEnsure,
        requestId: 1,
        payload: JSON.stringify(MATERIAL_REQUEST),
      },
      {
        kind: COMMAND_KIND.fscpV2EstablishOutbound,
        requestId: 2,
        payload: JSON.stringify(OUTBOUND_REQUEST),
      },
      {
        kind: COMMAND_KIND.fscpV2EstablishInbound,
        requestId: 3,
        payload: JSON.stringify(INBOUND_REQUEST),
      },
      { kind: COMMAND_KIND.fscpV2SendDm, requestId: 4, payload: JSON.stringify(SEND_REQUEST) },
      {
        kind: COMMAND_KIND.fscpV2ReceiveDm,
        requestId: 5,
        payload: JSON.stringify(RECEIVE_REQUEST),
      },
    ]);
    expect(commands.pendingCount()).toBe(5);

    native.emit(
      frame(EVENT_KIND.fscpV2MaterialState, materialState(1)),
      frame(EVENT_KIND.fscpV2Session, sessionDto(2)),
      frame(EVENT_KIND.fscpV2Session, sessionDto(3)),
      frame(EVENT_KIND.fscpV2Sent, sentDto(4)),
      frame(EVENT_KIND.fscpV2Received, receivedDto(5)),
    );

    await expect(material).resolves.toEqual(materialState(1));
    await expect(outbound).resolves.toEqual(sessionDto(2));
    await expect(inbound).resolves.toEqual(sessionDto(3));
    await expect(sent).resolves.toEqual(sentDto(4));
    await expect(received).resolves.toEqual(receivedDto(5));
    expect(commands.pendingCount()).toBe(0);
  });

  it("correlates receiveDmPreview by request id and round-trips the command payload", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const preview = commands.receiveDmPreview(RECEIVE_REQUEST);

    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2ReceiveDmPreview,
        requestId: 1,
        payload: JSON.stringify(RECEIVE_REQUEST),
      },
    ]);
    expect(JSON.parse(String(native.commands[0].payload))).toEqual(RECEIVE_REQUEST);

    native.emit(frame(EVENT_KIND.fscpV2ReceivedPreview, receivedDto(1)));

    await expect(preview).resolves.toEqual(receivedDto(1));
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("correlates deviceBundles by request id and hands over the owner", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const bundles = commands.deviceBundles(BUNDLES_REQUEST);

    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2DeviceBundles,
        requestId: 1,
        payload: JSON.stringify(BUNDLES_REQUEST),
      },
    ]);
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2Bundles, deviceBundlesDto(1)));

    await expect(bundles).resolves.toEqual(deviceBundlesDto(1));
    expect(commands.pendingCount()).toBe(0);
  });

  it("correlates safetyNumber and sendRetry by request id", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const safety = commands.safetyNumber(SAFETY_REQUEST);
    const retry = commands.sendRetry(RETRY_REQUEST);

    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2SafetyNumber,
        requestId: 1,
        payload: JSON.stringify(SAFETY_REQUEST),
      },
      {
        kind: COMMAND_KIND.fscpV2SendRetry,
        requestId: 2,
        payload: JSON.stringify(RETRY_REQUEST),
      },
    ]);
    expect(commands.pendingCount()).toBe(2);

    // Deliberately out of submission order: correlation is by request id, not by arrival.
    native.emit(frame(EVENT_KIND.fscpV2SendRetry, sendRetryDto(2)));
    await expect(retry).resolves.toEqual(sendRetryDto(2));

    native.emit(frame(EVENT_KIND.fscpV2SafetyNumber, safetyNumberDto(1)));
    await expect(safety).resolves.toEqual(safetyNumberDto(1));
    expect(commands.pendingCount()).toBe(0);
  });

  it("rejects malformed safety-number payloads without settling another pending", async () => {
    const badPayloads: readonly unknown[] = [
      { requestId: 1, safetyNumber: "a".repeat(127) },
      { requestId: 1, safetyNumber: "A".repeat(128) },
      { requestId: 1, safetyNumber: 42 },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const safety = commands.safetyNumber(SAFETY_REQUEST);
      const sent = commands.sendDm(SEND_REQUEST);
      let sentSettled = false;
      void sent.then(() => {
        sentSettled = true;
      });

      const assertion = expect(safety).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2SafetyNumber, payload));
      await assertion;

      await Promise.resolve();
      expect(sentSettled).toBe(false);
      expect(commands.pendingCount()).toBe(1);

      native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(2)));
      await expect(sent).resolves.toEqual(sentDto(2));
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("rejects a send-retry payload with an unknown action or a non-string nullable", async () => {
    const badPayloads: readonly unknown[] = [
      {
        action: "explode",
        code: null,
        messageUuid: "message-1",
        newMessageUuid: null,
        requestId: 1,
        wire: null,
      },
      {
        action: "fail",
        code: 7,
        messageUuid: "message-1",
        newMessageUuid: null,
        requestId: 1,
        wire: null,
      },
      {
        action: "rebuild",
        code: null,
        messageUuid: "message-1",
        newMessageUuid: null,
        requestId: 1,
        wire: 42,
      },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const promise = commands.sendRetry(RETRY_REQUEST);
      const assertion = expect(promise).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2SendRetry, payload));
      await assertion;
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("maps a command.completed rejection for sendRetry to FscpV2BridgeError", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendRetry(RETRY_REQUEST);
    native.emit(completed(1, "rejected", FFI_STATUS.fscpError, "retry failed"));
    const error = await promise.catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "rejected",
      ffiStatus: FFI_STATUS.fscpError,
      errorCode: FFI_STATUS.fscpError,
    });
  });

  it("maps the identity-rebind completion code to the FFI status", async () => {
    expect(FFI_STATUS.identityRebind).toBe(-12);
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.receiveDm(RECEIVE_REQUEST);
    native.emit(completed(1, "rejected", FFI_STATUS.identityRebind, "D54 identity rebind"));
    const error = await promise.catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "rejected",
      ffiStatus: FFI_STATUS.identityRebind,
      errorCode: FFI_STATUS.identityRebind,
    });
  });

  it("tracks the pending set", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    expect(commands.pendingCount()).toBe(0);
    const first = commands.sendDm(SEND_REQUEST);
    const second = commands.receiveDm(RECEIVE_REQUEST);
    expect(commands.pendingCount()).toBe(2);

    native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(1)));
    await expect(first).resolves.toEqual(sentDto(1));
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2Received, receivedDto(2)));
    await expect(second).resolves.toEqual(receivedDto(2));
    expect(commands.pendingCount()).toBe(0);
  });

  it("maps an unsupported kind to unsupported_kind without a pending", async () => {
    const native = fakeNative();
    native.command = () => FFI_STATUS.unsupportedKind;
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const error = await commands.ensureMaterial(MATERIAL_REQUEST).catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "unsupported_kind",
      ffiStatus: FFI_STATUS.unsupportedKind,
      errorCode: null,
    });
    expect(commands.pendingCount()).toBe(0);
  });

  it("maps any other refusal to rejected with the FFI status", async () => {
    const native = fakeNative();
    native.command = () => FFI_STATUS.backpressure;
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    await expect(commands.sendDm(SEND_REQUEST)).rejects.toMatchObject({
      code: "rejected",
      ffiStatus: FFI_STATUS.backpressure,
      errorCode: null,
    });
    expect(commands.pendingCount()).toBe(0);
  });

  it("maps a submission throw to rejected", async () => {
    const native = fakeNative();
    native.command = () => {
      throw new Error("library is gone");
    };
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    await expect(commands.sendDm(SEND_REQUEST)).rejects.toMatchObject({
      code: "rejected",
      ffiStatus: null,
      errorCode: null,
    });
  });

  it("keeps waiting when command.completed arrives before the result event", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendDm(SEND_REQUEST);
    let settled = false;
    void promise.then(() => {
      settled = true;
    });

    native.emit(completed(1, "ok"));
    await Promise.resolve();
    await Promise.resolve();
    expect(settled).toBe(false);
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(1)));
    await expect(promise).resolves.toEqual(sentDto(1));
  });

  it("rejects with the completion codes when command.completed is rejected", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendDm(SEND_REQUEST);
    const assertion = expect(promise).rejects.toMatchObject({
      code: "rejected",
      ffiStatus: FFI_STATUS.fscpError,
      errorCode: FFI_STATUS.fscpError,
    });
    native.emit(completed(1, "rejected", FFI_STATUS.fscpError, "v2 store failed"));
    await assertion;
    expect(commands.pendingCount()).toBe(0);
  });

  it("maps a command.completed rejection for deviceBundles to FscpV2BridgeError", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.deviceBundles(BUNDLES_REQUEST);
    native.emit(completed(1, "rejected", FFI_STATUS.fscpError, "bundle read failed"));
    const error = await promise.catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "rejected",
      ffiStatus: FFI_STATUS.fscpError,
      errorCode: FFI_STATUS.fscpError,
    });
    expect(commands.pendingCount()).toBe(0);
  });

  it("rejects as cancelled when command.completed reports cancellation", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendDm(SEND_REQUEST);
    const assertion = expect(promise).rejects.toMatchObject({
      code: "cancelled",
      ffiStatus: null,
      errorCode: null,
    });
    native.emit(completed(1, "cancelled"));
    await assertion;
    expect(commands.pendingCount()).toBe(0);
  });

  it("ignores a late command.completed after the result resolved", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendDm(SEND_REQUEST);
    native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(1)));
    await expect(promise).resolves.toEqual(sentDto(1));

    expect(() =>
      native.emit(completed(1, "rejected", FFI_STATUS.fscpError, "late")),
    ).not.toThrow();
    await Promise.resolve();
    expect(commands.pendingCount()).toBe(0);
  });

  it("correlates signDeviceApproval by request id and hands over the payload", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const approval = commands.signDeviceApproval(SIGN_APPROVAL_REQUEST);

    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2SignDeviceApproval,
        requestId: 1,
        payload: JSON.stringify(SIGN_APPROVAL_REQUEST),
      },
    ]);
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2DeviceApproval, deviceApprovalDto(1)));

    await expect(approval).resolves.toEqual(deviceApprovalDto(1));
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("rejects a device-approval payload with a blank approver or signature", async () => {
    const badPayloads: readonly unknown[] = [
      { ...deviceApprovalDto(1), approvingDeviceUuid: "" },
      { ...deviceApprovalDto(1), approvingDeviceUuid: "   " },
      { ...deviceApprovalDto(1), approvalSignatureBase64Url: "" },
      { ...deviceApprovalDto(1), approvalMlDsa65SignatureBase64Url: 42 },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const approval = commands.signDeviceApproval(SIGN_APPROVAL_REQUEST);
      const sent = commands.sendDm(SEND_REQUEST);
      let sentSettled = false;
      void sent.then(() => {
        sentSettled = true;
      });

      const assertion = expect(approval).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2DeviceApproval, payload));
      await assertion;

      await Promise.resolve();
      expect(sentSettled).toBe(false);
      expect(commands.pendingCount()).toBe(1);

      native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(2)));
      await expect(sent).resolves.toEqual(sentDto(2));
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("correlates applyD2dEnvelope by request id and serializes the exact request", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const applied = commands.applyD2dEnvelope(APPLY_D2D_REQUEST);

    expect(COMMAND_KIND.fscpV2ApplyD2dEnvelope).toBe(22);
    expect(EVENT_KIND.fscpV2D2dApplied).toBe(19);
    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2ApplyD2dEnvelope,
        requestId: 1,
        payload: JSON.stringify(APPLY_D2D_REQUEST),
      },
    ]);
    expect(JSON.parse(String(native.commands[0].payload))).toEqual(APPLY_D2D_REQUEST);
    expect(Object.keys(JSON.parse(String(native.commands[0].payload)) as Record<string, unknown>)).toEqual([
      "ownerUserUuid",
      "recoveryRequestId",
      "sourceDeviceUuid",
      "expiresAtUnixSeconds",
      "envelope",
      "sourceBundle",
    ]);
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2D2dApplied, d2dAppliedDto(1)));

    await expect(applied).resolves.toEqual(d2dAppliedDto(1));
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("rejects malformed d2d-applied payloads without settling other pendings", async () => {
    const badPayloads: readonly unknown[] = [
      { ...d2dAppliedDto(1), recoveryRequestId: "" },
      { ...d2dAppliedDto(1), recoveryRequestId: "   " },
      { ...d2dAppliedDto(1), recoveryRequestId: null },
      { ...d2dAppliedDto(1), recoveryRequestId: 42 },
      { ...d2dAppliedDto(1), epochsApplied: -1 },
      { ...d2dAppliedDto(1), epochsApplied: 1.5 },
      { ...d2dAppliedDto(1), epochsApplied: Number.MAX_SAFE_INTEGER + 1 },
      { ...d2dAppliedDto(1), epochsApplied: "3" },
      { ...d2dAppliedDto(1), epochsApplied: null },
      { ...d2dAppliedDto(1), requestId: 999 },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const applied = commands.applyD2dEnvelope(APPLY_D2D_REQUEST);
      const sent = commands.sendDm(SEND_REQUEST);
      let sentSettled = false;
      void sent.then(() => {
        sentSettled = true;
      });

      const assertion = expect(applied).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2D2dApplied, payload));
      await assertion;

      await Promise.resolve();
      expect(sentSettled).toBe(false);
      expect(commands.pendingCount()).toBe(1);

      native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(2)));
      await expect(sent).resolves.toEqual(sentDto(2));
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("maps a command.completed rejection for applyD2dEnvelope to FscpV2BridgeError", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.applyD2dEnvelope(APPLY_D2D_REQUEST);
    native.emit(completed(1, "rejected", FFI_STATUS.fscpError, "d2d apply failed"));
    const error = await promise.catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "rejected",
      ffiStatus: FFI_STATUS.fscpError,
      errorCode: FFI_STATUS.fscpError,
    });
    expect(commands.pendingCount()).toBe(0);
  });

  it("maps an unsupported kind for applyD2dEnvelope to unsupported_kind without a pending", async () => {
    const native = fakeNative();
    native.command = () => FFI_STATUS.unsupportedKind;
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const error = await commands
      .applyD2dEnvelope(APPLY_D2D_REQUEST)
      .catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "unsupported_kind",
      ffiStatus: FFI_STATUS.unsupportedKind,
      errorCode: null,
    });
    expect(commands.pendingCount()).toBe(0);
  });

  it("times out applyD2dEnvelope and asks the core to cancel", async () => {
    const native = fakeNative();
    const cancel = vi.spyOn(native, "cancel");
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge, { timeoutMs: 5 });

    await expect(commands.applyD2dEnvelope(APPLY_D2D_REQUEST)).rejects.toMatchObject({
      code: "timeout",
    });
    expect(cancel).toHaveBeenCalledWith(1);
    expect(commands.pendingCount()).toBe(0);
  });

  it("rejects as malformed when a result event carries a foreign request id", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendDm(SEND_REQUEST);
    const assertion = expect(promise).rejects.toMatchObject({ code: "malformed" });
    native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(999)));
    await assertion;
    expect(commands.pendingCount()).toBe(0);
  });

  it("rejects as malformed when the result event kind does not match the command", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendDm(SEND_REQUEST);
    const assertion = expect(promise).rejects.toMatchObject({ code: "malformed" });
    native.emit(frame(EVENT_KIND.fscpV2Session, sessionDto(1)));
    await assertion;
  });

  it("rejects as malformed when a result payload does not match its DTO", async () => {
    const cases: readonly {
      kind: number;
      payload: unknown;
      run: (commands: FscpV2Commands) => Promise<unknown>;
    }[] = [
      {
        kind: EVENT_KIND.fscpV2MaterialState,
        payload: {
          deviceKeyId: "d",
          deviceUuid: "d",
          hasMaterial: "yes",
          keyEpochId: "e",
          ownerUserUuid: "o",
          requestId: 1,
        },
        run: (commands) => commands.ensureMaterial(MATERIAL_REQUEST),
      },
      {
        kind: EVENT_KIND.fscpV2Session,
        payload: { handshake: "not-an-object", requestId: 1, sessionId: "s" },
        run: (commands) => commands.establishOutbound(OUTBOUND_REQUEST),
      },
      {
        kind: EVENT_KIND.fscpV2Sent,
        payload: { messageUuid: "m", requestId: 1, wire: 42 },
        run: (commands) => commands.sendDm(SEND_REQUEST),
      },
      {
        kind: EVENT_KIND.fscpV2Received,
        payload: { outcome: "exploded", plaintextJson: null, rejection: null, requestId: 1 },
        run: (commands) => commands.receiveDm(RECEIVE_REQUEST),
      },
      {
        kind: EVENT_KIND.fscpV2Sent,
        payload: { messageUuid: "m", wire: "fscp2:w" },
        run: (commands) => commands.sendDm(SEND_REQUEST),
      },
    ];

    for (const testCase of cases) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);
      const promise = testCase.run(commands);
      const assertion = expect(promise).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(testCase.kind, testCase.payload));
      await assertion;
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("rejects malformed device-bundle payloads without settling other pendings", async () => {
    const badPayloads: readonly unknown[] = [
      { activeBundle: {}, pendingBundle: null, requestId: 1 },
      { activeBundle: {}, pendingBundle: [], requestId: 1 },
      { activeBundle: "bundle", pendingBundle: {}, requestId: 1 },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const bundles = commands.deviceBundles(BUNDLES_REQUEST);
      const sent = commands.sendDm(SEND_REQUEST);
      let sentSettled = false;
      void sent.then(() => {
        sentSettled = true;
      });

      const assertion = expect(bundles).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2Bundles, payload));
      await assertion;

      await Promise.resolve();
      expect(sentSettled).toBe(false);
      expect(commands.pendingCount()).toBe(1);

      native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(2)));
      await expect(sent).resolves.toEqual(sentDto(2));
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("does not resolve another pending with a mismatched result", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const first = commands.sendDm(SEND_REQUEST);
    const second = commands.sendDm(SEND_REQUEST);
    let firstSettled = false;
    void first.then(() => {
      firstSettled = true;
    });

    native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(2)));
    await expect(second).resolves.toEqual(sentDto(2));
    await Promise.resolve();
    expect(firstSettled).toBe(false);
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(1)));
    await expect(first).resolves.toEqual(sentDto(1));
  });

  it("resolves a rejected inbound verdict as a normal DTO", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const payload = {
      identityVerdict: null,
      outcome: "rejected",
      plaintextJson: null,
      rejection: "unknown-version",
      requestId: 1,
      senderIdentity: null,
    };
    const promise = commands.receiveDm(RECEIVE_REQUEST);
    native.emit(frame(EVENT_KIND.fscpV2Received, payload));

    await expect(promise).resolves.toEqual(payload);
  });

  it("resolves an opened v8 inbound verdict with the verified sender identity", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const payload = {
      identityVerdict: "bound",
      outcome: "opened",
      plaintextJson: "{\"text\":\"hi\"}",
      rejection: null,
      requestId: 1,
      senderIdentity: {
        ed25519PublicKeyBase64Url: "ed-public",
        keyEpochId: "epoch-1",
        mlDsa65PublicKeyBase64Url: "ml-dsa-public",
        userUuid: "sender-1",
      },
    };
    const promise = commands.receiveDm(RECEIVE_REQUEST);
    native.emit(frame(EVENT_KIND.fscpV2Received, payload));

    await expect(promise).resolves.toEqual(payload);
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("accepts a null sender identity and identity verdict", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const payload = {
      identityVerdict: null,
      outcome: "dropped",
      plaintextJson: null,
      rejection: null,
      requestId: 1,
      senderIdentity: null,
    };
    const promise = commands.receiveDm(RECEIVE_REQUEST);
    native.emit(frame(EVENT_KIND.fscpV2Received, payload));

    await expect(promise).resolves.toEqual(payload);
  });

  it("rejects v8 inbound payloads with a bad identity verdict or sender identity", async () => {
    const identity = {
      ed25519PublicKeyBase64Url: "ed-public",
      keyEpochId: "epoch-1",
      mlDsa65PublicKeyBase64Url: "ml-dsa-public",
      userUuid: "sender-1",
    };
    const base = {
      outcome: "opened",
      plaintextJson: "{\"text\":\"hi\"}",
      rejection: null,
      requestId: 1,
    };
    const badPayloads: readonly unknown[] = [
      { ...base, identityVerdict: "rebound", senderIdentity: identity },
      { ...base, identityVerdict: 1, senderIdentity: identity },
      { ...base, identityVerdict: "bound", senderIdentity: "identity" },
      { ...base, identityVerdict: "bound", senderIdentity: [] },
      { ...base, identityVerdict: "bound", senderIdentity: { ...identity, userUuid: 7 } },
      { ...base, identityVerdict: "bound", senderIdentity: { ...identity, keyEpochId: "" } },
      {
        ...base,
        identityVerdict: "bound",
        senderIdentity: {
          ed25519PublicKeyBase64Url: "ed-public",
          keyEpochId: "epoch-1",
          mlDsa65PublicKeyBase64Url: "ml-dsa-public",
        },
      },
      { ...base, identityVerdict: "bound" },
      { ...base, senderIdentity: identity },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const promise = commands.receiveDm(RECEIVE_REQUEST);
      const assertion = expect(promise).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2Received, payload));
      await assertion;
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("resolves a receive-preview opened verdict with the verified sender identity", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const payload = {
      identityVerdict: "firstContact",
      outcome: "opened",
      plaintextJson: "{\"text\":\"hi\"}",
      rejection: null,
      requestId: 1,
      senderIdentity: {
        ed25519PublicKeyBase64Url: "ed-public",
        keyEpochId: "epoch-1",
        mlDsa65PublicKeyBase64Url: "ml-dsa-public",
        userUuid: "sender-1",
      },
    };
    const promise = commands.receiveDmPreview(RECEIVE_REQUEST);
    native.emit(frame(EVENT_KIND.fscpV2ReceivedPreview, payload));

    await expect(promise).resolves.toEqual(payload);
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("rejects malformed receive-preview payloads with the strict received validator", async () => {
    const badPayloads: readonly unknown[] = [
      {
        identityVerdict: null,
        outcome: "exploded",
        plaintextJson: null,
        rejection: null,
        requestId: 1,
        senderIdentity: null,
      },
      {
        identityVerdict: null,
        outcome: "opened",
        plaintextJson: 7,
        rejection: null,
        requestId: 1,
        senderIdentity: null,
      },
      { outcome: "opened", plaintextJson: null, rejection: null, requestId: 1, senderIdentity: null },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const promise = commands.receiveDmPreview(RECEIVE_REQUEST);
      const assertion = expect(promise).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2ReceivedPreview, payload));
      await assertion;
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("times out and asks the core to cancel", async () => {
    const native = fakeNative();
    const cancel = vi.spyOn(native, "cancel");
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge, { timeoutMs: 5 });

    await expect(commands.sendDm(SEND_REQUEST)).rejects.toMatchObject({ code: "timeout" });
    expect(cancel).toHaveBeenCalledWith(1);
    expect(commands.pendingCount()).toBe(0);
  });

  it("cancels a pending command explicitly", async () => {
    const native = fakeNative();
    const cancel = vi.spyOn(native, "cancel");
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendDm(SEND_REQUEST);
    const assertion = expect(promise).rejects.toMatchObject({ code: "cancelled" });
    commands.cancel(1);
    await assertion;

    expect(cancel).toHaveBeenCalledWith(1);
    expect(commands.pendingCount()).toBe(0);

    expect(() => commands.cancel(99)).not.toThrow();
    expect(cancel).toHaveBeenCalledWith(99);
  });

  it("disposes pending commands and drops the subscription", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const first = commands.ensureMaterial(MATERIAL_REQUEST);
    const second = commands.sendDm(SEND_REQUEST);
    const firstAssertion = expect(first).rejects.toMatchObject({ code: "cancelled" });
    const secondAssertion = expect(second).rejects.toMatchObject({ code: "cancelled" });

    expect(commands.pendingCount()).toBe(2);

    commands.dispose();

    await firstAssertion;
    await secondAssertion;
    expect(commands.pendingCount()).toBe(0);
    expect(native.listenerCount()).toBe(0);
    expect(native.unsubscribe).toHaveBeenCalledWith(8);

    expect(() => commands.dispose()).not.toThrow();
    expect(commands.pendingCount()).toBe(0);
  });

  it("rejects a command issued after dispose", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    commands.dispose();

    await expect(commands.sendDm(SEND_REQUEST)).rejects.toMatchObject({ code: "cancelled" });
    expect(native.commands).toEqual([]);
  });

  it("refuses a non-positive or non-numeric timeout before subscribing", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);

    for (const timeoutMs of [0, -1, Number.NaN, Number.POSITIVE_INFINITY]) {
      expect(() => createFscpV2Commands(bridge, { timeoutMs })).toThrow(RangeError);
    }
    expect(native.listenerCount()).toBe(0);
  });
});
