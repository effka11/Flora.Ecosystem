import { describe, expect, it } from "vitest";

import {
  getV2DeviceApprovalV2,
  getUserDevicesV2,
  listV2PendingDevicesV2,
  postV2ApproveDeviceV2,
  postV2RecoveryEnvelopeV2,
  type V2D2dSourceFetch,
} from "./v2_d2d_source_api";

const OWNER = "  owner/1  ";
const USER_DEVICES_PATH = "/api/messaging/e2e/users/owner%2F1/devices";
const PENDING_PATH = "/api/messaging/e2e/epochs/epoch%2F1/pending-devices";
const APPROVAL_READ_PATH = "/api/messaging/devices/device%2F1/approve";
const APPROVAL_POST_PATH = "/api/messaging/e2e/epochs/epoch%2F1/devices/Device%2F1/approve";
const RECOVER_POST_PATH = "/api/messaging/e2e/epochs/epoch%2F1/devices/device%2F1/recover-key";

const APPROVAL_RECORD = {
  approvingDeviceUuid: "approver-1",
  newDeviceKeyId: "device-key-1",
  newDeviceSigningEd25519PublicKeyBase64Url: "signing-ed25519",
  newDeviceSigningMlDsa65PublicKeyBase64Url: "signing-ml-dsa65",
  approvalSignatureBase64Url: "approval-ed25519",
  approvalMlDsa65SignatureBase64Url: "approval-ml-dsa65",
  approvedAt: "2026-12-17T10:00:00.000Z",
};

const ENVELOPE: Record<string, unknown> = {
  version: 2,
  recoveryRequestId: "recovery-1",
  targetDeviceUuid: "device-1",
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
): { fetchImpl: V2D2dSourceFetch; calls: RecordedCall[] } {
  const calls: RecordedCall[] = [];
  const fetchImpl: V2D2dSourceFetch = async (path, init) => {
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

describe("getUserDevicesV2", () => {
  it("GETs the exact trimmed and encoded owner devices path", async () => {
    const devices = [
      { deviceUuid: "device-1", deviceKeyId: "device-key-1" },
      { deviceUuid: "device-2", deviceKeyId: "device-key-2" },
    ];
    const { fetchImpl, calls } = recordingFetch(() =>
      jsonResponse({ primaryKeyEpochId: "epoch-1", devices }),
    );

    await expect(getUserDevicesV2(OWNER, fetchImpl)).resolves.toEqual({
      ok: true,
      primaryKeyEpochId: "epoch-1",
      devices,
    });
    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe(USER_DEVICES_PATH);
    expect(calls[0]?.init?.method).toBe("GET");
  });

  it("returns a null primary epoch", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ primaryKeyEpochId: null, devices: [] }),
    );

    await expect(getUserDevicesV2(OWNER, fetchImpl)).resolves.toEqual({
      ok: true,
      primaryKeyEpochId: null,
      devices: [],
    });
  });

  it("maps a non-2xx response code", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ code: "messaging.e2e.forbidden" }, 403),
    );

    await expect(getUserDevicesV2(OWNER, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 403,
      code: "messaging.e2e.forbidden",
    });
  });

  it("maps a malformed success body to malformed", async () => {
    const { fetchImpl } = recordingFetch(() => jsonResponse({ primaryKeyEpochId: "epoch-1" }));

    await expect(getUserDevicesV2(OWNER, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 200,
      code: "malformed",
    });
  });

  it("propagates a transport error", async () => {
    const fetchImpl: V2D2dSourceFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(getUserDevicesV2(OWNER, fetchImpl)).rejects.toThrow("network down");
  });
});

