import { describe, expect, it } from "vitest";

import {
  getV2DeviceApproval,
  putV2ActiveBundle,
  type V2ActivationFetch,
  type V2ActiveBundleParams,
} from "./v2_activation_api";
import { putV2PendingBundle } from "./v2_enrollment_api";

const DEVICE_UUID = "  device id/with+reserved  ";
const DEVICE_TRIM_ENCODED = "device%20id%2Fwith%2Breserved";
const APPROVAL_PATH = `/api/messaging/devices/${DEVICE_TRIM_ENCODED}/approve`;

const APPROVAL_FIELDS = [
  "approvingDeviceUuid",
  "newDeviceKeyId",
  "newDeviceSigningEd25519PublicKeyBase64Url",
  "newDeviceSigningMlDsa65PublicKeyBase64Url",
  "approvalSignatureBase64Url",
  "approvalMlDsa65SignatureBase64Url",
  "approvedAt",
] as const;

const VALID_APPROVAL: Record<string, unknown> = {
  approvingDeviceUuid: "approver-1",
  newDeviceKeyId: "device-key-2",
  newDeviceSigningEd25519PublicKeyBase64Url: "signing-ed25519",
  newDeviceSigningMlDsa65PublicKeyBase64Url: "signing-ml-dsa65",
  approvalSignatureBase64Url: "approval-ed25519",
  approvalMlDsa65SignatureBase64Url: "approval-ml-dsa65",
  approvedAt: "2026-12-07T00:00:00.000Z",
};

const BUNDLE: Record<string, unknown> = {
  bundleRevision: 1,
  deviceKeyId: "device-key-2",
  deviceUuid: "device-1",
  keyEpochId: "epoch-1",
  oneTimePreKeys: [{ preKeyId: "opk-1" }],
  previewKey: null,
  userUuid: "owner-1",
  version: 2,
};

const ACTIVE_BUNDLE_PARAMS: V2ActiveBundleParams = {
  keyEpochId: "  epoch/1  ",
  deviceUuid: "  device/1  ",
  bundle: BUNDLE,
};

const ACTIVE_BUNDLE_PATH = "/api/messaging/e2e/epochs/epoch%2F1/devices/device%2F1/bundle";

type RecordedCall = Readonly<{ path: string; init?: RequestInit }>;

type MalformedCase = Readonly<{ label: string; respond: () => Response }>;

const MALFORMED_APPROVAL_CASES: readonly MalformedCase[] = [
  { label: "a non-JSON body", respond: () => new Response("{", { status: 200 }) },
  { label: "a null body", respond: () => jsonResponse(null) },
  { label: "an array body", respond: () => jsonResponse([]) },
  { label: "a string body", respond: () => jsonResponse("approved") },
  ...APPROVAL_FIELDS.flatMap((field) => [
    { label: `a missing ${field}`, respond: () => jsonResponse(withoutField(field)) },
    {
      label: `a blank ${field}`,
      respond: () => jsonResponse({ ...VALID_APPROVAL, [field]: "   " }),
    },
  ]),
  {
    label: "a non-string approvedAt",
    respond: () => jsonResponse({ ...VALID_APPROVAL, approvedAt: 20261207 }),
  },
];

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function recordingFetch(
  respond: (path: string, init?: RequestInit) => Response | Promise<Response>,
): { fetchImpl: V2ActivationFetch; calls: RecordedCall[] } {
  const calls: RecordedCall[] = [];
  const fetchImpl: V2ActivationFetch = async (path, init) => {
    calls.push({ path, init });
    return respond(path, init);
  };
  return { fetchImpl, calls };
}

function withoutField(field: string): Record<string, unknown> {
  return Object.fromEntries(Object.entries(VALID_APPROVAL).filter(([key]) => key !== field));
}

