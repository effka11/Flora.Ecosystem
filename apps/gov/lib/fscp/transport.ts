/**
 * Host transport of the wasm FSCP facade for the civic origin.
 *
 * The Rust facade is I/O-free: it names one operation from a closed table and hands over a JSON
 * request (`{op, ownerUserUuid?, payload?}`). This module maps the operation onto the Gov route,
 * performs the call through the client-core session (`authFetch`: access token, CSRF, bounded
 * timeout) and answers the frozen envelope:
 *
 *   `{ok: true, body: <json>}` or `{ok: false, error: "network" | "deadline" | "protocol" |
 *   {status: <number>}}`.
 *
 * No URL, header, cookie or credential ever travels back to Rust, and the payload is forwarded to
 * the route unchanged. A non-2xx answer is a *normal* answer: it is reported as its status so the
 * facade classifies it itself (`404` of the peer-key read means "nothing published").
 */

import { ApiRequestError, authFetch, readBoundedResponseBody } from "@flora/client-core/api";
import type {
  FscpTransportFailureName,
  FscpTransportHandler,
  FscpTransportRequest,
  FscpTransportResponse,
} from "@flora/client-core/fscp/wasm";
import { initGovApiClient } from "../gov_api_client";

/** The fetch-shaped seam of the transport; the session-backed `authFetch` by default. */
export type GovFscpTransportFetch = (path: string, init?: RequestInit) => Promise<Response>;

/** Routes of the six facade operations (`FscpTransportOp`). */
const TRANSPORT_PATHS = Object.freeze({
  getE2eState: "/api/messaging/e2e/state",
  getKeyBackup: "/api/messaging/e2e/key-backup",
  putMyE2ePublicKey: "/api/auth/me/e2e-public-key",
  putKeyBackup: "/api/messaging/e2e/key-backup",
  /** `POST`: the frozen epoch-check route is a POST on the civic host. */
  checkEpoch: "/api/fscp/epoch-check",
});

/**
 * Upper bound on a 2xx JSON response body: the largest key-backup response is a 12 MiB outer
 * record (`FSCP_V2_MAX_BACKUP_BYTES`) plus its JSON envelope, and the BFF caps write bodies at
 * 16 MiB; 16 MiB + 64 KiB leaves envelope headroom. A larger body is a protocol failure.
 */
const MAX_FSCP_TRANSPORT_RESPONSE_BYTES = 16 * 1024 * 1024 + 64 * 1024;

type TransportFailure = FscpTransportFailureName | Readonly<{ status: number }>;

function peerKeyPath(ownerUserUuid: string): string {
  return `/api/auth/users/${encodeURIComponent(ownerUserUuid.trim())}/e2e-public-key`;
}

/**
 * Build the host callback `setTransport` installs.
 *
 * `fetchImpl` exists for the transport tests: they answer `Response` objects and thrown fetch
 * failures directly, so the mapping below is exercised without a session or a network.
 */
export function createGovFscpTransport(
  fetchImpl: GovFscpTransportFetch = authFetch,
): FscpTransportHandler {
  return async (request: FscpTransportRequest): Promise<FscpTransportResponse> => {
    switch (request.op) {
      case "getE2eState":
        return perform(fetchImpl, TRANSPORT_PATHS.getE2eState, "GET");
      case "getKeyBackup":
        return perform(fetchImpl, TRANSPORT_PATHS.getKeyBackup, "GET");
      case "putMyE2ePublicKey":
        return perform(fetchImpl, TRANSPORT_PATHS.putMyE2ePublicKey, "POST", request.payload);
      case "putKeyBackup":
        return perform(fetchImpl, TRANSPORT_PATHS.putKeyBackup, "POST", request.payload);
      case "tryGetUserE2ePublicKey":
        return perform(fetchImpl, peerKeyPath(request.ownerUserUuid), "GET");
      case "checkEpoch":
        return perform(fetchImpl, TRANSPORT_PATHS.checkEpoch, "POST", request.payload);
      default:
        // A closed operation table: anything else is a broken seam, never a retryable failure.
        return { ok: false, error: "protocol" };
    }
  };
}

async function perform(
  fetchImpl: GovFscpTransportFetch,
  path: string,
  method: "GET" | "POST",
  payload?: unknown,
): Promise<FscpTransportResponse> {
  // The client-core session must be configured before the session-backed fetch runs.
  initGovApiClient();

  let response: Response;
  try {
    response =
      method === "POST"
        ? await fetchImpl(path, {
            method,
            headers: { "content-type": "application/json" },
            body: JSON.stringify(payload ?? null),
          })
        : await fetchImpl(path, { method });
  } catch (error: unknown) {
    return { ok: false, error: classifyFailure(error) };
  }

  if (!response.ok) {
    return { ok: false, error: { status: response.status } };
  }

  try {
    return { ok: true, body: await readResponseBody(response) };
  } catch {
    // A 2xx that is not JSON is a host fault the orchestration must not retry.
    return { ok: false, error: "protocol" };
  }
}

/** Map a thrown call onto the frozen failure vocabulary. */
function classifyFailure(error: unknown): TransportFailure {
  if (error instanceof ApiRequestError) return { status: error.status };
  if (error instanceof Error && error.name === "AbortError") return "deadline";
  if (error instanceof TypeError) return "network";
  return "protocol";
}

/** Empty `2xx` bodies (a `204` write) answer `null`, like the facade's own absent body. */
async function readResponseBody(response: Response): Promise<unknown> {
  if (response.status === 204 || response.status === 205) return null;
  const { text, truncated } = await readBoundedResponseBody(
    response,
    MAX_FSCP_TRANSPORT_RESPONSE_BYTES,
  );
  if (truncated) throw new Error("FSCP transport response body exceeds the size limit");
  if (text.trim().length === 0) return null;
  return JSON.parse(text) as unknown;
}
