import { describe, expect, it, vi } from "vitest";

import {
  ALL_EVENTS_MASK,
  COMMAND_KIND,
  EVENT_KIND,
  FFI_ABI_VERSION,
  FFI_MAX_PAYLOAD,
  FFI_STATUS,
  asFfiStatus,
  createFloraClientFfiBridge,
  createUnavailableFloraClientFfiBridge,
  decodeBridgeEvent,
  eventMask,
} from "./bridge";
import type {
  BridgeTransportRequestDto,
  BridgeTransportResponseDto,
  CommandResultDto,
  FloraClientFfiFrame,
  FloraClientFfiNativeModule,
  FscpV2ApplyD2dEnvelopeRequest,
  FscpV2BootstrapEpochRequest,
  FscpV2BootstrapOutcomeDto,
  FscpV2D2dAppliedDto,
  FscpV2D2dEnvelopeBuiltDto,
  FscpV2D2dTargetPreparedDto,
  FscpV2DeviceApprovalDto,
  FscpV2DeviceBundlesDto,
  FscpV2DeviceBundlesRequest,
  FscpV2EstablishOutboundRequest,
  FscpV2MaterialStateDto,
  FscpV2PrepareD2dTargetRequest,
  FscpV2ReceivedDto,
  FscpV2SafetyNumberDto,
  FscpV2SafetyNumberRequest,
  FscpV2SendD2dRecoveryRequest,
  FscpV2SendRetryDto,
  FscpV2SendRetryRequest,
  FscpV2SentDto,
  FscpV2SessionDto,
  FscpV2SignDeviceApprovalRequest,
} from "./bridge";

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
    addListener: (event: "onFfiEvent", listener: (payload: { events: FloraClientFfiFrame[] }) => void) => {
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
  return { kind, generation: 3, payloadVersion: 1, payload: JSON.stringify(payload) };
}

async function flush(): Promise<void> {
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
}

describe("the published ABI numbering", () => {
  it("keeps the mask bit of every event kind", () => {
    expect(eventMask(EVENT_KIND.bridgeReady)).toBe(1);
    expect(eventMask(EVENT_KIND.transportRequest)).toBe(1 << 5);
    expect(eventMask(EVENT_KIND.fscpMaterial)).toBe(1 << 8);
    expect(eventMask(EVENT_KIND.fscpV2MaterialState)).toBe(1 << 9);
    expect(eventMask(EVENT_KIND.fscpV2Session)).toBe(1 << 10);
    expect(eventMask(EVENT_KIND.fscpV2Sent)).toBe(1 << 11);
    expect(eventMask(EVENT_KIND.fscpV2Received)).toBe(1 << 12);
    expect(eventMask(EVENT_KIND.fscpV2Bundles)).toBe(1 << 13);
    expect(eventMask(EVENT_KIND.fscpV2SafetyNumber)).toBe(1 << 14);
    expect(eventMask(EVENT_KIND.fscpV2SendRetry)).toBe(1 << 15);
    expect(eventMask(EVENT_KIND.fscpV2DeviceApproval)).toBe(1 << 16);
    expect(eventMask(EVENT_KIND.fscpV2ReceivedPreview)).toBe(1 << 17);
    expect(eventMask(EVENT_KIND.fscpV2D2dApplied)).toBe(1 << 18);
    expect(eventMask(EVENT_KIND.fscpV2BootstrapOutcome)).toBe(1 << 19);
    expect(eventMask(EVENT_KIND.fscpV2D2dTargetPrepared)).toBe(1 << 20);
    expect(eventMask(EVENT_KIND.fscpV2D2dEnvelopeBuilt)).toBe(1 << 21);
    expect(ALL_EVENTS_MASK).toBe(0xffffff);
    expect(FFI_MAX_PAYLOAD).toBe(256 * 1024);
    expect(eventMask(0)).toBe(0);
    expect(eventMask(EVENT_KIND.fscpV2DeviceProof + 1)).toBe(0);
  });

  it("refuses an unknown native status code instead of returning undefined", () => {
    expect(asFfiStatus(FFI_STATUS.backpressure)).toBe(-9);
    expect(() => asFfiStatus(-100)).toThrow(/unknown FFI status/);
  });
});

