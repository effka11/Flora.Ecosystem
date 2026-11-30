import { describe, expect, it, vi } from "vitest";

import {
  ALL_EVENTS_MASK,
  COMMAND_KIND,
  EVENT_KIND,
  FFI_ABI_VERSION,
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
    expect(ALL_EVENTS_MASK).toBe(0x1ff);
    expect(eventMask(0)).toBe(0);
    expect(eventMask(EVENT_KIND.fscpMaterial + 1)).toBe(0);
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
    const bridge = createFloraClientFfiBridge(native);

    const ping = bridge.command(COMMAND_KIND.bridgePing);
    const snapshot = bridge.command(COMMAND_KIND.stateSnapshot, { kinds: ["session.state"] });

    expect(ping.requestId).toBe(1);
    expect(snapshot.requestId).toBe(2);
    expect(native.commands).toEqual([
      { kind: COMMAND_KIND.bridgePing, requestId: 1, payload: null },
      {
        kind: COMMAND_KIND.stateSnapshot,
        requestId: 2,
        payload: JSON.stringify({ kinds: ["session.state"] }),
      },
    ]);
  });

  it("sends the handshake as the published snake_case envelope", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);

    bridge.handshake("ui-2026.11.30+build.1");

    expect(native.commands[0]).toEqual({
      kind: COMMAND_KIND.bridgeHandshake,
      requestId: 1,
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

describe("a build without the native module", () => {
  it("fails every call with the reason and keeps dispose harmless", () => {
    const bridge = createUnavailableFloraClientFfiBridge("no dev build");

    expect(() => bridge.abiVersion()).toThrow(/flora-client-ffi is unavailable: no dev build/);
    expect(() => bridge.subscribe()).toThrow(/no dev build/);
    expect(() => bridge.setTransportHandler(null)).toThrow(/no dev build/);
    expect(bridge.dispose()).toBeUndefined();
  });
});
