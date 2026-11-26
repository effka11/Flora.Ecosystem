#!/usr/bin/env node
/**
 * P6-2 browser evidence for the origin bridge: shell opener, chat handshake,
 * renewal, lock and token expiry.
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
 * Scenarios per engine:
 *   - opener: the real shell `/messages` page frames the messaging origin,
 *     mints a ticket through the real endpoint (dev cookie + CSRF injected by
 *     request interception), the chat connects, renewal mints a second ticket,
 *     `bridge:lock` clears the token, an anonymous visit is sent to `/login`;
 *   - harness: a shell-origin document posts the ticket itself and proves the
 *     negative paths — a self-posted message is ignored, a top-level chat tab
 *     has no shell peer, the ticket never appears in a URL;
 *   - expiry: the exchange response is rewritten to a 3-second token, renewal
 *     is muted, and the chat must lock at expiry instead of keeping a dead
 *     token;
 *   - idle: the messaging document's idle lease is shortened to a few seconds;
 *     the open keys close on inactivity (plaintext dropped, composer locked)
 *     while the bridge token stays alive, and an empty unlock restores them;
 *   - paging: two conversation pages and two thread pages through the bridge;
 *     cursors travel as escaped query values, a list refresh keeps the page the
 *     user already opened, and an older page is prepended without a jump;
 *   - popup: the separate-window topology - `/messages` is served with
 *     `COOP: same-origin-allow-popups`, the opener opens the messaging origin
 *     itself, the popup keeps `window.opener`, renewal goes through it, closing
 *     it restores the embedded frame, a blocked popup leaves the frame intact
 *     and a mint failure locks the popup it could not vouch for.
 *   - voice: the composer records a take with the fake device, the live level
 *     meter follows the capture signal, the encrypted asset is uploaded through
 *     the bridge, bound in the send request and the voice bubble
 *     fetches/decrypts/plays it on demand (`P6-2r`).
 *   - photo: the composer picks a PNG through the real hidden file input, the
 *     shell re-encodes it to a bounded JPEG, uploads the ciphertext, binds
 *     `imageAssetUuids` and the photo bubble opens it through the bridge.
 *   - collage: the multi-file picker stages two photos, the explicit stage
 *     control sends one message with both image blocks, and both bubbles open
 *     independently (`P6-2q`).
 *   - devices: the first shell login migrates the legacy binding into the key
 *     registry, the panel shows the current active device, the browser takes its
 *     own per-device identity on request (`P6-2z`), and a pending device seeded by
 *     the stub is approved by it (`P6-2u`).
 *   - recovery: a second browser without E2E material cannot open the old
 *     password backup, enrolls a pending identity, survives a reload, waits for
 *     the trusted device to approve it and to send the recovery key, then
 *     finishes `unlock-complete` with the new password and opens the chat
 *     (`P6-2y`).
 *
 * Usage:
 *   cargo build -p social-web-server -p social-messaging-server
 *   node tools/wasm_assets.mjs --profile release --features chat \
 *     --route-group messaging --out artifacts/p6_2/chat-assets \
 *     --target-dir target/p6_2_wasm
 *   node tools/p6_2/bridge_e2e.mjs --out artifacts/p6_2 \
 *     [--browsers chromium,firefox,webkit] [--scenarios tabs,tabs-renew]
 *
 * The chat a11y gate injects axe-core from the vitals tooling into the messaging
 * frame; when it is missing, install it next to Playwright:
 *   npm --prefix tools/baseline/vitals install --no-save --no-package-lock axe-core
 */

import { execFileSync, spawn } from "node:child_process";
import { createRequire } from "node:module";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import net from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  ALICE,
  BOB,
  BOB_CONVERSATION,
  BOB_MESSAGE,
  CAROL_CONVERSATION,
  MY_MESSAGE,
  LIVE_NOTIFICATION,
  LIVE_NOTIFICATION_TEXT,
  LIVE_TEXT,
  PAGING_CONVERSATIONS_CURSOR,
  PAGING_MESSAGES_CURSOR,
  SENT_TEXT,
  startStub,
} from "./bridge_e2e_stub.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, "..", "..");
const requireFromVitals = createRequire(
  path.join(repoRoot, "tools", "baseline", "vitals", "package.json"),
);
const playwright = requireFromVitals("playwright");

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

const axeSource = loadAxeSource();
if (!axeSource) {
  throw new Error(
    "axe-core is not installed: npm --prefix tools/baseline/vitals install --no-save --no-package-lock axe-core",
  );
}

async function runAxeOn(frame) {
  if (!axeSource) return { available: false };
  await frame.evaluate(axeSource);
  return frame.evaluate(async () => {
    const result = await window.axe.run(document, {
      runOnly: {
        type: "tag",
        values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"],
      },
    });
    return {
      available: true,
      count: result.violations.length,
      critical: result.violations.filter((v) => v.impact === "critical").length,
      serious: result.violations.filter((v) => v.impact === "serious").length,
      ids: result.violations.map((v) => v.id),
    };
  });
}

const SESSION_ID = "p6-2d-session";
const ACCESS_TOKEN = "p6-2d-access";
const CSRF = "p6-2d-csrf";
const COOKIE = `__Host-flora_refresh=${SESSION_ID}; __Host-flora_csrf=${CSRF}`;
const UNREAD = 3;
const EXPIRY_SECONDS = 3;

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
const requestedScenarios = (valueOf("--scenarios") ?? "")
  .split(",")
  .map((name) => name.trim())
  .filter(Boolean);

function scenarioSelected(name) {
  return requestedScenarios.length === 0 || requestedScenarios.includes(name);
}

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

async function waitForUnread(frame) {
  await frame.waitForSelector("#flora-bridge-unread:not([hidden])", {
    timeout: 20000,
  });
}

/**
 * Console noise the FSCP resolve legitimately produces: the browser logs a 404
 * for `GET key-backup` and for an unpublished own key. Those probes are part of
 * the state machine, not failures.
 */
function unexpectedConsole(messages) {
  return messages.filter((text) => !/404 \(Not Found\)/.test(text));
}

async function waitFor(predicate, timeoutMs, label) {
  const started = Date.now();
  while (Date.now() - started < timeoutMs) {
    if (predicate()) return;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  throw new Error(`${label} did not happen in ${timeoutMs} ms`);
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
window.__muteRenew = false;
async function mintAndPost() {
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
}
window.addEventListener("message", async (event) => {
  if (event.origin !== MSG || event.source !== frame.contentWindow) return;
  window.__events.push(event.data);
  let data = event.data;
  if (typeof data === "string") {
    try { data = JSON.parse(data); } catch { return; }
  }
  if (!data) return;
  if (data.type === "bridge:ready") {
    await mintAndPost();
    return;
  }
  if (data.type === "bridge:renew") {
    if (window.__muteRenew) return;
    await mintAndPost();
  }
});
window.__lock = () =>
  frame.contentWindow.postMessage(JSON.stringify({ type: "bridge:lock" }), MSG);
window.__logout = () =>
  frame.contentWindow.postMessage(JSON.stringify({ type: "bridge:logout" }), MSG);
window.__selfLock = () =>
  window.postMessage(JSON.stringify({ type: "bridge:lock" }), "*");
window.addEventListener("unhandledrejection", (event) => {
  window.__rejection = String(event.reason);
});
</script>
</body>
</html>`;
}

async function launch(browserName, { fakeMedia = false } = {}) {
  const launcher = playwright[browserName];
  if (!launcher) return { error: { status: "unavailable" } };
  try {
    const launchOptions = { headless: true };
    if (browserName === "chromium") {
      // Headless Chromium treats a document served by request interception as
      // an unknown address space and blocks the loopback iframe; the topology
      // itself is local-to-local on a developer machine.
      launchOptions.args = [
        "--disable-features=LocalNetworkAccessChecks,PrivateNetworkAccessChecks",
      ];
      if (fakeMedia) {
        launchOptions.args.push(
          "--use-fake-device-for-media-stream",
          "--use-fake-ui-for-media-stream",
        );
      }
    }
    if (browserName === "firefox" && fakeMedia) {
      launchOptions.firefoxUserPrefs = {
        "media.navigator.streams.fake": true,
        "media.navigator.permission.disabled": true,
      };
    }
    return { browser: await launcher.launch(launchOptions) };
  } catch (error) {
    return {
      error: {
        status: "unavailable",
        reason: String(error && error.message ? error.message : error),
      },
    };
  }
}

/// The real shell opener: `/messages` page, frame, ticket, renewal, lock, and
/// the real chat data plane through the bridge (P6-2f).
async function runOpenerBrowser(
  browserName,
  shellOrigin,
  messagingOrigin,
  stub,
) {
  stub.reset();
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "opener", ...error };
  const checks = {};
  const ticketUrls = [];
  const openerConsole = [];
  try {
    const context = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    const page = await context.newPage();
    page.on("console", (message) => {
      if (message.type() === "error") openerConsole.push(message.text());
    });
    page.on("request", (request) => {
      if (request.url().includes("/api/bridge/"))
        ticketUrls.push(request.url());
    });
    let ticketRequests = 0;
    await page.route(
      (url) => url.href === `${shellOrigin}/messages`,
      async (route) => {
        const response = await route.fetch({
          headers: { ...route.request().headers(), cookie: COOKIE },
        });
        await route.fulfill({ response });
      },
    );
    await page.route(`${shellOrigin}/api/bridge/ticket`, async (route) => {
      ticketRequests += 1;
      const response = await route.fetch({
        headers: { ...route.request().headers(), cookie: COOKIE },
      });
      await route.fulfill({ response });
    });

    await page.goto(`${shellOrigin}/messages`);
    checks.pageUrl = page.url();
    await page.waitForSelector('main[data-flora-opener="connected"]', {
      timeout: 20000,
    });
    checks.openerConnected = true;
    checks.statusLabel = await page
      .locator("#flora-opener-status")
      .textContent();

    const frameHandle = await page.waitForSelector("#flora-messaging-frame");
    const chat = await frameHandle.contentFrame();
    if (!chat) throw new Error("messaging iframe did not load");
    chat.on("console", (message) => {
      if (message.type() === "error") openerConsole.push(message.text());
    });
    await chat.waitForSelector('html[data-flora-bridge="connected"]', {
      timeout: 20000,
    });
    checks.chatConnected = true;
    await waitForUnread(chat);
    checks.unreadCount = await chat
      .locator("#flora-bridge-unread")
      .textContent();
    checks.unreadVisible = await chat
      .locator("#flora-bridge-unread")
      .isVisible();
    checks.frameSrc = await page
      .locator("#flora-messaging-frame")
      .getAttribute("src");
    checks.scriptIntegrity = await page.evaluate(() => {
      const script = document.querySelector(
        "script[src$='messages_opener.js']",
      );
      return script ? script.getAttribute("integrity") : null;
    });
    checks.ticketGranted = ticketRequests >= 1;

    // P6-2f: the conversation list and the thread are real data fetched through
    // the shell bridge. The stub rejects anything without the session Bearer, so
    // a rendered list also proves the proxy hop.
    await chat.waitForSelector(
      `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
      { timeout: 20000 },
    );
    checks.conversations = await chat
      .locator("#flora-chat-conversations button")
      .count();
    checks.firstConversation = await chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
      )
      .textContent();
    checks.secondConversation = await chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${CAROL_CONVERSATION}"]`,
      )
      .textContent();
    checks.listEmptyHidden = !(await chat
      .locator("#flora-chat-list-empty")
      .isVisible());
    checks.lockedPreview = await chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"] .flora-chat__conversation-preview`,
      )
      .textContent();
    checks.bobUnread = await chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"] .flora-chat__conversation-unread`,
      )
      .textContent();

    await chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
      )
      .click();
    await chat.waitForSelector("#flora-chat-thread li", { timeout: 20000 });
    checks.threadMessages = await chat.locator("#flora-chat-thread li").count();
    checks.threadTexts = await chat
      .locator("#flora-chat-thread .flora-chat__message-text")
      .allTextContents();
    checks.threadFrom = await chat
      .locator("#flora-chat-thread li")
      .evaluateAll((nodes) =>
        nodes.map((node) => node.getAttribute("data-from")),
      );
    checks.threadEmptyHidden = !(await chat
      .locator("#flora-chat-thread-empty")
      .isVisible());
    checks.peerName = await chat.locator("#flora-chat-peer-name").textContent();

    await waitFor(
      () =>
        stub.requests.some(
          (entry) =>
            entry.method === "POST" &&
            entry.url ===
              `/api/messaging/conversations/${BOB_CONVERSATION}/read`,
        ),
      10000,
      "read marker",
    );
    checks.readMarked = true;
    await chat.waitForSelector("#flora-bridge-unread", {
      state: "hidden",
      timeout: 10000,
    });
    checks.unreadHiddenAfterRead = true;
    checks.dataRequestsAuthorized = stub.requests
      .filter(
        (entry) =>
          (entry.url.startsWith("/api/messaging/") ||
            entry.url.includes("/e2e-public-key")) &&
          !entry.url.startsWith("/api/messaging/unread-count"),
      )
      .every((entry) => entry.authorization === `Bearer ${ACCESS_TOKEN}`);

    // P6-2g: the chat resolves the FSCP material through the bridge. A fresh
    // account creates and publishes its agreement key; the composer opens only
    // after that resolve said `ready`.
    await chat.waitForSelector('html[data-flora-unlock="ready"]', {
      timeout: 30000,
    });
    checks.unlockReady = true;
    checks.ownKeyPublished = stub.requests.some(
      (entry) =>
        entry.url === "/api/auth/me/e2e-public-key" &&
        entry.publicKeyBytes === 32,
    );
    checks.composerVisible = await chat
      .locator("#flora-chat-composer")
      .isVisible();
    checks.lockedPanelHidden = !(await chat
      .locator(".flora-chat__locked")
      .isVisible());
    checks.unlockStatus = await chat
      .locator("#flora-chat-unlock-status")
      .textContent();

    // Compose one message: the wire is built in wasm, validated structurally by
    // the stub and then decrypted back by the same entry for the thread.
    await chat.fill(`#flora-chat-composer-text`, SENT_TEXT);
    await chat.click(`#flora-chat-composer-send`);
    await waitFor(
      () => stub.state.wires.length === 1,
      30000,
      "one accepted FSCP wire",
    );
    const sentRequest = stub.requests.find(
      (entry) => entry.method === "POST" && entry.wireProblem !== undefined,
    );
    checks.wireAccepted = sentRequest?.wireProblem === "none";
    checks.wireBytes = stub.state.wires[0]?.bytes ?? 0;
    await chat.waitForFunction(
      (text) => {
        const items = document.querySelectorAll(
          "#flora-chat-thread li .flora-chat__message-text",
        );
        return items.length > 0 && items[items.length - 1].textContent === text;
      },
      SENT_TEXT,
      { timeout: 20000 },
    );
    checks.sentThreadText = await chat
      .locator("#flora-chat-thread li:last-child .flora-chat__message-text")
      .textContent();
    await chat.waitForFunction(
      ({ uuid, text }) => {
        const node = document.querySelector(
          `#flora-chat-conversations button[data-conversation="${uuid}"] .flora-chat__conversation-preview`,
        );
        return Boolean(node && node.textContent === text);
      },
      { uuid: BOB_CONVERSATION, text: SENT_TEXT },
      { timeout: 20000 },
    );
    checks.sentPreviewDecrypted = true;
    checks.composerCleared =
      (await chat.locator("#flora-chat-composer-text").inputValue()) === "";

    checks.bodyBackground = await chat.evaluate(
      () => getComputedStyle(document.body).backgroundColor,
    );
    checks.chatAxe = await runAxeOn(chat);

    // A renewal is chat → shell; posting it from the frame exercises the
    // opener's mint path without waiting for the 240-second timer.
    await chat.evaluate((origin) => {
      window.parent.postMessage(
        JSON.stringify({ type: "bridge:renew" }),
        origin,
      );
    }, shellOrigin);
    await waitFor(() => ticketRequests >= 2, 10000, "renewal ticket request");
    await chat.waitForTimeout(300);
    checks.renewalMintedTicket = true;
    checks.chatStillConnected =
      (await chat.getAttribute("html", "data-flora-bridge")) === "connected";
    checks.ticketInUrlAbsent = ticketUrls.every((url) => !url.includes("?"));

    // The shell may lock the surface at any time; the chat must drop the token.
    await page.evaluate((origin) => {
      const frame = document.getElementById("flora-messaging-frame");
      frame.contentWindow.postMessage(
        JSON.stringify({ type: "bridge:lock" }),
        origin,
      );
    }, messagingOrigin);
    await chat.waitForSelector('html[data-flora-bridge="locked"]', {
      timeout: 10000,
    });
    checks.locked = true;
    checks.unreadHiddenAfterLock = !(await chat
      .locator("#flora-bridge-unread")
      .isVisible());
    checks.unlockResetOnLock =
      (await chat.getAttribute("html", "data-flora-unlock")) === "waiting";
    checks.composerHiddenOnLock = !(await chat
      .locator("#flora-chat-composer")
      .isVisible());
    checks.lockedPanelVisibleOnLock = await chat
      .locator(".flora-chat__locked")
      .isVisible();
    // The chat acknowledges the lock; the opener repaints from that ack.
    await page.waitForSelector('main[data-flora-opener="error"]', {
      timeout: 10000,
    });
    checks.openerLockAck = true;
    await context.close();

    // Anonymous navigation is a hard redirect to the auth form.
    const anonymous = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    const visitor = await anonymous.newPage();
    await visitor.goto(`${shellOrigin}/messages`);
    await visitor.waitForURL(`${shellOrigin}/login`, { timeout: 10000 });
    checks.anonymousRedirectsToLogin = true;
    await anonymous.close();
  } finally {
    await browser.close();
  }
  checks.noConsoleErrors = unexpectedConsole(openerConsole).length === 0;
  checks.consoleErrors = openerConsole;
  checks.unexpectedConsoleErrors = unexpectedConsole(openerConsole);
  const passed =
    checks.openerConnected &&
    checks.statusLabel === "Chat is open." &&
    checks.chatConnected &&
    checks.unreadCount === String(UNREAD) &&
    checks.unreadVisible &&
    checks.frameSrc === `${messagingOrigin}/messages` &&
    Boolean(
      checks.scriptIntegrity && checks.scriptIntegrity.startsWith("sha384-"),
    ) &&
    checks.ticketGranted &&
    checks.conversations === 2 &&
    Boolean(
      checks.firstConversation &&
      checks.firstConversation.includes("Bob") &&
      checks.firstConversation.includes("Encrypted message") &&
      checks.firstConversation.includes(String(UNREAD)),
    ) &&
    Boolean(
      checks.secondConversation &&
      checks.secondConversation.includes("Carol") &&
      checks.secondConversation.includes("See you soon"),
    ) &&
    checks.listEmptyHidden &&
    checks.lockedPreview === "Encrypted message" &&
    Boolean(checks.bobUnread && checks.bobUnread.includes(String(UNREAD))) &&
    checks.threadMessages === 2 &&
    Array.isArray(checks.threadTexts) &&
    checks.threadTexts[0] === "Hello Bob" &&
    checks.threadTexts[1] === "Encrypted message" &&
    Array.isArray(checks.threadFrom) &&
    checks.threadFrom[0] === "me" &&
    checks.threadFrom[1] === "them" &&
    checks.threadEmptyHidden &&
    checks.peerName === "Bob" &&
    checks.readMarked &&
    checks.unreadHiddenAfterRead &&
    checks.dataRequestsAuthorized &&
    checks.unlockReady &&
    checks.ownKeyPublished &&
    checks.composerVisible &&
    checks.lockedPanelHidden &&
    checks.unlockStatus === "Encryption is unlocked." &&
    checks.wireAccepted &&
    checks.wireBytes > 0 &&
    checks.sentThreadText === SENT_TEXT &&
    checks.sentPreviewDecrypted &&
    checks.composerCleared &&
    checks.bodyBackground === "rgb(10, 10, 10)" &&
    checks.chatAxe.available &&
    checks.chatAxe.critical === 0 &&
    checks.chatAxe.serious === 0 &&
    checks.renewalMintedTicket &&
    checks.chatStillConnected &&
    checks.ticketInUrlAbsent &&
    checks.locked &&
    checks.unreadHiddenAfterLock &&
    checks.unlockResetOnLock &&
    checks.composerHiddenOnLock &&
    checks.lockedPanelVisibleOnLock &&
    checks.openerLockAck &&
    checks.anonymousRedirectsToLogin &&
    checks.noConsoleErrors;
  return {
    browser: browserName,
    scenario: "opener",
    status: "ran",
    passed,
    checks,
  };
}

