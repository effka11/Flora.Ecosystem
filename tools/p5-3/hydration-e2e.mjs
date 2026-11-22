#!/usr/bin/env node
/**
 * P5-3 browser evidence: hydration adoption, mismatch paths, CSP/Trusted Types,
 * no-JS fallback and startup/INP/TBT for the served route-group artifact.
 *
 * Dev/evidence tooling. Playwright is installed outside the workspace lockfile,
 * next to the baseline vitals adapter (same as the G1 evidence):
 *
 *   npm --prefix tools/baseline/vitals install --no-save --no-package-lock playwright
 *   ./tools/baseline/vitals/node_modules/.bin/playwright install chromium firefox webkit
 *
 * The harness starts two shells itself, both pointing at the artifact the
 * browser actually downloads (wasm-bindgen output, not the raw cargo wasm):
 *
 *   release -> artifacts/p5-3-assets/release      (adopt + production fallback)
 *   strict  -> artifacts/p5-3-assets/strict       (debug build: dev/CI failure)
 *
 * Usage:
 *   cargo build -p social-web-server
 *   node tools/p5-3/hydration-e2e.mjs --out artifacts/p5-3
 *
 * A missing browser is reported as `unavailable`; engines are never substituted.
 * Every number is measured in the run; nothing is copied from an earlier run.
 */

import { execFileSync, spawn } from "node:child_process";
import { createRequire } from "node:module";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, "..", "..");
const requireFromVitals = createRequire(
  path.join(repoRoot, "tools", "baseline", "vitals", "package.json"),
);
const playwright = requireFromVitals("playwright");

const budgets = { startupMs: 300, inpMs: 200, tbtMs: 300 };

function valueOf(flag) {
  const index = process.argv.indexOf(flag);
  return index >= 0 ? process.argv[index + 1] : undefined;
}

function hasFlag(flagName) {
  return process.argv.includes(flagName);
}

function defaultServerBinary() {
  const name =
    process.platform === "win32"
      ? "social-web-server.exe"
      : "social-web-server";
  return path.join(repoRoot, "target", "debug", name);
}

const outDir = path.resolve(
  repoRoot,
  valueOf("--out") ?? path.join("artifacts", "p5-3"),
);
const serverBinary = path.resolve(
  repoRoot,
  valueOf("--server-bin") ?? defaultServerBinary(),
);
const releaseAssets = path.resolve(
  repoRoot,
  valueOf("--assets") ?? path.join("artifacts", "p5-3-assets", "release"),
);
const strictAssets = path.resolve(
  repoRoot,
  valueOf("--strict-assets") ?? path.join("artifacts", "p5-3-assets", "strict"),
);
const includeCrossBrowser = !hasFlag("--chromium-only");

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function gitCommit() {
  try {
    return execFileSync("git", ["rev-parse", "HEAD"], {
      cwd: repoRoot,
      encoding: "utf8",
    }).trim();
  } catch {
    return "unknown";
  }
}

function manifestSummary(assetsDir) {
  const manifest = JSON.parse(
    readFileSync(path.join(assetsDir, "manifest.json"), "utf8"),
  );
  const wasm = manifest.files.find((file) => file.role === "wasm");
  const loader = manifest.files.find((file) => file.role === "loader");
  return { build: manifest.build, entryAbi: manifest.entry_abi, wasm, loader };
}

async function waitForHealth(baseUrl, child) {
  for (let attempt = 0; attempt < 100; attempt += 1) {
    if (child.exitCode !== null) {
      throw new Error(
        `server exited with ${child.exitCode} before becoming ready`,
      );
    }
    try {
      const response = await fetch(`${baseUrl}/health`);
      if (response.ok) return;
    } catch {
      /* not listening yet */
    }
    await sleep(150);
  }
  throw new Error(`server at ${baseUrl} did not become ready`);
}

