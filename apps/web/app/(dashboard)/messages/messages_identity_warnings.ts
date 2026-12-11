/**
 * Pure helpers of the Messages identity-warning banner (D54).
 *
 * The facade reports `firstContact`/`rebind` notices per sender; the chat keeps a deduplicated,
 * capped list and renders one alert per open DM. No React, no IO.
 */

import type { FscpV2IdentityWarning } from "@/lib/fscp/v2_facade";

export type IdentityWarningKey = string;

/** Default newest-warnings cap of one chat surface. */
const IDENTITY_WARNING_CAP = 20;

/** Stable identity of one warning: the same triple is one notice. */
export function identityWarningKey(warning: FscpV2IdentityWarning): IdentityWarningKey {
  return `${warning.peerUserUuid}|${warning.senderDeviceUuid}|${warning.kind}`;
}

/**
 * Append `incoming` to `current`, dropping duplicates by {@link identityWarningKey}.
 *
 * New entries go to the end; once the list exceeds `cap`, the oldest entries are dropped.
 */
export function mergeIdentityWarnings(
  current: readonly FscpV2IdentityWarning[],
  incoming: readonly FscpV2IdentityWarning[],
  cap = IDENTITY_WARNING_CAP,
): FscpV2IdentityWarning[] {
  const limit = Math.max(0, Math.trunc(cap));
  const merged: FscpV2IdentityWarning[] = [];
  const seen = new Set<IdentityWarningKey>();
  for (const warning of [...current, ...incoming]) {
    const key = identityWarningKey(warning);
    if (seen.has(key)) continue;
    seen.add(key);
    merged.push(warning);
  }
  if (merged.length <= limit) return merged;
  return merged.slice(merged.length - limit);
}

/** Warnings of one peer; a blank peer matches nothing. */
export function identityWarningsForPeer(
  warnings: readonly FscpV2IdentityWarning[],
  peerUserUuid: string,
): FscpV2IdentityWarning[] {
  const peer = peerUserUuid.trim().toLowerCase();
  if (!peer) return [];
  return warnings.filter(
    (warning) => warning.peerUserUuid.trim().toLowerCase() === peer,
  );
}

/** User-facing text of one warning; a blank peer name falls back to the generic wording. */
export function identityWarningText(
  kind: "firstContact" | "rebind",
  peerDisplayName: string,
): string {
  const name = peerDisplayName.trim();
  if (kind === "firstContact") {
    return name
      ? `Ключ шифрования ${name} получен впервые. Сверьте код проверки шифрования по другому каналу.`
      : "Ключ шифрования собеседника получен впервые. Сверьте код проверки шифрования по другому каналу.";
  }
  return name
    ? `Ключ шифрования ${name} изменился. Сообщение не расшифровано. Сверьте код проверки шифрования по другому каналу, прежде чем продолжать переписку.`
    : "Ключ шифрования собеседника изменился. Сообщение не расшифровано. Сверьте код проверки шифрования по другому каналу, прежде чем продолжать переписку.";
}
