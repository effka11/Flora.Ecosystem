#!/usr/bin/env node
// Android host glue report (D2 boundary, android_kotlin_migration.md D2/P0-3):
// counts lines and bytes of the hand-written FFI host glue only:
//   * C JNI shim under core/ffi/src/main/cpp/*.c
//   * Kotlin FFI / host-callback adapters under core/ffi/src/main/kotlin/social/flora/ffi/*.kt
//   * Android host platform providers (HTTP, TokenStore, state seal, DPoP)
// Excluded: generated DTOs (src/generated/**), tests, Compose UI, core/design, core/ui.
//
// Budget from documents/perf/budgets.md: <= 500 lines / <= 30 KB (30720 bytes).
// A valid tools/android_host_glue_exception.json freezes the current size as a non-growth
// ceiling; growth past the recorded baseline fails, as does a missing exception once over
// budget. `--report-only` prints the report and always exits 0.
//
// Usage:
//   node tools/android_host_glue_report.mjs [--root <repo>] [--report-only]
//   node tools/android_host_glue_report.mjs --self-test

import assert from "node:assert/strict";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const EXCEPTION_PATH = "tools/android_host_glue_exception.json";

export const HOST_GLUE_BUDGET = Object.freeze({
  maxNonEmptyLines: 500,
  maxBytes: 30720,
});

/**
 * D2 groups. Directory groups take direct files with the listed extension only; the platform
 * list is explicit so a renamed/removed provider is reported instead of silently disappearing.
 */
export const HOST_GLUE_GROUPS = Object.freeze([
  Object.freeze({
    id: "jni-shim",
    description: "C JNI shim forwarding to the Rust FFI ABI",
    directory: "apps/mobile/android/core/ffi/src/main/cpp",
    extensions: Object.freeze([".c"]),
  }),
  Object.freeze({
    id: "ffi-adapters",
    description: "Kotlin FFI client / host-callback transport adapters",
    directory: "apps/mobile/android/core/ffi/src/main/kotlin/social/flora/ffi",
    extensions: Object.freeze([".kt"]),
  }),
  Object.freeze({
    id: "platform-providers",
    description:
      "Android host platform providers (HTTP, TokenStore, state seal, DPoP)",
    files: Object.freeze([
      "apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/AndroidHostServices.kt",
      "apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/AndroidStateStore.kt",
      "apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/AndroidTokenStore.kt",
      "apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/DpopProof.kt",
      "apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/FloraDpop.kt",
    ]),
  }),
]);

function compareStrings(left, right) {
  if (left < right) return -1;
  if (left > right) return 1;
  return 0;
}