async function startServer({ port, assetsDir, label }) {
  const child = spawn(serverBinary, [], {
    cwd: repoRoot,
    env: {
      ...process.env,
      SHELL_LISTEN: `127.0.0.1:${port}`,
      SHELL_WASM_ASSETS_DIR: assetsDir,
      SHELL_PUBLIC_ORIGIN: `http://127.0.0.1:${port}`,
    },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let output = "";
  child.stdout.on("data", (chunk) => {
    output += chunk.toString();
  });
  child.stderr.on("data", (chunk) => {
    output += chunk.toString();
  });
  const baseUrl = `http://127.0.0.1:${port}`;
  try {
    await waitForHealth(baseUrl, child);
  } catch (error) {
    child.kill();
    throw new Error(`${label} server failed: ${error.message}\n${output}`);
  }
  return { child, baseUrl, label };
}

const PROBE_SCRIPT = () => {
  const probe = {
    hydratedAt: null,
    longTasks: [],
    events: [],
    violations: [],
  };
  window.__floraProbe = probe;
  new MutationObserver(() => {
    if (
      probe.hydratedAt === null &&
      document.documentElement &&
      document.documentElement.hasAttribute("data-flora-hydrated")
    ) {
      probe.hydratedAt = performance.now();
    }
  }).observe(document, {
    subtree: true,
    attributes: true,
    attributeFilter: ["data-flora-hydrated"],
  });
  try {
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries())
        probe.longTasks.push(entry.duration);
    }).observe({ type: "longtask", buffered: true });
  } catch {
    /* longtask is Chromium-only; reported as absent */
  }
  try {
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries()) {
        probe.events.push({ name: entry.name, duration: entry.duration });
      }
    }).observe({ type: "event", buffered: true, durationThreshold: 16 });
  } catch {
    /* event timing is not available in every engine */
  }
  document.addEventListener("securitypolicyviolation", (event) => {
    probe.violations.push({
      directive: event.violatedDirective,
      blocked: event.blockedURI,
    });
  });
};

async function instrument(page) {
  if (page.__floraInstrumented) return;
  page.__floraInstrumented = true;
  await page.addInitScript(PROBE_SCRIPT);
}

async function delayWasm(page, ms) {
  if (page.__floraWasmDelay) return;
  page.__floraWasmDelay = true;
  await page.route("**/*.wasm", async (route) => {
    await sleep(ms);
    await route.continue();
  });
}

async function hydrateState(page) {
  return page.evaluate(() => {
    const nodes = window.__floraNodes || [];
    const still = nodes.filter((node) => node.isConnected).length;
    return {
      hydrated: document.documentElement.getAttribute("data-flora-hydrated"),
      mismatch: document.documentElement.getAttribute("data-flora-hydration"),
      mains: document.querySelectorAll("main").length,
      h1: document.querySelectorAll("h1").length,
      nodesBefore: nodes.length,
      nodesPreserved: still,
      nodesNow: document.querySelectorAll("[data-flora-id]").length,
      lang: document.documentElement.getAttribute("lang"),
      dir: document.documentElement.getAttribute("dir"),
      theme:
        document
          .querySelector("#flora-main")
          ?.getAttribute("data-flora-theme") ?? null,
      inlineScripts: document.querySelectorAll("script:not([src])").length,
      scripts: Array.from(document.querySelectorAll("script")).map(
        (script) => ({
          src: script.getAttribute("src"),
          integrity: script.getAttribute("integrity"),
          defer: script.hasAttribute("defer"),
        }),
      ),
      styledNodes: document.querySelectorAll("[style]").length,
      trustedTypes: typeof window.trustedTypes,
      trustedTypesEnforced: (() => {
        try {
          const div = document.createElement("div");
          div.innerHTML = "<b>x</b>";
          return false;
        } catch {
          return true;
        }
      })(),
      scriptSrcBlocked: (() => {
        try {
          const script = document.createElement("script");
          script.src = "/not-allowed.js";
          return false;
        } catch {
          return true;
        }
      })(),
      violations: window.__floraProbe ? window.__floraProbe.violations : [],
    };
  });
}

async function snapshotNodes(page) {
  return page.evaluate(() => {
    const nodes = Array.from(document.querySelectorAll("[data-flora-id]"));
    window.__floraNodes = nodes;
    return {
      count: nodes.length,
      ids: nodes.map((node) => node.getAttribute("data-flora-id")),
    };
  });
}

