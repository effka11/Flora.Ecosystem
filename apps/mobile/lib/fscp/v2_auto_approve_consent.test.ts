import { describe, expect, it } from "vitest";

import {
  postV2AutoApproveConsent,
  requestV2StepUpToken,
  type V2AutoApproveConsentFetch,
} from "./v2_auto_approve_consent";

type RecordedCall = Readonly<{ path: string; init?: RequestInit }>;

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function recordingFetch(
  respond: (path: string, init?: RequestInit) => Response | Promise<Response>,
): { fetchImpl: V2AutoApproveConsentFetch; calls: RecordedCall[] } {
  const calls: RecordedCall[] = [];
  const fetchImpl: V2AutoApproveConsentFetch = async (path, init) => {
    calls.push({ path, init });
    return respond(path, init);
  };
  return { fetchImpl, calls };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseBody(init: RequestInit | undefined): Record<string, unknown> {
  const parsed: unknown = JSON.parse(String(init?.body));
  if (!isRecord(parsed)) throw new Error("the request body is not a JSON object");
  return parsed;
}

describe("requestV2StepUpToken", () => {
  it("POSTs the password untouched and omits an absent two-factor code", async () => {
    const { fetchImpl, calls } = recordingFetch(() =>
      jsonResponse({ stepUpToken: "fs2s1.token", expiresInSeconds: 300 }),
    );

    await expect(requestV2StepUpToken("  pw with spaces  ", undefined, fetchImpl)).resolves.toEqual({
      ok: true,
      stepUpToken: "fs2s1.token",
      expiresInSeconds: 300,
    });

    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe("/api/auth/step-up");
    expect(calls[0]?.init?.method).toBe("POST");
    expect(new Headers(calls[0]?.init?.headers).get("Content-Type")).toBe("application/json");
    const body = parseBody(calls[0]?.init);
    expect(body).toEqual({ password: "  pw with spaces  " });
    expect(Object.keys(body)).toEqual(["password"]);
  });

  it("includes the two-factor code when provided and accepts PascalCase fields", async () => {
    const { fetchImpl, calls } = recordingFetch(() =>
      jsonResponse({ StepUpToken: "fs2s1.token", ExpiresInSeconds: 120 }),
    );

    await expect(requestV2StepUpToken("pw", "123456", fetchImpl)).resolves.toEqual({
      ok: true,
      stepUpToken: "fs2s1.token",
      expiresInSeconds: 120,
    });
    expect(parseBody(calls[0]?.init)).toEqual({ password: "pw", twoFactorCode: "123456" });
  });

  it.each([
    ["missing token", { expiresInSeconds: 300 }],
    ["blank token", { stepUpToken: " ", expiresInSeconds: 300 }],
    ["missing ttl", { stepUpToken: "fs2s1.token" }],
    ["non-numeric ttl", { stepUpToken: "fs2s1.token", expiresInSeconds: "300" }],
    ["zero ttl", { stepUpToken: "fs2s1.token", expiresInSeconds: 0 }],
    ["negative ttl", { stepUpToken: "fs2s1.token", expiresInSeconds: -5 }],
    ["array body", []],
  ])("maps a malformed success body to malformed: %s", async (_label, body) => {
    const { fetchImpl } = recordingFetch(() => jsonResponse(body));

    await expect(requestV2StepUpToken("pw", undefined, fetchImpl)).resolves.toEqual({
      ok: false,
      code: "malformed",
    });
  });

  it("maps a non-JSON success body to malformed", async () => {
    const { fetchImpl } = recordingFetch(() => new Response("{", { status: 200 }));

    await expect(requestV2StepUpToken("pw", undefined, fetchImpl)).resolves.toEqual({
      ok: false,
      code: "malformed",
    });
  });

  it.each([
    ["auth.step_up.two_factor_required", "two_factor_required"],
    ["auth.step_up.invalid_two_factor_code", "invalid_credentials"],
    ["auth.step_up.invalid_credentials", "invalid_credentials"],
    ["auth.step_up.invalid_request", "invalid_request"],
    ["auth.step_up.unavailable", "unavailable"],
    ["some.unknown.code", "unavailable"],
  ])("maps server code %s to %s", async (serverCode, expected) => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ error: "server message", code: serverCode }, 401),
    );

    await expect(requestV2StepUpToken("pw", undefined, fetchImpl)).resolves.toEqual({
      ok: false,
      code: expected,
      message: "server message",
    });
  });

  it("reads a PascalCase error code and tolerates a body without one", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ Code: "auth.step_up.invalid_request" }, 400),
    );
    await expect(requestV2StepUpToken("", undefined, fetchImpl)).resolves.toEqual({
      ok: false,
      code: "invalid_request",
    });

    const empty = recordingFetch(() => new Response(null, { status: 503 }));
    await expect(requestV2StepUpToken("pw", undefined, empty.fetchImpl)).resolves.toEqual({
      ok: false,
      code: "unavailable",
    });
  });

  it("maps a thrown fetch to network instead of rejecting", async () => {
    const fetchImpl: V2AutoApproveConsentFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(requestV2StepUpToken("pw", undefined, fetchImpl)).resolves.toEqual({
      ok: false,
      code: "network",
    });
  });
});

