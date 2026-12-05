#!/usr/bin/env node
// Feature-matrix gate for `flora-client-web`
// (next_architecture.md §8.1 «Web wasm-вход и сборки»; `documents/plan/w0b_scaffold_plan.md`
// §3 item P1-5).
//
// Usage:
//   node tools/check_client_web_features.mjs              # feature map + wasm-entry scan + builds
//   node tools/check_client_web_features.mjs --self-test  # inline feature-map samples, no cargo
//
// The gate reads `cargo metadata --no-deps` and asserts the profile map of the crate:
// `default` empty, `core` = the transport crates + the web platform crates, `fscp` = `core` + the
// FSCP crates, `chat` absent. `flora-client-web` stays a library: it must never contain a
// `wasm-entry` path.
//
// Stage 2B (P5-3) adds exactly one route-group entry, `apps/social_web/wasm_entry`. The gate
// asserts the exact entry set, one `cdylib` per entry, the `core`/`hydrate`/`default` features and
// the `flora-client-web` + `social-web-view` dependencies; a second `cdylib` under `apps/` fails.
//
// Builds, in order, stopping at the first failure:
//   * the three profiles on the host (`BUILD_PROFILES`) — `cargo build -p flora-client-web …`;
//   * the `default`, `core` and `fscp` profiles for `wasm32-unknown-unknown` (`WASM_PROFILES`), then
//     three dependency-graph assertions on those wasm feature sets: `default` pulls no crate at all,
//     `core` pulls no `fscp*` crate and `core` enables no `flora_client/native-session` feature
//     (`token_lifecycle.md` §1: web is token-free).
//
// No wasm profile is blocked today: `fscp-crypto` declares `getrandom` 0.2 with its `js` backend
// for `wasm32`, which is what `rand_core`/`crypto-common` need there, and the crate's wasm target
// block enables `uuid`'s `js` backend through the `fscp` feature. `WASM_BLOCKED_PROFILES` stays as
// the single switch for a future gap so a blocker is visible in CI output, not silent.
//
// The `apps/` scan skips generated directories (`node_modules`, `.next`, `dist`, …): build
// output is not a deployment entry.

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** Crate under test. */
export const PACKAGE_NAME = "flora-client-web";

/** The only feature map the profile contract allows (W2d adds no key here). */
export const EXPECTED_FEATURES = Object.freeze({
  default: Object.freeze([]),
  bindings: Object.freeze(["core"]),
  core: Object.freeze([
    "dep:flora-client",
    "dep:flora-client-request",
    "dep:flora-client-state",
    "dep:js-sys",
    "dep:wasm-bindgen",
    "dep:wasm-bindgen-futures",
    "dep:web-sys",
  ]),
  fscp: Object.freeze([
    "core",
    "dep:fscp-client",
    "dep:fscp-crypto",
    "dep:flora-client-fscp",
    "dep:flora-client-fscp-state",
    "dep:serde_json",
    "dep:thiserror",
    "dep:uuid",
  ]),
  // FCS2-5a: the v2 web path is a passthrough layered on `fscp`; the storage seam needs
  // `flora-client-fscp/fcs2` for the v2 ports and device material, and the sealed v2 state
  // format needs `serde` plus `zeroize` for the private halves.
  fcs2: Object.freeze([
    "fscp",
    "fscp-client/fcs2",
    "flora-client-fscp/fcs2",
    "dep:serde",
    "dep:zeroize",
  ]),
});

/** Profiles built by the gate on the host, in order. */
export const BUILD_PROFILES = Object.freeze([
  Object.freeze({
    label: "no-default-features",
    args: ["--no-default-features"],
  }),
  Object.freeze({ label: "core", args: ["--features", "core"] }),
  Object.freeze({ label: "fscp", args: ["--features", "fscp"] }),
  Object.freeze({ label: "fcs2", args: ["--features", "fscp,fcs2"] }),
]);

/** Profiles additionally built for `wasm32-unknown-unknown`, in order. */
export const WASM_PROFILES = Object.freeze([
  Object.freeze({ label: "default", args: ["--no-default-features"] }),
  Object.freeze({ label: "core", args: ["--features", "core"] }),
  Object.freeze({ label: "fscp", args: ["--features", "fscp"] }),
  Object.freeze({ label: "fcs2", args: ["--features", "fscp,fcs2"] }),
]);

