/**
 * Tests for tools/check_android_ts_free.mjs (node:test, builtins only).
 */
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { describe, test } from "node:test";
import { fileURLToPath } from "node:url";
import {
  BASELINE_PATH,
  artifactFindings,
  buildStoredZip,
  collectAndroidSourceFiles,
  evaluateAndroidTsFree,
  matchedGradleRules,
  parseDependencyReport,
  readZipEntries,
  runSelfTest,
  scanApkFile,
  scanAssetsDir,
  scanGradleFile,
  stripGradleComments,
  validateBaseline,
} from "./check_android_ts_free.mjs";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const fixtures = path.join(scriptDir, "android_ts_free_fixtures");
const greenRoot = path.join(fixtures, "green");
const redRoot = path.join(fixtures, "red");

function withTemporaryTree(build, run) {
  const root = mkdtempSync(path.join(tmpdir(), "flora-android-ts-free-"));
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

describe("stripGradleComments and Gradle rules", () => {
  test("removes line/block comments but keeps strings and line structure", () => {
    const text = [
      'apply plugin: "com.facebook.react" // expo node',
      "/* hermes",
      "   jsc */",
      'bundleCommand = "export:embed"',
      'commandLine("node", "--print", "x")',
    ].join("\n");
    const stripped = stripGradleComments(text);
    assert.match(stripped, /com\.facebook\.react/);
    assert.doesNotMatch(stripped, /hermes|jsc/);
    assert.match(stripped, /"node"/);
    assert.equal(stripped.split("\n").length, text.split("\n").length);
    assert.deepEqual(matchedGradleRules('bundleCommand = "export:embed"'), []);
    assert.deepEqual(matchedGradleRules('commandLine("node", "x")'), ["node"]);
  });

  test("matches node, expo, react-native, hermes and jsc tokens", () => {
    const rules = matchedGradleRules(
      'apply plugin: "com.facebook.react.rootproject" hermesEnabled jscFlavor expoAutolinking',
    );
    assert.deepEqual(rules, ["expo", "react-native", "hermes", "jsc"]);
    assert.deepEqual(matchedGradleRules('apply plugin: "expo-root-project"'), [
      "expo",
    ]);
    assert.deepEqual(
      matchedGradleRules('classpath("react-native-gradle-plugin")'),
      ["react-native"],
    );
  });

  test("scanGradleFile reports line numbers and marks core paths strict", () => {
    const findings = scanGradleFile(
      "apps/mobile/android/core/platform/build.gradle",
      'implementation "com.facebook.react:react-android"\n',
    );
    assert.equal(findings.length, 1);
    assert.equal(findings[0].line, 1);
    assert.equal(findings[0].strict, true);
    assert.match(findings[0].reason, /core module must not reference/);
    const rootFindings = scanGradleFile(
      "apps/mobile/android/settings.gradle",
      'rootProject.name = "Flora"\n// expo node\n',
    );
    assert.deepEqual(rootFindings, []);
  });
});

describe("source scan", () => {
  test("detects TS/JS sources and skips build directories", () => {
    assert.deepEqual(collectAndroidSourceFiles(greenRoot), []);
    assert.deepEqual(collectAndroidSourceFiles(redRoot), [
      "apps/mobile/android/app/src/main/foo.ts",
    ]);
    withTemporaryTree(
      (root) => {
        write(root, "apps/mobile/android/app/src/main/App.tsx", "x");
        write(root, "apps/mobile/android/build/generated.js", "x");
        write(root, "apps/mobile/android/.gradle/cache.js", "x");
        write(root, "apps/mobile/android/app/build/out.cjs", "x");
        write(root, "apps/mobile/android/core/helper.mjs", "x");
      },
      (root) => {
        assert.deepEqual(collectAndroidSourceFiles(root), [
          "apps/mobile/android/app/src/main/App.tsx",
          "apps/mobile/android/core/helper.mjs",
        ]);
      },
    );
  });
});

describe("baseline validation", () => {
  test("accepts a valid entry and rejects missing fields or core paths", () => {
    assert.deepEqual(
      validateBaseline({
        version: 1,
        note: "x",
        entries: [
          {
            kind: "gradle",
            path: "apps/mobile/android/settings.gradle",
            pattern: 'apply plugin: "expo-root-project"',
            reason: "transitional",
            owner: "Flora Mobile",
            phase: "P7",
          },
        ],
      }),
      [],
    );
    const problems = validateBaseline({
      version: 2,
      note: "",
      entries: [
        {
          kind: "source",
          path: "apps/mobile/android/core/foo.ts",
          reason: "",
          owner: "",
          phase: "P1",
        },
        { kind: "unknown", pattern: "" },
      ],
    });
    assert.ok(problems.some((problem) => /version/.test(problem)));
    assert.ok(problems.some((problem) => /note/.test(problem)));
    assert.ok(problems.some((problem) => /kind/.test(problem)));
    assert.ok(problems.some((problem) => /reason/.test(problem)));
    assert.ok(problems.some((problem) => /owner/.test(problem)));
    assert.ok(problems.some((problem) => /phase/.test(problem)));
    assert.ok(problems.some((problem) => /under core/.test(problem)));
    assert.ok(
      problems.some((problem) => /needs path or pattern/.test(problem)),
    );
  });
});

describe("evaluateAndroidTsFree", () => {
  test("green fixture is clean under baseline and strict", () => {
    assert.deepEqual(
      evaluateAndroidTsFree({ root: greenRoot, buildFiles: true }).violations,
      [],
    );
    assert.deepEqual(
      evaluateAndroidTsFree({ root: greenRoot, strict: true }).violations,
      [],
    );
  });

  test("red fixture fails for source, core Gradle, new Gradle and stale baseline", () => {
    const result = evaluateAndroidTsFree({ root: redRoot, buildFiles: true });
    assert.deepEqual(
      result.violations.map((violation) => violation.path),
      [
        "apps/mobile/android/app/src/main/foo.ts",
        "apps/mobile/android/core/platform/build.gradle:1",
        "apps/mobile/android/removed.gradle",
        "apps/mobile/android/settings.gradle:1",
        "apps/mobile/android/settings.gradle:2",
      ],
    );
    assert.ok(
      result.findings.some(
        (finding) =>
          finding.kind === "gradle" &&
          finding.path === "apps/mobile/android/settings.gradle" &&
          finding.line === 3,
      ),
      "the covered transitional line is still a finding",
    );
  });

  test("strict ignores the baseline and reports the covered line", () => {
    const result = evaluateAndroidTsFree({
      root: redRoot,
      strict: true,
      buildFiles: true,
    });
    const paths = result.violations.map((violation) => violation.path);
    assert.ok(paths.includes("apps/mobile/android/settings.gradle:3"));
    assert.ok(!paths.includes("apps/mobile/android/removed.gradle"));
  });

  test("missing baseline fails unless strict", () => {
    withTemporaryTree(
      (root) => {
        write(
          root,
          "apps/mobile/android/settings.gradle",
          'rootProject.name = "X"\n',
        );
      },
      (root) => {
        const result = evaluateAndroidTsFree({ root });
        assert.equal(result.violations.length, 1);
        assert.equal(result.violations[0].path, BASELINE_PATH);
        const strict = evaluateAndroidTsFree({ root, strict: true });
        assert.deepEqual(strict.violations, []);
      },
    );
  });

  test("new violation outside a baseline entry fails", () => {
    withTemporaryTree(
      (root) => {
        write(
          root,
          "apps/mobile/android/settings.gradle",
          'apply plugin: "expo-root-project"\napply plugin: "com.facebook.react.settings"\n',
        );
        write(
          root,
          BASELINE_PATH,
          JSON.stringify({
            version: 1,
            note: "x",
            entries: [
              {
                kind: "gradle",
                path: "apps/mobile/android/settings.gradle",
                pattern: 'apply plugin: "expo-root-project"',
                reason: "transitional",
                owner: "Flora Mobile",
                phase: "P7",
              },
            ],
          }),
        );
      },
      (root) => {
        const result = evaluateAndroidTsFree({ root });
        assert.equal(result.violations.length, 1);
        assert.match(result.violations[0].reason, /not in/);
      },
    );
  });
});

describe("dependency graph parser", () => {
  test("reads coordinates and project lines, ignoring plugin logs", () => {
    const report = [
      "> Task :expo-gradle-plugin:compileKotlin UP-TO-DATE",
      "debugRuntimeClasspath - Runtime classpath of '/debug'.",
      "+--- org.jetbrains.kotlin:kotlin-stdlib:2.1.20",
      "+--- com.facebook.react:react-android:0.85.3",
      "|    \\--- com.facebook.hermes:hermes-android:0.85.3",
      "+--- project :flora-client-ffi",
      "+--- project :react-native-worklets",
      "\\--- expo.modules.asset:expo.modules.asset:56.0.17",
    ].join("\n");
    const findings = parseDependencyReport(report);
    assert.deepEqual(
      findings.map((finding) => finding.fingerprint),
      [
        "com.facebook.hermes:hermes-android",
        "com.facebook.react:react-android",
        "expo.modules.asset:expo.modules.asset",
        "project :react-native-worklets",
      ],
    );
    assert.deepEqual(findings[0].kind, "dependency");
    assert.match(findings[0].reason, /hermes/);
  });

  test("unions several dependency reports without duplicate findings", () => {
    withTemporaryTree(
      (root) => {
        write(
          root,
          "deps-debug.txt",
          "+--- com.facebook.react:react-android:0.85.3\n",
        );
        write(
          root,
          "deps-release.txt",
          "\\--- com.facebook.react:react-android:0.85.3\n+--- expo.modules.asset:expo.modules.asset:56.0.17\n",
        );
      },
      (root) => {
        const result = evaluateAndroidTsFree({
          root,
          strict: true,
          depsFiles: ["deps-debug.txt", "deps-release.txt"],
        });
        assert.deepEqual(
          result.findings
            .filter((finding) => finding.kind === "dependency")
            .map((finding) => finding.fingerprint)
            .sort(),
          [
            "com.facebook.react:react-android",
            "expo.modules.asset:expo.modules.asset",
          ],
        );
      },
    );
  });
});

describe("artifact scanner", () => {
  test("reads zip central directory and flags forbidden APK entries", () => {
    const archive = buildStoredZip([
      "classes.dex",
      "assets/index.android.bundle",
      "lib/arm64-v8a/libhermesvm.so",
      "lib/arm64-v8a/libreactnative.so",
      "res/drawable/expo_logo.xml",
      "lib/arm64-v8a/libflora_client_ffi.so",
    ]);
    assert.deepEqual(readZipEntries(archive), [
      "classes.dex",
      "assets/index.android.bundle",
      "lib/arm64-v8a/libhermesvm.so",
      "lib/arm64-v8a/libreactnative.so",
      "res/drawable/expo_logo.xml",
      "lib/arm64-v8a/libflora_client_ffi.so",
    ]);
    const findings = artifactFindings(readZipEntries(archive), {
      kind: "apk",
      pathLabel: "app-debug.apk",
    });
    assert.deepEqual(
      findings.map((finding) => finding.fingerprint),
      [
        "assets/index.android.bundle",
        "lib/arm64-v8a/libhermesvm.so",
        "lib/arm64-v8a/libreactnative.so",
        "res/drawable/expo_logo.xml",
      ],
    );
    withTemporaryTree(
      (root) => {
        writeFileSync(path.join(root, "app-debug.apk"), archive);
      },
      (root) => {
        const apkFindings = scanApkFile(
          path.join(root, "app-debug.apk"),
          "app-debug.apk",
        );
        assert.equal(apkFindings.length, 4);
      },
    );
  });

  test("scans merged assets directories and catches nested js bundles", () => {
    withTemporaryTree(
      (root) => {
        write(root, "assets/index.android.bundle", "x");
        write(root, "assets/app.config", "{}");
        write(root, "assets/assets/extra.jsbundle", "x");
      },
      (root) => {
        const findings = scanAssetsDir(path.join(root, "assets"), "assets");
        assert.deepEqual(
          findings.map((finding) => finding.fingerprint),
          ["assets/extra.jsbundle", "index.android.bundle"],
        );
      },
    );
  });
});

describe("runSelfTest", () => {
  test("green/red fixture self-test passes", () => {
    const result = runSelfTest();
    assert.equal(result.greenViolations, 0);
    assert.equal(result.redViolations, 5);
    assert.ok(result.dependencyFindings > 0);
    assert.ok(result.assetFindings > 0);
  });
});
