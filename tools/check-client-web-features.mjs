#!/usr/bin/env node
// Feature-matrix gate for `flora-client-web`
// (next-architecture.md §8.1 «Web wasm-вход и сборки»; `documents/plan/w0b-scaffold-plan.md`
// §3 item P1-5).
//
// Usage:
//   node tools/check-client-web-features.mjs              # feature map + wasm-entry scan + builds
//   node tools/check-client-web-features.mjs --self-test  # inline feature-map samples, no cargo
//
// The gate reads `cargo metadata --no-deps` and asserts the profile map of the crate:
// `default` empty, `core` = request + state, `fscp` = `core` + the FSCP crates, `chat` absent.
// It then asserts that no `wasm-entry` path exists under the crate or under `apps/`, and builds
// the three profiles in order, stopping at the first failure.
//
// The `apps/` scan skips generated directories (`node_modules`, `.next`, `dist`, …): build
// output is not a deployment entry.

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** Crate under test. */
export const PACKAGE_NAME = "flora-client-web";

/** The only feature map the P1-5 profile contract allows (W2d adds no key here). */
export const EXPECTED_FEATURES = Object.freeze({
  default: Object.freeze([]),
  core: Object.freeze(["dep:flora-client-request", "dep:flora-client-state"]),
  fscp: Object.freeze([
    "core",
    "dep:fscp-client",
    "dep:flora-client-fscp-state",
  ]),
});

/** Profiles built by the gate, in order. */
export const BUILD_PROFILES = Object.freeze([
  Object.freeze({ label: "no-default-features", args: ["--no-default-features"] }),
  Object.freeze({ label: "core", args: ["--features", "core"] }),
  Object.freeze({ label: "fscp", args: ["--features", "fscp"] }),
]);

/** Path segment that must not exist under the crate or under `apps/`. */
export const WASM_ENTRY = "wasm-entry";

/** Generated directories the `apps/` scan does not descend into. */
export const SKIPPED_DIRECTORY_NAMES = Object.freeze([
  ".git",
  ".gradle",
  ".next",
  ".expo",
  "build",
  "dist",
  "node_modules",
  "Pods",
  "target",
]);

/** Machine-local prebuild stages of `apps/Mobile`; copies of the app tree, never sources. */
export const SKIPPED_DIRECTORY_PREFIXES = Object.freeze([".prebuild-"]);

function list(values) {
  if (!Array.isArray(values)) return String(values);
  return [...values].sort().join(", ");
}

function sameList(actual, expected) {
  if (!Array.isArray(actual)) return false;
  const left = [...actual].sort();
  const right = [...expected].sort();
  return left.length === right.length && left.every((item, at) => item === right[at]);
}

/**
 * Problems of a feature map against `expected`; an empty array means the map is exact.
 *
 * Pure: it never reads cargo or the filesystem, so `--self-test` and `node:test` can feed it
 * hand-written maps.
 */
export function checkFeatureMap(features, expected = EXPECTED_FEATURES) {
  const actual = features ?? {};
  const problems = [];
  const expectedNames = Object.keys(expected).sort();
  const actualNames = Object.keys(actual).sort();

  if (actualNames.join("\u0000") !== expectedNames.join("\u0000")) {
    problems.push(
      `feature keys are [${actualNames.join(", ")}]; expected exactly [${expectedNames.join(", ")}]`,
    );
  }

  if (!sameList(actual.default, [])) {
    problems.push(`feature \`default\` must stay empty; got [${list(actual.default)}]`);
  }

  for (const name of ["core", "fscp"]) {
    if (!sameList(actual[name], expected[name])) {
      problems.push(
        `feature \`${name}\` must be [${list(expected[name])}]; got [${list(actual[name])}]`,
      );
    }
  }

  if (Array.isArray(actual.fscp) && !actual.fscp.includes("core")) {
    problems.push("feature `fscp` must include `core`");
  }

  const chatEnabled =
    Object.hasOwn(actual, "chat") ||
    Object.values(actual).some(
      (values) =>
        Array.isArray(values) &&
        values.some((value) => value === "chat" || value === "dep:flora-client-chat"),
    );
  if (chatEnabled) {
    problems.push("feature `chat` is not part of the P1-5 profile set (it arrives in W2d)");
  }

  return problems;
}

/** The `flora-client-web` package of a `cargo metadata --no-deps` result. */
export function selectPackage(metadata, name = PACKAGE_NAME) {
  const found = (metadata.packages ?? []).find((item) => item.name === name);
  if (!found) {
    throw new Error(`cargo metadata is missing package ${name}`);
  }
  return found;
}

/** Load `cargo metadata --no-deps` for the workspace at `repoRoot`. */
export function loadCargoMetadata(repoRoot) {
  const raw = execFileSync(
    "cargo",
    ["metadata", "--format-version", "1", "--no-deps"],
    {
      cwd: repoRoot,
      encoding: "utf8",
      maxBuffer: 64 * 1024 * 1024,
      stdio: ["ignore", "pipe", "pipe"],
    },
  );
  return JSON.parse(raw);
}

/** Every `wasm-entry` path under `root`, absolute and sorted; a missing root has none. */
export function collectWasmEntryPaths(
  root,
  {
    skipDirectoryNames = SKIPPED_DIRECTORY_NAMES,
    skipDirectoryPrefixes = SKIPPED_DIRECTORY_PREFIXES,
  } = {},
) {
  const skipNames = new Set(skipDirectoryNames);
  const found = [];

  if (!existsSync(root)) return found;

  const walk = (directory) => {
    const entries = readdirSync(directory, { withFileTypes: true }).sort((left, right) =>
      left.name.localeCompare(right.name),
    );
    for (const entry of entries) {
      if (entry.name === WASM_ENTRY) {
        found.push(path.join(directory, entry.name));
        continue;
      }
      if (!entry.isDirectory()) continue;
      if (skipNames.has(entry.name)) continue;
      if (skipDirectoryPrefixes.some((prefix) => entry.name.startsWith(prefix))) continue;
      walk(path.join(directory, entry.name));
    }
  };

  walk(root);
  return found.sort();
}