async function waitForHydration(page, timeout = 15000) {
  await page.waitForFunction(
    () => document.documentElement.hasAttribute("data-flora-hydrated"),
    undefined,
    { timeout },
  );
}

async function cspHeader(url) {
  const response = await fetch(url, { headers: { "Accept-Language": "en" } });
  return response.headers.get("content-security-policy") ?? "";
}

async function adoptScenario(page, url, expected) {
  await delayWasm(page, 600);
  await page.goto(url, { waitUntil: "domcontentloaded" });
  await page.waitForSelector("#flora-main", { timeout: 10000 });
  const before = await snapshotNodes(page);
  await waitForHydration(page);
  const state = await hydrateState(page);
  const csp = await cspHeader(url);
  const checks = {
    adoptedMarker: state.hydrated === "adopted",
    noMismatchMarker: state.mismatch === null,
    singleMain: state.mains === 1,
    singleHeading: state.h1 === (expected.h1 ?? 1),
    nodesPreserved:
      state.nodesPreserved === before.count && state.nodesNow === before.count,
    noInlineScript: state.inlineScripts === 0,
    noInlineStyle: state.styledNodes === 0,
    cspHasWasm: csp.includes("'wasm-unsafe-eval'"),
    cspHasTrustedTypes: csp.includes("require-trusted-types-for 'script'"),
    cspHasStyleAttrNone: csp.includes("style-src-attr 'none'"),
    noCspViolations: state.violations.length === 0,
  };
  return {
    url,
    before,
    state,
    csp,
    checks,
    passed: Object.values(checks).every(Boolean),
  };
}

function tamperBody(body, kind) {
  return kind === "id"
    ? body.replace(
        /(<main[^>]*?)data-flora-id="[^"]*"/,
        '$1data-flora-id="tampered"',
      )
    : body.replace(
        /data-flora-view="[0-9a-f]+"/,
        'data-flora-view="deadbeefdeadbeef"',
      );
}

async function productionMismatchScenario(page, url, headers, kind) {
  await page.route(url, async (route) => {
    const response = await route.fetch();
    const body = tamperBody(await response.text(), kind);
    await route.fulfill({ response, body });
  });
  await page.goto(url, { waitUntil: "domcontentloaded", headers });
  await waitForHydration(page);
  const state = await hydrateState(page);
  const checks = {
    mismatchMarker: state.mismatch === "mismatch",
    renderedMarker: state.hydrated === "rendered",
    singleMain: state.mains === 1,
    singleHeading: state.h1 === 1,
    noInlineScript: state.inlineScripts === 0,
    noInlineStyle: state.styledNodes === 0,
    noCspViolations: state.violations.length === 0,
  };
  return {
    url,
    kind,
    state,
    checks,
    passed: Object.values(checks).every(Boolean),
  };
}

async function strictMismatchScenario(page, url, headers, kind) {
  const consoleErrors = [];
  page.on("console", (message) => {
    if (message.type() === "error") consoleErrors.push(message.text());
  });
  await page.route(url, async (route) => {
    const response = await route.fetch();
    const body = tamperBody(await response.text(), kind);
    await route.fulfill({ response, body });
  });
  await delayWasm(page, 400);
  await page.goto(url, { waitUntil: "domcontentloaded", headers });
  await page.waitForSelector("#flora-main", { timeout: 10000 });
  const before = await snapshotNodes(page);
  await waitForHydration(page);
  const state = await hydrateState(page);
  const checks = {
    errorMarker: state.hydrated === "error",
    noMismatchMarker: state.mismatch === null,
    domUntouched:
      state.nodesPreserved === before.count && state.nodesNow === before.count,
    singleMain: state.mains === 1,
    singleHeading: state.h1 === 1,
    entryErrorReported: consoleErrors.some((line) =>
      line.includes("hydration contract mismatch"),
    ),
  };
  return {
    url,
    kind,
    consoleErrors,
    state,
    checks,
    passed: Object.values(checks).every(Boolean),
  };
}

