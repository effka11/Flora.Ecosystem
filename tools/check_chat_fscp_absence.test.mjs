import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import {
  ALLOWED_SPECIFIERS,
  CHAT_DIRECTORIES,
  CHAT_FILES,
  FORBIDDEN_SYMBOLS,
  NON_CHAT_ALLOWED_SPECIFIERS,
  NON_CHAT_IMPLEMENTATION_FILES,
  NON_CHAT_ROOTS,
  collectChatFiles,
  collectNonChatFiles,
  scanChatTree,
  scanNonChatSource,
  scanNonChatTree,
  scanSource,
} from "./check_chat_fscp_absence.mjs";

const TOOL_PATH = fileURLToPath(
  new URL("./check_chat_fscp_absence.mjs", import.meta.url),
);

function withTemporaryTree(build, run) {
  const root = mkdtempSync(path.join(tmpdir(), "flora-chat-fscp-"));
  try {
    build(root);
    return run(root);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

function writeTree(root, files) {
  for (const [relative, source] of Object.entries(files)) {
    const absolute = path.join(root, relative);
    mkdirSync(path.dirname(absolute), { recursive: true });
    writeFileSync(absolute, source);
  }
}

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

test("allowed chat modules pass; other @/lib/fscp modules still fail", () => {
  for (const specifier of ALLOWED_SPECIFIERS) {
    assert.deepEqual(
      scanSource(PATH, `import { x } from "${specifier}";`),
      [],
      specifier,
    );
  }
  for (const specifier of ["@/lib/fscp/v2_send", "@/lib/fscp/v2_bootstrap"]) {
    const violations = scanSource(PATH, `import { x } from "${specifier}";`);
    assert.equal(violations.length, 1, specifier);
    assert.match(violations[0].reason, /@\/lib\/fscp/);
  }
});

test("a relative import into an allowed non-facade module is a violation (aliases only)", () => {
  const source =
    'import { sendV2DmWithRetry } from "../../../lib/fscp/v2_send_flow";';
  const violations = scanSource(PATH, source);
  assert.equal(violations.length, 1);
  assert.match(violations[0].reason, /v2_send_flow/);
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

test("gate surface: chat file list, allowlists and forbidden symbols are populated", () => {
  assert.ok(CHAT_FILES.length > 0);
  assert.ok(CHAT_FILES.every((file) => file.endsWith(".ts")));
  assert.ok(CHAT_DIRECTORIES.includes("apps/web/lib/chat_fscp"));
  assert.deepEqual(
    [...ALLOWED_SPECIFIERS],
    [
      "@/lib/fscp/facade",
      "@/lib/fscp/v2_facade",
      "@/lib/fscp/v2_history_backup",
      "@/lib/fscp/v2_identity_warning_events",
      "@/lib/fscp/v2_media_message",
      "@/lib/fscp/v2_safety_number_identity",
      "@/lib/fscp/v2_send_flow",
      "@/lib/fscp/v2_thread_pins",
    ],
  );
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

const NON_CHAT_PATH = "apps/web/app/_dashboard/fixture.ts";

test("non-chat: the frozen entries pass while every other FSCP specifier is a violation", () => {
  for (const specifier of NON_CHAT_ALLOWED_SPECIFIERS) {
    assert.deepEqual(
      scanNonChatSource(NON_CHAT_PATH, `import { x } from "${specifier}";`),
      [],
      specifier,
    );
  }

  const clean = [
    'import { dmConversationUuid, type FscpMessagePlaintext } from "@/lib/fscp/facade";',
    'import { msgGetE2EState } from "@/lib/messaging_api";',
    "export const id = dmConversationUuid(a, b);",
  ].join("\n");
  assert.deepEqual(scanNonChatSource(NON_CHAT_PATH, clean), []);

  for (const specifier of [
    "@flora/client-core/fscp",
    "@flora/client-core/fscp/wasm",
    "@flora/fscp",
    "@/lib/fscp",
    "@/lib/fscp/keys",
    "@/lib/fscp/envelope",
    "@/lib/fscp/v2_send",
    "@/lib/fscp/v2_media_message",
  ]) {
    const violations = scanNonChatSource(
      NON_CHAT_PATH,
      `import { x } from "${specifier}";`,
    );
    assert.equal(violations.length, 1, specifier);
    assert.match(
      violations[0].reason,
      /non-chat FSCP must come from a frozen facade\/v2 entry/,
    );
  }
});

test("non-chat: dynamic imports and relative paths into the legacy module are violations", () => {
  const dynamic = 'const mod = await import("@flora/client-core/fscp");';
  assert.equal(scanNonChatSource(NON_CHAT_PATH, dynamic).length, 1);

  const relative = 'import type { X } from "../../lib/fscp/keys";';
  assert.equal(
    scanNonChatSource("apps/web/app/login/x.ts", relative).length,
    1,
  );

  const facadeRelative = 'import type { X } from "../../lib/fscp/facade";';
  assert.deepEqual(
    scanNonChatSource("apps/web/app/login/x.ts", facadeRelative),
    [],
  );

  for (const target of [
    "v2_bootstrap_gate",
    "v2_bootstrap_recovery",
    "v2_device_identity",
    "v2_facade",
  ]) {
    const relative = `import type { X } from "../../lib/fscp/${target}";`;
    assert.equal(
      scanNonChatSource("apps/web/app/login/x.ts", relative).length,
      1,
      target,
    );
  }
});

test("non-chat: tests and boundary implementation files are exempt", () => {
  assert.deepEqual(
    scanNonChatSource(
      "apps/web/app/_dashboard/current_user_context.test.ts",
      'import { FscpBootstrapResult } from "@flora/client-core/fscp";',
    ),
    [],
  );
  for (const file of NON_CHAT_IMPLEMENTATION_FILES) {
    assert.deepEqual(
      scanNonChatSource(
        file,
        'import { initFscpFacade } from "@flora/client-core/fscp/wasm";',
      ),
      [],
      file,
    );
  }
});

test("non-chat: gate surface is populated", () => {
  assert.deepEqual([...NON_CHAT_ROOTS], ["apps/web/app", "apps/web/lib"]);
  assert.deepEqual(
    [...NON_CHAT_ALLOWED_SPECIFIERS],
    [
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
    ],
  );
});

const WIDENED_ROUTE_FILE = "apps/web/app/(dashboard)/feed/new_consumer.ts";

test("non-chat scope: a new route file importing a legacy subpath is collected and reported", () => {
  withTemporaryTree(
    (root) =>
      writeTree(root, {
        [WIDENED_ROUTE_FILE]:
          'import { buildFscpWireEnvelope } from "@/lib/fscp/envelope";',
      }),
    (root) => {
      assert.ok(collectNonChatFiles(root).includes(WIDENED_ROUTE_FILE));
      const violations = scanNonChatTree(root).violations;
      assert.equal(violations.length, 1);
      assert.equal(violations[0].path, WIDENED_ROUTE_FILE);
      assert.equal(violations[0].line, 1);
      assert.match(violations[0].reason, /@\/lib\/fscp/);
    },
  );
});

test("non-chat scope: the same new route file importing the facade is clean", () => {
  withTemporaryTree(
    (root) =>
      writeTree(root, {
        [WIDENED_ROUTE_FILE]:
          'import { dmConversationUuid } from "@/lib/fscp/facade";',
      }),
    (root) => {
      assert.ok(collectNonChatFiles(root).includes(WIDENED_ROUTE_FILE));
      assert.deepEqual(scanNonChatTree(root).violations, []);
    },
  );
});

test("non-chat scope: a direct client-core FSCP import in a new route file is a violation", () => {
  withTemporaryTree(
    (root) =>
      writeTree(root, {
        [WIDENED_ROUTE_FILE]:
          'import type { FscpMessagePlaintext } from "@flora/client-core/fscp";',
      }),
    (root) => {
      const violations = scanNonChatTree(root).violations;
      assert.equal(violations.length, 1);
      assert.equal(violations[0].path, WIDENED_ROUTE_FILE);
      assert.match(
        violations[0].reason,
        /non-chat FSCP must come from a frozen facade\/v2 entry/,
      );
    },
  );
});

test("non-chat scope: the lib/fscp implementation boundary is not collected", () => {
  const file = "apps/web/lib/fscp/v2_send.ts";
  withTemporaryTree(
    (root) =>
      writeTree(root, {
        [file]: 'import { ensureFscpSodium } from "./facade";',
      }),
    (root) => {
      assert.deepEqual(collectNonChatFiles(root), []);
      assert.deepEqual(scanNonChatTree(root), { files: [], violations: [] });
    },
  );
});

test("non-chat scope: chat files stay out of the non-chat collection", () => {
  const file = "apps/web/app/(dashboard)/messages/legacy_chat.ts";
  withTemporaryTree(
    (root) =>
      writeTree(root, {
        [file]:
          'import type { FscpMessagePlaintext } from "@flora/client-core/fscp";',
      }),
    (root) => {
      assert.ok(!collectNonChatFiles(root).includes(file));
      assert.ok(collectChatFiles(root).includes(file));
      assert.ok(scanChatTree(root).files.includes(file));
      assert.deepEqual(scanNonChatTree(root).violations, []);
    },
  );
});

test("non-chat scope: test files under the widened roots are excluded", () => {
  withTemporaryTree(
    (root) =>
      writeTree(root, {
        "apps/web/app/(dashboard)/feed/new_consumer.test.ts":
          'import { buildFscpWireEnvelope } from "@/lib/fscp/envelope";',
        "apps/web/lib/feed/new_consumer.test.tsx":
          'import type { FscpMessagePlaintext } from "@flora/client-core/fscp";',
      }),
    (root) => {
      assert.deepEqual(collectNonChatFiles(root), []);
      assert.deepEqual(scanNonChatTree(root).violations, []);
    },
  );
});

test("non-chat scope: an empty non-chat scan still hard-fails the CLI", () => {
  withTemporaryTree(
    (root) => {
      writeTree(root, {
        "apps/web/app/(dashboard)/messages/chat.ts":
          'import { isFscpWirePayload } from "@flora/client-core/fscp";',
      });
      mkdirSync(path.join(root, "tools"), { recursive: true });
      copyFileSync(
        TOOL_PATH,
        path.join(root, "tools", "check_chat_fscp_absence.mjs"),
      );
    },
    (root) => {
      const result = spawnSync(
        process.execPath,
        [path.join(root, "tools", "check_chat_fscp_absence.mjs")],
        { encoding: "utf8" },
      );
      assert.equal(result.status, 1, result.stderr);
      assert.match(result.stderr, /no non-chat files found/);
    },
  );
});
