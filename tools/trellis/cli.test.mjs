import assert from "node:assert/strict";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import {
  FROZEN_COUNTS,
  NA_KINDS,
  checkCoverage,
  checkInventory,
  checkSurfaces,
  coverageExitCode,
  evaluateCoverage,
  parseArguments,
  parseCommittedRoutes,
} from "./cli.mjs";

const REPO_ROOT = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
);

const MINI_COUNTS = Object.freeze({
  tier1: 2,
  tier2: 1,
  web: 3,
  gov: 1,
  mobile: 2,
});

const MINI_MARKDOWN = [
  "## Tier 1 — Stage 2B pilot (Web)",
  "",
  "| Route | Тип |",
  "| --- | --- |",
  "| `/` | redirect/entry |",
  "| `/feed` | список |",
  "",
  "## Tier 2 — committed 2026-12-12 (Web)",
  "",
  "| Route | Тип |",
  "| --- | --- |",
  "| `/music` | хаб |",
  "",
  "## Gov — отдельное committed-приложение (W8)",
  "",
  "| Route | Route group |",
  "| --- | --- |",
  "| `/overview` | `(civic)` |",
  "",
  "## Mobile — committed routes (W9a gate)",
  "",
  "### Инвентаризация — 47 файлов",
  "",
  "| Файл (`apps/mobile/app/…`) | Путь |",
  "| --- | --- |",
  "| `apps/mobile/app/index.tsx` | `/` |",
  "| `apps/mobile/app/_layout.tsx` | — |",
  "",
  "### Сводка по группам",
  "",
  "| Группа W9a | Файлов |",
  "| --- | --- |",
  "| **Итого** | **2** |",
].join("\n");

function miniCommittedRoutes() {
  return {
    version: 1,
    entries: [
      { platform: "web", path: "apps/web/app/page.tsx", route: "/" },
      { platform: "web", path: "apps/web/app/feed/page.tsx", route: "/feed" },
      { platform: "web", path: "apps/web/app/music/page.tsx", route: "/music" },
      {
        platform: "gov",
        path: "apps/gov/app/(civic)/overview/page.tsx",
        route: "/overview",
      },
      { platform: "mobile", path: "apps/mobile/app/index.tsx", route: "/" },
      { platform: "mobile", path: "apps/mobile/app/_layout.tsx" },
    ],
  };
}

function miniSurfacesDoc() {
  return {
    version: 1,
    surfaces: [
      {
        platform: "web",
        surface: "feed",
        layout: "design/layout/web/feed.json",
      },
      {
        platform: "web",
        surface: "music",
        layout: "design/layout/web/music.json",
      },
      {
        platform: "gov",
        surface: "overview",
        layout: "design/layout/gov/overview.json",
      },
      {
        platform: "mobile",
        surface: "home",
        layout: "design/layout/mobile/home.json",
      },
    ],
    mapping: [
      {
        platform: "web",
        path: "apps/web/app/page.tsx",
        na: "entry",
        reason: "Root entry redirect.",
      },
      { platform: "web", path: "apps/web/app/feed/page.tsx", surface: "feed" },
      {
        platform: "web",
        path: "apps/web/app/music/page.tsx",
        surface: "music",
      },
      {
        platform: "gov",
        path: "apps/gov/app/(civic)/overview/page.tsx",
        surface: "overview",
      },
      {
        platform: "mobile",
        path: "apps/mobile/app/index.tsx",
        surface: "home",
      },
      {
        platform: "mobile",
        path: "apps/mobile/app/_layout.tsx",
        na: "shell",
        reason: "Root stack shell.",
      },
    ],
  };
}

function codesOf(findings) {
  return findings.map((finding) => finding.code);
}

function readRealTree() {
  return {
    markdown: readFileSync(
      path.join(REPO_ROOT, "documents/plan/committed_routes.md"),
      "utf8",
    ),
    committedRoutes: JSON.parse(
      readFileSync(
        path.join(REPO_ROOT, "design/layout/committed_routes.json"),
        "utf8",
      ),
    ),
    surfacesDoc: JSON.parse(
      readFileSync(path.join(REPO_ROOT, "design/layout/surfaces.json"), "utf8"),
    ),
  };
}

