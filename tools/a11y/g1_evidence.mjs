#!/usr/bin/env node
// G1 (P5-2) browser evidence for the SSR pilot routes: axe, keyboard-only,
// no-JS, SEO and per-browser CSP/Trusted-Types/COEP status.
//
// Dev tooling only. Playwright and axe-core are installed outside the
// workspace lockfile, next to the baseline vitals adapter:
//
//   npm --prefix tools/baseline/vitals install --no-save --no-package-lock playwright axe-core
//   ./tools/baseline/vitals/node_modules/.bin/playwright install chromium firefox webkit
//
// Usage:
//   node tools/a11y/g1_evidence.mjs --base-url http://127.0.0.1:8081 --out artifacts/p5-g1
//
// The script never writes to the repository; screenshots and the JSON summary
// go to `--out` (gitignored `artifacts/*`). A missing browser is reported as
// `unavailable`, never substituted with another engine.

import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const requireFromVitals = createRequire(
  path.join(here, "..", "baseline", "vitals", "package.json"),
);
const playwright = requireFromVitals("playwright");
const axeSource = readFileSync(
  requireFromVitals.resolve("axe-core/axe.min.js"),
  "utf8",
);

const baseUrl = valueOf("--base-url") ?? "http://127.0.0.1:8081";
const outDir = path.resolve(valueOf("--out") ?? "artifacts/p5-g1");
const screenshotDir = path.join(outDir, "screens");
mkdirSync(screenshotDir, { recursive: true });

const BROWSERS = ["chromium", "firefox", "webkit"];
const LOCALES = [
  {
    id: "en",
    header: "en",
    feedHeading: "Feed",
    peopleHeading: "People",
    rulesHeading: "Rules",
  },
  {
    id: "ru",
    header: "ru",
    feedHeading: "Лента",
    peopleHeading: "Люди",
    rulesHeading: "Правила",
  },
  {
    id: "ar",
    header: "ar",
    feedHeading: "الخلاصة",
    peopleHeading: "الأشخاص",
    rulesHeading: "القواعد",
  },
];
const ROUTES = [
  { path: "/feed", slug: "feed" },
  { path: "/profile/alice", slug: "profile-alice" },
  { path: "/people", slug: "people" },
  { path: "/rules", slug: "rules" },
];

function valueOf(flag) {
  const index = process.argv.indexOf(flag);
  return index >= 0 ? process.argv[index + 1] : undefined;
}

function gitCommit() {
  try {
    return execFileSync("git", ["rev-parse", "HEAD"], {
      encoding: "utf8",
    }).trim();
  } catch {
    return null;
  }
}

function describeFocus() {
  const element = document.activeElement;
  if (!element || element === document.body) {
    return { tag: "BODY" };
  }
  const style = getComputedStyle(element);
  return {
    tag: element.tagName,
    id: element.id,
    className: String(element.className ?? "").slice(0, 80),
    href: element.getAttribute("href"),
    text: (element.textContent ?? "").trim().slice(0, 60),
    focusVisible: element.matches(":focus-visible"),
    outline: `${style.outlineStyle} ${style.outlineWidth} ${style.outlineColor}`,
  };
}

async function runAxe(page) {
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
    help: violation.help,
    nodes: violation.nodes.length,
    targets: violation.nodes.slice(0, 5).map((node) => node.target.join(" ")),
  }));
  return {
    critical: violations.filter((item) => item.impact === "critical").length,
    serious: violations.filter((item) => item.impact === "serious").length,
    moderate: violations.filter((item) => item.impact === "moderate").length,
    minor: violations.filter((item) => item.impact === "minor").length,
    violations,
  };
}

