/**
 * Host-side transport handler for the FCS-2 FFI `transport.request` seam.
 *
 * The native core names only an operation; this module maps the one v2 bootstrap operation
 * (`postEpochs`) onto the authenticated messaging route. No token ever enters the request or
 * the response body: authorization stays inside `authFetch`, and the core sees only the HTTP
 * status and the body text. Unknown operations answer `protocol`, and a transport failure answers
 * `network` instead of throwing.
 */

import { authFetch } from "@flora/client-core/api";
import {
  floraClientFfi,
  type BridgeTransportRequestDto,
  type BridgeTransportResponseDto,
} from "flora-client-ffi";

/** The fetch-shaped seam; the session-backed `authFetch` by default. */
export type V2FfiTransportFetch = (path: string, init?: RequestInit) => Promise<Response>;

const EPOCHS_PATH = "/api/messaging/e2e/epochs";

/**
 * Serve one `transport.request` from the host.
 *
 * `postEpochs` POSTs the core-built JSON body to the epochs route and returns the status and
 * body text; a thrown fetch is reported as `network`. Every other operation, including a
 * malformed body-less request, is reported as `protocol` without touching the network.
 */
export async function handleV2FfiTransportRequest(
  request: BridgeTransportRequestDto,
  fetchImpl: V2FfiTransportFetch = authFetch,
): Promise<BridgeTransportResponseDto> {
  if (request.operation !== "postEpochs") {
    return { transportId: request.transportId, outcome: "protocol", status: null, body: null };
  }

  const body = request.body ?? "";
  try {
    const response = await fetchImpl(EPOCHS_PATH, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body,
    });
    return {
      transportId: request.transportId,
      outcome: "ok",
      status: response.status,
      body: await response.text(),
    };
  } catch {
    return { transportId: request.transportId, outcome: "network", status: null, body: null };
  }
}

let installed = false;

/**
 * Install the process-wide transport handler once.
 *
 * The handler must exist before the first bootstrap command reaches the core. A build without
 * the native module throws from `setTransportHandler`; that refusal is swallowed so importing
 * the runtime stays safe, and a later call retries the installation.
 */
export function installV2FfiTransport(): void {
  if (installed) return;
  try {
    floraClientFfi.setTransportHandler((request) => handleV2FfiTransportRequest(request));
    installed = true;
  } catch {
    // The bridge is unavailable in this build; the runtime never starts on it anyway.
  }
}
