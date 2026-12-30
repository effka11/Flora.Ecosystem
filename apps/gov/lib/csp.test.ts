import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";

/**
 * Baseline guard for the CSP/security headers in `apps/gov/next.config.ts`.
 * Static source assertions are deterministic under the tsx test runner (the config
 * uses `import.meta.url` and Next's config loader, not plain `import`).
 */
function loadNextConfigText(): string {
  for (const candidate of [
    path.join(process.cwd(), "next.config.ts"),
    path.join(process.cwd(), "apps", "gov", "next.config.ts"),
  ]) {
    try {
      return readFileSync(candidate, "utf8");
    } catch {
      // try the next candidate
    }
  }
  throw new Error("next.config.ts not found relative to cwd");
}

test("CSP baseline directives stay locked in next.config.ts", () => {
  const source = loadNextConfigText();

  assert.match(source, /Content-Security-Policy/);
  assert.match(source, /default-src 'self'/);
  assert.match(source, /connect-src 'self'/);
  assert.match(source, /frame-ancestors 'none'/);
  assert.match(source, /object-src 'none'/);
  assert.match(source, /base-uri 'self'/);
  assert.match(source, /form-action 'self'/);
  assert.match(source, /'wasm-unsafe-eval'/);
  assert.match(source, /X-Content-Type-Options/);
  assert.match(source, /nosniff/);
  assert.match(source, /Permissions-Policy/);

  // HSTS stays production-only (emitted under the `isProd` conditional).
  assert.match(source, /Strict-Transport-Security/);
  assert.match(source, /includeSubDomains/);
  assert.match(source, /isProd/);

  // App Router inline bootstrap needs 'unsafe-inline'; eval is dev-only.
  assert.match(source, /'unsafe-inline'/);
  assert.match(source, /'unsafe-eval'/);
  // 'unsafe-eval' must stay inside the dev-only isProd branch.
  assert.ok(source.includes(`\${isProd ? "" : " 'unsafe-eval'"}`));
});
