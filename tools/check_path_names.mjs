#!/usr/bin/env node
// ADR-25 path gate: every tracked path is snake_case except objective exceptions.
// Usage: node tools/check_path_names.mjs [--self-test]
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";

export const MANDATORY_BASENAMES = Object.freeze([
  "Cargo.toml",
  "Cargo.lock",
  "package.json",
  "package-lock.json",
  "tsconfig.json",
  "next.config.ts",
  "next.config.js",
  "next-env.d.ts",
  "rust-toolchain.toml",
  "deny.toml",
  "Dockerfile",
  "docker-compose.yml",
  "docker-compose.yaml",
  "compose.yaml",
  ".gitignore",
  ".gitattributes",
  ".gitmodules",
  ".nvmrc",
  ".dockerignore",
  ".editorconfig",
  ".prettierrc",
  ".prettierignore",
  ".eslintrc",
  ".eslintrc.json",
  ".eslintrc.js",
  ".eslintrc.cjs",
  ".eslintignore",
  ".npmrc",
  ".watchmanconfig",
  ".flowconfig",
  ".babelrc",
  "eslint.config.mjs",
  "eslint.config.js",
  "jest.config.js",
  "jest.config.ts",
  "jest.config.mjs",
  "playwright.config.ts",
  "vitest.config.ts",
  "metro.config.js",
  "babel.config.js",
  "app.config.ts",
  "app.json",
  "eas.json",
  "expo-env.d.ts",
  "google-services.json",
  "GoogleService-Info.plist",
  "Info.plist",
  "AndroidManifest.xml",
  "build.gradle",
  "build.gradle.kts",
  "settings.gradle",
  "settings.gradle.kts",
  "gradle.properties",
  "CMakeLists.txt",
  "gradle-wrapper.properties",
  "gradlew",
  "gradlew.bat",
  "proguard-rules.pro",
  "Podfile",
  "Podfile.lock",
  "project.pbxproj",
  "Package.swift",
  "Package.resolved",
  "expo-module.config.json",
  "unimodule.json",
  "SKILL.md",
  // Documentation/legal names are lowercase (agents.md, ADR-25); snake stems pass
  // without allowlisting, so an uppercase README/AGENTS/CLAUDE/LICENSE is a violation.
  "version",
  "config.toml",
  "hooks.json",
  "settings.json",
  "tasks.json",
  "extensions.json",
  "launch.json",
  "keybindings.json",
]);

export const NEXT_RESERVED = Object.freeze([
  "page.tsx",
  "page.js",
  "page.jsx",
  "page.mdx",
  "layout.tsx",
  "layout.js",
  "layout.jsx",
  "template.tsx",
  "template.js",
  "default.tsx",
  "default.js",
  "loading.tsx",
  "loading.js",
  "error.tsx",
  "error.js",
  "global-error.tsx",
  "global-error.js",
  "not-found.tsx",
  "not-found.js",
  "route.ts",
  "route.js",
  "middleware.ts",
  "middleware.js",
  "instrumentation.ts",
  "instrumentation.js",
  "sitemap.ts",
  "sitemap.js",
  "robots.ts",
  "robots.js",
  "manifest.ts",
  "manifest.js",
  "opengraph-image.tsx",
  "opengraph-image.js",
  "twitter-image.tsx",
  "twitter-image.js",
  "icon.tsx",
  "icon.js",
  "apple-icon.tsx",
  "apple-icon.js",
  "favicon.ico",
  "icon.png",
  "apple-icon.png",
  "+not-found.tsx",
  "+html.tsx",
  "+native-intent.tsx",
  "_layout.tsx",
  "_layout.js",
]);

export const ASSET_EXTENSIONS = Object.freeze([
  "png",
  "jpg",
  "jpeg",
  "gif",
  "webp",
  "avif",
  "ico",
  "icns",
  "svg",
  "ttf",
  "otf",
  "woff",
  "woff2",
  "eot",
  "mp3",
  "mp4",
  "webm",
  "wav",
  "ogg",
  "flac",
  "glb",
  "gltf",
  "bin",
  "wasm",
  "pdf",
  "zip",
  "gz",
  "br",
  "map",
  "lockb",
  "jar",
  "aar",
  "keystore",
  "jks",
  "p12",
  "cer",
  "crt",
  "key",
]);

export const NATIVE_EXTENSIONS = Object.freeze([
  "kt",
  "kts",
  "java",
  "swift",
  "m",
  "mm",
  "h",
  "c",
  "cpp",
  "metal",
  "storyboard",
  "xib",
  "pbxproj",
  "plist",
  "xcworkspacedata",
]);

