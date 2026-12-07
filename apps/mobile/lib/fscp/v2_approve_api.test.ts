import { describe, expect, it } from "vitest";

import {
  getV2ActiveDevices,
  postV2DeviceApproval,
  type V2ApproveFetch,
  type V2ApproveParams,
} from "./v2_approve_api";

const PARAMS: V2ApproveParams = {
  keyEpochId: "  epoch/1  ",
  deviceUuid: "  Device/1  ",
  approvingDeviceUuid: "approver/1",
  approvalSignatureBase64Url: "approval-ed25519",
  approvalMlDsa65SignatureBase64Url: "approval-ml-dsa65",
  newDeviceKeyId: "device-key/2",
  newDeviceSigningEd25519PublicKeyBase64Url: "signing-ed25519",
  newDeviceSigningMlDsa65PublicKeyBase64Url: "signing-ml-dsa65",
};

const EXPECTED_BODY = {
  approvingDeviceUuid: "approver/1",
  approvalSignatureBase64Url: "approval-ed25519",
  approvalMlDsa65SignatureBase64Url: "approval-ml-dsa65",
  newDeviceKeyId: "device-key/2",
  newDeviceSigningEd25519PublicKeyBase64Url: "signing-ed25519",
  newDeviceSigningMlDsa65PublicKeyBase64Url: "signing-ml-dsa65",
};

const EXACT_PATH = "/api/messaging/e2e/epochs/epoch%2F1/devices/Device%2F1/approve";

const ACTIVE_DEVICES_PATH = "/api/messaging/e2e/users/owner%2F1/devices";