describe("the wrapper over a fake native module", () => {
  it("publishes the ABI version and subscribes with the requested mask", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);

    expect(bridge.abiVersion()).toBe(FFI_ABI_VERSION);
    const subscriptionId = bridge.subscribe([EVENT_KIND.transportRequest, EVENT_KIND.sessionState]);

    expect(subscriptionId).toBe(8);
    expect(native.listenerCount()).toBe(1);
    bridge.unsubscribe(subscriptionId);
    expect(native.listenerCount()).toBe(0);
    expect(native.unsubscribe).toHaveBeenCalledWith(subscriptionId);
  });

  it("subscribes to every kind by default and refuses an empty mask", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const subscribe = vi.spyOn(native, "subscribe");

    bridge.subscribe();

    expect(subscribe).toHaveBeenCalledWith(ALL_EVENTS_MASK);
    expect(() => bridge.subscribe([])).toThrow(/empty subscription mask/);
  });

  it("drops the listener when the native subscription fails", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    native.subscribe = () => {
      throw new Error("library is gone");
    };

    expect(() => bridge.subscribe([EVENT_KIND.sessionState])).toThrow(/library is gone/);
    expect(native.listenerCount()).toBe(0);

    native.subscribe = () => 0;
    expect(() => bridge.subscribe([EVENT_KIND.sessionState])).toThrow(/refused the subscription/);
    expect(native.listenerCount()).toBe(0);
  });

  it("allocates request ids monotonically and serializes the payload", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native, { now: () => 1_000 });

    const ping = bridge.command(COMMAND_KIND.bridgePing);
    const snapshot = bridge.command(COMMAND_KIND.stateSnapshot, { kinds: ["session.state"] });

    expect(ping.requestId).toBe(1_000_000);
    expect(snapshot.requestId).toBe(1_000_001);
    expect(native.commands).toEqual([
      { kind: COMMAND_KIND.bridgePing, requestId: 1_000_000, payload: null },
      {
        kind: COMMAND_KIND.stateSnapshot,
        requestId: 1_000_001,
        payload: JSON.stringify({ kinds: ["session.state"] }),
      },
    ]);
  });

  it("keeps request ids disjoint across a recreated bridge", () => {
    const first = createFloraClientFfiBridge(fakeNative(), { now: () => 1_700_000_000_000 });
    const second = createFloraClientFfiBridge(fakeNative(), { now: () => 1_700_000_000_001 });

    const firstId = first.command(COMMAND_KIND.bridgePing).requestId;
    const firstLastId = first.command(COMMAND_KIND.stateSnapshot).requestId;
    const secondId = second.command(COMMAND_KIND.bridgePing).requestId;

    expect(Number.isSafeInteger(firstId)).toBe(true);
    expect(Number.isSafeInteger(firstLastId)).toBe(true);
    expect(Number.isSafeInteger(secondId)).toBe(true);
    expect(firstLastId).toBeGreaterThan(firstId);
    expect(secondId).toBeGreaterThan(firstLastId);
  });

  it("sends the handshake as the published snake_case envelope", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native, { now: () => 1_000 });

    bridge.handshake("ui-2026.11.30+build.1");

    expect(native.commands[0]).toEqual({
      kind: COMMAND_KIND.bridgeHandshake,
      requestId: 1_000_000,
      payload: JSON.stringify({
        bridge_abi_version: FFI_ABI_VERSION,
        ui_build_id: "ui-2026.11.30+build.1",
      }),
    });
  });

  it("passes cancel through with the published status codes", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);

    expect(bridge.cancel(42)).toBe(FFI_STATUS.ok);
  });

  it("validates frames drained by hand", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);

    expect(bridge.pollEvents()).toEqual([]);
    native.pollEvents = () => [{ kind: 0, generation: 0, payloadVersion: 1, payload: "" }];
    expect(() => bridge.pollEvents()).toThrow(/malformed event frame/);
  });

  it("delivers frames to listeners and decodes the contract DTO", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const seen: FloraClientFfiFrame[] = [];
    bridge.onEvent((value) => {
      seen.push(value);
    });
    bridge.subscribe([EVENT_KIND.sessionState]);

    const state = {
      status: "authenticated",
      expiresAtMs: 1_764_500_000_000,
      requiresProfileCompletion: false,
      twoFactorEnabled: true,
      challengeError: null,
    };
    native.emit(frame(EVENT_KIND.sessionState, state));

    expect(seen).toHaveLength(1);
    const decoded = decodeBridgeEvent({ ...seen[0], kind: EVENT_KIND.sessionState });
    expect(decoded.expiresAtMs).toBe(1_764_500_000_000);
    expect(decoded.status).toBe("authenticated");
  });

  it("drops a malformed frame instead of handing it to a listener", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const seen: FloraClientFfiFrame[] = [];
    bridge.onEvent((value) => {
      seen.push(value);
    });
    bridge.subscribe([EVENT_KIND.commandCompleted]);

    native.emit({ kind: 99, generation: 1, payloadVersion: 1, payload: "{}" });

    expect(seen).toEqual([]);
  });
});

describe("the host transport seam", () => {
  const request: BridgeTransportRequestDto = {
    transportId: 11,
    operation: "userAgreementKey",
    subject: "8b1c2d3e-4f50-4a6b-8c9d-0e1f2a3b4c5d",
    body: null,
    method: null,
    pathAndQuery: null,
    deviceProof: null,
  };

  it("asks the handler and answers with the request transportId", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const handler = vi.fn(async (): Promise<BridgeTransportResponseDto> => ({
      transportId: 999,
      outcome: "ok",
      status: 200,
      body: "{\"kty\":\"EC\"}",
    }));
    bridge.setTransportHandler(handler);
    bridge.subscribe([EVENT_KIND.transportRequest]);

    native.emit(frame(EVENT_KIND.transportRequest, request));
    await flush();

    expect(handler).toHaveBeenCalledWith(request);
    expect(native.commands).toHaveLength(1);
    const answer = JSON.parse(String(native.commands[0].payload)) as BridgeTransportResponseDto;
    expect(native.commands[0].kind).toBe(COMMAND_KIND.transportResponse);
    expect(answer).toEqual({
      transportId: 11,
      outcome: "ok",
      status: 200,
      body: "{\"kty\":\"EC\"}",
    });
  });

  it("answers a timeout when no host transport is configured", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    bridge.subscribe([EVENT_KIND.transportRequest]);

    native.emit(frame(EVENT_KIND.transportRequest, request));
    await flush();

    expect(JSON.parse(String(native.commands[0].payload))).toEqual({
      transportId: 11,
      outcome: "timeout",
      status: null,
      body: null,
    });
  });

  it("answers protocol when the handler throws", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    bridge.setTransportHandler(() => {
      throw new Error("network down");
    });
    bridge.subscribe([EVENT_KIND.transportRequest]);

    native.emit(frame(EVENT_KIND.transportRequest, request));
    await flush();

    expect(JSON.parse(String(native.commands[0].payload))).toEqual({
      transportId: 11,
      outcome: "protocol",
      status: null,
      body: null,
    });
  });

  it("never sends an ok response without a valid status", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    bridge.setTransportHandler(() => ({ transportId: 11, outcome: "ok", status: null, body: "x" }));
    bridge.subscribe([EVENT_KIND.transportRequest]);

    native.emit(frame(EVENT_KIND.transportRequest, request));
    await flush();

    expect(JSON.parse(String(native.commands[0].payload))).toEqual({
      transportId: 11,
      outcome: "protocol",
      status: null,
      body: null,
    });
  });

  it("ignores a transport request it cannot correlate", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const handler = vi.fn(() => null);
    bridge.setTransportHandler(handler);
    bridge.subscribe([EVENT_KIND.transportRequest]);

    native.emit({ kind: EVENT_KIND.transportRequest, generation: 1, payloadVersion: 1, payload: "{oops" });
    await flush();

    expect(handler).not.toHaveBeenCalled();
    expect(native.commands).toEqual([]);
  });

  it("hands the v14 device proof fields to the handler", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const handler = vi.fn(async (): Promise<BridgeTransportResponseDto> => ({
      transportId: 12,
      outcome: "ok",
      status: 201,
      body: "{}",
    }));
    bridge.setTransportHandler(handler);
    bridge.subscribe([EVENT_KIND.transportRequest]);
    const proofRequest: BridgeTransportRequestDto = {
      transportId: 12,
      operation: "postEpochs",
      subject: null,
      body: "{\"epoch\":1}",
      method: "POST",
      pathAndQuery: "/api/messaging/e2e/epochs",
      deviceProof: "{\"deviceUuid\":\"d1\"}",
    };

    native.emit(frame(EVENT_KIND.transportRequest, proofRequest));
    await flush();

    expect(handler).toHaveBeenCalledWith(proofRequest);
  });

  it("ignores a transport request without the v14 proof fields", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const handler = vi.fn(() => null);
    bridge.setTransportHandler(handler);
    bridge.subscribe([EVENT_KIND.transportRequest]);

    native.emit(
      frame(EVENT_KIND.transportRequest, {
        transportId: 11,
        operation: "postEpochs",
        subject: null,
        body: null,
      }),
    );
    await flush();

    expect(handler).not.toHaveBeenCalled();
    expect(native.commands).toEqual([]);
  });
});

