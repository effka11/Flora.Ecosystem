/**
 * Incoming deep-link allowlist for the Flora app scheme.
 *
 * Schemes mirror the app config: `app.json` declares `scheme: "flora"` and
 * `app.config.ts` switches to `flora-dev` for the development variant. The
 * validator stays pure so the native shell and tests can reuse it without
 * React Native or Expo imports.
 *
 * Accepted targets:
 *   flora://messages
 *   flora://messages/<uuid>
 *   flora://notifications
 *
 * Custom-scheme URLs put the first route segment into the URL authority
 * (`messages` / `notifications`); an empty authority (`flora:///messages`) is
 * accepted as well. Arbitrary hosts, userinfo, ports, query strings, fragments,
 * percent-encoding, backslashes and dot segments are rejected.
 */

const MAX_DEEP_LINK_LENGTH = 512;
const UUID_PATTERN =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** Schemes declared by app config for production and development variants. */
export const FLORA_DEEP_LINK_SCHEMES = ["flora", "flora-dev"] as const;

export type DeepLinkTarget =
  | { kind: "messages" }
  | { kind: "messages_thread"; conversationUuid: string }
  | { kind: "notifications" };

function normalizeUuid(value: string): string | null {
  return UUID_PATTERN.test(value) ? value.toLowerCase() : null;
}

export function validateDeepLink(raw: string): DeepLinkTarget | null {
  if (typeof raw !== "string") return null;
  if (raw.length === 0 || raw.length > MAX_DEEP_LINK_LENGTH) return null;

  let remainder: string | null = null;
  for (const scheme of FLORA_DEEP_LINK_SCHEMES) {
    const prefix = `${scheme}://`;
    if (raw.startsWith(prefix)) {
      remainder = raw.slice(prefix.length);
      break;
    }
  }
  // Case-sensitive match rejects `Flora://...`; foreign schemes never match.
  if (remainder === null) return null;

  // Route segments and UUIDs never need query, fragment or percent-encoding;
  // encoded separators (`%2F`, `%5C`, `%00`) would hide path structure.
  if (/[?#%\\]/.test(remainder)) return null;

  const authorityEnd = remainder.search(/[/?#]/);
  const authority = authorityEnd === -1 ? remainder : remainder.slice(0, authorityEnd);
  if (authority.includes("@") || authority.includes(":")) return null;

  const pathname = remainder.startsWith("/") ? remainder : `/${remainder}`;
  const segments = pathname.slice(1).split("/");
  if (segments.some((segment) => segment.length === 0 || segment === "." || segment === "..")) {
    return null;
  }

  if (segments.length === 1 && segments[0] === "messages") {
    return { kind: "messages" };
  }
  if (segments.length === 1 && segments[0] === "notifications") {
    return { kind: "notifications" };
  }
  if (segments.length === 2 && segments[0] === "messages") {
    const conversationUuid = normalizeUuid(segments[1]);
    return conversationUuid
      ? { kind: "messages_thread", conversationUuid }
      : null;
  }
  return null;
}
