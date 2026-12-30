import { describe, expect, it } from "vitest";

import {
  getV2DeviceBundle,
  getV2RecoveryEnvelope,
  type V2RecoveryFetch,
} from "./v2_recovery_api";

const ENVELOPE: Record<string, unknown> = {
  version: 2,
  recoveryRequestId: "recovery-request-1",
  userUuid: "owner-1",
  targetDeviceUuid: "device-1",
  sourceDeviceUuid: "source-device-1",
};

const CREATED_AT = "2026-12-06T10:20:29.999Z";
const EXPIRES_AT = "2026-12-06T10:20:30.999Z";
const EXPIRES_AT_UNIX_SECONDS = Date.UTC(2026, 11, 6, 10, 20, 30) / 1000;

const BUNDLE: Record<string, unknown> = {
  bundleRevision: 2,
  deviceKeyId: "source-device-key",
  deviceUuid: "source-device-1",
  keyEpochId: "epoch-1",
  userUuid: "owner-1",
  version: 2,
};

const ENVELOPE_BODY: Record<string, unknown> = {
  envelope: ENVELOPE,
  sourceDeviceUuid: "source-device-1",
  recoveryRequestId: "recovery-request-1",
  createdAt: CREATED_AT,
  expiresAt: EXPIRES_AT,
  trustedDeviceApprovalToken: "approval-token-1",
};

type RecordedCall = Readonly<{ path: string; init?: RequestInit }>;

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function recordingFetch(
  respond: (path: string, init?: RequestInit) => Response | Promise<Response>,
): { fetchImpl: V2RecoveryFetch; calls: RecordedCall[] } {
  const calls: RecordedCall[] = [];
  const fetchImpl: V2RecoveryFetch = async (path, init) => {
    calls.push({ path, init });
    return respond(path, init);
  };
  return { fetchImpl, calls };
}

describe("getV2RecoveryEnvelope", () => {
  it("requests the exact trimmed and encoded recover-key path and parses the envelope", async () => {
    const { fetchImpl, calls } = recordingFetch(() => jsonResponse(ENVELOPE_BODY));

    await expect(
      getV2RecoveryEnvelope({ keyEpochId: "  epoch/1  ", deviceUuid: "  device/1  " }, fetchImpl),
    ).resolves.toEqual({
      ok: true,
      found: true,
      envelope: ENVELOPE,
      sourceDeviceUuid: "source-device-1",
      recoveryRequestId: "recovery-request-1",
      createdAt: CREATED_AT,
      expiresAt: EXPIRES_AT,
      expiresAtUnixSeconds: EXPIRES_AT_UNIX_SECONDS,
    });

    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe(
      "/api/messaging/e2e/epochs/epoch%2F1/devices/device%2F1/recover-key",
    );
    expect(calls[0]?.init).toEqual({ method: "GET" });
  });

  it("does not require the optional trustedDeviceApprovalToken", async () => {
    const withoutToken: Record<string, unknown> = { ...ENVELOPE_BODY };
    delete withoutToken.trustedDeviceApprovalToken;
    const { fetchImpl } = recordingFetch(() => jsonResponse(withoutToken));

    await expect(
      getV2RecoveryEnvelope({ keyEpochId: "epoch-1", deviceUuid: "device-1" }, fetchImpl),
    ).resolves.toEqual({
      ok: true,
      found: true,
      envelope: ENVELOPE,
      sourceDeviceUuid: "source-device-1",
      recoveryRequestId: "recovery-request-1",
      createdAt: CREATED_AT,
      expiresAt: EXPIRES_AT,
      expiresAtUnixSeconds: EXPIRES_AT_UNIX_SECONDS,
    });
  });

  it("reports a 404 as found: false without reading a body", async () => {
    const { fetchImpl } = recordingFetch(() => new Response(null, { status: 404 }));

    await expect(
      getV2RecoveryEnvelope({ keyEpochId: "epoch-1", deviceUuid: "device-1" }, fetchImpl),
    ).resolves.toEqual({ ok: true, found: false });
  });

  it("maps a non-2xx response code", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ code: "messaging.e2e.forbidden" }, 403),
    );

    await expect(
      getV2RecoveryEnvelope({ keyEpochId: "epoch-1", deviceUuid: "device-1" }, fetchImpl),
    ).resolves.toEqual({ ok: false, status: 403, code: "messaging.e2e.forbidden" });
  });

  it("maps a PascalCase code from a 500 response", async () => {
    const { fetchImpl } = recordingFetch(() => jsonResponse({ Code: "internal" }, 500));

    await expect(
      getV2RecoveryEnvelope({ keyEpochId: "epoch-1", deviceUuid: "device-1" }, fetchImpl),
    ).resolves.toEqual({ ok: false, status: 500, code: "internal" });
  });

  it("returns a null code for an error without a JSON body", async () => {
    const { fetchImpl } = recordingFetch(() => new Response(null, { status: 502 }));

    await expect(
      getV2RecoveryEnvelope({ keyEpochId: "epoch-1", deviceUuid: "device-1" }, fetchImpl),
    ).resolves.toEqual({ ok: false, status: 502, code: null });
  });

  it("maps a non-JSON success body to malformed", async () => {
    const { fetchImpl } = recordingFetch(() => new Response("{", { status: 200 }));

    await expect(
      getV2RecoveryEnvelope({ keyEpochId: "epoch-1", deviceUuid: "device-1" }, fetchImpl),
    ).resolves.toEqual({ ok: false, status: 200, code: "malformed" });
  });

  it.each([
    ["null body", null],
    ["array body", []],
    ["string body", "envelope"],
    ["missing envelope", { ...ENVELOPE_BODY, envelope: undefined }],
    ["null envelope", { ...ENVELOPE_BODY, envelope: null }],
    ["array envelope", { ...ENVELOPE_BODY, envelope: [] }],
    ["string envelope", { ...ENVELOPE_BODY, envelope: "opaque" }],
    ["missing sourceDeviceUuid", { ...ENVELOPE_BODY, sourceDeviceUuid: undefined }],
    ["blank sourceDeviceUuid", { ...ENVELOPE_BODY, sourceDeviceUuid: "   " }],
    ["non-string sourceDeviceUuid", { ...ENVELOPE_BODY, sourceDeviceUuid: 7 }],
    ["blank recoveryRequestId", { ...ENVELOPE_BODY, recoveryRequestId: "" }],
    ["non-string recoveryRequestId", { ...ENVELOPE_BODY, recoveryRequestId: null }],
    ["blank createdAt", { ...ENVELOPE_BODY, createdAt: " \t" }],
    ["non-string createdAt", { ...ENVELOPE_BODY, createdAt: 42 }],
    ["blank expiresAt", { ...ENVELOPE_BODY, expiresAt: "" }],
    ["unparsable expiresAt", { ...ENVELOPE_BODY, expiresAt: "not-a-date" }],
    ["non-string expiresAt", { ...ENVELOPE_BODY, expiresAt: 1_796_552_430 }],
  ])("maps a malformed body to malformed: %s", async (_label, body) => {
    const { fetchImpl } = recordingFetch(() => jsonResponse(body));

    await expect(
      getV2RecoveryEnvelope({ keyEpochId: "epoch-1", deviceUuid: "device-1" }, fetchImpl),
    ).resolves.toEqual({ ok: false, status: 200, code: "malformed" });
  });

  it("propagates a transport error", async () => {
    const fetchImpl: V2RecoveryFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(
      getV2RecoveryEnvelope({ keyEpochId: "epoch-1", deviceUuid: "device-1" }, fetchImpl),
    ).rejects.toThrow("network down");
  });
});

