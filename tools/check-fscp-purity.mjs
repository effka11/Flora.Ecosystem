#!/usr/bin/env node
// FSCP purity gate: the FSCP client surface is I/O-free
// (next-architecture.md §8.1, INV-25).
//
// Usage:
//   node tools/check-fscp-purity.mjs              # run the gate
//   node tools/check-fscp-purity.mjs --self-test  # detector self-test
//
// The gate reads `cargo metadata` (direct dependencies only) and scans the
// production source of `fscp-core`, `fscp-crypto` and `fscp-client`.
// Violations print as `crate | path:line | token`; a banned direct dependency
// prints as `crate | Cargo.toml | dependency <name>`.
//
// `#[cfg(test)]` items are masked before scanning: unit tests may read
// checked-in vectors from disk, while the purity contract covers shipped code.
// Masking is item-level (`#[cfg(test)]` followed by `mod`/`fn`/`use`/`const`),
// which is how these crates declare tests. Comments and string literals are
// ignored: the gate covers executable tokens, not prose.

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync, statSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** Crates covered by the purity gate. */
export const PURITY_PACKAGES = Object.freeze([
  "fscp-core",
  "fscp-crypto",
  "fscp-client",
]);

/** Direct dependencies (any kind) that must never appear in a purity crate. */
export const BANNED_DEPENDENCIES = Object.freeze(
  new Set([
    "tokio",
    "axum",
    "sqlx",
    "reqwest",
    "hyper",
    "tonic",
    "mio",
    "socket2",
    "tower",
    "tower-http",
    "ureq",
    "curl",
    "async-std",
    "smol",
    "getrandom",
    "rand",
    "rand_core",
  ]),
);

/** Source tokens that must never appear in the production surface. */
export const BANNED_TOKENS = Object.freeze([
  "std::fs",
  "std::net",
  "std::process",
  "std::time",
  "std::env",
  "SystemTime",
  "Instant::now",
  "File::",
  "TcpStream",
  "TcpListener",
  "UdpSocket",
  "Command::new",
  "thread::spawn",
  "getrandom",
  "rand::",
  "tokio::",
  "axum::",
  "sqlx::",
  "reqwest::",
  "hyper::",
  "tonic::",
]);

const TEST_ATTRIBUTE = "#[cfg(test)]";

/**
 * Mark characters that sit inside comments or string/char literals.
 * Returns a Uint8Array where 1 = code, 0 = not code.
 */
export function computeCodeMask(source) {
  const length = source.length;
  const code = new Uint8Array(length).fill(1);
  let index = 0;

  while (index < length) {
    const char = source[index];

    if (char === "/" && source[index + 1] === "/") {
      let end = index;
      while (end < length && source[end] !== "\n") {
        code[end] = 0;
        end += 1;
      }
      index = end;
      continue;
    }

    if (char === "/" && source[index + 1] === "*") {
      let depth = 1;
      code[index] = 0;
      code[index + 1] = 0;
      let end = index + 2;
      while (end < length && depth > 0) {
        if (source[end] === "/" && source[end + 1] === "*") {
          depth += 1;
          code[end] = 0;
          code[end + 1] = 0;
          end += 2;
          continue;
        }
        if (source[end] === "*" && source[end + 1] === "/") {
          depth -= 1;
          code[end] = 0;
          code[end + 1] = 0;
          end += 2;
          continue;
        }
        code[end] = 0;
        end += 1;
      }
      index = end;
      continue;
    }

    const raw = matchRawStringStart(source, index);
    if (raw) {
      for (let cursor = index; cursor < raw.end; cursor += 1) {
        code[cursor] = 0;
      }
      index = raw.end;
      continue;
    }

    if (char === '"' || (char === "b" && source[index + 1] === '"')) {
      let cursor = char === "b" ? index + 1 : index;
      code[cursor] = 0;
      cursor += 1;
      while (cursor < length) {
        if (source[cursor] === "\\") {
          code[cursor] = 0;
          if (cursor + 1 < length) code[cursor + 1] = 0;
          cursor += 2;
          continue;
        }
        code[cursor] = 0;
        if (source[cursor] === '"') {
          cursor += 1;
          break;
        }
        cursor += 1;
      }
      index = cursor;
      continue;
    }

    if (char === "'") {
      const end = charLiteralEnd(source, index);
      if (end !== -1) {
        for (let cursor = index; cursor < end; cursor += 1) {
          code[cursor] = 0;
        }
        index = end;
        continue;
      }
    }

    index += 1;
  }

  return code;
}

