import assert from "node:assert/strict";
import test from "node:test";
import { acquireV2StepUp } from "./v2_step_up.js";
import { clearV2StepUp, peekV2StepUp } from "./v2_step_up_store.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const TOKEN = "step-up-token-canary";

test("acquireV2StepUp records a successful token in memory and returns a 2FA challenge unchanged", async () => {
  clearV2StepUp();
  const ok = await acquireV2StepUp(OWNER, "pw", undefined, {
    requestStepUp: async () => ({ stepUpToken: TOKEN, expiresInSeconds: 300 }),
  });
  assert.deepEqual(ok, { stepUpToken: TOKEN, expiresInSeconds: 300 });
  assert.equal(peekV2StepUp(OWNER), TOKEN);

  clearV2StepUp();
  const challenge = await acquireV2StepUp(OWNER, "pw", "000000", {
    requestStepUp: async () => ({ requiresTwoFactor: true, error: "need code" }),
  });
  assert.deepEqual(challenge, { requiresTwoFactor: true, error: "need code" });
  assert.equal(peekV2StepUp(OWNER), null);
});
