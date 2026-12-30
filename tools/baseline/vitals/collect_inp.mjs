#!/usr/bin/env node
// INP / interaction trace collector (P0-B2 support).
//
// Lighthouse gives TTFB/LCP/TBT/CLS but usually no INP: INP needs real interactions.
// This script drives Chromium through Playwright, performs a scripted interaction
// (click → scroll → Tab), collects PerformanceEventTiming / longtask / LCP entries and
// emits the same vitals contract that run_baseline.mjs --vitals accepts.
//
// Dependencies are opt-in; CI pins Playwright to the apps/web lockfile version (see README):
//   npm --prefix tools/baseline/vitals install --no-save playwright@1.62.1
//   npx --prefix tools/baseline/vitals playwright install chromium
//
// Pure aggregation (INP grouping, TBT sum, median, contract shape) is covered by --self-test
// and runs without a browser.

import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { flagsForProfile } from "./lighthouse_flags.mjs";

const USAGE = `Usage:
  node tools/baseline/vitals/collect_inp.mjs --url <url> --profile <id> --scenario <name> \\
      [--runs 3] [--out <file>] [--commit <sha>] [--timeout 60000]

  node tools/baseline/vitals/collect_inp.mjs --dry-run --profile <id> --scenario <name>
  node tools/baseline/vitals/collect_inp.mjs --self-test

Exit codes: 0 measured, 2 missing precondition/dependency, 1 failure.
`;

// ---------------------------------------------------------------- pure logic

/** INP = p98 of per-interaction worst duration; with few interactions this is the worst one. */
export function inpFromEvents(events) {
  const byInteraction = new Map();
  for (const event of events) {
    if (typeof event.duration !== "number" || !Number.isFinite(event.duration))
      continue;
    const id = event.interactionId ?? 0;
    if (id === 0) continue; // events without interactionId do not contribute to INP
    const current = byInteraction.get(id) ?? 0;
    if (event.duration > current) byInteraction.set(id, event.duration);
  }
  if (byInteraction.size === 0) return null;
  const worst = [...byInteraction.values()].sort((a, b) => a - b);
  const index = Math.min(
    worst.length - 1,
    Math.max(0, Math.ceil(0.98 * worst.length) - 1),
  );
  return Number(worst[index].toFixed(2));
}

/** TBT contribution of long tasks: every task above 50 ms contributes (duration - 50). */
export function tbtFromLongTasks(durations) {
  if (!Array.isArray(durations) || durations.length === 0) return null;
  const total = durations
    .filter(
      (value) =>
        typeof value === "number" && Number.isFinite(value) && value > 50,
    )
    .reduce((acc, value) => acc + (value - 50), 0);
  return Number(total.toFixed(2));
}

export function medianOf(values) {
  const clean = values.filter(
    (value) => typeof value === "number" && Number.isFinite(value),
  );
  if (clean.length === 0) return null;
  const sorted = [...clean].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  const value =
    sorted.length % 2 === 0 ? (sorted[mid - 1] + sorted[mid]) / 2 : sorted[mid];
  return Number(value.toFixed(2));
}

export function buildVitals({
  profile,
  scenario,
  metrics,
  runner,
  url,
  commit,
}) {
  const pick = (key) => {
    const value = medianOf(metrics.map((entry) => entry[key]));
    return value;
  };
  return {
    profile,
    scenario,
    ttfb_ms: pick("ttfb_ms"),
    lcp_ms: pick("lcp_ms"),
    tbt_ms: pick("tbt_ms"),
    inp_ms: pick("inp_ms"),
    cls: pick("cls"),
    runner,
    url: url ?? null,
    commit: commit ?? null,
    source: "playwright-trace",
    runs: metrics.length,
  };
}

// ---------------------------------------------------------------- browser path

const INIT_SCRIPT = `
window.__flora = { lcp: 0, events: [], longtasks: [], cls: 0 };
try {
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) window.__flora.lcp = entry.startTime;
  }).observe({ type: 'largest-contentful-paint', buffered: true });
} catch {}
try {
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) {
      window.__flora.events.push({ name: entry.name, duration: entry.duration, interactionId: entry.interactionId });
    }
  }).observe({ type: 'event', buffered: true, durationThreshold: 16 });
} catch {}
try {
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) window.__flora.longtasks.push(entry.duration);
  }).observe({ type: 'longtask', buffered: true });
} catch {}
try {
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) {
      if (!entry.hadRecentInput) window.__flora.cls += entry.value;
    }
  }).observe({ type: 'layout-shift', buffered: true });
} catch {}
`;

