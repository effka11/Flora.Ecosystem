/**
 * MMKV binding of the v2 safety-state storage port (`FCS2-5b`, mobile slice 109a).
 *
 * MMKV is already the app's key-value store, so the verified safety state rides the same
 * database instead of opening a second one. What is written here is local verified state, not a
 * secret: the safety number is display material the user compares out of band and both
 * identities are public keys; no private key material goes through this port.
 *
 * Keys are formed by `v2_safety_state`, which also owns serialization; this adapter only
 * forwards opaque strings. It adds no error handling of its own: `load` already fails closed
 * to `null`, while `save` and `clear` propagate storage failures to the caller.
 */

import { mmkv } from "@/lib/mmkv";
import type { V2SafetyStateStorage } from "./v2_safety_state";

/** Bind the safety-state store to the app's MMKV database. */
export function createV2SafetyStateStorage(): V2SafetyStateStorage {
  return {
    async read(key) {
      return mmkv.getString(key) ?? null;
    },
    async write(key, value) {
      mmkv.set(key, value);
    },
    async remove(key) {
      mmkv.delete(key);
    },
  };
}
