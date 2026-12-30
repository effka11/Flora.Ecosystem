#!/usr/bin/env node
// Client trellis Android measurements: starts the debug shell activity, dumps
// the UIAutomator hierarchy, converts frame-relative node bounds from device px
// to dp, and writes the measurement JSON that `flora-tokens-trellis
// conformance` reads (platform `mobile`, k in dp).
//
//   node tools/trellis/measure_android.mjs --serial <serial> \
//     --activity <pkg>/<activity> --surface <id> --k <int> --out <file> \
//     [--layout <file>] [--extra key=value ...]
//
// Repeatable `--extra key=value` appends `--es key value` to the
// `am start -W -n <activity>` call, so a debug-only intent extra can start the
// shell on a fixed screen before the hierarchy is dumped.
//
// The app exposes Compose test tags as resource ids (`testTagsAsResourceId`);
// non-template box ids of the authored layout must appear in the dump as
// resource ids. A `repeat.item` template and each of its declared descendants
// are rendered once per row under the same resource id, so rows are emitted as
// `<item>[0]` … `<item>[n-1]`.
// Geometry is measured from the app content root tagged `shell_root` (falling
// back to the window root when that tag is not exposed).
//
// Exit codes: 0 measurements written; 2 bad arguments, missing layout, adb or
// dump failure, missing box id, or a non-whole-cell edge.
//
// Law: documents/design/client_trellis.md §4 (frame-relative conformance).

import { execFileSync } from "node:child_process";
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const PLATFORM = "mobile";
export const ROOT_RESOURCE_ID = "shell_root";
export const DENSITY_BASE_DPI = 160;
export const DUMP_ATTEMPTS = 5;
export const DUMP_RETRY_DELAY_MS = 400;

const NAME_PATTERN = /^[a-z][a-z0-9]*(?:_[a-z0-9]+)*$/;
const SERIAL_PATTERN = /^[A-Za-z0-9_.:-]+$/;
const ACTIVITY_PATTERN = /^[A-Za-z0-9_.]+\/[A-Za-z0-9_.$]+$/;
const EXTRA_KEY_PATTERN = /^[A-Za-z][A-Za-z0-9_.]*$/;

const VALUE_FLAGS = new Set([
  "--serial",
  "--activity",
  "--surface",
  "--k",
  "--out",
  "--layout",
]);

