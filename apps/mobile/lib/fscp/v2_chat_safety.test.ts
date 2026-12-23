import { describe, expect, it, vi, type Mock } from "vitest";

import type { MsgMessageDto } from "@flora/client-core/contracts";

import {
  createV2ChatSafetyController,
  selectPeerSafetyWire,
} from "./v2_chat_safety";
import type {
  V2SafetyServiceOutcome,
  V2SafetyVerifyOutcome,
} from "./v2_safety_service";
import type { V2SafetyService, V2SafetyViewState } from "./v2_safety_ui";

const CONVERSATION = "f0e1d2c3-b4a5-4968-8778-695a4b3c2d1e";
const PEER_WIRE = "fscp2:peer-wire-envelope";
const OTHER_PEER_WIRE = "fscp2:other-peer-wire-envelope";

/** `SHA-512` rendered as 128 lowercase hex characters. */
const SAFETY_NUMBER = "0123456789abcdef".repeat(8);

/** The canonical rendering: sixteen groups of eight characters joined by one space. */
const EXPECTED_GROUPS = groupsOf(SAFETY_NUMBER);

/** Sixteen groups of eight characters joined by one space, built independently of the module. */
function groupsOf(hex: string): string {
  return Array.from({ length: 16 }, (_, index) => hex.slice(index * 8, index * 8 + 8)).join(" ");
}

type MessageRow = Pick<MsgMessageDto, "isFromMe" | "encryptedPayload">;

function inbound(encryptedPayload: string): MessageRow {
  return { isFromMe: false, encryptedPayload };
}

function outbound(encryptedPayload: string): MessageRow {
  return { isFromMe: true, encryptedPayload };
}

type DerivedOutcome = Extract<V2SafetyServiceOutcome, { kind: "derived" }>;

const DERIVED_NEW: DerivedOutcome = {
  kind: "derived",
  safetyNumber: SAFETY_NUMBER,
  status: "new",
  verified: false,
  keyChanged: false,
};

const DERIVED_VERIFIED: DerivedOutcome = {
  kind: "derived",
  safetyNumber: SAFETY_NUMBER,
  status: "unchanged",
  verified: true,
  keyChanged: false,
};

const VERIFIED_OUTCOME: V2SafetyVerifyOutcome = {
  kind: "verified",
  state: {
    safetyNumber: SAFETY_NUMBER,
    first: {
      userUuid: "11111111-1111-4111-8111-111111111111",
      keyEpochId: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
      ed25519PublicKeyBase64Url: "ed25519-first-public-key",
      mlDsa65PublicKeyBase64Url: "ml-dsa-65-first-public-key",
    },
    second: {
      userUuid: "22222222-2222-4222-8222-222222222222",
      keyEpochId: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
      ed25519PublicKeyBase64Url: "ed25519-second-public-key",
      mlDsa65PublicKeyBase64Url: "ml-dsa-65-second-public-key",
    },
    verified: true,
  },
};

type DeriveMock = Mock<V2SafetyService["derive"]>;
type MarkVerifiedMock = Mock<V2SafetyService["markVerified"]>;

type FakeService = Readonly<{
  service: V2SafetyService;
  derive: DeriveMock;
  markVerified: MarkVerifiedMock;
}>;

/** A service seam that records both calls; each one answers with the given implementation. */
function fakeService(
  options: Readonly<{
    derive?: V2SafetyService["derive"];
    markVerified?: V2SafetyService["markVerified"];
  }> = {},
): FakeService {
  const derive: DeriveMock = vi.fn<V2SafetyService["derive"]>(
    options.derive ?? (async () => DERIVED_NEW),
  );
  const markVerified: MarkVerifiedMock = vi.fn<V2SafetyService["markVerified"]>(
    options.markVerified ?? (async () => ({ kind: "unavailable", reason: "params" })),
  );
  return { service: { derive, markVerified }, derive, markVerified };
}

type PeerWireReader = Mock<() => string | null>;

