#!/usr/bin/env node
// Host test for the JNI wake-subscription slot (`U8-R1`):
//   * compiles `tools/flora_wake_state_host_test.c` together with the pure header
//     `apps/mobile/android/core/ffi/src/main/cpp/flora_wake_state.h` using the host C
//     compiler (`CC`, then gcc / clang / cc);
//   * runs the binary and forwards its output.
//
// It exercises the U8-007 JNI wake invariants (stale/foreign id and failed Rust
// unsubscribe never release a live subscription; a retired state never delivers)
// without an Android runtime or JNI harness.
//
// Usage:
//   node tools/flora_wake_state_host_test.mjs
//   CC=clang node tools/flora_wake_state_host_test.mjs
//
// Exit 0 on pass, 1 on compile/test failure, 2 when no host C compiler is usable.

import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repoRoot = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);
const includeDir = path.join(
  repoRoot,
  "apps/mobile/android/core/ffi/src/main/cpp",
);
const sourcePath = path.join(repoRoot, "tools/flora_wake_state_host_test.c");

if (
  !existsSync(sourcePath) ||
  !existsSync(path.join(includeDir, "flora_wake_state.h"))
) {
  console.error("flora_wake_state_host_test: source or header is missing");
  process.exit(2);
}

const candidates = process.env.CC ? [process.env.CC] : ["gcc", "clang", "cc"];
const workDir = mkdtempSync(path.join(os.tmpdir(), "flora-wake-state-"));
const exeName =
  process.platform === "win32" ? "wake_state_test.exe" : "wake_state_test";
const exePath = path.join(workDir, exeName);
const failures = [];
let compiler = null;

for (const candidate of candidates) {
  const probe = spawnSync(candidate, ["--version"], {
    encoding: "utf8",
    timeout: 15_000,
  });
  if (probe.error || probe.status !== 0) {
    failures.push(
      `${candidate}: ${probe.error?.message ?? `exit ${probe.status}`}`,
    );
    continue;
  }
  const build = spawnSync(
    candidate,
    [
      "-std=c11",
      "-Wall",
      "-Wextra",
      "-Werror",
      "-I",
      includeDir,
      "-o",
      exePath,
      sourcePath,
    ],
    { encoding: "utf8", timeout: 60_000 },
  );
  if (build.error || build.status !== 0) {
    failures.push(
      `${candidate}: ${build.error?.message ?? build.stderr?.trim() ?? build.status}`,
    );
    continue;
  }
  compiler = candidate;
  break;
}

if (compiler === null) {
  rmSync(workDir, { recursive: true, force: true });
  console.error("flora_wake_state_host_test: no usable host C compiler");
  for (const failure of failures) console.error(`  ${failure}`);
  process.exit(2);
}

const run = spawnSync(exePath, [], { encoding: "utf8", timeout: 15_000 });
rmSync(workDir, { recursive: true, force: true });
if (run.stdout) process.stdout.write(run.stdout);
if (run.stderr) process.stderr.write(run.stderr);

if (run.error || run.status !== 0) {
  console.error(
    `flora_wake_state_host_test: failed (${run.error?.message ?? `exit ${run.status}`})`,
  );
  process.exit(1);
}
console.log(`flora_wake_state_host_test: ok (${compiler})`);
