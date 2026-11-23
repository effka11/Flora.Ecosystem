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
// Playwright is installed outside the workspace lockfile, next to the baseline
// vitals adapter. A missing engine is reported as `unavailable`, never
// substituted.

import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, "..", "..");
const requireFromVitals = createRequire(
  path.join(repoRoot, "tools", "baseline", "vitals", "package.json"),
);
const playwright = requireFromVitals("playwright");

const baseUrl = valueOf("--base-url") ?? "http://127.0.0.1:8081";
const outDir = path.resolve(
  repoRoot,
  valueOf("--out") ?? path.join("artifacts", "p5-3", "ax-smoke"),
);
const includeCrossBrowser = !process.argv.includes("--chromium-only");
mkdirSync(outDir, { recursive: true });

const LOCALES = [
  { id: "en", header: "en" },
  { id: "ru", header: "ru" },
  { id: "ar", header: "ar" },
];
const ROUTES = ["/feed", "/profile/alice", "/people", "/rules"];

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
    for (const locale of LOCALES) {
      const context = await browser.newContext({
        extraHTTPHeaders: { "Accept-Language": locale.header },
      });
      try {
        const page = await context.newPage();
        for (const route of ROUTES) {
          const response = await page.goto(`${baseUrl}${route}`, {
            waitUntil: "domcontentloaded",
          });
          const tree = await page.locator("body").ariaSnapshot();
          const skipLinkTree = await page
            .locator(".flora-skip-link")
            .ariaSnapshot();
          const audit = auditSnapshot(tree, skipLinkTree);
          const combination = {
            locale: locale.id,
            route,
            status: response?.status() ?? null,
            lang: await page.getAttribute("html", "lang"),
            dir: await page.getAttribute("html", "dir"),
            audit,
            structureOk: structureOk(audit),
          };
          if (name === "chromium") {
            combination.axTree = await chromiumAxTree(page);
          }
          result.combinations.push(combination);
        }
      } finally {
        await context.close();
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
  const report = {
    generatedAt: new Date().toISOString(),
    commit: gitCommit(),
    baseUrl,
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
    const ok = result.combinations.filter(
      (combination) => combination.structureOk,
    ).length;
    const unnamed = result.combinations.reduce(
      (sum, combination) => sum + combination.audit.unnamedLinks,
      0,
    );
    const keyboard = result.keyboard;
    lines.push(
      `${name} ${result.version}: AX structure ${ok}/${total}, unnamedLinks=${unnamed}; ` +
        `tab=${keyboard.firstTab.tag ?? "null"}${keyboard.firstTab.className ? `(${keyboard.firstTab.className})` : ""} ` +
        `skipFocus=${keyboard.skipFocus.focused}/${keyboard.skipFocus.focusVisible} ` +
        `skipEnter=${keyboard.skipActivation.hash}/${keyboard.skipActivation.focus.id ?? keyboard.skipActivation.focus.tag} ` +
        `linkEnter=${keyboard.linkActivation.path}`,
    );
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
      (result.combinations.some((combination) => !combination.structureOk) ||
        !result.keyboard.skipActivation.hash.includes("#flora-main") ||
        result.keyboard.skipActivation.focus.id !== "flora-main" ||
        result.keyboard.linkActivation.path !== "/profile/alice"),
  );
  if (failed) {
    process.exitCode = 1;
  }
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
