import { describe, expect, it } from "vitest";

import {
  readV2DeviceBundleIdentity,
  readV2WireSenderIdentity,
  type V2AccountIdentityPublic,
} from "./account_identity_v2.js";
import { FSCP_V2_MAX_WIRE_CHARS } from "./wire_v2.js";

const USER_UUID = "11111111-1111-4111-8111-11111111111a";
const KEY_EPOCH_ID = "22222222-2222-4222-8222-22222222222b";
const OTHER_USER_UUID = "33333333-3333-4333-8333-333333333333";

const ED25519_PUBLIC_KEY_BASE64URL = Buffer.alloc(32, 1).toString("base64url");
const ML_DSA_65_PUBLIC_KEY_BASE64URL = Buffer.alloc(1952, 7).toString("base64url");

const IDENTITY: V2AccountIdentityPublic = {
  userUuid: USER_UUID,
  keyEpochId: KEY_EPOCH_ID,
  ed25519PublicKeyBase64Url: ED25519_PUBLIC_KEY_BASE64URL,
  mlDsa65PublicKeyBase64Url: ML_DSA_65_PUBLIC_KEY_BASE64URL,
};

function bundleOf(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    userUuid: USER_UUID,
    keyEpochId: KEY_EPOCH_ID,
    accountIdentity: {
      ed25519PublicKeyBase64Url: ED25519_PUBLIC_KEY_BASE64URL,
      mlDsa65PublicKeyBase64Url: ML_DSA_65_PUBLIC_KEY_BASE64URL,
    },
    ...overrides,
  };
}

function wireOf(envelope: unknown): string {
  return `fscp2:${Buffer.from(JSON.stringify(envelope)).toString("base64url")}`;
}

/** An `fscp2:` wire of exactly `targetChars` characters around a valid sender bundle. */
function wireOfLength(targetChars: number): string {
  const base = JSON.stringify({ senderDeviceKeyBundle: bundleOf() });
  const bodyChars = targetChars - "fscp2:".length;
  const firstLength = Math.max(base.length, Math.floor((bodyChars * 3) / 4));
  for (let jsonLength = firstLength; jsonLength < bodyChars; jsonLength += 1) {
    const json = base + " ".repeat(jsonLength - base.length);
    const wire = `fscp2:${Buffer.from(json).toString("base64url")}`;
    if (wire.length === targetChars) return wire;
    if (wire.length > targetChars) break;
  }
  throw new Error(`no fscp2 wire of exactly ${targetChars} chars`);
}

