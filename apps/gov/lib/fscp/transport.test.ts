import { beforeEach, describe, expect, it, vi } from "vitest";
import { ApiRequestError } from "@flora/client-core/api";
import type { FscpTransportRequest } from "@flora/client-core/fscp/wasm";
import { createGovFscpTransport, type GovFscpTransportFetch } from "./transport";

vi.mock("../gov_api_client", () => ({ initGovApiClient: vi.fn() }));

type FetchCall = Readonly<{ path: string; init?: RequestInit }>;

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function recordingFetch(
  answer: () => Response,
): Readonly<{ fetchImpl: GovFscpTransportFetch; calls: FetchCall[] }> {
  const calls: FetchCall[] = [];
  const fetchImpl: GovFscpTransportFetch = async (path, init) => {
    calls.push(init === undefined ? { path } : { path, init });
    return answer();
  };
  return { fetchImpl, calls };
}

describe("createGovFscpTransport", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  const operations: ReadonlyArray<{
    name: string;
    request: FscpTransportRequest;
    path: string;
    method: "GET" | "POST";
    payload?: unknown;
  }> = [
    {
      name: "getE2eState",
      request: { op: "getE2eState" },
      path: "/api/messaging/e2e/state",
      method: "GET",
    },
    {
      name: "getKeyBackup",
      request: { op: "getKeyBackup" },
      path: "/api/messaging/e2e/key-backup",
      method: "GET",
    },
    {
      name: "putMyE2ePublicKey",
      request: { op: "putMyE2ePublicKey", payload: { publicKey: "pk" } },
      path: "/api/auth/me/e2e-public-key",
      method: "POST",
      payload: { publicKey: "pk" },
    },
    {
      name: "putKeyBackup",
      request: { op: "putKeyBackup", payload: { ciphertext: "ct" } },
      path: "/api/messaging/e2e/key-backup",
      method: "POST",
      payload: { ciphertext: "ct" },
    },
    {
      name: "tryGetUserE2ePublicKey",
      request: { op: "tryGetUserE2ePublicKey", ownerUserUuid: " Owner/One " },
      path: "/api/auth/users/Owner%2FOne/e2e-public-key",
      method: "GET",
    },
    {
      name: "checkEpoch",
      request: { op: "checkEpoch", payload: { epochSetRevision: 3 } },
      path: "/api/fscp/epoch-check",
      method: "POST",
      payload: { epochSetRevision: 3 },
    },
  ];

  for (const operation of operations) {
    it(`maps ${operation.name} onto ${operation.method} ${operation.path}`, async () => {
      const { fetchImpl, calls } = recordingFetch(() => jsonResponse({ ok: true }));
      const handler = createGovFscpTransport(fetchImpl);

      const answer = await handler(operation.request);

      expect(answer).toEqual({ ok: true, body: { ok: true } });
      expect(calls).toHaveLength(1);
      const call = calls[0]!;
      expect(call.path).toBe(operation.path);
      expect(call.init?.method).toBe(operation.method);
      if (operation.method === "POST") {
        expect(call.init?.headers).toEqual({ "content-type": "application/json" });
        expect(JSON.parse(String(call.init?.body))).toEqual(operation.payload);
      } else {
        expect(call.init?.body).toBeUndefined();
      }
    });
  }

  it("answers a non-2xx response with its status", async () => {
    const { fetchImpl } = recordingFetch(() => jsonResponse({ error: "missing" }, 404));
    const handler = createGovFscpTransport(fetchImpl);

    await expect(handler({ op: "getKeyBackup" })).resolves.toEqual({
      ok: false,
      error: { status: 404 },
    });
  });

  it("maps a thrown ApiRequestError onto its status", async () => {
    const fetchImpl: GovFscpTransportFetch = async () => {
      throw new ApiRequestError(409, "conflict");
    };

    await expect(createGovFscpTransport(fetchImpl)({ op: "getE2eState" })).resolves.toEqual({
      ok: false,
      error: { status: 409 },
    });
  });

  it("maps a TypeError onto network", async () => {
    const fetchImpl: GovFscpTransportFetch = async () => {
      throw new TypeError("fetch failed");
    };

    await expect(createGovFscpTransport(fetchImpl)({ op: "getE2eState" })).resolves.toEqual({
      ok: false,
      error: "network",
    });
  });

  it("maps an AbortError onto deadline", async () => {
    const fetchImpl: GovFscpTransportFetch = async () => {
      const error = new Error("aborted");
      error.name = "AbortError";
      throw error;
    };

    await expect(createGovFscpTransport(fetchImpl)({ op: "getE2eState" })).resolves.toEqual({
      ok: false,
      error: "deadline",
    });
  });

  it("maps any other thrown failure onto protocol", async () => {
    const fetchImpl: GovFscpTransportFetch = async () => {
      throw new Error("unexpected");
    };

    await expect(createGovFscpTransport(fetchImpl)({ op: "getE2eState" })).resolves.toEqual({
      ok: false,
      error: "protocol",
    });
  });

  it("answers an empty 204 as a null body", async () => {
    const { fetchImpl } = recordingFetch(() => new Response(null, { status: 204 }));

    await expect(createGovFscpTransport(fetchImpl)({ op: "putKeyBackup", payload: {} })).resolves.toEqual(
      { ok: true, body: null },
    );
  });

  it("answers an empty 200 as a null body", async () => {
    const { fetchImpl } = recordingFetch(() => new Response("   ", { status: 200 }));

    await expect(createGovFscpTransport(fetchImpl)({ op: "getE2eState" })).resolves.toEqual({
      ok: true,
      body: null,
    });
  });

  it("answers a non-JSON 2xx as protocol", async () => {
    const { fetchImpl } = recordingFetch(() => new Response("not json", { status: 200 }));

    await expect(createGovFscpTransport(fetchImpl)({ op: "getE2eState" })).resolves.toEqual({
      ok: false,
      error: "protocol",
    });
  });

  it("answers an unknown operation as protocol without calling fetch", async () => {
    const { fetchImpl, calls } = recordingFetch(() => jsonResponse({}));
    const handler = createGovFscpTransport(fetchImpl);
    const unknown = { op: "subscribeEverything" } as unknown as FscpTransportRequest;

    await expect(handler(unknown)).resolves.toEqual({ ok: false, error: "protocol" });
    expect(calls).toHaveLength(0);
  });
});
