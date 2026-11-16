#!/usr/bin/env node
// Minimal markdown link checker for Flora docs. No external dependencies.
// Usage: node tools/doc-lint.mjs

import { readdir, readFile, stat } from "node:fs/promises";
import { dirname, extname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(scriptDir, "..");
const roots = [
  "next-architecture.md",
  "architecture.md",
  "AGENTS.md",
  "documents",
];

const skipDirs = new Set([
  ".git",
  "node_modules",
  "target",
  "local",
  ".chunkhound",
  ".playwright-mcp",
  "polygon-images",
  "polygon-out-i-v14",
]);

const linkRe = /!?\[[^\]]*\]\(([^)]+)\)/g;
const refLinkRe = /^\s*\[[^\]]+\]:\s*(\S+)/gm;

// Known pre-Rust C# paths in FIRA docs; tracked separately, not a green-field gate.
const legacyPrefixes = [
  "../../Modules/",
  "../../tests/Flora.GoldenVectors/",
  "../../backend/crates/modules/",
];

function isExternal(target) {
  return (
    target.startsWith("http://") ||
    target.startsWith("https://") ||
    target.startsWith("mailto:") ||
    target.startsWith("tel:") ||
    target.startsWith("data:") ||
    target.startsWith("#")
  );
}

function cleanTarget(raw) {
  let target = raw.trim();
  if (target.startsWith("<") && target.endsWith(">")) {
    target = target.slice(1, -1);
  }
  const space = target.search(/\s/);
  if (space !== -1) target = target.slice(0, space);
  return target.split("#")[0].split("?")[0];
}

async function walk(path) {
  const info = await stat(path);
  if (info.isFile()) {
    return extname(path) === ".md" ? [path] : [];
  }
  if (!info.isDirectory()) return [];
  const name = path.split(/[\\/]/).pop();
  if (skipDirs.has(name)) return [];
  const entries = await readdir(path, { withFileTypes: true });
  const files = [];
  for (const entry of entries) {
    files.push(...(await walk(join(path, entry.name))));
  }
  return files;
}

function lineOf(text, index) {
  return text.slice(0, index).split("\n").length;
}

async function main() {
  const files = [];
  for (const root of roots) {
    const full = resolve(repoRoot, root);
    try {
      files.push(...(await walk(full)));
    } catch {
      // Optional root missing: ignore; broken links to it are reported elsewhere.
    }
  }

  const broken = [];
  const legacy = [];
  for (const file of files) {
    const relFile = relative(repoRoot, file).replaceAll("\\", "/");
    const text = await readFile(file, "utf8");
    const targets = [];
    for (const match of text.matchAll(linkRe)) {
      targets.push({ raw: match[1], index: match.index ?? 0 });
    }
    for (const match of text.matchAll(refLinkRe)) {
      targets.push({ raw: match[1], index: match.index ?? 0 });
    }

    for (const { raw, index } of targets) {
      const target = cleanTarget(raw);
      if (!target || isExternal(target)) continue;
      if (
        relFile.startsWith("documents/fira/") &&
        legacyPrefixes.some((prefix) => target.startsWith(prefix))
      ) {
        legacy.push({ file: relFile, line: lineOf(text, index), target: raw });
        continue;
      }
      const absolute = target.startsWith("/")
        ? resolve(repoRoot, target.slice(1))
        : resolve(dirname(file), target);
      try {
        await stat(absolute);
      } catch {
        broken.push({
          file: relative(repoRoot, file),
          line: lineOf(text, index),
          target: raw,
        });
      }
    }
  }

  if (broken.length === 0) {
    const legacyNote = legacy.length
      ? `, ${legacy.length} legacy FIRA link(s) allowlisted`
      : "";
    console.log(
      `doc-lint: ${files.length} markdown files, 0 broken links${legacyNote}`,
    );
    return;
  }

  console.error(
    `doc-lint: ${broken.length} broken link(s) in ${files.length} files`,
  );
  for (const item of broken) {
    console.error(`${item.file}:${item.line}: ${item.target}`);
  }
  process.exitCode = 1;
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