/**
 * Wasm profiles this slice cannot build, with the reason. Reported by the gate so the gap is
 * visible in CI output rather than silent; each entry carries the `args` that would build it.
 */
export const WASM_BLOCKED_PROFILES = Object.freeze([]);

/** Wasm target triple the gate builds for. */
export const WASM_TARGET = "wasm32-unknown-unknown";

/** Crate-name prefixes that must not appear in the `core` wasm dependency graph. */
export const FORBIDDEN_CORE_PREFIXES = Object.freeze(["fscp"]);

/**
 * `flora-client` features the `core` wasm graph must not enable.
 *
 * `native-session` carries `TokenStore`/`SessionTransport`; `token_lifecycle.md` §1 keeps web
 * token-free, so the browser artifact must not even name those types.
 */
export const FORBIDDEN_CLIENT_FEATURES = Object.freeze(["native-session"]);

/** Path segment that must not exist under `flora-client-web`. */
export const WASM_ENTRY = "wasm_entry";

/**
 * The exact Stage 2B route-group entries (P5-3). A second entry needs a route-group decision
 * and an update to this list; the gate fails on extra and missing paths both ways.
 */
export const EXPECTED_WASM_ENTRIES = Object.freeze([
  "apps/social_web/wasm_entry",
]);

/** Features the entry manifest must declare. */
export const WASM_ENTRY_FEATURES = Object.freeze([
  "core",
  "default",
  "hydrate",
]);

/** Internal crates the entry must compose (UI + client domain in one artifact). */
export const WASM_ENTRY_DEPENDENCIES = Object.freeze([
  "flora-client-web",
  "social-web-view",
]);

/**
 * First-party loader of the route-group artifact (`budgets.md`: JS glue
 * ≤ 500 lines / ≤ 30 KB; third-party transfer is a separate budget).
 */
export const LOADER_PATH = "apps/social_web/wasm_entry/loader/flora_entry.js";

/** Line budget for the loader. */
export const LOADER_MAX_LINES = 500;

/** Byte budget for the loader. */
export const LOADER_MAX_BYTES = 30 * 1024;

/**
 * Checks the loader against the JS-glue budget.
 *
 * @param {string} source loader source
 * @returns {string[]} problems, empty when the budget holds
 */
export function checkLoaderBudget(source) {
  const problems = [];
  const lines = source.split("\n").length;
  const bytes = Buffer.byteLength(source, "utf8");
  if (lines > LOADER_MAX_LINES) {
    problems.push(`loader has ${lines} lines; budget is ${LOADER_MAX_LINES}`);
  }
  if (bytes > LOADER_MAX_BYTES) {
    problems.push(`loader has ${bytes} bytes; budget is ${LOADER_MAX_BYTES}`);
  }
  return problems;
}

/**
 * Router behaviors the loader must implement. The router parses fetched
 * documents through the named `flora-router` Trusted Types policy and copies
 * nodes, so it never executes markup.
 */
export const LOADER_ROUTER_REQUIRED = Object.freeze([
  "AbortController",
  "DOMParser",
  "closest(",
  "createHTML",
  "createPolicy",
  "fetch(",
  "flora-router",
  "importNode",
  "popstate",
  "pushState",
  "replaceWith",
]);

/** Raw-HTML or eval sinks the loader must not contain. */
export const LOADER_FORBIDDEN_SINKS = Object.freeze([
  "innerHTML",
  "outerHTML",
  "insertAdjacentHTML",
  "document.write",
  "eval(",
  "new Function",
]);

/**
 * Checks the loader's router contract: required navigation and parser-policy
 * primitives are present and no raw-HTML/eval sink slipped into the client
 * path.
 *
 * @param {string} source loader source
 * @returns {string[]} problems, empty when the contract holds
 */
export function checkLoaderRouterContract(source) {
  const problems = [];
  for (const token of LOADER_FORBIDDEN_SINKS) {
    if (source.includes(token)) {
      problems.push(`loader uses a raw-HTML/eval sink: ${token}`);
    }
  }
  for (const token of LOADER_ROUTER_REQUIRED) {
    if (!source.includes(token)) {
      problems.push(`loader router is missing ${token}`);
    }
  }
  return problems;
}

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