function matchRawStringStart(source, start) {
  let cursor = start;
  if (source[cursor] === "b" && source[cursor + 1] === "r") {
    cursor += 1;
  } else if (source[cursor] !== "r") {
    return null;
  }
  if (start > 0 && /[A-Za-z0-9_]/.test(source[start - 1])) return null;

  let hashes = 0;
  cursor += 1;
  while (source[cursor] === "#") {
    hashes += 1;
    cursor += 1;
  }
  if (source[cursor] !== '"') return null;

  const terminator = `"${"#".repeat(hashes)}`;
  const end = source.indexOf(terminator, cursor + 1);
  if (end === -1) return { end: source.length };
  return { end: end + terminator.length };
}

function charLiteralEnd(source, start) {
  let cursor = start + 1;
  if (cursor >= source.length || source[cursor] === "\n") return -1;

  if (source[cursor] === "\\") {
    cursor += 1;
    while (
      cursor < source.length &&
      source[cursor] !== "'" &&
      source[cursor] !== "\n"
    ) {
      cursor += 1;
    }
    return cursor < source.length && source[cursor] === "'" ? cursor + 1 : -1;
  }

  if (source[cursor + 1] === "'") return cursor + 2;
  return -1;
}

function isCodeRange(code, start, end) {
  for (let index = start; index < end; index += 1) {
    if (!code[index]) return false;
  }
  return true;
}

function findItemEnd(source, code, from) {
  let cursor = from;
  while (cursor < source.length) {
    if (!code[cursor]) {
      cursor += 1;
      continue;
    }
    if (source[cursor] === ";") return cursor + 1;
    if (source[cursor] === "{") {
      let depth = 1;
      let end = cursor + 1;
      while (end < source.length && depth > 0) {
        if (code[end]) {
          if (source[end] === "{") depth += 1;
          if (source[end] === "}") depth -= 1;
        }
        end += 1;
      }
      return depth === 0 ? end : source.length;
    }
    cursor += 1;
  }
  return source.length;
}

/** Ranges of `#[cfg(test)]` items, as [start, end) offsets. */
export function findTestSpans(source) {
  const code = computeCodeMask(source);
  const spans = [];
  let from = 0;

  while (from < source.length) {
    const at = source.indexOf(TEST_ATTRIBUTE, from);
    if (at === -1) break;
    from = at + TEST_ATTRIBUTE.length;
    if (!isCodeRange(code, at, at + TEST_ATTRIBUTE.length)) continue;
    const end = findItemEnd(source, code, from);
    spans.push([at, end]);
    from = end;
  }

  return spans;
}

/** Blank out `#[cfg(test)]` items, preserving line numbers. */
export function maskTestRegions(source) {
  const spans = findTestSpans(source);
  if (spans.length === 0) return source;

  const characters = source.split("");
  for (const [start, end] of spans) {
    for (let index = start; index < end; index += 1) {
      if (characters[index] !== "\n") characters[index] = " ";
    }
  }
  return characters.join("");
}

/** Banned tokens in one source file, with 1-based line numbers. */
export function scanSource(source, tokens = BANNED_TOKENS) {
  const code = computeCodeMask(source);
  const inTest = new Uint8Array(source.length).fill(1);
  for (const [start, end] of findTestSpans(source)) {
    inTest.fill(0, start, end);
  }

  const lineStarts = [0];
  for (let index = 0; index < source.length; index += 1) {
    if (source[index] === "\n") lineStarts.push(index + 1);
  }

  const violations = [];
  source.split("\n").forEach((line, index) => {
    for (const token of tokens) {
      let at = line.indexOf(token);
      while (at !== -1) {
        const start = lineStarts[index] + at;
        let visible = true;
        for (let cursor = start; cursor < start + token.length; cursor += 1) {
          if (!code[cursor] || !inTest[cursor]) {
            visible = false;
            break;
          }
        }
        if (visible) {
          violations.push({ token, line: index + 1 });
          break;
        }
        at = line.indexOf(token, at + 1);
      }
    }
  });

  return violations;
}

