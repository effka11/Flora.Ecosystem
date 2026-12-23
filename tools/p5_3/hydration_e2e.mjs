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
 *   node tools/p5_3/hydration_e2e.mjs --out artifacts/p5-3
 *   node tools/p5_3/hydration_e2e.mjs --out artifacts/p5-3 --g2-smoke
 *
 * `--g2-smoke` adds the evidence-only G2 pre-flight (200%/320 px reflow,
 * reduced motion, focus, hydrated axe, hydration XSS). Those scenarios report
 * observations only: no pass/fail budget, no G2 declaration, no sign-off.
 *
 * A missing browser is reported as `unavailable`; engines are never substituted.
 * Every number is measured in the run; nothing is copied from an earlier run.
 *
 * Metric provenance is explicit: `longTaskSupported`/`eventTimingSupported`
 * record whether the engine implements the observers (`PerformanceObserver
 * .supportedEntryTypes`), `tbtMs` stays `null` when long tasks are not
 * observable, and `inpStatus` distinguishes `not-supported`, `measured` and
 * `no-events-above-floor` (a `null` INP never means "not measured").
 */

import { execFileSync, spawn } from "node:child_process";
import { createRequire } from "node:module";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer as createHttpServer } from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, "..", "..");
const requireFromVitals = createRequire(
  path.join(repoRoot, "tools", "baseline", "vitals", "package.json"),
);
const playwright = requireFromVitals("playwright");

const budgets = { startupMs: 300, inpMs: 200, tbtMs: 300 };
// Seeded dev session for the authenticated `/notifications` adoption case.
const DEV_SESSION_ID = "p6-1d-session";
const DEV_ACCESS_TOKEN = "p6-1d-access";
// The csrf cookie is included so the shell never answers `Set-Cookie`: a jar
// cookie would make the browser compose its own Cookie header and drop the
// injected session, which the live `/api/events` and `/api/notifications`
// requests cannot recover from.
const SESSION_HEADER = `__Host-flora_refresh=${DEV_SESSION_ID}; __Host-flora_csrf=hydration-csrf`;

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
// Evidence-only G2 pre-flight, opt-in: it records observations on the pilot,
// never a gate result. Axe is loaded lazily so the default run keeps its only
// dependency (Playwright).
const g2Smoke = hasFlag("--g2-smoke");
const axeSource = g2Smoke ? loadAxeSource() : null;

// The authenticated `/notifications` page reads the inbox upstream, so the
// evidence servers get a closed-contract stub instead of an unmounted route.
let notificationsStubOrigin = null;

