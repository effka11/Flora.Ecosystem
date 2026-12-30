#!/usr/bin/env node
// Builds artifacts/visual_parity/baselines/manifest.json from the captured RN PNG/XML pairs.
// The layout mirrors D7: mobile/<surface>/<state>/<theme>/<locale>/<fontScale>/<device>.png.

import { createHash } from "node:crypto";
import {
  existsSync,
  readFileSync,
  readdirSync,
  statSync,
  writeFileSync,
} from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, "..", "..");
const baselinesDir = path.join(repoRoot, "artifacts/visual_parity/baselines");
const mobileDir = path.join(baselinesDir, "mobile");
const deviceSlug = "sm-s931b-360x780";

const MISSING_REASONS = {
  login: "requires signed-out session; the RN reference device stays authenticated",
  register: "requires signed-out session; the RN reference device stays authenticated",
  complete_profile: "requires a fresh account pending profile completion",
  music_artist: "artist route not opened by the current RN fixture data",
  music_playlist: "playlist route not opened by the current RN fixture data",
  not_found: "RN +not-found route is not reachable from the authenticated UI flow",
  upgrade_required: "special client-version gate is not reachable in the current RN build",
};

function walk(dir) {
  const out = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const absolute = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...walk(absolute));
    else out.push(absolute);
  }
  return out;
}

function sha256(buffer) {
  return createHash("sha256").update(buffer).digest("hex");
}

function toPosix(value) {
  return value.split(path.sep).join("/");
}

function main() {
  if (!existsSync(mobileDir)) {
    throw new Error("baselines/mobile does not exist; capture RN screenshots first");
  }
  const surfaces = JSON.parse(
    readFileSync(path.join(repoRoot, "design/layout/surfaces.json"), "utf8"),
  ).surfaces
    .filter((entry) => entry.platform === "mobile")
    .map((entry) => entry.surface)
    .sort();

  const entries = [];
  for (const absolute of walk(mobileDir)) {
    if (!absolute.endsWith(".png")) continue;
    const relative = toPosix(path.relative(mobileDir, absolute));
    const segments = relative.split("/");
    if (segments.length !== 6) {
      throw new Error(`unexpected baseline path layout: ${relative}`);
    }
    const [surface, state, theme, locale, fontScale, file] = segments;
    const buffer = readFileSync(absolute);
    const xmlPath = absolute.replace(/\.png$/, ".xml");
    entries.push({
      surface,
      state,
      theme,
      locale,
      fontScale: Number(fontScale),
      device: file.replace(/\.png$/, ""),
      path: toPosix(path.relative(repoRoot, absolute)),
      uiXml: existsSync(xmlPath) ? toPosix(path.relative(repoRoot, xmlPath)) : null,
      sha256: sha256(buffer),
      bytes: buffer.length,
      capturedAt: statSync(absolute).mtime.toISOString(),
      masks: [
        { name: "status_bar", rect: [0, 0, 1080, 96], reason: "system status bar" },
        {
          name: "navigation_bar",
          rect: [0, 2196, 1080, 2340],
          reason: "system gesture/navigation bar",
        },
        {
          name: "dynamic_content",
          rect: null,
          reason:
            "avatars, covers, media thumbnails, timestamps, counters (declared dynamic regions in visual_parity.md)",
        },
      ],
    });
  }
  entries.sort((left, right) => left.path.localeCompare(right.path));
  const covered = new Set(entries.map((entry) => entry.surface));
  const missing = surfaces
    .filter((surface) => !covered.has(surface))
    .map((surface) => ({
      surface,
      state: "default",
      reason: MISSING_REASONS[surface] ?? "not captured in the RN reference pass",
    }));

  const manifest = {
    version: 1,
    kind: "rn_reference_baselines",
    generatedAt: new Date().toISOString(),
    device: {
      serial: "RFCY11L8FDL",
      model: "SM-S931B",
      profile: deviceSlug,
      resolutionPx: [1080, 2340],
      resolutionDp: [360, 780],
      densityDpi: 480,
    },
    app: {
      package: "social.flora.mobile",
      activity: "social.flora.mobile/.MainActivity",
      versionName: "0.16.0-alpha",
      versionCode: 900014,
      build: "release",
    },
    environment: {
      locale: "ru",
      defaultTheme: "dark",
      fontScales: [100, 200],
      themes: ["dark", "light", "flora"],
      note: "RN reference captured before Expo removal (P0-2 D7/D8); device stayed authenticated as Алексей.",
    },
    maskPolicy: {
      static: ["status_bar", "navigation_bar", "keyboard"],
      dynamic: [
        "avatars",
        "covers",
        "media thumbnails",
        "timestamps",
        "counters",
        "usernames/display names when server-driven",
      ],
      note: "Pixel diff outside declared masks must be zero; text AA threshold is fixed in documents/design/visual_parity.md.",
    },
    coverage: {
      requiredSurfaces: surfaces.length,
      capturedSurfaces: surfaces.filter((surface) => covered.has(surface)).length,
      states: [...new Set(entries.map((entry) => entry.state))].sort(),
      themes: [...new Set(entries.map((entry) => entry.theme))].sort(),
      fontScales: [...new Set(entries.map((entry) => entry.fontScale))].sort(),
    },
    entries,
    missing,
  };
  writeFileSync(
    path.join(baselinesDir, "manifest.json"),
    `${JSON.stringify(manifest, null, 2)}\n`,
  );
  console.log(
    `manifest: ${entries.length} entries, ${manifest.coverage.capturedSurfaces}/${manifest.coverage.requiredSurfaces} surfaces, ${missing.length} missing`,
  );
}

main();
