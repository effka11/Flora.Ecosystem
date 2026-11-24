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
 *   - popup: the separate-window topology - `/messages` is served with
 *     `COOP: same-origin-allow-popups`, the opener opens the messaging origin
 *     itself, the popup keeps `window.opener`, renewal goes through it, closing
 *     it restores the embedded frame, a blocked popup leaves the frame intact
 *     and a mint failure locks the popup it could not vouch for.
 *
 * Usage:
 *   cargo build -p social-web-server -p social-messaging-server
 *   node tools/wasm_assets.mjs --profile release --features chat \
 *     --route-group messaging --out artifacts/p6_2/chat-assets \
 *     --target-dir target/p6_2_wasm
 *   node tools/p6_2/bridge_e2e.mjs --out artifacts/p6_2
 *
 * The chat a11y gate injects axe-core from the vitals tooling into the messaging
 * frame; when it is missing, install it next to Playwright:
 *   npm --prefix tools/baseline/vitals install --no-save --no-package-lock axe-core
 */

import { execFileSync, spawn } from "node:child_process";
import { createRequire } from "node:module";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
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
const BOB_CONVERSATION = "11111111-1111-4111-8111-111111111111";
const CAROL_CONVERSATION = "33333333-3333-4333-8333-333333333333";
const BOB_MESSAGE = "77777777-7777-4777-8777-777777777777";
const MY_MESSAGE = "99999999-9999-4999-8999-999999999999";
const BOB = "22222222-2222-4222-8222-222222222222";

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

