import assert from "node:assert/strict";
import test from "node:test";
import {
  requestV2BootstrapGate,
  subscribeV2BootstrapGate,
} from "./v2_bootstrap_trigger.js";

test("notifies every subscriber once per request", () => {
  const calls: string[] = [];
  const offFirst = subscribeV2BootstrapGate(() => calls.push("first"));
  const offSecond = subscribeV2BootstrapGate(() => calls.push("second"));
  try {
    requestV2BootstrapGate();

    assert.deepEqual(calls, ["first", "second"]);

    requestV2BootstrapGate();

    assert.deepEqual(calls, ["first", "second", "first", "second"]);
  } finally {
    offFirst();
    offSecond();
  }
});

test("unsubscribing stops notifications and is idempotent", () => {
  const calls: string[] = [];
  const off = subscribeV2BootstrapGate(() => calls.push("hit"));

  off();
  off();
  requestV2BootstrapGate();

  assert.deepEqual(calls, []);
});

test("a throwing listener does not block the others", () => {
  const calls: string[] = [];
  const offThrowing = subscribeV2BootstrapGate(() => {
    throw new Error("listener exploded");
  });
  const offRecording = subscribeV2BootstrapGate(() => calls.push("recorded"));
  try {
    assert.doesNotThrow(() => requestV2BootstrapGate());
    assert.deepEqual(calls, ["recorded"]);
  } finally {
    offThrowing();
    offRecording();
  }
});

test("an empty listener set is a no-op", () => {
  const off = subscribeV2BootstrapGate(() => {
    throw new Error("should not be called");
  });
  off();

  assert.doesNotThrow(() => requestV2BootstrapGate());
});