/// The harness document: negative paths that the real opener cannot stage.
async function runHarnessBrowser(
  browserName,
  shellOrigin,
  messagingOrigin,
  stub,
) {
  stub.reset();
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "harness", ...error };
  const checks = {};
  const consoleErrors = [];
  const ticketUrls = [];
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
          cookie: COOKIE,
        },
      });
      await route.fulfill({ response });
    });

    await page.goto(`${shellOrigin}/__harness`);
    const element = await page.waitForSelector("#chat");
    const chat = await element.contentFrame();
    if (!chat) throw new Error("messaging iframe did not load");
    await chat.waitForSelector('html[data-flora-bridge="connected"]', {
      timeout: 20000,
    });
    checks.connected = true;
    await waitForUnread(chat);
    checks.unreadCount = await chat
      .locator("#flora-bridge-unread")
      .textContent();
    const grant = await page.evaluate(() => window.__grant ?? null);
    checks.ticketGranted = Boolean(grant && grant.ticket);
    checks.ticketInUrlAbsent = ticketUrls.every(
      (url) => !grant || !url.includes(grant.ticket),
    );
    checks.iframeUrlClean = !(await chat.url()).includes("ticket");

    // The harness ticket carries no account hint, so the chat refuses to guess
    // a key namespace and keeps the composer locked.
    await chat.waitForSelector('html[data-flora-unlock="unavailable"]', {
      timeout: 10000,
    });
    checks.unlockUnavailable = true;
    checks.composerHidden = !(await chat
      .locator("#flora-chat-composer")
      .isVisible());
    checks.lockedPanelVisible = await chat
      .locator(".flora-chat__locked")
      .isVisible();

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
    checks.lockAck = await page.evaluate(() =>
      (window.__events || []).some((data) => {
        try {
          return JSON.parse(data).type === "bridge:locked";
        } catch {
          return false;
        }
      }),
    );
    checks.unreadHiddenAfterLock = !(await chat
      .locator("#flora-bridge-unread")
      .isVisible());
    // Logout wipes the sealed profile and acknowledges only after the wipe.
    await page.evaluate(() => window.__logout());
    await page.waitForFunction(
      () =>
        (window.__events || []).some((data) => {
          try {
            return JSON.parse(data).type === "bridge:logged-out";
          } catch {
            return false;
          }
        }),
      null,
      { timeout: 10000 },
    );
    checks.logoutAck = true;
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
  checks.noConsoleErrors = unexpectedConsole(consoleErrors).length === 0;
  checks.consoleErrors = consoleErrors;
  const passed =
    checks.connected &&
    checks.unreadCount === String(UNREAD) &&
    checks.ticketGranted &&
    checks.ticketInUrlAbsent &&
    checks.iframeUrlClean &&
    checks.unlockUnavailable &&
    checks.composerHidden &&
    checks.lockedPanelVisible &&
    checks.selfLockIgnored &&
    checks.locked &&
    checks.lockAck &&
    checks.unreadHiddenAfterLock &&
    checks.logoutAck &&
    checks.topLevelWithoutShell &&
    checks.noConsoleErrors;
  return {
    browser: browserName,
    scenario: "harness",
    status: "ran",
    passed,
    checks,
  };
}

/// Renewal failure must lock at token expiry instead of keeping a dead token.
async function runExpiryBrowser(
  browserName,
  shellOrigin,
  messagingOrigin,
  stub,
) {
  stub.reset();
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "expiry", ...error };
  const checks = {};
  const consoleErrors = [];
  try {
    const context = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    const page = await context.newPage();
    page.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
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
          cookie: COOKIE,
        },
      });
      await route.fulfill({ response });
    });
    await page.route("**/api/bridge/exchange", async (route) => {
      const response = await route.fetch();
      const grant = await response.json();
      grant.exp = Math.floor(Date.now() / 1000) + EXPIRY_SECONDS;
      await route.fulfill({ response, json: grant });
    });

    await page.goto(`${shellOrigin}/__harness`);
    const element = await page.waitForSelector("#chat");
    const chat = await element.contentFrame();
    if (!chat) throw new Error("messaging iframe did not load");
    await chat.waitForSelector('html[data-flora-bridge="connected"]', {
      timeout: 20000,
    });
    checks.connected = true;
    // Stop answering renewals: the next token cannot be renewed.
    await page.evaluate(() => {
      window.__muteRenew = true;
    });
    await chat.waitForSelector('html[data-flora-bridge="locked"]', {
      timeout: 20000,
    });
    checks.lockedAtExpiry = true;
    checks.unreadHiddenAfterLock = !(await chat
      .locator("#flora-bridge-unread")
      .isVisible());
    await context.close();
  } finally {
    await browser.close();
  }
  checks.noConsoleErrors = consoleErrors.length === 0;
  checks.consoleErrors = consoleErrors;
  const passed =
    checks.connected &&
    checks.lockedAtExpiry &&
    checks.unreadHiddenAfterLock &&
    checks.noConsoleErrors;
  return {
    browser: browserName,
    scenario: "expiry",
    status: "ran",
    passed,
    checks,
  };
}

/// The idle lease closes open keys on inactivity while the bridge token stays
/// alive; an empty unlock reopens the sealed local profile.
async function runIdleBrowser(browserName, shellOrigin, messagingOrigin, stub) {
  stub.reset();
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "idle", ...error };
  const checks = {};
  const consoleErrors = [];
  let ticketRequests = 0;
  try {
    const context = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    const page = await context.newPage();
    page.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await page.route(
      (url) => url.href === `${shellOrigin}/messages`,
      async (route) => {
        const response = await route.fetch({
          headers: { ...route.request().headers(), cookie: COOKIE },
        });
        await route.fulfill({ response });
      },
    );
    await page.route(`${shellOrigin}/api/bridge/ticket`, async (route) => {
      ticketRequests += 1;
      const response = await route.fetch({
        headers: { ...route.request().headers(), cookie: COOKIE },
      });
      await route.fulfill({ response });
    });
    // The lease value is server-rendered; shortening it here keeps the evidence
    // fast without changing the production value.
    await context.route(
      (url) => url.href === `${messagingOrigin}/messages`,
      async (route) => {
        const response = await route.fetch();
        const body = (await response.text()).replace(
          'data-flora-idle-seconds="300"',
          'data-flora-idle-seconds="2"',
        );
        await route.fulfill({ response, body });
      },
    );

    await page.goto(`${shellOrigin}/messages`);
    const frameHandle = await page.waitForSelector("#flora-messaging-frame");
    const chat = await frameHandle.contentFrame();
    if (!chat) throw new Error("messaging iframe did not load");
    chat.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await chat.waitForSelector('html[data-flora-bridge="connected"]', {
      timeout: 20000,
    });
    await chat.waitForSelector('html[data-flora-unlock="ready"]', {
      timeout: 30000,
    });
    checks.unlockReady = true;
    checks.idleLeaseShortened =
      (await chat.getAttribute(
        "main#flora-main",
        "data-flora-idle-seconds",
      )) === "2";

    await chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
      )
      .click();
    await chat.waitForSelector("#flora-chat-thread li", { timeout: 20000 });
    checks.composerVisible = await chat
      .locator("#flora-chat-composer")
      .isVisible();
    await chat.fill("#flora-chat-composer-text", SENT_TEXT);
    await chat.click("#flora-chat-composer-send");
    await waitFor(
      () => stub.state.wires.length === 1,
      30000,
      "one accepted FSCP wire",
    );
    await chat.waitForFunction(
      (text) => {
        const items = document.querySelectorAll(
          "#flora-chat-thread li .flora-chat__message-text",
        );
        return items.length > 0 && items[items.length - 1].textContent === text;
      },
      SENT_TEXT,
      { timeout: 20000 },
    );
    checks.sentDecrypted = true;

    // A renewal resolves the same keys again; it must not restart the idle
    // clock, otherwise a renewing bridge would never idle-lock.
    await chat.evaluate((origin) => {
      window.parent.postMessage(
        JSON.stringify({ type: "bridge:renew" }),
        origin,
      );
    }, shellOrigin);
    await waitFor(() => ticketRequests >= 2, 10000, "renewal ticket request");
    checks.renewalMintedTicket = true;

    // No interaction from here: the two-second lease must close the keys while
    // the bridge token and the rendered conversations stay alive.
    await chat.waitForSelector('html[data-flora-unlock="idle"]', {
      timeout: 20000,
    });
    checks.idleLocked = true;
    checks.bridgeStayedConnected =
      (await chat.getAttribute("html", "data-flora-bridge")) === "connected";
    checks.composerHidden = !(await chat
      .locator("#flora-chat-composer")
      .isVisible());
    checks.unlockFormVisible = await chat
      .locator("#flora-chat-unlock-form")
      .isVisible();
    checks.idleLabel = await chat
      .locator("#flora-chat-unlock-status")
      .textContent();
    await chat.waitForFunction(
      (text) => {
        const items = document.querySelectorAll(
          "#flora-chat-thread li .flora-chat__message-text",
        );
        return Array.from(items).every((item) => item.textContent !== text);
      },
      SENT_TEXT,
      { timeout: 20000 },
    );
    checks.plaintextDropped = true;

    // The sealed local profile reopens without a password after the lease.
    await chat.click("#flora-chat-unlock-submit");
    await chat.waitForSelector('html[data-flora-unlock="ready"]', {
      timeout: 30000,
    });
    checks.unlockRestored = true;
    await chat.waitForFunction(
      (text) => {
        const items = document.querySelectorAll(
          "#flora-chat-thread li .flora-chat__message-text",
        );
        return Array.from(items).some((item) => item.textContent === text);
      },
      SENT_TEXT,
      { timeout: 20000 },
    );
    checks.plaintextRestored = true;
    checks.composerVisibleAfter = await chat
      .locator("#flora-chat-composer")
      .isVisible();
    checks.noConsoleErrors = unexpectedConsole(consoleErrors).length === 0;
    checks.consoleErrors = consoleErrors;
    await context.close();
  } finally {
    await browser.close();
  }
  const passed =
    checks.unlockReady &&
    checks.idleLeaseShortened &&
    checks.composerVisible &&
    checks.sentDecrypted &&
    checks.renewalMintedTicket &&
    checks.idleLocked &&
    checks.bridgeStayedConnected &&
    checks.composerHidden &&
    checks.unlockFormVisible &&
    Boolean(checks.idleLabel && checks.idleLabel.length > 0) &&
    checks.plaintextDropped &&
    checks.unlockRestored &&
    checks.plaintextRestored &&
    checks.composerVisibleAfter &&
    checks.noConsoleErrors;
  return {
    browser: browserName,
    scenario: "idle",
    status: "ran",
    passed,
    checks,
  };
}

