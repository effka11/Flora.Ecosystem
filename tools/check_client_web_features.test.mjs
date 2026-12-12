/**
 * Tests for tools/check_client_web_features.mjs (node:test, no dependencies).
 */

import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { describe, test } from "node:test";
import {
  BUILD_PROFILES,
  EXPECTED_FEATURES,
  EXPECTED_WASM_ENTRIES,
  FORBIDDEN_CLIENT_FEATURES,
  FORBIDDEN_CORE_PREFIXES,
  LOADER_FORBIDDEN_SINKS,
  LOADER_MAX_BYTES,
  LOADER_MAX_LINES,
  LOADER_ROUTER_REQUIRED,
  PACKAGE_NAME,
  WASM_BLOCKED_PROFILES,
  WASM_ENTRY_DEPENDENCIES,
  WASM_ENTRY_FEATURES,
  WASM_PROFILES,
  WASM_TARGET,
  appCdylibPackages,
  checkFeatureMap,
  checkLoaderBudget,
  checkLoaderRouterContract,
  checkWasmEntryPackage,
  checkWasmEntryPaths,
  clientFeaturesFromTree,
  collectWasmEntryPaths,
  findWasmEntryPaths,
  forbiddenClientFeatures,
  packageNamesFromTree,
  packagesWithPrefix,
  runSelfTest,
  selectPackage,
  wasmEntryPackages,
} from "./check_client_web_features.mjs";

const VALID = {
  default: [],
  bindings: ["core"],
  core: [
    "dep:flora-client",
    "dep:flora-client-request",
    "dep:flora-client-state",
    "dep:js-sys",
    "dep:wasm-bindgen",
    "dep:wasm-bindgen-futures",
    "dep:web-sys",
  ],
  fscp: [
    "core",
    "dep:fscp-client",
    "dep:fscp-crypto",
    "dep:flora-client-fscp",
    "dep:flora-client-fscp-state",
    "dep:serde_json",
    "dep:thiserror",
    "dep:uuid",
  ],
  fcs2: [
    "fscp",
    "fscp-client/fcs2",
    "flora-client-fscp/fcs2",
    "dep:serde",
    "dep:zeroize",
  ],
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
  test("names exactly the opt-in bindings feature and the P1-5 profiles", () => {
    assert.deepEqual(Object.keys(EXPECTED_FEATURES).sort(), [
      "bindings",
      "core",
      "default",
      "fcs2",
      "fscp",
    ]);
  });

  test("keeps default empty, bindings behind core and fscp/fcs2 chained", () => {
    assert.deepEqual(EXPECTED_FEATURES.default, []);
    assert.deepEqual(EXPECTED_FEATURES.bindings, ["core"]);
    assert.ok(EXPECTED_FEATURES.fscp.includes("core"));
    assert.deepEqual(EXPECTED_FEATURES.fcs2, [
      "fscp",
      "fscp-client/fcs2",
      "flora-client-fscp/fcs2",
      "dep:serde",
      "dep:zeroize",
    ]);
    assert.ok(!Object.hasOwn(EXPECTED_FEATURES, "chat"));
  });
});