/** Banned direct dependencies of a cargo metadata package (any kind). */
export function findBannedDependencies(
  packageJson,
  banned = BANNED_DEPENDENCIES,
) {
  const seen = new Set();
  const hits = [];

  for (const dependency of packageJson.dependencies ?? []) {
    if (!banned.has(dependency.name)) continue;
    const kind = dependency.kind ?? "normal";
    const key = `${dependency.name}:${kind}`;
    if (seen.has(key)) continue;
    seen.add(key);
    hits.push({ name: dependency.name, kind });
  }

  return hits;
}

/** Selected purity packages, in canonical order; throws when one is missing. */
export function selectPurityPackages(metadata, names = PURITY_PACKAGES) {
  const byName = new Map(metadata.packages.map((item) => [item.name, item]));
  const missing = names.filter((name) => !byName.has(name));
  if (missing.length > 0) {
    throw new Error(
      `cargo metadata is missing purity package(s): ${missing.join(", ")}`,
    );
  }
  return names.map((name) => byName.get(name));
}

/** Load `cargo metadata --no-deps` for the workspace at `repoRoot`. */
export function loadCargoMetadata(repoRoot) {
  const raw = execFileSync(
    "cargo",
    ["metadata", "--format-version", "1", "--no-deps"],
    {
      cwd: repoRoot,
      encoding: "utf8",
      maxBuffer: 64 * 1024 * 1024,
      stdio: ["ignore", "pipe", "pipe"],
    },
  );
  return JSON.parse(raw);
}

export function formatViolation(violation) {
  const location =
    violation.line === undefined || violation.line === null
      ? violation.path
      : `${violation.path}:${violation.line}`;
  return `${violation.crate} | ${location} | ${violation.token}`;
}

function collectRustSources(directory) {
  const entries = readdirSync(directory, { withFileTypes: true }).sort(
    (left, right) => left.name.localeCompare(right.name),
  );
  const files = [];

  for (const entry of entries) {
    const fullPath = path.join(directory, entry.name);
    if (entry.isDirectory()) {
      files.push(...collectRustSources(fullPath));
    } else if (entry.isFile() && entry.name.endsWith(".rs")) {
      files.push(fullPath);
    }
  }

  return files;
}

function toPosix(relativePath) {
  return relativePath.split(path.sep).join("/");
}

/** Run the gate and return violations; never exits. */
export function checkPurity({ repoRoot, metadata }) {
  const resolved = metadata ?? loadCargoMetadata(repoRoot);
  const packages = selectPurityPackages(resolved);
  const violations = [];
  let fileCount = 0;

  for (const packageJson of packages) {
    for (const dependency of findBannedDependencies(packageJson)) {
      violations.push({
        crate: packageJson.name,
        path: "Cargo.toml",
        token: `dependency ${dependency.name} (${dependency.kind})`,
      });
    }

    const crateDir = path.dirname(packageJson.manifest_path);
    const sourceDir = path.join(crateDir, "src");
    if (!statSync(sourceDir).isDirectory()) {
      throw new Error(
        `${packageJson.name}: expected source directory ${sourceDir}`,
      );
    }

    for (const file of collectRustSources(sourceDir)) {
      fileCount += 1;
      const relativePath = toPosix(path.relative(repoRoot, file));
      for (const violation of scanSource(readFileSync(file, "utf8"))) {
        violations.push({
          crate: packageJson.name,
          path: relativePath,
          line: violation.line,
          token: violation.token,
        });
      }
    }
  }

  return { crateCount: packages.length, fileCount, violations };
}

