/**
 * Tests for tools/doc-lint.mjs (node:test, no dependencies).
 *
 * The numeric TTL and cross-doc rules are pure, so they are fed single-line samples here; the
 * link checker is fed an injected `isFile`, so no fixture tree is needed.
 */

import assert from "node:assert/strict";
import path from "node:path";
import { describe, test } from "node:test";
import {
  CROSS_DOC_DOCS,
  NUMERIC_TTL_DOCS,
  checkCrossDoc,
  checkLinks,
  checkNumericTtl,
  lintText,
  runSelfTest,
} from "./doc-lint.mjs";

function numericRules(line) {
  return checkNumericTtl(line).map((violation) => violation.rule);
}

function crossDocRules(line) {
  return checkCrossDoc(line).map((violation) => violation.rule);
}

describe("checkNumericTtl — UpstreamContext", () => {
  test("accepts the canonical 30 s in every written form", () => {
    assert.deepEqual(numericRules("UpstreamContext TTL ≤ 30 s."), []);
    assert.deepEqual(numericRules("UpstreamContext TTL ≤30 s."), []);
    assert.deepEqual(
      numericRules("UpstreamContext (`aud=web-upstream`, TTL <= 30 s)."),
      [],
    );
  });

  test("rejects another TTL value", () => {
    assert.deepEqual(numericRules("UpstreamContext TTL ≤ 60 s."), [
      "numeric-upstream-context",
    ]);
  });

  test("leaves a bare concept mention alone", () => {
    assert.deepEqual(
      numericRules("UpstreamContext разрешает только `GET`/`HEAD`/`OPTIONS`."),
      [],
    );
  });

  test("does not read a keyring delta as the context TTL", () => {
    assert.deepEqual(
      numericRules(
        "UpstreamContext keyring: overlap ≥ TTL + 60 s; cache ≤ 60 s.",
      ),
      [],
    );
  });

  test("accepts the X-Flora-Upstream-Context header name", () => {
    assert.deepEqual(
      numericRules("Header `X-Flora-Upstream-Context` carries TTL ≤ 45 s."),
      ["numeric-upstream-context"],
    );
  });
});

describe("checkNumericTtl — RenderContext", () => {
  test("accepts 60 s, including the remains form", () => {
    assert.deepEqual(numericRules("RenderContext TTL ≤ 60 s."), []);
    assert.deepEqual(numericRules("RenderContext остаётся ≤60 s."), []);
    assert.deepEqual(numericRules("RenderContext TTL remains ≤60 s."), []);
  });

  test("rejects 30 s", () => {
    assert.deepEqual(numericRules("RenderContext TTL ≤ 30 s."), [
      "numeric-render-context",
    ]);
  });

  test("reads the header name as the same context", () => {
    assert.deepEqual(
      numericRules(
        "`X-Flora-Render-Context`, TTL ≤60 s; session CSRF не входит.",
      ),
      [],
    );
  });
});

describe("checkNumericTtl — form_token", () => {
  test("accepts 30 min default and 60 min Gov long-form", () => {
    assert.deepEqual(
      numericRules("form_token TTL 30 min default / 60 min Gov long-form."),
      [],
    );
    assert.deepEqual(
      numericRules("form token TTL 30 min (60 Gov long-form)."),
      [],
    );
    assert.deepEqual(numericRules("`form_token` TTL — 30/60 min."), []);
  });

  test("requires the 60 min arm when Gov long-form is mentioned", () => {
    assert.deepEqual(
      numericRules(
        "form_token TTL 30 min default; anonymous Gov long-form form.",
      ),
      ["numeric-form-token-gov-60m"],
    );
  });

  test("rejects a seconds value", () => {
    assert.deepEqual(numericRules("form_token TTL 60 s."), [
      "numeric-form-token",
    ]);
  });

  test("keeps the idempotency record TTL out of the token rule", () => {
    assert.deepEqual(
      numericRules(
        "form_token TTL 30 min (60 Gov long-form); TTL = 10 min replay window.",
      ),
      [],
    );
  });
});

