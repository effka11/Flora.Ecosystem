/**
 * Web host provider for the FCS-2 per-request device proof header.
 *
 * The owner comes from the authenticated session (`setDeviceProofOwner`); the proof itself is
 * signed lazily by the owner-bound wasm facade. A missing owner or material answers `null`,
 * leaving the request unsigned so a protected server route rejects it fail-closed.
 *
 * The facade is imported lazily: importing the API client (`api_client.ts`) must not pull the
 * wasm loader into every page bundle, and the signer is needed only on messaging calls.
 */

import { isDeviceProofProtectedPath, normalizeDeviceProofPath } from "@flora/client-core/api";

let proofOwnerUserUuid: string | null = null;

/** Record the authenticated owner whose device signs request proofs (`null` forgets it). */
export function setDeviceProofOwner(ownerUserUuid: string | null | undefined): void {
  const next = typeof ownerUserUuid === "string" ? ownerUserUuid.trim() : "";
  proofOwnerUserUuid = next.length > 0 ? next : null;
}

/** Owner currently bound to the proof provider (test/inspection seam). */
export function getDeviceProofOwner(): string | null {
  return proofOwnerUserUuid;
}

/**
 * Build the `X-Flora-Device-Proof` header value for one messaging request.
 *
 * Returns the closed JSON object signed over the uppercase method and the exact normalized
 * `pathAndQuery`, or `null` when no owner/material is available or signing fails.
 */
export async function buildWebDeviceProofHeader(
  method: string,
  pathAndQuery: string,
): Promise<string | null> {
  const owner = proofOwnerUserUuid;
  if (owner === null) return null;
  if (!isDeviceProofProtectedPath(pathAndQuery)) return null;
  try {
    const { getV2Facade } = await import("./v2_facade");
    const facade = await getV2Facade(owner);
    const proof = facade.signDeviceProof(method, normalizeDeviceProofPath(pathAndQuery));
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
