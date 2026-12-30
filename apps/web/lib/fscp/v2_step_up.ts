/**
 * Web host adapter for the fresh-auth step-up exchange (D29).
 *
 * The token is obtained once after a password login and kept in memory by `v2_step_up_store`; the
 * v2 bootstrap flow uses it to create the first epoch for an existing legacy-active account.
 * Nothing is persisted and no token/password appears in a returned message.
 */

import { apiRequestStepUp, type StepUpResult } from "@/lib/auth";
import { recordV2StepUp } from "./v2_step_up_store";

export type AcquireV2StepUpDeps = Readonly<{
  requestStepUp?: (password: string, twoFactorCode?: string) => Promise<StepUpResult>;
}>;

/**
 * Exchange the just-proven account password for a step-up token and keep it in memory.
 *
 * A 2FA challenge is returned unchanged and nothing is recorded; a thrown transport/API error
 * propagates. The auth helper owns its error text and no token/password appears in a message.
 */
export async function acquireV2StepUp(
  ownerUserUuid: string,
  password: string,
  twoFactorCode?: string,
  deps: AcquireV2StepUpDeps = {},
): Promise<StepUpResult> {
  const result = await (deps.requestStepUp ?? apiRequestStepUp)(password, twoFactorCode);
  if ("stepUpToken" in result && typeof result.stepUpToken === "string") {
    recordV2StepUp(ownerUserUuid, result.stepUpToken, result.expiresInSeconds);
  }
  return result;
}
