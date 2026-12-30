#!/usr/bin/env node
// Structural accessibility-tree smoke for the SSR pilot (G1-R1 substitute) and
// app-side keyboard operability for every engine (G1-R3).
//
// This is NOT a screen-reader session. It inspects the semantics a screen
// reader consumes (landmarks, heading level 1, list structure, link names,
// skip link) through Playwright's ARIA snapshot in Chromium, Firefox and
// WebKit, plus the real Chromium AX tree via CDP. Announcement quality still
// needs an optional human NVDA/VoiceOver audit; the structural risk is what
// this tool removes.
//
// Keyboard evidence is engine-independent by construction: focus a control,
// press Enter, observe the result. WebKit's Tab policy follows the Safari
// "press Tab to highlight each item" preference (not exposed by Playwright),
// so its Tab probe is recorded, not gated; the programmatic focus+Enter path
// proves the app side in all three engines.
//
// Usage (the shell has to be running, same as the G1 evidence tool):
//   node tools/a11y/ax_smoke.mjs --base-url http://127.0.0.1:8081 --out artifacts/p5_3/ax-smoke
//
// P6-1 per-route gate (starts the shell and seeds one dev session):
//   node tools/a11y/ax_smoke.mjs --spawn-shell --session --axe --out artifacts/p6-1/per-route
//
// `--axe` adds axe-core (WCAG 2.0/2.1 A+AA) to every route/locale/engine and
// gates critical/serious violations. `--session` adds the authenticated Tier 1
// pages (`/profile`, `/notifications`, `/settings`) with the dev session cookie;
// without `--spawn-shell` pass `--session-cookie <id>` matching the running shell.
//
// Playwright is installed outside the workspace lockfile, next to the baseline
// vitals adapter. A missing engine is reported as `unavailable`, never
// substituted.

import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer as createHttpServer } from "node:http";
import { createServer } from "node:net";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, "..", "..");
const requireFromVitals = createRequire(
  path.join(repoRoot, "tools", "baseline", "vitals", "package.json"),
);
const playwright = requireFromVitals("playwright");

let baseUrl = valueOf("--base-url") ?? "http://127.0.0.1:8081";
const outDir = path.resolve(
  repoRoot,
  valueOf("--out") ?? path.join("artifacts", "p5-3", "ax-smoke"),
);
const includeCrossBrowser = !process.argv.includes("--chromium-only");
// Opt-in: spawn the shell itself and seed one dev session, so the per-route
// gate covers authenticated Tier 1 pages without an external process.
const spawnShell = process.argv.includes("--spawn-shell");
const runAxe = process.argv.includes("--axe");
const DEV_SESSION_ID = "p6-1h-session";
const DEV_ACCESS_TOKEN = "p6-1h-access";
const sessionCookie = process.argv.includes("--session")
  ? (valueOf("--session-cookie") ?? DEV_SESSION_ID)
  : undefined;
const axeSource = runAxe ? loadAxeSource() : null;
mkdirSync(outDir, { recursive: true });

// The authenticated `/notifications` page reads the inbox upstream; the
// spawned shell gets a closed-contract stub instead of an unmounted route.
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
  server.unref();
  notificationsStubOrigin = `http://127.0.0.1:${server.address().port}`;
  return server;
}

const LOCALES = [
  { id: "en", header: "en" },
  { id: "ru", header: "ru" },
  { id: "ar", header: "ar" },
];
// Public Tier 1 pages, including the SSR-only auth form.
const PUBLIC_ROUTES = [
  "/feed",
  "/profile/alice",
  "/people",
  "/rules",
  "/login",
];
// Live-session pages: two hydrated routes, the SSR-only settings form and the
// shell `/messages` opener (its framed chat origin is not part of this gate).
const AUTH_ROUTES = [
  "/feed/compose",
  "/profile",
  "/notifications",
  "/settings",
  "/messages",
];

function loadAxeSource() {
  try {
    return readFileSync(
      requireFromVitals.resolve("axe-core/axe.min.js"),
      "utf8",
    );
  } catch {
    console.error(
      "axe-core is not installed: npm --prefix tools/baseline/vitals install --no-save --no-package-lock axe-core",
    );
    process.exit(2);
  }
}

function freePort() {
  return new Promise((resolvePort) => {
    const server = createServer();
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolvePort(port));
    });
  });
}

async function waitForServer(url) {
  const deadline = Date.now() + 20_000;
  while (Date.now() < deadline) {
    try {
      const response = await fetch(url);
      if (response.ok) return;
    } catch {
      // not up yet
    }
    await new Promise((resolveWait) => setTimeout(resolveWait, 100));
  }
  throw new Error(`shell did not start: ${url}`);
}

