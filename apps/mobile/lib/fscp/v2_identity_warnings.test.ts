import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  clearV2IdentityWarnings,
  drainV2IdentityWarnings,
  identityWarningText,
  recordV2IdentityWarning,
  subscribeV2IdentityWarnings,
  V2_IDENTITY_WARNING_LIMIT,
  type V2IdentityWarning,
} from "./v2_identity_warnings";
import type { V2ReceiveIdentityInfo } from "./v2_wire_receive";

const OWNER = "11111111-1111-4111-8111-111111111111";
const OTHER_OWNER = "22222222-2222-4222-8222-222222222222";
const LISTENER_OWNER = "33333333-3333-4333-8333-333333333333";
const THROWING_OWNER = "44444444-4444-4444-8444-444444444444";
const UNSUBSCRIBE_OWNER = "55555555-5555-4555-8555-555555555555";
const CAP_OWNER = "66666666-6666-4666-8666-666666666666";

const SENDER = "77777777-7777-4777-8777-777777777777";
const OTHER_SENDER = "88888888-8888-4888-8888-888888888888";
const DEVICE = "99999999-9999-4999-8999-999999999999";
const OTHER_DEVICE = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";

function info(
  verdict: V2ReceiveIdentityInfo["verdict"],
  userUuid: string = SENDER,
  deviceUuid: string = DEVICE,
): V2ReceiveIdentityInfo {
  return { verdict, userUuid, deviceUuid };
}

function peer(index: number): string {
  return `00000000-0000-4000-8000-${String(index).padStart(12, "0")}`;
}