describe("the completion contract", () => {
  it("keeps the command result fields of the published DTO", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const results: CommandResultDto[] = [];
    bridge.onEvent((value) => {
      if (value.kind === EVENT_KIND.commandCompleted) {
        results.push(decodeBridgeEvent({ ...value, kind: EVENT_KIND.commandCompleted }));
      }
    });
    bridge.subscribe([EVENT_KIND.commandCompleted]);

    native.emit(
      frame(EVENT_KIND.commandCompleted, {
        requestId: 5,
        status: "rejected",
        errorCode: FFI_STATUS.backpressure,
        error: "queue is full",
      }),
    );

    expect(results).toEqual([
      { requestId: 5, status: "rejected", errorCode: FFI_STATUS.backpressure, error: "queue is full" },
    ]);
  });

  it("unsubscribes listeners and the native subscription on dispose", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const subscriptionId = bridge.subscribe([EVENT_KIND.sessionState]);

    bridge.dispose();

    expect(native.listenerCount()).toBe(0);
    expect(native.unsubscribe).toHaveBeenCalledWith(subscriptionId);
  });
});

describe("the FCS-2 directed-session surface (bridge schema v4)", () => {
  it("pins the v2 event and command kinds to the ABI numbering", () => {
    expect(EVENT_KIND.fscpV2MaterialState).toBe(10);
    expect(EVENT_KIND.fscpV2Session).toBe(11);
    expect(EVENT_KIND.fscpV2Sent).toBe(12);
    expect(EVENT_KIND.fscpV2Received).toBe(13);
    expect(COMMAND_KIND.fscpV2MaterialEnsure).toBe(12);
    expect(COMMAND_KIND.fscpV2EstablishOutbound).toBe(13);
    expect(COMMAND_KIND.fscpV2EstablishInbound).toBe(14);
    expect(COMMAND_KIND.fscpV2SendDm).toBe(15);
    expect(COMMAND_KIND.fscpV2ReceiveDm).toBe(16);
  });

  it("subscribes to the v2 received event with its own mask bit", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const subscribe = vi.spyOn(native, "subscribe");

    bridge.subscribe([EVENT_KIND.fscpV2Received]);

    expect(subscribe).toHaveBeenCalledWith(1 << 12);
  });

  it("accepts every v2 frame kind up to the ABI bound and rejects the next one", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const seen: FloraClientFfiFrame[] = [];
    bridge.onEvent((value) => {
      seen.push(value);
    });
    bridge.subscribe([EVENT_KIND.fscpV2Bundles, EVENT_KIND.fscpV2SendRetry]);

    const bundles: FscpV2DeviceBundlesDto = {
      activeBundle: { deviceKeyId: "active-device-key" },
      pendingBundle: { deviceKeyId: "pending-device-key" },
      requestId: 9,
    };
    native.emit(frame(EVENT_KIND.fscpV2Bundles, bundles));
    native.emit(frame(EVENT_KIND.fscpV2SendRetry, {}));
    native.emit(frame(EVENT_KIND.fscpV2DeviceProof + 1, {}));

    expect(seen.map((value) => value.kind)).toEqual([
      EVENT_KIND.fscpV2Bundles,
      EVENT_KIND.fscpV2SendRetry,
    ]);

    native.pollEvents = () => [frame(EVENT_KIND.fscpV2DeviceProof + 1, {})];
    expect(() => bridge.pollEvents()).toThrow(/malformed event frame/);
  });

  it("decodes every v2 result event into its contract DTO", () => {
    const material: FscpV2MaterialStateDto = {
      deviceKeyId: "device-key",
      deviceUuid: "device",
      hasMaterial: true,
      keyEpochId: "epoch",
      ownerUserUuid: "owner",
      requestId: 3,
    };
    const session: FscpV2SessionDto = { handshake: null, requestId: 4, sessionId: "session" };
    const sent: FscpV2SentDto = { messageUuid: "message", requestId: 5, wire: "fscp2:wire" };
    const received: FscpV2ReceivedDto = {
      identityVerdict: null,
      outcome: "rejected",
      plaintextJson: null,
      rejection: "unknown-version",
      requestId: 6,
      senderIdentity: null,
    };

    const decode = <K extends 10 | 11 | 12 | 13>(kind: K, payload: unknown) =>
      decodeBridgeEvent({ ...frame(kind, payload), kind });

    expect(decode(EVENT_KIND.fscpV2MaterialState, material)).toEqual(material);
    expect(decode(EVENT_KIND.fscpV2Session, session)).toEqual(session);
    expect(decode(EVENT_KIND.fscpV2Sent, sent)).toEqual(sent);
    expect(decode(EVENT_KIND.fscpV2Received, received)).toEqual(received);
  });

  it("serializes a v2 command payload and keeps the null fields in the JSON", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const request: FscpV2EstablishOutboundRequest = {
      ownerUserUuid: "owner",
      recipientDeviceBundleJson: "{\"bundle\":true}",
      recipientOneTimePreKeyId: null,
    };

    bridge.command(COMMAND_KIND.fscpV2EstablishOutbound, request);

    expect(native.commands[0].kind).toBe(COMMAND_KIND.fscpV2EstablishOutbound);
    expect(native.commands[0].payload).toBe(JSON.stringify(request));
    expect(JSON.parse(String(native.commands[0].payload))).toHaveProperty(
      "recipientOneTimePreKeyId",
      null,
    );
  });
});