/// Separate-window topology, staged by the real `/messages` opener.
async function runPopupBrowser(
  browserName,
  shellOrigin,
  messagingOrigin,
  stub,
) {
  stub.reset();
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "popup", ...error };
  const checks = {};
  const consoleErrors = [];
  const ticketUrls = [];

  const routeShell = async (page, state, tag = "page") => {
    page.on("console", (message) => {
      if (message.type() === "error")
        consoleErrors.push(`${tag}: ${message.text()}`);
    });
    page.on("request", (request) => {
      if (request.url().includes("/api/bridge/"))
        ticketUrls.push(request.url());
    });
    await page.route(
      (url) => url.href === `${shellOrigin}/messages`,
      async (route) => {
        const response = await route.fetch({
          headers: { ...route.request().headers(), cookie: COOKIE },
        });
        await route.fulfill({ response });
      },
    );
    await page.route(`${shellOrigin}/api/bridge/ticket`, async (route) => {
      if (state.failTickets) {
        await route.fulfill({
          status: 503,
          contentType: "application/json",
          body: JSON.stringify({ error: "stub" }),
        });
        return;
      }
      state.ticketRequests += 1;
      const response = await route.fetch({
        headers: { ...route.request().headers(), cookie: COOKIE },
      });
      await route.fulfill({ response });
    });
  };

  try {
    const context = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    const page = await context.newPage();
    const state = { ticketRequests: 0, failTickets: false };
    await routeShell(page, state);

    await page.goto(`${shellOrigin}/messages`);
    await page.waitForSelector('main[data-flora-opener="connected"]', {
      timeout: 20000,
    });
    checks.embeddedConnected = true;
    checks.popupControlVisible = await page
      .locator("#flora-messaging-popup")
      .isVisible();

    const [popup] = await Promise.all([
      page.waitForEvent("popup", { timeout: 20000 }),
      page.click("#flora-messaging-popup"),
    ]);
    popup.on("console", (message) => {
      if (message.type() === "error")
        consoleErrors.push(`popup: ${message.text()}`);
    });
    try {
      await popup.waitForSelector('html[data-flora-bridge="connected"]', {
        timeout: 20000,
      });
    } catch (error) {
      checks.popupUrl = popup.url();
      checks.popupBridge = await popup
        .getAttribute("html", "data-flora-bridge")
        .catch(() => null);
      checks.popupHasOpenerNow = await popup
        .evaluate(() => Boolean(window.opener))
        .catch(() => "unreadable");
      checks.popupStatus = await popup
        .locator("#flora-bridge-status")
        .textContent()
        .catch(() => null);
      checks.popupConsole = consoleErrors.slice(-6);
      checks.openerState = await page
        .getAttribute("#flora-main", "data-flora-opener")
        .catch(() => null);
      console.log(`[popup debug ${browserName}] ${JSON.stringify(checks)}`);
      throw error;
    }
    checks.popupConnected = true;
    checks.popupHasOpener = await popup.evaluate(() => Boolean(window.opener));
    await waitForUnread(popup);
    checks.frameDetached =
      (await page.getAttribute("#flora-messaging-frame", "src")) === null;
    checks.frameHidden = await page
      .locator("#flora-messaging-frame")
      .isHidden();
    checks.noteVisible = await page
      .locator("#flora-messaging-popup-note")
      .isVisible();
    checks.noteLabel = await page
      .locator("#flora-messaging-popup-note")
      .textContent();
    checks.statusLabel = await page
      .locator("#flora-opener-status")
      .textContent();
    checks.unreadCount = await popup
      .locator("#flora-bridge-unread")
      .textContent();

    // Renewal from a popup goes to `window.opener`; the opener must mint again
    // and answer the same window.
    const before = state.ticketRequests;
    await popup.evaluate((origin) => {
      window.opener.postMessage(
        JSON.stringify({ type: "bridge:renew" }),
        origin,
      );
    }, shellOrigin);
    await waitFor(
      () => state.ticketRequests > before,
      10000,
      "popup renewal ticket",
    );
    await popup.waitForTimeout(300);
    checks.popupRenewal =
      (await popup.getAttribute("html", "data-flora-bridge")) === "connected";

    // Closing the separate window brings the embedded surface back.
    await popup.close();
    await page.waitForFunction(
      () => {
        const frame = document.getElementById("flora-messaging-frame");
        const note = document.getElementById("flora-messaging-popup-note");
        return Boolean(
          frame && frame.getAttribute("src") && note && note.hidden,
        );
      },
      { timeout: 10000 },
    );
    checks.frameRestored =
      (await page.getAttribute("#flora-messaging-frame", "src")) ===
      `${messagingOrigin}/messages`;
    checks.noteHiddenAfterClose = await page
      .locator("#flora-messaging-popup-note")
      .isHidden();
    await page.waitForSelector('main[data-flora-opener="connected"]', {
      timeout: 20000,
    });
    checks.embeddedRestored = true;

    // A mint failure locks the separate window the opener could not vouch for.
    const [second] = await Promise.all([
      page.waitForEvent("popup", { timeout: 20000 }),
      page.click("#flora-messaging-popup"),
    ]);
    second.on("console", (message) => {
      if (message.type() === "error")
        consoleErrors.push(`second: ${message.text()}`);
    });
    await second.waitForSelector('html[data-flora-bridge="connected"]', {
      timeout: 20000,
    });
    state.failTickets = true;
    await second.evaluate((origin) => {
      window.opener.postMessage(
        JSON.stringify({ type: "bridge:renew" }),
        origin,
      );
    }, shellOrigin);
    await second.waitForSelector('html[data-flora-bridge="locked"]', {
      timeout: 10000,
    });
    checks.lockedOnMintFailure = true;
    await page.waitForSelector('main[data-flora-opener="error"]', {
      timeout: 10000,
    });
    checks.openerErrorState = true;
    checks.ticketInUrlAbsent = ticketUrls.every((url) => !url.includes("?"));
    await context.close();

    // A blocked popup must leave the embedded chat working and say why.
    const blocked = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    const blockedPage = await blocked.newPage();
    await blockedPage.addInitScript(() => {
      window.open = () => null;
    });
    const blockedState = {
      ticketRequests: 0,
      failTickets: false,
    };
    await routeShell(blockedPage, blockedState, "blocked");
    await blockedPage.goto(`${shellOrigin}/messages`);
    await blockedPage.waitForSelector('main[data-flora-opener="connected"]', {
      timeout: 20000,
    });
    await blockedPage.click("#flora-messaging-popup");
    await blockedPage.waitForSelector(
      "#flora-messaging-popup-note:not([hidden])",
      { timeout: 10000 },
    );
    checks.blockedNote =
      (await blockedPage
        .locator("#flora-messaging-popup-note")
        .textContent()) ===
      "Your browser blocked the window. Chat stays on this page.";
    checks.blockedKeepsFrame =
      (await blockedPage.getAttribute("#flora-messaging-frame", "src")) ===
      `${messagingOrigin}/messages`;
    await blocked.close();
  } finally {
    await browser.close();
  }
  // The deliberate ticket 503 is the only expected console noise.
  const unexpectedErrors = consoleErrors.filter(
    (text) =>
      !/503 \(Service Unavailable\)/.test(text) &&
      !/404 \(Not Found\)/.test(text),
  );
  checks.noConsoleErrors = unexpectedErrors.length === 0;
  checks.consoleErrors = consoleErrors;
  checks.unexpectedConsoleErrors = unexpectedErrors;
  const passed =
    checks.embeddedConnected &&
    checks.popupControlVisible &&
    checks.popupConnected &&
    checks.popupHasOpener &&
    checks.frameDetached &&
    checks.frameHidden &&
    checks.noteVisible &&
    checks.noteLabel === "Chat is open in a separate window." &&
    checks.statusLabel === "Chat is open." &&
    checks.unreadCount === String(UNREAD) &&
    checks.popupRenewal &&
    checks.embeddedRestored &&
    checks.frameRestored &&
    checks.noteHiddenAfterClose &&
    checks.lockedOnMintFailure &&
    checks.openerErrorState &&
    checks.ticketInUrlAbsent &&
    checks.blockedNote &&
    checks.blockedKeepsFrame &&
    checks.noConsoleErrors;
  return {
    browser: browserName,
    scenario: "popup",
    status: "ran",
    passed,
    checks,
  };
}

/// An initialized account with no local keys: the chat must ask for the account
/// password and report the missing backup instead of creating a second identity.
async function runRestoreBrowser(
  browserName,
  shellOrigin,
  messagingOrigin,
  stub,
) {
  stub.reset("backup");
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "restore", ...error };
  const checks = {};
  const consoleErrors = [];
  try {
    const context = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    const page = await context.newPage();
    page.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await page.route(
      (url) => url.href === `${shellOrigin}/messages`,
      async (route) => {
        const response = await route.fetch({
          headers: { ...route.request().headers(), cookie: COOKIE },
        });
        await route.fulfill({ response });
      },
    );
    await page.route(`${shellOrigin}/api/bridge/ticket`, async (route) => {
      const response = await route.fetch({
        headers: { ...route.request().headers(), cookie: COOKIE },
      });
      await route.fulfill({ response });
    });
    await page.goto(`${shellOrigin}/messages`);
    const frameHandle = await page.waitForSelector("#flora-messaging-frame");
    const chat = await frameHandle.contentFrame();
    if (!chat) throw new Error("messaging iframe did not load");
    chat.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await chat.waitForSelector('html[data-flora-bridge="connected"]', {
      timeout: 20000,
    });
    await chat.waitForSelector('html[data-flora-unlock="needs-password"]', {
      timeout: 30000,
    });
    checks.needsPassword = true;
    checks.formVisible = await chat
      .locator("#flora-chat-unlock-form")
      .isVisible();
    checks.composerHidden = !(await chat
      .locator("#flora-chat-composer")
      .isVisible());
    checks.noOwnKeyPublished = !stub.requests.some(
      (entry) => entry.url === "/api/auth/me/e2e-public-key",
    );

    await chat.fill("#flora-chat-unlock-password", "correct horse battery");
    await chat.click("#flora-chat-unlock-submit");
    await chat.waitForSelector('html[data-flora-unlock="no-backup"]', {
      timeout: 30000,
    });
    checks.noBackup = true;
    checks.formHiddenAfterSubmit = !(await chat
      .locator("#flora-chat-unlock-form")
      .isVisible());
    checks.noBackupLabel = await chat
      .locator("#flora-chat-unlock-status")
      .textContent();
    checks.backupRequested = stub.requests.some(
      (entry) =>
        entry.method === "GET" && entry.url === "/api/messaging/e2e/key-backup",
    );
    checks.noConsoleErrors = unexpectedConsole(consoleErrors).length === 0;
    checks.consoleErrors = consoleErrors;
    checks.passwordCleared =
      (await chat.locator("#flora-chat-unlock-password").inputValue()) === "";
    await context.close();
  } finally {
    await browser.close();
  }
  const passed =
    checks.needsPassword &&
    checks.formVisible &&
    checks.composerHidden &&
    checks.noOwnKeyPublished &&
    checks.noBackup &&
    checks.formHiddenAfterSubmit &&
    Boolean(checks.noBackupLabel && checks.noBackupLabel.length > 0) &&
    checks.backupRequested &&
    checks.passwordCleared &&
    checks.noConsoleErrors;
  return {
    browser: browserName,
    scenario: "restore",
    status: "ran",
    passed,
    checks,
  };
}

/// Device registry panel (`P6-2u`/`P6-2w`): the first shell login migrates the
/// legacy bindings into the device registry, the panel lists this browser as the
/// active current device, a seeded pending device is approved after a
/// fingerprint confirmation, and the active row receives the D2D recovery
/// envelope after its own confirmation.
async function runDevicesBrowser(
  browserName,
  shellOrigin,
  messagingOrigin,
  stub,
) {
  stub.reset("fresh");
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "devices", ...error };
  const checks = {};
  const consoleErrors = [];
  try {
    const context = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    await context.route(
      (url) => url.href === `${shellOrigin}/messages`,
      async (route) => {
        const response = await route.fetch({
          headers: { ...route.request().headers(), cookie: COOKIE },
        });
        await route.fulfill({ response });
      },
    );
    await context.route(`${shellOrigin}/api/bridge/ticket`, async (route) => {
      const response = await route.fetch({
        headers: { ...route.request().headers(), cookie: COOKIE },
      });
      await route.fulfill({ response });
    });
    const page = await context.newPage();
    page.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await page.goto(`${shellOrigin}/messages`);
    await page.waitForSelector('main[data-flora-opener="connected"]', {
      timeout: 30000,
    });
    const frameHandle = await page.waitForSelector("#flora-messaging-frame");
    let chat = await frameHandle.contentFrame();
    if (!chat) throw new Error("messaging iframe did not load");
    chat.on("console", (message) => {
      if (message.type() === "error")
        consoleErrors.push(`chat: ${message.text()}`);
    });
    await chat.waitForSelector('html[data-flora-bridge="connected"]', {
      timeout: 30000,
    });
    await chat.waitForSelector('html[data-flora-unlock="ready"]', {
      timeout: 30000,
    });
    await chat.waitForSelector("#flora-chat-devices:not([hidden])", {
      timeout: 30000,
    });
    await chat.waitForSelector(
      '#flora-chat-devices[data-flora-devices="active"]',
      { timeout: 30000 },
    );
    checks.migrated = stub.requests.some(
      (entry) =>
        entry.method === "POST" &&
        entry.url.endsWith("/devices/migrate-legacy"),
    );
    checks.singleDevice =
      (await chat.locator("#flora-chat-devices-list li").count()) === 1;
    checks.currentMarked =
      (await chat
        .locator("#flora-chat-devices-list li .flora-chat__device-current")
        .count()) === 1;

    // --- `P6-2z`: the legacy browser takes its own device identity on request.
    checks.convertOffered =
      (await chat.locator("#flora-chat-devices-convert").isVisible()) &&
      (await chat.locator("#flora-chat-devices-convert-hint").isVisible());
    const legacyUuid = stub.state.legacyDeviceUuid;
    await chat.click("#flora-chat-devices-convert");
    await chat.waitForFunction(
      () =>
        (
          document.querySelector("#flora-chat-devices-error")?.textContent ?? ""
        ).includes("own key"),
      undefined,
      { timeout: 30000 },
    );
    checks.converted = true;
    checks.convertRequest =
      stub.requests.some(
        (entry) =>
          entry.method === "POST" && entry.url.endsWith("/devices/pending"),
      ) &&
      stub.requests.some(
        (entry) =>
          entry.method === "POST" &&
          entry.url.includes("/devices/") &&
          entry.url.endsWith("/approve"),
      );
    await chat.waitForFunction(
      () =>
        document.querySelectorAll("#flora-chat-devices-list li").length === 2,
      undefined,
      { timeout: 30000 },
    );
    const convertedUuid = await chat
      .locator("#flora-chat-devices-list li .flora-chat__device-current")
      .evaluate((node) => node.closest("li")?.getAttribute("data-device"));
    checks.convertedRow =
      Boolean(convertedUuid) && convertedUuid !== legacyUuid;

    // --- The converted profile survives a reload and stops offering the action.
    await page.reload();
    await page.waitForSelector('main[data-flora-opener="connected"]', {
      timeout: 30000,
    });
    const reloadedHandle = await page.waitForSelector("#flora-messaging-frame");
    const reloaded = await reloadedHandle.contentFrame();
    if (!reloaded) throw new Error("messaging iframe did not load");
    reloaded.on("console", (message) => {
      if (message.type() === "error")
        consoleErrors.push(`chat: ${message.text()}`);
    });
    await reloaded.waitForSelector('html[data-flora-bridge="connected"]', {
      timeout: 30000,
    });
    await reloaded.waitForSelector('html[data-flora-unlock="ready"]', {
      timeout: 30000,
    });
    await reloaded.waitForSelector(
      '#flora-chat-devices[data-flora-devices="active"]',
      { timeout: 30000 },
    );
    checks.convertPersisted = await reloaded
      .locator("#flora-chat-devices-convert")
      .isHidden();
    checks.currentAfterReload =
      (await reloaded
        .locator(
          `#flora-chat-devices-list li[data-device="${convertedUuid}"] .flora-chat__device-current`,
        )
        .count()) === 1;
    chat = reloaded;

    const pending = stub.seedPendingDevice("Test phone");
    await chat.click("#flora-chat-devices-refresh");
    await chat.waitForSelector(
      `#flora-chat-devices-list li[data-device="${pending}"]`,
      { timeout: 30000 },
    );
    const row = chat.locator(
      `#flora-chat-devices-list li[data-device="${pending}"]`,
    );
    checks.pendingRow = (await row.getAttribute("data-status")) === "Pending";
    checks.pendingName = (await row.textContent())?.includes("Test phone");
    checks.approveButton =
      (await row.locator("[data-device-approve]").count()) === 1;
    checks.fingerprint = ((await row.textContent()) ?? "").includes(
      "Key fingerprint",
    );
    await row.locator("[data-device-approve]").click();
    await row
      .locator("[data-device-approve-confirm]")
      .waitFor({ timeout: 30000 });
    checks.confirmShown = true;
    await row.locator("[data-device-cancel]").click();
    await row.locator("[data-device-approve]").waitFor({ timeout: 30000 });
    checks.cancelReturns = true;
    await row.locator("[data-device-approve]").click();
    await row.locator("[data-device-approve-confirm]").click();
    await chat.waitForFunction(
      (uuid) => {
        const row = document.querySelector(
          `#flora-chat-devices-list li[data-device="${uuid}"]`,
        );
        return row?.getAttribute("data-status") === "Active";
      },
      pending,
      { timeout: 30000 },
    );
    checks.approved = true;
    checks.approveRequest = stub.requests.some(
      (entry) =>
        entry.method === "POST" &&
        entry.url.includes(`/devices/${pending}/approve`),
    );
    await row
      .locator("[data-device-recovery-confirm]")
      .waitFor({ timeout: 30000 });
    checks.recoveryConfirm = true;
    await row.locator("[data-device-recovery-confirm]").click();
    await chat.waitForFunction(
      () =>
        (
          document.querySelector("#flora-chat-devices-error")?.textContent ?? ""
        ).includes("Recovery key sent"),
      undefined,
      { timeout: 30000 },
    );
    checks.recoverySent = true;
    checks.recoveryRequest = stub.requests.some(
      (entry) =>
        entry.method === "POST" &&
        entry.url.includes(`/devices/${pending}/recover-key`),
    );
    const stored = stub.state.recoveryEnvelopes.get(pending);
    checks.recoveryEnvelope =
      typeof stored?.recoveryRequestId === "string" &&
      stored.sourceDeviceUuid !== "";
    checks.notice = (
      (await chat.locator("#flora-chat-devices-error").textContent()) ?? ""
    ).includes("Recovery key sent");
    const axe = await runAxeOn(chat);
    checks.axe = axe;
    checks.noConsoleErrors = unexpectedConsole(consoleErrors).length === 0;
    checks.consoleErrors = consoleErrors;
    await context.close();
  } finally {
    await browser.close();
  }
  const passed =
    checks.migrated &&
    checks.singleDevice &&
    checks.currentMarked &&
    checks.convertOffered &&
    checks.converted &&
    checks.convertRequest &&
    checks.convertedRow &&
    checks.convertPersisted &&
    checks.currentAfterReload &&
    checks.pendingRow &&
    checks.pendingName &&
    checks.approveButton &&
    checks.fingerprint &&
    checks.confirmShown &&
    checks.cancelReturns &&
    checks.approved &&
    checks.approveRequest &&
    checks.recoveryConfirm &&
    checks.recoverySent &&
    checks.recoveryRequest &&
    checks.recoveryEnvelope &&
    checks.notice &&
    checks.axe?.available === true &&
    checks.axe.critical === 0 &&
    checks.axe.serious === 0 &&
    checks.noConsoleErrors;
  return {
    browser: browserName,
    scenario: "devices",
    status: "ran",
    passed,
    checks,
  };
}