/** Repo-relative `wasm-entry` paths of the crate directory and `apps/`; empty means none. */
export function findWasmEntryPaths({ repoRoot, crateDir }) {
  const found = [
    ...collectWasmEntryPaths(crateDir),
    ...collectWasmEntryPaths(path.join(repoRoot, "apps")),
  ];
  return found.map((absolute) =>
    path.relative(repoRoot, absolute).split(path.sep).join("/"),
  );
}

/** Run the non-build checks and return their findings; never exits. */
export function checkFeatureMatrix({ repoRoot, metadata }) {
  const packageJson = selectPackage(metadata ?? loadCargoMetadata(repoRoot));
  return {
    features: packageJson.features ?? {},
    problems: checkFeatureMap(packageJson.features),
    wasmEntries: findWasmEntryPaths({
      repoRoot,
      crateDir: path.dirname(packageJson.manifest_path),
    }),
  };
}

function profileMap({
  withChat = false,
  defaultFeatures = [],
  core = ["dep:flora-client-request", "dep:flora-client-state"],
  fscp = ["core", "dep:fscp-client", "dep:flora-client-fscp-state"],
} = {}) {
  const map = { default: defaultFeatures, core, fscp };
  if (withChat) map.chat = [];
  return map;
}

/** Inline feature-map samples (valid and invalid); throws on failure. */
export function runSelfTest() {
  const passed = [];

  assert.deepEqual(
    checkFeatureMap(profileMap()),
    [],
    "self-test: the P1-5 map must pass",
  );
  passed.push("valid map");

  assert.deepEqual(
    checkFeatureMap(profileMap({ core: [...profileMap().core].reverse() })),
    [],
    "self-test: feature order must not matter",
  );
  passed.push("order-insensitive");

  const invalid = [
    [
      "chat feature",
      profileMap({ withChat: true }),
      /feature keys are .*chat/,
    ],
    [
      "chat value",
      profileMap({ core: ["dep:flora-client-request", "dep:flora-client-state", "chat"] }),
      /feature `chat` is not part of the P1-5 profile set/,
    ],
    [
      "default enabled",
      profileMap({ defaultFeatures: ["core"] }),
      /feature `default` must stay empty/,
    ],
    [
      "core missing a dependency",
      profileMap({ core: ["dep:flora-client-request"] }),
      /feature `core` must be/,
    ],
    [
      "fscp without core",
      profileMap({ fscp: ["dep:fscp-client", "dep:flora-client-fscp-state"] }),
      /feature `fscp` must include `core`/,
    ],
  ];

  for (const [label, features, expectedProblem] of invalid) {
    const problems = checkFeatureMap(features);
    assert.ok(problems.length > 0, `self-test: ${label} must be rejected`);
    assert.ok(
      problems.some((problem) => expectedProblem.test(problem)),
      `self-test: ${label} must report ${expectedProblem}; got ${problems.join(" | ")}`,
    );
    passed.push(`reject ${label}`);
  }

  assert.ok(
    checkFeatureMap({}).length > 0,
    "self-test: an empty feature map must be rejected",
  );
  passed.push("reject empty map");

  return { passed: passed.length };
}

function runBuildProfile(repoRoot, profile) {
  execFileSync("cargo", ["build", "-p", PACKAGE_NAME, ...profile.args], {
    cwd: repoRoot,
    stdio: ["ignore", "inherit", "inherit"],
  });
}

function runCli(argv) {
  const repoRoot = path.resolve(
    path.dirname(fileURLToPath(import.meta.url)),
    "..",
  );
  const flags = argv.filter((argument) => argument.startsWith("-"));
  const unknown = flags.filter((flag) => flag !== "--self-test");

  if (unknown.length > 0) {
    console.error(
      `client-web-features: unknown argument(s): ${unknown.join(", ")}`,
    );
    console.error(
      "usage: node tools/check-client-web-features.mjs [--self-test]",
    );
    return 2;
  }

  try {
    if (flags.includes("--self-test")) {
      const { passed } = runSelfTest();
      console.log(`client-web-features self-test: ${passed} cases passed`);
      return 0;
    }

    const { problems, wasmEntries } = checkFeatureMatrix({ repoRoot });

    if (problems.length > 0) {
      for (const problem of problems) {
        console.error(`client-web-features: feature map: ${problem}`);
      }
      console.error(
        `client-web-features: ${problems.length} feature-map problem(s).`,
      );
      return 1;
    }

    if (wasmEntries.length > 0) {
      for (const entry of wasmEntries) {
        console.error(`client-web-features: wasm-entry path: ${entry}`);
      }
      console.error(
        `client-web-features: ${wasmEntries.length} wasm-entry path(s).`,
      );
      return 1;
    }

    for (const profile of BUILD_PROFILES) {
      runBuildProfile(repoRoot, profile);
      console.log(`client-web-features: build ${profile.label}: ok`);
    }

    console.log(
      `client-web-features: feature map exact (default, core, fscp); no wasm-entry; ` +
        `${BUILD_PROFILES.length} profiles built.`,
    );
    return 0;
  } catch (error) {
    console.error(
      `client-web-features: ${error instanceof Error ? error.message : String(error)}`,
    );
    return 1;
  }
}

const isMain =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (isMain) {
  process.exitCode = runCli(process.argv.slice(2));
}
