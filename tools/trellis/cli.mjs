#!/usr/bin/env node
// Client trellis CLI: route/surface coverage is pure Node; geometry work is
// delegated to the `flora-tokens-trellis` Rust binary.
//
//   node tools/trellis/cli.mjs --job coverage [--strict] [--root <path>] [--self-test]
//   node tools/trellis/cli.mjs --job validate [--root <path>]
//   node tools/trellis/cli.mjs --job drift [--root <path>]
//   node tools/trellis/cli.mjs --job conformance --measurements <file> [--root <path>]
//
// Exit codes: 0 success; 1 gate red (violations, mismatches, pending under
// --strict); 2 bad arguments, IO failure or unavailable Rust binary.
//
// Law: documents/design/client_trellis.md §4 (coverage) and §8 (gates).
// Source of truth: documents/plan/committed_routes.md (counts 22/10/47),
// design/layout/committed_routes.json (file inventory), design/layout/surfaces.json
// (surface coverage), design/layout/<platform>/<surface>.json (authored layouts).

import { spawnSync } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const PLATFORMS = Object.freeze(["web", "gov", "mobile"]);

// Frozen count-test from documents/plan/committed_routes.md (§4 Coverage).
export const FROZEN_COUNTS = Object.freeze({
  tier1: 10,
  tier2: 12,
  web: 22,
  gov: 10,
  mobile: 47,
});

// N/A classes allowed by the surface inventory (shell/redirects/entry/+html).
export const NA_KINDS = Object.freeze([
  "shell",
  "redirect",
  "entry",
  "html",
  "not_found",
  "upgrade",
  "auxiliary",
]);

export const JOBS = Object.freeze(["coverage", "validate", "drift", "conformance"]);

const PLATFORM_SET = new Set(PLATFORMS);
const NA_KIND_SET = new Set(NA_KINDS);

const COMMITTED_MD = "documents/plan/committed_routes.md";
const COMMITTED_JSON = "design/layout/committed_routes.json";
const SURFACES_JSON = "design/layout/surfaces.json";
const TRELLIS_PACKAGE = "flora-tokens";
const TRELLIS_BIN = "flora-tokens-trellis";
const TRELLIS_MANIFEST = "libs/flora_tokens/Cargo.toml";

// Section headings are matched by prefix so a date/count edit in the heading
// does not silently detach the parser from the table.
const SECTION_HEADINGS = Object.freeze({
  tier1: "## Tier 1 — Stage 2B pilot",
  tier2: "## Tier 2 — committed",
  gov: "## Gov — отдельное committed-приложение",
  mobile: "### Инвентаризация",
});

const USAGE = [
  "usage: node tools/trellis/cli.mjs --job <coverage|validate|drift|conformance> [options]",
  "  coverage:    [--strict] [--self-test] [--root <path>]",
  "  validate:    [--root <path>]",
  "  drift:       [--root <path>]",
  "  conformance: --measurements <file> [--root <path>]",
].join("\n");

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

