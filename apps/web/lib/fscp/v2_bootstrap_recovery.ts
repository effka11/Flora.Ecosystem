/**
 * Account recovery of the FCS-2 v2 bootstrap gate (`FCS2-5a`, web slice 62a).
 *
 * `locked`/`active_new_epoch` require a fresh account-recovery session before the gate may create
 * a new primary epoch. This module wraps the v1 password-reset steps — start, verify the code, set
 * a new password — with the guards the recovery wizard needs, performs the fresh login that opens
 * the `__Host-` session used by `POST epochs`, and hands the issued session to
 * {@link submitV2Bootstrap}. The completion token stays in the caller's memory; this module never
 * persists it.
 *
 * A lost response to the password completion is not a failure: when the request fails but the new
 * password already logs in, {@link completeAccountRecoveryOrConfirmLogin} reports the change as
 * done instead of asking the user to repeat it.
 *
 * Only the fields a user may pad are trimmed (email, code, recovery session); passwords and the
 * passphrase travel verbatim. Every dependency is injectable, and no thrown message or result of
 * this module carries a password, a token or a passphrase.
 */

import {
  ApiRequestError,
  apiLogin,
  apiPasswordResetComplete,
  apiPasswordResetStart,
  apiPasswordResetVerify,
  isTwoFactorChallenge,
  type LoginResult,
  type PasswordResetStartResponse,
  type PasswordResetVerifyResponse,
  type TwoFactorChallenge,
} from "@/lib/auth";
import {
  submitV2Bootstrap,
  type V2BootstrapSubmitDeps,
  type V2BootstrapSubmitInput,
  type V2BootstrapSubmitResult,
} from "./v2_bootstrap_gate";
import { getOrCreateV2DeviceUuid } from "./v2_device_identity";

/** Injectable seams of the recovery flow; production uses the live clients. */
export type V2RecoveryDeps = {
  /** Password-reset start; defaults to {@link apiPasswordResetStart}. */
  start?: (email: string) => Promise<PasswordResetStartResponse>;
  /** Code verification; defaults to {@link apiPasswordResetVerify}. */
  verify?: (resetToken: string, code: string) => Promise<PasswordResetVerifyResponse>;
  /** Password completion; defaults to {@link apiPasswordResetComplete}. */
  complete?: (completionToken: string, newPassword: string, deviceUuid?: string) => Promise<void>;
  /** Fresh login after the password change; defaults to {@link apiLogin}. */
  login?: (email: string, password: string, twoFactorCode?: string) => Promise<LoginResult>;
  /** Gate submit; defaults to {@link submitV2Bootstrap}. */
  submit?: (
    input: V2BootstrapSubmitInput,
    deps?: V2BootstrapSubmitDeps,
  ) => Promise<V2BootstrapSubmitResult>;
};

/** Trimmed email, or the frozen guard error when it cannot be an account identifier. */
function requireEmail(email: string): string {
  const trimmed = email.trim();
  if (trimmed.length === 0 || !trimmed.includes("@")) throw new Error("Введите email.");
  return trimmed;
}

/**
 * Blank passwords fail before any network call so the wizard does not spend the single-use
 * completion token on a request the server would reject.
 */
function requireNewPassword(newPassword: string): void {
  if (newPassword.trim().length === 0) throw new Error("Укажите новый пароль.");
}

/**
 * Start the password reset and receive the reset token.
 *
 * The reset token is opaque and only reaches the verify step; the response is returned unchanged
 * so the wizard can show the expiry and, in development, the code.
 */
export async function startV2AccountRecovery(
  email: string,
  deps: V2RecoveryDeps = {},
): Promise<PasswordResetStartResponse> {
  const emailTrimmed = requireEmail(email);
  return (deps.start ?? apiPasswordResetStart)(emailTrimmed);
}

/**
 * Exchange the reset token and the code from the message for a completion token.
 *
 * The reset token travels verbatim; only the code is trimmed, because a pasted code often carries
 * stray spaces.
 */
export async function verifyV2AccountRecoveryCode(
  resetToken: string,
  code: string,
  deps: V2RecoveryDeps = {},
): Promise<PasswordResetVerifyResponse> {
  const codeTrimmed = code.trim();
  if (codeTrimmed.length === 0) throw new Error("Введите код из сообщения.");
  return (deps.verify ?? apiPasswordResetVerify)(resetToken, codeTrimmed);
}

/**
 * Set the new account password with the completion token.
 *
 * The password travels verbatim: padding may be part of it. A blank password fails locally so the
 * wizard does not spend the single-use completion token on a request the server would reject.
 */
export async function completeV2AccountRecoveryPassword(
  completionToken: string,
  newPassword: string,
  deps: V2RecoveryDeps = {},
): Promise<void> {
  requireNewPassword(newPassword);
  await (deps.complete ?? apiPasswordResetComplete)(
    completionToken,
    newPassword,
    getOrCreateV2DeviceUuid(),
  );
}

