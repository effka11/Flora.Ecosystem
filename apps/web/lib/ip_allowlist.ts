import type { NextRequest } from "next/server";

// Mirrors the nginx front door used by deploy scripts: `X-Real-IP` is overwritten
// with the peer address and `X-Forwarded-For` appends that peer as the last hop.
// The allowlist is opt-in via env and ships disabled (public site).

const DEFAULT_ALLOWED_IPS: string[] = [];

export function isIpAllowlistEnforced(env: NodeJS.ProcessEnv = process.env): boolean {
  const flag = env.FLORA_ENFORCE_IP_ALLOWLIST?.trim().toLowerCase();
  return flag === "1" || flag === "true" || flag === "on" || flag === "yes";
}

export function parseAllowedIps(raw: string | undefined): string[] {
  const value = raw?.trim();
  if (!value) return DEFAULT_ALLOWED_IPS;
  return value
    .split(",")
    .map((ip) => ip.trim())
    .filter(Boolean);
}

function parseForwardedRfc7239(value: string): string | null {
  // e.g. "for=198.51.100.1;proto=https" or for="[2001:db8::1]"
  const m = /for=(?:\s*)([^;,\s"]+|"[^"]+")/i.exec(value);
  if (!m?.[1]) return null;
  let s = m[1].trim();
  if (s.startsWith('"') && s.endsWith('"')) s = s.slice(1, -1);
  if (s.startsWith("[") && s.includes("]")) s = s.slice(0, s.indexOf("]"));
  return s || null;
}

type ClientIpSource = Pick<NextRequest, "headers"> & { ip?: string };

/**
 * Trusted client IP behind nginx. Prefer the nginx-overwritten `X-Real-IP`,
 * otherwise the last `X-Forwarded-For` hop (appended by nginx). The first hop
 * and the RFC 7239 `Forwarded` header are client-controlled and never win over
 * the proxy-appended values.
 */
export function trustedClientIp(request: ClientIpSource): string | null {
  const realIp = request.headers.get("x-real-ip")?.trim();
  if (realIp && !realIp.includes(",")) return realIp;

  const forwardedFor = request.headers.get("x-forwarded-for");
  if (forwardedFor) {
    const last = forwardedFor
      .split(",")
      .map((part) => part.trim())
      .filter(Boolean)
      .at(-1);
    if (last) return last;
  }

  const forwarded = request.headers.get("forwarded");
  if (forwarded) {
    const parts = forwarded.split(",");
    for (let index = parts.length - 1; index >= 0; index -= 1) {
      const ip = parseForwardedRfc7239(parts[index]!.trim());
      if (ip) return ip;
    }
  }

  const cfIp = request.headers.get("cf-connecting-ip")?.trim();
  if (cfIp) return cfIp;

  const direct = request.ip?.trim();
  return direct || null;
}

/** False only when the allowlist is enforced and the client is not allowed. */
export function isIpAllowlistAllowed(
  request: ClientIpSource,
  env: NodeJS.ProcessEnv = process.env,
): boolean {
  if (!isIpAllowlistEnforced(env)) return true;
  const allowedIps = parseAllowedIps(env.FLORA_ALLOWED_IPS);
  const clientIp = trustedClientIp(request);
  return Boolean(clientIp && allowedIps.includes(clientIp));
}
