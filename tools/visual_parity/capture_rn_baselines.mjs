#!/usr/bin/env node
// Captures RN reference screenshots, UI hierarchies and short motion recordings
// from the installed release build before Expo is removed from Android (D7/D8).
// Every adb call is bounded by a spawnSync timeout so a stuck device cannot hang CI or an agent.

import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, "..", "..");

const cli = parseArgs(process.argv.slice(2));
const serial = cli.serial ?? "RFCY11L8FDL";
const pkg = cli.package ?? "social.flora.mobile";
const activity = cli.activity ?? `${pkg}/.MainActivity`;
const baselinesDir = path.resolve(
  repoRoot,
  cli.baselines ?? "artifacts/visual_parity/baselines",
);
const motionDir = path.resolve(
  repoRoot,
  cli.motion ?? "artifacts/visual_parity/motion",
);
const defaultTheme = cli.theme ?? "dark";
const deviceSlug = cli.device ?? "sm-s931b-360x780";
const screenshotDir = path.join(baselinesDir, "mobile");
const entries = [];
const motionEntries = [];
const missing = [];

function parseArgs(argv) {
  const result = {};
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    if (!arg.startsWith("--")) continue;
    const key = arg.slice(2);
    const next = argv[index + 1];
    if (next === undefined || next.startsWith("--")) result[key] = true;
    else {
      result[key] = next;
      index += 1;
    }
  }
  return result;
}

function adb(args, { timeout = 15000, binary = false } = {}) {
  const result = spawnSync("adb", ["-s", serial, ...args], {
    encoding: binary ? "buffer" : "utf8",
    timeout,
    maxBuffer: 128 * 1024 * 1024,
    windowsHide: true,
  });
  if (result.error) throw new Error(`adb ${args.join(" ")}: ${result.error.message}`);
  if (result.status !== 0) {
    const stderr = binary ? result.stderr?.toString("utf8") : result.stderr;
    throw new Error(`adb ${args.join(" ")} failed: ${stderr?.trim()}`);
  }
  return result.stdout;
}

function shell(command, options = {}) {
  return adb(["shell", ...command], options);
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function sleepSync(ms) {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
}

function decodeXml(value) {
  return value
    .replaceAll("&#10;", "\n")
    .replaceAll("&quot;", '"')
    .replaceAll("&apos;", "'")
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&amp;", "&");
}

function parseNodes(xml) {
  const nodes = [];
  for (const match of xml.matchAll(/<node\b([^>]*?)\/?>/g)) {
    const attrs = {};
    for (const attr of match[1].matchAll(/([\w:-]+)="([^"]*)"/g)) {
      attrs[attr[1]] = decodeXml(attr[2]);
    }
    const bounds = /\[(\d+),(\d+)\]\[(\d+),(\d+)\]/.exec(attrs.bounds ?? "");
    if (!bounds) continue;
    nodes.push({
      text: attrs.text ?? "",
      desc: attrs["content-desc"] ?? "",
      id: attrs["resource-id"] ?? "",
      clickable: attrs.clickable === "true",
      x1: Number(bounds[1]),
      y1: Number(bounds[2]),
      x2: Number(bounds[3]),
      y2: Number(bounds[4]),
      label: `${attrs.text ?? ""} ${attrs["content-desc"] ?? ""}`.trim(),
    });
  }
  return nodes;
}

function dumpUi({ retries = 3 } = {}) {
  let lastError = null;
  for (let attempt = 0; attempt < retries; attempt += 1) {
    try {
      shell(["uiautomator", "dump", "/sdcard/flora_ui.xml"], { timeout: 12000 });
      const xml = adb(["exec-out", "cat", "/sdcard/flora_ui.xml"], { timeout: 8000 });
      return { xml, nodes: parseNodes(xml) };
    } catch (error) {
      lastError = error;
      sleepSync(350);
    }
  }
  throw lastError ?? new Error("uiautomator dump failed");
}