type RecordedCall = Readonly<{ path: string; init?: RequestInit }>;

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function recordingFetch(
  respond: (path: string, init?: RequestInit) => Response | Promise<Response>,
): { fetchImpl: V2ApproveFetch; calls: RecordedCall[] } {
  const calls: RecordedCall[] = [];
  const fetchImpl: V2ApproveFetch = async (path, init) => {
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
  if (!isRecord(parsed)) throw new Error("the approve body is not a JSON object");
  return parsed;
}

describe("postV2DeviceApproval", () => {
  it("POSTs the exact trimmed and encoded path with exactly the six request fields", async () => {
    const { fetchImpl, calls } = recordingFetch(() =>
      jsonResponse({ deviceUuid: "Device/1" }),
    );

    await postV2DeviceApproval(PARAMS, fetchImpl);

    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe(EXACT_PATH);
    expect(calls[0]?.init?.method).toBe("POST");
    expect(new Headers(calls[0]?.init?.headers).get("Content-Type")).toBe("application/json");

    const body = parseBody(calls[0]?.init);
    expect(body).toEqual(EXPECTED_BODY);
    expect(Object.keys(body).sort()).toEqual([
      "approvalMlDsa65SignatureBase64Url",
      "approvalSignatureBase64Url",
      "approvingDeviceUuid",
      "newDeviceKeyId",
      "newDeviceSigningEd25519PublicKeyBase64Url",
      "newDeviceSigningMlDsa65PublicKeyBase64Url",
    ]);
  });

  it("returns the echoed device and the issued approval token", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({
        deviceUuid: "device/1",
        trustedDeviceApprovalToken: "approval-token",
        trustedDeviceApprovalTokenExpiresAt: "2026-12-06T12:00:00.000Z",
      }),
    );

    await expect(postV2DeviceApproval(PARAMS, fetchImpl)).resolves.toEqual({
      ok: true,
      deviceUuid: "device/1",
      trustedDeviceApprovalToken: "approval-token",
      trustedDeviceApprovalTokenExpiresAt: "2026-12-06T12:00:00.000Z",
    });
  });

  it("returns null tokens when the fields are absent", async () => {
    const { fetchImpl } = recordingFetch(() => jsonResponse({ deviceUuid: "Device/1" }));

    await expect(postV2DeviceApproval(PARAMS, fetchImpl)).resolves.toEqual({
      ok: true,
      deviceUuid: "Device/1",
      trustedDeviceApprovalToken: null,
      trustedDeviceApprovalTokenExpiresAt: null,
    });
  });

  it("returns null tokens when the fields are null", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({
        deviceUuid: "Device/1",
        trustedDeviceApprovalToken: null,
        trustedDeviceApprovalTokenExpiresAt: null,
      }),
    );

    await expect(postV2DeviceApproval(PARAMS, fetchImpl)).resolves.toEqual({
      ok: true,
      deviceUuid: "Device/1",
      trustedDeviceApprovalToken: null,
      trustedDeviceApprovalTokenExpiresAt: null,
    });
  });

  it("maps an echoed device from another target to malformed", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ deviceUuid: "device-2", trustedDeviceApprovalToken: "approval-token" }),
    );

    await expect(postV2DeviceApproval(PARAMS, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 200,
      code: "malformed",
    });
  });

  it.each([
    ["a non-JSON body", () => new Response("{", { status: 200 })],
    ["a null body", () => jsonResponse(null)],
    ["an array body", () => jsonResponse([])],
    ["a missing deviceUuid", () => jsonResponse({})],
    ["a blank deviceUuid", () => jsonResponse({ deviceUuid: " " })],
    ["a non-string deviceUuid", () => jsonResponse({ deviceUuid: 7 })],
    [
      "a blank approval token",
      () => jsonResponse({ deviceUuid: "Device/1", trustedDeviceApprovalToken: " " }),
    ],
    [
      "a non-string expiry",
      () =>
        jsonResponse({ deviceUuid: "Device/1", trustedDeviceApprovalTokenExpiresAt: 20261206 }),
    ],
  ])("maps a malformed success body to malformed: %s", async (_label, respond) => {
    const { fetchImpl } = recordingFetch(respond);

    await expect(postV2DeviceApproval(PARAMS, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 200,
      code: "malformed",
    });
  });

  it("maps the approval signature rejection code from a 400", async () => {
    const code = "messaging.e2e.devices.approval_signature_invalid";
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ code, error: "approval signature is invalid" }, 400),
    );

    await expect(postV2DeviceApproval(PARAMS, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 400,
      code,
    });
  });

  it("maps the account-state rejection code from a 403", async () => {
    const code = "messaging.e2e.devices.not_allowed_in_current_account_state";
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ code, error: "not allowed in the current account state" }, 403),
    );

    await expect(postV2DeviceApproval(PARAMS, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 403,
      code,
    });
  });

  it("maps the revision conflict code from a 409", async () => {
    const code = "messaging.e2e.devices.bundle_revision_conflict";
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ code, error: "bundle revision conflict" }, 409),
    );

    await expect(postV2DeviceApproval(PARAMS, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 409,
      code,
    });
  });

  it("returns a null code for a 404 whose body carries none", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ error: "Device not found for epoch." }, 404),
    );

    await expect(postV2DeviceApproval(PARAMS, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 404,
      code: null,
    });
  });

  it("reads a PascalCase Code from an error body", async () => {
    const { fetchImpl } = recordingFetch(() => jsonResponse({ Code: "internal" }, 500));

    await expect(postV2DeviceApproval(PARAMS, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 500,
      code: "internal",
    });
  });

  it("returns a null code for a non-JSON error body", async () => {
    const { fetchImpl } = recordingFetch(
      () => new Response("<html>bad gateway</html>", { status: 502 }),
    );

    await expect(postV2DeviceApproval(PARAMS, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 502,
      code: null,
    });
  });

  it("propagates a transport error", async () => {
    const fetchImpl: V2ApproveFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(postV2DeviceApproval(PARAMS, fetchImpl)).rejects.toThrow("network down");
  });
});

