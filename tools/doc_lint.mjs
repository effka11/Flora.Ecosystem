#!/usr/bin/env node
// Docs gate for Flora markdown: link check + numeric TTL + cross-doc rules.
// No external dependencies.
//
// Usage:
//   node tools/doc_lint.mjs              # link check + numeric TTL + cross-doc rules
//   node tools/doc_lint.mjs --self-test  # green/red fixtures from tools/doc_lint_fixtures
//
// Numeric TTL rules (`documents/plan/w0b_scaffold_plan.md` §3 P1-7) fire only on a line that
// carries both the concept and a TTL phrase, so prose that merely names a context stays clean.
// The TTL phrase is anchored on an explicit marker (`TTL`, `remains`, `остаётся`) followed by a
// duration; deltas such as `overlap ≥ TTL + 60 s` and caches such as `cache ≤ 60 s` do not match.
//
// Cross-doc rules encode `implementation_plan.md` §0 rule 10 (bare `W2c1b` is an aggregate label
// only) and the canonical `apps/_shared` path (`web/` and `desktop/` are not created).

import assert from "node:assert/strict";
import { readFile, readdir, stat } from "node:fs/promises";
import { dirname, extname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(scriptDir, "..");
const fixtureDir = join(scriptDir, "doc_lint_fixtures");

const roots = [
  "next_architecture.md",
  "architecture.md",
  "AGENTS.md",
  "documents",
  "design",
  "i18n",
];

const skipDirs = new Set([
  ".git",
  "node_modules",
  "target",
  "local",
  ".chunkhound",
  ".playwright-mcp",
  "polygon-images",
  "polygon-out-i-v14",
]);

/**
 * Numeric TTL scan set. Historical notes (execution log, implementation plan) stay out: they
 * quote superseded values on purpose.
 */
export const NUMERIC_TTL_DOCS = Object.freeze([
  "next_architecture.md",
  "documents/security/web_upstream_trust.md",
  "documents/security/origin_bridge.md",
  "documents/security/token_lifecycle.md",
  "documents/plan/transition.md",
  "documents/plan/pre_execution_decisions.md",
]);

/** Cross-doc scan set for the `W2c1b` and `apps/_shared` rules. */
export const CROSS_DOC_DOCS = Object.freeze([
  "next_architecture.md",
  "architecture.md",
  "documents/plan/transition.md",
  "documents/plan/status_matrix.md",
  "documents/plan/stage2b_rust_ui.md",
  "documents/plan/committed_routes.md",
  "documents/security/legacy_state_migration.md",
]);

const linkRe = /!?\[[^\]]*\]\(([^)]+)\)/g;
const refLinkRe = /^\s*\[[^\]]+\]:\s*(\S+)/gm;

// Known pre-Rust C# paths in FIRA docs; tracked separately, not a green-field gate.
const legacyPrefixes = [
  "../../Modules/",
  "../../tests/Flora.GoldenVectors/",
  "../../backend/crates/modules/",
];

function isExternal(target) {
  return (
    target.startsWith("http://") ||
    target.startsWith("https://") ||
    target.startsWith("mailto:") ||
    target.startsWith("tel:") ||
    target.startsWith("data:") ||
    target.startsWith("#")
  );
}

function cleanTarget(raw) {
  let target = raw.trim();
  if (target.startsWith("<") && target.endsWith(">")) {
    target = target.slice(1, -1);
  }
  const space = target.search(/\s/);
  if (space !== -1) target = target.slice(0, space);
  return target.split("#")[0].split("?")[0];
}

async function walk(path) {
  const info = await stat(path);
  if (info.isFile()) {
    return extname(path) === ".md" ? [path] : [];
  }
  if (!info.isDirectory()) return [];
  const name = path.split(/[\\/]/).pop();
  if (skipDirs.has(name)) return [];
  const entries = await readdir(path, { withFileTypes: true });
  const files = [];
  for (const entry of entries) {
    files.push(...(await walk(join(path, entry.name))));
  }
  return files;
}

function lineOf(text, index) {
  return text.slice(0, index).split("\n").length;
}

async function defaultIsFile(path) {
  try {
    await stat(path);
    return true;
  } catch {
    return false;
  }
}

/**
 * Link findings of one document. `isFile` is injected so `node:test` can resolve targets
 * without touching the filesystem.
 */
