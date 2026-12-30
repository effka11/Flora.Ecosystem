import assert from "node:assert/strict";
import test from "node:test";
import { ApiRequestError } from "../auth.js";
import type {
  LoginResult,
  PasswordResetStartResponse,
  PasswordResetVerifyResponse,
} from "../auth.js";
import type { V2BootstrapSubmitInput, V2BootstrapSubmitResult } from "./v2_bootstrap_gate.js";
import {
  bootstrapAfterAccountRecovery,
  completeAccountRecoveryOrConfirmLogin,
  completeV2AccountRecoveryPassword,
  loginV2AccountRecovery,
  startV2AccountRecovery,
  verifyV2AccountRecoveryCode,
  type V2RecoveryBootstrapInput,
  type V2RecoveryDeps,
} from "./v2_bootstrap_recovery.js";

const EMAIL = "recover@example.com";
const RESET_TOKEN = "reset-token-opaque";
const COMPLETION_TOKEN = "completion-token-opaque";
const NEW_PASSWORD = "new-password-canary";
const TWO_FACTOR_CODE = "123456";
const EXPIRES_AT = "2026-01-02T03:04:05.000Z";
const OWNER = "11111111-1111-4111-8111-111111111111";
const DEVICE = "33333333-3333-4333-8333-333333333333";
const CONFIRMATION = "44444444-4444-4444-8444-444444444444";
const RECOVERY_SESSION = "55555555-5555-4555-8555-555555555555";
const NEW_EPOCH = "00000000-0000-4000-8000-0000000000f1";
const PASSPHRASE = "bootstrap-passphrase-canary";

const LOGIN_SUCCESS: LoginResult = {
  accessToken: "access-token",
  refreshToken: "refresh-token",
  expiresAt: EXPIRES_AT,
  tokenType: "Bearer",
  requiresProfileCompletion: false,
};

// ── recording deps ───────────────────────────────────────────────────────────

type RecoveryCalls = {
  start: string[];
  verify: Array<readonly [resetToken: string, code: string]>;
  complete: Array<readonly [completionToken: string, newPassword: string]>;
  login: Array<readonly [email: string, password: string, twoFactorCode: string | undefined]>;
  submit: V2BootstrapSubmitInput[];
};

type RecoveryOutcomes = Readonly<{
  start?: PasswordResetStartResponse;
  verify?: PasswordResetVerifyResponse;
  /** Thrown by the completion step instead of succeeding. */
  completeError?: unknown;
  login?: LoginResult;
  /** Thrown by the login step instead of returning `login`. */
  loginError?: unknown;
  submit?: V2BootstrapSubmitResult;
}>;

function freshRecoveryCalls(): RecoveryCalls {
  return { start: [], verify: [], complete: [], login: [], submit: [] };
}

function recordingDeps(calls: RecoveryCalls, outcomes: RecoveryOutcomes = {}): V2RecoveryDeps {
  return {
    start: async (email) => {
      calls.start.push(email);
      return outcomes.start ?? { resetToken: RESET_TOKEN, expiresAt: EXPIRES_AT };
    },
    verify: async (resetToken, code) => {
      calls.verify.push([resetToken, code]);
      return outcomes.verify ?? { completionToken: COMPLETION_TOKEN, expiresAt: EXPIRES_AT };
    },
    complete: async (completionToken, newPassword) => {
      calls.complete.push([completionToken, newPassword]);
      if (outcomes.completeError !== undefined) throw outcomes.completeError;
    },
    login: async (email, password, twoFactorCode) => {
      calls.login.push([email, password, twoFactorCode]);
      if (outcomes.loginError !== undefined) throw outcomes.loginError;
      return outcomes.login ?? LOGIN_SUCCESS;
    },
    submit: async (input) => {
      calls.submit.push(input);
      return outcomes.submit ?? { status: "bootstrapped", newKeyEpochId: NEW_EPOCH };
    },
  };
}

/** Deps that fail the test when any seam is reached. */
function forbiddenDeps(): V2RecoveryDeps {
  const unexpected = async (): Promise<never> => {
    throw new Error("test: unexpected dependency call");
  };
  return {
    start: unexpected,
    verify: unexpected,
    complete: unexpected,
    login: unexpected,
    submit: unexpected,
  };
}

function bootstrapInput(
  overrides: Partial<V2RecoveryBootstrapInput> = {},
): V2RecoveryBootstrapInput {
  return {
    state: "locked",
    ownerUserUuid: OWNER,
    deviceUuid: DEVICE,
    passphrase: PASSPHRASE,
    uxConfirmationId: CONFIRMATION,
    accountRecoverySessionId: RECOVERY_SESSION,
    ...overrides,
  };
}

