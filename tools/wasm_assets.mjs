#!/usr/bin/env node
/**
 * Builds one served route-group artifact for P5-3: the release wasm, the
 * wasm-bindgen glue and the first-party loader, arranged in an immutable hashed
 * directory with a verified hash manifest.
 *
 * Dev/evidence tooling. It writes only under `--out` (gitignored `artifacts/*`)
 * and the wasm target directory; the repository tree is not modified.
 *
 * Usage:
 *   node tools/wasm_assets.mjs --profile release --out artifacts/p5-3-assets/release \
 *     --target-dir D:/flora-p5-3-wasm
 *   node tools/wasm_assets.mjs --profile release --features hydrate \
 *     --out artifacts/p5-3-assets/release-ui
 *   node tools/wasm_assets.mjs --profile strict --out artifacts/p5-3-assets/strict
 *   node tools/wasm_assets.mjs --profile release --features chat \
 *     --route-group messaging --out artifacts/p6-2/chat-assets
 *
 * The output layout the shell serves and the loader resolves:
 *
 *   <out>/manifest.json
 *   <out>/<build>/flora_entry.js
 *   <out>/<build>/social_web_wasm_entry.js
 *   <out>/<build>/social_web_wasm_entry_bg.wasm
 *
 * `strict` is a debug build (`cfg!(debug_assertions)`): the entry rejects a
 * hydration contract mismatch instead of falling back to a full render, which
 * is how the dev/CI mismatch path is exercised in a browser.
 */

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, "..");

const PACKAGE = "social-web-wasm-entry";
const TARGET = "wasm32-unknown-unknown";
const LOADER_SOURCE = path.join(
  repoRoot,
  "apps/social_web/wasm_entry/loader/flora_entry.js",
);
const LOADER_FILE = "flora_entry.js";
const GLUE_FILE = "social_web_wasm_entry.js";
const WASM_FILE = "social_web_wasm_entry_bg.wasm";
const CRATE_WASM = "social_web_wasm_entry.wasm";
const ENTRY_ABI = 1;
const MANIFEST_SCHEMA = 1;
const LOADER_MAX_LINES = 500;
const LOADER_MAX_BYTES = 30 * 1024;
const FACADE_EXPORTS = [
  "entry_abi_version",
  "hydrate",
  "on_browser_event",
  "on_sw_message",
  "start",
];
const PROFILE_ARGUMENTS = {
  release: ["--release"],
  strict: [],
};

function valueOf(flag) {
  const index = process.argv.indexOf(flag);
  return index >= 0 ? process.argv[index + 1] : undefined;
}

const profile = valueOf("--profile") ?? "release";
if (!(profile in PROFILE_ARGUMENTS)) {
  throw new Error(`unknown --profile ${profile}; expected release or strict`);
}
const features = valueOf("--features") ?? "hydrate,core";
if (!["hydrate", "hydrate,core", "chat"].includes(features)) {
  throw new Error(
    `unknown --features ${features}; expected hydrate, hydrate,core or chat`,
  );
}
const routeGroup = valueOf("--route-group") ?? "social";
if (!/^[a-z][a-z0-9-]{0,31}$/.test(routeGroup)) {
  throw new Error(
    `invalid --route-group ${routeGroup}; expected a lowercase slug`,
  );
}
const outDir = path.resolve(
  repoRoot,
  valueOf("--out") ?? path.join("artifacts/p5-3-assets", profile),
);
const targetDir = path.resolve(
  valueOf("--target-dir") ?? path.join(repoRoot, "target"),
);
const wasmBindgen = valueOf("--wasm-bindgen") ?? "wasm-bindgen";

function run(command, args, options = {}) {
  execFileSync(command, args, {
    cwd: repoRoot,
    stdio: "inherit",
    ...options,
  });
}