export async function checkLinks({ file, text, isFile, relFile }) {
  const relativeFile =
    relFile ?? relative(repoRoot, file).split("\\").join("/");
  const targets = [];
  for (const match of text.matchAll(linkRe)) {
    targets.push({ raw: match[1], index: match.index ?? 0 });
  }
  for (const match of text.matchAll(refLinkRe)) {
    targets.push({ raw: match[1], index: match.index ?? 0 });
  }

  const broken = [];
  const legacy = [];
  const exists = isFile ?? defaultIsFile;

  for (const { raw, index } of targets) {
    const target = cleanTarget(raw);
    if (!target || isExternal(target)) continue;
    if (
      relativeFile.startsWith("documents/fira/") &&
      legacyPrefixes.some((prefix) => target.startsWith(prefix))
    ) {
      legacy.push({
        file: relativeFile,
        line: lineOf(text, index),
        target: raw,
      });
      continue;
    }
    const absolute = target.startsWith("/")
      ? resolve(repoRoot, target.slice(1))
      : resolve(dirname(file), target);
    if (!(await exists(absolute))) {
      broken.push({
        file: relativeFile,
        line: lineOf(text, index),
        target: raw,
      });
    }
  }

  return { broken, legacy };
}

// ---------------------------------------------------------------------------
// Numeric TTL rules
// ---------------------------------------------------------------------------

const UNIT_SECONDS = new Map([
  ["s", 1],
  ["sec", 1],
  ["secs", 1],
  ["second", 1],
  ["seconds", 1],
  ["m", 60],
  ["min", 60],
  ["mins", 60],
  ["minute", 60],
  ["minutes", 60],
]);

// Number, an optional `30/60` list, then a unit. Longest unit alternatives come first so
// `seconds` is not read as `s` + `econds`.
const DURATION_PATTERN =
  String.raw`(\d+(?:[.,]\d+)?(?:\s*/\s*\d+(?:[.,]\d+)?)*)\s*` +
  String.raw`(seconds?|minutes?|secs?|mins?|min|sec|m|s)\b`;

// `TTL ≤ 30 s`, `TTL — 30/60 min`, `TTL remains ≤60 s`, `остаётся ≤60 s`. A `+` before the
// number (a delta) or a `;` before it does not match.
const TTL_ASSERTION_PATTERN =
  String.raw`(?:TTL|remains?|остаётся|остаются)\s*` +
  String.raw`(?:(?:<=|=|:|—|–|-)\s*)?` +
  String.raw`(?:(?:remains?|остаётся|остаются)\s*)?` +
  String.raw`(?:(?:<=|=)\s*)?` +
  DURATION_PATTERN;

const FORM_TOKEN_RULE = Object.freeze({
  rule: "numeric-form-token",
  label: "form_token TTL",
  expected: "30 min default / 60 min Gov long-form",
});
const FORM_TOKEN_ALLOWED_SECONDS = Object.freeze([30 * 60, 60 * 60]);

const NUMERIC_RULES = Object.freeze([
  Object.freeze({
    rule: "numeric-upstream-context",
    pattern: "UpstreamContext|X-Flora-Upstream-Context",
    allowedSeconds: Object.freeze([30]),
    expected: "30 s",
    label: "UpstreamContext TTL",
  }),
  Object.freeze({
    rule: "numeric-render-context",
    pattern: "RenderContext|X-Flora-Render-Context",
    allowedSeconds: Object.freeze([60]),
    expected: "60 s",
    label: "RenderContext TTL",
  }),
  Object.freeze({
    rule: "numeric-bridge-ticket",
    pattern: "bridge_ticket",
    allowedSeconds: Object.freeze([60]),
    expected: "60 s",
    label: "bridge_ticket TTL",
  }),
  Object.freeze({
    rule: "numeric-service-jwt",
    pattern: "service[ -]JWT",
    allowedSeconds: Object.freeze([5 * 60]),
    expected: "5 min",
    label: "service JWT TTL",
  }),
]);

const FORM_TOKEN_PATTERN = "form[ _-]token";

function formatSeconds(seconds) {
  if (seconds >= 120 && seconds % 60 === 0) return `${seconds / 60} min`;
  return `${seconds} s`;
}

function normalizeLine(line) {
  return line
    .replaceAll("\u00A0", " ")
    .replaceAll("≤", "<=")
    .replaceAll("≥", ">=")
    .replace(/\s+/g, " ");
}

function toSeconds(raw, unit) {
  const factor = UNIT_SECONDS.get(unit.toLowerCase()) ?? 1;
  return Math.round(Number.parseFloat(raw.replace(",", ".")) * factor);
}

