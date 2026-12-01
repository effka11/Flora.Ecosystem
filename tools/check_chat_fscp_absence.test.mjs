import assert from "node:assert/strict";
import { test } from "node:test";

import {
  CHAT_DIRECTORIES,
  CHAT_FILES,
  FORBIDDEN_SYMBOLS,
  scanSource,
} from "./check_chat_fscp_absence.mjs";

const PATH = "apps/web/app/(dashboard)/messages/fixture.ts";

test("clean chat source: client-core helpers and the facade entry pass", () => {
  const source = [
    'import { isFscpWirePayload, type FscpMessagePlaintext } from "@flora/client-core/fscp";',
    'import { openThreadEnvelope } from "@/lib/fscp/facade";',
    "",
    "export function read(wire: string, plain: FscpMessagePlaintext): boolean {",
    '  return isFscpWirePayload(wire) && plain.type === "blocks";',
    "}",
  ].join("\n");
  assert.deepEqual(scanSource(PATH, source), []);
});

test("import from the transitional @/lib/fscp module is a violation", () => {
  const source = 'import { isFscpWirePayload } from "@/lib/fscp";';
  const violations = scanSource(PATH, source);
  assert.equal(violations.length, 1);
  assert.equal(violations[0].line, 1);
  assert.match(violations[0].reason, /@\/lib\/fscp/);
});

test("import from a @/lib/fscp crypto subpath is a violation", () => {
  const source = [
    "// header comment",
    'import { buildFscpWireEnvelope } from "@/lib/fscp/envelope";',
  ].join("\n");
  const violations = scanSource(PATH, source);
  assert.equal(violations.length, 1);
  assert.equal(violations[0].line, 2);
});

test("a relative import that resolves into the transitional module is a violation", () => {
  const source =
    'import type { FscpMessagePlaintext } from "../../../lib/fscp";';
  const violations = scanSource(PATH, source);
  assert.equal(violations.length, 1);
  assert.equal(violations[0].line, 1);
});

test("a static dynamic import is a violation; an interpolated one is not", () => {
  const staticImport = "const mod = await import(`@/lib/fscp/envelope`);";
  assert.equal(scanSource(PATH, staticImport).length, 1);
  const interpolated = "const mod = await import(`@/lib/fscp/${name}`);";
  assert.deepEqual(scanSource(PATH, interpolated), []);
});

test("destructuring a forbidden symbol from a namespace binding is a violation", () => {
  const source = [
    'import * as fscp from "@flora/client-core/fscp";',
    "const { decryptFscpWireEnvelope } = fscp;",
  ].join("\n");
  const violations = scanSource(PATH, source);
  assert.equal(violations.length, 1);
  assert.equal(violations[0].line, 2);
  assert.match(violations[0].reason, /decryptFscpWireEnvelope/);
});

test("TS group crypto symbol is a violation wherever it comes from", () => {
  const source = [
    "import {",
    "  buildGroupTextMessageWire,",
    "  isFscpGroupWirePayload,",
    '} from "@flora/client-core/fscp";',
  ].join("\n");
  const violations = scanSource(PATH, source);
  assert.equal(violations.length, 1);
  assert.equal(violations[0].line, 1);
  assert.match(violations[0].reason, /buildGroupTextMessageWire/);
});

test("key backup and material helpers are rejected; pure preview helpers are not", () => {
  const source = [
    'import { resolveFscpMaterialOnDevice, isFscpWirePayload } from "@flora/client-core/fscp";',
    'import { decryptKeyBackup } from "@flora/client-core/fscp";',
  ].join("\n");
  const violations = scanSource(PATH, source);
  assert.deepEqual(
    violations.map((violation) => violation.line),
    [1, 2],
  );
  for (const violation of violations)
    assert.equal(typeof violation.reason, "string");
});

test("comments are ignored, namespace usage is not", () => {
  const commented = [
    "/**",
    ' * Historical note: this used to import { decryptFscpWireEnvelope } from "@/lib/fscp".',
    " */",
    '// import { syncFscpOnLogin } from "@/lib/fscp";',
  ].join("\n");
  assert.deepEqual(scanSource(PATH, commented), []);

  const namespace = [
    'import * as fscp from "@flora/client-core/fscp";',
    "export const opened = fscp.decryptFscpWireEnvelope(wire);",
  ].join("\n");
  const violations = scanSource(PATH, namespace);
  assert.equal(violations.length, 1);
  assert.equal(violations[0].line, 2);
  assert.match(violations[0].reason, /fscp\.decryptFscpWireEnvelope/);
});

test("dynamic import bindings are checked for forbidden members", () => {
  const namespace = [
    'const fscp = await import("@flora/client-core/fscp");',
    "fscp.decryptKeyBackup(payload);",
  ].join("\n");
  assert.equal(scanSource(PATH, namespace).length, 1);

  const destructured = [
    'const { decryptRecoveryBackup } = await import("@flora/client-core/fscp");',
  ].join("\n");
  assert.equal(scanSource(PATH, destructured).length, 1);

  const optional = [
    'const fscp = await import("@flora/client-core/fscp");',
    "fscp?.decryptGroupMessageWire(wire);",
  ].join("\n");
  assert.equal(scanSource(PATH, optional).length, 1);

  const bracket = [
    'const fscp = await import("@flora/client-core/fscp");',
    'fscp["decryptFscpWireEnvelope"](wire);',
  ].join("\n");
  assert.equal(scanSource(PATH, bracket).length, 1);
});

test("gate surface: chat file list and forbidden symbol list are populated", () => {
  assert.ok(CHAT_FILES.length > 0);
  assert.ok(CHAT_FILES.every((file) => file.endsWith(".ts")));
  assert.ok(CHAT_DIRECTORIES.includes("apps/web/lib/chat_fscp"));
  for (const symbol of [
    "buildFscpWireEnvelope",
    "decryptFscpGroupWireEnvelope",
    "decryptFscpOrganizerWireEnvelope",
    "decryptKeyBackup",
    "decryptRecoveryBackup",
  ]) {
    assert.ok(FORBIDDEN_SYMBOLS.includes(symbol), symbol);
  }
});
