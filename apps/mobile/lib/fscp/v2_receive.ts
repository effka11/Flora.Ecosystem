/**
 * UI-safe inbound verdict of one v2 DM (`FCS2-5b`, mobile slice 94b).
 *
 * One call hands the verified sender facts and the exact wire to `FscpV2Host.receiveDm` and maps
 * the kernel verdict to a closed outcome: content for `opened`/`stored`, `dropped` when the
 * kernel says so, and one user-facing text for every failure. A `rejected` verdict, any thrown
 * host error (including `FscpV2HostError`, a malformed request or transport glue) and a verdict
 * outside the frozen set all collapse to the same {@link FSCP_V2_DECRYPT_ERROR_TEXT}, so the
 * kernel rejection string never reaches the UI or a thrown value.
 *
 * The request is forwarded unchanged: the host owns its contract, so this layer does not
 * validate it. The plaintext object is passed through by reference, and nothing is stored,
 * retried, logged or cached. No UI, no wire parsing and no request/key material in logs, so the
 * layer runs in node vitest and in Hermes.
 */

import type { FscpV2ReceiveDmRequest } from "../../modules/flora_client_ffi/src/bridge";
import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";
import { FSCP_DECRYPT_ERROR_TEXT } from "./decrypt_text";

/** The one user-facing text for every failed decrypt (no brackets, no period). */
export const FSCP_V2_DECRYPT_ERROR_TEXT = FSCP_DECRYPT_ERROR_TEXT;

/** Closed render contract of one inbound DM: content, nothing to show, or the one error text. */
export type V2ReceiveOutcome =
  | Readonly<{ kind: "opened" | "stored"; plaintext: Record<string, unknown> }>
  | Readonly<{ kind: "dropped" }>
  | Readonly<{ kind: "failed"; text: string }>;

/** The only host capability this layer needs. */
export type V2ReceiveHost = Pick<FscpV2Host, "receiveDm">;

/** The failure member, so the helper cannot widen the closed union. */
type V2ReceiveFailure = Extract<V2ReceiveOutcome, { kind: "failed" }>;

/** Every failure collapses to the one text, and no kernel detail is kept. */
function failed(): V2ReceiveFailure {
  return { kind: "failed", text: FSCP_V2_DECRYPT_ERROR_TEXT };
}

/**
 * Bind the receive entry to the host.
 *
 * `receive` awaits the host verdict inside `try/catch` and maps it: the plaintext object for
 * `opened`/`stored`, `dropped` as-is, and the one decrypt text for `rejected`, for any thrown
 * host error and for an unknown verdict. The host's `rejection` string is consumed here and
 * never copied into the outcome.
 */
export function createV2Receive(host: V2ReceiveHost): {
  receive(request: FscpV2ReceiveDmRequest): Promise<V2ReceiveOutcome>;
} {
  const receive = async (request: FscpV2ReceiveDmRequest): Promise<V2ReceiveOutcome> => {
    try {
      const result = await host.receiveDm(request);
      switch (result.outcome) {
        case "opened":
        case "stored":
          return { kind: result.outcome, plaintext: result.plaintext };
        case "dropped":
          return { kind: "dropped" };
        case "rejected":
          return failed();
        default:
          // Defensive: a verdict outside the frozen set is a decrypt failure as well.
          return failed();
      }
    } catch {
      // The kernel rejection, a malformed request or transport glue never reach the caller.
      return failed();
    }
  };

  return { receive };
}
