import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

/**
 * Harness of the wrapper alone: `src/flora_files.ts` has no Expo imports, so the
 * cache-only contract is exercised with a fake native module. The `apps/mobile`
 * suite only collects `lib/**`, so this config sets its own root and is run
 * explicitly:
 *
 *   npx vitest run --config modules/flora_files/vitest.config.ts
 */
const moduleRoot = fileURLToPath(new URL(".", import.meta.url));

export default defineConfig({
  root: moduleRoot,
  test: {
    include: ["src/**/*.test.ts"],
    environment: "node",
  },
});