describe("readV2WireSenderIdentity", () => {
  it("reads the sender bundle identity and ignores surrounding whitespace", () => {
    const wire = wireOf({
      senderUserUuid: USER_UUID,
      senderDeviceKeyBundle: bundleOf(),
    });
    expect(readV2WireSenderIdentity(`  ${wire}\n`)).toEqual(IDENTITY);
  });

  it("accepts an absent, null or empty envelope sender", () => {
    for (const senderUserUuid of [undefined, null, ""]) {
      const envelope: Record<string, unknown> = { senderDeviceKeyBundle: bundleOf() };
      if (senderUserUuid !== undefined) envelope.senderUserUuid = senderUserUuid;
      expect(readV2WireSenderIdentity(wireOf(envelope))).toEqual(IDENTITY);
    }
  });

  it("accepts a padded standard base64 body", () => {
    const json = JSON.stringify({ senderDeviceKeyBundle: bundleOf() });
    const wire = `fscp2:${Buffer.from(json).toString("base64")}`;
    expect(readV2WireSenderIdentity(wire)).toEqual(IDENTITY);
  });

  it("rejects a wire without the exact lower-case fscp2: prefix", () => {
    const body = wireOf({ senderDeviceKeyBundle: bundleOf() }).slice("fscp2:".length);
    expect(readV2WireSenderIdentity(`fscp1:${body}`)).toBeNull();
    expect(readV2WireSenderIdentity(`FSCP2:${body}`)).toBeNull();
    expect(readV2WireSenderIdentity(`Fscp2:${body}`)).toBeNull();
    expect(readV2WireSenderIdentity(body)).toBeNull();
    expect(readV2WireSenderIdentity("")).toBeNull();
    expect(readV2WireSenderIdentity("   \t\n")).toBeNull();
  });

  it("returns null on invalid base64, non-JSON and non-object JSON", () => {
    expect(readV2WireSenderIdentity("fscp2:!!!!")).toBeNull();
    expect(readV2WireSenderIdentity("fscp2:AAAAA")).toBeNull();
    expect(
      readV2WireSenderIdentity(`fscp2:${Buffer.from("not json").toString("base64url")}`),
    ).toBeNull();
    expect(readV2WireSenderIdentity(wireOf([]))).toBeNull();
    expect(readV2WireSenderIdentity(wireOf(null))).toBeNull();
    expect(readV2WireSenderIdentity(wireOf("string"))).toBeNull();
    expect(readV2WireSenderIdentity(wireOf(42))).toBeNull();
  });

  it("requires an object senderDeviceKeyBundle", () => {
    expect(readV2WireSenderIdentity(wireOf({}))).toBeNull();
    expect(readV2WireSenderIdentity(wireOf({ senderDeviceKeyBundle: null }))).toBeNull();
    expect(readV2WireSenderIdentity(wireOf({ senderDeviceKeyBundle: "bundle" }))).toBeNull();
    expect(readV2WireSenderIdentity(wireOf({ senderDeviceKeyBundle: [] }))).toBeNull();
  });

  it("rejects a sender that mismatches the bundle or is not canonical", () => {
    expect(
      readV2WireSenderIdentity(
        wireOf({ senderUserUuid: OTHER_USER_UUID, senderDeviceKeyBundle: bundleOf() }),
      ),
    ).toBeNull();

    for (const senderUserUuid of [
      USER_UUID.toUpperCase(),
      ` ${USER_UUID}`,
      `{${USER_UUID}}`,
      "not-a-uuid",
    ]) {
      expect(
        readV2WireSenderIdentity(wireOf({ senderUserUuid, senderDeviceKeyBundle: bundleOf() })),
      ).toBeNull();
    }
  });

  it("rejects Ed25519 and ML-DSA-65 keys of the wrong length", () => {
    const cases = [
      {
        ed25519PublicKeyBase64Url: Buffer.alloc(31).toString("base64url"),
        mlDsa65PublicKeyBase64Url: ML_DSA_65_PUBLIC_KEY_BASE64URL,
      },
      {
        ed25519PublicKeyBase64Url: ED25519_PUBLIC_KEY_BASE64URL,
        mlDsa65PublicKeyBase64Url: Buffer.alloc(1951).toString("base64url"),
      },
    ];
    for (const accountIdentity of cases) {
      const wire = wireOf({
        senderDeviceKeyBundle: bundleOf({ accountIdentity }),
      });
      expect(readV2WireSenderIdentity(wire)).toBeNull();
    }
  });

  it("rejects padded or whitespace-bearing keys", () => {
    const cases = [
      {
        ed25519PublicKeyBase64Url: `${ED25519_PUBLIC_KEY_BASE64URL}=`,
        mlDsa65PublicKeyBase64Url: ML_DSA_65_PUBLIC_KEY_BASE64URL,
      },
      {
        ed25519PublicKeyBase64Url: ` ${ED25519_PUBLIC_KEY_BASE64URL}`,
        mlDsa65PublicKeyBase64Url: ML_DSA_65_PUBLIC_KEY_BASE64URL,
      },
      {
        ed25519PublicKeyBase64Url: ED25519_PUBLIC_KEY_BASE64URL,
        mlDsa65PublicKeyBase64Url: `${ML_DSA_65_PUBLIC_KEY_BASE64URL}\n`,
      },
      {
        ed25519PublicKeyBase64Url: ED25519_PUBLIC_KEY_BASE64URL,
        mlDsa65PublicKeyBase64Url: 42,
      },
    ];
    for (const accountIdentity of cases) {
      const wire = wireOf({
        senderDeviceKeyBundle: bundleOf({ accountIdentity }),
      });
      expect(readV2WireSenderIdentity(wire)).toBeNull();
    }
  });

  it("rejects a non-canonical bundle UUID", () => {
    for (const userUuid of [
      USER_UUID.toUpperCase(),
      `{${USER_UUID}}`,
      ` ${USER_UUID}`,
      "not-a-uuid",
      "",
    ]) {
      const wire = wireOf({ senderDeviceKeyBundle: bundleOf({ userUuid }) });
      expect(readV2WireSenderIdentity(wire)).toBeNull();
    }

    const badEpoch = wireOf({
      senderDeviceKeyBundle: bundleOf({ keyEpochId: `${KEY_EPOCH_ID.toUpperCase()}` }),
    });
    expect(readV2WireSenderIdentity(badEpoch)).toBeNull();
  });

  it("never throws on malformed input", () => {
    const malformed: unknown[] = [
      null,
      undefined,
      "",
      "   ",
      "fscp2:",
      "FSCP2:AAECAwQFBgc",
      "AAECAwQFBgc",
      "fscp2:!!not-base64!!",
      wireOf([]),
      wireOf(null),
      wireOf("text"),
      wireOf({ senderDeviceKeyBundle: null }),
    ];

    for (const wire of malformed) {
      expect(() => readV2WireSenderIdentity(wire as string)).not.toThrow();
      expect(readV2WireSenderIdentity(wire as string)).toBeNull();
    }
  });

  it("rejects a wire over the 300000-character cap before decode", () => {
    expect(FSCP_V2_MAX_WIRE_CHARS).toBe(300_000);

    const atLimit = wireOfLength(FSCP_V2_MAX_WIRE_CHARS);
    expect(atLimit.length).toBe(FSCP_V2_MAX_WIRE_CHARS);
    expect(readV2WireSenderIdentity(atLimit)).toEqual(IDENTITY);

    const overLimit = wireOfLength(FSCP_V2_MAX_WIRE_CHARS + 1);
    expect(overLimit.length).toBe(FSCP_V2_MAX_WIRE_CHARS + 1);
    expect(readV2WireSenderIdentity(overLimit)).toBeNull();
  });
});