// ── start step ───────────────────────────────────────────────────────────────

test("start rejects a blank or malformed email before any dependency call", async () => {
  for (const email of ["", "   ", "no-at-sign", "  no-at-sign  "]) {
    await assert.rejects(startV2AccountRecovery(email, forbiddenDeps()), {
      message: "Введите email.",
    });
  }
});

test("start trims the email and returns the start response unchanged", async () => {
  const calls = freshRecoveryCalls();
  const response: PasswordResetStartResponse = {
    resetToken: RESET_TOKEN,
    expiresAt: EXPIRES_AT,
  };

  const result = await startV2AccountRecovery(`  ${EMAIL}  `, recordingDeps(calls, { start: response }));

  assert.deepEqual(calls.start, [EMAIL]);
  assert.equal(result, response);
});

// ── verify step ──────────────────────────────────────────────────────────────

test("verify rejects a blank code before any dependency call", async () => {
  for (const code of ["", "   "]) {
    await assert.rejects(verifyV2AccountRecoveryCode(RESET_TOKEN, code, forbiddenDeps()), {
      message: "Введите код из сообщения.",
    });
  }
});

test("verify trims the code, keeps the reset token verbatim and returns the response", async () => {
  const calls = freshRecoveryCalls();
  const response: PasswordResetVerifyResponse = {
    completionToken: COMPLETION_TOKEN,
    expiresAt: EXPIRES_AT,
  };

  const result = await verifyV2AccountRecoveryCode(
    ` ${RESET_TOKEN} `,
    `  ${TWO_FACTOR_CODE}  `,
    recordingDeps(calls, { verify: response }),
  );

  assert.deepEqual(calls.verify, [[` ${RESET_TOKEN} `, TWO_FACTOR_CODE]]);
  assert.equal(result, response);
});

// ── complete step ────────────────────────────────────────────────────────────

test("complete rejects a blank password before any dependency call", async () => {
  for (const newPassword of ["", "   "]) {
    await assert.rejects(
      completeV2AccountRecoveryPassword(COMPLETION_TOKEN, newPassword, forbiddenDeps()),
      { message: "Укажите новый пароль." },
    );
  }
});

test("complete passes the completion token and the password verbatim", async () => {
  const calls = freshRecoveryCalls();
  const newPassword = "  new password with spaces  ";

  await completeV2AccountRecoveryPassword(
    ` ${COMPLETION_TOKEN} `,
    newPassword,
    recordingDeps(calls),
  );

  assert.deepEqual(calls.complete, [[` ${COMPLETION_TOKEN} `, newPassword]]);
});

// ── login step ───────────────────────────────────────────────────────────────

test("login rejects a blank or malformed email before any dependency call", async () => {
  for (const email of ["", "   ", "no-at-sign"]) {
    await assert.rejects(loginV2AccountRecovery(email, NEW_PASSWORD, undefined, forbiddenDeps()), {
      message: "Введите email.",
    });
  }
});

test("login trims the email and omits a blank 2FA code", async () => {
  for (const twoFactorCode of [undefined, "", "   "]) {
    const calls = freshRecoveryCalls();

    await loginV2AccountRecovery(`  ${EMAIL}  `, NEW_PASSWORD, twoFactorCode, recordingDeps(calls));

    assert.deepEqual(calls.login, [[EMAIL, NEW_PASSWORD, undefined]]);
  }
});

test("login trims the 2FA code and passes the password verbatim", async () => {
  const calls = freshRecoveryCalls();
  const newPassword = "  fresh password with spaces  ";

  await loginV2AccountRecovery(EMAIL, newPassword, ` ${TWO_FACTOR_CODE} `, recordingDeps(calls));

  assert.deepEqual(calls.login, [[EMAIL, newPassword, TWO_FACTOR_CODE]]);
});

test("a 2FA challenge from login is returned unchanged", async () => {
  const calls = freshRecoveryCalls();
  const challenge: LoginResult = {
    requiresTwoFactor: true,
    error: "Требуется код подтверждения.",
  };

  const result = await loginV2AccountRecovery(
    EMAIL,
    NEW_PASSWORD,
    TWO_FACTOR_CODE,
    recordingDeps(calls, { login: challenge }),
  );

  assert.equal(result, challenge);
});

// ── complete-or-confirm-login step ───────────────────────────────────────────