async function axeMatrix(browser, browserName) {
  const combinations = [];
  let pageMetadata = null;
  for (const locale of LOCALES) {
    const context = await browser.newContext({
      viewport: { width: 1280, height: 900 },
      extraHTTPHeaders: { "Accept-Language": locale.header },
    });
    for (const route of ROUTES) {
      const page = await context.newPage();
      const response = await page.goto(`${baseUrl}${route.path}`, {
        waitUntil: "load",
      });
      const status = response?.status() ?? null;
      const headers = response?.headers() ?? {};
      const axe = await runAxe(page);
      const meta = await page.evaluate(() => ({
        title: document.title,
        lang: document.documentElement.lang,
        dir: document.documentElement.dir,
        robots: document
          .querySelector('meta[name="robots"]')
          ?.getAttribute("content"),
        canonical: document
          .querySelector('link[rel="canonical"]')
          ?.getAttribute("href"),
        description: document
          .querySelector('meta[name="description"]')
          ?.getAttribute("content"),
        h1: document.querySelector("h1")?.textContent?.trim() ?? null,
        links: document.querySelectorAll("a[href]").length,
        scripts: document.querySelectorAll("script").length,
        inlineStyleAttrs: document.querySelectorAll("[style]").length,
        inlineHandlers: Array.from(document.querySelectorAll("*")).filter(
          (element) =>
            Array.from(element.attributes).some((attribute) =>
              attribute.name.toLowerCase().startsWith("on"),
            ),
        ).length,
      }));
      if (!pageMetadata) {
        pageMetadata = { status, headers, meta };
      }
      const screenshot = path.join(
        screenshotDir,
        `${browserName}-${locale.id}-${route.slug}.png`,
      );
      await page.screenshot({ path: screenshot, fullPage: true });
      combinations.push({
        locale: locale.id,
        route: route.path,
        status,
        lang: meta.lang,
        dir: meta.dir,
        title: meta.title,
        robots: meta.robots,
        canonical: meta.canonical,
        h1: meta.h1,
        links: meta.links,
        scripts: meta.scripts,
        inlineStyleAttrs: meta.inlineStyleAttrs,
        inlineHandlers: meta.inlineHandlers,
        axe,
        screenshot: path.relative(outDir, screenshot),
      });
      await page.close();
    }
    await context.close();
  }
  const critical = combinations.reduce(
    (sum, item) => sum + item.axe.critical,
    0,
  );
  const serious = combinations.reduce((sum, item) => sum + item.axe.serious, 0);
  return { combinations, critical, serious, first: pageMetadata };
}

async function cspStatus(browser) {
  const context = await browser.newContext({
    viewport: { width: 1280, height: 900 },
    extraHTTPHeaders: { "Accept-Language": "en" },
  });
  const page = await context.newPage();
  const response = await page.goto(`${baseUrl}/feed`, { waitUntil: "load" });
  const headers = response?.headers() ?? {};
  const csp = headers["content-security-policy"] ?? "";
  const compiled = await page.evaluate(() => {
    const trustedTypesSupported = typeof window.trustedTypes !== "undefined";
    let trustedTypesEnforced = false;
    let trustedTypesError = null;
    try {
      const probe = document.createElement("div");
      probe.innerHTML = "<b>probe</b>";
    } catch (error) {
      trustedTypesEnforced = true;
      trustedTypesError = String(error);
    }
    const styled = document.createElement("div");
    styled.setAttribute("style", "display: none");
    document.body.appendChild(styled);
    const styleAttrBlocked = getComputedStyle(styled).display !== "none";
    styled.remove();
    const cssomWorks = (() => {
      const element = document.createElement("div");
      element.style.setProperty("--flora-probe", "1");
      return element.style.getPropertyValue("--flora-probe") === "1";
    })();
    return {
      trustedTypesSupported,
      trustedTypesEnforced,
      trustedTypesError,
      styleAttrBlocked,
      cssomWorks,
      crossOriginIsolated: window.crossOriginIsolated,
    };
  });
  await context.close();
  const directive = (name) => {
    const match = csp.match(new RegExp(`(?:^|;\\s*)${name}\\s+([^;]+)`));
    return match ? match[1].trim() : null;
  };
  return {
    header: csp,
    directives: {
      scriptSrc: directive("script-src"),
      styleSrc: directive("style-src"),
      styleSrcAttr: directive("style-src-attr"),
      trustedTypes: directive("require-trusted-types-for"),
      frameAncestors: directive("frame-ancestors"),
      formAction: directive("form-action"),
      baseUri: directive("base-uri"),
    },
    coep: headers["cross-origin-embedder-policy"] ?? null,
    coop: headers["cross-origin-opener-policy"] ?? null,
    ...compiled,
  };
}