describe("the device-bundle read surface (bridge schema v5)", () => {
  it("pins the bundles event and deviceBundles command to the ABI numbering", () => {
    expect(EVENT_KIND.fscpV2Bundles).toBe(14);
    expect(COMMAND_KIND.fscpV2DeviceBundles).toBe(17);
    expect(eventMask(EVENT_KIND.fscpV2Bundles)).toBe(1 << 13);
    expect(eventMask(EVENT_KIND.fscpV2Bundles) & ALL_EVENTS_MASK).toBe(1 << 13);
    expect(eventMask(EVENT_KIND.fscpV2DeviceProof + 1)).toBe(0);
  });

  it("decodes the bundles event with both public bundles preserved", () => {
    const bundles: FscpV2DeviceBundlesDto = {
      activeBundle: {
        bundleRevision: 2,
        deviceKeyId: "active-device-key",
        signatures: [{ keyId: "root", value: "sig" }],
      },
      pendingBundle: { deviceKeyId: "pending-device-key" },
      requestId: 11,
    };

    const decoded = decodeBridgeEvent({
      ...frame(EVENT_KIND.fscpV2Bundles, bundles),
      kind: EVENT_KIND.fscpV2Bundles,
    });

    expect(decoded).toEqual(bundles);
    expect(decoded.pendingBundle).toEqual(bundles.pendingBundle);
    expect(decoded.activeBundle).toEqual(bundles.activeBundle);
  });

  it("serializes the deviceBundles command with ownerUserUuid as its only field", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const request: FscpV2DeviceBundlesRequest = { ownerUserUuid: "owner-1" };

    bridge.command(COMMAND_KIND.fscpV2DeviceBundles, request);

    expect(native.commands[0].kind).toBe(COMMAND_KIND.fscpV2DeviceBundles);
    expect(native.commands[0].payload).toBe(JSON.stringify(request));
    expect(JSON.parse(String(native.commands[0].payload))).toEqual({ ownerUserUuid: "owner-1" });
  });
});

describe("the safety-number and send-retry surface (bridge schema v6)", () => {
  it("pins the v6 event and command kinds to the ABI numbering", () => {
    expect(EVENT_KIND.fscpV2SafetyNumber).toBe(15);
    expect(EVENT_KIND.fscpV2SendRetry).toBe(16);
    expect(COMMAND_KIND.fscpV2SafetyNumber).toBe(18);
    expect(COMMAND_KIND.fscpV2SendRetry).toBe(19);
  });

  it("maps event 16 to mask bit 15 and refuses the next undefined kind", () => {
    expect(eventMask(EVENT_KIND.fscpV2SafetyNumber)).toBe(1 << 14);
    expect(eventMask(EVENT_KIND.fscpV2SendRetry)).toBe(1 << 15);
    expect(eventMask(EVENT_KIND.fscpV2SafetyNumber) & ALL_EVENTS_MASK).toBe(1 << 14);
    expect(eventMask(EVENT_KIND.fscpV2SendRetry) & ALL_EVENTS_MASK).toBe(1 << 15);
    expect(eventMask(EVENT_KIND.fscpV2DeviceProof + 1)).toBe(0);

    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const seen: FloraClientFfiFrame[] = [];
    bridge.onEvent((value) => {
      seen.push(value);
    });
    bridge.subscribe([EVENT_KIND.fscpV2SendRetry]);

    native.emit(frame(EVENT_KIND.fscpV2SendRetry, {}));
    native.emit(frame(EVENT_KIND.fscpV2DeviceProof + 1, {}));

    expect(seen.map((value) => value.kind)).toEqual([EVENT_KIND.fscpV2SendRetry]);
  });

  it("decodes the safety-number and send-retry events into their contract DTOs", () => {
    const safety: FscpV2SafetyNumberDto = {
      requestId: 31,
      safetyNumber: "0123456789abcdef".repeat(8),
    };
    const retry: FscpV2SendRetryDto = {
      action: "retryPersistedWire",
      code: null,
      messageUuid: "message-1",
      newMessageUuid: null,
      requestId: 32,
      wire: "fscp2:stored-wire",
    };

    const decode = <K extends 15 | 16>(kind: K, payload: unknown) =>
      decodeBridgeEvent({ ...frame(kind, payload), kind });

    expect(decode(EVENT_KIND.fscpV2SafetyNumber, safety)).toEqual(safety);
    expect(decode(EVENT_KIND.fscpV2SendRetry, retry)).toEqual(retry);
  });

  it("serializes both v6 commands with their exact fields", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native, { now: () => 1_000 });
    const safetyRequest: FscpV2SafetyNumberRequest = {
      conversationUuid: "conversation-1",
      first: {
        ed25519PublicKeyBase64Url: "ed-1",
        keyEpochId: "epoch-1",
        mlDsa65PublicKeyBase64Url: "ml-1",
        userUuid: "user-1",
      },
      second: {
        ed25519PublicKeyBase64Url: "ed-2",
        keyEpochId: "epoch-2",
        mlDsa65PublicKeyBase64Url: "ml-2",
        userUuid: "user-2",
      },
    };
    const retryRequest: FscpV2SendRetryRequest = {
      messageUuid: "message-1",
      outcome: "transportFailure",
      ownerUserUuid: "owner-1",
      regeneratedMessageUuid: "message-2",
    };

    bridge.command(COMMAND_KIND.fscpV2SafetyNumber, safetyRequest);
    bridge.command(COMMAND_KIND.fscpV2SendRetry, retryRequest);

    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2SafetyNumber,
        requestId: 1_000_000,
        payload: JSON.stringify(safetyRequest),
      },
      {
        kind: COMMAND_KIND.fscpV2SendRetry,
        requestId: 1_000_001,
        payload: JSON.stringify(retryRequest),
      },
    ]);
    expect(JSON.parse(String(native.commands[0].payload))).toEqual(safetyRequest);
    expect(JSON.parse(String(native.commands[1].payload))).toEqual(retryRequest);
  });
});