async function collectOnce(chromium, { url, profile, timeout }) {
  const entry = flagsForProfile(profile);
  const mobile = entry.form_factor === "mobile";
  const browser = await chromium.launch({ headless: true });
  try {
    const context = await browser.newContext({
      viewport: mobile
        ? { width: 412, height: 915 }
        : { width: 1350, height: 940 },
      deviceScaleFactor: mobile ? 2.625 : 1,
      isMobile: mobile,
      hasTouch: mobile,
    });
    const page = await context.newPage();
    await page.addInitScript({ content: INIT_SCRIPT });

    const cdp = await context.newCDPSession(page);
    await cdp.send("Network.enable");
    await cdp.send("Network.emulateNetworkConditions", {
      offline: false,
      latency: 150,
      downloadThroughput: Math.round((1600 * 1024) / 8),
      uploadThroughput: Math.round((750 * 1024) / 8),
    });
    await cdp.send("Emulation.setCPUThrottlingRate", {
      rate: entry.cpu_slowdown_multiplier,
    });

    await page.goto(url, { waitUntil: "load", timeout });
    await page.waitForTimeout(1000);

    // Scripted interaction: click a link/button, scroll, then keyboard navigation.
    const clickable = page.locator('a, button, [role="button"]').first();
    if (await clickable.count()) {
      await clickable.click({ timeout: 5000 }).catch(() => {});
    }
    await page.mouse.wheel(0, 400);
    await page.waitForTimeout(300);
    await page.keyboard.press("Tab");
    await page.waitForTimeout(1200);

    const collected = await page.evaluate(() => {
      const nav = performance.getEntriesByType("navigation")[0];
      return {
        ttfb_ms: nav ? nav.responseStart : null,
        lcp_ms: window.__flora.lcp || null,
        events: window.__flora.events,
        longtasks: window.__flora.longtasks,
        cls: window.__flora.cls,
      };
    });

    return {
      ttfb_ms:
        collected.ttfb_ms === null
          ? null
          : Number(collected.ttfb_ms.toFixed(2)),
      lcp_ms:
        collected.lcp_ms === null ? null : Number(collected.lcp_ms.toFixed(2)),
      tbt_ms: tbtFromLongTasks(collected.longtasks),
      inp_ms: inpFromEvents(collected.events),
      cls: Number(collected.cls.toFixed(4)),
      interactions: collected.events.length,
    };
  } finally {
    await browser.close();
  }
}

// ---------------------------------------------------------------- self-test

const EVENTS = [
  { name: "pointerdown", duration: 80, interactionId: 1 },
  { name: "click", duration: 120, interactionId: 1 },
  { name: "pointerdown", duration: 40, interactionId: 2 },
  { name: "keydown", duration: 200, interactionId: 3 },
  { name: "scroll", duration: 300, interactionId: 0 },
  { name: "pointerup", duration: 60, interactionId: 4 },
  { name: "click", duration: 90, interactionId: 5 },
  { name: "pointerup", duration: 55, interactionId: 6 },
  { name: "click", duration: 70, interactionId: 7 },
];

function selfTest() {
  const failures = [];

  // INP: worst duration per interaction, interactionId 0 ignored, p98 of the four... values.
  const worst = inpFromEvents(EVENTS);
  if (worst !== 200) failures.push(`inp worst ${worst} != 200`);

  if (inpFromEvents([{ duration: 100, interactionId: 0 }]) !== null) {
    failures.push("interactionId 0 must not produce INP");
  }
  if (inpFromEvents([]) !== null)
    failures.push("empty events must produce null INP");

  const tbt = tbtFromLongTasks([60, 120, 50, 30, 101]);
  // (60-50) + (120-50) + (101-50) = 10 + 70 + 51 = 131; 50 and 30 do not contribute
  if (tbt !== 131) failures.push(`tbt ${tbt} != 131`);
  if (tbtFromLongTasks([]) !== null)
    failures.push("empty longtasks must produce null TBT");

  if (medianOf([3, 1, 2]) !== 2) failures.push("median odd failed");
  if (medianOf([4, 1, 3, 2]) !== 2.5) failures.push("median even failed");
  if (medianOf([null, undefined]) !== null)
    failures.push("median empty failed");

  const vitals = buildVitals({
    profile: "web-ci",
    scenario: "feed",
    metrics: [
      { ttfb_ms: 200, lcp_ms: 1800, tbt_ms: 100, inp_ms: 120, cls: 0.01 },
      { ttfb_ms: 220, lcp_ms: 1900, tbt_ms: 140, inp_ms: 160, cls: 0.03 },
      { ttfb_ms: 210, lcp_ms: 1850, tbt_ms: 120, inp_ms: 140, cls: 0.02 },
    ],
    runner: "playwright test",
    url: "http://localhost/",
    commit: "abc",
  });
  if (vitals.ttfb_ms !== 210)
    failures.push(`vitals ttfb ${vitals.ttfb_ms} != 210`);
  if (vitals.lcp_ms !== 1850)
    failures.push(`vitals lcp ${vitals.lcp_ms} != 1850`);
  if (vitals.inp_ms !== 140)
    failures.push(`vitals inp ${vitals.inp_ms} != 140`);
  if (vitals.cls !== 0.02) failures.push(`vitals cls ${vitals.cls} != 0.02`);
  if (vitals.source !== "playwright-trace")
    failures.push("vitals source label");
  if (vitals.runs !== 3) failures.push(`vitals runs ${vitals.runs} != 3`);

  const sparse = buildVitals({
    profile: "web-ci",
    scenario: "feed",
    metrics: [
      { ttfb_ms: null, lcp_ms: null, tbt_ms: 0, inp_ms: 10, cls: null },
    ],
    runner: "r",
  });
  if (sparse.ttfb_ms !== null) failures.push("null metric must stay null");
  if (sparse.tbt_ms !== 0) failures.push("zero metric must stay zero");

  if (failures.length > 0) {
    console.error("COLLECT-INP SELF-TEST FAIL");
    for (const failure of failures) console.error(`- ${failure}`);
    process.exitCode = 1;
    return;
  }
  console.log("COLLECT-INP SELF-TEST PASS");
  console.log(JSON.stringify({ inp: worst, tbt, vitals }, null, 2));
}