async function noJsScenario(browser, baseUrl, headers) {
  const context = await browser.newContext({
    javaScriptEnabled: false,
    extraHTTPHeaders: headers,
  });
  const page = await context.newPage();
  await page.goto(`${baseUrl}/feed`, { waitUntil: "domcontentloaded" });
  // `javaScriptEnabled: false` disables page scripts; Playwright's own
  // locators and `content()` still read the served document.
  const heading = (await page.locator("h1").first().textContent()) ?? "";
  const nodes = await page.locator("[data-flora-id]").count();
  const content = await page.content();
  await context.close();
  const checks = {
    contentPresent: heading.length > 0 && nodes > 0,
    hydrationAbsent: !content.includes("data-flora-hydrated"),
  };
  return {
    content: { heading, nodes },
    checks,
    passed: Object.values(checks).every(Boolean),
  };
}

async function requestOriginScenario(browser, baseUrl, headers) {
  const context = await browser.newContext({ extraHTTPHeaders: headers });
  const page = await context.newPage();
  const urls = [];
  page.on("request", (request) => urls.push(request.url()));
  await instrument(page);
  await page.goto(`${baseUrl}/feed`, { waitUntil: "load" });
  await waitForHydration(page);
  await sleep(200);
  await context.close();
  const origin = new URL(baseUrl).origin;
  const thirdParty = urls.filter((url) => new URL(url).origin !== origin);
  const checks = { noThirdPartyRequests: thirdParty.length === 0 };
  return {
    requests: urls.length,
    thirdParty,
    checks,
    passed: Object.values(checks).every(Boolean),
  };
}

async function navigationScenario(page, baseUrl) {
  const steps = [];
  await instrument(page);
  await page.goto(`${baseUrl}/feed`, { waitUntil: "domcontentloaded" });
  await waitForHydration(page);
  steps.push({ step: "feed", ...(await hydrateState(page)) });

  await page.click('a[href="/profile/alice"]');
  await page.waitForURL("**/profile/alice");
  await waitForHydration(page);
  steps.push({ step: "profile", ...(await hydrateState(page)) });

  await page.click('a[href="/feed"]');
  await page.waitForURL("**/feed");
  await waitForHydration(page);
  steps.push({ step: "back", ...(await hydrateState(page)) });

  const checks = {
    allAdopted: steps.every((step) => step.hydrated === "adopted"),
    singleMain: steps.every((step) => step.mains === 1),
  };
  return { steps, checks, passed: Object.values(checks).every(Boolean) };
}

async function measure(page, url, headers) {
  await instrument(page);
  const started = Date.now();
  await page.goto(url, { waitUntil: "domcontentloaded", headers });
  await waitForHydration(page);
  const startupMs = await page.evaluate(() => window.__floraProbe.hydratedAt);
  // One pointer and one keyboard interaction after hydration give the event
  // timing samples; INP with n=2 is reported as the maximum and labelled so.
  await page.click("#flora-main");
  await page.keyboard.press("Tab");
  await sleep(1000);
  const metrics = await page.evaluate(() => {
    const probe = window.__floraProbe;
    const tbt = probe.longTasks
      .filter((duration) => duration > 50)
      .reduce((sum, duration) => sum + (duration - 50), 0);
    const durations = probe.events.map((entry) => entry.duration);
    return {
      hydratedAt: probe.hydratedAt,
      longTasks: probe.longTasks,
      tbtMs: Math.round(tbt),
      eventDurations: durations,
      inpMs: durations.length > 0 ? Math.max(...durations) : null,
      violations: probe.violations,
      resources: performance.getEntriesByType("resource").map((entry) => ({
        name: entry.name.split("/").pop(),
        startTime: Math.round(entry.startTime),
        responseEnd: Math.round(entry.responseEnd),
        duration: Math.round(entry.duration),
        transferSize: entry.transferSize,
        encodedBodySize: entry.encodedBodySize,
      })),
    };
  });
  const checks = {
    startup: startupMs <= budgets.startupMs,
    tbt: metrics.tbtMs <= budgets.tbtMs,
    // A null INP means no interaction crossed the 16 ms Event Timing floor,
    // which is within budget; `inpSampled` records whether a sample existed.
    inpWithinBudget: metrics.inpMs === null || metrics.inpMs <= budgets.inpMs,
    noCspViolations: metrics.violations.length === 0,
  };
  return {
    url,
    wallClockMs: Date.now() - started,
    startupMs: Math.round(startupMs),
    ...metrics,
    inpSampled: metrics.inpMs !== null,
    checks,
    passed: Object.values(checks).every(Boolean),
  };
}

