import { describe, expect, it } from "vitest";

import { FSCP_V2_ENROLLMENT_CODES } from "../../modules/flora_client_ffi/src/v2_enrollment";
import {
  getV2EnrollmentPrimaryEpoch,
  putV2PendingBundle,
  type V2EnrollmentFetch,
} from "./v2_enrollment_api";

const OWNER_UUID = "  user id/with+reserved  ";
const OWNER_TRIM_ENCODED = "user%20id%2Fwith%2Breserved";

const BUNDLE: Record<string, unknown> = {
  bundleRevision: 1,
  deviceKeyId: "device-key-1",
  deviceUuid: "device-1",
  keyEpochId: "epoch-1",
  oneTimePreKeys: [{ preKeyId: "opk-1" }],
  previewKey: null,
  userUuid: "owner-1",
  version: 2,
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
): { fetchImpl: V2EnrollmentFetch; calls: RecordedCall[] } {
  const calls: RecordedCall[] = [];
  const fetchImpl: V2EnrollmentFetch = async (path, init) => {
    calls.push({ path, init });
    return respond(path, init);
  };
  return { fetchImpl, calls };
}

describe("getV2EnrollmentPrimaryEpoch", () => {
  it("requests the exact trimmed and encoded devices path", async () => {
    const { fetchImpl, calls } = recordingFetch(() =>
      jsonResponse({ primaryKeyEpochId: null, devices: [] }),
    );

    await expect(getV2EnrollmentPrimaryEpoch(OWNER_UUID, fetchImpl)).resolves.toEqual({
      ok: true,
      primaryKeyEpochId: null,
    });

    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe(`/api/messaging/e2e/users/${OWNER_TRIM_ENCODED}/devices`);
    expect(calls[0]?.init).toEqual({ method: "GET" });
  });

  it("parses a non-null epoch with its devices", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({
        primaryKeyEpochId: "epoch-1",
        devices: [
          { deviceUuid: "device-1", deviceKeyId: "device-key-1" },
          { deviceUuid: "device-2", deviceKeyId: "device-key-2" },
        ],
      }),
    );

    await expect(getV2EnrollmentPrimaryEpoch("owner-1", fetchImpl)).resolves.toEqual({
      ok: true,
      primaryKeyEpochId: "epoch-1",
    });
  });

  it("maps a non-JSON success body to malformed", async () => {
    const { fetchImpl } = recordingFetch(() => new Response("{", { status: 200 }));

    await expect(getV2EnrollmentPrimaryEpoch("owner-1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 200,
      code: "malformed",
    });
  });

  it.each([
    ["null body", null],
    ["array body", []],
    ["missing primaryKeyEpochId", { devices: [] }],
    ["non-string primaryKeyEpochId", { primaryKeyEpochId: 7, devices: [] }],
    ["blank primaryKeyEpochId", { primaryKeyEpochId: " ", devices: [] }],
    ["non-array devices", { primaryKeyEpochId: null, devices: {} }],
    ["non-object device entry", { primaryKeyEpochId: null, devices: ["device-1"] }],
    [
      "blank deviceUuid",
      { primaryKeyEpochId: null, devices: [{ deviceUuid: " ", deviceKeyId: "device-key-1" }] },
    ],
    [
      "blank deviceKeyId",
      { primaryKeyEpochId: null, devices: [{ deviceUuid: "device-1", deviceKeyId: "" }] },
    ],
  ])("maps a malformed body to malformed: %s", async (_label, body) => {
    const { fetchImpl } = recordingFetch(() => jsonResponse(body));

    await expect(getV2EnrollmentPrimaryEpoch("owner-1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 200,
      code: "malformed",
    });
  });

  it("maps a 403 response code", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ code: "messaging.e2e.forbidden" }, 403),
    );

    await expect(getV2EnrollmentPrimaryEpoch("owner-1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 403,
      code: "messaging.e2e.forbidden",
    });
  });

  it("maps a PascalCase code from a 500 response", async () => {
    const { fetchImpl } = recordingFetch(() => jsonResponse({ Code: "internal" }, 500));

    await expect(getV2EnrollmentPrimaryEpoch("owner-1", fetchImpl)).resolves.toEqual({
      ok: false,
      status: 500,
      code: "internal",
    });
  });

  it("propagates a transport error", async () => {
    const fetchImpl: V2EnrollmentFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(getV2EnrollmentPrimaryEpoch("owner-1", fetchImpl)).rejects.toThrow(
      "network down",
    );
  });
});

describe("putV2PendingBundle", () => {
  it("PUTs the exact trimmed and encoded path with the JSON bundle", async () => {
    const { fetchImpl, calls } = recordingFetch(() => new Response(null, { status: 204 }));

    await expect(
      putV2PendingBundle(
        { keyEpochId: "  epoch/1  ", deviceUuid: "  device/1  ", bundle: BUNDLE },
        fetchImpl,
      ),
    ).resolves.toEqual({ ok: true });

    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe(
      "/api/messaging/e2e/epochs/epoch%2F1/devices/device%2F1/bundle",
    );
    expect(calls[0]?.init?.method).toBe("PUT");
    expect(new Headers(calls[0]?.init?.headers).get("Content-Type")).toBe("application/json");
    expect(calls[0]?.init?.body).toBe(JSON.stringify(BUNDLE));
  });

  it("treats any 2xx response as uploaded", async () => {
    const { fetchImpl } = recordingFetch(() => new Response("ok", { status: 200 }));

    await expect(
      putV2PendingBundle(
        { keyEpochId: "epoch-1", deviceUuid: "device-1", bundle: BUNDLE },
        fetchImpl,
      ),
    ).resolves.toEqual({ ok: true });
  });

  it("maps the bundle revision conflict code", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ code: FSCP_V2_ENROLLMENT_CODES.bundleRevisionConflict }, 409),
    );

    await expect(
      putV2PendingBundle(
        { keyEpochId: "epoch-1", deviceUuid: "device-1", bundle: BUNDLE },
        fetchImpl,
      ),
    ).resolves.toEqual({
      ok: false,
      status: 409,
      code: FSCP_V2_ENROLLMENT_CODES.bundleRevisionConflict,
    });
  });

  it("maps the account-state code", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ code: FSCP_V2_ENROLLMENT_CODES.notAllowedInAccountState }, 403),
    );

    await expect(
      putV2PendingBundle(
        { keyEpochId: "epoch-1", deviceUuid: "device-1", bundle: BUNDLE },
        fetchImpl,
      ),
    ).resolves.toEqual({
      ok: false,
      status: 403,
      code: FSCP_V2_ENROLLMENT_CODES.notAllowedInAccountState,
    });
  });

  it("returns a null code for an error without a JSON body", async () => {
    const { fetchImpl } = recordingFetch(() => new Response(null, { status: 500 }));

    await expect(
      putV2PendingBundle(
        { keyEpochId: "epoch-1", deviceUuid: "device-1", bundle: BUNDLE },
        fetchImpl,
      ),
    ).resolves.toEqual({ ok: false, status: 500, code: null });
  });

  it("propagates a transport error", async () => {
    const fetchImpl: V2EnrollmentFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(
      putV2PendingBundle(
        { keyEpochId: "epoch-1", deviceUuid: "device-1", bundle: BUNDLE },
        fetchImpl,
      ),
    ).rejects.toThrow("network down");
  });
});