function center(node) {
  return {
    x: Math.round((node.x1 + node.x2) / 2),
    y: Math.round((node.y1 + node.y2) / 2),
  };
}

function tapPoint(x, y) {
  shell(["input", "tap", String(Math.round(x)), String(Math.round(y))], { timeout: 8000 });
}

function swipe(x1, y1, x2, y2, durationMs = 300) {
  shell(
    [
      "input",
      "swipe",
      String(Math.round(x1)),
      String(Math.round(y1)),
      String(Math.round(x2)),
      String(Math.round(y2)),
      String(durationMs),
    ],
    { timeout: 10000 },
  );
}

function back() {
  shell(["input", "keyevent", "4"], { timeout: 8000 });
}

function matchesLabel(node, needle) {
  return node.text === needle || node.desc === needle;
}

function includesLabel(node, needle) {
  return node.label.includes(needle);
}

function findNode(nodes, predicate, { preferClickable = true } = {}) {
  const matches = nodes.filter(predicate);
  if (matches.length === 0) return null;
  return (
    matches.find((node) => node.clickable) ??
    (preferClickable ? matches[matches.length - 1] : matches[0])
  );
}

async function tapLabel(label, { waitMs = 1000, timeoutAttempts = 2 } = {}) {
  for (let attempt = 0; attempt < timeoutAttempts; attempt += 1) {
    const { nodes } = dumpUi();
    const node = findNode(nodes, (item) => matchesLabel(item, label));
    if (node) {
      const point = center(node);
      tapPoint(point.x, point.y);
      await sleep(waitMs);
      return true;
    }
    await sleep(400);
  }
  return false;
}

async function tapContains(needle, options = {}) {
  const { waitMs = 1000 } = options;
  const { nodes } = dumpUi();
  const node = findNode(nodes, (item) => includesLabel(item, needle));
  if (!node) return false;
  const point = center(node);
  tapPoint(point.x, point.y);
  await sleep(waitMs);
  return true;
}

async function tapTab(label) {
  const { nodes } = dumpUi();
  const node = findNode(
    nodes,
    (item) => item.desc === label && item.y1 > 1900 && item.y2 > 2000,
    { preferClickable: false },
  );
  if (!node) return false;
  const point = center(node);
  tapPoint(point.x, point.y);
  await sleep(1300);
  return true;
}

async function goFeed() {
  for (let attempt = 0; attempt < 4; attempt += 1) {
    try {
      const { nodes } = dumpUi();
      const tab = nodes.find(
        (node) => node.desc === "Лента" && node.y1 > 1900,
      );
      const menu = nodes.find(
        (node) => node.desc === "Меню" && node.x1 < 250 && node.y1 < 400,
      );
      if (tab && menu) {
        await closeMenu();
        return;
      }
    } catch {
      // Fall through to back navigation.
    }
    back();
    await sleep(900);
  }
  shell(["am", "start", "-W", "-n", activity], { timeout: 15000 });
  await sleep(1800);
}

function menuIsOpen(nodes) {
  return nodes.some(
    (node) =>
      (node.text === "Настройки" || node.desc === "Настройки") &&
      node.x1 < 400 &&
      node.y1 > 800 &&
      node.y1 < 1200,
  );
}

async function closeMenu() {
  const { nodes } = dumpUi();
  if (!menuIsOpen(nodes)) return;
  tapPoint(1040, 400);
  await sleep(700);
}

async function openMenu() {
  let { nodes } = dumpUi();
  if (menuIsOpen(nodes)) return true;
  const button = nodes.find(
    (node) => node.desc === "Меню" && node.x1 < 250 && node.y1 < 400,
  );
  if (!button) return false;
  const point = center(button);
  tapPoint(point.x, point.y);
  await sleep(900);
  nodes = dumpUi().nodes;
  return menuIsOpen(nodes);
}

function sha256(buffer) {
  return createHash("sha256").update(buffer).digest("hex");
}