/** Durations of every TTL assertion inside `scope`, in seconds. */
function ttlAssertions(scope) {
  const found = [];
  const pattern = new RegExp(TTL_ASSERTION_PATTERN, "gi");
  for (const match of scope.matchAll(pattern)) {
    const after = scope.slice((match.index ?? 0) + match[0].length);
    // `TTL = 10 min replay window` belongs to the form idempotency record, not to a token.
    if (/^\s*replay\s+window/i.test(after)) continue;
    for (const raw of match[1].split("/")) {
      const seconds = toSeconds(raw.trim(), match[2]);
      if (Number.isFinite(seconds)) found.push(seconds);
    }
  }
  return found;
}

function conceptMatches(line) {
  const matches = [];
  for (const rule of NUMERIC_RULES) {
    const pattern = new RegExp(rule.pattern, "gi");
    for (const match of line.matchAll(pattern)) {
      matches.push({ index: match.index ?? 0, rule });
    }
  }
  const formToken = new RegExp(FORM_TOKEN_PATTERN, "gi");
  for (const match of line.matchAll(formToken)) {
    matches.push({ index: match.index ?? 0, rule: FORM_TOKEN_RULE });
  }
  return matches.sort((left, right) => left.index - right.index);
}

/**
 * Numeric TTL violations of a document: one finding per rule per line, `{ line, rule, message }`.
 *
 * Pure: no filesystem, no globals mutated, so `--self-test` and `node:test` can feed samples.
 */
export function checkNumericTtl(text) {
  const violations = [];
  const lines = text.split(/\r?\n/);

  lines.forEach((rawLine, index) => {
    const line = normalizeLine(rawLine);
    const lineNumber = index + 1;
    const reported = new Set();
    const report = (rule, message) => {
      if (reported.has(rule)) return;
      reported.add(rule);
      violations.push({ line: lineNumber, rule, message });
    };

    const matches = conceptMatches(line);
    for (const [position, match] of matches.entries()) {
      // A TTL belongs to the nearest preceding concept: stop at the next concept mention.
      const scopeEnd = matches[position + 1]?.index ?? line.length;
      const scope = line.slice(match.index, scopeEnd);
      const assertions = ttlAssertions(scope);
      if (assertions.length === 0) continue;

      for (const seconds of assertions) {
        if (match.rule === FORM_TOKEN_RULE) {
          if (!FORM_TOKEN_ALLOWED_SECONDS.includes(seconds)) {
            report(
              FORM_TOKEN_RULE.rule,
              `${FORM_TOKEN_RULE.label} must be ${FORM_TOKEN_RULE.expected}; found ${formatSeconds(seconds)}`,
            );
          }
          continue;
        }
        if (!match.rule.allowedSeconds.includes(seconds)) {
          report(
            match.rule.rule,
            `${match.rule.label} must be ${match.rule.expected}; found ${formatSeconds(seconds)}`,
          );
        }
      }

      if (
        match.rule === FORM_TOKEN_RULE &&
        /gov|long-form/i.test(line) &&
        !/\b60\b/.test(line)
      ) {
        report(
          "numeric-form-token-gov-60m",
          "form_token Gov long-form TTL must also carry 60 min",
        );
      }
    }

    const skewPattern = /clock\s+skew/gi;
    for (const match of line.matchAll(skewPattern)) {
      const start = match.index ?? 0;
      const window = line.slice(start, start + 80);
      const value = new RegExp(String.raw`±\s*${DURATION_PATTERN}`, "i").exec(
        window,
      );
      if (!value) continue;
      const seconds = toSeconds(value[1], value[2]);
      if (seconds !== 60) {
        report(
          "numeric-clock-skew",
          `clock skew must be ±60 s; found ±${formatSeconds(seconds)}`,
        );
      }
    }

    const replayWithin = new RegExp(
      String.raw`replay\s+within\s+(?:<=)?\s*${DURATION_PATTERN}`,
      "gi",
    );
    for (const match of line.matchAll(replayWithin)) {
      const seconds = toSeconds(match[1], match[2]);
      if (seconds !== 10 * 60) {
        report(
          "numeric-form-idempotency",
          `form idempotency replay window must be 10 min; found ${formatSeconds(seconds)}`,
        );
      }
    }

    const replayWindow = new RegExp(
      String.raw`(\d+(?:[.,]\d+)?)\s*(minutes?|mins?|min|m)\s+replay\s+window`,
      "gi",
    );
    for (const match of line.matchAll(replayWindow)) {
      const seconds = toSeconds(match[1], match[2]);
      if (seconds !== 10 * 60) {
        report(
          "numeric-form-idempotency",
          `form idempotency record TTL must be 10 min; found ${formatSeconds(seconds)}`,
        );
      }
    }
  });

  return violations;
}

// ---------------------------------------------------------------------------
// Cross-doc rules
// ---------------------------------------------------------------------------

