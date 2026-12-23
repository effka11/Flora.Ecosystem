/**
 * Host-side transport handler for the FCS-2 FFI `transport.request` seam.
 *
 * The native core names only an operation; this module maps the v2 bootstrap operation
 * (`postEpochs`) and the key-backup restore/rotation operations (`keyBackup.get` /
 * `keyBackup.put`) onto the authenticated messaging routes. When the core orchestrates a
 * device-proof route, it supplies the exact `method`, `pathAndQuery` and signed `deviceProof`
 * in the request DTO: those bytes are used verbatim and the proof is attached as the
 * `X-Flora-Device-Proof` header. No token ever enters the request or the response body:
 * authorization stays inside `authFetch`, and the core sees only the HTTP status and the body
 * text. Unknown operations answer `protocol`, and a transport failure answers `network` instead
 * of throwing.
 */

import { authFetch, DEVICE_PROOF_HEADER } from "@flora/client-core/api";
import {
  floraClientFfi,
  type BridgeTransportRequestDto,
  type BridgeTransportResponseDto,
} from "flora-client-ffi";
import { getOrCreateStoredV2DeviceUuid } from "./v2_device_identity";

/** The fetch-shaped seam; the session-backed `authFetch` by default. */
export type V2FfiTransportFetch = (path: string, init?: RequestInit) => Promise<Response>;

const EPOCHS_PATH = "/api/messaging/e2e/epochs";
const KEY_BACKUP_PATH = "/api/messaging/e2e/key-backup";

/**
 * Serve one `transport.request` from the host.
 *
 * `postEpochs` and `keyBackup.put` POST the core-built JSON body to their routes;
 * `keyBackup.get` performs the body-less GET. Every operation returns the status and body text;
 * a thrown fetch is reported as `network`. Every other operation is reported as `protocol`
 * without touching the network.
 */
export async function handleV2FfiTransportRequest(
  request: BridgeTransportRequestDto,
  fetchImpl: V2FfiTransportFetch = authFetch,
  deviceUuid?: string,
): Promise<BridgeTransportResponseDto> {
  const route = routeOf(request.operation);
  if (route === null) {
    return { transportId: request.transportId, outcome: "protocol", status: null, body: null };
  }
  const device = deviceUuid?.trim() ?? "";
  const coreMethod =
    typeof request.method === "string" && request.method.length > 0 ? request.method : null;
  const corePath =
    typeof request.pathAndQuery === "string" && request.pathAndQuery.length > 0
      ? request.pathAndQuery
      : null;
  const hasCoreRoute = coreMethod !== null && corePath !== null;
  let path: string;
  let method: string;
  let proof: string | null = null;
  if (coreMethod !== null && corePath !== null) {
    path = corePath;
    method = coreMethod;
    proof =
      typeof request.deviceProof === "string" && request.deviceProof.length > 0
        ? request.deviceProof
        : null;
  } else {
    path =
      device && route.operation === "keyBackup"
        ? `${route.path}?deviceUuid=${encodeURIComponent(device)}`
        : route.path;
    method = route.method;
  }
  const headers: Record<string, string> = {};
  if (method !== "GET") headers["Content-Type"] = "application/json";
  if (proof !== null) headers[DEVICE_PROOF_HEADER] = proof;
  const init: RequestInit =
    method === "GET"
      ? proof === null
        ? { method }
        : { method, headers }
      : {
          method,
          headers,
          body: request.body ?? "",
        };
  try {
    const response = await fetchImpl(path, init);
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

function routeOf(
  operation: BridgeTransportRequestDto["operation"],
): { path: string; method: "GET" | "POST"; operation: "epochs" | "keyBackup" } | null {
  switch (operation) {
    case "postEpochs":
      return { path: EPOCHS_PATH, method: "POST", operation: "epochs" };
    case "keyBackup.get":
      return { path: KEY_BACKUP_PATH, method: "GET", operation: "keyBackup" };
    case "keyBackup.put":
      return { path: KEY_BACKUP_PATH, method: "POST", operation: "keyBackup" };
    default:
      return null;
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
    floraClientFfi.setTransportHandler((request) =>
      handleV2FfiTransportRequest(
        request,
        authFetch,
        getOrCreateStoredV2DeviceUuid(),
      ),
    );
    installed = true;
  } catch {
    // The bridge is unavailable in this build; the runtime never starts on it anyway.
  }
}