describe("checkFeatureMap", () => {
  test("accepts the profile map", () => {
    assert.deepEqual(checkFeatureMap(VALID), []);
  });

  test("is insensitive to feature order", () => {
    assert.deepEqual(
      checkFeatureMap({
        fscp: [...VALID.fscp].reverse(),
        core: [...VALID.core].reverse(),
        bindings: [...VALID.bindings].reverse(),
        fcs2: [...VALID.fcs2].reverse(),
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
        problem.includes("`chat` is not part of the profile set"),
      ),
    );
  });

  test("rejects a non-empty default", () => {
    const problems = checkFeatureMap({ ...VALID, default: ["core"] });
    assert.deepEqual(problems, [
      "feature `default` must stay empty; got [core]",
    ]);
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
    const problems = checkFeatureMap({
      ...VALID,
      core: "dep:flora-client-request",
    });
    assert.ok(
      problems.some((problem) => problem.startsWith("feature `core` must be")),
    );
  });
});

describe("selectPackage", () => {
  const metadata = {
    packages: [
      {
        name: "flora-client-state",
        features: {},
        manifest_path: "state/Cargo.toml",
      },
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
    assert.deepEqual(
      collectWasmEntryPaths(path.join(tmpdir(), "flora-missing-root")),
      [],
    );
  });

  test("finds a wasm-entry directory", () => {
    withTemporaryTree(
      (root) => {
        mkdirSync(path.join(root, "apps", "web", "wasm_entry"), {
          recursive: true,
        });
      },
      (root) => {
        assert.deepEqual(collectWasmEntryPaths(root), [
          path.join(root, "apps", "web", "wasm_entry"),
        ]);
      },
    );
  });

  test("finds a wasm_entry file", () => {
    withTemporaryTree(
      (root) => {
        mkdirSync(path.join(root, "apps", "gov"), { recursive: true });
        writeFileSync(path.join(root, "apps", "gov", "wasm_entry"), "");
      },
      (root) => {
        assert.deepEqual(collectWasmEntryPaths(root), [
          path.join(root, "apps", "gov", "wasm_entry"),
        ]);
      },
    );
  });

  test("skips generated directories", () => {
    withTemporaryTree(
      (root) => {
        mkdirSync(
          path.join(root, "apps", "web", "node_modules", "wasm_entry"),
          {
            recursive: true,
          },
        );
        mkdirSync(path.join(root, "apps", "web", ".next", "wasm_entry"), {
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
        mkdirSync(path.join(root, "apps", "web", "app"), { recursive: true });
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
        mkdirSync(path.join(root, "apps", "web", "wasm_entry"), {
          recursive: true,
        });
      },
      (root) => {
        assert.deepEqual(
          findWasmEntryPaths({
            repoRoot: root,
            crateDir: path.join(root, "crate"),
          }),
          ["apps/web/wasm_entry"],
        );
      },
    );
  });

  test("reports a wasm_entry inside the crate directory", () => {
    withTemporaryTree(
      (root) => {
        mkdirSync(path.join(root, "crate", "wasm_entry"), { recursive: true });
      },
      (root) => {
        assert.deepEqual(
          findWasmEntryPaths({
            repoRoot: root,
            crateDir: path.join(root, "crate"),
          }),
          ["crate/wasm_entry"],
        );
      },
    );
  });
});

describe("BUILD_PROFILES", () => {
  test("builds the profiles in order", () => {
    assert.deepEqual(
      BUILD_PROFILES.map((profile) => profile.label),
      ["no-default-features", "core", "fscp", "fcs2"],
    );
    assert.deepEqual(BUILD_PROFILES[0].args, ["--no-default-features"]);
    assert.deepEqual(BUILD_PROFILES[1].args, ["--features", "core"]);
    assert.deepEqual(BUILD_PROFILES[2].args, ["--features", "fscp"]);
    assert.deepEqual(BUILD_PROFILES[3].args, ["--features", "fscp,fcs2"]);
  });
});

describe("WASM_PROFILES", () => {
  test("builds every profile for wasm in order", () => {
    assert.deepEqual(
      WASM_PROFILES.map((profile) => profile.label),
      ["default", "core", "fscp", "fcs2"],
    );
    assert.deepEqual(WASM_PROFILES[0].args, ["--no-default-features"]);
    assert.deepEqual(WASM_PROFILES[1].args, ["--features", "core"]);
    assert.deepEqual(WASM_PROFILES[2].args, ["--features", "fscp"]);
    assert.deepEqual(WASM_PROFILES[3].args, ["--features", "fscp,fcs2"]);
    assert.equal(WASM_TARGET, "wasm32-unknown-unknown");
  });
});

describe("WASM_BLOCKED_PROFILES", () => {
  test("records no blocker, since getrandom ships its js backend", () => {
    assert.deepEqual(WASM_BLOCKED_PROFILES, []);
  });
});

describe("packageNamesFromTree", () => {
  test("reads one name per tree line", () => {
    const tree = [
      "flora-client-web v0.15.0-alpha (path+file:///repo/x)",
      "flora-client v0.15.0-alpha (path+file:///repo/y)",
      "fscp-client v0.15.0-alpha (path+file:///repo/z)",
    ].join("\n");
    assert.deepEqual(packageNamesFromTree(tree), [
      "flora-client",
      "flora-client-web",
      "fscp-client",
    ]);
  });

  test("ignores blank lines and deduplicates", () => {
    const tree = [
      "",
      "  ",
      "flora-client-web v0.15.0-alpha",
      "flora-client-web v0.15.0-alpha (*)",
    ].join("\n");
    assert.deepEqual(packageNamesFromTree(tree), ["flora-client-web"]);
  });

  test("returns nothing for an empty tree", () => {
    assert.deepEqual(packageNamesFromTree(""), []);
    assert.deepEqual(packageNamesFromTree(undefined), []);
  });
});

describe("packagesWithPrefix", () => {
  test("keeps only the forbidden prefixes", () => {
    assert.deepEqual(
      packagesWithPrefix(
        ["flora-client-web", "flora-client", "fscp-client", "fscp-core"],
        FORBIDDEN_CORE_PREFIXES,
      ),
      ["fscp-client", "fscp-core"],
    );
  });

  test("is empty when nothing matches", () => {
    assert.deepEqual(
      packagesWithPrefix(["flora-client-web"], FORBIDDEN_CORE_PREFIXES),
      [],
    );
  });
});

describe("forbiddenClientFeatures", () => {
  test("reads flora-client feature lines from the tree", () => {
    const tree = [
      "flora-client v0.15.0-alpha (path+file:///repo/x)",
      '└── flora-client feature "default"',
      '    └── flora-client feature "native-session"',
      'fscp-client feature "default"',
    ].join("\n");
    assert.deepEqual(clientFeaturesFromTree(tree), [
      "default",
      "native-session",
    ]);
  });

  test("reports the token feature when the graph enables it", () => {
    assert.deepEqual(
      forbiddenClientFeatures('flora-client feature "native-session"'),
      ["native-session"],
    );
  });

  test("stays quiet for a token-free graph", () => {
    assert.deepEqual(
      forbiddenClientFeatures('flora-client feature "default"'),
      [],
    );
    assert.deepEqual(forbiddenClientFeatures(""), []);
  });

  test("names the token feature as forbidden", () => {
    assert.deepEqual([...FORBIDDEN_CLIENT_FEATURES], ["native-session"]);
  });
});

describe("runSelfTest", () => {
  test("inline self-test passes", () => {
    const { passed } = runSelfTest();
    assert.ok(passed >= 6);
  });
});

describe("EXPECTED_WASM_ENTRIES", () => {
  test("names the single P5-3 shell route-group entry", () => {
    assert.deepEqual(
      [...EXPECTED_WASM_ENTRIES],
      ["apps/social_web/wasm_entry"],
    );
  });

  test("requires the hydrate/core/default features and the domain crate", () => {
    assert.deepEqual([...WASM_ENTRY_FEATURES], ["core", "default", "hydrate"]);
    assert.deepEqual(
      [...WASM_ENTRY_DEPENDENCIES],
      ["flora-client-web", "social-web-view"],
    );
  });
});

describe("checkWasmEntryPaths", () => {
  test("accepts exactly the expected entry", () => {
    assert.deepEqual(
      checkWasmEntryPaths({
        actual: ["apps/social_web/wasm_entry"],
        crateDir: "products/flora_client/crates/flora_client_web",
      }),
      [],
    );
  });

  test("rejects a missing or extra entry", () => {
    assert.ok(
      checkWasmEntryPaths({ actual: [] }).some((problem) =>
        problem.includes("expected exactly"),
      ),
    );
    assert.ok(
      checkWasmEntryPaths({
        actual: ["apps/social_web/wasm_entry", "apps/gov/wasm-entry"],
      }).some((problem) => problem.includes("expected exactly")),
    );
  });

  test("rejects an entry inside flora-client-web", () => {
    const problems = checkWasmEntryPaths({
      actual: [
        "apps/social_web/wasm_entry",
        "products/flora_client/crates/flora_client_web/wasm-entry",
      ],
      crateDir: "products/flora_client/crates/flora_client_web",
    });
    assert.ok(
      problems.some((problem) => problem.includes("must stay a library")),
    );
  });
});

describe("checkWasmEntryPackage", () => {
  const valid = {
    name: "social-web-wasm-entry",
    targets: [{ crate_types: ["cdylib", "rlib"] }],
    features: { default: [], hydrate: [], core: [] },
    dependencies: [
      { name: "flora-client-web", kind: null },
      { name: "social-web-view", kind: null },
    ],
  };

  test("accepts the single-cdylib entry contract", () => {
    assert.deepEqual(checkWasmEntryPackage(valid), []);
  });

  test("requires exactly one cdylib target", () => {
    const problems = checkWasmEntryPackage({
      ...valid,
      targets: [{ crate_types: ["rlib"] }],
    });
    assert.ok(problems.some((problem) => problem.includes("cdylib target")));
  });

  test("requires hydrate/core/default and the composed crates", () => {
    const problems = checkWasmEntryPackage({
      ...valid,
      features: { default: [], core: [] },
      dependencies: [{ name: "social-web-view", kind: null }],
    });
    assert.ok(problems.some((problem) => problem.includes("`hydrate`")));
    assert.ok(
      problems.some((problem) => problem.includes("`flora-client-web`")),
    );
  });
});

describe("appCdylibPackages", () => {
  const repoRoot = path.resolve(path.sep, "repo");
  const packages = [
    {
      name: "social-web-wasm-entry",
      manifest_path: path.join(
        repoRoot,
        "apps",
        "social_web",
        "wasm_entry",
        "Cargo.toml",
      ),
      targets: [{ crate_types: ["cdylib", "rlib"] }],
    },
    {
      name: "social-web-server",
      manifest_path: path.join(
        repoRoot,
        "apps",
        "social_web",
        "server",
        "Cargo.toml",
      ),
      targets: [{ crate_types: ["bin"] }],
    },
  ];

  test("finds only the route-group cdylib", () => {
    assert.deepEqual(appCdylibPackages(packages, repoRoot), [
      "social-web-wasm-entry",
    ]);
  });
});

describe("wasmEntryPackages", () => {
  const repoRoot = path.resolve(path.sep, "repo");
  test("maps an expected entry to its metadata package", () => {
    const manifest = path.join(
      repoRoot,
      "apps",
      "social_web",
      "wasm_entry",
      "Cargo.toml",
    );
    const mapped = wasmEntryPackages({
      packages: [{ name: "social-web-wasm-entry", manifest_path: manifest }],
      repoRoot,
      entries: ["apps/social_web/wasm_entry"],
    });
    assert.equal(mapped.length, 1);
    assert.equal(mapped[0].pkg.name, "social-web-wasm-entry");
  });
});

describe("checkLoaderBudget", () => {
  test("accepts a loader inside the JS-glue budget", () => {
    assert.deepEqual(checkLoaderBudget("(function () {\n})();\n"), []);
  });

  test("rejects a loader over the line or byte budget", () => {
    const tooManyLines = `${"x\n".repeat(LOADER_MAX_LINES)}`;
    assert.equal(checkLoaderBudget(tooManyLines).length, 1);
    const tooManyBytes = "x".repeat(LOADER_MAX_BYTES + 1);
    assert.equal(checkLoaderBudget(tooManyBytes).length, 1);
  });
});

describe("checkLoaderRouterContract", () => {
  const complete = LOADER_ROUTER_REQUIRED.join(" ");

  test("accepts a router that parses through the named policy", () => {
    assert.deepEqual(checkLoaderRouterContract(complete), []);
  });

  test("rejects every raw-HTML or eval sink", () => {
    for (const sink of LOADER_FORBIDDEN_SINKS) {
      const problems = checkLoaderRouterContract(`${complete} ${sink}`);
      assert.equal(problems.length, 1, sink);
      assert.match(problems[0], /raw-HTML\/eval sink/);
    }
  });

  test("rejects a router missing a navigation or policy primitive", () => {
    const withoutPolicy = LOADER_ROUTER_REQUIRED.filter(
      (token) => token !== "createPolicy",
    ).join(" ");
    assert.deepEqual(checkLoaderRouterContract(withoutPolicy), [
      "loader router is missing createPolicy",
    ]);
    assert.deepEqual(checkLoaderRouterContract(""), [
      ...LOADER_ROUTER_REQUIRED.map(
        (token) => `loader router is missing ${token}`,
      ),
    ]);
  });
});