describe("the device-approval surface (bridge schema v7)", () => {
  it("pins the device-approval event and command to the ABI numbering", () => {
    expect(EVENT_KIND.fscpV2DeviceApproval).toBe(17);
    expect(COMMAND_KIND.fscpV2SignDeviceApproval).toBe(20);
    expect(eventMask(EVENT_KIND.fscpV2DeviceApproval)).toBe(1 << 16);
    expect(eventMask(EVENT_KIND.fscpV2DeviceApproval) & ALL_EVENTS_MASK).toBe(1 << 16);
    expect(ALL_EVENTS_MASK).toBe(0xffffff);
    expect(eventMask(EVENT_KIND.fscpV2DeviceProof + 1)).toBe(0);
  });

  it("decodes the device-approval event into its contract DTO", () => {
    const approval: FscpV2DeviceApprovalDto = {
      requestId: 41,
      approvingDeviceUuid: "approver-device",
      approvalSignatureBase64Url: "ed25519-signature",
      approvalMlDsa65SignatureBase64Url: "ml-dsa-65-signature",
    };

    const decoded = decodeBridgeEvent({
      ...frame(EVENT_KIND.fscpV2DeviceApproval, approval),
      kind: EVENT_KIND.fscpV2DeviceApproval,
    });

    expect(decoded).toEqual(approval);
  });

  it("serializes the signDeviceApproval command with its exact fields", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native, { now: () => 1_000 });
    const request: FscpV2SignDeviceApprovalRequest = {
      ownerUserUuid: "owner-1",
      approvingDeviceUuid: "approver-device",
      approvingDeviceStatus: "active",
      keyEpochId: "epoch-1",
      newDeviceUuid: "new-device",
      newDeviceKeyId: "new-device-key",
      newDeviceSigningEd25519PublicKeyBase64Url: "ed-public",
      newDeviceSigningMlDsa65PublicKeyBase64Url: "ml-dsa-public",
    };

    bridge.command(COMMAND_KIND.fscpV2SignDeviceApproval, request);

    expect(native.commands[0]).toEqual({
      kind: COMMAND_KIND.fscpV2SignDeviceApproval,
      requestId: 1_000_000,
      payload: JSON.stringify(request),
    });
    expect(JSON.parse(String(native.commands[0].payload))).toEqual(request);
  });
});

describe("the receive-preview surface (bridge schema v8, additive kinds)", () => {
  it("pins the preview event and command to the ABI numbering", () => {
    expect(EVENT_KIND.fscpV2ReceivedPreview).toBe(18);
    expect(COMMAND_KIND.fscpV2ReceiveDmPreview).toBe(21);
    expect(eventMask(EVENT_KIND.fscpV2ReceivedPreview)).toBe(1 << 17);
    expect(eventMask(EVENT_KIND.fscpV2ReceivedPreview) & ALL_EVENTS_MASK).toBe(1 << 17);
    expect(ALL_EVENTS_MASK).toBe(0xffffff);
    expect(eventMask(EVENT_KIND.fscpV2DeviceProof + 1)).toBe(0);
  });

  it("subscribes to every kind by default, including the preview kind", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const subscribe = vi.spyOn(native, "subscribe");

    bridge.subscribe();

    expect(subscribe).toHaveBeenCalledWith(ALL_EVENTS_MASK);
    expect(ALL_EVENTS_MASK & (1 << 17)).toBe(1 << 17);
  });

  it("decodes the preview event into the v8 received DTO", () => {
    const received: FscpV2ReceivedDto = {
      identityVerdict: "firstContact",
      outcome: "opened",
      plaintextJson: "{\"text\":\"hi\"}",
      rejection: null,
      requestId: 12,
      senderIdentity: {
        ed25519PublicKeyBase64Url: "ed-public",
        keyEpochId: "epoch-1",
        mlDsa65PublicKeyBase64Url: "ml-dsa-public",
        userUuid: "sender-1",
      },
    };

    const decoded = decodeBridgeEvent({
      ...frame(EVENT_KIND.fscpV2ReceivedPreview, received),
      kind: EVENT_KIND.fscpV2ReceivedPreview,
    });

    expect(decoded).toEqual(received);
  });

  it("accepts a preview frame and rejects the next undefined kind", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const seen: FloraClientFfiFrame[] = [];
    bridge.onEvent((value) => {
      seen.push(value);
    });
    bridge.subscribe([EVENT_KIND.fscpV2ReceivedPreview]);

    native.emit(frame(EVENT_KIND.fscpV2ReceivedPreview, {}));
    native.emit(frame(EVENT_KIND.fscpV2DeviceProof + 1, {}));

    expect(seen.map((value) => value.kind)).toEqual([EVENT_KIND.fscpV2ReceivedPreview]);

    native.pollEvents = () => [frame(EVENT_KIND.fscpV2DeviceProof + 1, {})];
    expect(() => bridge.pollEvents()).toThrow(/malformed event frame/);
  });
});

