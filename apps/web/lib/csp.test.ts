import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";

/**
 * Baseline guard for the CSP/security headers in `apps/web/next.config.ts`.
 * Static source assertions are deterministic under the tsx test runner (the config
 * uses `import.meta.url` and Next's config loader, not plain `import`).
 */
function loadNextConfigText(): string {
  for (const candidate of [
    path.join(process.cwd(), "next.config.ts"),
    path.join(process.cwd(), "apps", "Web", "next.config.ts"),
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

  assert.match(source, /frame-ancestors 'none'/);
  assert.match(source, /object-src 'none'/);
  assert.match(source, /base-uri 'self'/);
  assert.match(source, /form-action 'self'/);
  assert.match(source, /X-Content-Type-Options/);
  assert.match(source, /nosniff/);

  // HSTS stays production-only (emitted under the `isProd` conditional).
  assert.match(source, /Strict-Transport-Security/);
  assert.match(source, /includeSubDomains/);
  assert.match(source, /isProd/);

  // Stage 2B nonce/strict-dynamic is intentionally deferred: the baseline still
  // permits Next.js inline bootstrap; eval stays dev-only (Next dev / React Refresh).
  assert.match(source, /'unsafe-inline'/);
  assert.match(source, /'wasm-unsafe-eval'/);
  assert.ok(source.includes(`\${isProd ? "" : " 'unsafe-eval'"}`));
});
