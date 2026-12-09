import { describe, expect, it } from "vitest";

import {
  leaseV2PreKey,
  type V2PreKeyLeaseDescriptor,
  type V2PreKeyLeaseFetch,
  type V2PreKeyLeaseRequest,
} from "./v2_prekey_lease_api";

const REQUEST: V2PreKeyLeaseRequest = {
  keyEpochId: "  epoch/1  ",
  deviceUuid: "  Device/1  ",
  recipientUserUuid: " recipient/1 ",
  recipientDeviceUuid: "recipient-device/1",
  recipientDeviceKeyId: "recipient-key/1",
  idempotencyKey: " idem/1 ",
};

const EXPECTED_BODY = {
  recipientUserUuid: " recipient/1 ",
  recipientDeviceUuid: "recipient-device/1",
  recipientDeviceKeyId: "recipient-key/1",
  idempotencyKey: " idem/1 ",
};

const EXACT_PATH = "/api/messaging/e2e/epochs/epoch%2F1/devices/Device%2F1/pre-key";

const BUNDLE: Record<string, unknown> = {
  keyEpochId: "epoch/1",
  deviceUuid: "recipient-device/1",
  deviceKeyId: "recipient-key/1",
  oneTimePreKeys: [{ preKeyId: "pre-key/1", publicKey: "opk" }],
  signature: "bundle-signature",
};

const LEASE: V2PreKeyLeaseDescriptor = {
  leaseId: "lease/1",
  reservedByDeviceUuid: "sender-device/1",
  expiresAt: "2026-12-07T12:10:00.000Z",
  preKeyId: "pre-key/1",
};

const LEASE_FIELDS = ["leaseId", "reservedByDeviceUuid", "expiresAt", "preKeyId"] as const;

