/**
 * Recipient refs of one group build: active members minus the sender, deduplicated.
 *
 * The facade seals one RKE row per recipient and adds the sender self-copy row itself, so the
 * sender must not be listed. Keys stay in their published base64url form: the build entry decodes
 * them, and re-encoding here could change the unwrap inputs.
 */

import { apiGetUserE2ePublicKey } from "@flora/client-core/fscp";
import type { FscpGroupRecipientRef } from "@flora/client-core/fscp/wasm";

/** Published E2E key lookup; injectable so tests do not hit the network. */
export type GroupRecipientKeyLookup = (userUuid: string) => Promise<{ publicKeyBase64: string }>;

export async function fetchGroupRecipientRefs(
  memberUuids: readonly string[],
  senderUuid: string,
  lookup: GroupRecipientKeyLookup = apiGetUserE2ePublicKey,
): Promise<FscpGroupRecipientRef[]> {
  const senderNorm = senderUuid.trim().toLowerCase();
  const seen = new Set<string>();
  const refs: FscpGroupRecipientRef[] = [];
  for (const raw of memberUuids) {
    const userUuid = raw.trim().toLowerCase();
    if (!userUuid || userUuid === senderNorm || seen.has(userUuid)) continue;
    seen.add(userUuid);
    const { publicKeyBase64 } = await lookup(userUuid);
    const agreementPublicKeyBase64Url = publicKeyBase64.trim();
    if (!agreementPublicKeyBase64Url) {
      throw new Error("У участника группы нет ключа шифрования.");
    }
    refs.push({ userUuid, agreementPublicKeyBase64Url });
  }
  return refs;
}