describe("the D2D recovery surface (bridge schema v9, additive kinds)", () => {
  it("pins the d2d-applied event and applyD2dEnvelope command to the ABI numbering", () => {
    expect(EVENT_KIND.fscpV2D2dApplied).toBe(19);
    expect(COMMAND_KIND.fscpV2ApplyD2dEnvelope).toBe(22);
    expect(eventMask(EVENT_KIND.fscpV2D2dApplied)).toBe(1 << 18);
    expect(eventMask(EVENT_KIND.fscpV2D2dApplied) & ALL_EVENTS_MASK).toBe(1 << 18);
    expect(ALL_EVENTS_MASK).toBe(0xffffff);
    expect(eventMask(EVENT_KIND.fscpV2BootstrapOutcome)).toBe(1 << 19);
    expect(Object.values(EVENT_KIND)).not.toContain(EVENT_KIND.fscpV2DeviceProof + 1);
    expect(Object.values(COMMAND_KIND)).not.toContain(COMMAND_KIND.fscpV2SignDeviceProof + 1);
  });

  it("decodes the d2d-applied event into its contract DTO", () => {
    const applied: FscpV2D2dAppliedDto = {
      requestId: 43,
      recoveryRequestId: "recovery-request-1",
      epochsApplied: 3,
    };

    const decoded = decodeBridgeEvent({
      ...frame(EVENT_KIND.fscpV2D2dApplied, applied),
      kind: EVENT_KIND.fscpV2D2dApplied,
    });

    expect(decoded).toEqual(applied);
  });

  it("serializes the applyD2dEnvelope command with its exact six fields", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native, { now: () => 1_000 });
    const request: FscpV2ApplyD2dEnvelopeRequest = {
      ownerUserUuid: "owner-1",
      recoveryRequestId: "recovery-request-1",
      sourceDeviceUuid: "source-device-1",
      expiresAtUnixSeconds: 1_796_552_430,
      envelope: { version: 2, recoveryRequestId: "recovery-request-1" },
      sourceBundle: { bundleRevision: 2, deviceKeyId: "source-device-key" },
    };

    bridge.command(COMMAND_KIND.fscpV2ApplyD2dEnvelope, request);

    expect(native.commands[0]).toEqual({
      kind: COMMAND_KIND.fscpV2ApplyD2dEnvelope,
      requestId: 1_000_000,
      payload: JSON.stringify(request),
    });
    expect(JSON.parse(String(native.commands[0].payload))).toEqual(request);
    expect(Object.keys(request)).toHaveLength(6);
  });

  it("accepts a d2d-applied frame and rejects the next undefined event kind", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const seen: FloraClientFfiFrame[] = [];
    bridge.onEvent((value) => {
      seen.push(value);
    });
    bridge.subscribe([EVENT_KIND.fscpV2D2dApplied]);

    native.emit(frame(EVENT_KIND.fscpV2D2dApplied, {}));
    native.emit(frame(EVENT_KIND.fscpV2DeviceProof + 1, {}));

    expect(seen.map((value) => value.kind)).toEqual([EVENT_KIND.fscpV2D2dApplied]);

    native.pollEvents = () => [frame(EVENT_KIND.fscpV2DeviceProof + 1, {})];
    expect(() => bridge.pollEvents()).toThrow(/malformed event frame/);
  });
});

