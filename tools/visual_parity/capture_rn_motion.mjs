#!/usr/bin/env node
// Captures short bounded motion recordings from the RN reference app (D8).
// Fixed coordinates keep the capture independent from UIAutomator dumps while recording.

import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, "..", "..");
const serial = process.argv[2] ?? "RFCY11L8FDL";
const pkg = "social.flora.mobile";
const activity = `${pkg}/.MainActivity`;
const deviceSlug = "sm-s931b-360x780";
const motionDir = path.join(repoRoot, "artifacts/visual_parity/motion");
mkdirSync(motionDir, { recursive: true });

const entries = [];

function adb(args, timeout = 15000) {
  const result = spawnSync("adb", ["-s", serial, ...args], {
    encoding: "utf8",
    timeout,
    maxBuffer: 64 * 1024 * 1024,
    windowsHide: true,
  });
  if (result.error) throw new Error(result.error.message);
  if (result.status !== 0) throw new Error(result.stderr?.trim() || `adb failed: ${args.join(" ")}`);
  return result.stdout;
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function sleepSync(ms) {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
}

function tap(x, y) {
  adb(["shell", "input", "tap", String(x), String(y)], 8000);
}

function swipe(x1, y1, x2, y2, duration = 350) {
  adb(
    ["shell", "input", "swipe", String(x1), String(y1), String(x2), String(y2), String(duration)],
    10000,
  );
}

function back() {
  adb(["shell", "input", "keyevent", "4"], 8000);
}

function sha256(buffer) {
  return createHash("sha256").update(buffer).digest("hex");
}

async function record(name, durationSec, actions) {
  const remote = `/sdcard/${name}.mp4`;
  const target = path.join(motionDir, `${name}.mp4`);
  try {
    adb(["shell", "rm", "-f", remote], 6000);
  } catch {
    // Stale recording removal is best effort.
  }
  let child;
  try {
    child = spawn(
      "adb",
      [
        "-s",
        serial,
        "shell",
        "screenrecord",
        "--time-limit",
        String(durationSec),
        "--bit-rate",
        "4000000",
        remote,
      ],
      { windowsHide: true, stdio: "ignore" },
    );
    await sleep(900);
    await actions();
    await sleep(Math.max(500, durationSec * 1000 - 1800));
  } catch (error) {
    entries.push({ name, status: "missing", reason: error.message });
    return;
  } finally {
    try {
      if (child && child.exitCode === null) child.kill();
    } catch {
      // Process already exited.
    }
  }
  await sleep(1200);
  try {
    adb(["pull", remote, target], 25000);
    const size = statSync(target).size;
    if (size < 4096) {
      entries.push({ name, status: "missing", reason: "empty recording" });
      return;
    }
    const buffer = readFileSync(target);
    entries.push({
      name,
      path: path.relative(repoRoot, target).split(path.sep).join("/"),
      durationMs: durationSec * 1000,
      bitrate: 4000000,
      sha256: sha256(buffer),
      bytes: size,
      capturedAt: new Date().toISOString(),
      device: deviceSlug,
      appPackage: pkg,
      status: "captured",
    });
    console.log(`motion: ${name} (${size} bytes)`);
  } catch (error) {
    entries.push({ name, status: "missing", reason: error.message });
  }
}

async function goFeed() {
  adb(["shell", "am", "start", "-W", "-n", activity], 15000);
  await sleep(700);
  tap(108, 2122);
  await sleep(1300);
}

async function main() {
  await goFeed();
  await record("tab_switch", 7, async () => {
    tap(324, 2122);
    await sleep(1100);
    tap(540, 2122);
    await sleep(1100);
    tap(756, 2122);
    await sleep(1100);
    tap(972, 2122);
    await sleep(1100);
    tap(108, 2122);
  });

  await goFeed();
  tap(112, 215);
  await sleep(800);
  tap(421, 980);
  await sleep(1300);
  await record("settings_pager", 6, async () => {
    swipe(950, 1300, 150, 1300, 350);
    await sleep(1300);
    swipe(950, 1300, 150, 1300, 350);
  });

  await goFeed();
  tap(540, 2122);
  await sleep(1300);
  await record("chat_open", 5, async () => {
    tap(540, 560);
    await sleep(1600);
    back();
  });

  await goFeed();
  writeFileSync(
    path.join(motionDir, "manifest.json"),
    `${JSON.stringify(
      {
        version: 1,
        kind: "rn_reference_motion",
        generatedAt: new Date().toISOString(),
        device: { serial, profile: deviceSlug },
        app: { package: pkg, versionName: "0.16.0-alpha", versionCode: 900014 },
        entries,
      },
      null,
      2,
    )}\n`,
  );
  for (const entry of entries) {
    console.log(`${entry.name}: ${entry.status}${entry.reason ? ` (${entry.reason})` : ""}`);
  }
  if (entries.every((entry) => entry.status !== "captured")) process.exitCode = 1;
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