describe("checkNumericTtl — bridge_ticket and service JWT", () => {
  test("accepts a 60 s bridge ticket", () => {
    assert.deepEqual(
      numericRules("`bridge_ticket`: 128-bit random, TTL ≤60 s, single-use."),
      [],
    );
  });

  test("rejects another bridge ticket TTL", () => {
    assert.deepEqual(numericRules("`bridge_ticket` TTL ≤ 30 s."), [
      "numeric-bridge-ticket",
    ]);
  });

  test("accepts a 5 min service JWT in both spellings", () => {
    assert.deepEqual(numericRules("Short-lived service JWT (TTL ≤5 min)."), []);
    assert.deepEqual(
      numericRules("Short-lived service-JWT (TTL ≤ 5 min)."),
      [],
    );
  });

  test("rejects a longer service JWT", () => {
    assert.deepEqual(numericRules("Short-lived service JWT (TTL ≤ 10 min)."), [
      "numeric-service-jwt",
    ]);
  });
});

describe("checkNumericTtl — clock skew and idempotency", () => {
  test("accepts ±60 s and skips a skew mention without a value", () => {
    assert.deepEqual(numericRules("clock skew ±60 s."), []);
    assert.deepEqual(
      numericRules("clock skew is covered by the test matrix."),
      [],
    );
  });

  test("rejects another skew value", () => {
    assert.deepEqual(numericRules("clock skew ±30 s."), ["numeric-clock-skew"]);
  });

  test("accepts the 10 min replay window in both statements", () => {
    assert.deepEqual(
      numericRules(
        "Replay within 10 min returns cached result; TTL = 10 min replay window.",
      ),
      [],
    );
  });

  test("rejects another replay window", () => {
    assert.deepEqual(
      numericRules("Replay within 30 min returns cached result."),
      ["numeric-form-idempotency"],
    );
    assert.deepEqual(numericRules("TTL = 5 min replay window."), [
      "numeric-form-idempotency",
    ]);
  });
});

describe("checkCrossDoc — W2c1b", () => {
  test("accepts both phase suffixes", () => {
    assert.deepEqual(crossDocRules("`W2c1b-security` then `W2c1b-chat`."), []);
  });

  test("rejects a bare label", () => {
    assert.deepEqual(crossDocRules("`W2c1b` precedes the `W7c` TS=0 gate."), [
      "crossdoc-w2c1b",
    ]);
  });

  test("accepts every aggregate marker", () => {
    for (const line of [
      "`W2c1b` — aggregate.",
      "`W2c1b` split into two phases.",
      "W2c1b без суффикса — исторический aggregate.",
      "`W2c1b` — label of the pair.",
      "`W2c1b` — алиас агрегата.",
      "`W2c1b` — aggregate label (ADR-22).",
    ]) {
      assert.deepEqual(crossDocRules(line), [], line);
    }
  });

  test("accepts a bare label that enumerates both phases", () => {
    assert.deepEqual(
      crossDocRules("Gate W2c1b: `W2c1b-security` first, then `W2c1b-chat`."),
      [],
    );
  });

  test("ignores mermaid node ids and suffixed tokens", () => {
    assert.deepEqual(
      crossDocRules('W2c1a --> W2c1bsec["W2c1b-security: non-chat"]'),
      [],
    );
  });
});