function isPlainObject(value) {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function compareStrings(left, right) {
  if (left < right) return -1;
  if (left > right) return 1;
  return 0;
}

function normalizeProjectPath(value) {
  return value.replaceAll("\\", "/").replace(/^\.\//, "");
}

/** Values of `values` present more often than in `otherValues` (multiset). */
function multisetDifference(values, otherValues) {
  const remaining = new Map();
  for (const value of otherValues) {
    remaining.set(value, (remaining.get(value) ?? 0) + 1);
  }
  const difference = [];
  for (const value of values) {
    const count = remaining.get(value) ?? 0;
    if (count === 0) difference.push(value);
    else remaining.set(value, count - 1);
  }
  return difference;
}

function readText(root, relative) {
  const absolute = path.join(root, relative);
  try {
    return readFileSync(absolute, "utf8");
  } catch (error) {
    const reason = error instanceof Error ? error.message : String(error);
    throw new Error(`cannot read ${relative}: ${reason}`);
  }
}

function readJson(root, relative) {
  const text = readText(root, relative);
  try {
    return JSON.parse(text);
  } catch (error) {
    const reason = error instanceof Error ? error.message : String(error);
    throw new Error(`cannot parse ${relative}: ${reason}`);
  }
}

// ---------------------------------------------------------------------------
// committed_routes.md parsing
// ---------------------------------------------------------------------------

function splitTableRow(line) {
  const inner = line.replace(/^\|/, "").replace(/\|$/, "");
  const cells = inner.split("|").map((cell) => cell.trim());
  // Separator rows (`| --- | --- |`) carry no data.
  if (cells.every((cell) => /^:?-{3,}:?$/.test(cell))) return null;
  return cells;
}

function stripCodeMarks(cell) {
  const match = /^`([^`]*)`$/.exec(cell);
  return match ? match[1] : cell;
}

/**
 * Rows of the first table under a heading whose trimmed text starts with
 * `headingPrefix`; the header row and separator rows are dropped. Returns
 * `null` when the heading is absent.
 */
function extractTableRows(markdown, headingPrefix) {
  const lines = markdown.replace(/\r\n?/g, "\n").split("\n");
  const start = lines.findIndex((line) => line.trimStart().startsWith(headingPrefix));
  if (start === -1) return null;

  const headingLevel = (/^#+/.exec(lines[start].trimStart()) ?? [""])[0].length;
  const rows = [];
  for (let index = start + 1; index < lines.length; index += 1) {
    const line = lines[index];
    const heading = /^(#{1,6})\s/.exec(line.trimStart());
    if (heading !== null && heading[1].length <= headingLevel) break;
    const trimmed = line.trim();
    if (!trimmed.startsWith("|")) continue;
    const cells = splitTableRow(trimmed);
    if (cells === null) continue;
    rows.push(cells);
  }

  // The first collected row is the table header.
  if (rows.length > 0) rows.shift();
  return rows;
}

/**
 * Parses the four committed sections. Web routes are Tier 1 + Tier 2; Gov is
 * its own route list; Mobile is compared by file path because `_layout`/`+html`
 * entries have no route and legacy redirects repeat routes.
 *
 * @param {string} markdown contents of documents/plan/committed_routes.md
 * @returns {{tier1: string[]|null, tier2: string[]|null, gov: string[]|null, mobile: string[]|null}}
 */
export function parseCommittedRoutes(markdown) {
  const sectionValues = (headingPrefix) => {
    const rows = extractTableRows(markdown, headingPrefix);
    if (rows === null) return null;
    return rows
      .map((cells) => stripCodeMarks(cells[0] ?? ""))
      .filter((value) => value.length > 0);
  };

  return {
    tier1: sectionValues(SECTION_HEADINGS.tier1),
    tier2: sectionValues(SECTION_HEADINGS.tier2),
    gov: sectionValues(SECTION_HEADINGS.gov),
    mobile: sectionValues(SECTION_HEADINGS.mobile),
  };
}

// ---------------------------------------------------------------------------
// committed_routes.json (file inventory) checks
// ---------------------------------------------------------------------------

/**
 * Count-test against committed_routes.md plus multiset route/path comparison
 * against design/layout/committed_routes.json.
 *
 * @returns {{findings: {code: string, detail: string}[], stats: object}}
 */
export function checkInventory({ markdown, committedRoutes, expected = FROZEN_COUNTS }) {
  const findings = [];
  const push = (code, detail) => findings.push({ code, detail });
  const frozen = { ...FROZEN_COUNTS, ...expected };
  const parsed = parseCommittedRoutes(markdown);

  for (const section of ["tier1", "tier2", "gov", "mobile"]) {
    if (parsed[section] === null) {
      push(
        "inventory-section",
        `${COMMITTED_MD} has no section "${SECTION_HEADINGS[section]}"`,
      );
    }
  }

  const markdownCounts = {
    tier1: parsed.tier1?.length ?? 0,
    tier2: parsed.tier2?.length ?? 0,
    web: (parsed.tier1?.length ?? 0) + (parsed.tier2?.length ?? 0),
    gov: parsed.gov?.length ?? 0,
    mobile: parsed.mobile?.length ?? 0,
  };
  const sectionLabels = {
    tier1: "Tier 1",
    tier2: "Tier 2",
    web: "web (Tier 1 + Tier 2)",
    gov: "gov",
    mobile: "mobile",
  };
  for (const key of ["tier1", "tier2", "web", "gov", "mobile"]) {
    if (markdownCounts[key] !== frozen[key]) {
      push(
        "inventory-count",
        `${sectionLabels[key]}: ${COMMITTED_MD} has ${markdownCounts[key]} row(s), expected ${frozen[key]}`,
      );
    }
  }

  const entries =
    isPlainObject(committedRoutes) && Array.isArray(committedRoutes.entries)
      ? committedRoutes.entries
      : null;
  if (entries === null) {
    push("inventory-doc", `${COMMITTED_JSON}: "entries" must be an array`);
    return {
      findings,
      stats: {
        markdown: markdownCounts,
        json: { web: 0, gov: 0, mobile: 0, total: 0 },
      },
    };
  }

  const byPlatform = { web: [], gov: [], mobile: [] };
  const seenKeys = new Set();
  entries.forEach((entry, index) => {
    const label = `${COMMITTED_JSON} entries[${index}]`;
    if (!isPlainObject(entry)) {
      push("inventory-entry", `${label}: must be an object`);
      return;
    }
    const { platform, path: entryPath, route } = entry;
    if (typeof platform !== "string" || !PLATFORM_SET.has(platform)) {
      push("inventory-entry", `${label}: unknown platform ${JSON.stringify(platform)}`);
      return;
    }
    if (typeof entryPath !== "string" || entryPath.length === 0) {
      push("inventory-entry", `${label}: path must be a non-empty string`);
      return;
    }
    if (route !== undefined && (typeof route !== "string" || route.length === 0)) {
      push("inventory-entry", `${label}: route must be a non-empty string when present`);
    }
    if ((platform === "web" || platform === "gov") && route === undefined) {
      push("inventory-entry", `${label}: ${platform} entries need a route`);
    }
    const key = `${platform}|${entryPath}`;
    if (seenKeys.has(key)) {
      push("inventory-duplicate-key", `${label}: duplicate key ${platform} ${entryPath}`);
    } else {
      seenKeys.add(key);
    }
    byPlatform[platform].push(entry);
  });

  for (const platform of PLATFORMS) {
    if (byPlatform[platform].length !== frozen[platform]) {
      push(
        "inventory-count",
        `${platform}: ${COMMITTED_JSON} has ${byPlatform[platform].length} entr(ies), expected ${frozen[platform]}`,
      );
    }
  }

  const webRoutes = [...(parsed.tier1 ?? []), ...(parsed.tier2 ?? [])];
  const govRoutes = parsed.gov ?? [];
  const routeSources = [
    { platform: "web", markdownRoutes: webRoutes },
    { platform: "gov", markdownRoutes: govRoutes },
  ];
  for (const { platform, markdownRoutes } of routeSources) {
    const jsonRoutes = byPlatform[platform]
      .map((entry) => entry.route)
      .filter((route) => typeof route === "string");
    for (const route of multisetDifference(markdownRoutes, jsonRoutes)) {
      push(
        "inventory-route-missing",
        `${platform} route ${route}: present in ${COMMITTED_MD}, absent from ${COMMITTED_JSON}`,
      );
    }
    for (const route of multisetDifference(jsonRoutes, markdownRoutes)) {
      push(
        "inventory-route-extra",
        `${platform} route ${route}: present in ${COMMITTED_JSON}, absent from ${COMMITTED_MD}`,
      );
    }
  }

  const mobileMarkdownPaths = parsed.mobile ?? [];
  const mobileJsonPaths = byPlatform.mobile.map((entry) => entry.path);
  for (const file of multisetDifference(mobileMarkdownPaths, mobileJsonPaths)) {
    push(
      "inventory-path-missing",
      `mobile path ${file}: present in ${COMMITTED_MD}, absent from ${COMMITTED_JSON}`,
    );
  }
  for (const file of multisetDifference(mobileJsonPaths, mobileMarkdownPaths)) {
    push(
      "inventory-path-extra",
      `mobile path ${file}: present in ${COMMITTED_JSON}, absent from ${COMMITTED_MD}`,
    );
  }

  return {
    findings,
    stats: {
      markdown: markdownCounts,
      json: {
        web: byPlatform.web.length,
        gov: byPlatform.gov.length,
        mobile: byPlatform.mobile.length,
        total: entries.length,
      },
    },
  };
}

// ---------------------------------------------------------------------------
// surfaces.json (surface coverage inventory) checks
// ---------------------------------------------------------------------------

function formatKey(key) {
  const [platform, name] = key.split("|");
  return `${platform} ${name}`;
}

/**
 * Checks the surface inventory: unique `(platform, surface)` keys, layout path
 * convention, mapping target rules (surface XOR na), N/A kinds and reasons,
 * mapping keys equal to the committed route keys, every surface used.
 *
 * @returns {{findings: {code: string, detail: string}[], stats: object}}
 */
export function checkSurfaces({ surfacesDoc, committedRoutes }) {
  const findings = [];
  const push = (code, detail) => findings.push({ code, detail });
  const stats = {
    surfaces: { web: 0, gov: 0, mobile: 0, total: 0 },
    mapping: 0,
    na: 0,
  };

  const surfaces =
    isPlainObject(surfacesDoc) && Array.isArray(surfacesDoc.surfaces)
      ? surfacesDoc.surfaces
      : null;
  const mapping =
    isPlainObject(surfacesDoc) && Array.isArray(surfacesDoc.mapping)
      ? surfacesDoc.mapping
      : null;
  if (surfaces === null) {
    push("surface-doc", `${SURFACES_JSON}: "surfaces" must be an array`);
    return { findings, stats };
  }
  if (mapping === null) {
    push("surface-doc", `${SURFACES_JSON}: "mapping" must be an array`);
    return { findings, stats };
  }

  const declared = new Map();
  surfaces.forEach((entry, index) => {
    const label = `${SURFACES_JSON} surfaces[${index}]`;
    if (!isPlainObject(entry)) {
      push("surface-entry", `${label}: must be an object`);
      return;
    }
    const { platform, surface, layout } = entry;
    if (typeof platform !== "string" || !PLATFORM_SET.has(platform)) {
      push("surface-entry", `${label}: unknown platform ${JSON.stringify(platform)}`);
      return;
    }
    if (typeof surface !== "string" || surface.length === 0) {
      push("surface-entry", `${label}: surface must be a non-empty string`);
      return;
    }
    if (typeof layout !== "string" || layout.length === 0) {
      push("surface-entry", `${label}: layout must be a non-empty string`);
      return;
    }
    const expectedLayout = `design/layout/${platform}/${surface}.json`;
    if (normalizeProjectPath(layout) !== expectedLayout) {
      push(
        "surface-layout-path",
        `${platform}/${surface}: layout is ${layout}, expected ${expectedLayout}`,
      );
    }
    const key = `${platform}|${surface}`;
    if (declared.has(key)) {
      push("surface-duplicate", `${label}: duplicate key ${platform} ${surface}`);
    } else {
      declared.set(key, layout);
    }
  });

  for (const key of declared.keys()) {
    const [platform] = key.split("|");
    stats.surfaces[platform] += 1;
    stats.surfaces.total += 1;
  }

  const used = new Set();
  const mappingKeys = new Set();
  mapping.forEach((entry, index) => {
    const label = `${SURFACES_JSON} mapping[${index}]`;
    stats.mapping += 1;
    if (!isPlainObject(entry)) {
      push("mapping-entry", `${label}: must be an object`);
      return;
    }
    const { platform, path: entryPath } = entry;
    if (typeof platform !== "string" || !PLATFORM_SET.has(platform)) {
      push("mapping-entry", `${label}: unknown platform ${JSON.stringify(platform)}`);
      return;
    }
    if (typeof entryPath !== "string" || entryPath.length === 0) {
      push("mapping-entry", `${label}: path must be a non-empty string`);
      return;
    }
    const key = `${platform}|${entryPath}`;
    if (mappingKeys.has(key)) {
      push("mapping-duplicate", `${label}: duplicate key ${platform} ${entryPath}`);
    } else {
      mappingKeys.add(key);
    }

    const hasSurface = entry.surface !== undefined;
    const hasNa = entry.na !== undefined;
    if (hasSurface === hasNa) {
      push("mapping-target", `${label}: exactly one of "surface" or "na" is required`);
      return;
    }
    if (hasNa) {
      stats.na += 1;
      if (typeof entry.na !== "string" || !NA_KIND_SET.has(entry.na)) {
        push(
          "na-kind",
          `${label}: na ${JSON.stringify(entry.na)} is not one of ${NA_KINDS.join(", ")}`,
        );
      }
      if (typeof entry.reason !== "string" || entry.reason.trim().length === 0) {
        push("na-reason", `${label}: na ${JSON.stringify(entry.na)} needs a non-empty reason`);
      }
      return;
    }

    if (typeof entry.surface !== "string" || entry.surface.length === 0) {
      push("mapping-target", `${label}: surface must be a non-empty string`);
      return;
    }
    const surfaceKey = `${platform}|${entry.surface}`;
    if (!declared.has(surfaceKey)) {
      push(
        "mapping-unknown-surface",
        `${label}: no surface ${platform} ${entry.surface} in ${SURFACES_JSON} surfaces[]`,
      );
    }
    used.add(surfaceKey);
  });

  for (const [key, layout] of declared) {
    if (!used.has(key)) {
      push(
        "surface-unused",
        `${formatKey(key)}: declared (${layout}) but no mapping entry references it`,
      );
    }
  }

  const committedKeys = new Set();
  const entries =
    isPlainObject(committedRoutes) && Array.isArray(committedRoutes.entries)
      ? committedRoutes.entries
      : [];
  for (const entry of entries) {
    if (!isPlainObject(entry)) continue;
    if (typeof entry.platform !== "string" || typeof entry.path !== "string") continue;
    committedKeys.add(`${entry.platform}|${entry.path}`);
  }
  for (const key of committedKeys) {
    if (!mappingKeys.has(key)) {
      push(
        "mapping-missing",
        `${formatKey(key)}: committed route has no ${SURFACES_JSON} mapping entry`,
      );
    }
  }
  for (const key of mappingKeys) {
    if (!committedKeys.has(key)) {
      push("mapping-extra", `${formatKey(key)}: mapping path is outside ${COMMITTED_JSON}`);
    }
  }

  return { findings, stats };
}

// ---------------------------------------------------------------------------
// Layout-file coverage
// ---------------------------------------------------------------------------

/** Authored layout files under design/layout/<platform>/, project-relative. */
export function collectLayoutFiles(root) {
  const files = [];
  for (const platform of PLATFORMS) {
    const directory = path.join(root, "design", "layout", platform);
    if (!existsSync(directory)) continue;
    for (const name of readdirSync(directory).sort(compareStrings)) {
      if (!name.endsWith(".json")) continue;
      const absolute = path.join(directory, name);
      let isFile = false;
      try {
        isFile = statSync(absolute).isFile();
      } catch {
        isFile = false;
      }
      if (!isFile) continue;
      files.push(`design/layout/${platform}/${name}`);
    }
  }
  return files;
}

/**
 * A surface is covered iff its declared layout file exists. Declared surfaces
 * without a file are `pending`; layout files for undeclared surfaces are
 * reported as orphans (hard errors).
 */
export function checkCoverage({ surfacesDoc, layoutFiles }) {
  const declared =
    isPlainObject(surfacesDoc) && Array.isArray(surfacesDoc.surfaces)
      ? surfacesDoc.surfaces
      : [];
  const fileSet = new Set(layoutFiles.map((file) => normalizeProjectPath(file)));
  const rows = [];
  const usedLayouts = new Set();
  const counts = {
    web: { declared: 0, covered: 0, pending: 0 },
    gov: { declared: 0, covered: 0, pending: 0 },
    mobile: { declared: 0, covered: 0, pending: 0 },
  };

  for (const entry of declared) {
    if (!isPlainObject(entry)) continue;
    const { platform, surface, layout } = entry;
    if (!PLATFORM_SET.has(platform)) continue;
    if (typeof surface !== "string" || typeof layout !== "string") continue;
    const normalizedLayout = normalizeProjectPath(layout);
    const covered = fileSet.has(normalizedLayout);
    if (covered) usedLayouts.add(normalizedLayout);
    rows.push({ platform, surface, layout: normalizedLayout, covered });
    counts[platform].declared += 1;
    if (covered) counts[platform].covered += 1;
    else counts[platform].pending += 1;
  }

  const orphans = [...fileSet].filter((file) => !usedLayouts.has(file)).sort(compareStrings);

  return {
    rows,
    covered: rows.filter((row) => row.covered),
    pending: rows.filter((row) => !row.covered),
    orphans,
    counts,
  };
}

/** Coverage gate decision: findings always red; pending only under --strict. */
export function coverageExitCode({ findings, coverage, strict = false }) {
  if (findings.length > 0) return 1;
  if (strict && coverage.pending.length > 0) return 1;
  return 0;
}

/**
 * Reads documents/plan/committed_routes.md, design/layout/committed_routes.json,
 * design/layout/surfaces.json and the layout directories under `root`, then
 * runs inventory, surface and coverage checks. Throws on IO/parse failure.
 */
export function evaluateCoverage({ root, expected = FROZEN_COUNTS }) {
  const markdown = readText(root, COMMITTED_MD);
  const committedRoutes = readJson(root, COMMITTED_JSON);
  const surfacesDoc = readJson(root, SURFACES_JSON);

  const inventory = checkInventory({ markdown, committedRoutes, expected });
  const surfaces = checkSurfaces({ surfacesDoc, committedRoutes });
  const coverage = checkCoverage({ surfacesDoc, layoutFiles: collectLayoutFiles(root) });

  const findings = [...inventory.findings, ...surfaces.findings];
  for (const file of coverage.orphans) {
    findings.push({
      code: "layout-undeclared",
      detail: `${file}: layout file exists for a surface that ${SURFACES_JSON} does not declare`,
    });
  }

  return { findings, inventory: inventory.stats, surfaces: surfaces.stats, coverage };
}

// ---------------------------------------------------------------------------
// Delegation to the Rust binary (validate / drift / conformance)
// ---------------------------------------------------------------------------

function trellisBinaryStatus(root) {
  const manifestPath = path.join(root, TRELLIS_MANIFEST);
  if (!existsSync(manifestPath)) {
    return { available: false, reason: `${TRELLIS_MANIFEST} not found under ${root}` };
  }
  const manifest = readFileSync(manifestPath, "utf8");
  const declared = new RegExp(`name\\s*=\\s*"${TRELLIS_BIN}"`).test(manifest);
  if (!declared) {
    return {
      available: false,
      reason: `bin ${TRELLIS_BIN} is not declared in ${TRELLIS_MANIFEST}`,
    };
  }
  return { available: true, reason: null };
}

function runDelegated({ job, root, measurements }) {
  const binary = trellisBinaryStatus(root);
  if (!binary.available) {
    console.error(`trellis: ${job}: ${binary.reason}; the Rust trellis binary is required`);
    console.log(`trellis: ${job} unavailable (exit 2)`);
    return 2;
  }

  const args = [
    "run",
    "--quiet",
    "--locked",
    "-p",
    TRELLIS_PACKAGE,
    "--bin",
    TRELLIS_BIN,
    "--",
    job,
    "--root",
    root,
  ];
  if (job === "conformance") {
    args.push("--measurements", path.resolve(root, measurements));
  }

  console.log(
    `trellis: ${job} → cargo run -p ${TRELLIS_PACKAGE} --bin ${TRELLIS_BIN} -- ${job} --root ${root}`,
  );
  const result = spawnSync("cargo", args, { cwd: root, stdio: "inherit" });
  if (result.error) {
    const reason =
      result.error.code === "ENOENT"
        ? "cargo not found on PATH"
        : `cargo failed to start (${result.error.message})`;
    console.error(`trellis: ${job}: ${reason}`);
    console.log(`trellis: ${job} unavailable (exit 2)`);
    return 2;
  }

  const status = result.status ?? 2;
  if (status === 0) {
    console.log(`trellis: ${job} ok`);
    return 0;
  }
  if (status === 1) {
    console.log(`trellis: ${job} FAIL (exit 1)`);
    return 1;
  }
  // 2 means "subcommand not implemented"; anything else is a build/runtime
  // failure of the delegated tool. Both map to "tool unavailable".
  console.log(`trellis: ${job} unavailable (exit ${status})`);
  return 2;
}

// ---------------------------------------------------------------------------
// --job coverage
// ---------------------------------------------------------------------------

function runCoverageCli({ root, strict }) {
  let result;
  try {
    result = evaluateCoverage({ root });
  } catch (error) {
    const reason = error instanceof Error ? error.message : String(error);
    console.error(`trellis: coverage: ${reason}`);
    console.log("trellis: coverage unavailable (exit 2)");
    return 2;
  }

  for (const finding of result.findings) {
    console.error(`trellis: coverage: ${finding.code}: ${finding.detail}`);
  }
  for (const row of result.coverage.pending) {
    console.log(`trellis: pending ${row.platform}/${row.surface} (${row.layout})`);
  }

  const inventory = result.inventory.json;
  const declared = result.surfaces.surfaces;
  const { counts } = result.coverage;
  const covered = result.coverage.covered.length;
  const pending = result.coverage.pending.length;
  console.log(
    `trellis: inventory ${inventory.total} entries (web ${inventory.web}, gov ${inventory.gov}, mobile ${inventory.mobile})`,
  );
  console.log(
    `trellis: surfaces ${declared.total} declared (web ${declared.web}, gov ${declared.gov}, mobile ${declared.mobile}), ${result.surfaces.mapping} mapping, ${result.surfaces.na} N/A`,
  );
  console.log(
    `trellis: coverage ${covered}/${covered + pending} covered, ${pending} pending (web ${counts.web.pending}, gov ${counts.gov.pending}, mobile ${counts.mobile.pending})`,
  );

  const exitCode = coverageExitCode({ findings: result.findings, coverage: result.coverage, strict });
  if (exitCode === 0) {
    console.log("trellis: coverage ok");
  } else if (result.findings.length > 0) {
    console.log(`trellis: coverage FAIL (${result.findings.length} finding(s))`);
  } else {
    console.log(`trellis: coverage FAIL (${pending} pending surface(s); --strict)`);
  }
  return exitCode;
}

// ---------------------------------------------------------------------------
// --self-test (tmp fixture trees, never writes into the repository)
// ---------------------------------------------------------------------------

const FIXTURE_COUNTS = Object.freeze({ tier1: 2, tier2: 1, web: 3, gov: 1, mobile: 2 });

const FIXTURE_MARKDOWN = [
  "# Committed route list — fixture",
  "",
  "Intro paragraph that must not be parsed as table rows.",
  "",
  "## Tier 1 — Stage 2B pilot (Web)",
  "",
  "| Route | Тип | Зачем в Tier 1 | Гейт |",
  "| --- | --- | --- | --- |",
  "| `/login` | auth-форма | form | G1/G2 |",
  "| `/feed` | список | list | G1 |",
  "",
  "## Tier 2 — committed 2026-12-12 (Web)",
  "",
  "| Route | Тип | Условие |",
  "| --- | --- | --- |",
  "| `/music` | хаб | committed |",
  "",
  "## Gov — отдельное committed-приложение (W8)",
  "",
  "| Route | Route group | Источник | Shell slice |",
  "| --- | --- | --- | --- |",
  "| `/circles` | `(civic)` | `apps/gov/app/(civic)/circles/page.tsx` | mounted |",
  "",
  "## Mobile — committed routes (W9a gate)",
  "",
  "### Инвентаризация — 47 файлов",
  "",
  "| Файл (`apps/mobile/app/…`) | Путь | Группа | Kind | Target | Примечание |",
  "| --- | --- | --- | --- | --- | --- |",
  "| `apps/mobile/app/(tabs)/feed/index.tsx` | `/feed` | `(tabs)/feed` | tab | W9c3 | Лента |",
  "| `apps/mobile/app/_layout.tsx` | — | root | auxiliary | auxiliary | Root stack |",
  "",
  "### Сводка по группам",
  "",
  "| Группа W9a | Файлов | Состав |",
  "| --- | --- | --- |",
  "| **Итого** | **2** | fixture |",
].join("\n");

function fixtureCommittedRoutes() {
  return {
    version: 1,
    entries: [
      { platform: "web", path: "apps/web/app/login/page.tsx", route: "/login" },
      { platform: "web", path: "apps/web/app/feed/page.tsx", route: "/feed" },
      { platform: "web", path: "apps/web/app/music/page.tsx", route: "/music" },
      { platform: "gov", path: "apps/gov/app/(civic)/circles/page.tsx", route: "/circles" },
      { platform: "mobile", path: "apps/mobile/app/(tabs)/feed/index.tsx", route: "/feed" },
      { platform: "mobile", path: "apps/mobile/app/_layout.tsx" },
    ],
  };
}

function fixtureSurfacesDoc() {
  return {
    version: 1,
    surfaces: [
      { platform: "web", surface: "login", layout: "design/layout/web/login.json" },
      { platform: "web", surface: "feed", layout: "design/layout/web/feed.json" },
      { platform: "web", surface: "music", layout: "design/layout/web/music.json" },
      { platform: "gov", surface: "circles", layout: "design/layout/gov/circles.json" },
      { platform: "mobile", surface: "feed", layout: "design/layout/mobile/feed.json" },
    ],
    mapping: [
      { platform: "web", path: "apps/web/app/login/page.tsx", surface: "login" },
      { platform: "web", path: "apps/web/app/feed/page.tsx", surface: "feed" },
      { platform: "web", path: "apps/web/app/music/page.tsx", surface: "music" },
      { platform: "gov", path: "apps/gov/app/(civic)/circles/page.tsx", surface: "circles" },
      { platform: "mobile", path: "apps/mobile/app/(tabs)/feed/index.tsx", surface: "feed" },
      {
        platform: "mobile",
        path: "apps/mobile/app/_layout.tsx",
        na: "shell",
        reason: "Root stack shell; no screen of its own.",
      },
    ],
  };
}

function fixtureBase() {
  return {
    markdown: FIXTURE_MARKDOWN,
    committedRoutes: fixtureCommittedRoutes(),
    surfacesDoc: fixtureSurfacesDoc(),
    layouts: ["design/layout/web/feed.json"],
  };
}

function writeFixtureTree(root, fixture) {
  const markdownPath = path.join(root, COMMITTED_MD);
  mkdirSync(path.dirname(markdownPath), { recursive: true });
  writeFileSync(markdownPath, fixture.markdown);

  const committedPath = path.join(root, COMMITTED_JSON);
  mkdirSync(path.dirname(committedPath), { recursive: true });
  writeFileSync(committedPath, `${JSON.stringify(fixture.committedRoutes, null, 2)}\n`);

  const surfacesPath = path.join(root, SURFACES_JSON);
  writeFileSync(surfacesPath, `${JSON.stringify(fixture.surfacesDoc, null, 2)}\n`);

  for (const layout of fixture.layouts ?? []) {
    const absolute = path.join(root, layout);
    mkdirSync(path.dirname(absolute), { recursive: true });
    writeFileSync(absolute, "{}\n");
  }
}

export function runSelfTest({ log = (line) => console.log(line), logError = (line) => console.error(line) } = {}) {
  const failures = [];
  const check = (name, condition, detail) => {
    if (!condition) failures.push({ name, detail });
  };
  const expectCode = (name, result, code) => {
    const codes = result.findings.map((finding) => finding.code);
    check(name, codes.includes(code), `expected finding "${code}", got [${codes.join(", ")}]`);
  };
  const caseRoot = (mutate) => {
    const root = mkdtempSync(path.join(tmpdir(), "flora-trellis-cli-"));
    try {
      const fixture = structuredClone(fixtureBase());
      mutate(fixture);
      writeFixtureTree(root, fixture);
      return evaluateCoverage({ root, expected: FIXTURE_COUNTS });
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  };

  try {
    const valid = caseRoot(() => {});
    check(
      "valid inventory and surfaces",
      valid.findings.length === 0,
      `valid fixture reported [${valid.findings.map((finding) => finding.code).join(", ")}]`,
    );
    check(
      "valid coverage counts",
      valid.coverage.covered.length === 1 &&
        valid.coverage.pending.length === 4 &&
        valid.coverage.orphans.length === 0,
      `covered ${valid.coverage.covered.length}, pending ${valid.coverage.pending.length}, orphans ${valid.coverage.orphans.length}`,
    );
    check(
      "valid non-strict exit",
      coverageExitCode({ findings: valid.findings, coverage: valid.coverage, strict: false }) === 0,
      "non-strict run over pending surfaces must exit 0",
    );
    check(
      "valid strict exit",
      coverageExitCode({ findings: valid.findings, coverage: valid.coverage, strict: true }) === 1,
      "--strict run over pending surfaces must exit 1",
    );

    const missingMapping = caseRoot((fixture) => {
      fixture.surfacesDoc.mapping = fixture.surfacesDoc.mapping.filter(
        (entry) => entry.platform !== "web" || entry.path !== "apps/web/app/music/page.tsx",
      );
    });
    expectCode("missing mapping", missingMapping, "mapping-missing");

    const extraMapping = caseRoot((fixture) => {
      fixture.surfacesDoc.mapping.push({
        platform: "web",
        path: "apps/web/app/ghost/page.tsx",
        surface: "login",
      });
    });
    expectCode("extra mapping", extraMapping, "mapping-extra");

    const naWithoutReason = caseRoot((fixture) => {
      const entry = fixture.surfacesDoc.mapping.find((candidate) => candidate.na === "shell");
      entry.reason = "  ";
    });
    expectCode("N/A without reason", naWithoutReason, "na-reason");

    const duplicateKey = caseRoot((fixture) => {
      fixture.surfacesDoc.surfaces.push({
        platform: "web",
        surface: "feed",
        layout: "design/layout/web/feed.json",
      });
    });
    expectCode("duplicate surface key", duplicateKey, "surface-duplicate");

    const routeMismatch = caseRoot((fixture) => {
      const entry = fixture.committedRoutes.entries.find(
        (candidate) => candidate.platform === "web" && candidate.route === "/music",
      );
      entry.route = "/music-hub";
    });
    expectCode("route mismatch (missing)", routeMismatch, "inventory-route-missing");
    expectCode("route mismatch (extra)", routeMismatch, "inventory-route-extra");

    const undeclaredLayout = caseRoot((fixture) => {
      fixture.layouts.push("design/layout/web/ghost.json");
    });
    expectCode("layout for undeclared surface", undeclaredLayout, "layout-undeclared");
  } catch (error) {
    failures.push({
      name: "self-test runtime",
      detail: error instanceof Error ? error.message : String(error),
    });
  }

  if (failures.length > 0) {
    for (const failure of failures) {
      logError(`trellis: self-test FAIL: ${failure.name}: ${failure.detail}`);
    }
    log(`trellis: self-test FAIL (${failures.length} check(s))`);
    return 1;
  }

  log("trellis: self-test: valid fixture clean, broken fixtures reported expected findings");
  log("trellis: self-test ok (7 fixture case(s))");
  return 0;
}

// ---------------------------------------------------------------------------
// CLI argument parsing and dispatch
// ---------------------------------------------------------------------------

/**
 * Parses `--job coverage [--strict] [--root <path>] [--self-test]` and the
 * delegated job forms. Returns `{ok: true, options}` or `{ok: false, message}`.
 */
export function parseArguments(argv) {
  const options = {
    job: null,
    strict: false,
    root: null,
    selfTest: false,
    measurements: null,
  };
  const seen = new Set();

  for (let index = 0; index < argv.length; index += 1) {
    const argument = argv[index];
    const takeValue = (flag) => {
      const value = argv[index + 1];
      if (value === undefined || value.startsWith("--")) {
        return { ok: false, message: `${flag} needs a value` };
      }
      index += 1;
      return { ok: true, value };
    };
    const markFlag = (flag) => {
      if (seen.has(flag)) return { ok: false, message: `${flag} given more than once` };
      seen.add(flag);
      return { ok: true };
    };

    if (argument === "--job" || argument === "--root" || argument === "--measurements") {
      const marked = markFlag(argument);
      if (!marked.ok) return marked;
      const taken = takeValue(argument);
      if (!taken.ok) return taken;
      if (argument === "--job") options.job = taken.value;
      else if (argument === "--root") options.root = taken.value;
      else options.measurements = taken.value;
      continue;
    }
    if (argument === "--strict" || argument === "--self-test") {
      const marked = markFlag(argument);
      if (!marked.ok) return marked;
      if (argument === "--strict") options.strict = true;
      else options.selfTest = true;
      continue;
    }
    return { ok: false, message: `unknown argument: ${argument}` };
  }

  if (options.job === null) return { ok: false, message: "--job is required" };
  if (!JOBS.includes(options.job)) return { ok: false, message: `unknown job "${options.job}"` };

  if (options.job === "coverage") {
    if (options.measurements !== null) {
      return { ok: false, message: "--measurements is only valid with --job conformance" };
    }
  } else {
    if (options.strict) return { ok: false, message: "--strict is only valid with --job coverage" };
    if (options.selfTest) return { ok: false, message: "--self-test is only valid with --job coverage" };
    if (options.job === "conformance" && options.measurements === null) {
      return { ok: false, message: "--job conformance needs --measurements <file>" };
    }
    if (options.job !== "conformance" && options.measurements !== null) {
      return { ok: false, message: "--measurements is only valid with --job conformance" };
    }
  }

  return { ok: true, options };
}

export function main(argv) {
  const parsed = parseArguments(argv);
  if (!parsed.ok) {
    console.error(`trellis: ${parsed.message}`);
    console.error(USAGE);
    return 2;
  }

  const { job, strict, selfTest, measurements } = parsed.options;
  if (selfTest) return runSelfTest();

  const root = path.resolve(process.cwd(), parsed.options.root ?? ".");
  if (!existsSync(root) || !statSync(root).isDirectory()) {
    console.error(`trellis: --root ${root}: not a directory`);
    return 2;
  }

  if (job === "coverage") return runCoverageCli({ root, strict });

  if (job === "conformance") {
    const measurementsPath = path.resolve(root, measurements);
    if (!existsSync(measurementsPath)) {
      console.error(`trellis: conformance: measurements file not found: ${measurementsPath}`);
      console.log("trellis: conformance unavailable (exit 2)");
      return 2;
    }
  }
  return runDelegated({ job, root, measurements });
}

const isMain =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (isMain) {
  process.exitCode = main(process.argv.slice(2));
}
