#!/usr/bin/env node
// FSCP absence gate (wave 15, extended by the P6-3a non-chat facade slice).
//
// Chat runs on the wasm facade: no chat file may import the TypeScript FSCP crypto modules of the
// transitional `@/lib/fscp` directory or the TypeScript FSCP crypto symbols. The facade entry
// `@/lib/fscp/facade` is the one allowed exception until that directory is retired. Pure helpers
// (`isFscpWirePayload`, `normalizeFscpMessagePlaintext`, `dmConversationUuid`, ...) and types are
// allowed and come from `@flora/client-core/fscp`.
//
// Non-chat production files are stricter: every `.ts`/`.tsx` file under `apps/web/app` and
// `apps/web/lib` is scanned except the chat tree, the `apps/web/lib/fscp` implementation boundary
// and tests. Every FSCP import must come from one of the frozen facade/v2 entries below, so
// neither a legacy subpath nor a direct `@flora/client-core/fscp*` import can reintroduce the
// TypeScript crypto/FSM. The facade, its transport and the transitional reset helper are the only
// implementation exceptions.
//
// Usage: node tools/check_chat_fscp_absence.mjs
import { existsSync, readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, "..");

/** Directories scanned recursively; every `.ts`/`.tsx` file in them is a chat file. */
export const CHAT_DIRECTORIES = Object.freeze([
  "apps/web/app/(dashboard)/messages",
  "apps/web/lib/chat_fscp",
]);

/** Single chat files outside {@link CHAT_DIRECTORIES}. */
export const CHAT_FILES = Object.freeze([
  "apps/web/lib/closed_thread_refresh.ts",
  "apps/web/lib/messages_list_preview_queue.ts",
  "apps/web/lib/thread_plaintext_warm.ts",
]);

/**
 * Production roots scanned recursively for non-chat `.ts`/`.tsx` files (tests excluded).
 *
 * Non-chat code consumes FSCP only through the frozen facade/v2 entries; every direct package
 * import or non-frozen `@/lib/fscp` subpath is a violation, so a TS crypto/FSM dependency cannot
 * creep back in while the legacy directory is retired.
 */
export const NON_CHAT_ROOTS = Object.freeze(["apps/web/app", "apps/web/lib"]);

/**
 * The `apps/web/lib/fscp` implementation boundary; its internal imports are covered by the
 * ts-allowlist and purity checks, not by this gate.
 */
const FSCP_IMPLEMENTATION_DIRECTORY = "apps/web/lib/fscp";

/**
 * The FSCP entries non-chat UI may import.
 *
 * The facade exposes the pure helpers, types and media opener; the v2 bootstrap gate, its
 * account-recovery flow, device identity, provisioning, auto-approve, step-up, sealed backup
 * passphrase, history backup session/key store, in-memory password handoff, request device
 * proof provider and facade modules are the UI-facing v2 orchestration layered over the wasm
 * facade. The TypeScript FSCP crypto entries stay forbidden everywhere.
 */
export const NON_CHAT_ALLOWED_SPECIFIERS = Object.freeze([
  "@/lib/fscp/facade",
  "@/lib/fscp/fcs2_server_probe",
  "@/lib/fscp/v2_account_password_store",
  "@/lib/fscp/v2_auto_approve",
  "@/lib/fscp/v2_auto_approve_consent",
  "@/lib/fscp/v2_auto_bootstrap",
  "@/lib/fscp/v2_backup_passphrase",
  "@/lib/fscp/v2_bootstrap_gate",
  "@/lib/fscp/v2_bootstrap_recovery",
  "@/lib/fscp/v2_device_identity",
  "@/lib/fscp/v2_device_proof",
  "@/lib/fscp/v2_device_provisioning",
  "@/lib/fscp/v2_device_recovery_source",
  "@/lib/fscp/v2_facade",
  "@/lib/fscp/v2_history_backup",
  "@/lib/fscp/v2_history_backup_key_store",
  "@/lib/fscp/v2_key_backup_password",
  "@/lib/fscp/v2_step_up_store",
]);

/** Implementation files under `apps/web/lib/fscp` that own the FSCP boundary by design. */
export const NON_CHAT_IMPLEMENTATION_FILES = Object.freeze([
  "apps/web/lib/fscp/facade.ts",
  "apps/web/lib/fscp/transport.ts",
  "apps/web/lib/fscp_profile_reset.ts",
]);