/// Target-side trusted-device recovery (`P6-2y`): a second browser that cannot
/// open the old password backup enrolls a pending identity, survives a reload,
/// waits for the trusted device to approve it and to relay the recovery key,
/// then finishes `unlock-complete` with the new password and opens the chat.
async function runRecoveryBrowser(
  browserName,
  shellOrigin,
  messagingOrigin,
  stub,
) {
  stub.reset("fresh");
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "recovery", ...error };
  const checks = {};
  const consoleErrors = [];
  let sourceContext;
  let targetContext;
  try {
    const routeShell = async (context) => {
      await context.route(
        (url) => url.href === `${shellOrigin}/messages`,
        async (route) => {
          const response = await route.fetch({
            headers: { ...route.request().headers(), cookie: COOKIE },
          });
          await route.fulfill({ response });
        },
      );
      await context.route(`${shellOrigin}/api/bridge/ticket`, async (route) => {
        const response = await route.fetch({
          headers: { ...route.request().headers(), cookie: COOKIE },
        });
        await route.fulfill({ response });
      });
    };
    const openChat = async (page) => {
      await page.goto(`${shellOrigin}/messages`);
      await page.waitForSelector('main[data-flora-opener="connected"]', {
        timeout: 30000,
      });
      const frameHandle = await page.waitForSelector("#flora-messaging-frame");
      const chat = await frameHandle.contentFrame();
      if (!chat) throw new Error("messaging iframe did not load");
      chat.on("console", (message) => {
        if (message.type() === "error")
          consoleErrors.push(`chat: ${message.text()}`);
      });
      return chat;
    };

    // --- Source device: publishes its key, migrates as the epoch genesis device
    // and opens the registry panel.
    sourceContext = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    await routeShell(sourceContext);
    const sourcePage = await sourceContext.newPage();
    sourcePage.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    const source = await openChat(sourcePage);
    await source.waitForSelector('html[data-flora-bridge="connected"]', {
      timeout: 30000,
    });
    await source.waitForSelector('html[data-flora-unlock="ready"]', {
      timeout: 30000,
    });
    await source.waitForSelector(
      '#flora-chat-devices[data-flora-devices="active"]',
      { timeout: 30000 },
    );
    checks.sourceReady = true;
    checks.sourceMigrated = stub.requests.some(
      (entry) =>
        entry.method === "POST" &&
        entry.url.endsWith("/devices/migrate-legacy"),
    );

    // --- A verified password reset: the old backup stays wrapped with the old
    // password, the FSM is `recovering`, and the metadata names the epoch.
    stub.beginRecovery();

    // --- Target device: nothing stored, cannot open the backup.
    const requestsBeforeTarget = stub.requests.length;
    targetContext = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    await routeShell(targetContext);
    const targetPage = await targetContext.newPage();
    targetPage.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    let target = await openChat(targetPage);
    await target.waitForSelector('html[data-flora-bridge="connected"]', {
      timeout: 30000,
    });
    await target.waitForSelector('html[data-flora-unlock="recovering"]', {
      timeout: 30000,
    });
    checks.recoveringState = true;
    checks.recoveryOffered = await target
      .locator("#flora-chat-recovery")
      .isVisible();
    checks.hint = (
      (await target.locator("#flora-chat-recovery-status").textContent()) ?? ""
    ).includes("Reset your password");
    checks.noOwnKeyPublished = !stub.requests
      .slice(requestsBeforeTarget)
      .some((entry) => entry.url === "/api/auth/me/e2e-public-key");
    checks.composerLocked = !(await target
      .locator("#flora-chat-composer")
      .isVisible());

    await target.click("#flora-chat-recovery-start");
    await target.waitForSelector('html[data-flora-unlock="pending-approval"]', {
      timeout: 30000,
    });
    checks.pendingEnrollment = true;
    checks.waitingStatus = (
      (await target.locator("#flora-chat-recovery-status").textContent()) ?? ""
    ).includes("Key fingerprint");
    checks.checkButton = await target
      .locator("#flora-chat-recovery-check")
      .isVisible();
    checks.pendingRegistered =
      stub.requests.filter(
        (entry) =>
          entry.method === "POST" && entry.url.endsWith("/devices/pending"),
      ).length === 1;
    const pendingRow = stub.state.devices.find(
      (row) => row.status === "Pending" && row.displayName === "New browser",
    );
    checks.pendingRow = Boolean(pendingRow);

    // --- The pending identity is persisted: a second page of the same context
    // resumes the wait instead of enrolling a second row.
    const resumedPage = await targetContext.newPage();
    resumedPage.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    target = await openChat(resumedPage);
    await target.waitForSelector('html[data-flora-bridge="connected"]', {
      timeout: 30000,
    });
    await target.waitForSelector('html[data-flora-unlock="pending-approval"]', {
      timeout: 30000,
    });
    checks.resumedAfterReload = true;
    checks.pendingNotDuplicated =
      stub.state.devices.filter((row) => row.status === "Pending").length === 1;

    // --- The trusted device approves the browser and relays the recovery key.
    await source.click("#flora-chat-devices-refresh");
    const rowSelector = `#flora-chat-devices-list li[data-device="${pendingRow.deviceUuid}"]`;
    await source.waitForSelector(rowSelector, { timeout: 30000 });
    const sourceRow = source.locator(rowSelector);
    await sourceRow.locator("[data-device-approve]").click();
    await sourceRow.locator("[data-device-approve-confirm]").click();
    await source.waitForFunction(
      (uuid) => {
        const row = document.querySelector(
          `#flora-chat-devices-list li[data-device="${uuid}"]`,
        );
        return row?.getAttribute("data-status") === "Active";
      },
      pendingRow.deviceUuid,
      { timeout: 30000 },
    );
    checks.approved = true;
    await sourceRow
      .locator("[data-device-recovery-confirm]")
      .waitFor({ timeout: 30000 });
    await sourceRow.locator("[data-device-recovery-confirm]").click();
    await source.waitForFunction(
      () =>
        (
          document.querySelector("#flora-chat-devices-error")?.textContent ?? ""
        ).includes("Recovery key sent"),
      undefined,
      { timeout: 30000 },
    );
    checks.recoveryDelivered =
      typeof stub.state.recoveryEnvelopes.get(pendingRow.deviceUuid)
        ?.trustedDeviceApprovalToken === "string";

    // --- The target checks the approval, enters the new password and completes
    // `unlock-complete`.
    await target.click("#flora-chat-recovery-check");
    await target.waitForSelector('html[data-flora-unlock="recovery"]', {
      timeout: 30000,
    });
    checks.approvedPhase = true;
    checks.finishForm = await target
      .locator("#flora-chat-unlock-form")
      .isVisible();
    checks.finishLabel = (
      (await target.locator("#flora-chat-unlock-submit").textContent()) ?? ""
    ).includes("Finish recovery");
    await target.fill("#flora-chat-unlock-password", "new account password");
    await target.click("#flora-chat-unlock-submit");
    await target.waitForSelector('html[data-flora-unlock="ready"]', {
      timeout: 120000,
    });
    checks.finished = true;
    const complete = stub.requests.find(
      (entry) =>
        entry.method === "POST" &&
        entry.url === "/api/messaging/e2e/unlock-complete",
    );
    checks.completeRequest = Boolean(complete);
    checks.completeProof =
      complete?.unlockComplete?.proof === "stub-approval-token";
    checks.completeBackup = complete?.unlockComplete?.recoveredEpochs === 1;
    checks.targetActive =
      stub.state.devices.find((row) => row.deviceUuid === pendingRow.deviceUuid)
        ?.status === "Active";
    await target.waitForSelector(
      '#flora-chat-devices[data-flora-devices="active"]',
      { timeout: 30000 },
    );
    checks.targetRegistry = true;
    checks.targetCurrent =
      (await target
        .locator(
          `#flora-chat-devices-list li[data-device="${pendingRow.deviceUuid}"] .flora-chat__device-current`,
        )
        .count()) === 1;
    checks.targetComposer = await target
      .locator("#flora-chat-composer")
      .isVisible();

    const axeSourceResult = await runAxeOn(source);
    const axeTargetResult = await runAxeOn(target);
    checks.axeSource = axeSourceResult;
    checks.axeTarget = axeTargetResult;
    checks.noConsoleErrors = unexpectedConsole(consoleErrors).length === 0;
    checks.consoleErrors = consoleErrors;
  } finally {
    await targetContext?.close();
    await sourceContext?.close();
    await browser.close();
  }
  const passed =
    checks.sourceReady &&
    checks.sourceMigrated &&
    checks.recoveringState &&
    checks.recoveryOffered &&
    checks.hint &&
    checks.noOwnKeyPublished &&
    checks.composerLocked &&
    checks.pendingEnrollment &&
    checks.waitingStatus &&
    checks.checkButton &&
    checks.pendingRegistered &&
    checks.pendingRow &&
    checks.resumedAfterReload &&
    checks.pendingNotDuplicated &&
    checks.approved &&
    checks.recoveryDelivered &&
    checks.approvedPhase &&
    checks.finishForm &&
    checks.finishLabel &&
    checks.finished &&
    checks.completeRequest &&
    checks.completeProof &&
    checks.completeBackup &&
    checks.targetActive &&
    checks.targetRegistry &&
    checks.targetCurrent &&
    checks.targetComposer &&
    checks.axeSource?.available === true &&
    checks.axeSource.critical === 0 &&
    checks.axeSource.serious === 0 &&
    checks.axeTarget?.available === true &&
    checks.axeTarget.critical === 0 &&
    checks.axeTarget.serious === 0 &&
    checks.noConsoleErrors;
  return {
    browser: browserName,
    scenario: "recovery",
    status: "ran",
    passed,
    checks,
  };
}