describe("getV2DeviceBundle", () => {
  it("requests the exact trimmed and encoded device path and parses the active bundle", async () => {
    const { fetchImpl, calls } = recordingFetch(() =>
      jsonResponse({ status: "active", bundle: BUNDLE }),
    );

    await expect(
      getV2DeviceBundle({ keyEpochId: "  epoch/1  ", deviceUuid: "  device/1  " }, fetchImpl),
    ).resolves.toEqual({
      ok: true,
      found: true,
      status: "active",
      bundle: BUNDLE,
    });

    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe("/api/messaging/e2e/epochs/epoch%2F1/devices/device%2F1");
    expect(calls[0]?.init).toEqual({ method: "GET" });
  });

  it.each(["pending", "active", "revoked"] as const)(
    "accepts the %s lifecycle status",
    async (status) => {
      const { fetchImpl } = recordingFetch(() => jsonResponse({ status, bundle: BUNDLE }));

      await expect(
        getV2DeviceBundle({ keyEpochId: "epoch-1", deviceUuid: "device-1" }, fetchImpl),
      ).resolves.toEqual({ ok: true, found: true, status, bundle: BUNDLE });
    },
  );

  it("reports a 404 as found: false without reading a body", async () => {
    const { fetchImpl } = recordingFetch(() => new Response(null, { status: 404 }));

    await expect(
      getV2DeviceBundle({ keyEpochId: "epoch-1", deviceUuid: "device-1" }, fetchImpl),
    ).resolves.toEqual({ ok: true, found: false });
  });

  it("maps a non-2xx response code", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ code: "messaging.e2e.devices.not_found" }, 403),
    );

    await expect(
      getV2DeviceBundle({ keyEpochId: "epoch-1", deviceUuid: "device-1" }, fetchImpl),
    ).resolves.toEqual({ ok: false, status: 403, code: "messaging.e2e.devices.not_found" });
  });

  it("returns a null code for an error without a JSON body", async () => {
    const { fetchImpl } = recordingFetch(() => new Response(null, { status: 503 }));

    await expect(
      getV2DeviceBundle({ keyEpochId: "epoch-1", deviceUuid: "device-1" }, fetchImpl),
    ).resolves.toEqual({ ok: false, status: 503, code: null });
  });

  it("maps a non-JSON success body to malformed", async () => {
    const { fetchImpl } = recordingFetch(() => new Response("{", { status: 200 }));

    await expect(
      getV2DeviceBundle({ keyEpochId: "epoch-1", deviceUuid: "device-1" }, fetchImpl),
    ).resolves.toEqual({ ok: false, status: 200, code: "malformed" });
  });

  it.each([
    ["null body", null],
    ["array body", []],
    ["missing status", { bundle: BUNDLE }],
    ["unknown status", { status: "deleted", bundle: BUNDLE }],
    ["null status", { status: null, bundle: BUNDLE }],
    ["non-string status", { status: 1, bundle: BUNDLE }],
    ["missing bundle", { status: "active" }],
    ["null bundle", { status: "active", bundle: null }],
    ["array bundle", { status: "active", bundle: [BUNDLE] }],
    ["string bundle", { status: "active", bundle: "bundle" }],
  ])("maps a malformed body to malformed: %s", async (_label, body) => {
    const { fetchImpl } = recordingFetch(() => jsonResponse(body));

    await expect(
      getV2DeviceBundle({ keyEpochId: "epoch-1", deviceUuid: "device-1" }, fetchImpl),
    ).resolves.toEqual({ ok: false, status: 200, code: "malformed" });
  });

  it("propagates a transport error", async () => {
    const fetchImpl: V2RecoveryFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(
      getV2DeviceBundle({ keyEpochId: "epoch-1", deviceUuid: "device-1" }, fetchImpl),
    ).rejects.toThrow("network down");
  });
});