describe("v2 identity warning store", () => {
  beforeEach(() => {
    clearV2IdentityWarnings();
  });

  it("freezes the public cap", () => {
    expect(V2_IDENTITY_WARNING_LIMIT).toBe(20);
  });

  it("ignores bound and first-contact verdicts", () => {
    recordV2IdentityWarning(OWNER, info("bound"));
    recordV2IdentityWarning(OWNER, info("firstContact"));

    expect(drainV2IdentityWarnings(OWNER)).toEqual([]);
  });

  it("records rebind verdicts in recording order", () => {
    recordV2IdentityWarning(OWNER, info("firstContact"));
    recordV2IdentityWarning(OWNER, info("rebind"));
    recordV2IdentityWarning(OWNER, info("rebind", OTHER_SENDER));

    expect(drainV2IdentityWarnings(OWNER)).toEqual([
      { peerUserUuid: SENDER, senderDeviceUuid: DEVICE, kind: "rebind" },
      { peerUserUuid: OTHER_SENDER, senderDeviceUuid: DEVICE, kind: "rebind" },
    ]);
  });

  it("deduplicates by peer, device and kind and keeps the first position", () => {
    recordV2IdentityWarning(OWNER, info("rebind"));
    recordV2IdentityWarning(OWNER, info("rebind", OTHER_SENDER));
    recordV2IdentityWarning(OWNER, info("rebind", ` ${SENDER} `, `\n${DEVICE} `));

    expect(drainV2IdentityWarnings(OWNER)).toEqual([
      { peerUserUuid: SENDER, senderDeviceUuid: DEVICE, kind: "rebind" },
      { peerUserUuid: OTHER_SENDER, senderDeviceUuid: DEVICE, kind: "rebind" },
    ]);
  });

  it("keeps different sender devices of one peer apart", () => {
    recordV2IdentityWarning(OWNER, info("rebind", SENDER, DEVICE));
    recordV2IdentityWarning(OWNER, info("rebind", SENDER, OTHER_DEVICE));

    expect(drainV2IdentityWarnings(OWNER)).toHaveLength(2);
  });

  it("caps one owner at 20 warnings and drops the oldest", () => {
    for (let index = 1; index <= V2_IDENTITY_WARNING_LIMIT + 1; index += 1) {
      recordV2IdentityWarning(OWNER, info("rebind", peer(index)));
    }

    const warnings = drainV2IdentityWarnings(OWNER);

    expect(warnings).toHaveLength(V2_IDENTITY_WARNING_LIMIT);
    expect(warnings[0].peerUserUuid).toBe(peer(2));
    expect(warnings[warnings.length - 1].peerUserUuid).toBe(
      peer(V2_IDENTITY_WARNING_LIMIT + 1),
    );
  });

  it("drains one owner without touching another", () => {
    recordV2IdentityWarning(OWNER, info("rebind"));
    recordV2IdentityWarning(OTHER_OWNER, info("rebind", OTHER_SENDER, OTHER_DEVICE));

    expect(drainV2IdentityWarnings(OWNER)).toEqual([
      { peerUserUuid: SENDER, senderDeviceUuid: DEVICE, kind: "rebind" },
    ]);
    expect(drainV2IdentityWarnings(OWNER)).toEqual([]);
    expect(drainV2IdentityWarnings(OTHER_OWNER)).toEqual([
      { peerUserUuid: OTHER_SENDER, senderDeviceUuid: OTHER_DEVICE, kind: "rebind" },
    ]);
  });

  it("clears every owner", () => {
    recordV2IdentityWarning(OWNER, info("rebind"));
    recordV2IdentityWarning(OTHER_OWNER, info("rebind", OTHER_SENDER, OTHER_DEVICE));

    clearV2IdentityWarnings();

    expect(drainV2IdentityWarnings(OWNER)).toEqual([]);
    expect(drainV2IdentityWarnings(OTHER_OWNER)).toEqual([]);
  });

  it("notifies subscribers only about new rebind records", () => {
    const listener = vi.fn<(warning: V2IdentityWarning) => void>();
    const unsubscribe = subscribeV2IdentityWarnings(LISTENER_OWNER, listener);

    recordV2IdentityWarning(LISTENER_OWNER, info("bound"));
    recordV2IdentityWarning(LISTENER_OWNER, info("firstContact"));
    recordV2IdentityWarning(LISTENER_OWNER, info("rebind"));
    recordV2IdentityWarning(LISTENER_OWNER, info("rebind"));
    recordV2IdentityWarning(LISTENER_OWNER, info("rebind", OTHER_SENDER));

    expect(listener).toHaveBeenCalledTimes(2);
    expect(listener).toHaveBeenNthCalledWith(1, {
      peerUserUuid: SENDER,
      senderDeviceUuid: DEVICE,
      kind: "rebind",
    });
    expect(listener).toHaveBeenNthCalledWith(2, {
      peerUserUuid: OTHER_SENDER,
      senderDeviceUuid: DEVICE,
      kind: "rebind",
    });

    unsubscribe();
  });

  it("isolates a throwing listener from the others", () => {
    const throwing = vi.fn<(warning: V2IdentityWarning) => void>(() => {
      throw new Error("subscriber exploded");
    });
    const healthy = vi.fn<(warning: V2IdentityWarning) => void>();
    const unsubscribeThrowing = subscribeV2IdentityWarnings(THROWING_OWNER, throwing);
    const unsubscribeHealthy = subscribeV2IdentityWarnings(THROWING_OWNER, healthy);

    expect(() => recordV2IdentityWarning(THROWING_OWNER, info("rebind"))).not.toThrow();

    expect(throwing).toHaveBeenCalledTimes(1);
    expect(healthy).toHaveBeenCalledTimes(1);

    unsubscribeThrowing();
    unsubscribeHealthy();
  });

  it("stops delivery on unsubscribe and tolerates a repeated call", () => {
    const listener = vi.fn<(warning: V2IdentityWarning) => void>();
    const unsubscribe = subscribeV2IdentityWarnings(UNSUBSCRIBE_OWNER, listener);

    unsubscribe();
    unsubscribe();
    recordV2IdentityWarning(UNSUBSCRIBE_OWNER, info("rebind"));

    expect(listener).not.toHaveBeenCalled();
  });

  it("treats a blank owner as a no-op subscription and record", () => {
    const listener = vi.fn<(warning: V2IdentityWarning) => void>();
    const unsubscribe = subscribeV2IdentityWarnings("   ", listener);

    expect(() => unsubscribe()).not.toThrow();
    recordV2IdentityWarning("   ", info("rebind"));
    recordV2IdentityWarning(OWNER, info("rebind"));

    expect(listener).not.toHaveBeenCalled();
    expect(drainV2IdentityWarnings(OWNER)).toEqual([
      { peerUserUuid: SENDER, senderDeviceUuid: DEVICE, kind: "rebind" },
    ]);
  });

  it("ignores a record with a blank peer or device", () => {
    recordV2IdentityWarning(OWNER, info("rebind", "   ", DEVICE));
    recordV2IdentityWarning(OWNER, info("rebind", SENDER, "   "));

    expect(drainV2IdentityWarnings(OWNER)).toEqual([]);
  });

  it("normalizes the owner and the ids for the key and the stored record", () => {
    recordV2IdentityWarning(` ${OWNER.toUpperCase()} `, {
      verdict: "rebind",
      userUuid: ` ${SENDER.toUpperCase()} `,
      deviceUuid: ` ${DEVICE.toUpperCase()} `,
    });
    recordV2IdentityWarning(OWNER, info("rebind", SENDER, DEVICE));

    expect(drainV2IdentityWarnings(OWNER.toUpperCase())).toEqual([
      { peerUserUuid: SENDER, senderDeviceUuid: DEVICE, kind: "rebind" },
    ]);
  });
});

describe("identityWarningText", () => {
  it("renders the exact first-contact text", () => {
    expect(identityWarningText("firstContact", "Аня")).toBe(
      "Ключ шифрования E2E Аня получен впервые. Сверьте код проверки шифрования по другому каналу.",
    );
  });

  it("renders the exact rebind text", () => {
    expect(identityWarningText("rebind", "Аня")).toBe(
      "Ключ шифрования E2E Аня изменился. Проверьте код, прежде чем доверять этому чату.",
    );
  });

  it("falls back to собеседника for a blank display name", () => {
    const firstContact = identityWarningText("firstContact", "   ");
    const rebind = identityWarningText("rebind", "");

    expect(firstContact).toBe(
      "Ключ шифрования E2E собеседника получен впервые. Сверьте код проверки шифрования по другому каналу.",
    );
    expect(rebind).toBe(
      "Ключ шифрования E2E собеседника изменился. Проверьте код, прежде чем доверять этому чату.",
    );
  });

  it("keeps both texts free of the em dash", () => {
    expect(identityWarningText("firstContact", "Аня")).not.toContain("\u2014");
    expect(identityWarningText("rebind", "Аня")).not.toContain("\u2014");
  });
});
