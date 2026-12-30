import { describe, expect, it, vi } from "vitest";

import { DEVICE_PROOF_HEADER } from "@flora/client-core/api";

import type { BridgeTransportRequestDto } from "../../modules/flora_client_ffi/src/bridge";
import {
  handleV2FfiTransportRequest,
  installV2FfiTransport,
  type V2FfiTransportFetch,
} from "./v2_ffi_transport";

const mocks = vi.hoisted(() => ({
  setTransportHandler: vi.fn(),
}));

vi.mock("@/lib/mmkv", () => ({
  mmkv: {
    getString: () => undefined,
    set: () => undefined,
    delete: () => undefined,
  },
}));

vi.mock("flora-client-ffi", () => ({
  floraClientFfi: { setTransportHandler: mocks.setTransportHandler },
}));

function request(overrides: Partial<BridgeTransportRequestDto> = {}): BridgeTransportRequestDto {
  return {
    transportId: 42,
    operation: "postEpochs",
    subject: null,
    body: "{\"epoch\":1}",
    method: null,
    pathAndQuery: null,
    deviceProof: null,
    ...overrides,
  };
}

type RecordedCall = Readonly<{ path: string; init?: RequestInit }>;

function recordingFetch(
  respond: (path: string, init?: RequestInit) => Response | Promise<Response>,
): { fetchImpl: V2FfiTransportFetch; calls: RecordedCall[] } {
  const calls: RecordedCall[] = [];
  const fetchImpl: V2FfiTransportFetch = async (path, init) => {
    calls.push({ path, init });
    return respond(path, init);
  };
  return { fetchImpl, calls };
}

