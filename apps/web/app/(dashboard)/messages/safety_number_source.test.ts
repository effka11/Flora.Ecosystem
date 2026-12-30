import assert from "node:assert/strict";
import test from "node:test";

import type { SafetyNumberV2Identity } from "@/lib/fscp/facade";
import { peerV2IdentityFromThread, type ThreadWireRow } from "./safety_number_source";

const PEER_UUID = "11111111-1111-4111-8111-111111111111";
const KEY_EPOCH_ID = "00000000-0000-4000-8000-000000000001";

const ED25519_PUBLIC_KEY_B64 = Buffer.alloc(32).toString("base64url");
const ML_DSA_65_PUBLIC_KEY_B64 = Buffer.alloc(1952, 7).toString("base64url");

const PEER_IDENTITY: SafetyNumberV2Identity = {
  userUuid: PEER_UUID,
  keyEpochId: KEY_EPOCH_ID,
  ed25519PublicKey: ED25519_PUBLIC_KEY_B64,
  mlDsa65PublicKey: ML_DSA_65_PUBLIC_KEY_B64,
};

function identityBundle(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    userUuid: PEER_UUID,
    keyEpochId: KEY_EPOCH_ID,
    accountIdentity: {
      ed25519PublicKeyBase64Url: ED25519_PUBLIC_KEY_B64,
      mlDsa65PublicKeyBase64Url: ML_DSA_65_PUBLIC_KEY_B64,
    },
    ...overrides,
  };
}

function wireOf(envelope: Record<string, unknown>): string {
  return `fscp2:${Buffer.from(JSON.stringify(envelope)).toString("base64url")}`;
}

function identityWire(): string {
  return wireOf({ senderUserUuid: PEER_UUID, senderDeviceKeyBundle: identityBundle() });
}

function row(
  messageUuid: string,
  encryptedForMe: string | null | undefined,
  isFromMe = false,
): ThreadWireRow {
  return { messageUuid, isFromMe, encryptedForMe };
}

function decrypted(...messageUuids: string[]): Record<string, unknown> {
  return Object.fromEntries(messageUuids.map((uuid) => [uuid, { type: "blocks", version: 1 }]));
}

test("reads the peer identity from a decrypted inbound fscp2 wire", () => {
  const identity = peerV2IdentityFromThread(
    [row("m1", `  ${identityWire()}\n`)],
    decrypted("m1"),
  );
  assert.deepEqual(identity, PEER_IDENTITY);
});

test("scans from the end past broken or bundle-less newer wires", () => {
  const messages = [
    row("old", identityWire()),
    row("broken", "fscp2:!!!!"),
    row("no-bundle", wireOf({ senderDeviceKeyBundle: null })),
  ];
  assert.deepEqual(
    peerV2IdentityFromThread(messages, decrypted("old", "broken", "no-bundle")),
    PEER_IDENTITY,
  );
});

test("ignores own rows and rows without a decrypted plaintext", () => {
  assert.equal(
    peerV2IdentityFromThread([row("mine", identityWire(), true)], decrypted("mine")),
    null,
  );
  assert.equal(peerV2IdentityFromThread([row("pending", identityWire())], {}), null);
  assert.deepEqual(
    peerV2IdentityFromThread(
      [row("mine", identityWire(), true), row("inbound", identityWire())],
      decrypted("mine", "inbound"),
    ),
    PEER_IDENTITY,
  );
});

test("returns null for fscp1, garbage, blank wires and an empty thread", () => {
  const body = Buffer.from(JSON.stringify({ senderDeviceKeyBundle: identityBundle() })).toString(
    "base64url",
  );
  const messages: readonly ThreadWireRow[] = [
    row("v1", `fscp1:${body}`),
    row("garbage", "garbage"),
    row("blank", "   "),
    row("null", null),
    row("undefined", undefined),
  ];
  assert.equal(peerV2IdentityFromThread(messages, decrypted("v1", "garbage", "blank")), null);
  assert.equal(peerV2IdentityFromThread([], decrypted("v1")), null);
});

test("never mutates the input rows or the decrypted map", () => {
  const messages = Object.freeze([
    Object.freeze(row("broken", "fscp2:!!!!")),
    Object.freeze(row("valid", identityWire())),
  ]);
  const plaintexts = Object.freeze(decrypted("broken", "valid"));
  const before = JSON.stringify({ messages, plaintexts });

  assert.deepEqual(peerV2IdentityFromThread(messages, plaintexts), PEER_IDENTITY);
  assert.equal(JSON.stringify({ messages, plaintexts }), before);
});