type RecordedCall = Readonly<{ path: string; init?: RequestInit }>;

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function recordingFetch(
  respond: (path: string, init?: RequestInit) => Response | Promise<Response>,
): { fetchImpl: V2PreKeyLeaseFetch; calls: RecordedCall[] } {
  const calls: RecordedCall[] = [];
  const fetchImpl: V2PreKeyLeaseFetch = async (path, init) => {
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
  if (!isRecord(parsed)) throw new Error("the lease body is not a JSON object");
  return parsed;
}

function successBody(
  leaseOverrides: Record<string, unknown> = {},
  omitLeaseField?: string,
): Record<string, unknown> {
  const lease: Record<string, unknown> = { ...LEASE, ...leaseOverrides };
  if (omitLeaseField !== undefined) delete lease[omitLeaseField];
  return { deviceKeyBundle: BUNDLE, lease };
}

const LEASE_FIELD_CASES: [string, () => Response][] = LEASE_FIELDS.flatMap(
  (field): [string, () => Response][] => [
    [`a missing ${field}`, () => jsonResponse(successBody({}, field), 201)],
    [`a blank ${field}`, () => jsonResponse(successBody({ [field]: "   " }), 201)],
    [`a non-string ${field}`, () => jsonResponse(successBody({ [field]: 7 }), 201)],
  ],
);

const MALFORMED_SUCCESS_BODIES: [string, () => Response][] = [
  ["a non-JSON body", () => new Response("{", { status: 201 })],
  ["a null body", () => jsonResponse(null, 201)],
  ["an array body", () => jsonResponse([], 201)],
  ["a missing deviceKeyBundle", () => jsonResponse({ lease: LEASE }, 201)],
  ["a null deviceKeyBundle", () => jsonResponse({ deviceKeyBundle: null, lease: LEASE }, 201)],
  ["an array deviceKeyBundle", () => jsonResponse({ deviceKeyBundle: [], lease: LEASE }, 201)],
  [
    "a string deviceKeyBundle",
    () => jsonResponse({ deviceKeyBundle: "bundle", lease: LEASE }, 201),
  ],
  ["a missing lease", () => jsonResponse({ deviceKeyBundle: BUNDLE }, 201)],
  ["a null lease", () => jsonResponse({ deviceKeyBundle: BUNDLE, lease: null }, 201)],
  ["an array lease", () => jsonResponse({ deviceKeyBundle: BUNDLE, lease: [] }, 201)],
  ["a string lease", () => jsonResponse({ deviceKeyBundle: BUNDLE, lease: "lease" }, 201)],
  ...LEASE_FIELD_CASES,
];

describe("leaseV2PreKey", () => {
  it("POSTs the exact trimmed and encoded path with exactly the four request fields", async () => {
    const { fetchImpl, calls } = recordingFetch(() =>
      jsonResponse({ deviceKeyBundle: BUNDLE, lease: LEASE }),
    );

    await leaseV2PreKey(REQUEST, fetchImpl);

    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe(EXACT_PATH);
    expect(calls[0]?.init?.method).toBe("POST");
    expect(new Headers(calls[0]?.init?.headers).get("Content-Type")).toBe("application/json");

    const body = parseBody(calls[0]?.init);
    expect(body).toEqual(EXPECTED_BODY);
    expect(Object.keys(body).sort()).toEqual([
      "idempotencyKey",
      "recipientDeviceKeyId",
      "recipientDeviceUuid",
      "recipientUserUuid",
    ]);
  });

  it("trims only the path ids and sends the body values verbatim", async () => {
    const { fetchImpl, calls } = recordingFetch(() =>
      jsonResponse({ deviceKeyBundle: BUNDLE, lease: LEASE }),
    );

    await leaseV2PreKey(REQUEST, fetchImpl);

    expect(calls[0]?.path).toBe(EXACT_PATH);

    const body = parseBody(calls[0]?.init);
    expect(body.recipientUserUuid).toBe(" recipient/1 ");
    expect(body.idempotencyKey).toBe(" idem/1 ");
    expect(body).toEqual(EXPECTED_BODY);
  });

  it("returns the bundle object and all four lease fields", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ deviceKeyBundle: BUNDLE, lease: LEASE }, 201),
    );

    await expect(leaseV2PreKey(REQUEST, fetchImpl)).resolves.toEqual({
      ok: true,
      deviceKeyBundle: BUNDLE,
      lease: LEASE,
    });
  });

  it.each(MALFORMED_SUCCESS_BODIES)(
    "maps a malformed success body to malformed: %s",
    async (_label, respond) => {
      const { fetchImpl } = recordingFetch(respond);

      await expect(leaseV2PreKey(REQUEST, fetchImpl)).resolves.toEqual({
        ok: false,
        status: 201,
        code: "malformed",
      });
    },
  );

  it("maps the server code from a non-2xx response", async () => {
    const code = "messaging.e2e.pre_keys.exhausted";
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ code, error: "no pre-keys available" }, 409),
    );

    await expect(leaseV2PreKey(REQUEST, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 409,
      code,
    });
  });

  it("prefers code over Code when both are present", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ code: "lower", Code: "upper" }, 400),
    );

    await expect(leaseV2PreKey(REQUEST, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 400,
      code: "lower",
    });
  });

  it("falls back to a PascalCase Code from an error body", async () => {
    const { fetchImpl } = recordingFetch(() => jsonResponse({ Code: "internal" }, 500));

    await expect(leaseV2PreKey(REQUEST, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 500,
      code: "internal",
    });
  });

  it("returns a null code when the error body carries none", async () => {
    const { fetchImpl } = recordingFetch(() =>
      jsonResponse({ error: "recipient device not found" }, 404),
    );

    await expect(leaseV2PreKey(REQUEST, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 404,
      code: null,
    });
  });

  it("returns a null code for a non-JSON error body", async () => {
    const { fetchImpl } = recordingFetch(
      () => new Response("<html>bad gateway</html>", { status: 502 }),
    );

    await expect(leaseV2PreKey(REQUEST, fetchImpl)).resolves.toEqual({
      ok: false,
      status: 502,
      code: null,
    });
  });

  it("propagates a transport error unchanged", async () => {
    const transportError = new TypeError("network down");
    const fetchImpl: V2PreKeyLeaseFetch = async () => {
      throw transportError;
    };

    await expect(leaseV2PreKey(REQUEST, fetchImpl)).rejects.toBe(transportError);
  });
});