async function startShell() {
  if (!spawnShell) return null;
  const binary = path.resolve(
    repoRoot,
    valueOf("--server-bin") ??
      path.join(
        "target",
        "debug",
        process.platform === "win32"
          ? "social-web-server.exe"
          : "social-web-server",
      ),
  );
  if (!existsSync(binary)) {
    throw new Error(`missing ${binary}; run cargo build -p social-web-server`);
  }
  const port = await freePort();
  baseUrl = `http://127.0.0.1:${port}`;
  const env = {
    ...process.env,
    SHELL_LISTEN: `127.0.0.1:${port}`,
    SHELL_PUBLIC_ORIGIN: baseUrl,
    FLORA_API_INTERNAL_BASE: notificationsStubOrigin ?? "http://127.0.0.1:9",
    SHELL_FORM_MIN_FILL_SECONDS: "0",
  };
  if (sessionCookie) {
    env.SHELL_DEV_SESSION_ID = DEV_SESSION_ID;
    env.SHELL_DEV_ACCESS_TOKEN = DEV_ACCESS_TOKEN;
  }
  const child = spawn(binary, [], {
    cwd: repoRoot,
    env,
    stdio: ["ignore", "pipe", "pipe"],
  });
  child.stdout.on("data", () => {});
  child.stderr.on("data", () => {});
  await waitForServer(`${baseUrl}/rules`);
  return child;
}

async function newContext(browser, locale, authenticated, secureCookie) {
  const context = await browser.newContext({
    extraHTTPHeaders: {
      "Accept-Language": locale.header,
      // The seeded session is a raw request header: it reaches the document,
      // the live `fetch` and the live `EventSource`, and it is not subject to
      // the engine's Secure-cookie policy for plain-http test origins.
      ...(authenticated
        ? {
            cookie: `__Host-flora_refresh=${sessionCookie}; __Host-flora_csrf=ax-csrf`,
          }
        : {}),
    },
  });
  return context;
}

async function runAxeOn(page) {
  await page.evaluate(axeSource);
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
    violations,
    critical: violations.filter((item) => item.impact === "critical").length,
    serious: violations.filter((item) => item.impact === "serious").length,
    moderate: violations.filter((item) => item.impact === "moderate").length,
    minor: violations.filter((item) => item.impact === "minor").length,
  };
}

function valueOf(flag) {
  const index = process.argv.indexOf(flag);
  return index >= 0 ? process.argv[index + 1] : undefined;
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

// `ariaSnapshot()` renders one YAML-ish line per accessible node; a link
// without an accessible name is a bare `- link:` (or `- link ""`).
function auditSnapshot(tree, skipLinkTree) {
  const lines = tree.split("\n");
  const count = (pattern) => lines.filter((line) => pattern.test(line)).length;
  const links = lines.filter((line) => /^\s*- link/.test(line));
  const unnamedLinks = links.filter(
    (line) => /^\s*- link:\s*$/.test(line) || /^\s*- link ""/.test(line),
  );
  return {
    main: count(/^\s*- main:/) === 1,
    banner: count(/^\s*- banner:/) === 1,
    contentinfo: count(/^\s*- contentinfo:/) === 1,
    navigation: count(/^\s*- navigation/) >= 1,
    h1: count(/heading "[^"]+" \[level=1\]/) === 1,
    links: links.length,
    unnamedLinks: unnamedLinks.length,
    listItems: count(/^\s*- listitem:/),
    skipLinkNamed: /^- link "[^"]+"/.test(skipLinkTree),
  };
}

function structureOk(audit) {
  return [
    audit.main,
    audit.banner,
    audit.contentinfo,
    audit.navigation,
    audit.h1,
    audit.unnamedLinks === 0,
    audit.skipLinkNamed,
  ].every(Boolean);
}

// Real Chromium accessibility tree (what assistive tech consumes), not the
// DOM-derived ARIA snapshot.
async function chromiumAxTree(page) {
  const session = await page.context().newCDPSession(page);
  try {
    await session.send("Accessibility.enable");
    const { nodes } = await session.send("Accessibility.getFullAXTree");
    const role = (node) => node.role?.value ?? "";
    const name = (node) => (node.name?.value ?? "").trim();
    const level = (node) =>
      node.properties?.find((property) => property.name === "level")?.value
        ?.value;
    return {
      main: nodes.filter((node) => role(node) === "main").length,
      navigation: nodes.filter((node) => role(node) === "navigation").length,
      headingsLevel1: nodes.filter(
        (node) => role(node) === "heading" && level(node) === 1,
      ).length,
      links: nodes.filter((node) => role(node) === "link").length,
      unnamedLinks: nodes.filter(
        (node) => role(node) === "link" && name(node) === "",
      ).length,
      ignored: nodes.filter((node) => node.ignored).length,
    };
  } finally {
    await session.detach();
  }
}