const NON_CHAT_ALLOWED_SPECIFIER_SET = new Set(NON_CHAT_ALLOWED_SPECIFIERS);
const NON_CHAT_IMPLEMENTATION_FILE_SET = new Set(NON_CHAT_IMPLEMENTATION_FILES);

/** Transitional module prefix chat must not depend on, except the allowed entries below. */
export const FORBIDDEN_SPECIFIER_PREFIX = "@/lib/fscp";

/**
 * The wasm facade entry and the v2 orchestration layered directly over it.
 *
 * `@/lib/fscp/v2_send_flow` and `@/lib/fscp/v2_media_message` only orchestrate the wasm facade
 * (no TypeScript FSCP crypto); they stay covered by the ts-allowlist and their unit tests.
 * `@/lib/fscp/v2_thread_pins` is the same kind of pure helper: it reads the sender pair from an
 * `fscp2:` wire through the TS SoT and never touches TS FSCP crypto. `@/lib/fscp/v2_facade` is
 * the lazy owner-bound handle over the wasm v2 facade itself; `v2_identity_warning_events` is a
 * process-local notice emitter and `v2_safety_number_identity` is a pure `fscp2:`/bundle reader
 * over the portable FSCP TypeScript SoT. None of them carries TS FSCP crypto, and the forbidden
 * symbol scan below stays in force.
 */
export const ALLOWED_SPECIFIERS = Object.freeze([
  "@/lib/fscp/facade",
  "@/lib/fscp/v2_facade",
  "@/lib/fscp/v2_history_backup",
  "@/lib/fscp/v2_identity_warning_events",
  "@/lib/fscp/v2_media_message",
  "@/lib/fscp/v2_safety_number_identity",
  "@/lib/fscp/v2_send_flow",
  "@/lib/fscp/v2_thread_pins",
]);

/** Repo path the alias resolves to; relative specifiers are matched after resolution. */
const FORBIDDEN_RESOLVED_PREFIX = FSCP_IMPLEMENTATION_DIRECTORY;

const ALLOWED_SPECIFIER_SET = new Set(ALLOWED_SPECIFIERS);

/** TypeScript FSCP crypto entry points that the wasm facade replaces in chat. */
export const FORBIDDEN_SYMBOLS = Object.freeze([
  "buildFscpWireEnvelope",
  "decryptFscpWireEnvelope",
  "decryptFscpWireEnvelopeDetailed",
  "buildFscpGroupWireEnvelope",
  "decryptFscpGroupWireEnvelope",
  "buildGroupTextMessageWire",
  "buildGroupBlocksMessageWire",
  "decryptGroupMessageWire",
  "decryptGroupMessagePreview",
  "buildFscpOrganizerWireEnvelope",
  "decryptFscpOrganizerWireEnvelope",
  "resolveFscpMaterialOnDevice",
  "syncFscpOnLogin",
  "ensureKeyBackupOnServer",
  "createKeyBackup",
  "decryptKeyBackup",
  "createRecoveryBackup",
  "decryptRecoveryBackup",
]);

const FORBIDDEN_SYMBOL_SET = new Set(FORBIDDEN_SYMBOLS);

const TS_EXTENSIONS = Object.freeze([".ts", ".tsx"]);

/** Repo-relative POSIX form of a path; keeps findings byte-stable across platforms. */
function toPosix(value) {
  return value.split(path.sep).join("/").split("\\").join("/");
}

/**
 * Comments blanked out, everything else kept byte-identical (newlines included), so report line
 * numbers stay aligned with the original file. The scan is a deterministic single pass over
 * quotes, so `//` inside a string literal is not treated as a comment.
 */
export function stripComments(source) {
  const out = Array.from(source);
  const blank = (index) => {
    if (out[index] !== "\n" && out[index] !== "\r") out[index] = " ";
  };
  let state = "code";
  let index = 0;
  while (index < source.length) {
    const char = source[index];
    const next = source[index + 1];
    if (state === "code") {
      if (char === "/" && next === "*") {
        blank(index);
        blank(index + 1);
        state = "block";
        index += 2;
        continue;
      }
      if (char === "/" && next === "/") {
        blank(index);
        blank(index + 1);
        state = "line";
        index += 2;
        continue;
      }
      if (char === '"' || char === "'" || char === "`") state = char;
      index += 1;
      continue;
    }
    if (state === "line") {
      if (char === "\n") {
        state = "code";
      } else {
        blank(index);
      }
      index += 1;
      continue;
    }
    if (state === "block") {
      if (char === "*" && next === "/") {
        blank(index);
        blank(index + 1);
        state = "code";
        index += 2;
        continue;
      }
      blank(index);
      index += 1;
      continue;
    }
    // Inside a string literal: keep every byte, but honour escapes.
    if (char === "\\") {
      index += 2;
      continue;
    }
    if (char === state) state = "code";
    index += 1;
  }
  return out.join("");
}