function isRecord(value) {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Total lines + non-empty lines; CRLF and a trailing newline do not add a line. */
export function countTextMetrics(text) {
  const normalized = text.replace(/\r\n?/g, "\n");
  const body = normalized.endsWith("\n") ? normalized.slice(0, -1) : normalized;
  if (body.length === 0) return { totalLines: 0, nonEmptyLines: 0 };
  const lines = body.split("\n");
  return {
    totalLines: lines.length,
    nonEmptyLines: lines.filter((line) => line.trim().length > 0).length,
  };
}

/** Collects the configured D2 files; missing files/dirs are reported as problems. */
export function collectHostGlueFiles(root) {
  const files = [];
  const problems = [];
  for (const group of HOST_GLUE_GROUPS) {
    if (group.files !== undefined) {
      for (const relative of group.files) {
        const absolute = path.join(root, relative);
        if (!existsSync(absolute) || !statSync(absolute).isFile()) {
          problems.push({
            path: relative,
            reason: `configured host glue file is missing (group ${group.id})`,
          });
          continue;
        }
        files.push({ path: relative, group: group.id });
      }
      continue;
    }
    const directory = path.join(root, group.directory);
    if (!existsSync(directory) || !statSync(directory).isDirectory()) {
      problems.push({
        path: group.directory,
        reason: `configured host glue directory is missing (group ${group.id})`,
      });
      continue;
    }
    const matches = readdirSync(directory, { withFileTypes: true })
      .filter(
        (entry) =>
          entry.isFile() &&
          group.extensions.some((extension) => entry.name.endsWith(extension)),
      )
      .map((entry) => `${group.directory}/${entry.name}`)
      .sort(compareStrings);
    if (matches.length === 0) {
      problems.push({
        path: group.directory,
        reason: `host glue group ${group.id} matched no files`,
      });
    }
    for (const relative of matches) {
      files.push({ path: relative, group: group.id });
    }
  }
  return { files, problems };
}

export function validateException(exception) {
  const problems = [];
  if (!isRecord(exception)) return ["exception must be a JSON object"];
  if (exception.version !== 1) problems.push("exception version must be 1");
  for (const field of ["scope", "reason", "owner", "date"]) {
    if (
      typeof exception[field] !== "string" ||
      exception[field].trim().length === 0
    ) {
      problems.push(`exception ${field} must be a non-empty string`);
    }
  }
  if (
    typeof exception.date === "string" &&
    !/^\d{4}-\d{2}-\d{2}$/.test(exception.date)
  ) {
    problems.push("exception date must be YYYY-MM-DD");
  }
  if (exception.budget !== undefined) {
    if (!isRecord(exception.budget)) {
      problems.push("exception budget must be an object");
    } else {
      if (
        exception.budget.non_empty_lines !== HOST_GLUE_BUDGET.maxNonEmptyLines
      ) {
        problems.push(
          `exception budget.non_empty_lines must be ${HOST_GLUE_BUDGET.maxNonEmptyLines}`,
        );
      }
      if (exception.budget.bytes !== HOST_GLUE_BUDGET.maxBytes) {
        problems.push(
          `exception budget.bytes must be ${HOST_GLUE_BUDGET.maxBytes}`,
        );
      }
    }
  }
  if (!isRecord(exception.baseline)) {
    problems.push("exception baseline must be an object");
    return problems;
  }
  for (const field of ["files", "total_lines", "non_empty_lines", "bytes"]) {
    const value = exception.baseline[field];
    if (!Number.isInteger(value) || value < 0) {
      problems.push(
        `exception baseline.${field} must be a non-negative integer`,
      );
    }
  }
  return problems;
}

function loadException(root) {
  const absolute = path.join(root, EXCEPTION_PATH);
  if (!existsSync(absolute)) return { exception: null, problems: [] };
  let parsed;
  try {
    parsed = JSON.parse(readFileSync(absolute, "utf8"));
  } catch (error) {
    return {
      exception: null,
      problems: [
        {
          path: EXCEPTION_PATH,
          reason: `exception is not valid JSON: ${
            error instanceof Error ? error.message : String(error)
          }`,
        },
      ],
    };
  }
  const problems = validateException(parsed).map((problem) => ({
    path: EXCEPTION_PATH,
    reason: problem,
  }));
  return { exception: problems.length === 0 ? parsed : null, problems };
}

function baselineDeltas(current, baseline) {
  const exceeded = [];
  const metrics = [
    ["files", current.files, baseline.files],
    ["total_lines", current.totalLines, baseline.total_lines],
    ["non_empty_lines", current.nonEmptyLines, baseline.non_empty_lines],
    ["bytes", current.bytes, baseline.bytes],
  ];
  for (const [name, value, ceiling] of metrics) {
    if (value > ceiling)
      exceeded.push({ metric: name, current: value, baseline: ceiling });
  }
  return exceeded;
}

export function computeHostGlueReport({ root }) {
  const collected = collectHostGlueFiles(root);
  const findings = [...collected.problems];
  const files = collected.files.map((file) => {
    const absolute = path.join(root, file.path);
    const buffer = readFileSync(absolute);
    const text = buffer.toString("utf8");
    const metrics = countTextMetrics(text);
    return {
      path: file.path,
      group: file.group,
      totalLines: metrics.totalLines,
      nonEmptyLines: metrics.nonEmptyLines,
      bytes: buffer.length,
    };
  });

  const groups = HOST_GLUE_GROUPS.map((group) => {
    const groupFiles = files.filter((file) => file.group === group.id);
    return {
      id: group.id,
      description: group.description,
      files: groupFiles.length,
      totalLines: groupFiles.reduce((sum, file) => sum + file.totalLines, 0),
      nonEmptyLines: groupFiles.reduce(
        (sum, file) => sum + file.nonEmptyLines,
        0,
      ),
      bytes: groupFiles.reduce((sum, file) => sum + file.bytes, 0),
    };
  });

  const totals = {
    files: files.length,
    totalLines: files.reduce((sum, file) => sum + file.totalLines, 0),
    nonEmptyLines: files.reduce((sum, file) => sum + file.nonEmptyLines, 0),
    bytes: files.reduce((sum, file) => sum + file.bytes, 0),
  };

  const overBudget =
    totals.nonEmptyLines > HOST_GLUE_BUDGET.maxNonEmptyLines ||
    totals.bytes > HOST_GLUE_BUDGET.maxBytes;
  const delta = {
    lines: Math.max(
      0,
      totals.nonEmptyLines - HOST_GLUE_BUDGET.maxNonEmptyLines,
    ),
    bytes: Math.max(0, totals.bytes - HOST_GLUE_BUDGET.maxBytes),
  };

  const loaded = loadException(root);
  findings.push(...loaded.problems);
  const exception = loaded.exception;
  const baseline = exception?.baseline ?? null;
  let status = "ok";
  let exceeded = [];
  const notes = [];

  if (loaded.problems.length > 0) {
    status = "invalid_exception";
  } else if (!overBudget) {
    status = "ok";
    if (exception !== null) {
      notes.push(
        `${EXCEPTION_PATH} is no longer required once host glue stays within the D2 budget`,
      );
    }
  } else if (exception === null) {
    status = "over_budget";
    findings.push({
      path: EXCEPTION_PATH,
      reason:
        `host glue exceeds the D2 budget (+${delta.lines} lines, +${delta.bytes} bytes); ` +
        "add an ADR exception and record the frozen baseline in " +
        EXCEPTION_PATH,
    });
  } else {
    exceeded = baselineDeltas(totals, baseline);
    if (exceeded.length > 0) {
      status = "exception_exceeded";
      for (const item of exceeded) {
        findings.push({
          path: EXCEPTION_PATH,
          reason:
            `host glue ${item.metric} grew from baseline ${item.baseline} to ${item.current}; ` +
            "the exception is a non-growth ceiling — update it only through an ADR",
        });
      }
    } else {
      status = "accepted";
    }
  }

  if (collected.problems.length > 0 && status === "ok") {
    status = "config_error";
  }

  findings.sort((left, right) => compareStrings(left.path, right.path));
  return {
    files,
    groups,
    totals,
    budget: HOST_GLUE_BUDGET,
    overBudget,
    delta,
    exception,
    baseline,
    exceeded,
    status,
    notes,
    findings,
  };
}

// ---------------------------------------------------------------------------
// Report rendering
// ---------------------------------------------------------------------------

const STATUS_TEXT = Object.freeze({
  ok: "OK — within D2 budget",
  accepted: "EXCEEDED budget — accepted exception within recorded baseline",
  over_budget: "FAIL — budget exceeded without an exception (ADR required)",
  exception_exceeded:
    "FAIL — host glue grew past the recorded exception baseline",
  invalid_exception: "FAIL — exception file is invalid",
  config_error: "FAIL — configured host glue files are missing",
});

function formatTableRow(columns) {
  return columns.join(" | ");
}

export function formatHostGlueReport(report) {
  const lines = [];
  lines.push(
    "Android host glue report (D2 scope: JNI shim + Kotlin FFI/host callbacks + platform providers)",
  );
  lines.push(
    "excluded: generated DTOs (src/generated/**), tests, Compose UI, core/design, core/ui",
  );
  lines.push("");
  lines.push(
    formatTableRow([
      "group",
      "file",
      "total lines",
      "non-empty lines",
      "bytes",
    ]),
  );
  for (const file of report.files) {
    lines.push(
      formatTableRow([
        file.group,
        file.path,
        String(file.totalLines),
        String(file.nonEmptyLines),
        String(file.bytes),
      ]),
    );
  }
  lines.push(
    formatTableRow([
      "TOTAL",
      `${report.totals.files} file(s)`,
      String(report.totals.totalLines),
      String(report.totals.nonEmptyLines),
      String(report.totals.bytes),
    ]),
  );
  lines.push("");
  lines.push(
    `budget (D2): <= ${report.budget.maxNonEmptyLines} non-empty lines / <= ${report.budget.maxBytes} bytes (documents/perf/budgets.md; total lines reported too)`,
  );
  lines.push(
    report.overBudget
      ? `budget status: EXCEEDED (+${report.delta.lines} non-empty lines, +${report.delta.bytes} bytes)`
      : "budget status: within budget",
  );
  if (report.exception !== null) {
    lines.push(
      `exception: ${EXCEPTION_PATH} | owner: ${report.exception.owner} | date: ${report.exception.date}`,
    );
    lines.push(`scope: ${report.exception.scope}`);
    lines.push(`reason: ${report.exception.reason}`);
    lines.push(
      `baseline (ceiling): ${report.baseline.files} files, ${report.baseline.total_lines} total lines, ${report.baseline.non_empty_lines} non-empty lines, ${report.baseline.bytes} bytes`,
    );
    if (report.exceeded.length > 0) {
      for (const item of report.exceeded) {
        lines.push(
          `exceeded: ${item.metric} ${item.current} > baseline ${item.baseline}`,
        );
      }
    }
  } else {
    lines.push("exception: none configured");
  }
  for (const note of report.notes) lines.push(`note: ${note}`);
  lines.push(`status: ${STATUS_TEXT[report.status] ?? report.status}`);
  for (const finding of report.findings) {
    lines.push(`finding | ${finding.path} | ${finding.reason}`);
  }
  return lines.join("\n");
}

// ---------------------------------------------------------------------------
// Self-test fixtures (temporary trees; mirrored paths)
// ---------------------------------------------------------------------------

function writeFixtureFile(root, relative, content) {
  const absolute = path.join(root, relative);
  mkdirSync(path.dirname(absolute), { recursive: true });
  writeFileSync(absolute, content);
}

function buildHostGlueFixture(root, { fillerLines = 1, skipFile = null } = {}) {
  const filler = Array.from(
    { length: fillerLines },
    (_, index) => `line ${index + 1}`,
  ).join("\n");
  writeFixtureFile(
    root,
    "apps/mobile/android/core/ffi/src/main/cpp/flora_client_ffi_jni.c",
    `${filler}\n`,
  );
  const ffiAdapters = [
    "FfiAbi.kt",
    "FfiClient.kt",
    "FfiFrames.kt",
    "FfiHostServices.kt",
    "FfiPoller.kt",
    "FfiTransport.kt",
    "FloraClientFfiNative.kt",
  ];
  for (const name of ffiAdapters) {
    writeFixtureFile(
      root,
      `apps/mobile/android/core/ffi/src/main/kotlin/social/flora/ffi/${name}`,
      `${filler}\n`,
    );
  }
  for (const group of HOST_GLUE_GROUPS) {
    if (group.files === undefined) continue;
    for (const relative of group.files) {
      if (relative === skipFile) continue;
      writeFixtureFile(root, relative, `${filler}\n`);
    }
  }
}

function writeFixtureException(root, baseline) {
  writeFixtureFile(
    root,
    EXCEPTION_PATH,
    `${JSON.stringify(
      {
        version: 1,
        scope: "test fixture D2 host glue exception",
        reason: "test fixture over budget",
        owner: "test",
        date: "2026-12-24",
        budget: {
          non_empty_lines: HOST_GLUE_BUDGET.maxNonEmptyLines,
          bytes: HOST_GLUE_BUDGET.maxBytes,
        },
        baseline,
      },
      null,
      2,
    )}\n`,
  );
}

export function runSelfTest() {
  let passed = 0;
  const makeRoot = () => mkdtempSync(path.join(tmpdir(), "flora-host-glue-"));
  const withRoot = (build, run) => {
    const root = makeRoot();
    try {
      build(root);
      return run(root);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  };

  withRoot(
    (root) => buildHostGlueFixture(root, { fillerLines: 2 }),
    (root) => {
      const report = computeHostGlueReport({ root });
      assert.equal(report.status, "ok");
      assert.equal(report.findings.length, 0);
      assert.equal(report.totals.files, 13);
      passed += 1;
    },
  );

  withRoot(
    (root) => buildHostGlueFixture(root, { fillerLines: 60 }),
    (root) => {
      const report = computeHostGlueReport({ root });
      assert.equal(report.status, "over_budget");
      assert.ok(
        report.findings.some((finding) => /ADR exception/.test(finding.reason)),
      );
      passed += 1;
    },
  );

  withRoot(
    (root) => {
      buildHostGlueFixture(root, { fillerLines: 60 });
      const before = computeHostGlueReport({ root });
      writeFixtureException(root, {
        files: before.totals.files,
        total_lines: before.totals.totalLines,
        non_empty_lines: before.totals.nonEmptyLines,
        bytes: before.totals.bytes,
      });
    },
    (root) => {
      const accepted = computeHostGlueReport({ root });
      assert.equal(accepted.status, "accepted");
      assert.equal(accepted.findings.length, 0);
      passed += 1;

      const platformFile =
        "apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/FloraDpop.kt";
      const absolute = path.join(root, platformFile);
      writeFileSync(absolute, `${readFileSync(absolute, "utf8")}extra line\n`);
      const grown = computeHostGlueReport({ root });
      assert.equal(grown.status, "exception_exceeded");
      assert.ok(grown.findings.length > 0);
      assert.ok(
        grown.findings.some((finding) =>
          /non_empty_lines grew/.test(finding.reason),
        ),
      );
      passed += 1;
    },
  );

  withRoot(
    (root) =>
      buildHostGlueFixture(root, {
        fillerLines: 1,
        skipFile:
          "apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/AndroidTokenStore.kt",
      }),
    (root) => {
      const report = computeHostGlueReport({ root });
      assert.ok(
        report.findings.some((finding) => /is missing/.test(finding.reason)),
      );
      passed += 1;
    },
  );

  return { passed };
}

// ---------------------------------------------------------------------------
// CLI
// ---------------------------------------------------------------------------

const USAGE = [
  "usage: node tools/android_host_glue_report.mjs [--root <repo>] [--report-only]",
  "       node tools/android_host_glue_report.mjs --self-test",
].join("\n");

function parseCli(argv) {
  const knownFlags = new Set(["--root", "--report-only", "--self-test"]);
  const unknown = [];
  let root = process.cwd();
  let reportOnly = false;
  let selfTest = false;
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === "--report-only") {
      reportOnly = true;
    } else if (arg === "--self-test") {
      selfTest = true;
    } else if (arg === "--root") {
      const value = argv[index + 1];
      if (value === undefined || value.startsWith("-")) {
        throw new Error("--root needs a value");
      }
      root = path.resolve(value);
      index += 1;
    } else if (arg.startsWith("-")) {
      unknown.push(arg);
    } else {
      throw new Error(`unexpected argument: ${arg}`);
    }
  }
  if (unknown.length > 0)
    throw new Error(`unknown argument(s): ${unknown.join(", ")}`);
  return { root, reportOnly, selfTest };
}

function runCli(argv) {
  let options;
  try {
    options = parseCli(argv);
  } catch (error) {
    console.error(
      `android-host-glue: ${error instanceof Error ? error.message : String(error)}`,
    );
    console.error(USAGE);
    return 2;
  }

  try {
    if (options.selfTest) {
      const { passed } = runSelfTest();
      console.log(`android-host-glue self-test: ${passed} case(s) passed`);
      return 0;
    }
    const report = computeHostGlueReport({ root: options.root });
    console.log(formatHostGlueReport(report));
    if (options.reportOnly) return 0;
    return report.findings.length === 0 ? 0 : 1;
  } catch (error) {
    console.error(
      `android-host-glue: ${error instanceof Error ? error.message : String(error)}`,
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