async function describeFocus(page) {
  return page.evaluate(() => {
    const element = document.activeElement;
    return {
      tag: element?.tagName ?? null,
      id: element?.id ?? null,
      className: String(element?.className ?? "").slice(0, 60),
      href: element?.getAttribute?.("href") ?? null,
      focusVisible: element?.matches?.(":focus-visible") ?? false,
    };
  });
}

async function keyboardEvidence(browser) {
  const context = await browser.newContext({
    extraHTTPHeaders: { "Accept-Language": "en" },
  });
  try {
    const page = await context.newPage();

    await page.goto(`${baseUrl}/feed`, { waitUntil: "domcontentloaded" });
    await page.keyboard.press("Tab");
    const firstTab = await describeFocus(page);

    // Engine-independent path: focus the skip link, activate it with Enter.
    const skipFocus = await page.evaluate(() => {
      const link = document.querySelector(".flora-skip-link");
      link?.focus();
      const style = link ? getComputedStyle(link) : null;
      return {
        focused: document.activeElement === link,
        focusVisible: link?.matches?.(":focus-visible") ?? false,
        outline: style ? `${style.outlineStyle} ${style.outlineWidth}` : null,
      };
    });
    await page.keyboard.press("Enter");
    const skipActivation = {
      hash: await page.evaluate(() => location.hash),
      focus: await describeFocus(page),
    };

    // Focus a content link and activate it: proves keyboard operability of
    // real navigation, not only the skip link.
    await page.goto(`${baseUrl}/feed`, { waitUntil: "domcontentloaded" });
    const linkFocus = await page.evaluate(() => {
      const link = document.querySelector('main a[href="/profile/alice"]');
      link?.focus();
      return {
        focused: document.activeElement === link,
        text: (link?.textContent ?? "").trim(),
      };
    });
    await page.keyboard.press("Enter");
    await page.waitForURL("**/profile/alice", { timeout: 10000 });
    const linkActivation = {
      path: new URL(page.url()).pathname,
      h1: (await page.locator("h1").innerText()).trim(),
    };

    return { firstTab, skipFocus, skipActivation, linkFocus, linkActivation };
  } finally {
    await context.close();
  }
}

async function runBrowser(name) {
  const launcher = {
    chromium: playwright.chromium,
    firefox: playwright.firefox,
    webkit: playwright.webkit,
  }[name];
  const result = { browser: name, combinations: [] };
  let browser;
  try {
    browser = await launcher.launch({ headless: true });
  } catch (error) {
    result.status = "unavailable";
    result.reason = String(error).split("\n")[0];
    return result;
  }
  try {
    result.status = "ran";
    result.version = browser.version();
    const profiles = [
      { authenticated: false, routes: PUBLIC_ROUTES },
      ...(sessionCookie ? [{ authenticated: true, routes: AUTH_ROUTES }] : []),
    ];
    for (const locale of LOCALES) {
      for (const profile of profiles) {
        const context = await newContext(
          browser,
          locale,
          profile.authenticated,
          name !== "webkit",
        );
        try {
          const page = await context.newPage();
          for (const route of profile.routes) {
            const response = await page.goto(`${baseUrl}${route}`, {
              waitUntil: "domcontentloaded",
            });
            const path = new URL(page.url()).pathname;
            // A session cookie that the engine drops leaves the page on the
            // form; record it as a harness limitation instead of a page failure.
            const cookieAccepted = !profile.authenticated || path !== "/login";
            const tree = await page.locator("body").ariaSnapshot();
            const skipLinkTree = await page
              .locator(".flora-skip-link")
              .ariaSnapshot();
            const audit = auditSnapshot(tree, skipLinkTree);
            const combination = {
              locale: locale.id,
              route,
              authenticated: profile.authenticated,
              cookieAccepted,
              status: response?.status() ?? null,
              path,
              pathOk: path === route,
              lang: await page.getAttribute("html", "lang"),
              dir: await page.getAttribute("html", "dir"),
              audit,
              structureOk: structureOk(audit),
            };
            if (cookieAccepted && runAxe) {
              combination.axe = await runAxeOn(page);
            }
            if (name === "chromium") {
              combination.axTree = await chromiumAxTree(page);
            }
            result.combinations.push(combination);
          }
        } finally {
          await context.close();
        }
      }
    }
    result.keyboard = await keyboardEvidence(browser);
  } finally {
    await browser.close();
  }
  return result;
}