describe("readV2DeviceBundleIdentity", () => {
  it("reads the own bundle identity", () => {
    expect(readV2DeviceBundleIdentity(bundleOf())).toEqual(IDENTITY);
  });

  it("rejects a missing or non-object account identity", () => {
    const { accountIdentity: _omitted, ...withoutAccountIdentity } = bundleOf();
    expect(readV2DeviceBundleIdentity(withoutAccountIdentity)).toBeNull();
    expect(readV2DeviceBundleIdentity(bundleOf({ accountIdentity: null }))).toBeNull();
    expect(readV2DeviceBundleIdentity(bundleOf({ accountIdentity: "identity" }))).toBeNull();
    expect(readV2DeviceBundleIdentity(bundleOf({ accountIdentity: {} }))).toBeNull();
    expect(readV2DeviceBundleIdentity(bundleOf({ accountIdentity: [] }))).toBeNull();
  });

  it("rejects keys of the wrong length, padding, whitespace or type", () => {
    const cases = [
      {
        ed25519PublicKeyBase64Url: Buffer.alloc(31).toString("base64url"),
        mlDsa65PublicKeyBase64Url: ML_DSA_65_PUBLIC_KEY_BASE64URL,
      },
      {
        ed25519PublicKeyBase64Url: ED25519_PUBLIC_KEY_BASE64URL,
        mlDsa65PublicKeyBase64Url: Buffer.alloc(1951).toString("base64url"),
      },
      {
        ed25519PublicKeyBase64Url: `${ED25519_PUBLIC_KEY_BASE64URL}=`,
        mlDsa65PublicKeyBase64Url: ML_DSA_65_PUBLIC_KEY_BASE64URL,
      },
      {
        ed25519PublicKeyBase64Url: `\t${ED25519_PUBLIC_KEY_BASE64URL}`,
        mlDsa65PublicKeyBase64Url: ML_DSA_65_PUBLIC_KEY_BASE64URL,
      },
      {
        ed25519PublicKeyBase64Url: 42,
        mlDsa65PublicKeyBase64Url: ML_DSA_65_PUBLIC_KEY_BASE64URL,
      },
    ];
    for (const accountIdentity of cases) {
      expect(readV2DeviceBundleIdentity(bundleOf({ accountIdentity }))).toBeNull();
    }
  });

  it("rejects non-canonical bundle UUIDs", () => {
    expect(readV2DeviceBundleIdentity(bundleOf({ userUuid: USER_UUID.toUpperCase() }))).toBeNull();
    expect(readV2DeviceBundleIdentity(bundleOf({ userUuid: `{${USER_UUID}}` }))).toBeNull();
    expect(readV2DeviceBundleIdentity(bundleOf({ userUuid: ` ${USER_UUID}` }))).toBeNull();
    expect(readV2DeviceBundleIdentity(bundleOf({ userUuid: "not-a-uuid" }))).toBeNull();
    expect(readV2DeviceBundleIdentity(bundleOf({ userUuid: 42 }))).toBeNull();
    expect(readV2DeviceBundleIdentity(bundleOf({ userUuid: undefined }))).toBeNull();
    expect(
      readV2DeviceBundleIdentity(bundleOf({ keyEpochId: KEY_EPOCH_ID.toUpperCase() })),
    ).toBeNull();
  });

  it("never throws on a non-object bundle", () => {
    expect(
      readV2DeviceBundleIdentity(null as unknown as Record<string, unknown>),
    ).toBeNull();
  });
});
