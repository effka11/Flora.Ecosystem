import assert from "node:assert/strict";
import test from "node:test";

import type { FscpV2IdentityWarning } from "@/lib/fscp/v2_facade";
import {
  identityWarningKey,
  identityWarningText,
  identityWarningsForPeer,
  mergeIdentityWarnings,
} from "./messages_identity_warnings";

function warning(
  peerUserUuid: string,
  senderDeviceUuid: string,
  kind: "firstContact" | "rebind",
): FscpV2IdentityWarning {
  return { peerUserUuid, senderDeviceUuid, kind };
}

test("identityWarningKey joins peer, device and kind", () => {
  assert.equal(
    identityWarningKey(warning("peer-1", "device-1", "firstContact")),
    "peer-1|device-1|firstContact",
  );
  assert.notEqual(
    identityWarningKey(warning("peer-1", "device-1", "firstContact")),
    identityWarningKey(warning("peer-1", "device-1", "rebind")),
  );
});

test("mergeIdentityWarnings appends new entries and dedupes by key", () => {
  const a = warning("peer-a", "device-1", "firstContact");
  const b = warning("peer-a", "device-2", "firstContact");
  const c = warning("peer-b", "device-1", "rebind");

  assert.deepEqual(mergeIdentityWarnings([a], [b, a]), [a, b]);
  assert.deepEqual(mergeIdentityWarnings([a, b], [c]), [a, b, c]);
  assert.deepEqual(mergeIdentityWarnings([a, a], [b, b]), [a, b]);
});

test("mergeIdentityWarnings drops the oldest entries above the cap", () => {
  const a = warning("peer-a", "device-1", "firstContact");
  const b = warning("peer-b", "device-1", "firstContact");
  const c = warning("peer-c", "device-1", "firstContact");

  assert.deepEqual(mergeIdentityWarnings([a, b], [c], 2), [b, c]);
  assert.deepEqual(mergeIdentityWarnings([a, b], [], 0), []);
});

test("mergeIdentityWarnings keeps the newest 20 entries by default", () => {
  const incoming = Array.from({ length: 25 }, (_, index) =>
    warning(`peer-${index}`, "device-1", "firstContact"),
  );

  const merged = mergeIdentityWarnings([], incoming);

  assert.equal(merged.length, 20);
  assert.equal(merged[0]?.peerUserUuid, "peer-5");
  assert.equal(merged[19]?.peerUserUuid, "peer-24");
});

test("identityWarningsForPeer filters by normalized peer and ignores a blank peer", () => {
  const a = warning("peer-a", "device-1", "firstContact");
  const b = warning("peer-b", "device-1", "firstContact");

  assert.deepEqual(identityWarningsForPeer([a, b], " peer-a "), [a]);
  assert.deepEqual(identityWarningsForPeer([a, b], "PEER-A"), [a]);
  assert.deepEqual(identityWarningsForPeer([a, b], ""), []);
  assert.deepEqual(identityWarningsForPeer([a, b], "   "), []);
});

test("identityWarningText names the peer for both kinds", () => {
  assert.equal(
    identityWarningText("firstContact", "Анна"),
    "Ключ шифрования Анна получен впервые. Сверьте код проверки шифрования по другому каналу.",
  );
  assert.equal(
    identityWarningText("rebind", "Анна"),
    "Ключ шифрования Анна изменился. Сообщение не расшифровано. Сверьте код проверки шифрования по другому каналу, прежде чем продолжать переписку.",
  );
});

test("identityWarningText falls back to the generic wording for a blank name", () => {
  for (const name of ["", "   "]) {
    assert.equal(
      identityWarningText("firstContact", name),
      "Ключ шифрования собеседника получен впервые. Сверьте код проверки шифрования по другому каналу.",
    );
    assert.equal(
      identityWarningText("rebind", name),
      "Ключ шифрования собеседника изменился. Сообщение не расшифровано. Сверьте код проверки шифрования по другому каналу, прежде чем продолжать переписку.",
    );
  }
});

test("identityWarningText trims the peer name and never uses an em dash", () => {
  assert.ok(identityWarningText("firstContact", "  Анна  ").includes("Ключ шифрования Анна "));
  for (const kind of ["firstContact", "rebind"] as const) {
    for (const name of ["Анна", "", "   "]) {
      assert.equal(identityWarningText(kind, name).includes("\u2014"), false);
    }
  }
});