const USAGE = [
  "usage: node tools/trellis/measure_android.mjs --serial <serial> --activity <pkg>/<activity> --surface <id> --k <int> --out <file> [--layout <file>] [--extra key=value ...]",
  "  --serial <serial>    adb device serial",
  "  --activity <value>   component to bring to the front (pkg/activity)",
  "  --surface <id>       surface id; box ids come from its mobile layout",
  "  --k <int>            fine-cell step in dp (Android: 5)",
  "  --out <file>         measurements JSON path",
  "  --layout <file>      authored layout path (default design/layout/mobile/<surface>.json)",
  "  --extra key=value    debug intent extra (`am start ... --es key value`); repeatable",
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
    serial: null,
    activity: null,
    surface: null,
    k: null,
    out: null,
    layout: null,
    extras: [],
  };
  const seen = new Set();

  for (let index = 0; index < argv.length; index += 1) {
    const argument = argv[index];
    if (argument === "--help") {
      options.help = true;
      continue;
    }
    if (argument === "--extra") {
      const raw = argv[index + 1];
      if (raw === undefined || raw.startsWith("--")) {
        return { ok: false, message: "--extra needs a key=value" };
      }
      const separator = raw.indexOf("=");
      if (separator <= 0) {
        return { ok: false, message: "--extra must be key=value" };
      }
      const key = raw.slice(0, separator);
      const value = raw.slice(separator + 1);
      if (!EXTRA_KEY_PATTERN.test(key)) {
        return {
          ok: false,
          message: `--extra key "${key}" has unexpected characters`,
        };
      }
      if (value.length === 0) {
        return { ok: false, message: `--extra ${key} needs a non-empty value` };
      }
      options.extras.push({ key, value });
      index += 1;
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
    options[argument.slice(2)] = value;
  }

  if (options.help) return { ok: true, options };

  for (const required of ["serial", "activity", "surface", "k", "out"]) {
    if (options[required] === null) {
      return { ok: false, message: `--${required} is required` };
    }
  }
  if (!SERIAL_PATTERN.test(options.serial)) {
    return { ok: false, message: "--serial has unexpected characters" };
  }
  if (!ACTIVITY_PATTERN.test(options.activity)) {
    return { ok: false, message: "--activity must be <package>/<activity>" };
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
  return { ok: true, options };
}

/** Picks the `Override` value when the device overrides `wm size`. */
export function parseWmSize(text) {
  return parseDisplayValue(text, "size", (value) => {
    const match = /^(\d+)x(\d+)$/.exec(value);
    if (match === null) return null;
    return { widthPx: Number(match[1]), heightPx: Number(match[2]) };
  });
}

/** Picks the `Override` value when the device overrides `wm density`. */
export function parseWmDensity(text) {
  return parseDisplayValue(text, "density", (value) => {
    if (!/^\d+$/.test(value)) return null;
    const dpi = Number(value);
    return dpi >= 1 ? { dpi } : null;
  });
}

function parseDisplayValue(text, key, convert) {
  if (typeof text !== "string") return null;
  const pattern = new RegExp(`(Physical|Override) ${key}:\\s*([^\\s]+)`, "g");
  let physical = null;
  let override = null;
  for (const match of text.matchAll(pattern)) {
    const parsed = convert(match[2]);
    if (parsed === null) continue;
    if (match[1] === "Override") override = parsed;
    else physical = parsed;
  }
  return override ?? physical;
}

/** Parses a UIAutomator bounds attribute: `[left,top][right,bottom]`. */
export function parseBounds(raw) {
  if (typeof raw !== "string") return null;
  const match = /^\[(-?\d+),(-?\d+)\]\[(-?\d+),(-?\d+)\]$/.exec(raw.trim());
  if (match === null) return null;
  const [left, top, right, bottom] = match.slice(1).map(Number);
  if (right <= left || bottom <= top) return null;
  return { left, top, right, bottom };
}

function decodeXmlAttribute(value) {
  return value
    .replace(/&#x([0-9a-fA-F]+);/g, (_match, hex) =>
      String.fromCodePoint(Number.parseInt(hex, 16)),
    )
    .replace(/&#(\d+);/g, (_match, decimal) =>
      String.fromCodePoint(Number(decimal)),
    )
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&amp;/g, "&");
}

const NODE_PATTERN = /<node\b([^>]*?)\/?>/g;
const ATTRIBUTE_PATTERN = /([A-Za-z0-9_:-]+)="([^"]*)"/g;

/**
 * Parses the `uiautomator dump` XML into a flat node list. Attributes keep
 * their raw names; `resourceId` and `bounds` are normalized and `text` is
 * decoded.
 */
export function parseNodes(xml) {
  if (typeof xml !== "string") return [];
  const nodes = [];
  for (const match of xml.matchAll(NODE_PATTERN)) {
    const attributes = {};
    for (const attribute of match[1].matchAll(ATTRIBUTE_PATTERN)) {
      attributes[attribute[1]] = decodeXmlAttribute(attribute[2]);
    }
    nodes.push({
      resourceId: attributes["resource-id"] ?? "",
      text: attributes.text ?? "",
      className: attributes.class ?? "",
      packageName: attributes.package ?? "",
      bounds: parseBounds(attributes.bounds),
    });
  }
  return nodes;
}

/** Device px to dp using the display density in dpi. */
export function pxToDp(px, dpi) {
  return Math.round((px * DENSITY_BASE_DPI) / dpi);
}

/** Frame-relative edge in dp: the origin is subtracted in px before rounding. */
export function edgeDp(pxEdge, originPx, dpi) {
  return pxToDp(pxEdge - originPx, dpi);
}

/** Cell index of a dp edge, or `null` when the edge is not whole cells. */
export function cellOf(edge, k) {
  if (!Number.isInteger(edge) || !Number.isInteger(k) || k < 1) return null;
  return edge % k === 0 ? edge / k : null;
}

/**
 * Concatenated `id`s of repeat rows: `<item>[0]` … `<item>[count-1]`.
 * The template itself and each declared descendant of the template repeat
 * with the same row suffix; row order follows the UI hierarchy.
 */
export function assignRepeatIds(item, count) {
  const ids = [];
  for (let index = 0; index < count; index += 1) {
    ids.push(`${item}[${index}]`);
  }
  return ids;
}

/**
 * Rendered boxes of the authored layout: every non-template box once, every
 * row of a repeating container, and every descendant of a repeat template
 * once per row of that template. A template descendant is read from the dump
 * nodes that carry its authored id (`notif_icon` per row) and numbered by row
 * order, matching the resolver's `<id>[row]` output.
 */
