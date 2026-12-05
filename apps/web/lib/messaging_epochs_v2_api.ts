/**
 * Typed client for the FCS-2 v2 epoch POST (`FCS2-5a`, `fscp_v2.md`
 * §3.5–§3.7). The request body is assembled by the Rust FSCP client and
 * forwarded verbatim; this wrapper only carries HTTP and lets the caller
 * classify refusals from the server `code`.
 *
 * Wire shape mirrors `CreateEpochV2RequestDto` of
 * `flora_messaging_contracts::fscp_v2`:
 * - `POST /api/messaging/e2e/epochs` -> `204 No Content` on success.
 * - `403 messaging.e2e.epochs.step_up_required` and `409 ...` are the refusals
 *   the caller inspects through `ApiRequestError.status`/`code`.
 *
 * Every call goes through the Session Coordinator-backed `authorizedFetch` by
 * default; the fetch-shaped seam exists so tests can answer without a session.
 */

import { throwApiRequestError } from "@flora/client-core/api";
import { authorizedFetch } from "@/lib/authorized_fetch";
import type { E2eV2Fetch } from "./messaging_e2e_v2_api";

/** Success marker of the v2 epoch POST; `204` carries no entity. */
export type PostEpochsV2Result = Readonly<{ accepted: true }>;

const EPOCHS_V2_PATH = "/api/messaging/e2e/epochs";

/**
 * POST one v2 epoch (`CreateEpochV2RequestDto`). The body is serialized once
 * and sent unchanged. A `204` — with an empty body or a stray one — resolves
 * to `{ accepted: true }`; the body is never read. Every non-OK response
 * throws `ApiRequestError` carrying the server status and `code`, so
 * `403 epochs.step_up_required` and `409` reach the caller unclassified.
 */
export async function postEpochsV2(
  body: Record<string, unknown>,
  fetchImpl: E2eV2Fetch = authorizedFetch,
): Promise<PostEpochsV2Result> {
  const response = await fetchImpl(EPOCHS_V2_PATH, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!response.ok) {
    return throwApiRequestError(response);
  }
  return { accepted: true };
}
