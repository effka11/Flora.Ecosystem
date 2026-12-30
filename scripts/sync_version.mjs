#!/usr/bin/env node
/**
 * Single source of truth: repo root `version`.
 * Its keys and values are underscore tokens (`frc_i`, `0_7_0_alpha`, `flora_trellis`);
 * every mirror below stores canonical semver and hyphenated keys
 * (`frc-i`, `0.7.0-alpha`, `flora-trellis`).
 * Versions are owned by modules, products and libraries (`ecosystem`,
 * `products.*`, `libraries.*`), not by apps: app manifests below are mirrors
 * rewritten from the module versions.
 *
 * Mapping:
 *   products.social  → apps/web, apps/mobile (package.json + app.json expo.version)
 *   products.gov     → apps/gov
 *   products.fscp    → products/fscp
 *   products.frc-i   → products/frc
 *   libraries.*      → libs/<dir>/Cargo.toml (package version)
 *   ecosystem        → @flora/client-core, Cargo.toml
 *
 * Apps are shells mirroring module versions, not versioned units.
 * APK filename and the sideload update channel follow products.social.
 */
import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const versionPath = join(root, "version");

const PRODUCT_KEYS = ["social", "gov", "fsa", "fscp", "frc-i", "fira"];
const LIBRARY_KEYS = [
  "flora-trellis",
  "flora-tokens",
  "render-contracts",
  "service-auth",
  "view-id",
];

function toCanonicalVersion(raw, label) {
  if (typeof raw !== "string" || !raw.trim()) {
    throw new Error(`${label} must be a non-empty semver string`);
  }
  const trimmed = raw.trim();
  const match = /^(\d+)_(\d+)_(\d+)(?:_([A-Za-z0-9]+))?$/.exec(trimmed);
  const version = match
    ? `${match[1]}.${match[2]}.${match[3]}${match[4] ? `-${match[4]}` : ""}`
    : trimmed;
  if (
    !/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/.test(version)
  ) {
    throw new Error(
      `${label} must be a semver string like 0_16_0_alpha: ${raw}`,
    );
  }
  return version;
}

function canonicalizeSection(section, sectionName) {
  if (!section || typeof section !== "object" || Array.isArray(section)) {
    throw new Error(`version.${sectionName} must be an object`);
  }
  const canonical = {};
  for (const [rawKey, rawValue] of Object.entries(section)) {
    const key = rawKey.replaceAll("_", "-");
    if (Object.hasOwn(canonical, key)) {
      throw new Error(`version.${sectionName}: duplicate key ${rawKey}`);
    }
    canonical[key] = toCanonicalVersion(
      rawValue,
      `version.${sectionName}.${rawKey}`,
    );
  }
  return canonical;
}

function requireKeys(section, keys, sectionName) {
  for (const key of keys) {
    if (!Object.hasOwn(section, key)) {
      throw new Error(
        `version.${sectionName}.${key.replaceAll("-", "_")} must be a non-empty semver string`,
      );
    }
  }
}

function readManifest() {
  if (!existsSync(versionPath)) {
    throw new Error(`Missing ${versionPath}`);
  }
  const raw = JSON.parse(readFileSync(versionPath, "utf8"));
  const products = canonicalizeSection(raw.products, "products");
  requireKeys(products, PRODUCT_KEYS, "products");
  const libraries = canonicalizeSection(raw.libraries, "libraries");
  requireKeys(libraries, LIBRARY_KEYS, "libraries");
  return {
    ecosystem: toCanonicalVersion(raw.ecosystem, "version.ecosystem"),
    products,
    libraries,
  };
}

function writeJson(path, data) {
  writeFileSync(path, `${JSON.stringify(data, null, 2)}\n`, "utf8");
}

function patchPackageJson(relativePath, version) {
  const path = join(root, relativePath);
  const pkg = JSON.parse(readFileSync(path, "utf8"));
  if (pkg.version === version) return false;
  pkg.version = version;
  writeJson(path, pkg);
  return true;
}

function patchAppJson(version) {
  const path = join(root, "apps", "mobile", "app.json");
  const app = JSON.parse(readFileSync(path, "utf8"));
  if (app.expo?.version === version) return false;
  app.expo.version = version;
  writeJson(path, app);
  return true;
}

function writeVersionsMirror(relativePath, manifest) {
  const path = join(root, relativePath);
  const next = `${JSON.stringify(manifest, null, 2)}\n`;
  const prev = existsSync(path) ? readFileSync(path, "utf8") : "";
  if (prev === next) return false;
  writeFileSync(path, next, "utf8");
  return true;
}

function patchCargoVersion(relativePath, version) {
  const path = join(root, relativePath);
  if (!existsSync(path)) return false;
  const toml = readFileSync(path, "utf8");
  const marker = /^version = ".*" # synced-from-VERSION$/m;
  if (!marker.test(toml)) {
    console.warn(
      `${relativePath}: no 'version = "..." # synced-from-VERSION' marker — skip`,
    );
    return false;
  }
  const next = toml.replace(
    marker,
    `version = "${version}" # synced-from-VERSION`,
  );
  if (next === toml) return false;
  writeFileSync(path, next, "utf8");
  return true;
}

const LIBRARY_CARGO_PATHS = {
  "flora-trellis": "libs/flora_trellis/Cargo.toml",
  "flora-tokens": "libs/flora_tokens/Cargo.toml",
  "render-contracts": "libs/render_contracts/Cargo.toml",
  "service-auth": "libs/service_auth/Cargo.toml",
  "view-id": "libs/view_id/Cargo.toml",
};

const manifest = readManifest();
const { ecosystem, products, libraries } = manifest;
const social = products.social;
const gov = products.gov;
const fscp = products.fscp;
const frcI = products["frc-i"];

const changes = [];
if (patchPackageJson("apps/web/package.json", social))
  changes.push(`apps/web/package.json → ${social}`);
if (patchPackageJson("apps/gov/package.json", gov))
  changes.push(`apps/gov/package.json → ${gov}`);
if (patchPackageJson("apps/mobile/package.json", social))
  changes.push(`apps/mobile/package.json → ${social}`);
if (patchPackageJson("packages/flora_client_core/package.json", ecosystem)) {
  changes.push(`packages/flora_client_core/package.json → ${ecosystem}`);
}
if (patchPackageJson("products/fscp/package.json", fscp)) {
  changes.push(`products/fscp/package.json → ${fscp}`);
}
if (patchPackageJson("products/frc/package.json", frcI)) {
  changes.push(`products/frc/package.json → ${frcI}`);
}
if (patchAppJson(social)) changes.push(`apps/mobile/app.json → ${social}`);
if (writeVersionsMirror("backend/flora_versions.json", manifest)) {
  changes.push("backend/flora_versions.json");
}
if (writeVersionsMirror("flora_versions.json", manifest)) {
  changes.push("flora_versions.json");
}
if (patchCargoVersion("Cargo.toml", ecosystem)) {
  changes.push(`Cargo.toml → ${ecosystem}`);
}
for (const [key, relativePath] of Object.entries(LIBRARY_CARGO_PATHS)) {
  if (patchCargoVersion(relativePath, libraries[key])) {
    changes.push(`${relativePath} → ${libraries[key]}`);
  }
}

if (changes.length === 0) {
  console.log("version sync: already up to date.");
} else {
  console.log("version sync updated:");
  for (const line of changes) console.log(`  ${line}`);
}
