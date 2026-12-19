/**
 * Lazy libsodium loader for the portable TypeScript FSCP codecs in the web app.
 *
 * The FSCP v1/v2 crypto itself lives in wasm, but the media-stream codec and the Argon2id
 * history-backup KDF are portable TS and refuse to run until a loader is installed. Loaded
 * lazily so pages without those paths never pay for the sumo bundle.
 */

import { configureSodiumLoader, type SodiumModule } from "@flora/client-core/fscp";

let sodiumLoaderConfigured = false;

/** Install the libsodium-wrappers-sumo loader exactly once. */
export async function ensureFscpSodium(): Promise<void> {
  if (sodiumLoaderConfigured) return;
  sodiumLoaderConfigured = true;
  configureSodiumLoader(async () => {
    const mod = await import("libsodium-wrappers-sumo");
    const sodium = (mod as { default?: unknown }).default ?? mod;
    return sodium as SodiumModule;
  });
}
