#!/usr/bin/env node
/**
 * P6-2 browser evidence for the origin-bridge handshake on the messaging origin.
 *
 * Dev/evidence tooling. Playwright is installed outside the workspace lockfile,
 * next to the baseline vitals adapter (same as the P5-3/G1 evidence):
 *
 *   npm --prefix tools/baseline/vitals install --no-save --no-package-lock playwright
 *   ./tools/baseline/vitals/node_modules/.bin/playwright install chromium firefox webkit
 *
 * The harness starts three processes itself:
 *   - a stub `flora-api` (`/api/auth/me`, `/api/messaging/unread-count`),
 *   - the real `social-web-server` shell (dev session, messaging origin),
 *   - the real `social-messaging-server` (chat route group assets).
 *
 * A shell-origin harness document (served by Playwright interception) embeds the
 * messaging page in an iframe, requests a ticket through the real shell
 * endpoint (dev cookie + CSRF injected by request interception) and posts it to
 * the iframe. The chat entry exchanges the ticket, probes the proxy and updates
 * the shell-owned status nodes. The run also proves the negative paths: a
 * self-posted message is ignored, a top-level chat tab has no shell peer, the
 * ticket never appears in a URL, and `bridge:lock` clears the token.
 *
 * Usage:
 *   cargo build -p social-web-server -p social-messaging-server
 *   node tools/wasm_assets.mjs --profile release --features chat \
 *     --route-group messaging --out artifacts/p6_2/chat-assets \
 *     --target-dir target/p6_2_wasm
 *   node tools/p6_2/bridge_e2e.mjs --out artifacts/p6_2
 */

import { execFileSync, spawn } from "node:child_process";
import { createRequire } from "node:module";
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import net from "node:net";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, "..", "..");
const requireFromVitals = createRequire(
  path.join(repoRoot, "tools", "baseline", "vitals", "package.json"),
);
const playwright = requireFromVitals("playwright");

const SESSION_ID = "p6-2b-session";
const ACCESS_TOKEN = "p6-2b-access";
const CSRF = "p6-2b-csrf";
const UNREAD = 3;

function valueOf(flag) {
  const index = process.argv.indexOf(flag);
  return index >= 0 ? process.argv[index + 1] : undefined;
}

function hasFlag(flagName) {
  return process.argv.includes(flagName);
}

const outDir = path.resolve(repoRoot, valueOf("--out") ?? "artifacts/p6_2");
const assetsDir = path.resolve(
  repoRoot,
  valueOf("--assets") ?? "artifacts/p6_2/chat-assets",
);
const requestedBrowsers = (valueOf("--browsers") ?? "chromium,firefox,webkit")
  .split(",")
  .map((name) => name.trim())
  .filter(Boolean);

function binary(name) {
  return path.join(
    repoRoot,
    "target",
    "debug",
    process.platform === "win32" ? `${name}.exe` : name,
  );
}

function run(command, args) {
  execFileSync(command, args, {
    cwd: repoRoot,
    stdio: "inherit",
  });
}

