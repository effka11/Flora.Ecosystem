import { describe, expect, it } from "vitest";

import type {
  FscpV2SafetyNumberDto,
  FscpV2SafetyNumberRequest,
} from "../../modules/flora_client_ffi/src/bridge";
import { FscpV2HostError, type FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";
import {
  createV2SafetyNumber,
  markV2SafetyVerified,
  type V2SafetyIdentity,
  type V2SafetyNumberParams,
  type V2SafetyVerifiedState,
} from "./v2_safety_number";

const CONVERSATION = "44444444-4444-4444-8444-444444444444";

const FIRST: V2SafetyIdentity = {
  userUuid: "11111111-1111-4111-8111-111111111111",
  keyEpochId: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
  ed25519PublicKeyBase64Url: "ed25519-first-public-key",
  mlDsa65PublicKeyBase64Url: "ml-dsa-65-first-public-key",
};

const SECOND: V2SafetyIdentity = {
  userUuid: "22222222-2222-4222-8222-222222222222",
  keyEpochId: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
  ed25519PublicKeyBase64Url: "ed25519-second-public-key",
  mlDsa65PublicKeyBase64Url: "ml-dsa-65-second-public-key",
};

const BASE_PARAMS: V2SafetyNumberParams = {
  conversationUuid: CONVERSATION,
  first: FIRST,
  second: SECOND,
};

/** `SHA-512` rendered as 128 lowercase hex characters. */
const SAFETY_NUMBER = "0123456789abcdef".repeat(8);
const OTHER_SAFETY_NUMBER = "fedcba9876543210".repeat(8);

const BLANK = "   ";

type FakeHost = Readonly<{
  host: Pick<FscpV2Host, "safetyNumber">;
  requests: FscpV2SafetyNumberRequest[];
}>;

function answeringHost(
  answer: (request: FscpV2SafetyNumberRequest) => Promise<FscpV2SafetyNumberDto>,
): FakeHost {
  const requests: FscpV2SafetyNumberRequest[] = [];
  const host: Pick<FscpV2Host, "safetyNumber"> = {
    safetyNumber: (request) => {
      requests.push(request);
      return answer(request);
    },
  };
  return { host, requests };
}

/** A host whose one answer serves every call; each call is recorded. */
function fixedHost(safetyNumber: string): FakeHost {
  return answeringHost(() => Promise.resolve({ requestId: 1, safetyNumber }));
}

/** A host whose number follows the given sequence; the last value repeats. */
function sequencedHost(safetyNumbers: readonly string[]): FakeHost {
  let calls = 0;
  return answeringHost(() => {
    const position = Math.min(calls, safetyNumbers.length - 1);
    calls += 1;
    return Promise.resolve({ requestId: calls, safetyNumber: safetyNumbers[position] });
  });
}

/** A host that throws instead of answering; the caller must see the failure unchanged. */
function failingHost(failure: Error): FakeHost {
  return answeringHost(() => Promise.reject(failure));
}

/** A host that must never be reached by the validation-only cases. */
function forbiddenHost(): FakeHost {
  return failingHost(new Error("the host must not be called for invalid params"));
}

/**
 * A host answer outside the bridge contract, for the malformed-result guard only. The cast is the
 * seam that hands the guard a value TypeScript would otherwise reject.
 */
function malformedAnswerHost(answer: unknown): FakeHost {
  return answeringHost(() => Promise.resolve(answer as FscpV2SafetyNumberDto));
}

function firstWith(overrides: Partial<V2SafetyIdentity>): V2SafetyIdentity {
  return { ...FIRST, ...overrides };
}

function secondWith(overrides: Partial<V2SafetyIdentity>): V2SafetyIdentity {
  return { ...SECOND, ...overrides };
}

function paramsWith(overrides: Partial<V2SafetyNumberParams> = {}): V2SafetyNumberParams {
  return { ...BASE_PARAMS, ...overrides };
}

function deepFreeze(value: unknown): void {
  if (typeof value !== "object" || value === null) {
    return;
  }
  for (const nested of Object.values(value as Record<string, unknown>)) {
    deepFreeze(nested);
  }
  Object.freeze(value);
}

/** Await a derivation that must fail as `FscpV2HostError` and return the error. */
async function captureMalformed(promise: Promise<unknown>): Promise<FscpV2HostError> {
  try {
    await promise;
  } catch (error) {
    expect(error).toBeInstanceOf(FscpV2HostError);
    if (error instanceof FscpV2HostError) {
      return error;
    }
    throw error;
  }
  throw new Error("the derivation resolved where FscpV2HostError was required");
}

const BLANK_FIELD_CASES: readonly Readonly<{ field: string; params: V2SafetyNumberParams }>[] = [
  { field: "conversationUuid", params: paramsWith({ conversationUuid: BLANK }) },
  { field: "first.userUuid", params: paramsWith({ first: firstWith({ userUuid: BLANK }) }) },
  { field: "first.keyEpochId", params: paramsWith({ first: firstWith({ keyEpochId: BLANK }) }) },
  {
    field: "first.ed25519PublicKeyBase64Url",
    params: paramsWith({ first: firstWith({ ed25519PublicKeyBase64Url: BLANK }) }),
  },
  {
    field: "first.mlDsa65PublicKeyBase64Url",
    params: paramsWith({ first: firstWith({ mlDsa65PublicKeyBase64Url: BLANK }) }),
  },
  { field: "second.userUuid", params: paramsWith({ second: secondWith({ userUuid: BLANK }) }) },
  { field: "second.keyEpochId", params: paramsWith({ second: secondWith({ keyEpochId: BLANK }) }) },
  {
    field: "second.ed25519PublicKeyBase64Url",
    params: paramsWith({ second: secondWith({ ed25519PublicKeyBase64Url: BLANK }) }),
  },
  {
    field: "second.mlDsa65PublicKeyBase64Url",
    params: paramsWith({ second: secondWith({ mlDsa65PublicKeyBase64Url: BLANK }) }),
  },
];

const MALFORMED_ANSWERS: readonly Readonly<{ label: string; answer: unknown }>[] = [
  { label: "127 hex", answer: { requestId: 1, safetyNumber: SAFETY_NUMBER.slice(1) } },
  { label: "129 hex", answer: { requestId: 1, safetyNumber: `${SAFETY_NUMBER}0` } },
  { label: "uppercase hex", answer: { requestId: 1, safetyNumber: SAFETY_NUMBER.toUpperCase() } },
  { label: "non-string", answer: { requestId: 1, safetyNumber: 42 } },
  { label: "missing field", answer: { requestId: 1 } },
];

describe("createV2SafetyNumber", () => {
  it("calls the host once with trimmed fields in caller order and reports a new number", async () => {
    const { host, requests } = fixedHost(SAFETY_NUMBER);
    const derive = createV2SafetyNumber(host).derive;
    const params: V2SafetyNumberParams = {
      conversationUuid: ` ${CONVERSATION} `,
      first: {
        userUuid: `  ${FIRST.userUuid}\t`,
        keyEpochId: `\n${FIRST.keyEpochId}  `,
        ed25519PublicKeyBase64Url: ` ${FIRST.ed25519PublicKeyBase64Url} `,
        mlDsa65PublicKeyBase64Url: `${FIRST.mlDsa65PublicKeyBase64Url}   `,
      },
      second: {
        userUuid: `\t${SECOND.userUuid} `,
        keyEpochId: ` ${SECOND.keyEpochId} `,
        ed25519PublicKeyBase64Url: `  ${SECOND.ed25519PublicKeyBase64Url}`,
        mlDsa65PublicKeyBase64Url: ` ${SECOND.mlDsa65PublicKeyBase64Url}  `,
      },
    };
    deepFreeze(params);

    const outcome = await derive(params);

    expect(requests).toHaveLength(1);
    expect(requests[0]).toEqual({
      conversationUuid: CONVERSATION,
      first: FIRST,
      second: SECOND,
    });
    expect(requests[0].first).toEqual(FIRST);
    expect(requests[0].first).not.toBe(params.first);
    expect(outcome.safetyNumber).toBe(SAFETY_NUMBER);
    expect(outcome.status).toBe("new");
    expect(outcome.verified).toBe(false);
    expect(outcome.keyChanged).toBe(false);
    expect(outcome.state).toEqual({
      safetyNumber: SAFETY_NUMBER,
      first: FIRST,
      second: SECOND,
      verified: false,
    });
    expect(Object.keys(outcome.state).sort()).toEqual([
      "first",
      "safetyNumber",
      "second",
      "verified",
    ]);
  });

  it("treats an explicit null previous state as a new number", async () => {
    const { host } = fixedHost(SAFETY_NUMBER);

    const outcome = await createV2SafetyNumber(host).derive(BASE_PARAMS, null);

    expect(outcome.status).toBe("new");
    expect(outcome.verified).toBe(false);
    expect(outcome.keyChanged).toBe(false);
  });

  it("keeps a verified state unchanged for the same identities and number", async () => {
    const { host } = fixedHost(SAFETY_NUMBER);
    const derive = createV2SafetyNumber(host).derive;
    const first = await derive(BASE_PARAMS);
    const previous = markV2SafetyVerified(first.state);
    deepFreeze(previous);

    const second = await derive(BASE_PARAMS, previous);

    expect(second.status).toBe("unchanged");
    expect(second.verified).toBe(true);
    expect(second.keyChanged).toBe(false);
    expect(second.safetyNumber).toBe(SAFETY_NUMBER);
    expect(second.state).toEqual(previous);
    expect(second.state).not.toBe(previous);
  });

  it("treats swapped participants with the same identities as unchanged", async () => {
    const { host } = fixedHost(SAFETY_NUMBER);
    const derive = createV2SafetyNumber(host).derive;
    const first = await derive(BASE_PARAMS);
    const previous = markV2SafetyVerified(first.state);

    const swapped = await derive(paramsWith({ first: SECOND, second: FIRST }), previous);

    expect(swapped.status).toBe("unchanged");
    expect(swapped.verified).toBe(true);
    expect(swapped.keyChanged).toBe(false);
    expect(swapped.state.first).toEqual(SECOND);
    expect(swapped.state.second).toEqual(FIRST);
  });

  it("reports an epoch change as changed with the key warning and a verified reset", async () => {
    const { host } = fixedHost(SAFETY_NUMBER);
    const derive = createV2SafetyNumber(host).derive;
    const first = await derive(BASE_PARAMS);
    const previous = markV2SafetyVerified(first.state);
    const rotated = secondWith({ keyEpochId: "cccccccc-cccc-4ccc-8ccc-cccccccccccc" });

    const outcome = await derive(paramsWith({ second: rotated }), previous);

    expect(outcome.status).toBe("changed");
    expect(outcome.keyChanged).toBe(true);
    expect(outcome.verified).toBe(false);
    expect(outcome.state.second).toEqual(rotated);
    expect(previous.verified).toBe(true);
  });

  it("reports a rotated signing key as changed with the key warning", async () => {
    const { host } = fixedHost(SAFETY_NUMBER);
    const derive = createV2SafetyNumber(host).derive;
    const first = await derive(BASE_PARAMS);
    const previous = markV2SafetyVerified(first.state);
    const rotatedIdentities = [
      secondWith({ ed25519PublicKeyBase64Url: "ed25519-second-rotated" }),
      secondWith({ mlDsa65PublicKeyBase64Url: "ml-dsa-65-second-rotated" }),
    ];

    for (const rotated of rotatedIdentities) {
      const outcome = await derive(paramsWith({ second: rotated }), previous);

      expect(outcome.status).toBe("changed");
      expect(outcome.keyChanged).toBe(true);
      expect(outcome.verified).toBe(false);
    }
  });

  it("reports a number-only change as changed without the key warning", async () => {
    const { host } = sequencedHost([SAFETY_NUMBER, OTHER_SAFETY_NUMBER]);
    const derive = createV2SafetyNumber(host).derive;
    const first = await derive(BASE_PARAMS);
    const previous = markV2SafetyVerified(first.state);

    const second = await derive(BASE_PARAMS, previous);

    expect(second.status).toBe("changed");
    expect(second.keyChanged).toBe(false);
    expect(second.verified).toBe(false);
    expect(second.safetyNumber).toBe(OTHER_SAFETY_NUMBER);
  });

  it("rejects a blank param before any host call, naming the field", async () => {
    expect(BLANK_FIELD_CASES).toHaveLength(9);

    for (const testCase of BLANK_FIELD_CASES) {
      const { host, requests } = forbiddenHost();
      const error = await captureMalformed(createV2SafetyNumber(host).derive(testCase.params));

      expect(error.message.startsWith("flora-client-ffi:")).toBe(true);
      expect(error.message).toContain(testCase.field);
      expect(requests).toHaveLength(0);
    }
  });

  it("rejects a malformed native answer after exactly one host call", async () => {
    for (const testCase of MALFORMED_ANSWERS) {
      const { host, requests } = malformedAnswerHost(testCase.answer);

      const error = await captureMalformed(createV2SafetyNumber(host).derive(BASE_PARAMS));

      expect(error.message.startsWith("flora-client-ffi:")).toBe(true);
      expect(error.message).toContain("128 lowercase hex");
      expect(requests).toHaveLength(1);
    }
  });

  it("propagates a host failure unchanged", async () => {
    const failure = new Error("kernel safety number unavailable");
    const { host, requests } = failingHost(failure);

    await expect(createV2SafetyNumber(host).derive(BASE_PARAMS)).rejects.toBe(failure);
    expect(requests).toHaveLength(1);
  });

  it("keeps two independent derivations separate", async () => {
    const { host, requests } = sequencedHost([SAFETY_NUMBER, OTHER_SAFETY_NUMBER]);
    const derive = createV2SafetyNumber(host).derive;

    const first = await derive(BASE_PARAMS);
    const second = await derive(BASE_PARAMS);

    expect(requests).toHaveLength(2);
    expect(first.state).not.toBe(second.state);
    expect(first.state.first).not.toBe(second.state.first);
    expect(first.state.safetyNumber).toBe(SAFETY_NUMBER);
    expect(second.state.safetyNumber).toBe(OTHER_SAFETY_NUMBER);
    expect(first.status).toBe("new");
    expect(second.status).toBe("new");
  });
});

describe("markV2SafetyVerified", () => {
  it("returns a verified copy and leaves the input untouched", () => {
    const state: V2SafetyVerifiedState = {
      safetyNumber: SAFETY_NUMBER,
      first: FIRST,
      second: SECOND,
      verified: false,
    };
    deepFreeze(state);

    const marked = markV2SafetyVerified(state);

    expect(marked).toEqual({ ...state, verified: true });
    expect(marked).not.toBe(state);
    expect(marked.first).toBe(FIRST);
    expect(marked.second).toBe(SECOND);
    expect(state.verified).toBe(false);
  });
});
