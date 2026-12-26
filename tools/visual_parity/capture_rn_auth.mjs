#!/usr/bin/env node
// Captures RN auth/reference screens reachable by deep links (login, register,
// complete-profile, upgrade-required, not-found) without changing the signed-in session.

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, "..", "..");
const serial = process.argv[2] ?? "RFCY11L8FDL";
const pkg = "social.flora.mobile";
const deviceSlug = "sm-s931b-360x780";
const baseDir = path.join(repoRoot, "artifacts/visual_parity/baselines/mobile");

const targets = [
  { surface: "login", url: "flora://login" },
  { surface: "register", url: "flora://register" },
  { surface: "complete_profile", url: "flora://complete-profile" },
  { surface: "upgrade_required", url: "flora://upgrade-required" },
  { surface: "not_found", url: "flora://definitely-not-a-route" },
];

function adb(args, { timeout = 15000, binary = false } = {}) {
  const result = spawnSync("adb", ["-s", serial, ...args], {
    encoding: binary ? "buffer" : "utf8",
    timeout,
    maxBuffer: 64 * 1024 * 1024,
    windowsHide: true,
  });
  if (result.error) throw new Error(result.error.message);
  if (result.status !== 0 && !binary) {
    throw new Error(result.stderr?.trim() || `adb failed: ${args.join(" ")}`);
  }
  return result.stdout;
}

function sleepSync(ms) {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
}

function readTexts(xml) {
  const out = [];
  for (const match of xml.matchAll(/(?:text|content-desc)="([^"]+)"/g)) {
    if (match[1]) out.push(match[1]);
  }
  return [...new Set(out)].slice(0, 12);
}

for (const target of targets) {
  try {
    adb([
      "shell",
      "am",
      "start",
      "-W",
      "-a",
      "android.intent.action.VIEW",
      "-d",
      target.url,
      pkg,
    ]);
    sleepSync(1600);
    adb(["shell", "uiautomator", "dump", "/sdcard/flora_auth.xml"], { timeout: 12000 });
    const xml = adb(["exec-out", "cat", "/sdcard/flora_auth.xml"], { timeout: 8000 });
    const png = adb(["exec-out", "screencap", "-p"], { timeout: 15000, binary: true });
    const dir = path.join(baseDir, target.surface, "default", "dark", "ru", "100");
    mkdirSync(dir, { recursive: true });
    const base = path.join(dir, deviceSlug);
    writeFileSync(`${base}.png`, png);
    writeFileSync(`${base}.xml`, xml);
    const sha = createHash("sha256").update(png).digest("hex");
    console.log(
      `${target.surface}: ${png.length} bytes sha256=${sha.slice(0, 12)} texts=${JSON.stringify(readTexts(xml))}`,
    );
  } catch (error) {
    console.log(`${target.surface}: skipped (${error.message})`);
  }
}
