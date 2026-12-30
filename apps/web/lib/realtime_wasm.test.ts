import assert from "node:assert/strict";
import { describe, test } from "node:test";
import {
  connectSignalsStreamAuto,
  connectSignalsStreamWasm,
  isRealtimeWasmEnabled,
  parseWasmAttemptOutcome,
  type SignalsCoreWasm,
} from "@/lib/realtime_wasm";
import type { ConnectSignalsStreamOptions } from "@flora/client-core/signals";

/** Let queued microtasks and `setImmediate` work run (mocked `setTimeout` stays frozen). */
async function flush(): Promise<void> {
  for (let i = 0; i < 8; i += 1) {
    await new Promise<void>((resolve) => setImmediate(resolve));
  }
}

function scriptedCore(
  events: Array<[string, string]>,
  outcome: string,
  calls: string[] = [],
): SignalsCoreWasm {
  return {
    setBaseUrl: (baseUrl) => {
      calls.push(`base:${baseUrl ?? ""}`);
    },
    setAuthorization: (authorization) => {
      calls.push(`auth:${authorization ?? ""}`);
    },
    runAttempt: async (onEvent) => {
      calls.push("attempt");
      for (const [name, data] of events) onEvent(name, data);
      return outcome;
    },
  };
}

describe("isRealtimeWasmEnabled", () => {
  test("only the literal 1 turns the wasm transport on", () => {
    assert.equal(isRealtimeWasmEnabled("1"), true);
    assert.equal(isRealtimeWasmEnabled("0"), false);
    assert.equal(isRealtimeWasmEnabled("true"), false);
    assert.equal(isRealtimeWasmEnabled(undefined), false);
  });
});

describe("parseWasmAttemptOutcome", () => {
  test("reads a reconnect outcome", () => {
    assert.deepEqual(
      parseWasmAttemptOutcome('{"kind":"reconnect","attempt":2,"afterMs":750,"resync":true}'),
      { kind: "reconnect", attempt: 2, afterMs: 750, resync: true },
    );
  });

  test("reads a fatal outcome", () => {
    assert.deepEqual(parseWasmAttemptOutcome('{"kind":"fatal","class":"permanent"}'), {
      kind: "fatal",
      class: "permanent",
    });
  });

  test("treats an unrecognised kind as unknown", () => {
    assert.deepEqual(parseWasmAttemptOutcome('{"kind":"resync_now"}'), { kind: "unknown" });
  });

  test("rejects malformed or wrongly typed payloads", () => {
    assert.equal(parseWasmAttemptOutcome("not json"), null);
    assert.equal(parseWasmAttemptOutcome("[]"), null);
    assert.equal(parseWasmAttemptOutcome('{"kind":"reconnect","attempt":"2"}'), null);
    assert.equal(parseWasmAttemptOutcome('{"kind":"fatal","class":7}'), null);
  });
});

describe("connectSignalsStreamWasm", () => {
  test("delivers raw events through the shared parsers and reschedules the outcome delay", async (t) => {
    t.mock.timers.enable({ apis: ["setTimeout"] });

    const calls: string[] = [];
    const seen: string[] = [];
    const open = t.mock.fn();
    const options: ConnectSignalsStreamOptions = {
      onOpen: open,
      onConnected: (signal) => seen.push(`connected:${signal.connectionId}`),
      onRead: (signal) => seen.push(`read:${signal.conversationUuid}/${signal.readerUserUuid}`),
      onError: () => seen.push("error"),
    };

    const handle = connectSignalsStreamWasm(options, {
      getAuthorization: async () => "Bearer token",
      loadCore: async () =>
        scriptedCore(
          [
            ["connected", '{"connectionId":"c1"}'],
            ["read", '{"conversationUuid":"conv","readerUserUuid":"reader"}'],
          ],
          '{"kind":"reconnect","attempt":2,"afterMs":750,"resync":true}',
          calls,
        ),
    });

    await flush();
    assert.deepEqual(seen, ["connected:c1", "read:conv/reader"]);
    assert.equal(open.mock.callCount(), 1, "onOpen fires once per attempt");
    assert.deepEqual(calls, ["base:", "auth:Bearer token", "attempt"]);

    t.mock.timers.tick(750);
    await flush();
    assert.equal(calls.filter((call) => call === "attempt").length, 2, "delayed by afterMs");

    handle.close();
  });

  test("reports a fatal outcome but keeps the reconnect loop alive (TS parity)", async (t) => {
    t.mock.timers.enable({ apis: ["setTimeout"] });
    const errors: unknown[] = [];
    const calls: string[] = [];

    const handle = connectSignalsStreamWasm(
      { onError: (error) => errors.push(error) },
      {
        loadCore: async () => scriptedCore([], '{"kind":"fatal","class":"permanent"}', calls),
      },
    );

    await flush();
    assert.equal(calls.filter((call) => call === "attempt").length, 1);
    assert.equal(errors.length, 1);
    assert.match(String(errors[0]), /permanent/);

    t.mock.timers.tick(1_000);
    await flush();
    assert.equal(calls.filter((call) => call === "attempt").length, 2, "retries with backoff");

    handle.close();
  });

  test("reports a missing artifact once and does not start an attempt", async () => {
    let unavailable = 0;

    const handle = connectSignalsStreamWasm({}, {
      loadCore: async () => null,
      onUnavailable: () => {
        unavailable += 1;
      },
    });

    await flush();
    assert.equal(unavailable, 1);
    handle.close();
  });

  test("close() before the artifact loads leaves no attempt behind", async () => {
    let attempts = 0;
    let release: (core: SignalsCoreWasm | null) => void = () => undefined;
    const pending = new Promise<SignalsCoreWasm | null>((resolve) => {
      release = resolve;
    });

    const handle = connectSignalsStreamWasm({}, {
      loadCore: () => pending,
    });
    handle.close();
    release({
      setBaseUrl: () => undefined,
      setAuthorization: () => undefined,
      runAttempt: async () => {
        attempts += 1;
        return '{"kind":"reconnect","attempt":2,"afterMs":10,"resync":false}';
      },
    });
    await flush();
    assert.equal(attempts, 0, "a closed handle never opens a stream");
    assert.equal(handle.connected, false);
  });
});

describe("connectSignalsStreamAuto", () => {
  const originalFlag = process.env.NEXT_PUBLIC_FLORA_REALTIME_WASM;

  function restoreFlag(): void {
    if (originalFlag === undefined) delete process.env.NEXT_PUBLIC_FLORA_REALTIME_WASM;
    else process.env.NEXT_PUBLIC_FLORA_REALTIME_WASM = originalFlag;
  }

  test("falls back to the legacy stream when the artifact is missing", async () => {
    process.env.NEXT_PUBLIC_FLORA_REALTIME_WASM = "1";
    try {
      let fallbacks = 0;
      const handle = connectSignalsStreamAuto(
        { enabled: () => true, onError: () => undefined },
        {
          loadCore: async () => null,
          onFallback: () => {
            fallbacks += 1;
          },
        },
      );
      await flush();
      assert.equal(fallbacks, 1);
      handle.close();
    } finally {
      restoreFlag();
    }
  });

  test("does not touch the wasm loader when the flag is off", async () => {
    delete process.env.NEXT_PUBLIC_FLORA_REALTIME_WASM;
    let loads = 0;
    const handle = connectSignalsStreamAuto(
      { enabled: () => false },
      {
        loadCore: async () => {
          loads += 1;
          return null;
        },
      },
    );
    await flush();
    assert.equal(loads, 0, "legacy path wins without the flag");
    handle.close();
  });
});