async function keyboardRun(browser) {
  const context = await browser.newContext({
    viewport: { width: 1280, height: 900 },
    extraHTTPHeaders: { "Accept-Language": "en" },
  });
  const page = await context.newPage();
  await page.goto(`${baseUrl}/feed`, { waitUntil: "load" });
  const sequence = [];

  await page.keyboard.press("Tab");
  sequence.push({ step: "tab-1", focus: await page.evaluate(describeFocus) });
  await page.keyboard.press("Enter");
  await page.waitForLoadState("load");
  const skipActivation = {
    url: page.url(),
    focus: await page.evaluate(describeFocus),
  };

  const tabMovesFocus =
    sequence[0]?.focus?.tag !== "BODY" &&
    sequence.some((item) => item.focus?.tag && item.focus.tag !== "BODY");

  let enterActivation = null;
  if (tabMovesFocus) {
    // Fresh navigation: WebKit/Firefox differ on where focus resumes after the
    // skip link jumps to <main>, so the link activation starts from the top.
    await page.goto(`${baseUrl}/feed`, { waitUntil: "load" });
    for (let index = 0; index < 10; index += 1) {
      await page.keyboard.press("Tab");
      const focus = await page.evaluate(describeFocus);
      sequence.push({ step: `link-tab-${index + 1}`, focus });
      if (focus.href === "/rules") {
        await page.keyboard.press("Enter");
        await page.waitForURL("**/rules");
        enterActivation = {
          url: page.url(),
          h1: await page.locator("h1").innerText(),
        };
        break;
      }
    }
  }

  let backUrl = null;
  let forwardUrl = null;
  if (enterActivation) {
    await page.goBack({ waitUntil: "load" });
    backUrl = page.url();
    await page.goForward({ waitUntil: "load" });
    forwardUrl = page.url();
  }

  let profileNavigation = null;
  if (tabMovesFocus) {
    await page.goto(`${baseUrl}/feed`, { waitUntil: "load" });
    for (let index = 0; index < 10; index += 1) {
      await page.keyboard.press("Tab");
      const focus = await page.evaluate(describeFocus);
      if (focus.href === "/profile/alice") {
        await page.keyboard.press("Enter");
        await page.waitForURL("**/profile/alice");
        const profileUrl = page.url();
        const profileH1 = await page.locator("h1").innerText();
        await page.goBack({ waitUntil: "load" });
        const profileBack = page.url();
        profileNavigation = { profileUrl, profileH1, profileBack };
        break;
      }
    }
  }

  const routeChecks = [];
  for (const route of ROUTES) {
    await page.goto(`${baseUrl}${route.path}`, { waitUntil: "load" });
    await page.keyboard.press("Tab");
    const first = await page.evaluate(describeFocus);
    const routeTabs = [];
    for (let index = 0; index < 8; index += 1) {
      await page.keyboard.press("Tab");
      routeTabs.push(await page.evaluate(describeFocus));
    }
    const routeTrap = [];
    for (let index = 0; index < 20; index += 1) {
      await page.keyboard.press("Tab");
      routeTrap.push(await page.evaluate(describeFocus));
    }
    const routeDescriptors = routeTrap.map(
      (focus) => `${focus.tag}|${focus.id}|${focus.href}|${focus.text}`,
    );
    let routeLongestRepeat = 0;
    let routeCurrentRepeat = 1;
    for (let index = 1; index < routeDescriptors.length; index += 1) {
      routeCurrentRepeat =
        routeDescriptors[index] === routeDescriptors[index - 1]
          ? routeCurrentRepeat + 1
          : 1;
      routeLongestRepeat = Math.max(routeLongestRepeat, routeCurrentRepeat);
    }
    const routeUnique = new Set(routeDescriptors).size;
    const routeFocusMoves = first.tag !== "BODY";
    routeChecks.push({
      route: route.path,
      status: routeFocusMoves ? "ran" : "residual",
      skipLinkFirst: first.className?.includes("flora-skip-link") ?? false,
      skipLinkFocusVisible: first.focusVisible ?? false,
      skipLinkOutline: first.outline ?? null,
      tabSequence: routeTabs,
      focusTrap: {
        tabs: routeTrap.length,
        uniqueFocusTargets: routeUnique,
        longestRepeat: routeLongestRepeat,
        inconclusive: !routeFocusMoves,
        trapped: routeFocusMoves && routeLongestRepeat >= 8,
      },
    });
  }

  const trapProbe = [];
  for (let index = 0; index < 30; index += 1) {
    await page.keyboard.press("Tab");
    trapProbe.push(await page.evaluate(describeFocus));
  }
  const descriptors = trapProbe.map(
    (focus) => `${focus.tag}|${focus.id}|${focus.href}|${focus.text}`,
  );
  let longestRepeat = 0;
  let currentRepeat = 1;
  for (let index = 1; index < descriptors.length; index += 1) {
    currentRepeat =
      descriptors[index] === descriptors[index - 1] ? currentRepeat + 1 : 1;
    longestRepeat = Math.max(longestRepeat, currentRepeat);
  }
  const uniqueFocusTargets = new Set(descriptors).size;
  const focusNavigationAvailable = tabMovesFocus && uniqueFocusTargets > 1;

  await context.close();
  return {
    status: focusNavigationAvailable ? "ran" : "residual",
    residualReason: focusNavigationAvailable
      ? null
      : "Tab does not move focus to links in this engine (WebKit follows the Safari default; the tab-to-links preference is not exposed by Playwright); keyboard-only link traversal is not measurable here",
    skipLinkFirst:
      sequence[0]?.focus?.className?.includes("flora-skip-link") ?? false,
    skipLinkFocusVisible: sequence[0]?.focus?.focusVisible ?? false,
    skipLinkOutline: sequence[0]?.focus?.outline ?? null,
    tabMovesFocus,
    skipActivation,
    tabSequence: sequence,
    enterActivation,
    backUrl,
    forwardUrl,
    profileNavigation,
    routeChecks,
    focusTrap: {
      tabs: trapProbe.length,
      uniqueFocusTargets,
      longestRepeat,
      inconclusive: !focusNavigationAvailable,
      trapped: focusNavigationAvailable && longestRepeat >= 10,
    },
  };
}