// ---------------------------------------------------------------- main

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i += 1) {
    const token = argv[i];
    if (!token.startsWith("--")) continue;
    const key = token.slice(2);
    if (["self-test", "dry-run", "help"].includes(key)) {
      args[key] = true;
      continue;
    }
    const value = argv[i + 1];
    if (value === undefined || value.startsWith("--")) {
      args[key] = true;
      continue;
    }
    args[key] = value;
    i += 1;
  }
  return args;
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  if (args.help) {
    process.stdout.write(USAGE);
    return;
  }
  if (args["self-test"]) {
    selfTest();
    return;
  }

  const profile = typeof args.profile === "string" ? args.profile : null;
  const scenario = typeof args.scenario === "string" ? args.scenario : null;
  if (!profile || !scenario) {
    console.error("--profile and --scenario are required");
    process.exit(2);
  }

  if (args["dry-run"]) {
    const payload = {
      profile,
      scenario,
      ttfb_ms: 205,
      lcp_ms: 1880,
      tbt_ms: 130,
      inp_ms: 145,
      cls: 0.015,
      runner: "synthetic (playwright-trace shape)",
      url: null,
      commit: null,
      source: "synthetic",
      runs: 3,
      synthetic: true,
    };
    process.stdout.write(`${JSON.stringify(payload, null, 2)}\n`);
    return;
  }

  if (typeof args.url !== "string") {
    console.error(
      "--url is required (page to drive). Use --self-test or --dry-run without a browser.",
    );
    process.exit(2);
  }

  let chromium;
  try {
    ({ chromium } = await import("playwright"));
  } catch {
    console.error(
      "playwright is not installed. Run:\n" +
        "  npm --prefix tools/baseline/vitals install --no-save playwright@1.62.1\n" +
        "  npx --prefix tools/baseline/vitals playwright install chromium",
    );
    process.exit(2);
  }

  const runs = Number.isFinite(Number(args.runs))
    ? Math.max(1, Number(args.runs))
    : 3;
  const timeout = Number.isFinite(Number(args.timeout))
    ? Number(args.timeout)
    : 60_000;
  const metrics = [];
  for (let i = 0; i < runs; i += 1) {
    const result = await collectOnce(chromium, {
      url: args.url,
      profile,
      timeout,
    });
    metrics.push(result);
    process.stderr.write(`run ${i + 1}/${runs}: ${JSON.stringify(result)}\n`);
  }

  const payload = buildVitals({
    profile,
    scenario,
    metrics,
    runner: "playwright chromium (interaction trace)",
    url: args.url,
    commit: typeof args.commit === "string" ? args.commit : null,
  });

  const json = `${JSON.stringify(payload, null, 2)}\n`;
  if (typeof args.out === "string") {
    const target = path.resolve(args.out);
    await mkdir(path.dirname(target), { recursive: true });
    await writeFile(target, json);
    console.log(`wrote ${args.out}`);
  } else {
    process.stdout.write(json);
  }
}

main().catch((error) => {
  console.error(`collect-inp failed: ${error.message}`);
  process.exitCode = 1;
});
