/**
 * Tests for tools/check-client-web-features.mjs (node:test, no dependencies).
 */

import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { describe, test } from "node:test";
import {
  BUILD_PROFILES,
  EXPECTED_FEATURES,
  PACKAGE_NAME,
  collectWasmEntryPaths,
  checkFeatureMap,
  findWasmEntryPaths,
  runSelfTest,
  selectPackage,
} from "./check-client-web-features.mjs";

const VALID = {
  default: [],
  core: ["dep:flora-client-request", "dep:flora-client-state"],
  fscp: ["core", "dep:fscp-client", "dep:flora-client-fscp-state"],
};

function withTemporaryTree(build, run) {
  const root = mkdtempSync(path.join(tmpdir(), "flora-client-web-"));
  try {
    build(root);
    return run(root);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

describe("EXPECTED_FEATURES", () => {
  test("names exactly the three P1-5 profiles", () => {
    assert.deepEqual(Object.keys(EXPECTED_FEATURES).sort(), [
      "core",
      "default",
      "fscp",
    ]);
  });

  test("keeps default empty and fscp including core", () => {
    assert.deepEqual(EXPECTED_FEATURES.default, []);
    assert.ok(EXPECTED_FEATURES.fscp.includes("core"));
    assert.ok(!Object.hasOwn(EXPECTED_FEATURES, "chat"));
  });
});

describe("checkFeatureMap", () => {
  test("accepts the P1-5 map", () => {
    assert.deepEqual(checkFeatureMap(VALID), []);
  });

  test("is insensitive to feature order", () => {
    assert.deepEqual(
      checkFeatureMap({
        fscp: [...VALID.fscp].reverse(),
        core: [...VALID.core].reverse(),
        default: [],
      }),
      [],
    );
  });

  test("rejects a chat feature", () => {
    const problems = checkFeatureMap({ ...VALID, chat: [] });
    assert.ok(problems.some((problem) => problem.includes("chat")));
  });

  test("rejects chat enabled from another feature", () => {
    const problems = checkFeatureMap({
      ...VALID,
      core: [...VALID.core, "dep:flora-client-chat"],
    });
    assert.ok(
      problems.some((problem) =>
        problem.includes("`chat` is not part of the P1-5 profile set"),
      ),
    );
  });

  test("rejects a non-empty default", () => {
    const problems = checkFeatureMap({ ...VALID, default: ["core"] });
    assert.deepEqual(problems, ["feature `default` must stay empty; got [core]"]);
  });

  test("rejects a core feature missing a crate", () => {
    const problems = checkFeatureMap({
      ...VALID,
      core: ["dep:flora-client-request"],
    });
    assert.ok(
      problems.some((problem) => problem.startsWith("feature `core` must be")),
    );
  });

  test("rejects fscp without core", () => {
    const problems = checkFeatureMap({
      ...VALID,
      fscp: ["dep:fscp-client", "dep:flora-client-fscp-state"],
    });
    assert.ok(problems.includes("feature `fscp` must include `core`"));
  });

  test("rejects an empty map", () => {
    assert.ok(checkFeatureMap({}).length > 0);
  });

  test("rejects a non-array feature value without throwing", () => {
    const problems = checkFeatureMap({ ...VALID, core: "dep:flora-client-request" });
    assert.ok(
      problems.some((problem) => problem.startsWith("feature `core` must be")),
    );
  });
});

describe("selectPackage", () => {
  const metadata = {
    packages: [
      { name: "flora-client-state", features: {}, manifest_path: "state/Cargo.toml" },
      {
        name: PACKAGE_NAME,
        features: VALID,
        manifest_path: "web/Cargo.toml",
      },
    ],
  };

  test("selects flora-client-web", () => {
    assert.equal(selectPackage(metadata).name, PACKAGE_NAME);
  });

  test("throws when the crate is missing", () => {
    assert.throws(
      () => selectPackage({ packages: [] }),
      /cargo metadata is missing package flora-client-web/,
    );
  });
});

describe("collectWasmEntryPaths", () => {
  test("returns nothing when the root is missing", () => {
    assert.deepEqual(collectWasmEntryPaths(path.join(tmpdir(), "flora-missing-root")), []);
  });

  test("finds a wasm-entry directory", () => {
    withTemporaryTree(
      (root) => {
        mkdirSync(path.join(root, "apps", "Web", "wasm-entry"), { recursive: true });
      },
      (root) => {
        assert.deepEqual(collectWasmEntryPaths(root), [
          path.join(root, "apps", "Web", "wasm-entry"),
        ]);
      },
    );
  });

  test("finds a wasm-entry file", () => {
    withTemporaryTree(
      (root) => {
        mkdirSync(path.join(root, "apps", "Gov"), { recursive: true });
        writeFileSync(path.join(root, "apps", "Gov", "wasm-entry"), "");
      },
      (root) => {
        assert.deepEqual(collectWasmEntryPaths(root), [
          path.join(root, "apps", "Gov", "wasm-entry"),
        ]);
      },
    );
  });

  test("skips generated directories", () => {
    withTemporaryTree(
      (root) => {
        mkdirSync(path.join(root, "apps", "Web", "node_modules", "wasm-entry"), {
          recursive: true,
        });
        mkdirSync(path.join(root, "apps", "Web", ".next", "wasm-entry"), {
          recursive: true,
        });
      },
      (root) => {
        assert.deepEqual(collectWasmEntryPaths(root), []);
      },
    );
  });

  test("leaves a clean tree empty", () => {
    withTemporaryTree(
      (root) => {
        mkdirSync(path.join(root, "apps", "Web", "app"), { recursive: true });
      },
      (root) => {
        assert.deepEqual(collectWasmEntryPaths(root), []);
      },
    );
  });
});

describe("findWasmEntryPaths", () => {
  test("reports repo-relative posix paths from the crate and apps trees", () => {
    withTemporaryTree(
      (root) => {
        mkdirSync(path.join(root, "crate", "src"), { recursive: true });
        mkdirSync(path.join(root, "apps", "Web", "wasm-entry"), { recursive: true });
      },
      (root) => {
        assert.deepEqual(
          findWasmEntryPaths({ repoRoot: root, crateDir: path.join(root, "crate") }),
          ["apps/Web/wasm-entry"],
        );
      },
    );
  });

  test("reports a wasm-entry inside the crate directory", () => {
    withTemporaryTree(
      (root) => {
        mkdirSync(path.join(root, "crate", "wasm-entry"), { recursive: true });
      },
      (root) => {
        assert.deepEqual(
          findWasmEntryPaths({ repoRoot: root, crateDir: path.join(root, "crate") }),
          ["crate/wasm-entry"],
        );
      },
    );
  });
});

describe("BUILD_PROFILES", () => {
  test("builds the three profiles in order", () => {
    assert.deepEqual(
      BUILD_PROFILES.map((profile) => profile.label),
      ["no-default-features", "core", "fscp"],
    );
    assert.deepEqual(BUILD_PROFILES[0].args, ["--no-default-features"]);
    assert.deepEqual(BUILD_PROFILES[1].args, ["--features", "core"]);
    assert.deepEqual(BUILD_PROFILES[2].args, ["--features", "fscp"]);
  });
});

describe("runSelfTest", () => {
  test("inline self-test passes", () => {
    const { passed } = runSelfTest();
    assert.ok(passed >= 6);
  });
});