test("complete-or-confirm-login completes without a login when the password step succeeds", async () => {
  const calls = freshRecoveryCalls();

  const result = await completeAccountRecoveryOrConfirmLogin(
    EMAIL,
    COMPLETION_TOKEN,
    NEW_PASSWORD,
    recordingDeps(calls),
  );

  assert.deepEqual(result, { status: "completed" });
  assert.deepEqual(calls.complete, [[COMPLETION_TOKEN, NEW_PASSWORD]]);
  assert.deepEqual(calls.login, []);
});

test("a lost completion response is recovered by a successful fresh login", async () => {
  const calls = freshRecoveryCalls();

  const result = await completeAccountRecoveryOrConfirmLogin(
    `  ${EMAIL}  `,
    COMPLETION_TOKEN,
    NEW_PASSWORD,
    recordingDeps(calls, { completeError: new Error("response lost") }),
  );

  if (result.status !== "completed-with-login") {
    assert.fail(`expected completed-with-login, got ${result.status}`);
  }
  assert.equal(result.login, LOGIN_SUCCESS);
  assert.deepEqual(calls.complete, [[COMPLETION_TOKEN, NEW_PASSWORD]]);
  assert.deepEqual(calls.login, [[EMAIL, NEW_PASSWORD, undefined]]);
});

test("a lost completion response with a 2FA challenge reports the challenge", async () => {
  const calls = freshRecoveryCalls();
  const challenge: LoginResult = {
    requiresTwoFactor: true,
    error: "Требуется код подтверждения.",
  };

  const result = await completeAccountRecoveryOrConfirmLogin(
    EMAIL,
    COMPLETION_TOKEN,
    NEW_PASSWORD,
    recordingDeps(calls, {
      completeError: new Error("response lost"),
      login: challenge,
    }),
  );

  if (result.status !== "completed-with-2fa") {
    assert.fail(`expected completed-with-2fa, got ${result.status}`);
  }
  assert.equal(result.challenge, challenge);
  assert.equal(calls.login.length, 1);
});

test("a failed confirm-login rethrows the original completion failure unchanged", async () => {
  const failures: unknown[] = [new Error("completion failed"), "completion denied"];

  for (const completionFailure of failures) {
    const calls = freshRecoveryCalls();

    await assert.rejects(
      completeAccountRecoveryOrConfirmLogin(
        EMAIL,
        COMPLETION_TOKEN,
        NEW_PASSWORD,
        recordingDeps(calls, {
          completeError: completionFailure,
          loginError: new Error("login failed"),
        }),
      ),
      (error: unknown) => {
        assert.equal(error, completionFailure);
        return true;
      },
    );

    assert.deepEqual(calls.complete, [[COMPLETION_TOKEN, NEW_PASSWORD]]);
    assert.equal(calls.login.length, 1);
  }
});

test("complete-or-confirm-login rejects a blank password before any dependency call", async () => {
  for (const newPassword of ["", "   "]) {
    const calls = freshRecoveryCalls();

    await assert.rejects(
      completeAccountRecoveryOrConfirmLogin(
        EMAIL,
        COMPLETION_TOKEN,
        newPassword,
        recordingDeps(calls),
      ),
      { message: "Укажите новый пароль." },
    );

    assert.deepEqual(calls.complete, []);
    assert.deepEqual(calls.login, []);
  }
});

test("a definitive completion rejection is not confirmed by a login", async () => {
  for (const status of [400, 401, 403, 409, 422]) {
    const calls = freshRecoveryCalls();
    const rejection = new ApiRequestError(status, "rejected", "auth.password_reset.invalid_token");

    await assert.rejects(
      completeAccountRecoveryOrConfirmLogin(
        EMAIL,
        COMPLETION_TOKEN,
        NEW_PASSWORD,
        recordingDeps(calls, { completeError: rejection }),
      ),
      (error: unknown) => {
        assert.equal(error, rejection);
        return true;
      },
    );

    assert.deepEqual(calls.complete, [[COMPLETION_TOKEN, NEW_PASSWORD]]);
    assert.deepEqual(calls.login, [], `status ${status} must not spend a login attempt`);
  }
});

test("an ambiguous completion failure still gets the confirm login", async () => {
  for (const ambiguous of [
    new ApiRequestError(408, "request timeout"),
    new ApiRequestError(503, "temporarily unavailable"),
    new TypeError("network down"),
  ]) {
    const calls = freshRecoveryCalls();

    const result = await completeAccountRecoveryOrConfirmLogin(
      EMAIL,
      COMPLETION_TOKEN,
      NEW_PASSWORD,
      recordingDeps(calls, { completeError: ambiguous }),
    );

    assert.equal(result.status, "completed-with-login");
    assert.equal(calls.login.length, 1);
  }
});