/**
 * Log in with the new password to open the session `POST epochs` runs on.
 *
 * A 2FA challenge is a normal result and is returned unchanged so the wizard can ask for the code
 * and call this step again with `twoFactorCode`.
 */
export async function loginV2AccountRecovery(
  email: string,
  newPassword: string,
  twoFactorCode?: string,
  deps: V2RecoveryDeps = {},
): Promise<LoginResult> {
  const emailTrimmed = requireEmail(email);
  const code = twoFactorCode?.trim() || undefined;
  return (deps.login ?? apiLogin)(emailTrimmed, newPassword, code);
}

/** Session-opening login of the confirm path; the 2FA challenge is the other union member. */
type RecoveryConfirmedLogin = Exclude<LoginResult, TwoFactorChallenge>;

/** 2FA challenge returned by the confirm login. */
type RecoveryLoginChallenge = Extract<LoginResult, TwoFactorChallenge>;

/**
 * What the wizard learns from the password step when the completion response may have been lost.
 *
 * `completed` — the completion request succeeded; the wizard still has to log in.
 * `completed-with-login` — the completion request failed, but the new password already opens a
 * session, so the wizard proceeds to bootstrap without a second login.
 * `completed-with-2fa` — same recovery, but the login stopped at the 2FA challenge; the wizard
 * asks for the code and logs in again without repeating the completion.
 */
export type V2RecoveryPasswordCompletion =
  | { status: "completed" }
  | { status: "completed-with-login"; login: RecoveryConfirmedLogin }
  | { status: "completed-with-2fa"; challenge: RecoveryLoginChallenge };

/**
 * Set the new password, treating a lost completion response as success when the password works.
 *
 * The completion token is single-use and the request may fail after the server already changed the
 * password, so a retry cannot succeed. A fresh login is the ground truth: a successful session or a
 * 2FA challenge proves the password took effect. Only an ambiguous failure earns that confirmation
 * login: a definitive 4xx rejection changed nothing and is rethrown as is. When the confirm login
 * fails as well, the original completion failure is rethrown unchanged.
 */
export async function completeAccountRecoveryOrConfirmLogin(
  email: string,
  completionToken: string,
  newPassword: string,
  deps: V2RecoveryDeps = {},
): Promise<V2RecoveryPasswordCompletion> {
  requireNewPassword(newPassword);
  try {
    await completeV2AccountRecoveryPassword(completionToken, newPassword, deps);
    return { status: "completed" };
  } catch (completionFailure) {
    if (isDefinitiveCompleteRejection(completionFailure)) throw completionFailure;
    let login: LoginResult;
    try {
      login = await loginV2AccountRecovery(email, newPassword, undefined, deps);
    } catch {
      throw completionFailure;
    }
    if (isTwoFactorChallenge(login)) {
      return { status: "completed-with-2fa", challenge: login };
    }
    return { status: "completed-with-login", login };
  }
}

/**
 * A server-side refusal of the completion request: the password was not changed, so there is
 * nothing to confirm. A transport failure, a timeout (proxy 408 included) and a 5xx stay
 * ambiguous and get the confirm login.
 */
function isDefinitiveCompleteRejection(error: unknown): boolean {
  return (
    error instanceof ApiRequestError &&
    error.status >= 400 &&
    error.status < 500 &&
    error.status !== 408
  );
}

/** What the wizard knows when the recovery session is issued. */
export type V2RecoveryBootstrapInput = {
  /** Account state that sends the gate into account recovery. */
  state: "locked" | "active_new_epoch";
  ownerUserUuid: string;
  deviceUuid: string;
  passphrase: string;
  uxConfirmationId: string;
  /** Recovery session issued by the password-reset completion. */
  accountRecoverySessionId: string;
};

/**
 * Bootstrap the new primary epoch with the fresh recovery session.
 *
 * The whole result of {@link submitV2Bootstrap} is returned as is — including `requiresTwoFactor`
 * and `rejected` — because only the wizard knows which step to show next. The gate sets
 * `stepUpToken: null` for both recovery states itself; this seam carries no proof fields.
 */
export async function bootstrapAfterAccountRecovery(
  input: V2RecoveryBootstrapInput,
  deps: V2RecoveryDeps = {},
): Promise<V2BootstrapSubmitResult> {
  const accountRecoverySessionId = input.accountRecoverySessionId.trim();
  if (accountRecoverySessionId.length === 0) throw new Error("Нет сессии восстановления.");
  return (deps.submit ?? submitV2Bootstrap)({
    state: input.state,
    ownerUserUuid: input.ownerUserUuid,
    deviceUuid: input.deviceUuid,
    passphrase: input.passphrase,
    uxConfirmationId: input.uxConfirmationId,
    accountRecoverySessionId,
  });
}