describe("the first-epoch bootstrap surface (bridge schema v10, additive kinds)", () => {
  it("pins the bootstrap-outcome event and bootstrapEpoch command to the ABI numbering", () => {
    expect(EVENT_KIND.fscpV2BootstrapOutcome).toBe(20);
    expect(COMMAND_KIND.fscpV2BootstrapEpoch).toBe(23);
    expect(eventMask(EVENT_KIND.fscpV2BootstrapOutcome)).toBe(1 << 19);
    expect(eventMask(EVENT_KIND.fscpV2BootstrapOutcome) & ALL_EVENTS_MASK).toBe(1 << 19);
    expect(ALL_EVENTS_MASK).toBe(0xffffff);
    expect(eventMask(EVENT_KIND.fscpV2DeviceProof + 1)).toBe(0);
    expect(Object.values(EVENT_KIND)).not.toContain(EVENT_KIND.fscpV2DeviceProof + 1);
    expect(Object.values(COMMAND_KIND)).not.toContain(COMMAND_KIND.fscpV2SignDeviceProof + 1);
  });

  it("decodes the bootstrap-outcome event into its contract DTO", () => {
    const bootstrapped: FscpV2BootstrapOutcomeDto = {
      requestId: 52,
      ownerUserUuid: "owner-1",
      status: "bootstrapped",
      newKeyEpochId: "epoch-new",
      code: null,
    };

    const decoded = decodeBridgeEvent({
      ...frame(EVENT_KIND.fscpV2BootstrapOutcome, bootstrapped),
      kind: EVENT_KIND.fscpV2BootstrapOutcome,
    });

    expect(decoded).toEqual(bootstrapped);
    const rejected: FscpV2BootstrapOutcomeDto = {
      requestId: 53,
      ownerUserUuid: "owner-1",
      status: "rejected",
      newKeyEpochId: null,
      code: "stepUpRequired",
    };
    expect(
      decodeBridgeEvent({
        ...frame(EVENT_KIND.fscpV2BootstrapOutcome, rejected),
        kind: EVENT_KIND.fscpV2BootstrapOutcome,
      }),
    ).toEqual(rejected);
  });

  it("serializes the bootstrapEpoch command with its exact ten public fields", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native, { now: () => 1_000 });
    const request: FscpV2BootstrapEpochRequest = {
      ownerUserUuid: "owner-1",
      deviceUuid: "device-1",
      newKeyEpochId: "epoch-new",
      idempotencyKey: "idem-1",
      uxConfirmationId: "ux-1",
      signedPreKeyId: "signed-pre-key-1",
      oneTimePreKeyIds: ["pre-key-1", "pre-key-2"],
      backupKeyId: "backup-1",
      createdAt: "2026-12-17T10:11:12.123Z",
      updatedAt: "2026-12-17T10:11:12.125Z",
    };

    bridge.command(COMMAND_KIND.fscpV2BootstrapEpoch, request);

    expect(native.commands[0]).toEqual({
      kind: COMMAND_KIND.fscpV2BootstrapEpoch,
      requestId: 1_000_000,
      payload: JSON.stringify(request),
    });
    expect(JSON.parse(String(native.commands[0].payload))).toEqual(request);
    expect(Object.keys(request)).toHaveLength(10);
    expect(String(native.commands[0].payload)).not.toContain("passphrase");
  });

  it("accepts a bootstrap-outcome frame and rejects the next undefined event kind", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const seen: FloraClientFfiFrame[] = [];
    bridge.onEvent((value) => {
      seen.push(value);
    });
    bridge.subscribe([EVENT_KIND.fscpV2BootstrapOutcome]);

    native.emit(frame(EVENT_KIND.fscpV2BootstrapOutcome, {}));
    native.emit(frame(EVENT_KIND.fscpV2DeviceProof + 1, {}));

    expect(seen.map((value) => value.kind)).toEqual([EVENT_KIND.fscpV2BootstrapOutcome]);

    native.pollEvents = () => [frame(EVENT_KIND.fscpV2DeviceProof + 1, {})];
    expect(() => bridge.pollEvents()).toThrow(/malformed event frame/);
  });
});

describe("the D2D recovery source surface (bridge schema v11, additive kinds)", () => {
  it("pins the prepared/envelope-built events and prepare/send commands to the ABI numbering", () => {
    expect(EVENT_KIND.fscpV2D2dTargetPrepared).toBe(21);
    expect(EVENT_KIND.fscpV2D2dEnvelopeBuilt).toBe(22);
    expect(COMMAND_KIND.fscpV2PrepareD2dTarget).toBe(24);
    expect(COMMAND_KIND.fscpV2SendD2dRecovery).toBe(25);
    expect(eventMask(EVENT_KIND.fscpV2D2dTargetPrepared)).toBe(1 << 20);
    expect(eventMask(EVENT_KIND.fscpV2D2dEnvelopeBuilt)).toBe(1 << 21);
    expect(eventMask(EVENT_KIND.fscpV2D2dTargetPrepared) & ALL_EVENTS_MASK).toBe(1 << 20);
    expect(eventMask(EVENT_KIND.fscpV2D2dEnvelopeBuilt) & ALL_EVENTS_MASK).toBe(1 << 21);
    expect(ALL_EVENTS_MASK).toBe(0xffffff);
    expect(eventMask(EVENT_KIND.fscpV2DeviceProof + 1)).toBe(0);
    expect(Object.values(EVENT_KIND)).not.toContain(EVENT_KIND.fscpV2DeviceProof + 1);
    expect(Object.values(COMMAND_KIND)).not.toContain(COMMAND_KIND.fscpV2SignDeviceProof + 1);
  });

  it("decodes the prepared target and built envelope events into their contract DTOs", () => {
    const prepared: FscpV2D2dTargetPreparedDto = {
      requestId: 61,
      deviceUuid: "5a6b7c8d-9e0f-4a1b-8c2d-3e4f5a6b7c8d",
      deviceKeyId: "6b7c8d9e-0f1a-4b2c-8d3e-4f5a6b7c8d9e",
      fingerprintHex: "0123456789abcdef".repeat(4),
    };
    const built: FscpV2D2dEnvelopeBuiltDto = {
      requestId: 62,
      recoveryRequestId: "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d",
      envelope: { version: 2, recoveryRequestId: "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d" },
    };
    expect(
      decodeBridgeEvent({
        ...frame(EVENT_KIND.fscpV2D2dTargetPrepared, prepared),
        kind: EVENT_KIND.fscpV2D2dTargetPrepared,
      }),
    ).toEqual(prepared);
    expect(
      decodeBridgeEvent({
        ...frame(EVENT_KIND.fscpV2D2dEnvelopeBuilt, built),
        kind: EVENT_KIND.fscpV2D2dEnvelopeBuilt,
      }),
    ).toEqual(built);
  });

  it("serializes prepareD2dTarget and sendD2dRecovery without the approval token", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native, { now: () => 1_000 });
    const target = {
      targetBundle: { deviceUuid: "target", deviceKeyId: "target-key" },
      targetStatus: "pending" as const,
      approveRecord: { approvingDeviceUuid: "approver" },
      approverBundle: { deviceUuid: "approver", deviceKeyId: "approver-key" },
      approverStatus: "active" as const,
    };
    const prepare: FscpV2PrepareD2dTargetRequest = {
      userUuid: "owner-1",
      keyEpochId: "epoch-1",
      targetDeviceUuid: "target",
      targetDeviceKeyId: "target-key",
      ...target,
    };
    const send: FscpV2SendD2dRecoveryRequest = {
      ownerUserUuid: "owner-1",
      ...prepare,
      recoveryRequestId: "recovery-request-1",
      confirmationHex: "0123456789abcdef".repeat(4),
    };

    bridge.command(COMMAND_KIND.fscpV2PrepareD2dTarget, prepare);
    bridge.command(COMMAND_KIND.fscpV2SendD2dRecovery, send);

    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2PrepareD2dTarget,
        requestId: 1_000_000,
        payload: JSON.stringify(prepare),
      },
      {
        kind: COMMAND_KIND.fscpV2SendD2dRecovery,
        requestId: 1_000_001,
        payload: JSON.stringify(send),
      },
    ]);
    expect(
      Object.keys(JSON.parse(String(native.commands[0].payload)) as Record<string, unknown>),
    ).toHaveLength(9);
    expect(
      Object.keys(JSON.parse(String(native.commands[1].payload)) as Record<string, unknown>),
    ).toHaveLength(12);
    expect(String(native.commands[1].payload)).not.toContain("trustedDeviceApprovalToken");
  });

  it("accepts the v11 frames and rejects the next undefined event kind", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const seen: FloraClientFfiFrame[] = [];
    bridge.onEvent((value) => {
      seen.push(value);
    });
    bridge.subscribe([EVENT_KIND.fscpV2D2dTargetPrepared, EVENT_KIND.fscpV2D2dEnvelopeBuilt]);

    native.emit(frame(EVENT_KIND.fscpV2D2dTargetPrepared, {}));
    native.emit(frame(EVENT_KIND.fscpV2D2dEnvelopeBuilt, {}));
    native.emit(frame(EVENT_KIND.fscpV2DeviceProof + 1, {}));

    expect(seen.map((value) => value.kind)).toEqual([
      EVENT_KIND.fscpV2D2dTargetPrepared,
      EVENT_KIND.fscpV2D2dEnvelopeBuilt,
    ]);

    native.pollEvents = () => [frame(EVENT_KIND.fscpV2DeviceProof + 1, {})];
    expect(() => bridge.pollEvents()).toThrow(/malformed event frame/);
  });
});

