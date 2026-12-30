import assert from "node:assert/strict";
import test from "node:test";
import {
  clearV2StepUp,
  peekV2StepUp,
  recordV2StepUp,
  V2_STEP_UP_SAFETY_MARGIN_MS,
} from "./v2_step_up_store.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const OTHER = "22222222-2222-4222-8222-222222222222";

test("records and peeks a token normalized by owner", () => {
  clearV2StepUp();
  recordV2StepUp(`  ${OWNER.toUpperCase()}  `, "token-a", 300);
  assert.equal(peekV2StepUp(OWNER), "token-a");
  assert.equal(peekV2StepUp(OTHER), null);
  clearV2StepUp();
});

test("ignores blank owners/tokens and non-positive TTLs", () => {
  clearV2StepUp();
  recordV2StepUp("", "token", 300);
  recordV2StepUp(OWNER, "   ", 300);
  recordV2StepUp(OWNER, "token", 0);
  recordV2StepUp(OWNER, "token", -5);
  recordV2StepUp(OWNER, "token", Number.NaN);
  assert.equal(peekV2StepUp(OWNER), null);
  clearV2StepUp();
});

test("a token expires with the safety margin and is then dropped", () => {
  clearV2StepUp();
  const realNow = Date.now;
  let now = 1_000_000;
  Date.now = () => now;
  try {
    recordV2StepUp(OWNER, "token", 10);
    now += 10_000 - V2_STEP_UP_SAFETY_MARGIN_MS - 1;
    assert.equal(peekV2StepUp(OWNER), "token");
    now += 1;
    assert.equal(peekV2StepUp(OWNER), null);
    now -= 1;
    assert.equal(peekV2StepUp(OWNER), null, "an expired token stays dropped");
  } finally {
    Date.now = realNow;
    clearV2StepUp();
  }
});

test("clearV2StepUp removes one owner or every owner", () => {
  clearV2StepUp();
  recordV2StepUp(OWNER, "token-a", 300);
  recordV2StepUp(OTHER, "token-b", 300);
  clearV2StepUp(OWNER);
  assert.equal(peekV2StepUp(OWNER), null);
  assert.equal(peekV2StepUp(OTHER), "token-b");
  clearV2StepUp();
  assert.equal(peekV2StepUp(OTHER), null);
});