async function noJsRun(browser) {
  const context = await browser.newContext({
    javaScriptEnabled: false,
    viewport: { width: 1280, height: 900 },
  });
  const results = [];
  for (const locale of LOCALES) {
    for (const route of ROUTES) {
      const page = await context.newPage();
      await page.setExtraHTTPHeaders({ "Accept-Language": locale.header });
      const response = await page.goto(`${baseUrl}${route.path}`, {
        waitUntil: "load",
      });
      const status = response?.status() ?? null;
      const title = await page.title();
      const bodyText = await page.locator("body").innerText();
      const heading =
        route.path === "/rules"
          ? locale.rulesHeading
          : route.path === "/people"
            ? locale.peopleHeading
            : locale.feedHeading;
      const checks = {
        statusOk: status === 200,
        heading:
          route.path === "/profile/alice"
            ? bodyText.includes("Alice")
            : bodyText.includes(heading),
        canonical: (await page.locator('link[rel="canonical"]').count()) === 1,
        robots: (await page.locator('meta[name="robots"]').count()) === 1,
        description:
          (await page.locator('meta[name="description"]').count()) === 1,
        links: await page.locator("a[href]").count(),
        scripts: await page.locator("script").count(),
        lang: await page.locator("html").getAttribute("lang"),
        dir: await page.locator("html").getAttribute("dir"),
      };
      results.push({
        locale: locale.id,
        route: route.path,
        status,
        title,
        checks,
      });
      await page.close();
    }
  }

  const errors = [];
  for (const item of [
    { path: "/profile/nobody", status: 404, needle: "Profile not found" },
    { path: "/feed?page=0", status: 400, needle: "Invalid page" },
    { path: "/feed?page=abc", status: 400, needle: "Invalid page" },
    { path: "/people?q=%00x", status: 400, needle: "Invalid search" },
  ]) {
    const page = await context.newPage();
    await page.setExtraHTTPHeaders({ "Accept-Language": "en" });
    const response = await page.goto(`${baseUrl}${item.path}`, {
      waitUntil: "load",
    });
    const status = response?.status() ?? null;
    const bodyText = await page.locator("body").innerText();
    errors.push({
      path: item.path,
      status,
      expected: item.status,
      content: bodyText.includes(item.needle),
      robots: await page.locator('meta[name="robots"]').getAttribute("content"),
      canonical: await page.locator('link[rel="canonical"]').count(),
    });
    await page.close();
  }
  await context.close();
  return { pages: results, errors };
}

