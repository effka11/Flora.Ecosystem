/**
 * P6-4 (W7b2b) browser scenario: staged voice/video/photo collages in the chat composer.
 *
 * Manual harness, not part of `npm test`: it spawns `next dev` on :3100, stubs the
 * messaging transport (there is no local `flora-api`) and drives Chromium through
 * `playwright` (already a devDependency).
 *
 * Run:
 *   npx playwright install chromium
 *   node "app/(dashboard)/messages/__tests__/compose_stage_collage.mjs"
 *
 * Scenario:
 *   1. dev session via the `/login` bypass, then `/messages` with one stubbed conversation;
 *   2. empty composer (mic, no send), invalid photo type, cancelled picker;
 *   3. video cap (4th clip rejected), photo cap (11th file rejected at 10, grid wraps);
 *   4. stage 5 photos + 2 videos + 2 voices, check `aria-label`/`aria-busy`, focusability;
 *   5. keyboard: Shift+Tab reaches the stage, Enter removes an item, focus returns to the
 *      stage, Escape closes the stage without sending and returns focus to the composer;
 *   6. send: one bubble carrying a 5-photo collage, 2 videos and 2 voice cards.
 */
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { chromium } from "playwright";

const webRoot = resolve(import.meta.dirname, "../../../..");
const fixtures = join(tmpdir(), `flora-p6-4-${process.pid}`);
const BASE = process.env.P6_4_BASE ?? "http://localhost:3100";
const results = [];
let failures = 0;

// 64×64 PNG and a ~1 s VP8 WebM: the scenario only needs decodable media, not quality.
const PNG_BASE64 =
  "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAACXBIWXMAAAABAAAAAQBPJcTWAAAAgUlEQVR4nNXOQQ0AIBDAsJFMD06wgv8nIu5BVgVd+x7KJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7iJE7i/B2YegxLAeeDuemrAAAAAElFTkSuQmCC";
const WEBM_BASE64 =
  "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";

function check(name, ok, detail = "") {
  results.push({ name, ok, detail });
  if (!ok) failures += 1;
  console.log(
    `${ok ? "PASS" : "FAIL"} ${name}${detail ? ` :: ${detail}` : ""}`,
  );
}

async function waitForServer(url, timeoutMs) {
  const started = Date.now();
  while (Date.now() - started < timeoutMs) {
    try {
      const res = await fetch(url, { redirect: "manual" });
      if (res.status < 500) return;
    } catch {
      /* not up yet */
    }
    await new Promise((resolveDelay) => setTimeout(resolveDelay, 1000));
  }
  throw new Error("dev server did not become ready");
}

function writeFixtures() {
  mkdirSync(fixtures, { recursive: true });
  const photos = Array.from({ length: 5 }, (_, index) => {
    const path = join(fixtures, `photo-${index + 1}.png`);
    writeFileSync(path, Buffer.from(PNG_BASE64, "base64"));
    return path;
  });
  const clips = Array.from({ length: 4 }, (_, index) => {
    const path = join(fixtures, `clip-${index + 1}.webm`);
    writeFileSync(path, Buffer.from(WEBM_BASE64, "base64"));
    return path;
  });
  const invalid = join(fixtures, "not-a-photo.txt");
  writeFileSync(invalid, "not an image");
  return { photos, clips, invalid };
}

async function stagedCounts(page) {
  return page.evaluate(() => {
    const root = document.querySelector("[data-staged-media]");
    if (!root) {
      return {
        total: 0,
        images: 0,
        videos: 0,
        voices: 0,
        label: null,
        busy: null,
      };
    }
    return {
      total: root.querySelectorAll("[data-staged-kind]").length,
      images: root.querySelectorAll('[data-staged-kind="image"]').length,
      videos: root.querySelectorAll('[data-staged-kind="video"]').length,
      voices: root.querySelectorAll('[data-staged-kind="voice"]').length,
      label: root.getAttribute("aria-label"),
      busy: root.getAttribute("aria-busy"),
    };
  });
}

