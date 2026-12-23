import { spawnSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

/**
 * Build the `flora-client-web` wasm artifact the browser loads from `public/flora-client/`.
 *
 * Not part of `predev`/`prebuild`: the runtime treats the artifact as optional and falls back to
 * the legacy TS transport when it is absent (see `lib/realtime_wasm.ts`), so a checkout without a
 * Rust toolchain still runs the app. Requires `wasm-bindgen-cli` at the crate's exact version:
 *
 *   cargo install wasm-bindgen-cli --version 0.2.126 --locked
 *
 * Usage: `tsx ./scripts/build_flora_client_wasm.ts [core|fscp] [fcs2]` (default `core`).
 *
 * `fcs2` is the only additive feature a profile may carry (`FCS2-5a`): the `fscp` artifact is
 * rebuilt with `--features fscp,fcs2` and keeps its directory and path, so the facade URL does not
 * change and the default `core` artifact stays byte-identical.
 *
 * Layout: the default `core` profile keeps `public/flora-client/flora_client_web.*` — the file the
 * realtime loader asks for — and other profiles are written to `public/flora-client/<profile>/`.
 * One directory per profile means a non-default build can never overwrite the served `core`
 * artifact, and each facade points at its own path: the FSCP facade loads
 * `/flora-client/fscp/flora_client_web.js` (`@flora/client-core/fscp/wasm`).
 */

const profile = process.argv[2] === "fscp" ? "fscp" : "core";

/** Features a profile build may add on top of the profile name; `fcs2` is the only one. */
const ADDITIVE_FEATURES = ["fcs2"];

const requested = process.argv.slice(3);
const unknown = requested.filter((feature) => !ADDITIVE_FEATURES.includes(feature));
if (unknown.length > 0) {
  process.stderr.write(
    `unknown feature(s): ${unknown.join(", ")}; usage: build_flora_client_wasm.ts [core|fscp] [fcs2]\n`,
  );
  process.exit(2);
}
const features = [profile, ...requested, "bindings"].join(",");

const here = dirname(fileURLToPath(import.meta.url));
const webRoot = resolve(here, "..");
const repoRoot = resolve(webRoot, "..", "..");

const build = spawnSync(
  "cargo",
  [
    "build",
    "-p",
    "flora-client-web",
    "--target",
    "wasm32-unknown-unknown",
    "--release",
    "--features",
    features,
  ],
  { cwd: repoRoot, encoding: "utf8", stdio: "inherit", shell: process.platform === "win32" },
);
if (build.status !== 0) process.exit(build.status ?? 1);

const metadata = spawnSync("cargo", ["metadata", "--no-deps", "--format-version", "1"], {
  cwd: repoRoot,
  encoding: "utf8",
  shell: process.platform === "win32",
});
if (metadata.status !== 0) {
  process.stderr.write(metadata.stderr);
  process.exit(metadata.status ?? 1);
}
const targetDirectory = JSON.parse(metadata.stdout) as { target_directory: string };
const source = join(
  targetDirectory.target_directory,
  "wasm32-unknown-unknown",
  "release",
  "flora_client_web.wasm",
);

const outputDirectory =
  profile === "core"
    ? join(webRoot, "public", "flora-client")
    : join(webRoot, "public", "flora-client", profile);
mkdirSync(outputDirectory, { recursive: true });

const bindgen = spawnSync(
  "wasm-bindgen",
  ["--target", "web", "--out-dir", outputDirectory, "--out-name", "flora_client_web", source],
  { cwd: repoRoot, encoding: "utf8", stdio: "inherit", shell: process.platform === "win32" },
);
process.exit(bindgen.status ?? 1);
