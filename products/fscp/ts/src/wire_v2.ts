/**
 * FCS-2 (`fscp2:`) DM wire: prefix guard and sender-fact reader.
 *
 * An `fscp2:` wire carries a base64url-encoded `MessageEnvelopeV2` (§6.1) whose top-level
 * `senderUserUuid` and `senderDeviceUuid` the receive path reads before opening the envelope.
 * The prefix comes from the SoT constant `FSCP_WIRE_PREFIX_V2`, and the comparison is
 * case-sensitive: only the exact lower-case prefix is accepted. Surrounding whitespace is
 * ignored, as everywhere else on this path.
 *
 * The sender-fact reader only proves both ids are non-blank strings; UUID shape stays the
 * kernel's concern. It never throws and never logs the wire: a malformed input resolves to
 * `null`.
 */

import { FSCP_WIRE_PREFIX_V2 } from "./constants.js";

/** The two top-level ids an `fscp2:` wire exposes to the receive path. */
export type V2WireSenderFacts = Readonly<{
  senderUserUuid: string;
  senderDeviceUuid: string;
}>;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNonBlankString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

/** Decodes a padded or unpadded base64url body; `null` on an invalid alphabet or length. */
function decodeBase64Url(body: string): string | null {
  // Hermes has no Buffer; `atob` exists in both Hermes and Node 20.
  const base64 = body.replace(/-/g, "+").replace(/_/g, "/");
  const padded = base64 + "=".repeat((4 - (base64.length % 4)) % 4);
  try {
    return atob(padded);
  } catch {
    return null;
  }
}

/** True when `wire` starts with the exact lower-case `fscp2:` prefix (surrounding whitespace ignored). */
export function isFscpV2WirePayload(wire: string | null | undefined): boolean {
  return typeof wire === "string" && wire.trim().startsWith(FSCP_WIRE_PREFIX_V2);
}

/**
 * Reads the top-level sender facts of an `fscp2:` wire.
 *
 * Returns `null` for a non-v2 wire, an undecodable body, JSON that is not a plain object, or a
 * missing/blank sender id. Both ids are trimmed; the function never throws.
 */
export function readV2WireSenderFacts(
  wire: string | null | undefined,
): V2WireSenderFacts | null {
  if (typeof wire !== "string") {
    return null;
  }

  const trimmed = wire.trim();
  if (!trimmed.startsWith(FSCP_WIRE_PREFIX_V2)) {
    return null;
  }

  const json = decodeBase64Url(trimmed.slice(FSCP_WIRE_PREFIX_V2.length));
  if (json === null) {
    return null;
  }

  let parsed: unknown;
  try {
    parsed = JSON.parse(json);
  } catch {
    return null;
  }

  if (!isRecord(parsed)) {
    return null;
  }

  const { senderUserUuid, senderDeviceUuid } = parsed;
  if (!isNonBlankString(senderUserUuid) || !isNonBlankString(senderDeviceUuid)) {
    return null;
  }

  return {
    senderUserUuid: senderUserUuid.trim(),
    senderDeviceUuid: senderDeviceUuid.trim(),
  };
}
