/**
 * Detector tests for tools/check_fscp_purity.mjs (node:test, no dependencies).
 */

import assert from "node:assert/strict";
import { describe, test } from "node:test";
import {
  BANNED_DEPENDENCIES,
  BANNED_TOKENS,
  findBannedDependencies,
  formatViolation,
  maskTestRegions,
  runSelfTest,
  scanSource,
  selectPurityPackages,
} from "./check_fscp_purity.mjs";

const SAMPLES = [
  ["std::fs", 'fn f() { let _ = std::fs::read("x"); }'],
  ["std::net", "use std::net::Ipv4Addr;"],
  ["std::process", "use std::process::exit;"],
  ["std::time", "use std::time::Duration;"],
  ["std::env", 'fn f() { let _ = std::env::var("X"); }'],
  ["SystemTime", "fn f() { let _ = SystemTime::UNIX_EPOCH; }"],
  ["Instant::now", "fn f() { let _ = Instant::now(); }"],
  ["File::", 'fn f() { let _ = File::open("x"); }'],
  ["TcpStream", "fn f() { let _ = TcpStream::connect(addr); }"],
  ["TcpListener", "fn f() { let _ = TcpListener::bind(addr); }"],
  ["UdpSocket", "fn f() { let _ = UdpSocket::bind(addr); }"],
  ["Command::new", 'fn f() { let _ = Command::new("sh"); }'],
  ["thread::spawn", "fn f() { let _ = thread::spawn(|| {}); }"],
  ["getrandom", "use getrandom::Error;"],
  ["rand::", "use rand::rngs::OsRng;"],
  ["tokio::", "fn f() { let _ = tokio::spawn(async {}); }"],
  ["axum::", "use axum::Router;"],
  ["sqlx::", 'fn f() { let _ = sqlx::query("select 1"); }'],
  ["reqwest::", "use reqwest::Client;"],
  ["hyper::", "use hyper::Body;"],
  ["tonic::", "use tonic::transport::Channel;"],
];

describe("scanSource", () => {
  for (const [token, snippet] of SAMPLES) {
    test(`flags ${token}`, () => {
      assert.deepEqual(scanSource(snippet), [{ token, line: 1 }]);
    });
  }

  test("every banned token has a sample", () => {
    assert.deepEqual(
      SAMPLES.map(([token]) => token),
      [...BANNED_TOKENS],
    );
  });

  test("clean production code is not flagged", () => {
    const source = [
      "//! Pure FSM surface.",
      "pub const LIMIT: u32 = 3;",
      "",
      "pub fn add(left: u32, right: u32) -> u32 {",
      "    left + right",
      "}",
    ].join("\n");
    assert.deepEqual(scanSource(source), []);
  });

  test("reports one-based line numbers", () => {
    const source = [
      "pub fn a() {}",
      "",
      'fn b() { let _ = std::fs::read("x"); }',
    ].join("\n");
    assert.deepEqual(scanSource(source), [{ token: "std::fs", line: 3 }]);
  });

  test("masks a cfg(test) module with braces inside string literals", () => {
    const source = [
      "#[cfg(test)]",
      "mod tests {",
      '    const J: &str = "{\\"a\\": 1}";',
      "    #[test]",
      '    fn reads_vectors() { let _ = std::fs::read("x"); }',
      "}",
      "pub fn clean() {}",
    ].join("\n");
    assert.deepEqual(scanSource(source), []);
  });

  test("masks a cfg(test) use item", () => {
    const source = ["#[cfg(test)]", "use std::fs;", "pub fn clean() {}"].join(
      "\n",
    );
    assert.deepEqual(scanSource(source), []);
  });

  test("still scans production code after a test module", () => {
    const source = [
      "#[cfg(test)]",
      'mod tests { fn t() { let _ = std::fs::read("x"); } }',
      'pub fn bad() { let _ = std::env::var("X"); }',
    ].join("\n");
    assert.deepEqual(scanSource(source), [{ token: "std::env", line: 3 }]);
  });

  test("does not mask cfg(not(test))", () => {
    const source = [
      "#[cfg(not(test))]",
      'mod production { fn f() { let _ = std::fs::read("x"); } }',
    ].join("\n");
    assert.deepEqual(scanSource(source), [{ token: "std::fs", line: 2 }]);
  });

  test("ignores a cfg(test) mention inside a comment", () => {
    const source = [
      "// #[cfg(test)] mod tests { std::fs }",
      "pub fn clean() {}",
    ].join("\n");
    assert.deepEqual(scanSource(source), []);
  });
});