describe("handleV2FfiTransportRequest", () => {
  it("POSTs the core body to the epochs route and returns status and text", async () => {
    const { fetchImpl, calls } = recordingFetch(
      () => new Response("{\"ok\":true}", { status: 201 }),
    );

    const response = await handleV2FfiTransportRequest(request(), fetchImpl);

    expect(response).toEqual({
      transportId: 42,
      outcome: "ok",
      status: 201,
      body: "{\"ok\":true}",
    });
    expect(calls).toHaveLength(1);
    expect(calls[0]?.path).toBe("/api/messaging/e2e/epochs");
    expect(calls[0]?.init?.method).toBe("POST");
    expect(new Headers(calls[0]?.init?.headers).get("Content-Type")).toBe("application/json");
    expect(calls[0]?.init?.body).toBe("{\"epoch\":1}");
  });

  it("sends an empty body when the core attached none", async () => {
    const { fetchImpl, calls } = recordingFetch(() => new Response(null, { status: 204 }));

    await expect(
      handleV2FfiTransportRequest(request({ body: null }), fetchImpl),
    ).resolves.toEqual({
      transportId: 42,
      outcome: "ok",
      status: 204,
      body: "",
    });
    expect(calls[0]?.init?.body).toBe("");
  });

  it("keeps a non-2xx HTTP status as an ok transport outcome", async () => {
    const { fetchImpl } = recordingFetch(
      () => new Response("{\"code\":\"messaging.e2e.epochs.step_up_required\"}", { status: 403 }),
    );

    await expect(handleV2FfiTransportRequest(request(), fetchImpl)).resolves.toEqual({
      transportId: 42,
      outcome: "ok",
      status: 403,
      body: "{\"code\":\"messaging.e2e.epochs.step_up_required\"}",
    });
  });

  it("maps a thrown fetch to network without a status or body", async () => {
    const fetchImpl: V2FfiTransportFetch = async () => {
      throw new TypeError("network down");
    };

    await expect(handleV2FfiTransportRequest(request(), fetchImpl)).resolves.toEqual({
      transportId: 42,
      outcome: "network",
      status: null,
      body: null,
    });
  });

  it("GETs keyBackup.get and POSTs keyBackup.put to the key-backup route", async () => {
    const { fetchImpl, calls } = recordingFetch(
      (path) =>
        path === "/api/messaging/e2e/key-backup"
          ? new Response("{\"keyBackup\":null}", { status: 200 })
          : new Response(null, { status: 404 }),
    );

    await expect(
      handleV2FfiTransportRequest(
        request({ transportId: 51, operation: "keyBackup.get", body: null }),
        fetchImpl,
      ),
    ).resolves.toEqual({
      transportId: 51,
      outcome: "ok",
      status: 200,
      body: "{\"keyBackup\":null}",
    });
    await expect(
      handleV2FfiTransportRequest(
        request({ transportId: 52, operation: "keyBackup.put", body: "{\"keyBackup\":{}}" }),
        fetchImpl,
      ),
    ).resolves.toEqual({
      transportId: 52,
      outcome: "ok",
      status: 200,
      body: "{\"keyBackup\":null}",
    });

    expect(calls).toHaveLength(2);
    expect(calls[0]).toEqual({
      path: "/api/messaging/e2e/key-backup",
      init: { method: "GET" },
    });
    expect(calls[1]?.path).toBe("/api/messaging/e2e/key-backup");
    expect(calls[1]?.init?.method).toBe("POST");
    expect(new Headers(calls[1]?.init?.headers).get("Content-Type")).toBe("application/json");
    expect(calls[1]?.init?.body).toBe("{\"keyBackup\":{}}");
  });

  it("answers protocol for an unknown operation without touching the network", async () => {
    const { fetchImpl, calls } = recordingFetch(() => new Response("", { status: 200 }));

    await expect(
      handleV2FfiTransportRequest(
        request({ transportId: 7, operation: "e2eState", body: null }),
        fetchImpl,
      ),
    ).resolves.toEqual({
      transportId: 7,
      outcome: "protocol",
      status: null,
      body: null,
    });
    expect(calls).toEqual([]);
  });

  it("sends the exact signed method and pathAndQuery and attaches the proof header", async () => {
    const { fetchImpl, calls } = recordingFetch(
      () => new Response("{\"keyBackup\":null}", { status: 200 }),
    );

    await handleV2FfiTransportRequest(
      request({
        transportId: 61,
        operation: "keyBackup.get",
        body: null,
        method: "GET",
        pathAndQuery: "/api/messaging/e2e/key-backup?deviceUuid=device-core",
        deviceProof: "{\"deviceUuid\":\"device-core\"}",
      }),
      fetchImpl,
      "ignored-device",
    );
    await handleV2FfiTransportRequest(
      request({
        transportId: 62,
        operation: "keyBackup.put",
        body: "{\"keyBackup\":{}}",
        method: "POST",
        pathAndQuery: "/api/messaging/e2e/key-backup?deviceUuid=device-core",
        deviceProof: "{\"deviceUuid\":\"device-core\"}",
      }),
      fetchImpl,
    );

    expect(calls).toHaveLength(2);
    expect(calls[0]?.path).toBe("/api/messaging/e2e/key-backup?deviceUuid=device-core");
    expect(calls[0]?.init?.method).toBe("GET");
    expect(new Headers(calls[0]?.init?.headers).get(DEVICE_PROOF_HEADER)).toBe(
      "{\"deviceUuid\":\"device-core\"}",
    );
    expect(calls[1]?.path).toBe("/api/messaging/e2e/key-backup?deviceUuid=device-core");
    expect(calls[1]?.init?.method).toBe("POST");
    expect(new Headers(calls[1]?.init?.headers).get("Content-Type")).toBe("application/json");
    expect(new Headers(calls[1]?.init?.headers).get(DEVICE_PROOF_HEADER)).toBe(
      "{\"deviceUuid\":\"device-core\"}",
    );
    expect(calls[1]?.init?.body).toBe("{\"keyBackup\":{}}");
  });
});

describe("installV2FfiTransport", () => {
  it("installs the process-wide handler once", () => {
    installV2FfiTransport();
    installV2FfiTransport();

    expect(mocks.setTransportHandler).toHaveBeenCalledTimes(1);
    expect(typeof mocks.setTransportHandler.mock.calls[0]?.[0]).toBe("function");
  });
});