describe("postV2AutoApproveConsent", () => {
  const EXACT_PATH =
    "/api/messaging/e2e/epochs/epoch%2F1/devices/device%2F1/auto-approve-consent";

  it("POSTs the trimmed and encoded path with only the step-up token", async () => {
    const { fetchImpl, calls } = recordingFetch(() => new Response(null, { status: 204 }));

    await expect(
      postV2AutoApproveConsent(
        { keyEpochId: "  epoch/1  ", deviceUuid: "  device/1  ", stepUpToken: "fs2s1.token" },
        fetchImpl,
      ),
    ).resolves.toEqual({ ok: true });

    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe(EXACT_PATH);
    expect(calls[0]?.init?.method).toBe("POST");
    expect(new Headers(calls[0]?.init?.headers).get("Content-Type")).toBe("application/json");
    const body = parseBody(calls[0]?.init);
    expect(body).toEqual({ stepUpToken: "fs2s1.token" });
    expect(Object.keys(body)).toEqual(["stepUpToken"]);
  });

  it("maps a 403 refusal to its status and server code", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ code: "messaging.e2e.epochs.step_up_required" }, 403),
    );

    await expect(
      postV2AutoApproveConsent(
        { keyEpochId: "epoch-1", deviceUuid: "device-1", stepUpToken: "stale" },
        fetchImpl,
      ),
    ).resolves.toEqual({
      ok: false,
      status: 403,
      code: "messaging.e2e.epochs.step_up_required",
    });
  });

  it("reads a PascalCase code and returns a null code for a body without one", async () => {
    const pascal = recordingFetch(() => jsonResponse({ Code: "internal" }, 500));
    await expect(
      postV2AutoApproveConsent(
        { keyEpochId: "epoch-1", deviceUuid: "device-1", stepUpToken: "token" },
        pascal.fetchImpl,
      ),
    ).resolves.toEqual({ ok: false, status: 500, code: "internal" });

    const empty = recordingFetch(() => new Response(null, { status: 500 }));
    await expect(
      postV2AutoApproveConsent(
        { keyEpochId: "epoch-1", deviceUuid: "device-1", stepUpToken: "token" },
        empty.fetchImpl,
      ),
    ).resolves.toEqual({ ok: false, status: 500, code: null });
  });

  it("propagates a transport error like the other v2 host adapters", async () => {
    const fetchImpl: V2AutoApproveConsentFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(
      postV2AutoApproveConsent(
        { keyEpochId: "epoch-1", deviceUuid: "device-1", stepUpToken: "token" },
        fetchImpl,
      ),
    ).rejects.toThrow("network down");
  });
});