describe("maskTestRegions", () => {
  test("preserves line count", () => {
    const source = [
      "#[cfg(test)]",
      "mod tests {",
      "    fn t() {}",
      "}",
      "pub fn clean() {}",
    ].join("\n");
    assert.equal(
      maskTestRegions(source).split("\n").length,
      source.split("\n").length,
    );
  });

  test("leaves a clean source unchanged", () => {
    const source = "pub fn clean() {}";
    assert.equal(maskTestRegions(source), source);
  });
});

describe("findBannedDependencies", () => {
  test("flags normal and dev dependencies", () => {
    const packageJson = {
      name: "fscp-client",
      dependencies: [
        { name: "tokio", kind: null },
        { name: "rand", kind: "dev" },
        { name: "serde", kind: null },
      ],
    };
    assert.deepEqual(findBannedDependencies(packageJson), [
      { name: "tokio", kind: "normal" },
      { name: "rand", kind: "dev" },
    ]);
  });

  test("flags build dependencies and deduplicates per kind", () => {
    const packageJson = {
      name: "fscp-client",
      dependencies: [
        { name: "smol", kind: "build" },
        { name: "smol", kind: "build" },
      ],
    };
    assert.deepEqual(findBannedDependencies(packageJson), [
      { name: "smol", kind: "build" },
    ]);
  });

  test("ignores crates outside the banned set", () => {
    assert.ok(!BANNED_DEPENDENCIES.has("serde"));
    assert.ok(!BANNED_DEPENDENCIES.has("fscp-contracts"));
    assert.ok(!BANNED_DEPENDENCIES.has("chrono"));
  });
});

describe("selectPurityPackages", () => {
  test("selects the purity crates in canonical order", () => {
    const metadata = {
      packages: [
        { name: "fscp-client", manifest_path: "client/Cargo.toml" },
        { name: "fscp-crypto", manifest_path: "crypto/Cargo.toml" },
        { name: "fscp-core", manifest_path: "core/Cargo.toml" },
        { name: "fscp-contracts", manifest_path: "contracts/Cargo.toml" },
      ],
    };
    assert.deepEqual(
      selectPurityPackages(metadata).map((item) => item.name),
      ["fscp-core", "fscp-crypto", "fscp-client"],
    );
  });

  test("throws when a purity crate is missing", () => {
    const metadata = {
      packages: [{ name: "fscp-core", manifest_path: "core/Cargo.toml" }],
    };
    assert.throws(
      () => selectPurityPackages(metadata),
      /missing purity package\(s\): fscp-crypto, fscp-client/,
    );
  });
});

describe("formatViolation", () => {
  test("renders crate | path:line | token", () => {
    assert.equal(
      formatViolation({
        crate: "fscp-core",
        path: "src/lib.rs",
        line: 7,
        token: "std::fs",
      }),
      "fscp-core | src/lib.rs:7 | std::fs",
    );
  });

  test("renders a dependency violation without a line", () => {
    assert.equal(
      formatViolation({
        crate: "fscp-client",
        path: "Cargo.toml",
        token: "dependency tokio",
      }),
      "fscp-client | Cargo.toml | dependency tokio",
    );
  });
});

describe("runSelfTest", () => {
  test("inline self-test passes", () => {
    const { passed } = runSelfTest();
    assert.ok(passed > SAMPLES.length);
  });
});
