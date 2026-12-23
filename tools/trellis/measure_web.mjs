#!/usr/bin/env node
// Client trellis web measurements: reads the authored layout of a surface,
// opens the page in Playwright and writes frame-relative border-box rectangles
// of the declared boxes for `flora-tokens-trellis conformance`.
//
//   node tools/trellis/measure_web.mjs --url <url> --surface <id> \
//     --platform <web|gov|mobile> --k <int> --out <file> \
//     [--root <path>] [--cookie name=value]... \
//     [--login-identifier <value> --login-password <value> \
//      [--login-min-fill-seconds <int>]]
//
// With `--login-*` the harness signs in through the shell's `/login` form in
// Playwright, verifies the signed-in chrome and measures the target with the
// same context cookies. Without them the anonymous path is unchanged.
//
// Exit codes: 0 measurements written; 2 bad arguments, sign-in failure, missing
// layout or DOM element, Playwright unavailable, or IO failure.
//
// Law: documents/design/client_trellis.md §4 (frame-relative conformance).

import { existsSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const PLATFORMS = Object.freeze(["web", "gov", "mobile"]);
export const MAIN_SELECTOR = "#flora-main";
export const DEFAULT_LOGIN_MIN_FILL_SECONDS = 3;

const LOGIN_PATH = "/login";
const SIGNED_IN_MARKER = 'form[action="/logout"]';
// The shell compares whole seconds, so submit a little after the minimum.
const LOGIN_MIN_FILL_MARGIN_MS = 250;

// Surface and box ids become CSS class tokens and layout file names.
const NAME_PATTERN = /^[a-z][a-z0-9]*(?:_[a-z0-9]+)*$/;

const VALUE_FLAGS = new Set([
  "--root",
  "--url",
  "--surface",
  "--platform",
  "--k",
  "--out",
  "--login-identifier",
  "--login-password",
  "--login-min-fill-seconds",
]);

const USAGE = [
  "usage: node tools/trellis/measure_web.mjs --url <url> --surface <id> --platform <web|gov|mobile> --k <int> --out <file> [options]",
  '  --root <path>        repository root with design/layout/ (default ".")',
  "  --url <url>          page to measure (http or https)",
  "  --surface <id>       surface id; layout is design/layout/<platform>/<id>.json",
  "  --platform <name>    web, gov or mobile",
  "  --k <int>            fine-cell step in sPx (CSS px at browser zoom 100%)",
  "  --out <file>         measurements JSON path, relative to --root",
  "  --cookie name=value  cookie for the target origin (repeatable)",
  "  --login-identifier <value>  sign in through /login before measuring",
  "  --login-password <value>    password for --login-identifier; never printed",
  "  --login-min-fill-seconds <int>  delay before the login submit (default 3)",
  "  (start the shell for --login-* with SHELL_PUBLIC_ORIGIN=<origin>, or the login POST gets 403)",
  "  --help               print this help",
].join("\n");

function isPlainObject(value) {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/**
 * Parses the frozen CLI contract.
 * Returns `{ok: true, options}` or `{ok: false, message}`.
 */
export function parseArguments(argv) {
  const options = {
    help: false,
    root: ".",
    url: null,
    surface: null,
    platform: null,
    k: null,
    out: null,
    cookies: [],
  };
  const seen = new Set();
  let loginIdentifier = null;
  let loginPassword = null;
  let loginMinFillSeconds = null;

  for (let index = 0; index < argv.length; index += 1) {
    const argument = argv[index];
    if (argument === "--help") {
      options.help = true;
      continue;
    }
    if (argument === "--cookie") {
      const value = argv[index + 1];
      if (value === undefined || value.startsWith("--")) {
        return { ok: false, message: "--cookie needs a value" };
      }
      index += 1;
      const separator = value.indexOf("=");
      if (separator <= 0) {
        return { ok: false, message: "--cookie needs name=value" };
      }
      options.cookies.push({
        name: value.slice(0, separator),
        value: value.slice(separator + 1),
      });
      continue;
    }
    if (!VALUE_FLAGS.has(argument)) {
      return { ok: false, message: `unknown argument: ${argument}` };
    }
    if (seen.has(argument)) {
      return { ok: false, message: `${argument} given more than once` };
    }
    const value = argv[index + 1];
    if (value === undefined || value.startsWith("--")) {
      return { ok: false, message: `${argument} needs a value` };
    }
    seen.add(argument);
    index += 1;
    if (argument === "--root") options.root = value;
    else if (argument === "--url") options.url = value;
    else if (argument === "--surface") options.surface = value;
    else if (argument === "--platform") options.platform = value;
    else if (argument === "--k") options.k = value;
    else if (argument === "--login-identifier") loginIdentifier = value;
    else if (argument === "--login-password") loginPassword = value;
    else if (argument === "--login-min-fill-seconds") {
      loginMinFillSeconds = value;
    } else options.out = value;
  }

  if (options.help) return { ok: true, options };

  if (options.url === null) return { ok: false, message: "--url is required" };
  if (options.surface === null)
    return { ok: false, message: "--surface is required" };
  if (options.platform === null) {
    return { ok: false, message: "--platform is required" };
  }
  if (options.k === null) return { ok: false, message: "--k is required" };
  if (options.out === null) return { ok: false, message: "--out is required" };

  if ((loginIdentifier === null) !== (loginPassword === null)) {
    return {
      ok: false,
      message: "--login-identifier and --login-password must be given together",
    };
  }
  if (loginIdentifier !== null) {
    if (loginIdentifier.length === 0) {
      return { ok: false, message: "--login-identifier must not be empty" };
    }
    if (loginPassword.length === 0) {
      return { ok: false, message: "--login-password must not be empty" };
    }
    let minFillSeconds = DEFAULT_LOGIN_MIN_FILL_SECONDS;
    if (loginMinFillSeconds !== null) {
      if (!/^\d+$/.test(loginMinFillSeconds)) {
        return {
          ok: false,
          message: "--login-min-fill-seconds must be a non-negative integer",
        };
      }
      minFillSeconds = Number(loginMinFillSeconds);
      if (!Number.isSafeInteger(minFillSeconds)) {
        return {
          ok: false,
          message: "--login-min-fill-seconds must be a non-negative integer",
        };
      }
    }
    options.login = {
      identifier: loginIdentifier,
      password: loginPassword,
      minFillSeconds,
    };
  } else if (loginMinFillSeconds !== null) {
    return {
      ok: false,
      message:
        "--login-min-fill-seconds requires --login-identifier and --login-password",
    };
  }

  if (!PLATFORMS.includes(options.platform)) {
    return {
      ok: false,
      message: `--platform must be one of ${PLATFORMS.join(", ")}`,
    };
  }
  if (!NAME_PATTERN.test(options.surface)) {
    return { ok: false, message: "--surface must be snake_case" };
  }
  if (!/^\d+$/.test(options.k)) {
    return { ok: false, message: "--k must be a positive integer" };
  }
  options.k = Number(options.k);
  if (!Number.isSafeInteger(options.k) || options.k < 1) {
    return { ok: false, message: "--k must be a positive integer" };
  }

  let url;
  try {
    url = new URL(options.url);
  } catch {
    return { ok: false, message: "--url must be an http(s) URL" };
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") {
    return { ok: false, message: "--url must be an http(s) URL" };
  }

  return { ok: true, options };
}

/** Removes every copy of a secret from a message before it is printed. */
export function redactSecret(message, secret) {
  if (typeof secret !== "string" || secret.length === 0) return message;
  return message.split(secret).join("[redacted]");
}

/** CSS class prefix shared by every box of a surface. */
export function classPrefix(platform, surface) {
  return `flora-trellis-${platform}-${surface}-`;
}

/** Selector of one declared box class. */
export function boxSelector(prefix, id) {
  return `.${prefix}${id}`;
}

/** Ids of repeat rows: `<item>[0]` … `<item>[count-1]`. */
export function assignRepeatIds(item, count) {
  const ids = [];
  for (let index = 0; index < count; index += 1) {
    ids.push(`${item}[${index}]`);
  }
  return ids;
}

/**
 * Converts a border-box rect into frame-relative sPx. Both edges of each axis
 * are measured from the frame's near edge; the frame origin may be fractional.
 */
export function rectRelativeTo(rect, origin) {
  return {
    left: Math.round(rect.left - origin.left),
    top: Math.round(rect.top - origin.top),
    right: Math.round(rect.right - origin.left),
    bottom: Math.round(rect.bottom - origin.top),
  };
}

/** Builds the exact measurements document the Rust conformance job reads. */
export function measurementDocument({ surface, platform, k, boxes }) {
  return {
    surface,
    platform,
    k,
    boxes: boxes.map((box) => ({
      id: box.id,
      left: box.left,
      top: box.top,
      right: box.right,
      bottom: box.bottom,
    })),
  };
}

function normalizeBox(box, index, layoutPath) {
  if (!isPlainObject(box)) {
    throw new Error(`layout ${layoutPath}: box #${index} must be an object`);
  }
  if (typeof box.id !== "string" || !NAME_PATTERN.test(box.id)) {
    throw new Error(
      `layout ${layoutPath}: box #${index} needs a snake_case "id"`,
    );
  }
  let repeat = null;
  if (box.repeat !== undefined) {
    if (
      !isPlainObject(box.repeat) ||
      typeof box.repeat.item !== "string" ||
      !NAME_PATTERN.test(box.repeat.item)
    ) {
      throw new Error(
        `layout ${layoutPath}: box "${box.id}" needs a snake_case repeat.item`,
      );
    }
    repeat = { item: box.repeat.item };
  }
  return { id: box.id, repeat };
}

function loadLayout(root, { platform, surface }) {
  const layoutPath = path.join(
    root,
    "design",
    "layout",
    platform,
    `${surface}.json`,
  );
  let text;
  try {
    text = readFileSync(layoutPath, "utf8");
  } catch {
    throw new Error(`layout not found: ${layoutPath}`);
  }
  let doc;
  try {
    doc = JSON.parse(text);
  } catch (error) {
    throw new Error(`layout ${layoutPath} is not valid JSON: ${error.message}`);
  }
  if (!isPlainObject(doc)) {
    throw new Error(`layout ${layoutPath} must be a JSON object`);
  }
  if (doc.surface !== undefined && doc.surface !== surface) {
    throw new Error(
      `layout ${layoutPath} declares surface "${doc.surface}", expected "${surface}"`,
    );
  }
  if (doc.platform !== undefined && doc.platform !== platform) {
    throw new Error(
      `layout ${layoutPath} declares platform "${doc.platform}", expected "${platform}"`,
    );
  }
  if (!Array.isArray(doc.boxes)) {
    throw new Error(`layout ${layoutPath} has no "boxes" array`);
  }
  const boxes = doc.boxes.map((box, index) =>
    normalizeBox(box, index, layoutPath),
  );
  const ids = new Set();
  for (const box of boxes) {
    if (ids.has(box.id)) {
      throw new Error(`layout ${layoutPath} repeats box id "${box.id}"`);
    }
    ids.add(box.id);
  }
  for (const box of boxes) {
    if (box.repeat && !ids.has(box.repeat.item)) {
      throw new Error(
        `layout ${layoutPath}: box "${box.id}" repeats undeclared box "${box.repeat.item}"`,
      );
    }
  }
  return { layoutPath, boxes };
}

// The template of a repeat is rendered only as `<item>[i]` rows.
function measurementPlan(boxes, prefix) {
  const templates = new Set();
  for (const box of boxes) {
    if (box.repeat) templates.add(box.repeat.item);
  }
  const plan = [];
  for (const box of boxes) {
    if (templates.has(box.id)) continue;
    plan.push({
      id: box.id,
      selector: boxSelector(prefix, box.id),
      repeat:
        box.repeat === null
          ? null
          : {
              item: box.repeat.item,
              selector: boxSelector(prefix, box.repeat.item),
            },
    });
  }
  return plan;
}

function loadPlaywright(root) {
  const requireFromWeb = createRequire(
    path.resolve(root, "apps", "web", "package.json"),
  );
  try {
    return requireFromWeb("playwright");
  } catch (error) {
    throw new Error(
      `cannot load playwright from apps/web (${error.message}); install apps/web dependencies first`,
    );
  }
}

function cookieObjects(cookies, targetUrl) {
  const { origin } = new URL(targetUrl);
  return cookies.map((cookie) => ({
    name: cookie.name,
    value: cookie.value,
    url: origin,
    secure: cookie.name.startsWith("__Host-"),
    sameSite: "Lax",
  }));
}

// Runs inside the page: no Node or module scope is available here.
function readBoxesInPage({ mainSelector, plan }) {
  const rectOf = (element) => {
    const rect = element.getBoundingClientRect();
    return {
      left: rect.left,
      top: rect.top,
      right: rect.right,
      bottom: rect.bottom,
    };
  };
  const origin = document.querySelector(mainSelector);
  if (!origin) {
    throw new Error(`origin ${mainSelector} is not in the DOM`);
  }
  const boxes = plan.map((box) => {
    const element = document.querySelector(box.selector);
    if (!element) {
      throw new Error(`box "${box.id}" is not in the DOM (${box.selector})`);
    }
    let repeat = null;
    if (box.repeat) {
      const rows = Array.from(element.querySelectorAll(box.repeat.selector));
      repeat = { item: box.repeat.item, rows: rows.map(rectOf) };
    }
    return { id: box.id, rect: rectOf(element), repeat };
  });
  return { origin: rectOf(origin), boxes };
}

function assembleDocument({ surface, platform, k }, raw) {
  const boxes = [];
  for (const record of raw.boxes) {
    boxes.push({ id: record.id, ...rectRelativeTo(record.rect, raw.origin) });
    if (record.repeat) {
      const ids = assignRepeatIds(
        record.repeat.item,
        record.repeat.rows.length,
      );
      for (let index = 0; index < ids.length; index += 1) {
        boxes.push({
          id: ids[index],
          ...rectRelativeTo(record.repeat.rows[index], raw.origin),
        });
      }
    }
  }
  return measurementDocument({ surface, platform, k, boxes });
}

// Signs in through the shell's no-JS form so the measurement context carries
// the shell session cookies. The password never leaves this function in errors.
async function signIn(page, options) {
  const { identifier, password, minFillSeconds } = options.login;
  const loginUrl = `${new URL(options.url).origin}${LOGIN_PATH}`;
  try {
    await page.goto(loginUrl);
    await page.waitForSelector("#login-identifier");
    await page.fill("#login-identifier", identifier);
    await page.fill("#login-password", password);
    await page.waitForTimeout(minFillSeconds * 1000 + LOGIN_MIN_FILL_MARGIN_MS);
    const navigation = page.waitForNavigation({ waitUntil: "load" });
    await page.locator('form[action="/login"] button[type="submit"]').click();
    const response = await navigation;
    const status = response === null ? null : response.status();
    if (new URL(page.url()).pathname === LOGIN_PATH) {
      const detail = status === null ? "" : ` (HTTP ${status})`;
      throw new Error(
        `still on ${LOGIN_PATH}${detail}; check the credentials, --login-min-fill-seconds and that --url is the shell origin`,
      );
    }
    if (status === null || status < 200 || status >= 400) {
      const detail = status === null ? "missing" : `HTTP ${status}`;
      throw new Error(`landing response ${detail} is not 2xx/3xx`);
    }
    if ((await page.locator(SIGNED_IN_MARKER).count()) === 0) {
      throw new Error(
        `the landing page carries no signed-in marker ${SIGNED_IN_MARKER}`,
      );
    }
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    throw new Error(`sign-in failed: ${redactSecret(message, password)}`);
  }
}

async function measurePage({ root, options, layout, prefix }) {
  const { chromium } = loadPlaywright(root);
  const browser = await chromium.launch({ headless: true });
  try {
    const context = await browser.newContext({
      viewport: { width: 1920, height: 1080 },
      deviceScaleFactor: 1,
      locale: "ru-RU",
    });
    if (options.cookies.length > 0) {
      await context.addCookies(cookieObjects(options.cookies, options.url));
    }
    const page = await context.newPage();
    if (options.login) {
      await signIn(page, options);
    }
    await page.goto(options.url);
    await page.waitForSelector(MAIN_SELECTOR);
    await page.waitForLoadState("networkidle");
    await page.evaluate(() => document.fonts.ready.then(() => true));
    const raw = await page.evaluate(readBoxesInPage, {
      mainSelector: MAIN_SELECTOR,
      plan: measurementPlan(layout.boxes, prefix),
    });
    return assembleDocument(options, raw);
  } finally {
    await browser.close();
  }
}

export async function main(argv) {
  const parsed = parseArguments(argv);
  if (!parsed.ok) {
    console.error(`measure_web: ${parsed.message}`);
    console.error(USAGE);
    return 2;
  }
  const { options } = parsed;
  if (options.help) {
    console.log(USAGE);
    return 0;
  }

  try {
    const root = path.resolve(process.cwd(), options.root);
    if (!existsSync(root) || !statSync(root).isDirectory()) {
      throw new Error(`--root ${root}: not a directory`);
    }
    const layout = loadLayout(root, options);
    const prefix = classPrefix(options.platform, options.surface);
    const document = await measurePage({ root, options, layout, prefix });
    const outPath = path.resolve(root, options.out);
    writeFileSync(outPath, `${JSON.stringify(document, null, 2)}\n`, "utf8");
    console.log(
      `measure_web: ${options.platform}/${options.surface} k=${options.k}: ${document.boxes.length} box(es) -> ${outPath}`,
    );
    return 0;
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    console.error(`measure_web: ${message}`);
    return 2;
  }
}

const isMain =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (isMain) {
  main(process.argv.slice(2))
    .then((code) => {
      process.exitCode = code;
    })
    .catch((error) => {
      const message = error instanceof Error ? error.message : String(error);
      console.error(`measure_web: ${message}`);
      process.exitCode = 2;
    });
}