/// Chat pagination through the bridge (P6-2j): two conversation pages, two
/// thread pages, cursors as escaped query values, a refresh that keeps rows of
/// an already loaded page, and an older page that does not jump the thread.
async function runPagingBrowser(
  browserName,
  shellOrigin,
  messagingOrigin,
  stub,
) {
  stub.reset("paging");
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "paging", ...error };
  const checks = {};
  const consoleErrors = [];
  const ticketStatuses = [];
  try {
    const context = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    await context.route(
      (url) => url.href === `${shellOrigin}/messages`,
      async (route) => {
        const response = await route.fetch({
          headers: { ...route.request().headers(), cookie: COOKIE },
        });
        await route.fulfill({ response });
      },
    );
    await context.route(`${shellOrigin}/api/bridge/ticket`, async (route) => {
      const response = await route.fetch({
        headers: { ...route.request().headers(), cookie: COOKIE },
      });
      ticketStatuses.push(response.status());
      await route.fulfill({ response });
    });
    const page = await context.newPage();
    page.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await page.goto(`${shellOrigin}/messages`);
    await page.waitForSelector('main[data-flora-opener="connected"]', {
      timeout: 30000,
    });
    const frameHandle = await page.waitForSelector("#flora-messaging-frame");
    const chat = await frameHandle.contentFrame();
    if (!chat) throw new Error("messaging iframe did not load");
    chat.on("console", (message) => {
      if (message.type() === "error")
        consoleErrors.push(`chat: ${message.text()}`);
    });
    await chat.waitForSelector('html[data-flora-bridge="connected"]', {
      timeout: 30000,
    });
    await chat.waitForSelector('html[data-flora-unlock="ready"]', {
      timeout: 30000,
    });

    // Page 1: only Bob, with the page control and a plain first request.
    await chat.waitForSelector(
      `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
      { timeout: 20000 },
    );
    checks.firstPageCount = await chat
      .locator("#flora-chat-conversations button")
      .count();
    checks.firstPageHidesCarol = !(await chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${CAROL_CONVERSATION}"]`,
      )
      .isVisible()
      .catch(() => false));
    checks.listMoreVisible = await chat
      .locator("#flora-chat-conversations-more")
      .isVisible();
    checks.listMoreLabel = await chat
      .locator("#flora-chat-conversations-more")
      .textContent();
    checks.firstListRequestUncursored = stub.requests.some(
      (entry) =>
        entry.method === "GET" &&
        entry.url.startsWith("/api/messaging/conversations?") &&
        !entry.url.includes("cursor="),
    );

    // Page 2 through the control: Carol appears, the control disappears.
    await chat.locator("#flora-chat-conversations-more").click();
    await chat.waitForSelector(
      `#flora-chat-conversations button[data-conversation="${CAROL_CONVERSATION}"]`,
      { timeout: 20000 },
    );
    checks.secondPageCount = await chat
      .locator("#flora-chat-conversations button")
      .count();
    checks.listMoreHiddenAfterLast = !(await chat
      .locator("#flora-chat-conversations-more")
      .isVisible());
    const listCursorRequest = stub.requests.find(
      (entry) =>
        entry.method === "GET" &&
        entry.url.startsWith("/api/messaging/conversations?") &&
        entry.url.includes("cursor="),
    );
    checks.listCursorEncoded = Boolean(
      listCursorRequest &&
      listCursorRequest.url.includes(
        `cursor=${encodeURIComponent(PAGING_CONVERSATIONS_CURSOR)}`,
      ) &&
      listCursorRequest.cursor === PAGING_CONVERSATIONS_CURSOR,
    );

    // Opening a thread refreshes the list; the loaded page must survive it.
    await chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
      )
      .click();
    await chat.waitForSelector("#flora-chat-thread li", { timeout: 20000 });
    checks.threadFirstPageCount = await chat
      .locator("#flora-chat-thread li")
      .count();
    checks.threadMoreVisible = await chat
      .locator("#flora-chat-thread-more")
      .isVisible();
    checks.threadMoreLabel = await chat
      .locator("#flora-chat-thread-more")
      .textContent();
    await waitFor(
      () =>
        stub.requests.some(
          (entry) =>
            entry.method === "POST" &&
            entry.url ===
              `/api/messaging/conversations/${BOB_CONVERSATION}/read`,
        ),
      10000,
      "read marker",
    );
    await waitFor(
      () => {
        const readIndex = stub.requests.findIndex(
          (entry) =>
            entry.method === "POST" &&
            entry.url ===
              `/api/messaging/conversations/${BOB_CONVERSATION}/read`,
        );
        return (
          readIndex >= 0 &&
          stub.requests
            .slice(readIndex)
            .some(
              (entry) =>
                entry.method === "GET" &&
                entry.url.startsWith("/api/messaging/conversations?") &&
                !entry.url.includes("cursor="),
            )
        );
      },
      10000,
      "list refresh after the read marker",
    );
    checks.listKeptAfterRefresh =
      (await chat.locator("#flora-chat-conversations button").count()) === 2;
    checks.selectionKeptAfterRefresh = Boolean(
      await chat
        .locator(
          `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
        )
        .getAttribute("aria-current"),
    );

    // One older page, prepended above the viewport without a jump.
    await chat.evaluate(() => {
      const thread = document.getElementById("flora-chat-thread");
      thread.style.maxBlockSize = "5rem";
      thread.scrollTop = thread.scrollHeight;
    });
    checks.threadScrollBefore = await chat.evaluate(
      () => document.getElementById("flora-chat-thread").scrollTop,
    );
    await chat.locator("#flora-chat-thread-more").click();
    await chat.waitForFunction(
      () => document.querySelectorAll("#flora-chat-thread li").length === 3,
      undefined,
      { timeout: 20000 },
    );
    checks.threadSecondPageCount = await chat
      .locator("#flora-chat-thread li")
      .count();
    checks.threadTexts = await chat
      .locator("#flora-chat-thread .flora-chat__message-text")
      .allTextContents();
    checks.threadMoreHiddenAfterLast = !(await chat
      .locator("#flora-chat-thread-more")
      .isVisible());
    checks.threadScrollAfter = await chat.evaluate(
      () => document.getElementById("flora-chat-thread").scrollTop,
    );
    const threadCursorRequest = stub.requests.find(
      (entry) =>
        entry.method === "GET" &&
        entry.url.startsWith(
          `/api/messaging/conversations/${BOB_CONVERSATION}/messages?`,
        ) &&
        entry.url.includes("cursor="),
    );
    checks.threadCursorEncoded = Boolean(
      threadCursorRequest &&
      threadCursorRequest.url.includes(
        `cursor=${encodeURIComponent(PAGING_MESSAGES_CURSOR)}`,
      ) &&
      threadCursorRequest.cursor === PAGING_MESSAGES_CURSOR,
    );

    checks.chatAxe = await runAxeOn(chat);
    checks.ticketInUrlAbsent = stub.requests.every(
      (entry) => !entry.url.includes("token="),
    );
    checks.ticketGranted = ticketStatuses.some((status) => status === 200);
    await context.close();
  } finally {
    await browser.close();
  }
  checks.consoleErrors = consoleErrors;
  checks.unexpectedConsoleErrors = unexpectedConsole(consoleErrors);
  const passed =
    checks.firstPageCount === 1 &&
    checks.firstPageHidesCarol &&
    checks.listMoreVisible &&
    checks.listMoreLabel === "Show more chats" &&
    checks.firstListRequestUncursored &&
    checks.secondPageCount === 2 &&
    checks.listMoreHiddenAfterLast &&
    checks.listCursorEncoded &&
    checks.threadFirstPageCount === 2 &&
    checks.threadMoreVisible &&
    checks.threadMoreLabel === "Show older messages" &&
    checks.listKeptAfterRefresh &&
    checks.selectionKeptAfterRefresh &&
    checks.threadSecondPageCount === 3 &&
    Array.isArray(checks.threadTexts) &&
    checks.threadTexts[0] === "Paging older line" &&
    checks.threadTexts[1] === "Hello Bob" &&
    checks.threadTexts[2] === "Encrypted message" &&
    checks.threadMoreHiddenAfterLast &&
    checks.threadScrollAfter > checks.threadScrollBefore &&
    checks.threadCursorEncoded &&
    checks.chatAxe.available &&
    checks.chatAxe.critical === 0 &&
    checks.chatAxe.serious === 0 &&
    checks.ticketGranted &&
    checks.ticketInUrlAbsent &&
    checks.unexpectedConsoleErrors.length === 0;
  return {
    browser: browserName,
    scenario: "paging",
    status: "ran",
    passed,
    checks,
  };
}

/// Shell SSE edge: one upstream stream, a live repaint, and resync after a
/// reconnect (P6-2k).
async function runRealtimeBrowser(
  browserName,
  shellOrigin,
  messagingOrigin,
  stub,
) {
  stub.reset("fresh");
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "realtime", ...error };
  const checks = {};
  const consoleErrors = [];
  const ticketStatuses = [];
  const stubOrigin = `http://127.0.0.1:${stub.server.address().port}`;
  const listRequests = () =>
    stub.requests.filter(
      (entry) =>
        entry.method === "GET" &&
        entry.url.startsWith("/api/messaging/conversations?"),
    ).length;
  const pushSignal = async (body) => {
    const response = await fetch(`${stubOrigin}/_test/sse`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
    return response.ok ? (await response.json()).delivered : -1;
  };
  try {
    const context = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    await context.route(
      (url) => url.href === `${shellOrigin}/messages`,
      async (route) => {
        const response = await route.fetch({
          headers: { ...route.request().headers(), cookie: COOKIE },
        });
        await route.fulfill({ response });
      },
    );
    await context.route(`${shellOrigin}/api/bridge/ticket`, async (route) => {
      const response = await route.fetch({
        headers: { ...route.request().headers(), cookie: COOKIE },
      });
      ticketStatuses.push(response.status());
      await route.fulfill({ response });
    });
    const { chat } = await openChatTab(
      context,
      "realtime",
      shellOrigin,
      consoleErrors,
      ticketStatuses,
    );

    // The edge stream is open and fed by exactly one shell → flora-api stream.
    await chat.waitForSelector('html[data-flora-realtime="live"]', {
      timeout: 30000,
    });
    checks.realtimeLive = true;
    await waitFor(
      () => stub.state.sseConnects >= 1,
      10000,
      "one upstream signals stream",
    );
    checks.upstreamStreams = stub.state.sseConnects;

    await chat.waitForSelector(
      `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
      { timeout: 20000 },
    );
    await chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
      )
      .click();
    await chat.waitForSelector("#flora-chat-thread li", { timeout: 20000 });
    checks.threadBefore = await chat
      .locator("#flora-chat-thread .flora-chat__message-text")
      .allTextContents();

    // One `message` frame repaints the open thread and the list preview.
    const firstDelivered = await pushSignal({
      conversationUuid: BOB_CONVERSATION,
      senderUserUuid: BOB,
    });
    checks.firstDelivered = firstDelivered >= 1;
    await chat.waitForFunction(
      (text) =>
        Array.from(
          document.querySelectorAll(
            "#flora-chat-thread .flora-chat__message-text",
          ),
        ).some((node) => node.textContent === text),
      LIVE_TEXT,
      { timeout: 20000 },
    );
    checks.liveRowPainted = true;
    await chat.waitForFunction(
      ({ conversation, text }) => {
        const preview = document.querySelector(
          `#flora-chat-conversations button[data-conversation="${conversation}"] .flora-chat__conversation-preview`,
        );
        return preview !== null && preview.textContent === text;
      },
      { conversation: BOB_CONVERSATION, text: LIVE_TEXT },
      { timeout: 20000 },
    );
    checks.listPreview = await chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"] .flora-chat__conversation-preview`,
      )
      .textContent();
    checks.previewUpdated = checks.listPreview === LIVE_TEXT;
    checks.threadKeptAfterLive =
      (await chat.locator("#flora-chat-thread li").count()) ===
      checks.threadBefore.length + 1;
    checks.liveReadMarked = stub.requests.some(
      (entry) =>
        entry.method === "POST" &&
        entry.url === `/api/messaging/conversations/${BOB_CONVERSATION}/read`,
    );

    // Killing the upstream stream forces a shell reconnect; the shell emits one
    // `resync`, the page refetches and the edge stream stays `live`.
    const beforeDropLists = listRequests();
    const drop = await fetch(`${stubOrigin}/_test/sse-drop`, {
      method: "POST",
    });
    checks.dropOk = drop.ok;
    await waitFor(
      () => stub.state.sseConnects >= 2,
      20000,
      "upstream stream reconnect",
    );
    checks.reconnected = stub.state.sseConnects >= 2;
    await waitFor(
      () => listRequests() > beforeDropLists,
      20000,
      "resync refetch after the upstream drop",
    );
    checks.resyncRefetched = true;
    checks.stillLiveAfterReconnect =
      (await chat.getAttribute("html", "data-flora-realtime")) === "live";

    // The reconnected stream still delivers: a second signal refreshes the list.
    const beforeSecond = listRequests();
    const secondDelivered = await pushSignal({
      conversationUuid: BOB_CONVERSATION,
      senderUserUuid: BOB,
    });
    checks.secondDelivered = secondDelivered >= 1;
    await waitFor(
      () => listRequests() > beforeSecond,
      20000,
      "list refresh after the second signal",
    );
    checks.secondSignalRefetched = true;

    checks.chatAxe = await runAxeOn(chat);
    checks.ticketInUrlAbsent = stub.requests.every(
      (entry) => !entry.url.includes("token="),
    );
    checks.ticketGranted = ticketStatuses.some((status) => status === 200);
    await context.close();
  } finally {
    await browser.close();
  }
  checks.consoleErrors = consoleErrors;
  checks.unexpectedConsoleErrors = unexpectedConsole(consoleErrors);
  const passed =
    checks.realtimeLive &&
    checks.upstreamStreams >= 1 &&
    Array.isArray(checks.threadBefore) &&
    checks.firstDelivered &&
    checks.liveRowPainted &&
    checks.previewUpdated &&
    checks.threadKeptAfterLive &&
    checks.liveReadMarked &&
    checks.dropOk &&
    checks.reconnected &&
    checks.resyncRefetched &&
    checks.stillLiveAfterReconnect &&
    checks.secondDelivered &&
    checks.secondSignalRefetched &&
    checks.chatAxe.available &&
    checks.chatAxe.critical === 0 &&
    checks.chatAxe.serious === 0 &&
    checks.ticketGranted &&
    checks.ticketInUrlAbsent &&
    checks.unexpectedConsoleErrors.length === 0;
  return {
    browser: browserName,
    scenario: "realtime",
    status: "ran",
    passed,
    checks,
  };
}

/// Server-side opener contract, read without a browser.
/**
 * Opens one shell `/messages` tab and waits for the full handshake + unlock.
 * A missed handshake throws a diagnostic error instead of a bare timeout.
 */
async function openChatTab(
  context,
  label,
  shellOrigin,
  consoleErrors,
  ticketStatuses,
) {
  const page = await context.newPage();
  page.on("console", (message) => {
    if (message.type() === "error")
      consoleErrors.push(`${label}: ${message.text()}`);
  });
  await page.goto(`${shellOrigin}/messages`);
  try {
    await page.waitForSelector('main[data-flora-opener="connected"]', {
      timeout: 30000,
    });
  } catch (error) {
    const state = await page
      .evaluate(() => {
        const main = document.querySelector("main");
        const frame = document.getElementById("flora-messaging-frame");
        return {
          opener: main ? main.getAttribute("data-flora-opener") : null,
          status: (document.getElementById("flora-opener-status") || {})
            .textContent,
          frameSrc: frame ? frame.getAttribute("src") : null,
        };
      })
      .catch(() => null);
    throw new Error(
      `${label}: opener did not connect ${JSON.stringify({ state, consoleErrors, ticketStatuses })}: ${error}`,
    );
  }
  const frameHandle = await page.waitForSelector("#flora-messaging-frame");
  const chat = await frameHandle.contentFrame();
  if (!chat) throw new Error(`${label}: messaging iframe did not load`);
  chat.on("console", (message) => {
    if (message.type() === "error")
      consoleErrors.push(`${label}-chat: ${message.text()}`);
  });
  await chat.waitForSelector('html[data-flora-bridge="connected"]', {
    timeout: 30000,
  });
  await chat.waitForSelector('html[data-flora-unlock="ready"]', {
    timeout: 30000,
  });
  return { page, chat };
}

async function runTabsBrowser(browserName, shellOrigin, messagingOrigin, stub) {
  stub.reset("fresh");
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "tabs", ...error };
  const checks = {};
  const consoleErrors = [];
  const ticketStatuses = [];
  try {
    const context = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    await context.route(
      (url) => url.href === `${shellOrigin}/messages`,
      async (route) => {
        const response = await route.fetch({
          headers: { ...route.request().headers(), cookie: COOKIE },
        });
        await route.fulfill({ response });
      },
    );
    await context.route(`${shellOrigin}/api/bridge/ticket`, async (route) => {
      const response = await route.fetch({
        headers: { ...route.request().headers(), cookie: COOKIE },
      });
      ticketStatuses.push(response.status());
      await route.fulfill({ response });
    });
    // Hold the server-key read of the local branch so the second tab's resolve
    // stays inside the owner gate long enough for the first tab to observe the
    // held Web Lock.
    const heldKeyPath = `/api/auth/users/${ALICE}/e2e-public-key`;
    let holdResolve = false;
    let keyReadHeld = false;
    let releaseResolve = Promise.resolve();
    await context.route(`${shellOrigin}${heldKeyPath}`, async (route) => {
      if (holdResolve) {
        keyReadHeld = true;
        await releaseResolve;
      }
      const response = await route.fetch();
      await route.fulfill({ response });
    });

    const openTab = (label) =>
      openChatTab(context, label, shellOrigin, consoleErrors, ticketStatuses);

    const first = await openTab("a");
    checks.firstUnlocked = true;

    holdResolve = true;
    let releaseResolveGate = () => {};
    releaseResolve = new Promise((resolve) => {
      releaseResolveGate = resolve;
    });
    const secondPromise = openTab("b");
    // Wait until the second tab's resolve is queued on (or holding) the owner
    // gate; a held read keeps the lock visible while we query.
    await waitFor(() => keyReadHeld, 10000, "second tab FSCP key read");
    const lockObserved = await first.chat.evaluate(async (prefix) => {
      const snapshot = await navigator.locks.query();
      return snapshot.held.some((lock) => lock.name.startsWith(prefix));
    }, "flora.fscp.profile.");
    checks.webLockHeld = lockObserved;
    releaseResolveGate();
    holdResolve = false;
    const second = await secondPromise;
    checks.secondUnlocked = true;

    // One profile, one identity: the second tab read the sealed profile the
    // first tab wrote instead of minting a second key.
    const ownKeyWrites = stub.requests.filter(
      (entry) =>
        (entry.method === "PUT" || entry.method === "POST") &&
        entry.url === "/api/auth/me/e2e-public-key",
    ).length;
    checks.ownKeyWrites = ownKeyWrites;

    // A message sent by one tab decrypts in the other: both tabs hold the same
    // account material from the shared sealed profile.
    await first.chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
      )
      .click();
    await first.chat.waitForSelector("#flora-chat-thread li", {
      timeout: 20000,
    });
    await first.chat.fill("#flora-chat-composer-text", SENT_TEXT);
    await first.chat.click("#flora-chat-composer-send");
    await waitFor(() => stub.state.wires.length === 1, 30000, "one wire");
    await second.chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
      )
      .click();
    await second.chat.waitForFunction(
      (text) =>
        Array.from(
          document.querySelectorAll(
            "#flora-chat-thread li .flora-chat__message-text",
          ),
        ).some((node) => node.textContent === text),
      SENT_TEXT,
      { timeout: 30000 },
    );
    checks.decryptedInPeerTab = true;

    // Logout in the first tab wipes the shared sealed profile, acknowledges its
    // own shell, and announces the wipe to the second tab.
    await first.page.evaluate((origin) => {
      const frame = document.getElementById("flora-messaging-frame");
      frame.contentWindow.postMessage(
        JSON.stringify({ type: "bridge:logout" }),
        origin,
      );
    }, messagingOrigin);
    await first.chat.waitForSelector('html[data-flora-bridge="locked"]', {
      timeout: 10000,
    });
    await first.page.waitForSelector('main[data-flora-opener="error"]', {
      timeout: 10000,
    });
    checks.firstLoggedOut = true;

    await second.chat.waitForSelector('html[data-flora-bridge="locked"]', {
      timeout: 15000,
    });
    checks.peerLocked = true;
    checks.peerThreadDropped =
      (await second.chat.locator("#flora-chat-thread li").count()) === 0;
    checks.peerComposerHidden = !(await second.chat
      .locator("#flora-chat-composer")
      .isVisible());
    checks.peerUnlockReset =
      (await second.chat.getAttribute("html", "data-flora-unlock")) ===
      "waiting";
    await second.page.waitForSelector('main[data-flora-opener="error"]', {
      timeout: 10000,
    });
    checks.peerLockAck = true;

    // The wiped namespace is gone for a fresh document too: the reloaded tab
    // resolves the active server account into `needs-password` and does not
    // mint a second identity.
    await second.page.reload();
    const reloadedFrame = await second.page.waitForSelector(
      "#flora-messaging-frame",
    );
    const reloaded = await reloadedFrame.contentFrame();
    if (!reloaded) throw new Error("reloaded messaging iframe did not load");
    await reloaded.waitForSelector('html[data-flora-bridge="connected"]', {
      timeout: 30000,
    });
    await reloaded.waitForSelector('html[data-flora-unlock="needs-password"]', {
      timeout: 30000,
    });
    checks.profileGoneAfterReload = true;
    checks.noSecondIdentity =
      stub.requests.filter(
        (entry) =>
          (entry.method === "PUT" || entry.method === "POST") &&
          entry.url === "/api/auth/me/e2e-public-key",
      ).length === 1;
    checks.noUnexpectedConsole = unexpectedConsole(consoleErrors).length === 0;
    checks.consoleErrors = consoleErrors;
    await context.close();
  } finally {
    await browser.close();
  }
  const passed =
    checks.firstUnlocked &&
    checks.webLockHeld &&
    checks.secondUnlocked &&
    checks.ownKeyWrites === 1 &&
    checks.decryptedInPeerTab &&
    checks.firstLoggedOut &&
    checks.peerLocked &&
    checks.peerThreadDropped &&
    checks.peerComposerHidden &&
    checks.peerUnlockReset &&
    checks.peerLockAck &&
    checks.profileGoneAfterReload &&
    checks.noSecondIdentity &&
    checks.noUnexpectedConsole;
  return {
    browser: browserName,
    scenario: "tabs",
    status: "ran",
    passed,
    checks,
  };
}

