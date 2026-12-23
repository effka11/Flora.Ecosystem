#!/usr/bin/env node
/**
 * P6-1 `/login` browser smoke: the shell-owned no-JS auth form against a stub
 * `flora-api` auth endpoint.
 *
 * Covers the primary path (credentials -> shell cookies -> `/feed`), the
 * already-signed-in redirect, rejected credentials (error alert, no session),
 * the anonymous root entry redirect, the RTL locale and the logout action
 * (`POST /logout` clears both cookies and revokes the upstream session). The
 * shell binary and the stub are started by this script; no external service is
 * required.
 *
 * Usage:
 *   cargo build -p social-web-server
 *   node tools/p6_1/login_smoke.mjs
 */

import { spawn } from "node:child_process";
import { createServer } from "node:http";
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

const outDir = path.join(repoRoot, "artifacts", "p6-1");
const binary = path.join(
  repoRoot,
  "target",
  "debug",
  process.platform === "win32" ? "social-web-server.exe" : "social-web-server",
);

function listen(server) {
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => resolve(server.address().port));
  });
}

async function freePort() {
  const server = createServer();
  const port = await listen(server);
  await new Promise((resolve) => server.close(resolve));
  return port;
}

function readBody(request) {
  return new Promise((resolve, reject) => {
    let body = "";
    request.setEncoding("utf8");
    request.on("data", (chunk) => {
      body += chunk;
    });
    request.on("end", () => resolve(body));
    request.on("error", reject);
  });
}

async function waitFor(url, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const response = await fetch(url);
      if (response.ok) {
        return;
      }
    } catch {
      // not up yet
    }
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error(`${url} did not become ready`);
}