/** Machine-local prebuild stages of `apps/mobile`; copies of the app tree, never sources. */
export const SKIPPED_DIRECTORY_PREFIXES = Object.freeze([".prebuild-"]);

function list(values) {
  if (!Array.isArray(values)) return String(values);
  return [...values].sort().join(", ");
}

function sameList(actual, expected) {
  if (!Array.isArray(actual)) return false;
  const left = [...actual].sort();
  const right = [...expected].sort();
  return (
    left.length === right.length && left.every((item, at) => item === right[at])
  );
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
    problems.push(
      `feature \`default\` must stay empty; got [${list(actual.default)}]`,
    );
  }

  for (const name of ["bindings", "core", "fscp", "fcs2"]) {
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
        values.some(
          (value) => value === "chat" || value === "dep:flora-client-chat",
        ),
    );
  if (chatEnabled) {
    problems.push(
      "feature `chat` is not part of the profile set (it arrives in W2d)",
    );
  }

  return problems;
}

/** Every package name in the output of `cargo tree --prefix none`. */
export function packageNamesFromTree(treeText) {
  const names = new Set();
  for (const rawLine of String(treeText ?? "").split(/\r?\n/)) {
    const match = /^([A-Za-z0-9_.-]+) v[0-9]/.exec(rawLine.trim());
    if (match) names.add(match[1]);
  }
  return [...names].sort();
}

/** Package names of `packages` starting with one of `prefixes`. */
export function packagesWithPrefix(packages, prefixes) {
  return [...packages]
    .filter((name) => prefixes.some((prefix) => name.startsWith(prefix)))
    .sort();
}

/** Every `flora-client` feature named in the output of `cargo tree --edges features`. */
export function clientFeaturesFromTree(treeText) {
  const features = new Set();
  for (const rawLine of String(treeText ?? "").split(/\r?\n/)) {
    const match = /flora-client feature "([^"]+)"$/.exec(rawLine.trim());
    if (match) features.add(match[1]);
  }
  return [...features].sort();
}