export const FROZEN_PREFIXES = Object.freeze([
  "artifacts/",
  "documents/test-vectors/",
  "target/",
  "node_modules/",
  "local/",
  ".git/",
  ".agents/skills/",
  ".chunkhound/",
  ".playwright-mcp/",
  ".vscode/",
  ".zed/",
  "polygon-images/",
  "polygon-out-i-v14/",
  "tools/ts_allowlist_fixtures/",
  "tools/doc_lint_fixtures/",
]);

export const FROZEN_SUBTREES = Object.freeze([
  /^apps\/[^/]+\/(public|assets|pages)\//,
  /^apps\/mobile\/app\//,
  /^apps\/mobile\/modules\/[^/]+\/(android|ios)\//,
  /\/(fixtures|__fixtures__|__snapshots__|snapshots|testdata|test-data|test_files)\//,
]);

const SNAKE = /^_*[a-z0-9]+(_[a-z0-9]+)*_*$/;

export function isSnakeStem(stem) {
  return SNAKE.test(stem);
}

/** Extension chain must be lowercase; multi-dot conventions (.d.ts, .test.ts) are allowed. */
export function isAllowedSuffix(suffix) {
  if (suffix === "") return true;
  if (!suffix.startsWith(".")) return false;
  return /^\.[a-z0-9.]+$/.test(suffix);
}

export function classifyPath(file, allowlist = {}) {
  if (FROZEN_PREFIXES.some((prefix) => file.startsWith(prefix)))
    return "frozen";
  if (FROZEN_SUBTREES.some((re) => re.test(file))) return "frozen-subtree";
  const segments = file.split("/");
  for (const segment of segments) {
    if (segment.startsWith(".")) return "dot-segment";
    if (/[[\]()]/.test(segment)) return "route-syntax";
    if (segment.startsWith("@")) return "scope-segment";
    if ((allowlist.directories ?? []).includes(segment))
      return "allowlisted-directory";
  }
  const base = segments[segments.length - 1];
  if (MANDATORY_BASENAMES.includes(base) || NEXT_RESERVED.includes(base))
    return "mandatory";
  if (/^eslint\.config\./.test(base)) return "mandatory";
  if (/^tsconfig(\..+)?\.json$/.test(base)) return "mandatory";
  if (/^appsettings(\..+)?\.json$/.test(base)) return "mandatory";
  if (base.endsWith(".d.ts")) return "declaration";
  const lastExt = base.slice(base.lastIndexOf(".") + 1).toLowerCase();
  if (ASSET_EXTENSIONS.includes(lastExt)) return "asset";
  if (NATIVE_EXTENSIONS.includes(lastExt) && /^[A-Z]/.test(base))
    return "native-type";
  if ((allowlist.basenames ?? []).includes(base)) return "allowlisted-basename";
  const dot = base.indexOf(".");
  const stem = dot <= 0 ? base : base.slice(0, dot);
  const suffix = dot <= 0 ? "" : base.slice(dot);
  if (!isAllowedSuffix(suffix)) return "bad-suffix";
  if (!isSnakeStem(stem)) return "not-snake";
  return "ok";
}

export function checkPaths(files, { allowlist = {}, baseline = [] } = {}) {
  const problems = [];
  const baselineSet = new Set(baseline);
  for (const file of files) {
    const verdict = classifyPath(file, allowlist);
    if (verdict !== "not-snake" && verdict !== "bad-suffix") continue;
    if (baselineSet.has(file)) continue;
    problems.push({ path: file, verdict });
  }
  return problems;
}

export function loadJson(p, fallback) {
  if (!existsSync(p)) return fallback;
  return JSON.parse(readFileSync(p, "utf8"));
}

export function listRepoFiles(root = process.cwd()) {
  return execFileSync(
    "git",
    ["ls-files", "-z", "--cached", "--others", "--exclude-standard"],
    { cwd: root, maxBuffer: 256 * 1024 * 1024 },
  )
    .toString("utf8")
    .split("\0")
    .filter(Boolean);
}

const isMain =
  process.argv[1] &&
  path.resolve(process.argv[1]) === path.resolve(import.meta.filename);
if (isMain) {
  const allowlist = loadJson("tools/path_names.allowlist.json", {});
  const baselineJson = loadJson("tools/path_names.baseline.json", {
    paths: [],
  });
  const baseline = Array.isArray(baselineJson.paths) ? baselineJson.paths : [];
  const files = listRepoFiles();
  const problems = checkPaths(files, { allowlist, baseline });
  if (problems.length > 0) {
    console.error(`path-names: ${problems.length} violation(s) (ADR-25)`);
    for (const problem of problems.slice(0, 100)) {
      console.error(`  ${problem.path} [${problem.verdict}]`);
    }
    process.exit(1);
  }
  console.log(
    `path-names: ok (${files.length} paths; baseline ${baseline.length})`,
  );
}