function measurementPlan(boxes) {
  const byId = new Map();
  for (const box of boxes) byId.set(box.id, box);
  const templates = new Map();
  for (const box of boxes) {
    if (isPlainObject(box.repeat) && typeof box.repeat.item === "string") {
      templates.set(box.repeat.item, box.id);
    }
  }
  const templateAncestor = (box) => {
    let current = box;
    const seen = new Set();
    while (true) {
      const parentId = current.parent;
      if (typeof parentId !== "string" || seen.has(parentId)) return null;
      seen.add(parentId);
      if (templates.has(parentId)) return parentId;
      const parent = byId.get(parentId);
      if (parent === undefined) return null;
      current = parent;
    }
  };
  const plan = [];
  for (const box of boxes) {
    if (templates.has(box.id)) continue;
    if (isPlainObject(box.repeat) && typeof box.repeat.item === "string") {
      plan.push({
        kind: "repeat_owner",
        id: box.id,
        template: box.repeat.item,
      });
      continue;
    }
    const template = templateAncestor(box);
    if (template !== null) {
      plan.push({ kind: "repeat_child", id: box.id, template });
      continue;
    }
    plan.push({ kind: "box", id: box.id, template: null });
  }
  return plan;
}

/** Builds the exact measurements document the Rust conformance job reads. */
export function measurementDocument({ surface, k, boxes }) {
  return {
    surface,
    platform: PLATFORM,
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

/**
 * Converts a parsed hierarchy into the measurements document.
 *
 * `layout` is the authored mobile layout (`{frame, boxes}`); every declared box
 * id must be present in the dump. Edges are frame-relative dp and must be whole
 * multiples of `k`.
 */
export function buildMeasurements({
  surface,
  k,
  layout,
  sizePx,
  densityDpi,
  xml,
}) {
  if (!Number.isInteger(densityDpi) || densityDpi < 1) {
    throw new Error(`invalid display density: ${densityDpi} dpi`);
  }
  const nodes = parseNodes(xml);
  if (nodes.length === 0) {
    throw new Error("the UI hierarchy has no nodes");
  }
  const root = nodes.find((node) => node.resourceId === ROOT_RESOURCE_ID);
  const originNode = root ?? nodes[0];
  if (originNode.bounds === null) {
    throw new Error(`content root "${originNode.resourceId}" has no bounds`);
  }
  const origin = originNode.bounds;

  const frameCols = cellOf(edgeDp(origin.right, origin.left, densityDpi), k);
  const frameRows = cellOf(edgeDp(origin.bottom, origin.top, densityDpi), k);
  if (frameCols === null || frameRows === null) {
    throw new Error(
      `content root is not whole cells at k=${k}: ${pxToDp(origin.right - origin.left, densityDpi)}x${pxToDp(origin.bottom - origin.top, densityDpi)} dp`,
    );
  }
  if (layout.frame !== undefined) {
    if (layout.frame.cols !== frameCols || layout.frame.rows !== frameRows) {
      throw new Error(
        `content root frame ${frameCols}x${frameRows} cells does not match the layout frame ${layout.frame.cols}x${layout.frame.rows}`,
      );
    }
  }
  if (sizePx !== undefined) {
    const sizeDp = {
      width: pxToDp(sizePx.widthPx, densityDpi),
      height: pxToDp(sizePx.heightPx, densityDpi),
    };
    if (sizeDp.width !== frameCols * k || sizeDp.height !== frameRows * k) {
      throw new Error(
        `content root ${frameCols * k}x${frameRows * k} dp does not match the display size ${sizeDp.width}x${sizeDp.height} dp`,
      );
    }
  }

  const byResourceId = new Map();
  for (const node of nodes) {
    if (node.resourceId !== "" && !byResourceId.has(node.resourceId)) {
      byResourceId.set(node.resourceId, node);
    }
  }
  const plan = measurementPlan(layout.boxes);
  const nodesFor = (resourceId) =>
    nodes.filter(
      (node) => node.resourceId === resourceId && node.bounds !== null,
    );
  const rowsByOwner = new Map();
  for (const entry of plan) {
    if (entry.kind !== "repeat_owner") continue;
    rowsByOwner.set(entry.id, nodesFor(entry.template));
  }
  const childRows = new Map();
  for (const entry of plan) {
    if (entry.kind !== "repeat_child") continue;
    childRows.set(entry.id, nodesFor(entry.id));
  }
  const missing = [];
  for (const entry of plan) {
    if (entry.kind === "box") {
      if (!byResourceId.has(entry.id)) missing.push(entry.id);
    } else if (entry.kind === "repeat_owner") {
      if (!byResourceId.has(entry.id)) missing.push(entry.id);
      if (rowsByOwner.get(entry.id).length === 0) {
        missing.push(entry.template);
      }
    } else if (childRows.get(entry.id).length === 0) {
      missing.push(entry.id);
    }
  }
  if (missing.length > 0) {
    throw new Error(
      `missing box id(s) in the UI hierarchy: ${missing.join(", ")}; is the ${surface} surface on screen?`,
    );
  }

  const measureNode = (id, node) => {
    if (node.bounds === null) {
      throw new Error(`box "${id}" has no parseable bounds`);
    }
    const measured = {
      id,
      left: edgeDp(node.bounds.left, origin.left, densityDpi),
      top: edgeDp(node.bounds.top, origin.top, densityDpi),
      right: edgeDp(node.bounds.right, origin.left, densityDpi),
      bottom: edgeDp(node.bounds.bottom, origin.top, densityDpi),
    };
    for (const edge of ["left", "top", "right", "bottom"]) {
      if (cellOf(measured[edge], k) === null) {
        throw new Error(
          `box "${id}": ${edge} edge ${measured[edge]} dp is not a multiple of k=${k}`,
        );
      }
    }
    if (measured.right <= measured.left || measured.bottom <= measured.top) {
      throw new Error(
        `box "${id}" has a non-positive measured extent (${measured.left},${measured.top})-(${measured.right},${measured.bottom})`,
      );
    }
    return measured;
  };

  const boxes = [];
  const pushRows = (baseId, rows) => {
    for (const [index, id] of assignRepeatIds(baseId, rows.length).entries()) {
      boxes.push(measureNode(id, rows[index]));
    }
  };
  for (const entry of plan) {
    if (entry.kind === "box") {
      boxes.push(measureNode(entry.id, byResourceId.get(entry.id)));
      continue;
    }
    if (entry.kind === "repeat_owner") {
      boxes.push(measureNode(entry.id, byResourceId.get(entry.id)));
      pushRows(entry.template, rowsByOwner.get(entry.id));
      continue;
    }
    pushRows(entry.id, childRows.get(entry.id));
  }

  return measurementDocument({ surface, k, boxes });
}

function loadLayout(layoutPath, surface) {
  if (!existsSync(layoutPath) || !statSync(layoutPath).isFile()) {
    throw new Error(`layout not found: ${layoutPath}`);
  }
  let doc;
  try {
    doc = JSON.parse(readFileSync(layoutPath, "utf8"));
  } catch (error) {
    throw new Error(`layout ${layoutPath} is not valid JSON: ${error.message}`);
  }
  if (!isPlainObject(doc)) {
    throw new Error(`layout ${layoutPath} must be a JSON object`);
  }
  if (doc.surface !== surface) {
    throw new Error(
      `layout ${layoutPath} declares surface "${doc.surface}", expected "${surface}"`,
    );
  }
  if (doc.platform !== PLATFORM) {
    throw new Error(
      `layout ${layoutPath} declares platform "${doc.platform}", expected "${PLATFORM}"`,
    );
  }
  if (
    !isPlainObject(doc.frame) ||
    !Number.isInteger(doc.frame.cols) ||
    !Number.isInteger(doc.frame.rows)
  ) {
    throw new Error(`layout ${layoutPath} has no integer frame {cols, rows}`);
  }
  if (!Array.isArray(doc.boxes) || doc.boxes.length === 0) {
    throw new Error(`layout ${layoutPath} has no boxes`);
  }
  const ids = new Set();
  for (const box of doc.boxes) {
    if (!isPlainObject(box) || typeof box.id !== "string") {
      throw new Error(`layout ${layoutPath} has a box without an id`);
    }
    if (!NAME_PATTERN.test(box.id)) {
      throw new Error(
        `layout ${layoutPath}: box id "${box.id}" is not snake_case`,
      );
    }
    if (ids.has(box.id)) {
      throw new Error(`layout ${layoutPath} repeats box id "${box.id}"`);
    }
    ids.add(box.id);
  }
  for (const box of doc.boxes) {
    if (box.repeat === undefined) continue;
    if (
      !isPlainObject(box.repeat) ||
      typeof box.repeat.item !== "string" ||
      !NAME_PATTERN.test(box.repeat.item)
    ) {
      throw new Error(
        `layout ${layoutPath}: box "${box.id}" needs a snake_case repeat.item`,
      );
    }
    if (!ids.has(box.repeat.item)) {
      throw new Error(
        `layout ${layoutPath}: box "${box.id}" repeats undeclared box "${box.repeat.item}"`,
      );
    }
  }
  return { path: layoutPath, frame: doc.frame, boxes: doc.boxes };
}

/**
 * Arguments of `adb ...` that start the activity and deliver the debug intent
 * extras. Extras are appended in order as `--es <key> <value>` pairs.
 *
 * With extras the launch carries `--activity-single-top`: `am start` reuses the
 * running shell, and the platform delivers the intent to its top instance only
 * when the activity is single-top (without it the intent is silently dropped on
 * a running task). Extras are the only reason to re-target a live shell, so a
 * plain start keeps the original command.
 */
export function startCommandArguments(activity, extras = []) {
  const args = ["shell", "am", "start", "-W"];
  if (extras.length > 0) {
    args.push("--activity-single-top");
  }
  args.push("-n", activity);
  for (const extra of extras) {
    args.push("--es", extra.key, extra.value);
  }
  return args;
}

function adb(options, args) {
  try {
    return execFileSync("adb", ["-s", options.serial, ...args], {
      encoding: "utf8",
      maxBuffer: 64 * 1024 * 1024,
    });
  } catch (error) {
    const detail =
      error instanceof Error && error.stderr
        ? error.stderr.trim()
        : String(error);
    throw new Error(`adb ${args.join(" ")} failed: ${detail}`);
  }
}

function wait(milliseconds) {
  return new Promise((resolve) => setTimeout(resolve, milliseconds));
}

async function dumpHierarchy(options) {
  // Waits for the first frame (`-W`); an already running shell keeps its
  // current surface because the intent is delivered to the top instance.
  adb(options, startCommandArguments(options.activity, options.extras));

  let lastError = null;
  for (let attempt = 0; attempt < DUMP_ATTEMPTS; attempt += 1) {
    try {
      adb(options, ["shell", "uiautomator", "dump", "/sdcard/window.xml"]);
      const directory = mkdtempSync(path.join(os.tmpdir(), "flora-trellis-"));
      const localPath = path.join(directory, "window.xml");
      try {
        adb(options, ["pull", "/sdcard/window.xml", localPath]);
        return readFileSync(localPath, "utf8");
      } finally {
        rmSync(directory, { recursive: true, force: true });
      }
    } catch (error) {
      lastError = error;
    }
    if (attempt + 1 < DUMP_ATTEMPTS) {
      await wait(DUMP_RETRY_DELAY_MS);
    }
  }
  throw lastError ?? new Error("uiautomator dump failed");
}

export async function main(argv) {
  const parsed = parseArguments(argv);
  if (!parsed.ok) {
    console.error(`measure_android: ${parsed.message}`);
    console.error(USAGE);
    return 2;
  }
  const { options } = parsed;
  if (options.help) {
    console.log(USAGE);
    return 0;
  }

  try {
    const layoutPath =
      options.layout ??
      path.resolve(
        process.cwd(),
        "design",
        "layout",
        PLATFORM,
        `${options.surface}.json`,
      );
    const layout = loadLayout(
      path.resolve(process.cwd(), layoutPath),
      options.surface,
    );
    const sizePx = parseWmSize(adb(options, ["shell", "wm", "size"]));
    if (sizePx === null) {
      throw new Error("cannot parse `wm size`");
    }
    const density = parseWmDensity(adb(options, ["shell", "wm", "density"]));
    if (density === null) {
      throw new Error("cannot parse `wm density`");
    }
    const xml = await dumpHierarchy(options);
    const document = buildMeasurements({
      surface: options.surface,
      k: options.k,
      layout,
      sizePx,
      densityDpi: density.dpi,
      xml,
    });
    const outPath = path.resolve(process.cwd(), options.out);
    writeFileSync(outPath, `${JSON.stringify(document, null, 2)}\n`, "utf8");
    console.log(
      `measure_android: ${PLATFORM}/${options.surface} k=${options.k}: ${document.boxes.length} box(es) -> ${outPath}`,
    );
    return 0;
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    console.error(`measure_android: ${message}`);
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
      console.error(`measure_android: ${message}`);
      process.exitCode = 2;
    });
}