/** 1-based line of `index` in `source`. */
function lineAt(source, index) {
  let line = 1;
  for (let cursor = 0; cursor < index && cursor < source.length; cursor += 1) {
    if (source[cursor] === "\n") line += 1;
  }
  return line;
}

/** Import/export clause of a static statement, e.g. `* as fscp` or `{ a, type B }`. */
const STATIC_STATEMENT_PATTERN =
  /(?:^|\n)[ \t]*(?:import|export)\s+(?:type\s+)?([^;"'`()]*?)\bfrom\s*(["'])([^"'\n]+)\2/g;
const SIDE_EFFECT_IMPORT_PATTERN = /(?:^|\n)[ \t]*import\s*(["'])([^"'\n]+)\1/g;
const DYNAMIC_IMPORT_PATTERN = /\bimport\s*\(\s*(["'`])([^"'`\n]+)\1\s*\)/g;
const NAMESPACE_PATTERN = /^\s*\*\s+as\s+([\w$]+)\s*$/;
const DYNAMIC_NAMESPACE_BINDING =
  /(?:const|let|var)\s+([\w$]+)\s*=\s*(?:await\s+)?import\s*\(\s*(["'`])([^"'`\n]+)\2\s*\)/g;
const DYNAMIC_DESTRUCTURING_BINDING =
  /(?:const|let|var)\s*\{([^}]*)\}\s*=\s*(?:await\s+)?import\s*\(\s*(["'`])([^"'`\n]+)\2\s*\)/g;

/** Local identifiers introduced by a static import/export clause. */
function bindingsOf(clause) {
  const namespace = NAMESPACE_PATTERN.exec(clause);
  if (namespace) return { namespace: namespace[1], named: [] };
  const opening = clause.indexOf("{");
  if (opening === -1) return { namespace: null, named: [] };
  const closing = clause.lastIndexOf("}");
  if (closing <= opening) return { namespace: null, named: [] };
  const named = [];
  for (const part of clause.slice(opening + 1, closing).split(",")) {
    const binding = part
      .trim()
      .replace(/^type\s+/, "")
      .split(/\s+as\s+/)[0]
      .trim();
    if (/^[\w$]+$/.test(binding)) named.push(binding);
  }
  return { namespace: null, named };
}

function isForbiddenSpecifier(specifier, filePath) {
  if (ALLOWED_SPECIFIER_SET.has(specifier)) return false;
  if (specifier.includes("${")) return false;
  if (specifier.startsWith(".")) {
    const resolved = path.posix.normalize(
      path.posix.join(path.posix.dirname(toPosix(filePath)), specifier),
    );
    if (resolved === `${FORBIDDEN_RESOLVED_PREFIX}/facade`) return false;
    return (
      resolved === FORBIDDEN_RESOLVED_PREFIX ||
      resolved.startsWith(`${FORBIDDEN_RESOLVED_PREFIX}/`)
    );
  }
  return (
    specifier === FORBIDDEN_SPECIFIER_PREFIX ||
    specifier.startsWith(`${FORBIDDEN_SPECIFIER_PREFIX}/`)
  );
}

/** Member, optional-member, bracket and destructuring uses of a bound namespace. */
function memberViolations(code, namespace, push) {
  const memberPatterns = [
    new RegExp(`\\b${namespace}\\s*(?:\\?\\.|\\.)\\s*([\\w$]+)\\b`, "g"),
    new RegExp(`\\b${namespace}\\s*\\[\\s*["']([\\w$]+)["']\\s*\\]`, "g"),
  ];
  for (const pattern of memberPatterns) {
    for (const call of code.matchAll(pattern)) {
      const member = call[1];
      if (!FORBIDDEN_SYMBOL_SET.has(member)) continue;
      push(
        call.index,
        `use of TS FSCP crypto "${namespace}.${member}" (chat uses the wasm facade)`,
      );
    }
  }
  const destructuring = new RegExp(
    `(?:const|let|var)\\s*\\{([^}]*)\\}\\s*=\\s*${namespace}\\b`,
    "g",
  );
  for (const call of code.matchAll(destructuring)) {
    for (const part of (call[1] ?? "").split(",")) {
      const binding = part.trim().split(":")[0].trim();
      if (!FORBIDDEN_SYMBOL_SET.has(binding)) continue;
      push(
        call.index,
        `use of TS FSCP crypto "${binding}" from "${namespace}" (chat uses the wasm facade)`,
      );
    }
  }
}

/**
 * Violations of `source` read from repo-relative `filePath`; empty when the file is clean.
 *
 * Each violation is `{ path, line, reason }` with an English reason, so findings read like the
 * other `tools/check_*` gates.
 */
export function scanSource(filePath, source) {
  return scanWithSpecifierRule(
    filePath,
    source,
    isForbiddenSpecifier,
    "chat FSCP must come from @flora/client-core/fscp",
  );
}

/** The non-chat rule: only the frozen facade/v2 entries are importable. */
function isNonChatForbiddenSpecifier(specifier, filePath) {
  if (NON_CHAT_ALLOWED_SPECIFIER_SET.has(specifier)) return false;
  if (NON_CHAT_IMPLEMENTATION_FILE_SET.has(toPosix(filePath))) return false;
  if (specifier.includes("${")) return false;
  if (specifier === "@flora/fscp" || specifier.startsWith("@flora/fscp/"))
    return true;
  if (
    specifier === "@flora/client-core/fscp" ||
    specifier.startsWith("@flora/client-core/fscp/")
  ) {
    return true;
  }
  if (specifier.startsWith(".")) {
    const resolved = path.posix.normalize(
      path.posix.join(path.posix.dirname(toPosix(filePath)), specifier),
    );
    if (resolved === `${FORBIDDEN_RESOLVED_PREFIX}/facade`) return false;
    return (
      resolved === FORBIDDEN_RESOLVED_PREFIX ||
      resolved.startsWith(`${FORBIDDEN_RESOLVED_PREFIX}/`)
    );
  }
  if (specifier === FORBIDDEN_SPECIFIER_PREFIX) return true;
  return (
    specifier.startsWith(`${FORBIDDEN_SPECIFIER_PREFIX}/`) &&
    specifier !== "@/lib/fscp/facade"
  );
}

/**
 * Violations of one non-chat production file.
 *
 * Tests and the implementation files that own the boundary are exempt; the rule itself matches
 * the chat one except that direct `@flora/client-core/fscp*` imports are violations too.
 */
export function scanNonChatSource(filePath, source) {
  const repoPath = toPosix(filePath);
  if (NON_CHAT_IMPLEMENTATION_FILE_SET.has(repoPath)) return [];
  if (repoPath.endsWith(".test.ts") || repoPath.endsWith(".test.tsx"))
    return [];
  return scanWithSpecifierRule(
    repoPath,
    source,
    isNonChatForbiddenSpecifier,
    "non-chat FSCP must come from a frozen facade/v2 entry",
  );
}

function scanWithSpecifierRule(filePath, source, isForbidden, importHint) {
  const code = stripComments(source);
  const violations = [];
  const push = (index, reason) =>
    violations.push({ path: filePath, line: lineAt(code, index), reason });

  for (const match of code.matchAll(STATIC_STATEMENT_PATTERN)) {
    const clause = match[1] ?? "";
    const specifier = match[3];
    const lineIndex = match.index + (match[0].startsWith("\n") ? 1 : 0);
    if (isForbidden(specifier, filePath)) {
      push(lineIndex, `import of "${specifier}" (${importHint})`);
      continue;
    }
    const { namespace, named } = bindingsOf(clause);
    for (const binding of named) {
      if (FORBIDDEN_SYMBOL_SET.has(binding)) {
        push(
          lineIndex,
          `import of TS FSCP crypto "${binding}" from "${specifier}" (the wasm facade replaces it)`,
        );
      }
    }
    if (namespace !== null) memberViolations(code, namespace, push);
  }

  for (const pattern of [SIDE_EFFECT_IMPORT_PATTERN, DYNAMIC_IMPORT_PATTERN]) {
    for (const match of code.matchAll(pattern)) {
      const specifier = match[2];
      if (!isForbidden(specifier, filePath)) continue;
      const lineIndex = match.index + (match[0].startsWith("\n") ? 1 : 0);
      push(lineIndex, `import of "${specifier}" (${importHint})`);
    }
  }

  for (const match of code.matchAll(DYNAMIC_NAMESPACE_BINDING)) {
    memberViolations(code, match[1], push);
  }
  for (const match of code.matchAll(DYNAMIC_DESTRUCTURING_BINDING)) {
    for (const part of (match[1] ?? "").split(",")) {
      const binding = part.trim().split(":")[0].trim();
      if (!FORBIDDEN_SYMBOL_SET.has(binding)) continue;
      push(
        match.index,
        `use of TS FSCP crypto "${binding}" from a dynamic import (the wasm facade replaces it)`,
      );
    }
  }

  return violations.sort(
    (left, right) =>
      left.line - right.line || (left.reason < right.reason ? -1 : 1),
  );
}

/** Every chat file as repo-relative POSIX paths, sorted. */
export function collectChatFiles(root = repoRoot) {
  const files = [];
  const visit = (directory) => {
    const absolute = path.join(root, directory);
    if (!existsSync(absolute)) return;
    for (const entry of readdirSync(absolute, { withFileTypes: true })) {
      const relative = `${directory}/${entry.name}`;
      if (entry.isDirectory()) {
        visit(relative);
        continue;
      }
      if (TS_EXTENSIONS.includes(path.extname(entry.name)))
        files.push(relative);
    }
  };
  for (const directory of CHAT_DIRECTORIES) visit(directory);
  for (const file of CHAT_FILES) {
    if (existsSync(path.join(root, file))) files.push(file);
  }
  return [...new Set(files)].sort();
}

/** Scan every chat file under `root`; returns the violations and the scanned file count. */
export function scanChatTree(root = repoRoot) {
  const files = collectChatFiles(root);
  const violations = [];
  for (const file of files) {
    const source = readFileSync(path.join(root, file), "utf8");
    violations.push(...scanSource(toPosix(file), source));
  }
  return { files, violations };
}

/**
 * Every non-chat production file as repo-relative POSIX paths, sorted.
 *
 * The chat tree and the FSCP implementation boundary stay out of this gate; both are covered by
 * their own rules. Test files are never production surface.
 */
export function collectNonChatFiles(root = repoRoot) {
  const files = [];
  const chatFiles = new Set(CHAT_FILES);
  const isExcluded = (relative) =>
    relative === FSCP_IMPLEMENTATION_DIRECTORY ||
    relative.startsWith(`${FSCP_IMPLEMENTATION_DIRECTORY}/`) ||
    CHAT_DIRECTORIES.some(
      (directory) =>
        relative === directory || relative.startsWith(`${directory}/`),
    ) ||
    chatFiles.has(relative);
  const visit = (directory) => {
    const absolute = path.join(root, directory);
    if (!existsSync(absolute)) return;
    for (const entry of readdirSync(absolute, { withFileTypes: true })) {
      const relative = `${directory}/${entry.name}`;
      if (isExcluded(relative)) continue;
      if (entry.isDirectory()) {
        visit(relative);
        continue;
      }
      if (!TS_EXTENSIONS.includes(path.extname(entry.name))) continue;
      if (entry.name.endsWith(".test.ts") || entry.name.endsWith(".test.tsx"))
        continue;
      files.push(relative);
    }
  };
  for (const directory of NON_CHAT_ROOTS) visit(directory);
  return [...new Set(files)].sort();
}

/** Scan every non-chat production file under `root`; returns the violations and the file count. */
export function scanNonChatTree(root = repoRoot) {
  const files = collectNonChatFiles(root);
  const violations = [];
  for (const file of files) {
    const source = readFileSync(path.join(root, file), "utf8");
    violations.push(...scanNonChatSource(toPosix(file), source));
  }
  return { files, violations };
}

const isMain =
  process.argv[1] &&
  path.resolve(process.argv[1]) === path.resolve(import.meta.filename);
if (isMain) {
  const chat = scanChatTree();
  const nonChat = scanNonChatTree();
  if (chat.files.length === 0) {
    console.error(
      "chat-fscp-absence: no chat files found (the chat tree moved or was renamed)",
    );
    process.exit(1);
  }
  if (nonChat.files.length === 0) {
    console.error(
      "chat-fscp-absence: no non-chat files found (the scan roots moved or were renamed)",
    );
    process.exit(1);
  }
  const violations = [...chat.violations, ...nonChat.violations];
  for (const violation of violations) {
    console.error(`${violation.path}:${violation.line}: ${violation.reason}`);
  }
  console.log(
    `chat-fscp-absence: ${chat.files.length} chat files, ${nonChat.files.length} non-chat files scanned, ${violations.length} violations.`,
  );
  if (violations.length > 0) process.exit(1);
}