async function waitForUnread(frame) {
  await frame.waitForSelector("#flora-bridge-unread:not([hidden])", {
    timeout: 20000,
  });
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

function startStub() {
  const requests = [];
  const reads = new Set();
  const json = (response, status, value) => {
    response.writeHead(status, { "content-type": "application/json" });
    response.end(JSON.stringify(value));
  };
  const conversations = {
    items: [
      {
        conversationUuid: BOB_CONVERSATION,
        otherUserUuid: BOB,
        otherUsername: "bob",
        otherDisplayName: "Bob",
        otherAvatarUuid: null,
        lastMessageEncryptedForMe: "ZmxjcC13aXJl",
        lastMessageContent: null,
        lastMessageAt: "2026-11-24T10:00:00Z",
        lastMessageIsFromMe: false,
        lastMessageIsRead: false,
        unreadCount: UNREAD,
        otherUserIsOnline: true,
        otherUserLastSeenAt: "2026-11-24T09:59:00Z",
      },
      {
        conversationUuid: CAROL_CONVERSATION,
        otherUserUuid: "44444444-4444-4444-8444-444444444444",
        otherUsername: "carol",
        otherDisplayName: "Carol",
        otherAvatarUuid: null,
        lastMessageEncryptedForMe: null,
        lastMessageContent: "See you soon",
        lastMessageAt: "2026-11-23T18:30:00Z",
        lastMessageIsFromMe: true,
        lastMessageIsRead: true,
        unreadCount: 0,
        otherUserIsOnline: false,
        otherUserLastSeenAt: null,
      },
    ],
    nextCursor: null,
    hasMore: false,
  };
  const bobThread = {
    items: [
      {
        messageUuid: BOB_MESSAGE,
        senderUserUuid: BOB,
        encryptedForMe: "ZmxjcC13aXJl",
        content: null,
        createdAt: "2026-11-24T10:00:00Z",
        isRead: false,
        isFromMe: false,
        voiceAssetUuids: [],
        imageAssetUuids: [],
        videoAssetUuids: [],
        serverFrankReceipt: null,
        frankTagBase64Url: null,
      },
      {
        messageUuid: MY_MESSAGE,
        senderUserUuid: "99999999-9999-4999-8999-999999999999",
        encryptedForMe: null,
        content: "Hello Bob",
        createdAt: "2026-11-24T09:58:00Z",
        isRead: true,
        isFromMe: true,
        voiceAssetUuids: [],
        imageAssetUuids: [],
        videoAssetUuids: [],
        serverFrankReceipt: null,
        frankTagBase64Url: null,
      },
    ],
    nextCursor: null,
    hasMore: false,
  };
  const server = http.createServer((request, response) => {
    const pathname = new URL(request.url, "http://stub").pathname;
    requests.push({
      method: request.method,
      url: request.url,
      authorization: request.headers.authorization ?? "",
      origin: request.headers.origin ?? "",
    });
    const authorized =
      request.headers.authorization === `Bearer ${ACCESS_TOKEN}`;
    if (!authorized) {
      json(response, 401, { error: "stub" });
      return;
    }
    if (pathname === "/api/auth/me") {
      json(response, 200, {
        userUuid: "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d",
        username: "alice",
        displayName: "Alice",
        status: "",
        phone: "",
        email: "alice@example.org",
        followersCount: 1,
        followingCount: 2,
        accountBlocked: false,
      });
      return;
    }
    if (pathname === "/api/messaging/unread-count") {
      json(response, 200, { unreadCount: reads.size > 0 ? 0 : UNREAD });
      return;
    }
    if (pathname === "/api/messaging/conversations") {
      json(response, 200, conversations);
      return;
    }
    if (
      pathname === `/api/messaging/conversations/${BOB_CONVERSATION}/messages`
    ) {
      json(response, 200, bobThread);
      return;
    }
    if (
      request.method === "POST" &&
      pathname === `/api/messaging/conversations/${BOB_CONVERSATION}/read`
    ) {
      reads.add(BOB_CONVERSATION);
      response.writeHead(204);
      response.end();
      return;
    }
    json(response, 404, { error: "stub" });
  });
  return { server, requests, reset: () => reads.clear() };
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
window.__selfLock = () =>
  window.postMessage(JSON.stringify({ type: "bridge:lock" }), "*");
window.addEventListener("unhandledrejection", (event) => {
  window.__rejection = String(event.reason);
});
</script>
</body>
</html>`;
}

async function launch(browserName) {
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
          entry.url.startsWith("/api/messaging/") &&
          !entry.url.startsWith("/api/messaging/unread-count"),
      )
      .every((entry) => entry.authorization === `Bearer ${ACCESS_TOKEN}`);
    checks.composerLocked = await chat
      .locator(".flora-chat__locked")
      .isVisible();
    checks.composerLockedTitle = await chat
      .locator("#flora-chat-locked-title")
      .textContent();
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
  checks.noConsoleErrors = openerConsole.length === 0;
  checks.consoleErrors = openerConsole;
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
    checks.composerLocked &&
    checks.composerLockedTitle === "End-to-end chat is locked" &&
    checks.bodyBackground === "rgb(10, 10, 10)" &&
    checks.chatAxe.available &&
    checks.chatAxe.critical === 0 &&
    checks.chatAxe.serious === 0 &&
    checks.renewalMintedTicket &&
    checks.chatStillConnected &&
    checks.ticketInUrlAbsent &&
    checks.locked &&
    checks.unreadHiddenAfterLock &&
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
    checks.unreadCount === String(UNREAD) &&
    checks.ticketGranted &&
    checks.ticketInUrlAbsent &&
    checks.iframeUrlClean &&
    checks.selfLockIgnored &&
    checks.locked &&
    checks.unreadHiddenAfterLock &&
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
    (text) => !/503 \(Service Unavailable\)/.test(text),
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

/// Server-side opener contract, read without a browser.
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
    const server = await checkOpenerPage(shellOrigin, messagingOrigin);
    console.log(`opener page: ${JSON.stringify(server.checks)}`);
    const results = [];
    for (const browserName of requestedBrowsers) {
      results.push(
        await runOpenerBrowser(browserName, shellOrigin, messagingOrigin, stub),
      );
      results.push(
        await runHarnessBrowser(
          browserName,
          shellOrigin,
          messagingOrigin,
          stub,
        ),
      );
      results.push(
        await runExpiryBrowser(browserName, shellOrigin, messagingOrigin, stub),
      );
      results.push(
        await runPopupBrowser(browserName, shellOrigin, messagingOrigin, stub),
      );
    }
    const report = {
      slice: "P6-2f-chat-data",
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