function freePort() {
  return new Promise((resolve, reject) => {
    const server = net.createServer();
    server.on("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
  });
}

async function waitForOk(url, timeoutMs = 30000) {
  const started = Date.now();
  while (Date.now() - started < timeoutMs) {
    try {
      const response = await fetch(url);
      if (response.ok) return response;
    } catch {
      /* the listener is still starting */
    }
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error(`${url} did not become ready`);
}

function capture(child, label) {
  child.stdout.on("data", (chunk) => {
    const text = String(chunk).trim();
    if (text) console.log(`[${label}] ${text}`);
  });
  child.stderr.on("data", (chunk) => {
    const text = String(chunk).trim();
    if (text) console.error(`[${label}] ${text}`);
  });
}

function startStub() {
  const requests = [];
  const server = http.createServer((request, response) => {
    requests.push({
      method: request.method,
      url: request.url,
      authorization: request.headers.authorization ?? "",
      origin: request.headers.origin ?? "",
    });
    const authorized =
      request.headers.authorization === `Bearer ${ACCESS_TOKEN}`;
    if (request.url === "/api/auth/me" && authorized) {
      response.writeHead(200, { "content-type": "application/json" });
      response.end(
        JSON.stringify({
          userUuid: "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d",
          username: "alice",
          displayName: "Alice",
          status: "",
          phone: "",
          email: "alice@example.org",
          followersCount: 1,
          followingCount: 2,
          accountBlocked: false,
        }),
      );
      return;
    }
    if (request.url === "/api/messaging/unread-count" && authorized) {
      response.writeHead(200, { "content-type": "application/json" });
      response.end(JSON.stringify({ unreadCount: UNREAD }));
      return;
    }
    response.writeHead(authorized ? 404 : 401, {
      "content-type": "application/json",
    });
    response.end(JSON.stringify({ error: "stub" }));
  });
  return { server, requests };
}

function harnessHtml(messagingOrigin) {
  return `<!DOCTYPE html>
<html lang="en">
<head><meta charset="utf-8"><title>bridge harness</title></head>
<body>
<iframe id="chat" src="${messagingOrigin}/messages" width="900" height="640"></iframe>
<script>
const MSG = ${JSON.stringify(messagingOrigin)};
const frame = document.getElementById("chat");
window.__events = [];
window.addEventListener("message", async (event) => {
  if (event.origin !== MSG || event.source !== frame.contentWindow) return;
  window.__events.push(event.data);
  let data = event.data;
  if (typeof data === "string") {
    try { data = JSON.parse(data); } catch { return; }
  }
  if (!data || data.type !== "bridge:ready") return;
  const response = await fetch("/api/bridge/ticket", {
    method: "POST",
    credentials: "same-origin",
    headers: { "x-flora-csrf": ${JSON.stringify(CSRF)} },
  });
  if (!response.ok) {
    window.__ticketStatus = response.status;
    return;
  }
  const grant = await response.json();
  window.__grant = grant;
  frame.contentWindow.postMessage(
    JSON.stringify({ type: "bridge:ticket", ticket: grant.ticket, exp: grant.exp }),
    MSG,
  );
});
window.__lock = () =>
  frame.contentWindow.postMessage(JSON.stringify({ type: "bridge:lock" }), MSG);
window.__selfLock = () =>
  window.postMessage(JSON.stringify({ type: "bridge:lock" }), "*");
window.addEventListener("unhandledrejection", (event) => {
  window.__rejection = String(event.reason);
});
</script>
</body>
</html>`;
}

async function runBrowser(browserName, shellOrigin, messagingOrigin) {
  const launcher = playwright[browserName];
  if (!launcher) return { browser: browserName, status: "unavailable" };
  let browser;
  try {
    const launchOptions = { headless: true };
    if (browserName === "chromium") {
      // Headless Chromium treats a document served by request interception as
      // an unknown address space and blocks the loopback iframe; the topology
      // itself is local-to-local on a developer machine.
      launchOptions.args = [
        "--disable-features=LocalNetworkAccessChecks,PrivateNetworkAccessChecks",
      ];
    }
    browser = await launcher.launch(launchOptions);
  } catch (error) {
    return {
      browser: browserName,
      status: "unavailable",
      reason: String(error && error.message ? error.message : error),
    };
  }
  const consoleErrors = [];
  const ticketUrls = [];
  const checks = {};
  try {
    const context = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    const page = await context.newPage();
    page.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    page.on("request", (request) => {
      if (request.url().includes("/api/bridge/"))
        ticketUrls.push(request.url());
    });
    page.on("requestfailed", (request) => {
      console.error(
        `request failed: ${request.url()} ${JSON.stringify(request.failure())}`,
      );
    });
    await page.route("**/__harness", (route) =>
      route.fulfill({
        status: 200,
        contentType: "text/html",
        headers: {
          "content-security-policy": `default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' data:; frame-src ${messagingOrigin}; connect-src 'self'`,
        },
        body: harnessHtml(messagingOrigin),
      }),
    );
    await page.route("**/api/bridge/ticket", async (route) => {
      const response = await route.fetch({
        headers: {
          ...route.request().headers(),
          cookie: `__Host-flora_refresh=${SESSION_ID}; __Host-flora_csrf=${CSRF}`,
        },
      });
      await route.fulfill({ response });
    });

    await page.goto(`${shellOrigin}/__harness`);
    const element = await page.waitForSelector("#chat");
    const chat = await element.contentFrame();
    if (!chat) throw new Error("messaging iframe did not load");
    const frameConsole = [];
    chat.on("console", (message) =>
      frameConsole.push(`${message.type()}: ${message.text()}`),
    );
    try {
      await chat.waitForSelector('html[data-flora-bridge="connected"]', {
        timeout: 20000,
      });
    } catch (error) {
      const debug = await page.evaluate(() => ({
        events: window.__events ?? [],
        ticketStatus: window.__ticketStatus ?? null,
        grant: window.__grant ?? null,
        rejection: window.__rejection ?? null,
      }));
      const state = await chat
        .evaluate(() => ({
          url: location.href,
          state: document.documentElement.getAttribute("data-flora-bridge"),
          hydrated: document.documentElement.getAttribute(
            "data-flora-hydrated",
          ),
          status: document.getElementById("flora-bridge-status")?.textContent,
          script: document.querySelector("script[data-flora-entry-abi]")?.src,
        }))
        .catch((error) => ({ evaluateError: String(error) }));
      console.error(
        JSON.stringify(
          { debug, state, frameConsole, ticketUrls, consoleErrors },
          null,
          2,
        ),
      );
      throw error;
    }
    checks.connected = true;
    checks.statusLabel = await chat
      .locator("#flora-bridge-status")
      .textContent();
    checks.unreadCount = await chat
      .locator("#flora-bridge-unread")
      .textContent();
    checks.unreadVisible = await chat
      .locator("#flora-bridge-unread")
      .isVisible();
    checks.unreadAria = await chat
      .locator("#flora-bridge-unread")
      .getAttribute("aria-label");
    const grant = await page.evaluate(() => window.__grant ?? null);
    checks.ticketGranted = Boolean(grant && grant.ticket);
    checks.ticketInUrlAbsent = ticketUrls.every(
      (url) => !grant || !url.includes(grant.ticket),
    );
    checks.iframeUrlClean = !(await chat.url()).includes("ticket");

    // A message posted by the document itself is not from the shell window.
    await page.evaluate(() => window.__selfLock());
    await chat.waitForTimeout(150);
    checks.selfLockIgnored =
      (await chat.getAttribute("html", "data-flora-bridge")) === "connected";

    await page.evaluate(() => window.__lock());
    await chat.waitForSelector('html[data-flora-bridge="locked"]', {
      timeout: 10000,
    });
    await chat.waitForTimeout(100);
    checks.locked = true;
    checks.unreadHiddenAfterLock = !(await chat
      .locator("#flora-bridge-unread")
      .isVisible());
    await context.close();

    // A top-level chat tab has no shell peer, so the handshake cannot start.
    const standalone = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    const top = await standalone.newPage();
    await top.goto(`${messagingOrigin}/messages`);
    await top.waitForSelector('html[data-flora-bridge="error"]', {
      timeout: 10000,
    });
    checks.topLevelWithoutShell = true;
    await standalone.close();
  } finally {
    await browser.close();
  }
  checks.noConsoleErrors = consoleErrors.length === 0;
  checks.consoleErrors = consoleErrors;
  const passed =
    checks.connected &&
    checks.statusLabel === "Connected" &&
    checks.unreadCount === String(UNREAD) &&
    checks.unreadVisible &&
    checks.unreadAria === "Unread messages" &&
    checks.ticketGranted &&
    checks.ticketInUrlAbsent &&
    checks.iframeUrlClean &&
    checks.selfLockIgnored &&
    checks.locked &&
    checks.unreadHiddenAfterLock &&
    checks.topLevelWithoutShell &&
    checks.noConsoleErrors;
  return { browser: browserName, status: "ran", passed, checks };
}

async function main() {
  if (!existsSync(path.join(assetsDir, "manifest.json"))) {
    throw new Error(`missing chat assets at ${assetsDir}`);
  }
  if (!hasFlag("--no-build")) {
    run("cargo", [
      "build",
      "-p",
      "social-web-server",
      "-p",
      "social-messaging-server",
    ]);
  }
  const shellPort = await freePort();
  const messagingPort = await freePort();
  const stubPort = await freePort();
  const shellOrigin = `http://127.0.0.1:${shellPort}`;
  const messagingOrigin = `http://127.0.0.1:${messagingPort}`;
  const stubOrigin = `http://127.0.0.1:${stubPort}`;

  const stub = startStub();
  await new Promise((resolve) =>
    stub.server.listen(stubPort, "127.0.0.1", resolve),
  );

  const shell = spawn(binary("social-web-server"), [], {
    cwd: repoRoot,
    env: {
      ...process.env,
      SHELL_LISTEN: `127.0.0.1:${shellPort}`,
      SHELL_PUBLIC_ORIGIN: shellOrigin,
      FLORA_API_INTERNAL_BASE: stubOrigin,
      SHELL_MESSAGING_ORIGIN: messagingOrigin,
      SHELL_DEV_SESSION_ID: SESSION_ID,
      SHELL_DEV_ACCESS_TOKEN: ACCESS_TOKEN,
      SHELL_BRIDGE_RATE_LIMIT: "120",
    },
  });
  capture(shell, "shell");
  const messaging = spawn(binary("social-messaging-server"), [], {
    cwd: repoRoot,
    env: {
      ...process.env,
      MESSAGING_LISTEN: `127.0.0.1:${messagingPort}`,
      MESSAGING_PUBLIC_ORIGIN: messagingOrigin,
      SHELL_PUBLIC_ORIGIN: shellOrigin,
      MESSAGING_WASM_ASSETS_DIR: assetsDir,
    },
  });
  capture(messaging, "messaging");

  try {
    await waitForOk(`${shellOrigin}/health`);
    await waitForOk(`${messagingOrigin}/health`);
    const probe = await fetch(`${messagingOrigin}/messages`);
    console.log(
      `probe /messages: ${probe.status} ${probe.headers.get("content-security-policy")}`,
    );
    const results = [];
    for (const browserName of requestedBrowsers) {
      results.push(await runBrowser(browserName, shellOrigin, messagingOrigin));
    }
    const report = {
      slice: "P6-2b-bridge",
      shellOrigin,
      messagingOrigin,
      results,
      passed: results.every(
        (result) => result.status !== "ran" || result.passed,
      ),
      stubRequests: stub.requests,
    };
    mkdirSync(outDir, { recursive: true });
    writeFileSync(
      path.join(outDir, "bridge_e2e.json"),
      `${JSON.stringify(report, null, 2)}\n`,
    );
    console.log(JSON.stringify(report, null, 2));
    if (!report.passed) process.exitCode = 1;
  } finally {
    messaging.kill();
    shell.kill();
    stub.server.close();
  }
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