/** Features of `forbidden` that the tree enables. */
export function forbiddenClientFeatures(
  treeText,
  forbidden = FORBIDDEN_CLIENT_FEATURES,
) {
  const enabled = new Set(clientFeaturesFromTree(treeText));
  return [...forbidden].filter((feature) => enabled.has(feature)).sort();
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
    const entries = readdirSync(directory, { withFileTypes: true }).sort(
      (left, right) => left.name.localeCompare(right.name),
    );
    for (const entry of entries) {
      if (entry.name === WASM_ENTRY) {
        found.push(path.join(directory, entry.name));
        continue;
      }
      if (!entry.isDirectory()) continue;
      if (skipNames.has(entry.name)) continue;
      if (skipDirectoryPrefixes.some((prefix) => entry.name.startsWith(prefix)))
        continue;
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

/**
 * Problems of the route-group entry set: exactly `expected`, none inside the library crate.
 *
 * Pure: paths are repo-relative posix strings.
 */
export function checkWasmEntryPaths({
  actual,
  expected = EXPECTED_WASM_ENTRIES,
  crateDir,
}) {
  const problems = [];
  const sortedActual = [...actual].sort();
  const sortedExpected = [...expected].sort();
  if (sortedActual.join("\u0000") !== sortedExpected.join("\u0000")) {
    problems.push(
      `wasm-entry paths are [${sortedActual.join(", ")}]; expected exactly [${sortedExpected.join(", ")}]`,
    );
  }
  if (crateDir) {
    const prefix = `${crateDir.replace(/\\/g, "/")}/`;
    for (const entry of actual) {
      if (entry.startsWith(prefix)) {
        problems.push(
          `${PACKAGE_NAME} must stay a library; found an entry at ${entry}`,
        );
      }
    }
  }
  return problems;
}

/** Normalizes a `cargo metadata` manifest path to repo-relative posix. */
export function metadataPath(manifestPath, repoRoot) {
  const relative = path.relative(repoRoot, manifestPath);
  return relative.split(path.sep).join("/");
}

/** Problems of one entry package against the P5-3 entry contract. */
export function checkWasmEntryPackage(pkg) {
  const problems = [];
  const cdylibTargets = (pkg.targets ?? []).filter((target) =>
    (target.crate_types ?? []).includes("cdylib"),
  );
  if (cdylibTargets.length !== 1) {
    problems.push(
      `${pkg.name}: expected exactly one cdylib target; got ${cdylibTargets.length}`,
    );
  }
  const features = pkg.features ?? {};
  for (const name of WASM_ENTRY_FEATURES) {
    if (!Object.hasOwn(features, name)) {
      problems.push(`${pkg.name}: missing feature \`${name}\``);
    }
  }
  const dependencies = new Set(
    (pkg.dependencies ?? [])
      .filter((dependency) => !dependency.kind || dependency.kind === "normal")
      .map((dependency) => dependency.name),
  );
  for (const name of WASM_ENTRY_DEPENDENCIES) {
    if (!dependencies.has(name)) {
      problems.push(`${pkg.name}: missing dependency \`${name}\``);
    }
  }
  return problems;
}

/** Package names with a cdylib target under `apps/`; one per route group is the cap. */
export function appCdylibPackages(packages, repoRoot) {
  return [...packages]
    .filter((pkg) => {
      const relative = metadataPath(pkg.manifest_path, repoRoot);
      return (
        relative.startsWith("apps/") &&
        (pkg.targets ?? []).some((target) =>
          (target.crate_types ?? []).includes("cdylib"),
        )
      );
    })
    .map((pkg) => pkg.name)
    .sort();
}

/** Entry packages of a `cargo metadata` result, keyed by repo-relative entry path. */
export function wasmEntryPackages({ packages, repoRoot, entries }) {
  const byManifest = new Map(
    packages.map((pkg) => [metadataPath(pkg.manifest_path, repoRoot), pkg]),
  );
  return entries.map((entry) => ({
    entry,
    pkg: byManifest.get(`${entry}/Cargo.toml`),
  }));
}

/** Run the non-build checks and return their findings; never exits. */
export function checkFeatureMatrix({ repoRoot, metadata }) {
  const loaded = metadata ?? loadCargoMetadata(repoRoot);
  const packageJson = selectPackage(loaded);
  const wasmEntries = findWasmEntryPaths({
    repoRoot,
    crateDir: path.dirname(packageJson.manifest_path),
  });
  const crateDir = metadataPath(
    path.dirname(packageJson.manifest_path),
    repoRoot,
  );
  const entryProblems = checkWasmEntryPaths({
    actual: wasmEntries,
    crateDir,
  });
  const entries = wasmEntryPackages({
    packages: loaded.packages ?? [],
    repoRoot,
    entries: EXPECTED_WASM_ENTRIES,
  });
  const appCdylibs = appCdylibPackages(loaded.packages ?? [], repoRoot);
  const expectedPackageNames = entries
    .map(({ pkg }) => pkg?.name)
    .filter(Boolean);
  if (
    appCdylibs.join("\u0000") !==
    [...expectedPackageNames].sort().join("\u0000")
  ) {
    entryProblems.push(
      `cdylib packages under apps/ are [${appCdylibs.join(", ")}]; expected exactly [${[...expectedPackageNames].sort().join(", ")}]`,
    );
  }
  for (const { entry, pkg } of entries) {
    if (!pkg) {
      entryProblems.push(`${entry}: no Cargo package at this path`);
      continue;
    }
    entryProblems.push(...checkWasmEntryPackage(pkg));
  }
  return {
    features: packageJson.features ?? {},
    problems: checkFeatureMap(packageJson.features),
    wasmEntries,
    entryProblems,
  };
}

function profileMap({
  withChat = false,
  defaultFeatures = [],
  bindings = [...EXPECTED_FEATURES.bindings],
  core = [...EXPECTED_FEATURES.core],
  fscp = [...EXPECTED_FEATURES.fscp],
  fcs2 = [...EXPECTED_FEATURES.fcs2],
} = {}) {
  const map = { default: defaultFeatures, bindings, core, fscp, fcs2 };
  if (withChat) map.chat = [];
  return map;
}

/** Inline feature-map samples (valid and invalid); throws on failure. */
export function runSelfTest() {
  const passed = [];

  assert.deepEqual(
    checkFeatureMap(profileMap()),
    [],
    "self-test: the profile map must pass",
  );
  passed.push("valid map");

  assert.deepEqual(
    checkFeatureMap(profileMap({ core: [...profileMap().core].reverse() })),
    [],
    "self-test: feature order must not matter",
  );
  passed.push("order-insensitive");

  const invalid = [
    ["chat feature", profileMap({ withChat: true }), /feature keys are .*chat/],
    [
      "chat value",
      profileMap({ core: [...profileMap().core, "chat"] }),
      /feature `chat` is not part of the profile set/,
    ],
    [
      "bindings value",
      profileMap({ bindings: ["core", "dep:flora-client"] }),
      /feature `bindings` must be/,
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

  assert.deepEqual(
    packageNamesFromTree(
      "flora-client-web v0.15.0-alpha (path+file:///repo/x)\n",
    ),
    ["flora-client-web"],
    "self-test: a lone crate tree yields its name",
  );
  passed.push("tree names");

  assert.deepEqual(
    packagesWithPrefix(
      ["flora-client-web", "fscp-client", "flora-client"],
      FORBIDDEN_CORE_PREFIXES,
    ),
    ["fscp-client"],
    "self-test: only the fscp prefix is forbidden",
  );
  passed.push("fscp prefix match");

  assert.deepEqual(
    clientFeaturesFromTree(
      [
        "flora-client v0.15.0-alpha (path+file:///repo/x)",
        '└── flora-client feature "default"',
        '    └── flora-client feature "native-session"',
      ].join("\n"),
    ),
    ["default", "native-session"],
    "self-test: feature lines are read from the tree",
  );
  assert.deepEqual(
    forbiddenClientFeatures('flora-client feature "native-session"'),
    ["native-session"],
    "self-test: the native token feature is forbidden on web",
  );
  assert.deepEqual(
    forbiddenClientFeatures('flora-client feature "default"'),
    [],
    "self-test: a clean graph reports no forbidden feature",
  );
  passed.push("forbidden client features");

  return { passed: passed.length };
}

function runCargo(repoRoot, args) {
  execFileSync("cargo", args, {
    cwd: repoRoot,
    stdio: ["ignore", "inherit", "inherit"],
  });
}

function buildProfile(repoRoot, profile, extraArgs = []) {
  runCargo(repoRoot, [
    "build",
    "-p",
    PACKAGE_NAME,
    ...profile.args,
    ...extraArgs,
  ]);
}

/** Package names of the `flora-client-web` dependency graph for one profile and target. */
function dependencyPackages(repoRoot, profile, target) {
  const raw = execFileSync(
    "cargo",
    [
      "tree",
      "-p",
      PACKAGE_NAME,
      ...profile.args,
      "--target",
      target,
      "--edges",
      "normal",
      "--prefix",
      "none",
    ],
    {
      cwd: repoRoot,
      encoding: "utf8",
      maxBuffer: 64 * 1024 * 1024,
      stdio: ["ignore", "pipe", "pipe"],
    },
  );
  return packageNamesFromTree(raw);
}

/** `cargo tree --edges features` output of the `flora-client-web` graph. */
function dependencyFeatureTree(repoRoot, profile, target) {
  return execFileSync(
    "cargo",
    [
      "tree",
      "-p",
      PACKAGE_NAME,
      ...profile.args,
      "--target",
      target,
      "--edges",
      "features",
      "--prefix",
      "none",
    ],
    {
      cwd: repoRoot,
      encoding: "utf8",
      maxBuffer: 64 * 1024 * 1024,
      stdio: ["ignore", "pipe", "pipe"],
    },
  );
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
      "usage: node tools/check_client_web_features.mjs [--self-test]",
    );
    return 2;
  }

  try {
    if (flags.includes("--self-test")) {
      const { passed } = runSelfTest();
      console.log(`client-web-features self-test: ${passed} cases passed`);
      return 0;
    }

    const { problems, wasmEntries, entryProblems } = checkFeatureMatrix({
      repoRoot,
    });

    if (problems.length > 0) {
      for (const problem of problems) {
        console.error(`client-web-features: feature map: ${problem}`);
      }
      console.error(
        `client-web-features: ${problems.length} feature-map problem(s).`,
      );
      return 1;
    }

    if (entryProblems.length > 0) {
      for (const problem of entryProblems) {
        console.error(`client-web-features: wasm-entry: ${problem}`);
      }
      console.error(
        `client-web-features: ${entryProblems.length} wasm-entry problem(s).`,
      );
      return 1;
    }

    console.log(
      `client-web-features: wasm-entry paths: [${wasmEntries.join(", ")}]`,
    );

    const loaderFile = path.join(repoRoot, LOADER_PATH);
    if (!existsSync(loaderFile)) {
      console.error(`client-web-features: loader missing: ${LOADER_PATH}`);
      return 1;
    }
    const loaderProblems = checkLoaderBudget(readFileSync(loaderFile, "utf8"));
    if (loaderProblems.length > 0) {
      for (const problem of loaderProblems) {
        console.error(`client-web-features: loader: ${problem}`);
      }
      return 1;
    }
    const routerProblems = checkLoaderRouterContract(
      readFileSync(loaderFile, "utf8"),
    );
    if (routerProblems.length > 0) {
      for (const problem of routerProblems) {
        console.error(`client-web-features: loader router: ${problem}`);
      }
      return 1;
    }
    console.log(
      `client-web-features: loader ${LOADER_PATH}: budget ok (≤${LOADER_MAX_LINES} lines, ≤${LOADER_MAX_BYTES} B); router contract ok`,
    );

    for (const profile of BUILD_PROFILES) {
      buildProfile(repoRoot, profile);
      console.log(`client-web-features: build ${profile.label} (host): ok`);
    }

    for (const profile of WASM_PROFILES) {
      buildProfile(repoRoot, profile, ["--target", WASM_TARGET]);
      const packages = dependencyPackages(repoRoot, profile, WASM_TARGET);
      console.log(
        `client-web-features: build ${profile.label} (${WASM_TARGET}): ok ` +
          `(${packages.length} crate(s) linked)`,
      );
    }

    // `default` links nothing but the crate itself: a default build must not drag a domain or
    // platform crate into the wasm artifact.
    const defaultPackages = dependencyPackages(
      repoRoot,
      WASM_PROFILES[0],
      WASM_TARGET,
    );
    if (defaultPackages.length !== 1 || defaultPackages[0] !== PACKAGE_NAME) {
      console.error(
        `client-web-features: \`default\` must link only ${PACKAGE_NAME}; got [${defaultPackages.join(", ")}]`,
      );
      return 1;
    }

    // `core` links no FSCP crate (`next_architecture.md` §8.1: CI проверяет отсутствие
    // FSCP-символов в `core`).
    const corePackages = dependencyPackages(
      repoRoot,
      WASM_PROFILES[1],
      WASM_TARGET,
    );
    const fscpPackages = packagesWithPrefix(
      corePackages,
      FORBIDDEN_CORE_PREFIXES,
    );
    if (fscpPackages.length > 0) {
      console.error(
        `client-web-features: \`core\` must link no FSCP crate; got [${fscpPackages.join(", ")}]`,
      );
      return 1;
    }

    // `core` must not enable `flora_client/native-session`: the web artifact has no token surface.
    const coreFeatures = dependencyFeatureTree(
      repoRoot,
      WASM_PROFILES[1],
      WASM_TARGET,
    );
    const forbiddenFeatures = forbiddenClientFeatures(coreFeatures);
    if (forbiddenFeatures.length > 0) {
      console.error(
        `client-web-features: \`core\` must not enable flora-client feature(s) [${forbiddenFeatures.join(", ")}]`,
      );
      return 1;
    }

    for (const blocked of WASM_BLOCKED_PROFILES) {
      console.log(
        `client-web-features: wasm ${blocked.label}: not built — ${blocked.reason}`,
      );
    }

    console.log(
      `client-web-features: feature map exact (default, bindings, core, fscp, fcs2); ` +
        `route-group entry [${wasmEntries.join(", ")}]; ` +
        `${BUILD_PROFILES.length} profiles built (host); ` +
        `${WASM_PROFILES.length} built for ${WASM_TARGET} with no FSCP crate and no ` +
        `[${FORBIDDEN_CLIENT_FEATURES.join(", ")}] feature in \`core\`.`,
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