async function runTabsRenewBrowser(
  browserName,
  shellOrigin,
  messagingOrigin,
  stub,
) {
  stub.reset("fresh");
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "tabs-renew", ...error };
  const checks = {};
  const consoleErrors = [];
  const ticketStatuses = [];
  try {
    const context = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    await context.route(
      (url) => url.href === `${shellOrigin}/messages`,
      async (route) => {
        const response = await route.fetch({
          headers: { ...route.request().headers(), cookie: COOKIE },
        });
        await route.fulfill({ response });
      },
    );
    await context.route(`${shellOrigin}/api/bridge/ticket`, async (route) => {
      const response = await route.fetch({
        headers: { ...route.request().headers(), cookie: COOKIE },
      });
      ticketStatuses.push(response.status());
      await route.fulfill({ response });
    });
    let rejectNextExchange = false;
    await context.route(`${shellOrigin}/api/bridge/exchange`, async (route) => {
      if (route.request().method() !== "POST") {
        const response = await route.fetch();
        await route.fulfill({ response });
        return;
      }
      if (!rejectNextExchange) {
        const response = await route.fetch();
        await route.fulfill({ response });
        return;
      }
      rejectNextExchange = false;
      await route.fulfill({
        status: 401,
        headers: {
          "content-type": "application/json",
          "cache-control": "no-store",
          "access-control-allow-origin": messagingOrigin,
        },
        body: JSON.stringify({ error: "session ended" }),
      });
    });

    const openTab = (label) =>
      openChatTab(context, label, shellOrigin, consoleErrors, ticketStatuses);

    const first = await openTab("a");
    const second = await openTab("b");
    checks.bothConnected = true;

    // A renewal rejected with 401 is a session end, not a handshake failure:
    // the rejected tab locks and announces it; the peer locks without wiping
    // the profile.
    rejectNextExchange = true;
    await first.chat.evaluate((origin) => {
      window.parent.postMessage(
        JSON.stringify({ type: "bridge:renew" }),
        origin,
      );
    }, shellOrigin);
    await first.chat.waitForSelector('html[data-flora-bridge="locked"]', {
      timeout: 15000,
    });
    await first.page.waitForSelector('main[data-flora-opener="error"]', {
      timeout: 10000,
    });
    await second.chat.waitForSelector('html[data-flora-bridge="locked"]', {
      timeout: 15000,
    });
    await second.page.waitForSelector('main[data-flora-opener="error"]', {
      timeout: 10000,
    });
    checks.peerLockedByRenewal = true;
    checks.peerComposerHidden = !(await second.chat
      .locator("#flora-chat-composer")
      .isVisible());

    // The profile survived the session end: a fresh document resolves the same
    // account to `ready` without minting another identity.
    await second.page.reload();
    const reloadedFrame = await second.page.waitForSelector(
      "#flora-messaging-frame",
    );
    const reloaded = await reloadedFrame.contentFrame();
    if (!reloaded) throw new Error("reloaded messaging iframe did not load");
    await reloaded.waitForSelector('html[data-flora-bridge="connected"]', {
      timeout: 30000,
    });
    await reloaded.waitForSelector('html[data-flora-unlock="ready"]', {
      timeout: 30000,
    });
    checks.profileKeptAfterRenewal = true;
    checks.noSecondIdentity =
      stub.requests.filter(
        (entry) =>
          (entry.method === "PUT" || entry.method === "POST") &&
          entry.url === "/api/auth/me/e2e-public-key",
      ).length === 1;
    checks.noUnexpectedConsole =
      unexpectedConsole(
        // The rejected renewal is the scenario's own 401; every other error is
        // still unexpected.
        consoleErrors.filter((text) => !/401 \(Unauthorized\)/.test(text)),
      ).length === 0;
    checks.consoleErrors = consoleErrors;
    checks.ticketStatuses = ticketStatuses;
    await context.close();
  } finally {
    await browser.close();
  }
  const passed =
    checks.bothConnected &&
    checks.peerLockedByRenewal &&
    checks.peerComposerHidden &&
    checks.profileKeptAfterRenewal &&
    checks.noSecondIdentity &&
    checks.noUnexpectedConsole;
  return {
    browser: browserName,
    scenario: "tabs-renew",
    status: "ran",
    passed,
    checks,
  };
}

async function checkOpenerPage(shellOrigin, messagingOrigin) {
  const response = await fetch(`${shellOrigin}/messages`, {
    headers: { cookie: COOKIE, "accept-language": "en" },
    redirect: "manual",
  });
  const csp = response.headers.get("content-security-policy") ?? "";
  const html = await response.text();
  const checks = {
    status: response.status,
    private: response.headers.get("cache-control") === "private, no-store",
    coop:
      response.headers.get("cross-origin-opener-policy") ===
      "same-origin-allow-popups",
    frameSrc: csp.includes(`frame-src ${messagingOrigin}`),
    noFrameAncestors: csp.includes("frame-ancestors 'none'"),
    noInline: !csp.includes("unsafe-inline"),
    frameAttribute: html.includes(`src="${messagingOrigin}/messages"`),
    ticketPath: html.includes('data-flora-ticket-path="/api/bridge/ticket"'),
    csrfAttribute: html.includes('data-flora-csrf="'),
    scriptTag: /messages_opener\.js" integrity="sha384-/.test(html),
    noPayload: !html.includes("data-flora-payload"),
  };
  return {
    scenario: "server",
    passed:
      checks.status === 200 &&
      checks.private &&
      checks.coop &&
      checks.frameSrc &&
      checks.noFrameAncestors &&
      checks.noInline &&
      checks.frameAttribute &&
      checks.ticketPath &&
      checks.csrfAttribute &&
      checks.scriptTag &&
      checks.noPayload,
    checks,
  };
}

/// `/notifications` on the shell origin: SSR rows from the inbox upstream,
/// then a live `notification` / `notification_removed` pair delivered through
/// the real `/api/events` edge and the same-origin refresh route (P6-2m).
async function runNotifyBrowser(browserName, shellOrigin, stubOrigin, stub) {
  stub.reset();
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "notify", ...error };
  const checks = {};
  const consoleErrors = [];
  try {
    // The probe (`artifacts/probe-cookie.mjs` run) proved that a Playwright
    // context can attach the host-only session cookie to EventSource and fetch
    // requests over a plain-http test origin in all three engines; no route
    // interception is needed for the live stream.
    const context = await browser.newContext({
      extraHTTPHeaders: { cookie: COOKIE, "Accept-Language": "en" },
    });
    const page = await context.newPage();
    page.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    const rows = () =>
      page
        .locator("li[data-flora-notification] .flora-post__title")
        .allTextContents();
    const unread = async () =>
      (
        (await page.locator("#flora-notifications-unread").textContent()) ?? ""
      ).trim();
    const waitForRow = (text, present) =>
      page.waitForFunction(
        ([needle, shouldExist]) => {
          const nodes = Array.from(
            document.querySelectorAll(
              "li[data-flora-notification] .flora-post__title",
            ),
          ).map((node) => node.textContent);
          return shouldExist ? nodes.includes(needle) : !nodes.includes(needle);
        },
        [text, present],
        { timeout: 20000 },
      );

    await page.goto(`${shellOrigin}/notifications`, {
      waitUntil: "domcontentloaded",
    });
    await page.waitForSelector("li[data-flora-notification]", {
      timeout: 20000,
    });
    const ssrRows = await rows();
    checks.ssrRows = ssrRows.length === 3;
    checks.ssrFirstRow = ssrRows[0] === "Alice liked your post";
    checks.ssrUnread = (await unread()) === "Unread: 2";
    checks.noHydration =
      (await page.locator("html[data-flora-hydrated]").count()) === 0;
    checks.noPayload =
      (await page.locator("main[data-flora-payload]").count()) === 0;
    checks.noWasm = !(await page.content()).includes("/flora-assets/");
    checks.script =
      (await page
        .locator('script[src="/flora-shell/notifications_live.js"]')
        .count()) === 1;

    const added = await fetch(`${stubOrigin}/_test/notification`, {
      method: "POST",
      body: JSON.stringify({ text: LIVE_NOTIFICATION_TEXT }),
    }).then((response) => response.json());
    checks.liveDelivered = added.delivered > 0;
    await waitForRow(LIVE_NOTIFICATION_TEXT, true);
    checks.liveRow = (await rows())[0] === LIVE_NOTIFICATION_TEXT;
    checks.unreadAfterLive = (await unread()) === "Unread: 3";

    await fetch(`${stubOrigin}/_test/notification-removed`, {
      method: "POST",
      body: JSON.stringify({ notificationUuid: LIVE_NOTIFICATION }),
    }).then((response) => response.json());
    await waitForRow(LIVE_NOTIFICATION_TEXT, false);
    checks.removedRow = (await rows()).length === 3;
    checks.unreadAfterRemoval = (await unread()) === "Unread: 2";
    checks.console = unexpectedConsole(consoleErrors).length === 0;
    checks.consoleErrors = consoleErrors.filter(
      (text) => !/404 \(Not Found\)/.test(text),
    );
    await context.close();
  } finally {
    await browser?.close();
  }
  const passed = Object.entries(checks).every(
    ([key, value]) => key === "consoleErrors" || Boolean(value),
  );
  return {
    browser: browserName,
    scenario: "notify",
    status: "ran",
    checks,
    passed,
  };
}

async function runVoiceBrowser(
  browserName,
  shellOrigin,
  messagingOrigin,
  stub,
) {
  stub.reset("fresh");
  if (browserName === "webkit") {
    // Playwright WebKit has no fake capture device on this host; the recording
    // path is covered by Chromium and Firefox, the rest of the chat by all three.
    return {
      browser: browserName,
      scenario: "voice",
      status: "skipped",
      reason: "no fake microphone in WebKit",
    };
  }
  const { browser, error } = await launch(browserName, { fakeMedia: true });
  if (error) return { browser: browserName, scenario: "voice", ...error };
  const checks = {};
  const consoleErrors = [];
  const ticketStatuses = [];
  try {
    const context = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    try {
      await context.grantPermissions(["microphone"], {
        origin: messagingOrigin,
      });
    } catch {
      // Firefox fake capture needs no grant; the pref disables the prompt.
    }
    await context.route(
      (url) => url.href === `${shellOrigin}/messages`,
      async (route) => {
        const response = await route.fetch({
          headers: { ...route.request().headers(), cookie: COOKIE },
        });
        await route.fulfill({ response });
      },
    );
    await context.route(`${shellOrigin}/api/bridge/ticket`, async (route) => {
      const response = await route.fetch({
        headers: { ...route.request().headers(), cookie: COOKIE },
      });
      ticketStatuses.push(response.status());
      await route.fulfill({ response });
    });

    const page = await context.newPage();
    page.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await page.goto(`${shellOrigin}/messages`);
    await page.waitForSelector('main[data-flora-opener="connected"]', {
      timeout: 30000,
    });
    const frameHandle = await page.waitForSelector("#flora-messaging-frame");
    const chat = await frameHandle.contentFrame();
    if (!chat) throw new Error("messaging iframe did not load");
    chat.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await chat.waitForSelector('html[data-flora-unlock="ready"]', {
      timeout: 30000,
    });
    await chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
      )
      .click();
    await chat.waitForSelector("#flora-chat-thread li", { timeout: 20000 });
    await chat.waitForSelector("#flora-chat-composer-voice:not([hidden])", {
      timeout: 20000,
    });

    // Record one take and stop: the stop control sends it.
    await chat.click("#flora-chat-composer-voice");
    await chat.waitForSelector("#flora-chat-voice-panel:not([hidden])", {
      timeout: 20000,
    });
    checks.recordingPanel = true;
    await chat.waitForSelector("#flora-chat-voice-meter:not([hidden])", {
      timeout: 20000,
    });
    checks.meterBars =
      (await chat
        .locator("#flora-chat-voice-meter .flora-chat__wave-bar")
        .count()) === 48;
    await page.waitForTimeout(700);
    const meterLevels = await chat
      .locator("#flora-chat-voice-meter .flora-chat__wave-bar")
      .evaluateAll((nodes) =>
        nodes.map((node) => Number(node.getAttribute("data-level") ?? "0")),
      );
    checks.meterClassed = meterLevels.every(
      (level) => Number.isInteger(level) && level >= 0 && level <= 11,
    );
    checks.meterLevels = meterLevels.join(",");
    // Chromium's fake capture device emits a tone; Firefox's fake microphone
    // may be silent, so only Chromium proves the meter follows the signal.
    checks.meterLive =
      browserName !== "chromium" || Math.max(...meterLevels, 0) > 0;
    await page.waitForTimeout(500);
    checks.recordingStatus = await chat
      .locator("#flora-chat-voice-status")
      .textContent();
    checks.recordingTicks = /\d:\d\d/.test(checks.recordingStatus ?? "");
    await chat.click("#flora-chat-voice-stop");
    await waitFor(
      () => stub.state.voices.size === 1,
      30000,
      "one uploaded voice asset",
    );
    await waitFor(() => stub.state.sent.length === 1, 30000, "one sent voice");
    checks.voiceUploaded = true;
    const asset = [...stub.state.voices.values()][0];
    checks.voiceUploadBytes = asset.bytes.length > 100;
    checks.voiceDuration = asset.durationMs > 0;
    const uploaded = stub.requests.find((entry) => entry.multipart);
    checks.uploadMultipart = Boolean(
      uploaded &&
      uploaded.multipart.toUserUuid === BOB &&
      uploaded.multipart.bytes > 100,
    );
    const sent = stub.requests.find(
      (entry) => entry.method === "POST" && entry.wireProblem !== undefined,
    );
    checks.wireAccepted = sent?.wireProblem === "none";
    checks.wireBound = sent?.voiceBinding === "bound";

    // The sent voice is re-fetched and re-decrypted by the same entry: a voice
    // bubble with bars, a duration and a play control.
    await chat.waitForSelector("[data-voice-card]", { timeout: 30000 });
    checks.voiceCard = (await chat.locator("[data-voice-card]").count()) === 1;
    await chat.waitForSelector("#flora-chat-voice-meter", {
      state: "hidden",
      timeout: 30000,
    });
    checks.meterHiddenAfterSend = true;
    checks.waveBars =
      (await chat
        .locator("[data-voice-card] .flora-chat__wave-bar")
        .count()) === 48;
    checks.voiceTime = /^\d+:\d\d$/.test(
      (
        (await chat
          .locator("[data-voice-card] .flora-chat__voice-time")
          .textContent()) ?? ""
      ).trim(),
    );
    checks.playLabel =
      ((await chat.locator("[data-voice-play]").textContent()) ?? "").trim() ===
      "Play";

    // Play: the asset is fetched through the bridge, decrypted in wasm and
    // handed to an `<audio>` element as a same-origin blob URL.
    await chat.click("[data-voice-play]");
    await chat.waitForSelector('[data-voice-play][data-state="play"]', {
      timeout: 30000,
    });
    checks.voiceFetched = stub.requests.some(
      (entry) =>
        entry.method === "GET" &&
        entry.url.startsWith("/api/messaging/voice-assets/"),
    );
    checks.audioPlaying = await chat.evaluate(() => {
      const audio = document.querySelector("[data-voice-card] audio");
      return Boolean(audio && !audio.paused);
    });
    checks.noPlaintextInRequests = !stub.requests.some(
      (entry) =>
        String(entry.url).includes("voice") &&
        String(entry.url).includes("text="),
    );

    // A discarded take uploads nothing.
    await chat.waitForSelector("#flora-chat-composer-voice:not([hidden])", {
      timeout: 30000,
    });
    await chat.click("#flora-chat-composer-voice");
    await chat.waitForSelector("#flora-chat-voice-panel:not([hidden])", {
      timeout: 20000,
    });
    await page.waitForTimeout(500);
    await chat.click("#flora-chat-voice-cancel");
    await page.waitForTimeout(800);
    await chat.waitForSelector("#flora-chat-voice-meter", {
      state: "hidden",
      timeout: 20000,
    });
    checks.cancelDiscarded =
      stub.state.voices.size === 1 && stub.state.sent.length === 1;
    checks.meterHiddenAfterCancel = true;
    checks.composerRestored = await chat
      .locator("#flora-chat-composer-text")
      .isVisible();

    checks.chatAxe = await runAxeOn(chat);
    checks.console = unexpectedConsole(consoleErrors).length === 0;
    checks.consoleErrors = consoleErrors.filter(
      (text) => !/404 \(Not Found\)/.test(text),
    );
    checks.ticketStatuses = ticketStatuses.every((status) => status === 200);
    await context.close();
  } finally {
    await browser?.close();
  }
  const passed = Object.entries(checks).every(
    ([key, value]) => key === "consoleErrors" || Boolean(value),
  );
  return {
    browser: browserName,
    scenario: "voice",
    status: "ran",
    checks,
    passed,
  };
}

