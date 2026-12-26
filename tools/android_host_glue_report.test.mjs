/**
 * Tests for tools/android_host_glue_report.mjs (node:test, builtins only).
 */
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { describe, test } from "node:test";
import { fileURLToPath } from "node:url";
import {
  EXCEPTION_PATH,
  HOST_GLUE_BUDGET,
  HOST_GLUE_GROUPS,
  collectHostGlueFiles,
  computeHostGlueReport,
  countTextMetrics,
  formatHostGlueReport,
  runSelfTest,
  validateException,
} from "./android_host_glue_report.mjs";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const scriptPath = path.join(scriptDir, "android_host_glue_report.mjs");

const FFI_ADAPTERS = [
  "FfiAbi.kt",
  "FfiClient.kt",
  "FfiFrames.kt",
  "FfiHostServices.kt",
  "FfiPoller.kt",
  "FfiTransport.kt",
  "FloraClientFfiNative.kt",
];

const PLATFORM_FILES = [
  "apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/AndroidHostServices.kt",
  "apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/AndroidStateStore.kt",
  "apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/AndroidTokenStore.kt",
  "apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/DpopProof.kt",
  "apps/mobile/android/core/platform/src/main/kotlin/social/flora/platform/FloraDpop.kt",
];

function withTemporaryTree(build, run) {
  const root = mkdtempSync(path.join(tmpdir(), "flora-host-glue-test-"));
  try {
    build(root);
    return run(root);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

function write(root, relative, content) {
  const absolute = path.join(root, relative);
  mkdirSync(path.dirname(absolute), { recursive: true });
  writeFileSync(absolute, content);
}

function buildTree(root, { lines = "int x;\n", skip = null } = {}) {
  const files = [
    "apps/mobile/android/core/ffi/src/main/cpp/flora_client_ffi_jni.c",
    ...FFI_ADAPTERS.map(
      (name) =>
        `apps/mobile/android/core/ffi/src/main/kotlin/social/flora/ffi/${name}`,
    ),
    ...PLATFORM_FILES,
  ];
  for (const file of files) {
    if (file === skip) continue;
    write(root, file, lines);
  }
}

function writeException(root, baseline, overrides = {}) {
  write(
    root,
    EXCEPTION_PATH,
    JSON.stringify({
      version: 1,
      scope: "test D2 host glue exception",
      reason: "test fixture over budget",
      owner: "test",
      date: "2026-12-24",
      budget: {
        non_empty_lines: HOST_GLUE_BUDGET.maxNonEmptyLines,
        bytes: HOST_GLUE_BUDGET.maxBytes,
      },
      baseline,
      ...overrides,
    }),
  );
}

describe("D2 configuration", () => {
  test("names the three D2 groups and excludes generated/tests/UI", () => {
    assert.deepEqual(
      HOST_GLUE_GROUPS.map((group) => group.id),
      ["jni-shim", "ffi-adapters", "platform-providers"],
    );
    const platform = HOST_GLUE_GROUPS.find(
      (group) => group.id === "platform-providers",
    );
    assert.deepEqual(platform.files, PLATFORM_FILES);
    assert.equal(HOST_GLUE_BUDGET.maxNonEmptyLines, 500);
    assert.equal(HOST_GLUE_BUDGET.maxBytes, 30720);
    for (const group of HOST_GLUE_GROUPS) {
      const paths = group.files ?? [
        group.directory,
        ...(group.extensions ?? []),
      ];
      for (const value of paths) {
        assert.ok(!value.includes("src/generated"), value);
        assert.ok(!value.includes("src/test"), value);
        assert.ok(!value.includes("core/design"), value);
        assert.ok(!value.includes("core/ui"), value);
        assert.ok(!value.includes("/test/"), value);
      }
    }
  });
});

describe("countTextMetrics", () => {
  test("counts total and non-empty lines without a trailing-newline ghost", () => {
    assert.deepEqual(countTextMetrics(""), { totalLines: 0, nonEmptyLines: 0 });
    assert.deepEqual(countTextMetrics("\n\n"), {
      totalLines: 2,
      nonEmptyLines: 0,
    });
    assert.deepEqual(countTextMetrics("a\n\nb\n"), {
      totalLines: 3,
      nonEmptyLines: 2,
    });
    assert.deepEqual(countTextMetrics("a\r\nb\r\n"), {
      totalLines: 2,
      nonEmptyLines: 2,
    });
  });
});

describe("collectHostGlueFiles", () => {
  test("collects the 13 configured files in the fixture tree", () => {
    withTemporaryTree(
      (root) => buildTree(root),
      (root) => {
        const { files, problems } = collectHostGlueFiles(root);
        assert.deepEqual(problems, []);
        assert.equal(files.length, 13);
        assert.equal(
          files.filter((file) => file.group === "jni-shim").length,
          1,
        );
        assert.equal(
          files.filter((file) => file.group === "ffi-adapters").length,
          7,
        );
        assert.equal(
          files.filter((file) => file.group === "platform-providers").length,
          5,
        );
      },
    );
  });

  test("reports a missing configured platform provider", () => {
    withTemporaryTree(
      (root) => buildTree(root, { skip: PLATFORM_FILES[2] }),
      (root) => {
        const { problems } = collectHostGlueFiles(root);
        assert.equal(problems.length, 1);
        assert.equal(problems[0].path, PLATFORM_FILES[2]);
        assert.match(problems[0].reason, /is missing/);
      },
    );
  });
});

describe("validateException", () => {
  test("accepts the documented exception shape and rejects bad fields", () => {
    const valid = {
      version: 1,
      scope: "s",
      reason: "r",
      owner: "o",
      date: "2026-12-24",
      budget: { non_empty_lines: 500, bytes: 30720 },
      baseline: { files: 1, total_lines: 1, non_empty_lines: 1, bytes: 1 },
    };
    assert.deepEqual(validateException(valid), []);
    const problems = validateException({
      version: 2,
      scope: "",
      reason: "",
      owner: "",
      date: "24.12.2026",
      budget: { non_empty_lines: 10, bytes: 20 },
      baseline: { files: -1 },
    });
    assert.ok(problems.some((problem) => /version/.test(problem)));
    assert.ok(problems.some((problem) => /scope/.test(problem)));
    assert.ok(problems.some((problem) => /date/.test(problem)));
    assert.ok(
      problems.some((problem) => /budget\.non_empty_lines/.test(problem)),
    );
    assert.ok(problems.some((problem) => /baseline\.files/.test(problem)));
  });
});

describe("computeHostGlueReport", () => {
  test("passes within budget without an exception", () => {
    withTemporaryTree(
      (root) => buildTree(root, { lines: "int x = 1;\n" }),
      (root) => {
        const report = computeHostGlueReport({ root });
        assert.equal(report.status, "ok");
        assert.equal(report.overBudget, false);
        assert.deepEqual(report.findings, []);
        assert.equal(report.totals.files, 13);
      },
    );
  });

  test("fails over budget without an exception and instructs an ADR", () => {
    withTemporaryTree(
      (root) => {
        const filler = Array.from({ length: 60 }, () => "line").join("\n");
        buildTree(root, { lines: `${filler}\n` });
      },
      (root) => {
        const report = computeHostGlueReport({ root });
        assert.equal(report.status, "over_budget");
        assert.equal(report.overBudget, true);
        assert.equal(report.findings.length, 1);
        assert.match(report.findings[0].reason, /ADR exception/);
      },
    );
  });

  test("accepts a valid exception at the recorded baseline and fails on growth", () => {
    withTemporaryTree(
      (root) => {
        const filler = Array.from({ length: 60 }, () => "line").join("\n");
        buildTree(root, { lines: `${filler}\n` });
      },
      (root) => {
        const before = computeHostGlueReport({ root });
        writeException(root, {
          files: before.totals.files,
          total_lines: before.totals.totalLines,
          non_empty_lines: before.totals.nonEmptyLines,
          bytes: before.totals.bytes,
        });
        const accepted = computeHostGlueReport({ root });
        assert.equal(accepted.status, "accepted");
        assert.deepEqual(accepted.findings, []);

        const target = path.join(root, PLATFORM_FILES[0]);
        writeFileSync(
          target,
          `${Array.from({ length: 61 }, () => "line").join("\n")}\n`,
        );
        const grown = computeHostGlueReport({ root });
        assert.equal(grown.status, "exception_exceeded");
        assert.ok(
          grown.findings.some((finding) =>
            /non_empty_lines grew/.test(finding.reason),
          ),
        );
      },
    );
  });

  test("renders the file table, budget, exception and status", () => {
    withTemporaryTree(
      (root) => {
        const filler = Array.from({ length: 60 }, () => "line").join("\n");
        buildTree(root, { lines: `${filler}\n` });
      },
      (root) => {
        const before = computeHostGlueReport({ root });
        writeException(root, {
          files: before.totals.files,
          total_lines: before.totals.totalLines,
          non_empty_lines: before.totals.nonEmptyLines,
          bytes: before.totals.bytes,
        });
        const text = formatHostGlueReport(computeHostGlueReport({ root }));
        assert.match(
          text,
          /group \| file \| total lines \| non-empty lines \| bytes/,
        );
        assert.match(text, /TOTAL \| 13 file\(s\)/);
        assert.match(
          text,
          /budget \(D2\): <= 500 non-empty lines \/ <= 30720 bytes/,
        );
        assert.match(text, /status: EXCEEDED budget — accepted exception/);
        assert.match(text, /flora_client_ffi_jni\.c/);
      },
    );
  });

  test("CLI --report-only exits 0 while the default gate exits 1", () => {
    withTemporaryTree(
      (root) => {
        const filler = Array.from({ length: 60 }, () => "line").join("\n");
        buildTree(root, { lines: `${filler}\n` });
      },
      (root) => {
        const reportOnly = spawnSync(
          process.execPath,
          [scriptPath, "--root", root, "--report-only"],
          { encoding: "utf8" },
        );
        assert.equal(reportOnly.status, 0);
        assert.match(reportOnly.stdout, /status: FAIL — budget exceeded/);
        const gate = spawnSync(process.execPath, [scriptPath, "--root", root], {
          encoding: "utf8",
        });
        assert.equal(gate.status, 1);
      },
    );
  });
});

describe("runSelfTest", () => {
  test("fixture self-test passes", () => {
    assert.deepEqual(runSelfTest(), { passed: 5 });
  });
});