describe("listV2PendingDevicesV2", () => {
  it("GETs the exact trimmed and encoded pending path and parses the devices", async () => {
    const devices = [{ deviceUuid: "device-1", deviceKeyId: "device-key-1" }];
    const { fetchImpl, calls } = recordingFetch(() =>
      jsonResponse({ devices, autoApproveDeviceUuids: [] }),
    );

    await expect(listV2PendingDevicesV2("  epoch/1  ", fetchImpl)).resolves.toEqual({
      ok: true,
      devices,
      autoApproveDeviceUuids: [],
    });
    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe(PENDING_PATH);
    expect(calls[0]?.init?.method).toBe("GET");
  });

  it("defaults an absent autoApproveDeviceUuids to an empty list", async () => {
    const { fetchImpl } = recordingFetch(() => jsonResponse({ devices: [] }));

    await expect(listV2PendingDevicesV2("epoch/1", fetchImpl)).resolves.toEqual({
      ok: true,
      devices: [],
      autoApproveDeviceUuids: [],
    });
  });

  it("normalizes, lowercases and deduplicates autoApproveDeviceUuids", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({
        devices: [],
        autoApproveDeviceUuids: [
          " AAAAAAAA-BBBB-4CCC-8DDD-EEEEEEEEEEEE ",
          "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee",
          "11111111-2222-4333-8444-555555555555",
        ],
      }),
    );

    await expect(listV2PendingDevicesV2("epoch/1", fetchImpl)).resolves.toEqual({
      ok: true,
      devices: [],
      autoApproveDeviceUuids: [
        "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee",
        "11111111-2222-4333-8444-555555555555",
      ],
    });
  });

  it.each([
    ["a non-JSON body", () => new Response("{", { status: 200 })],
    ["a null body", () => jsonResponse(null)],
    ["an array body", () => jsonResponse([])],
    ["a missing devices field", () => jsonResponse({ autoApproveDeviceUuids: [] })],
    ["an unexpected top-level field", () => jsonResponse({ devices: [], extra: 1 })],
    ["a non-array devices field", () => jsonResponse({ devices: {} })],
    ["a non-object device entry", () => jsonResponse({ devices: ["device-1"] })],
    ["a missing deviceKeyId", () => jsonResponse({ devices: [{ deviceUuid: "device-1" }] })],
    [
      "an extra device field",
      () =>
        jsonResponse({
          devices: [{ deviceUuid: "device-1", deviceKeyId: "key-1", extra: true }],
        }),
    ],
    [
      "a blank deviceUuid",
      () => jsonResponse({ devices: [{ deviceUuid: " ", deviceKeyId: "key-1" }] }),
    ],
    [
      "a non-string deviceKeyId",
      () => jsonResponse({ devices: [{ deviceUuid: "device-1", deviceKeyId: 7 }] }),
    ],
    [
      "a non-array autoApproveDeviceUuids",
      () => jsonResponse({ devices: [], autoApproveDeviceUuids: "uuid" }),
    ],
    [
      "a null autoApproveDeviceUuids",
      () => jsonResponse({ devices: [], autoApproveDeviceUuids: null }),
    ],
    [
      "a non-string autoApprove entry",
      () => jsonResponse({ devices: [], autoApproveDeviceUuids: [7] }),
    ],
    [
      "a non-UUID autoApprove entry",
      () => jsonResponse({ devices: [], autoApproveDeviceUuids: ["not-a-uuid"] }),
    ],
    [
      "a blank autoApprove entry",
      () => jsonResponse({ devices: [], autoApproveDeviceUuids: ["   "] }),
    ],
  ])("maps a malformed success body to malformed: %s", async (_label, respond) => {
    const { fetchImpl } = recordingFetch(respond);

    await expect(listV2PendingDevicesV2("epoch/1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 200,
      code: "malformed",
    });
  });

  it("maps a non-2xx response code", async () => {
    const code = "messaging.e2e.epochs.not_found";
    const { fetchImpl } = recordingFetch(() => jsonResponse({ code }, 404));

    await expect(listV2PendingDevicesV2("epoch/1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 404,
      code,
    });
  });

  it("reads a PascalCase code and returns null when the error body carries none", async () => {
    const pascal = recordingFetch(() => jsonResponse({ Code: "internal" }, 500));
    await expect(listV2PendingDevicesV2("epoch/1", pascal.fetchImpl)).resolves.toEqual({
      ok: false,
      status: 500,
      code: "internal",
    });

    const empty = recordingFetch(() => new Response("<html>bad gateway</html>", { status: 502 }));
    await expect(listV2PendingDevicesV2("epoch/1", empty.fetchImpl)).resolves.toEqual({
      ok: false,
      status: 502,
      code: null,
    });
  });

  it("propagates a transport error", async () => {
    const fetchImpl: V2D2dSourceFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(listV2PendingDevicesV2("epoch/1", fetchImpl)).rejects.toThrow("network down");
  });
});

