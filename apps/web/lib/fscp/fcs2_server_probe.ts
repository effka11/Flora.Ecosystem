/**
 * Capability probe for an `fcs2` server.
 *
 * `GET /api/messaging/e2e/users/{userUuid}/devices` is mounted only in the `fcs2` profile; a legacy
 * server answers 404/405. On an `fcs2` server the legacy v1 key-backup route is served by the v2
 * handler, so a v1 password restore can never succeed and the legacy unlock UI must yield to the
 * v2 bootstrap/enroll flow.
 *
 * The probe is read-only: it issues one authenticated GET and never mutates server or local state.
 * Only a definite "route absent" answer is `false`; every other failure propagates so the caller
 * can fail open to the legacy path.
 */

import { isApiRequestError } from "@flora/client-core/api";
import { getUserDevicesV2, type E2eV2Fetch } from "@/lib/messaging_e2e_v2_api";

/** True when the server exposes the `fcs2` recipient-device route for this account. */
export async function isFcs2Server(
  ownerUserUuid: string,
  fetchImpl?: E2eV2Fetch,
): Promise<boolean> {
  const owner = ownerUserUuid.trim();
  if (owner.length === 0) return false;
  try {
    await getUserDevicesV2(owner, fetchImpl);
    return true;
  } catch (error) {
    if (isApiRequestError(error) && (error.status === 404 || error.status === 405)) {
      return false;
    }
    throw error;
  }
}