async function main() {
  const engines = includeCrossBrowser
    ? ["chromium", "firefox", "webkit"]
    : ["chromium"];
  if (spawnShell) {
    await startNotificationsStub();
  }
  const shell = await startShell();
  try {
    const report = {
      generatedAt: new Date().toISOString(),
      commit: gitCommit(),
      baseUrl,
      routes: {
        public: PUBLIC_ROUTES,
        authenticated: sessionCookie ? AUTH_ROUTES : [],
      },
      axe: runAxe ? "wcag2a+wcag2aa+wcag21a+wcag21aa" : "off",
      substitute:
        "structural ARIA/AX smoke; not a human NVDA/VoiceOver session (G1-R1)",
      keyboard:
        "focus + Enter is engine-independent; Tab follows the platform policy (G1-R3)",
      browsers: {},
    };
    for (const name of engines) {
      report.browsers[name] = await runBrowser(name);
    }
    const file = path.join(outDir, "ax_smoke.json");
    writeFileSync(file, `${JSON.stringify(report, null, 2)}\n`);

    const lines = [];
    for (const [name, result] of Object.entries(report.browsers)) {
      if (result.status === "unavailable") {
        lines.push(`${name}: unavailable — ${result.reason}`);
        continue;
      }
      const total = result.combinations.length;
      const checkable = result.combinations.filter(
        (combination) => combination.cookieAccepted,
      );
      const authUnavailable = total - checkable.length;
      const ok = checkable.filter(
        (combination) =>
          combination.structureOk &&
          combination.pathOk &&
          combination.status === 200,
      ).length;
      const unnamed = checkable.reduce(
        (sum, combination) => sum + combination.audit.unnamedLinks,
        0,
      );
      const keyboard = result.keyboard;
      lines.push(
        `${name} ${result.version}: AX structure ${ok}/${checkable.length}` +
          `${authUnavailable > 0 ? `, authUnavailable=${authUnavailable}` : ""}` +
          `, unnamedLinks=${unnamed}; ` +
          `tab=${keyboard.firstTab.tag ?? "null"}${keyboard.firstTab.className ? `(${keyboard.firstTab.className})` : ""} ` +
          `skipFocus=${keyboard.skipFocus.focused}/${keyboard.skipFocus.focusVisible} ` +
          `skipEnter=${keyboard.skipActivation.hash}/${keyboard.skipActivation.focus.id ?? keyboard.skipActivation.focus.tag} ` +
          `linkEnter=${keyboard.linkActivation.path}`,
      );
      if (runAxe) {
        const violations = checkable.flatMap((combination) =>
          (combination.axe?.violations ?? []).map((violation) => ({
            ...violation,
            route: combination.route,
            locale: combination.locale,
          })),
        );
        const blocking = violations.filter(
          (violation) =>
            violation.impact === "critical" || violation.impact === "serious",
        );
        lines.push(
          `axe ${name}: ${violations.length} violation(s), critical/serious=${blocking.length}`,
        );
        for (const violation of blocking) {
          lines.push(
            `  ${violation.route} ${violation.locale}: ${violation.id} (${violation.impact}, ${violation.nodes} node(s))`,
          );
        }
      }
      const failedCombinations = checkable.filter(
        (combination) =>
          !combination.structureOk ||
          !combination.pathOk ||
          combination.status !== 200,
      );
      for (const combination of failedCombinations) {
        lines.push(
          `  ${combination.route} ${combination.locale}: status=${combination.status} path=${combination.path} structure=${combination.structureOk}`,
        );
      }
      if (name === "chromium") {
        const trees = result.combinations
          .filter((combination) => combination.axTree)
          .map((combination) => combination.axTree);
        const axOk = trees.every(
          (tree) =>
            tree.main === 1 &&
            tree.navigation >= 1 &&
            tree.headingsLevel1 === 1 &&
            tree.unnamedLinks === 0,
        );
        lines.push(
          `chromium AX tree (CDP): ${axOk ? "ok" : "FAIL"} (${trees[0]?.links ?? 0}+ links scanned)`,
        );
      }
    }
    console.log(lines.join("\n"));
    console.log(`report: ${file}`);

    const failed = Object.values(report.browsers).some(
      (result) =>
        result.status === "ran" &&
        (result.combinations.some(
          (combination) =>
            combination.cookieAccepted &&
            (!combination.structureOk ||
              !combination.pathOk ||
              combination.status !== 200),
        ) ||
          (runAxe &&
            result.combinations.some(
              (combination) =>
                (combination.axe?.critical ?? 0) +
                  (combination.axe?.serious ?? 0) >
                0,
            )) ||
          !result.keyboard.skipActivation.hash.includes("#flora-main") ||
          result.keyboard.skipActivation.focus.id !== "flora-main" ||
          result.keyboard.linkActivation.path !== "/profile/alice"),
    );
    if (failed) {
      process.exitCode = 1;
    }
  } finally {
    shell?.kill();
  }
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