describe("getV2DeviceApprovalV2", () => {
  it("GETs the exact trimmed and encoded approval path and parses the record", async () => {
    const { fetchImpl, calls } = recordingFetch(() => jsonResponse(APPROVAL_RECORD));

    await expect(getV2DeviceApprovalV2("  device/1  ", fetchImpl)).resolves.toEqual({
      ok: true,
      found: true,
      record: APPROVAL_RECORD,
    });
    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe(APPROVAL_READ_PATH);
    expect(calls[0]?.init?.method).toBe("GET");
  });

  it("reports a 404 as found: false without reading a body", async () => {
    const { fetchImpl } = recordingFetch(() => new Response(null, { status: 404 }));

    await expect(getV2DeviceApprovalV2("device/1", fetchImpl)).resolves.toEqual({
      ok: true,
      found: false,
    });
  });

  it("maps a non-2xx response code", async () => {
    const code = "messaging.e2e.devices.forbidden";
    const { fetchImpl } = recordingFetch(() => jsonResponse({ code }, 403));

    await expect(getV2DeviceApprovalV2("device/1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 403,
      code,
    });
  });

  it.each([
    ["a non-JSON body", () => new Response("{", { status: 200 })],
    ["a null body", () => jsonResponse(null)],
    ["an array body", () => jsonResponse([])],
    [
      "a missing approvedAt",
      () => jsonResponse({ ...APPROVAL_RECORD, approvedAt: undefined }),
    ],
    [
      "an extra field",
      () => jsonResponse({ ...APPROVAL_RECORD, extra: "field" }),
    ],
    [
      "a blank approvingDeviceUuid",
      () => jsonResponse({ ...APPROVAL_RECORD, approvingDeviceUuid: "  " }),
    ],
    [
      "a non-string signature",
      () => jsonResponse({ ...APPROVAL_RECORD, approvalSignatureBase64Url: 7 }),
    ],
  ])("maps a malformed success body to malformed: %s", async (_label, respond) => {
    const { fetchImpl } = recordingFetch(respond);

    await expect(getV2DeviceApprovalV2("device/1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 200,
      code: "malformed",
    });
  });

  it("propagates a transport error", async () => {
    const fetchImpl: V2D2dSourceFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(getV2DeviceApprovalV2("device/1", fetchImpl)).rejects.toThrow("network down");
  });
});

describe("postV2ApproveDeviceV2", () => {
  const PARAMS = {
    keyEpochId: " epoch/1 ",
    deviceUuid: " Device/1 ",
    body: {
      approvingDeviceUuid: "approver/1",
      approvalSignatureBase64Url: "approval-ed25519",
      approvalMlDsa65SignatureBase64Url: "approval-ml-dsa65",
      newDeviceKeyId: "device-key/2",
      newDeviceSigningEd25519PublicKeyBase64Url: "signing-ed25519",
      newDeviceSigningMlDsa65PublicKeyBase64Url: "signing-ml-dsa65",
    },
  };

  it("POSTs the exact trimmed and encoded path with the six body fields", async () => {
    const { fetchImpl, calls } = recordingFetch(() =>
      jsonResponse({
        deviceUuid: "Device/1",
        trustedDeviceApprovalToken: "approval-token",
        trustedDeviceApprovalTokenExpiresAt: "2026-12-17T10:15:00.000Z",
      }),
    );

    await expect(postV2ApproveDeviceV2(PARAMS, fetchImpl)).resolves.toEqual({
      ok: true,
      deviceUuid: "Device/1",
      trustedDeviceApprovalToken: "approval-token",
      trustedDeviceApprovalTokenExpiresAt: "2026-12-17T10:15:00.000Z",
    });
    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe(APPROVAL_POST_PATH);
    expect(calls[0]?.init?.method).toBe("POST");
    expect(new Headers(calls[0]?.init?.headers).get("Content-Type")).toBe("application/json");
    const body = parseBody(calls[0]?.init);
    expect(body).toEqual(PARAMS.body);
    expect(Object.keys(body).sort()).toEqual([
      "approvalMlDsa65SignatureBase64Url",
      "approvalSignatureBase64Url",
      "approvingDeviceUuid",
      "newDeviceKeyId",
      "newDeviceSigningEd25519PublicKeyBase64Url",
      "newDeviceSigningMlDsa65PublicKeyBase64Url",
    ]);
  });

  it("maps an echoed device from another target to malformed", async () => {
    const { fetchImpl } = recordingFetch(() => jsonResponse({ deviceUuid: "device-other" }));

    await expect(postV2ApproveDeviceV2(PARAMS, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 200,
      code: "malformed",
    });
  });

  it("maps a non-2xx response code", async () => {
    const code = "messaging.e2e.devices.approval_signature_invalid";
    const { fetchImpl } = recordingFetch(() => jsonResponse({ code }, 400));

    await expect(postV2ApproveDeviceV2(PARAMS, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 400,
      code,
    });
  });

  it("propagates a transport error", async () => {
    const fetchImpl: V2D2dSourceFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(postV2ApproveDeviceV2(PARAMS, fetchImpl)).rejects.toThrow("network down");
  });
});

