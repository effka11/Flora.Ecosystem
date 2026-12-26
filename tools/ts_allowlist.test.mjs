/**
 * Tests for tools/ts-allowlist.mjs (node:test, no dependencies).
 *
 * Pure checks are fed explicit file lists and an injected `readText`; the fixture trees under
 * `tools/ts-allowlist-fixtures` cover the filesystem path, and `--self-test` parity is asserted
 * here too. `updateBaselines` runs against a temporary copy so the real baselines are never
 * rewritten by the test run.
 */

import assert from "node:assert/strict";
import {
  cpSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { after, describe, test } from "node:test";
import { fileURLToPath } from "node:url";

import {
  APP_ROOTS,
  BASELINE_PATHS,
  GENERATED_APP_FILES,
  JOB_NAMES,
  NATIVE_EXTENSIONS,
  NATIVE_ROOTS,
  RED_FIXTURE_EXPECTATIONS,
  VENDOR_PATTERN,
  checkImportBoundary,
  checkJsAllowlist,
  checkLocRatchet,
  checkNativeBridgeAllowlist,
  checkTsAllowlist,
  classifyForbiddenSpecifier,
  collectFiles,
  countLoc,
  discoverAppJsFiles,
  discoverAppTsFiles,
  discoverNativeBridgeFiles,
  extractModuleSpecifiers,
  forbiddenImports,
  isGeneratedAppFile,
  isNativeBridgePath,
  isVendorAsset,
  runCheck,
  runSelfTest,
  serializeBaseline,
  stripComments,
  updateBaselines,
} from "./ts_allowlist.mjs";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const testRepoRoot = path.resolve(scriptDir, "..");
const fixtures = path.join(scriptDir, "ts_allowlist_fixtures");
const greenRoot = path.join(fixtures, "green");
const redRoot = path.join(fixtures, "red");

function readBaselineFile(root, key) {
  return JSON.parse(readFileSync(path.join(root, BASELINE_PATHS[key]), "utf8"));
}

function findingsPaths(result) {
  return result.findings.map((finding) => finding.path).sort();
}

function sourcesReader(root, sources) {
  return (absolute) =>
    sources[path.relative(root, absolute).split(path.sep).join("/")] ?? "";
}

const emptyTsBaseline = {
  version: 1,
  note: "test",
  roots: [...APP_ROOTS],
  generated: Object.keys(GENERATED_APP_FILES).sort(),
  files: [],
  importBoundaryAccepted: {},
};

const emptyLocBaseline = { version: 1, note: "test", loc: {} };

// ---------------------------------------------------------------------------
// File selection
// ---------------------------------------------------------------------------

describe("collectFiles", () => {
  test("selects the requested extensions as sorted POSIX paths", () => {
    const files = collectFiles(greenRoot, {
      roots: APP_ROOTS,
      extensions: [".ts", ".tsx"],
    });
    assert.deepEqual(files, [
      "apps/gov/app/page.tsx",
      "apps/gov/next-env.d.ts",
      "apps/web/app/page.tsx",
      "apps/web/lib/deep/module.test.ts",
      "apps/web/lib/util.ts",
      "apps/web/next-env.d.ts",
    ]);
    assert.ok(
      files.every((file) => !file.includes("\\")),
      "paths must be POSIX",
    );
  });

  test("skips generated directories and prebuild stages", () => {
    const js = collectFiles(greenRoot, {
      roots: APP_ROOTS,
      extensions: [".js", ".jsx"],
    });
    assert.deepEqual(js, ["apps/web/public/ffmpeg/core.js"]);
    const native = collectFiles(greenRoot, {
      roots: NATIVE_ROOTS,
      extensions: [".ts", ".tsx", ".js", ".jsx", ".kt", ".swift", ".c"],
    });
    assert.ok(
      !native.some((file) => file.includes("node_modules")),
      "node_modules is skipped",
    );
    assert.ok(
      !native.some((file) => file.startsWith("apps/mobile/.prebuild-")),
      ".prebuild-* is skipped",
    );
  });

  test("skips CMake .cxx build artifacts when scanning C host glue", () => {
    const root = mkdtempSync(path.join(tmpdir(), "flora-ts-allowlist-cxx-"));
    try {
      mkdirSync(
        path.join(root, "apps/mobile/android/core/ffi/.cxx/Debug/CMakeFiles"),
        { recursive: true },
      );
      writeFileSync(
        path.join(
          root,
          "apps/mobile/android/core/ffi/.cxx/Debug/CompilerIdC.c",
        ),
        "int main(void) { return 0; }\n",
      );
      mkdirSync(path.join(root, "apps/mobile/android/core/ffi/src/main/cpp"), {
        recursive: true,
      });
      writeFileSync(
        path.join(
          root,
          "apps/mobile/android/core/ffi/src/main/cpp/flora_client_ffi_jni.c",
        ),
        "int x;\n",
      );
      assert.deepEqual(
        collectFiles(root, {
          roots: ["apps/mobile"],
          extensions: [".c"],
        }),
        ["apps/mobile/android/core/ffi/src/main/cpp/flora_client_ffi_jni.c"],
      );
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  test("ignores a missing root", () => {
    assert.deepEqual(
      collectFiles(greenRoot, { roots: ["apps/Missing"], extensions: [".ts"] }),
      [],
    );
  });

  test("discovers app and native candidates through the public helpers", () => {
    assert.equal(discoverAppTsFiles(greenRoot).length, 6);
    assert.equal(discoverAppJsFiles(greenRoot).length, 1);
    assert.deepEqual(discoverNativeBridgeFiles(greenRoot), [
      "apps/mobile/components/chrome/tabIndicatorBridge.tsx",
    ]);
  });
});

describe("path classification", () => {
  test("recognises bridge/FFI host glue by directory, token and CamelCase", () => {
    assert.ok(NATIVE_EXTENSIONS.includes(".c"), ".c host glue is scanned");
    for (const file of [
      "apps/mobile/lib/bridge/dto.ts",
      "apps/mobile/lib/ffi/index.ts",
      "apps/mobile/lib/dto.ts",
      "apps/mobile/lib/nativeBridgeDto.ts",
      "apps/mobile/lib/hostGlueFfi.ts",
      "apps/mobile/lib/secureFFI.ts",
      "apps/mobile/android/app/src/main/java/BridgeDto.kt",
      "apps/mobile/android/core/ffi/src/main/cpp/flora_client_ffi_jni.c",
    ]) {
      assert.equal(isNativeBridgePath(file), true, file);
    }
  });

  test("does not read a lowercase substring as a bridge token", () => {
    for (const file of [
      "apps/mobile/lib/apkUpdate/channelOfficiality.ts",
      "apps/mobile/lib/apkUpdate/channelOfficiality.test.ts",
      "apps/mobile/components/chrome/indicator.tsx",
      "apps/mobile/lib/bridgeable.ts",
    ]) {
      assert.equal(isNativeBridgePath(file), false, file);
    }
  });

  test("classifies generated app files and vendor assets", () => {
    assert.equal(isGeneratedAppFile("apps/web/next-env.d.ts"), true);
    assert.equal(isGeneratedAppFile("apps/web/app/page.tsx"), false);
    assert.match("apps/web/public/ffmpeg/worker.js", VENDOR_PATTERN);
    assert.doesNotMatch("apps/web/lib/worker.js", VENDOR_PATTERN);
    assert.equal(isVendorAsset("apps/web/public/ffmpeg/worker.js"), true);
    assert.equal(isVendorAsset("apps/gov/app/page.tsx"), false);
  });
});

// ---------------------------------------------------------------------------
// ts-allowlist
// ---------------------------------------------------------------------------

describe("checkTsAllowlist", () => {
  const baseline = readBaselineFile(greenRoot, "ts");
  const presentFiles = discoverAppTsFiles(greenRoot);

  test("accepts the green fixture inventory", () => {
    const result = checkTsAllowlist({
      presentFiles,
      baseline,
      baselinePath: BASELINE_PATHS.ts,
    });
    assert.deepEqual(result.findings, []);
  });

  test("rejects a new hand-written file", () => {
    const result = checkTsAllowlist({
      presentFiles: [...presentFiles, "apps/web/app/new.tsx"],
      baseline,
      baselinePath: BASELINE_PATHS.ts,
    });
    assert.deepEqual(findingsPaths(result), ["apps/web/app/new.tsx"]);
    assert.match(result.findings[0].reason, /outside the allowlist/);
  });

  test("rejects a baseline entry missing from the tree", () => {
    const result = checkTsAllowlist({
      presentFiles: presentFiles.filter(
        (file) => file !== "apps/web/lib/util.ts",
      ),
      baseline,
      baselinePath: BASELINE_PATHS.ts,
    });
    assert.deepEqual(findingsPaths(result), ["apps/web/lib/util.ts"]);
    assert.match(result.findings[0].reason, /missing from the tree/);
  });

  test("does not require generated files to be hand-written", () => {
    const result = checkTsAllowlist({
      presentFiles: ["apps/web/next-env.d.ts"],
      baseline,
      baselinePath: BASELINE_PATHS.ts,
    });
    // The other baseline files are absent, so only the missing-entry findings remain.
    assert.ok(
      !result.findings.some(
        (finding) => finding.path === "apps/web/next-env.d.ts",
      ),
    );
  });

  test("rejects a generated registry that drifts from the script", () => {
    const result = checkTsAllowlist({
      presentFiles: [],
      baseline: { ...baseline, generated: ["apps/web/next-env.d.ts"] },
      baselinePath: BASELINE_PATHS.ts,
    });
    assert.ok(
      result.findings.some((finding) => /`generated` is/.test(finding.reason)),
    );
  });

  test("rejects a path listed as both hand-written and generated", () => {
    const result = checkTsAllowlist({
      presentFiles: [],
      baseline: {
        ...baseline,
        files: ["apps/web/next-env.d.ts"],
      },
      baselinePath: BASELINE_PATHS.ts,
    });
    assert.ok(
      result.findings.some((finding) =>
        /both hand-written and generated/.test(finding.reason),
      ),
    );
  });

  test("rejects roots drift", () => {
    const result = checkTsAllowlist({
      presentFiles: [],
      baseline: { ...baseline, roots: ["apps/web"] },
      baselinePath: BASELINE_PATHS.ts,
    });
    assert.ok(
      result.findings.some((finding) => /`roots` is/.test(finding.reason)),
    );
  });
});

// ---------------------------------------------------------------------------
// js-allowlist
// ---------------------------------------------------------------------------

describe("checkJsAllowlist", () => {
  const baseline = readBaselineFile(greenRoot, "js");

  test("accepts the declared vendor asset", () => {
    const result = checkJsAllowlist({
      presentFiles: discoverAppJsFiles(greenRoot),
      baseline,
      baselinePath: BASELINE_PATHS.js,
    });
    assert.deepEqual(result.findings, []);
  });

  test("rejects hand-written JS and an undeclared vendor asset", () => {
    const result = checkJsAllowlist({
      presentFiles: [
        "apps/web/lib/legacyGlue.js",
        "apps/web/public/ffmpeg/core.js",
        "apps/web/public/ffmpeg/extra.js",
      ],
      baseline,
      baselinePath: BASELINE_PATHS.js,
    });
    assert.deepEqual(findingsPaths(result), [
      "apps/web/lib/legacyGlue.js",
      "apps/web/public/ffmpeg/extra.js",
    ]);
    assert.match(result.findings[0].reason, /hand-written JavaScript/);
    assert.match(result.findings[1].reason, /new vendor asset/);
  });

  test("rejects a vendor entry outside public/ffmpeg and a missing one", () => {
    const result = checkJsAllowlist({
      presentFiles: [],
      baseline: {
        ...baseline,
        vendor: [
          { path: "apps/web/public/ffmpeg/core.js", reason: "vendor" },
          { path: "apps/web/lib/app.js", reason: "vendor" },
        ],
      },
      baselinePath: BASELINE_PATHS.js,
    });
    assert.ok(
      result.findings.some((finding) =>
        /not under apps\/web\/public\/ffmpeg/.test(finding.reason),
      ),
    );
    assert.ok(
      result.findings.some((finding) =>
        /vendor entry is missing from the tree/.test(finding.reason),
      ),
    );
  });
});

// ---------------------------------------------------------------------------
// native-bridge-allowlist
// ---------------------------------------------------------------------------

describe("checkNativeBridgeAllowlist", () => {
  const baseline = readBaselineFile(greenRoot, "nativeBridge");

  test("accepts an exempt UI bridge and ignores non-bridge files", () => {
    const result = checkNativeBridgeAllowlist({
      presentFiles: [
        "apps/mobile/components/chrome/tabIndicatorBridge.tsx",
        "apps/mobile/lib/apkUpdate/channelOfficiality.ts",
      ],
      baseline,
      baselinePath: BASELINE_PATHS.nativeBridge,
    });
    assert.deepEqual(result.findings, []);
  });

  test("rejects an unregistered bridge file and a missing baseline entry", () => {
    const result = checkNativeBridgeAllowlist({
      presentFiles: ["apps/mobile/lib/nativeBridgeDto.ts"],
      baseline: {
        ...baseline,
        files: ["apps/mobile/lib/hostGlueFfi.ts"],
        exempt: [],
      },
      baselinePath: BASELINE_PATHS.nativeBridge,
    });
    assert.deepEqual(findingsPaths(result), [
      "apps/mobile/lib/hostGlueFfi.ts",
      "apps/mobile/lib/nativeBridgeDto.ts",
    ]);
  });

  test("rejects an exempt entry that is gone", () => {
    const result = checkNativeBridgeAllowlist({
      presentFiles: [],
      baseline,
      baselinePath: BASELINE_PATHS.nativeBridge,
    });
    assert.deepEqual(findingsPaths(result), [
      "apps/mobile/components/chrome/tabIndicatorBridge.tsx",
    ]);
    assert.match(result.findings[0].reason, /exempt bridge file is missing/);
  });
});

// ---------------------------------------------------------------------------
// LOC counting and ratchet
// ---------------------------------------------------------------------------

describe("countLoc", () => {
  test("counts non-empty lines only", () => {
    assert.equal(countLoc(""), 0);
    assert.equal(countLoc("\n\n"), 0);
    assert.equal(countLoc("a\n\nb\n"), 2);
    assert.equal(countLoc("a\r\nb\r\n"), 2);
    assert.equal(countLoc("a\n   \n\t\nb"), 2);
  });

  test("does not add a line for a trailing newline", () => {
    assert.equal(countLoc("a\nb"), countLoc("a\nb\n"));
  });
});

describe("checkLocRatchet", () => {
  const root = "/repo";
  const tsBaseline = {
    ...emptyTsBaseline,
    files: ["apps/web/app/page.tsx", "apps/web/lib/util.ts"],
  };
  const locBaseline = {
    version: 1,
    note: "test",
    loc: { "apps/web/app/page.tsx": 3, "apps/web/lib/util.ts": 1 },
  };
  const presentFiles = [...tsBaseline.files];

  test("accepts equal and shrinking files", () => {
    const result = checkLocRatchet({
      root,
      presentFiles,
      tsBaseline,
      locBaseline,
      baselinePath: BASELINE_PATHS.loc,
      readText: sourcesReader(root, {
        "apps/web/app/page.tsx": "a\nb\nc\n",
        "apps/web/lib/util.ts": "only\n",
      }),
    });
    assert.deepEqual(result.findings, []);
  });

  test("rejects growth with both counts", () => {
    const result = checkLocRatchet({
      root,
      presentFiles,
      tsBaseline,
      locBaseline,
      baselinePath: BASELINE_PATHS.loc,
      readText: sourcesReader(root, {
        "apps/web/app/page.tsx": "a\nb\nc\nd\n",
        "apps/web/lib/util.ts": "x\n",
      }),
    });
    assert.deepEqual(findingsPaths(result), ["apps/web/app/page.tsx"]);
    assert.match(result.findings[0].reason, /LOC grew 3 -> 4/);
  });

  test("rejects a missing and a stale LOC entry", () => {
    const result = checkLocRatchet({
      root,
      presentFiles,
      tsBaseline,
      locBaseline: {
        version: 1,
        note: "test",
        loc: { "apps/web/app/page.tsx": 3, "apps/web/app/removed.tsx": 1 },
      },
      baselinePath: BASELINE_PATHS.loc,
      readText: sourcesReader(root, {
        "apps/web/app/page.tsx": "a\nb\nc\n",
        "apps/web/lib/util.ts": "x\n",
      }),
    });
    assert.deepEqual(findingsPaths(result), [
      "apps/web/app/removed.tsx",
      "apps/web/lib/util.ts",
    ]);
    assert.ok(
      result.findings.some((finding) =>
        /no ts-loc-baseline entry/.test(finding.reason),
      ),
    );
    assert.ok(
      result.findings.some((finding) =>
        /has no ts-allowlist file/.test(finding.reason),
      ),
    );
  });
});

// ---------------------------------------------------------------------------
// Import extraction
// ---------------------------------------------------------------------------

describe("stripComments", () => {
  test("removes comments but keeps strings and line structure", () => {
    const source = [
      '// import x from "@flora/fscp";',
      'const url = "https://example.com/x"; // trailing',
      "/* block",
      'import y from "@flora/fscp";',
      "*/",
      'import z from "react";',
    ].join("\n");
    const stripped = stripComments(source);
    assert.equal(stripped.split("\n").length, source.split("\n").length);
    assert.ok(!stripped.includes("import x from"));
    assert.ok(!stripped.includes("import y from"));
    assert.ok(stripped.includes("https://example.com/x"));
    assert.ok(stripped.includes('import z from "react"'));
  });
});

describe("extractModuleSpecifiers", () => {
  const source = [
    '"use client";',
    "",
    'import { a } from "react";',
    'import type { B } from "@flora/client-core/fscp";',
    "import {",
    "  c,",
    '} from "./local";',
    'export { d } from "../shared";',
    'import "./side-effect.css";',
    'const lazy = () => import("@flora/fscp");',
    'const legacy = require("legacy-pkg");',
    'const text = "from \\"not-an-import\\"";',
    '// import x from "commented-out";',
  ].join("\n");

  test("reads static, type-only, multi-line, side-effect, dynamic and require forms", () => {
    assert.deepEqual(extractModuleSpecifiers(source), [
      "../shared",
      "./local",
      "./side-effect.css",
      "@flora/client-core/fscp",
      "@flora/fscp",
      "legacy-pkg",
      "react",
    ]);
  });

  test("ignores comments and ordinary string literals", () => {
    assert.deepEqual(
      extractModuleSpecifiers(
        '// import x from "@flora/fscp";\nconst s = "@flora/fscp";',
      ),
      [],
    );
    const config = 'transpilePackages: ["@flora/client-core", "@flora/fscp"],';
    assert.deepEqual(extractModuleSpecifiers(config), []);
  });

  test("deduplicates a specifier imported twice", () => {
    assert.deepEqual(
      extractModuleSpecifiers('import a from "x";\nimport b from "x";'),
      ["x"],
    );
  });
});

describe("classifyForbiddenSpecifier", () => {
  test("rejects the gate-4 package specifiers", () => {
    assert.match(
      classifyForbiddenSpecifier(
        "@flora/client-core/fscp",
        "apps/web/app/page.tsx",
      ).rule,
      /client-core\/fscp/,
    );
    assert.match(
      classifyForbiddenSpecifier("@flora/fscp", "apps/web/app/page.tsx").rule,
      /@flora\/fscp/,
    );
    assert.match(
      classifyForbiddenSpecifier("@flora/fscp/ts", "apps/web/app/page.tsx")
        .rule,
      /@flora\/fscp/,
    );
  });

  test("resolves relative specifiers against the importing file", () => {
    assert.match(
      classifyForbiddenSpecifier(
        "../../../../products/fscp/ts/src/index",
        "apps/web/lib/fscp/clientCore.ts",
      ).rule,
      /products\/fscp\/ts/,
    );
    assert.match(
      classifyForbiddenSpecifier(
        "../../../products/flora_client/crates/x",
        "apps/web/lib/x.ts",
      ).rule,
      /products\/flora_client/,
    );
    assert.match(
      classifyForbiddenSpecifier(
        "../../../artifacts/contracts/shell",
        "apps/gov/lib/x.ts",
      ).rule,
      /artifacts\/contracts/,
    );
  });

  test("allows neighbouring specifiers that only share a prefix", () => {
    for (const specifier of [
      "@flora/client-core/display",
      "@flora/client-core",
      "@flora/fscp-ui",
      "@/lib/util",
      "react",
      "./local",
    ]) {
      assert.equal(
        classifyForbiddenSpecifier(specifier, "apps/web/app/page.tsx"),
        null,
        specifier,
      );
    }
  });

  test("forbiddenImports returns only the offending specifiers", () => {
    const text = [
      'import { a } from "react";',
      'import { b } from "@flora/client-core/fscp";',
      'import { c } from "../../../../products/fscp/ts/src/index";',
    ].join("\n");
    assert.deepEqual(forbiddenImports(text, "apps/web/lib/fscp/bootstrap.ts"), [
      "../../../../products/fscp/ts/src/index",
      "@flora/client-core/fscp",
    ]);
  });
});

describe("checkImportBoundary", () => {
  const root = "/repo";
  const baseline = {
    ...emptyTsBaseline,
    files: ["apps/web/lib/pinned.ts", "apps/web/lib/clean.ts"],
    importBoundaryAccepted: {
      "apps/web/lib/pinned.ts": ["@flora/client-core/fscp"],
    },
  };
  const presentFiles = [...baseline.files];

  test("accepts a pinned finding and reports it", () => {
    const result = checkImportBoundary({
      root,
      presentFiles,
      baseline,
      baselinePath: BASELINE_PATHS.ts,
      readText: sourcesReader(root, {
        "apps/web/lib/pinned.ts":
          'import { a } from "@flora/client-core/fscp";\n',
        "apps/web/lib/clean.ts": "export const clean = 1;\n",
      }),
    });
    assert.deepEqual(result.findings, []);
    assert.deepEqual(
      result.accepted.map((entry) => entry.path),
      ["apps/web/lib/pinned.ts"],
    );
  });

  test("rejects an unpinned forbidden import", () => {
    const result = checkImportBoundary({
      root,
      presentFiles,
      baseline,
      baselinePath: BASELINE_PATHS.ts,
      readText: sourcesReader(root, {
        "apps/web/lib/pinned.ts":
          'import { a } from "@flora/client-core/fscp";\n',
        "apps/web/lib/clean.ts": 'import { b } from "@flora/fscp";\n',
      }),
    });
    assert.deepEqual(findingsPaths(result), ["apps/web/lib/clean.ts"]);
    assert.match(result.findings[0].reason, /forbidden import "@flora\/fscp"/);
  });

  test("rejects a stale acceptance and a key outside the allowlist", () => {
    const result = checkImportBoundary({
      root,
      presentFiles,
      baseline: {
        ...baseline,
        importBoundaryAccepted: {
          "apps/web/lib/pinned.ts": ["@flora/fscp"],
          "apps/web/lib/other.ts": ["@flora/fscp"],
        },
      },
      baselinePath: BASELINE_PATHS.ts,
      readText: sourcesReader(root, {
        "apps/web/lib/pinned.ts": "export const pinned = 1;\n",
        "apps/web/lib/clean.ts": "export const clean = 1;\n",
      }),
    });
    assert.ok(result.findings.some((finding) => /stale/.test(finding.reason)));
    assert.ok(
      result.findings.some((finding) =>
        /not an allowlisted file/.test(finding.reason),
      ),
    );
  });
});

// ---------------------------------------------------------------------------
// Whole-tree runs and fixtures
// ---------------------------------------------------------------------------

describe("runCheck on fixtures", () => {
  test("green tree is clean for every job", () => {
    const results = runCheck({ root: greenRoot });
    assert.deepEqual(
      results.map((result) => result.job),
      [...JOB_NAMES],
    );
    for (const result of results) {
      assert.deepEqual(result.findings, [], `job ${result.job}`);
    }
  });

  test("red tree matches the per-job expectations", () => {
    const results = runCheck({ root: redRoot });
    for (const result of results) {
      assert.deepEqual(
        findingsPaths(result),
        [...RED_FIXTURE_EXPECTATIONS[result.job]].sort(),
        `job ${result.job}`,
      );
    }
    const boundary = results.find(
      (result) => result.job === "ts-import-boundary",
    );
    assert.ok(
      boundary.findings.some((finding) => /stale/.test(finding.reason)),
    );
    assert.ok(
      boundary.findings.some((finding) =>
        /forbidden import/.test(finding.reason),
      ),
    );
    const loc = results.find((result) => result.job === "loc-ratchet");
    assert.ok(loc.findings.some((finding) => /LOC grew/.test(finding.reason)));
  });

  test("runSelfTest proves green and red", () => {
    const { greenJobs, redFindings } = runSelfTest();
    assert.equal(greenJobs, 5);
    assert.equal(
      redFindings,
      Object.values(RED_FIXTURE_EXPECTATIONS).reduce(
        (sum, paths) => sum + paths.length,
        0,
      ),
    );
  });
});

describe("updateBaselines", () => {
  const tempRoots = [];

  after(() => {
    for (const root of tempRoots)
      rmSync(root, { recursive: true, force: true });
  });

  test("reproduces the committed green baselines byte for byte", () => {
    const temp = mkdtempSync(path.join(tmpdir(), "flora-ts-allowlist-"));
    tempRoots.push(temp);
    cpSync(greenRoot, temp, { recursive: true });

    const before = Object.fromEntries(
      Object.keys(BASELINE_PATHS).map((key) => [
        key,
        readFileSync(path.join(temp, BASELINE_PATHS[key]), "utf8"),
      ]),
    );

    const first = updateBaselines({ root: temp });
    assert.equal(
      first.changed,
      false,
      "canonical baselines must not be rewritten",
    );
    const second = updateBaselines({ root: temp });
    assert.equal(second.changed, false, "--update must be idempotent");

    for (const key of Object.keys(BASELINE_PATHS)) {
      assert.equal(
        readFileSync(path.join(temp, BASELINE_PATHS[key]), "utf8"),
        before[key],
        BASELINE_PATHS[key],
      );
    }
  });

  test("writes every baseline when they are absent", () => {
    const temp = mkdtempSync(path.join(tmpdir(), "flora-ts-allowlist-empty-"));
    tempRoots.push(temp);
    cpSync(path.join(greenRoot, "apps"), path.join(temp, "apps"), {
      recursive: true,
    });

    const { changed, writes } = updateBaselines({ root: temp });
    assert.equal(changed, true);
    assert.deepEqual(
      writes.map((write) => write.path),
      [
        BASELINE_PATHS.ts,
        BASELINE_PATHS.js,
        BASELINE_PATHS.nativeBridge,
        BASELINE_PATHS.loc,
      ],
    );
    assert.equal(updateBaselines({ root: temp }).changed, false);
    assert.deepEqual(
      runCheck({ root: temp }).flatMap((result) => result.findings),
      [],
    );
  });
});

describe("committed baselines", () => {
  const ts = readBaselineFile(testRepoRoot, "ts");
  const js = readBaselineFile(testRepoRoot, "js");
  const nativeBridge = readBaselineFile(testRepoRoot, "nativeBridge");
  const loc = readBaselineFile(testRepoRoot, "loc");

  test("are sorted, unique and rooted on the app shells", () => {
    assert.deepEqual(ts.roots, [...APP_ROOTS]);
    assert.deepEqual(nativeBridge.roots, [...NATIVE_ROOTS]);
    for (const list of [ts.files, ts.generated, js.files]) {
      assert.deepEqual(list, [...list].sort());
      assert.equal(new Set(list).size, list.length);
    }
  });

  test("register the generated Next env files", () => {
    assert.deepEqual(ts.generated, Object.keys(GENERATED_APP_FILES).sort());
  });

  test("keep every accepted import on an allowlisted file", () => {
    const allowlisted = new Set(ts.files);
    for (const [file, specifiers] of Object.entries(
      ts.importBoundaryAccepted,
    )) {
      assert.ok(allowlisted.has(file), file);
      assert.ok(specifiers.length > 0, file);
      assert.deepEqual(specifiers, [...specifiers].sort());
    }
  });

  test("baseline exactly the allowlisted TS files in the LOC map", () => {
    assert.deepEqual(Object.keys(loc.loc).sort(), [...ts.files].sort());
    for (const value of Object.values(loc.loc)) {
      assert.ok(Number.isInteger(value) && value > 0);
    }
  });

  test("declare only real vendor assets", () => {
    for (const entry of js.vendor) {
      assert.match(entry.path, VENDOR_PATTERN);
      assert.ok(entry.reason.length > 0);
    }
  });

  test("green --check on the real tree", () => {
    const results = runCheck({ root: testRepoRoot });
    assert.deepEqual(
      results.flatMap((result) => result.findings),
      [],
    );
  });
});

describe("serializeBaseline", () => {
  test("is stable, indented and newline-terminated", () => {
    const data = { version: 1, note: "x", files: ["b", "a"] };
    const text = serializeBaseline(data);
    assert.equal(text, `${JSON.stringify(data, null, 2)}\n`);
    assert.equal(serializeBaseline(JSON.parse(text)), text);
    assert.ok(text.endsWith("\n"));
    assert.ok(!text.includes("\r"));
  });
});