async function throttledChromium(page) {
  const session = await page.context().newCDPSession(page);
  await session.send("Network.enable");
  await session.send("Network.emulateNetworkConditions", {
    offline: false,
    latency: 150,
    downloadThroughput: Math.round((1.6 * 1024 * 1024) / 8),
    uploadThroughput: Math.round((750 * 1024) / 8),
  });
  await session.send("Emulation.setCPUThrottlingRate", { rate: 4 });
  return {
    network: "4G (1.6 Mbps down / 750 kbps up / 150 ms RTT)",
    cpu: "4x throttle",
  };
}

function browserLauncher(name) {
  switch (name) {
    case "chromium":
      return playwright.chromium;
    case "firefox":
      return playwright.firefox;
    case "webkit":
      return playwright.webkit;
    default:
      throw new Error(`unknown browser ${name}`);
  }
}

async function runBrowser(name, baseUrl, strictUrl, context) {
  const launcher = browserLauncher(name);
  const result = { browser: name, scenarios: {}, metrics: {} };
  let browser;
  try {
    browser = await launcher.launch({ headless: true });
  } catch (error) {
    result.unavailable = String(error).split("\n")[0];
    return result;
  }
  try {
    const releaseContext = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    const page = await releaseContext.newPage();
    await instrument(page);
    result.scenarios.feed = await adoptScenario(page, `${baseUrl}/feed`, {
      h1: 1,
    });
    result.scenarios.profile = await adoptScenario(
      page,
      `${baseUrl}/profile/alice`,
      { h1: 1 },
    );
    result.scenarios.rules = await adoptScenario(page, `${baseUrl}/rules`, {
      h1: 1,
    });
    result.scenarios.noJs = await noJsScenario(browser, baseUrl, {
      "Accept-Language": "en",
    });
    result.scenarios.thirdParty = await requestOriginScenario(
      browser,
      baseUrl,
      {
        "Accept-Language": "en",
      },
    );
    result.scenarios.navigation = await navigationScenario(page, baseUrl);
    result.scenarios.productionMismatch = await productionMismatchScenario(
      page,
      `${baseUrl}/feed`,
      { "Accept-Language": "en" },
      "signature",
    );
    result.scenarios.productionIdMismatch = await productionMismatchScenario(
      page,
      `${baseUrl}/rules`,
      { "Accept-Language": "en" },
      "id",
    );
    await releaseContext.close();

    const arContext = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "ar" },
    });
    const arPage = await arContext.newPage();
    await instrument(arPage);
    const rtl = await adoptScenario(arPage, `${baseUrl}/rules`, { h1: 1 });
    const ruContext = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "ru" },
    });
    const ruPage = await ruContext.newPage();
    await instrument(ruPage);
    const ru = await adoptScenario(ruPage, `${baseUrl}/feed`, { h1: 1 });
    result.scenarios.locales = { ar: rtl, ru };
    await arContext.close();
    await ruContext.close();

    const strictContext = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    const strictPage = await strictContext.newPage();
    await instrument(strictPage);
    result.scenarios.strictMismatch = await strictMismatchScenario(
      strictPage,
      `${strictUrl}/feed`,
      { "Accept-Language": "en" },
      "signature",
    );
    result.scenarios.strictIdMismatch = await strictMismatchScenario(
      strictPage,
      `${strictUrl}/rules`,
      { "Accept-Language": "en" },
      "id",
    );
    await strictContext.close();

    if (name === "chromium") {
      const ciContext = await browser.newContext({
        extraHTTPHeaders: { "Accept-Language": "en" },
      });
      const ciPage = await ciContext.newPage();
      result.metrics.webCi = {
        profile: { network: "loopback", cpu: "unthrottled" },
        feed: await measure(ciPage, `${baseUrl}/feed`, {
          "Accept-Language": "en",
        }),
        rules: await measure(ciPage, `${baseUrl}/rules`, {
          "Accept-Language": "en",
        }),
      };
      await ciContext.close();

      const lowContext = await browser.newContext({
        extraHTTPHeaders: { "Accept-Language": "en" },
      });
      const lowPage = await lowContext.newPage();
      const lowProfile = await throttledChromium(lowPage);
      result.metrics.webMobileLowEnd = {
        profile: lowProfile,
        // Cold cache: the wasm crosses the throttled network. Warm: the same
        // context re-navigates and the immutable asset comes from cache, which
        // isolates compile/hydrate from transfer.
        feedCold: await measure(lowPage, `${baseUrl}/feed`, {
          "Accept-Language": "en",
        }),
        rulesWarm: await measure(lowPage, `${baseUrl}/rules`, {
          "Accept-Language": "en",
        }),
      };
      await lowContext.close();
    }
    result.commit = context.commit;
  } finally {
    await browser.close();
  }
  return result;
}