test("complete-or-confirm-login passes the password verbatim to both steps", async () => {
  const calls = freshRecoveryCalls();
  const newPassword = "  recovered password with spaces  ";

  await completeAccountRecoveryOrConfirmLogin(
    EMAIL,
    COMPLETION_TOKEN,
    newPassword,
    recordingDeps(calls, { completeError: new Error("response lost") }),
  );

  assert.deepEqual(calls.complete, [[COMPLETION_TOKEN, newPassword]]);
  assert.deepEqual(calls.login, [[EMAIL, newPassword, undefined]]);
});

// ── bootstrap step ───────────────────────────────────────────────────────────

test("bootstrap rejects a blank recovery session before any submit call", async () => {
  for (const state of ["locked", "active_new_epoch"] as const) {
    for (const accountRecoverySessionId of ["", "   "]) {
      await assert.rejects(
        bootstrapAfterAccountRecovery(
          bootstrapInput({ state, accountRecoverySessionId }),
          forbiddenDeps(),
        ),
        { message: "Нет сессии восстановления." },
      );
    }
  }
});

test("bootstrap hands the trimmed session to submit", async () => {
  for (const state of ["locked", "active_new_epoch"] as const) {
    const calls = freshRecoveryCalls();

    const result = await bootstrapAfterAccountRecovery(
      bootstrapInput({ state, accountRecoverySessionId: `  ${RECOVERY_SESSION}  ` }),
      recordingDeps(calls),
    );

    assert.deepEqual(result, { status: "bootstrapped", newKeyEpochId: NEW_EPOCH });
    assert.deepEqual(calls.submit, [
      {
        state,
        ownerUserUuid: OWNER,
        deviceUuid: DEVICE,
        passphrase: PASSPHRASE,
        uxConfirmationId: CONFIRMATION,
        accountRecoverySessionId: RECOVERY_SESSION,
      },
    ]);
  }
});

test("bootstrap passes the passphrase verbatim", async () => {
  const calls = freshRecoveryCalls();
  const passphrase = "  bootstrap passphrase with spaces  ";

  await bootstrapAfterAccountRecovery(
    bootstrapInput({ passphrase }),
    recordingDeps(calls),
  );

  assert.equal(calls.submit[0]?.passphrase, passphrase);
});

test("bootstrap returns a bootstrapped submit result as is", async () => {
  const calls = freshRecoveryCalls();
  const bootstrapped: V2BootstrapSubmitResult = {
    status: "bootstrapped",
    newKeyEpochId: NEW_EPOCH,
  };

  const result = await bootstrapAfterAccountRecovery(
    bootstrapInput(),
    recordingDeps(calls, { submit: bootstrapped }),
  );

  assert.equal(result, bootstrapped);
});

test("bootstrap returns a rejected submit result as is", async () => {
  const calls = freshRecoveryCalls();
  const rejected: V2BootstrapSubmitResult = { status: "rejected", code: "stepUpRequired" };

  const result = await bootstrapAfterAccountRecovery(
    bootstrapInput({ state: "active_new_epoch" }),
    recordingDeps(calls, { submit: rejected }),
  );

  assert.equal(result, rejected);
});

// ── failure propagation ──────────────────────────────────────────────────────

test("a dependency failure propagates unchanged through every step", async () => {
  const failure = new Error("dependency failed");
  const reject = async (): Promise<never> => {
    throw failure;
  };
  const deps: V2RecoveryDeps = {
    start: reject,
    verify: reject,
    complete: reject,
    login: reject,
    submit: reject,
  };
  const attempts: Array<() => Promise<unknown>> = [
    () => startV2AccountRecovery(EMAIL, deps),
    () => verifyV2AccountRecoveryCode(RESET_TOKEN, TWO_FACTOR_CODE, deps),
    () => completeV2AccountRecoveryPassword(COMPLETION_TOKEN, NEW_PASSWORD, deps),
    () => loginV2AccountRecovery(EMAIL, NEW_PASSWORD, undefined, deps),
    () => bootstrapAfterAccountRecovery(bootstrapInput(), deps),
  ];

  for (const attempt of attempts) {
    await assert.rejects(attempt, (error: unknown) => {
      assert.equal(error, failure);
      return true;
    });
  }
});
