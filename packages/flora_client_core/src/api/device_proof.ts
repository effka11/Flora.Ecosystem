/**
 * Wire constants and path policy for the FCS-2 v2 per-request device proof header.
 *
 * The header carries the closed JSON object signed by the stored device keys
 * (`fscp_v2.md` §3.4): `deviceUuid`, `timestampUnixSeconds`, `nonceBase64Url`,
 * `ed25519SignatureBase64Url` and `mlDsa65SignatureBase64Url`. Only the authenticated
 * messaging surface is bound to the device proof; auth and public routes stay untouched.
 */

/** Header carrying the signed per-request FCS-2 device proof. */
export const DEVICE_PROOF_HEADER = "X-Flora-Device-Proof";

/** Authenticated messaging API prefix covered by the device proof. */
const DEVICE_PROOF_PATH_PREFIX = "/api/messaging";

/**
 * Normalize a relative request target to the exact `pathAndQuery` covered by the proof.
 *
 * A missing leading slash is added; the query string and percent-encoding stay byte-for-byte.
 */
export function normalizeDeviceProofPath(pathAndQuery: string): string {
  return pathAndQuery.startsWith("/") ? pathAndQuery : `/${pathAndQuery}`;
}

/**
 * True when `pathAndQuery` targets the authenticated messaging surface.
 *
 * The check looks at the pathname only, so a query string can never widen the policy.
 */
export function isDeviceProofProtectedPath(pathAndQuery: string): boolean {
  const path = normalizeDeviceProofPath(pathAndQuery);
  const queryIndex = path.indexOf("?");
  const pathname = queryIndex === -1 ? path : path.slice(0, queryIndex);
  return (
    pathname === DEVICE_PROOF_PATH_PREFIX ||
    pathname.startsWith(`${DEVICE_PROOF_PATH_PREFIX}/`)
  );
}
