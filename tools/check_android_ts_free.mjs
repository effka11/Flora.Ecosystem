#!/usr/bin/env node
// Android TS-free gate (android_kotlin_migration.md §3.7, D2, P0-3):
//   * no .ts/.tsx/.js/.jsx/.mjs/.cjs sources under apps/mobile/android
//   * core modules stay free of Expo/React Native/Hermes/Node Gradle references
//   * root/app Gradle files may only carry the explicit transitional baseline entries
//   * optional Gradle dependency graph, APK and merged assets checks
//
// Usage:
//   node tools/check_android_ts_free.mjs [--root <repo>] [--strict]
//        [--build-files] [--deps <file>[,<file>]]... [--apk <path>]...
//        [--assets <dir>]
//   node tools/check_android_ts_free.mjs --self-test
//
// `--strict` ignores the baseline (the P7 gate). Default scans sources, Gradle build files
// and the core modules; `--build-files` is accepted explicitly because the build-file scan
// is part of the default gate. Findings print as `path | reason`; exit 0 clean, 1 red,
// 2 bad usage/IO.

import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const fixtureRoot = path.join(scriptDir, "android_ts_free_fixtures");

export const ANDROID_ROOT = "apps/mobile/android";
export const CORE_ROOT = "apps/mobile/android/core";
export const BASELINE_PATH = "tools/android_ts_free_baseline.json";

/** Forbidden source extensions anywhere in the Android module (build artifacts excluded). */
export const SOURCE_EXTENSIONS = Object.freeze([
  ".ts",
  ".tsx",
  ".js",
  ".jsx",
  ".mjs",
  ".cjs",
]);

/** Gradle build script extensions scanned for JS/Expo toolchain references. */
export const GRADLE_EXTENSIONS = Object.freeze([".gradle", ".gradle.kts"]);

/** Build/generated directories that are never source. */
export const SKIP_DIRECTORY_NAMES = Object.freeze([
  ".git",
  ".gradle",
  ".cxx",
  ".kotlin",
  ".expo",
  ".next",
  "build",
  "dist",
  "node_modules",
  "target",
]);

export const SKIP_DIRECTORY_PREFIXES = Object.freeze([".prebuild-"]);

export const BASELINE_KINDS = Object.freeze([
  "source",
  "gradle",
  "dependency",
  "apk",
  "asset",
]);

/**
 * Gradle build-file rules. Matched against normalized lines of code (comments stripped):
 * `export:embed` is deliberately not an `expo` match (`(?![a-z])`), while `expoAutolinking`,
 * `expo-root-project` and `expo.modules` are.
 */
