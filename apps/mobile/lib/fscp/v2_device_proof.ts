/**
 * Mobile host provider for the FCS-2 per-request device proof header.
 *
 * The owner comes from the signed-in session (`useSessionStore`); the proof is signed by the
 * native core over the owner's stored device material through the lazy FFI runtime host. A
 * missing session/owner, unavailable runtime, missing material or a rejected signature answers
 * `null` so the HTTP client leaves the request unsigned and the server rejects it fail-closed.
 */

import { isDeviceProofProtectedPath, normalizeDeviceProofPath } from "@flora/client-core/api";
import { useSessionStore } from "@/stores/session_store";

/**
 * Build the `X-Flora-Device-Proof` header value for one messaging request.
 *
 * The runtime is imported lazily so requests that never touch messaging (and Node tests of the
 * API layer) do not load the Expo binding.
 */
export async function buildMobileDeviceProofHeader(
  method: string,
  pathAndQuery: string,
): Promise<string | null> {
  if (!isDeviceProofProtectedPath(pathAndQuery)) return null;
  const owner = useSessionStore.getState().me?.userUuid;
  if (typeof owner !== "string" || owner.trim().length === 0) return null;
  let host;
  try {
    const runtime = await import("./v2_runtime_expo");
    host = runtime.floraV2Runtime.host();
  } catch {
    return null;
  }
  if (host === null) return null;
  try {
    const proof = await host.signDeviceProof({
      ownerUserUuid: owner,
      method,
      pathAndQuery: normalizeDeviceProofPath(pathAndQuery),
    });
    return JSON.stringify({
      deviceUuid: proof.deviceUuid,
      timestampUnixSeconds: proof.timestampUnixSeconds,
      nonceBase64Url: proof.nonceBase64Url,
      ed25519SignatureBase64Url: proof.ed25519SignatureBase64Url,
      mlDsa65SignatureBase64Url: proof.mlDsa65SignatureBase64Url,
    });
  } catch {
    return null;
  }
}