function writeTree(root, files) {
  for (const [relative, contents] of Object.entries(files)) {
    const absolute = path.join(root, relative);
    mkdirSync(path.dirname(absolute), { recursive: true });
    writeFileSync(absolute, contents);
  }
}

function withTemporaryRoot(build, run) {
  const root = mkdtempSync(path.join(tmpdir(), "flora-trellis-test-"));
  try {
    build(root);
    return run(root);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

// ---------------------------------------------------------------------------
// parseCommittedRoutes
// ---------------------------------------------------------------------------

test("parseCommittedRoutes: sections, header/separator skipping, code stripping", () => {
  const parsed = parseCommittedRoutes(MINI_MARKDOWN);
  assert.deepEqual(parsed.tier1, ["/", "/feed"]);
  assert.deepEqual(parsed.tier2, ["/music"]);
  assert.deepEqual(parsed.gov, ["/overview"]);
  assert.deepEqual(parsed.mobile, [
    "apps/mobile/app/index.tsx",
    "apps/mobile/app/_layout.tsx",
  ]);
});

test("parseCommittedRoutes: a missing section parses as null", () => {
  const markdown = MINI_MARKDOWN.replace(
    "## Tier 2 — committed 2026-12-12 (Web)",
    "## Other",
  );
  assert.equal(parseCommittedRoutes(markdown).tier2, null);
});

test("parseCommittedRoutes: real committed_routes.md has the frozen section sizes", () => {
  const { markdown } = readRealTree();
  const parsed = parseCommittedRoutes(markdown);
  assert.equal(parsed.tier1.length, FROZEN_COUNTS.tier1);
  assert.equal(parsed.tier2.length, FROZEN_COUNTS.tier2);
  assert.equal(parsed.gov.length, FROZEN_COUNTS.gov);
  assert.equal(parsed.mobile.length, FROZEN_COUNTS.mobile);
  assert.ok(parsed.tier1.includes("/"));
  assert.ok(parsed.mobile.includes("apps/mobile/app/(auth)/_layout.tsx"));
});

// ---------------------------------------------------------------------------
// checkInventory
// ---------------------------------------------------------------------------

test("checkInventory: mini mirror passes the count test and multiset comparison", () => {
  const result = checkInventory({
    markdown: MINI_MARKDOWN,
    committedRoutes: miniCommittedRoutes(),
    expected: MINI_COUNTS,
  });
  assert.deepEqual(result.findings, []);
});

test("checkInventory: real mirror matches committed_routes.md (22/10/47)", () => {
  const { markdown, committedRoutes } = readRealTree();
  const result = checkInventory({ markdown, committedRoutes });
  assert.deepEqual(result.findings, []);
  assert.deepEqual(result.stats.json, {
    web: 22,
    gov: 10,
    mobile: 47,
    total: 79,
  });
});

test("checkInventory: missing and extra routes are reported per platform", () => {
  const committedRoutes = miniCommittedRoutes();
  committedRoutes.entries[2].route = "/music-hub";
  const result = checkInventory({
    markdown: MINI_MARKDOWN,
    committedRoutes,
    expected: MINI_COUNTS,
  });
  assert.ok(codesOf(result.findings).includes("inventory-route-missing"));
  assert.ok(codesOf(result.findings).includes("inventory-route-extra"));
  const details = result.findings.map((finding) => finding.detail).join("\n");
  assert.match(
    details,
    /web route \/music: present in documents\/plan\/committed_routes\.md/,
  );
  assert.match(
    details,
    /web route \/music-hub: present in design\/layout\/committed_routes\.json/,
  );
});

test("checkInventory: duplicated md row without a JSON twin is a multiset mismatch", () => {
  const markdown = MINI_MARKDOWN.replace(
    "| `/music` | хаб |",
    "| `/music` | хаб |\n| `/music` | хаб |",
  );
  const result = checkInventory({
    markdown,
    committedRoutes: miniCommittedRoutes(),
    expected: { ...MINI_COUNTS, tier2: 2, web: 4 },
  });
  // The duplicated markdown row also makes web counts drift (md 4 vs JSON 3).
  assert.deepEqual(codesOf(result.findings), [
    "inventory-count",
    "inventory-route-missing",
  ]);
});

test("checkInventory: duplicate platform+path key is an error", () => {
  const committedRoutes = miniCommittedRoutes();
  committedRoutes.entries.push({ ...committedRoutes.entries[1] });
  const result = checkInventory({
    markdown: MINI_MARKDOWN,
    committedRoutes,
    expected: MINI_COUNTS,
  });
  assert.ok(codesOf(result.findings).includes("inventory-duplicate-key"));
});

test("checkInventory: count drift in markdown and JSON is an error", () => {
  const result = checkInventory({
    markdown: MINI_MARKDOWN,
    committedRoutes: miniCommittedRoutes(),
    expected: { ...MINI_COUNTS, mobile: 3 },
  });
  const countFindings = result.findings.filter(
    (finding) => finding.code === "inventory-count",
  );
  assert.equal(countFindings.length, 2);
});

test("checkInventory: a missing section and a missing entries array are reported", () => {
  const result = checkInventory({
    markdown: "# empty",
    committedRoutes: {},
    expected: MINI_COUNTS,
  });
  const codes = codesOf(result.findings);
  assert.equal(codes.filter((code) => code === "inventory-section").length, 4);
  assert.ok(codes.includes("inventory-doc"));
});

// ---------------------------------------------------------------------------
// checkSurfaces
// ---------------------------------------------------------------------------

test("checkSurfaces: valid mini inventory and full real inventory are clean", () => {
  const mini = checkSurfaces({
    surfacesDoc: miniSurfacesDoc(),
    committedRoutes: miniCommittedRoutes(),
  });
  assert.deepEqual(mini.findings, []);
  assert.deepEqual(mini.stats, {
    surfaces: { web: 2, gov: 1, mobile: 1, total: 4 },
    mapping: 6,
    na: 2,
  });

  const real = readRealTree();
  const realResult = checkSurfaces({
    surfacesDoc: real.surfacesDoc,
    committedRoutes: real.committedRoutes,
  });
  assert.deepEqual(realResult.findings, []);
  assert.deepEqual(realResult.stats.surfaces, {
    web: 21,
    gov: 9,
    mobile: 23,
    total: 53,
  });
  assert.equal(realResult.stats.mapping, 79);
  assert.equal(realResult.stats.na, 13);
});

test("checkSurfaces: mapping without a committed twin is missing; mapping outside inventory is extra", () => {
  const surfacesDoc = miniSurfacesDoc();
  surfacesDoc.mapping = surfacesDoc.mapping.filter(
    (entry) => entry.path !== "apps/web/app/music/page.tsx",
  );
  surfacesDoc.mapping.push({
    platform: "web",
    path: "apps/web/app/ghost/page.tsx",
    surface: "feed",
  });
  const result = checkSurfaces({
    surfacesDoc,
    committedRoutes: miniCommittedRoutes(),
  });
  const codes = codesOf(result.findings);
  assert.ok(codes.includes("mapping-missing"));
  assert.ok(codes.includes("mapping-extra"));
  assert.ok(codes.includes("surface-unused"));
});

test("checkSurfaces: N/A rules — allowed kinds and non-empty reason", () => {
  for (const kind of NA_KINDS) {
    const surfacesDoc = miniSurfacesDoc();
    surfacesDoc.mapping[0].na = kind;
    assert.deepEqual(
      checkSurfaces({ surfacesDoc, committedRoutes: miniCommittedRoutes() })
        .findings,
      [],
      kind,
    );
  }

  const unknownKind = miniSurfacesDoc();
  unknownKind.mapping[0].na = "placeholder";
  assert.ok(
    codesOf(
      checkSurfaces({
        surfacesDoc: unknownKind,
        committedRoutes: miniCommittedRoutes(),
      }).findings,
    ).includes("na-kind"),
  );

  const emptyReason = miniSurfacesDoc();
  emptyReason.mapping[0].reason = "   ";
  assert.ok(
    codesOf(
      checkSurfaces({
        surfacesDoc: emptyReason,
        committedRoutes: miniCommittedRoutes(),
      }).findings,
    ).includes("na-reason"),
  );
});

test("checkSurfaces: duplicate keys, unknown surface references and bad targets", () => {
  const duplicate = miniSurfacesDoc();
  duplicate.surfaces.push({ ...duplicate.surfaces[0] });
  assert.ok(
    codesOf(
      checkSurfaces({
        surfacesDoc: duplicate,
        committedRoutes: miniCommittedRoutes(),
      }).findings,
    ).includes("surface-duplicate"),
  );

  const duplicateMapping = miniSurfacesDoc();
  duplicateMapping.mapping.push({ ...duplicateMapping.mapping[1] });
  assert.ok(
    codesOf(
      checkSurfaces({
        surfacesDoc: duplicateMapping,
        committedRoutes: miniCommittedRoutes(),
      }).findings,
    ).includes("mapping-duplicate"),
  );

  const unknownSurface = miniSurfacesDoc();
  unknownSurface.mapping[1].surface = "ghost";
  assert.ok(
    codesOf(
      checkSurfaces({
        surfacesDoc: unknownSurface,
        committedRoutes: miniCommittedRoutes(),
      }).findings,
    ).includes("mapping-unknown-surface"),
  );

  const bothTargets = miniSurfacesDoc();
  bothTargets.mapping[1].na = "shell";
  bothTargets.mapping[1].reason = "double";
  assert.ok(
    codesOf(
      checkSurfaces({
        surfacesDoc: bothTargets,
        committedRoutes: miniCommittedRoutes(),
      }).findings,
    ).includes("mapping-target"),
  );
});

test("checkSurfaces: layout path must follow design/layout/<platform>/<surface>.json", () => {
  const surfacesDoc = miniSurfacesDoc();
  surfacesDoc.surfaces[0].layout = "design/layout/web/feed_v2.json";
  const result = checkSurfaces({
    surfacesDoc,
    committedRoutes: miniCommittedRoutes(),
  });
  const finding = result.findings.find(
    (candidate) => candidate.code === "surface-layout-path",
  );
  assert.ok(finding);
  assert.match(finding.detail, /design\/layout\/web\/feed\.json/);
});

// ---------------------------------------------------------------------------
// checkCoverage / coverageExitCode
// ---------------------------------------------------------------------------

test("checkCoverage: covered = layout file exists; others pending; orphans reported", () => {
  const covered = checkCoverage({
    surfacesDoc: miniSurfacesDoc(),
    layoutFiles: [
      "design/layout/web/feed.json",
      "design\\layout\\gov\\overview.json",
    ],
  });
  assert.equal(covered.covered.length, 2);
  assert.equal(covered.pending.length, 2);
  assert.deepEqual(covered.orphans, []);
  assert.deepEqual(covered.counts, {
    web: { declared: 2, covered: 1, pending: 1 },
    gov: { declared: 1, covered: 1, pending: 0 },
    mobile: { declared: 1, covered: 0, pending: 1 },
  });

  const withOrphan = checkCoverage({
    surfacesDoc: miniSurfacesDoc(),
    layoutFiles: ["design/layout/web/ghost.json"],
  });
  assert.deepEqual(withOrphan.orphans, ["design/layout/web/ghost.json"]);
  assert.equal(withOrphan.covered.length, 0);
  assert.equal(withOrphan.pending.length, 4);
});

test("coverageExitCode: findings always red; pending only under --strict", () => {
  const surfacesDoc = miniSurfacesDoc();
  const coverage = checkCoverage({ surfacesDoc, layoutFiles: [] });
  assert.equal(coverageExitCode({ findings: [], coverage, strict: false }), 0);
  assert.equal(coverageExitCode({ findings: [], coverage, strict: true }), 1);

  const complete = checkCoverage({
    surfacesDoc,
    layoutFiles: [
      "design/layout/web/feed.json",
      "design/layout/web/music.json",
      "design/layout/gov/overview.json",
      "design/layout/mobile/home.json",
    ],
  });
  assert.equal(complete.pending.length, 0);
  assert.equal(
    coverageExitCode({ findings: [], coverage: complete, strict: true }),
    0,
  );

  assert.equal(
    coverageExitCode({
      findings: [{ code: "mapping-missing", detail: "" }],
      coverage: complete,
      strict: false,
    }),
    1,
  );
});

// ---------------------------------------------------------------------------
// evaluateCoverage (filesystem path)
// ---------------------------------------------------------------------------

test("evaluateCoverage: reads a tree, reports pending and later covered surfaces", () => {
  const markdown = MINI_MARKDOWN;
  const committedRoutes = miniCommittedRoutes();
  const surfacesDoc = miniSurfacesDoc();
  withTemporaryRoot(
    (root) =>
      writeTree(root, {
        "documents/plan/committed_routes.md": markdown,
        "design/layout/committed_routes.json": `${JSON.stringify(committedRoutes, null, 2)}\n`,
        "design/layout/surfaces.json": `${JSON.stringify(surfacesDoc, null, 2)}\n`,
        "design/layout/web/feed.json": "{}\n",
      }),
    (root) => {
      const result = evaluateCoverage({ root, expected: MINI_COUNTS });
      assert.deepEqual(result.findings, []);
      assert.equal(result.coverage.covered.length, 1);
      assert.equal(result.coverage.pending.length, 3);
      assert.deepEqual(result.inventory.json, {
        web: 3,
        gov: 1,
        mobile: 2,
        total: 6,
      });
    },
  );
});

test("evaluateCoverage: broken mapping and undeclared layout file are errors", () => {
  const committedRoutes = miniCommittedRoutes();
  const surfacesDoc = miniSurfacesDoc();
  surfacesDoc.mapping = surfacesDoc.mapping.filter(
    (entry) => entry.path !== "apps/web/app/feed/page.tsx",
  );
  withTemporaryRoot(
    (root) =>
      writeTree(root, {
        "documents/plan/committed_routes.md": MINI_MARKDOWN,
        "design/layout/committed_routes.json": `${JSON.stringify(committedRoutes, null, 2)}\n`,
        "design/layout/surfaces.json": `${JSON.stringify(surfacesDoc, null, 2)}\n`,
        "design/layout/web/ghost.json": "{}\n",
      }),
    (root) => {
      const result = evaluateCoverage({ root, expected: MINI_COUNTS });
      const codes = codesOf(result.findings);
      assert.ok(codes.includes("mapping-missing"));
      assert.ok(codes.includes("surface-unused"));
      assert.ok(codes.includes("layout-undeclared"));
    },
  );
});

// ---------------------------------------------------------------------------
// parseArguments
// ---------------------------------------------------------------------------

test("parseArguments: coverage flags, conformance measurements, rejected combinations", () => {
  assert.deepEqual(parseArguments(["--job", "coverage"]), {
    ok: true,
    options: {
      job: "coverage",
      strict: false,
      root: null,
      selfTest: false,
      measurements: null,
    },
  });

  const strict = parseArguments([
    "--job",
    "coverage",
    "--strict",
    "--root",
    "fixture",
  ]);
  assert.equal(strict.ok, true);
  assert.equal(strict.options.strict, true);
  assert.equal(strict.options.root, "fixture");

  assert.equal(parseArguments(["--job", "coverage", "--self-test"]).ok, true);
  assert.equal(
    parseArguments(["--job", "conformance", "--measurements", "m.json"]).options
      .measurements,
    "m.json",
  );
  assert.equal(parseArguments(["--job", "conformance"]).ok, false);
  assert.equal(parseArguments(["--job", "validate", "--strict"]).ok, false);
  assert.equal(
    parseArguments(["--job", "validate", "--measurements", "m.json"]).ok,
    false,
  );
  assert.equal(parseArguments(["--job", "unknown"]).ok, false);
  assert.equal(parseArguments([]).ok, false);
  assert.equal(parseArguments(["--job"]).ok, false);
  assert.equal(parseArguments(["--job", "coverage", "--nope"]).ok, false);
  assert.equal(
    parseArguments(["--job", "coverage", "--job", "drift"]).ok,
    false,
  );
});