describe("postV2RecoveryEnvelopeV2", () => {
  const PARAMS = {
    keyEpochId: " epoch/1 ",
    deviceUuid: " device/1 ",
    envelope: ENVELOPE,
    trustedDeviceApprovalToken: "approval-token",
  };

  it("POSTs the envelope with the trusted token and parses the receipt", async () => {
    const { fetchImpl, calls } = recordingFetch(() =>
      jsonResponse({
        recoveryRequestId: "recovery-1",
        expiresAt: "2026-12-17T10:15:00.000Z",
      }),
    );

    await expect(postV2RecoveryEnvelopeV2(PARAMS, fetchImpl)).resolves.toEqual({
      ok: true,
      recoveryRequestId: "recovery-1",
      expiresAt: "2026-12-17T10:15:00.000Z",
    });
    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe(RECOVER_POST_PATH);
    expect(calls[0]?.init?.method).toBe("POST");
    expect(new Headers(calls[0]?.init?.headers).get("Content-Type")).toBe("application/json");
    const body = parseBody(calls[0]?.init);
    expect(body).toEqual({
      envelope: ENVELOPE,
      trustedDeviceApprovalToken: "approval-token",
    });
    expect(Object.keys(body).sort()).toEqual(["envelope", "trustedDeviceApprovalToken"]);
  });

  it("omits the trusted token key when it is null", async () => {
    const { fetchImpl, calls } = recordingFetch(() =>
      jsonResponse({
        recoveryRequestId: "recovery-1",
        expiresAt: "2026-12-17T10:15:00.000Z",
      }),
    );

    await expect(
      postV2RecoveryEnvelopeV2({ ...PARAMS, trustedDeviceApprovalToken: null }, fetchImpl),
    ).resolves.toEqual({
      ok: true,
      recoveryRequestId: "recovery-1",
      expiresAt: "2026-12-17T10:15:00.000Z",
    });
    const body = parseBody(calls[0]?.init);
    expect(body).toEqual({ envelope: ENVELOPE });
    expect(Object.keys(body)).toEqual(["envelope"]);
  });

  it.each([
    ["a non-JSON body", () => new Response("{", { status: 200 })],
    ["a null body", () => jsonResponse(null)],
    ["an array body", () => jsonResponse([])],
    [
      "a missing expiresAt",
      () => jsonResponse({ recoveryRequestId: "recovery-1" }),
    ],
    [
      "an extra field",
      () =>
        jsonResponse({
          recoveryRequestId: "recovery-1",
          expiresAt: "2026-12-17T10:15:00.000Z",
          extra: true,
        }),
    ],
    [
      "a blank recoveryRequestId",
      () => jsonResponse({ recoveryRequestId: " ", expiresAt: "2026-12-17T10:15:00.000Z" }),
    ],
    [
      "a non-string expiresAt",
      () => jsonResponse({ recoveryRequestId: "recovery-1", expiresAt: 42 }),
    ],
  ])("maps a malformed success body to malformed: %s", async (_label, respond) => {
    const { fetchImpl } = recordingFetch(respond);

    await expect(postV2RecoveryEnvelopeV2(PARAMS, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 200,
      code: "malformed",
    });
  });

  it("maps a non-2xx response code", async () => {
    const code = "messaging.e2e.recovery.step_up_required";
    const { fetchImpl } = recordingFetch(() => jsonResponse({ code }, 403));

    await expect(postV2RecoveryEnvelopeV2(PARAMS, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 403,
      code,
    });
  });

  it("reads a PascalCase code and returns null when the error body carries none", async () => {
    const pascal = recordingFetch(() => jsonResponse({ Code: "internal" }, 500));
    await expect(postV2RecoveryEnvelopeV2(PARAMS, pascal.fetchImpl)).resolves.toEqual({
      ok: false,
      status: 500,
      code: "internal",
    });

    const empty = recordingFetch(() => new Response(null, { status: 503 }));
    await expect(postV2RecoveryEnvelopeV2(PARAMS, empty.fetchImpl)).resolves.toEqual({
      ok: false,
      status: 503,
      code: null,
    });
  });

  it("propagates a transport error", async () => {
    const fetchImpl: V2D2dSourceFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(postV2RecoveryEnvelopeV2(PARAMS, fetchImpl)).rejects.toThrow("network down");
  });
});