function controllerWith(
  fake: FakeService,
  options: Readonly<{
    conversationUuid?: string;
    peerWire?: PeerWireReader;
  }> = {},
): Readonly<{
  controller: ReturnType<typeof createV2ChatSafetyController>;
  peerWire: PeerWireReader;
}> {
  const peerWire = options.peerWire ?? vi.fn<() => string | null>(() => PEER_WIRE);
  const controller = createV2ChatSafetyController({
    service: fake.service,
    conversationUuid: options.conversationUuid ?? CONVERSATION,
    peerWire,
  });
  return { controller, peerWire };
}

describe("selectPeerSafetyWire", () => {
  it("picks the newest inbound wire and skips newer own sends", () => {
    const messages = [
      inbound(PEER_WIRE),
      outbound("fscp2:older-outbound"),
      inbound(OTHER_PEER_WIRE),
      outbound("fscp2:newest-outbound"),
    ];

    expect(selectPeerSafetyWire(messages)).toBe(OTHER_PEER_WIRE);
  });

  it("skips outgoing rows even when one is the newest", () => {
    const messages = [inbound(PEER_WIRE), outbound(OTHER_PEER_WIRE)];

    expect(selectPeerSafetyWire(messages)).toBe(PEER_WIRE);
  });

  it("skips blank, legacy and garbage payloads", () => {
    const messages = [
      inbound(PEER_WIRE),
      inbound(""),
      inbound("   "),
      inbound("fscp1:legacy-wire"),
      inbound("FSCP2:upper-case-prefix"),
      inbound("fscp2"),
      inbound("plain text"),
    ];

    expect(selectPeerSafetyWire(messages)).toBe(PEER_WIRE);
  });

  it("answers null when the thread has no usable inbound wire", () => {
    expect(selectPeerSafetyWire([])).toBeNull();
    expect(selectPeerSafetyWire([outbound(PEER_WIRE), outbound(OTHER_PEER_WIRE)])).toBeNull();
    expect(selectPeerSafetyWire([inbound(""), inbound("fscp1:legacy-wire")])).toBeNull();
  });

  it("trims the selected payload", () => {
    expect(selectPeerSafetyWire([inbound(`  \n${PEER_WIRE}\t `)])).toBe(PEER_WIRE);
  });
});

describe("createV2ChatSafetyController open", () => {
  it("derives with the exact trimmed params and returns the ready state", async () => {
    const fake = fakeService();
    const { controller, peerWire } = controllerWith(fake, {
      conversationUuid: `  ${CONVERSATION}\t`,
      peerWire: vi.fn<() => string | null>(() => `\n${PEER_WIRE}  `),
    });

    const state = await controller.open();

    expect(peerWire).toHaveBeenCalledTimes(1);
    expect(fake.derive).toHaveBeenCalledTimes(1);
    expect(fake.derive).toHaveBeenCalledWith({
      conversationUuid: CONVERSATION,
      peerWire: PEER_WIRE,
    });
    expect(state).toEqual({
      kind: "ready",
      safetyNumber: SAFETY_NUMBER,
      groups: EXPECTED_GROUPS,
      status: "new",
      verified: false,
      keyChanged: false,
    } satisfies V2SafetyViewState);
  });

  it("answers params for a blank conversation without a service call", async () => {
    const fake = fakeService();
    const { controller } = controllerWith(fake, { conversationUuid: " \t\n " });

    const state = await controller.open();

    expect(state).toEqual({ kind: "unavailable", reason: "params" });
    expect(fake.derive).not.toHaveBeenCalled();
  });

  it("answers params for a blank or missing wire without a service call", async () => {
    const readers: readonly (readonly [string, Mock<() => string | null>])[] = [
      ["blank wire", vi.fn<() => string | null>(() => "   ")],
      ["null wire", vi.fn<() => string | null>(() => null)],
    ];

    for (const [label, reader] of readers) {
      const fake = fakeService();
      const { controller } = controllerWith(fake, { peerWire: reader });

      const state = await controller.open();

      expect(state, label).toEqual({ kind: "unavailable", reason: "params" });
      expect(fake.derive, label).not.toHaveBeenCalled();
    }
  });

  it("re-reads the peer wire on every open", async () => {
    const fake = fakeService();
    let wire: string | null = PEER_WIRE;
    const { controller } = controllerWith(fake, {
      peerWire: vi.fn<() => string | null>(() => wire),
    });

    await controller.open();
    wire = OTHER_PEER_WIRE;
    await controller.open();

    expect(fake.derive).toHaveBeenNthCalledWith(1, {
      conversationUuid: CONVERSATION,
      peerWire: PEER_WIRE,
    });
    expect(fake.derive).toHaveBeenNthCalledWith(2, {
      conversationUuid: CONVERSATION,
      peerWire: OTHER_PEER_WIRE,
    });
  });

  it("folds a thrown derive into error through the loader", async () => {
    const fake = fakeService({
      derive: async () => {
        throw new Error("host unavailable");
      },
    });
    const { controller } = controllerWith(fake);

    await expect(controller.open()).resolves.toEqual({ kind: "error" });
  });
});

