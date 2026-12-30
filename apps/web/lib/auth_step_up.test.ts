import assert from "node:assert/strict";
import test from "node:test";
import {
  ApiRequestError,
  apiRequestStepUp,
  isStepUpTwoFactorChallenge,
  type StepUpResult,
} from "./auth";

const STEP_UP_MALFORMED = "Некорректный ответ сервера при step-up (нет токена).";

type RecordedCall = { path: string; body: Record<string, unknown> };

function recordingPostJson(response: unknown) {
  const calls: RecordedCall[] = [];
  return {
    calls,
    postJson: async (path: string, body: Record<string, unknown>): Promise<unknown> => {
      calls.push({ path, body });
      return response;
    },
  };
}

function rejectingPostJson(error: unknown) {
  return async (): Promise<unknown> => {
    throw error;
  };
}

function assertMalformedStepUp(payload: unknown): Promise<void> {
  return assert.rejects(
    () => apiRequestStepUp("secret-password", undefined, { postJson: async () => payload }),
    (error: unknown) => {
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.status, 500);
      assert.equal(error.message, STEP_UP_MALFORMED);
      return true;
    },
  );
}

test("step-up posts the exact path and omits the 2FA key when no code is given", async () => {
  const { calls, postJson } = recordingPostJson({
    stepUpToken: "step-up-token",
    expiresInSeconds: 300,
  });

  const result = await apiRequestStepUp("correct horse battery staple", undefined, { postJson });

  assert.equal(calls.length, 1);
  assert.equal(calls[0].path, "/api/auth/step-up");
  assert.equal(calls[0].body.password, "correct horse battery staple");
  assert.equal(calls[0].body.twoFactorCode, undefined);
  assert.deepEqual(JSON.parse(JSON.stringify(calls[0].body)), {
    password: "correct horse battery staple",
  });
  assert.deepEqual(result, { stepUpToken: "step-up-token", expiresInSeconds: 300 });
});

test("step-up includes the 2FA code when provided", async () => {
  const { calls, postJson } = recordingPostJson({ stepUpToken: "token", expiresInSeconds: 60 });

  await apiRequestStepUp("pw", "123456", { postJson });

  assert.equal(calls[0].path, "/api/auth/step-up");
  assert.equal(calls[0].body.twoFactorCode, "123456");
  assert.deepEqual(JSON.parse(JSON.stringify(calls[0].body)), {
    password: "pw",
    twoFactorCode: "123456",
  });
});

test("step-up parses the camelCase success payload", async () => {
  const result: StepUpResult = await apiRequestStepUp("pw", undefined, {
    postJson: async () => ({ stepUpToken: "camel-token", expiresInSeconds: 900 }),
  });

  assert.deepEqual(result, { stepUpToken: "camel-token", expiresInSeconds: 900 });
  assert.equal(isStepUpTwoFactorChallenge(result), false);
});

test("step-up parses PascalCase success fields as fallbacks", async () => {
  const result = await apiRequestStepUp("pw", undefined, {
    postJson: async () => ({ StepUpToken: "pascal-token", ExpiresInSeconds: 120 }),
  });

  assert.deepEqual(result, { stepUpToken: "pascal-token", expiresInSeconds: 120 });
});

test("step-up rejects malformed success payloads with the frozen 500 error", async () => {
  await assertMalformedStepUp({ expiresInSeconds: 300 });
  await assertMalformedStepUp({ stepUpToken: "", expiresInSeconds: 300 });
  await assertMalformedStepUp({ stepUpToken: "token" });
  await assertMalformedStepUp({ stepUpToken: "token", expiresInSeconds: 0 });
  await assertMalformedStepUp({ stepUpToken: "token", expiresInSeconds: -1 });
  await assertMalformedStepUp({ stepUpToken: "token", expiresInSeconds: "300" });
  await assertMalformedStepUp({ stepUpToken: "token", expiresInSeconds: Number.POSITIVE_INFINITY });
  await assertMalformedStepUp(null);
  await assertMalformedStepUp("not-an-object");
});

test("a required 2FA code becomes a challenge carrying the server message", async () => {
  const server = new ApiRequestError(
    401,
    "Требуется код двухфакторной аутентификации.",
    "auth.step_up.two_factor_required",
  );

  const result = await apiRequestStepUp("pw", undefined, { postJson: rejectingPostJson(server) });

  assert.deepEqual(result, {
    requiresTwoFactor: true,
    error: "Требуется код двухфакторной аутентификации.",
  });
  assert.equal(isStepUpTwoFactorChallenge(result), true);
});

test("a rejected 2FA code becomes a challenge carrying the server message", async () => {
  const server = new ApiRequestError(
    401,
    "Неверный код двухфакторной аутентификации.",
    "auth.step_up.invalid_two_factor_code",
  );

  const result = await apiRequestStepUp("pw", "000000", { postJson: rejectingPostJson(server) });

  assert.deepEqual(result, {
    requiresTwoFactor: true,
    error: "Неверный код двухфакторной аутентификации.",
  });
});

test("invalid credentials are rethrown unchanged", async () => {
  const server = new ApiRequestError(401, "Неверный пароль.", "auth.step_up.invalid_credentials");

  await assert.rejects(
    () => apiRequestStepUp("pw", undefined, { postJson: rejectingPostJson(server) }),
    (error: unknown) => {
      assert.equal(error, server);
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.status, 401);
      assert.equal(error.code, "auth.step_up.invalid_credentials");
      return true;
    },
  );
});

test("an unavailable step-up service is rethrown unchanged", async () => {
  const server = new ApiRequestError(
    503,
    "Повторная аутентификация временно недоступна. Повторите попытку позже.",
    "auth.step_up.unavailable",
  );

  await assert.rejects(
    () => apiRequestStepUp("pw", undefined, { postJson: rejectingPostJson(server) }),
    (error: unknown) => {
      assert.equal(error, server);
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.status, 503);
      assert.equal(error.code, "auth.step_up.unavailable");
      return true;
    },
  );
});

test("the password never leaks into thrown error text", async () => {
  const password = "hunter2-never-in-errors";

  await assert.rejects(
    () =>
      apiRequestStepUp(password, undefined, {
        postJson: async () => ({ stepUpToken: "", expiresInSeconds: 0 }),
      }),
    (error: unknown) => {
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.message.includes(password), false);
      return true;
    },
  );

  await assert.rejects(
    () =>
      apiRequestStepUp(password, "654321", {
        postJson: rejectingPostJson(
          new ApiRequestError(401, "Неверный пароль.", "auth.step_up.invalid_credentials"),
        ),
      }),
    (error: unknown) => {
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.message.includes(password), false);
      return true;
    },
  );
});

test("non-ApiRequestError failures propagate unchanged", async () => {
  const boom = new TypeError("network down");

  await assert.rejects(
    () => apiRequestStepUp("pw", undefined, { postJson: rejectingPostJson(boom) }),
    (error: unknown) => {
      assert.equal(error, boom);
      return true;
    },
  );
});