describe("getV2ActiveDevices", () => {
  it("GETs the exact trimmed and encoded path", async () => {
    const { fetchImpl, calls } = recordingFetch(() =>
      jsonResponse({ primaryKeyEpochId: "epoch-1", devices: [] }),
    );

    await getV2ActiveDevices("  owner/1  ", fetchImpl);

    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe(ACTIVE_DEVICES_PATH);
    expect(calls[0]?.init?.method).toBe("GET");
  });

  it("returns the primary epoch and the active devices", async () => {
    const devices = [
      { deviceUuid: "device-1", deviceKeyId: "device-key-1" },
      { deviceUuid: "device-2", deviceKeyId: "device-key-2" },
    ];
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ primaryKeyEpochId: "epoch-1", devices }),
    );

    await expect(getV2ActiveDevices("owner/1", fetchImpl)).resolves.toEqual({
      ok: true,
      primaryKeyEpochId: "epoch-1",
      devices,
    });
  });

  it("returns an empty device list", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ primaryKeyEpochId: "epoch-1", devices: [] }),
    );

    await expect(getV2ActiveDevices("owner/1", fetchImpl)).resolves.toEqual({
      ok: true,
      primaryKeyEpochId: "epoch-1",
      devices: [],
    });
  });

  it("returns a null primary epoch", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ primaryKeyEpochId: null, devices: [] }),
    );

    await expect(getV2ActiveDevices("owner/1", fetchImpl)).resolves.toEqual({
      ok: true,
      primaryKeyEpochId: null,
      devices: [],
    });
  });

  it.each([
    ["a non-JSON body", () => new Response("{", { status: 200 })],
    ["a null body", () => jsonResponse(null)],
    ["an array body", () => jsonResponse([])],
    ["a missing primary epoch", () => jsonResponse({ devices: [] })],
    ["a non-string primary epoch", () => jsonResponse({ primaryKeyEpochId: 7, devices: [] })],
    ["a blank primary epoch", () => jsonResponse({ primaryKeyEpochId: " ", devices: [] })],
    [
      "a non-array device list",
      () => jsonResponse({ primaryKeyEpochId: "epoch-1", devices: {} }),
    ],
    [
      "a non-object device entry",
      () => jsonResponse({ primaryKeyEpochId: "epoch-1", devices: ["device-1"] }),
    ],
    [
      "a blank deviceUuid",
      () =>
        jsonResponse({
          primaryKeyEpochId: "epoch-1",
          devices: [{ deviceUuid: " ", deviceKeyId: "device-key-1" }],
        }),
    ],
    [
      "a blank deviceKeyId",
      () =>
        jsonResponse({
          primaryKeyEpochId: "epoch-1",
          devices: [{ deviceUuid: "device-1", deviceKeyId: "" }],
        }),
    ],
  ])("maps a malformed success body to malformed: %s", async (_label, respond) => {
    const { fetchImpl } = recordingFetch(respond);

    await expect(getV2ActiveDevices("owner/1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 200,
      code: "malformed",
    });
  });

  it("maps the server code from a non-2xx response", async () => {
    const code = "messaging.e2e.devices.forbidden";
    const { fetchImpl } = recordingFetch(() => jsonResponse({ code, error: "forbidden" }, 403));

    await expect(getV2ActiveDevices("owner/1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 403,
      code,
    });
  });

  it("returns a null code when the error body carries none", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ error: "service unavailable" }, 503),
    );

    await expect(getV2ActiveDevices("owner/1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 503,
      code: null,
    });
  });

  it("reads a PascalCase Code from an error body", async () => {
    const { fetchImpl } = recordingFetch(() => jsonResponse({ Code: "internal" }, 500));

    await expect(getV2ActiveDevices("owner/1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 500,
      code: "internal",
    });
  });

  it("returns a null code for a non-JSON error body", async () => {
    const { fetchImpl } = recordingFetch(
      () => new Response("<html>bad gateway</html>", { status: 502 }),
    );

    await expect(getV2ActiveDevices("owner/1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 502,
      code: null,
    });
  });

  it("propagates a transport error", async () => {
    const fetchImpl: V2ApproveFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(getV2ActiveDevices("owner/1", fetchImpl)).rejects.toThrow("network down");
  });
});
