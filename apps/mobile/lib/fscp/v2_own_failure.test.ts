import { describe, expect, it } from "vitest";
import { isV2OwnMessageFromOtherDevice } from "./v2_own_failure";

const VIEWER = "11111111-1111-4111-8111-111111111111";
const CURRENT_DEVICE = "22222222-2222-4222-8222-222222222222";
const OTHER_OWN_DEVICE = "33333333-3333-4333-8333-333333333333";
const OTHER_USER = "44444444-4444-4444-8444-444444444444";
const OTHER_USER_DEVICE = "55555555-5555-4555-8555-555555555555";

function wireOf(envelope: unknown): string {
  return `fscp2:${Buffer.from(JSON.stringify(envelope), "utf8").toString("base64url")}`;
}

function ownWire(
  overrides: {
    senderUserUuid?: string;
    senderDeviceUuid?: string;
    recipients?: readonly { userUuid: string; deviceUuid: string }[];
  } = {},
): string {
  return wireOf({
    version: 2,
    senderUserUuid: overrides.senderUserUuid ?? VIEWER,
    senderDeviceUuid: overrides.senderDeviceUuid ?? OTHER_OWN_DEVICE,
    recipients: overrides.recipients ?? [
      { userUuid: OTHER_USER, deviceUuid: OTHER_USER_DEVICE },
    ],
  });
}

function input(wire: string | null | undefined, overrides: Record<string, unknown> = {}) {
  return {
    isFromMe: true,
    wire,
    viewerUserUuid: VIEWER,
    currentDeviceUuid: CURRENT_DEVICE,
    ...overrides,
  };
}

describe("isV2OwnMessageFromOtherDevice", () => {
  it("matches an own message from another device without an entry for this device", () => {
    expect(isV2OwnMessageFromOtherDevice(input(ownWire()))).toBe(true);
  });

  it("matches when self-copy entries exist only for other own devices", () => {
    const wire = ownWire({
      recipients: [
        { userUuid: OTHER_USER, deviceUuid: OTHER_USER_DEVICE },
        { userUuid: VIEWER, deviceUuid: OTHER_OWN_DEVICE },
      ],
    });
    expect(isV2OwnMessageFromOtherDevice(input(wire))).toBe(true);
  });

  it("does not match when recipients include the current device", () => {
    const wire = ownWire({
      recipients: [
        { userUuid: OTHER_USER, deviceUuid: OTHER_USER_DEVICE },
        { userUuid: VIEWER, deviceUuid: CURRENT_DEVICE },
      ],
    });
    expect(isV2OwnMessageFromOtherDevice(input(wire))).toBe(false);
  });

  it("does not match a message sent by the current device", () => {
    expect(isV2OwnMessageFromOtherDevice(input(ownWire({ senderDeviceUuid: CURRENT_DEVICE })))).toBe(
      false,
    );
  });

  it("does not match an incoming message, a foreign sender or missing ids", () => {
    expect(isV2OwnMessageFromOtherDevice(input(ownWire(), { isFromMe: false }))).toBe(false);
    expect(
      isV2OwnMessageFromOtherDevice(input(ownWire({ senderUserUuid: OTHER_USER }))),
    ).toBe(false);
    expect(isV2OwnMessageFromOtherDevice(input(ownWire(), { viewerUserUuid: undefined }))).toBe(
      false,
    );
    expect(isV2OwnMessageFromOtherDevice(input(ownWire(), { currentDeviceUuid: null }))).toBe(false);
    expect(isV2OwnMessageFromOtherDevice(input(ownWire(), { currentDeviceUuid: "  " }))).toBe(
      false,
    );
  });

  it("compares ids case-insensitively and trims them", () => {
    const wire = ownWire({
      senderUserUuid: `  ${VIEWER.toUpperCase()}  `,
      senderDeviceUuid: ` ${OTHER_OWN_DEVICE.toUpperCase()} `,
      recipients: [{ userUuid: ` ${OTHER_USER.toUpperCase()} `, deviceUuid: OTHER_USER_DEVICE }],
    });
    expect(
      isV2OwnMessageFromOtherDevice(
        input(` ${wire} `, {
          viewerUserUuid: ` ${VIEWER.toUpperCase()} `,
          currentDeviceUuid: ` ${CURRENT_DEVICE.toUpperCase()} `,
        }),
      ),
    ).toBe(true);
  });

  it("returns false for non-v2 and malformed wires", () => {
    expect(isV2OwnMessageFromOtherDevice(input(null))).toBe(false);
    expect(isV2OwnMessageFromOtherDevice(input("fscp1:AAAA"))).toBe(false);
    expect(isV2OwnMessageFromOtherDevice(input("fscp2:AAAA"))).toBe(false);
    expect(
      isV2OwnMessageFromOtherDevice(
        input(
          wireOf({
            senderUserUuid: VIEWER,
            senderDeviceUuid: OTHER_OWN_DEVICE,
            recipients: "not-an-array",
          }),
        ),
      ),
    ).toBe(false);
    expect(
      isV2OwnMessageFromOtherDevice(
        input(
          wireOf({
            senderUserUuid: VIEWER,
            senderDeviceUuid: OTHER_OWN_DEVICE,
            recipients: [{ userUuid: OTHER_USER }],
          }),
        ),
      ),
    ).toBe(false);
  });
});