async function capture(surface, state, { fontScale = "100", theme = defaultTheme, locale = "ru" } = {}) {
  try {
    const { xml } = dumpUi();
    const png = adb(["exec-out", "screencap", "-p"], { timeout: 15000, binary: true });
    if (!Buffer.isBuffer(png) || png.length < 1000) {
      throw new Error("screencap returned an empty image");
    }
    const dir = path.join(screenshotDir, surface, state, theme, locale, fontScale);
    mkdirSync(dir, { recursive: true });
    const base = path.join(dir, deviceSlug);
    writeFileSync(`${base}.png`, png);
    writeFileSync(`${base}.xml`, xml);
    entries.push({
      surface,
      state,
      theme,
      locale,
      fontScale: Number(fontScale),
      device: deviceSlug,
      path: `${path.relative(repoRoot, `${base}.png`).split(path.sep).join("/")}`,
      uiXml: `${path.relative(repoRoot, `${base}.xml`).split(path.sep).join("/")}`,
      sha256: sha256(png),
      bytes: png.length,
      masks: [
        { name: "status_bar", rect: [0, 0, 1080, 96], reason: "system status bar" },
        { name: "navigation_bar", rect: [0, 2196, 1080, 2340], reason: "system gesture/navigation bar" },
        {
          name: "dynamic_content",
          rect: null,
          reason: "avatars, covers, media thumbnails, timestamps, counters (declared masks in visual_parity.md)",
        },
      ],
      notes: "",
    });
    console.log(`capture: ${surface}/${state} (${png.length} bytes)`);
  } catch (error) {
    missing.push({ surface, state, reason: error.message });
    console.log(`capture skipped: ${surface}/${state}: ${error.message}`);
  }
}

async function tapFirstContentRow() {
  const { nodes } = dumpUi();
  const candidates = nodes.filter(
    (node) =>
      node.x1 < 400 &&
      node.x2 > 700 &&
      node.y1 > 350 &&
      node.y2 < 1950 &&
      node.y2 - node.y1 > 90 &&
      node.label.length > 0 &&
      !["Лента", "Музыка", "Сообщения", "Уведомления", "Профиль"].includes(node.label),
  );
  const target = candidates.find((node) => node.clickable) ?? candidates[0];
  if (!target) return false;
  const point = center(target);
  tapPoint(point.x, point.y);
  await sleep(1600);
  return true;
}

function themeLabelFor(theme) {
  if (theme === "light") return "Светлая";
  if (theme === "flora") return "Flora (старая)";
  return "Тёмная";
}

async function selectSettingSection(label) {
  for (let attempt = 0; attempt < 5; attempt += 1) {
    const { nodes } = dumpUi();
    const node = nodes.find(
      (item) =>
        matchesLabel(item, label) &&
        item.y1 < 520 &&
        item.y1 > 200,
    );
    if (node) {
      const point = center(node);
      tapPoint(point.x, point.y);
      await sleep(1200);
      return true;
    }
    swipe(950, 350, 120, 350, 400);
    await sleep(800);
  }
  return false;
}

async function selectTheme(label) {
  const { nodes } = dumpUi();
  const node = findNode(nodes, (item) => includesLabel(item, label), {
    preferClickable: false,
  });
  if (!node) return false;
  const point = center(node);
  tapPoint(point.x, point.y);
  await sleep(1400);
  return true;
}