async function main() {
  if (!existsSync(serverBinary)) {
    throw new Error(
      `server binary missing: ${serverBinary} (run cargo build -p social-web-server)`,
    );
  }
  mkdirSync(outDir, { recursive: true });
  const commit = gitCommit();
  const release = await startServer({
    port: 18081,
    assetsDir: releaseAssets,
    label: "release",
  });
  const strict = await startServer({
    port: 18082,
    assetsDir: strictAssets,
    label: "strict",
  });
  const browsers = includeCrossBrowser
    ? ["chromium", "firefox", "webkit"]
    : ["chromium"];
  const report = {
    generatedAt: new Date().toISOString(),
    commit,
    playwright: requireFromVitals("playwright/package.json").version,
    budgets,
    artifacts: {
      release: manifestSummary(releaseAssets),
      strict: manifestSummary(strictAssets),
    },
    browsers: {},
  };
  try {
    for (const name of browsers) {
      const result = await runBrowser(name, release.baseUrl, strict.baseUrl, {
        commit,
      });
      report.browsers[name] = result;
      console.log(
        `${name}: ${result.unavailable ? `unavailable (${result.unavailable})` : "completed"}`,
      );
    }
  } finally {
    release.child.kill();
    strict.child.kill();
  }
  const file = path.join(outDir, "e2e.json");
  writeFileSync(file, `${JSON.stringify(report, null, 2)}\n`);
  const lines = [];
  for (const [name, result] of Object.entries(report.browsers)) {
    if (result.unavailable) {
      lines.push(`${name}: unavailable — ${result.unavailable}`);
      continue;
    }
    const scenarios = Object.entries(result.scenarios).flatMap(
      ([key, value]) =>
        key === "locales"
          ? Object.entries(value).map(([locale, scenario]) => [
              `${key}.${locale}`,
              scenario,
            ])
          : [[key, value]],
    );
    for (const [key, scenario] of scenarios) {
      lines.push(`${name} ${key}: ${scenario.passed ? "pass" : "FAIL"}`);
    }
    for (const [profile, metrics] of Object.entries(result.metrics)) {
      for (const [route, value] of Object.entries(metrics)) {
        if (route === "profile") continue;
        lines.push(
          `${name} ${profile} ${route}: startup=${value.startupMs}ms tbt=${value.tbtMs}ms inp=${value.inpMs}ms ${value.passed ? "pass" : "FAIL"}`,
        );
        const wasm = value.resources.find((entry) =>
          entry.name.endsWith(".wasm"),
        );
        if (wasm) {
          lines.push(
            `  wasm: responseEnd=${wasm.responseEnd}ms transfer=${wasm.transferSize}B encoded=${wasm.encodedBodySize}B ${wasm.transferSize === 0 ? "warm" : "cold"}`,
          );
        }
      }
    }
  }
  console.log(lines.join("\n"));
  console.log(`report: ${file}`);
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