/** 1×1 red PNG: the photo path only needs a decodable raster to exercise. */
const PHOTO_PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
  "base64",
);

async function runPhotoBrowser(
  browserName,
  shellOrigin,
  messagingOrigin,
  stub,
) {
  stub.reset("fresh");
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "photo", ...error };
  const checks = {};
  const consoleErrors = [];
  const ticketStatuses = [];
  try {
    const context = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    await context.route(
      (url) => url.href === `${shellOrigin}/messages`,
      async (route) => {
        const response = await route.fetch({
          headers: { ...route.request().headers(), cookie: COOKIE },
        });
        await route.fulfill({ response });
      },
    );
    await context.route(`${shellOrigin}/api/bridge/ticket`, async (route) => {
      const response = await route.fetch({
        headers: { ...route.request().headers(), cookie: COOKIE },
      });
      ticketStatuses.push(response.status());
      await route.fulfill({ response });
    });

    const page = await context.newPage();
    page.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await page.goto(`${shellOrigin}/messages`);
    await page.waitForSelector('main[data-flora-opener="connected"]', {
      timeout: 30000,
    });
    const frameHandle = await page.waitForSelector("#flora-messaging-frame");
    const chat = await frameHandle.contentFrame();
    if (!chat) throw new Error("messaging iframe did not load");
    chat.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await chat.waitForSelector('html[data-flora-unlock="ready"]', {
      timeout: 30000,
    });
    await chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
      )
      .click();
    await chat.waitForSelector("#flora-chat-thread li", { timeout: 20000 });
    await chat.waitForSelector("#flora-chat-composer-photo:not([hidden])", {
      timeout: 20000,
    });

    // Pick through the real button: it clicks the hidden file input and the OS
    // chooser is intercepted by Playwright.
    const chooserPromise = page.waitForEvent("filechooser", { timeout: 20000 });
    await chat.click("#flora-chat-composer-photo");
    const chooser = await chooserPromise;
    await chooser.setFiles({
      name: "photo.png",
      mimeType: "image/png",
      buffer: PHOTO_PNG,
    });
    // The picker stages the encoded photo; the collage is sent by the explicit
    // stage control, never on selection.
    await chat.waitForSelector("#flora-chat-photo-stage:not([hidden])", {
      timeout: 30000,
    });
    checks.stageSingle =
      (await chat.locator("#flora-chat-photo-stage-list li").count()) === 1;
    checks.stageSendLabel =
      (
        (await chat.locator("#flora-chat-photo-stage-send").textContent()) ?? ""
      ).trim() === "Send photo";
    await chat.click("#flora-chat-photo-stage-send");
    await waitFor(
      () => stub.state.images.size === 1,
      30000,
      "one uploaded image",
    );
    await waitFor(() => stub.state.sent.length === 1, 30000, "one sent photo");
    checks.photoUploaded = true;
    const upload = stub.requests.find(
      (entry) =>
        entry.method === "POST" && entry.url === "/api/messaging/image-assets",
    );
    checks.uploadMultipart = Boolean(
      upload &&
      upload.multipart.toUserUuid === BOB &&
      upload.multipart.bytes > 0,
    );
    checks.declaredJpeg = upload?.multipart.contentType === "image/jpeg";
    checks.fileIsOctetStream =
      upload?.multipart.fileContentType === "application/octet-stream";
    const sent = stub.requests.find(
      (entry) => entry.method === "POST" && entry.wireProblem !== undefined,
    );
    checks.wireAccepted = sent?.wireProblem === "none";
    checks.imageBound = sent?.imageBinding === "bound";
    const asset = [...stub.state.images.values()][0];
    checks.ciphertextNotPlainPng = !asset.bytes
      .subarray(0, 8)
      .equals(PHOTO_PNG.subarray(0, 8));

    // The sent photo is repainted as a bubble that fetches on first open and
    // hands the decrypted bytes to `<img>` as a same-origin blob URL.
    await chat.waitForSelector("[data-photo]", { timeout: 30000 });
    checks.photoCell = (await chat.locator("[data-photo]").count()) === 1;
    checks.photoLoadLabel =
      ((await chat.locator("[data-photo-load]").textContent()) ?? "").trim() ===
      "Open photo";
    await chat.click("[data-photo-load]");
    await chat.waitForSelector('[data-photo][data-state="ready"]', {
      timeout: 30000,
    });
    checks.photoFetched = stub.requests.some(
      (entry) =>
        entry.method === "GET" &&
        entry.url.startsWith("/api/messaging/image-assets/"),
    );
    await chat.waitForFunction(
      () => {
        const image = document.querySelector(
          '[data-photo][data-state="ready"] [data-photo-image]',
        );
        return Boolean(
          image &&
          !image.hasAttribute("hidden") &&
          (image.getAttribute("src") ?? "").startsWith("blob:") &&
          image.naturalWidth > 0,
        );
      },
      { timeout: 30000 },
    );
    checks.photoPainted = true;
    await chat.waitForSelector("#flora-chat-photo-stage[hidden]", {
      timeout: 20000,
    });
    checks.stageCleared = true;
    checks.preview =
      (
        (await chat
          .locator(
            `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
          )
          .textContent()) ?? ""
      ).includes("Photo") === true;

    checks.chatAxe = await runAxeOn(chat);
    checks.console = unexpectedConsole(consoleErrors).length === 0;
    checks.consoleErrors = consoleErrors.filter(
      (text) => !/404 \(Not Found\)/.test(text),
    );
    checks.ticketStatuses = ticketStatuses.every((status) => status === 200);
    await context.close();
  } finally {
    await browser?.close();
  }
  const passed = Object.entries(checks).every(
    ([key, value]) => key === "consoleErrors" || Boolean(value),
  );
  return {
    browser: browserName,
    scenario: "photo",
    status: "ran",
    checks,
    passed,
  };
}

/**
 * Share export (`P6-4` early slice): a 1080×1350 PNG rendered from canvas.
 *
 * The text card, the photo card (fetched and decrypted on demand) and a
 * markup-looking message are exported through the real download path; the
 * taint probe inside the export and the untouched page sentinel stand in for
 * the share-export taint test, and seven timed exports gate the p95 budget.
 */
async function runShareBrowser(
  browserName,
  shellOrigin,
  messagingOrigin,
  stub,
) {
  stub.reset("fresh");
  mkdirSync(outDir, { recursive: true });
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "share", ...error };
  const checks = {};
  const consoleErrors = [];
  const ticketStatuses = [];
  const samples = [];
  try {
    const context = await browser.newContext({
      acceptDownloads: true,
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    await context.route(
      (url) => url.href === `${shellOrigin}/messages`,
      async (route) => {
        const response = await route.fetch({
          headers: { ...route.request().headers(), cookie: COOKIE },
        });
        await route.fulfill({ response });
      },
    );
    await context.route(`${shellOrigin}/api/bridge/ticket`, async (route) => {
      const response = await route.fetch({
        headers: { ...route.request().headers(), cookie: COOKIE },
      });
      ticketStatuses.push(response.status());
      await route.fulfill({ response });
    });

    const page = await context.newPage();
    page.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await page.goto(`${shellOrigin}/messages`);
    await page.waitForSelector('main[data-flora-opener="connected"]', {
      timeout: 30000,
    });
    const frameHandle = await page.waitForSelector("#flora-messaging-frame");
    const chat = await frameHandle.contentFrame();
    if (!chat) throw new Error("messaging iframe did not load");
    chat.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await chat.waitForSelector('html[data-flora-unlock="ready"]', {
      timeout: 30000,
    });
    await chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
      )
      .click();
    await chat.waitForSelector("#flora-chat-thread li", { timeout: 20000 });

    // One text card through the real download path; the card carries the
    // message, the peer name and the "You" sender label.
    const textShare = chat.locator(
      `#flora-chat-thread li[data-message="${MY_MESSAGE}"] [data-share]`,
    );
    await textShare.waitFor({ timeout: 20000 });
    checks.shareLabel =
      ((await textShare.textContent()) ?? "").trim() === "Share";
    checks.shareAccessibleName =
      (await textShare.getAttribute("aria-label")) === "Share message as image";

    const downloadOnce = async (target) => {
      const pending = page
        .waitForEvent("download", { timeout: 30000 })
        .catch((error) => ({ error }));
      await target.click();
      const result = await pending;
      if (result.error) {
        const status = await chat.evaluate(() => {
          const element = document.querySelector("#flora-chat-share-status");
          return element
            ? {
                text: element.textContent,
                state: element.getAttribute("data-flora-share-state"),
                hidden: element.hasAttribute("hidden"),
                render: element.getAttribute("data-flora-share-render-ms"),
              }
            : null;
        });
        throw new Error(
          `share download failed: ${JSON.stringify(status)} console=${JSON.stringify(consoleErrors)}`,
        );
      }
      return result;
    };
    const first = await downloadOnce(textShare);
    const textPath = path.join(outDir, `share-text-${browserName}.png`);
    await first.saveAs(textPath);
    const textPng = readFileSync(textPath);
    checks.textPng = pngSize(textPng)?.join("x") === "1080x1350";
    checks.textPngBytes = textPng.length > 10_000;
    checks.downloadName = first
      .suggestedFilename()
      .startsWith("flora-message-");
    await waitForShareState(chat, "saved");
    checks.savedLabel =
      (
        (await chat.locator("#flora-chat-share-status").textContent()) ?? ""
      ).trim() === "Image saved.";

    // Seven timed exports; the card rendering (draw + PNG encode) is the
    // budgeted part, the media fetch is reported separately.
    for (let index = 0; index < 7; index += 1) {
      await downloadOnce(textShare);
      await waitForShareState(chat, "saved");
      samples.push(
        Number(
          await chat
            .locator("#flora-chat-share-status")
            .getAttribute("data-flora-share-render-ms"),
        ),
      );
    }
    samples.sort((left, right) => left - right);
    const p95 = samples[Math.ceil(samples.length * 0.95) - 1];
    checks.shareSamples = samples;
    checks.shareP95 = p95;
    checks.shareBudget = Number.isFinite(p95) && p95 <= 300;

    // A photo card fetches the ciphertext on demand (the bubble was never
    // opened), decrypts it and paints it into the card.
    const chooserPromise = page.waitForEvent("filechooser", { timeout: 20000 });
    await chat.click("#flora-chat-composer-photo");
    const chooser = await chooserPromise;
    await chooser.setFiles({
      name: "photo.png",
      mimeType: "image/png",
      buffer: PHOTO_PNG,
    });
    await chat.waitForSelector("#flora-chat-photo-stage:not([hidden])", {
      timeout: 30000,
    });
    await chat.click("#flora-chat-photo-stage-send");
    await waitFor(() => stub.state.sent.length === 1, 30000, "one sent photo");
    await chat.waitForSelector("[data-photo]", { timeout: 30000 });
    const photoRow = chat.locator("#flora-chat-thread li", {
      has: chat.locator("[data-photo]"),
    });
    const photoShare = photoRow.locator("[data-share]");
    await photoShare.waitFor({ timeout: 20000 });
    const fetchesBefore = stub.requests.filter(
      (entry) =>
        entry.method === "GET" &&
        entry.url.startsWith("/api/messaging/image-assets/"),
    ).length;
    const photoDownload = page.waitForEvent("download", { timeout: 30000 });
    await photoShare.click();
    const photoFile = await photoDownload;
    const photoPath = path.join(outDir, `share-photo-${browserName}.png`);
    await photoFile.saveAs(photoPath);
    const photoPng = readFileSync(photoPath);
    checks.photoPng = pngSize(photoPng)?.join("x") === "1080x1350";
    checks.photoPngBytes = photoPng.length > 8_000;
    const fetchesAfter = stub.requests.filter(
      (entry) =>
        entry.method === "GET" &&
        entry.url.startsWith("/api/messaging/image-assets/"),
    ).length;
    checks.photoFetched = fetchesAfter > fetchesBefore;
    checks.photoNotOpened =
      (await chat.locator('[data-photo][data-state="ready"]').count()) === 0;

    // A markup-looking message is data: it is drawn with fillText and must not
    // execute on the page that produced the card.
    const payload =
      'SHARE-XSS <img src=x onerror="window.__floraShareSentinel=1">';
    await chat.fill("#flora-chat-composer-text", payload);
    await chat.click("#flora-chat-composer-send");
    await chat.waitForFunction(
      (text) =>
        [...document.querySelectorAll("#flora-chat-thread li")].some((row) =>
          (row.textContent ?? "").includes(text),
        ),
      payload,
      { timeout: 30000 },
    );
    const payloadRow = chat.locator("#flora-chat-thread li", {
      hasText: "SHARE-XSS",
    });
    const payloadDownload = page.waitForEvent("download", { timeout: 30000 });
    await payloadRow.locator("[data-share]").click();
    const payloadFile = await payloadDownload;
    await payloadFile.saveAs(
      path.join(outDir, `share-payload-${browserName}.png`),
    );
    checks.payloadLiteral = await chat.evaluate(
      () => window.__floraShareSentinel === undefined,
    );

    checks.chatAxe = await runAxeOn(chat);
    checks.console = unexpectedConsole(consoleErrors).length === 0;
    checks.consoleErrors = consoleErrors.filter(
      (text) => !/404 \(Not Found\)/.test(text),
    );
    checks.ticketStatuses = ticketStatuses.every((status) => status === 200);
    await context.close();
  } finally {
    await browser?.close();
  }
  const passed = Object.entries(checks).every(
    ([key, value]) =>
      key === "consoleErrors" ||
      key === "shareSamples" ||
      key === "shareP95" ||
      Boolean(value),
  );
  return {
    browser: browserName,
    scenario: "share",
    status: "ran",
    checks,
    passed,
  };
}

/** Waits for the share status line to reach `state`. */
async function waitForShareState(chat, state) {
  await chat.waitForFunction(
    (value) =>
      document
        .querySelector("#flora-chat-share-status")
        ?.getAttribute("data-flora-share-state") === value,
    state,
    { timeout: 30000 },
  );
}

/** PNG IHDR width/height when the buffer is a PNG, else null. */
function pngSize(buffer) {
  if (buffer.length < 24 || buffer.readUInt32BE(0) !== 0x89504e47) return null;
  return [buffer.readUInt32BE(16), buffer.readUInt32BE(20)];
}