const report = {
  generatedAt: new Date().toISOString(),
  baseUrl,
  commit: gitCommit(),
  node: process.version,
  platform: `${process.platform}-${process.arch}`,
  playwright: requireFromVitals("playwright/package.json").version,
  axe: requireFromVitals("axe-core/package.json").version,
  browsers: [],
};

for (const name of BROWSERS) {
  const launcher = playwright[name];
  let browser;
  try {
    browser = await launcher.launch();
  } catch (error) {
    report.browsers.push({
      name,
      status: "unavailable",
      reason: String(error).split("\n")[0],
    });
    continue;
  }
  const version = browser.version();
  const axe = await axeMatrix(browser, name);
  const csp = await cspStatus(browser);
  const keyboard = await keyboardRun(browser);
  const noJs = await noJsRun(browser);
  report.browsers.push({
    name,
    status: "ran",
    version,
    axe: {
      critical: axe.critical,
      serious: axe.serious,
      combinations: axe.combinations,
    },
    csp,
    keyboard,
    noJs,
  });
  await browser.close();
}

writeFileSync(
  path.join(outDir, "g1_evidence.json"),
  JSON.stringify(report, null, 2),
);

for (const browser of report.browsers) {
  if (browser.status !== "ran") {
    console.log(`${browser.name}: unavailable — ${browser.reason}`);
    continue;
  }
  const noJsOk = browser.noJs.pages.every(
    (page) =>
      page.checks.statusOk &&
      page.checks.heading &&
      page.checks.canonical &&
      page.checks.robots &&
      page.checks.description &&
      page.checks.links > 0 &&
      page.checks.scripts === 0,
  );
  const errorsOk = browser.noJs.errors.every(
    (item) => item.status === item.expected && item.content,
  );
  console.log(
    [
      `${browser.name} ${browser.version}`,
      `axe critical=${browser.axe.critical} serious=${browser.axe.serious} (${browser.axe.combinations.length} runs)`,
      `keyboard status=${browser.keyboard.status} skipFirst=${browser.keyboard.skipLinkFirst} focusVisible=${browser.keyboard.skipLinkFocusVisible} enter=${Boolean(browser.keyboard.enterActivation)} back=${Boolean(browser.keyboard.backUrl)} forward=${Boolean(browser.keyboard.forwardUrl)} trapped=${browser.keyboard.focusTrap.trapped}`,
      `noJS content=${noJsOk} errors=${errorsOk}`,
      `TT=${browser.csp.trustedTypesSupported ? (browser.csp.trustedTypesEnforced ? "enforced" : "supported-not-enforced") : "unsupported"} styleAttrBlocked=${browser.csp.styleAttrBlocked} COEP=${browser.csp.coep ?? "absent"}`,
    ].join(" | "),
  );
}
