import { describe, expect, it } from "vitest";

import {
  FSCP_V2_MAX_WIRE_CHARS,
  isFscpV2WirePayload,
  readV2WireRecipientDevices,
  readV2WireSenderFacts,
} from "./wire_v2.js";

const V2_WIRE = "fscp2:AAECAwQFBgc";

const SENDER_USER_UUID = "11111111-1111-4111-8111-111111111111";
const SENDER_DEVICE_UUID = "22222222-2222-4222-8222-222222222222";

const ENVELOPE = {
  version: 2,
  senderUserUuid: SENDER_USER_UUID,
  senderDeviceUuid: SENDER_DEVICE_UUID,
};

const FACTS = {
  senderUserUuid: SENDER_USER_UUID,
  senderDeviceUuid: SENDER_DEVICE_UUID,
};

function base64UrlOf(json: string, pad: boolean): string {
  const encoded = btoa(json).replace(/\+/g, "-").replace(/\//g, "_");
  return pad ? encoded : encoded.replace(/=+$/g, "");
}

function wireOf(value: unknown): string {
  return `fscp2:${base64UrlOf(JSON.stringify(value), false)}`;
}

function paddedWireOf(value: unknown): string {
  let json = JSON.stringify(value);
  // Force a body length that needs `=` padding, so the padded path is actually exercised.
  while (json.length % 3 === 0) {
    json += " ";
  }
  return `fscp2:${base64UrlOf(json, true)}`;
}

/** An `fscp2:` wire of exactly `targetChars` characters around `value`, padded with JSON spaces. */
function wireOfLength(targetChars: number, value: unknown = ENVELOPE): string {
  const base = JSON.stringify(value);
  const bodyChars = targetChars - "fscp2:".length;
  const firstLength = Math.max(base.length, Math.floor((bodyChars * 3) / 4));
  for (let jsonLength = firstLength; jsonLength < bodyChars; jsonLength += 1) {
    const json = base + " ".repeat(jsonLength - base.length);
    const wire = `fscp2:${base64UrlOf(json, false)}`;
    if (wire.length === targetChars) return wire;
    if (wire.length > targetChars) break;
  }
  throw new Error(`no fscp2 wire of exactly ${targetChars} chars`);
}

describe("isFscpV2WirePayload", () => {
  it("accepts the exact lower-case fscp2: prefix", () => {
    expect(isFscpV2WirePayload(V2_WIRE)).toBe(true);
    expect(isFscpV2WirePayload("fscp2:")).toBe(true);
  });

  it("ignores surrounding whitespace", () => {
    expect(isFscpV2WirePayload(`  ${V2_WIRE}`)).toBe(true);
    expect(isFscpV2WirePayload(`${V2_WIRE}\t\n`)).toBe(true);
    expect(isFscpV2WirePayload(`\n\t ${V2_WIRE} \r\n`)).toBe(true);
  });

  it("rejects a v1 wire", () => {
    expect(isFscpV2WirePayload("fscp1:AAECAwQFBgc")).toBe(false);
  });

  it("rejects a group wire", () => {
    expect(isFscpV2WirePayload("fscpg1:AAECAwQFBgc")).toBe(false);
  });

  it("rejects empty and whitespace-only strings", () => {
    expect(isFscpV2WirePayload("")).toBe(false);
    expect(isFscpV2WirePayload("   \t\n")).toBe(false);
  });

  it("rejects null and undefined", () => {
    expect(isFscpV2WirePayload(null)).toBe(false);
    expect(isFscpV2WirePayload(undefined)).toBe(false);
  });

  it("is case-sensitive", () => {
    expect(isFscpV2WirePayload("FSCP2:AAECAwQFBgc")).toBe(false);
    expect(isFscpV2WirePayload("Fscp2:AAECAwQFBgc")).toBe(false);
    expect(isFscpV2WirePayload("fScP2:AAECAwQFBgc")).toBe(false);
  });

  it("rejects other text and a prefix that is not at the start", () => {
    expect(isFscpV2WirePayload("hello")).toBe(false);
    expect(isFscpV2WirePayload("fscp2")).toBe(false);
    expect(isFscpV2WirePayload("fscp1:fscp2:AAECAwQFBgc")).toBe(false);
    expect(isFscpV2WirePayload("data:fscp2:AAECAwQFBgc")).toBe(false);
  });
});

describe("readV2WireSenderFacts", () => {
  it("reads both ids from an unpadded base64url body", () => {
    expect(readV2WireSenderFacts(wireOf(ENVELOPE))).toEqual(FACTS);
  });

  it("trims the wire and the id values", () => {
    const wire = wireOf({
      senderUserUuid: `  ${SENDER_USER_UUID}\t`,
      senderDeviceUuid: `\n${SENDER_DEVICE_UUID}  `,
    });
    expect(readV2WireSenderFacts(`  ${wire} \r\n`)).toEqual(FACTS);
  });

  it("accepts a padded base64url body", () => {
    const wire = paddedWireOf(ENVELOPE);
    expect(wire.slice("fscp2:".length)).toMatch(/=$/);
    expect(readV2WireSenderFacts(wire)).toEqual(FACTS);
  });

  it("translates the url-safe alphabet", () => {
    const facts = { senderUserUuid: "user-???", senderDeviceUuid: "device->>>" };
    const wire = wireOf(facts);
    expect(wire.slice("fscp2:".length)).toMatch(/[-_]/);
    expect(readV2WireSenderFacts(wire)).toEqual(facts);
  });

  it("rejects a wire without the exact lower-case prefix", () => {
    const body = wireOf(ENVELOPE).slice("fscp2:".length);
    expect(readV2WireSenderFacts(`FSCP2:${body}`)).toBeNull();
    expect(readV2WireSenderFacts(`Fscp2:${body}`)).toBeNull();
    expect(readV2WireSenderFacts(body)).toBeNull();
    expect(readV2WireSenderFacts(`fscp1:${body}`)).toBeNull();
  });

  it("rejects empty, null and undefined input", () => {
    expect(readV2WireSenderFacts(null)).toBeNull();
    expect(readV2WireSenderFacts(undefined)).toBeNull();
    expect(readV2WireSenderFacts("")).toBeNull();
    expect(readV2WireSenderFacts("   \t\n")).toBeNull();
    expect(readV2WireSenderFacts("fscp2:")).toBeNull();
  });

  it("returns null on invalid base64", () => {
    expect(readV2WireSenderFacts("fscp2:!!not-base64!!")).toBeNull();
    expect(readV2WireSenderFacts("fscp2:AAAAA")).toBeNull();
  });

  it("returns null when the body decodes to non-JSON text", () => {
    expect(readV2WireSenderFacts(`fscp2:${base64UrlOf("not json", false)}`)).toBeNull();
  });

  it("returns null when the JSON value is not a plain object", () => {
    expect(readV2WireSenderFacts(wireOf([]))).toBeNull();
    expect(readV2WireSenderFacts(wireOf(null))).toBeNull();
    expect(readV2WireSenderFacts(wireOf("string"))).toBeNull();
    expect(readV2WireSenderFacts(wireOf(42))).toBeNull();
  });

  it("returns null when a sender id is missing, not a string or blank", () => {
    expect(readV2WireSenderFacts(wireOf({ senderDeviceUuid: SENDER_DEVICE_UUID }))).toBeNull();
    expect(readV2WireSenderFacts(wireOf({ senderUserUuid: SENDER_USER_UUID }))).toBeNull();
    expect(
      readV2WireSenderFacts(
        wireOf({ senderUserUuid: 42, senderDeviceUuid: SENDER_DEVICE_UUID }),
      ),
    ).toBeNull();
    expect(
      readV2WireSenderFacts(
        wireOf({ senderUserUuid: SENDER_USER_UUID, senderDeviceUuid: null }),
      ),
    ).toBeNull();
    expect(readV2WireSenderFacts(wireOf({ senderUserUuid: "   ", senderDeviceUuid: "  " })))
      .toBeNull();
    expect(
      readV2WireSenderFacts(
        wireOf({ senderUserUuid: SENDER_USER_UUID, senderDeviceUuid: "" }),
      ),
    ).toBeNull();
  });

  it("never throws on malformed input", () => {
    const malformed: (string | null | undefined)[] = [
      null,
      undefined,
      "",
      "   ",
      "fscp2:",
      "FSCP2:AAECAwQFBgc",
      "AAECAwQFBgc",
      "fscp2:!!not-base64!!",
      "fscp2:AAAAA",
      wireOf([]),
      wireOf(null),
      wireOf("text"),
      wireOf({ senderUserUuid: SENDER_USER_UUID }),
      wireOf({ senderUserUuid: " ", senderDeviceUuid: SENDER_DEVICE_UUID }),
    ];

    for (const wire of malformed) {
      expect(() => readV2WireSenderFacts(wire)).not.toThrow();
      expect(readV2WireSenderFacts(wire)).toBeNull();
    }

    const nonString = 42 as unknown as string;
    expect(() => readV2WireSenderFacts(nonString)).not.toThrow();
    expect(readV2WireSenderFacts(nonString)).toBeNull();
  });

  it("pins the 300000-character wire cap and rejects an oversized wire before decode", () => {
    expect(FSCP_V2_MAX_WIRE_CHARS).toBe(300_000);

    const atLimit = wireOfLength(FSCP_V2_MAX_WIRE_CHARS);
    expect(atLimit.length).toBe(FSCP_V2_MAX_WIRE_CHARS);
    expect(readV2WireSenderFacts(atLimit)).toEqual(FACTS);
    expect(readV2WireSenderFacts(` ${atLimit} `)).toEqual(FACTS);

    const overLimit = wireOfLength(FSCP_V2_MAX_WIRE_CHARS + 1);
    expect(overLimit.length).toBe(FSCP_V2_MAX_WIRE_CHARS + 1);
    expect(readV2WireSenderFacts(overLimit)).toBeNull();
    expect(readV2WireSenderFacts(` ${overLimit} `)).toBeNull();
  });
});

describe("readV2WireRecipientDevices", () => {
  const OTHER_USER_UUID = "33333333-3333-4333-8333-333333333333";
  const OTHER_DEVICE_UUID = "44444444-4444-4444-8444-444444444444";
  const RECIPIENTS = [
    { userUuid: OTHER_USER_UUID, deviceUuid: OTHER_DEVICE_UUID },
    { userUuid: SENDER_USER_UUID, deviceUuid: SENDER_DEVICE_UUID },
  ];

  it("reads the recipients device pairs from an unpadded and a padded body", () => {
    const envelope = { ...ENVELOPE, recipients: RECIPIENTS };
    expect(readV2WireRecipientDevices(wireOf(envelope))).toEqual(RECIPIENTS);
    expect(readV2WireRecipientDevices(paddedWireOf(envelope))).toEqual(RECIPIENTS);
  });

  it("trims surrounding wire and id whitespace", () => {
    const wire = wireOf({
      ...ENVELOPE,
      recipients: [
        { userUuid: `  ${OTHER_USER_UUID}\t`, deviceUuid: `\n${OTHER_DEVICE_UUID}  ` },
      ],
    });
    expect(readV2WireRecipientDevices(`  ${wire} \r\n`)).toEqual([
      { userUuid: OTHER_USER_UUID, deviceUuid: OTHER_DEVICE_UUID },
    ]);
  });

  it("accepts an empty recipients array", () => {
    expect(readV2WireRecipientDevices(wireOf({ ...ENVELOPE, recipients: [] }))).toEqual([]);
  });

  it("returns null without a usable recipients array entry", () => {
    expect(readV2WireRecipientDevices(V2_WIRE)).toBeNull();
    expect(readV2WireRecipientDevices(wireOf({ ...ENVELOPE }))).toBeNull();
    expect(readV2WireRecipientDevices(wireOf({ ...ENVELOPE, recipients: null }))).toBeNull();
    expect(readV2WireRecipientDevices(wireOf({ ...ENVELOPE, recipients: "none" }))).toBeNull();
    expect(
      readV2WireRecipientDevices(wireOf({ ...ENVELOPE, recipients: [{ userUuid: OTHER_USER_UUID }] })),
    ).toBeNull();
    expect(
      readV2WireRecipientDevices(
        wireOf({ ...ENVELOPE, recipients: [{ userUuid: " ", deviceUuid: OTHER_DEVICE_UUID }] }),
      ),
    ).toBeNull();
    expect(
      readV2WireRecipientDevices(
        wireOf({ ...ENVELOPE, recipients: [RECIPIENTS[0], "bad"] }),
      ),
    ).toBeNull();
  });

  it("returns null for non-v2 wires and never throws", () => {
    const malformed = ["", "fscp1:AAECAwQFBgc", "fscp2:", "fscp2:!!not-base64!!", wireOf([])];
    for (const wire of malformed) {
      expect(() => readV2WireRecipientDevices(wire)).not.toThrow();
      expect(readV2WireRecipientDevices(wire)).toBeNull();
    }
    expect(readV2WireRecipientDevices(null)).toBeNull();
    expect(readV2WireRecipientDevices(undefined)).toBeNull();
  });

  it("pins the 300000-character wire cap for recipient reads", () => {
    const envelope = { ...ENVELOPE, recipients: [] };
    const atLimit = wireOfLength(FSCP_V2_MAX_WIRE_CHARS, envelope);
    expect(atLimit.length).toBe(FSCP_V2_MAX_WIRE_CHARS);
    expect(readV2WireRecipientDevices(atLimit)).toEqual([]);

    const overLimit = wireOfLength(FSCP_V2_MAX_WIRE_CHARS + 1, envelope);
    expect(readV2WireRecipientDevices(overLimit)).toBeNull();
  });
});