const SELF_TEST_SAMPLES = [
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

/** Inline positive/negative detector checks; throws on failure. */
export function runSelfTest() {
  const passed = [];

  for (const [token, snippet] of SELF_TEST_SAMPLES) {
    const violations = scanSource(snippet);
    assert.deepEqual(
      violations,
      [{ token, line: 1 }],
      `self-test: ${token} must be detected exactly once`,
    );
    passed.push(`detect ${token}`);
  }

  assert.deepEqual(
    scanSource("pub fn add(left: u32, right: u32) -> u32 { left + right }"),
    [],
    "self-test: clean code must not be flagged",
  );
  passed.push("clean code");

  const masked = [
    "#[cfg(test)]",
    "mod tests {",
    '    const J: &str = "{\\"a\\": 1}";',
    "    #[test]",
    '    fn reads_vectors() { let _ = std::fs::read("x"); }',
    "}",
    "pub fn clean() {}",
  ].join("\n");
  assert.deepEqual(maskTestRegions(masked).includes("std::fs"), false);
  assert.deepEqual(
    scanSource(masked),
    [],
    "self-test: test code must be masked",
  );
  passed.push("cfg(test) masking with braces in strings");

  assert.deepEqual(
    scanSource("// std::fs is banned here\npub fn clean() {}"),
    [],
    "self-test: comments must not be scanned",
  );
  passed.push("comments are ignored");

  const afterTests = [
    "#[cfg(test)]",
    'mod tests { fn t() { let _ = std::fs::read("x"); } }',
    'pub fn bad() { let _ = std::env::var("X"); }',
  ].join("\n");
  assert.deepEqual(
    scanSource(afterTests),
    [{ token: "std::env", line: 3 }],
    "self-test: production code after a test module must be scanned",
  );
  passed.push("production code after tests");

  const notTest = [
    "#[cfg(not(test))]",
    'mod production { fn f() { let _ = std::fs::read("x"); } }',
  ].join("\n");
  assert.deepEqual(
    scanSource(notTest),
    [{ token: "std::fs", line: 2 }],
    "self-test: cfg(not(test)) must not be masked",
  );
  passed.push("cfg(not(test)) is scanned");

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
  passed.push("banned dependencies");

  assert.throws(
    () => selectPurityPackages({ packages: [] }),
    /missing purity package/,
    "self-test: missing purity package must fail",
  );
  passed.push("missing purity package");

  assert.equal(
    formatViolation({
      crate: "fscp-core",
      path: "src/lib.rs",
      line: 7,
      token: "std::fs",
    }),
    "fscp-core | src/lib.rs:7 | std::fs",
  );
  passed.push("violation format");

  return { passed: passed.length };
}

function runCli(argv) {
  const repoRoot = path.resolve(
    path.dirname(fileURLToPath(import.meta.url)),
    "..",
  );
  const flags = argv.filter((argument) => argument.startsWith("-"));
  const unknown = flags.filter((flag) => flag !== "--self-test");

  if (unknown.length > 0) {
    console.error(`fscp-purity: unknown argument(s): ${unknown.join(", ")}`);
    console.error("usage: node tools/check-fscp-purity.mjs [--self-test]");
    return 2;
  }

  try {
    if (flags.includes("--self-test")) {
      const { passed } = runSelfTest();
      console.log(`fscp-purity self-test: ${passed} cases passed`);
      return 0;
    }

    const { crateCount, fileCount, violations } = checkPurity({ repoRoot });
    if (violations.length > 0) {
      for (const violation of violations) {
        console.error(formatViolation(violation));
      }
      console.error(
        `fscp-purity: ${violations.length} violation(s) in ${crateCount} crates, ${fileCount} files.`,
      );
      return 1;
    }

    console.log(
      `fscp-purity: ${crateCount} crates, ${fileCount} files scanned, 0 violations.`,
    );
    return 0;
  } catch (error) {
    console.error(
      `fscp-purity: ${error instanceof Error ? error.message : String(error)}`,
    );
    return 1;
  }
}

const isMain =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (isMain) {
  process.exit(runCli(process.argv.slice(2)));
}