function sha256(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

function loaderBudget(source) {
  const lines = source.split("\n").length;
  const bytes = Buffer.byteLength(source, "utf8");
  const problems = [];
  if (lines > LOADER_MAX_LINES) {
    problems.push(`loader has ${lines} lines; budget is ${LOADER_MAX_LINES}`);
  }
  if (bytes > LOADER_MAX_BYTES) {
    problems.push(`loader has ${bytes} bytes; budget is ${LOADER_MAX_BYTES}`);
  }
  return { lines, bytes, problems };
}

/**
 * Route-group export allowlist: the five facade names, linear memory and the
 * documented wasm-bindgen runtime symbols. Everything else is a domain leak.
 *
 * The runtime patterns come from the committed Leptos/wasm-bindgen graph:
 * closure/convert helpers (`wasm_bindgen_*`), the wasm-split marker and the
 * Web Streams externref shims (`intounderlying*`).
 */
const RUNTIME_EXPORT_PATTERNS = [
  /^__/,
  /^wasm_bindgen_/,
  /^_WASM_SPLIT_MARKER_/,
  /^into(underlyingbytesource|underlyingsink|underlyingsource)_/,
];

function isRuntimeExport(name) {
  return RUNTIME_EXPORT_PATTERNS.some((pattern) => pattern.test(name));
}

function verifyExports(wasmBytes) {
  const module = new WebAssembly.Module(wasmBytes);
  const names = WebAssembly.Module.exports(module)
    .map((entry) => entry.name)
    .sort();
  const unexpected = names.filter(
    (name) =>
      !FACADE_EXPORTS.includes(name) &&
      name !== "memory" &&
      !isRuntimeExport(name),
  );
  const missing = FACADE_EXPORTS.filter((name) => !names.includes(name));
  if (unexpected.length > 0) {
    throw new Error(
      `route-group wasm exports outside the facade: ${unexpected.join(", ")}`,
    );
  }
  if (missing.length > 0) {
    throw new Error(
      `route-group wasm is missing facade exports: ${missing.join(", ")}`,
    );
  }
  return names;
}

function main() {
  const cargo = [
    "build",
    "-p",
    PACKAGE,
    "--features",
    features,
    "--target",
    TARGET,
    "--target-dir",
    targetDir,
    ...PROFILE_ARGUMENTS[profile],
  ];
  run("cargo", cargo);

  const cargoOut = path.join(
    targetDir,
    TARGET,
    profile === "release" ? "release" : "debug",
  );
  const wasmFiles = readdirSync(cargoOut).filter((name) =>
    name.endsWith(".wasm"),
  );
  if (wasmFiles.length !== 1 || wasmFiles[0] !== CRATE_WASM) {
    throw new Error(
      `expected exactly ${CRATE_WASM} in ${cargoOut}; found ${wasmFiles.join(", ")}`,
    );
  }
  const crateWasm = path.join(cargoOut, CRATE_WASM);

  const bindgenOut = path.join(outDir, ".bindgen");
  rmSync(bindgenOut, { recursive: true, force: true });
  mkdirSync(bindgenOut, { recursive: true });
  run(wasmBindgen, [
    "--target",
    "web",
    "--no-typescript",
    "--out-dir",
    bindgenOut,
    crateWasm,
  ]);

  const generatedWasm = readdirSync(bindgenOut).filter((name) =>
    name.endsWith(".wasm"),
  );
  if (generatedWasm.length !== 1 || generatedWasm[0] !== WASM_FILE) {
    throw new Error(
      `wasm-bindgen must emit exactly ${WASM_FILE}; found ${generatedWasm.join(", ")}`,
    );
  }

  const loader = readFileSync(LOADER_SOURCE, "utf8");
  const budget = loaderBudget(loader);
  if (budget.problems.length > 0) {
    throw new Error(budget.problems.join("; "));
  }

  const assets = [
    {
      name: LOADER_FILE,
      role: "loader",
      content_type: "text/javascript; charset=utf-8",
      bytes: Buffer.from(loader, "utf8"),
    },
    {
      name: GLUE_FILE,
      role: "glue",
      content_type: "text/javascript; charset=utf-8",
      bytes: readFileSync(path.join(bindgenOut, GLUE_FILE)),
    },
    {
      name: WASM_FILE,
      role: "wasm",
      content_type: "application/wasm",
      bytes: readFileSync(path.join(bindgenOut, WASM_FILE)),
    },
  ];

  const exportNames = verifyExports(assets[2].bytes);

  const build = createHash("sha256")
    .update(
      assets.map((asset) => `${asset.name}:${sha256(asset.bytes)}`).join("\n"),
    )
    .digest("hex")
    .slice(0, 16);

  const buildDir = path.join(outDir, build);
  // A route group serves one build: drop stale hashed directories so an
  // outdated artifact can never be reached by path.
  for (const entry of readdirSync(outDir)) {
    if (/^[a-f0-9_-]{8,32}$/.test(entry)) {
      rmSync(path.join(outDir, entry), { recursive: true, force: true });
    }
  }
  rmSync(buildDir, { recursive: true, force: true });
  mkdirSync(buildDir, { recursive: true });
  const files = assets.map((asset) => {
    writeFileSync(path.join(buildDir, asset.name), asset.bytes);
    return {
      path: `${build}/${asset.name}`,
      role: asset.role,
      content_type: asset.content_type,
      sha256: sha256(asset.bytes),
      bytes: asset.bytes.length,
    };
  });
  const manifest = {
    schema: MANIFEST_SCHEMA,
    route_group: routeGroup,
    entry_abi: ENTRY_ABI,
    build,
    files,
  };
  writeFileSync(
    path.join(outDir, "manifest.json"),
    `${JSON.stringify(manifest, null, 2)}\n`,
  );
  rmSync(bindgenOut, { recursive: true, force: true });

  const wasmAsset = assets[2];
  const summary = {
    profile,
    features,
    route_group: routeGroup,
    build,
    out: outDir,
    manifest: path.join(outDir, "manifest.json"),
    loader: { lines: budget.lines, bytes: budget.bytes },
    wasm: {
      path: path.join(buildDir, WASM_FILE),
      raw_bytes: wasmAsset.bytes.length,
      gzip_bytes: gzipSync(wasmAsset.bytes, { level: 9 }).length,
      exports: exportNames,
    },
  };
  process.stdout.write(`${JSON.stringify(summary, null, 2)}\n`);
}

main();