export const GRADLE_RULES = Object.freeze([
  Object.freeze({
    id: "node",
    regex: /(?:^|[^A-Za-z0-9_])node(?![A-Za-z0-9_])/,
  }),
  Object.freeze({
    id: "expo",
    regex: /(?:^|[^A-Za-z])(?:expo|Expo|EXPO)(?![a-z])/,
  }),
  Object.freeze({
    id: "react-native",
    regex:
      /(?:^|[^A-Za-z])(?:react-native|react_native|reactNative|ReactNative|react-android|com\.facebook\.react|@react-native|react\s*\{)/,
  }),
  Object.freeze({
    id: "hermes",
    regex: /(?:^|[^A-Za-z])[Hh]ermes/,
  }),
  Object.freeze({
    id: "jsc",
    regex: /(?:^|[^A-Za-z])[Jj]sc(?![a-z])/,
  }),
]);

/** Artifact (APK / merged assets) entry rules. */
export const ARTIFACT_RULES = Object.freeze([
  Object.freeze({
    id: "jsbundle",
    regex: /\.jsbundle$/i,
  }),
  Object.freeze({
    id: "index.android.bundle",
    regex: /(?:^|\/)index\.android\.bundle$/i,
  }),
  Object.freeze({
    id: "libhermes",
    regex: /libhermes/i,
  }),
  Object.freeze({
    id: "libreactnative",
    regex: /libreactnative|react[-_]?native/i,
  }),
  Object.freeze({
    id: "expo",
    regex: /lib[Ee]xpo|(?:^|[^A-Za-z])[Ee]xpo(?![a-z])/,
  }),
]);

const CORE_PREFIX = `${CORE_ROOT}/`;

function compareStrings(left, right) {
  if (left < right) return -1;
  if (left > right) return 1;
  return 0;
}

function toPosix(value) {
  return value.replaceAll("\\", "/");
}

function isRecord(value) {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function normalizeGradleLine(line) {
  return line.replace(/\s+/g, " ").trim();
}

function shouldSkipDirectory(name) {
  return (
    SKIP_DIRECTORY_NAMES.includes(name) ||
    SKIP_DIRECTORY_PREFIXES.some((prefix) => name.startsWith(prefix))
  );
}

function collectFilesUnder(root, subtree, predicate) {
  const absoluteRoot = path.resolve(root, subtree);
  if (!existsSync(absoluteRoot)) return [];
  const found = [];
  const walk = (directory) => {
    let entries;
    try {
      entries = readdirSync(directory, { withFileTypes: true });
    } catch {
      return;
    }
    for (const entry of entries) {
      if (entry.isDirectory()) {
        if (shouldSkipDirectory(entry.name)) continue;
        walk(path.join(directory, entry.name));
      } else if (entry.isFile() && predicate(entry.name)) {
        const relative = toPosix(
          path.relative(root, path.join(directory, entry.name)),
        );
        found.push(relative);
      }
    }
  };
  walk(absoluteRoot);
  return found.sort(compareStrings);
}

function hasExtension(fileName, extensions) {
  return extensions.some((extension) => fileName.endsWith(extension));
}

/** Repo-relative TS/JS source files under apps/mobile/android (must be empty). */
export function collectAndroidSourceFiles(root) {
  return collectFilesUnder(root, ANDROID_ROOT, (name) =>
    hasExtension(name, SOURCE_EXTENSIONS),
  );
}

/** Repo-relative Gradle build scripts under apps/mobile/android. */
export function collectGradleFiles(root) {
  return collectFilesUnder(root, ANDROID_ROOT, (name) =>
    hasExtension(name, GRADLE_EXTENSIONS),
  );
}

/**
 * Strips `//` and `/* ... *\/` comments while keeping string contents and newlines, so a
 * line number and a quoted `"node"` / `"expo"` command survive intact.
 */
export function stripGradleComments(text) {
  let out = "";
  let index = 0;
  let quote = null;
  let lineComment = false;
  let blockComment = false;
  while (index < text.length) {
    const char = text[index];
    const next = text[index + 1];
    if (lineComment) {
      if (char === "\n") {
        lineComment = false;
        out += "\n";
      }
      index += 1;
      continue;
    }
    if (blockComment) {
      if (char === "*" && next === "/") {
        blockComment = false;
        index += 2;
        continue;
      }
      if (char === "\n") out += "\n";
      index += 1;
      continue;
    }
    if (quote !== null) {
      out += char;
      if (char === "\\") {
        if (index + 1 < text.length) {
          out += text[index + 1];
          index += 2;
          continue;
        }
      } else if (char === quote) {
        quote = null;
      }
      index += 1;
      continue;
    }
    if (char === "/" && next === "/") {
      lineComment = true;
      index += 2;
      continue;
    }
    if (char === "/" && next === "*") {
      blockComment = true;
      index += 2;
      continue;
    }
    if (char === "'" || char === '"') {
      quote = char;
      out += char;
      index += 1;
      continue;
    }
    out += char;
    index += 1;
  }
  return out;
}

export function matchedGradleRules(line) {
  const normalized = normalizeGradleLine(line);
  if (normalized.length === 0) return [];
  return GRADLE_RULES.filter((rule) => rule.regex.test(normalized)).map(
    (rule) => rule.id,
  );
}

/** Findings of one Gradle file; any path under `core/` is strict (never baselineable). */
export function scanGradleFile(relativePath, text) {
  const strict = relativePath.startsWith(CORE_PREFIX);
  const stripped = stripGradleComments(text);
  const lines = stripped.split(/\r?\n/);
  const findings = [];
  const occurrences = new Map();
  lines.forEach((line, index) => {
    const normalized = normalizeGradleLine(line);
    const rules = matchedGradleRules(line);
    if (rules.length === 0) return;
    const occurrence = occurrences.get(normalized) ?? 0;
    occurrences.set(normalized, occurrence + 1);
    findings.push({
      kind: "gradle",
      path: relativePath,
      line: index + 1,
      fingerprint: normalized,
      occurrence,
      rule: rules.join("+"),
      strict,
      reason: strict
        ? `Android core module must not reference JS/Expo toolchain (${rules.join(", ")}): ${normalized}`
        : `forbidden JS/Expo Gradle toolchain reference (${rules.join(", ")}): ${normalized}`,
    });
  });
  return findings;
}

function labelCoordinate(group, artifact) {
  const labels = [];
  const g = group.toLowerCase();
  const a = artifact.toLowerCase();
  if (
    g === "expo" ||
    g.startsWith("expo.") ||
    g.startsWith("expo-") ||
    a.startsWith("expo") ||
    a.includes("expo.modules") ||
    g.startsWith("host.exp.exponent")
  ) {
    labels.push("expo");
  }
  if (
    g === "com.facebook.react" ||
    g.startsWith("com.facebook.react.") ||
    g.includes("react-native") ||
    a.includes("react-native") ||
    a === "react-android" ||
    a === "react-native"
  ) {
    labels.push("react-native");
  }
  if (
    g.startsWith("com.facebook.hermes") ||
    g.includes("hermes") ||
    a.includes("hermes")
  ) {
    labels.push("hermes");
  }
  if (a.includes("jsc-android") || a.includes("jscandroid")) {
    labels.push("jsc-android");
  }
  return labels;
}

function labelProject(name) {
  const lower = name.toLowerCase();
  const labels = [];
  if (lower.includes("expo")) labels.push("expo");
  if (lower.includes("react-native") || lower.includes("reactnative")) {
    labels.push("react-native");
  }
  if (lower.includes("hermes")) labels.push("hermes");
  if (lower.includes("jsc")) labels.push("jsc-android");
  return labels;
}

/**
 * Parses the text of `./gradlew :app:dependencies --configuration debugRuntimeClasspath`.
 * Only Gradle tree lines are read; plugin logs and build output are ignored.
 */
export function parseDependencyReport(
  text,
  { pathLabel = "dependency-graph" } = {},
) {
  const byFingerprint = new Map();
  const lines = text.split(/\r?\n/);
  for (const line of lines) {
    const treeMatch = line.match(/^[| ]*[+\\]--- (.+)$/);
    if (!treeMatch) continue;
    const body = treeMatch[1].trim();
    if (body.startsWith("project ")) {
      const name = body
        .slice("project ".length)
        .replace(/\s*\(\*\)\s*$/, "")
        .trim();
      const labels = labelProject(name);
      if (labels.length === 0) continue;
      const fingerprint = `project ${name}`;
      if (!byFingerprint.has(fingerprint)) {
        byFingerprint.set(fingerprint, {
          kind: "dependency",
          path: pathLabel,
          fingerprint,
          rule: labels.join("+"),
          reason: `forbidden ${labels.join(", ")} project in Gradle dependency graph: ${fingerprint}`,
        });
      }
      continue;
    }
    const coordinate = body.match(/^([A-Za-z0-9_.-]+):([A-Za-z0-9_.-]+)/);
    if (!coordinate) continue;
    const group = coordinate[1];
    const artifact = coordinate[2];
    const labels = labelCoordinate(group, artifact);
    if (labels.length === 0) continue;
    const fingerprint = `${group}:${artifact}`;
    if (!byFingerprint.has(fingerprint)) {
      byFingerprint.set(fingerprint, {
        kind: "dependency",
        path: pathLabel,
        fingerprint,
        rule: labels.join("+"),
        reason: `forbidden ${labels.join(", ")} dependency in Gradle graph: ${fingerprint}`,
      });
    }
  }
  return [...byFingerprint.values()].sort((left, right) =>
    compareStrings(left.fingerprint, right.fingerprint),
  );
}

/** Matches artifact entries (APK zip names or merged-asset relative paths). */
export function artifactFindings(entries, { kind, pathLabel }) {
  const byEntry = new Map();
  for (const rawEntry of entries) {
    const entry = toPosix(rawEntry).replace(/^\.\//, "");
    const labels = ARTIFACT_RULES.filter((rule) => rule.regex.test(entry)).map(
      (rule) => rule.id,
    );
    if (labels.length === 0) continue;
    if (!byEntry.has(entry)) {
      byEntry.set(entry, {
        kind,
        path: pathLabel,
        fingerprint: entry,
        rule: labels.join("+"),
        reason: `forbidden ${labels.join(", ")} artifact entry: ${entry}`,
      });
    }
  }
  return [...byEntry.values()].sort((left, right) =>
    compareStrings(left.fingerprint, right.fingerprint),
  );
}

function readUInt16(buffer, offset) {
  return buffer.readUInt16LE(offset);
}

function readUInt32(buffer, offset) {
  return buffer.readUInt32LE(offset);
}

function readUInt64(buffer, offset) {
  return Number(buffer.readBigUInt64LE(offset));
}

/**
 * Pure-Node central-directory reader for APK/zip entry names (no external unzip dependency).
 * Supports the classic EOCD and the ZIP64 EOCD locator.
 */
export function readZipEntries(buffer) {
  if (!Buffer.isBuffer(buffer) || buffer.length < 22) {
    throw new Error("not a zip archive (too short)");
  }
  const eocdSignature = 0x06054b50;
  const minOffset = Math.max(0, buffer.length - 0xffff - 22);
  let eocd = -1;
  for (let offset = buffer.length - 22; offset >= minOffset; offset -= 1) {
    if (readUInt32(buffer, offset) === eocdSignature) {
      const commentLength = readUInt16(buffer, offset + 20);
      if (offset + 22 + commentLength === buffer.length) {
        eocd = offset;
        break;
      }
    }
  }
  if (eocd === -1) throw new Error("not a zip archive (EOCD not found)");

  let totalEntries = readUInt16(buffer, eocd + 10);
  let centralDirectoryOffset = readUInt32(buffer, eocd + 16);
  if (totalEntries === 0xffff || centralDirectoryOffset === 0xffffffff) {
    const locatorSignature = 0x07064b50;
    const locator = eocd - 20;
    if (locator < 0 || readUInt32(buffer, locator) !== locatorSignature) {
      throw new Error("zip64 locator missing");
    }
    const zip64Offset = readUInt64(buffer, locator + 8);
    if (readUInt32(buffer, zip64Offset) !== 0x06064b50) {
      throw new Error("zip64 EOCD missing");
    }
    totalEntries = readUInt64(buffer, zip64Offset + 32);
    centralDirectoryOffset = readUInt64(buffer, zip64Offset + 48);
  }

  const entries = [];
  let offset = centralDirectoryOffset;
  const centralSignature = 0x02014b50;
  for (let index = 0; index < totalEntries; index += 1) {
    if (
      offset + 46 > buffer.length ||
      readUInt32(buffer, offset) !== centralSignature
    ) {
      throw new Error("corrupt zip central directory");
    }
    const nameLength = readUInt16(buffer, offset + 28);
    const extraLength = readUInt16(buffer, offset + 30);
    const commentLength = readUInt16(buffer, offset + 32);
    const nameStart = offset + 46;
    const nameEnd = nameStart + nameLength;
    if (nameEnd > buffer.length) throw new Error("corrupt zip entry name");
    entries.push(buffer.toString("utf8", nameStart, nameEnd));
    offset = nameEnd + extraLength + commentLength;
  }
  return entries;
}

export function scanApkFile(absolutePath, displayPath) {
  const entries = readZipEntries(readFileSync(absolutePath));
  return artifactFindings(entries, { kind: "apk", pathLabel: displayPath });
}

function collectRelativeFiles(directory, base = directory, found = []) {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const absolute = path.join(directory, entry.name);
    if (entry.isDirectory()) {
      collectRelativeFiles(absolute, base, found);
    } else if (entry.isFile()) {
      found.push(toPosix(path.relative(base, absolute)));
    }
  }
  return found;
}

export function scanAssetsDir(absoluteDir, displayPath) {
  if (!existsSync(absoluteDir) || !statSync(absoluteDir).isDirectory()) {
    throw new Error(`assets directory not found: ${displayPath}`);
  }
  const entries = collectRelativeFiles(absoluteDir);
  return artifactFindings(entries, { kind: "asset", pathLabel: displayPath });
}

// ---------------------------------------------------------------------------
// Baseline validation / evaluation
// ---------------------------------------------------------------------------

export function validateBaseline(baseline) {
  const problems = [];
  if (!isRecord(baseline)) return ["baseline must be a JSON object"];
  if (baseline.version !== 1) problems.push("baseline version must be 1");
  if (typeof baseline.note !== "string" || baseline.note.trim().length === 0) {
    problems.push("baseline note must be a non-empty string");
  }
  if (!Array.isArray(baseline.entries)) {
    problems.push("baseline entries must be an array");
    return problems;
  }
  baseline.entries.forEach((entry, index) => {
    const where = `entries[${index}]`;
    if (!isRecord(entry)) {
      problems.push(`${where} must be an object`);
      return;
    }
    if (!BASELINE_KINDS.includes(entry.kind)) {
      problems.push(`${where}.kind must be one of ${BASELINE_KINDS.join("/")}`);
    }
    if (typeof entry.reason !== "string" || entry.reason.trim().length === 0) {
      problems.push(`${where}.reason must be a non-empty string`);
    }
    if (typeof entry.owner !== "string" || entry.owner.trim().length === 0) {
      problems.push(`${where}.owner must be a non-empty string`);
    }
    if (entry.phase !== "P7") {
      problems.push(`${where}.phase must be "P7"`);
    }
    const hasPath =
      typeof entry.path === "string" && entry.path.trim().length > 0;
    const hasPattern =
      typeof entry.pattern === "string" && entry.pattern.trim().length > 0;
    if (!hasPath && !hasPattern) {
      problems.push(`${where} needs path or pattern`);
    }
    if (entry.path !== undefined) {
      if (!hasPath) problems.push(`${where}.path must be a non-empty string`);
      else if (entry.path.includes("\\") || entry.path.startsWith("./")) {
        problems.push(`${where}.path must be a normalized POSIX repo path`);
      } else if (entry.path.startsWith(CORE_PREFIX)) {
        problems.push(`${where}.path under core/ cannot be baselined`);
      }
    }
    if (entry.pattern !== undefined && !hasPattern) {
      problems.push(`${where}.pattern must be a non-empty string`);
    }
  });
  return problems;
}

function entryMatchesFinding(entry, finding) {
  if (entry.kind !== finding.kind) return false;
  if (entry.path !== undefined && entry.path !== finding.path) return false;
  if (entry.pattern !== undefined && entry.pattern !== finding.fingerprint) {
    return false;
  }
  return true;
}

function displayFindingPath(finding) {
  if (finding.kind === "gradle") return `${finding.path}:${finding.line}`;
  return finding.path;
}

function repoDisplayPath(root, absolute) {
  const relative = path.relative(root, absolute);
  if (
    relative.length > 0 &&
    !relative.startsWith("..") &&
    !path.isAbsolute(relative)
  ) {
    return toPosix(relative);
  }
  return path.basename(absolute);
}

function describeBaselineEntry(entry) {
  const parts = [`kind=${entry.kind}`];
  if (entry.path !== undefined) parts.push(`path=${entry.path}`);
  if (entry.pattern !== undefined) parts.push(`pattern=${entry.pattern}`);
  return parts.join(" ");
}

/**
 * Collects findings and applies the baseline ratchet. Returns
 * `{findings, violations, evaluatedKinds, baseline}`; `violations` is the red list.
 */
export function evaluateAndroidTsFree({
  root,
  strict = false,
  buildFiles = false,
  depsFiles = [],
  apkPaths = [],
  assetsDir = null,
}) {
  void buildFiles; // build-file scanning is part of the default gate; the flag is explicit.
  const findings = [];

  for (const sourcePath of collectAndroidSourceFiles(root)) {
    findings.push({
      kind: "source",
      path: sourcePath,
      fingerprint: sourcePath,
      rule: "source",
      reason:
        "TypeScript/JavaScript source is forbidden in apps/mobile/android",
    });
  }

  for (const gradlePath of collectGradleFiles(root)) {
    const text = readFileSync(path.join(root, gradlePath), "utf8");
    findings.push(...scanGradleFile(gradlePath, text));
  }

  const evaluatedKinds = new Set(["source", "gradle"]);
  const evaluatedInputPaths = new Map();
  const rememberInputPath = (kind, displayPath) => {
    if (!evaluatedInputPaths.has(kind))
      evaluatedInputPaths.set(kind, new Set());
    evaluatedInputPaths.get(kind).add(displayPath);
  };

  for (const depsFile of depsFiles) {
    evaluatedKinds.add("dependency");
    const absolute = path.resolve(root, depsFile);
    if (!existsSync(absolute)) {
      throw new Error(`deps file not found: ${depsFile}`);
    }
    const displayPath = repoDisplayPath(root, absolute);
    rememberInputPath("dependency", displayPath);
    const text = readFileSync(absolute, "utf8");
    findings.push(...parseDependencyReport(text, { pathLabel: displayPath }));
  }

  for (const apkPath of apkPaths) {
    evaluatedKinds.add("apk");
    const absolute = path.resolve(root, apkPath);
    if (!existsSync(absolute)) {
      throw new Error(`apk not found: ${apkPath}`);
    }
    const displayPath = repoDisplayPath(root, absolute);
    rememberInputPath("apk", displayPath);
    findings.push(...scanApkFile(absolute, displayPath));
  }

  if (assetsDir !== null) {
    evaluatedKinds.add("asset");
    const absolute = path.resolve(root, assetsDir);
    const displayPath = repoDisplayPath(root, absolute);
    rememberInputPath("asset", displayPath);
    findings.push(...scanAssetsDir(absolute, displayPath));
  }

  // Keep one finding per (kind, path, fingerprint): identical entries collapse to one gate.
  // Dependency graphs from several files are unioned by coordinate/project.
  const unique = new Map();
  for (const finding of findings) {
    const key =
      finding.kind === "dependency"
        ? `dependency\0${finding.fingerprint}`
        : `${finding.kind}\0${finding.path}\0${finding.fingerprint}\0${finding.occurrence ?? 0}`;
    if (!unique.has(key)) unique.set(key, finding);
  }
  const dedupedFindings = [...unique.values()];

  if (strict) {
    const violations = dedupedFindings
      .map((finding) => ({
        path: displayFindingPath(finding),
        reason: finding.reason,
        kind: finding.kind,
      }))
      .sort((left, right) => compareStrings(left.path, right.path));
    return {
      findings: dedupedFindings,
      violations,
      evaluatedKinds,
      strict: true,
    };
  }

  const baselineAbsolute = path.join(root, BASELINE_PATH);
  if (!existsSync(baselineAbsolute)) {
    return {
      findings: dedupedFindings,
      violations: [
        {
          path: BASELINE_PATH,
          reason:
            "baseline file missing (run with --strict to ignore the baseline)",
          kind: "baseline",
        },
      ],
      evaluatedKinds,
      strict: false,
    };
  }

  let baseline;
  try {
    baseline = JSON.parse(readFileSync(baselineAbsolute, "utf8"));
  } catch (error) {
    return {
      findings: dedupedFindings,
      violations: [
        {
          path: BASELINE_PATH,
          reason: `baseline is not valid JSON: ${
            error instanceof Error ? error.message : String(error)
          }`,
          kind: "baseline",
        },
      ],
      evaluatedKinds,
      strict: false,
    };
  }

  const baselineProblems = validateBaseline(baseline);
  if (baselineProblems.length > 0) {
    return {
      findings: dedupedFindings,
      violations: baselineProblems.map((problem) => ({
        path: BASELINE_PATH,
        reason: problem,
        kind: "baseline",
      })),
      evaluatedKinds,
      strict: false,
    };
  }

  const pairingFindings = dedupedFindings.filter(
    (finding) => !finding.strict && evaluatedKinds.has(finding.kind),
  );
  const entries = baseline.entries.filter((entry) => {
    if (!evaluatedKinds.has(entry.kind)) return false;
    if (
      (entry.kind === "apk" ||
        entry.kind === "asset" ||
        entry.kind === "dependency") &&
      entry.path !== undefined
    ) {
      const scope = evaluatedInputPaths.get(entry.kind);
      return scope !== undefined && scope.has(entry.path);
    }
    return true;
  });
  const strictFindings = dedupedFindings.filter((finding) => finding.strict);
  const violations = [];
  const unmatchedFindings = [...pairingFindings];

  for (const entry of entries) {
    const index = unmatchedFindings.findIndex((finding) =>
      entryMatchesFinding(entry, finding),
    );
    if (index === -1) {
      violations.push({
        path: entry.path ?? entry.pattern ?? BASELINE_PATH,
        reason: `stale baseline entry matches nothing in the tree (${describeBaselineEntry(entry)})`,
        kind: "baseline",
      });
    } else {
      unmatchedFindings.splice(index, 1);
    }
  }

  for (const finding of unmatchedFindings) {
    violations.push({
      path: displayFindingPath(finding),
      reason: `${finding.reason} (not in ${BASELINE_PATH})`,
      kind: finding.kind,
    });
  }
  for (const finding of strictFindings) {
    violations.push({
      path: displayFindingPath(finding),
      reason: finding.reason,
      kind: finding.kind,
    });
  }

  violations.sort((left, right) => compareStrings(left.path, right.path));
  return {
    findings: dedupedFindings,
    violations,
    evaluatedKinds,
    strict: false,
  };
}

// ---------------------------------------------------------------------------
// Self-test fixtures
// ---------------------------------------------------------------------------

const RED_EXPECTED_PATHS = Object.freeze([
  "apps/mobile/android/app/src/main/foo.ts",
  "apps/mobile/android/core/platform/build.gradle:1",
  "apps/mobile/android/removed.gradle",
  "apps/mobile/android/settings.gradle:1",
  "apps/mobile/android/settings.gradle:2",
]);

export function runSelfTest() {
  const green = path.join(fixtureRoot, "green");
  const red = path.join(fixtureRoot, "red");

  const greenResult = evaluateAndroidTsFree({ root: green, buildFiles: true });
  assert.deepEqual(
    greenResult.violations,
    [],
    "self-test: green tree must pass",
  );
  const greenStrict = evaluateAndroidTsFree({
    root: green,
    strict: true,
    buildFiles: true,
  });
  assert.deepEqual(
    greenStrict.violations,
    [],
    "self-test: strict green tree must pass",
  );

  const redResult = evaluateAndroidTsFree({ root: red, buildFiles: true });
  assert.deepEqual(
    redResult.violations.map((violation) => violation.path),
    [...RED_EXPECTED_PATHS],
    "self-test: red tree violations",
  );
  const redStrict = evaluateAndroidTsFree({
    root: red,
    strict: true,
    buildFiles: true,
  });
  const strictPaths = redStrict.violations.map((violation) => violation.path);
  assert.ok(
    strictPaths.includes("apps/mobile/android/settings.gradle:3"),
    "self-test: strict must also report the baselined Gradle line",
  );
  assert.ok(
    !strictPaths.includes("apps/mobile/android/removed.gradle"),
    "self-test: strict ignores the baseline",
  );

  const depsResult = evaluateAndroidTsFree({
    root: red,
    depsFiles: ["deps.txt"],
  });
  const depPatterns = depsResult.violations
    .filter((violation) => violation.kind === "dependency")
    .map((violation) => violation.path)
    .sort(compareStrings);
  assert.ok(depPatterns.length > 0, "self-test: red deps fixture must fail");
  assert.ok(
    depsResult.findings.some(
      (finding) =>
        finding.kind === "dependency" &&
        finding.fingerprint === "com.facebook.react:react-android",
    ),
    "self-test: dependency fixture detects React Native",
  );

  const assetsResult = evaluateAndroidTsFree({
    root: red,
    assetsDir: "assets",
  });
  assert.ok(
    assetsResult.findings.some(
      (finding) =>
        finding.kind === "asset" &&
        finding.fingerprint === "index.android.bundle",
    ),
    "self-test: assets fixture detects index.android.bundle",
  );

  return {
    greenViolations: 0,
    redViolations: redResult.violations.length,
    strictExtra: strictPaths.filter((value) =>
      value.startsWith("apps/mobile/android/settings.gradle:"),
    ).length,
    dependencyFindings: depsResult.findings.filter(
      (finding) => finding.kind === "dependency",
    ).length,
    assetFindings: assetsResult.findings.filter(
      (finding) => finding.kind === "asset",
    ).length,
  };
}

/** Temp-tree helper used by the CLI self-test and unit tests for synthetic APK/assets cases. */
export function buildStoredZip(entries) {
  const localParts = [];
  const centralParts = [];
  let offset = 0;
  for (const entry of entries) {
    const name = Buffer.from(entry, "utf8");
    const data = Buffer.alloc(0);
    const localHeader = Buffer.alloc(30);
    localHeader.writeUInt32LE(0x04034b50, 0);
    localHeader.writeUInt16LE(20, 4);
    localHeader.writeUInt16LE(0, 6);
    localHeader.writeUInt16LE(0, 8);
    localHeader.writeUInt16LE(0, 10);
    localHeader.writeUInt16LE(0, 12);
    localHeader.writeUInt32LE(0, 14);
    localHeader.writeUInt32LE(data.length, 18);
    localHeader.writeUInt32LE(data.length, 22);
    localHeader.writeUInt16LE(name.length, 26);
    localHeader.writeUInt16LE(0, 28);
    localParts.push(localHeader, name, data);

    const centralHeader = Buffer.alloc(46);
    centralHeader.writeUInt32LE(0x02014b50, 0);
    centralHeader.writeUInt16LE(20, 4);
    centralHeader.writeUInt16LE(20, 6);
    centralHeader.writeUInt16LE(0, 8);
    centralHeader.writeUInt16LE(0, 10);
    centralHeader.writeUInt16LE(0, 12);
    centralHeader.writeUInt16LE(0, 14);
    centralHeader.writeUInt32LE(0, 16);
    centralHeader.writeUInt32LE(data.length, 20);
    centralHeader.writeUInt32LE(data.length, 24);
    centralHeader.writeUInt16LE(name.length, 28);
    centralHeader.writeUInt16LE(0, 30);
    centralHeader.writeUInt16LE(0, 32);
    centralHeader.writeUInt16LE(0, 34);
    centralHeader.writeUInt16LE(0, 36);
    centralHeader.writeUInt32LE(0, 38);
    centralHeader.writeUInt32LE(offset, 42);
    centralParts.push(centralHeader, name);
    offset += localHeader.length + name.length + data.length;
  }
  const centralDirectory = Buffer.concat(centralParts);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(0, 4);
  eocd.writeUInt16LE(0, 6);
  eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10);
  eocd.writeUInt32LE(centralDirectory.length, 12);
  eocd.writeUInt32LE(offset, 16);
  eocd.writeUInt16LE(0, 20);
  return Buffer.concat([...localParts, centralDirectory, eocd]);
}

// ---------------------------------------------------------------------------
// CLI
// ---------------------------------------------------------------------------

const USAGE = [
  "usage: node tools/check_android_ts_free.mjs [--root <repo>] [--strict] [--build-files]",
  "         [--deps <file>[,<file>]]... [--apk <path>]... [--assets <dir>] [--self-test]",
  "  --strict       ignore tools/android_ts_free_baseline.json (P7 gate)",
  "  --build-files  scan Gradle build files (also part of the default gate)",
].join("\n");

function collectFlagValues(argv, flag) {
  const values = [];
  for (let index = 0; index < argv.length; index += 1) {
    if (argv[index] !== flag) continue;
    const value = argv[index + 1];
    if (value === undefined || value.startsWith("-")) {
      throw new Error(`${flag} needs a value`);
    }
    for (const part of value.split(",")) {
      const trimmed = part.trim();
      if (trimmed.length > 0) values.push(trimmed);
    }
    index += 1;
  }
  return values;
}

function parseCli(argv) {
  const knownFlags = new Set([
    "--root",
    "--strict",
    "--build-files",
    "--deps",
    "--apk",
    "--assets",
    "--self-test",
  ]);
  const valueFlags = new Set(["--root", "--deps", "--apk", "--assets"]);
  const unknown = [];
  const positional = [];
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg.startsWith("-")) {
      if (!knownFlags.has(arg)) unknown.push(arg);
      if (valueFlags.has(arg)) index += 1;
    } else {
      positional.push(arg);
    }
  }
  if (unknown.length > 0)
    throw new Error(`unknown argument(s): ${unknown.join(", ")}`);
  if (positional.length > 0) {
    throw new Error(`unexpected argument(s): ${positional.join(", ")}`);
  }
  const roots = collectFlagValues(argv, "--root");
  if (roots.length > 1) throw new Error("--root may be given once");
  const assets = collectFlagValues(argv, "--assets");
  if (assets.length > 1) throw new Error("--assets may be given once");

  const depsFiles = collectFlagValues(argv, "--deps");
  const apkPaths = collectFlagValues(argv, "--apk");
  return {
    root: roots.length === 1 ? path.resolve(roots[0]) : process.cwd(),
    strict: argv.includes("--strict"),
    buildFiles: argv.includes("--build-files"),
    selfTest: argv.includes("--self-test"),
    depsFiles,
    apkPaths,
    assetsDir: assets.length === 1 ? assets[0] : null,
  };
}