describe("checkCrossDoc — apps/_shared paths", () => {
  test("rejects a web path asserted as real", () => {
    assert.deepEqual(
      crossDocRules("Canonical host path is `apps/_shared/web`."),
      ["crossdoc-shared-path"],
    );
    assert.deepEqual(
      crossDocRules("Generated code lives in `apps/_shared/web/server`."),
      ["crossdoc-shared-path"],
    );
  });

  test("rejects a desktop path asserted as real", () => {
    assert.deepEqual(
      crossDocRules("Desktop tree `apps/_shared/desktop` is reserved."),
      ["crossdoc-shared-path"],
    );
  });

  test("accepts a negated web/desktop split", () => {
    assert.deepEqual(
      crossDocRules(
        "`apps/_shared/web` и `apps/_shared/desktop` не создаются.",
      ),
      [],
    );
    assert.deepEqual(
      crossDocRules(
        "`apps/_shared/web` не вводится; только `apps/_shared/server`.",
      ),
      [],
    );
  });

  test("accepts the canonical-path correction", () => {
    assert.deepEqual(
      crossDocRules(
        "Канонический путь — `apps/_shared/server` (не `apps/_shared/web/server`).",
      ),
      [],
    );
  });

  test("accepts an English negation", () => {
    assert.deepEqual(
      crossDocRules("No `apps/_shared/desktop` tree; Desktop — reserved."),
      [],
    );
    assert.deepEqual(
      crossDocRules(
        "`apps/_shared/web/server` without a directory — not created.",
      ),
      [],
    );
  });
});

describe("checkLinks", () => {
  const file = path.resolve("/repo", "documents", "sample.md");
  const existing = new Set([path.resolve("/repo", "documents", "other.md")]);
  const isFile = async (target) => existing.has(target);

  test("accepts an inline link to an existing file", async () => {
    const { broken, legacy } = await checkLinks({
      file,
      text: "# x\n\n[ok](other.md)\n",
      isFile,
    });
    assert.deepEqual(broken, []);
    assert.deepEqual(legacy, []);
  });

  test("reports a missing target with its line", async () => {
    const { broken } = await checkLinks({
      file,
      text: "# x\n\n[ok](other.md)\n[bad](missing.md)\n",
      isFile,
    });
    assert.equal(broken.length, 1);
    assert.equal(broken[0].line, 4);
    assert.equal(broken[0].target, "missing.md");
  });

  test("checks reference-style definitions and skips external targets", async () => {
    const { broken } = await checkLinks({
      file,
      text: "[ext](https://example.com/x)\n[ref]: missing.md\n",
      isFile,
    });
    assert.equal(broken.length, 1);
    assert.equal(broken[0].target, "missing.md");
    assert.equal(broken[0].line, 2);
  });
});

describe("lintText", () => {
  test("returns both rule families sorted by line", () => {
    const text = [
      "`W2c1b` precedes the gate.",
      "UpstreamContext TTL ≤ 60 s.",
    ].join("\n");
    assert.deepEqual(
      lintText(text).map((violation) => `${violation.line}:${violation.rule}`),
      ["1:crossdoc-w2c1b", "2:numeric-upstream-context"],
    );
  });

  test("can run one family only", () => {
    assert.deepEqual(
      lintText("`W2c1b` precedes the gate.", { crossdoc: false }),
      [],
    );
    assert.deepEqual(
      lintText("UpstreamContext TTL ≤ 60 s.", { numeric: false }),
      [],
    );
  });
});

describe("scan sets", () => {
  test("numeric TTL scans the canonical specs, not historical notes", () => {
    assert.ok(
      NUMERIC_TTL_DOCS.includes("documents/security/web-upstream-trust.md"),
    );
    assert.ok(
      !NUMERIC_TTL_DOCS.includes("documents/plan/implementation-plan.md"),
    );
    assert.ok(!NUMERIC_TTL_DOCS.includes("architecture.md"));
  });

  test("cross-doc scans the plan/status set", () => {
    assert.ok(CROSS_DOC_DOCS.includes("documents/plan/status-matrix.md"));
    assert.ok(
      CROSS_DOC_DOCS.includes("documents/security/legacy-state-migration.md"),
    );
  });
});

describe("runSelfTest", () => {
  test("green fixtures stay clean and red fixtures match", async () => {
    const { greenFiles, redCases } = await runSelfTest();
    assert.equal(greenFiles, 2);
    assert.ok(redCases >= 8);
  });
});