describe("getV2DeviceApproval", () => {
  it("GETs the exact trimmed and encoded approval path", async () => {
    const { fetchImpl, calls } = recordingFetch(() => jsonResponse(VALID_APPROVAL));

    await expect(getV2DeviceApproval(DEVICE_UUID, fetchImpl)).resolves.toEqual({ ok: true });

    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe(APPROVAL_PATH);
    expect(calls[0]?.init).toEqual({ method: "GET" });
  });

  it("accepts a record whose strings only need trimming", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({
        approvingDeviceUuid: " approver-1 ",
        newDeviceKeyId: " device-key-2 ",
        newDeviceSigningEd25519PublicKeyBase64Url: " signing-ed25519 ",
        newDeviceSigningMlDsa65PublicKeyBase64Url: " signing-ml-dsa65 ",
        approvalSignatureBase64Url: " approval-ed25519 ",
        approvalMlDsa65SignatureBase64Url: " approval-ml-dsa65 ",
        approvedAt: " 2026-12-07T00:00:00.000Z ",
      }),
    );

    await expect(getV2DeviceApproval("device-1", fetchImpl)).resolves.toEqual({ ok: true });
  });

  it.each(MALFORMED_APPROVAL_CASES)(
    "maps a malformed success body to malformed: $label",
    async ({ respond }) => {
      const { fetchImpl } = recordingFetch(respond);

      await expect(getV2DeviceApproval("device-1", fetchImpl)).resolves.toEqual({
        ok: false,
        status: 200,
        code: "malformed",
      });
    },
  );

  it("maps the approval-not-found code from a 404", async () => {
    const code = "messaging.e2e.devices.approval_not_found";
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ code, error: "approval not found" }, 404),
    );

    await expect(getV2DeviceApproval("device-1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 404,
      code,
    });
  });

  it("reads a PascalCase Code from an error body", async () => {
    const { fetchImpl } = recordingFetch(() => jsonResponse({ Code: "internal" }, 500));

    await expect(getV2DeviceApproval("device-1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 500,
      code: "internal",
    });
  });

  it("returns a null code when the error body carries none", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ error: "forbidden" }, 403),
    );

    await expect(getV2DeviceApproval("device-1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 403,
      code: null,
    });
  });

  it("returns a null code for a non-JSON error body", async () => {
    const { fetchImpl } = recordingFetch(
      () => new Response("<html>bad gateway</html>", { status: 502 }),
    );

    await expect(getV2DeviceApproval("device-1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 502,
      code: null,
    });
  });

  it("propagates a transport error", async () => {
    const fetchImpl: V2ActivationFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(getV2DeviceApproval("device-1", fetchImpl)).rejects.toThrow("network down");
  });
});

describe("putV2ActiveBundle", () => {
  it("PUTs the exact trimmed and encoded bundle path with the JSON bundle", async () => {
    const { fetchImpl, calls } = recordingFetch(() => new Response(null, { status: 204 }));

    await expect(putV2ActiveBundle(ACTIVE_BUNDLE_PARAMS, fetchImpl)).resolves.toEqual({
      ok: true,
    });

    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe(ACTIVE_BUNDLE_PATH);
    expect(calls[0]?.init?.method).toBe("PUT");
    expect(new Headers(calls[0]?.init?.headers).get("Content-Type")).toBe("application/json");
    expect(calls[0]?.init?.body).toBe(JSON.stringify(BUNDLE));
  });

  it("sends the same request as putV2PendingBundle", async () => {
    const pending = recordingFetch(() => new Response(null, { status: 204 }));
    const active = recordingFetch(() => new Response(null, { status: 204 }));

    await putV2PendingBundle(ACTIVE_BUNDLE_PARAMS, pending.fetchImpl);
    await putV2ActiveBundle(ACTIVE_BUNDLE_PARAMS, active.fetchImpl);

    expect(active.calls).toEqual(pending.calls);
  });

  it("treats any 2xx response as stored", async () => {
    const { fetchImpl } = recordingFetch(() => new Response("ok", { status: 200 }));

    await expect(putV2ActiveBundle(ACTIVE_BUNDLE_PARAMS, fetchImpl)).resolves.toEqual({
      ok: true,
    });
  });

  it("maps the bundle revision conflict code from a 409", async () => {
    const code = "messaging.e2e.devices.bundle_revision_conflict";
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ code, error: "bundle revision conflict" }, 409),
    );

    await expect(putV2ActiveBundle(ACTIVE_BUNDLE_PARAMS, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 409,
      code,
    });
  });

  it("propagates a transport error", async () => {
    const fetchImpl: V2ActivationFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(putV2ActiveBundle(ACTIVE_BUNDLE_PARAMS, fetchImpl)).rejects.toThrow(
      "network down",
    );
  });
});
