import { describe, expect, it, vi, type Mock } from "vitest";

import type { V2SafetyServiceOutcome, V2SafetyVerifyOutcome } from "./v2_safety_service";
import {
  formatV2SafetyNumber,
  loadV2SafetyNumber,
  V2_SAFETY_TITLE,
  V2_SAFETY_VERIFY_LABEL,
  v2SafetyStatusText,
  verifyV2SafetyNumber,
  type V2SafetyService,
  type V2SafetyViewState,
} from "./v2_safety_ui";

const CONVERSATION = "f0e1d2c3-b4a5-4968-8778-695a4b3c2d1e";
const PEER_WIRE = "fscp2:peer-wire-envelope";

/** `SHA-512` rendered as 128 lowercase hex characters. */
const SAFETY_NUMBER = "0123456789abcdef".repeat(8);
const OTHER_SAFETY_NUMBER = "fedcba9876543210".repeat(8);

/** The canonical rendering: sixteen groups of eight characters joined by one space. */
const EXPECTED_GROUPS = groupsOf(SAFETY_NUMBER);
const OTHER_GROUPS = groupsOf(OTHER_SAFETY_NUMBER);

/** Sixteen groups of eight characters joined by one space, built independently of the module. */
function groupsOf(hex: string): string {
  return Array.from({ length: 16 }, (_, index) => hex.slice(index * 8, index * 8 + 8)).join(" ");
}

type DerivedOutcome = Extract<V2SafetyServiceOutcome, { kind: "derived" }>;

const DERIVED_NEW: DerivedOutcome = {
  kind: "derived",
  safetyNumber: SAFETY_NUMBER,
  status: "new",
  verified: false,
  keyChanged: false,
};

const DERIVED_CHANGED: DerivedOutcome = {
  kind: "derived",
  safetyNumber: OTHER_SAFETY_NUMBER,
  status: "changed",
  verified: false,
  keyChanged: true,
};

const VERIFIED_STATE = {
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
} as const;

const VERIFIED_OUTCOME: V2SafetyVerifyOutcome = { kind: "verified", state: VERIFIED_STATE };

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

const UNAVAILABLE_REASONS = ["params", "peer-identity", "own-identity"] as const;

describe("formatV2SafetyNumber", () => {
  it("renders 128 lowercase hex characters as sixteen groups of eight", () => {
    const formatted = formatV2SafetyNumber(SAFETY_NUMBER);

    expect(formatted).toBe(EXPECTED_GROUPS);
    const groups = formatted?.split(" ") ?? [];
    expect(groups).toHaveLength(16);
    expect(groups.every((group) => /^[0-9a-f]{8}$/.test(group))).toBe(true);
    expect(formatted).not.toContain("  ");
    expect(formatted).toHaveLength(16 * 8 + 15);
  });

  it("trims outer whitespace before grouping", () => {
    expect(formatV2SafetyNumber(`  \n${SAFETY_NUMBER}\t `)).toBe(EXPECTED_GROUPS);
  });

  it("rejects anything outside 128 lowercase hex characters", () => {
    const cases: readonly (readonly [string, string])[] = [
      ["empty", ""],
      ["whitespace only", " \t\n "],
      ["127 characters", SAFETY_NUMBER.slice(1)],
      ["129 characters", `${SAFETY_NUMBER}0`],
      ["uppercase hex", SAFETY_NUMBER.toUpperCase()],
      ["inner space", `${SAFETY_NUMBER.slice(0, 63)} ${SAFETY_NUMBER.slice(63)}`],
      ["inner dash", `${SAFETY_NUMBER.slice(0, 64)}-${SAFETY_NUMBER.slice(65)}`],
      ["non-hex letter", `${SAFETY_NUMBER.slice(0, 127)}g`],
      ["0x prefix", `0x${SAFETY_NUMBER.slice(2)}`],
    ];

    for (const [label, value] of cases) {
      expect(formatV2SafetyNumber(value), label).toBeNull();
    }
  });
});

describe("v2SafetyStatusText", () => {
  it("maps a new number to the compare-elsewhere line", () => {
    expect(v2SafetyStatusText("new", false)).toBe(
      "Код ещё не сверяли. Сверьте его по другому каналу.",
    );
    expect(v2SafetyStatusText("new", true)).toBe(
      "Код ещё не сверяли. Сверьте его по другому каналу.",
    );
  });

  it("maps an unchanged number by the verified flag", () => {
    expect(v2SafetyStatusText("unchanged", true)).toBe("Код проверен.");
    expect(v2SafetyStatusText("unchanged", false)).toBe("Код совпадает с сохранённым.");
  });

  it("maps a changed number to the device-change warning", () => {
    expect(v2SafetyStatusText("changed", false)).toBe(
      "Код изменился. Возможно, сменилось устройство собеседника.",
    );
    expect(v2SafetyStatusText("changed", true)).toBe(
      "Код изменился. Возможно, сменилось устройство собеседника.",
    );
  });
});

describe("safety-number copy", () => {
  it("exports the shared title and verify label", () => {
    expect(V2_SAFETY_TITLE).toBe("Проверка шифрования");
    expect(V2_SAFETY_VERIFY_LABEL).toBe("Отметить проверенным");
  });

  it("never uses an em dash in visible copy", () => {
    const visibleCopy = [
      V2_SAFETY_TITLE,
      V2_SAFETY_VERIFY_LABEL,
      v2SafetyStatusText("new", false),
      v2SafetyStatusText("unchanged", true),
      v2SafetyStatusText("unchanged", false),
      v2SafetyStatusText("changed", false),
    ];

    for (const copy of visibleCopy) {
      expect(copy).not.toContain("\u2014");
    }
  });
});