function runScreenRecord(name, durationSec, actions) {
  return new Promise((resolve) => {
    const remote = `/sdcard/${name}.mp4`;
    try {
      shell(["rm", "-f", remote], { timeout: 6000 });
    } catch {
      // Ignore stale file removal errors.
    }
    const child = spawn(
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
    let finished = false;
    const finish = (reason) => {
      if (finished) return;
      finished = true;
      clearTimeout(timer);
      try {
        if (child.exitCode === null) child.kill();
      } catch {
        // Process already gone.
      }
      setTimeout(() => {
        try {
          const target = path.join(motionDir, `${name}.mp4`);
          mkdirSync(motionDir, { recursive: true });
          adb(["pull", remote, target], { timeout: 20000 });
          const size = existsSync(target) ? statSync(target).size : 0;
          if (size < 4096) {
            motionEntries.push({ name, status: "missing", reason: reason ?? "empty recording" });
            resolve();
            return;
          }
          const buffer = readFileSync(target);
          motionEntries.push({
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
          motionEntries.push({ name, status: "missing", reason: error.message });
        }
        resolve();
      }, 500);
    };
    const timer = setTimeout(() => finish("screenrecord timeout"), (durationSec + 8) * 1000);
    (async () => {
      try {
        await sleep(900);
        await actions();
      } catch (error) {
        finish(error.message);
        return;
      }
      await sleep(durationSec * 1000);
      finish();
    })();
  });
}

async function main() {
  mkdirSync(baselinesDir, { recursive: true });
  mkdirSync(motionDir, { recursive: true });
  for (const stale of ["_rn_probe.png", "_probe_current.png"]) {
    const target = path.join(baselinesDir, stale);
    if (existsSync(target)) rmSync(target);
  }

  const fontBefore = shell(["settings", "get", "system", "font_scale"], { timeout: 8000 }).trim();
  const localeRaw =
    shell(["getprop", "persist.sys.locale"], { timeout: 8000 }).trim() ||
    shell(["getprop", "ro.product.locale"], { timeout: 8000 }).trim();
  const locale = localeRaw.toLowerCase().startsWith("ar")
    ? "ar"
    : localeRaw.toLowerCase().startsWith("en")
      ? "en"
      : "ru";
  const versionDump = shell(["dumpsys", "package", pkg], { timeout: 10000 });
  const versionCode = /versionCode=(\d+)/.exec(versionDump)?.[1] ?? "";
  const versionName = /versionName=([^\s]+)/.exec(versionDump)?.[1] ?? "";
  const themeBefore = defaultTheme;

  shell(["am", "start", "-W", "-n", activity], { timeout: 15000 });
  await sleep(2200);
  await goFeed();
  await sleep(800);

  await capture("feed", "default", { theme: themeBefore, locale });
  swipe(540, 1500, 540, 450, 350);
  await sleep(1000);
  await capture("feed", "scrolled", { theme: themeBefore, locale });

  await goFeed();
  if (await tapContains("Создать пост", { waitMs: 1300 })) {
    await capture("feed_compose", "default", { theme: themeBefore, locale });
    back();
    await sleep(800);
  } else {
    missing.push({ surface: "feed_compose", state: "default", reason: "button not found" });
  }

  await goFeed();
  try {
    const { nodes } = dumpUi();
    const media = nodes.find(
      (node) =>
        node.clickable &&
        node.label === "" &&
        node.x2 - node.x1 > 300 &&
        node.y2 - node.y1 > 200 &&
        node.y1 > 300 &&
        node.y2 < 1900,
    );
    if (media) {
      const point = center(media);
      tapPoint(point.x, point.y);
      await sleep(1200);
      const after = dumpUi().nodes;
      if (after.some((node) => includesLabel(node, "Закрыть фото") || includesLabel(node, "Lightbox"))) {
        await capture("feed", "lightbox", { theme: themeBefore, locale });
        back();
        await sleep(800);
      } else {
        back();
        await sleep(600);
      }
    }
  } catch (error) {
    missing.push({ surface: "feed", state: "lightbox", reason: error.message });
  }

  await goFeed();
  if (await openMenu()) {
    await capture("feed", "drawer_open", { theme: themeBefore, locale });
    if (await tapLabel("Люди", { waitMs: 1400 })) {
      await capture("people", "default", { theme: themeBefore, locale });
      await goFeed();
    } else {
      missing.push({ surface: "people", state: "default", reason: "menu item not found" });
      await goFeed();
    }
  } else {
    missing.push({ surface: "people", state: "default", reason: "menu did not open" });
  }

  if (await openMenu()) {
    if (await tapLabel("Сообщества", { waitMs: 1400 })) {
      await capture("communities", "default", { theme: themeBefore, locale });
      if (await tapFirstContentRow()) {
        await capture("community", "default", { theme: themeBefore, locale });
        const { nodes } = dumpUi();
        const settingsEntry = findNode(
          nodes,
          (node) => includesLabel(node, "Настройки сообщества") || node.label === "Настройки",
        );
        if (settingsEntry) {
          const point = center(settingsEntry);
          tapPoint(point.x, point.y);
          await sleep(1300);
          await capture("community_settings", "default", { theme: themeBefore, locale });
          back();
          await sleep(800);
        } else {
          missing.push({
            surface: "community_settings",
            state: "default",
            reason: "settings entry not found",
          });
        }
        back();
        await sleep(800);
      } else {
        missing.push({ surface: "community", state: "default", reason: "community row not found" });
      }
    } else {
      missing.push({ surface: "communities", state: "default", reason: "menu item not found" });
    }
    await goFeed();
  }

  if (await openMenu()) {
    if (await tapContains("Помощь проекту", { waitMs: 1400 }) || (await tapLabel("Contribute", { waitMs: 1400 }))) {
      await capture("contribute", "default", { theme: themeBefore, locale });
      await goFeed();
    } else {
      missing.push({ surface: "contribute", state: "default", reason: "menu item not found" });
      await goFeed();
    }
  }

  if (await openMenu()) {
    if (await tapLabel("Настройки", { waitMs: 1500 })) {
      await capture("settings_account", "default", { theme: themeBefore, locale });
      const sections = [
        ["privacy", "Приватность"],
        ["security", "Безопасность"],
        ["notifications", "Уведомления"],
        ["updates", "Обновления"],
        ["feed", "Лента"],
        ["customization", "Кастомизация"],
      ];
      for (const [id, label] of sections) {
        const found = await selectSettingSection(label);
        if (!found) {
          missing.push({ surface: `settings_${id}`, state: "default", reason: "chip not found" });
          continue;
        }
        await capture(`settings_${id}`, "default", { theme: themeBefore, locale });
        if (id === "customization") {
          if (await selectTheme(themeLabelFor("light"))) {
            await capture("settings_customization", "light", { theme: "light", locale });
            if (await selectTheme(themeLabelFor("dark"))) {
              await capture("settings_customization", "dark_restored", { theme: "dark", locale });
            }
          } else {
            missing.push({
              surface: "settings_customization",
              state: "light",
              reason: "light theme option not found",
            });
          }
        }
      }
      await goFeed();
    } else {
      missing.push({ surface: "settings", state: "default", reason: "menu item not found" });
      await goFeed();
    }
  }

  for (const [tab, surface] of [
    ["Музыка", "music"],
    ["Сообщения", "messages"],
    ["Уведомления", "notifications"],
    ["Профиль", "profile"],
  ]) {
    await goFeed();
    if (!(await tapTab(tab))) {
      missing.push({ surface, state: "default", reason: `tab ${tab} not found` });
      continue;
    }
    await capture(surface, "default", { theme: themeBefore, locale });
    if (surface === "music") {
      if (await tapFirstContentRow()) {
        await capture("music_genre", "default", { theme: themeBefore, locale });
        back();
        await sleep(900);
      } else {
        missing.push({ surface: "music_genre", state: "default", reason: "card not found" });
      }
    }
    if (surface === "messages") {
      if (await tapFirstContentRow()) {
        await capture("messages_thread", "default", { theme: themeBefore, locale });
        back();
        await sleep(900);
      } else {
        missing.push({ surface: "messages_thread", state: "default", reason: "chat row not found" });
      }
    }
  }

  await goFeed();
  try {
    const { nodes } = dumpUi();
    const author = findNode(
      nodes,
      (node) => node.desc.includes(", @") && node.y1 > 300 && node.y1 < 1900,
    );
    if (author) {
      const point = center(author);
      tapPoint(point.x, point.y);
      await sleep(1400);
      await capture("profile_username", "default", { theme: themeBefore, locale });
      await goFeed();
    } else {
      missing.push({ surface: "profile_username", state: "default", reason: "author link not found" });
    }
  } catch (error) {
    missing.push({ surface: "profile_username", state: "default", reason: error.message });
  }

  try {
    shell(["settings", "put", "system", "font_scale", "2.0"], { timeout: 8000 });
    await sleep(1500);
    await goFeed();
    await capture("feed", "default", { theme: themeBefore, locale, fontScale: "200" });
  } catch (error) {
    missing.push({ surface: "feed", state: "font_200", reason: error.message });
  } finally {
    try {
      shell(["settings", "put", "system", "font_scale", fontBefore || "1.0"], {
        timeout: 8000,
      });
    } catch {
      // Restore best effort; reported below.
    }
    await sleep(1000);
  }

  // Motion recordings (bounded screenrecord; failures are recorded, never retried in a loop).
  await goFeed();
  await runScreenRecord("tab_switch", 7, async () => {
    for (const tab of ["Музыка", "Сообщения", "Уведомления", "Профиль", "Лента"]) {
      await tapTab(tab);
    }
  });

  await goFeed();
  await openMenu();
  if (await tapLabel("Настройки", { waitMs: 1500 })) {
    await runScreenRecord("settings_pager", 6, async () => {
      swipe(950, 1300, 150, 1300, 350);
      await sleep(1300);
      swipe(950, 1300, 150, 1300, 350);
    });
    await goFeed();
  }

  await goFeed();
  await tapTab("Сообщения");
  await runScreenRecord("chat_open", 5, async () => {
    await tapFirstContentRow();
    await sleep(1400);
    back();
  });

  await goFeed();
  await sleep(500);
  writeManifest(versionCode, versionName, locale, themeBefore, fontBefore || "1.0");
  console.log(
    `done: ${entries.length} screenshot(s), ${motionEntries.length} motion entry(ies), ${missing.length} missing`,
  );
  for (const item of missing) {
    console.log(`missing: ${item.surface}/${item.state}: ${item.reason}`);
  }
}

function writeManifest(versionCode, versionName, locale, theme, fontBefore) {
  const baselineManifest = {
    version: 1,
    kind: "rn_reference_baselines",
    generatedAt: new Date().toISOString(),
    device: {
      serial,
      model: "SM-S931B",
      profile: deviceSlug,
      resolutionPx: [1080, 2340],
      resolutionDp: [360, 780],
      densityDpi: 480,
    },
    app: {
      package: pkg,
      activity,
      versionName,
      versionCode: Number(versionCode) || versionCode,
      build: "release",
    },
    environment: {
      locale,
      theme,
      fontScaleBefore: fontBefore,
      note: "RN reference captured before Expo removal (P0-2 D7/D8).",
    },
    maskPolicy: {
      static: ["status_bar", "navigation_bar", "keyboard"],
      dynamic: [
        "avatars",
        "covers",
        "media thumbnails",
        "timestamps",
        "counters",
        "usernames/display names when server-driven",
      ],
      note: "Pixel diff outside declared masks must be zero; text AA threshold is fixed in documents/design/visual_parity.md.",
    },
    entries: entries.sort((a, b) => a.path.localeCompare(b.path)),
    missing: missing.sort((a, b) =>
      `${a.surface}/${a.state}`.localeCompare(`${b.surface}/${b.state}`),
    ),
  };
  writeFileSync(
    path.join(baselinesDir, "manifest.json"),
    `${JSON.stringify(baselineManifest, null, 2)}\n`,
  );
  const motionManifest = {
    version: 1,
    kind: "rn_reference_motion",
    generatedAt: new Date().toISOString(),
    device: { serial, profile: deviceSlug },
    app: { package: pkg, versionName, versionCode: Number(versionCode) || versionCode },
    entries: motionEntries,
  };
  writeFileSync(
    path.join(motionDir, "manifest.json"),
    `${JSON.stringify(motionManifest, null, 2)}\n`,
  );
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