async function waitStage(page, expected) {
  await page.waitForFunction(
    (want) => {
      const root = document.querySelector("[data-staged-media]");
      if (!root) return false;
      const count = (kind) =>
        root.querySelectorAll(`[data-staged-kind="${kind}"]`).length;
      return (
        count("image") === want.images &&
        count("video") === want.videos &&
        count("voice") === want.voices &&
        root.getAttribute("aria-busy") === "false"
      );
    },
    expected,
    { timeout: 30000 },
  );
}

async function stageVoice(page, want) {
  await page.locator('button[aria-label="Вложения"]').click();
  await page.getByRole("button", { name: "Голосовое", exact: true }).click();
  const stop = page.locator('button[aria-label="Остановить запись"]');
  await stop.waitFor({ state: "visible", timeout: 15000 });
  await page.waitForTimeout(1300);
  await stop.click();
  await page.waitForFunction(
    (count) =>
      document.querySelectorAll('[data-staged-kind="voice"]').length === count,
    want,
    { timeout: 30000 },
  );
}

const { photos, clips, invalid } = writeFixtures();

const server = spawn("npx next dev --webpack -p 3100", {
  cwd: webRoot,
  env: { ...process.env, NEXT_PUBLIC_DEV_AUTO_AUTH: "1" },
  shell: true,
  stdio: ["ignore", "pipe", "pipe"],
});
server.stdout.on("data", (chunk) => process.stdout.write(`[next] ${chunk}`));
server.stderr.on("data", (chunk) => process.stderr.write(`[next] ${chunk}`));