/**
 * Collage: the multi-file picker stages both photos, the explicit stage control
 * uploads them and sends one message with two image blocks, and both cells open
 * independently through the bridge (`P6-2q`).
 */
async function runCollageBrowser(
  browserName,
  shellOrigin,
  messagingOrigin,
  stub,
) {
  stub.reset("fresh");
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario: "collage", ...error };
  const checks = {};
  const consoleErrors = [];
  const ticketStatuses = [];
  try {
    const context = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    await context.route(
      (url) => url.href === `${shellOrigin}/messages`,
      async (route) => {
        const response = await route.fetch({
          headers: { ...route.request().headers(), cookie: COOKIE },
        });
        await route.fulfill({ response });
      },
    );
    await context.route(`${shellOrigin}/api/bridge/ticket`, async (route) => {
      const response = await route.fetch({
        headers: { ...route.request().headers(), cookie: COOKIE },
      });
      ticketStatuses.push(response.status());
      await route.fulfill({ response });
    });

    const page = await context.newPage();
    page.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await page.goto(`${shellOrigin}/messages`);
    await page.waitForSelector('main[data-flora-opener="connected"]', {
      timeout: 30000,
    });
    const frameHandle = await page.waitForSelector("#flora-messaging-frame");
    const chat = await frameHandle.contentFrame();
    if (!chat) throw new Error("messaging iframe did not load");
    chat.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await chat.waitForSelector('html[data-flora-unlock="ready"]', {
      timeout: 30000,
    });
    await chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
      )
      .click();
    await chat.waitForSelector("#flora-chat-thread li", { timeout: 20000 });
    await chat.waitForSelector("#flora-chat-composer-photo:not([hidden])", {
      timeout: 20000,
    });
    checks.multiSelect =
      (await chat
        .locator("#flora-chat-composer-photo-input")
        .getAttribute("multiple")) !== null;

    const chooserPromise = page.waitForEvent("filechooser", { timeout: 20000 });
    await chat.click("#flora-chat-composer-photo");
    const chooser = await chooserPromise;
    await chooser.setFiles([
      { name: "one.png", mimeType: "image/png", buffer: PHOTO_PNG },
      { name: "two.png", mimeType: "image/png", buffer: PHOTO_PNG },
      { name: "three.png", mimeType: "image/png", buffer: PHOTO_PNG },
    ]);
    await chat.waitForSelector("#flora-chat-photo-stage:not([hidden])", {
      timeout: 30000,
    });
    checks.stagedThree =
      (await chat.locator("#flora-chat-photo-stage-list li").count()) === 3;
    await chat.waitForFunction(
      () => {
        const images = [
          ...document.querySelectorAll("#flora-chat-photo-stage-list img"),
        ];
        return (
          images.length === 3 &&
          images.every(
            (image) =>
              image.complete &&
              image.naturalWidth > 0 &&
              (image.getAttribute("src") ?? "").startsWith("blob:"),
          )
        );
      },
      { timeout: 20000 },
    );
    checks.stagePreviews = true;
    // Removing one staged photo leaves the other two in pick order.
    await chat
      .locator(
        "#flora-chat-photo-stage-list li:nth-child(2) [data-stage-remove]",
      )
      .click();
    await chat.waitForFunction(
      () =>
        document.querySelectorAll("#flora-chat-photo-stage-list li").length ===
        2,
      { timeout: 10000 },
    );
    checks.removedOne =
      (await chat.locator("#flora-chat-photo-stage-list li").count()) === 2;
    checks.stageSendLabel =
      (
        (await chat.locator("#flora-chat-photo-stage-send").textContent()) ?? ""
      ).trim() === "Send 2 photos";

    await chat.click("#flora-chat-photo-stage-send");
    await waitFor(
      () => stub.state.images.size === 2,
      30000,
      "two uploaded images",
    );
    await waitFor(
      () => stub.state.sent.length === 1,
      30000,
      "one collage message",
    );
    checks.collageUploaded = true;
    const sent = stub.requests.find(
      (entry) => entry.method === "POST" && entry.wireProblem !== undefined,
    );
    checks.wireAccepted = sent?.wireProblem === "none";
    checks.imageBound = sent?.imageBinding === "bound";
    const item = stub.state.sent[0]?.item;
    checks.boundTwo = item?.imageAssetUuids?.length === 2;
    await chat.waitForSelector("#flora-chat-photo-stage[hidden]", {
      timeout: 20000,
    });
    checks.stageCleared = true;

    await chat.waitForSelector("[data-photo]", { timeout: 30000 });
    checks.photoCells = (await chat.locator("[data-photo]").count()) === 2;
    const labels = await chat.locator("[data-photo-load]").allTextContents();
    checks.itemLabels =
      labels.map((label) => label.trim()).join("|") ===
      "Open photo 1 of 2|Open photo 2 of 2";

    const cells = chat.locator("[data-photo]");
    await cells.nth(0).locator("[data-photo-load]").click();
    await cells.nth(1).locator("[data-photo-load]").click();
    await chat.waitForFunction(
      () => {
        const images = [
          ...document.querySelectorAll(
            '[data-photo][data-state="ready"] [data-photo-image]',
          ),
        ];
        return (
          images.length === 2 &&
          images.every(
            (image) =>
              !image.hasAttribute("hidden") &&
              (image.getAttribute("src") ?? "").startsWith("blob:") &&
              image.naturalWidth > 0,
          )
        );
      },
      { timeout: 30000 },
    );
    checks.photosPainted = true;
    checks.fetchedBoth = [0, 1].every((index) =>
      stub.requests.some(
        (entry) =>
          entry.method === "GET" &&
          entry.url ===
            `/api/messaging/image-assets/${item.imageAssetUuids[index]}`,
      ),
    );
    checks.preview =
      (
        (await chat
          .locator(
            `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
          )
          .textContent()) ?? ""
      ).includes("Photo") === true;

    checks.chatAxe = await runAxeOn(chat);
    checks.console = unexpectedConsole(consoleErrors).length === 0;
    checks.consoleErrors = consoleErrors.filter(
      (text) => !/404 \(Not Found\)/.test(text),
    );
    checks.ticketStatuses = ticketStatuses.every((status) => status === 200);
    await context.close();
  } finally {
    await browser?.close();
  }
  const passed = Object.entries(checks).every(
    ([key, value]) => key === "consoleErrors" || Boolean(value),
  );
  return {
    browser: browserName,
    scenario: "collage",
    status: "ran",
    checks,
    passed,
  };
}

/** Records a short WebM clip in the page context (canvas + MediaRecorder). */
async function recordClip(page) {
  return page.evaluate(async () => {
    if (typeof MediaRecorder === "undefined") return null;
    const canvas = document.createElement("canvas");
    canvas.width = 160;
    canvas.height = 120;
    const ctx = canvas.getContext("2d");
    let frame = 0;
    const timer = setInterval(() => {
      ctx.fillStyle = frame++ % 2 ? "#0a0a0a" : "#dde2e8";
      ctx.fillRect(0, 0, 160, 120);
    }, 40);
    const stream = canvas.captureStream(25);
    const chunks = [];
    const recorder = new MediaRecorder(stream, { mimeType: "video/webm" });
    recorder.ondataavailable = (event) => {
      if (event.data.size > 0) chunks.push(event.data);
    };
    const stopped = new Promise((resolve) => {
      recorder.onstop = resolve;
    });
    recorder.start(100);
    await new Promise((resolve) => setTimeout(resolve, 700));
    recorder.stop();
    await stopped;
    clearInterval(timer);
    for (const track of stream.getTracks()) track.stop();
    const blob = new Blob(chunks, { type: "video/webm" });
    const bytes = new Uint8Array(await blob.arrayBuffer());
    let binary = "";
    for (const byte of bytes) binary += String.fromCharCode(byte);
    return { base64: btoa(binary), bytes: bytes.length };
  });
}

async function runVideoBrowser(
  browserName,
  shellOrigin,
  messagingOrigin,
  stub,
  options = {},
) {
  const transcode = Boolean(options.transcode);
  const scenario = transcode ? "video-transcode" : "video";
  stub.reset("fresh");
  if (browserName === "webkit") {
    // Playwright WebKit on this host records no video frames; the path is
    // covered by Chromium and Firefox, the rest of the chat by all three.
    return {
      browser: browserName,
      scenario,
      status: "skipped",
      reason: "no MediaRecorder video in WebKit",
    };
  }
  const { browser, error } = await launch(browserName);
  if (error) return { browser: browserName, scenario, ...error };
  const checks = {};
  const consoleErrors = [];
  const ticketStatuses = [];
  try {
    const context = await browser.newContext({
      extraHTTPHeaders: { "Accept-Language": "en" },
    });
    await context.route(
      (url) => url.href === `${shellOrigin}/messages`,
      async (route) => {
        const response = await route.fetch({
          headers: { ...route.request().headers(), cookie: COOKIE },
        });
        await route.fulfill({ response });
      },
    );
    await context.route(`${shellOrigin}/api/bridge/ticket`, async (route) => {
      const response = await route.fetch({
        headers: { ...route.request().headers(), cookie: COOKIE },
      });
      ticketStatuses.push(response.status());
      await route.fulfill({ response });
    });

    const page = await context.newPage();
    page.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await page.goto(`${shellOrigin}/messages`);
    await page.waitForSelector('main[data-flora-opener="connected"]', {
      timeout: 30000,
    });
    const frameHandle = await page.waitForSelector("#flora-messaging-frame");
    const chat = await frameHandle.contentFrame();
    if (!chat) throw new Error("messaging iframe did not load");
    chat.on("console", (message) => {
      if (message.type() === "error") consoleErrors.push(message.text());
    });
    await chat.waitForSelector('html[data-flora-unlock="ready"]', {
      timeout: 30000,
    });
    await chat
      .locator(
        `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
      )
      .click();
    await chat.waitForSelector("#flora-chat-thread li", { timeout: 20000 });
    await chat.waitForSelector("#flora-chat-composer-video:not([hidden])", {
      timeout: 20000,
    });

    const clip = await recordClip(page);
    if (!clip) {
      return {
        browser: browserName,
        scenario,
        status: "skipped",
        reason: "MediaRecorder recorded no clip",
      };
    }
    const source = Buffer.from(clip.base64, "base64");
    checks.clipRecorded = source.length > 100;

    // The picker intercepts the real file chooser. A direct scenario sends the
    // WebM as is; the transcode scenario declares MP4 so the canvas recorder
    // runs on the same bytes (the element sniffs the container).
    const chooserPromise = page.waitForEvent("filechooser", { timeout: 20000 });
    await chat.click("#flora-chat-composer-video");
    const chooser = await chooserPromise;
    await chooser.setFiles({
      name: transcode ? "clip.mp4" : "clip.webm",
      mimeType: transcode ? "video/mp4" : "video/webm",
      buffer: source,
    });
    await waitFor(
      () => stub.state.videos.size === 1,
      transcode ? 120000 : 60000,
      "one uploaded video",
    );
    await waitFor(
      () => stub.state.sent.length === 1,
      transcode ? 120000 : 60000,
      "one sent video",
    );
    checks.videoUploaded = true;
    const upload = stub.requests.find(
      (entry) =>
        entry.method === "POST" && entry.url === "/api/messaging/video-assets",
    );
    checks.uploadMultipart = Boolean(
      upload &&
      upload.multipart.toUserUuid === BOB &&
      upload.multipart.bytes > 0,
    );
    checks.declaredVideo = (upload?.multipart.contentType ?? "").startsWith(
      "video/",
    );
    checks.durationMs = (upload?.multipart.durationMs ?? -1) >= 0;
    checks.fileIsOctetStream =
      upload?.multipart.fileContentType === "application/octet-stream";
    const sent = stub.requests.find(
      (entry) => entry.method === "POST" && entry.wireProblem !== undefined,
    );
    checks.wireAccepted = sent?.wireProblem === "none";
    checks.videoBound = sent?.videoBinding === "bound";
    const asset = [...stub.state.videos.values()][0];
    checks.ciphertextNotPlain = !asset.bytes
      .subarray(0, 4)
      .equals(source.subarray(0, 4));
    if (transcode) {
      checks.transcodedToWebm = asset.contentType === "video/webm";
    }

    // The sent clip is repainted as a bubble that fetches on first open and
    // hands the decrypted bytes to `<video>` as a same-origin blob URL.
    await chat.waitForSelector("[data-video]", { timeout: 60000 });
    checks.videoCell = (await chat.locator("[data-video]").count()) === 1;
    checks.videoLoadLabel =
      ((await chat.locator("[data-video-load]").textContent()) ?? "").trim() ===
      "Open video";
    await chat.click("[data-video-load]");
    await chat.waitForSelector('[data-video][data-state="ready"]', {
      timeout: 60000,
    });
    checks.videoFetched = stub.requests.some(
      (entry) =>
        entry.method === "GET" &&
        entry.url.startsWith("/api/messaging/video-assets/"),
    );
    await chat.waitForFunction(
      () => {
        const player = document.querySelector(
          '[data-video][data-state="ready"] [data-video-player]',
        );
        return Boolean(
          player &&
          !player.hasAttribute("hidden") &&
          (player.getAttribute("src") ?? "").startsWith("blob:") &&
          (player.videoWidth > 0 || player.readyState >= 1),
        );
      },
      { timeout: 60000 },
    );
    checks.videoPainted = true;
    checks.preview =
      (
        (await chat
          .locator(
            `#flora-chat-conversations button[data-conversation="${BOB_CONVERSATION}"]`,
          )
          .textContent()) ?? ""
      ).includes("Video message") === true;

    checks.chatAxe = await runAxeOn(chat);
    checks.console = unexpectedConsole(consoleErrors).length === 0;
    checks.consoleErrors = consoleErrors.filter(
      (text) => !/404 \(Not Found\)/.test(text),
    );
    checks.ticketStatuses = ticketStatuses.every((status) => status === 200);
    await context.close();
  } finally {
    await browser?.close();
  }
  const passed = Object.entries(checks).every(
    ([key, value]) => key === "consoleErrors" || Boolean(value),
  );
  return { browser: browserName, scenario, status: "ran", checks, passed };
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
      // The suite opens many short-lived tabs and reloads; the ticket limiter
      // itself is covered by the shell's Rust tests, so the functional evidence
      // run stays above it instead of failing on the per-IP window.
      SHELL_BRIDGE_RATE_LIMIT: "600",
      // The suite opens one SSE stream per tab and reconnects on purpose; the
      // connect limiter itself is covered by the shell's Rust tests.
      SHELL_SSE_CONNECT_LIMIT: "2000",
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
    const server = await checkOpenerPage(shellOrigin, messagingOrigin);
    console.log(`opener page: ${JSON.stringify(server.checks)}`);
    const results = [];
    for (const browserName of requestedBrowsers) {
      const scenarios = [
        [
          "opener",
          () =>
            runOpenerBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "restore",
          () =>
            runRestoreBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "devices",
          () =>
            runDevicesBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "recovery",
          () =>
            runRecoveryBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "harness",
          () =>
            runHarnessBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "expiry",
          () =>
            runExpiryBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "idle",
          () => runIdleBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "popup",
          () =>
            runPopupBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "paging",
          () =>
            runPagingBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "realtime",
          () =>
            runRealtimeBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "notify",
          () => runNotifyBrowser(browserName, shellOrigin, stubOrigin, stub),
        ],
        [
          "voice",
          () =>
            runVoiceBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "photo",
          () =>
            runPhotoBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "share",
          () =>
            runShareBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "collage",
          () =>
            runCollageBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "video",
          () =>
            runVideoBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "video-transcode",
          () =>
            runVideoBrowser(browserName, shellOrigin, messagingOrigin, stub, {
              transcode: true,
            }),
        ],
        [
          "tabs",
          () => runTabsBrowser(browserName, shellOrigin, messagingOrigin, stub),
        ],
        [
          "tabs-renew",
          () =>
            runTabsRenewBrowser(
              browserName,
              shellOrigin,
              messagingOrigin,
              stub,
            ),
        ],
      ];
      for (const [name, runScenario] of scenarios) {
        if (scenarioSelected(name)) results.push(await runScenario());
      }
    }
    const report = {
      slice: "P6-4-share-export",
      shellOrigin,
      messagingOrigin,
      server,
      results,
      passed:
        server.passed &&
        results.every((result) => result.status !== "ran" || result.passed),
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