describe("createV2ChatSafetyController verify", () => {
  it("re-derives after a verified mark and returns the fresh derived state", async () => {
    const fake = fakeService({
      derive: async () => DERIVED_VERIFIED,
      markVerified: async () => VERIFIED_OUTCOME,
    });
    const { controller } = controllerWith(fake, {
      conversationUuid: ` ${CONVERSATION}\n`,
      peerWire: vi.fn<() => string | null>(() => ` ${PEER_WIRE} `),
    });

    await controller.open();
    const state = await controller.verify();

    expect(fake.markVerified).toHaveBeenCalledTimes(1);
    expect(fake.markVerified).toHaveBeenCalledWith(CONVERSATION);
    expect(fake.derive).toHaveBeenCalledTimes(2);
    expect(fake.derive).toHaveBeenLastCalledWith({
      conversationUuid: CONVERSATION,
      peerWire: PEER_WIRE,
    });
    expect(state).toEqual({
      kind: "ready",
      safetyNumber: SAFETY_NUMBER,
      groups: EXPECTED_GROUPS,
      status: "unchanged",
      verified: true,
      keyChanged: false,
    } satisfies V2SafetyViewState);
  });

  it("answers params for a blank conversation without calling the service", async () => {
    const fake = fakeService();
    const { controller } = controllerWith(fake, { conversationUuid: " \t\n " });

    const state = await controller.verify();

    expect(state).toEqual({ kind: "unavailable", reason: "params" });
    expect(fake.markVerified).not.toHaveBeenCalled();
    expect(fake.derive).not.toHaveBeenCalled();
  });

  it("keeps the params guard of the mark", async () => {
    const fake = fakeService({
      markVerified: async () => ({ kind: "unavailable", reason: "params" }),
    });
    const { controller } = controllerWith(fake);

    const state = await controller.verify();

    expect(state).toEqual({ kind: "unavailable", reason: "params" });
    expect(fake.derive).not.toHaveBeenCalled();
  });

  it("folds the no-state guard into error", async () => {
    const fake = fakeService({
      markVerified: async () => ({ kind: "unavailable", reason: "no-state" }),
    });
    const { controller } = controllerWith(fake);

    const state = await controller.verify();

    expect(state).toEqual({ kind: "error" });
    expect(fake.derive).not.toHaveBeenCalled();
  });

  it("folds a rejected mark into error through the loader", async () => {
    const fake = fakeService({
      markVerified: async () => {
        throw new Error("storage unavailable");
      },
    });
    const { controller } = controllerWith(fake);

    await expect(controller.verify()).resolves.toEqual({ kind: "error" });
    expect(fake.derive).not.toHaveBeenCalled();
  });
});