let browser = null;
try {
  await waitForServer(`${BASE}/messages`, 240000);
  console.log("dev server ready");

  browser = await chromium.launch({
    headless: true,
    args: [
      "--use-fake-device-for-media-stream",
      "--use-fake-ui-for-media-stream",
      "--autoplay-policy=no-user-gesture-required",
    ],
  });
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    permissions: ["microphone"],
  });
  const page = await context.newPage();
  const consoleErrors = [];
  page.on("console", (msg) => {
    if (msg.type() === "error") consoleErrors.push(msg.text());
  });
  page.on("pageerror", (err) =>
    consoleErrors.push(`pageerror: ${err.message}`),
  );

  // The legacy chat reads /api/messaging; this environment has no local backend, so the
  // transport is stubbed and only the UI/composer path is exercised.
  const peerUuid = "00000000-0000-4001-8000-000000000001";
  const conversationUuid = "00000000-0000-4002-8000-000000000001";
  const conversationRow = {
    conversationUuid,
    otherUserUuid: peerUuid,
    otherUsername: "anna_moroz",
    otherDisplayName: "Анна Морозова",
    otherAvatarUuid: null,
    lastMessageEncryptedForMe: null,
    lastMessageContent: "Привет!",
    lastMessageAt: "2026-11-30T10:00:00.000Z",
    lastMessageIsFromMe: false,
    unreadCount: 0,
    otherUserIsOnline: true,
    otherUserLastSeenAt: "2026-11-30T10:00:00.000Z",
    otherAccountBlocked: false,
  };
  const seenMessaging = [];
  await page.route("**/api/messaging/**", async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    const method = request.method();
    seenMessaging.push(`${method} ${path}`);
    const json = (body, status = 200) =>
      route.fulfill({
        status,
        contentType: "application/json",
        body: JSON.stringify(body),
      });
    if (method === "GET" && /\/conversations$/.test(path)) {
      await json({
        items: [conversationRow],
        nextCursor: null,
        hasMore: false,
      });
      return;
    }
    if (method === "GET" && /\/conversations\/[^/]+\/messages$/.test(path)) {
      await json({ items: [], nextCursor: null, hasMore: false });
      return;
    }
    if (method === "GET" && path.endsWith("/unread-count")) {
      await json({ unreadCount: 0, count: 0 });
      return;
    }
    if (method === "GET") {
      await json({}, 404);
      return;
    }
    await route.fulfill({ status: 204, body: "" });
  });

  // `NEXT_PUBLIC_DEV_AUTO_AUTH` only feeds lib/auth's getAccessToken; the packaged
  // client-core transport reads the real session store and throws 401 without it.
  // Use the app's own dev bypass on /login so the store holds `dev-token`.
  await page.goto(`${BASE}/login`, {
    waitUntil: "domcontentloaded",
    timeout: 120000,
  });
  const devBypass = page.getByRole("button", { name: "Войти без авторизации" });
  await devBypass.waitFor({ state: "visible", timeout: 60000 });
  await devBypass.click();
  await page.waitForURL("**/feed", { timeout: 60000 }).catch(() => {});

  await page.goto(`${BASE}/messages`, {
    waitUntil: "domcontentloaded",
    timeout: 120000,
  });
  await page.waitForSelector('[class*="messagesConversationItem"]', {
    timeout: 60000,
  });
  await page.locator('[class*="messagesConversationItem"]').first().click();
  // A fresh dev profile has no FSCP material; the unlock sheet may auto-open.
  const unlockClose = page.locator('button[aria-label="Закрыть"]');
  if ((await unlockClose.count()) > 0)
    await unlockClose
      .first()
      .click()
      .catch(() => {});
  const composer = page.locator('textarea[placeholder="Сообщение…"]');
  await composer.waitFor({ state: "visible", timeout: 30000 });
  if ((await unlockClose.count()) > 0)
    await unlockClose
      .first()
      .click()
      .catch(() => {});

  const photoInput = page.locator(
    'input[accept="image/jpeg,image/png,image/webp"]',
  );
  const videoInput = page.locator('input[accept="video/*"]');

  // Empty composer.
  check(
    "empty composer shows mic, not send",
    (await page.locator('button[aria-label="Отправить"]').count()) === 0 &&
      (await page
        .locator('button[aria-label="Голосовое сообщение"]')
        .count()) === 1,
  );

  // Error paths: unsupported type and a cancelled picker.
  await photoInput.setInputFiles(invalid);
  await page
    .getByText("Поддерживаются JPEG, PNG и WebP до 5 МБ.")
    .waitFor({ timeout: 10000 });
  check(
    "invalid photo type reports the supported list",
    (await page.getByText("Поддерживаются JPEG, PNG и WebP до 5 МБ.").count()) >
      0,
  );
  await photoInput.setInputFiles([]);
  check(
    "cancelled photo picker stages nothing",
    (await stagedCounts(page)).total === 0,
  );

  // Video cap: 3 staged in one pick, the 4th is reported.
  await videoInput.setInputFiles(clips.slice(0, 3));
  await waitStage(page, { images: 0, videos: 3, voices: 0 });
  await videoInput.setInputFiles(clips[3]);
  await page
    .getByText("Не более 3 видео в одном сообщении.")
    .waitFor({ timeout: 10000 });
  check(
    "fourth video reports the 3-video limit",
    (await page.getByText("Не более 3 видео в одном сообщении.").count()) > 0,
  );

  // Photo cap (10, above the old 4): the 11th file is rejected, ten stay staged.
  await page.locator("[data-staged-remove]").first().focus();
  await page.keyboard.press("Escape");
  await page.waitForSelector("[data-staged-media]", {
    state: "detached",
    timeout: 10000,
  });
  await photoInput.setInputFiles(
    Array.from({ length: 11 }, (_, index) => photos[index % photos.length]),
  );
  await waitStage(page, { images: 10, videos: 0, voices: 0 });
  const cappedCounts = await stagedCounts(page);
  check(
    "eleventh photo is rejected at the 10-photo cap",
    cappedCounts.images === 10 && cappedCounts.total === 10,
    JSON.stringify(cappedCounts),
  );

  // Main path: 5 photos + 2 videos + 2 voices in one stage.
  await page.locator("[data-staged-remove]").first().focus();
  await page.keyboard.press("Escape");
  await page.waitForSelector("[data-staged-media]", {
    state: "detached",
    timeout: 10000,
  });
  await photoInput.setInputFiles(photos);
  await waitStage(page, { images: 5, videos: 0, voices: 0 });
  await videoInput.setInputFiles(clips.slice(0, 2));
  await waitStage(page, { images: 5, videos: 2, voices: 0 });
  await stageVoice(page, 1);
  await stageVoice(page, 2);

  const counts = await stagedCounts(page);
  check(
    "stage holds 5 photos, 2 videos and 2 voices",
    counts.images === 5 && counts.videos === 2 && counts.voices === 2,
    JSON.stringify(counts),
  );
  check(
    "stage aria-label summarizes mixed kinds",
    counts.label === "5 фото · 2 видео · 2 голосовых",
    String(counts.label),
  );
  check(
    "stage label uses no em dash",
    !String(counts.label).includes("\u2014"),
  );

  const focusable = await page.evaluate(() => {
    const buttons = Array.from(
      document.querySelectorAll("[data-staged-remove]"),
    );
    return (
      buttons.length > 0 &&
      buttons.every((button) => button.tabIndex >= 0 && !button.disabled)
    );
  });
  check("all staged remove controls are focusable", focusable);

  // The stage sits before the field in DOM order, so the reverse tab stop from the
  // composer lands on the stage controls.
  await composer.focus();
  let reachedByTab = false;
  for (let index = 0; index < 4; index += 1) {
    await page.keyboard.press("Shift+Tab");
    reachedByTab = await page.evaluate(
      () => document.activeElement?.hasAttribute("data-staged-remove") === true,
    );
    if (reachedByTab) break;
  }
  check(
    "Shift+Tab from the composer reaches a staged remove control",
    reachedByTab,
  );

  const beforeRemove = await stagedCounts(page);
  await page
    .locator('[data-staged-kind="video"] [data-staged-remove]')
    .first()
    .focus();
  await page.keyboard.press("Enter");
  await page.waitForFunction(
    (want) =>
      document.querySelectorAll('[data-staged-kind="video"]').length === want,
    beforeRemove.videos - 1,
    { timeout: 10000 },
  );
  const afterRemove = await stagedCounts(page);
  const focusAfterRemove = await page.evaluate(
    () => document.activeElement?.hasAttribute("data-staged-remove") === true,
  );
  check(
    "Enter removes one staged video",
    afterRemove.videos === beforeRemove.videos - 1 &&
      afterRemove.images === beforeRemove.images &&
      afterRemove.voices === beforeRemove.voices,
    JSON.stringify(afterRemove),
  );
  check(
    "focus returns to a staged remove control after removal",
    focusAfterRemove,
  );

  // Escape closes the stage and never sends.
  const bubblesBeforeEscape = await page
    .locator("[data-messages-bubble-wrap]")
    .count();
  await page.locator("[data-staged-remove]").first().focus();
  await page.keyboard.press("Escape");
  await page.waitForSelector("[data-staged-media]", {
    state: "detached",
    timeout: 10000,
  });
  const escapedCounts = await stagedCounts(page);
  const focusAfterEscape = await page.evaluate(
    () => document.activeElement?.tagName === "TEXTAREA",
  );
  const bubblesAfterEscape = await page
    .locator("[data-messages-bubble-wrap]")
    .count();
  check("Escape closes the stage", escapedCounts.total === 0);
  check("Escape does not send", bubblesAfterEscape === bubblesBeforeEscape);
  check("Escape returns focus to the composer", focusAfterEscape);

  // Stage again and send one message with all nine media blocks.
  await photoInput.setInputFiles(photos);
  await waitStage(page, { images: 5, videos: 0, voices: 0 });
  await videoInput.setInputFiles(clips.slice(0, 2));
  await waitStage(page, { images: 5, videos: 2, voices: 0 });
  await stageVoice(page, 1);
  await stageVoice(page, 2);

  const send = page.locator('button[aria-label="Отправить"]');
  await send.waitFor({ state: "visible", timeout: 10000 });
  check("send is enabled once staging settled", await send.isEnabled());
  const collage = page.locator('[data-count="5"]');
  const bubblesBeforeSend = await page
    .locator("[data-messages-bubble-wrap]")
    .count();
  await send.click();
  await page.waitForSelector("[data-staged-media]", {
    state: "detached",
    timeout: 15000,
  });
  // The dev-demo send replaces the (stubbed, empty) thread with the demo thread plus the
  // outgoing message, so the bubble count may grow by more than one.
  await collage.waitFor({ state: "visible", timeout: 20000 });
  const sentBubble = page
    .locator("[data-messages-bubble-wrap]")
    .filter({ has: page.locator('[data-count="5"]') })
    .last();
  const sentSummary = {
    collages: await sentBubble.locator('[data-count="5"]').count(),
    videos: await sentBubble.locator("video").count(),
    voices: await sentBubble
      .locator('button[aria-label="Воспроизвести голосовое"]')
      .count(),
    bubblesGrewBy:
      (await page.locator("[data-messages-bubble-wrap]").count()) -
      bubblesBeforeSend,
  };
  check(
    "send produces one bubble carrying the 5-photo collage",
    sentSummary.bubblesGrewBy >= 1 && sentSummary.collages === 1,
    JSON.stringify(sentSummary),
  );
  check(
    "the sent bubble renders 2 videos",
    sentSummary.videos === 2,
    JSON.stringify(sentSummary),
  );
  check(
    "the sent bubble renders 2 voice cards",
    sentSummary.voices === 2,
    JSON.stringify(sentSummary),
  );

  // Stop-and-send: the take is staged into the shared voice list and sent by the stage effect.
  await page.locator('button[aria-label="Вложения"]').click();
  await page.getByRole("button", { name: "Голосовое", exact: true }).click();
  const stopAndSend = page.locator(
    'button[aria-label="Остановить и отправить голосовое"]',
  );
  await stopAndSend.waitFor({ state: "visible", timeout: 15000 });
  await page.waitForTimeout(1200);
  const voicesBeforeTake = await page
    .locator('button[aria-label="Воспроизвести голосовое"]')
    .count();
  await stopAndSend.click();
  await page.waitForFunction(
    (before) =>
      document.querySelectorAll('button[aria-label="Воспроизвести голосовое"]')
        .length > before,
    voicesBeforeTake,
    { timeout: 20000 },
  );
  check(
    "stop-and-send sends the take as one voice message",
    (await page.locator("[data-staged-media]").count()) === 0,
  );

  // Resource-status lines carry no URL and come from the environment: `/api/auth/*` has no
  // upstream (503), unimplemented messaging GETs return the stub 404 and the dev demo thread
  // points at blobs that do not exist. Only JS errors count.
  const pageErrors = consoleErrors.filter((line) =>
    line.startsWith("pageerror:"),
  );
  const otherConsoleErrors = consoleErrors.filter(
    (line) =>
      !line.startsWith("pageerror:") && !/^Failed to load resource:/.test(line),
  );
  check(
    "no uncaught page errors",
    pageErrors.length === 0,
    pageErrors.join(" | "),
  );
  check(
    "no console errors besides stubbed-resource failures",
    otherConsoleErrors.length === 0,
    otherConsoleErrors.join(" | "),
  );
  console.log("STUBBED", JSON.stringify(seenMessaging));
  console.log("RESULTS", JSON.stringify({ total: results.length, failures }));
} catch (error) {
  failures += 1;
  console.error("VERIFY ERROR", error);
  if (browser) {
    const page = browser.contexts().flatMap((context) => context.pages())[0];
    if (page) {
      console.error("URL", page.url());
      console.error(
        "BODY",
        (await page.textContent("body").catch(() => ""))?.slice(0, 600),
      );
    }
  }
} finally {
  if (browser) await browser.close().catch(() => {});
  if (process.platform === "win32") {
    spawn("taskkill", ["/pid", String(server.pid), "/T", "/F"], {
      stdio: "ignore",
    });
  } else {
    server.kill("SIGTERM");
  }
}

console.log("FINAL", JSON.stringify({ total: results.length, failures }));
process.exit(failures === 0 ? 0 : 1);
