import assert from "node:assert/strict";
import test from "node:test";
import { acquireV2StepUp, postV2AutoApproveConsent } from "./v2_auto_approve_consent.js";
import { clearV2StepUp, peekV2StepUp } from "./v2_step_up_store.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const EPOCH = "22222222-2222-4222-8222-222222222222";
const DEVICE = "33333333-3333-4333-8333-333333333333";
const TOKEN = "step-up-token-canary";

type RecordedCall = Readonly<{
  path: string;
  method: string | undefined;
  body: unknown;
}>;

function recordingFetch(respond: (call: RecordedCall) => Response | Promise<Response>) {
  const calls: RecordedCall[] = [];
  const fetchImpl = async (path: string, init?: RequestInit) => {
    const rawBody = typeof init?.body === "string" ? init.body : null;
    const call = {
      path,
      method: init?.method,
      body: rawBody === null ? null : (JSON.parse(rawBody) as unknown),
    };
    calls.push(call);
    return respond(call);
  };
  return { fetchImpl, calls };
}

test("postV2AutoApproveConsent POSTs only the step-up token to the encoded path", async () => {
  const { fetchImpl, calls } = recordingFetch(() => new Response(null, { status: 204 }));

  const result = await postV2AutoApproveConsent(
    { keyEpochId: " epoch/1 ", deviceUuid: " device/1 ", stepUpToken: TOKEN },
    fetchImpl,
  );

  assert.deepEqual(result, { ok: true });
  assert.equal(calls.length, 1);
  assert.equal(
    calls[0]?.path,
    `/api/messaging/e2e/epochs/${encodeURIComponent("epoch/1")}` +
      `/devices/${encodeURIComponent("device/1")}/auto-approve-consent`,
  );
  assert.equal(calls[0]?.method, "POST");
  assert.deepEqual(calls[0]?.body, { stepUpToken: TOKEN });
});

test("postV2AutoApproveConsent maps refusals to status and code", async () => {
  const { fetchImpl } = recordingFetch(() =>
    Response.json({ code: "messaging.e2e.epochs.step_up_required" }, { status: 403 }),
  );

  const result = await postV2AutoApproveConsent(
    { keyEpochId: EPOCH, deviceUuid: DEVICE, stepUpToken: TOKEN },
    fetchImpl,
  );

  assert.deepEqual(result, {
    ok: false,
    status: 403,
    code: "messaging.e2e.epochs.step_up_required",
  });
});

test("postV2AutoApproveConsent returns null code for a non-json refusal", async () => {
  const { fetchImpl } = recordingFetch(() => new Response("gateway", { status: 502 }));

  const result = await postV2AutoApproveConsent(
    { keyEpochId: EPOCH, deviceUuid: DEVICE, stepUpToken: TOKEN },
    fetchImpl,
  );

  assert.deepEqual(result, { ok: false, status: 502, code: null });
});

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