describe("the password-bound backup surface (bridge schema v12)", () => {
  it("pins event 23 and commands 26-28 and accepts the outcome frame", () => {
    expect(EVENT_KIND.fscpV2BackupOutcome).toBe(23);
    expect(eventMask(EVENT_KIND.fscpV2BackupOutcome)).toBe(1 << 22);
    expect(ALL_EVENTS_MASK).toBe(0xffffff);
    expect(COMMAND_KIND.fscpV2BootstrapEpochWithPassword).toBe(26);
    expect(COMMAND_KIND.fscpV2RestoreKeyBackup).toBe(27);
    expect(COMMAND_KIND.fscpV2RotateKeyBackupPassphrase).toBe(28);

    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const seen: FloraClientFfiFrame[] = [];
    bridge.onEvent((value) => {
      seen.push(value);
    });
    bridge.subscribe([EVENT_KIND.fscpV2BackupOutcome]);

    native.emit(
      frame(EVENT_KIND.fscpV2BackupOutcome, {
        requestId: 91,
        ownerUserUuid: "owner-1",
        status: "restored",
        epochsApplied: 2,
        backupRevision: null,
        code: null,
      }),
    );
    native.emit(frame(EVENT_KIND.fscpV2DeviceProof + 1, {}));

    expect(seen.map((value) => value.kind)).toEqual([EVENT_KIND.fscpV2BackupOutcome]);
  });
});

describe("the device-proof surface (bridge schema v13)", () => {
  it("pins event 24 and command 29 and accepts the proof frame", () => {
    expect(EVENT_KIND.fscpV2DeviceProof).toBe(24);
    expect(eventMask(EVENT_KIND.fscpV2DeviceProof)).toBe(1 << 23);
    expect(ALL_EVENTS_MASK).toBe(0xffffff);
    expect(COMMAND_KIND.fscpV2SignDeviceProof).toBe(29);
    expect(eventMask(EVENT_KIND.fscpV2DeviceProof + 1)).toBe(0);
    expect(Object.values(EVENT_KIND)).not.toContain(EVENT_KIND.fscpV2DeviceProof + 1);
    expect(Object.values(COMMAND_KIND)).not.toContain(COMMAND_KIND.fscpV2SignDeviceProof + 1);

    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const seen: FloraClientFfiFrame[] = [];
    bridge.onEvent((value) => {
      seen.push(value);
    });
    bridge.subscribe([EVENT_KIND.fscpV2DeviceProof]);

    native.emit(
      frame(EVENT_KIND.fscpV2DeviceProof, {
        requestId: 61,
        deviceUuid: "device-1",
        timestampUnixSeconds: 1_800_000_000,
        nonceBase64Url: "AAECAwQFBgcICQoLDA0ODw",
        ed25519SignatureBase64Url: "signature-ed25519",
        mlDsa65SignatureBase64Url: "signature-ml-dsa-65",
      }),
    );
    native.emit(frame(EVENT_KIND.fscpV2DeviceProof + 1, {}));

    expect(seen.map((value) => value.kind)).toEqual([EVENT_KIND.fscpV2DeviceProof]);
  });
});

describe("a build without the native module", () => {
  it("fails every call with the reason and keeps dispose harmless", () => {
    const bridge = createUnavailableFloraClientFfiBridge("no dev build");

    expect(() => bridge.abiVersion()).toThrow(/flora-client-ffi is unavailable: no dev build/);
    expect(() => bridge.subscribe()).toThrow(/no dev build/);
    expect(() => bridge.setTransportHandler(null)).toThrow(/no dev build/);
    expect(bridge.dispose()).toBeUndefined();
  });
});
