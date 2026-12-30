/**
 * Safety-number v2 identity adapters (`fscp_v2.md` §9).
 *
 * The strict readers live in the portable FSCP TypeScript SoT
 * (`@flora/fscp` / `account_identity_v2.ts`); this module only maps their public halves to the
 * `SafetyNumberV2Identity` shape the wasm facade expects. Both functions resolve malformed input
 * to `null` and never throw.
 */

import {
  readV2DeviceBundleIdentity,
  readV2WireSenderIdentity,
  type V2AccountIdentityPublic,
} from "@flora/client-core/fscp";
import type { SafetyNumberV2Identity } from "@flora/client-core/fscp/wasm";

function toSafetyNumberIdentity(identity: V2AccountIdentityPublic): SafetyNumberV2Identity {
  return {
    userUuid: identity.userUuid,
    keyEpochId: identity.keyEpochId,
    ed25519PublicKey: identity.ed25519PublicKeyBase64Url,
    mlDsa65PublicKey: identity.mlDsa65PublicKeyBase64Url,
  };
}

/** Own safety-number identity from the local device bundle. */
export function v2OwnIdentityFromDeviceBundle(
  bundle: Record<string, unknown>,
): SafetyNumberV2Identity | null {
  const identity = readV2DeviceBundleIdentity(bundle);
  return identity === null ? null : toSafetyNumberIdentity(identity);
}

/** Peer safety-number identity from an `fscp2:` wire. */
export function v2PeerIdentityFromWire(wire: string): SafetyNumberV2Identity | null {
  const identity = readV2WireSenderIdentity(wire);
  return identity === null ? null : toSafetyNumberIdentity(identity);
}
