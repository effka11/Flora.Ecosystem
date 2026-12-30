import assert from "node:assert/strict";
import { test } from "node:test";

import {
  checkPaths,
  classifyPath,
  isAllowedSuffix,
  isSnakeStem,
  listRepoFiles,
} from "./check_path_names.mjs";

test("isSnakeStem accepts segments ADR-25 allows", () => {
  for (const value of ["apps", "flora_social", "_shared", "p5_3", "adr_25_naming", "__tests__"]) {
    assert.equal(isSnakeStem(value), true, value);
  }
  for (const value of ["Web", "social-web", "Flora.Social", "frcI", "a-b", ""]) {
    assert.equal(isSnakeStem(value), false, value);
  }
});

test("isAllowedSuffix keeps extension chains lowercase", () => {
  assert.equal(isAllowedSuffix(""), true);
  assert.equal(isAllowedSuffix(".ts"), true);
  assert.equal(isAllowedSuffix(".test.ts"), true);
  assert.equal(isAllowedSuffix(".d.ts"), true);
  assert.equal(isAllowedSuffix(".TS"), false);
  assert.equal(isAllowedSuffix("_ts"), false);
});

test("classifyPath names objective exceptions", () => {
  assert.equal(classifyPath("Cargo.toml"), "mandatory");
  assert.equal(classifyPath("apps/web/app/(dashboard)/page.tsx"), "route-syntax");
  assert.equal(classifyPath("apps/web/public/ffmpeg/ffmpeg-core.wasm"), "frozen-subtree");
  assert.equal(classifyPath("documents/test-vectors/fira/x.json"), "frozen");
  assert.equal(classifyPath("apps/mobile/app/(tabs)/complete-profile.tsx"), "frozen-subtree");
  assert.equal(classifyPath("apps/mobile/modules/flora_apk_updater/android/src/main/AndroidManifest.xml"), "frozen-subtree");
  assert.equal(classifyPath("apps/mobile/modules/flora_apk_updater/src/FloraModule.kt"), "native-type");
  assert.equal(classifyPath("apps/web/public/logo.svg"), "frozen-subtree");
  assert.equal(classifyPath("tools/path_names.allowlist.json"), "ok");
  assert.equal(classifyPath("readme.md"), "ok");
  assert.equal(classifyPath("agents.md"), "ok");
  assert.equal(classifyPath("README.md"), "not-snake");
  assert.equal(classifyPath("AGENTS.md"), "not-snake");
  assert.equal(classifyPath("LICENSE"), "not-snake");
  assert.equal(classifyPath("apps/Web/lib/apiClient.ts"), "not-snake");
  assert.equal(classifyPath("docs/x-y.md"), "not-snake");
});

test("checkPaths flags only real violations and honours the baseline", () => {
  const files = [
    "apps/web/lib/api_client.ts",
    "apps/Web/lib/apiClient.ts",
    "docs/x-y.md",
    "Cargo.toml",
  ];
  const problems = checkPaths(files, { baseline: ["docs/x-y.md"] });
  assert.deepEqual(
    problems.map((problem) => problem.path),
    ["apps/Web/lib/apiClient.ts"],
  );
});

test("the repository tree is clean with an empty baseline", () => {
  const problems = checkPaths(listRepoFiles());
  assert.deepEqual(problems, []);
});