function runCli(argv) {
  let options;
  try {
    options = parseCli(argv);
  } catch (error) {
    console.error(
      `android-ts-free: ${error instanceof Error ? error.message : String(error)}`,
    );
    console.error(USAGE);
    return 2;
  }

  try {
    if (options.selfTest) {
      const summary = runSelfTest();
      console.log(
        `android-ts-free self-test: green clean, red matched ${summary.redViolations} violation(s), ` +
          `strict +${summary.strictExtra}, deps ${summary.dependencyFindings}, assets ${summary.assetFindings}`,
      );
      return 0;
    }

    const result = evaluateAndroidTsFree({
      root: options.root,
      strict: options.strict,
      buildFiles: options.buildFiles,
      depsFiles: options.depsFiles,
      apkPaths: options.apkPaths,
      assetsDir: options.assetsDir,
    });
    for (const violation of result.violations) {
      console.error(
        `android-ts-free | ${violation.path} | ${violation.reason}`,
      );
    }
    const kinds = [...result.evaluatedKinds].sort(compareStrings).join(", ");
    const status =
      result.violations.length === 0
        ? `ok (${kinds}${result.strict ? "; strict" : ""})`
        : `FAIL (${result.violations.length} finding(s); ${kinds}${result.strict ? "; strict" : ""})`;
    console.log(`android-ts-free | ${status}`);
    return result.violations.length === 0 ? 0 : 1;
  } catch (error) {
    console.error(
      `android-ts-free: ${error instanceof Error ? error.message : String(error)}`,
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