async function main() {
  mkdirSync(outDir, { recursive: true });
  let loginAttempts = 0;
  let logoutAttempts = 0;
  let twoFactorSetupAttempts = 0;
  let twoFactorEnableAttempts = 0;
  let twoFactorDisableAttempts = 0;
  let postAttempts = 0;
  let lastPostContent = null;

  const auth = createServer(async (request, response) => {
    if (request.method === "POST" && request.url === "/api/auth/me/2fa/setup") {
      twoFactorSetupAttempts += 1;
      if (request.headers.authorization !== "Bearer p6-1-access") {
        response.writeHead(401).end();
        return;
      }
      const body = JSON.parse((await readBody(request)) || "{}");
      if (body.password !== "correct horse") {
        response.writeHead(400).end();
        return;
      }
      response.writeHead(200, { "content-type": "application/json" });
      response.end(
        JSON.stringify({
          secret: "JBSWY3DPEHPK3PXP",
          otpAuthUri:
            "otpauth://totp/Flora:alice?secret=JBSWY3DPEHPK3PXP&issuer=Flora",
        }),
      );
      return;
    }
    if (
      request.method === "POST" &&
      request.url === "/api/auth/me/2fa/enable"
    ) {
      twoFactorEnableAttempts += 1;
      if (request.headers.authorization !== "Bearer p6-1-access") {
        response.writeHead(401).end();
        return;
      }
      const body = JSON.parse((await readBody(request)) || "{}");
      if (body.code !== "123456") {
        response.writeHead(400).end();
        return;
      }
      response.writeHead(204).end();
      return;
    }
    if (request.method === "DELETE" && request.url === "/api/auth/me/2fa") {
      twoFactorDisableAttempts += 1;
      if (request.headers.authorization !== "Bearer p6-1-access") {
        response.writeHead(401).end();
        return;
      }
      const body = JSON.parse((await readBody(request)) || "{}");
      if (body.password !== "correct horse" || body.code !== "654321") {
        response.writeHead(400).end();
        return;
      }
      response.writeHead(204).end();
      return;
    }
    if (request.method === "POST" && request.url === "/api/auth/posts") {
      postAttempts += 1;
      if (request.headers.authorization !== "Bearer p6-1-access") {
        response.writeHead(401).end();
        return;
      }
      const body = JSON.parse((await readBody(request)) || "{}");
      lastPostContent = body.content ?? null;
      if (body.content !== "shell compose smoke") {
        response.writeHead(400).end();
        return;
      }
      response.writeHead(200, { "content-type": "application/json" });
      response.end(
        JSON.stringify({
          postUuid: "8e3f8f7c-3a0f-4c12-9d6f-3a8a4f2b1c9d",
          content: body.content,
          createdAt: "2026-11-23T10:00:00Z",
        }),
      );
      return;
    }
    if (request.method === "POST" && request.url === "/api/auth/logout") {
      logoutAttempts += 1;
      if (request.headers.authorization !== "Bearer p6-1-access") {
        response.writeHead(401).end();
        return;
      }
      response.writeHead(200).end();
      return;
    }
    if (request.method !== "POST" || request.url !== "/api/auth/login") {
      response.writeHead(404).end();
      return;
    }
    loginAttempts += 1;
    const body = JSON.parse((await readBody(request)) || "{}");
    if (
      body.password !== "correct horse" &&
      body.password !== "complete profile"
    ) {
      response.writeHead(401, { "content-type": "application/json" });
      response.end('{"error":"invalid"}');
      return;
    }
    response.writeHead(200, { "content-type": "application/json" });
    response.end(
      JSON.stringify({
        accessToken: "p6-1-access",
        refreshToken: "p6-1-refresh",
        // Far future: the access token must not expire mid-run, so the logout
        // step exercises revocation, not a refresh.
        expiresAt: "2099-01-01T00:00:00.000Z",
        tokenType: "Bearer",
        requiresProfileCompletion: body.password === "complete profile",
      }),
    );
  });
  const authPort = await listen(auth);
  const shellPort = await freePort();

  const shell = spawn(binary, [], {
    cwd: repoRoot,
    env: {
      ...process.env,
      SHELL_LISTEN: `127.0.0.1:${shellPort}`,
      SHELL_PUBLIC_ORIGIN: `http://127.0.0.1:${shellPort}`,
      FLORA_API_INTERNAL_BASE: `http://127.0.0.1:${authPort}`,
      SHELL_FORM_MIN_FILL_SECONDS: "0",
    },
    stdio: ["ignore", "pipe", "pipe"],
  });
  const shellLog = [];
  shell.stdout.on("data", (chunk) => shellLog.push(chunk.toString()));
  shell.stderr.on("data", (chunk) => shellLog.push(chunk.toString()));
  const origin = `http://127.0.0.1:${shellPort}`;

  const failures = [];
  const check = (condition, message) => {
    if (!condition) {
      failures.push(message);
    }
  };

  try {
    await waitFor(`${origin}/login`);
    const browser = await playwright.chromium.launch();
    const context = await browser.newContext();
    const page = await context.newPage();
    const consoleErrors = [];
    page.on("console", (message) => {
      if (message.type() === "error") {
        consoleErrors.push(message.text());
      }
    });

    await page.goto(`${origin}/login`, { waitUntil: "networkidle" });
    check(
      page.url() === `${origin}/login`,
      `unexpected login url ${page.url()}`,
    );
    check(
      (await page.locator('form[action="/login"]').count()) === 1,
      "missing login form",
    );
    check(
      (await page.locator('input[name="identifier"]').count()) === 1,
      "missing identifier",
    );
    check(
      (await page.locator('input[name="password"]').count()) === 1,
      "missing password",
    );
    check(
      (await page.locator('input[name="__flora_website"]').count()) === 1,
      "missing honeypot",
    );
    check(
      (await page.locator("script").count()) === 0,
      "login page must stay script-free",
    );
    await page.screenshot({
      path: path.join(outDir, "login-en.png"),
      fullPage: true,
    });

    // The authenticated Tier 1 routes redirect an anonymous browser to the form.
    await page.goto(`${origin}/notifications`, { waitUntil: "networkidle" });
    check(
      page.url() === `${origin}/login`,
      `anonymous notifications did not redirect: ${page.url()}`,
    );
    check(
      (await page.locator('form[action="/login"]').count()) === 1,
      "the notifications redirect lost the login form",
    );
    await page.goto(`${origin}/profile`, { waitUntil: "networkidle" });
    check(
      page.url() === `${origin}/login`,
      `anonymous profile did not redirect: ${page.url()}`,
    );
    await page.goto(`${origin}/settings`, { waitUntil: "networkidle" });
    check(
      page.url() === `${origin}/login`,
      `anonymous settings did not redirect: ${page.url()}`,
    );
    await page.goto(`${origin}/feed/compose`, { waitUntil: "networkidle" });
    check(
      page.url() === `${origin}/login`,
      `anonymous compose did not redirect: ${page.url()}`,
    );
    await page.goto(`${origin}/`, { waitUntil: "networkidle" });
    check(
      page.url() === `${origin}/login`,
      `anonymous root did not redirect to the form: ${page.url()}`,
    );
    check(
      (await page.locator('form[action="/login"]').count()) === 1,
      "the root redirect lost the login form",
    );

    await page.fill('input[name="identifier"]', "alice@example.com");
    await page.fill('input[name="password"]', "correct horse");
    await page.click('button[type="submit"]');
    await page.waitForURL(`${origin}/feed`, { timeout: 10_000 });
    check(
      (await page.locator("main#flora-main").count()) === 1,
      "feed did not render",
    );
    const cookies = await context.cookies();
    const session = cookies.find(
      (cookie) => cookie.name === "__Host-flora_refresh",
    );
    const csrf = cookies.find((cookie) => cookie.name === "__Host-flora_csrf");
    check(session?.httpOnly === true, "session cookie is not HttpOnly");
    check(session?.secure === true, "session cookie is not Secure");
    check(Boolean(csrf), "csrf cookie missing");

    // The signed-in header offers the logout form and the page is per-user.
    const feed = await page.goto(`${origin}/feed`, {
      waitUntil: "networkidle",
    });
    check(
      feed.headers()["cache-control"] === "private, no-store",
      `signed-in feed cache-control: ${feed.headers()["cache-control"]}`,
    );
    check(
      feed.headers().vary === "Cookie, Accept-Language",
      `signed-in feed vary: ${feed.headers().vary}`,
    );
    check(
      (await page.locator('form[action="/logout"]').count()) === 1,
      "missing logout form in the header",
    );
    check(
      (await page.locator('a[href="/login"]').count()) === 0,
      "signed-in header still offers the sign-in link",
    );
    check(
      (await page.locator('a[href="/feed/compose"]').count()) === 1,
      "signed-in feed lost the compose link",
    );

    // The root entry always points at the form; the form bounces a signed-in
    // browser to the feed, so `/` is an alias of the product entry path.
    await page.goto(`${origin}/`, { waitUntil: "networkidle" });
    check(
      page.url() === `${origin}/feed`,
      `signed-in root did not land on the feed: ${page.url()}`,
    );

    // `/people` renders the same session chrome and the filtered list.
    const people = await page.goto(`${origin}/people?q=ali`, {
      waitUntil: "networkidle",
    });
    check(
      people.headers()["cache-control"] === "private, no-store",
      `signed-in people cache-control: ${people.headers()["cache-control"]}`,
    );
    check(
      (await page.locator("main#flora-main li").count()) === 1,
      "people did not render exactly the matching card",
    );
    check(
      (await page.locator('form[action="/logout"]').count()) === 1,
      "people lost the logout form",
    );
    await page.screenshot({
      path: path.join(outDir, "people-signed-in.png"),
      fullPage: true,
    });

    // `/notifications` is the authenticated list route: private caching, the
    // pilot rows and a current primary-navigation entry.
    const notifications = await page.goto(`${origin}/notifications`, {
      waitUntil: "networkidle",
    });
    check(
      notifications.headers()["cache-control"] === "private, no-store",
      `signed-in notifications cache-control: ${notifications.headers()["cache-control"]}`,
    );
    check(
      notifications.headers().vary === "Cookie, Accept-Language",
      `signed-in notifications vary: ${notifications.headers().vary}`,
    );
    check(
      (await page.locator("main#flora-main li").count()) === 3,
      "notifications did not render the three pilot rows",
    );
    check(
      (await page
        .locator('a[href="/notifications"][aria-current="page"]')
        .count()) === 1,
      "the notifications navigation entry is not current",
    );
    check(
      (await page.locator('form[action="/logout"]').count()) === 1,
      "notifications lost the logout form",
    );
    await page.screenshot({
      path: path.join(outDir, "notifications-signed-in.png"),
      fullPage: true,
    });

    // `/profile` is the signed-in own-profile route: private caching, the viewer
    // fixture posts and the current primary-navigation entry.
    const profile = await page.goto(`${origin}/profile`, {
      waitUntil: "networkidle",
    });
    check(
      profile.headers()["cache-control"] === "private, no-store",
      `signed-in profile cache-control: ${profile.headers()["cache-control"]}`,
    );
    check(
      (await page.locator("main#flora-main h1").textContent()) === "Alice",
      "own profile lost the viewer heading",
    );
    check(
      (await page.locator("main#flora-main li").count()) === 3,
      "own profile did not render the three viewer posts",
    );
    check(
      (await page
        .locator('a[href="/profile"][aria-current="page"]')
        .count()) === 1,
      "the profile navigation entry is not current",
    );
    check(
      (await page.locator('a[href="/profile/alice"]').count()) === 1,
      "own profile lost the public-profile link",
    );
    await page.screenshot({
      path: path.join(outDir, "profile-signed-in.png"),
      fullPage: true,
    });

    // `/settings` is SSR-only: the browser submits real single-use forms and the
    // shell calls the stub upstream with the server-side access token.
    const settings = await page.goto(`${origin}/settings`, {
      waitUntil: "networkidle",
    });
    check(
      settings.headers()["cache-control"] === "private, no-store",
      `signed-in settings cache-control: ${settings.headers()["cache-control"]}`,
    );
    check(
      (await page.locator('form[action="/settings"]').count()) === 2,
      "settings did not render the setup and disable forms",
    );
    check(
      (await page.locator("script").count()) === 0,
      "settings page must stay script-free",
    );
    const payload = await page
      .locator("main#flora-main")
      .getAttribute("data-flora-payload");
    check(payload === null, "settings must not carry a hydration payload");
    await page.screenshot({
      path: path.join(outDir, "settings-signed-in.png"),
      fullPage: true,
    });

    const setupForm = page.locator(
      'form:has(input[name="__flora_form_id"][value="settings-2fa-setup"])',
    );
    await setupForm.locator('input[name="password"]').fill("correct horse");
    await setupForm.locator('button[type="submit"]').click();
    await page.waitForLoadState("networkidle");
    check(
      ((await page.locator("main#flora-main").textContent()) ?? "").includes(
        "JBSWY3DPEHPK3PXP",
      ),
      "setup did not show the one-time secret",
    );
    check(
      (await page.locator('form[action="/settings"]').count()) === 3,
      "setup did not render the confirmation form",
    );
    await page.screenshot({
      path: path.join(outDir, "settings-enrolment.png"),
      fullPage: true,
    });

    const enableForm = page.locator(
      'form:has(input[name="__flora_form_id"][value="settings-2fa-enable"])',
    );
    await enableForm.locator('input[name="code"]').fill("123456");
    await enableForm.locator('button[type="submit"]').click();
    await page.waitForURL(`${origin}/settings?status=enabled`, {
      timeout: 10_000,
    });
    check(
      (await page.locator('[role="status"]').textContent()).includes("enabled"),
      "enable did not render the success notice",
    );

    const disableForm = page.locator(
      'form:has(input[name="__flora_form_id"][value="settings-2fa-disable"])',
    );
    await disableForm.locator('input[name="password"]').fill("correct horse");
    await disableForm.locator('input[name="code"]').fill("654321");
    await disableForm.locator('button[type="submit"]').click();
    await page.waitForURL(`${origin}/settings?status=disabled`, {
      timeout: 10_000,
    });
    check(
      ((await page.locator('[role="status"]').textContent()) ?? "").includes(
        "disabled",
      ),
      "disable did not render the success notice",
    );

    // The composer is a shell-owned SSR-only form: private, script-free, one
    // same-origin form; a valid submit reaches the upstream and redirects.
    const compose = await page.goto(`${origin}/feed/compose`, {
      waitUntil: "networkidle",
    });
    check(
      compose.headers()["cache-control"] === "private, no-store",
      `compose cache-control: ${compose.headers()["cache-control"]}`,
    );
    check(
      (await page.locator('form[action="/feed/compose"]').count()) === 1,
      "compose form missing",
    );
    check(
      (await page.locator('textarea[name="content"]').count()) === 1,
      "compose textarea missing",
    );
    check(
      (await page.locator("script").count()) === 0,
      "compose page must stay script-free",
    );
    await page.screenshot({
      path: path.join(outDir, "compose.png"),
      fullPage: true,
    });
    await page.fill('textarea[name="content"]', "shell compose smoke");
    await page.click('form[action="/feed/compose"] button[type="submit"]');
    await page.waitForURL(`${origin}/feed`, { timeout: 10_000 });
    check(postAttempts === 1, `expected one post attempt, got ${postAttempts}`);
    check(
      lastPostContent === "shell compose smoke",
      `compose sent ${JSON.stringify(lastPostContent)}`,
    );

    // A signed-in browser is redirected away from the form.
    await page.goto(`${origin}/login`, { waitUntil: "networkidle" });
    check(
      page.url() === `${origin}/feed`,
      `signed-in login did not redirect: ${page.url()}`,
    );

    // Logout through the header form: the hidden CSRF field is the no-JS path,
    // the upstream session is revoked and both `__Host-` cookies are cleared.
    await page.goto(`${origin}/feed`, { waitUntil: "networkidle" });
    await page.click('form[action="/logout"] button[type="submit"]');
    await page.waitForURL(`${origin}/login`, { timeout: 10_000 });
    check(
      (await page.locator('a[href="/login"]').count()) >= 1,
      "signed-out header lost the sign-in link",
    );
    check(
      (await page.locator('form[action="/logout"]').count()) === 0,
      "signed-out header still offers the logout form",
    );
    const afterLogout = await context.cookies();
    check(
      !afterLogout.some((cookie) => cookie.name === "__Host-flora_refresh"),
      "logout kept the session cookie",
    );
    check(
      logoutAttempts === 1,
      `expected one upstream revoke, got ${logoutAttempts}`,
    );
    await page.goto(`${origin}/login`, { waitUntil: "networkidle" });
    check(
      page.url() === `${origin}/login`,
      `logout did not sign out: ${page.url()}`,
    );

    // Rejected credentials render the alert and issue no session.
    const rejected = await browser.newContext();
    const rejectedPage = await rejected.newPage();
    await rejectedPage.goto(`${origin}/login`);
    await rejectedPage.fill('input[name="identifier"]', "alice@example.com");
    await rejectedPage.fill('input[name="password"]', "wrong");
    await rejectedPage.click('button[type="submit"]');
    await rejectedPage.waitForLoadState("networkidle");
    check(
      (await rejectedPage.locator('[role="alert"]').count()) === 1,
      "missing error alert",
    );
    await rejectedPage.screenshot({
      path: path.join(outDir, "login-rejected.png"),
      fullPage: true,
    });
    const rejectedCookies = await rejected.cookies();
    check(
      !rejectedCookies.some((cookie) => cookie.name === "__Host-flora_refresh"),
      "rejected login issued a session",
    );

    // RTL locale keeps the form and its direction.
    const rtl = await browser.newContext({ locale: "ar" });
    const rtlPage = await rtl.newPage();
    await rtlPage.goto(`${origin}/login`);
    check(
      (await rtlPage.locator("html").getAttribute("dir")) === "rtl",
      "ar login is not RTL",
    );
    await rtlPage.screenshot({
      path: path.join(outDir, "login-ar.png"),
      fullPage: true,
    });

    check(
      consoleErrors.length === 0,
      `console errors: ${consoleErrors.join(" | ")}`,
    );
    check(
      loginAttempts >= 2,
      `expected at least two auth attempts, got ${loginAttempts}`,
    );
    check(
      twoFactorSetupAttempts === 1 &&
        twoFactorEnableAttempts === 1 &&
        twoFactorDisableAttempts === 1,
      `unexpected 2FA calls: setup=${twoFactorSetupAttempts} enable=${twoFactorEnableAttempts} disable=${twoFactorDisableAttempts}`,
    );
    await browser.close();

    // An account that still needs its profile lands on `/profile`, not `/feed`.
    const completion = await playwright.chromium.launch();
    try {
      const completionContext = await completion.newContext();
      const completionPage = await completionContext.newPage();
      await completionPage.goto(`${origin}/login`);
      await completionPage.fill(
        'input[name="identifier"]',
        "alice@example.com",
      );
      await completionPage.fill('input[name="password"]', "complete profile");
      await completionPage.click('button[type="submit"]');
      await completionPage.waitForURL(`${origin}/profile`, {
        timeout: 10_000,
      });
      check(
        (await completionPage.locator("main#flora-main h1").textContent()) ===
          "Alice",
        "profile completion redirect lost the own-profile page",
      );
      await completionPage.screenshot({
        path: path.join(outDir, "profile-completion.png"),
        fullPage: true,
      });
    } finally {
      await completion.close();
    }
  } finally {
    shell.kill();
    auth.close();
  }

  const report = {
    origin,
    loginAttempts,
    logoutAttempts,
    twoFactorSetupAttempts,
    twoFactorEnableAttempts,
    twoFactorDisableAttempts,
    postAttempts,
    lastPostContent,
    failures,
    shellLog: shellLog.join(""),
  };
  writeFileSync(
    path.join(outDir, "login-smoke.json"),
    `${JSON.stringify(report, null, 2)}\n`,
  );
  if (failures.length > 0) {
    console.error(failures.join("\n"));
    process.exitCode = 1;
    return;
  }
  console.log(
    `p6-1 login smoke: ok (${loginAttempts} auth attempts, ${logoutAttempts} revokes, 2FA ${twoFactorSetupAttempts}/${twoFactorEnableAttempts}/${twoFactorDisableAttempts}, posts ${postAttempts})`,
  );
}

await main();