// A bare `W2c1b` is a label; `W2c1b-security`/`W2c1b-chat` and mermaid node ids are not.
const BARE_W2C1B_PATTERN = /\bW2c1b\b(?!-)/g;

const W2C1B_ALLOWED_MARKERS = Object.freeze([
  /\baggregate\b/i,
  /\bsplit\b/i,
  /историческ/i,
  /\blabel\b/i,
  /алиас/i,
  /ADR-22/,
]);

// Both phases on one line: the bare form is the aggregate that the line then enumerates.
const W2C1B_BOTH_PHASES = Object.freeze([
  /\bW2c1b-security\b/,
  /\bW2c1b-chat\b/,
]);

const SHARED_PATH_PATTERN =
  /\bapps\/_shared\/(?:web(?:\/server)?|desktop)(?![\w-])/;

// The line must negate the path: Russian `не создаются`/`не вводится`, English `not created`/`no`,
// a bare `без`, or a `не` directly in front of `apps/_shared`.
const NOT_CREATED_MARKERS = Object.freeze([
  /не\s+созда/i,
  /not\s+created/i,
  /не\s+вводит/i,
  /(?:^|[\s(«"'])без\s/i,
  /(?:^|[\s(«"'])no\s/i,
  /не\s+`?apps\/_shared/i,
]);

/**
 * Cross-doc violations of a document: `{ line, rule, message }`.
 *
 * Pure, like `checkNumericTtl`.
 */
export function checkCrossDoc(text) {
  const violations = [];
  text.split(/\r?\n/).forEach((line, index) => {
    const lineNumber = index + 1;

    const bare = [...line.matchAll(BARE_W2C1B_PATTERN)].length;
    if (bare > 0) {
      const allowed =
        W2C1B_ALLOWED_MARKERS.some((marker) => marker.test(line)) ||
        W2C1B_BOTH_PHASES.every((phase) => phase.test(line));
      if (!allowed) {
        violations.push({
          line: lineNumber,
          rule: "crossdoc-w2c1b",
          message:
            "bare `W2c1b` — write `W2c1b-security`/`W2c1b-chat`, or keep the aggregate label with `aggregate`/`split`/`label`/`алиас`/`ADR-22` (implementation-plan §0 rule 10)",
        });
      }
    }

    const badPath = SHARED_PATH_PATTERN.exec(line)?.[0];
    if (badPath && !NOT_CREATED_MARKERS.some((marker) => marker.test(line))) {
      violations.push({
        line: lineNumber,
        rule: "crossdoc-shared-path",
        message: `\`${badPath}\` is not created (canonical path is \`apps/_shared/server\`); the line must say so`,
      });
    }
  });
  return violations;
}

/** Every rule of one document, sorted by line then rule. */
export function lintText(text, { numeric = true, crossdoc = true } = {}) {
  const violations = [];
  if (numeric) violations.push(...checkNumericTtl(text));
  if (crossdoc) violations.push(...checkCrossDoc(text));
  return violations.sort((left, right) =>
    left.line === right.line
      ? left.rule.localeCompare(right.rule)
      : left.line - right.line,
  );
}

// ---------------------------------------------------------------------------
// Self-test fixtures
// ---------------------------------------------------------------------------

const GREEN_FIXTURES = Object.freeze(["numeric.green.md", "crossdoc.green.md"]);
const RED_FIXTURES = Object.freeze(["numeric.red.md", "crossdoc.red.md"]);

const EXPECT_PATTERN = /\bexpect:\s*([a-z0-9-]+(?:\s*,\s*[a-z0-9-]+)*)/gi;

function describeViolations(violations) {
  return violations
    .map((violation) => `${violation.line}:${violation.rule}`)
    .sort();
}

function expectedFromFixture(text) {
  const expected = [];
  text.split(/\r?\n/).forEach((line, index) => {
    for (const match of line.matchAll(EXPECT_PATTERN)) {
      for (const rule of match[1].split(",")) {
        expected.push(`${index + 1}:${rule.trim()}`);
      }
    }
  });
  return expected.sort();
}

/** Green/red fixture run; throws on a mismatch and reports how many cases matched. */
export async function runSelfTest() {
  let greenFiles = 0;
  let redCases = 0;

  for (const name of GREEN_FIXTURES) {
    const text = await readFile(join(fixtureDir, name), "utf8");
    const actual = describeViolations(lintText(text));
    assert.deepEqual(actual, [], `${name}: expected no violations`);
    greenFiles += 1;
  }

  for (const name of RED_FIXTURES) {
    const text = await readFile(join(fixtureDir, name), "utf8");
    const expected = expectedFromFixture(text);
    assert.ok(
      expected.length > 0,
      `${name}: red fixture needs expect: markers`,
    );
    const actual = describeViolations(lintText(text));
    assert.deepEqual(actual, expected, `${name}: red fixture violations`);
    redCases += expected.length;
  }

  return { greenFiles, redCases, passed: greenFiles + redCases };
}

// ---------------------------------------------------------------------------
// Gate
// ---------------------------------------------------------------------------

async function collectMarkdownFiles() {
  const files = [];
  for (const root of roots) {
    const full = resolve(repoRoot, root);
    try {
      files.push(...(await walk(full)));
    } catch {
      // Optional root missing: ignore; broken links to it are reported elsewhere.
    }
  }
  return files;
}

async function runGate() {
  const files = await collectMarkdownFiles();
  const broken = [];
  const legacy = [];
  for (const file of files) {
    const text = await readFile(file, "utf8");
    const result = await checkLinks({ file, text });
    broken.push(...result.broken);
    legacy.push(...result.legacy);
  }

  const cache = new Map();
  const readDoc = async (doc) => {
    if (!cache.has(doc)) {
      let text = null;
      try {
        text = await readFile(resolve(repoRoot, doc), "utf8");
      } catch {
        text = null;
      }
      cache.set(doc, text);
    }
    return cache.get(doc);
  };

  const missing = [];
  const numeric = [];
  for (const doc of NUMERIC_TTL_DOCS) {
    const text = await readDoc(doc);
    if (text === null) {
      missing.push(doc);
      continue;
    }
    for (const violation of checkNumericTtl(text)) {
      numeric.push({ file: doc, ...violation });
    }
  }

  const crossdoc = [];
  for (const doc of CROSS_DOC_DOCS) {
    const text = await readDoc(doc);
    if (text === null) {
      missing.push(doc);
      continue;
    }
    for (const violation of checkCrossDoc(text)) {
      crossdoc.push({ file: doc, ...violation });
    }
  }

  if (
    broken.length === 0 &&
    numeric.length === 0 &&
    crossdoc.length === 0 &&
    missing.length === 0
  ) {
    const legacyNote = legacy.length
      ? `, ${legacy.length} legacy FIRA link(s) allowlisted`
      : "";
    console.log(
      `doc-lint: ${files.length} markdown files, 0 broken links${legacyNote}, ` +
        "0 numeric TTL violations, 0 cross-doc violations",
    );
    return 0;
  }

  if (broken.length > 0) {
    console.error(
      `doc-lint: ${broken.length} broken link(s) in ${files.length} files`,
    );
    for (const item of broken) {
      console.error(`${item.file}:${item.line}: ${item.target}`);
    }
  }

  if (numeric.length > 0) {
    console.error(`doc-lint: ${numeric.length} numeric TTL violation(s)`);
    for (const item of numeric) {
      console.error(
        `${item.file}:${item.line}: [${item.rule}] ${item.message}`,
      );
    }
  }

  if (crossdoc.length > 0) {
    console.error(`doc-lint: ${crossdoc.length} cross-doc violation(s)`);
    for (const item of crossdoc) {
      console.error(
        `${item.file}:${item.line}: [${item.rule}] ${item.message}`,
      );
    }
  }

  if (missing.length > 0) {
    console.error(
      `doc-lint: ${missing.length} scan document(s) missing from the corpus`,
    );
    for (const doc of missing) console.error(`${doc}: scan document not found`);
  }

  return 1;
}

async function runCli(argv) {
  const flags = argv.filter((argument) => argument.startsWith("-"));
  const unknown = flags.filter((flag) => flag !== "--self-test");

  if (unknown.length > 0) {
    console.error(`doc-lint: unknown argument(s): ${unknown.join(", ")}`);
    console.error("usage: node tools/doc_lint.mjs [--self-test]");
    return 2;
  }

  if (flags.includes("--self-test")) {
    try {
      const { greenFiles, redCases } = await runSelfTest();
      console.log(
        `doc-lint self-test: ${greenFiles} green fixture(s) clean, ` +
          `${redCases} red fixture case(s) matched`,
      );
      return 0;
    } catch (error) {
      console.error(
        `doc-lint self-test: ${error instanceof Error ? error.message : String(error)}`,
      );
      return 1;
    }
  }

  try {
    return await runGate();
  } catch (error) {
    console.error(error);
    return 1;
  }
}

const isMain =
  process.argv[1] !== undefined &&
  resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (isMain) {
  runCli(process.argv.slice(2)).then((code) => {
    process.exitCode = code;
  });
}