async function startNotificationsStub() {
  const items = [
    {
      notificationUuid: "44444444-4444-4444-8444-444444444444",
      type: "like",
      category: "social",
      text: "Alice liked your post",
      createdAt: "2026-11-24T10:00:00.000Z",
      isRead: false,
      postUuid: null,
      commentUuid: null,
    },
  ];
  const streams = new Set();
  const server = createHttpServer((request, response) => {
    const url = new URL(request.url, "http://stub");
    if (url.pathname === "/api/auth/notifications") {
      response.writeHead(200, { "content-type": "application/json" });
      response.end(JSON.stringify(items));
      return;
    }
    if (url.pathname === "/api/auth/notifications/unread-count") {
      response.writeHead(200, { "content-type": "application/json" });
      response.end(JSON.stringify({ unreadCount: 1 }));
      return;
    }
    if (url.pathname === "/api/auth/signals/stream") {
      response.writeHead(200, {
        "content-type": "text/event-stream",
        "cache-control": "no-cache",
        connection: "keep-alive",
      });
      response.write(
        `event: connected\ndata: ${JSON.stringify({ connectionId: "stub" })}\n\n`,
      );
      streams.add(response);
      request.on("close", () => streams.delete(response));
      return;
    }
    response.writeHead(404, { "content-type": "application/json" });
    response.end(JSON.stringify({ error: "stub" }));
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  notificationsStubOrigin = `http://127.0.0.1:${server.address().port}`;
  return server;
}

function loadAxeSource() {
  try {
    return readFileSync(
      requireFromVitals.resolve("axe-core/axe.min.js"),
      "utf8",
    );
  } catch {
    return null;
  }
}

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
      // Seeded session for the authenticated `/notifications` page.
      SHELL_DEV_SESSION_ID: DEV_SESSION_ID,
      SHELL_DEV_ACCESS_TOKEN: DEV_ACCESS_TOKEN,
      // The inbox page reads the notification upstream; without it the page is
      // not mounted and the scenario would only see a 404.
      FLORA_API_INTERNAL_BASE: notificationsStubOrigin ?? "http://127.0.0.1:9",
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
    longTaskSupported: false,
    events: [],
    eventTimingSupported: false,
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
  const entrySupported = (type) =>
    Array.isArray(PerformanceObserver.supportedEntryTypes) &&
    PerformanceObserver.supportedEntryTypes.includes(type);
  probe.longTaskSupported = entrySupported("longtask");
  if (probe.longTaskSupported) {
    try {
      new PerformanceObserver((list) => {
        for (const entry of list.getEntries())
          probe.longTasks.push(entry.duration);
      }).observe({ type: "longtask", buffered: true });
    } catch {
      probe.longTaskSupported = false;
    }
  }
  probe.eventTimingSupported = entrySupported("event");
  if (probe.eventTimingSupported) {
    try {
      new PerformanceObserver((list) => {
        for (const entry of list.getEntries()) {
          probe.events.push({ name: entry.name, duration: entry.duration });
        }
      }).observe({ type: "event", buffered: true, durationThreshold: 16 });
    } catch {
      probe.eventTimingSupported = false;
    }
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
    cspHasTrustedTypesPolicy: csp.includes("trusted-types flora-router"),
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
  await page.waitForSelector('html[data-flora-route="profile:alice"]', {
    timeout: 10000,
  });
  steps.push({ step: "profile", ...(await hydrateState(page)) });

  await page.click('a[href="/feed"]');
  await page.waitForURL("**/feed");
  await page.waitForSelector('html[data-flora-route="feed:1"]', {
    timeout: 10000,
  });
  steps.push({ step: "back", ...(await hydrateState(page)) });

  // The primary navigation gained `/people`; a click must go through the same
  // router path (fetch, parse, swap main, hydrate the new root).
  await page.click('header a[href="/people"]');
  await page.waitForURL("**/people");
  await page.waitForSelector('html[data-flora-route="people"]', {
    timeout: 10000,
  });
  steps.push({ step: "people", ...(await hydrateState(page)) });

  const checks = {
    allAdopted: steps.every((step) => step.hydrated === "adopted"),
    singleMain: steps.every((step) => step.mains === 1),
  };
  return { steps, checks, passed: Object.values(checks).every(Boolean) };
}

async function notificationsScenario(browser, baseUrl) {
  // `/notifications` is the authenticated Tier 1 route and is SSR-only: its
  // rows are per-user data from the inbox upstream, so the page carries no
  // hydration payload and links the live-refresh script instead of the wasm
  // loader. The seeded session is injected through `extraHTTPHeaders` because
  // WebKit refuses a Secure host-only cookie on an http test origin; the same
  // header reaches the page, the live EventSource and the refresh fetch.
  const context = await browser.newContext({
    extraHTTPHeaders: {
      "Accept-Language": "en",
      cookie: SESSION_HEADER,
    },
  });
  const page = await context.newPage();
  await instrument(page);
  const response = await page.goto(`${baseUrl}/notifications`, {
    waitUntil: "domcontentloaded",
  });
  await page.waitForSelector("li[data-flora-notification]", { timeout: 20000 });
  const rows = await page.locator("li[data-flora-notification]").count();
  const currentNav = await page
    .locator('header a[href="/notifications"][aria-current="page"]')
    .count();
  const html = await page.content();
  const ssr = {
    status: response ? response.status() : 0,
    rows,
    currentNav,
    noPayload: (await page.locator("main[data-flora-payload]").count()) === 0,
    noViewSignature:
      (await page.locator("main[data-flora-view]").count()) === 0,
    noWasm: !html.includes("/flora-assets/"),
    noHydrationMarker:
      (await page.locator("html[data-flora-hydrated]").count()) === 0,
    liveScript: /notifications_live\.js" integrity="sha384-/.test(html),
    firstRow: (
      await page
        .locator("li[data-flora-notification] .flora-post__title")
        .allTextContents()
    )[0],
  };

  // A hydrated page must treat this route as a native navigation: the router
  // fetches the document, sees no payload and falls back to `location.assign`.
  await page.goto(`${baseUrl}/people`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector('html[data-flora-route="people"]', {
    timeout: 20000,
  });
  await page.click('header a[href="/notifications"]');
  await page.waitForURL("**/notifications", { timeout: 20000 });
  await page.waitForSelector("li[data-flora-notification]", { timeout: 20000 });
  const native = {
    url: new URL(page.url()).pathname,
    rows: await page.locator("li[data-flora-notification]").count(),
    noHydrationMarker:
      (await page.locator("html[data-flora-hydrated]").count()) === 0,
  };
  await context.close();

  // The same authenticated list in RTL: direction, localized heading and the
  // server-rendered rows.
  const rtlContext = await browser.newContext({
    extraHTTPHeaders: {
      "Accept-Language": "ar",
      cookie: SESSION_HEADER,
    },
  });
  const rtlPage = await rtlContext.newPage();
  await instrument(rtlPage);
  await rtlPage.goto(`${baseUrl}/notifications`, {
    waitUntil: "domcontentloaded",
  });
  await rtlPage.waitForSelector("li[data-flora-notification]", {
    timeout: 20000,
  });
  const rtlDir = await rtlPage.locator("html").getAttribute("dir");
  const rtlHeading = (await rtlPage.locator("h1").first().textContent()) ?? "";
  const rtlRows = await rtlPage.locator("li[data-flora-notification]").count();
  await rtlContext.close();
  const checks = {
    ssr:
      ssr.status === 200 &&
      ssr.rows === 1 &&
      ssr.currentNav === 1 &&
      ssr.noPayload &&
      ssr.noViewSignature &&
      ssr.noWasm &&
      ssr.noHydrationMarker &&
      ssr.liveScript &&
      ssr.firstRow === "Alice liked your post",
    nativeNavigation:
      native.url === "/notifications" &&
      native.rows === 1 &&
      native.noHydrationMarker,
    rtl: rtlDir === "rtl" && rtlHeading.includes("الإشعارات") && rtlRows === 1,
  };
  return {
    ssr,
    native,
    rtl: { dir: rtlDir, heading: rtlHeading, rows: rtlRows },
    checks,
    passed: Object.values(checks).every(Boolean),
  };
}
async function profileOwnScenario(browser, baseUrl) {
  // `/profile` is the signed-in own-profile route. The seeded session is
  // injected per request (document and router fetch) because WebKit refuses a
  // Secure host-only cookie on an http test origin, as in the notifications
  // case.
  const context = await browser.newContext({
    extraHTTPHeaders: { "Accept-Language": "en" },
  });
  const page = await context.newPage();
  await page.route("**/profile", async (route) => {
    const response = await route.fetch({
      headers: {
        ...route.request().headers(),
        cookie: SESSION_HEADER,
      },
    });
    await route.fulfill({ response });
  });
  // The client router must treat the SSR-only settings page as a native
  // navigation (no hydration payload), not swap a root it cannot hydrate.
  await page.route("**/settings", async (route) => {
    const response = await route.fetch({
      headers: {
        ...route.request().headers(),
        cookie: SESSION_HEADER,
      },
    });
    await route.fulfill({ response });
  });
  await instrument(page);
  const adopted = await adoptScenario(page, `${baseUrl}/profile`, { h1: 1 });
  const rows = await page.locator("main#flora-main li").count();
  const currentNav = await page
    .locator('header a[href="/profile"][aria-current="page"]')
    .count();

  await page.click('header a[href="/people"]');
  await page.waitForURL("**/people");
  await page.waitForSelector('html[data-flora-route="people"]', {
    timeout: 10000,
  });
  await page.click('header a[href="/profile"]');
  await page.waitForURL("**/profile");
  await page.waitForSelector('html[data-flora-route="profile-own"]', {
    timeout: 10000,
  });
  const swapped = await hydrateState(page);
  const currentNavAfterSwap = await page
    .locator('header a[href="/profile"][aria-current="page"]')
    .count();

  // Settings is SSR-only: the router must fall back to a full document, and
  // the served page must carry forms but no hydration payload or script.
  await page.click('a[href="/settings"]');
  await page.waitForURL("**/settings");
  await page.waitForLoadState("domcontentloaded");
  const settings = await page.evaluate(() => {
    const main = document.getElementById("flora-main");
    return {
      url: window.location.pathname,
      payload: main ? main.hasAttribute("data-flora-payload") : null,
      scripts: document.scripts.length,
      forms: document.querySelectorAll('form[action="/settings"]').length,
      hydrated: document.documentElement.hasAttribute("data-flora-hydrated"),
    };
  });
  await context.close();

  const rtlContext = await browser.newContext({
    extraHTTPHeaders: { "Accept-Language": "ar" },
  });
  const rtlPage = await rtlContext.newPage();
  await rtlPage.route("**/profile", async (route) => {
    const response = await route.fetch({
      headers: {
        ...route.request().headers(),
        cookie: SESSION_HEADER,
      },
    });
    await route.fulfill({ response });
  });
  await instrument(rtlPage);
  const rtl = await adoptScenario(rtlPage, `${baseUrl}/profile`, { h1: 1 });
  const rtlDir = await rtlPage.locator("html").getAttribute("dir");
  const rtlHeading = (await rtlPage.locator("h1").first().textContent()) ?? "";
  await rtlContext.close();
  const checks = {
    ...adopted.checks,
    threeRows: rows === 3,
    currentNav: currentNav === 1,
    routerRoundTrip:
      swapped.hydrated === "adopted" && swapped.mains === 1 && swapped.h1 === 1,
    currentNavAfterSwap: currentNavAfterSwap === 1,
    settingsNativeNavigation:
      settings.url === "/settings" &&
      settings.payload === false &&
      settings.scripts === 0 &&
      settings.forms === 2 &&
      settings.hydrated === false,
    rtl: rtl.passed && rtlDir === "rtl" && rtlHeading.includes("Alice"),
  };
  return {
    ...adopted,
    rows,
    currentNav,
    swapped,
    currentNavAfterSwap,
    settings,
    rtl: { dir: rtlDir, heading: rtlHeading, passed: rtl.passed },
    checks,
    passed: Object.values(checks).every(Boolean),
  };
}

async function trustedTypesPolicyScenario(browser, baseUrl) {
  // The policy allowlist is checked in its own context: a blocked foreign
  // policy is a deliberate TT violation probe, so it must not pollute the
  // router page's `securitypolicyviolation` counter.
  const context = await browser.newContext({
    extraHTTPHeaders: { "Accept-Language": "en" },
  });
  const page = await context.newPage();
  await page.goto(`${baseUrl}/feed`, { waitUntil: "domcontentloaded" });
  const state = await page.evaluate(() => {
    const report = {
      supported: typeof window.trustedTypes !== "undefined",
      foreign: null,
    };
    if (!report.supported) return report;
    try {
      window.trustedTypes.createPolicy(`flora-probe-${Date.now()}`, {
        createHTML: (value) => value,
      });
      report.foreign = "allowed";
    } catch (error) {
      report.foreign = `blocked: ${error.message}`;
    }
    return report;
  });
  await context.close();
  const checks = {
    trustedTypesSupported: state.supported,
    foreignPolicyBlocked:
      typeof state.foreign === "string" && state.foreign.startsWith("blocked"),
  };
  return { state, checks, passed: Object.values(checks).every(Boolean) };
}

async function clientState(page) {
  return page.evaluate(() => {
    const canonical = document.querySelector('link[rel="canonical"]');
    const ogUrl = document.querySelector('meta[property="og:url"]');
    const robots = document.querySelector('meta[name="robots"]');
    return {
      sentinel: window.__floraSentinel ?? null,
      hydrated: document.documentElement.getAttribute("data-flora-hydrated"),
      route: document.documentElement.getAttribute("data-flora-route"),
      mismatch: document.documentElement.getAttribute("data-flora-hydration"),
      title: document.title,
      canonical: canonical ? canonical.getAttribute("href") : null,
      ogUrl: ogUrl ? ogUrl.getAttribute("content") : null,
      robots: robots ? robots.getAttribute("content") : null,
      focus: document.activeElement ? document.activeElement.id : null,
      mains: document.querySelectorAll("main").length,
      h1: document.querySelectorAll("h1").length,
      ariaCurrent: Array.from(
        document.querySelectorAll("header .flora-nav-link[aria-current]"),
      ).map((link) => link.getAttribute("href")),
      lang: document.documentElement.getAttribute("lang"),
      dir: document.documentElement.getAttribute("dir"),
      scrollY: Math.round(window.scrollY),
      inlineScripts: document.querySelectorAll("script:not([src])").length,
      violations: window.__floraProbe ? window.__floraProbe.violations : [],
    };
  });
}

async function clientNavigationScenario(browser, baseUrl) {
  const context = await browser.newContext({
    extraHTTPHeaders: { "Accept-Language": "en" },
  });
  const page = await context.newPage();
  await instrument(page);
  const documents = [];
  const thirdParty = [];
  const origin = new URL(baseUrl).origin;
  page.on("request", (request) => {
    const url = new URL(request.url());
    if (url.origin !== origin) thirdParty.push(request.url());
    if (request.resourceType() === "document") {
      documents.push(url.pathname + url.search);
    }
  });

  await page.goto(`${baseUrl}/feed`, { waitUntil: "domcontentloaded" });
  await waitForHydration(page);
  await page.evaluate(() => {
    window.__floraSentinel = "router";
  });
  const feed = await clientState(page);

  await page.evaluate(() => window.scrollTo(0, 120));
  await page.click('a[href="/profile/alice"]');
  await page.waitForURL("**/profile/alice");
  await page.waitForSelector('html[data-flora-route="profile:alice"]', {
    timeout: 10000,
  });
  const profile = await clientState(page);

  await page.goBack();
  await page.waitForSelector('html[data-flora-route="feed:1"]', {
    timeout: 10000,
  });
  const back = await clientState(page);

  await page.goForward();
  await page.waitForSelector('html[data-flora-route="profile:alice"]', {
    timeout: 10000,
  });
  const forward = await clientState(page);

  // Error swap: inject a link to a 400 route (the pilot has no error link),
  // click it through the same router path and check the head/marker update.
  await page.evaluate(() => {
    const link = document.createElement("a");
    link.id = "flora-router-error-link";
    link.href = "/feed?page=abc";
    link.textContent = "error";
    document.getElementById("flora-main").appendChild(link);
  });
  await page.click("#flora-router-error-link");
  await page.waitForSelector('html[data-flora-route="error:invalid-page"]', {
    timeout: 10000,
  });
  const errorPage = await clientState(page);

  const steps = [feed, profile, back, forward, errorPage];
  const checks = {
    noFullReload: documents.length === 1,
    sentinelSurvives: steps.every((state) => state.sentinel === "router"),
    adoptedEverySwap: steps.every((state) => state.hydrated === "adopted"),
    routesAdvance:
      [feed.route, profile.route, back.route, forward.route].join("|") ===
      "feed:1|profile:alice|feed:1|profile:alice",
    errorRoute: errorPage.route === "error:invalid-page",
    noMismatchMarker: steps.every((state) => state.mismatch === null),
    singleMain: steps.every((state) => state.mains === 1),
    singleHeading: steps.every((state) => state.h1 === 1),
    focusOnMain: [profile, back, forward, errorPage].every(
      (state) => state.focus === "flora-main",
    ),
    titleUpdated:
      profile.title.includes("Alice") &&
      back.title.includes("Feed") &&
      errorPage.title.length > 0,
    canonicalUpdated:
      profile.canonical === `${origin}/profile/alice` &&
      back.canonical === `${origin}/feed` &&
      errorPage.canonical === null,
    ogUrlFollowsCanonical: profile.ogUrl === profile.canonical,
    errorRobots: errorPage.robots === "noindex,nofollow",
    navActiveUpdated:
      feed.ariaCurrent.join("|") === "/feed" &&
      profile.ariaCurrent.length === 0 &&
      back.ariaCurrent.join("|") === "/feed",
    scrollRestored: back.scrollY > 0 && forward.scrollY === 0,
    noInlineScript: steps.every((state) => state.inlineScripts === 0),
    noCspViolations: steps.every((state) => state.violations.length === 0),
    noThirdPartyRequests: thirdParty.length === 0,
  };
  await context.close();
  return {
    documents,
    thirdParty,
    states: { feed, profile, back, forward, error: errorPage },
    checks,
    passed: Object.values(checks).every(Boolean),
  };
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
      longTaskSupported: probe.longTaskSupported,
      eventTimingSupported: probe.eventTimingSupported,
      // `null` = the engine cannot observe long tasks; it is not "0 ms measured".
      tbtMs: probe.longTaskSupported ? Math.round(tbt) : null,
      eventDurations: durations,
      // `null` = no interaction crossed the 16 ms Event Timing floor (or the
      // observer is unavailable, which `inpStatus` tells apart).
      inpMs: durations.length > 0 ? Math.max(...durations) : null,
      inpStatus: !probe.eventTimingSupported
        ? "not-supported"
        : durations.length > 0
          ? "measured"
          : "no-events-above-floor",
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
    // Budget checks that the engine cannot sample are `null` (not applicable)
    // and never counted as a pass or a failure.
    tbt: metrics.longTaskSupported ? metrics.tbtMs <= budgets.tbtMs : null,
    inpWithinBudget: metrics.eventTimingSupported
      ? metrics.inpMs === null || metrics.inpMs <= budgets.inpMs
      : null,
    noCspViolations: metrics.violations.length === 0,
  };
  return {
    url,
    wallClockMs: Date.now() - started,
    startupMs: Math.round(startupMs),
    ...metrics,
    inpSampled: metrics.inpMs !== null,
    checks,
    passed: Object.values(checks)
      .filter((value) => value !== null)
      .every(Boolean),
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

/* ---- G2 pre-flight smoke (evidence-only; no pass/fail, no sign-off) ---- */

const G2_NOTE =
  "evidence-only pre-flight of the G2 matrix on the pilot route set; not a G2 run, no pass/fail and no sign-off";

const G2_NOT_APPLICABLE = {
  ime: "editable forms exist on /login and /settings; the IME matrix is a P6-1 residual, not measured in this evidence-only run",
  textEditing:
    "dead keys / selection / caret / clipboard / undo-redo / autofill need a human IME harness (P6-1 residual)",
  cacheNavigation:
    "needs authenticated ClientCacheSnapshot and a client router (P6-1 / P4-1b); the shell has neither yet",
  productValue:
    "moderated task study with the product owner (P5-4), not measurable by an agent run",
};

async function withPage(browser, options, run) {
  const { authenticated = false, ...contextOptions } = options;
  const context = await browser.newContext({
    extraHTTPHeaders: {
      "Accept-Language": "en",
      // Same dev-session mechanism the authenticated scenarios use: a raw
      // request header reaches documents, the live `fetch` and the live
      // `EventSource` (route interception cannot stream an SSE response).
      ...(authenticated
        ? { cookie: `__Host-flora_refresh=${DEV_SESSION_ID}` }
        : {}),
    },
    ...contextOptions,
  });
  try {
    const page = await context.newPage();
    return await run(page);
  } finally {
    await context.close();
  }
}

// Every committed Tier 1 route; `hydrated` marks the routes that carry the
// P5-3 hydration payload, `authenticated` the live-session pages.
const G2_ROUTES = [
  { path: "/feed", hydrated: true },
  { path: "/profile/alice", hydrated: true },
  { path: "/people", hydrated: true },
  { path: "/rules", hydrated: true },
  { path: "/login", hydrated: false },
  { path: "/feed/compose", authenticated: true, hydrated: false },
  { path: "/profile", authenticated: true, hydrated: true },
  { path: "/notifications", authenticated: true, hydrated: false },
  { path: "/settings", authenticated: true, hydrated: false },
];

async function g2RoutePage(browser, baseUrl, route, options, run) {
  return withPage(
    browser,
    { ...options, authenticated: Boolean(route.authenticated) },
    async (page) => {
      await page.goto(`${baseUrl}${route.path}`, {
        waitUntil: "domcontentloaded",
      });
      if (route.hydrated) {
        await waitForHydration(page);
      }
      return run(page);
    },
  );
}

/// 200% zoom equivalent (1280 -> 640 CSS px) and the WCAG 1.4.10 floor (320).
async function g2Reflow(browser, baseUrl) {
  const routes = [];
  for (const route of G2_ROUTES) {
    const viewports = [];
    for (const width of [640, 320]) {
      viewports.push(
        await g2RoutePage(
          browser,
          baseUrl,
          route,
          { viewport: { width, height: 800 } },
          (page) =>
            page.evaluate(
              (viewport) => ({
                width: viewport,
                clientWidth: document.documentElement.clientWidth,
                scrollWidth: document.documentElement.scrollWidth,
                horizontalOverflow:
                  document.documentElement.scrollWidth >
                  document.documentElement.clientWidth + 1,
                hydrated: document.documentElement.getAttribute(
                  "data-flora-hydrated",
                ),
              }),
              width,
            ),
        ),
      );
    }
    routes.push({
      route: route.path,
      authenticated: Boolean(route.authenticated),
      viewports,
      horizontalOverflow: viewports.some(
        (viewport) => viewport.horizontalOverflow,
      ),
    });
  }
  return {
    routes,
    viewports: routes.flatMap((route) => route.viewports),
    horizontalOverflow: routes.some((route) => route.horizontalOverflow),
  };
}

async function g2ReducedMotion(browser, baseUrl) {
  const routes = [];
  for (const route of G2_ROUTES) {
    const observed = await g2RoutePage(
      browser,
      baseUrl,
      route,
      { reducedMotion: "reduce" },
      (page) =>
        page.evaluate(() => {
          const elements = [...document.querySelectorAll("*")];
          const animated = elements.filter((element) => {
            const style = getComputedStyle(element);
            return (
              style.animationName !== "none" &&
              Number.parseFloat(style.animationDuration) > 0
            );
          }).length;
          const transitioned = elements.filter((element) => {
            const style = getComputedStyle(element);
            return (
              style.transitionProperty !== "none" &&
              Number.parseFloat(style.transitionDuration) > 0
            );
          }).length;
          return {
            prefersReduced: matchMedia("(prefers-reduced-motion: reduce)")
              .matches,
            animated,
            transitioned,
            hydrated: document.documentElement.getAttribute(
              "data-flora-hydrated",
            ),
          };
        }),
    );
    routes.push({ route: route.path, ...observed });
  }
  return {
    routes,
    prefersReduced: routes.every((route) => route.prefersReduced),
    animated: routes.reduce((sum, route) => sum + route.animated, 0),
    transitioned: routes.reduce((sum, route) => sum + route.transitioned, 0),
  };
}

async function g2Focus(browser, baseUrl) {
  return withPage(browser, {}, async (page) => {
    await page.goto(`${baseUrl}/feed`, { waitUntil: "domcontentloaded" });
    await waitForHydration(page);
    await page.keyboard.press("Tab");
    const firstTab = await page.evaluate(() => {
      const element = document.activeElement;
      return {
        tag: element?.tagName ?? null,
        className: String(element?.className ?? "").slice(0, 80),
        skipLink: Boolean(element?.classList?.contains("flora-skip-link")),
        focusVisible: element?.matches?.(":focus-visible") ?? false,
      };
    });
    await page.click('a[href="/profile/alice"]');
    await page.waitForURL("**/profile/alice");
    await waitForHydration(page);
    const afterNavigation = await page.evaluate(() => {
      const element = document.activeElement;
      return { tag: element?.tagName ?? null, id: element?.id ?? null };
    });
    return {
      navigation: "full document navigation (no client router yet)",
      firstTab,
      afterNavigation,
    };
  });
}

async function g2Axe(browser, baseUrl, axe) {
  if (!axe) {
    return {
      available: false,
      reason: "axe-core not installed in tools/baseline/vitals",
    };
  }
  const pages = [];
  for (const route of G2_ROUTES) {
    pages.push(
      await g2RoutePage(browser, baseUrl, route, {}, async (page) => {
        await page.evaluate(axe);
        const result = await page.evaluate(() =>
          window.axe.run(document, {
            resultTypes: ["violations"],
            runOnly: {
              type: "tag",
              values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"],
            },
          }),
        );
        const violations = result.violations.map((violation) => ({
          id: violation.id,
          impact: violation.impact,
          nodes: violation.nodes.length,
        }));
        return {
          route: route.path,
          authenticated: Boolean(route.authenticated),
          critical: violations.filter((item) => item.impact === "critical")
            .length,
          serious: violations.filter((item) => item.impact === "serious")
            .length,
          violations,
        };
      }),
    );
  }
  return { available: true, pages };
}

// Hostile path/query/header values: the pilot echoes no raw input, so the
// observation is that nothing executes, no inline handler appears and the
// hydration payload still carries a closed-set locale.
const G2_XSS_VECTORS = [
  {
    id: "path-script",
    path: "/profile/%3Cscript%3Ewindow.__floraXss%3D1%3C%2Fscript%3E",
    expectedStatus: 404,
  },
  {
    id: "query-img",
    path: "/feed?page=%3Cimg%20src%3Dx%20onerror%3Dwindow.__floraXss%3D1%3E",
    expectedStatus: 400,
  },
  {
    id: "people-query-img",
    path: "/people?q=%3Cimg%20src%3Dx%20onerror%3Dwindow.__floraXss%3D1%3E",
    expectedStatus: 200,
  },
  {
    id: "header-locale",
    path: "/feed",
    headers: { "Accept-Language": "<script>window.__floraXss=1</script>" },
    expectedStatus: 200,
  },
];

async function g2Xss(browser, baseUrl) {
  const vectors = [];
  for (const vector of G2_XSS_VECTORS) {
    vectors.push(
      await withPage(browser, {}, async (page) => {
        const response = await page.goto(`${baseUrl}${vector.path}`, {
          waitUntil: "domcontentloaded",
          headers: vector.headers,
        });
        await waitForHydration(page);
        const state = await page.evaluate(() => {
          const scripts = [...document.querySelectorAll("script")];
          const payload = document
            .querySelector("#flora-main")
            ?.getAttribute("data-flora-payload");
          return {
            sentinel: window.__floraXss ?? null,
            scripts: scripts.length,
            inlineScripts: scripts.filter(
              (script) => script.textContent.trim().length > 0,
            ).length,
            inlineHandlers: document.querySelectorAll(
              "[onclick],[onerror],[onload],[onmouseover]",
            ).length,
            payloadLocale: payload ? JSON.parse(payload).locale : null,
            hydrated: document.documentElement.getAttribute(
              "data-flora-hydrated",
            ),
          };
        });
        return {
          id: vector.id,
          status: response?.status() ?? null,
          expectedStatus: vector.expectedStatus,
          ...state,
        };
      }),
    );
  }
  return { vectors };
}

async function g2SmokeScenarios(browser, baseUrl, axe) {
  const started = Date.now();
  const scenarios = {
    reflow: await g2Reflow(browser, baseUrl),
    reducedMotion: await g2ReducedMotion(browser, baseUrl),
    focus: await g2Focus(browser, baseUrl),
    hydratedAxe: await g2Axe(browser, baseUrl, axe),
    hydrationXss: await g2Xss(browser, baseUrl),
  };
  return {
    evidenceOnly: true,
    signOff: false,
    budgetGate: false,
    note: G2_NOTE,
    scenarios,
    notApplicable: G2_NOT_APPLICABLE,
    wallClockMs: Date.now() - started,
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
    // Evidence-only capability probe: an engine that cannot observe a metric
    // says so up front instead of leaving a `null` number to be read as zero.
    result.capabilities = await page.evaluate(() => ({
      longtask:
        Array.isArray(PerformanceObserver.supportedEntryTypes) &&
        PerformanceObserver.supportedEntryTypes.includes("longtask"),
      eventTiming:
        Array.isArray(PerformanceObserver.supportedEntryTypes) &&
        PerformanceObserver.supportedEntryTypes.includes("event"),
    }));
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
    result.scenarios.people = await adoptScenario(page, `${baseUrl}/people`, {
      h1: 1,
    });
    result.scenarios.notifications = await notificationsScenario(
      browser,
      baseUrl,
    );
    result.scenarios.profileOwn = await profileOwnScenario(browser, baseUrl);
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
    result.scenarios.trustedTypesPolicy = await trustedTypesPolicyScenario(
      browser,
      baseUrl,
    );
    result.scenarios.clientNavigation = await clientNavigationScenario(
      browser,
      baseUrl,
    );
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

    if (g2Smoke) {
      result.g2 = await g2SmokeScenarios(browser, baseUrl, axeSource);
    }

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
  const notificationsStub = await startNotificationsStub();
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
    notificationsStub.closeAllConnections();
    notificationsStub.close();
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
    if (result.capabilities) {
      lines.push(
        `${name} capabilities: longtask=${result.capabilities.longtask ? "supported" : "unsupported"} eventTiming=${result.capabilities.eventTiming ? "supported" : "unsupported"}`,
      );
    }
    if (result.g2) {
      const g2 = result.g2.scenarios;
      const axe = g2.hydratedAxe.available
        ? g2.hydratedAxe.pages
            .map((page) => `${page.route}:${page.critical}/${page.serious}`)
            .join(" ")
        : "unavailable";
      const flagged = g2.hydrationXss.vectors.filter(
        (vector) =>
          vector.sentinel !== null ||
          vector.inlineScripts > 0 ||
          vector.inlineHandlers > 0,
      );
      const overflowing = g2.reflow.routes
        .filter((route) => route.horizontalOverflow)
        .map((route) => route.route)
        .join(",");
      lines.push(
        `${name} g2(evidence-only) reflow: routes=${g2.reflow.routes.length} overflow=${g2.reflow.horizontalOverflow}${overflowing ? `(${overflowing})` : ""} widths=${g2.reflow.viewports.map((viewport) => viewport.width).join("/")}`,
      );
      lines.push(
        `${name} g2(evidence-only) reduced-motion: prefers=${g2.reducedMotion.prefersReduced} animated=${g2.reducedMotion.animated} transitioned=${g2.reducedMotion.transitioned}`,
      );
      lines.push(
        `${name} g2(evidence-only) focus: skipLink=${g2.focus.firstTab.skipLink} focusVisible=${g2.focus.firstTab.focusVisible} afterNavigation=${g2.focus.afterNavigation.tag}`,
      );
      lines.push(`${name} g2(evidence-only) axe(critical/serious): ${axe}`);
      lines.push(
        `${name} g2(evidence-only) hydration-xss: flagged=${flagged.length ? flagged.map((vector) => vector.id).join(",") : "none"}`,
      );
    }
    for (const [profile, metrics] of Object.entries(result.metrics)) {
      for (const [route, value] of Object.entries(metrics)) {
        if (route === "profile") continue;
        const tbt = value.tbtMs === null ? "n/a" : `${value.tbtMs}ms`;
        const inp =
          value.inpMs === null ? `n/a(${value.inpStatus})` : `${value.inpMs}ms`;
        const longtask = value.longTaskSupported ? "supported" : "unsupported";
        lines.push(
          `${name} ${profile} ${route}: startup=${value.startupMs}ms tbt=${tbt} inp=${inp} longtask=${longtask} ${value.passed ? "pass" : "FAIL"}`,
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
