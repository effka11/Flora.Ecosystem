import assert from "node:assert/strict";
import test from "node:test";
import { NextRequest } from "next/server";
import { middleware } from "../middleware";
import {
  isIpAllowlistAllowed,
  isIpAllowlistEnforced,
  parseAllowedIps,
  trustedClientIp,
} from "./ip_allowlist";

function requestWith(headers: Record<string, string>, ip?: string) {
  return { headers: new Headers(headers), ...(ip === undefined ? {} : { ip }) };
}

function envWith(values: Record<string, string | undefined>): NodeJS.ProcessEnv {
  return { NODE_ENV: "test", ...values };
}

test("trustedClientIp ignores client-controlled hops and prefers nginx headers", () => {
  assert.equal(
    trustedClientIp(
      requestWith({
        "x-real-ip": "198.51.100.9",
        "x-forwarded-for": "203.0.113.5, 198.51.100.9",
      }),
    ),
    "198.51.100.9",
  );

  assert.equal(
    trustedClientIp(
      requestWith({
        "x-forwarded-for": "203.0.113.5, 198.51.100.9",
      }),
    ),
    "198.51.100.9",
  );

  // A comma-joined X-Real-IP is not trusted; fall back to the last XFF hop.
  assert.equal(
    trustedClientIp(
      requestWith({
        "x-real-ip": "203.0.113.5, 198.51.100.9",
        "x-forwarded-for": "203.0.113.5, 198.51.100.9",
      }),
    ),
    "198.51.100.9",
  );

  assert.equal(
    trustedClientIp(
      requestWith({
        forwarded: "for=203.0.113.5, for=198.51.100.9;proto=https",
      }),
    ),
    "198.51.100.9",
  );

  assert.equal(trustedClientIp(requestWith({ "cf-connecting-ip": "198.51.100.9" })), "198.51.100.9");
  assert.equal(trustedClientIp(requestWith({}, "198.51.100.9")), "198.51.100.9");
  assert.equal(trustedClientIp(requestWith({})), null);
});

test("isIpAllowlistAllowed enforces the configured allowlist against the trusted hop", () => {
  const env = envWith({
    FLORA_ENFORCE_IP_ALLOWLIST: "1",
    FLORA_ALLOWED_IPS: "203.0.113.5, 198.51.100.9",
  });

  assert.equal(isIpAllowlistEnforced(envWith({})), false);
  assert.equal(isIpAllowlistEnforced(envWith({ FLORA_ENFORCE_IP_ALLOWLIST: "on" })), true);
  assert.deepEqual(parseAllowedIps(" 203.0.113.5 , , 198.51.100.9 "), [
    "203.0.113.5",
    "198.51.100.9",
  ]);

  // No allowlist env: enabled by default means an empty allowlist denies everyone.
  assert.equal(isIpAllowlistAllowed(requestWith({}), env), false);

  // First hop is forged; the nginx-appended real client IP is not allowed.
  assert.equal(
    isIpAllowlistAllowed(
      requestWith({ "x-forwarded-for": "203.0.113.5, 198.51.100.7" }),
      env,
    ),
    false,
  );
  assert.equal(
    isIpAllowlistAllowed(
      requestWith({ "x-real-ip": "198.51.100.9", "x-forwarded-for": "203.0.113.5, 198.51.100.9" }),
      env,
    ),
    true,
  );
  assert.equal(
    isIpAllowlistAllowed(requestWith({ "x-forwarded-for": "203.0.113.5" }), env),
    true,
  );
  assert.equal(isIpAllowlistAllowed(requestWith({}), envWith({})), true);
});

test("middleware gates page routes with the same trusted client IP", () => {
  const originalEnforce = process.env.FLORA_ENFORCE_IP_ALLOWLIST;
  const originalAllowed = process.env.FLORA_ALLOWED_IPS;
  try {
    process.env.FLORA_ENFORCE_IP_ALLOWLIST = "1";
    process.env.FLORA_ALLOWED_IPS = "203.0.113.5";

    const denied = middleware(
      new NextRequest("https://social.flora.example/feed", {
        headers: { "x-forwarded-for": "203.0.113.5, 198.51.100.7" },
      }),
    );
    assert.equal(denied.status, 403);

    const allowed = middleware(
      new NextRequest("https://social.flora.example/feed", {
        headers: { "x-real-ip": "203.0.113.5" },
      }),
    );
    assert.equal(allowed.status, 200);
  } finally {
    if (originalEnforce === undefined) delete process.env.FLORA_ENFORCE_IP_ALLOWLIST;
    else process.env.FLORA_ENFORCE_IP_ALLOWLIST = originalEnforce;
    if (originalAllowed === undefined) delete process.env.FLORA_ALLOWED_IPS;
    else process.env.FLORA_ALLOWED_IPS = originalAllowed;
  }
});
