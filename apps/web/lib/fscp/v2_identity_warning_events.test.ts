import assert from "node:assert/strict";
import test from "node:test";

import type { FscpV2IdentityWarning } from "./v2_facade.js";
import {
  emitV2IdentityWarning,
  subscribeV2IdentityWarnings,
} from "./v2_identity_warning_events.js";

const OWNER = "owner-11111111-1111-4111-8111-111111111111";
const OTHER = "owner-22222222-2222-4222-8222-222222222222";

function warning(
  kind: "firstContact" | "rebind",
  peerUserUuid = "peer-11111111-1111-4111-8111-111111111111",
): FscpV2IdentityWarning {
  return {
    peerUserUuid,
    senderDeviceUuid: `device-${kind}`,
    kind,
  };
}

test("subscribeV2IdentityWarnings delivers owner warnings until unsubscribe", () => {
  const received: FscpV2IdentityWarning[] = [];
  const unsubscribe = subscribeV2IdentityWarnings(OWNER, (entry) => received.push(entry));

  const first = warning("firstContact");
  emitV2IdentityWarning(OWNER, first);
  assert.deepEqual(received, [first]);

  unsubscribe();
  emitV2IdentityWarning(OWNER, warning("rebind"));
  assert.deepEqual(received, [first]);
});

test("unsubscribe is idempotent and never removes a later registration of the same listener", () => {
  let calls = 0;
  const listener = () => {
    calls += 1;
  };

  const firstUnsubscribe = subscribeV2IdentityWarnings(OWNER, listener);
  firstUnsubscribe();
  firstUnsubscribe();

  const secondUnsubscribe = subscribeV2IdentityWarnings(OWNER, listener);
  firstUnsubscribe();
  emitV2IdentityWarning(OWNER, warning("firstContact"));
  assert.equal(calls, 1);

  secondUnsubscribe();
  emitV2IdentityWarning(OWNER, warning("rebind"));
  assert.equal(calls, 1);
});

test("owner is normalized and listeners are isolated per owner", () => {
  const mine: FscpV2IdentityWarning[] = [];
  const theirs: FscpV2IdentityWarning[] = [];
  const unsubscribeMine = subscribeV2IdentityWarnings(` ${OWNER.toUpperCase()} `, (entry) =>
    mine.push(entry),
  );
  const unsubscribeTheirs = subscribeV2IdentityWarnings(OTHER, (entry) => theirs.push(entry));

  const first = warning("firstContact");
  emitV2IdentityWarning(OWNER.toUpperCase(), first);
  assert.deepEqual(mine, [first]);
  assert.deepEqual(theirs, []);

  const second = warning("rebind");
  emitV2IdentityWarning(OTHER, second);
  assert.deepEqual(mine, [first]);
  assert.deepEqual(theirs, [second]);

  unsubscribeMine();
  unsubscribeTheirs();
});

test("a blank owner subscribes and emits nothing", () => {
  const received: FscpV2IdentityWarning[] = [];
  const unsubscribe = subscribeV2IdentityWarnings("   ", (entry) => received.push(entry));

  emitV2IdentityWarning("", warning("firstContact"));
  emitV2IdentityWarning("   ", warning("rebind"));
  assert.deepEqual(received, []);

  unsubscribe();
});

test("one throwing listener does not block the remaining listeners", () => {
  const received: FscpV2IdentityWarning[] = [];
  const unsubscribeThrow = subscribeV2IdentityWarnings(OWNER, () => {
    throw new Error("listener boom");
  });
  const unsubscribeOk = subscribeV2IdentityWarnings(OWNER, (entry) => received.push(entry));

  assert.doesNotThrow(() => emitV2IdentityWarning(OWNER, warning("firstContact")));
  assert.equal(received.length, 1);

  unsubscribeThrow();
  unsubscribeOk();
});