describe("loadV2SafetyNumber", () => {
  it("derives a new number with trimmed params and returns ready state", async () => {
    const { service, derive } = fakeService();

    const state = await loadV2SafetyNumber(service, {
      conversationUuid: `  ${CONVERSATION}\t`,
      peerWire: `\n${PEER_WIRE}  `,
    });

    expect(derive).toHaveBeenCalledTimes(1);
    expect(derive).toHaveBeenCalledWith({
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

  it("keeps the changed verdict and the key warning", async () => {
    const { service } = fakeService({ derive: async () => DERIVED_CHANGED });

    const state = await loadV2SafetyNumber(service, {
      conversationUuid: CONVERSATION,
      peerWire: PEER_WIRE,
    });

    expect(state).toEqual({
      kind: "ready",
      safetyNumber: OTHER_SAFETY_NUMBER,
      groups: OTHER_GROUPS,
      status: "changed",
      verified: false,
      keyChanged: true,
    } satisfies V2SafetyViewState);
  });

  it("answers params for blank input without a service call", async () => {
    const blanks: readonly Readonly<{
      label: string;
      params: Readonly<{ conversationUuid: string; peerWire: string }>;
    }>[] = [
      {
        label: "blank conversation",
        params: { conversationUuid: "   ", peerWire: PEER_WIRE },
      },
      {
        label: "blank wire",
        params: { conversationUuid: CONVERSATION, peerWire: "\t\n" },
      },
      {
        label: "both blank",
        params: { conversationUuid: "", peerWire: "" },
      },
    ];

    for (const testCase of blanks) {
      const { service, derive } = fakeService();

      const state = await loadV2SafetyNumber(service, testCase.params);

      expect(state, testCase.label).toEqual({ kind: "unavailable", reason: "params" });
      expect(derive, testCase.label).not.toHaveBeenCalled();
    }
  });

  it("passes every service guard reason through unchanged", async () => {
    for (const reason of UNAVAILABLE_REASONS) {
      const { service } = fakeService({
        derive: async () => ({ kind: "unavailable", reason }),
      });

      const state = await loadV2SafetyNumber(service, {
        conversationUuid: CONVERSATION,
        peerWire: PEER_WIRE,
      });

      expect(state).toEqual({ kind: "unavailable", reason });
    }
  });

  it("answers error when the service throws", async () => {
    const { service } = fakeService({
      derive: async () => {
        throw new Error("host unavailable");
      },
    });

    await expect(
      loadV2SafetyNumber(service, {
        conversationUuid: CONVERSATION,
        peerWire: PEER_WIRE,
      }),
    ).resolves.toEqual({ kind: "error" });
  });

  it("answers error for a non-Error rejection", async () => {
    const { service, derive } = fakeService();
    derive.mockImplementationOnce(() => Promise.reject("boom"));

    const state = await loadV2SafetyNumber(service, {
      conversationUuid: CONVERSATION,
      peerWire: PEER_WIRE,
    });

    expect(state).toEqual({ kind: "error" });
  });

  it("answers error when the derived number cannot be formatted", async () => {
    const unformattable: readonly (readonly [string, string])[] = [
      ["127 characters", SAFETY_NUMBER.slice(1)],
      ["uppercase hex", SAFETY_NUMBER.toUpperCase()],
    ];

    for (const [label, safetyNumber] of unformattable) {
      const { service } = fakeService({
        derive: async () => ({ ...DERIVED_NEW, safetyNumber }),
      });

      const state = await loadV2SafetyNumber(service, {
        conversationUuid: CONVERSATION,
        peerWire: PEER_WIRE,
      });

      expect(state, label).toEqual({ kind: "error" });
    }
  });
});

describe("verifyV2SafetyNumber", () => {
  it("marks the stored number verified with the trimmed conversation", async () => {
    const { service, markVerified } = fakeService({
      markVerified: async () => VERIFIED_OUTCOME,
    });

    const state = await verifyV2SafetyNumber(service, `  ${CONVERSATION}\n`);

    expect(state).toEqual({ kind: "verified" });
    expect(markVerified).toHaveBeenCalledTimes(1);
    expect(markVerified).toHaveBeenCalledWith(CONVERSATION);
  });

  it("passes the no-state guard through unchanged", async () => {
    const { service } = fakeService({
      markVerified: async () => ({ kind: "unavailable", reason: "no-state" }),
    });

    const state = await verifyV2SafetyNumber(service, CONVERSATION);

    expect(state).toEqual({ kind: "unavailable", reason: "no-state" });
  });

  it("passes a params guard from the service through unchanged", async () => {
    const { service } = fakeService({
      markVerified: async () => ({ kind: "unavailable", reason: "params" }),
    });

    const state = await verifyV2SafetyNumber(service, CONVERSATION);

    expect(state).toEqual({ kind: "unavailable", reason: "params" });
  });

  it("answers params for a blank conversation without a service call", async () => {
    const { service, markVerified } = fakeService();

    const state = await verifyV2SafetyNumber(service, " \t\n ");

    expect(state).toEqual({ kind: "unavailable", reason: "params" });
    expect(markVerified).not.toHaveBeenCalled();
  });

  it("answers error when the service throws", async () => {
    const { service } = fakeService({
      markVerified: async () => {
        throw new Error("storage unavailable");
      },
    });

    await expect(verifyV2SafetyNumber(service, CONVERSATION)).resolves.toEqual({
      kind: "error",
    });
  });

  it("answers error for a non-Error rejection", async () => {
    const { service, markVerified } = fakeService();
    markVerified.mockImplementationOnce(() => Promise.reject("boom"));

    const state = await verifyV2SafetyNumber(service, CONVERSATION);

    expect(state).toEqual({ kind: "error" });
  });
});
