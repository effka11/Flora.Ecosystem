import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

/**
 * Harness of the wrapper alone: `src/index.ts` has no React Native UI imports and reaches the
 * native module through the optional Expo lookup, which the test replaces with a fake. The
 * `apps/mobile` suite only collects `lib/**`, so this config sets its own root and is run
 * explicitly:
 *
 *   npx vitest run --config modules/flora_audio/vitest.config.ts
 */
const moduleRoot = fileURLToPath(new URL(".", import.meta.url));

export default defineConfig({
  root: moduleRoot,
  test: {
    include: ["src/**/*.test.ts"],
    environment: "node",
  },
});
